use egui::ecolor::Hsva;
use egui::{pos2, vec2, Align, Color32, Id, Painter, Pos2, Rect, Response, Ui};
use egui_phosphor::regular as ph;

use super::Screens;
use crate::asking::{MEDIAN_SIZES, PRICINGS};
use crate::config::{Config, MAX_CACHE_TTL_SECS};
use crate::looks::common::colors::{parse_hex, presets, to_hex};
use crate::looks::common::tips;
use crate::looks::common::updates::update_link;
use crate::looks::common::{
    copy_session_id, session_help, EXPERIMENTAL, READ_REWARDS, SESSION_REFUSED,
};
use crate::looks::LOOK_TIP;
use crate::model::SessionCheck;
use crate::HotkeySlot;

use super::dial::{self, Face, Mood};
use super::kit::{self, bold, medium, Field, Key};
use super::shape::{Blade, Side, PITCH};
use super::state::SettingsPage;
use super::theme::{self, Theme};
use super::wings::{Wings, PAD};

const DEFAULT_PRESET: &str = "Moonlit";
const RESTART_NOTE: &str = "Realm and log level apply after a restart";

const PAGES: f32 = 116.0;
const CONTROLS: f32 = 456.0;
const ROWS: usize = 9;
const LABEL: f32 = 128.0;
const BUTTON: f32 = 27.0;
const KEYCAP: f32 = 118.0;

const PAGE_NAMES: &[(SettingsPage, &str)] = &[
    (SettingsPage::Trade, "Trade site"),
    (SettingsPage::Search, "Searching"),
    (SettingsPage::Keys, "Keys"),
    (SettingsPage::Look, "Colours"),
    (SettingsPage::System, "System"),
    (SettingsPage::Experimental, EXPERIMENTAL),
];

const REALMS: &[(&str, &str, &str)] = &[
    ("pc", "PC", ""),
    ("sony", "PlayStation", ""),
    ("xbox", "Xbox", ""),
];

const TRADE_STATUSES: &[(&str, &str)] = &[
    ("securable", "Instant Buyout"),
    ("online", "Online"),
    ("available", "Online + Buyout"),
    ("any", "Any"),
];

const POSITION_MODES: &[(&str, &str)] = &[("center", "Center"), ("fixed", "Fixed")];

/// `auto` = error in release, debug in dev; the rest map to tracing levels.
const LOG_LEVELS: &[(&str, &str)] = &[
    ("auto", "Auto"),
    ("off", "Off"),
    ("error", "Error"),
    ("warn", "Warn"),
    ("info", "Info"),
    ("debug", "Debug"),
    ("trace", "Trace"),
];

const COLOURS: &[(&str, &str)] = &[
    (
        "Price dial",
        "The big price dial, and highlights such as titles, chosen options, switches and sliders.",
    ),
    (
        "Mod text",
        "The text of ordinary mods, on the item and in the search filters.",
    ),
    (
        "Online dot",
        "The dot beside sellers who are online, and the ticks that show something worked.",
    ),
    (
        "Highlight",
        "The fill of what you point at, the current page's button and switches that are off.",
    ),
    (
        "Background",
        "The fill of the bars and the ring round the dial; text turns light or dark to suit it.",
    ),
    (
        "Border",
        "The thin outline round every bar and round the price dial.",
    ),
];

const SHADES: [&str; 3] = ["Hue", "Saturation", "Brightness"];

const SESSION_HELP: &str = "Optional, for the hideout teleport. Hover here to see how to get it.";
const CLEARANCE_HELP: &str = "From the same cookies. Expires in a few hours, then paste a new one.";

#[derive(Default)]
struct Edits {
    changed: bool,
    requery: bool,
    reseed: bool,
    restart: bool,
}

struct Rows<'a> {
    wings: &'a Wings,
    next: usize,
}

impl Rows<'_> {
    fn blade(&mut self, ui: &mut Ui) -> Blade {
        let row = self.next.min(self.wings.body_rows() - 1);
        self.next += 1;
        self.wings
            .row(ui, Side::Right, row)
            .expect("settings rows never scroll")
    }

    fn plain(&mut self, ui: &mut Ui) -> Rect {
        let blade = self.blade(ui);
        blade.paint(ui.painter(), theme::ink(), theme::rim());
        self.wings.content(ui);
        blade.inner()
    }

    fn labelled(&mut self, ui: &mut Ui, label: &str, aside: &str) -> Rect {
        let rect = self.plain(ui);
        let runs = [
            (label, medium(15.0), theme::text()),
            (aside, medium(13.0), theme::dim()),
        ];
        let galley = kit::line(ui, &runs, rect.width());
        let used = kit::left(ui.painter(), rect, galley);
        let start = (rect.min.x + LABEL).max(used.right() + 10.0);
        rect.with_min_x(start)
    }

    fn explained(&mut self, ui: &mut Ui, label: &str, help: &str) -> Rect {
        let rect = self.labelled(ui, label, "");
        explain(ui, rect, label, help);
        rect
    }

    fn prose(&mut self, ui: &mut Ui, text: &str, more: &str) {
        let rect = self.plain(ui);
        let galley = kit::shrink(ui, text, 14.0, rect.width(), theme::dim());
        kit::left(ui.painter(), rect, galley);
        let whole = ui.interact(rect, Id::unique("prose").with(text), egui::Sense::hover());
        kit::tip(ui, &whole, more);
    }

    fn switch(&mut self, ui: &mut Ui, label: &str, help: &str, on: &mut bool) -> bool {
        let blade = self.blade(ui);
        let id = Id::unique("switch").with(label);
        blade.paint(ui.painter(), theme::ink(), theme::rim());
        self.wings.content(ui);
        let rect = blade.inner();
        let galley = kit::line(ui, &[(label, medium(15.0), theme::text())], rect.width());
        kit::left(ui.painter(), rect, galley);
        let row = kit::switch(ui, blade.rect().with_max_x(rect.max.x), id, on);
        kit::tip(ui, &row, help);
        row.clicked()
    }
}

impl Screens<'_> {
    /// Render the settings surface. Call [`pump`](Self::pump) first.
    pub(super) fn settings_content(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        theme::set_active(self.theme);
        // Esc closes the settings panel when it has focus (via Wayland).
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.app.settings_close_requested = true;
        }

        let page = self.app.looks.floating.settings_page;
        let half = Wings::half_height(ROWS);
        let left = PAD + PAGES + super::wings::BEZEL + 5.0;
        let center = pos2(left, PAD + half);
        let mut wings = Wings::new(center, ROWS, [PAGES, CONTROLS], [f32::MAX; 2]);
        let notices = usize::from(self.app.config_file.invalid().is_some())
            + usize::from(self.app.settings_note.is_some());
        let height = wings.bottom() + PITCH * notices.max(1) as f32 + PAD;
        ui.allocate_rect(
            Rect::from_min_size(Pos2::ZERO, vec2(ui.max_rect().width(), height)),
            egui::Sense::hover(),
        );
        wings.note_solid(ui);
        let face = Self::settings_face(page);
        dial::light(&face);

        let picking = self.app.looks.floating.picking_league;
        wings.swap_content(ui, Id::unique(("settings-page", page, picking)));
        self.settings_pages(ui, &wings, page);
        let mut edits = Edits::default();
        let used = self.page_rows(ui, page);
        let from = match page {
            SettingsPage::Look => 0,
            _ => ROWS.saturating_sub(used) / 2,
        };
        if !picking {
            wings.ghosts(ui, Side::Right, from..from + used);
        }
        let mut rows = Rows {
            wings: &wings,
            next: from,
        };
        match page {
            _ if picking => self.settings_leagues(ui, &mut wings, &mut edits),
            SettingsPage::Trade => self.trade_settings(ui, &ctx, &mut rows, &mut edits),
            SettingsPage::Search => self.search_settings(ui, &mut rows, &mut edits),
            SettingsPage::Keys => self.key_settings(ui, &mut rows, &mut edits),
            SettingsPage::Look => self.look_settings(ui, &mut rows, &mut edits),
            SettingsPage::System => self.system_settings(ui, &mut rows, &mut edits),
            SettingsPage::Experimental => self.experiments(ui, &mut rows, &mut edits),
        }
        self.settings_edges(ui, &wings);
        ui.set_opacity(1.0);

        let reach = Rect::from_center_size(center, egui::Vec2::splat(dial::FACE));
        let disc = ui.interact(reach, Id::unique("dial"), egui::Sense::hover());
        dial::draw(ui, center, &face, &disc);
        self.settings_notices(ui, wings.bottom());

        if wings.animating() {
            ctx.request_repaint();
        }
        self.keep(&ctx, &edits);
    }

    fn keep(&mut self, ctx: &egui::Context, edits: &Edits) {
        if edits.changed {
            self.app
                .save_settings(edits.restart.then_some(RESTART_NOTE));
        }
        // Rebuild the live palette so the overlay paints new colours next frame.
        // Re-seed re-prices on its own; a plain `requery` keeps the existing filters.
        if edits.reseed {
            self.app.reseed_filters(ctx);
        } else if edits.requery {
            self.app.rerun_query(ctx);
        }
    }

    fn settings_face(page: SettingsPage) -> Face {
        if page == SettingsPage::Look {
            return Face {
                mood: Mood::Lit,
                numeral: true,
                above: "sample".to_string(),
                unit: "exalted".to_string(),
                below: vec!["247 listed".to_string()],
                ..Face::message("19", &[])
            };
        }
        let name = PAGE_NAMES
            .iter()
            .find(|(p, _)| *p == page)
            .map_or("", |(_, name)| *name);
        Face::message(name, &[])
    }

    fn page_rows(&self, ui: &Ui, page: SettingsPage) -> usize {
        match page {
            SettingsPage::Trade if self.app.config.impersonate => 8,
            SettingsPage::Search => 5,
            SettingsPage::Keys => 7,
            SettingsPage::Look if editing_colour(ui).is_some() => 9,
            SettingsPage::Trade | SettingsPage::Look => 6,
            SettingsPage::System if self.app.config.position_mode == "fixed" => 6,
            SettingsPage::System => 4,
            SettingsPage::Experimental => 2,
        }
    }

    fn settings_pages(&mut self, ui: &mut Ui, wings: &Wings, page: SettingsPage) {
        let from = (ROWS - PAGE_NAMES.len()) / 2;
        for (i, (target, name)) in PAGE_NAMES.iter().enumerate() {
            let Some(blade) = wings.row(ui, Side::Left, from + i) else {
                continue;
            };
            let key = Key {
                id: Id::unique("settings-page").with(i),
                icon: None,
                text: name,
                tip: "",
                active: *target == page,
            };
            if kit::key(ui, &blade, &key) {
                self.app.looks.floating.settings_page = *target;
                self.app.looks.floating.picking_league = false;
                self.app.recording_hotkey = None;
            }
        }
        wings.ghosts(ui, Side::Left, from..from + PAGE_NAMES.len());
    }

    fn settings_edges(&mut self, ui: &mut Ui, wings: &Wings) {
        let blade = wings.header(ui, Side::Left);
        blade.paint(ui.painter(), theme::ink(), theme::rim());
        let title = kit::line(ui, &[("Settings", bold(17.0), theme::accent())], PAGES);
        kit::middle(ui.painter(), blade.inner(), title);

        let blade = wings.header(ui, Side::Right);
        blade.paint(ui.painter(), theme::ink(), theme::rim());
        let rect = blade.inner();
        let runs = [("Kingsmerchant", medium(15.0), theme::text())];
        let name = kit::line(ui, &runs, rect.width());
        kit::left(ui.painter(), rect, name);
        let spot = Rect::from_min_max(
            pos2(rect.max.x - 28.0, blade.rect().min.y),
            pos2(rect.max.x + 4.0, blade.rect().max.y),
        );
        let id = Id::unique("settings-close");
        if kit::icon_button(ui, spot, id, ph::X, "Close (Esc)", true) {
            self.app.settings_close_requested = true;
        }

        let blade = wings.footer(ui, Side::Left);
        let label = self.app.config.look.label();
        let key = Key {
            id: Id::unique("look"),
            icon: Some(ph::PALETTE),
            text: &label,
            tip: LOOK_TIP,
            active: true,
        };
        if kit::key(ui, &blade, &key) {
            self.app.open_look_picker();
        }

        let blade = wings.footer(ui, Side::Right);
        blade.paint(ui.painter(), theme::ink(), theme::rim());
        let rect = blade.inner();
        let update = self.app.update_note();
        let path = Config::path().display().to_string();
        let version = [(
            concat!("v", env!("APP_VERSION")),
            medium(14.0),
            theme::dim(),
        )];
        let version = kit::line(ui, &version, rect.width());
        let version = kit::right(ui.painter(), rect, version);
        let room = version.left() - rect.left() - 14.0;
        if let Some(update) = update {
            let update = kit::shrink(ui, &update, 14.0, room, theme::accent());
            let update = kit::left(ui.painter(), rect, update);
            kit::tip(ui, &update_link(ui, update), tips::GET_UPDATE);
            return;
        }
        let path = kit::shrink(ui, &path, 14.0, room, theme::dim());
        let path = kit::left(ui.painter(), rect, path);
        let about = ui.interact(path, Id::unique("config-path"), egui::Sense::hover());
        kit::tip(ui, &about, tips::CONFIG_FILE);
    }

    fn settings_notices(&mut self, ui: &mut Ui, bottom: f32) {
        let x = ui.max_rect().width() / 2.0;
        let mut y = bottom + PITCH / 2.0 - 1.0;
        let note = |ui: &Ui, y: &mut f32, icon: &str, text: &str, fixes: bool| {
            let color = if fixes { theme::WARN } else { theme::text() };
            let runs = [
                (icon, medium(16.0), color),
                ("  ", medium(15.0), color),
                (text, medium(15.0), color),
            ];
            let response = kit::capsule(ui, pos2(x, *y), &runs, Id::unique(("note", icon)), fixes);
            *y += PITCH;
            response
        };
        if let Some(error) = self.app.config_file.invalid().map(str::to_owned) {
            let text = "config.json is invalid, so nothing here is being saved. Click to \
                        overwrite it; the broken file is backed up first";
            let response = note(ui, &mut y, ph::WARNING, text, true);
            kit::tip(ui, &response, &error);
            if response.clicked() {
                self.overwrite_config();
            }
        }
        // A note only on restart-required change or save failure; plain saves are silent.
        if let Some(text) = &self.app.settings_note {
            note(ui, &mut y, ph::INFO, text, false);
        }
    }

    fn overwrite_config(&mut self) {
        self.app.settings_note = Some(match self.app.config_file.save_explicit(&self.app.config) {
            Ok(Some(bak)) => format!("Saved. The invalid file was backed up to {}", bak.display()),
            Ok(None) => "Saved.".to_string(),
            Err(e) => {
                tracing::warn!(error = %e, "could not overwrite config");
                format!("Could not save: {e:#}")
            }
        });
    }

    fn settings_leagues(&mut self, ui: &mut Ui, wings: &mut Wings, edits: &mut Edits) {
        let count = self.app.leagues.len();
        wings.scrollable(ui, Side::Right, Id::unique("settings-leagues"), count);
        let from = ROWS.saturating_sub(count) / 2;
        wings.ghosts(ui, Side::Right, from..from + count);
        let mut chosen = None;
        for (i, league) in self.app.leagues.iter().enumerate() {
            let Some(blade) = wings.row(ui, Side::Right, from + i) else {
                continue;
            };
            let active = league.id == self.app.config.league;
            let key = Key {
                id: Id::unique("settings-league").with(i),
                icon: active.then_some(ph::CHECK),
                text: &league.text,
                tip: "",
                active,
            };
            if kit::key(ui, &blade, &key) {
                chosen = Some(league.id.clone());
            }
        }
        ui.set_opacity(1.0);
        if let Some(chosen) = chosen {
            self.app.looks.floating.picking_league = false;
            if chosen != self.app.config.league {
                self.app.config.league.clone_from(&chosen);
                // An explicit pick pins the league (stops auto-resolve).
                self.app.config.league_pinned = true;
                self.app.client.set_league(chosen);
                edits.changed = true;
                edits.requery = true;
            }
        }
    }

    fn trade_settings(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        rows: &mut Rows,
        edits: &mut Edits,
    ) {
        let rect = rows.explained(ui, "League", tips::LEAGUE);
        let label = format!("{}  {}", self.app.config.league, ph::CARET_DOWN);
        if text_button(ui, rect, Id::unique("pick-league"), &label, false).clicked()
            && !self.app.leagues.is_empty()
        {
            self.app.looks.floating.picking_league = true;
        }

        // Realm is read into the request URL at startup.
        let rect = rows.labelled(ui, "Realm", "  after a restart");
        explain(ui, rect, "Realm", tips::REALM);
        let current = self.app.config.realm.clone().unwrap_or_else(|| "pc".into());
        if let Some(realm) = kit::options(ui, rect, Id::unique("realm"), REALMS, current.as_str()) {
            self.app.config.realm = (realm != "pc").then(|| realm.to_string());
            edits.changed = true;
            edits.restart = true;
        }

        let rect = rows.explained(ui, "Sellers", tips::SELLERS);
        let current = match self.app.config.trade_status.as_str() {
            status if TRADE_STATUSES.iter().any(|(id, _)| *id == status) => status,
            _ => "securable",
        }
        .to_string();
        let id = Id::unique("trade-status");
        let options = with_help(TRADE_STATUSES, tips::sellers);
        if let Some(status) = kit::options(ui, rect, id, &options, current.as_str()) {
            self.app.config.trade_status = status.to_string();
            edits.changed = true;
            edits.requery = true;
        }

        self.session_row(ui, ctx, rows, edits);
        rows.prose(ui, SESSION_HELP, &session_help());

        let mut bypass = self.app.config.impersonate;
        let mut bypass_changed = rows.switch(
            ui,
            "Cloudflare bypass (pose as Chrome)",
            tips::CLOUDFLARE,
            &mut bypass,
        );
        self.app.config.impersonate = bypass;
        if bypass && !bypass_changed {
            let rect = rows.explained(ui, "cf_clearance", tips::CLEARANCE);
            let mut value = self.app.config.cf_clearance.clone().unwrap_or_default();
            let field = Field {
                id: Id::unique("cf-clearance"),
                hint: "cookie value",
                align: Align::Min,
                color: theme::text(),
                secret: true,
            };
            if kit::field(ui, rect, &mut value, &field).changed() {
                let trimmed = value.trim().to_string();
                self.app.config.cf_clearance = (!trimmed.is_empty()).then_some(trimmed);
                bypass_changed = true;
            }
            rows.prose(ui, CLEARANCE_HELP, tips::CLEARANCE);
        }
        if bypass_changed {
            edits.changed = true;
            self.app.push_impersonate_settings();
        }
    }

    // The session cookie is live: it unlocks the Instant Buyout teleport button.
    fn session_row(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        rows: &mut Rows,
        edits: &mut Edits,
    ) {
        let rect = rows.explained(ui, "POESESSID", tips::SESSION);
        let mut sid = self.app.config.poesessid.clone().unwrap_or_default();
        let shown_id = Id::unique("show-poesessid");
        let shown = ui.data(|d| d.get_temp::<bool>(shown_id).unwrap_or(false));
        let mut x = rect.max.x + 6.0;
        let mut button = |ui: &Ui, icon: &str, help: &str| {
            x -= BUTTON;
            let spot = Rect::from_x_y_ranges(x..=x + BUTTON, rect.y_range());
            kit::icon_button(ui, spot, Id::unique("session").with(help), icon, help, true)
        };
        let paste = button(ui, ph::CLIPBOARD_TEXT, "Paste");
        let cut = button(ui, ph::SCISSORS, "Cut: copy it and clear this field");
        let copy = button(ui, ph::COPY, "Copy");
        let (eye, help) = if shown {
            (ph::EYE_SLASH, "Hide")
        } else {
            (ph::EYE, "Show")
        };
        if button(ui, eye, help) {
            ui.data_mut(|d| d.insert_temp(shown_id, !shown));
        }
        let status = Rect::from_x_y_ranges(x - 24.0..=x, rect.y_range());
        session_status(ui, status, &self.app.session_status, !sid.is_empty());
        let field = Field {
            id: Id::unique("poesessid"),
            hint: "session cookie",
            align: Align::Min,
            color: theme::text(),
            secret: !shown,
        };
        let spot = rect.with_max_x(status.min.x - 2.0);
        let mut edited = kit::field(ui, spot, &mut sid, &field).changed();
        if copy || cut {
            copy_session_id(&sid);
        }
        if cut {
            sid.clear();
            edited = true;
        }
        if edited {
            self.app.set_session_id(&sid, ctx);
            edits.changed = true;
        }
        if paste {
            self.app.paste_session_id(ctx);
        }
    }

    fn search_settings(&mut self, ui: &mut Ui, rows: &mut Rows, edits: &mut Edits) {
        // Stored as `filter_min_percent`; shown as a tolerance below the roll.
        let tolerance = 100u32.saturating_sub(self.app.config.filter_min_percent);
        let shown = format!("{tolerance}%");
        let mut value = tolerance as f32;
        let help = tips::TOLERANCE;
        let slid = slider_row(ui, rows, "Roll tolerance", help, &shown, &mut value, 20.0);
        self.app.config.filter_min_percent = 100 - (value.round() as u32).min(100);
        // Commit only when adjusting finishes, so a drag fires one query.
        if slid {
            edits.changed = true;
            edits.reseed = true;
        }
        rows.prose(
            ui,
            "How far below each roll its minimum starts. 0% is exact.",
            "",
        );

        let rect = rows.explained(ui, "Price estimate", tips::PRICING);
        let options = with_help(PRICINGS, tips::pricing);
        let current = self.app.config.pricing.clone();
        let id = Id::unique("pricing");
        if let Some(chosen) = kit::options(ui, rect, id, &options, current.as_str()) {
            self.app.config.pricing = chosen.to_string();
            edits.changed = true;
        }
        if self.app.config.pricing == "median" {
            let rect = rows.explained(ui, "Median of", tips::MEDIAN);
            let options = with_help(MEDIAN_SIZES, tips::median_size);
            let size = self.app.config.median_size.to_string();
            let id = Id::unique("median-size");
            if let Some(chosen) = kit::options(ui, rect, id, &options, size.as_str()) {
                self.app.config.median_size = chosen.parse().unwrap_or_default();
                edits.changed = true;
            }
        } else {
            rows.prose(ui, self.app.config.pricing_help(), "");
        }

        let shown = format!("{} s", self.app.config.cache_ttl_secs);
        let mut value = self.app.config.cache_ttl_secs as f32;
        let most = MAX_CACHE_TTL_SECS as f32;
        let label = "Keep results for";
        edits.changed |= slider_row(ui, rows, label, tips::REUSE, &shown, &mut value, most);
        self.app.config.cache_ttl_secs = value.round() as u32;
        rows.prose(
            ui,
            "Checking the same item again reuses its price for this long.",
            "",
        );

        let mut off = self.app.config.implicits_off_by_default;
        let label = "Leave implicit mods unticked";
        if rows.switch(ui, label, tips::IMPLICITS, &mut off) {
            self.app.config.implicits_off_by_default = off;
            edits.changed = true;
            edits.reseed = true;
        }
    }

    fn key_settings(&mut self, ui: &mut Ui, rows: &mut Rows, edits: &mut Edits) {
        let config = &self.app.config;
        let table = [
            (
                HotkeySlot::Quick,
                "Price check",
                config.hotkey_quick.clone(),
            ),
            (
                HotkeySlot::Macro,
                "Hideout macro",
                config.hotkey_macro.clone(),
            ),
            (
                HotkeySlot::Macro2,
                "Exit macro",
                config.hotkey_macro2.clone(),
            ),
            (
                HotkeySlot::Close,
                "Close popup",
                config.hotkey_close.clone(),
            ),
            (
                HotkeySlot::Settings,
                "Open settings",
                config.hotkey_settings.clone(),
            ),
        ];
        for (slot, label, current) in table {
            let rect = rows.explained(ui, label, tips::hotkey(slot));
            let cap = rect.with_min_x(rect.max.x - KEYCAP);
            let recording = self.app.recording_hotkey == Some(slot);
            let text = if recording { "Press keys…" } else { &current };
            let id = Id::unique("hotkey").with(label);
            let key = text_button(ui, cap, id, text, recording);
            let help = if recording {
                "Press the new keys, or Esc to cancel"
            } else {
                "Click, then press the new keys"
            };
            kit::tip(ui, &key, help);
            if key.clicked() {
                // Clicking the active row cancels, else (re)starts recording.
                self.app.recording_hotkey = (!recording).then_some(slot);
            }
            let command = match slot {
                HotkeySlot::Macro => Some((&mut self.app.config.f5_command, "/hideout")),
                HotkeySlot::Macro2 => Some((&mut self.app.config.macro2_command, "/exit")),
                _ => None,
            };
            if let Some((command, default)) = command {
                let rest = rect.with_max_x(cap.min.x - 10.0);
                edits.changed |= macro_command(ui, rest, id, command, default);
            }
        }
        let mut focused = self.app.config.require_poe2_focus;
        let label = "Only listen while PoE2 is focused";
        if rows.switch(ui, label, tips::FOCUS, &mut focused) {
            self.app.config.require_poe2_focus = focused;
            edits.changed = true;
            self.app.hotkeys.apply_config(&self.app.config);
        }
        edits.changed |= self.app.direct_keys(|on| {
            rows.switch(ui, "Read the keyboard directly", tips::DIRECT_KEYS, on);
        });
        rows.prose(ui, "Click a key, then press the new one. Esc cancels.", "");
    }

    fn look_settings(&mut self, ui: &mut Ui, rows: &mut Rows, edits: &mut Edits) {
        let blade = rows.blade(ui);
        let presets = presets(DEFAULT_PRESET);
        for (i, (piece, preset)) in blade
            .split(&[0.9, 1.1, 1.2, 1.1])
            .iter()
            .zip(presets)
            .enumerate()
        {
            let palette = Theme::from_config(&preset.theme);
            if preset_key(
                ui,
                piece,
                Id::unique("preset").with(i),
                preset.name,
                &palette,
            ) {
                self.app.config.theme = preset.theme;
                edits.changed = true;
            }
        }

        // 30% floor so the blades can't vanish.
        let mut percent = (self.app.config.theme.opacity.clamp(0.0, 1.0) * 100.0).round();
        let shown = format!("{percent}%");
        let rect = rows.explained(ui, "Opacity", tips::OPACITY);
        let (track, value) = slider_parts(rect);
        let at = (percent - 30.0) / 70.0;
        let id = Id::unique("opacity");
        let slid = kit::slider(
            ui,
            track,
            id,
            &mut percent,
            30.0..=100.0,
            kit::plain_track(at),
        );
        write_value(ui, value, &shown);
        self.app.config.theme.opacity = percent.round() / 100.0;
        edits.changed |= slid.settled;

        self.colour_rows(ui, rows, edits);
    }

    fn colour_rows(&mut self, ui: &mut Ui, rows: &mut Rows, edits: &mut Edits) {
        let mut editing = editing_colour(ui);
        let palette = self.theme;
        let current = [
            palette.accent_gold,
            palette.affix_blue,
            palette.online_dot,
            palette.header_bg,
            palette.overlay_fill,
            palette.overlay_stroke,
        ]
        .map(|c| {
            let [r, g, b, _] = c.to_srgba_unmultiplied();
            Color32::from_rgb(r, g, b)
        });
        for (row, names) in COLOURS.chunks(2).enumerate() {
            let blade = rows.blade(ui);
            let pieces = blade.split(&[1.0, 1.0]);
            for (col, (piece, (name, help))) in pieces.iter().zip(names).enumerate() {
                let i = row * 2 + col;
                let active = editing.is_some_and(|(open, _)| open == i);
                if swatch_key(
                    ui,
                    piece,
                    Id::unique("colour").with(i),
                    name,
                    help,
                    current[i],
                    active,
                ) {
                    editing = (!active).then(|| (i, Hsva::from(current[i])));
                }
            }
        }
        if let Some((i, hsva)) = &mut editing {
            let id = Id::unique("colour-slider").with(*i);
            let hue = *hsva;
            let mut moved = false;
            for (part, name) in SHADES.into_iter().enumerate() {
                let rect = rows.explained(ui, name, tips::SHADES[part]);
                let value = match part {
                    0 => &mut hsva.h,
                    1 => &mut hsva.s,
                    _ => &mut hsva.v,
                };
                let paint = |painter: &Painter, track: Rect| {
                    gradient_track(painter, track, |t| {
                        let mut shade = Hsva { a: 1.0, ..hue };
                        match part {
                            0 => (shade.h, shade.s, shade.v) = (t, 0.85, 0.95),
                            1 => shade.s = t,
                            _ => shade.v = t,
                        }
                        shade.into()
                    });
                };
                let slid = kit::slider(ui, rect, id.with(part), value, 0.0..=1.0, paint);
                moved |= slid.moved;
                edits.changed |= slid.settled;
            }
            let mut hex = to_hex(current[*i]);
            let rect = rows.explained(ui, "Hex", tips::HEX);
            let field = Field {
                id: id.with("hex"),
                hint: "#rrggbb",
                align: Align::Min,
                color: theme::text(),
                secret: false,
            };
            if hex_field(ui, rect.with_max_x(rect.min.x + 90.0), &mut hex, &field) {
                if let Some(color) = parse_hex(&hex) {
                    *hsva = Hsva::from(color);
                    self.set_colour(*i, hex);
                    edits.changed = true;
                }
            } else if moved {
                self.set_colour(*i, to_hex(Color32::from(*hsva)));
            }
        } else {
            rows.prose(ui, "Pick a colour above to change it.", "");
        }
        match editing {
            Some(state) => {
                ui.data_mut(|d| d.insert_temp(editing_colour_id(), state));
            }
            None => {
                ui.data_mut(|d| d.remove::<(usize, Hsva)>(editing_colour_id()));
            }
        }
    }

    fn set_colour(&mut self, index: usize, hex: String) {
        let theme = &mut self.app.config.theme;
        let slot = match index {
            0 => &mut theme.accent_gold,
            1 => &mut theme.affix_blue,
            2 => &mut theme.online_dot,
            3 => &mut theme.header_bg,
            4 => &mut theme.overlay_fill,
            _ => &mut theme.overlay_stroke,
        };
        *slot = hex;
    }

    fn experiments(&mut self, ui: &mut Ui, rows: &mut Rows, edits: &mut Edits) {
        edits.changed |= self.app.read_rewards(|on| {
            rows.switch(ui, READ_REWARDS, tips::READ_REWARDS, on);
        });
        rows.prose(ui, &self.app.read_rewards_note(), tips::READ_REWARDS);
    }

    fn system_settings(&mut self, ui: &mut Ui, rows: &mut Rows, edits: &mut Edits) {
        let rect = rows.explained(ui, "Popup position", tips::POSITION);
        let fixed = self.app.config.position_mode == "fixed";
        let current = if fixed { "fixed" } else { "center" };
        let id = Id::unique("position-mode");
        let options = with_help(POSITION_MODES, tips::position);
        if let Some(mode) = kit::options(ui, rect, id, &options, current) {
            self.app.config.position_mode = mode.to_string();
            edits.changed = true;
        } else if fixed {
            let rect = rows.explained(ui, "Top left corner", tips::FIXED);
            let mut x = rect.max.x;
            for (name, value) in [
                ("y", &mut self.app.config.fixed_y),
                ("x", &mut self.app.config.fixed_x),
            ] {
                let spot = Rect::from_x_y_ranges(x - 62.0..=x, rect.y_range());
                edits.changed |= pixel_field(ui, spot, id.with(name), value);
                let label = Rect::from_x_y_ranges(x - 78.0..=x - 68.0, rect.y_range());
                kit::draw_icon(ui.painter(), label, name, 15.0, theme::dim());
                x -= 96.0;
            }
            rows.prose(
                ui,
                "Dragging the popup by any empty part sets this too.",
                "",
            );
        }

        let mut check = self.app.config.update_check;
        if rows.switch(ui, "Look for new versions", tips::UPDATES, &mut check) {
            self.app.config.update_check = check;
            edits.changed = true;
        }
        let mut metrics = self.app.config.perf_metrics;
        if rows.switch(ui, "Log performance", tips::PERF, &mut metrics) {
            self.app.config.perf_metrics = metrics;
            edits.changed = true;
        }

        let rect = rows.explained(ui, "Log level", tips::LOG_LEVEL);
        let current = match self.app.config.log_level.as_str() {
            level if LOG_LEVELS.iter().any(|(id, _)| *id == level) => level,
            _ => "auto",
        }
        .to_string();
        let id = Id::unique("log-level");
        let options = with_help(LOG_LEVELS, tips::log_level);
        if let Some(level) = kit::options(ui, rect, id, &options, current.as_str()) {
            self.app.config.log_level = level.to_string();
            edits.changed = true;
            edits.restart = true;
        }
        rows.prose(ui, "The log level applies after a restart.", "");
    }
}

fn explain(ui: &Ui, control: Rect, label: &str, help: &str) {
    let name = control
        .with_min_x(control.min.x - LABEL)
        .with_max_x(control.min.x);
    let about = ui.interact(name, Id::unique("about").with(label), egui::Sense::hover());
    kit::tip(ui, &about, help);
}

fn with_help<'a>(
    choices: &[(&'a str, &'a str)],
    help: fn(&str) -> &'static str,
) -> Vec<(&'a str, &'a str, &'static str)> {
    choices
        .iter()
        .map(|(id, label)| (*id, *label, help(id)))
        .collect()
}

fn editing_colour_id() -> Id {
    Id::unique("editing-colour")
}

fn editing_colour(ui: &Ui) -> Option<(usize, Hsva)> {
    ui.data(|d| d.get_temp(editing_colour_id()))
}

fn session_status(ui: &Ui, rect: Rect, status: &SessionCheck, has_session: bool) {
    let (icon, color, help) = match status {
        SessionCheck::Idle if !has_session => return,
        SessionCheck::Idle => (
            ph::CHECK_CIRCLE,
            theme::dim(),
            "Set, not checked yet. That happens by itself.".to_string(),
        ),
        SessionCheck::Checking => (
            ph::HOURGLASS_MEDIUM,
            theme::dim(),
            "Checking it with the trade site".to_string(),
        ),
        SessionCheck::Valid(account) => (
            ph::CHECK_CIRCLE,
            theme::online(),
            match account {
                Some(name) => format!("Works, signed in as {name}"),
                None => "Works".to_string(),
            },
        ),
        SessionCheck::Invalid => (ph::X_CIRCLE, theme::BAD, SESSION_REFUSED.to_string()),
        SessionCheck::Malformed => (
            ph::X_CIRCLE,
            theme::BAD,
            "Not a POESESSID, which is 32 hex characters. Paste only the cookie's value: \
             no \"POESESSID=\", quotes or spaces."
                .to_string(),
        ),
        SessionCheck::Unknown => (
            ph::WARNING,
            theme::WARN,
            "Couldn't check it (network). It may still be fine.".to_string(),
        ),
    };
    kit::draw_icon(ui.painter(), rect, icon, 17.0, color);
    let response = ui.interact(rect, Id::unique("session-status"), egui::Sense::hover());
    kit::tip(ui, &response, &help);
}

fn text_button(ui: &Ui, rect: Rect, id: Id, text: &str, active: bool) -> Response {
    let galley = kit::line(
        ui,
        &[(text, medium(15.0), Color32::PLACEHOLDER)],
        rect.width() - 20.0,
    );
    let size = vec2((galley.size().x + 24.0).max(64.0), rect.height() - 6.0);
    let button = Rect::from_min_size(
        pos2(rect.max.x - size.x, rect.center().y - size.y / 2.0),
        size,
    );
    let response = kit::hit(ui, button, id);
    let (fill, color) = match (active, response.hovered()) {
        (true, _) => (theme::accent(), theme::on(theme::accent())),
        (false, true) => (theme::text().gamma_multiply(0.22), theme::text()),
        (false, false) => (theme::text().gamma_multiply(0.1), theme::text()),
    };
    ui.painter().rect_filled(button, size.y / 2.0, fill);
    let pos = button.center() - galley.size() / 2.0;
    ui.painter().galley(pos, galley, color);
    response
}

fn macro_command(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    command: &mut Option<String>,
    default: &str,
) -> bool {
    let mut enabled = command.is_some();
    let toggle = rect.with_max_x(rect.min.x + 38.0);
    let mut changed = false;
    let switch = kit::switch(ui, toggle, id.with("enabled"), &mut enabled);
    kit::tip(ui, &switch, tips::MACRO);
    if switch.clicked() {
        *command = enabled.then(|| default.to_string());
        changed = true;
    }
    if let Some(text) = command {
        let field = Field {
            id: id.with("command"),
            hint: "chat command",
            align: Align::Min,
            color: theme::text(),
            secret: false,
        };
        let spot = rect.with_min_x(toggle.max.x + 10.0);
        let typed = kit::field(ui, spot, text, &field);
        kit::tip(ui, &typed, tips::MACRO);
        changed |= typed.changed();
    }
    changed
}

fn slider_parts(rect: Rect) -> (Rect, Rect) {
    let split = rect.max.x - 48.0;
    (rect.with_max_x(split), rect.with_min_x(split))
}

fn write_value(ui: &Ui, rect: Rect, text: &str) {
    let galley = kit::line(ui, &[(text, bold(15.0), theme::text())], rect.width());
    kit::right(ui.painter(), rect, galley);
}

fn slider_row(
    ui: &mut Ui,
    rows: &mut Rows,
    label: &str,
    help: &str,
    shown: &str,
    value: &mut f32,
    most: f32,
) -> bool {
    let rect = rows.explained(ui, label, help);
    let (track, spot) = slider_parts(rect);
    let paint = kit::plain_track(*value / most);
    let slid = kit::slider(
        ui,
        track,
        Id::unique("slider").with(label),
        value,
        0.0..=most,
        paint,
    );
    write_value(ui, spot, shown);
    slid.settled
}

fn pixel_field(ui: &mut Ui, rect: Rect, id: Id, value: &mut i32) -> bool {
    let mut text = value.to_string();
    let field = Field {
        id,
        hint: "0",
        align: Align::Center,
        color: theme::text(),
        secret: false,
    };
    if !kit::field(ui, rect, &mut text, &field).changed() {
        return false;
    }
    let typed = if text.trim().is_empty() {
        Ok(0)
    } else {
        text.trim().parse()
    };
    typed.is_ok_and(|v| std::mem::replace(value, v) != v)
}

// Holds a half-typed value until it is a whole colour.
fn hex_field(ui: &mut Ui, rect: Rect, hex: &mut String, field: &Field) -> bool {
    let draft_id = field.id.with("draft");
    let focused = ui.memory(|m| m.has_focus(field.id));
    let mut draft = if focused {
        ui.data(|d| d.get_temp::<String>(draft_id))
            .unwrap_or_else(|| hex.clone())
    } else {
        hex.clone()
    };
    let changed = kit::field(ui, rect, &mut draft, field).changed();
    ui.data_mut(|d| d.insert_temp(draft_id, draft.clone()));
    if changed && parse_hex(draft.trim()).is_some() {
        *hex = format!("#{}", draft.trim().trim_start_matches('#').to_lowercase());
        return true;
    }
    false
}

fn gradient_track(painter: &Painter, track: Rect, color: impl Fn(f32) -> Color32) {
    const STEPS: u32 = 24;
    let track = track.expand2(vec2(0.0, 2.0));
    let mut mesh = egui::Mesh::default();
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        let x = track.left() + track.width() * t;
        mesh.colored_vertex(pos2(x, track.top()), color(t));
        mesh.colored_vertex(pos2(x, track.bottom()), color(t));
        if i > 0 {
            let at = 2 * i;
            mesh.add_triangle(at - 2, at - 1, at);
            mesh.add_triangle(at - 1, at + 1, at);
        }
    }
    painter.add(mesh);
}

fn preset_key(ui: &Ui, blade: &Blade, id: Id, name: &str, palette: &Theme) -> bool {
    let response = kit::hit(ui, blade.rect(), id);
    let rim = if response.hovered() {
        palette.accent_gold
    } else {
        palette.overlay_stroke
    };
    blade.paint(ui.painter(), palette.overlay_fill, rim);
    let rect = blade.inner();
    let dot = pos2(rect.min.x + 4.0, rect.center().y);
    ui.painter().circle_filled(dot, 5.0, palette.accent_gold);
    let text = theme::on(palette.overlay_fill);
    let rest = rect.with_min_x(rect.min.x + 14.0);
    let galley = kit::shrink(ui, name, 14.0, rest.width() + 4.0, text);
    kit::left(ui.painter(), rest, galley);
    kit::tip(ui, &response, tips::PRESETS);
    response.clicked()
}

fn swatch_key(
    ui: &Ui,
    blade: &Blade,
    id: Id,
    name: &str,
    help: &str,
    color: Color32,
    active: bool,
) -> bool {
    let response = kit::hit(ui, blade.rect(), id);
    kit::tip(ui, &response, help);
    let fill = if active || response.hovered() {
        theme::raised().gamma_multiply(kit::alpha())
    } else {
        theme::ink()
    };
    blade.paint(ui.painter(), fill, theme::rim());
    let rect = blade.inner();
    let dot = pos2(rect.min.x + 8.0, rect.center().y);
    let ring = egui::Stroke::new(1.5_f32, theme::text().gamma_multiply(0.6));
    ui.painter().circle(dot, 8.0, color, ring);
    let ink = if active {
        theme::accent()
    } else {
        theme::text()
    };
    let rest = rect.with_min_x(rect.min.x + 25.0);
    let galley = kit::line(ui, &[(name, medium(15.0), ink)], rest.width());
    kit::left(ui.painter(), rest, galley);
    response.clicked()
}
