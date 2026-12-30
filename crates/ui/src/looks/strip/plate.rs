use egui::{pos2, vec2, Align2, Color32, CornerRadius, Id, Rect, Sense, Stroke, Ui};
use egui_phosphor::regular as ph;
use trade_api::{Presence, ScoutPrice};

use super::Screens;
use super::SURFACE_ROUNDING;
use crate::looks::common::coins;
use crate::looks::LOOK_TIP;
use crate::model::{fmt_amount, ExchangePhase, Phase, PriceMode, ScoutPhase, View};

use super::item_card::title_color;
use super::kit::{self, baseline, body, line, numerals, put, strong, write, Explain, Tone, PAD};
use super::listings::Ask;
use super::theme::{active, mix, BAD, WARN};
use super::Drawer;

pub(super) const PLATE_H: f32 = 118.0;
const SLAB_W: f32 = 216.0;
const HEAD_Y: f32 = 17.0;
const TILES_Y: f32 = 36.0;
const TILES_H: f32 = 52.0;
const FOOT_Y: f32 = 103.0;
const SLOTS: usize = 10;

const PAY_CURRENCIES: [(&str, &str, &str); 3] = [
    ("exalted", "ex", "Price it in Exalted Orbs"),
    ("divine", "div", "Price it in Divine Orbs"),
    ("chaos", "chaos", "Price it in Chaos Orbs"),
];

enum Answer {
    Idle,
    Reading,
    Missed(String),
    Searching,
    Waiting(u64),
    NotAnItem(String),
    Failed(String),
    NoMatch(u64),
    NoOffers,
    Price(Price),
}

struct Price {
    amount: f64,
    unit: String,
    note: String,
    firm: bool,
    worth: Option<Vec<(&'static str, String)>>,
}

impl Screens<'_> {
    fn answer(&self) -> Answer {
        if self.app.awaiting_copy {
            return Answer::Reading;
        }
        if let Some(hint) = &self.app.hint {
            return Answer::Missed(hint.clone());
        }
        if let Phase::Failed(e) = &self.app.phase {
            let unread = self.app.clipboard_error().is_some();
            let copied = !self.app.item_text.trim().is_empty();
            return if self.app.item.is_none() && copied && !unread {
                Answer::NotAnItem(e.clone())
            } else {
                Answer::Failed(e.clone())
            };
        }
        match self.app.mode {
            PriceMode::Item => self.item_answer(),
            PriceMode::Exchange => self.exchange_answer(),
        }
    }

    fn item_answer(&self) -> Answer {
        match &self.app.phase {
            Phase::Idle | Phase::Failed(_) => Answer::Idle,
            Phase::Loading => self.searching(),
            Phase::Done(pc) => self
                .app
                .asking_price(pc)
                .map_or(Answer::NoMatch(pc.total), |p| {
                    Answer::Price(Price {
                        worth: Some(self.app.equivalents(&p.currency, p.amount)),
                        amount: p.amount,
                        unit: p.currency,
                        note: self.app.asking_words(pc),
                        firm: true,
                    })
                }),
        }
    }

    fn exchange_answer(&self) -> Answer {
        match &self.app.scout_phase {
            ScoutPhase::Idle => Answer::Idle,
            ScoutPhase::Loading => Answer::Searching,
            ScoutPhase::Done(price) => Answer::Price(Price {
                amount: price.exalted,
                unit: "exalted".to_string(),
                note: format!("each, {}", price.source()),
                firm: true,
                worth: Some(self.app.also_sells_for(price)),
            }),
            ScoutPhase::NotFound | ScoutPhase::Failed(_) => match &self.app.exchange_phase {
                ExchangePhase::Idle | ExchangePhase::Loading => self.searching(),
                ExchangePhase::Failed(e) => Answer::Failed(e.clone()),
                ExchangePhase::Done(ex) => {
                    self.app
                        .asking_offer(ex)
                        .map_or(Answer::NoOffers, |amount| {
                            Answer::Price(Price {
                                amount,
                                unit: ex.pay_currency.clone(),
                                note: format!("{}, each", self.app.offer_words(ex)),
                                firm: false,
                                worth: Some(self.app.equivalents(&ex.pay_currency, amount)),
                            })
                        })
                }
            },
        }
    }

    fn searching(&self) -> Answer {
        self.rate_limit_secs()
            .map_or(Answer::Searching, Answer::Waiting)
    }

    fn rate_limit_secs(&self) -> Option<u64> {
        let wait = self.app.client.retry_in()?;
        Some((wait.as_millis() as u64).div_ceil(1000))
    }

    pub(super) fn stray_rate_limit(&self) -> Option<u64> {
        let secs = self.rate_limit_secs()?;
        let told = matches!(self.answer(), Answer::Waiting(_)) || self.app.pages.loading();
        (!told).then_some(secs)
    }

    pub(super) fn plate(&mut self, ui: &mut Ui, ctx: &egui::Context, asks: &[Ask]) {
        let theme = active();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), PLATE_H), Sense::hover());
        ui.painter().rect_filled(
            rect,
            CornerRadius {
                nw: SURFACE_ROUNDING,
                ne: SURFACE_ROUNDING,
                ..CornerRadius::ZERO
            },
            theme.ground,
        );
        let slab = rect.with_max_x(rect.left() + SLAB_W);
        let side = Rect::from_min_max(
            pos2(slab.right() + PAD, rect.top()),
            pos2(rect.right() - PAD, rect.bottom()),
        );
        let answer = self.answer();
        self.slab(ui, slab, &answer);
        let head_right = self.corner(ui, rect);
        let mut head = side.with_max_x(head_right);
        if self.app.mode == PriceMode::Exchange && self.on_exchange() {
            head.max.x = self.pay_choice(ui, ctx, head);
        }

        match answer {
            Answer::Idle => {
                title(ui, head, "Hover an item in the game", theme.ground_ink);
                let keys = &self.app.config.hotkey_quick;
                let text = format!(
                    "Press {keys} and its price lands here. Esc closes this, dragging moves it."
                );
                prose(ui, side, &text);
                self.actions(ui, side, |screens, ui| {
                    screens.read_clipboard_button(ui, ctx);
                });
            }
            Answer::Reading => {
                title(ui, head, "Reading the item from the game", theme.ground_ink);
                skeleton(ui, side);
            }
            Answer::Missed(hint) => {
                title(ui, head, "No item was copied", theme.ground_ink);
                let shown = prose(
                    ui,
                    side,
                    "Nudge the mouse over the item and press it again. The game skips the \
                     copy while the cursor is still.",
                );
                ui.interact(shown, ui.scope_id().with("hint"), Sense::hover())
                    .tip(hint);
                if self.app.item.is_some() {
                    self.actions(ui, side, |screens, ui| {
                        if kit::button(ui, "Show the last price", Tone::Plain).clicked() {
                            screens.app.hint = None;
                        }
                    });
                }
            }
            Answer::Searching => {
                self.item_title(ui, head);
                skeleton(ui, side);
                self.estimate(ui, side);
            }
            Answer::Waiting(_) => {
                self.item_title(ui, head);
                prose(
                    ui,
                    side,
                    "The trade site is rate limiting searches. This one goes through by \
                     itself when the timer runs out.",
                );
                self.estimate(ui, side);
            }
            Answer::NotAnItem(error) => {
                title(ui, head, "That isn't a POE2 item", theme.ground_ink);
                let shown = prose(
                    ui,
                    side,
                    "Copy it again in the game, or fix the text by hand.",
                );
                ui.interact(shown, ui.scope_id().with("not-item"), Sense::hover())
                    .tip(error);
                self.actions(ui, side, |screens, ui| {
                    if kit::button(ui, "Edit the text", Tone::Plain).clicked() {
                        screens.app.view = View::Text;
                        screens.app.looks.strip.drawer = Drawer::Item;
                    }
                    screens.read_clipboard_button(ui, ctx);
                });
            }
            Answer::Failed(error) => {
                if self.app.item.is_some() {
                    self.item_title(ui, head);
                } else {
                    title(ui, head, "Nothing to price", theme.ground_ink);
                }
                let shown = prose(ui, side, &error);
                ui.interact(shown, ui.scope_id().with("error"), Sense::hover())
                    .tip(&error);
                self.actions(ui, side, |screens, ui| {
                    if screens.app.item.is_some() {
                        if kit::button(ui, "Try again", Tone::Plain).clicked() {
                            screens.app.rerun_query(ctx);
                        }
                    } else {
                        screens.read_clipboard_button(ui, ctx);
                    }
                });
                if self.app.item.is_some() {
                    self.estimate(ui, side);
                }
            }
            Answer::NoMatch(total) => {
                self.item_title(ui, head);
                let text = if total == 0 {
                    "Nobody is selling one like this. Untick a filter or lower a minimum \
                     to widen the search."
                } else {
                    "Similar items are listed, but none of them has a price set."
                };
                prose(ui, side, text);
                self.actions(ui, side, |screens, ui| {
                    if screens.app.looks.strip.drawer != Drawer::Filters
                        && kit::button(ui, "Open filters", Tone::Plain).clicked()
                    {
                        screens.app.looks.strip.drawer = Drawer::Filters;
                    }
                });
                self.estimate(ui, side);
            }
            Answer::NoOffers => {
                self.item_title(ui, head);
                prose(
                    ui,
                    side,
                    "Nobody sells it for that currency. Pick another one to pay with, above.",
                );
            }
            Answer::Price(price) => {
                self.item_title(ui, head);
                if let (PriceMode::Exchange, ScoutPhase::Done(scout)) =
                    (self.app.mode, &self.app.scout_phase)
                {
                    self.scout_range(ui, side, scout);
                } else {
                    let median = price.firm.then_some((price.amount, price.unit.as_str()));
                    self.tiles(ui, side, asks, median);
                    if price.firm {
                        self.estimate(ui, side);
                    } else {
                        self.stale_warning(ui, side);
                    }
                }
            }
        }
    }

    fn actions(&mut self, ui: &mut Ui, side: Rect, add: impl FnOnce(&mut Self, &mut Ui)) {
        let area = Rect::from_min_max(
            pos2(side.left(), side.bottom() - 32.0),
            pos2(side.right(), side.bottom() - 4.0),
        );
        kit::rtl(ui, area, 8.0, |ui| add(self, ui));
    }

    pub(super) fn read_clipboard_button(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        if kit::button(ui, "Read clipboard", Tone::Plain)
            .tip("Price the item text that is on the clipboard now")
            .clicked()
        {
            self.app.read_clipboard(ctx);
        }
    }

    fn slab(&self, ui: &Ui, rect: Rect, answer: &Answer) {
        let theme = active();
        let corner = CornerRadius {
            nw: SURFACE_ROUNDING,
            ..CornerRadius::ZERO
        };
        let quiet = mix(theme.header_bg, theme.ground_ink, 0.07);
        match answer {
            Answer::Price(price) if price.firm => {
                ui.painter().rect_filled(rect, corner, theme.accent_gold);
                figure(ui, rect, price, theme.on_accent);
            }
            Answer::Price(price) => {
                ui.painter().rect_filled(rect, corner, quiet);
                ui.painter().rect_stroke(
                    rect.shrink(1.5),
                    corner,
                    Stroke::new(3.0_f32, theme.accent_gold),
                    egui::StrokeKind::Middle,
                );
                figure(ui, rect, price, theme.accent_gold);
            }
            Answer::Waiting(secs) => {
                ui.painter().rect_filled(rect, corner, quiet);
                hatch(ui, rect, WARN.gamma_multiply(0.16));
                let price = Price {
                    amount: *secs as f64,
                    unit: "sec".to_string(),
                    note: "until the next search".to_string(),
                    firm: false,
                    worth: None,
                };
                figure(ui, rect, &price, WARN);
            }
            Answer::Idle => {
                ui.painter().rect_filled(rect, corner, quiet);
                key_caps(ui, rect, &self.app.config.hotkey_quick);
            }
            Answer::Missed(_) => {
                ui.painter().rect_filled(rect, corner, quiet);
                headline(ui, rect, "Missed it", "press again", WARN);
            }
            Answer::Reading => {
                ui.painter().rect_filled(rect, corner, quiet);
                headline(ui, rect, "Reading", "from the game", theme.ground_dim);
                sweep(ui, rect);
            }
            Answer::Searching => {
                ui.painter().rect_filled(rect, corner, quiet);
                let place = match self.app.mode {
                    PriceMode::Item => "the trade site",
                    PriceMode::Exchange if self.on_exchange() => "the exchange",
                    PriceMode::Exchange => "poe2scout",
                };
                headline(ui, rect, "Searching", place, theme.ground_dim);
                sweep(ui, rect);
            }
            Answer::NotAnItem(_) => {
                ui.painter().rect_filled(rect, corner, quiet);
                headline(ui, rect, "No item", "in that copy", theme.ground_ink);
            }
            Answer::Failed(_) => {
                ui.painter().rect_filled(rect, corner, quiet);
                headline(ui, rect, "Failed", "no price this time", BAD);
            }
            Answer::NoMatch(total) => {
                ui.painter().rect_filled(rect, corner, quiet);
                let word = if *total == 0 { "No match" } else { "No price" };
                let note = format!("{total} listed");
                headline(ui, rect, word, &note, theme.ground_ink);
            }
            Answer::NoOffers => {
                ui.painter().rect_filled(rect, corner, quiet);
                headline(ui, rect, "No offers", "0 listed", theme.ground_ink);
            }
        }
    }

    fn corner(&mut self, ui: &mut Ui, rect: Rect) -> f32 {
        let theme = active();
        let area = Rect::from_min_max(
            pos2(rect.right() - 120.0, rect.top() + 4.0),
            pos2(rect.right() - 6.0, rect.top() + 30.0),
        );
        let mut left = area.right();
        let has_results = matches!(self.app.phase, Phase::Done(_));
        let anonymous = self.anonymous_text().filter(|_| has_results);
        kit::rtl(ui, area, 1.0, |ui| {
            if kit::icon(ui, ph::X, 16.0, theme.ground_dim, true)
                .tip("Close (Esc)")
                .clicked()
            {
                self.app.close_requested = true;
            }
            let gear = kit::icon(ui, ph::GEAR, 17.0, theme.ground_dim, true).tip("Settings");
            if gear.clicked() {
                self.app.settings_requested = true;
            }
            let palette = kit::icon(ui, ph::PALETTE, 17.0, theme.ground_dim, true).tip(LOOK_TIP);
            left = palette.rect.left();
            if palette.clicked() {
                self.app.open_look_picker();
            }
            if let Some(text) = anonymous {
                let color = if self.app.config.poesessid.is_some() {
                    WARN
                } else {
                    theme.ground_dim
                };
                let warning = kit::icon(ui, ph::WARNING, 17.0, color, true).tip(text);
                left = warning.rect.left();
                if warning.clicked() {
                    self.app.settings_requested = true;
                }
            }
        });
        left - 8.0
    }

    fn pay_choice(&mut self, ui: &mut Ui, ctx: &egui::Context, head: Rect) -> f32 {
        let theme = active();
        let area = Rect::from_min_max(
            pos2(head.left(), head.top() + 5.0),
            pos2(head.right(), head.top() + 29.0),
        );
        let mut left = area.right();
        let mut pay = self.app.pay_currency.clone();
        let options = PAY_CURRENCIES.map(|(id, label, tip)| (id.to_string(), label, tip));
        let mut width = 0.0;
        for (_, label, _) in PAY_CURRENCIES {
            width += line(ui, label, strong(13.5), theme.ink, f32::INFINITY)
                .size()
                .x
                + 17.0;
        }
        let picker = area.with_min_x(area.right() - width);
        let mut changed = false;
        kit::ltr(ui, picker, 0.0, |ui| {
            changed = kit::choices(ui, &mut pay, options);
        });
        left = left.min(picker.left());
        let label = write(
            ui,
            pos2(left - 8.0, head.top() + HEAD_Y),
            Align2::RIGHT_CENTER,
            "Pay with",
            body(13.5),
            theme.ground_dim,
        );
        if changed {
            self.app.pay_currency = pay;
            self.app.spawn_exchange_query(ctx);
        }
        label.left() - 10.0
    }

    fn item_title(&self, ui: &Ui, head: Rect) {
        let Some(item) = &self.app.item else { return };
        let theme = active();
        let color = title_color(ui, item);
        let name = item
            .name
            .as_deref()
            .or(item.base_type.as_deref())
            .unwrap_or("Unknown item");
        let mid = head.top() + HEAD_Y;
        let galley = line(ui, name, strong(16.0), color, head.width());
        let shown = put(ui, pos2(head.left(), mid), Align2::LEFT_CENTER, galley);
        let base = item.base_type.as_deref().filter(|_| item.name.is_some());
        if let Some(base) = base {
            let left = shown.right() + 8.0;
            if head.right() - left > 30.0 {
                let galley = line(ui, base, body(14.0), theme.ground_dim, head.right() - left);
                put(ui, pos2(left, mid + 0.5), Align2::LEFT_CENTER, galley);
            }
        }
        let full = base.map_or_else(|| name.to_string(), |b| format!("{name}, {b}"));
        let area = Rect::from_center_size(
            pos2(head.center().x, mid),
            vec2(head.width().max(1.0), 20.0),
        );
        ui.interact(area, ui.scope_id().with("item-title"), Sense::hover())
            .tip(full);
    }

    fn estimate(&self, ui: &Ui, side: Rect) {
        let theme = active();
        let at = pos2(side.left(), side.top() + FOOT_Y);
        if self.app.estimate_loading {
            write(
                ui,
                at,
                Align2::LEFT_CENTER,
                "poeprices.info is estimating",
                body(13.5),
                theme.ground_faint,
            );
            return;
        }
        let Some(est) = &self.app.estimate else {
            return;
        };
        let said = write(
            ui,
            at,
            Align2::LEFT_CENTER,
            "poeprices.info says",
            body(13.5),
            theme.ground_dim,
        );
        let range = format!(
            "{} to {} {}",
            fmt_amount(est.min),
            fmt_amount(est.max),
            est.currency
        );
        let shown = write(
            ui,
            pos2(said.right() + 5.0, at.y),
            Align2::LEFT_CENTER,
            &range,
            strong(13.5),
            theme.ground_ink,
        );
        let mut right = shown.right();
        if let Some(c) = est.confidence {
            right = write(
                ui,
                pos2(right + 5.0, at.y),
                Align2::LEFT_CENTER,
                &format!("({c:.0}% sure)"),
                body(13.5),
                theme.ground_dim,
            )
            .right();
        }
        ui.interact(
            said.with_max_x(right),
            ui.scope_id().with("estimate"),
            Sense::hover(),
        )
        .tip("A machine-learning estimate from this item's text, for a second opinion");
    }

    fn stale_warning(&self, ui: &Ui, side: Rect) {
        let text = format!(
            "{} Player offers, often stale. Trust the in-game exchange over these.",
            ph::WARNING
        );
        let shown = write(
            ui,
            pos2(side.left(), side.top() + FOOT_Y),
            Align2::LEFT_CENTER,
            &text,
            body(13.5),
            WARN,
        );
        let why = match &self.app.scout_phase {
            ScoutPhase::Failed(cause) => {
                format!("poe2scout is unavailable, so this is the official exchange. {cause}")
            }
            _ => "poe2scout has no economy data for this, so this is the official exchange."
                .to_string(),
        };
        ui.interact(shown, ui.scope_id().with("stale"), Sense::hover())
            .tip(why);
    }

    fn tiles(&mut self, ui: &Ui, side: Rect, asks: &[Ask], median: Option<(f64, &str)>) {
        const GAP: f32 = 3.0;
        let theme = active();
        let width = (side.width() - GAP * (SLOTS - 1) as f32) / SLOTS as f32;
        let slot = |i: usize| {
            Rect::from_min_size(
                pos2(side.left() + i as f32 * (width + GAP), side.top() + TILES_Y),
                vec2(width, TILES_H),
            )
        };
        let quiet = mix(theme.header_bg, theme.ground_ink, 0.07);
        let first = self.app.pager().is_none_or(|p| p.page == 0);
        let open = self.open_drawer() == Drawer::Listings && first;
        for (i, ask) in asks.iter().take(SLOTS).enumerate() {
            let rect = slot(i);
            let response = ui
                .interact(rect, ui.scope_id().with(("tile", i)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let lit = response.hovered() || (open && self.app.looks.strip.focused_listing == i);
            let fill = if lit {
                mix(theme.header_bg, theme.ground_ink, 0.24)
            } else {
                quiet
            };
            ui.painter().rect_filled(rect, 3.0, fill);
            let ink = if ask.presence == Presence::Offline {
                theme.ground_dim
            } else {
                theme.ground_ink
            };
            let amount = fit(ui, &ask.price_text(), 22.0, width - 4.0, ink);
            put(
                ui,
                pos2(rect.center().x, rect.top() + 14.0),
                Align2::CENTER_CENTER,
                amount,
            );
            let spot = pos2(rect.center().x, rect.top() + 36.0);
            coins::paint(ui.painter(), spot, 22.0, &ask.unit);
            let mark = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 3.0), rect.max);
            ui.painter().rect_filled(
                mark,
                CornerRadius {
                    sw: 3,
                    se: 3,
                    ..CornerRadius::ZERO
                },
                ask.presence_color(),
            );
            if let Some(state) = ask.states.first() {
                let corner = rect.right_top();
                ui.painter().add(egui::Shape::convex_polygon(
                    vec![corner + vec2(-10.0, 0.0), corner, corner + vec2(0.0, 10.0)],
                    state.color(),
                    Stroke::NONE,
                ));
            }
            let response = response.tip(ask.summary());
            if response.clicked() {
                self.app.looks.strip.drawer = if open && self.app.looks.strip.focused_listing == i {
                    Drawer::Closed
                } else {
                    Drawer::Listings
                };
                self.app.looks.strip.focused_listing = i;
                self.app.turn_to(0, ui.ctx());
            }
        }
        for i in asks.len()..SLOTS {
            ui.painter().rect_stroke(
                slot(i).shrink(0.5),
                3.0,
                Stroke::new(1.0_f32, quiet),
                egui::StrokeKind::Middle,
            );
        }
        if let Some((amount, unit)) = median {
            if let Some(x) = median_x(asks, amount, unit, slot, GAP) {
                let top = side.top() + TILES_Y;
                ui.painter().vline(
                    x,
                    (top - 4.0)..=(top + TILES_H + 2.0),
                    Stroke::new(3.0_f32, theme.accent_gold),
                );
            }
        }
    }

    fn scout_range(&self, ui: &Ui, side: Rect, price: &ScoutPrice) {
        let theme = active();
        let y = side.top() + TILES_Y + 10.0;
        match (price.low, price.high) {
            (Some(lo), Some(hi)) if hi > lo => {
                let label = |x: f32, anchor, amount: f64, word: &str| {
                    let text = format!("{word} {} ex", fmt_amount(amount));
                    write(
                        ui,
                        pos2(x, y + 20.0),
                        anchor,
                        &text,
                        body(13.5),
                        theme.ground_dim,
                    )
                };
                let track =
                    Rect::from_min_max(pos2(side.left(), y - 4.0), pos2(side.right(), y + 4.0));
                ui.painter()
                    .rect_filled(track, 4.0, mix(theme.header_bg, theme.ground_ink, 0.18));
                let t = ((price.value - lo) / (hi - lo)).clamp(0.0, 1.0) as f32;
                let x = egui::lerp((track.left() + 3.0)..=(track.right() - 3.0), t);
                ui.painter().rect_filled(
                    Rect::from_center_size(pos2(x, y), vec2(6.0, 20.0)),
                    2.0,
                    theme.accent_gold,
                );
                label(track.left(), Align2::LEFT_CENTER, lo, "overall value");
                label(track.right(), Align2::RIGHT_CENTER, hi, "high");
            }
            _ => {
                write(
                    ui,
                    pos2(side.left(), y + 8.0),
                    Align2::LEFT_CENTER,
                    "No recent price range for this one.",
                    body(14.0),
                    theme.ground_dim,
                );
            }
        }

        let mut facts = Vec::new();
        if let Some(worth) = self.app.stack_worth(price) {
            facts.push(format!("your {worth}"));
        }
        if let Some(rate) = price.divine_price {
            facts.push(format!("1 divine = {} ex", fmt_amount(rate)));
        }
        if let Some(volume) = price.volume {
            facts.push(format!("about {} traded", fmt_amount(volume)));
        }
        let mut source = String::from(price.source());
        if let Some(secs) = self.app.last_query_at.map(|t| t.elapsed().as_secs()) {
            source.push_str(", ");
            source.push_str(&fmt_ago(secs));
        }
        facts.push(source);
        let foot = pos2(side.left(), side.top() + FOOT_Y);
        let galley = line(
            ui,
            &facts.join("   "),
            body(13.5),
            theme.ground_dim,
            side.width(),
        );
        put(ui, foot, Align2::LEFT_CENTER, galley);
        let area = Rect::from_min_max(pos2(side.left(), side.top() + TILES_Y), side.right_bottom());
        let mut tip = format!("Price from the {}", price.source());
        if let Some(as_of) = &price.as_of {
            tip = format!("{tip}, latest sample {as_of}");
        }
        ui.interact(area, ui.scope_id().with("scout"), Sense::hover())
            .tip(tip);
    }
}

fn fmt_ago(secs: u64) -> String {
    if secs < 60 {
        format!("{secs} s ago")
    } else {
        format!("{} m ago", secs / 60)
    }
}

fn median_x(
    asks: &[Ask],
    amount: f64,
    unit: &str,
    slot: impl Fn(usize) -> Rect,
    gap: f32,
) -> Option<f32> {
    let next = asks
        .iter()
        .position(|a| a.unit == unit && a.amount.is_some_and(|v| v >= amount))?;
    let exact = asks[next].amount == Some(amount);
    let run = asks[next..]
        .iter()
        .take_while(|a| a.unit == unit && a.amount == Some(amount))
        .count();
    Some(if exact {
        egui::lerp(slot(next).left()..=slot(next + run - 1).right(), 0.5)
    } else {
        slot(next).left() - gap / 2.0
    })
}

fn fit(ui: &Ui, text: &str, size: f32, width: f32, color: Color32) -> std::sync::Arc<egui::Galley> {
    let mut size = size;
    loop {
        let galley = line(ui, text, numerals(size), color, f32::INFINITY);
        if galley.size().x <= width || size <= 9.0 {
            return galley;
        }
        size -= 1.0;
    }
}

fn figure(ui: &Ui, slab: Rect, price: &Price, ink: Color32) {
    const BASE_Y: f32 = 62.0;
    let theme = active();
    let whole = slab.shrink2(vec2(PAD, 0.0));
    let mut inner = whole;
    if let Some(worth) = &price.worth {
        let c = pos2(inner.left() + 19.0, slab.top() + 37.0);
        ui.painter().circle_filled(c, 22.0, theme.ground);
        coins::paint(ui.painter(), c, 36.0, &price.unit);
        inner.min.x += 48.0;
        let edge = if price.firm { 0.0 } else { 3.0 };
        let band = Rect::from_min_max(pos2(slab.left(), slab.bottom() - 25.0), slab.max)
            .shrink2(vec2(edge, edge * 0.5))
            .translate(vec2(0.0, -edge * 0.5));
        ui.painter().rect_filled(band, 0.0, theme.ground);
        coins::figures(
            ui.painter(),
            pos2(whole.left(), band.center().y),
            egui::Align::Min,
            whole.width(),
            strong,
            theme.ground_ink,
            worth,
        );
    }
    let unit = line(ui, &price.unit, strong(18.0), ink, 74.0);
    let room = inner.width() - unit.size().x - 6.0;
    let amount = fit(ui, &fmt_amount(price.amount), 72.0, room, ink);
    let size = amount.job.sections[0].format.font_id.clone();
    let left = inner.left() - amount.mesh_bounds.left();
    let top = slab.top() + BASE_Y - baseline(ui, size);
    let shown = put(ui, pos2(left, top), Align2::LEFT_TOP, amount);
    let cut = unit.elided;
    let unit = put(
        ui,
        pos2(
            shown.right() + 6.0,
            slab.top() + BASE_Y - baseline(ui, strong(18.0)),
        ),
        Align2::LEFT_TOP,
        unit,
    );
    if cut {
        ui.interact(unit, Id::unique("headline-unit"), Sense::hover())
            .tip(&price.unit);
    }
    let note = line(ui, &price.note, body(14.0), ink, whole.width());
    put(
        ui,
        pos2(whole.left(), slab.top() + 80.0),
        Align2::LEFT_CENTER,
        note,
    );
}

fn headline(ui: &Ui, slab: Rect, word: &str, note: &str, color: Color32) {
    let theme = active();
    write(
        ui,
        pos2(slab.left() + PAD, slab.top() + 42.0),
        Align2::LEFT_CENTER,
        word,
        numerals(34.0),
        color,
    );
    write(
        ui,
        pos2(slab.left() + PAD, slab.top() + 70.0),
        Align2::LEFT_CENTER,
        note,
        body(14.0),
        theme.ground_dim,
    );
}

pub(super) fn key_caps(ui: &Ui, area: Rect, binding: &str) {
    let theme = active();
    let caps: Vec<_> = binding
        .split('+')
        .map(|k| {
            let label = line(ui, k.trim(), strong(20.0), theme.ground_ink, f32::INFINITY);
            let width = (label.size().x + 20.0).max(40.0);
            (label, width)
        })
        .collect();
    let gap = 6.0;
    let total: f32 = caps.iter().map(|(_, w)| w + gap).sum::<f32>() - gap;
    let mut x = area.center().x - total / 2.0;
    for (label, width) in caps {
        let cap = Rect::from_min_size(pos2(x, area.center().y - 20.0), vec2(width, 40.0));
        ui.painter()
            .rect_filled(cap, 6.0, mix(theme.header_bg, theme.ground_ink, 0.32));
        let top = cap.with_max_y(cap.bottom() - 5.0);
        ui.painter()
            .rect_filled(top, 6.0, mix(theme.header_bg, theme.ground_ink, 0.18));
        put(ui, top.center(), Align2::CENTER_CENTER, label);
        x += width + gap;
    }
}

fn hatch(ui: &Ui, rect: Rect, color: Color32) {
    let painter = ui.painter().with_clip_rect(rect);
    let mut x = rect.left() - rect.height();
    while x < rect.right() {
        painter.line_segment(
            [pos2(x, rect.bottom()), pos2(x + rect.height(), rect.top())],
            Stroke::new(8.0_f32, color),
        );
        x += 24.0;
    }
}

fn sweep(ui: &Ui, slab: Rect) {
    let t = (ui.input(|i| i.time) / 1.1).fract() as f32;
    let painter = ui.painter().with_clip_rect(slab);
    let width = slab.width() * 0.4;
    let left = egui::lerp((slab.left() - width)..=slab.right(), t);
    painter.rect_filled(
        Rect::from_min_size(pos2(left, slab.bottom() - 3.0), vec2(width, 3.0)),
        0.0,
        active().ground_ink,
    );
    ui.ctx().request_repaint();
}

fn skeleton(ui: &Ui, side: Rect) {
    const GAP: f32 = 3.0;
    let theme = active();
    let width = (side.width() - GAP * (SLOTS - 1) as f32) / SLOTS as f32;
    let t = (ui.input(|i| i.time) / 1.1).fract() as f32;
    for i in 0..SLOTS {
        let rect = Rect::from_min_size(
            pos2(side.left() + i as f32 * (width + GAP), side.top() + TILES_Y),
            vec2(width, TILES_H),
        );
        let phase = (t - i as f32 / SLOTS as f32).rem_euclid(1.0);
        let glow = (1.0 - phase * 3.0).max(0.0) * 0.12;
        ui.painter().rect_filled(
            rect,
            3.0,
            mix(theme.header_bg, theme.ground_ink, 0.06 + glow),
        );
    }
}

fn title(ui: &Ui, head: Rect, text: &str, color: Color32) {
    let galley = line(ui, text, strong(16.0), color, head.width());
    put(
        ui,
        pos2(head.left(), head.top() + HEAD_Y),
        Align2::LEFT_CENTER,
        galley,
    );
}

fn prose(ui: &Ui, side: Rect, text: &str) -> Rect {
    let theme = active();
    let mut job =
        egui::text::LayoutJob::simple(text.to_string(), body(14.5), theme.ground_dim, side.width());
    job.wrap.max_rows = 2;
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    put(
        ui,
        pos2(side.left(), side.top() + 32.0),
        Align2::LEFT_TOP,
        galley,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(amount: f64, unit: &str) -> Ask {
        Ask::new(Some(amount), unit)
    }

    fn slot(i: usize) -> Rect {
        Rect::from_min_size(pos2(i as f32 * 10.0, 0.0), vec2(8.0, 8.0))
    }

    #[test]
    fn median_marker_sits_between_or_on_its_tiles() {
        let asks = [
            ask(12.0, "exalted"),
            ask(18.0, "exalted"),
            ask(1.0, "divine"),
            ask(20.0, "exalted"),
            ask(20.0, "exalted"),
        ];
        assert_eq!(median_x(&asks, 19.0, "exalted", slot, 2.0), Some(29.0));
        assert_eq!(median_x(&asks, 12.0, "exalted", slot, 2.0), Some(4.0));
        assert_eq!(median_x(&asks, 20.0, "exalted", slot, 2.0), Some(39.0));
        assert_eq!(median_x(&asks, 5.0, "chaos", slot, 2.0), None);
    }
}
