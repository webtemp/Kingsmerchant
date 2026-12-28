mod filters;
mod item_card;
mod kit;
mod listings;
mod plate;
mod settings;
mod theme;
mod toast;

use std::time::Instant;

use egui::{pos2, vec2, Align2, Color32, Context, CursorIcon, Pos2, Rect, Sense, Ui, Vec2};
use egui_phosphor::regular as ph;

use crate::looks::common::links::percent_encode;
use crate::looks::{surface_area, Design, SurfaceFrame};
use crate::model::{ExchangePhase, Phase, PriceMode, ScoutPhase};
use crate::{CopyStatus, QuickModeApp, Surface, FILTER_DEBOUNCE};

use kit::{body, line, put, strong, write, Explain, Tone, PAD};
use settings::SettingsTab;
use theme::{active, Theme, BAD, GOOD, WARN};

const BAR_H: f32 = 32.0;
const NOTICE_H: f32 = 30.0;
const _: () = assert!(plate::PLATE_H + BAR_H == FOLDED_HEIGHT as f32);

#[derive(Default)]
struct Outcome {
    copied: Option<String>,
    open_url: Option<String>,
    teleport: Option<String>,
    page: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Drawer {
    #[default]
    Closed,
    Listings,
    Filters,
    Item,
    League,
}

impl Drawer {
    fn from_config(id: &str) -> Self {
        match id {
            "filters" => Drawer::Filters,
            "item" => Drawer::Item,
            "price" => Drawer::Closed,
            _ => Drawer::Listings,
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    drawer: Drawer,
    drawer_item: Option<u64>,
    focused_listing: usize,
    // The search it belongs to, and the tallest preview shown for it.
    pane: (u64, f32),
    settings_tab: SettingsTab,
    // HSV kept beside the hex so hue survives greys.
    swatch: Option<(usize, [f32; 3])>,
}

const FOLDED_HEIGHT: u32 = 150;
const SURFACE_ROUNDING: u8 = 8;
// Above the overlay's 8px resize deadband.
const HEIGHT_STEP: f32 = 10.0;
const MAX_SURFACE_HEIGHT: f32 = 1300.0;

type Screens<'a> = super::Screens<'a, Theme>;

pub(super) const DESIGN: Design = Design {
    id: "strip",
    name: "Strip",
    line: "A slim price bar with sections that fold away. For a tidy screen.",
    picture: include_bytes!("picture.png"),
    style: kit::configure_style,
    width: |_, surface| match surface {
        Surface::Popup | Surface::Settings => 640,
        Surface::Toast => 340,
    },
    show,
    resting_height: Some(FOLDED_HEIGHT),
};

fn show(app: &mut QuickModeApp, ctx: &Context, surface: Surface, width: f32) -> SurfaceFrame {
    let theme = Theme::from_config(&app.config.theme);
    let mut screens = Screens { app, theme };
    let area = surface_area().show(ctx, |ui| {
        ui.set_min_width(width);
        ui.set_max_width(width);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let under = ui.painter().add(egui::Shape::Noop);
        let content = ui.scope(|ui| screens.draw(surface, ui)).response.rect;
        let height = (content.height() / HEIGHT_STEP).ceil() * HEIGHT_STEP;
        ui.add_space(height - content.height());
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
        ui.painter().set(
            under,
            egui::epaint::RectShape::filled(rect, SURFACE_ROUNDING, theme.overlay_fill),
        );
        ui.painter().rect_stroke(
            rect.shrink(0.5),
            SURFACE_ROUNDING,
            egui::Stroke::new(1.0_f32, theme.overlay_stroke),
            egui::StrokeKind::Middle,
        );
        rect
    });
    let mut visible = area.inner;
    visible.set_height(visible.height().min(MAX_SURFACE_HEIGHT));
    kit::remember_surface(ctx, visible);
    SurfaceFrame {
        height: area.inner.height(),
        ..SurfaceFrame::of(&area.response)
    }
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
        // Install the user's palette for this frame so the accent helpers read it.
        theme::set_active(self.theme);
        self.settle_drawer();

        let mut out = Outcome::default();
        let asks = self.asks();
        self.plate(ui, &ctx, &asks);
        self.bar(ui, asks.len(), &mut out);

        let mut apply_now = false;
        match self.open_drawer() {
            Drawer::Closed => {}
            Drawer::Listings => drawer(ui, |ui| self.listings_drawer(ui, &mut out)),
            Drawer::Filters => drawer(ui, |ui| apply_now = self.filters_drawer(ui)),
            Drawer::Item => drawer(ui, |ui| self.item_drawer(ui, &ctx, &mut out)),
            Drawer::League => drawer(ui, |ui| self.league_drawer(ui, &ctx)),
        }
        self.notices(ui);

        // Filter edits re-run the search after a debounce; "Apply now" is immediate.
        if self.app.mode == PriceMode::Item {
            let due = self.app.filter_changed_at + FILTER_DEBOUNCE;
            let debounced = self.app.filter_dirty
                && Instant::now() >= due
                && !matches!(self.app.phase, Phase::Loading);
            if apply_now || debounced {
                self.app.rerun_query(&ctx);
            } else if self.app.filter_dirty {
                self.app.wake_at(&ctx, due);
            }
        }

        if let Some(label) = out.copied {
            self.app.copy_status = Some(CopyStatus::Sent(label));
        }
        if let Some(page) = out.page {
            self.app.looks.strip.focused_listing = 0;
            self.app.turn_to(page, &ctx);
        }
        if let Some(url) = out.open_url {
            match platform::open_url(&url) {
                // Hide the popup so the browser comes forward over our overlay.
                Ok(()) => self.app.close_requested = true,
                Err(e) => tracing::warn!(error = %e, "xdg-open failed"),
            }
        }
        if let Some(token) = out.teleport {
            self.app.spawn_teleport(token, &ctx);
            // Hide immediately so the overlay is gone the moment you click — the
            // teleport itself runs in the background. If it fails, the result
            // handler re-opens the popup with the error.
            self.app.close_requested = true;
        }
    }

    fn settle_drawer(&mut self) {
        if self.app.looks.strip.drawer_item != self.app.last_query_hash {
            self.app.looks.strip.drawer_item = self.app.last_query_hash;
            self.app.looks.strip.drawer = Drawer::from_config(&self.app.config.unfold);
            self.app.looks.strip.focused_listing = 0;
        }
    }

    fn has_drawer(&self, drawer: Drawer) -> bool {
        match (drawer, self.app.mode) {
            (Drawer::Closed | Drawer::Item, _) => true,
            (Drawer::League, _) => !self.app.leagues.is_empty(),
            (Drawer::Listings | Drawer::Filters, PriceMode::Item) => self.app.item.is_some(),
            (Drawer::Listings, PriceMode::Exchange) => self.on_exchange(),
            (Drawer::Filters, PriceMode::Exchange) => false,
        }
    }

    fn on_exchange(&self) -> bool {
        matches!(
            self.app.scout_phase,
            ScoutPhase::NotFound | ScoutPhase::Failed(_)
        )
    }

    fn open_drawer(&self) -> Drawer {
        if self.has_drawer(self.app.looks.strip.drawer) {
            self.app.looks.strip.drawer
        } else {
            Drawer::Closed
        }
    }

    fn bar(&mut self, ui: &mut Ui, asks: usize, out: &mut Outcome) {
        let theme = active();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), BAR_H), Sense::hover());
        let open = self.open_drawer();
        let folded = open == Drawer::Closed && self.notice_count() == 0;
        let round = if folded { SURFACE_ROUNDING } else { 0 };
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius {
                sw: round,
                se: round,
                ..egui::CornerRadius::ZERO
            },
            theme.bar,
        );

        let mut x = rect.left();
        let filters = self.active_filter_count();
        let tabs = [
            (Drawer::Listings, "Listings", asks),
            (Drawer::Filters, "Filters", filters),
            (Drawer::Item, "Item", 0),
        ];
        for (drawer, label, count) in tabs {
            let enabled = self.has_drawer(drawer);
            if !enabled && self.app.mode == PriceMode::Exchange {
                continue;
            }
            let count = (enabled && count > 0).then(|| count.to_string());
            let tab = Tab {
                label,
                count: count.as_deref(),
                open: open == drawer,
                enabled,
            };
            let (next, clicked) = tab.show(ui, pos2(x, rect.top()));
            x = next;
            if clicked {
                self.toggle_drawer(drawer);
            }
        }

        let (label, tip) = match self.app.mode {
            PriceMode::Item => ("Trade site", "Open this exact search in your browser"),
            PriceMode::Exchange => ("Exchange", "Open the currency exchange in your browser"),
        };
        let galley = line(
            ui,
            &format!("{label} {}", ph::ARROW_UP_RIGHT),
            body(14.5),
            theme.dim,
            f32::INFINITY,
        );
        let link = Rect::from_min_max(
            pos2(rect.right() - PAD - galley.size().x - 8.0, rect.top()),
            rect.max,
        );
        let response = ui
            .interact(link, ui.scope_id().with("trade-link"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .tip(tip);
        let galley = if response.hovered() {
            line(
                ui,
                &format!("{label} {}", ph::ARROW_UP_RIGHT),
                body(14.5),
                theme.ink,
                f32::INFINITY,
            )
        } else {
            galley
        };
        put(
            ui,
            pos2(link.left() + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            galley,
        );
        if response.clicked() {
            out.open_url = Some(self.browser_url());
        }

        let league = self.app.config.league.clone();
        let tab = Tab {
            label: &league,
            count: None,
            open: open == Drawer::League,
            enabled: self.has_drawer(Drawer::League),
        };
        let left = (link.left() - tab.width(ui)).max(x);
        if tab.show(ui, pos2(left, rect.top())).1 {
            self.toggle_drawer(Drawer::League);
        }
    }

    fn toggle_drawer(&mut self, drawer: Drawer) {
        self.app.looks.strip.drawer = if self.open_drawer() == drawer {
            Drawer::Closed
        } else {
            drawer
        };
    }

    fn browser_url(&self) -> String {
        if self.app.mode == PriceMode::Item {
            return self.app.trade_url();
        }
        let league = percent_encode(&self.app.config.league);
        let base = format!("https://www.pathofexile.com/trade2/exchange/poe2/{league}");
        match &self.app.exchange_phase {
            ExchangePhase::Done(ex) if self.on_exchange() => format!("{base}/{}", ex.id),
            _ => base,
        }
    }

    fn notice_count(&self) -> usize {
        usize::from(self.app.config_file.invalid().is_some())
            + usize::from(self.app.copy_status.is_some())
            + usize::from(self.stray_rate_limit().is_some())
    }

    fn notices(&mut self, ui: &mut Ui) {
        if self.app.config_file.invalid().is_some()
            && notice(
                ui,
                ph::WARNING,
                WARN,
                "config.json is invalid, so changes aren't being saved.",
                Some("Fix in Settings"),
            )
        {
            self.app.settings_requested = true;
        }
        if let Some(secs) = self.stray_rate_limit() {
            notice(
                ui,
                ph::HOURGLASS,
                WARN,
                &format!("Rate limited by the trade site for another {secs} s."),
                None,
            );
        }
        match &self.app.copy_status {
            Some(CopyStatus::Sent(what)) => {
                let text = format!("Sent to the game: {what}");
                notice(ui, ph::CHECK_CIRCLE, GOOD, &text, None);
            }
            Some(CopyStatus::Failed(error)) => {
                notice(ui, ph::WARNING, BAD, error, None);
            }
            None => {}
        }
    }

    fn anonymous_text(&self) -> Option<String> {
        let reason = self.app.results_anonymous?;
        Some(format!(
            "Anonymous results: POESESSID {reason}. Hideout teleport needs it, set it in Settings."
        ))
    }

    fn league_drawer(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let mut chosen = self.app.config.league.clone();
        if league_choices(ui, &mut chosen, &self.app.leagues) {
            self.app.config.league.clone_from(&chosen);
            // An explicit pick pins the league (stops auto-resolve on restart).
            self.app.config.league_pinned = true;
            if let Err(e) = self.app.config_file.save_implicit(&self.app.config) {
                tracing::warn!(error = %e, "could not save config");
            }
            self.app.client.set_league(chosen);
            self.app.looks.strip.drawer = Drawer::Closed;
            // Re-price under the new league, keeping any detailed-mode filters.
            self.app.rerun_query(ctx);
        }
    }
}

fn league_choices(ui: &mut Ui, league: &mut String, leagues: &[trade_api::League]) -> bool {
    let theme = active();
    let mut changed = false;
    let width = (ui.available_width() - 8.0) / 2.0;
    for pair in leagues.chunks(2) {
        kit::row(ui, 28.0, |ui, rect| {
            for (i, lg) in pair.iter().enumerate() {
                let left = rect.left() + i as f32 * (width + 8.0);
                let cell = Rect::from_min_size(pos2(left, rect.top()), vec2(width, 26.0));
                let response = ui
                    .interact(cell, ui.scope_id().with(("league", &lg.id)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                let picked = *league == lg.id;
                let ink = if picked || response.hovered() {
                    theme.ink
                } else {
                    theme.dim
                };
                if picked || response.hovered() {
                    ui.painter()
                        .rect_filled(cell, kit::RADIUS, theme.key(response.hovered()));
                }
                let font = if picked { strong(14.5) } else { body(14.5) };
                let name = line(ui, &lg.text, font, ink, width - 40.0);
                put(
                    ui,
                    pos2(cell.left() + 10.0, cell.center().y),
                    Align2::LEFT_CENTER,
                    name,
                );
                if picked {
                    write(
                        ui,
                        pos2(cell.right() - 10.0, cell.center().y),
                        Align2::RIGHT_CENTER,
                        ph::CHECK,
                        body(14.5),
                        theme.ink,
                    );
                }
                if response.clicked() && !picked {
                    league.clone_from(&lg.id);
                    changed = true;
                }
            }
        });
    }
    changed
}

fn drawer(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(PAD as i8, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

fn notice(ui: &mut Ui, icon: &str, color: Color32, text: &str, action: Option<&str>) -> bool {
    let theme = active();
    let mut clicked = false;
    kit::row(ui, NOTICE_H, |ui, rect| {
        ui.painter()
            .rect_filled(rect.with_max_y(rect.top() + 1.0), 0.0, theme.bar);
        let mid = rect.center().y;
        write(
            ui,
            pos2(rect.left() + PAD, mid),
            Align2::LEFT_CENTER,
            icon,
            body(16.0),
            color,
        );
        let mut right = rect.right() - PAD;
        if let Some(action) = action {
            let area = rect.with_max_x(right);
            kit::rtl(ui, area, 0.0, |ui| {
                let response = kit::button(ui, action, Tone::Plain);
                right = response.rect.left() - 8.0;
                clicked = response.clicked();
            });
        }
        let left = rect.left() + PAD + 24.0;
        let galley = line(ui, text, body(14.0), theme.ink, right - left);
        let elided = galley.elided;
        let shown = put(ui, pos2(left, mid), Align2::LEFT_CENTER, galley);
        if elided {
            ui.interact(shown, ui.scope_id().with(("notice", icon)), Sense::hover())
                .tip(text);
        }
    });
    clicked
}

struct Tab<'a> {
    label: &'a str,
    count: Option<&'a str>,
    open: bool,
    enabled: bool,
}

impl Tab<'_> {
    const GAP: f32 = 6.0;
    const MAX_LABEL: f32 = 150.0;

    fn parts(&self, ui: &Ui, ink: Color32) -> [Option<std::sync::Arc<egui::Galley>>; 3] {
        let theme = active();
        let font = if self.open { strong(14.5) } else { body(14.5) };
        let caret = if self.open {
            ph::CARET_UP
        } else {
            ph::CARET_DOWN
        };
        [
            Some(line(ui, self.label, font, ink, Self::MAX_LABEL)),
            self.count
                .map(|n| line(ui, n, body(14.5), theme.dim, f32::INFINITY)),
            self.enabled
                .then(|| line(ui, caret, body(11.0), theme.dim, f32::INFINITY)),
        ]
    }

    fn width(&self, ui: &Ui) -> f32 {
        let parts = self.parts(ui, Color32::WHITE);
        let gaps = parts.iter().flatten().count().saturating_sub(1) as f32 * Self::GAP;
        let text: f32 = parts.iter().flatten().map(|g| g.size().x).sum();
        2.0 * PAD + gaps + text
    }

    fn show(&self, ui: &Ui, at: egui::Pos2) -> (f32, bool) {
        let theme = active();
        let rect = Rect::from_min_size(at, vec2(self.width(ui), BAR_H));
        let sense = if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui.interact(rect, ui.scope_id().with(("tab", self.label)), sense);
        let lit = self.enabled && response.hovered();
        if self.open {
            ui.painter()
                .rect_filled(rect, 0.0, self::theme::active().overlay_fill.to_opaque());
        }
        let ink = match (self.enabled, self.open || lit) {
            (false, _) => theme.faint,
            (true, true) => theme.ink,
            (true, false) => theme::mix(theme.ink, theme.dim, 0.4),
        };
        let mut x = rect.left() + PAD;
        for part in self.parts(ui, ink).into_iter().flatten() {
            x = put(ui, pos2(x, rect.center().y), Align2::LEFT_CENTER, part).right() + Self::GAP;
        }
        let clicked = response.clicked();
        if self.enabled {
            response.on_hover_cursor(CursorIcon::PointingHand);
        }
        (rect.right(), clicked)
    }
}
