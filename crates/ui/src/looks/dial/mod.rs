mod exchange;
mod figures;
mod filters;
mod gauge;
mod item_card;
mod kit;
mod listings;
mod rolls;
mod settings;
mod theme;
mod toast;

use std::sync::Arc;
use std::time::Instant;

use egui::{pos2, vec2, Align2, Color32, Context, CursorIcon, Id, Rect, Sense, Stroke, Ui};
use egui_phosphor::regular as ph;
use parser::Item;
use trade_api::PriceCheck;

use crate::looks::common::dropdown;
use crate::looks::{surface_area, Design, SurfaceFrame, LOOK_TIP};
use crate::model::{fmt_amount, Phase, PriceMode, View};
use crate::pages::{self, Pager, UNPRICED_PAGE};
use crate::{CopyStatus, QuickModeApp, Surface, FILTER_DEBOUNCE};

use figures::{bound_of, figure, fmt_count};
use gauge::{coarse, parked, Dial, Scale, Side};
use kit::{
    block, bold, fit, icon_key, line, picker, picker_key, put, regular, tip, word_key, Opens,
};
use listings::{offer, short_unit, Market, Offer, Pressed};
use rolls::Rolls;
use theme::{ink, Theme, BAD, WARN};

pub(crate) const POPUP_WIDTH: u32 = 1024;
pub(crate) const SETTINGS_WIDTH: u32 = 760;
pub(crate) const TOAST_WIDTH: u32 = 330;

const OVERHANG: f32 = 7.0;
const HEIGHT: f32 = 338.0;
const DIAL_X: f32 = 538.0;
const ROWS: usize = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Filters,
    Limits,
    Item,
    Text,
}

struct Kept {
    item: Item,
    rolls: Rolls,
}

pub(super) struct Plan {
    dial: Dial,
    left_edge: f32,
    right_edge: f32,
    head_y: f32,
    foot_y: f32,
    rows_top: f32,
    row_h: f32,
}

impl Plan {
    fn new(full: Rect) -> Plan {
        let c = pos2(full.left() + DIAL_X, full.center().y);
        let row_h = 24.0;
        Plan {
            dial: Dial { c, r: HEIGHT / 2.0 },
            left_edge: full.left() + 20.0,
            right_edge: full.right() - 14.0,
            head_y: full.top() + 31.0,
            foot_y: full.bottom() - 27.0,
            rows_top: c.y - row_h * ROWS as f32 / 2.0,
            row_h,
        }
    }

    fn left_reach(&self, y: f32) -> f32 {
        self.dial.c.x - self.dial.reach(y, 16.0)
    }

    fn right_start(&self, y: f32) -> f32 {
        self.dial.c.x + self.dial.reach(y, 24.0)
    }

    fn right_row(&self, y: f32) -> Rect {
        Rect::from_min_max(
            pos2(self.right_start(y), y - self.row_h / 2.0),
            pos2(self.right_edge, y + self.row_h / 2.0),
        )
    }

    fn left_head(&self) -> Rect {
        let (top, bottom) = (self.head_y - 19.0, self.head_y + 19.0);
        let right = self.left_reach(bottom);
        Rect::from_min_max(pos2(self.left_edge, top), pos2(right, bottom))
    }

    fn left_middle(&self) -> f32 {
        self.left_edge + 162.0
    }

    fn left_rows(&self) -> Rect {
        let size = vec2(
            self.dial.c.x - self.left_edge + 12.0,
            self.row_h * ROWS as f32,
        );
        Rect::from_min_size(pos2(self.left_edge - 12.0, self.rows_top), size)
    }

    fn left_row(&self, n: usize) -> Rect {
        self.left_span(n as f32 * self.row_h, self.row_h)
    }

    fn left_span(&self, from: f32, height: f32) -> Rect {
        let (top, bottom) = (self.rows_top + from, self.rows_top + from + height);
        let right = self
            .left_reach(top + 12.0)
            .min(self.left_reach(bottom - 12.0));
        Rect::from_min_max(pos2(self.left_edge, top), pos2(right, bottom))
    }

    fn shows(&self, rect: Rect) -> bool {
        let area = self.left_rows();
        rect.top() > area.top() - 1.0 && rect.bottom() < area.bottom() + 1.0
    }

    fn scroll(&self, ui: &Ui, key: &str, rows: usize) -> f32 {
        let px = self.scroll_px(ui, key, rows as f32 * self.row_h);
        (px / self.row_h).round() * self.row_h
    }

    fn scroll_px(&self, ui: &Ui, key: &str, content: f32) -> f32 {
        let area = self.left_rows();
        let hidden = (content - area.height()).max(0.0);
        let id = Id::unique(("scroll", key));
        let mut px = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
        if hidden > 0.0 && ui.rect_contains_pointer(area) {
            px -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        px = px.clamp(0.0, hidden);
        ui.data_mut(|d| d.insert_temp(id, px));
        if hidden > 0.0 {
            let ink = ink();
            let rail = Rect::from_min_size(
                pos2(self.left_edge - 9.0, area.top()),
                vec2(3.0, area.height()),
            );
            let share = area.height() / content;
            let grip = Rect::from_min_size(
                pos2(rail.left(), rail.top() + px * share),
                vec2(3.0, rail.height() * share),
            );
            ui.painter().rect_filled(rail, 1.5, ink.faint);
            ui.painter().rect_filled(grip, 1.5, ink.accent);
        }
        px
    }
}

#[derive(Default)]
struct Outcome {
    pressed: Pressed,
    open_url: Option<String>,
    search: bool,
    page: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum FilterTab {
    #[default]
    General,
    Misc,
}

#[derive(Default)]
pub(super) struct State {
    filter_tab: FilterTab,
}

type Screens<'a> = super::Screens<'a, Theme>;

pub(super) const DESIGN: Design = Design {
    id: "dial",
    name: "Dial",
    line: "Every listing on one price dial. For judging the market by eye.",
    picture: include_bytes!("picture.png"),
    style: kit::configure_style,
    width: |_, surface| match surface {
        Surface::Popup => POPUP_WIDTH,
        Surface::Settings => SETTINGS_WIDTH,
        Surface::Toast => TOAST_WIDTH,
    },
    show,
    resting_height: None,
};

fn show(app: &mut QuickModeApp, ctx: &Context, surface: Surface, width: f32) -> SurfaceFrame {
    let theme = Theme::from_config(&app.config.theme);
    let mut screens = Screens { app, theme };
    let area = surface_area().show(ctx, |ui| {
        let (fill, frame) = (theme.overlay_fill, theme.overlay_stroke);
        kit::surface(ui, width, fill, frame, |ui| screens.draw(surface, ui));
    });
    SurfaceFrame::of(&area.response)
}

impl Screens<'_> {
    fn draw(&mut self, surface: Surface, ui: &mut Ui) {
        match surface {
            Surface::Popup => self.content(ui),
            Surface::Settings => self.settings_content(ui),
            Surface::Toast => self.toast_content(ui),
        }
    }
}

impl Screens<'_> {
    fn content(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        theme::set_active(self.theme);
        kit::set_overhang(ui, OVERHANG, 0.0);
        let size = vec2(POPUP_WIDTH as f32, HEIGHT);
        let (full, _) = ui.allocate_exact_size(size, Sense::hover());
        let plan = Plan::new(full);
        plan.dial.paint_body(ui.painter());
        self.surface_keys(ui, &plan, &ctx);
        self.kept(ui);

        let mut out = Outcome::default();
        if self.app.hint.is_some() || self.app.item.is_none() {
            self.waiting(ui, &plan, &ctx);
        } else if self.app.mode == PriceMode::Exchange {
            self.exchange_content(ui, &plan, &ctx, &mut out);
        } else {
            self.item_content(ui, &plan, &ctx, &mut out);
        }

        if let Some(label) = out.pressed.copied {
            self.app.copy_status = Some(CopyStatus::Sent(label));
        }
        if let Some(url) = out.open_url {
            match platform::open_url(&url) {
                // Hide the popup so the browser comes forward over our overlay.
                Ok(()) => self.app.close_requested = true,
                Err(e) => tracing::warn!(error = %e, "xdg-open failed"),
            }
        }
        if let Some(token) = out.pressed.teleport {
            self.app.spawn_teleport(token, &ctx);
            // Hide immediately so the overlay is gone the moment you click — the
            // teleport itself runs in the background. If it fails, the result
            // handler re-opens the popup with the error.
            self.app.close_requested = true;
        }
    }

    fn surface_keys(&mut self, ui: &Ui, plan: &Plan, ctx: &egui::Context) {
        let mut x = plan.right_edge - 12.0;
        let close = icon_key(ui, pos2(x, plan.head_y - 4.0), ph::X, "close", false);
        tip(ui, &close, "Close (Esc, or click outside)");
        self.app.close_requested |= close.clicked();
        x -= 28.0;
        let gear = icon_key(ui, pos2(x, plan.head_y - 4.0), ph::GEAR, "settings", false);
        tip(ui, &gear, "Settings");
        self.app.settings_requested |= gear.clicked();
        x -= 28.0;
        let palette = icon_key(ui, pos2(x, plan.head_y - 4.0), ph::PALETTE, "look", false);
        tip(ui, &palette, LOOK_TIP);
        if palette.clicked() {
            self.app.open_look_picker();
        }
        x -= 16.0;
        self.league_selector(ui, pos2(x, plan.head_y - 4.0), ctx);
    }

    fn item_content(&mut self, ui: &mut Ui, plan: &Plan, ctx: &egui::Context, out: &mut Outcome) {
        let first: Vec<Offer> = match &self.app.phase {
            Phase::Done(pc) => pc.cheapest(ROWS).into_iter().map(offer).collect(),
            _ => Vec::new(),
        };
        let median = match &self.app.phase {
            Phase::Done(pc) => pc.median_price(),
            _ => None,
        };
        let unit = median.as_ref().map_or("", |m| m.currency.as_str());
        let same_unit = first
            .iter()
            .filter_map(|o| o.price.as_ref())
            .filter(|p| p.1 == unit)
            .map(|p| p.0);
        let scale = median
            .as_ref()
            .and_then(|m| Scale::around(m.amount, same_unit.clone()));
        let on_first = self.app.pager().is_none_or(|p| p.page == 0);
        let shown = self.app.shown_listings();
        let offers: Vec<Offer> = shown.iter().map(|e| offer(e)).collect();
        let open = settle(ui, self.app.query_gen, !first.is_empty());
        if let (Some(scale), false) = (scale, on_first) {
            for amount in same_unit.clone() {
                let angle = scale.angle(amount) * open;
                plan.dial
                    .paint_mark(ui.painter(), Side::Right, angle, false);
            }
        }
        let market = Market {
            offers: &offers,
            unit,
            scale,
            open,
            first: on_first,
        };
        let over = market.show(ui, plan, &mut out.pressed);

        let editing = ui.memory(|m| m.focused().is_some()) || egui::Popup::is_any_open(ui.ctx());
        let theirs = over
            .filter(|_| !editing && !ui.input(|i| i.pointer.any_down()))
            .map(|i| (i, item_card::item_preview(&shown[i].item)));
        if let Some((i, item)) = &theirs {
            item_card::listing_page(ui, plan, item, &offers[*i]);
        } else {
            self.left_wing(ui, plan, ctx);
        }

        let waiting = self.app.client.retry_in();
        match &self.app.phase {
            _ if self.app.awaiting_copy => {
                plan.dial.paint_sweep(ui);
                say(ui, plan, "Reading item", "");
            }
            Phase::Loading | Phase::Failed(_) if waiting.is_some() => {
                self.countdown(ui, plan);
                self.estimate(ui, &plan.dial, 95.0);
            }
            Phase::Loading => {
                plan.dial.paint_sweep(ui);
                say(ui, plan, "Searching", &self.app.config.league);
                self.estimate(ui, &plan.dial, 83.0);
            }
            Phase::Failed(_) => {
                plan.dial.paint_flag(ui, "NO READING", BAD);
                self.estimate(ui, &plan.dial, 83.0);
            }
            Phase::Idle => say(ui, plan, "Waiting", ""),
            Phase::Done(pc) => {
                if let (Some(m), Some(scale)) = (&median, scale) {
                    let reading = Reading {
                        median: m.amount,
                        unit: &m.currency,
                        count: pc.median_count(),
                        scale,
                    };
                    self.reading(ui, plan, pc, &reading);
                } else {
                    let flag = if pc.total > 0 {
                        "NO PRICES"
                    } else {
                        "NOTHING LISTED"
                    };
                    plan.dial.paint_flag(ui, flag, WARN);
                    self.estimate(ui, &plan.dial, 83.0);
                }
            }
        }
        if let (Phase::Done(_), Some(m), Some(scale)) = (&self.app.phase, &median, scale) {
            let unit = m.currency.clone();
            if filters::can_limit_in(&unit) {
                self.limit_handles(ui, plan, &scale, &unit);
            }
        }
        out.search |= self.tap(ui, plan);
        self.right_message(ui, plan, out);
        self.right_foot(ui, plan, out);

        let due = self.app.filter_changed_at + FILTER_DEBOUNCE;
        let debounced = self.app.filter_dirty
            && Instant::now() >= due
            && !matches!(self.app.phase, Phase::Loading);
        if out.search || debounced {
            self.app.rerun_query(ctx);
        } else if self.app.filter_dirty {
            self.app.wake_at(ctx, due);
        }
        if let Some(page) = out.page {
            self.app.turn_to(page, ctx);
        }
    }

    fn left_wing(&mut self, ui: &mut Ui, plan: &Plan, ctx: &egui::Context) {
        if let Some(item) = &self.app.item {
            item_card::item_head(ui, plan, item, self.app.icon_url.as_deref());
        }
        match self.page(ui) {
            Page::Filters => self.filters_page(ui, plan),
            Page::Limits => self.limits_page(ui, plan),
            Page::Item => {
                if let Some(item) = &self.app.item {
                    item_card::item_page(ui, plan, item);
                }
            }
            Page::Text => self.text_page(ui, plan, ctx),
        }
        let limits = match self.limits_set() {
            0 => "Limits".to_string(),
            n => format!("Limits {n}"),
        };
        let pages: &[(Page, &str)] = match self.app.mode {
            PriceMode::Item => &[
                (Page::Filters, "Filters"),
                (Page::Limits, &limits),
                (Page::Item, "Item"),
                (Page::Text, "Text"),
            ],
            PriceMode::Exchange => &[
                (Page::Filters, "Price"),
                (Page::Item, "Item"),
                (Page::Text, "Text"),
            ],
        };
        self.page_keys(ui, plan, pages);
    }

    fn page(&self, ui: &Ui) -> Page {
        let sheet = ui.data(|d| d.get_temp::<bool>(Id::unique("item-sheet")));
        match (self.app.view, self.app.looks.dial.filter_tab) {
            (View::Text, _) => Page::Text,
            _ if sheet == Some(true) => Page::Item,
            (_, FilterTab::Misc) => Page::Limits,
            (_, FilterTab::General) => Page::Filters,
        }
    }

    fn turn_to(&mut self, ui: &Ui, page: Page) {
        self.app.view = match page {
            Page::Text => View::Text,
            _ => View::Item,
        };
        self.app.looks.dial.filter_tab = match page {
            Page::Limits => FilterTab::Misc,
            _ => FilterTab::General,
        };
        let sheet = page == Page::Item;
        ui.data_mut(|d| d.insert_temp(Id::unique("item-sheet"), sheet));
    }

    fn kept(&mut self, ui: &Ui) -> Option<Arc<Kept>> {
        let id = Id::unique("kept");
        let item = self.app.item.as_ref()?;
        let kept = ui.data(|d| d.get_temp::<Arc<Kept>>(id));
        if let Some(kept) = kept.filter(|k| k.item == *item) {
            return Some(kept);
        }
        let kept = Arc::new(Kept {
            item: item.clone(),
            rolls: Rolls::read(item, self.app.client.stats(), &self.app.filters),
        });
        ui.data_mut(|d| {
            d.insert_temp(id, Arc::clone(&kept));
            d.remove::<Id>(Id::unique("editing"));
            d.remove::<f32>(Id::unique(("scroll", "filters")));
            d.remove::<f32>(Id::unique(("scroll", "item")));
        });
        if self.app.view != View::Text {
            self.turn_to(ui, Page::Filters);
        }
        Some(kept)
    }

    fn page_keys(&mut self, ui: &Ui, plan: &Plan, pages: &[(Page, &str)]) {
        let mut x = plan.left_edge - 7.0;
        let current = self.page(ui);
        for (page, word) in pages {
            let at = pos2(x, plan.foot_y);
            let on = current == *page;
            let id = ("page", *page as u8);
            let key = word_key(ui, Align2::LEFT_CENTER, at, *word, id, on);
            if key.clicked() {
                self.turn_to(ui, *page);
            }
            x = key.rect.right() + 4.0;
        }
    }

    fn text_page(&mut self, ui: &mut Ui, plan: &Plan, ctx: &egui::Context) {
        let ink = ink();
        let top = plan.rows_top;
        let narrow = plan.left_reach(plan.dial.c.y) - 2.0;
        let rect = Rect::from_min_max(
            pos2(plan.left_edge - 4.0, top + 2.0),
            pos2(narrow, top + plan.row_h * 8.6),
        );
        ui.painter().rect_filled(rect, 6.0, ink.dial);
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(6.0)));
        egui::ScrollArea::vertical()
            .scroll_source(dropdown::NO_DRAG)
            .auto_shrink(false)
            .show(&mut inside, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.app.item_text)
                        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(4, 2)))
                        .desired_rows(10)
                        .desired_width(f32::INFINITY)
                        .text_color(ink.mark)
                        .font(egui::FontId::monospace(11.5)),
                );
            });
        let at = pos2(plan.left_edge - 4.0, rect.bottom() + 17.0);
        let price = format!("{} Price this text", ph::COINS);
        let key = kit::plate_key(ui, Align2::LEFT_CENTER, at, price, "price-text");
        tip(ui, &key, "Read the text above as an item and search for it");
        if key.clicked() && !self.app.item_text.trim().is_empty() {
            self.app.hint = None;
            self.turn_to(ui, Page::Filters);
            self.app.start_price_check(ctx);
        }
        let at = pos2(key.rect.right() + 8.0, at.y);
        let read = format!("{} Read clipboard", ph::CLIPBOARD_TEXT);
        let key = kit::plate_key(ui, Align2::LEFT_CENTER, at, read, "read-clipboard");
        tip(ui, &key, "Price whatever item text is on the clipboard");
        if key.clicked() {
            self.app.read_clipboard(ctx);
        }
    }

    fn reading(&self, ui: &Ui, plan: &Plan, pc: &PriceCheck, r: &Reading<'_>) {
        let ink = ink();
        let dial = &plan.dial;
        dial.paint_scale(ui, &r.scale, Side::Right);
        dial.paint_pointer(ui.painter(), Side::Right);
        let small = regular(13.0);
        let listed = format!("{} listed", fmt_count(pc.total as f64));
        dial.paint_words(ui, -99.0, &listed, small.clone(), ink.dim);
        let median = match r.count {
            1 => "only price".to_string(),
            n => format!("median of first {n}"),
        };
        dial.paint_words(ui, -78.0, &median, small.clone(), ink.mark);
        dial.paint_figure(ui, -21.0, &figure(r.median), 92.0);
        dial.paint_unit(ui, r.unit);
        dial.paint_worth(ui, &self.app.equivalents(r.unit, r.median));
        self.estimate(ui, dial, 83.0);
        if let Some(est) = &self.app.estimate {
            if est.currency == r.unit && est.max > 0.0 {
                let (lo, hi) = (r.scale.angle(est.min), r.scale.angle(est.max));
                if hi > lo {
                    dial.paint_guess(ui.painter(), lo, hi);
                }
            }
        }
    }

    fn estimate(&self, ui: &Ui, dial: &Dial, y: f32) {
        let ink = ink();
        let small = regular(13.0);
        if self.app.estimate_loading {
            dial.paint_words(ui, y + 1.0, "asking poeprices\u{2026}", small, ink.dim);
        } else if let Some(est) = &self.app.estimate {
            let unit = short_unit(&est.currency);
            let says = format!(
                "poeprices {}\u{2013}{} {unit}",
                fmt_amount(est.min),
                fmt_amount(est.max)
            );
            dial.paint_words(ui, y, &says, bold(13.0), ink.guess);
            if let Some(sure) = est.confidence.filter(|_| y < 90.0) {
                let sure = format!("{sure:.0}% confident");
                dial.paint_words(ui, y + 15.0, &sure, small, ink.dim);
            }
        }
    }

    fn countdown(&self, ui: &Ui, plan: &Plan) {
        let Some(wait) = self.app.client.retry_in() else {
            return;
        };
        let ink = ink();
        let secs = (wait.as_millis() as u64).div_ceil(1000);
        let dial = &plan.dial;
        dial.paint_countdown(ui.painter(), secs);
        dial.paint_words(ui, -78.0, "rate limited", regular(13.0), WARN);
        dial.paint_figure(ui, -21.0, &secs.to_string(), 92.0);
        dial.paint_figure(ui, 41.0, "seconds", 21.0);
        let then = self.app.if_queued("the next search", "you can search");
        dial.paint_words(ui, 76.0, &format!("until {then}"), regular(13.0), ink.dim);
    }

    fn limit_handles(&mut self, ui: &Ui, plan: &Plan, scale: &Scale, unit: &str) {
        let ink = ink();
        let dial = &plan.dial;
        let mut changed = None;
        let here = self.app.price_filter.currency == unit;
        for (up, word) in [(false, "min"), (true, "max")] {
            let filter = &mut self.app.price_filter;
            let text = if up { &mut filter.max } else { &mut filter.min };
            let set = bound_of(text);
            let angle = match set {
                Some(v) if here => scale.angle(v),
                _ => parked(up),
            };
            let at = dial.at(Side::Left, angle, dial.r - gauge::RING / 2.0);
            let hit = Rect::from_center_size(at, vec2(24.0, 24.0));
            let resp = ui
                .interact(hit, Id::unique(("limit", word)), Sense::drag())
                .on_hover_and_drag_cursor(CursorIcon::Grab);
            if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.dragged()) {
                let a = dial.angle_of(p);
                let off = if up {
                    a > scale.angle(f64::MAX) + 0.08
                } else {
                    a < scale.angle(0.0) - 0.08
                };
                let next = if off {
                    String::new()
                } else {
                    fmt_amount(coarse(scale.value(a)))
                };
                if *text != next {
                    *text = next;
                    changed = Some(up);
                }
            }
            let hot = resp.hovered() || resp.dragged();
            let label = match (set, up) {
                (None, _) => word.to_string(),
                (Some(v), _) => format!("{word} {}", fmt_amount(v)),
            };
            let live = set.is_some();
            let p = ui.painter();
            let r = if hot { 8.0 } else { 6.5 };
            let fill = if live { ink.accent } else { ink.dial };
            p.circle(at, r, fill, Stroke::new(2.0_f32, ink.mark));
            let color = if live || hot { ink.mark } else { ink.dim };
            let inner = dial.at(Side::Left, angle, dial.face() - 12.0);
            let anchor = if angle.abs() > 1.0 {
                Align2::CENTER_CENTER
            } else {
                Align2::LEFT_CENTER
            };
            let nudge = if anchor == Align2::CENTER_CENTER {
                vec2(4.0, if up { 5.0 } else { -5.0 })
            } else {
                vec2(4.0, 0.0)
            };
            let words = line(ui, label, regular(12.5), color);
            put(p, anchor, inner + nudge, words);
            tip(
                ui,
                &resp,
                format!("Drag round the dial to set a {word}imum price in {unit}"),
            );
        }
        if let (Some(up), false) = (changed, here) {
            let filter = &mut self.app.price_filter;
            filter.currency = unit.to_string();
            // The other limit was in another currency, so it would mean a different price now.
            let other = if up { &mut filter.min } else { &mut filter.max };
            other.clear();
        }
        self.mark_changed(changed.is_some());
    }

    fn tap(&self, ui: &Ui, plan: &Plan) -> bool {
        let ink = ink();
        let dial = &plan.dial;
        let hit = Rect::from_center_size(dial.c, vec2(196.0, 252.0));
        let resp = ui
            .interact(hit, Id::unique("tap"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let at = dial.c + vec2(0.0, 115.0);
        let (words, color) = if self.app.filter_dirty {
            ("search", ink.accent)
        } else if resp.hovered() {
            ("search", ink.mark)
        } else {
            ("", ink.dim)
        };
        let icon = line(ui, ph::ARROW_CLOCKWISE, regular(16.0), color);
        let words = line(ui, words, bold(13.0), color);
        let w = icon.size().x
            + if words.is_empty() {
                0.0
            } else {
                5.0 + words.size().x
            };
        let left = at.x - w / 2.0;
        let icon = put(ui.painter(), Align2::LEFT_CENTER, pos2(left, at.y), icon);
        put(
            ui.painter(),
            Align2::LEFT_CENTER,
            pos2(icon.right() + 5.0, at.y),
            words,
        );
        resp.clicked()
    }

    fn page_message(&self, ui: &Ui, plan: &Plan, pager: &Pager, out: &mut Outcome) {
        let (text, failed) = match self.app.shown_page() {
            pages::Page::Listings(listings) if !listings.is_empty() => return,
            pages::Page::Listings(_) => (UNPRICED_PAGE.to_string(), false),
            pages::Page::Loading(text) => (text, false),
            pages::Page::Failed(text) => (text, true),
        };
        let (title, body) = text.split_once(": ").unwrap_or((&text, ""));
        message(ui, plan, title, body);
        if failed && retry_key(ui, plan) {
            out.page = Some(pager.page);
        }
    }

    fn right_message(&mut self, ui: &Ui, plan: &Plan, out: &mut Outcome) {
        if let Some(pager) = self.app.pager() {
            self.page_message(ui, plan, &pager, out);
            return;
        }
        let limited = self.app.client.retry_in().is_some();
        let (title, body) = match &self.app.phase {
            Phase::Failed(_) if limited => (
                "The trade site asked us to wait",
                "It is getting too many searches. Tap the dial once the count runs out."
                    .to_string(),
            ),
            Phase::Loading if limited => (
                "The trade site asked us to wait",
                "The search goes out by itself when the count runs out.".to_string(),
            ),
            Phase::Failed(e) => ("Couldn't get a price", e.clone()),
            Phase::Done(pc) if pc.listings.is_empty() => (
                "Nobody is selling a match",
                "Drag a mod's marker left to accept lower rolls, or switch some mods off."
                    .to_string(),
            ),
            Phase::Done(pc) if pc.median_price().is_none() => (
                "None of the matches has a price",
                "They are listed without one. The trade site shows them.".to_string(),
            ),
            _ => return,
        };
        message(ui, plan, title, &body);
        if matches!(self.app.phase, Phase::Failed(_)) && !limited {
            out.search |= retry_key(ui, plan);
        }
    }

    fn right_foot(&mut self, ui: &Ui, plan: &Plan, out: &mut Outcome) {
        let y = plan.foot_y;
        let mut from = plan.right_start(y) + 4.0;
        let paged = self.app.pager();
        if let Some(pager) = &paged {
            from = kit::pager(ui, pos2(from, y), pager, &mut out.page) + 6.0;
        }
        let status = self.app.copy_status.is_some() || (paged.is_some() && self.has_notice());
        let mut x = plan.right_edge + 3.0;
        let site = if status {
            ph::ARROW_SQUARE_OUT.to_string()
        } else {
            format!("Trade site {}", ph::ARROW_SQUARE_OUT)
        };
        let key = word_key(
            ui,
            Align2::RIGHT_CENTER,
            pos2(x, y),
            site,
            "trade-site",
            false,
        );
        tip(ui, &key, "Open this exact search in the browser");
        if key.clicked() {
            // Built only on click — encoding the full query is costly.
            out.open_url = Some(self.app.trade_url());
        }
        x = key.rect.left();
        let fits = |words: &str| {
            let words = line(ui, words, regular(13.0), Color32::PLACEHOLDER);
            x - words.size().x - 14.0 >= from
        };
        let craft = ["Craft of Exile ", "Craft "]
            .map(|words| format!("{words}{}", ph::HAMMER))
            .into_iter()
            .find(|words| !status && fits(words))
            .unwrap_or_else(|| ph::HAMMER.to_string());
        let key = word_key(ui, Align2::RIGHT_CENTER, pos2(x, y), craft, "craft", false);
        tip(
            ui,
            &key,
            "Open this item in Craft of Exile's crafting simulator",
        );
        if key.clicked() {
            out.open_url = Some(self.app.craft_of_exile_url());
        }
        self.notices(ui, plan, from, key.rect.left() - 6.0);
    }

    fn has_notice(&self) -> bool {
        self.app.config_file.invalid().is_some()
            || self.app.results_anonymous.is_some()
            || (self.app.client.retry_in().is_some() && !self.app.pages.loading())
    }

    fn notices(&mut self, ui: &Ui, plan: &Plan, from: f32, right: f32) {
        let y = plan.foot_y;
        let mut x = from;
        let mut show = |icon: &str, words: String, color: Color32, more: String| {
            if x + 20.0 > right {
                return false;
            }
            let whole = format!("{icon} {words}");
            let mut words = line(ui, whole.as_str(), regular(13.0), color);
            if words.size().x > right - x {
                let short = if color == WARN { icon } else { &whole };
                words = fit(ui, short, regular(13.0), color, right - x);
            }
            let rect = put(ui.painter(), Align2::LEFT_CENTER, pos2(x, y), words);
            x = rect.right() + 10.0;
            let resp = ui.interact(
                rect.expand(3.0),
                Id::unique(("notice", icon, color)),
                Sense::click(),
            );
            tip(ui, &resp, more);
            resp.clicked()
        };
        match &self.app.copy_status {
            Some(CopyStatus::Sent(what)) => {
                let words = format!("Sent {what}");
                show(
                    ph::CHECK_CIRCLE,
                    words.clone(),
                    ink().online,
                    format!("{words} to POE2"),
                );
                return;
            }
            Some(CopyStatus::Failed(error)) => {
                show(ph::X_CIRCLE, error.clone(), BAD, error.clone());
                return;
            }
            None => {}
        }
        let mut settings = false;
        if self.app.config_file.invalid().is_some() {
            let more = "config.json is invalid, so changes aren't being saved. \
                        Click to fix it in Settings.";
            settings |= show(ph::WARNING_OCTAGON, "Config".into(), WARN, more.into());
        }
        if let Some(wait) = self.app.client.retry_in() {
            let told = self.app.pages.loading();
            let done = matches!(self.app.phase, Phase::Done(_)) && !told;
            if self.app.mode == PriceMode::Exchange || done {
                let secs = (wait.as_millis() as u64).div_ceil(1000);
                let more = format!("Rate limited: the next search can go out in {secs}s");
                show(ph::HOURGLASS, format!("{secs}s"), WARN, more);
            }
        }
        if let Some(reason) = self.app.results_anonymous {
            if self.app.mode == PriceMode::Item && !matches!(self.app.phase, Phase::Idle) {
                let more = format!(
                    "Anonymous results: POESESSID {reason}. Hideout teleport is unavailable. \
                     Click to enter it in Settings."
                );
                settings |= show(ph::WARNING, "Anonymous".into(), WARN, more);
            }
        }
        self.app.settings_requested |= settings;
    }

    fn waiting(&mut self, ui: &mut Ui, plan: &Plan, ctx: &egui::Context) {
        let quick = self.app.config.hotkey_quick.clone();
        let (title, body) = if self.app.awaiting_copy {
            plan.dial.paint_sweep(ui);
            say(ui, plan, "Reading item", "");
            ("Reading the item from the game", String::new())
        } else if self.app.hint.is_some() {
            plan.dial.paint_flag(ui, "NO ITEM COPIED", WARN);
            (
                "No item was copied",
                format!(
                    "Nudge the mouse over the item, then press {quick} again. \
                     The game skips the copy when the cursor is still."
                ),
            )
        } else if let Some(e) = self.app.clipboard_error() {
            plan.dial.paint_flag(ui, "NOTHING READ", WARN);
            ("Nothing to price", e.to_string())
        } else if self.app.item_text.trim().is_empty() {
            if let Phase::Failed(e) = &self.app.phase {
                plan.dial.paint_flag(ui, "NO ITEM", WARN);
                ("Nothing to price", e.clone())
            } else {
                say(ui, plan, "Ready", "");
                let body = format!("Hover it in the game and press {quick}.");
                ("Point at an item", body)
            }
        } else {
            plan.dial.paint_flag(ui, "NOT AN ITEM", WARN);
            (
                "That isn't a POE2 item",
                format!("Hover an item in the game and press {quick}."),
            )
        };
        if self.page(ui) == Page::Text {
            self.text_page(ui, plan, ctx);
        } else {
            let ink = ink();
            let width = plan.left_reach(plan.dial.c.y) - plan.left_edge - 6.0;
            let title = block(ui, title, bold(20.0), ink.mark, (width, 2));
            let body = block(ui, body, regular(14.0), ink.dim, (width, 6));
            let height = title.size().y + 10.0 + body.size().y;
            let top = plan.dial.c.y - height / 2.0;
            let title = put(
                ui.painter(),
                Align2::LEFT_TOP,
                pos2(plan.left_edge, top),
                title,
            );
            let at = pos2(plan.left_edge, title.bottom() + 10.0);
            put(ui.painter(), Align2::LEFT_TOP, at, body);
        }
        self.page_keys(ui, plan, &[(Page::Filters, "Start"), (Page::Text, "Text")]);
        if self.page(ui) != Page::Text {
            let at = pos2(plan.left_edge + 112.0, plan.foot_y);
            let read = format!("{} Read clipboard", ph::CLIPBOARD_TEXT);
            let key = word_key(ui, Align2::LEFT_CENTER, at, read, "read-clipboard", false);
            if key.clicked() {
                self.app.read_clipboard(ctx);
            }
        }
        self.hotkey_list(ui, plan);
        self.back_key(ui, plan);
        let from = plan.right_start(plan.foot_y) + 4.0;
        self.notices(ui, plan, from, plan.right_edge);
    }

    fn back_key(&mut self, ui: &Ui, plan: &Plan) {
        if self.app.hint.is_none() || self.app.awaiting_copy {
            return;
        }
        let Some(item) = &self.app.item else {
            return;
        };
        let name = item.name.as_deref().or(item.base_type.as_deref());
        let words = format!("Back to {}", name.unwrap_or("the last item"));
        let words = words.chars().take(34).collect::<String>();
        let at = pos2(plan.right_edge + 3.0, plan.foot_y);
        let key = word_key(ui, Align2::RIGHT_CENTER, at, words, "back", false);
        if key.clicked() {
            self.app.hint = None;
        }
    }

    fn hotkey_list(&self, ui: &Ui, plan: &Plan) {
        let c = &self.app.config;
        let macro_row = |key: &str, cmd: &Option<String>| Some((key.to_string(), cmd.clone()?));
        let rows: Vec<(String, String)> = [
            Some((c.hotkey_quick.clone(), "price the hovered item".to_string())),
            macro_row(&c.hotkey_macro, &c.f5_command),
            macro_row(&c.hotkey_macro2, &c.macro2_command),
            Some((c.hotkey_close.clone(), "close this".to_string())),
            Some((c.hotkey_settings.clone(), "settings".to_string())),
        ]
        .into_iter()
        .flatten()
        .collect();
        let ink = ink();
        let step = 27.0;
        let mut y = plan.dial.c.y - step * (rows.len() as f32 - 1.0) / 2.0;
        for (key, does) in rows {
            let x = plan.right_start(y) + 8.0;
            let key = line(ui, key, bold(14.0), ink.mark);
            let key = put(ui.painter(), Align2::LEFT_CENTER, pos2(x, y), key);
            let does = line(ui, does, regular(13.5), ink.dim);
            put(
                ui.painter(),
                Align2::LEFT_CENTER,
                pos2(key.right().max(x + 84.0) + 10.0, y),
                does,
            );
            y += step;
        }
    }

    /// The league dropdown; switching re-prices the loaded item under the new league.
    fn league_selector(&mut self, ui: &Ui, at: egui::Pos2, ctx: &egui::Context) {
        let ink = ink();
        if self.app.leagues.is_empty() {
            let league = fit(ui, &self.app.config.league, regular(13.0), ink.dim, 180.0);
            put(ui.painter(), Align2::RIGHT_CENTER, at, league);
            return;
        }
        let current = self.app.config.league.clone();
        let shown = self
            .app
            .leagues
            .iter()
            .find(|l| l.id == current)
            .map_or(current.as_str(), |l| l.text.as_str());
        let key = picker_key(ui, Align2::RIGHT_CENTER, at, shown, "league", 210.0);
        let options: Vec<(String, bool)> = self
            .app
            .leagues
            .iter()
            .map(|l| (l.text.clone(), l.id == current))
            .collect();
        let Some(chosen) = picker(ui, &key, Opens::Down, &options, |_| None)
            .and_then(|i| self.app.leagues.get(i))
            .map(|l| l.id.clone())
            .filter(|id| *id != current)
        else {
            return;
        };
        self.app.config.league.clone_from(&chosen);
        // An explicit pick pins the league (stops auto-resolve on restart).
        self.app.config.league_pinned = true;
        if let Err(e) = self.app.config_file.save_implicit(&self.app.config) {
            tracing::warn!(error = %e, "could not save config");
        }
        self.app.client.set_league(chosen);
        // Re-price under the new league, keeping any detailed-mode filters.
        self.app.rerun_query(ctx);
    }
}

struct Reading<'a> {
    median: f64,
    unit: &'a str,
    count: usize,
    scale: Scale,
}

fn say(ui: &Ui, plan: &Plan, words: &str, under: &str) {
    let ink = ink();
    plan.dial.paint_rest(ui.painter());
    plan.dial.paint_words(ui, -4.0, words, bold(24.0), ink.mark);
    let under = fit(ui, under, regular(13.0), ink.dim, 200.0);
    let at = plan.dial.c + vec2(0.0, 24.0);
    put(ui.painter(), Align2::CENTER_CENTER, at, under);
}

fn retry_key(ui: &Ui, plan: &Plan) -> bool {
    let at = pos2(plan.right_start(plan.dial.c.y) + 6.0, plan.dial.c.y + 66.0);
    kit::plate_key(ui, Align2::LEFT_CENTER, at, "Try again", "retry").clicked()
}

fn message(ui: &Ui, plan: &Plan, title: &str, body: &str) {
    let ink = ink();
    let x = plan.right_start(plan.dial.c.y) + 6.0;
    let width = plan.right_edge - x - 4.0;
    let title = block(ui, title, bold(16.0), ink.mark, (width, 2));
    let body = block(ui, body, regular(13.5), ink.dim, (width, 5));
    let top = plan.dial.c.y - 46.0;
    let title = put(ui.painter(), Align2::LEFT_TOP, pos2(x, top), title);
    let at = pos2(x, title.bottom() + 8.0);
    put(ui.painter(), Align2::LEFT_TOP, at, body);
}

fn settle(ui: &Ui, gen: u64, ready: bool) -> f32 {
    const TIME: f64 = 0.32;
    let id = Id::unique("settle");
    let now = ui.input(|i| i.time);
    let (seen, since) = ui
        .data(|d| d.get_temp::<(u64, f64)>(id))
        .unwrap_or((0, 0.0));
    if !ready {
        ui.data_mut(|d| d.insert_temp(id, (0_u64, now)));
        return 0.0;
    }
    let since = if seen == gen { since } else { now };
    ui.data_mut(|d| d.insert_temp(id, (gen, since)));
    let t = ((now - since) / TIME).clamp(0.0, 1.0) as f32;
    if t < 1.0 {
        ui.ctx().request_repaint();
    }
    1.0 - (1.0 - t).powi(3)
}
