//! The price-check UI: the egui view + app logic, windowing agnostic.

pub mod config;

mod advisor;
mod answers;
mod asking;
mod craft;
mod looks;
mod model;
mod pages;
mod query;
mod reading;
mod watchers;

#[cfg(test)]
mod app_tests;

pub use looks::{Look, Surface, SurfaceFrame};
pub use watchers::{spawn_config_watcher, spawn_hotkey_watcher, HotkeyHandle};

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use config::Config;
use parser::Item;
use std::sync::RwLock;

use trade_api::{
    fetch_definitions_cached, fetch_leagues, ClientConfig, ImpersonateSettings,
    ImpersonateTransport, League, PriceEstimate, ReqwestTransport, TradeClient,
};

use query::TaskSlot;

use model::{
    item_hash, EquipmentRow, ExchangePhase, MinFilter, MiscToggle, Msg, Phase, PriceFilterState,
    PriceMode, ScoutPhase, SessionCheck, StatFilterRow, View, MISC_OPTIONS,
};

const BASE_URL: &str = "https://www.pathofexile.com";
// GGG's trade API wants a descriptive User-Agent with a contact/repo URL; a bare
// token reads as a bot and draws Cloudflare challenges sooner.
const USER_AGENT: &str = concat!(
    "kingsmerchant/",
    env!("APP_VERSION"),
    " (+https://github.com/webtemp/Kingsmerchant)"
);
pub(crate) const SAMPLE: usize = 10;
pub(crate) const SHOWN: usize = 10;
/// How long to wait for POE2 to write the clipboard after Ctrl+C.
pub(crate) const CLIPBOARD_TIMEOUT: Duration = Duration::from_secs(1);
pub(crate) const POLL_INTERVAL: Duration = Duration::from_millis(8);
/// Quiet period after the last filter edit before a live re-query fires.
pub(crate) const FILTER_DEBOUNCE: Duration = Duration::from_secs(4);

/// Quiet period after the last POESESSID edit before the live validation fires.
pub(crate) const POESESSID_DEBOUNCE: Duration = Duration::from_millis(700);

const SESSION_REVALIDATE: Duration = Duration::from_mins(10);
/// Results are only vouched for by a session check younger than this.
const SESSION_FRESH: Duration = Duration::from_mins(1);

/// Saved popup positions are the top-left corner of a popup this wide.
const FIXED_POS_WIDTH: i32 = 600;

pub type Client = TradeClient<ImpersonateTransport<ReqwestTransport>>;

/// What the watchers observed; drained by [`pump`](QuickModeApp::pump) each frame.
pub enum Hotkey {
    /// Price-check combo pressed and POE2 focused — show a "reading…" state.
    CopyStarted,
    Item {
        text: String,
    },
    /// Nothing was copied, but these lines are on screen under the cursor.
    Read {
        lines: Vec<String>,
    },
    /// No item before the timeout — usually POE2 skipping the copy on a static cursor.
    Missed,
    Close,
    Mods {
        ctrl: bool,
        alt: bool,
    },
    Macro,
    Macro2,
    OpenSettings,
    Quit,
    /// Boxed: largest and rare. `Err` = config.json doesn't parse; `u64` = own-write seq at read.
    ConfigReloaded(Box<(Result<Config, String>, u64)>),
}

/// What the footer reports about the last chat/teleport action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CopyStatus {
    Sent(String),
    Failed(String),
}

/// Which rebindable hotkey the settings panel is currently recording.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum HotkeySlot {
    Quick,
    Macro,
    Macro2,
    Close,
    Settings,
}

pub(crate) struct PriceRates {
    league: String,
    currency: String,
    rates: trade_api::Rates,
}

pub struct QuickModeApp {
    rt: tokio::runtime::Runtime,
    client: Arc<Client>,
    /// Live Cloudflare-bypass knobs shared with the transport; the Settings panel
    /// writes here so the toggle / cf_clearance take effect without a restart.
    impersonate_settings: Arc<RwLock<ImpersonateSettings>>,
    config: Config,
    leagues: Vec<League>,
    item_text: String,
    view: View,
    item: Option<Item>,
    icon_url: Option<String>,
    icons: trade_api::icons::ItemIcons,
    filters: Vec<StatFilterRow>,
    /// Explicit mods with no GGG trade filter, shown read-only.
    unfilterable_mods: Vec<String>,
    equipment: Vec<EquipmentRow>,
    price_filter: PriceFilterState,
    quality_filter: MinFilter,
    ilvl_filter: MinFilter,
    waystone_filter: MinFilter,
    /// Selected `type_filters.rarity`; empty = item's own rarity.
    rarity_filter: String,
    /// Only for items otherwise searched by category.
    base_filter: Option<model::BaseFilter>,
    misc: Vec<MiscToggle>,
    looks: looks::States,
    craft: craft::Craft,
    answers: answers::Answers,
    advisor: advisor::Advisor,
    unnamed: Option<model::Unnamed>,
    /// The settings surface is showing the look picker.
    picking_look: bool,
    asking_direct_keys: Option<looks::direct_keys::Asking>,
    updates: looks::Updates,
    filter_dirty: bool,
    /// What the search on screen was asked for, and the filter fields' text back then.
    searched: trade_api::DetailedFilters,
    filter_texts: Vec<[String; 2]>,
    filter_changed_at: Instant,
    estimate: Option<PriceEstimate>,
    estimate_loading: bool,
    /// Bumped per new item or league, so a filter re-query doesn't orphan the estimate.
    estimate_gen: u64,
    estimate_league: String,
    item_task: TaskSlot,
    scout_task: TaskSlot,
    exchange_task: TaskSlot,
    estimate_task: TaskSlot,
    rates_task: TaskSlot,
    rates: Option<PriceRates>,
    rates_for: Option<String>,
    /// One of each currency met so far in Exalted, by league.
    units: HashMap<String, HashMap<String, f64>>,
    phase: Phase,
    pages: pages::Pages,
    tx: Sender<(u64, Msg)>,
    rx: Receiver<(u64, Msg)>,
    hotkey_rx: Receiver<Hotkey>,
    copy_status: Option<CopyStatus>,
    hint: Option<String>,
    pop_requested: bool,
    close_requested: bool,
    ctrl_held: bool,
    alt_held: bool,
    /// Hash of the last searched item, to de-dup repeated Ctrl+C.
    last_query_hash: Option<u64>,
    /// Bumped on each new price check. Async results carry the gen they were
    /// spawned under; a result whose gen is stale (the user moved to another
    /// item meanwhile) is dropped, so a late response can't overwrite the
    /// current item's icon/price (the "boots text, body-armour icon" bug).
    query_gen: u64,
    /// When the loaded item was last queried (cache freshness).
    last_query_at: Option<Instant>,
    search_took: Option<Duration>,
    /// Polling the clipboard after a detected Ctrl+C; drives the "reading…" spinner.
    awaiting_copy: bool,
    /// `None` if the tray failed to start (no SNI host).
    tray: Option<platform::TrayHandle>,
    settings_requested: bool,
    settings_close_requested: bool,
    quit_requested: bool,
    settings_note: Option<String>,
    config_file: config::ConfigFile,
    /// Which hotkey row is capturing a keypress; `None` = not recording.
    recording_hotkey: Option<HotkeySlot>,
    hotkeys: HotkeyHandle,
    session_status: SessionCheck,
    /// When the POESESSID field last changed, for debouncing; `None` when nothing pending.
    session_check_at: Option<Instant>,
    /// Bumped on each POESESSID change so a verdict for an older value is dropped.
    session_gen: u64,
    /// Soonest pending [`wake_at`](Self::wake_at) deadline.
    next_wake: Option<Instant>,
    /// Why the loaded results were fetched anonymously; `None` = with a usable session.
    results_anonymous: Option<&'static str>,
    /// When the session was last validated against the server; drives the
    /// automatic startup + periodic re-check so an expired cookie is noticed.
    last_session_check: Option<Instant>,
    /// The running session check overlaps the loaded results' search, so its verdict covers them.
    check_covers_results: bool,
    /// `session_gen` when the running search took its cookie.
    search_session_gen: u64,
    /// Whether the loaded item prices via per-item search or the bulk exchange.
    mode: PriceMode,
    scout_phase: ScoutPhase,
    exchange_phase: ExchangePhase,
    exchange_gen: u64,
    /// The `data/static` exchange id of the loaded stackable (the `want`).
    exchange_want_id: String,
    /// Currency exchange prices are shown in (the `have`); default Exalted.
    pay_currency: String,
}

impl QuickModeApp {
    /// Assemble the app from its already-built dependencies. Most callers want [`build_app`].
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        rt: tokio::runtime::Runtime,
        client: Arc<Client>,
        config: Config,
        leagues: Vec<League>,
        hotkey_rx: Receiver<Hotkey>,
        tray: Option<platform::TrayHandle>,
        hotkeys: HotkeyHandle,
        impersonate_settings: Arc<RwLock<ImpersonateSettings>>,
    ) -> Self {
        let (tx, rx) = channel();
        let estimate_league = config.league.clone();
        QuickModeApp {
            rt,
            client,
            impersonate_settings,
            config,
            leagues,
            item_text: String::new(),
            view: View::Item,
            item: None,
            icon_url: None,
            icons: trade_api::icons::ItemIcons::default(),
            filters: Vec::new(),
            unfilterable_mods: Vec::new(),
            equipment: Vec::new(),
            price_filter: PriceFilterState::default(),
            quality_filter: MinFilter::default(),
            ilvl_filter: MinFilter::default(),
            waystone_filter: MinFilter::default(),
            rarity_filter: String::new(),
            base_filter: None,
            misc: MISC_OPTIONS
                .iter()
                .map(|(key, label)| MiscToggle {
                    key,
                    label,
                    state: trade_api::MiscState::default(),
                })
                .collect(),
            looks: looks::States::default(),
            craft: craft::Craft::default(),
            answers: answers::Answers::default(),
            advisor: advisor::Advisor::default(),
            unnamed: None,
            picking_look: false,
            asking_direct_keys: None,
            updates: looks::Updates::default(),
            filter_dirty: false,
            searched: trade_api::DetailedFilters::default(),
            filter_texts: Vec::new(),
            filter_changed_at: Instant::now(),
            estimate: None,
            estimate_loading: false,
            estimate_gen: 0,
            estimate_league,
            item_task: TaskSlot::default(),
            scout_task: TaskSlot::default(),
            exchange_task: TaskSlot::default(),
            estimate_task: TaskSlot::default(),
            rates_task: TaskSlot::default(),
            rates: None,
            rates_for: None,
            units: HashMap::new(),
            phase: Phase::Idle,
            pages: pages::Pages::default(),
            tx,
            rx,
            hotkey_rx,
            copy_status: None,
            hint: None,
            pop_requested: false,
            close_requested: false,
            ctrl_held: false,
            alt_held: false,
            last_query_hash: None,
            query_gen: 0,
            last_query_at: None,
            search_took: None,
            awaiting_copy: false,
            tray,
            settings_requested: false,
            settings_close_requested: false,
            quit_requested: false,
            settings_note: None,
            config_file: config::ConfigFile::new(Config::path()),
            recording_hotkey: None,
            hotkeys,
            session_status: SessionCheck::Idle,
            session_check_at: None,
            session_gen: 0,
            next_wake: None,
            results_anonymous: None,
            last_session_check: None,
            check_covers_results: false,
            search_session_gen: 0,
            mode: PriceMode::Item,
            scout_phase: ScoutPhase::Idle,
            exchange_phase: ExchangePhase::Idle,
            exchange_gen: 0,
            exchange_want_id: String::new(),
            pay_currency: "exalted".to_string(),
        }
    }

    pub fn ctrl_held(&self) -> bool {
        self.ctrl_held
    }

    pub fn alt_held(&self) -> bool {
        self.alt_held
    }

    pub fn take_pop_request(&mut self) -> bool {
        self.leave_picker_on(self.pop_requested);
        std::mem::take(&mut self.pop_requested)
    }

    pub fn take_close_request(&mut self) -> bool {
        self.leave_picker_on(self.close_requested);
        std::mem::take(&mut self.close_requested)
    }

    pub fn take_settings_request(&mut self) -> bool {
        std::mem::take(&mut self.settings_requested)
    }

    pub fn take_settings_close_request(&mut self) -> bool {
        self.leave_picker_on(self.settings_close_requested);
        std::mem::take(&mut self.settings_close_requested)
    }

    fn leave_picker_on(&mut self, requested: bool) {
        self.picking_look &= !requested;
        if requested {
            self.asking_direct_keys = None;
        }
    }

    pub fn take_quit_request(&mut self) -> bool {
        std::mem::take(&mut self.quit_requested)
    }

    /// Whether a hotkey row in Settings is currently capturing a keypress.
    pub fn is_recording_hotkey(&self) -> bool {
        self.recording_hotkey.is_some()
    }

    pub fn hotkeys(&self) -> &platform::HotkeyControl {
        self.hotkeys.control()
    }

    pub fn cancel_hotkey_recording(&mut self) {
        self.recording_hotkey = None;
    }

    /// Store a recorded hotkey into the recording row, persist, and stop. Pushed live.
    pub fn commit_hotkey(&mut self, binding: String) {
        let Some(slot) = self.recording_hotkey.take() else {
            return;
        };
        match slot {
            HotkeySlot::Quick => self.config.hotkey_quick = binding,
            HotkeySlot::Macro => self.config.hotkey_macro = binding,
            HotkeySlot::Macro2 => self.config.hotkey_macro2 = binding,
            HotkeySlot::Close => self.config.hotkey_close = binding,
            HotkeySlot::Settings => self.config.hotkey_settings = binding,
        }
        // Apply to the running watcher first so the rebind is live even if the write fails.
        self.hotkeys.apply_config(&self.config);
        if let Err(e) = self.config_file.save_implicit(&self.config) {
            tracing::warn!(error = %e, "could not save hotkey");
            self.settings_note = Some(format!("Could not save: {e}"));
        } else {
            self.settings_note = None;
        }
    }

    pub fn position_mode(&self) -> &str {
        &self.config.position_mode
    }

    pub fn fixed_pos(&self) -> (i32, i32) {
        let shift = self.fixed_pos_shift();
        (self.config.fixed_x + shift, self.config.fixed_y)
    }

    fn fixed_pos_shift(&self) -> i32 {
        (FIXED_POS_WIDTH - self.surface_width(Surface::Popup) as i32) / 2
    }

    pub fn perf_metrics_enabled(&self) -> bool {
        self.config.perf_metrics
    }

    /// Persist a dragged popup position: switch to fixed mode at `(x, y)` and save.
    pub fn set_fixed_position(&mut self, x: i32, y: i32) {
        let x = x - self.fixed_pos_shift();
        if self.config.position_mode == "fixed"
            && self.config.fixed_x == x
            && self.config.fixed_y == y
        {
            return;
        }
        self.config.position_mode = "fixed".to_string();
        self.config.fixed_x = x;
        self.config.fixed_y = y;
        if let Err(e) = self.config_file.save_implicit(&self.config) {
            tracing::warn!(error = %e, "could not save dragged popup position");
        }
    }

    fn read_clipboard(&mut self, ctx: &egui::Context) {
        let (tx, ctx, gen) = (self.tx.clone(), ctx.clone(), self.query_gen);
        let copy = platform::begin_item_copy();
        self.rt.spawn_blocking(move || {
            copy.wait_for_chat();
            let read = platform::read_clipboard_text().map_err(|e| e.to_string());
            drop(copy);
            if tx.send((gen, Msg::ClipboardRead(read))).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn apply_clipboard_read(
        &mut self,
        gen: u64,
        read: Result<Option<String>, String>,
        ctx: &egui::Context,
    ) {
        if gen != self.query_gen {
            return;
        }
        match read {
            Ok(Some(text)) => {
                self.item_text = text;
                self.view = View::Item;
                self.looks.item_copied();
                self.start_price_check(ctx);
            }
            Ok(None) => self.clipboard_failed("Clipboard is empty.".to_string()),
            Err(e) => self.clipboard_failed(format!("Clipboard read failed: {e}")),
        }
    }

    fn clipboard_failed(&mut self, error: String) {
        self.hint = None;
        self.phase = Phase::Failed(error);
    }

    pub(crate) fn clipboard_error(&self) -> Option<&str> {
        match &self.phase {
            Phase::Failed(e) if e.starts_with("Clipboard") => Some(e),
            _ => None,
        }
    }

    /// Validate the POESESSID automatically: once on first use, then periodically and
    /// as results arrive, so an expired cookie flips to `Invalid` on its own — the user
    /// never has to open Settings to re-validate.
    /// [`spawn_session_check`](Self::spawn_session_check) stamps `last_session_check`.
    fn maybe_check_session(&mut self, max_age: Duration, ctx: &egui::Context) {
        // Only a well-formed value is sent; validating the rest would overwrite Malformed with Invalid.
        if !session_validatable(self.config.poesessid.as_deref()) {
            return;
        }
        // Don't add traffic while we're in a rate-limit / Cloudflare cooldown.
        if self.client.retry_in().is_some() {
            return;
        }
        // Don't stack checks while one is already in flight.
        if matches!(self.session_status, SessionCheck::Checking) {
            return;
        }
        if self
            .last_session_check
            .is_none_or(|t| t.elapsed() >= max_age)
        {
            self.spawn_session_check(ctx);
        }
    }

    fn check_session_behind_results(&mut self, ctx: &egui::Context) {
        if !matches!(self.session_status, SessionCheck::Invalid) {
            self.maybe_check_session(SESSION_FRESH, ctx);
        }
    }

    // Only a search or page still loading goes out by itself once a rate limit ends.
    pub(crate) fn if_queued<T>(&self, queued: T, otherwise: T) -> T {
        let waiting = match self.mode {
            PriceMode::Item => matches!(self.phase, Phase::Loading) || self.pages.loading(),
            PriceMode::Exchange => matches!(self.exchange_phase, ExchangePhase::Loading),
        };
        if waiting {
            queued
        } else {
            otherwise
        }
    }

    pub(crate) fn session_edited(&mut self, ctx: &egui::Context) {
        self.session_gen = self.session_gen.wrapping_add(1);
        self.session_check_at = None;
        self.drop_advice();
        let sid = self.config.poesessid.as_deref().unwrap_or_default();
        self.session_status = match trade_api::poesessid_format(sid) {
            trade_api::SessionIdFormat::Empty => SessionCheck::Idle,
            trade_api::SessionIdFormat::Malformed => SessionCheck::Malformed,
            trade_api::SessionIdFormat::WellFormed => {
                let now = Instant::now();
                self.session_check_at = Some(now);
                self.wake_at(ctx, now + POESESSID_DEBOUNCE);
                SessionCheck::Checking
            }
        };
    }

    fn fire_debounced_session_check(&mut self, ctx: &egui::Context) {
        let Some(at) = self.session_check_at else {
            return;
        };
        let due = at + POESESSID_DEBOUNCE;
        if Instant::now() >= due {
            self.session_check_at = None;
            self.spawn_session_check(ctx);
        } else {
            self.wake_at(ctx, due);
        }
    }

    // A one-shot timer: `request_repaint_after` would re-ping the overlay every frame.
    pub(crate) fn wake_at(&mut self, ctx: &egui::Context, at: Instant) {
        let now = Instant::now();
        if !should_arm_wake(self.next_wake, now, at) {
            return;
        }
        self.next_wake = Some(at);
        let ctx = ctx.clone();
        self.rt.spawn(async move {
            tokio::time::sleep_until(at.into()).await;
            ctx.request_repaint();
        });
    }

    fn cached_results_usable(&self) -> bool {
        if matches!(self.phase, Phase::Failed(_)) {
            return false;
        }
        match self.mode {
            PriceMode::Item => matches!(self.phase, Phase::Done(_) | Phase::Loading),
            PriceMode::Exchange => {
                matches!(self.scout_phase, ScoutPhase::Done(_) | ScoutPhase::Loading)
                    || matches!(
                        self.exchange_phase,
                        ExchangePhase::Done(_) | ExchangePhase::Loading
                    )
            }
        }
    }

    fn load_icons(&self) -> anyhow::Result<()> {
        let transport = ReqwestTransport::new(USER_AGENT)?;
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let dir = Config::definitions_cache_dir();
            let site = trade_api::icons::DEFAULT_BASE_URL;
            match trade_api::icons::fetch_icons_cached(&transport, site, &dir).await {
                Ok(icons) => drop(tx.send((0, Msg::Icons(icons)))),
                Err(e) => tracing::warn!(error = %e, "could not load the item icons"),
            }
        });
        Ok(())
    }

    fn load_mods(&self) -> anyhow::Result<()> {
        let transport = ReqwestTransport::new(USER_AGENT)?;
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let dir = Config::definitions_cache_dir();
            let site = trade_api::icons::DEFAULT_BASE_URL;
            let offer = |mods| drop(tx.send((0, Msg::Mods(mods))));
            if let Err(e) = trade_api::mods::load_mods(&transport, site, &dir, offer).await {
                tracing::warn!(error = %e, "could not load the modifiers");
            }
        });
        Ok(())
    }

    /// Push the current Cloudflare-bypass config into the shared transport state
    /// so a Settings change (toggle / cf_clearance) takes effect immediately.
    pub(crate) fn push_impersonate_settings(&self) {
        if let Ok(mut s) = self.impersonate_settings.write() {
            s.enabled = self.config.impersonate;
            s.cf_clearance.clone_from(&self.config.cf_clearance);
        }
    }

    pub(crate) fn direct_keys(&mut self, switch: impl FnOnce(&mut bool)) -> bool {
        let was = self.config.key_source == platform::KeySource::Evdev;
        let mut on = was;
        switch(&mut on);
        if on && !was {
            let access = platform::keyboard_access();
            self.asking_direct_keys = Some(looks::direct_keys::Asking::new(access));
        } else if was && !on {
            self.config.key_source = platform::KeySource::X11;
            self.hotkeys.apply_config(&self.config);
        }
        was && !on
    }

    pub(crate) fn turn_on_direct_keys(&mut self) {
        self.asking_direct_keys = None;
        self.config.key_source = platform::KeySource::Evdev;
        self.hotkeys.apply_config(&self.config);
        self.save_settings(None);
    }

    /// Why a query fired now would be anonymous (no usable session), if it would.
    pub(crate) fn session_anonymity(&self) -> Option<&'static str> {
        anonymous_reason(self.config.poesessid.as_deref(), &self.session_status)
    }

    fn tick_rate_limit(&mut self, ctx: &egui::Context) {
        if let Some(at) = rate_limit_wake(Instant::now(), self.client.retry_in()) {
            self.wake_at(ctx, at);
        }
        if self.advisor.running() {
            self.wake_at(ctx, Instant::now() + RATE_LIMIT_TICK);
        }
    }

    fn item_arrived(&mut self, text: String, ctx: &egui::Context) {
        self.hint = None;
        self.copy_status = None;
        self.awaiting_copy = false;
        // Always re-show the popup; only the API call is de-duped.
        self.pop_requested = true;
        self.looks.popped();
        self.craft.close_picker();
        let hash = item_hash(&text);
        if self.last_query_hash == Some(hash) {
            // Same item → keep cached results; refresh only if stale (TTL 0 = always stale).
            let ttl = Duration::from_secs(u64::from(self.config.cache_ttl_secs));
            let stale = !self.cached_results_usable()
                || self.last_query_at.is_none_or(|t| t.elapsed() >= ttl);
            if stale {
                tracing::info!("same item, cache stale → refreshing");
                self.rerun_query(ctx);
            } else {
                tracing::info!("same item, cache fresh → re-showing cached results");
            }
        } else {
            self.item_text = text;
            self.view = View::Item;
            self.looks.item_copied();
            self.start_price_check(ctx);
        }
    }

    fn copy_missed(&mut self) {
        self.awaiting_copy = false;
        self.pop_requested = true;
        self.hint = Some(
            "No item copied — nudge the mouse over the item, then press \
             Ctrl+C again. (POE2 skips the copy when the cursor is still.)"
                .to_string(),
        );
    }

    /// Drain the hotkey + price-check channels. Side-effect only; safe to call every frame.
    pub fn pump(&mut self, ctx: &egui::Context) {
        self.fire_debounced_session_check(ctx);
        self.maybe_check_session(SESSION_REVALIDATE, ctx);
        self.follow_price_currency(ctx);
        self.check_for_update();
        while let Ok(event) = self.hotkey_rx.try_recv() {
            match event {
                Hotkey::CopyStarted => {
                    self.hint = None;
                    self.awaiting_copy = true;
                    self.pop_requested = true;
                }
                Hotkey::Item { text } => self.item_arrived(text, ctx),
                Hotkey::Read { lines } => {
                    let name = reading::reward_in(&lines, self.client.currencies().names());
                    tracing::info!(?lines, ?name, "read the row under the cursor");
                    match name.map(reading::as_item_text) {
                        Some(text) => self.item_arrived(text, ctx),
                        None => self.copy_missed(),
                    }
                }
                Hotkey::Missed => self.copy_missed(),
                Hotkey::Close => {
                    // Alt+Tab leaves the popup for good.
                    if self.alt_held || !self.craft.takes_close() {
                        self.close_requested = true;
                    }
                }
                Hotkey::Mods { ctrl, alt } => {
                    self.ctrl_held = ctrl;
                    self.alt_held = alt;
                }
                Hotkey::Macro => {
                    looks::run_chat_macro(self.config.f5_command.clone());
                }
                Hotkey::Macro2 => {
                    looks::run_chat_macro(self.config.macro2_command.clone());
                }
                Hotkey::OpenSettings => {
                    self.picking_look = false;
                    self.asking_direct_keys = None;
                    self.settings_requested = true;
                }
                Hotkey::Quit => {
                    self.quit_requested = true;
                }
                Hotkey::ConfigReloaded(config) => {
                    self.apply_reloaded_config(*config, ctx);
                }
            }
        }

        while let Ok((gen, msg)) = self.rx.try_recv() {
            // Drop item-results from a superseded check (user switched items).
            let fresh = gen == self.query_gen;
            match msg {
                Msg::Result(result) => {
                    if !fresh {
                        continue;
                    }
                    if result.is_ok() {
                        self.check_session_behind_results(ctx);
                    }
                    match *result {
                        Ok(pc) => {
                            self.search_took = self.last_query_at.map(|at| at.elapsed());
                            self.remember_answer(&pc);
                            self.show_found(pc, ctx);
                        }
                        Err(e) => {
                            looks::retain_icons(ctx, &[]);
                            self.phase = Phase::Failed(e);
                        }
                    }
                    self.refresh_rates(ctx);
                }
                Msg::Advised(result) => {
                    if self.advisor.awaits(gen) {
                        self.advised(*result, ctx);
                    }
                }
                Msg::Page(page, result) => {
                    if fresh {
                        self.page_arrived(page, result, ctx);
                    }
                }
                Msg::Estimate(result) => {
                    if gen != self.estimate_gen {
                        continue;
                    }
                    self.estimate_loading = false;
                    match *result {
                        Ok(est) => self.estimate = est,
                        Err(e) => tracing::debug!(error = %e, "poeprices estimate failed"),
                    }
                }
                Msg::Scout(result) => {
                    if !fresh {
                        continue;
                    }
                    self.scout_phase = match *result {
                        Ok(Some(price)) => {
                            self.search_took = self.last_query_at.map(|at| at.elapsed());
                            self.offer_icon(ctx, price.icon_url.clone());
                            let keep: Vec<&str> = self.icon_url.as_deref().into_iter().collect();
                            looks::retain_icons(ctx, &keep);
                            ScoutPhase::Done(Box::new(price))
                        }
                        // No poe2scout data → fall back to the official exchange.
                        Ok(None) => {
                            tracing::info!("poe2scout had no data; falling back");
                            looks::retain_icons(ctx, &[]);
                            self.price_without_scout(ctx);
                            ScoutPhase::NotFound
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, "poe2scout price failed; falling back");
                            looks::retain_icons(ctx, &[]);
                            self.price_without_scout(ctx);
                            ScoutPhase::Failed(e)
                        }
                    };
                    self.refresh_rates(ctx);
                }
                Msg::Exchange(result) => {
                    if gen != self.exchange_gen {
                        continue;
                    }
                    self.exchange_phase = match *result {
                        Ok(ex) => {
                            self.search_took = self.last_query_at.map(|at| at.elapsed());
                            ExchangePhase::Done(ex)
                        }
                        Err(e) => ExchangePhase::Failed(e),
                    };
                    self.refresh_rates(ctx);
                }
                Msg::Rates(rates) => self.keep_rates(rates, fresh),
                Msg::Icons(icons) => {
                    self.offer_icons(icons);
                    let url = self.item.as_ref().and_then(|item| self.named_icon(item));
                    self.offer_icon(ctx, url);
                }
                Msg::Mods(mods) => self.offer_mods(mods),
                Msg::LatestVersion(version) => self.offer_update(version),
                Msg::Teleport(result) => {
                    // The popup was already hidden on click. Surface a failure by
                    // re-opening it with the error; a success stays hidden.
                    if let Err(e) = result {
                        tracing::warn!(error = %e, "hideout teleport failed");
                        self.copy_status =
                            Some(CopyStatus::Failed(format!("Teleport failed: {e}")));
                        self.pop_requested = true;
                    }
                }
                Msg::SessionChecked(status) => {
                    if gen != self.session_gen {
                        continue;
                    }
                    self.session_status = match status {
                        trade_api::SessionStatus::Valid { account } => SessionCheck::Valid(account),
                        trade_api::SessionStatus::Invalid => SessionCheck::Invalid,
                        trade_api::SessionStatus::Unknown(e) => {
                            tracing::debug!(error = %e, "could not verify POESESSID");
                            SessionCheck::Unknown
                        }
                    };
                    if !matches!(self.session_status, SessionCheck::Unknown) {
                        let refused = matches!(self.session_status, SessionCheck::Invalid);
                        self.note_refused_session(refused);
                        let anonymous = self.session_anonymity();
                        self.answers.session_judged(anonymous);
                        if self.check_covers_results {
                            self.results_anonymous = anonymous;
                        }
                    }
                }
                Msg::ClipboardRead(read) => self.apply_clipboard_read(gen, read, ctx),
                Msg::SessionPaste(text) => {
                    self.apply_session_paste(gen, text.as_deref(), ctx);
                }
            }
        }

        self.tick_rate_limit(ctx);
        self.update_tray();
    }

    pub(crate) fn show_found(&mut self, pc: trade_api::PriceCheck, ctx: &egui::Context) {
        let first = pc.listings.first();
        self.offer_icon(ctx, first.and_then(trade_api::ResultEntry::icon));
        let keep: Vec<&str> = pc
            .listings
            .iter()
            .filter_map(|e| e.item.get("icon").and_then(|v| v.as_str()))
            .chain(self.icon_url.as_deref())
            .collect();
        looks::retain_icons(ctx, &keep);
        self.phase = Phase::Done(pc);
    }

    /// Push the current app state to the tray tooltip (idempotent).
    fn update_tray(&mut self) {
        let Some(tray) = self.tray.as_mut() else {
            return;
        };
        let error = active_error(
            self.mode,
            &self.phase,
            &self.scout_phase,
            &self.exchange_phase,
        );
        tray.set_state(tray_state(self.client.retry_in(), error));
    }

    /// Apply the live-reloadable fields of a config reloaded from disk (realm needs a restart).
    fn apply_reloaded_config(
        &mut self,
        (new, seq): (Result<Config, String>, u64),
        ctx: &egui::Context,
    ) {
        // We saved after the watcher read the file, so its snapshot is stale.
        if self.config_file.wrote_since(seq) {
            tracing::debug!("dropping a config reload superseded by our own save");
            return;
        }
        let mut new = match new {
            Ok(new) => new,
            Err(error) => {
                self.config_file.set_invalid(Some(error));
                return;
            }
        };
        let carried = self.config_file.reloaded(&self.config, &mut new);
        let league_changed = new.league != self.config.league;
        let restart_needed = new.realm != self.config.realm;
        if league_changed {
            self.client.set_league(new.league.clone());
        }
        let session_changed = new.poesessid != self.config.poesessid;
        if session_changed {
            self.client.set_poesessid(new.poesessid.clone());
        }
        let look_changed = new.look != self.config.look;
        self.config = new;
        self.drop_stale_advice();
        if look_changed {
            self.look_changed(ctx);
        }
        if session_changed {
            self.session_edited(ctx);
        }
        self.hotkeys.apply_config(&self.config);
        self.push_impersonate_settings();
        if carried {
            self.save_settings(Some(CARRIED_NOTE));
        }
        if restart_needed {
            self.settings_note =
                Some("Saved. The realm change applies after a restart.".to_string());
        }
        tracing::info!(league_changed, restart_needed, "applied reloaded config");
        if league_changed {
            self.rerun_query(ctx);
        }
    }
}

const CARRIED_NOTE: &str = "Saved the changes you made while config.json was invalid.";

/// Longest gap between repaints while a rate-limit countdown is on screen.
const RATE_LIMIT_TICK: Duration = Duration::from_secs(1);

fn rate_limit_wake(now: Instant, wait: Option<Duration>) -> Option<Instant> {
    wait.map(|w| now + w.min(RATE_LIMIT_TICK))
}

fn should_arm_wake(pending: Option<Instant>, now: Instant, at: Instant) -> bool {
    at > now && !pending.is_some_and(|w| w > now && w <= at)
}

fn tray_state(wait: Option<Duration>, error: Option<&str>) -> platform::TrayState {
    if let Some(wait) = wait {
        platform::TrayState::RateLimited((wait.as_millis() as u64).div_ceil(1000))
    } else if let Some(e) = error {
        platform::TrayState::Error(e.lines().next().unwrap_or(e).to_string())
    } else {
        platform::TrayState::Listening
    }
}

fn active_error<'a>(
    mode: PriceMode,
    phase: &'a Phase,
    scout: &'a ScoutPhase,
    exchange: &'a ExchangePhase,
) -> Option<&'a str> {
    match (mode, phase, scout, exchange) {
        (_, Phase::Failed(e), ..) => Some(e),
        (PriceMode::Item, ..) | (PriceMode::Exchange, _, ScoutPhase::Done(_), _) => None,
        (PriceMode::Exchange, _, _, ExchangePhase::Failed(e))
        | (PriceMode::Exchange, _, ScoutPhase::Failed(e), ExchangePhase::Idle) => Some(e),
        _ => None,
    }
}

fn session_validatable(poesessid: Option<&str>) -> bool {
    trade_api::poesessid_format(poesessid.unwrap_or_default())
        == trade_api::SessionIdFormat::WellFormed
}

fn anonymous_reason(poesessid: Option<&str>, status: &SessionCheck) -> Option<&'static str> {
    match trade_api::poesessid_format(poesessid.unwrap_or_default()) {
        trade_api::SessionIdFormat::Empty => Some("not set"),
        trade_api::SessionIdFormat::Malformed => Some("malformed"),
        trade_api::SessionIdFormat::WellFormed => {
            matches!(status, SessionCheck::Invalid).then_some("expired or invalid")
        }
    }
}

/// Workspace crates the `auto`/dev directive raises to `debug` (deps stay at `info`).
const APP_CRATES: &[&str] = &[
    "kingsmerchant",
    "overlay",
    "ui",
    "platform_linux",
    "trade_api",
    "parser",
];

/// Resolve a [`Config::log_level`](config::Config) into a `tracing` `EnvFilter` directive.
pub fn resolve_log_filter(level: &str) -> String {
    match level.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => {
            if cfg!(debug_assertions) {
                let ours = APP_CRATES
                    .iter()
                    .map(|c| format!("{c}=debug"))
                    .collect::<Vec<_>>()
                    .join(",");
                format!("info,{ours}")
            } else {
                "error".to_string()
            }
        }
        explicit => explicit.to_string(),
    }
}

/// Install the HTTP/image loaders egui_extras needs for item icons.
pub fn install_loaders(ctx: &egui::Context) {
    egui_extras::install_image_loaders(ctx);
}

/// Is this league id a Hardcore variant (`Hardcore`, `HC <league>`, `Hardcore <league>`)?
fn is_hardcore_league(id: &str) -> bool {
    id == "Hardcore" || id.starts_with("HC ") || id.starts_with("Hardcore ")
}

/// The auto-default league: the first non-HC entry GGG returns; `None` if the list is empty.
fn resolve_auto_league(leagues: &[League]) -> Option<String> {
    leagues
        .iter()
        .find(|l| !is_hardcore_league(&l.id))
        .map(|l| l.id.clone())
}

/// Build a ready-to-render [`QuickModeApp`]: load settings, runtime, definitions, leagues, client.
///
/// League auto-resolves unless pinned. `POE_LEAGUE` / `POE_REALM` override for the run (not persisted).
pub fn build_app(
    hotkey_rx: Receiver<Hotkey>,
    tray: Option<platform::TrayHandle>,
    hotkeys: HotkeyHandle,
) -> anyhow::Result<QuickModeApp> {
    let (mut config, config_error) = match Config::load() {
        Ok(config) => (config, None),
        Err(e) => (Config::default(), Some(format!("{e:#}"))),
    };
    let mut config_file =
        config::ConfigFile::new(Config::path()).with_overrides(config::EnvOverrides::from_env());
    config_file.set_invalid(config_error);
    config_file.apply_overrides(&mut config);
    let league_explicit = config.league_pinned || config_file.league_overridden();

    let rt = tokio::runtime::Runtime::new()?;
    // The default rustls transport, wrapped so the Chrome-emulation bypass can be
    // toggled live from Settings. Shared `impersonate_settings` lets the UI flip it.
    let impersonate_settings = Arc::new(RwLock::new(ImpersonateSettings {
        enabled: config.impersonate,
        cf_clearance: config.cf_clearance.clone(),
    }));
    let transport = ImpersonateTransport::new(
        ReqwestTransport::new(USER_AGENT)?,
        Arc::clone(&impersonate_settings),
    )?;
    tracing::info!("fetching trade definitions…");
    let (stats, items, currencies) = rt
        .block_on(fetch_definitions_cached(
            &transport,
            BASE_URL,
            &Config::definitions_cache_dir(),
        ))
        .map_err(|e| anyhow::anyhow!("loading definitions: {e}"))?;
    let leagues = rt
        .block_on(fetch_leagues(&transport, BASE_URL))
        .unwrap_or_else(|e| {
            tracing::warn!(error = %e, "could not fetch leagues; selector disabled");
            Vec::new()
        });

    // Respect an explicit pick; otherwise take the latest non-HC league.
    if !league_explicit {
        match resolve_auto_league(&leagues) {
            Some(def) => {
                config.league = def;
                // Persist so disk matches memory (else a hot-reload reads the stale value).
                if let Err(e) = config_file.save_implicit(&config) {
                    tracing::warn!(error = %e, "could not persist resolved league");
                }
            }
            None if config.league.is_empty() => {
                tracing::warn!("no leagues fetched and none saved; falling back to Standard");
                config.league = "Standard".to_string();
            }
            None => {}
        }
    }
    tracing::info!(
        path = %config::Config::path().display(),
        league = %config.league,
        pinned = league_explicit,
        "resolved league"
    );

    let mut client_config = ClientConfig::new(&config.league);
    client_config.realm.clone_from(&config.realm);
    client_config.cache_dir = Some(Config::definitions_cache_dir());
    let client = Arc::new(TradeClient::new(
        transport,
        client_config,
        stats,
        items,
        currencies,
    ));
    client.set_poesessid(config.poesessid.clone());

    config_file.mark_synced(&config);
    let mut app = QuickModeApp::new(
        rt,
        client,
        config,
        leagues,
        hotkey_rx,
        tray,
        hotkeys,
        impersonate_settings,
    );
    app.config_file = config_file;
    app.load_icons()?;
    app.load_mods()?;
    app.updates.watching = true;
    Ok(app)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{
        active_error, anonymous_reason, is_hardcore_league, rate_limit_wake, resolve_auto_league,
        resolve_log_filter, session_validatable, should_arm_wake, tray_state, RATE_LIMIT_TICK,
    };
    use crate::model::{ExchangePhase, Phase, PriceMode, ScoutPhase, SessionCheck};
    use platform::TrayState;
    use trade_api::League;

    const GOOD_SID: &str = "0123456789abcdef0123456789abcdef";

    fn league(id: &str) -> League {
        League {
            id: id.to_string(),
            text: id.to_string(),
        }
    }

    #[test]
    fn hardcore_leagues_are_detected_by_id_shape() {
        assert!(is_hardcore_league("Hardcore"));
        assert!(is_hardcore_league("HC Runes of Aldur"));
        assert!(is_hardcore_league("Hardcore Runes of Aldur"));
        assert!(!is_hardcore_league("Standard"));
        assert!(!is_hardcore_league("Runes of Aldur"));
        assert!(!is_hardcore_league("HCSSF"));
    }

    #[test]
    fn auto_league_picks_first_non_hardcore_entry() {
        let challenge = [
            league("Runes of Aldur"),
            league("HC Runes of Aldur"),
            league("Standard"),
            league("Hardcore"),
        ];
        assert_eq!(
            resolve_auto_league(&challenge).as_deref(),
            Some("Runes of Aldur")
        );
        let between = [league("Standard"), league("Hardcore")];
        assert_eq!(resolve_auto_league(&between).as_deref(), Some("Standard"));
        assert_eq!(resolve_auto_league(&[]), None);
    }

    #[test]
    fn explicit_levels_pass_through_lowercased() {
        assert_eq!(resolve_log_filter("error"), "error");
        assert_eq!(resolve_log_filter("WARN"), "warn");
        assert_eq!(resolve_log_filter("  Trace "), "trace");
        assert_eq!(resolve_log_filter("off"), "off");
    }

    #[test]
    fn auto_is_build_profile_dependent() {
        let dev = resolve_log_filter("auto");
        assert_eq!(resolve_log_filter(""), dev);
        assert!(
            dev.starts_with("info"),
            "dev directive caps deps at info: {dev}"
        );
        assert!(
            dev.contains("ui=debug"),
            "dev directive raises our crates: {dev}"
        );
        assert!(!dev.contains("error"));
    }

    #[test]
    fn rate_limit_wake_is_capped_at_one_tick() {
        let now = Instant::now();
        assert_eq!(rate_limit_wake(now, None), None);
        assert_eq!(
            rate_limit_wake(now, Some(Duration::from_millis(300))),
            Some(now + Duration::from_millis(300))
        );
        assert_eq!(
            rate_limit_wake(now, Some(Duration::from_secs(45))),
            Some(now + RATE_LIMIT_TICK)
        );
    }

    #[test]
    fn countdown_arms_one_timer_per_tick_and_never_spins() {
        let start = Instant::now();
        let deadline = start + Duration::from_millis(3500);
        let mut pending = None;
        let mut armed = Vec::new();
        for frame in 0..2000u32 {
            let now = start + Duration::from_millis(u64::from(frame) * 2);
            if let Some(at) = rate_limit_wake(now, deadline.checked_duration_since(now)) {
                if should_arm_wake(pending, now, at) {
                    pending = Some(at);
                    armed.push(at);
                }
            }
        }
        assert!(armed.len() <= 5, "timers piled up: {}", armed.len());
        assert!(armed.windows(2).all(|w| w[0] < w[1]), "wakes must advance");
        assert_eq!(armed.last().copied(), Some(deadline));
    }

    #[test]
    fn wake_is_skipped_when_an_earlier_one_is_pending() {
        let now = Instant::now();
        let soon = now + Duration::from_millis(200);
        let later = now + Duration::from_secs(2);
        assert!(!should_arm_wake(Some(soon), now, later));
        assert!(!should_arm_wake(Some(soon), now, soon));
        assert!(should_arm_wake(Some(later), now, soon));
        assert!(should_arm_wake(
            Some(now),
            now + Duration::from_secs(1),
            later
        ));
        assert!(should_arm_wake(None, now, later));
        assert!(!should_arm_wake(None, now, now));
    }

    #[test]
    fn tray_prefers_rate_limit_then_error_then_listening() {
        let err = Some("boom\nsecond line");
        assert_eq!(
            tray_state(Some(Duration::from_millis(1200)), err),
            TrayState::RateLimited(2)
        );
        assert_eq!(tray_state(None, err), TrayState::Error("boom".to_string()));
        assert_eq!(tray_state(None, None), TrayState::Listening);
    }

    #[test]
    fn tray_error_follows_the_active_mode() {
        let error = |mode, phase: &Phase, scout: &ScoutPhase, ex: &ExchangePhase| {
            active_error(mode, phase, scout, ex).map(str::to_string)
        };
        let item_failed = Phase::Failed("item search failed".to_string());
        let item = |phase: &Phase| {
            error(
                PriceMode::Item,
                phase,
                &ScoutPhase::Idle,
                &ExchangePhase::Idle,
            )
        };
        assert_eq!(item(&item_failed).as_deref(), Some("item search failed"));
        assert_eq!(item(&Phase::Loading), None);

        let exchange = |scout: &ScoutPhase, ex: &ExchangePhase| {
            error(PriceMode::Exchange, &Phase::Idle, scout, ex)
        };
        let ex_failed = ExchangePhase::Failed("exchange down".to_string());
        let scout_failed = ScoutPhase::Failed("scout down".to_string());
        assert_eq!(
            exchange(&ScoutPhase::NotFound, &ex_failed).as_deref(),
            Some("exchange down")
        );
        assert_eq!(
            exchange(&scout_failed, &ex_failed).as_deref(),
            Some("exchange down")
        );
        assert_eq!(
            exchange(&scout_failed, &ExchangePhase::Idle).as_deref(),
            Some("scout down")
        );
        assert_eq!(exchange(&scout_failed, &ExchangePhase::Loading), None);
        assert_eq!(exchange(&ScoutPhase::Loading, &ExchangePhase::Idle), None);

        assert_eq!(
            error(
                PriceMode::Exchange,
                &item_failed,
                &ScoutPhase::Loading,
                &ExchangePhase::Idle
            )
            .as_deref(),
            Some("item search failed"),
            "the popup shows this error in exchange mode, so the tray does too"
        );
    }

    #[test]
    fn only_well_formed_session_ids_are_validated() {
        assert!(session_validatable(Some(GOOD_SID)));
        assert!(session_validatable(Some(&format!(" {GOOD_SID}\n"))));
        assert!(!session_validatable(Some("deadbeef")));
        assert!(!session_validatable(Some("")));
        assert!(!session_validatable(None));
    }

    #[test]
    fn anonymous_reason_tracks_the_session_used() {
        assert_eq!(anonymous_reason(None, &SessionCheck::Idle), Some("not set"));
        assert_eq!(
            anonymous_reason(Some("  "), &SessionCheck::Idle),
            Some("not set")
        );
        assert_eq!(
            anonymous_reason(Some("deadbeef"), &SessionCheck::Malformed),
            Some("malformed")
        );
        assert_eq!(
            anonymous_reason(Some("deadbeef"), &SessionCheck::Invalid),
            Some("malformed")
        );
        assert_eq!(
            anonymous_reason(Some(GOOD_SID), &SessionCheck::Invalid),
            Some("expired or invalid")
        );
        for ok in [
            SessionCheck::Idle,
            SessionCheck::Checking,
            SessionCheck::Valid(None),
            SessionCheck::Unknown,
        ] {
            assert_eq!(anonymous_reason(Some(GOOD_SID), &ok), None);
        }
    }
}
