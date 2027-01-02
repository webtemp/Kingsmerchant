mod advisor;
mod art;
mod craft;
mod exchange;
mod filters;
mod item_card;
mod kit;
mod listings;
mod origin;
mod settings;
mod theme;
mod toast;

use std::time::{Duration, Instant};

use egui::{pos2, vec2, Align2, Context, Id, Rect, Sense, Ui};
use egui_phosphor::fill as ph;

use crate::looks::common::dropdown;
use crate::looks::{surface_area, Design, SurfaceFrame, LOOK_TIP};
use crate::model::{fmt_amount, fmt_figure, ExchangePhase, Phase, PriceMode, ScoutPhase, View};
use crate::{CopyStatus, QuickModeApp, Surface, FILTER_DEBOUNCE};

pub(super) use kit::{CAPS_FACE, TEXT_FACE};

use kit::{
    button_at, caps, crown, disc, icon_button, plain, prose, runs, write, Crown, Disc, Glow,
    IconButton, ASH, BAD, GOOD, PAD, SOOT, TAN, VALUE, WARN,
};
use listings::{ghost_rows, show_page, show_results};
use origin::capitalised;
use theme::Theme;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Filters(FilterTab),
    Text,
}

struct Headline {
    title: String,
    caption: String,
    coin: Option<String>,
    amount: Option<f64>,
    lit: bool,
    busy: bool,
    waited: Option<Duration>,
}

impl Headline {
    fn quiet(title: &str) -> Self {
        Headline {
            title: title.to_string(),
            caption: String::new(),
            coin: None,
            amount: None,
            lit: false,
            busy: false,
            waited: None,
        }
    }

    fn busy(title: &str) -> Self {
        Headline {
            busy: true,
            ..Self::quiet(title)
        }
    }

    fn price(coin: &str, amount: f64, name: &str, caption: String) -> Self {
        Headline {
            caption,
            coin: Some(coin.to_string()),
            amount: Some(amount),
            lit: true,
            ..Self::quiet(&format!("{} {name}", fmt_figure(amount)))
        }
    }
}

const CROWN_H: f32 = 92.0;
const PLAQUE: egui::Vec2 = vec2(480.0, 72.0);

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum FilterTab {
    #[default]
    General,
    Misc,
    Properties,
    Item,
}

#[derive(Default)]
pub(super) struct State {
    filter_tab: FilterTab,
    tabs: filters::Heights,
    advice: advisor::Place,
    items: u32,
}

impl State {
    pub(super) fn next_item(&mut self) {
        self.tabs = filters::Heights::default();
        self.items = self.items.wrapping_add(1);
        self.let_go();
    }

    pub(super) fn let_go(&mut self) {
        self.advice.room = None;
    }

    pub(super) fn held_height(&self) -> Option<f32> {
        self.advice.room
    }
}

type Screens<'a> = super::Screens<'a, Theme>;

pub(super) const DESIGN: Design = Design {
    id: "market",
    name: "Market",
    line: "Dressed like the game's own trade window. The one to start with.",
    picture: include_bytes!("picture.png"),
    style: kit::configure_style,
    width: |_, surface| match surface {
        Surface::Popup => 600,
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
        let (fill, stroke) = (theme.overlay_fill, theme.overlay_stroke);
        kit::surface_frame(ui, width, fill, stroke, |ui| screens.draw(surface, ui));
    });
    let frame = SurfaceFrame::of(&area.response);
    if surface == Surface::Popup {
        screens.hold_popup(frame.height);
    }
    frame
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
    fn content(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        theme::set_active(self.theme);
        ui.spacing_mut().item_spacing = vec2(6.0, 0.0);

        let headline = self.headline();
        let token = |id: &str| kit::coin(&ctx, id);
        let top = crown(
            ui,
            &Crown {
                title: &headline.title,
                coin: headline.coin.as_deref().map(token),
                lit: match (headline.lit, headline.busy) {
                    (true, _) => 1.0,
                    (false, true) => 0.65,
                    (false, false) => 0.0,
                },
                busy: headline.busy,
                waited: headline
                    .waited
                    .or(self.app.search_took.filter(|_| headline.lit)),
                height: CROWN_H,
                plaque: PLAQUE,
                well: true,
            },
        );
        if disc(
            ui,
            pos2(top.right() - 25.0, top.top() + 25.0),
            Disc::Close,
            "Close (Esc or click outside)",
        ) {
            self.app.close_requested = true;
        }
        if disc(
            ui,
            pos2(top.left() + 25.0, top.top() + 25.0),
            Disc::Gear,
            "Open settings",
        ) {
            self.app.settings_requested = true;
        }
        if disc(
            ui,
            pos2(top.left() + 60.0, top.top() + 25.0),
            Disc::Palette,
            LOOK_TIP,
        ) {
            self.app.open_look_picker();
        }

        let most = self.app.looks.tallest() - ui.cursor().top() - kit::EDGE;
        let item = self.app.looks.market.items;
        kit::scrolled(ui, ("body", item), most, |ui| {
            let margin = egui::Margin::symmetric(PAD as i8, 0);
            egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.body(ui, &ctx, &headline);
                ui.add_space(9.0);
                self.keep_scrolled(ui, most);
            });
        });
        self.stop_second_click(ui);
    }

    fn headline(&self) -> Headline {
        if self.app.awaiting_copy {
            return Headline::busy("Reading Item");
        }
        if self.app.item.is_none() {
            return Headline::quiet("Kingsmerchant");
        }
        let known = self.known_headline();
        match self.app.client.retry_in() {
            Some(wait) if !known.lit => {
                let secs = (wait.as_millis() as u64).div_ceil(1000);
                let lead = self.app.if_queued("Retry in", "Wait");
                Headline::quiet(&format!("{lead} {secs}s"))
            }
            _ => known,
        }
    }

    fn known_headline(&self) -> Headline {
        if matches!(self.app.phase, Phase::Failed(_)) {
            return Headline::quiet("Search Failed");
        }
        match self.app.mode {
            PriceMode::Item => match &self.app.phase {
                Phase::Done(pc) => self.app.asking_price(pc).map_or_else(
                    || {
                        Headline::quiet(if pc.total > 0 {
                            "No Price"
                        } else {
                            "No Listings"
                        })
                    },
                    |p| {
                        Headline::price(
                            &p.currency,
                            p.amount,
                            &capitalised(&p.currency),
                            capitalised(&self.app.asking_words(pc)),
                        )
                    },
                ),
                Phase::Loading => self.searching(),
                _ => Headline::quiet("Kingsmerchant"),
            },
            PriceMode::Exchange => self.exchange_headline(),
        }
    }

    fn searching(&self) -> Headline {
        Headline {
            waited: self.app.last_query_at.map(|at| at.elapsed()),
            ..Headline::busy("Searching")
        }
    }

    fn exchange_headline(&self) -> Headline {
        match (&self.app.scout_phase, &self.app.exchange_phase) {
            (ScoutPhase::Done(price), _) => {
                Headline::price("exalted", price.exalted, "Exalted", String::new())
            }
            (ScoutPhase::Loading, _) | (_, ExchangePhase::Loading) => self.searching(),
            (_, ExchangePhase::Done(ex)) => self.app.asking_offer(ex).map_or_else(
                || Headline::quiet("No Offers"),
                |m| {
                    let pay = exchange::pay_label(&ex.pay_currency);
                    Headline::price(
                        &ex.pay_currency,
                        m,
                        pay,
                        format!("{}, each", capitalised(&self.app.offer_words(ex))),
                    )
                },
            ),
            (_, ExchangePhase::Failed(_)) => Headline::quiet("Search Failed"),
            _ => Headline::quiet("Kingsmerchant"),
        }
    }

    fn body(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, headline: &Headline) {
        self.worth_row(ui, headline);
        self.under_plaque(ui, headline);
        self.config_invalid_banner(ui);
        if let (Some(hint), true) = (&self.app.hint, self.app.item.is_some()) {
            prose(ui, hint, WARN, 14.5, egui::Align::Center);
            ui.add_space(6.0);
        }

        if let Some(item) = &self.app.item {
            item_card::header(ui, item, self.app.icon_url.as_deref());
        }
        self.tab_row(ui);

        let mut copied: Option<String> = None;
        let mut open_trade: Option<String> = None;
        let mut teleport: Option<String> = None;
        if self.app.item.is_none() {
            self.no_item(ui, ctx);
        } else {
            match self.app.mode {
                PriceMode::Exchange => {
                    self.item_or_text(ui, ctx);
                    if let Phase::Failed(e) = &self.app.phase {
                        ui.add_space(10.0);
                        prose(ui, e, BAD, 14.5, egui::Align::Center);
                    } else {
                        self.exchange_content(ui, ctx, &mut copied, &mut open_trade);
                    }
                }
                PriceMode::Item => {
                    self.filter_body(ui, ctx);
                    self.craft_bar(ui, ctx);
                    let apply_now = self.search_row(ui);
                    let due = self.app.filter_changed_at + FILTER_DEBOUNCE;
                    let debounced = self.app.filter_dirty
                        && Instant::now() >= due
                        && !matches!(self.app.phase, Phase::Loading);
                    if apply_now {
                        self.app.rerun_query(ctx);
                    } else if debounced {
                        self.app.search_after_delay(ctx);
                    } else if self.app.filter_dirty {
                        self.app.wake_at(ctx, due);
                    }
                    if let Some(page) = self.item_results(ui, &mut copied, &mut teleport) {
                        self.app.turn_to(page, ctx);
                    }
                }
            }
        }

        if let Some(label) = copied {
            self.app.copy_status = Some(CopyStatus::Sent(label));
        }
        if let Some(url) = open_trade {
            self.open_and_close(&url);
        }
        if let Some(token) = teleport {
            self.app.spawn_teleport(token, ctx);
            // Hide immediately so the overlay is gone the moment you click — the
            // teleport itself runs in the background. If it fails, the result
            // handler re-opens the popup with the error.
            self.app.close_requested = true;
        }

        match &self.app.copy_status {
            Some(CopyStatus::Sent(what)) => {
                ui.add_space(6.0);
                prose(
                    ui,
                    &format!("Sent {what} to POE2"),
                    GOOD,
                    14.0,
                    egui::Align::Center,
                );
            }
            Some(CopyStatus::Failed(error)) => {
                ui.add_space(6.0);
                prose(ui, error, BAD, 14.0, egui::Align::Center);
            }
            None => {}
        }
    }

    fn item_results(
        &self,
        ui: &mut egui::Ui,
        copied: &mut Option<String>,
        teleport: &mut Option<String>,
    ) -> Option<usize> {
        let league = &self.app.config.league;
        let mut asked = None;
        match &self.app.phase {
            Phase::Idle => {}
            Phase::Loading => {
                let wait = self
                    .app
                    .client
                    .retry_in()
                    .map(|w| (w.as_millis() as u64).div_ceil(1000));
                let note = wait.map_or_else(
                    || "searching the market".to_string(),
                    |s| format!("rate limited by the trade site, retrying in {s}s"),
                );
                ghost_rows(ui, &note, league);
            }
            Phase::Failed(e) => {
                kit::market_bar(ui, "Search Results", "", league);
                ui.add_space(12.0);
                prose(ui, e, BAD, 14.5, egui::Align::Center);
                ui.add_space(6.0);
            }
            Phase::Done(pc) => {
                if let Some(pager) = self.app.pager() {
                    let page = self.app.shown_page();
                    asked = show_page(ui, page, &pager, league, copied, teleport);
                } else {
                    show_results(ui, pc, league, copied, teleport);
                }
                self.anonymous_results_banner(ui);
            }
        }
        asked
    }

    fn worth_row(&self, ui: &mut egui::Ui, headline: &Headline) {
        let advised = self.app.advisor_state().is_some();
        if self.app.item.is_none() || !(headline.lit || headline.busy || advised) {
            return;
        }
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        let (Some(amount), Some(own)) = (headline.amount, headline.coin.as_deref()) else {
            return;
        };
        let p = ui.painter();
        let parts: Vec<_> = self
            .app
            .price_elsewhere(own, amount)
            .into_iter()
            .map(|(id, figure)| {
                let name = format!(" {}", capitalised(id));
                let words = runs(
                    p,
                    &[(&figure, plain(18.0), VALUE), (&name, caps(15.5), TAN)],
                    row.width(),
                );
                (kit::coin(ui.ctx(), id), words)
            })
            .collect();
        let (coin, gap) = (26.0, 26.0);
        let total: f32 = parts.iter().map(|(_, w)| w.size().x + coin + 5.0).sum();
        let mut x = row.center().x - f32::midpoint(total, gap * (parts.len() as f32 - 1.0));
        let mid = row.center().y + 4.0;
        for (tex, words) in parts {
            kit::orb(p, pos2(x + coin * 0.5, mid), coin, tex);
            x += coin + 5.0;
            let width = words.size().x;
            kit::put_galley(p, pos2(x, mid), Align2::LEFT_CENTER, words);
            x += width + gap;
        }
    }

    fn under_plaque(&self, ui: &mut egui::Ui, headline: &Headline) {
        let idle = self.app.item.is_none();
        let searching = headline.busy && self.app.mode == PriceMode::Item;
        let estimate = self.app.estimate_loading || self.app.estimate.is_some();
        let advised = self.app.advisor_state().is_some();
        if !(idle || searching || estimate || advised) && headline.caption.is_empty() {
            ui.add_space(6.0);
            return;
        }
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        let mid = row.center().y + 1.0;
        let (words, color) = if idle {
            (&self.app.config.league, ASH)
        } else {
            (&headline.caption, TAN)
        };
        let at = pos2(row.center().x, mid);
        write(
            ui.painter(),
            at,
            Align2::CENTER_CENTER,
            words,
            caps(15.0),
            color,
        );
        self.estimate_note(
            ui,
            Rect::from_min_max(pos2(row.right() - 190.0, row.top()), row.max),
            mid,
        );
    }

    fn estimate_note(&self, ui: &mut egui::Ui, r: Rect, mid: f32) {
        let p = ui.painter();
        if self.app.estimate_loading {
            let g = runs(p, &[("poeprices\u{2026}", plain(13.5), SOOT)], r.width());
            kit::put_galley(p, pos2(r.right(), mid), Align2::RIGHT_CENTER, g);
            return;
        }
        let Some(est) = &self.app.estimate else {
            return;
        };
        let guess = format!(
            "{}\u{2013}{} {}",
            fmt_amount(est.min),
            fmt_amount(est.max),
            est.currency
        );
        let g = runs(
            p,
            &[
                ("poeprices ", plain(13.5), ASH),
                (&guess, plain(13.5), VALUE),
            ],
            r.width(),
        );
        kit::put_galley(p, pos2(r.right(), mid), Align2::RIGHT_CENTER, g);
        let sure = est
            .confidence
            .map_or_default(|c| format!(", {c:.0}% confidence"));
        let resp = ui.interact(r, Id::unique("estimate"), Sense::hover());
        kit::tip(
            &resp,
            &format!("poeprices.info machine-learning estimate{sure}"),
        );
    }

    fn tab(&self) -> Tab {
        if self.app.view == View::Text {
            Tab::Text
        } else if self.app.item.is_some() && self.app.mode == PriceMode::Item {
            Tab::Filters(self.app.looks.market.filter_tab)
        } else {
            Tab::Filters(FilterTab::Item)
        }
    }

    fn tab_row(&mut self, ui: &mut egui::Ui) {
        let mut tab = self.tab();
        let mut items = Vec::new();
        if self.app.item.is_some() && self.app.mode == PriceMode::Item {
            let counted = |name: &str, n: usize| {
                if n > 0 {
                    format!("{name} ({n})")
                } else {
                    name.to_string()
                }
            };
            let (props, misc) = self.active_filters();
            items.push((Tab::Filters(FilterTab::General), "Modifiers".to_string()));
            items.push((
                Tab::Filters(FilterTab::Properties),
                counted("Properties", props),
            ));
            items.push((
                Tab::Filters(FilterTab::Misc),
                counted("Miscellaneous", misc),
            ));
        }
        items.push((Tab::Filters(FilterTab::Item), "Item".to_string()));
        items.push((Tab::Text, "Text".to_string()));
        if kit::tabs(ui, &mut tab, &items) {
            self.app.craft.close_picker();
            match tab {
                Tab::Text => self.app.view = View::Text,
                Tab::Filters(t) => {
                    self.app.view = View::Item;
                    if self.app.item.is_some() && self.app.mode == PriceMode::Item {
                        self.app.looks.market.filter_tab = t;
                    }
                }
            }
        }
        ui.add_space(5.0);
    }

    fn item_or_text(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.app.view == View::Text {
            self.text_tab(ui, ctx);
        } else if let Some(item) = &self.app.item {
            item_card::tooltip(ui, item);
        }
    }

    fn text_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 176.0), Sense::hover());
        kit::well_at(ui.painter(), r, false);
        kit::place(ui, r.shrink(3.0), Id::unique("item-text"), |ui| {
            egui::ScrollArea::vertical()
                .scroll_source(dropdown::NO_DRAG)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.app.item_text)
                            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(4, 2)))
                            .desired_rows(10)
                            .desired_width(f32::INFINITY)
                            .text_color(VALUE)
                            .font(egui::TextStyle::Monospace),
                    );
                });
        });
        ui.add_space(6.0);
        self.text_buttons(ui, ctx);
    }

    fn text_buttons(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        let size = vec2(230.0, 34.0);
        let shift = vec2(size.x * 0.5 + 5.0, 0.0);
        let price = Rect::from_center_size(row.center() - shift, size);
        let id = Id::unique("price-text");
        if button_at(ui, price, id, "Price This Text", Glow::Amber).clicked()
            && !self.app.item_text.trim().is_empty()
        {
            self.app.hint = None;
            self.app.view = View::Item;
            self.app.start_price_check(ctx);
        }
        self.read_clipboard_at(ui, ctx, Rect::from_center_size(row.center() + shift, size));
    }

    fn read_clipboard_button(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        let r = Rect::from_center_size(row.center(), vec2(230.0, 34.0));
        self.read_clipboard_at(ui, ctx, r);
    }

    fn read_clipboard_at(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, r: Rect) {
        if button_at(
            ui,
            r,
            Id::unique("read-clipboard"),
            "Read Clipboard",
            Glow::Amber,
        )
        .clicked()
        {
            self.app.read_clipboard(ctx);
        }
        if self.app.item.is_none() {
            let globe =
                Rect::from_center_size(r.right_center() + vec2(26.0, 0.0), vec2(34.0, 34.0));
            self.trade_site_button(ui, globe);
        }
    }

    fn no_item(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.app.view == View::Text {
            self.text_tab(ui, ctx);
            if let Some(e) = self.app.clipboard_error() {
                prose(ui, e, BAD, 14.5, egui::Align::Center);
            }
        } else {
            ui.add_space(12.0);
            let (text, color) = if self.app.awaiting_copy {
                ("Reading item from POE2\u{2026}", VALUE)
            } else if let Phase::Failed(e) = &self.app.phase {
                (e.as_str(), BAD)
            } else if let Some(hint) = &self.app.hint {
                (hint.as_str(), WARN)
            } else if self.app.item_text.trim().is_empty() {
                ("Hover an item in POE2 and press Ctrl+C to price it.", VALUE)
            } else {
                (
                    "Not a POE2 item. Edit it under Text, or copy another.",
                    VALUE,
                )
            };
            prose(ui, text, color, 15.5, egui::Align::Center);
            ui.add_space(12.0);
            self.read_clipboard_button(ui, ctx);
        }
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        write(
            ui.painter(),
            row.center() + vec2(0.0, 4.0),
            Align2::CENTER_CENTER,
            concat!("v", env!("APP_VERSION")),
            plain(13.0),
            SOOT,
        );
    }

    fn trade_site_button(&mut self, ui: &mut egui::Ui, r: Rect) {
        let globe = IconButton {
            icon: ph::GLOBE_HEMISPHERE_WEST,
            glow: Glow::Amber,
            enabled: true,
            quiet: false,
            help: "Open this exact search on the trade site",
        };
        if icon_button(ui, r, Id::unique("trade-site"), &globe).clicked() {
            // Built only on click — encoding the full query is costly.
            let url = self.app.trade_url();
            self.open_and_close(&url);
        }
    }

    // Hide the popup so the browser comes forward over our overlay.
    fn open_and_close(&mut self, url: &str) {
        match platform::open_url(url) {
            Ok(()) => self.app.close_requested = true,
            Err(e) => tracing::warn!(error = %e, "xdg-open failed"),
        }
    }

    /// Warn, below results, when they were fetched without a usable session, so
    /// the listings are anonymous — i.e. no hideout teleport, and the user should
    /// re-enter their POESESSID. Reflects the session at fetch time, not now.
    pub(crate) fn anonymous_results_banner(&self, ui: &mut egui::Ui) {
        let Some(reason) = self.app.results_anonymous else {
            return;
        };
        ui.add_space(6.0);
        prose(
            ui,
            &format!(
                "Anonymous results: POESESSID {reason}. Set it in Settings to teleport to hideouts."
            ),
            WARN,
            13.5,
            egui::Align::Center,
        );
    }

    fn config_invalid_banner(&self, ui: &mut egui::Ui) {
        if self.app.config_file.invalid().is_none() {
            return;
        }
        prose(
            ui,
            "config.json is invalid, so changes aren't being saved. See Settings.",
            WARN,
            14.0,
            egui::Align::Center,
        );
        ui.add_space(5.0);
    }
}
