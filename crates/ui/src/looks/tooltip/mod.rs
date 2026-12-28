mod exchange;
mod filters;
mod item_card;
mod kit;
mod listings;
mod paint;
mod settings;
mod theme;
mod toast;
mod verdict;

use std::time::Instant;

use egui::{vec2, Align, Context, Rect, Sense, TextEdit, Ui};
use egui_phosphor::regular as ph;

use crate::looks::common::dropdown::NO_DRAG;
use crate::looks::common::field;
use crate::looks::{surface_area, Design, SurfaceFrame, LOOK_TIP};
use crate::model::{Phase, PriceMode, View};
use crate::{CopyStatus, QuickModeApp, Surface, FILTER_DEBOUNCE, SHOWN};

use kit::{dropdown, hairline, icon_button, notice, seal_button, tip, word_button};
use listings::{ledger, ledger_skeleton, listing_rows, LedgerActions};
use settings::SettingsTab;
use theme::{faint, Theme, WARN};

const SURFACE_PADDING: f32 = 18.0;
const SURFACE_MAX_HEIGHT: f32 = 1300.0;

pub(super) struct State {
    lines_open: bool,
    more_filters: bool,
    settings_tab: SettingsTab,
    picked_colour: usize,
    hot_price: Option<(f64, String)>,
}

impl Default for State {
    fn default() -> Self {
        State {
            lines_open: true,
            more_filters: false,
            settings_tab: SettingsTab::default(),
            picked_colour: 0,
            hot_price: None,
        }
    }
}

type Screens<'a> = super::Screens<'a, Theme>;

pub(super) const DESIGN: Design = Design {
    id: "tooltip",
    name: "Tooltip",
    line: "Reads like an item tooltip, price first. For quick checks.",
    picture: include_bytes!("picture.png"),
    style: paint::configure_style,
    width: |_, surface| match surface {
        Surface::Popup => 500,
        Surface::Settings => 580,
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
        egui::Frame::NONE
            .inner_margin(egui::Margin {
                top: SURFACE_PADDING as i8,
                bottom: SURFACE_PADDING as i8 - 4,
                ..egui::Margin::same(SURFACE_PADDING as i8)
            })
            .show(ui, |ui| {
                ui.set_width(width - 2.0 * SURFACE_PADDING);
                screens.draw(surface, ui);
            });
    });
    let rect = area.response.rect;
    let back = ctx.layer_painter(egui::LayerId::background());
    paint::surface_frame(&back, rect, theme.overlay_fill, theme.overlay_stroke);
    let visible = vec2(width, rect.height().min(SURFACE_MAX_HEIGHT));
    kit::set_surface_rect(ctx, Rect::from_min_size(egui::Pos2::ZERO, visible));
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
        theme::install(&ctx, self.theme);
        self.top_bar(ui, &ctx);
        self.warnings(ui);
        self.plaque(ui, &ctx);
        if self.app.mode == PriceMode::Item {
            self.run_due_search(&ctx);
        }
        let mut acts = LedgerActions::default();
        match self.app.view {
            View::Text => self.text_page(ui, &ctx),
            View::Item if self.app.item.is_none() => {}
            View::Item => {
                acts = ui
                    .scope(|ui| {
                        if self.between_items() {
                            ui.disable();
                            ui.set_opacity(0.3);
                        }
                        match self.app.mode {
                            PriceMode::Exchange => self.exchange_content(ui, &ctx),
                            PriceMode::Item => self.item_content(ui, &ctx),
                        }
                    })
                    .inner;
            }
        }
        self.footer(ui, &ctx);
        self.finish(acts, &ctx);
    }

    fn top_bar(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.set_height(26.0);
            self.league_selector(ui, ctx);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if icon_button(ui, ph::X, "Close (Esc, or click outside)").clicked() {
                    self.app.close_requested = true;
                }
                if icon_button(ui, ph::GEAR_SIX, "Settings").clicked() {
                    self.app.settings_requested = true;
                }
                if icon_button(ui, ph::PALETTE, LOOK_TIP).clicked() {
                    self.app.open_look_picker();
                }
            });
        });
    }

    fn warnings(&mut self, ui: &mut Ui) {
        if self.app.config_file.invalid().is_some() {
            let words = "config.json is invalid, so nothing is saved. Click to fix it.";
            if notice(ui, ph::WARNING, words, WARN).clicked() {
                self.app.settings_requested = true;
            }
        }
        let told = self.plaque_counts_down() || self.app.pages.loading();
        if let (Some(wait), false) = (self.app.client.retry_in(), told) {
            let secs = (wait.as_millis() as u64).div_ceil(1000);
            let words = format!("Rate limited, the next search can go out in {secs}s");
            notice(ui, ph::HOURGLASS, &words, WARN);
        }
    }

    fn run_due_search(&mut self, ctx: &egui::Context) {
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

    fn item_content(&mut self, ui: &mut Ui, ctx: &egui::Context) -> LedgerActions {
        if self.filter_panel(ui) {
            self.app.rerun_query(ctx);
        } else if self.app.filter_dirty {
            self.app
                .wake_at(ctx, self.app.filter_changed_at + FILTER_DEBOUNCE);
        }
        hairline(ui, 9.0);
        if let Some(pager) = self.app.pager() {
            return self.paged_ledger(ui, &pager);
        }
        match &self.app.phase {
            Phase::Loading => {
                self.ledger_header(ui, "Looking through the listings");
                ledger_skeleton(ui);
                LedgerActions::default()
            }
            Phase::Done(pc) if pc.median_price().is_some() => {
                let rows = listing_rows(&pc.cheapest(SHOWN));
                let total = pc.total.max(rows.len() as u64);
                let words = if total <= SHOWN as u64 {
                    format!("All {total} listed")
                } else {
                    format!("Cheapest {} of {total} listed", rows.len())
                };
                let to_settings = self.ledger_header(ui, &words);
                let acts = ledger(ui, &rows);
                self.app.settings_requested |= to_settings;
                acts
            }
            _ => {
                let words = match &self.app.phase {
                    Phase::Done(pc) if pc.total > 0 => format!("{} listed, unpriced", pc.total),
                    Phase::Done(_) => "None listed".to_string(),
                    _ => String::new(),
                };
                if self.app.copy_status.is_some() || !words.is_empty() {
                    let to_settings = self.ledger_header(ui, &words);
                    self.app.settings_requested |= to_settings;
                }
                LedgerActions::default()
            }
        }
    }

    fn between_items(&self) -> bool {
        self.app.awaiting_copy || self.app.hint.is_some()
    }

    fn text_page(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.add_space(10.0);
        let dark = egui::Color32::from_black_alpha(140);
        egui::Frame::NONE
            .fill(dark)
            .inner_margin(10.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .scroll_source(NO_DRAG)
                    .max_height(380.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.add(
                            TextEdit::multiline(&mut self.app.item_text)
                                .desired_rows(12)
                                .desired_width(f32::INFINITY)
                                .frame(
                                    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(4, 2)),
                                )
                                .hint_text(field::hint(
                                    "Paste an item's text here",
                                    egui::FontId::monospace(13.0),
                                    faint(),
                                ))
                                .font(egui::TextStyle::Monospace),
                        );
                    });
            });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if seal_button(ui, "Price this text", true).clicked() {
                self.app.hint = None;
                self.app.view = View::Item;
                self.app.start_price_check(ctx);
            }
            if seal_button(ui, "Read clipboard", false).clicked() {
                self.app.read_clipboard(ctx);
            }
        });
    }

    fn footer(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let ledger_shown = self.app.view == View::Item
            && match self.app.mode {
                PriceMode::Item => self.app.item.is_some(),
                PriceMode::Exchange => self.offers_listed(),
            };
        if let (false, Some((icon, words, color))) = (ledger_shown, self.status_words()) {
            notice(ui, icon, &words, color);
        }
        if self.app.item.is_some() || self.app.view == View::Text {
            ui.add_space(6.0);
            hairline(ui, 7.0);
        } else {
            ui.add_space(5.0);
        }
        let words = self.footer_words();
        let gaps = 22.0 * (words.len() as f32 - 1.0);
        let width: f32 = words
            .iter()
            .map(|(_, icon, word, _)| kit::word_width(ui, icon.is_some(), word))
            .sum();
        let lead = ((ui.available_width() - width - gaps) / 2.0).max(0.0);
        let mut picked = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 22.0;
            ui.set_height(28.0);
            let (rect, _) = ui.allocate_exact_size(vec2(lead, 1.0), Sense::hover());
            ui.advance_cursor_after_rect(Rect::from_min_max(rect.min, rect.max - vec2(22.0, 0.0)));
            for (link, icon, word, hint) in words {
                let resp = word_button(ui, icon, word);
                tip(ui, &resp, hint);
                if resp.clicked() {
                    picked = Some(link);
                }
            }
        });
        match picked {
            Some(Link::Trade) => {
                // Built only on click: encoding the full query is costly.
                let url = match self.app.mode {
                    PriceMode::Item => self.app.trade_url(),
                    PriceMode::Exchange => self.exchange_link(),
                };
                self.open_link(&url);
            }
            Some(Link::Craft) => {
                let url = self.app.craft_of_exile_url();
                self.open_link(&url);
            }
            Some(Link::Text) => self.app.view = View::Text,
            Some(Link::Item) => self.app.view = View::Item,
            Some(Link::Clipboard) => self.app.read_clipboard(ctx),
            None => {}
        }
    }

    fn footer_words(&self) -> Vec<FooterLink> {
        let mut words: Vec<FooterLink> = Vec::new();
        if self.app.item.is_none() && self.app.view == View::Item {
            words.push((
                Link::Clipboard,
                Some(ph::CLIPBOARD),
                "Read clipboard",
                "Price the item text on the clipboard now",
            ));
        }
        words.push(match self.app.mode {
            PriceMode::Item => (
                Link::Trade,
                Some(ph::ARROW_SQUARE_OUT),
                "Trade site",
                "Open this exact search in your browser",
            ),
            PriceMode::Exchange => (
                Link::Trade,
                Some(ph::ARROW_SQUARE_OUT),
                "Trade site",
                "Open the official currency exchange for this league",
            ),
        });
        if self.app.item.is_some() && self.app.mode == PriceMode::Item {
            words.push((
                Link::Craft,
                Some(ph::HAMMER),
                "Craft of Exile",
                "Open this item in the Craft of Exile simulator",
            ));
        }
        words.push(match self.app.view {
            View::Item => (
                Link::Text,
                Some(ph::SCROLL),
                "Item text",
                "See or edit the copied text, or read the clipboard",
            ),
            View::Text => (
                Link::Item,
                Some(ph::ARROW_LEFT),
                "Back",
                "Return to the price without searching",
            ),
        });
        words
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

    fn finish(&mut self, acts: LedgerActions, ctx: &egui::Context) {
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
        if acts.hot != self.app.looks.tooltip.hot_price {
            self.app.looks.tooltip.hot_price = acts.hot;
            ctx.request_repaint();
        }
    }

    /// The league dropdown; switching re-prices the loaded item under the new league.
    fn league_selector(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let mut chosen = self.app.config.league.clone();
        let entries: Vec<_> = self
            .app
            .leagues
            .iter()
            .map(|l| (l.id.clone(), l.text.clone()))
            .collect();
        if entries.is_empty() {
            let _ = ui.label(&chosen);
            return;
        }
        let (changed, resp) = dropdown(ui, "league", &entries, &mut chosen, 260.0);
        tip(ui, &resp, "Trade league");
        if changed {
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
}

#[derive(Clone, Copy)]
enum Link {
    Trade,
    Craft,
    Text,
    Item,
    Clipboard,
}

type FooterLink = (Link, Option<&'static str>, &'static str, &'static str);
