mod exchange;
mod filters;
mod item_card;
mod kit;
mod listings;
mod market;
mod settings;
mod theme;
mod toast;

use std::time::{Duration, Instant};

use egui::{
    pos2, vec2, Align, Context, CornerRadius, Id, Layout, Rect, Sense, Ui, UiBuilder, Vec2,
};
use egui_phosphor::regular as ph;

use crate::looks::common::colors::{frame_color, rarity_color};
use crate::looks::common::{dropdown, field};
use crate::looks::{surface_area, Design, SurfaceFrame, LOOK_TIP};
use crate::model::{fmt_amount, Phase};
use crate::pages::{Page, UNPRICED_PAGE};
use crate::{CopyStatus, QuickModeApp, Surface, FILTER_DEBOUNCE, SHOWN};

use crate::model::PriceMode;
use item_card::{identity, inspector, item_details, item_preview, Inspected, IDENTITY_H};
pub(super) use kit::fonts;
use kit::{button, icon_button, line, medium, regular, right_aligned, select, Look};
use listings::{listing_rows, ROW_H};
use market::{Axis, Hero, Notice, Strip, AXIS_H, HERO_H, PAD, WAITING};
use settings::SettingsPage;
use theme::{accent_gold, online_dot, stage_fill, Theme, Tone, BAD, WARN};

const MARKET_W: f32 = 456.0;
const SEARCH_PAD: f32 = 20.0;
const TOP_BAR: f32 = 52.0;
const STRIP_H: f32 = 40.0;
const ROWS_TOP: f32 = TOP_BAR + HERO_H + AXIS_H + 10.0;
const FULL_H: f32 = ROWS_TOP + SHOWN as f32 * ROW_H + STRIP_H + 4.0;
const MAX_BODY: f32 = 760.0;
const INSPECT_DELAY: f64 = 0.06;
const STALE: f32 = 0.45;

#[derive(Default)]
struct Outcome {
    copied: Option<String>,
    open: Option<String>,
    teleport: Option<String>,
    search: bool,
    account: bool,
    page: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum View {
    #[default]
    Main,
    More,
    Item,
    Text,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) view: View,
    settings_page: SettingsPage,
}

const POPUP_WIDTH: u32 = 896;
const COMPACT_WIDTH: u32 = 460;
const SURFACE_ROUNDING: u8 = 12;

type Screens<'a> = super::Screens<'a, Theme>;

pub(super) const DESIGN: Design = Design {
    id: "two-pane",
    name: "Two-Pane",
    line: "Prices on the left, filters on the right. For frequent traders.",
    picture: include_bytes!("picture.png"),
    style: kit::configure_style,
    width: |app, surface| match surface {
        Surface::Popup if priced_item(app) => POPUP_WIDTH,
        Surface::Popup => COMPACT_WIDTH,
        Surface::Settings => 720,
        Surface::Toast => 340,
    },
    show,
    resting_height: None,
};

fn show(app: &mut QuickModeApp, ctx: &Context, surface: Surface, width: f32) -> SurfaceFrame {
    let theme = Theme::from_config(&app.config.theme);
    let mut screens = Screens { app, theme };
    let area = surface_area().show(ctx, |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let backdrop = ui.painter().add(egui::Shape::Noop);
        screens.draw(surface, ui);
        let rect = ui.min_rect();
        kit::set_surface_rect(ui.ctx(), rect);
        ui.painter().set(
            backdrop,
            egui::epaint::RectShape::filled(rect, SURFACE_ROUNDING, theme.overlay_fill),
        );
        ui.painter().rect_stroke(
            rect.shrink(0.5),
            SURFACE_ROUNDING,
            egui::Stroke::new(1.0_f32, theme.overlay_stroke),
            egui::StrokeKind::Middle,
        );
    });
    SurfaceFrame::of(&area.response)
}

fn priced_item(app: &QuickModeApp) -> bool {
    app.mode == PriceMode::Item && app.item.is_some()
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
        let mut out = Outcome::default();
        let wide = priced_item(self.app);
        self.banners(ui);
        if wide {
            self.workbench(ui, &mut out);
        } else {
            self.compact(ui, &mut out);
        }
        let busy = self.app.awaiting_copy
            || (wide
                && (matches!(self.app.phase, Phase::Loading) || self.app.pages.loading())
                && self.app.client.retry_in().is_none());
        if busy {
            kit::sweep(ui);
        }
        self.settle_filters(&ctx, wide, out.search);
        self.finish(out, &ctx);
    }

    // Edits re-run the search after a debounce; "Apply now" is immediate.
    fn settle_filters(&mut self, ctx: &egui::Context, wide: bool, now: bool) {
        if now {
            self.app.rerun_query(ctx);
            return;
        }
        if !self.app.filter_dirty || !wide {
            return;
        }
        let due = self.app.filter_changed_at + FILTER_DEBOUNCE;
        let left = due.saturating_duration_since(Instant::now());
        if !left.is_zero() {
            // Wakes on each whole second so the countdown on the button ticks.
            let tick = Duration::from_nanos(u64::from(left.subsec_nanos()));
            let next = Instant::now() + tick + Duration::from_millis(5);
            self.app.wake_at(ctx, due.min(next));
        } else if !matches!(self.app.phase, Phase::Loading) {
            self.app.rerun_query(ctx);
        }
    }

    fn finish(&mut self, out: Outcome, ctx: &egui::Context) {
        if let Some(label) = out.copied {
            self.app.copy_status = Some(CopyStatus::Sent(label));
        }
        if let Some(page) = out.page {
            self.app.turn_to(page, ctx);
        }
        if out.account {
            self.app.looks.two_pane.settings_page = SettingsPage::Account;
            self.app.settings_requested = true;
        }
        if let Some(url) = out.open {
            match platform::open_url(&url) {
                // Hide the popup so the browser comes forward over our overlay.
                Ok(()) => self.app.close_requested = true,
                Err(e) => tracing::warn!(error = %e, "xdg-open failed"),
            }
        }
        if let Some(token) = out.teleport {
            self.app.spawn_teleport(token, ctx);
            // A failure re-opens the popup with the error.
            self.app.close_requested = true;
        }
    }

    fn banners(&mut self, ui: &mut Ui) {
        let stale = self.app.item.is_some() || self.app.looks.two_pane.view == View::Text;
        if let Some(hint) = self.app.hint.clone().filter(|_| stale) {
            let (title, body) = split_hint(&hint);
            banner(
                ui,
                ph::CURSOR_CLICK,
                &format!("{title}. {}", capitalised(body)),
                None,
            );
        }
        if self.app.config_file.invalid().is_some() {
            let text = "config.json is invalid. Changes aren't saved.";
            if banner(ui, ph::WARNING, text, Some("Open settings")) {
                self.app.looks.two_pane.settings_page = SettingsPage::General;
                self.app.settings_requested = true;
            }
        }
    }

    fn workbench(&mut self, ui: &mut Ui, out: &mut Outcome) {
        let key = Id::unique("workbench-height");
        let height = ui.data(|d| d.get_temp(key)).unwrap_or(FULL_H);
        let origin = ui.cursor().min;
        let rect = Rect::from_min_size(origin, vec2(ui.available_width(), height));
        let split = origin.x + MARKET_W;
        let (left, right) = (rect.with_max_x(split), rect.with_min_x(split));
        let nw = if origin.y > 0.0 { 0 } else { SURFACE_ROUNDING };
        let corners = CornerRadius {
            nw,
            sw: SURFACE_ROUNDING,
            ..CornerRadius::ZERO
        };
        ui.painter().rect_filled(left, corners, stage_fill());

        let mut market = ui.new_child(UiBuilder::new().max_rect(left).id_salt("market"));
        Tone::stage().install(&mut market);
        if self.app.awaiting_copy {
            market.multiply_opacity(STALE);
        }
        let hovered = self.market(&mut market, left, out);

        // While the surface is still growing, only the market pane fits.
        if right.width() < 200.0 {
            ui.allocate_rect(rect, Sense::hover());
            return;
        }

        let inspected = inspect_target(ui.ctx(), hovered);
        let mut search = ui.new_child(UiBuilder::new().max_rect(right).id_salt("search"));
        Tone::panel().install(&mut search);
        if let Some(item) = &self.app.item {
            let ne = if origin.y > 0.0 { 0 } else { SURFACE_ROUNDING };
            let corners = CornerRadius {
                ne,
                ..CornerRadius::ZERO
            };
            let color = inspected
                .and_then(|i| self.app.shown_listings().get(i).copied())
                .and_then(|e| e.item.get("frameType")?.as_u64())
                .map_or(rarity_color(&item.rarity), frame_color);
            let lit = right.with_max_y(right.top() + 150.0);
            kit::glow(ui.painter(), lit, corners, color, 0.13);
        }
        if inspected.is_some() {
            search.set_opacity(0.0);
        } else if self.app.awaiting_copy {
            search.multiply_opacity(STALE);
        }
        let wanted = self.search_pane(&mut search, right, out);
        if let Some(i) = inspected {
            let mut pane = ui.new_child(UiBuilder::new().max_rect(right).id_salt("inspector"));
            Tone::panel().install(&mut pane);
            self.inspect(&mut pane, right, i);
        }

        let wanted = wanted.max(FULL_H).ceil();
        if (wanted - height).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(key, wanted));
            ui.ctx().request_repaint();
        }
        ui.allocate_rect(
            Rect::from_min_size(origin, vec2(rect.width(), wanted)),
            Sense::hover(),
        );
    }

    fn inspect(&self, ui: &mut Ui, rect: Rect, index: usize) {
        let Some(entry) = self.app.shown_listings().get(index).copied() else {
            return;
        };
        let Some(row) = listing_rows(&[entry]).pop() else {
            return;
        };
        inspector(
            ui,
            rect,
            &item_preview(&entry.item),
            &Inspected {
                price: &row.amount,
                currency: &row.currency,
                seller: &row.seller,
                listed: &row.note,
                yours: &self.your_rolls(),
            },
        );
    }

    fn market(&mut self, ui: &mut Ui, rect: Rect, out: &mut Outcome) -> Option<usize> {
        let ctx = ui.ctx().clone();
        let (left, right) = (rect.left() + PAD, rect.right() - PAD);
        let bar = rect.top() + 26.0;
        let slot = Rect::from_min_max(pos2(left - 10.0, bar - 13.0), pos2(right, bar + 13.0));
        let mut top = ui.new_child(UiBuilder::new().max_rect(slot));
        self.league_selector(&mut top, &ctx);

        let mut hovered = None;
        let wait = self.app.client.retry_in();
        let hero_top = rect.top() + TOP_BAR;
        let state_top = rect.top() + 150.0;
        let width = right - left;
        match &self.app.phase {
            Phase::Done(pc)
                if self.app.asking_price(pc).is_some() || self.app.pager().is_some() =>
            {
                hovered = self.results(ui, rect, pc, out);
            }
            Phase::Loading | Phase::Idle if wait.is_none() => {
                market::skeleton(ui, left, right, hero_top, rect.top() + ROWS_TOP, SHOWN);
            }
            Phase::Loading | Phase::Idle => {
                rate_limit_hero(ui, pos2(left, hero_top), width, wait);
            }
            Phase::Done(pc) => {
                let top = match &self.app.estimate {
                    Some(e) => {
                        estimate_hero(ui, pos2(left, hero_top), width, e);
                        hero_top + HERO_H + 36.0
                    }
                    None => state_top,
                };
                let (title, body) = if pc.total > 0 {
                    (
                        "No asking prices",
                        "Similar items are listed, but none of them has a price.",
                    )
                } else {
                    (
                        "No listings match",
                        "Nobody is selling an item that passes every filter. Untick a modifier \
                         or lower a minimum, then apply.",
                    )
                };
                let empty = Notice {
                    glyph: ph::BINOCULARS,
                    color: Tone::of(ui).ink3,
                    title,
                    body,
                    action: None,
                };
                market::notice(ui, pos2(left, top), width, &empty);
            }
            Phase::Failed(error) => {
                let error = capitalised(error);
                let failed = Notice {
                    glyph: ph::CLOUD_SLASH,
                    color: BAD,
                    title: "Couldn't get a price",
                    body: &error,
                    action: Some((ph::ARROW_CLOCKWISE, "Try again")),
                };
                let (retry, _) = market::notice(ui, pos2(left, state_top), width, &failed);
                out.search |= retry;
            }
        }
        if let (false, Some(e)) = (matches!(self.app.phase, Phase::Done(_)), &self.app.estimate) {
            let text = market::estimate_text(e, true);
            let text = line(ui, text, medium(13.0), theme::affix_blue(), 240.0);
            right_aligned(ui.painter(), right, bar, text);
        }
        self.market_strip(ui, rect, wait, out);
        hovered
    }

    fn results(
        &self,
        ui: &mut Ui,
        rect: Rect,
        pc: &trade_api::PriceCheck,
        out: &mut Outcome,
    ) -> Option<usize> {
        let tone = Tone::of(ui);
        let (left, right) = (rect.left() + PAD, rect.right() - PAD);
        let pager = self.app.pager();
        if let Some(pager) = &pager {
            out.page = kit::pager(ui, right, rect.top() + 26.0, pager);
        } else {
            let total = match pc.total {
                1 => "1 listing".to_string(),
                n => format!("{n} listings"),
            };
            let total = line(ui, total, regular(13.0), tone.ink3, 180.0);
            right_aligned(ui.painter(), right, rect.top() + 26.0, total);
        }

        let rows_top = rect.top() + ROWS_TOP;
        let Some(median) = self.app.asking_price(pc) else {
            let empty = Notice {
                glyph: ph::BINOCULARS,
                color: tone.ink3,
                title: "No asking prices",
                body: "None of the first listings has a price.",
                action: None,
            };
            let at = pos2(left, rect.top() + TOP_BAR);
            market::notice(ui, at, right - left, &empty);
            return self.page(ui, rect, rows_top, "", None, out);
        };
        market::hero(
            ui,
            pos2(left, rect.top() + TOP_BAR),
            right - left,
            &Hero {
                number: &fmt_amount(median.amount),
                over: &self.app.asking_words(pc),
                unit: &median.currency,
                color: accent_gold(),
                coin: &median.currency,
                worth: self.app.equivalents(&median.currency, median.amount),
            },
        );
        let marks = market::marks(pc, SHOWN);
        let axis = Axis {
            marks: &marks,
            currency: &median.currency,
            median: Some(median.amount),
            estimate: self.app.estimate.as_ref(),
            estimate_loading: self.app.estimate_loading,
        };
        let top = rect.top() + TOP_BAR + HERO_H;
        let layout = axis.layout(Rect::from_min_max(
            pos2(left, top),
            pos2(right, top + AXIS_H),
        ));
        let canvas = ui.painter().add(egui::Shape::Noop);
        axis.labels(ui, &layout);
        // The dots are the first page's listings.
        let first = pager.is_none_or(|p| p.page == 0);
        let dot = layout.dot_under_pointer(ui);
        let lit = dot.filter(|_| first);
        let row = self.page(ui, rect, rows_top, &median.currency, lit, out);
        let dot = if first { row.or(dot) } else { dot };
        ui.painter()
            .set(canvas, egui::Shape::Vec(axis.paint(ui, &layout, dot)));
        row.or(lit)
    }

    fn page(
        &self,
        ui: &mut Ui,
        rect: Rect,
        top: f32,
        common: &str,
        lit: Option<usize>,
        out: &mut Outcome,
    ) -> Option<usize> {
        let (left, right) = (rect.left() + PAD, rect.right() - PAD);
        let (text, ink, retry) = match self.app.shown_page() {
            Page::Listings(listings) if !listings.is_empty() => {
                let rows = listing_rows(&listings);
                let picked = listings::rows(ui, top, rect.x_range(), &rows, common, lit);
                out.copied = picked.copied.or(out.copied.take());
                out.teleport = picked.teleport.or(out.teleport.take());
                return picked.hovered;
            }
            Page::Listings(_) => (UNPRICED_PAGE.to_string(), Tone::of(ui).ink2, false),
            Page::Loading(text) => {
                market::skeleton_rows(ui, left, right, top, SHOWN);
                let y = top + SHOWN as f32 * ROW_H / 2.0;
                let text = line(ui, text, medium(14.0), Tone::of(ui).ink, right - left);
                let x = rect.center().x - text.size().x / 2.0;
                let bed = Rect::from_min_size(pos2(x, y - 9.0), vec2(text.size().x, 18.0));
                let fill = Tone::of(ui).wash;
                let bed = bed.expand2(vec2(14.0, 8.0));
                ui.painter().rect_filled(bed, 6.0, fill);
                kit::centred_y(ui.painter(), x, y, text);
                return None;
            }
            Page::Failed(text) => (text, BAD, true),
        };
        let text = kit::para(ui, text, regular(14.0), ink, right - left);
        let at = pos2(left, top + ROW_H * 3.0);
        let below = at.y + text.size().y + 14.0;
        ui.painter().galley(at, text, ink);
        if retry {
            let slot = Rect::from_min_max(pos2(left, below), pos2(right, below + kit::CONTROL_H));
            let mut slot = ui.new_child(UiBuilder::new().max_rect(slot).id_salt("retry"));
            if button(&mut slot, ph::ARROW_CLOCKWISE, "Try again", Look::Soft).clicked() {
                out.page = self.app.pager().map(|p| p.page);
            }
        }
        None
    }

    fn market_strip(&self, ui: &mut Ui, rect: Rect, wait: Option<Duration>, out: &mut Outcome) {
        let tone = Tone::of(ui);
        let slot = Rect::from_min_max(
            pos2(rect.left() + PAD, rect.bottom() - STRIP_H),
            pos2(rect.right() - PAD, rect.bottom() - 4.0),
        );
        kit::hairline(ui, slot.x_range().into(), slot.top());
        let waiting;
        let anonymous;
        let strip = match (&self.app.copy_status, wait, self.app.results_anonymous) {
            (Some(CopyStatus::Sent(what)), ..) => {
                waiting = format!("Sent {what} to POE2");
                Strip {
                    glyph: ph::CHECK_CIRCLE,
                    color: online_dot(),
                    ink: tone.ink,
                    text: &waiting,
                    action: None,
                }
            }
            (Some(CopyStatus::Failed(error)), ..) => Strip {
                glyph: ph::WARNING,
                color: BAD,
                ink: BAD,
                text: error,
                action: None,
            },
            (None, Some(wait), _) if matches!(self.app.phase, Phase::Done(_)) => {
                waiting = format!("Rate limited, {} s to go", whole_secs(wait));
                Strip {
                    glyph: WAITING,
                    color: WARN,
                    ink: tone.ink2,
                    text: &waiting,
                    action: None,
                }
            }
            (None, _, Some(reason)) => {
                anonymous = format!("POESESSID {reason}, so no hideout teleport");
                Strip {
                    glyph: ph::USER_CIRCLE_DASHED,
                    color: WARN,
                    ink: tone.ink2,
                    text: &anonymous,
                    action: Some("Sign in"),
                }
            }
            _ => Strip {
                glyph: "",
                color: tone.ink3,
                ink: tone.ink3,
                text: "Cheapest listings first. Hover one to see the item.",
                action: None,
            },
        };
        out.account |= market::strip(ui, slot, &strip);
    }

    fn search_pane(&mut self, ui: &mut Ui, rect: Rect, out: &mut Outcome) -> f32 {
        const HEAD: f32 = 16.0 + IDENTITY_H + 8.0;
        const TABS: f32 = 30.0;
        const FOOT: f32 = 52.0;
        let ctx = ui.ctx().clone();
        let (left, right) = (rect.left() + SEARCH_PAD, rect.right() - SEARCH_PAD);
        let controls = self.window_controls(ui, pos2(rect.right() - 10.0, rect.top() + 12.0));
        if let Some(item) = &self.app.item {
            let at = pos2(left, rect.top() + 16.0);
            identity(
                ui,
                at,
                controls - 8.0 - left,
                item,
                self.app.icon_url.as_deref(),
            );
        }

        let tabs_top = rect.top() + HEAD;
        let slot = Rect::from_min_max(pos2(left, tabs_top), pos2(right, tabs_top + TABS));
        kit::hairline(ui, slot.x_range().into(), slot.bottom());
        let mut bar = ui.new_child(UiBuilder::new().max_rect(slot).id_salt("tabs"));
        let views = [View::Main, View::More, View::Item, View::Text];
        let labels = [
            ("Filters", 0),
            ("More", self.extra_filter_count()),
            ("Item", 0),
            ("Text", 0),
        ];
        let active = views
            .iter()
            .position(|v| *v == self.app.looks.two_pane.view)
            .unwrap_or(0);
        if let Some(i) = kit::tabs(&mut bar, "views", active, &labels) {
            self.app.looks.two_pane.view = views[i];
        }

        let body = Rect::from_min_max(
            pos2(left, slot.bottom() + 10.0),
            pos2(right, rect.bottom() - FOOT - 6.0),
        );
        let fixed = HEAD + TABS + 10.0 + FOOT + 6.0;
        let mut inner = ui.new_child(UiBuilder::new().max_rect(body).id_salt("body"));
        let bg = Tone::panel().bg;
        let needed = match self.app.looks.two_pane.view {
            View::Main => {
                let (changed, needed) =
                    scroll(&mut inner, body, "filters", bg, |ui| self.mod_filters(ui));
                self.filters_edited(changed);
                needed.min(MAX_BODY)
            }
            View::More => {
                let (changed, needed) =
                    scroll(&mut inner, body, "more", bg, |ui| self.extra_filters(ui));
                self.filters_edited(changed);
                needed.min(MAX_BODY)
            }
            View::Item => {
                if let Some(item) = &self.app.item {
                    scroll(&mut inner, body, "item", bg, |ui| item_details(ui, item));
                }
                0.0
            }
            View::Text => {
                self.text_editor(&mut inner, body);
                0.0
            }
        };

        let foot = Rect::from_min_max(pos2(left, rect.bottom() - FOOT), pos2(right, rect.bottom()));
        let row = Rect::from_center_size(foot.center(), vec2(foot.width(), kit::CONTROL_H));
        let mut foot = ui.new_child(
            UiBuilder::new()
                .max_rect(row)
                .layout(Layout::left_to_right(Align::Center))
                .id_salt("foot"),
        );
        foot.spacing_mut().item_spacing.x = 4.0;
        if self.app.looks.two_pane.view == View::Text {
            self.text_actions(&mut foot, &ctx);
        } else {
            self.search_actions(&mut foot, out);
        }
        fixed + needed
    }

    fn filters_edited(&mut self, changed: bool) {
        if changed {
            self.app.filters_edited();
        }
    }

    fn search_actions(&mut self, ui: &mut Ui, out: &mut Outcome) {
        let (label, look) = if self.app.filter_dirty {
            let left = (self.app.filter_changed_at + FILTER_DEBOUNCE)
                .saturating_duration_since(Instant::now());
            let label = match whole_secs(left) {
                0 => "Apply now".to_string(),
                secs => format!("Apply now ({secs})"),
            };
            (label, Look::Primary)
        } else {
            ("Apply now".to_string(), Look::Soft)
        };
        if button(ui, ph::ARROW_CLOCKWISE, &label, look).clicked() {
            out.search = true;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let trade = button(ui, ph::ARROW_SQUARE_OUT, "Trade site", Look::Plain);
            if kit::tip(trade, "Open this exact search in your browser").clicked() {
                out.open = Some(self.app.trade_url());
            }
            let craft = button(ui, ph::HAMMER, "Craft of Exile", Look::Plain);
            if kit::tip(craft, "Open this item in the crafting simulator").clicked() {
                out.open = Some(self.app.craft_of_exile_url());
            }
        });
    }

    fn text_actions(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let look = if self.app.item_text.trim().is_empty() {
            Look::Soft
        } else {
            Look::Primary
        };
        if button(ui, ph::COINS, "Price this text", look).clicked() {
            self.app.looks.two_pane.view = View::default();
            self.app.start_price_check(ctx);
        }
        if button(ui, ph::CLIPBOARD_TEXT, "Read clipboard", Look::Plain).clicked() {
            self.app.read_clipboard(ctx);
        }
        if let (None, Some(e)) = (&self.app.item, self.app.clipboard_error()) {
            ui.add(egui::Label::new(egui::RichText::new(e).color(BAD)).truncate());
        }
    }

    fn text_editor(&mut self, ui: &mut Ui, rect: Rect) {
        let tone = Tone::of(ui);
        ui.painter().rect_filled(rect, 6.0, tone.well);
        scroll(ui, rect.shrink(4.0), "text", tone.well, |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut self.app.item_text)
                    .frame(egui::Frame::NONE.inner_margin(egui::Margin::same(6)))
                    .hint_text(field::hint(
                        "Paste an item copied from POE2",
                        egui::TextStyle::Monospace.resolve(ui.style()),
                        ui.visuals().weak_text_color(),
                    ))
                    .min_size(vec2(0.0, rect.height() - 10.0))
                    .desired_width(f32::INFINITY)
                    .font(egui::TextStyle::Monospace),
            );
        });
    }

    fn window_controls(&mut self, ui: &mut Ui, top_right: egui::Pos2) -> f32 {
        let slot = Rect::from_min_max(top_right - vec2(112.0, 0.0), top_right + vec2(0.0, 28.0));
        let mut bar = ui.new_child(
            UiBuilder::new()
                .max_rect(slot)
                .layout(Layout::right_to_left(Align::Center))
                .id_salt("controls"),
        );
        let ctx = ui.ctx().clone();
        if icon_button(&mut bar, ph::X, "Close (Esc, or click outside)").clicked() {
            self.app.close_requested = true;
        }
        if icon_button(&mut bar, ph::GEAR_SIX, "Settings").clicked() {
            self.app.settings_requested = true;
        }
        if icon_button(&mut bar, ph::PALETTE, LOOK_TIP).clicked() {
            self.app.open_look_picker();
        }
        if icon_button(&mut bar, ph::CLIPBOARD_TEXT, "Read clipboard").clicked() {
            self.app.read_clipboard(&ctx);
        }
        slot.left()
    }

    fn compact(&mut self, ui: &mut Ui, out: &mut Outcome) {
        const HEAD: f32 = 16.0 + IDENTITY_H + 10.0;
        let ctx = ui.ctx().clone();
        let origin = ui.cursor().min;
        let width = ui.available_width();
        let key = Id::unique("compact-height");
        let height = ui.data(|d| d.get_temp(key)).unwrap_or(260.0);
        let rect = Rect::from_min_size(origin, vec2(width, height));
        let corners = CornerRadius {
            sw: SURFACE_ROUNDING,
            se: SURFACE_ROUNDING,
            ..CornerRadius::ZERO
        };
        let stage = rect.with_min_y(rect.top() + HEAD);
        ui.painter().rect_filled(stage, corners, stage_fill());

        let head = rect.with_max_y(stage.top());
        let mut top = ui.new_child(UiBuilder::new().max_rect(head).id_salt("head"));
        Tone::panel().install(&mut top);
        let controls = self.window_controls(&mut top, pos2(rect.right() - 10.0, rect.top() + 12.0));
        let at = pos2(rect.left() + PAD, rect.top() + 16.0);
        let room = controls - 8.0 - at.x;
        if let Some(item) = &self.app.item {
            let r = if origin.y > 0.0 { 0 } else { SURFACE_ROUNDING };
            let corners = CornerRadius {
                nw: r,
                ne: r,
                ..CornerRadius::ZERO
            };
            kit::glow(
                ui.painter(),
                head,
                corners,
                rarity_color(&item.rarity),
                0.13,
            );
            identity(&mut top, at, room, item, self.app.icon_url.as_deref());
        } else {
            toast::app_identity(&mut top, at);
        }

        let mut body = ui.new_child(UiBuilder::new().max_rect(stage).id_salt("stage"));
        Tone::stage().install(&mut body);
        if self.app.awaiting_copy && self.app.item.is_some() {
            body.multiply_opacity(STALE);
        }
        let bar = Rect::from_min_max(
            pos2(rect.left() + PAD, stage.top() + 8.0),
            pos2(rect.right() - PAD, stage.top() + 38.0),
        );
        let mut y = stage.top() + 24.0;
        let views = [View::Main, View::Item, View::Text];
        let tabbed = self.app.item.is_some() || self.app.looks.two_pane.view == View::Text;
        if tabbed {
            kit::hairline(&body, bar.x_range().into(), bar.bottom());
            let mut tabs = body.new_child(UiBuilder::new().max_rect(bar).id_salt("tabs"));
            let labels: &[(&str, usize)] = if self.app.item.is_some() {
                &[("Price", 0), ("Item", 0), ("Text", 0)]
            } else {
                &[("Start", 0), ("Text", 0)]
            };
            let shown: &[View] = if self.app.item.is_some() {
                &views
            } else {
                &[View::Main, View::Text]
            };
            let active = shown
                .iter()
                .position(|v| *v == self.app.looks.two_pane.view)
                .unwrap_or(0);
            if let Some(i) = kit::tabs(&mut tabs, "compact-views", active, labels) {
                self.app.looks.two_pane.view = shown[i];
            }
            let mut league = body.new_child(
                UiBuilder::new()
                    .max_rect(bar.expand2(vec2(10.0, 0.0)))
                    .layout(Layout::right_to_left(Align::Center))
                    .id_salt("league"),
            );
            self.league_selector(&mut league, &ctx);
            y = bar.bottom() + 16.0;
        }

        let bg = Tone::stage().bg;
        let bottom = match self.app.looks.two_pane.view {
            View::Text => {
                let edit =
                    Rect::from_min_size(pos2(rect.left() + PAD, y), vec2(width - 2.0 * PAD, 230.0));
                self.text_editor(&mut body, edit);
                let foot = Rect::from_min_size(
                    pos2(edit.left(), edit.bottom() + 12.0),
                    vec2(edit.width(), kit::CONTROL_H),
                );
                let mut foot = body.new_child(
                    UiBuilder::new()
                        .max_rect(foot)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                foot.spacing_mut().item_spacing.x = 4.0;
                self.text_actions(&mut foot, &ctx);
                foot.min_rect().bottom() + 14.0
            }
            View::Item if self.app.item.is_some() => {
                let area =
                    Rect::from_min_size(pos2(rect.left() + PAD, y), vec2(width - 2.0 * PAD, 420.0));
                let mut inner = body.new_child(UiBuilder::new().max_rect(area));
                let mut needed = 0.0;
                if let Some(item) = &self.app.item {
                    needed = scroll(&mut inner, area, "item", bg, |ui| item_details(ui, item)).1;
                }
                y + needed.min(area.height()) + 16.0
            }
            _ if self.app.item.is_some() => self.exchange_content(&mut body, rect, y, out),
            _ => self.start_screen(&mut body, rect, y),
        };

        let wanted = (bottom - origin.y).ceil();
        if (wanted - height).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(key, wanted));
            ui.ctx().request_repaint();
        }
        ui.allocate_rect(
            Rect::from_min_size(origin, vec2(width, wanted)),
            Sense::hover(),
        );
    }

    fn start_screen(&mut self, ui: &mut Ui, rect: Rect, top: f32) -> f32 {
        let ctx = ui.ctx().clone();
        let tone = Tone::of(ui);
        let at = pos2(rect.left() + PAD, top);
        let width = rect.width() - 2.0 * PAD;
        let unreadable;
        let state = if self.app.awaiting_copy {
            Some(Notice {
                glyph: ph::CURSOR_CLICK,
                color: accent_gold(),
                title: "Reading the item",
                body: "Waiting for POE2 to copy what's under your cursor.",
                action: None,
            })
        } else if let Some(hint) = &self.app.hint {
            let (title, body) = split_hint(hint);
            unreadable = capitalised(body);
            Some(Notice {
                glyph: ph::CURSOR_CLICK,
                color: WARN,
                title,
                body: &unreadable,
                action: None,
            })
        } else if let Phase::Failed(error) = &self.app.phase {
            let parse = error.strip_prefix("Not a POE2 item: ");
            unreadable = match parse {
                Some(why) => format!(
                    "{}. Edit the text to fix it, or copy the item again.",
                    capitalised(why)
                ),
                None => error.clone(),
            };
            Some(Notice {
                glyph: ph::FILE_X,
                color: BAD,
                title: if parse.is_some() {
                    "That isn't an item"
                } else {
                    "Nothing to price"
                },
                body: &unreadable,
                action: None,
            })
        } else {
            None
        };
        let mut y = if let Some(state) = &state {
            market::notice(ui, at, width, state).1
        } else {
            let title = line(
                ui,
                "Hover an item and press",
                medium(15.0),
                tone.ink2,
                width,
            );
            kit::centred_y(ui.painter(), at.x, at.y + 10.0, title);
            let keys = Rect::from_min_size(at + vec2(0.0, 32.0), vec2(width, 28.0));
            let mut keys = ui.new_child(UiBuilder::new().max_rect(keys).id_salt("keys"));
            kit::keycaps(&mut keys, &self.app.config.hotkey_quick);
            at.y + 84.0
        };
        y += 4.0;
        kit::hairline(ui, rect.left()..=rect.right(), y);
        let foot = Rect::from_min_size(
            pos2(rect.left() + PAD - 10.0, y + 10.0),
            vec2(width + 20.0, kit::CONTROL_H),
        );
        let mut left = ui.new_child(
            UiBuilder::new()
                .max_rect(foot)
                .layout(Layout::left_to_right(Align::Center))
                .id_salt("start-left"),
        );
        self.league_selector(&mut left, &ctx);
        let mut right = ui.new_child(
            UiBuilder::new()
                .max_rect(foot)
                .layout(Layout::right_to_left(Align::Center))
                .id_salt("start-right"),
        );
        if button(
            &mut right,
            ph::CLIPBOARD_TEXT,
            "Read clipboard",
            Look::Plain,
        )
        .clicked()
        {
            self.app.read_clipboard(&ctx);
        }
        if button(&mut right, ph::TEXT_T, "Edit text", Look::Plain).clicked() {
            self.app.looks.two_pane.view = View::Text;
        }
        foot.bottom() + 10.0
    }

    /// The league dropdown; switching re-prices the loaded item under the new league.
    fn league_selector(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        if self.app.leagues.is_empty() {
            let tone = Tone::of(ui);
            let label = line(ui, &self.app.config.league, medium(13.0), tone.ink2, 240.0);
            let (rect, _) = ui.allocate_exact_size(label.size() + vec2(20.0, 8.0), Sense::hover());
            kit::centred_y(ui.painter(), rect.left() + 10.0, rect.center().y, label);
            return;
        }
        let mut options: Vec<(&str, &str)> = self
            .app
            .leagues
            .iter()
            .map(|l| (l.text.as_str(), ""))
            .collect();
        let current = self
            .app
            .leagues
            .iter()
            .position(|l| l.id == self.app.config.league)
            .unwrap_or_else(|| {
                options.push((&self.app.config.league, ""));
                options.len() - 1
            });
        let picked = select(ui, "league", current, &options, None);
        let Some(league) = picked
            .filter(|i| *i != current)
            .and_then(|i| self.app.leagues.get(i))
            .map(|l| l.id.clone())
        else {
            return;
        };
        self.app.config.league.clone_from(&league);
        // An explicit pick pins the league (stops auto-resolve on restart).
        self.app.config.league_pinned = true;
        if let Err(e) = self.app.config_file.save_implicit(&self.app.config) {
            tracing::warn!(error = %e, "could not save config");
        }
        self.app.client.set_league(league);
        // Re-price under the new league, keeping any detailed-mode filters.
        self.app.rerun_query(ctx);
    }
}

fn scroll<R>(
    ui: &mut Ui,
    rect: Rect,
    salt: &str,
    bg: egui::Color32,
    add: impl FnOnce(&mut Ui) -> R,
) -> (R, f32) {
    // Rows bleed their hover wash past the text column, so the clip needs the same room.
    let area = rect.expand2(vec2(10.0, 0.0));
    let mut outer = ui.new_child(UiBuilder::new().max_rect(area).id_salt((salt, "scroll")));
    let out = egui::ScrollArea::vertical()
        .scroll_source(dropdown::NO_DRAG)
        .id_salt(salt)
        .max_height(area.height())
        .auto_shrink([false, true])
        .show(&mut outer, |ui| {
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(10, 0))
                .show(ui, |ui| {
                    ui.set_width(rect.width());
                    add(ui)
                })
                .inner
        });
    let hidden = out.content_size.y - out.inner_rect.height() - out.state.clamped_offset().y;
    if hidden > 1.0 {
        let fade = area.with_min_y(area.bottom() - 28.0);
        kit::fade_out(ui.painter(), fade, bg);
    }
    (out.inner, out.content_size.y)
}

fn banner(ui: &mut Ui, glyph: &str, text: &str, action: Option<&str>) -> bool {
    let origin = ui.cursor().min;
    let width = ui.available_width();
    let mut child = ui.new_child(UiBuilder::new().id_salt(text));
    let bg = theme::mix(Tone::panel().bg, WARN, 0.2);
    let tone = Tone::on(bg);
    tone.install(&mut child);
    let action_w = if action.is_some() { 120.0 } else { 0.0 };
    let body = kit::para(
        ui,
        text,
        regular(13.0),
        tone.ink,
        width - 2.0 * PAD - 24.0 - action_w,
    );
    let height = (body.size().y + 18.0).max(40.0);
    let rect = Rect::from_min_size(origin, vec2(width, height));
    let r = if origin.y > 0.0 { 0 } else { SURFACE_ROUNDING };
    let corners = CornerRadius {
        nw: r,
        ne: r,
        ..CornerRadius::ZERO
    };
    let painter = ui.painter();
    painter.rect_filled(rect, corners, bg);
    let y = rect.center().y;
    kit::icon(painter, pos2(rect.left() + PAD + 8.0, y), glyph, 17.0, WARN);
    kit::centred_y(painter, rect.left() + PAD + 26.0, y, body);
    let mut clicked = false;
    if let Some(label) = action {
        let slot = Rect::from_min_max(rect.min, pos2(rect.right() - 12.0, rect.bottom()));
        let mut slot = child.new_child(
            UiBuilder::new()
                .max_rect(slot)
                .layout(Layout::right_to_left(Align::Center)),
        );
        clicked = button(&mut slot, "", label, Look::Soft).clicked();
    }
    ui.allocate_rect(rect, Sense::hover());
    clicked
}

fn rate_limit_hero(ui: &Ui, at: egui::Pos2, width: f32, wait: Option<Duration>) {
    let tone = Tone::of(ui);
    market::hero(
        ui,
        at,
        width,
        &Hero {
            number: &whole_secs(wait.unwrap_or_default()).to_string(),
            over: "rate limited",
            unit: "seconds to go",
            color: WARN,
            coin: "",
            worth: Vec::new(),
        },
    );
    let text =
        "The trade site asked us to slow down. The search runs by itself when the wait is over.";
    let text = kit::para(ui, text, regular(14.0), tone.ink2, width.min(380.0));
    ui.painter()
        .galley(at + vec2(0.0, HERO_H + 16.0), text, tone.ink2);
}

fn estimate_hero(ui: &Ui, at: egui::Pos2, width: f32, e: &trade_api::PriceEstimate) {
    let number = if e.max > e.min {
        format!("{}–{}", fmt_amount(e.min), fmt_amount(e.max))
    } else {
        fmt_amount(e.min)
    };
    let sure = e.confidence.map_or_default(|c| format!(", {c:.0}% sure"));
    market::hero(
        ui,
        at,
        width,
        &Hero {
            number: &number,
            over: &format!("poeprices estimate{sure}"),
            unit: &e.currency,
            color: theme::affix_blue(),
            coin: &e.currency,
            worth: Vec::new(),
        },
    );
}

fn whole_secs(d: Duration) -> u64 {
    (d.as_millis() as u64).div_ceil(1000)
}

fn split_hint(hint: &str) -> (&str, &str) {
    hint.split_once(" — ").unwrap_or(("No item copied", hint))
}

fn capitalised(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map_or_else(String::new, |c| {
        c.to_uppercase().collect::<String>() + chars.as_str()
    })
}

fn inspect_target(ctx: &egui::Context, hovered: Option<usize>) -> Option<usize> {
    let key = Id::unique("inspect-since");
    let now = ctx.input(|i| i.time);
    let Some(index) = hovered else {
        ctx.data_mut(|d| d.remove::<f64>(key));
        return None;
    };
    let since = ctx.data_mut(|d| *d.get_temp_mut_or(key, now));
    let left = INSPECT_DELAY - (now - since);
    if left > 0.0 {
        ctx.request_repaint_after(Duration::from_secs_f64(left));
        return None;
    }
    Some(index)
}
