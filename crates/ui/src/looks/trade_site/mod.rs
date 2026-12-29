mod exchange;
mod filters;
mod item_card;
mod kit;
mod paint;
mod results;
mod settings;
mod theme;
mod toast;
mod verdict;

use std::time::Instant;

use egui::{pos2, vec2, Align, Context, Rect, Sense, TextEdit, Ui, UiBuilder};
use egui_phosphor::fill as ph;

use crate::looks::common::dropdown;
use crate::looks::common::field::hint;
use crate::looks::common::links::exchange_page_url;
use crate::looks::common::tips;
use crate::looks::{surface_area, Design, SurfaceFrame, LOOK_TIP};
use crate::model::{capitalised, Phase, PriceMode, View};
use crate::{CopyStatus, QuickModeApp, Surface, FILTER_DEBOUNCE, SHOWN};

use item_card::{float_card, item_facts};
use kit::{
    button, button_width, cut_right, lingering, notice, owned, press, select, select_box, tip,
    Kind, Mark, Tab, TABS,
};
use results::{ghosts, Acts};
use settings::{SettingsTab, TRADE_STATUSES};
use theme::{field, Theme, CREAM, DANGER, HINT, TEXT, WARN};
use verdict::message;

const TALL: f32 = 990.0;
const LEAST_LIST: f32 = 320.0;
const SURFACE_MAX_HEIGHT: f32 = 1300.0;
const WIDE: u32 = 1024;
const NARROW: u32 = 660;

pub(super) struct State {
    filters_open: bool,
    misc_open: bool,
    trade_open: bool,
    short_rows: bool,
    list_height: Option<f32>,
    settings_tab: SettingsTab,
    picked_colour: usize,
}

impl Default for State {
    fn default() -> Self {
        State {
            filters_open: true,
            misc_open: false,
            trade_open: false,
            short_rows: false,
            list_height: None,
            settings_tab: SettingsTab::default(),
            picked_colour: 0,
        }
    }
}

type Screens<'a> = super::Screens<'a, Theme>;

pub(super) const DESIGN: Design = Design {
    id: "trade-site",
    name: "Trade Site",
    line: "Laid out like the official trade site, item cards and all.",
    picture: include_bytes!("picture.png"),
    style: paint::configure_style,
    width: |app, surface| match surface {
        Surface::Popup if app.item.is_none() => NARROW,
        Surface::Popup if app.mode == PriceMode::Exchange => 780,
        Surface::Popup => WIDE,
        Surface::Settings => 740,
        Surface::Toast => 340,
    },
    show,
    resting_height: None,
};

fn show(app: &mut QuickModeApp, ctx: &Context, surface: Surface, width: f32) -> SurfaceFrame {
    let theme = Theme::from_config(&app.config.theme);
    let mut screens = Screens { app, theme };
    let area = surface_area().fade_in(false).show(ctx, |ui| {
        ui.set_max_width(width);
        egui::Frame::NONE.inner_margin(1.0).show(ui, |ui| {
            ui.set_width(width - 2.0);
            screens.draw(surface, ui);
        });
    });
    let rect = area.response.rect;
    let back = ctx.layer_painter(egui::LayerId::background());
    let head = if surface == Surface::Toast {
        toast::HEAD
    } else {
        TABS
    };
    paint::surface_frame(&back, rect, head);
    let visible = vec2(width, rect.height().min(SURFACE_MAX_HEIGHT));
    kit::set_surface_rect(ctx, Rect::from_min_size(egui::Pos2::ZERO, visible));
    SurfaceFrame::of(&area.response)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Go {
    Search,
    Bulk,
    Text,
    Craft,
    Settings,
    Looks,
    Close,
}

impl Screens<'_> {
    fn draw(&mut self, surface: Surface, ui: &mut Ui) {
        match surface {
            Surface::Popup => self.content(ui),
            Surface::Settings => self.settings_content(ui),
            Surface::Toast => self.toast_content(ui),
        }
    }

    fn content(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        theme::install(&ctx, self.theme);
        self.tab_row(ui);
        self.search_row(ui, &ctx);
        self.warnings(ui);
        if self.app.mode == PriceMode::Item {
            self.run_due_search(&ctx);
        }
        let acts = match self.app.view {
            View::Text => {
                self.text_page(ui, &ctx);
                Acts::default()
            }
            View::Item if self.app.item.is_none() => {
                self.no_item(ui, &ctx);
                Acts::default()
            }
            View::Item => self.priced_page(ui, &ctx),
        };
        self.finish(acts, &ctx);
    }

    fn tab_row(&mut self, ui: &mut Ui) {
        let size = vec2(ui.available_width(), TABS + 1.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let under = rect.with_min_y(rect.bottom() - 1.0);
        ui.painter().rect_filled(under, 0.0, theme::tab());
        let text = self.app.view == View::Text;
        let bulk = self.app.mode == PriceMode::Exchange;
        let mut go = None;
        let mut left = rect.left();
        let search_hint = match (bulk, text) {
            (true, _) => "Open the official item search in your browser",
            (_, true) => "Back to the price, without searching",
            _ => "",
        };
        let bulk_hint = match (bulk, text) {
            (false, _) => "Open the official bulk exchange in your browser",
            (_, true) => "Back to the price, without searching",
            _ => "",
        };
        for (to, mark, word, on, hint) in [
            (
                Go::Search,
                Mark::Glyph(ph::MAGNIFYING_GLASS),
                "Search Listed Items",
                !text && !bulk,
                search_hint,
            ),
            (
                Go::Bulk,
                Mark::Swap,
                "Bulk Item Exchange",
                !text && bulk,
                bulk_hint,
            ),
            (
                Go::Text,
                Mark::Glyph(ph::SCROLL),
                "Item Text",
                text,
                "See or edit the copied text, or read the clipboard",
            ),
        ] {
            let tab = Tab { mark, word, on };
            let resp = tab.show(ui, left, rect.top(), word);
            tip(ui, &resp, hint);
            if resp.clicked() {
                go = Some(to);
            }
            left += tab.width(ui);
        }
        let wide = rect.width() > 1000.0;
        let priced = self.app.item.is_some() && !bulk;
        let mut right = rect.right();
        for (to, mark, word, hint) in [
            (Go::Close, Mark::Cross, "", "Close (Esc, or click outside)"),
            (Go::Looks, Mark::Glyph(ph::PALETTE), "Look", LOOK_TIP),
            (
                Go::Settings,
                Mark::Glyph(ph::GEAR_SIX),
                "Settings",
                "Settings",
            ),
            (
                Go::Craft,
                Mark::Glyph(ph::HAMMER),
                "Craft of Exile",
                "Open this item in the Craft of Exile simulator",
            ),
        ] {
            if to == Go::Craft && !priced {
                continue;
            }
            let word = if wide { word } else { "" };
            let tab = Tab {
                mark,
                word,
                on: false,
            };
            right -= tab.width(ui);
            let resp = tab.show(ui, right, rect.top(), hint);
            if word.is_empty() || to == Go::Craft {
                tip(ui, &resp, hint);
            }
            if resp.clicked() {
                go = Some(to);
            }
        }
        if let Some(to) = go {
            self.go(to);
        }
    }

    fn go(&mut self, to: Go) {
        let bulk = self.app.mode == PriceMode::Exchange;
        match to {
            Go::Close => self.app.close_requested = true,
            Go::Settings => self.app.settings_requested = true,
            Go::Looks => self.app.open_look_picker(),
            Go::Text => self.app.view = View::Text,
            Go::Search if !bulk => self.app.view = View::Item,
            Go::Bulk if bulk => self.app.view = View::Item,
            Go::Search => {
                let url = self.app.trade_url();
                self.open_link(&url);
            }
            Go::Bulk => {
                let url = exchange_page_url(&self.app.config.league);
                self.open_link(&url);
            }
            Go::Craft => {
                let url = self.app.craft_of_exile_url();
                self.open_link(&url);
            }
        }
    }

    fn search_row(&mut self, ui: &mut Ui, ctx: &Context) {
        let size = vec2(ui.available_width(), 41.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let mut line = rect.shrink2(vec2(9.0, 6.0));
        let third = if rect.width() > 1000.0 { 205.0 } else { 172.0 };
        let status = cut_right(&mut line, third);
        let league = cut_right(&mut line, third);

        let resp = press(ui, line, ui.scope_id().with("searched-item"));
        let item = self.app.item.as_ref();
        let names = item.map(|i| {
            let names = [i.name.as_deref(), i.base_type.as_deref()];
            names.into_iter().flatten().collect::<Vec<_>>().join(" ")
        });
        let (words, color) = match &names {
            Some(names) => (names.as_str(), TEXT),
            None => ("Search Items\u{2026}", HINT),
        };
        let open = self.app.view == View::Text;
        let hot = resp.hovered();
        select_box(ui, line, words, Align::Min, open, hot, color);
        if resp.clicked() {
            self.app.view = if open { View::Item } else { View::Text };
        }
        if let (Some(item), true) = (item, lingering(ui, &resp)) {
            let facts = item_facts(item);
            float_card(ctx, &facts, line, line.left());
        }
        self.league_select(ui, league, ctx);

        let mut picked = self.app.config.trade_status.clone();
        let entries = owned(TRADE_STATUSES);
        let about = tips::sellers;
        let (changed, _) = select(
            ui,
            status,
            "status",
            Align::Min,
            &entries,
            &mut picked,
            about,
        );
        if changed {
            self.app.config.trade_status = picked;
            self.app.save_settings(None);
            self.app.rerun_query(ctx);
        }
    }

    // Switching re-prices the loaded item under the new league.
    fn league_select(&mut self, ui: &Ui, rect: Rect, ctx: &Context) {
        let mut chosen = self.app.config.league.clone();
        let entries = self.league_entries();
        let (changed, resp) = select(
            ui,
            rect,
            "league",
            Align::Min,
            &entries,
            &mut chosen,
            |_| "",
        );
        tip(ui, &resp, "Trade league");
        if changed {
            self.app.config.league.clone_from(&chosen);
            // An explicit pick pins the league (stops auto-resolve on restart).
            self.app.config.league_pinned = true;
            self.app.save_settings(None);
            self.app.client.set_league(chosen);
            self.app.rerun_query(ctx);
        }
    }

    fn league_entries(&self) -> Vec<(String, String)> {
        let known = self.app.leagues.iter();
        known.map(|l| (l.id.clone(), l.text.clone())).collect()
    }

    fn warnings(&mut self, ui: &mut Ui) {
        if self.app.config_file.invalid().is_some() {
            let words = "config.json is invalid, so nothing is saved. Click to fix it.";
            if notice(ui, kit::WARNING, words, WARN).clicked() {
                self.app.settings_requested = true;
            }
        }
        let told = self.counts_down() || self.app.pages.loading();
        if let (Some(wait), false) = (self.app.client.retry_in(), told) {
            let secs = (wait.as_millis() as u64).div_ceil(1000);
            let words = format!("Rate limited, the next search can go out in {secs}s");
            notice(ui, ph::HOURGLASS, &words, WARN);
        }
    }

    fn run_due_search(&mut self, ctx: &Context) {
        if !self.app.filter_dirty {
            return;
        }
        let due = self.app.filter_changed_at + FILTER_DEBOUNCE;
        if Instant::now() >= due && !matches!(self.app.phase, Phase::Loading) {
            self.app.rerun_query(ctx);
        } else {
            self.app.wake_at(ctx, due);
        }
    }

    fn between_items(&self) -> bool {
        self.app.awaiting_copy || self.app.hint.is_some()
    }

    fn priced_page(&mut self, ui: &mut Ui, ctx: &Context) -> Acts {
        let between = self.between_items();
        let page = ui.scope(|ui| {
            if between {
                ui.disable();
                ui.set_opacity(0.25);
            }
            match self.app.mode {
                PriceMode::Exchange => self.exchange_page(ui, ctx),
                PriceMode::Item => self.item_page(ui, ctx),
            }
        });
        if between {
            self.between_message(ctx, page.response.rect);
        }
        page.inner
    }

    fn item_page(&mut self, ui: &mut Ui, ctx: &Context) -> Acts {
        let open = self.app.looks.trade_site.filters_open;
        let entered = open && self.filter_panel(ui);
        if self.search_buttons(ui, ctx) || entered {
            self.app.rerun_query(ctx);
        } else if self.app.filter_dirty {
            let due = self.app.filter_changed_at + FILTER_DEBOUNCE;
            self.app.wake_at(ctx, due);
        }
        let pager = self.app.pager();
        let (words, listed) = match &self.app.phase {
            Phase::Done(pc) => {
                let shown = pc.cheapest(SHOWN).len();
                let words = if shown == 0 && pc.total > 0 {
                    format!("{} listed, unpriced", pc.total)
                } else {
                    Self::count_words(shown, pc.total)
                };
                (words, shown > 0 || pager.is_some())
            }
            _ => (String::new(), false),
        };
        self.results_bar(ui, &words, pager.as_ref());
        self.price_bar(ui);
        let room = (TALL - ui.cursor().top()).max(LEAST_LIST);
        if listed {
            return self.listings(ui, room);
        }
        if matches!(self.app.phase, Phase::Loading) {
            let height = self.list_height(room);
            ghosts(ui, height, "");
        }
        Acts::default()
    }

    fn list_height(&self, room: f32) -> f32 {
        let last = self.app.looks.trade_site.list_height;
        last.map_or(room, |height| height.min(room))
    }

    fn hint_words(&self) -> (String, String) {
        match &self.app.hint {
            Some(hint) => {
                let (title, under) = hint.split_once(" \u{2014} ").unwrap_or(("Missed", hint));
                (title.to_string(), capitalised(under))
            }
            None => (
                "Reading the item".to_string(),
                "Waiting for the game to copy it".to_string(),
            ),
        }
    }

    fn between_message(&mut self, ctx: &Context, page: Rect) {
        let (title, under) = self.hint_words();
        let missed = self.app.hint.is_some() && !self.app.awaiting_copy;
        let size = vec2(440.0, if missed { 172.0 } else { 126.0 });
        let min = pos2(page.center().x - size.x / 2.0, page.top() + 70.0);
        let rect = Rect::from_min_size(min.round(), size);
        egui::Area::new(egui::Id::unique("between-items"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.set_min_size(size);
                paint::float(ui.painter(), rect);
                let mut ui = ui.new_child(UiBuilder::new().max_rect(rect));
                let color = if missed { WARN } else { CREAM };
                message(&mut ui, &title, &under, color);
                if missed {
                    let word = "Back to the Last Item";
                    let gap = (size.x - button_width(&ui, word)) / 2.0;
                    let row = ui.horizontal(|ui| {
                        ui.add_space(gap);
                        button(ui, word, Kind::Search)
                    });
                    if row.inner.clicked() {
                        self.app.hint = None;
                        ctx.request_repaint();
                    }
                }
            });
    }

    fn no_item(&mut self, ui: &mut Ui, ctx: &Context) {
        let mut fresh = false;
        let (title, under, color) = if self.between_items() {
            let (title, under) = self.hint_words();
            let missed = self.app.hint.is_some() && !self.app.awaiting_copy;
            (title, under, if missed { WARN } else { CREAM })
        } else if let Phase::Failed(e) = &self.app.phase {
            let title = if e.starts_with("Not a POE2 item") {
                "Not an Item"
            } else if e.starts_with("Clipboard") {
                "Nothing to Read"
            } else {
                "The Search Failed"
            };
            let plain = e.strip_prefix("Not a POE2 item: ").unwrap_or(e);
            (title.to_string(), capitalised(plain), DANGER)
        } else {
            fresh = true;
            let key = &self.app.config.hotkey_quick;
            let under = format!("Hover an item in the game and press {key} to learn its price");
            ("Kingsmerchant".to_string(), under, theme::accent())
        };
        message(ui, &title, &under, color);
        ui.add_space(12.0);
        let size = vec2(ui.available_width(), 30.0);
        let (line, _) = ui.allocate_exact_size(size, Sense::hover());
        let spot = Rect::from_center_size(line.center(), vec2(250.0, 30.0));
        let read = kit::button_at(ui, spot, "Read Clipboard", Kind::Search, "read");
        tip(ui, &read, "Price the item text on the clipboard now");
        if read.clicked() {
            self.app.read_clipboard(ctx);
        }
        let (line, _) = ui.allocate_exact_size(vec2(size.x, 34.0), Sense::hover());
        if fresh {
            results::quiet(ui, line, concat!("Version ", env!("APP_VERSION")));
        }
        self.status_notice(ui);
    }

    fn status_notice(&self, ui: &mut Ui) {
        if let Some((icon, words, color)) = self.status_words() {
            notice(ui, icon, &words, color);
        }
    }

    fn text_page(&mut self, ui: &mut Ui, ctx: &Context) {
        egui::Frame::NONE
            .outer_margin(egui::Margin::symmetric(9, 2))
            .inner_margin(10.0)
            .fill(field())
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .scroll_source(dropdown::NO_DRAG)
                    .max_height(430.0)
                    .min_scrolled_height(430.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.add(
                            TextEdit::multiline(&mut self.app.item_text)
                                .desired_rows(14)
                                .desired_width(f32::INFINITY)
                                .frame(
                                    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(4, 2)),
                                )
                                .hint_text(hint(
                                    "Paste an item's text here",
                                    egui::TextStyle::Monospace.resolve(ui.style()),
                                    HINT,
                                ))
                                .font(egui::TextStyle::Monospace),
                        );
                    });
            });
        let size = vec2(ui.available_width(), 42.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let line = rect.shrink2(vec2(9.0, 6.0));
        let mut rest = line;
        let read = cut_right(&mut rest, 150.0);
        let price = Rect::from_center_size(line.center(), vec2(280.0, line.height()));
        if kit::button_at(ui, price, "Price This Text", Kind::Search, "price").clicked() {
            self.app.hint = None;
            self.app.view = View::Item;
            self.app.start_price_check(ctx);
        }
        if kit::button_at(ui, read, "Read Clipboard", Kind::Plain, "read").clicked() {
            self.app.read_clipboard(ctx);
        }
        self.status_notice(ui);
    }

    fn open_trade_site(&mut self) {
        // Built only on click: encoding the full query is costly.
        let url = match self.app.mode {
            PriceMode::Item => self.app.trade_url(),
            PriceMode::Exchange => self.exchange_link(),
        };
        self.open_link(&url);
    }

    fn open_link(&mut self, url: &str) {
        match platform::open_url(url) {
            // Hide the popup so the browser comes forward over our overlay.
            Ok(()) => self.app.close_requested = true,
            Err(e) => {
                tracing::warn!(error = %e, "xdg-open failed");
                self.app.copy_status = Some(CopyStatus::Failed(format!("No browser opened: {e}")));
            }
        }
    }

    fn finish(&mut self, acts: Acts, ctx: &Context) {
        if let Some(label) = acts.sent {
            self.app.copy_status = Some(CopyStatus::Sent(label));
        }
        if let Some(token) = acts.teleport {
            self.app.spawn_teleport(token, ctx);
            // The teleport runs on in the background; a failure re-opens the popup.
            self.app.close_requested = true;
        }
        if let Some(page) = acts.page {
            self.app.turn_to(page, ctx);
        }
    }
}
