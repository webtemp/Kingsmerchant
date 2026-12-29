mod dial;
mod exchange;
mod filters;
mod item_card;
mod kit;
mod listings;
mod settings;
mod shape;
mod state;
mod style;
mod theme;
mod toast;
mod wings;
mod words;

use std::ops::Range;
use std::time::Instant;

use egui::{pos2, vec2, Color32, Context, Id, Pos2, Rect, Ui};
use egui_phosphor::regular as ph;

use crate::looks::common::{dropdown, field};
use crate::looks::{surface_area, Design, SurfaceFrame, LOOK_TIP};
use crate::model::{fmt_amount, ExchangePhase, Phase, PriceMode, ScoutPhase, View};
use crate::pages::{self, UNPRICED_PAGE};
use crate::{CopyStatus, QuickModeApp, Surface, FILTER_DEBOUNCE, SHOWN};

use dial::{Face, Mood, Ring};
use item_card::{item_sheet, Sheet};
use kit::{bold, medium, Key};
use listings::{listing_offers, show_offers, Deal, Offer};
use shape::{Side, PITCH};
use state::Page;
pub(super) use state::State;
use style::{POPUP_WIDTH, SETTINGS_WIDTH, TOAST_WIDTH};
use theme::Theme;
use wings::{age, Wings, PAD};

const LENGTH: f32 = 368.0;
const LEAST_ROWS: usize = SHOWN;
const MOST_ROWS: usize = 13;
const EXCHANGE_ROWS: usize = 7;
const RATE_LIMIT_RING: f32 = 60.0;

type Fact = (&'static str, String, Color32);

enum Seen {
    Nothing,
    Waiting(usize),
    Offers(Vec<Offer>),
    Facts(Vec<Fact>),
    Empty(Vec<String>),
    Trouble(String),
    PageFailed(String),
}

struct Notice {
    icon: &'static str,
    text: String,
    help: String,
    color: Color32,
    opens_settings: bool,
}

#[derive(Default)]
struct Wants {
    search: bool,
    open_url: Option<String>,
    copied: Option<String>,
    teleport: Option<String>,
    page: Option<usize>,
}

type Screens<'a> = super::Screens<'a, Theme>;

pub(super) const DESIGN: Design = Design {
    id: "floating",
    name: "Floating",
    line: "Loose panels, game showing between them. If you dislike windows.",
    picture: include_bytes!("picture.png"),
    style: style::configure_style,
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
        style::frame(ui, width, |ui| screens.draw(surface, ui));
    });
    SurfaceFrame {
        solid: kit::take_solid(ctx),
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
    /// Render the popup into the given `Ui`. Call [`pump`](Self::pump) first.
    fn content(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        theme::set_active(self.theme);
        self.follow();

        let seen = self.seen();
        let mut sheet = self
            .app
            .item
            .as_ref()
            .map(|item| item_sheet(ui, item, self.app.icon_url.as_deref(), LENGTH - 24.0));
        let body = self.body_rows(&seen, sheet.as_ref());
        let notices = self.notices();

        let half = Wings::half_height(body);
        let center = pos2(ui.max_rect().width() / 2.0, PAD + half);
        let loaded = age(self.app.looks.floating.item_at);
        let ages = [loaded, loaded.min(age(self.app.looks.floating.result_at))];
        let mut wings = Wings::new(center, body, [LENGTH; 2], ages);
        let tail = if self.app.item.is_some() {
            notices.len().max(1)
        } else {
            notices.len()
        };
        let height = wings.bottom() + PITCH * tail as f32 + PAD;
        ui.allocate_rect(
            Rect::from_min_size(Pos2::ZERO, vec2(ui.max_rect().width(), height)),
            egui::Sense::hover(),
        );
        wings.note_solid(ui);

        let face = self.face();
        dial::light(&face);
        let mut wants = Wants::default();

        let page = self.page();
        let hovered = self.right_wing(ui, &mut wings, &seen, &mut wants);
        let preview = match (&seen, hovered) {
            (Seen::Offers(offers), Some(i)) => offers[i].item.as_ref().map(|item| item.sheet(body)),
            _ => None,
        };
        let key = Id::unique(("left-page", page, preview.is_some().then_some(hovered)));
        wings.swap_content(ui, key);
        let compared = preview.as_ref().or(sheet.as_ref());
        left_header(ui, &wings, compared);
        if let Some(preview) = preview {
            preview.rows(ui, &wings, Side::Left, 0);
            wings.ghosts(ui, Side::Left, 0..preview.lines.len());
        } else {
            self.left_page(ui, &mut wings, page, sheet.as_mut());
        }
        self.left_footer(ui, &wings, page, sheet.as_ref());
        self.right_header(ui, &wings);
        self.right_footer(ui, &wings, &mut wants);
        ui.set_opacity(1.0);

        let reach = Rect::from_center_size(center, egui::Vec2::splat(1.45 * dial::FACE));
        let disc = if self.app.item.is_some() {
            kit::hit(ui, reach, Id::unique("dial"))
        } else {
            ui.interact(reach, Id::unique("dial"), egui::Sense::hover())
        };
        wants.search |= disc.clicked();
        dial::draw(ui, center, &face, &disc);
        if self.app.item.is_some() {
            let sure = self.app.estimate.as_ref().and_then(|e| e.confidence);
            let sure = sure.map(|c| format!(". poeprices is {c:.0}% sure of its guess"));
            let help = format!("Click to search again{}", sure.unwrap_or_default());
            kit::tip(ui, &disc, &help);
        }

        let mut y = wings.bottom() + PITCH / 2.0 - 1.0;
        for (i, notice) in notices.iter().enumerate() {
            let runs = [
                (notice.icon, medium(16.0), notice.color),
                ("  ", medium(15.0), notice.color),
                (notice.text.as_str(), medium(15.0), notice.color),
            ];
            let id = Id::unique("notice").with(i);
            let at = pos2(center.x, y);
            let response = kit::capsule(ui, at, &runs, id, notice.opens_settings);
            kit::tip(ui, &response, &notice.help);
            self.app.settings_requested |= response.clicked();
            y += PITCH;
        }

        if wings.animating() || face.opening() {
            ctx.request_repaint();
        }
        self.settle(&ctx, wants);
    }

    fn settle(&mut self, ctx: &egui::Context, wants: Wants) {
        if self.app.mode == PriceMode::Item && !matches!(self.app.phase, Phase::Failed(_)) {
            if let Phase::Done(pc) = &self.app.phase {
                self.app.looks.floating.last_price = self
                    .app
                    .asking_price(pc)
                    .map(|p| (fmt_amount(p.amount), p.currency));
            }
        }
        if self.app.mode == PriceMode::Item {
            // Edits re-run the search after a debounce; "Search now" and the dial are immediate.
            let due = self.app.filter_changed_at + FILTER_DEBOUNCE;
            let debounced = self.app.filter_dirty
                && Instant::now() >= due
                && !matches!(self.app.phase, Phase::Loading);
            if wants.search || debounced {
                self.app.rerun_query(ctx);
            } else if self.app.filter_dirty {
                let left = due.saturating_duration_since(Instant::now());
                let (_, step) = dial::countdown(left, FILTER_DEBOUNCE);
                self.app.wake_at(ctx, Instant::now() + step);
            }
        } else if wants.search {
            self.app.rerun_query(ctx);
        }
        if let Some(label) = wants.copied {
            self.app.copy_status = Some(CopyStatus::Sent(label));
        }
        if let Some(url) = wants.open_url {
            match platform::open_url(&url) {
                // Hide the popup so the browser comes forward over our overlay.
                Ok(()) => self.app.close_requested = true,
                Err(e) => tracing::warn!(error = %e, "xdg-open failed"),
            }
        }
        if let Some(token) = wants.teleport {
            self.app.spawn_teleport(token, ctx);
            // Hide at once; if the teleport fails, its result re-opens the popup with the error.
            self.app.close_requested = true;
        }
        if let Some(page) = wants.page {
            self.app.looks.floating.picking_league = false;
            self.app.turn_to(page, ctx);
        }
    }

    fn seen(&self) -> Seen {
        if self.app.mode == PriceMode::Exchange && !matches!(self.app.phase, Phase::Failed(_)) {
            return self.exchange_seen();
        }
        match &self.app.phase {
            Phase::Idle => Seen::Nothing,
            Phase::Loading => Seen::Waiting(LEAST_ROWS),
            Phase::Failed(_) if self.app.item.is_none() => Seen::Nothing,
            Phase::Failed(e) => Seen::Trouble(e.clone()),
            Phase::Done(pc) => match self.app.shown_page() {
                pages::Page::Listings(listings) if !listings.is_empty() => {
                    Seen::Offers(listing_offers(&listings))
                }
                pages::Page::Listings(_) if self.app.pager().is_some() => {
                    Seen::Empty(vec![UNPRICED_PAGE.to_string()])
                }
                pages::Page::Listings(_) => Seen::Empty(Self::nothing_found(pc.total)),
                pages::Page::Loading(text) => Seen::Empty(vec![text]),
                pages::Page::Failed(text) => Seen::PageFailed(text),
            },
        }
    }

    fn nothing_found(total: u64) -> Vec<String> {
        if total > 0 {
            return vec![format!("{total} listed, but none of them has a price")];
        }
        vec![
            "Nobody is selling one that matches everything ticked".to_string(),
            "Untick a mod on the left, or lower its number".to_string(),
        ]
    }

    fn body_rows(&self, seen: &Seen, sheet: Option<&Sheet>) -> usize {
        let right =
            match seen {
                Seen::Nothing | Seen::Trouble(_) | Seen::Empty(_) | Seen::PageFailed(_) => 0,
                Seen::Waiting(rows) => *rows,
                Seen::Offers(offers) => offers.len(),
                Seen::Facts(facts) => facts.len(),
            } + usize::from(self.app.mode == PriceMode::Exchange && self.exchange_fallback());
        let left = match (sheet, self.app.mode) {
            (None, _) => 0,
            (Some(_), PriceMode::Item) => {
                self.filter_rows().max(filters::MORE_ROWS).max(LEAST_ROWS)
            }
            (Some(sheet), PriceMode::Exchange) => sheet.lines.len().max(EXCHANGE_ROWS),
        };
        let text = if self.app.view == View::Text {
            EXCHANGE_ROWS
        } else {
            0
        };
        let leagues = if self.app.looks.floating.picking_league {
            self.app.leagues.len()
        } else {
            0
        };
        right.max(left).max(text).max(leagues).min(MOST_ROWS)
    }

    fn face(&self) -> Face {
        if self.app.awaiting_copy {
            return Face::message("Reading", &["the item"]).with_ring(Ring::Sweep);
        }
        let offers = self.app.mode == PriceMode::Exchange
            && self.exchange_fallback()
            && !matches!(self.app.exchange_phase, ExchangePhase::Done(_));
        let waiting = offers || !matches!(self.app.phase, Phase::Done(_) | Phase::Idle);
        if let (true, Some(wait)) = (waiting, self.app.client.retry_in()) {
            let secs = (wait.as_millis() as u64).div_ceil(1000);
            return Face {
                numeral: true,
                above: "rate limited".to_string(),
                unit: if secs == 1 { "second" } else { "seconds" }.to_string(),
                below: vec![format!(
                    "then {}",
                    self.app.if_queued("searching again", "click to try again")
                )],
                ..Face::message(&secs.to_string(), &[])
            }
            .with_ring(Ring::Left {
                part: (secs as f32 / RATE_LIMIT_RING).min(1.0),
                color: theme::WARN,
            });
        }
        if self.app.item.is_none() {
            return self.empty_face();
        }
        if self.app.mode == PriceMode::Exchange && !matches!(self.app.phase, Phase::Failed(_)) {
            return self.exchange_face();
        }
        match &self.app.phase {
            Phase::Idle => Face::message("Waiting", &["for an item"]),
            Phase::Failed(_) => {
                let mut face = Face::message("Failed", &["click to try again"]);
                face.below.extend(self.estimate_words(""));
                face
            }
            Phase::Loading => match &self.app.looks.floating.last_price {
                Some((amount, currency)) => Face {
                    mood: Mood::Stale,
                    numeral: true,
                    above: "searching again".to_string(),
                    unit: currency.clone(),
                    ..Face::message(amount, &[])
                },
                None => Face::message("Searching", &[&self.app.config.league]),
            }
            .with_ring(Ring::Sweep),
            Phase::Done(pc) => self.price_face(pc),
        }
    }

    fn empty_face(&self) -> Face {
        if self.app.hint.is_some() {
            return Face::message("No item", &["was copied"]);
        }
        if let Some(error) = self.app.clipboard_error() {
            let why = if error.contains("empty") {
                "the clipboard is empty"
            } else {
                "the clipboard can't be read"
            };
            return Face::message("No item", &[why]);
        }
        if !self.app.item_text.trim().is_empty() {
            return Face::message("Not an item", &["PoE2 didn't copy one"]);
        }
        Face::message(
            &self.app.config.hotkey_quick,
            &["over an item", "to price it"],
        )
    }

    fn estimate_words(&self, own: &str) -> Option<String> {
        if self.app.estimate_loading {
            return Some("poeprices…".to_string());
        }
        let est = self.app.estimate.as_ref()?;
        let unit = match est.currency.as_str() {
            same if same == own => String::new(),
            "exalted" => " ex".to_string(),
            "divine" => " div".to_string(),
            other => format!(" {other}"),
        };
        let (min, max) = (fmt_amount(est.min), fmt_amount(est.max));
        Some(format!("poeprices {min}–{max}{unit}"))
    }

    fn price_face(&self, pc: &trade_api::PriceCheck) -> Face {
        let Some(price) = self.app.asking_price(pc) else {
            let below = if pc.total == 0 {
                ["is listed like this", "click to try again"]
            } else if self.app.pager().is_some() {
                ["on page 1 has a price", "click to try again"]
            } else {
                ["listed has a price", "click to try again"]
            };
            let mut face = Face::message("Nothing", &below);
            face.below.extend(self.estimate_words(""));
            return face;
        };
        let mut below = Vec::new();
        if self.app.filter_dirty {
            below = vec![
                "searching again soon,".to_string(),
                "click for now".to_string(),
            ];
        } else {
            below.extend(self.estimate_words(&price.currency));
        }
        let ring = if self.app.filter_dirty {
            let due = self.app.filter_changed_at + FILTER_DEBOUNCE;
            let left = due.saturating_duration_since(Instant::now());
            Ring::Left {
                part: dial::countdown(left, FILTER_DEBOUNCE).0,
                color: theme::accent(),
            }
        } else {
            Ring::Still
        };
        Face {
            mood: Mood::Lit,
            opened: age(self.app.looks.floating.result_at),
            ring,
            above: self.app.asking_words(pc),
            worth: (!self.app.filter_dirty)
                .then(|| self.app.equivalents(&price.currency, price.amount)),
            main: fmt_amount(price.amount),
            unit: price.currency,
            below,
            numeral: true,
        }
    }

    fn notices(&self) -> Vec<Notice> {
        let mut out = Vec::new();
        let mut warn = |text: String, help: &str, opens_settings: bool| {
            out.push(Notice {
                icon: ph::WARNING,
                text,
                help: help.to_string(),
                color: theme::WARN,
                opens_settings,
            });
        };
        if self.app.config_file.invalid().is_some() {
            let text = "config.json is invalid, so changes aren't being saved. Open Settings";
            warn(text.to_string(), "", true);
        }
        if let Some(hint) = &self.app.hint {
            warn(hint.clone(), "", false);
        }
        let shown = match self.app.mode {
            PriceMode::Item => {
                matches!(self.app.phase, Phase::Done(_)) && !self.app.pages.loading()
            }
            PriceMode::Exchange => matches!(self.app.exchange_phase, ExchangePhase::Done(_)),
        };
        if let (true, Some(wait)) = (shown, self.app.client.retry_in()) {
            let secs = (wait.as_millis() as u64).div_ceil(1000);
            warn(format!("Rate limited, can search in {secs}s"), "", false);
        }
        if self.app.mode == PriceMode::Exchange && self.exchange_fallback() {
            let (why, cause) = match &self.app.scout_phase {
                ScoutPhase::Failed(cause) => ("poe2scout isn't answering", cause.as_str()),
                _ => ("poe2scout has no price", ""),
            };
            let text = format!(
                "{why}, so these are player offers. They go stale: the in-game Currency \
                 Exchange is more reliable"
            );
            warn(text, cause, false);
        }
        if let Some(status) = &self.app.copy_status {
            out.push(match status {
                CopyStatus::Sent(what) => Notice {
                    icon: ph::CHECK_CIRCLE,
                    text: format!("Sent {what} to PoE2"),
                    help: String::new(),
                    color: theme::online(),
                    opens_settings: false,
                },
                CopyStatus::Failed(error) => Notice {
                    icon: ph::WARNING,
                    text: error.clone(),
                    help: String::new(),
                    color: theme::BAD,
                    opens_settings: false,
                },
            });
        } else if let (Some(reason), true) = (self.app.results_anonymous, self.priced_by_search()) {
            out.push(Notice {
                icon: ph::WARNING,
                text: format!(
                    "Searched anonymously: POESESSID {reason}. No hideout teleport until you set it"
                ),
                help: String::new(),
                color: theme::WARN,
                opens_settings: true,
            });
        }
        out
    }

    fn priced_by_search(&self) -> bool {
        match self.app.mode {
            PriceMode::Item => matches!(self.app.phase, Phase::Done(_) | Phase::Loading),
            PriceMode::Exchange => self.exchange_fallback(),
        }
    }

    fn right_wing(
        &mut self,
        ui: &mut Ui,
        wings: &mut Wings,
        seen: &Seen,
        wants: &mut Wants,
    ) -> Option<usize> {
        if self.app.looks.floating.picking_league {
            self.league_page(ui, wings);
            return None;
        }
        let body = wings.body_rows();
        match seen {
            Seen::Nothing | Seen::Waiting(_) => wings.ghosts(ui, Side::Right, 0..0),
            Seen::Facts(facts) => {
                listings::facts(ui, wings, facts);
                wings.ghosts(ui, Side::Right, 0..facts.len());
            }
            Seen::Empty(lines) => {
                let used = messages(ui, wings, lines, theme::text());
                wings.ghosts(ui, Side::Right, used);
            }
            Seen::Trouble(error) => {
                let lines = trouble_lines(ui, error, body);
                let used = messages(ui, wings, &lines, theme::BAD);
                wings.ghosts(ui, Side::Right, used);
            }
            Seen::PageFailed(error) => {
                let lines = trouble_lines(ui, error, body - 1);
                let used = messages(ui, wings, &lines, theme::BAD);
                let retry = Key {
                    id: Id::unique("retry-page"),
                    icon: Some(ph::ARROW_CLOCKWISE),
                    text: "Try again",
                    tip: "",
                    active: false,
                };
                if let Some(blade) = wings.row(ui, Side::Right, used.end) {
                    if kit::key(ui, &blade, &retry) {
                        wants.page = self.app.pager().map(|p| p.page);
                    }
                }
                wings.ghosts(ui, Side::Right, used.start..used.end + 1);
            }
            Seen::Offers(offers) => {
                let paying = self.app.mode == PriceMode::Exchange;
                let usual = match &self.app.phase {
                    _ if paying => self.app.pay_currency.clone(),
                    Phase::Done(pc) => self.app.asking_price(pc).map_or_default(|p| p.currency),
                    _ => String::new(),
                };
                let from = usize::from(paying);
                if paying {
                    self.pay_row(ui, wings);
                }
                let mut deal = Deal {
                    copied: &mut wants.copied,
                    teleport: &mut wants.teleport,
                };
                let page = self.app.pager().map_or(0, |p| p.page);
                let result = (self.app.query_gen, page);
                let hovered = show_offers(ui, wings, offers, from, &usual, result, &mut deal);
                wings.ghosts(ui, Side::Right, 0..from + offers.len());
                return hovered;
            }
        }
        None
    }

    fn left_page(&mut self, ui: &mut Ui, wings: &mut Wings, page: Page, sheet: Option<&mut Sheet>) {
        let key = Id::unique(("left-scroll", page, self.app.last_query_hash));
        match page {
            Page::Text => self.text_page(ui, wings),
            Page::Filters if self.app.item.is_some() => {
                let rows = self.filter_rows();
                wings.scrollable(ui, Side::Left, key, rows);
                self.filters_page(ui, wings);
                wings.ghosts(ui, Side::Left, 0..rows);
            }
            Page::More => {
                wings.scrollable(ui, Side::Left, key, filters::MORE_ROWS);
                self.more_page(ui, wings);
                wings.ghosts(ui, Side::Left, 0..filters::MORE_ROWS);
            }
            Page::Item => {
                if let Some(sheet) = sheet {
                    wings.scrollable(ui, Side::Left, key, sheet.lines.len());
                    sheet.rows(ui, wings, Side::Left, 0);
                    wings.ghosts(ui, Side::Left, 0..sheet.lines.len());
                }
            }
            Page::Filters => {}
        }
    }

    fn left_footer(&mut self, ui: &mut Ui, wings: &Wings, page: Page, sheet: Option<&Sheet>) {
        let blade = wings.footer(ui, Side::Left);
        let elsewhere = self.active_elsewhere();
        let more = if elsewhere > 0 {
            format!("More  {elsewhere}")
        } else {
            "More".to_string()
        };
        let scroll = |name: &str, rows: usize, shown: bool| {
            let hidden = if shown {
                wings.hidden_below(Side::Left, rows)
            } else {
                0
            };
            if hidden > 0 {
                format!("{name}  {}{hidden}", ph::CARET_DOWN)
            } else {
                name.to_string()
            }
        };
        let item_rows = sheet.map_or(0, |s| s.lines.len());
        let item = scroll("Item", item_rows, page == Page::Item);
        let filters = scroll("Filters", self.filter_rows(), page == Page::Filters);
        let name = if self.app.item.is_some() {
            "Text"
        } else {
            "Paste an item"
        };
        let text = (name, "The copied text, for when something reads wrong");
        let tabs: Vec<(Page, &str, &str)> = match (&self.app.item, self.app.mode) {
            (Some(_), PriceMode::Item) => vec![
                (
                    Page::Filters,
                    filters.as_str(),
                    "The mods and stats searched for",
                ),
                (Page::More, more.as_str(), "Price, rarity and item states"),
                (Page::Item, item.as_str(), "Everything the item says"),
                (Page::Text, text.0, text.1),
            ],
            (Some(_), PriceMode::Exchange) => vec![
                (Page::Item, item.as_str(), "Everything the item says"),
                (Page::Text, text.0, text.1),
            ],
            (None, _) => vec![(Page::Text, text.0, text.1)],
        };
        let weights = vec![1.0; tabs.len()];
        for (piece, (view, label, help)) in blade.split(&weights).iter().zip(tabs) {
            let active = page == view;
            let tab = Key {
                id: Id::unique("tab").with(view),
                icon: None,
                text: label,
                tip: help,
                active,
            };
            if kit::key(ui, piece, &tab) {
                let closing = active && self.app.item.is_none();
                self.open_page(if closing { Page::Filters } else { view });
            }
        }
    }

    fn right_header(&mut self, ui: &mut Ui, wings: &Wings) {
        let ctx = ui.ctx().clone();
        let blade = wings.header(ui, Side::Right);
        let pieces = blade.split(&[1.0, 0.62]);
        let caret = if self.app.looks.floating.picking_league {
            ph::CARET_UP
        } else {
            ph::CARET_DOWN
        };
        let label = if self.app.leagues.is_empty() {
            self.app.config.league.clone()
        } else {
            format!("{}  {caret}", self.app.config.league)
        };
        let league = Key {
            id: Id::unique("league"),
            icon: None,
            text: &label,
            tip: "The league prices come from",
            active: self.app.looks.floating.picking_league,
        };
        if kit::key(ui, &pieces[0], &league) && !self.app.leagues.is_empty() {
            self.app.looks.floating.picking_league = !self.app.looks.floating.picking_league;
        }

        let tools = &pieces[1];
        tools.paint(ui.painter(), theme::ink(), theme::rim());
        let rect = tools.rect();
        let mut x = rect.max.x - 6.0;
        let mut spot = || {
            x -= 32.0;
            Rect::from_min_size(pos2(x, rect.min.y), vec2(30.0, rect.height()))
        };
        let id = Id::unique("tool");
        if kit::icon_button(ui, spot(), id.with("close"), ph::X, "Close (Esc)", true) {
            self.app.close_requested = true;
        }
        if kit::icon_button(ui, spot(), id.with("gear"), ph::GEAR, "Settings", true) {
            self.app.settings_requested = true;
        }
        if kit::icon_button(ui, spot(), id.with("look"), ph::PALETTE, LOOK_TIP, true) {
            self.app.open_look_picker();
        }
        let help = "Price what's on the clipboard";
        if self.app.item.is_some()
            && kit::icon_button(ui, spot(), id.with("clip"), ph::CLIPBOARD_TEXT, help, true)
        {
            self.app.read_clipboard(&ctx);
        }
    }

    fn right_footer(&mut self, ui: &mut Ui, wings: &Wings, wants: &mut Wants) {
        let blade = wings.footer(ui, Side::Right);
        if self.app.item.is_none() {
            let ctx = ui.ctx().clone();
            let read = Key {
                id: Id::unique("read-clipboard"),
                icon: Some(ph::CLIPBOARD_TEXT),
                text: "Read clipboard",
                tip: "Price what's on the clipboard",
                active: false,
            };
            if kit::key(ui, &blade, &read) {
                self.app.read_clipboard(&ctx);
            }
            return;
        }
        let exchange = self.app.mode == PriceMode::Exchange;
        let search = Key {
            id: Id::unique("search-now"),
            icon: Some(ph::ARROW_CLOCKWISE),
            text: "Search now",
            tip: "Search again with these filters",
            active: self.app.filter_dirty,
        };
        let craft = Key {
            id: Id::unique("craft-of-exile"),
            icon: Some(ph::HAMMER),
            text: "Craft of Exile",
            tip: "Open this item in Craft of Exile's crafting simulator",
            active: false,
        };
        let trade = Key {
            id: Id::unique("trade-site"),
            icon: Some(ph::ARROW_SQUARE_OUT),
            text: "Trade site",
            tip: if exchange {
                "Open the official currency exchange for this league"
            } else {
                "Open your browser with this exact search"
            },
            active: false,
        };
        if exchange {
            let pieces = blade.split(&[1.0, 1.0]);
            wants.search |= kit::key(ui, &pieces[0], &search);
            if kit::key(ui, &pieces[1], &trade) {
                wants.open_url = Some(self.exchange_page());
            }
            return;
        }
        let mut pieces = blade.split(&[1.0, 1.1, 0.92]);
        let (mut search, mut craft, mut trade) = (search, craft, trade);
        if let Some(pager) = self.app.pager() {
            pieces = blade.split(&[1.75, 1.0, 0.92, 0.9]);
            kit::pager(ui, &pieces.remove(0), &pager, &mut wants.page);
            (search.text, craft.text, trade.text) = ("Search", "Craft", "Trade");
        }
        wants.search |= kit::key(ui, &pieces[0], &search);
        if kit::key(ui, &pieces[1], &craft) {
            wants.open_url = Some(self.app.craft_of_exile_url());
        }
        if kit::key(ui, &pieces[2], &trade) {
            wants.open_url = Some(self.app.trade_url());
        }
    }

    fn text_page(&mut self, ui: &mut Ui, wings: &Wings) {
        let rows = wings.body_rows();
        if let Some(blade) = wings.row(ui, Side::Left, 0) {
            let blade = blade.tall(rows - 1);
            blade.paint(ui.painter(), theme::ink(), theme::rim());
            wings.content(ui);
            let rect = blade.inner().shrink2(vec2(2.0, 8.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            egui::ScrollArea::vertical()
                .scroll_source(dropdown::NO_DRAG)
                .auto_shrink([false, false])
                .show(&mut child, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.app.item_text)
                            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(4, 2)))
                            .desired_width(rect.width() - 12.0)
                            .text_color(theme::text())
                            .hint_text(field::hint(
                                "Paste an item's text here",
                                egui::FontId::monospace(12.5),
                                ui.visuals().weak_text_color(),
                            ))
                            .font(egui::FontId::monospace(12.5)),
                    );
                });
        }
        if let Some(blade) = wings.row(ui, Side::Left, rows - 1) {
            let price = Key {
                id: Id::unique("price-text"),
                icon: Some(ph::ARROW_RIGHT),
                text: "Price this text",
                tip: "Read the text above as an item and search for it",
                active: false,
            };
            if kit::key(ui, &blade, &price) && !self.app.item_text.trim().is_empty() {
                self.open_page(Page::Filters);
                self.app.start_price_check(&ui.ctx().clone());
            }
        }
        ui.set_opacity(1.0);
    }

    fn league_page(&mut self, ui: &mut Ui, wings: &mut Wings) {
        let ctx = ui.ctx().clone();
        let count = self.app.leagues.len();
        wings.scrollable(ui, Side::Right, Id::unique("leagues"), count);
        let mut chosen = None;
        for (i, league) in self.app.leagues.iter().enumerate() {
            let Some(blade) = wings.row(ui, Side::Right, i) else {
                continue;
            };
            let active = league.id == self.app.config.league;
            let key = Key {
                id: Id::unique("league-choice").with(i),
                icon: active.then_some(ph::CHECK),
                text: &league.text,
                tip: "",
                active,
            };
            if kit::key(ui, &blade, &key) {
                chosen = Some(league.id.clone());
            }
        }
        wings.ghosts(ui, Side::Right, 0..count);
        let Some(chosen) = chosen else {
            return;
        };
        self.app.looks.floating.picking_league = false;
        if chosen != self.app.config.league {
            self.app.config.league.clone_from(&chosen);
            // An explicit pick pins the league (stops auto-resolve on restart).
            self.app.config.league_pinned = true;
            if let Err(e) = self.app.config_file.save_implicit(&self.app.config) {
                tracing::warn!(error = %e, "could not save config");
            }
            self.app.client.set_league(chosen);
            // Re-price under the new league, keeping any detailed-mode filters.
            self.app.rerun_query(&ctx);
        }
    }
}

fn left_header(ui: &mut Ui, wings: &Wings, sheet: Option<&Sheet>) {
    let blade = wings.header(ui, Side::Left);
    blade.paint(ui.painter(), theme::ink(), theme::rim());
    wings.content(ui);
    if let Some(sheet) = sheet {
        sheet.header(ui, &blade);
        return;
    }
    let rect = blade.inner();
    let runs = [
        ("Kingsmerchant", bold(17.0), theme::accent()),
        ("  ", medium(14.0), theme::dim()),
        (env!("APP_VERSION"), medium(14.0), theme::dim()),
    ];
    let galley = kit::line(ui, &runs, rect.width());
    kit::left(ui.painter(), rect, galley);
}

fn trouble_lines(ui: &Ui, error: &str, most: usize) -> Vec<String> {
    let wrap = |line| kit::wrap(ui, line, 15.0, LENGTH - 26.0);
    error.lines().flat_map(wrap).take(most).collect()
}

fn messages(ui: &mut Ui, wings: &Wings, lines: &[String], color: Color32) -> Range<usize> {
    let from = wings.body_rows().saturating_sub(lines.len()) / 2;
    for (i, text) in lines.iter().enumerate() {
        let Some(blade) = wings.row(ui, Side::Right, from + i) else {
            continue;
        };
        blade.paint(ui.painter(), theme::ink(), theme::rim());
        let rect = blade.inner();
        let galley = kit::shrink(ui, text, 15.0, rect.width(), color);
        kit::left(ui.painter(), rect, galley);
    }
    from..from + lines.len()
}
