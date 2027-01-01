use egui::{pos2, vec2, Align, Color32, CursorIcon, Id, Rect, Sense, Ui, UiBuilder};
use egui_phosphor::fill as ph;

use super::kit::{
    button, cell, cut_right, heading, icon_button, label_cell, next_row, note, notice, owned,
    press, select, slider, tip, Field, Kind, Mark, Tab, GAP, ROW, TABS, WARNING,
};
use super::paint::{body, bordered, caps, fitted, put, text, FINE, WORDS};
use super::theme::{
    accent, active, box_edge, field, ground, lighter, mix, online, shown, sky, tab, tab_edge,
    CREAM, DANGER, HINT, TEXT, VALUE, WARN,
};
use super::Screens;
use crate::asking::{MEDIAN_SIZES, PRICINGS};
use crate::config::{Config, ThemeConfig};
use crate::looks::common::colors::{presets, to_hex};
use crate::looks::common::dropdown;
use crate::looks::common::tips;
use crate::looks::common::updates::update_link;
use crate::looks::common::{
    copy_session_id, session_help, EXPERIMENTAL, READ_REWARDS, SESSION_REFUSED,
};
use crate::looks::LOOK_TIP;
use crate::model::SessionCheck;
use crate::HotkeySlot;

const DEFAULT_PRESET: &str = "Trade Site";
const RESTART_NOTE: &str = "Realm / log level apply after a restart.";

pub(super) const TRADE_STATUSES: &[(&str, &str)] = &[
    ("securable", "Instant Buyout"),
    ("online", "Online (In Person)"),
    ("available", "Online + Buyout"),
    ("any", "Any"),
];

const REALMS: &[(&str, &str)] = &[("pc", "PC"), ("sony", "Sony"), ("xbox", "Xbox")];

const POSITION_MODES: &[(&str, &str)] = &[("center", "Center"), ("fixed", "Fixed")];

// `auto` = error in release, debug in dev; the rest map to tracing levels.
const LOG_LEVELS: &[(&str, &str)] = &[
    ("auto", "Auto"),
    ("off", "Off"),
    ("error", "Error"),
    ("warn", "Warn"),
    ("info", "Info"),
    ("debug", "Debug"),
    ("trace", "Trace"),
];

const ACCENT_ABOUT: &str =
    "The tabs, the price estimate, seller names and small details like slider handles.";
const MOD_ABOUT: &str =
    "Mod lines and raised numbers on item cards, and the \"implicit\" tag in the filters.";
const ONLINE_ABOUT: &str = "The Online badge on listings and the green of success messages.";
const FIELD_ABOUT: &str = "Text fields, dropdown lists, hotkey boxes and most buttons.";
const FILL_ABOUT: &str = "The popup's background, including its rows and item cards.";
const STROKE_ABOUT: &str =
    "The popup's border, the lines under headings and the edges of item cards.";

const PAGE: f32 = 462.0;
const MARGIN: f32 = 10.0;
const SIDE: f32 = 400.0;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum SettingsTab {
    #[default]
    Trade,
    Search,
    Keys,
    Look,
    System,
}

const PAGES: &[(SettingsTab, &str)] = &[
    (SettingsTab::Trade, "Trade"),
    (SettingsTab::Search, "Search"),
    (SettingsTab::Keys, "Hotkeys"),
    (SettingsTab::Look, "Appearance"),
    (SettingsTab::System, "System"),
];

#[derive(Default)]
struct Edits {
    changed: bool,
    requery: bool,
    reseed: bool,
    restart: bool,
}

impl Screens<'_> {
    pub(super) fn settings_content(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        super::theme::install(&ctx, self.theme);
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.app.settings_close_requested = true;
        }
        let mut edits = Edits::default();
        self.settings_tabs(ui);
        ui.add_space(8.0);
        self.config_invalid_notice(ui);

        let size = vec2(ui.available_width(), PAGE);
        let (page, _) = ui.allocate_exact_size(size, Sense::hover());
        let page = page.shrink2(vec2(MARGIN, 0.0));
        let mut page = ui.new_child(UiBuilder::new().max_rect(page));
        let open = self.app.looks.trade_site.settings_tab;
        egui::ScrollArea::vertical()
            .scroll_source(dropdown::NO_DRAG)
            .id_salt(open as u8)
            .max_height(PAGE)
            .auto_shrink([false, false])
            .show(&mut page, |ui| match open {
                SettingsTab::Trade => self.trade_page(ui, &ctx, &mut edits),
                SettingsTab::Search => self.search_page(ui, &mut edits),
                SettingsTab::Keys => self.keys_page(ui, &mut edits),
                SettingsTab::Look => self.look_page(ui, &mut edits),
                SettingsTab::System => self.system_page(ui, &mut edits),
            });
        self.settings_foot(ui);
        self.apply_edits(&edits, &ctx);
    }

    fn settings_foot(&self, ui: &mut Ui) {
        // A note only on restart-required change or save failure; plain saves are silent.
        let update = self.app.update_note();
        let (words, color) = match (&self.app.settings_note, &update) {
            (Some(note), _) => (note.as_str(), WARN),
            (None, Some(update)) => (update.as_str(), TEXT),
            (None, None) => ("", TEXT),
        };
        let size = vec2(ui.available_width(), 28.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let alpha = f32::from(active().ground.a()) / 255.0;
        let bed = mix(ground(), sky(), 0.35).gamma_multiply(alpha);
        ui.painter().rect_filled(rect, 0.0, bed);
        let at = pos2(rect.center().x, rect.center().y + 5.0);
        let version = concat!("v", env!("APP_VERSION"));
        let spot = pos2(rect.right() - 12.0, at.y);
        let version = text(ui.painter(), spot, Align::Max, version, body(15.0), HINT);
        let room = size.x - 2.0 * (version.width() + 24.0);
        let g = fitted(ui.painter(), words, body, 15.0, 13.0, color, room);
        let elided = g.elided;
        let shown = Rect::from_center_size(rect.center(), g.size());
        put(ui.painter(), at, Align::Center, g);
        if self.app.settings_note.is_none() && update.is_some() {
            tip(ui, &update_link(ui, shown), tips::GET_UPDATE);
        } else if elided {
            let resp = ui.interact(rect, ui.scope_id().with("note"), Sense::hover());
            tip(ui, &resp, words);
        }
    }

    fn apply_edits(&mut self, edits: &Edits, ctx: &egui::Context) {
        if edits.changed {
            self.app
                .save_settings(edits.restart.then_some(RESTART_NOTE));
            ctx.request_repaint();
        }
        // Re-seed re-prices on its own; a plain `requery` keeps the existing filters.
        if edits.reseed {
            self.app.reseed_filters(ctx);
        } else if edits.requery {
            self.app.rerun_query(ctx);
        }
    }

    fn settings_tabs(&mut self, ui: &mut Ui) {
        let size = vec2(ui.available_width(), TABS + 1.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let under = rect.with_min_y(rect.bottom() - 1.0);
        ui.painter().rect_filled(under, 0.0, tab());
        let mut left = rect.left();
        for (page, word) in PAGES {
            let tab = Tab {
                mark: Mark::None,
                word,
                on: self.app.looks.trade_site.settings_tab == *page,
            };
            if tab.show(ui, left, rect.top(), word).clicked() {
                self.app.looks.trade_site.settings_tab = *page;
                self.app.recording_hotkey = None;
            }
            left += tab.width(ui);
        }
        let close = Tab {
            mark: Mark::Cross,
            word: "",
            on: false,
        };
        let right = rect.right() - close.width(ui);
        let resp = close.show(ui, right, rect.top(), "close");
        tip(ui, &resp, "Close (Esc)");
        if resp.clicked() {
            self.app.settings_close_requested = true;
        }
        let look = Tab {
            mark: Mark::Glyph(ph::PALETTE),
            word: &self.app.config.look.label(),
            on: false,
        };
        let resp = look.show(ui, right - look.width(ui), rect.top(), "look");
        tip(ui, &resp, LOOK_TIP);
        if resp.clicked() {
            self.app.open_look_picker();
        }
    }

    fn config_invalid_notice(&mut self, ui: &mut Ui) {
        let Some(error) = self.app.config_file.invalid().map(str::to_owned) else {
            return;
        };
        let words = "config.json is invalid, so changes here aren't being saved. \
                     Fix the file, or overwrite it with the current settings.";
        notice(ui, WARNING, words, WARN);
        ui.add_space(4.0);
        note(ui, &error);
        let row = ui.horizontal(|ui| {
            ui.add_space(MARGIN);
            button(ui, "Overwrite config.json", Kind::Plain)
        });
        let overwrite = row.inner;
        tip(ui, &overwrite, "The invalid file is backed up first");
        if overwrite.clicked() {
            self.app.settings_note =
                Some(match self.app.config_file.save_explicit(&self.app.config) {
                    Ok(Some(bak)) => {
                        format!("Saved. The invalid file was backed up to {}", bak.display())
                    }
                    Ok(None) => "Saved.".to_string(),
                    Err(e) => {
                        tracing::warn!(error = %e, "could not overwrite config");
                        format!("Could not save: {e:#}")
                    }
                });
        }
        ui.add_space(8.0);
    }

    fn trade_page(&mut self, ui: &mut Ui, ctx: &egui::Context, edits: &mut Edits) {
        heading(ui, "Listings");
        let side = setting(ui, "League", "", tips::LEAGUE);
        let entries = self.league_entries();
        let league = &mut self.app.config.league;
        let (changed, resp) = select(
            ui,
            side,
            "settings-league",
            Align::Center,
            &entries,
            league,
            |_| "",
        );
        tip(ui, &resp, tips::LEAGUE);
        if changed {
            // An explicit pick pins the league (stops auto-resolve).
            self.app.config.league_pinned = true;
            self.app.client.set_league(self.app.config.league.clone());
            edits.changed = true;
            edits.requery = true;
        }
        let side = setting(ui, "Search For", "", tips::SELLERS);
        let entries = owned(TRADE_STATUSES);
        let status = &mut self.app.config.trade_status;
        let about = tips::sellers;
        if select(
            ui,
            side,
            "settings-status",
            Align::Center,
            &entries,
            status,
            about,
        )
        .0
        {
            edits.changed = true;
            edits.requery = true;
        }
        let side = setting(ui, "Realm", "after a restart", tips::REALM);
        let mut realm = self.app.config.realm.clone().unwrap_or_else(|| "pc".into());
        let entries = owned(REALMS);
        let (changed, resp) = select(
            ui,
            side,
            "realm",
            Align::Center,
            &entries,
            &mut realm,
            |_| "",
        );
        tip(ui, &resp, tips::REALM);
        if changed {
            self.app.config.realm = (realm != "pc").then_some(realm);
            edits.changed = true;
            edits.restart = true;
        }

        ui.add_space(6.0);
        heading(ui, "Session");
        self.session_row(ui, ctx, edits);
        note(ui, &session_help());

        ui.add_space(2.0);
        heading(ui, "Cloudflare");
        let words = "Bypass Its Bot Check by Impersonating Chrome";
        let resp = switch(ui, words, &mut self.app.config.impersonate);
        tip(ui, &resp, tips::CLOUDFLARE);
        let mut impersonate_changed = resp.changed();
        if self.app.config.impersonate {
            let side = setting(ui, "cf_clearance", "", tips::CLEARANCE);
            let mut cf = self.app.config.cf_clearance.clone().unwrap_or_default();
            let field = Field {
                hint: "cookie value",
                align: Align::Min,
                password: true,
            };
            if field
                .show(ui, side, Id::unique("cf"), &mut cf, VALUE)
                .changed()
            {
                let trimmed = cf.trim().to_string();
                self.app.config.cf_clearance = (!trimmed.is_empty()).then_some(trimmed);
                impersonate_changed = true;
            }
            note(
                ui,
                "From the same cookie list as POESESSID. It is bound to your IP and browser \
                 and expires in a few hours, so it needs pasting again now and then.",
            );
        }
        if impersonate_changed {
            edits.changed = true;
            self.app.push_impersonate_settings();
        }
    }

    fn session_row(&mut self, ui: &mut Ui, ctx: &egui::Context, edits: &mut Edits) {
        let mut side = setting(ui, "POESESSID", "", tips::SESSION);
        let mut sid = self.app.config.poesessid.clone().unwrap_or_default();
        let show_id = Id::unique("show-poesessid");
        let show = ui.data_mut(|d| d.get_temp::<bool>(show_id).unwrap_or(false));
        let mut icon = |ui: &mut Ui, icon: &str, hint: &str| {
            let spot = cut_right(&mut side, 26.0);
            let mut spot = ui.new_child(UiBuilder::new().max_rect(spot).id_salt(icon));
            icon_button(&mut spot, icon, hint).clicked()
        };
        let mut paste = icon(ui, ph::CLIPBOARD, "Paste from the clipboard");
        if icon(ui, ph::COPY, "Copy to the clipboard") {
            copy_session_id(&sid);
        }
        let (eye, hint) = if show {
            (ph::EYE_SLASH, "Hide")
        } else {
            (ph::EYE, "Show")
        };
        if icon(ui, eye, hint) {
            ui.data_mut(|d| d.insert_temp(show_id, !show));
        }
        let known = self.app.config.poesessid.is_some();
        session_status(ui, &mut side, &self.app.session_status, known);
        let field = Field {
            hint: "trade-site session cookie",
            align: Align::Min,
            password: !show,
        };
        let resp = field.show(ui, side, Id::unique("sid"), &mut sid, VALUE);
        let mut edited = resp.changed();
        resp.context_menu(|ui| {
            if ui.button("Copy").clicked() {
                copy_session_id(&sid);
                ui.close();
            }
            if ui.button("Cut").clicked() {
                copy_session_id(&sid);
                sid.clear();
                edited = true;
                ui.close();
            }
            if ui.button("Paste").clicked() {
                paste = true;
                ui.close();
            }
        });
        if edited {
            self.app.set_session_id(&sid, ctx);
            edits.changed = true;
        }
        if paste {
            self.app.paste_session_id(ctx);
        }
    }

    fn search_page(&mut self, ui: &mut Ui, edits: &mut Edits) {
        heading(ui, "Price Checks");
        let side = setting(ui, "Roll Tolerance", "", tips::TOLERANCE);
        let mut tolerance = 100u32.saturating_sub(self.app.config.filter_min_percent);
        let (_, settled) = slider(ui, side, "tolerance", 0..=20, &mut tolerance, "%");
        self.app.config.filter_min_percent = 100 - tolerance.min(100);
        // Commit only when adjusting finishes, so a drag fires one query.
        if settled {
            edits.changed = true;
            edits.reseed = true;
        }
        note(
            ui,
            "How far below each rolled value the search may go. 0% wants the exact roll; \
             more also finds slightly worse copies. Applies to the item on screen too.",
        );
        ui.add_space(4.0);
        let side = setting(ui, "Price Estimate", "", tips::PRICING);
        let pricing = &mut self.app.config.pricing;
        let entries = owned(PRICINGS);
        let about = tips::pricing;
        edits.changed |= select(ui, side, "pricing", Align::Center, &entries, pricing, about).0;
        if self.app.config.pricing == "median" {
            let side = setting(ui, "Median Of", "", tips::MEDIAN);
            let mut size = self.app.config.median_size.to_string();
            let entries = owned(MEDIAN_SIZES);
            let about = tips::median_size;
            if select(
                ui,
                side,
                "median",
                Align::Center,
                &entries,
                &mut size,
                about,
            )
            .0
            {
                self.app.config.median_size = size.parse().unwrap_or_default();
                edits.changed = true;
            }
        }
        note(ui, self.app.config.pricing_help());
        ui.add_space(4.0);
        let side = setting(ui, "Reuse a Price For", "", tips::REUSE);
        let max = crate::config::MAX_CACHE_TTL_SECS;
        let ttl = &mut self.app.config.cache_ttl_secs;
        edits.changed |= slider(ui, side, "ttl", 0..=max, ttl, "s").1;
        note(
            ui,
            "Checking the same unchanged item again within this time shows the last result \
             instead of asking the trade site. 0 always asks. Crafting changes the item, so a \
             crafted item is always searched again.",
        );
        ui.add_space(4.0);
        let implicits = &mut self.app.config.implicits_off_by_default;
        let resp = switch(ui, "Leave Implicit Mods Unticked at First", implicits);
        tip(ui, &resp, tips::IMPLICITS);
        if resp.changed() {
            edits.changed = true;
            edits.reseed = true;
        }
    }

    fn keys_page(&mut self, ui: &mut Ui, edits: &mut Edits) {
        heading(ui, "Hotkeys");
        note(
            ui,
            "Click a hotkey, then press the new combination. Esc cancels.",
        );
        let config = &self.app.config;
        let rows = [
            (HotkeySlot::Quick, "Price Check", &config.hotkey_quick),
            (HotkeySlot::Close, "Close the Popup", &config.hotkey_close),
            (
                HotkeySlot::Settings,
                "Open Settings",
                &config.hotkey_settings,
            ),
            (HotkeySlot::Macro, "Hideout Macro", &config.hotkey_macro),
            (HotkeySlot::Macro2, "Exit Macro", &config.hotkey_macro2),
        ];
        let mut next = self.app.recording_hotkey;
        for (slot, label, current) in rows {
            let recording = self.app.recording_hotkey == Some(slot);
            let side = setting(ui, label, "", tips::hotkey(slot));
            if hotkey_box(ui, side, label, current, recording) {
                // Clicking the active row cancels, else (re)starts recording.
                next = (!recording).then_some(slot);
            }
        }
        self.app.recording_hotkey = next;

        ui.add_space(6.0);
        heading(ui, "What the Macros Type");
        let config = &mut self.app.config;
        for (name, default, command) in [
            ("Hideout Macro", "/hideout", &mut config.f5_command),
            ("Exit Macro", "/exit", &mut config.macro2_command),
        ] {
            edits.changed |= macro_row(ui, name, default, command);
        }
        ui.add_space(6.0);
        let focus = &mut self.app.config.require_poe2_focus;
        let resp = switch(ui, "Only Listen While Path of Exile 2 Has Focus", focus);
        tip(ui, &resp, tips::FOCUS);
        if resp.changed() {
            edits.changed = true;
            self.app.hotkeys.apply_config(&self.app.config);
        }
        edits.changed |= self.app.direct_keys(|on| {
            let resp = switch(ui, "Read the Keyboard Directly", on);
            tip(ui, &resp, tips::DIRECT_KEYS);
        });
    }

    fn look_page(&mut self, ui: &mut Ui, edits: &mut Edits) {
        heading(ui, "Colours");
        let presets = presets(DEFAULT_PRESET);
        let gap = 6.0;
        let count = presets.len() as f32;
        let width = (ui.available_width() - gap * (count - 1.0)) / count;
        let size = vec2(ui.available_width(), 58.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        for (i, preset) in presets.into_iter().enumerate() {
            let min = pos2(rect.left() + i as f32 * (width + gap), rect.top());
            let card = Rect::from_min_size(min, vec2(width, 52.0));
            if preset_card(ui, card, preset.name, &preset.theme, &self.app.config.theme) {
                self.app.config.theme = preset.theme;
                edits.changed = true;
            }
        }
        self.colour_picker(ui, edits);
        // 30% floor so the popup can't vanish.
        let side = setting(ui, "Opacity", "", tips::OPACITY);
        let mut pct = (self.app.config.theme.opacity.clamp(0.0, 1.0) * 100.0).round() as u32;
        let (moved, settled) = slider(ui, side, "opacity", 30..=100, &mut pct, "%");
        if moved {
            self.app.config.theme.opacity = pct as f32 / 100.0;
        }
        edits.changed |= settled;
        let mut side = setting(ui, "Popup Position", "", tips::POSITION);
        if self.app.config.position_mode == "fixed" {
            for (axis, value) in [
                ("y ", &mut self.app.config.fixed_y),
                ("x ", &mut self.app.config.fixed_x),
            ] {
                let spot = cut_right(&mut side, 76.0);
                let drag = egui::DragValue::new(value).speed(2).prefix(axis);
                let resp = ui.put(spot, drag);
                edits.changed |= resp.changed();
                tip(ui, &resp, tips::FIXED);
            }
        }
        let entries = owned(POSITION_MODES);
        let mode = &mut self.app.config.position_mode;
        let about = tips::position;
        edits.changed |= select(ui, side, "position", Align::Center, &entries, mode, about).0;
    }

    fn colour_picker(&mut self, ui: &mut Ui, edits: &mut Edits) {
        let theme = &mut self.app.config.theme;
        let slots: [(&str, &str, &mut String); 6] = [
            (
                "Tabs, Prices and Sellers",
                ACCENT_ABOUT,
                &mut theme.accent_gold,
            ),
            ("Mod Text", MOD_ABOUT, &mut theme.affix_blue),
            ("Online Badge", ONLINE_ABOUT, &mut theme.online_dot),
            ("Fields and Buttons", FIELD_ABOUT, &mut theme.header_bg),
            ("Background", FILL_ABOUT, &mut theme.overlay_fill),
            ("Lines and Border", STROKE_ABOUT, &mut theme.overlay_stroke),
        ];
        let size = vec2(ui.available_width(), 272.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let picked = &mut self.app.looks.trade_site.picked_colour;
        for (i, (name, about, hex)) in slots.iter().enumerate() {
            let min = rect.min + vec2(0.0, i as f32 * (ROW + GAP));
            let mut line = Rect::from_min_size(min, vec2(330.0, ROW));
            let resp = press(ui, line, ui.scope_id().with(name));
            tip(ui, &resp, about);
            if resp.clicked() {
                *picked = i;
            }
            let on = *picked == i;
            let swatch = cut_right(&mut line, 60.0);
            let color = if on || resp.hovered() { CREAM } else { HINT };
            label_cell(ui, line, name, color);
            let fill = shown(hex).unwrap_or(Color32::GRAY);
            let rim = if on { accent() } else { box_edge() };
            bordered(ui.painter(), swatch, fill, rim);
        }
        let side = Rect::from_min_max(pos2(rect.left() + 352.0, rect.top() + 2.0), rect.max);
        let mut side = ui.new_child(UiBuilder::new().max_rect(side));
        side.spacing_mut().slider_width = 190.0;
        side.spacing_mut().item_spacing = vec2(6.0, 4.0);
        let picked = (*picked).min(slots.len() - 1);
        let hex = &mut *slots[picked].2;
        let before = shown(hex).unwrap_or(Color32::GRAY);
        let mut color = before;
        let alpha = egui::color_picker::Alpha::Opaque;
        let moved = side
            .push_id(picked, |ui| {
                egui::color_picker::color_picker_color32(ui, &mut color, alpha)
            })
            .inner
            && color != before;
        if moved {
            *hex = to_hex(color);
        }
        // A picker drag changes the colour every frame; save once on release.
        let pending_id = Id::unique("settings-colour-save-pending");
        let pending = moved || ui.data(|d| d.get_temp::<bool>(pending_id).unwrap_or(false));
        let held = ui.input(|i| i.pointer.any_down());
        edits.changed |= pending && !held;
        ui.data_mut(|d| d.insert_temp(pending_id, pending && held));
    }

    fn system_page(&mut self, ui: &mut Ui, edits: &mut Edits) {
        heading(ui, "Logging");
        let side = setting(ui, "Log Level", "after a restart", tips::LOG_LEVEL);
        let entries = owned(LOG_LEVELS);
        let level = &mut self.app.config.log_level;
        let about = tips::log_level;
        if select(ui, side, "log", Align::Center, &entries, level, about).0 {
            edits.changed = true;
            edits.restart = true;
        }
        let perf = &mut self.app.config.perf_metrics;
        let perf = switch(ui, "Log Performance Metrics", perf);
        tip(ui, &perf, tips::PERF);
        edits.changed |= perf.changed();
        ui.add_space(6.0);
        heading(ui, EXPERIMENTAL);
        edits.changed |= self.app.read_rewards(|on| {
            let resp = switch(ui, READ_REWARDS, on);
            tip(ui, &resp, tips::READ_REWARDS);
        });
        note(ui, &self.app.read_rewards_note());
        ui.add_space(6.0);
        heading(ui, "About");
        let check = switch(
            ui,
            "Look for New Versions",
            &mut self.app.config.update_check,
        );
        tip(ui, &check, tips::UPDATES);
        edits.changed |= check.changed();
        let path = Config::path().display().to_string();
        let side = setting(ui, "Config File", "", tips::CONFIG_FILE);
        cell(ui, side);
        let resp = ui.interact(side, ui.scope_id().with("config-path"), Sense::hover());
        tip(ui, &resp, tips::CONFIG_FILE);
        let room = side.width() - 20.0;
        let words = fitted(ui.painter(), &path, body, 15.0, 11.0, TEXT, room);
        let at = pos2(side.left() + 10.0, side.center().y + 5.0);
        put(ui.painter(), at, Align::Min, words);
        note(
            ui,
            "You can also edit the file by hand while Kingsmerchant runs. Colours are #rrggbb.",
        );
    }
}

fn setting(ui: &mut Ui, name: &str, aside: &str, about: &str) -> Rect {
    let mut line = next_row(ui);
    let side = cut_right(&mut line, SIDE);
    let end = label_cell(ui, line, name, CREAM).right();
    let at = pos2(end + 8.0, line.center().y + 5.0);
    text(ui.painter(), at, Align::Min, aside, caps(FINE), HINT);
    let resp = ui.interact(line, ui.scope_id().with(("about", name)), Sense::hover());
    tip(ui, &resp, about);
    side
}

fn switch(ui: &mut Ui, words: &str, on: &mut bool) -> egui::Response {
    let line = next_row(ui);
    let id = ui.scope_id().with(("switch", words));
    let mut resp = super::kit::tick_cell(ui, line, words, *on, id);
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp
}

fn macro_row(ui: &mut Ui, name: &str, default: &str, command: &mut Option<String>) -> bool {
    let mut changed = false;
    let mut line = next_row(ui);
    let side = cut_right(&mut line, SIDE);
    let id = ui.scope_id().with(("macro", name));
    let tick = super::kit::tick_cell(ui, line, name, command.is_some(), id);
    tip(ui, &tick, tips::MACRO);
    if tick.clicked() {
        *command = command.is_none().then(|| default.to_string());
        changed = true;
    }
    if let Some(command) = command {
        let field = Field {
            hint: "command",
            align: Align::Min,
            password: false,
        };
        let resp = field.show(ui, side, id.with("command"), command, VALUE);
        tip(ui, &resp, tips::MACRO);
        changed |= resp.changed();
    } else {
        cell(ui, side);
    }
    changed
}

// Capture happens in the overlay's keyboard handler; this only reports the click.
fn hotkey_box(ui: &Ui, rect: Rect, salt: &str, current: &str, recording: bool) -> bool {
    let resp = press(ui, rect, ui.scope_id().with(("hotkey", salt)));
    let (words, fill, edge, color) = match (recording, resp.hovered()) {
        (true, _) => ("Press Keys\u{2026}", tab(), tab_edge(), accent()),
        (_, true) => (
            current,
            lighter(field(), 0.08),
            lighter(field(), 0.2),
            VALUE,
        ),
        _ => (current, field(), field(), TEXT),
    };
    bordered(ui.painter(), rect, fill, edge);
    let at = pos2(rect.center().x, rect.center().y + 5.0);
    text(ui.painter(), at, Align::Center, words, caps(WORDS), color);
    let hint = if recording {
        "Press the new combination, or Esc to cancel"
    } else {
        "Click, then press the new combination"
    };
    tip(ui, &resp, hint);
    resp.clicked()
}

fn preset_card(
    ui: &Ui,
    rect: Rect,
    name: &str,
    preset: &ThemeConfig,
    active: &ThemeConfig,
) -> bool {
    let resp = ui.interact(rect, ui.scope_id().with(name), Sense::click());
    tip(ui, &resp, tips::PRESETS);
    let hue = |hex: &str| shown(hex).unwrap_or(Color32::GRAY);
    let same = |a: &str, b: &str| hue(a) == hue(b);
    let on = same(&preset.accent_gold, &active.accent_gold)
        && same(&preset.affix_blue, &active.affix_blue)
        && same(&preset.header_bg, &active.header_bg)
        && same(&preset.overlay_fill, &active.overlay_fill)
        && same(&preset.overlay_stroke, &active.overlay_stroke);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let rim = match (on, resp.hovered()) {
        (true, _) => accent(),
        (_, true) => TEXT,
        _ => mix(hue(&preset.overlay_stroke), ground(), 0.2),
    };
    let painter = ui.painter();
    bordered(painter, rect, hue(&preset.overlay_fill), rim);
    let swatches = [
        &preset.accent_gold,
        &preset.affix_blue,
        &preset.online_dot,
        &preset.header_bg,
    ];
    let first = rect.center().x - 11.0 * (swatches.len() - 1) as f32;
    for (i, hex) in swatches.into_iter().enumerate() {
        let at = pos2(first + 22.0 * i as f32, rect.top() + 16.0);
        let spot = Rect::from_center_size(at, vec2(18.0, 12.0));
        painter.rect_filled(spot, 0.0, hue(hex));
    }
    let at = pos2(rect.center().x, rect.bottom() - 10.0);
    let color = hue(&preset.accent_gold);
    text(painter, at, Align::Center, name, caps(WORDS), color);
    resp.clicked()
}

fn session_status(ui: &Ui, side: &mut Rect, status: &SessionCheck, has_session: bool) {
    let fine = lighter(online(), 0.45);
    let (icon, color, hint) = match status {
        SessionCheck::Idle if !has_session => return,
        // A stored session is not a verified one until it actually validates.
        SessionCheck::Idle => (
            ph::CHECK_CIRCLE,
            HINT,
            "Session set. It is checked automatically.".to_string(),
        ),
        SessionCheck::Checking => (
            ph::HOURGLASS,
            accent(),
            "Checking the session\u{2026}".to_string(),
        ),
        SessionCheck::Valid(Some(name)) => (ph::CHECK_CIRCLE, fine, format!("Valid: {name}")),
        SessionCheck::Valid(None) => (ph::CHECK_CIRCLE, fine, "Valid".to_string()),
        SessionCheck::Invalid => (ph::X_CIRCLE, DANGER, SESSION_REFUSED.to_string()),
        SessionCheck::Malformed => (
            ph::X_CIRCLE,
            DANGER,
            "Not a POESESSID (it is 32 hex characters). Paste only the cookie value, without \
             \"POESESSID=\", quotes or spaces."
                .to_string(),
        ),
        SessionCheck::Unknown => (
            ph::WARNING,
            WARN,
            "Couldn't check it (network). The session may still be fine.".to_string(),
        ),
    };
    let spot = cut_right(side, 24.0);
    let at = pos2(spot.center().x, spot.center().y + 6.0);
    text(ui.painter(), at, Align::Center, icon, body(17.0), color);
    let resp = ui.interact(spot, ui.scope_id().with("session-status"), Sense::hover());
    tip(ui, &resp, &hint);
}
