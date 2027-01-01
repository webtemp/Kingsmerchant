mod amount;
mod exchange;
mod filters;
mod item_card;
mod listings;
mod paper;
mod rows;
mod settings;
mod theme;
mod toast;

use std::time::Instant;

use egui::{
    pos2, vec2, Align, Color32, Context, CornerRadius, CursorIcon, Id, Rect, Sense, Shape, Stroke,
    Ui,
};
use egui_phosphor::regular as ph;
use trade_api::MiscState;

use crate::looks::common::dropdown;
use crate::looks::{surface_area, Design, SurfaceFrame, LOOK_TIP};
use crate::model::{ExchangePhase, Phase, PriceMode, ScoutPhase, SessionCheck, View};
use crate::{CopyStatus, QuickModeApp, Surface, FILTER_DEBOUNCE};

use rows::Sheet;

use paper::{MARGIN, ROW_H, STACK};
pub(super) use rows::State;
use theme::{active, ink_on, mix, Theme};

pub(crate) const POPUP_WIDTH: u32 = 500;
const FOOT_H: f32 = 46.0;
const TABS_H: f32 = 27.0;
const NOTICE_H: f32 = 40.0;
const TABLE_HEAD_H: f32 = 22.0;
const MENU_ROW_H: f32 = 25.0;
const MIN_BODY_H: f32 = TABLE_HEAD_H + 10.0 * ROW_H;
const MAX_BODY_H: f32 = 430.0;

#[derive(Default)]
struct Asked {
    said: Option<String>,
    teleport: Option<String>,
    open: Option<String>,
    page: Option<usize>,
}

type Screens<'a> = super::Screens<'a, Theme>;

pub(super) const DESIGN: Design = Design {
    id: "ledger",
    name: "Ledger",
    line: "A bright paper sales form with big figures. For easy reading.",
    picture: include_bytes!("picture.png"),
    style: paper::configure_style,
    width: |_, surface| match surface {
        Surface::Popup => POPUP_WIDTH,
        Surface::Settings => 540,
        Surface::Toast => 320,
    },
    show,
    resting_height: None,
};

fn show(app: &mut QuickModeApp, ctx: &Context, surface: Surface, width: f32) -> SurfaceFrame {
    let theme = Theme::from_config(&app.config.theme);
    let mut screens = Screens { app, theme };
    let area = surface_area().show(ctx, |ui| {
        ui.set_max_width(width);
        paper::frame(ui, width, |ui| screens.draw(surface, ui));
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
        paper::dress(ui);
        self.print_rows();
        self.fire_debounced_filters(&ctx);

        let top = ui.cursor().min;
        let under = ui.painter().add(Shape::Noop);
        self.header(ui, &ctx);
        self.notices(ui);
        let mut asked = Asked::default();
        if self.app.item.is_none() {
            self.blank_form(ui, &ctx);
        } else {
            self.article(ui);
            self.amount(ui);
            self.body(ui, &ctx, &mut asked);
            self.foot(ui, &ctx, &mut asked);
        }
        let sheet = Rect::from_min_max(top, pos2(top.x + sheet_width(ui), ui.cursor().min.y));
        let t = active();
        let front = self.app.looks.ledger.sheet as usize;
        let copies: Vec<Color32> = if self.app.item.is_some() {
            (1..=2).map(|i| t.sheets[(front + i) % 4]).collect()
        } else {
            Vec::new()
        };
        ui.painter()
            .set(under, paper::sheet(sheet, t.sheets[front], &copies));
        if self.app.item.is_some() {
            self.tabs(ui);
        }
        if egui::Popup::is_any_open(ui.ctx()) {
            let needed = paper::BAR_H + menu_height(self.app.leagues.len());
            let drawn = ui.cursor().min.y - top.y;
            ui.add_space((needed - drawn).max(0.0));
        }
        self.act_on(asked, &ctx);
    }

    fn fire_debounced_filters(&mut self, ctx: &egui::Context) {
        if self.app.mode != PriceMode::Item || !self.app.filter_dirty {
            return;
        }
        let due = self.app.filter_changed_at + FILTER_DEBOUNCE;
        if Instant::now() >= due && !matches!(self.app.phase, Phase::Loading) {
            self.app.rerun_query(ctx);
        } else {
            self.app.wake_at(ctx, due);
        }
    }

    fn act_on(&mut self, asked: Asked, ctx: &egui::Context) {
        if let Some(label) = asked.said {
            self.app.copy_status = Some(CopyStatus::Sent(label));
        }
        if let Some(page) = asked.page {
            self.app.turn_to(page, ctx);
        }
        if let Some(url) = asked.open {
            match platform::open_url(&url) {
                // Hide the popup so the browser comes forward over our overlay.
                Ok(()) => self.app.close_requested = true,
                Err(e) => tracing::warn!(error = %e, "xdg-open failed"),
            }
        }
        if let Some(token) = asked.teleport {
            self.app.spawn_teleport(token, ctx);
            // Hide at once; a failed teleport re-opens the popup with the error.
            self.app.close_requested = true;
        }
    }

    fn header(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let t = active();
        let on = ink_on(t.bar);
        let r = band(ui, paper::BAR_H);
        let line = r.top() + 25.0;
        let left = pos2(r.left() + MARGIN, line);
        if self.app.awaiting_copy {
            let dots = pulse(ui, 3);
            let text = format!("Reading the item{}", ".".repeat(dots));
            paper::set(ui, left, Align::Min, &text, paper::bold(14.0), on);
        } else {
            let brand = paper::set(ui, left, Align::Min, "Kingsmerchant", paper::bold(14.0), on);
            paper::set(
                ui,
                pos2(brand.right() + 7.0, line),
                Align::Min,
                env!("APP_VERSION"),
                paper::form(11.0),
                mix(on, t.bar, 0.3),
            );
        }
        let mid = r.top() + 20.5;
        let close = paper::icon(
            ui,
            pos2(r.right() - 20.0, mid),
            Id::unique("close"),
            ph::X,
            15.0,
            on,
            t.bar,
        );
        paper::tip(ui, &close, "Close (Esc, or click outside)");
        if close.clicked() {
            self.app.close_requested = true;
        }
        let gear = paper::icon(
            ui,
            pos2(r.right() - 47.0, mid),
            Id::unique("gear"),
            ph::GEAR_SIX,
            17.0,
            on,
            t.bar,
        );
        paper::tip(ui, &gear, "Settings");
        if gear.clicked() {
            self.app.settings_requested = true;
        }
        let palette = paper::icon(
            ui,
            pos2(r.right() - 74.0, mid),
            Id::unique("look"),
            ph::PALETTE,
            17.0,
            on,
            t.bar,
        );
        paper::tip(ui, &palette, LOOK_TIP);
        if palette.clicked() {
            self.app.open_look_picker();
        }
        self.league_selector(ui, ctx, pos2(r.right() - 99.0, line));
    }

    /// The league dropdown; switching re-prices the loaded item under the new league.
    fn league_selector(&mut self, ui: &mut Ui, ctx: &egui::Context, at: egui::Pos2) {
        let t = active();
        let on = ink_on(t.bar);
        if self.app.leagues.is_empty() {
            let soft = mix(on, t.bar, 0.3);
            paper::set(
                ui,
                at,
                Align::Max,
                &self.app.config.league,
                paper::form(13.0),
                soft,
            );
            return;
        }
        let label = format!("{}  {}", self.app.config.league, ph::CARET_DOWN);
        let width = paper::wide(ui, &label, paper::form(13.0));
        let hit = Rect::from_min_max(
            pos2(at.x - width - 8.0, at.y - 17.0),
            pos2(at.x + 8.0, at.y + 8.0),
        );
        let response = ui
            .interact(hit, Id::unique("league"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let hot = response.hovered();
        if hot {
            ui.painter().rect_filled(hit, 1.0, on);
        }
        let color = if hot { t.bar } else { on };
        paper::set(ui, at, Align::Max, &label, paper::form(13.0), color);
        let options: Vec<(String, String)> = self
            .app
            .leagues
            .iter()
            .map(|l| (l.id.clone(), l.text.clone()))
            .collect();
        let Some(chosen) = menu(ui, &response, &options, &self.app.config.league) else {
            return;
        };
        if chosen != self.app.config.league {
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

    fn notices(&mut self, ui: &mut Ui) {
        if self.app.config_file.invalid().is_some() {
            let text = "config.json is invalid, so changes aren't being saved. Open Settings.";
            if notice(ui, "Invalid", text, Id::unique("invalid-note")) {
                self.app.settings_requested = true;
            }
        }
        if self.app.item.is_some() {
            if let Some(hint) = &self.app.hint {
                notice(ui, "No copy", hint, Id::unique("hint-note"));
            }
        }
    }

    fn blank_form(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.add_space(12.0);
        if self.app.view == View::Text {
            let r = band(ui, 190.0);
            self.text_box(ui, r.shrink2(vec2(MARGIN, 0.0)));
        } else {
            self.amount(ui);
        }
        let r = band(ui, 38.0);
        let y = r.top() + 20.0;
        let first = paper::link(
            ui,
            pos2(r.left() + MARGIN, y),
            Align::Min,
            "Read clipboard",
            false,
            Id::unique("read-clipboard"),
        );
        if first.clicked() {
            self.app.read_clipboard(ctx);
        }
        let at = pos2(first.rect.right() + 18.0, y);
        if self.app.view == View::Text {
            let price = paper::link(
                ui,
                at,
                Align::Min,
                "Price this text",
                false,
                Id::unique("price"),
            );
            if price.clicked() {
                self.app.view = View::Item;
                self.app.start_price_check(ctx);
            }
            let at = pos2(price.rect.right() + 18.0, y);
            if paper::link(
                ui,
                at,
                Align::Min,
                "Cancel",
                false,
                Id::unique("cancel-text"),
            )
            .clicked()
            {
                self.app.view = View::Item;
            }
        } else if paper::link(
            ui,
            at,
            Align::Min,
            "Edit as text",
            false,
            Id::unique("edit"),
        )
        .clicked()
        {
            self.app.view = View::Text;
        }
        if let (View::Text, Some(e)) = (self.app.view, self.app.clipboard_error()) {
            let r = band(ui, 22.0).shrink2(vec2(MARGIN, 0.0));
            let at = pos2(r.left(), r.top() + 12.0);
            paper::set_cut(ui, at, e, paper::form(12.5), active().red, r.width());
        }
    }

    fn body(&mut self, ui: &mut Ui, ctx: &egui::Context, asked: &mut Asked) {
        let height = self.body_height(ui);
        let r = band(ui, height);
        match (self.app.looks.ledger.sheet, self.app.mode) {
            (Sheet::Item, _) => self.item_sheet(ui, r),
            (_, PriceMode::Exchange) => self.exchange_sheet(ui, ctx, r, asked),
            (Sheet::Listings, _) => self.listings_sheet(ui, r, asked),
            (Sheet::Mods, _) => self.mods_sheet(ui, r),
            (Sheet::More, _) => self.more_sheet(ui, r),
        }
    }

    // Every copy of a form is the same size, so flipping between them never resizes the popup.
    fn body_height(&self, ui: &Ui) -> f32 {
        if self.app.mode == PriceMode::Exchange {
            return if matches!(
                self.app.scout_phase,
                ScoutPhase::NotFound | ScoutPhase::Failed(_)
            ) {
                MIN_BODY_H
            } else {
                self.scout_height()
            };
        }
        self.mods_height(ui)
            .max(self.more_height())
            .clamp(MIN_BODY_H, MAX_BODY_H)
    }

    fn foot(&mut self, ui: &mut Ui, ctx: &egui::Context, asked: &mut Asked) {
        let r = band(ui, FOOT_H);
        paper::rule(ui, r.left()..=r.right(), r.top(), 1.0);
        let y = r.top() + 25.0;
        let mut right = r.right() - MARGIN;
        if self.app.mode == PriceMode::Item {
            let craft = paper::link(
                ui,
                pos2(right, y),
                Align::Max,
                "Craft of Exile",
                true,
                Id::unique("craft"),
            );
            paper::tip(
                ui,
                &craft,
                "Open this item in Craft of Exile's crafting simulator",
            );
            if craft.clicked() {
                asked.open = Some(self.app.craft_of_exile_url());
            }
            right = craft.rect.left() - 12.0;
        }
        let trade = paper::link(
            ui,
            pos2(right, y),
            Align::Max,
            "Trade site",
            true,
            Id::unique("trade"),
        );
        let hint = match self.app.mode {
            PriceMode::Item => "Open the trade site with this exact search",
            PriceMode::Exchange => "Open the official currency exchange for this league",
        };
        paper::tip(ui, &trade, hint);
        if trade.clicked() {
            asked.open = Some(match self.app.mode {
                PriceMode::Item => self.app.trade_url(),
                PriceMode::Exchange => self.exchange_link(),
            });
        }
        let left = Rect::from_min_max(
            pos2(r.left() + MARGIN, r.top()),
            pos2(trade.rect.left() - 10.0, r.bottom()),
        );
        self.foot_note(ui, ctx, left);
    }

    fn foot_note(&mut self, ui: &mut Ui, ctx: &egui::Context, r: Rect) {
        let t = active();
        if let Some(status) = &self.app.copy_status {
            let (word, color, text) = match status {
                CopyStatus::Sent(what) => ("Sent", t.form, what.clone()),
                CopyStatus::Failed(error) => ("Failed", t.red, error.clone()),
            };
            let half = paper::stamp_width(ui, word, 13.0) / 2.0;
            let at = pos2(r.left() + half + 2.0, r.center().y);
            paper::stamp(ui, at, word, 13.0, -4.0, color);
            let x = at.x + half + 12.0;
            let rows = paper::lines_of(ui, &text, paper::form(12.0), r.right() - x, 2);
            let y = r.center().y + if rows > 1 { -3.0 } else { 4.0 };
            paper::set_block(
                ui,
                pos2(x, y),
                &text,
                paper::form(12.0),
                t.ink,
                r.right() - x,
                2,
            );
            return;
        }
        match self.app.looks.ledger.sheet {
            Sheet::Mods | Sheet::More => {
                let width = paper::button_width(ui, "Apply now");
                let button = Rect::from_min_size(pos2(r.left(), r.top() + 9.0), vec2(width, 28.0));
                let id = Id::unique("apply");
                if paper::button(ui, button, id, "Apply now", self.app.filter_dirty).clicked() {
                    self.app.rerun_query(ctx);
                }
                if self.app.filter_dirty {
                    let at = pos2(button.right() + 10.0, r.top() + 27.5);
                    paper::set(ui, at, Align::Min, "or wait 4 s", paper::form(12.0), t.soft);
                }
            }
            Sheet::Item => self.item_tools(ui, ctx, r),
            Sheet::Listings => self.signature(ui, r),
        }
    }

    fn signature(&mut self, ui: &mut Ui, r: Rect) {
        let t = active();
        if self.app.mode == PriceMode::Exchange
            && !matches!(self.app.exchange_phase, ExchangePhase::Done(_))
        {
            return;
        }
        let y = r.top() + 24.0;
        let unsigned = self.app.results_anonymous;
        if unsigned.is_none() && self.app.session_anonymity().is_some() {
            return;
        }
        let signer = match &self.app.session_status {
            SessionCheck::Valid(Some(name)) => name.as_str(),
            _ => "",
        };
        let color = if unsigned.is_some() { t.red } else { t.form };
        paper::set(
            ui,
            pos2(r.left(), y),
            Align::Min,
            ph::X,
            paper::bold(14.0),
            color,
        );
        paper::rule(ui, r.left() + 17.0..=r.right(), y + 2.0, 1.0);
        paper::set(
            ui,
            pos2(r.left() + 24.0, y - 1.0),
            Align::Min,
            signer,
            paper::typed(14.0),
            t.pen,
        );
        let Some(reason) = unsigned else {
            let at = pos2(r.left() + 17.0, y + 14.0);
            paper::set(ui, at, Align::Min, "Signed in", paper::form(11.0), t.soft);
            return;
        };
        let text = format!("No hideout teleport: POESESSID {reason}");
        let at = pos2(r.left() + 17.0, y + 14.0);
        let width = r.right() - at.x;
        paper::set_cut(ui, at, &text, paper::form(11.0), t.ink, width);
        let response = ui
            .interact(
                Rect::from_min_max(pos2(r.left(), r.top() + 6.0), r.max),
                Id::unique("sign"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        paper::tip(
            ui,
            &response,
            &format!(
                "These results were fetched anonymously: POESESSID {reason}. Hideout teleport \
                 needs it. Click to enter it in Settings."
            ),
        );
        if response.clicked() {
            self.app.settings_requested = true;
        }
    }

    fn tabs(&mut self, ui: &mut Ui) {
        let t = active();
        let r = band(ui, TABS_H);
        let listed = match (&self.app.phase, &self.app.exchange_phase) {
            (Phase::Done(pc), _) if self.app.mode == PriceMode::Item => {
                pc.cheapest(crate::SHOWN).len().to_string()
            }
            (_, ExchangePhase::Done(ex)) => ex.cheapest(crate::SHOWN).len().to_string(),
            _ => String::new(),
        };
        let rows = self.app.filters.len() + self.app.equipment.len();
        let on = self.app.filters.iter().filter(|f| f.enabled).count()
            + self.app.equipment.iter().filter(|e| e.enabled).count();
        let ticked = if rows > 0 {
            format!("{on} of {rows}")
        } else {
            String::new()
        };
        let more = self.more_count();
        let more = if more > 0 {
            more.to_string()
        } else {
            String::new()
        };
        let tabs: Vec<(Sheet, &str, String)> = match self.app.mode {
            PriceMode::Item => vec![
                (Sheet::Listings, "Listings", listed),
                (Sheet::Mods, "Mods", ticked),
                (Sheet::More, "More filters", more),
                (Sheet::Item, "Item", String::new()),
            ],
            PriceMode::Exchange => vec![
                (Sheet::Listings, "Price", listed),
                (Sheet::Item, "Item", String::new()),
            ],
        };
        let gap = 5.0;
        let widths: Vec<f32> = tabs
            .iter()
            .map(|(_, name, note)| {
                let note = if note.is_empty() {
                    0.0
                } else {
                    6.0 + paper::wide(ui, note, paper::typed(13.0))
                };
                paper::wide(ui, name, paper::bold(12.5)) + note
            })
            .collect();
        let free = r.width() - widths.iter().sum::<f32>() - gap * (tabs.len() - 1) as f32;
        let pad = (free / tabs.len() as f32).min(38.0);
        let mut x = r.left();
        for ((sheet, name, note), width) in tabs.iter().zip(widths) {
            let front = *sheet == self.app.looks.ledger.sheet;
            let depth = if front { TABS_H } else { TABS_H - 4.0 };
            let tab = Rect::from_min_size(pos2(x, r.top()), vec2(width + pad, depth));
            let response = ui
                .interact(tab, Id::unique(("tab", *sheet as usize)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let rounding = CornerRadius {
                nw: 0,
                ne: 0,
                sw: 4,
                se: 4,
            };
            let painter = ui.painter();
            painter.rect_filled(tab, rounding, t.sheets[*sheet as usize]);
            if !front {
                let shade = if response.hovered() { 0.0 } else { 0.1 };
                painter.rect_filled(tab, rounding, paper::with_alpha(t.ink, shade));
                painter.hline(tab.x_range(), r.top() + 0.5, Stroke::new(1.0_f32, t.form));
            }
            let y = tab.top() + if front { 18.0 } else { 16.0 };
            let name = paper::set(
                ui,
                pos2(tab.left() + pad / 2.0, y),
                Align::Min,
                name,
                paper::bold(12.5),
                t.form,
            );
            let at = pos2(name.right() + 6.0, y);
            paper::set(ui, at, Align::Min, note, paper::typed(13.0), t.ink);
            if response.clicked() {
                self.app.looks.ledger.sheet = *sheet;
            }
            x = tab.right() + gap;
        }
    }

    pub(super) fn more_count(&self) -> usize {
        let misc = self.app.misc.iter().filter(|m| m.state != MiscState::Any);
        let mins = [
            &self.app.ilvl_filter,
            &self.app.quality_filter,
            &self.app.waystone_filter,
        ];
        let price = &self.app.price_filter;
        misc.count()
            + mins.iter().filter(|m| m.value().is_some()).count()
            + usize::from(!price.min.trim().is_empty() || !price.max.trim().is_empty())
            + usize::from(self.app.exact_base())
    }
}

fn sheet_width(ui: &Ui) -> f32 {
    ui.max_rect().width() - STACK
}

fn band(ui: &mut Ui, height: f32) -> Rect {
    let size = vec2(sheet_width(ui), height);
    ui.allocate_exact_size(size, Sense::hover()).0
}

fn pulse(ui: &Ui, steps: usize) -> usize {
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(180));
    let beat = (ui.input(|i| i.time) / 0.18) as usize;
    beat % steps + 1
}

fn notice(ui: &mut Ui, word: &str, text: &str, id: Id) -> bool {
    let t = active();
    let r = band(ui, NOTICE_H);
    ui.painter().rect_filled(r, 0.0, t.field);
    let half = paper::stamp_width(ui, word, 11.0) / 2.0;
    let at = pos2(r.left() + MARGIN + half, r.center().y);
    let red = theme::legible(t.red, t.field, 4.5);
    paper::stamp(ui, at, word, 11.0, -4.0, red);
    let x = at.x + half + 12.0;
    let width = r.right() - MARGIN - x;
    let font = paper::form(12.0);
    let rows = paper::lines_of(ui, text, font.clone(), width, 2);
    let at = pos2(x, r.center().y + 12.0 - rows as f32 * 7.5);
    paper::set_block(ui, at, text, font, t.field_ink, width, 2);
    ui.interact(r, id, Sense::click()).clicked()
}

fn menu_height(rows: usize) -> f32 {
    rows as f32 * MENU_ROW_H + 24.0
}

fn menu(
    ui: &Ui,
    anchor: &egui::Response,
    options: &[(String, String)],
    current: &str,
) -> Option<String> {
    let id = anchor.id.with("menu");
    if anchor.clicked() {
        egui::Popup::toggle_id(ui.ctx(), id);
    }
    let t = active();
    let mut chosen = None;
    dropdown::below(ui, id, anchor, |ui| {
        for (value, label) in options {
            let width = paper::wide(ui, label, paper::form(13.0)) + 30.0;
            let size = vec2(width.max(ui.available_width()), MENU_ROW_H);
            let (r, response) = ui.allocate_exact_size(size, Sense::click());
            if response.hovered() {
                ui.painter().rect_filled(r, 1.0, t.form);
            }
            let color = if response.hovered() {
                ink_on(t.form)
            } else {
                t.field_ink
            };
            let at = pos2(r.left() + 12.0, r.center().y + 4.5);
            let word = paper::set(ui, at, Align::Min, label, paper::form(13.0), color);
            if value == current {
                paper::ring(ui, word, t.pen, paper::seed(label));
            }
            if response.clicked() {
                chosen = Some(value.clone());
            }
        }
    });
    chosen
}
