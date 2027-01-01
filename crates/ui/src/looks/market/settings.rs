//! The settings surface. Edits persist on change; startup-only fields are
//! flagged "restart to apply".

use egui::{pos2, vec2, Align, Align2, Color32, Id, Rect, Sense, Ui, Vec2};
use egui_phosphor::fill as ph;

use super::Screens;
use crate::asking::{MEDIAN_SIZES, PRICINGS};
use crate::config::Config;
use crate::looks::common::colors::{presets, to_hex};
use crate::looks::common::tips;
use crate::looks::common::updates::update_link;
use crate::looks::common::{
    copy_session_id, session_help, EXPERIMENTAL, READ_REWARDS, SESSION_REFUSED,
};
use crate::looks::LOOK_TIP;
use crate::model::SessionCheck;
use crate::HotkeySlot;

use super::kit::{
    self, button_at, caps, crown, dim, disc, dropdown, entry, icon_button, plain, prose, ring,
    slider, strip, tip, well_at, write, Choice, Crown, Disc, Entry, Glow, IconButton, ASH, BAD,
    CREAM, GOOD, PAD, SOOT, TAN, VALUE, WARN,
};
use super::theme::online_dot;

const DEFAULT_PRESET: &str = "Default Gold";
const RESTART_NOTE: &str = "Realm / log level apply after a restart.";

const TRADE_STATUSES: &[(&str, &str)] = &[
    ("securable", "Instant Buyout"),
    ("online", "Online (In Person)"),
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

const ACCENT_ABOUT: &str = "\
The gold of the frame, buttons, ticks and sliders, and the currency name in the big price.";
const MOD_ABOUT: &str = "The text of ordinary mod lines and the item's quality number.";
const ONLINE_ABOUT: &str = "The small figure next to a seller who is online.";
const FIELD_ABOUT: &str =
    "The inside of text boxes, dropdown lists, hotkey boxes and picture slots.";
const FILL_ABOUT: &str = "The background of the popup and of the rows in it.";
const STROKE_ABOUT: &str = "The popup's outer border and the thin edges around boxes and tabs.";

const ROW_H: f32 = 37.0;
const CONTROL_W: f32 = 212.0;

#[derive(Clone, Copy, PartialEq, Default)]
enum Page {
    #[default]
    Trade,
    Session,
    Hotkeys,
    Display,
    Advanced,
}

const PAGES: [(Page, &str); 5] = [
    (Page::Trade, "Trade"),
    (Page::Session, "Session"),
    (Page::Hotkeys, "Hotkeys"),
    (Page::Display, "Display"),
    (Page::Advanced, "Advanced"),
];

#[derive(Default)]
struct Edits {
    changed: bool,
    requery: bool,
    reseed: bool,
    restart: bool,
}

impl Screens<'_> {
    fn config_invalid_notice(&mut self, ui: &mut Ui) {
        let Some(error) = self.app.config_file.invalid().map(str::to_owned) else {
            return;
        };
        prose(
            ui,
            "config.json is invalid, so changes here aren't being saved. \
             Fix the file, or overwrite it with the current settings.",
            WARN,
            14.0,
            Align::Center,
        );
        prose(ui, &error, ASH, 13.0, Align::Center);
        ui.add_space(5.0);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        let r = Rect::from_center_size(row.center(), vec2(270.0, 33.0));
        let save = button_at(
            ui,
            r,
            Id::unique("overwrite"),
            "Overwrite config.json",
            Glow::Red,
        );
        tip(&save, "The invalid file is backed up first");
        if save.clicked() {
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
    }

    /// Render the settings surface body. Call [`pump`](Self::pump) first.
    pub(super) fn settings_content(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        super::theme::set_active(self.theme);
        ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
        // Esc closes the settings panel when it has focus (via Wayland).
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.app.settings_close_requested = true;
        }
        let top = crown(
            ui,
            &Crown {
                title: "Options",
                coin: None,
                lit: 1.0,
                busy: false,
                waited: None,
                height: 82.0,
                plaque: vec2(320.0, 54.0),
                well: false,
            },
        );
        if disc(
            ui,
            pos2(top.right() - 25.0, top.top() + 25.0),
            Disc::Close,
            "Close (Esc)",
        ) {
            self.app.settings_close_requested = true;
        }

        let mut e = Edits::default();
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(PAD as i8, 0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add_space(6.0);
                self.config_invalid_notice(ui);

                let page_id = Id::unique("settings-page");
                let mut page = ui.data(|d| d.get_temp::<Page>(page_id).unwrap_or_default());
                let names = PAGES.map(|(p, name)| (p, name.to_string()));
                if kit::tabs(ui, &mut page, &names) {
                    ui.data_mut(|d| d.insert_temp(page_id, page));
                    self.app.recording_hotkey = None;
                }
                ui.add_space(4.0);

                let start = ui.cursor().top();
                match page {
                    Page::Trade => self.trade_page(ui, &mut e),
                    Page::Session => self.session_page(ui, &ctx, &mut e),
                    Page::Hotkeys => self.hotkeys_page(ui, &mut e),
                    Page::Display => self.display_page(ui, &mut e),
                    Page::Advanced => self.advanced_page(ui, &mut e),
                }
                let used = ui.cursor().top() - start;
                let tall_id = Id::unique("settings-tallest");
                let tall = ui
                    .data(|d| d.get_temp::<f32>(tall_id).unwrap_or(MIN_PAGE_H))
                    .max(used);
                ui.data_mut(|d| d.insert_temp(tall_id, tall));
                ui.add_space(tall - used);
                self.look_button(ui);

                // A picker drag changes the colour every frame; save once on release.
                let pending_id = Id::unique("settings-colour-save-pending");
                let pending = ui.data(|d| d.get_temp::<bool>(pending_id).unwrap_or(false));
                let held = ui.input(|i| i.pointer.any_down());
                e.changed |= pending && !held;
                if pending && !held {
                    ui.data_mut(|d| d.insert_temp(pending_id, false));
                }

                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                let update = self.app.update_note();
                let (note, color) = match (&self.app.settings_note, &update) {
                    (Some(note), _) => (note.as_str(), WARN),
                    (None, Some(update)) => (update.as_str(), CREAM),
                    (None, None) => ("", SOOT),
                };
                let version = write(
                    ui.painter(),
                    r.right_center() - vec2(14.0, 0.0),
                    Align2::RIGHT_CENTER,
                    concat!("v", env!("APP_VERSION")),
                    plain(13.5),
                    SOOT,
                );
                let room = r.width() - 2.0 * (version.width() + 26.0);
                let g = kit::elided(ui.painter(), note, plain(13.5), color, room);
                let shown = Rect::from_center_size(r.center(), g.size());
                kit::put_galley(ui.painter(), r.center(), Align2::CENTER_CENTER, g);
                if self.app.settings_note.is_none() && update.is_some() {
                    tip(&update_link(ui, shown), tips::GET_UPDATE);
                }
                ui.add_space(3.0);
            });

        if e.changed {
            self.app.save_settings(e.restart.then_some(RESTART_NOTE));
        }
        // Re-seed re-prices on its own; a plain `requery` keeps the existing filters.
        if e.reseed {
            self.app.reseed_filters(&ctx);
        } else if e.requery {
            self.app.rerun_query(&ctx);
        }
    }

    fn look_button(&mut self, ui: &mut Ui) {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        let r = Rect::from_center_size(row.center(), vec2(240.0, 33.0));
        let label = self.app.config.look.label();
        let button = button_at(ui, r, Id::unique("look"), &label, Glow::Amber);
        tip(&button, LOOK_TIP);
        if button.clicked() {
            self.app.open_look_picker();
        }
    }

    fn trade_page(&mut self, ui: &mut Ui, e: &mut Edits) {
        let r = option_row(ui, "League", "", tips::LEAGUE);
        if self.app.leagues.is_empty() {
            write(
                ui.painter(),
                r.right_center(),
                Align2::RIGHT_CENTER,
                &self.app.config.league,
                plain(14.5),
                ASH,
            );
        } else {
            let choices: Vec<Choice<String>> = self
                .app
                .leagues
                .iter()
                .map(|l| Choice {
                    value: l.id.clone(),
                    label: &l.text,
                    help: "",
                })
                .collect();
            let current = &self.app.config.league;
            let id = Id::unique("settings-league");
            if let Some(chosen) = dropdown(ui, control(r), id, current, current, &choices) {
                self.app.config.league = chosen;
                // An explicit pick pins the league (stops auto-resolve).
                self.app.config.league_pinned = true;
                self.app.client.set_league(self.app.config.league.clone());
                e.changed = true;
                e.requery = true;
            }
            tip_control(ui, id, tips::LEAGUE);
        }

        let r = option_row(ui, "Listings", "", tips::SELLERS);
        if pick(
            ui,
            r,
            "settings-status",
            &mut self.app.config.trade_status,
            TRADE_STATUSES,
            tips::sellers,
        ) {
            e.changed = true;
            e.requery = true;
        }

        let r = option_row(ui, "Roll tolerance", "", tips::TOLERANCE);
        let mut tolerance = 100u32.saturating_sub(self.app.config.filter_min_percent) as f32;
        let text = format!("{tolerance:.0}%");
        let resp = slide(ui, r, &mut tolerance, 0.0..=20.0, &text);
        self.app.config.filter_min_percent = 100 - (tolerance as u32).min(100);
        // Commit only when adjusting finishes, so a drag fires one query.
        if settled(&resp) {
            e.changed = true;
            e.reseed = true;
        }

        let r = option_row(ui, "Price estimate", "", tips::PRICING);
        let pricing = &mut self.app.config.pricing;
        e.changed |= pick(ui, r, "settings-pricing", pricing, PRICINGS, tips::pricing);
        if self.app.config.pricing == "median" {
            let r = option_row(ui, "Median of", "", tips::MEDIAN);
            let mut size = self.app.config.median_size.to_string();
            let about = tips::median_size;
            if pick(ui, r, "settings-median", &mut size, MEDIAN_SIZES, about) {
                self.app.config.median_size = size.parse().unwrap_or_default();
                e.changed = true;
            }
        }

        let r = option_row(ui, "Cache lifetime", "", tips::REUSE);
        let mut ttl = self.app.config.cache_ttl_secs as f32;
        let text = format!("{ttl:.0} s");
        let max = crate::config::MAX_CACHE_TTL_SECS as f32;
        let resp = slide(ui, r, &mut ttl, 0.0..=max, &text);
        self.app.config.cache_ttl_secs = ttl as u32;
        e.changed |= settled(&resp);

        let r = option_row(ui, "Implicit mods off by default", "", tips::IMPLICITS);
        if toggle(ui, r, &mut self.app.config.implicits_off_by_default).changed() {
            e.changed = true;
            e.reseed = true;
        }
    }

    fn session_page(&mut self, ui: &mut Ui, ctx: &egui::Context, e: &mut Edits) {
        let r = option_row(ui, "POESESSID", "", tips::SESSION);
        let mut sid = self.app.config.poesessid.clone().unwrap_or_default();
        let show_id = Id::unique("show-poesessid");
        let mut show = ui.data(|d| d.get_temp::<bool>(show_id).unwrap_or(false));
        let mut edited = false;
        let mut paste = false;
        let s = 27.0;
        let slot = |n: f32| {
            Rect::from_center_size(
                pos2(r.right() - s * 0.5 - n * (s + 4.0), r.center().y),
                Vec2::splat(s),
            )
        };
        for (n, icon, help) in [
            (0.0, ph::CLIPBOARD_TEXT, "Paste from clipboard"),
            (1.0, ph::COPY, "Copy to clipboard"),
            (
                2.0,
                if show { ph::EYE_SLASH } else { ph::EYE },
                if show { "Hide" } else { "Show" },
            ),
        ] {
            let b = IconButton {
                icon,
                glow: Glow::Amber,
                enabled: true,
                quiet: false,
                help,
            };
            if icon_button(ui, slot(n), Id::unique(("session", n as u8)), &b).clicked() {
                match n as u8 {
                    0 => paste = true,
                    1 => copy_session_id(&sid),
                    _ => {
                        show = !show;
                        ui.data_mut(|d| d.insert_temp(show_id, show));
                    }
                }
            }
        }
        session_status(
            ui,
            slot(3.0),
            &self.app.session_status,
            self.app.config.poesessid.is_some(),
        );
        let field = Rect::from_min_max(
            pos2(r.left(), r.center().y - 13.0),
            pos2(slot(3.0).left() - 2.0, r.center().y + 13.0),
        );
        let resp = entry(
            ui,
            field,
            &mut sid,
            &Entry {
                id: Id::unique("poesessid"),
                hint: "session cookie",
                center: false,
                password: !show,
                live: true,
            },
        );
        edited |= resp.changed();
        // egui 0.29 has no built-in TextEdit context menu, so provide one.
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
            e.changed = true;
        }
        if paste {
            self.app.paste_session_id(ctx);
        }
        help(ui, &session_help());

        let note = "impersonates Chrome";
        let r = option_row(ui, "Cloudflare bypass", note, tips::CLOUDFLARE);
        let mut impersonate_changed = toggle(ui, r, &mut self.app.config.impersonate).changed();
        if self.app.config.impersonate {
            let r = option_row(ui, "cf_clearance", "", tips::CLEARANCE);
            let mut cf = self.app.config.cf_clearance.clone().unwrap_or_default();
            let field = Rect::from_min_max(
                pos2(r.left(), r.center().y - 13.0),
                pos2(r.right(), r.center().y + 13.0),
            );
            let resp = entry(
                ui,
                field,
                &mut cf,
                &Entry {
                    id: Id::unique("cf-clearance"),
                    hint: "cookie value",
                    center: false,
                    password: true,
                    live: true,
                },
            );
            if resp.changed() {
                let trimmed = cf.trim().to_string();
                self.app.config.cf_clearance = (!trimmed.is_empty()).then_some(trimmed);
                impersonate_changed = true;
            }
            help(
                ui,
                "Browser DevTools > Application > Cookies > pathofexile.com > \
                 cf_clearance. Bound to your IP and browser, and it expires in a few hours, so it \
                 needs re-pasting periodically.",
            );
        }
        if impersonate_changed {
            e.changed = true;
            self.app.push_impersonate_settings();
        }
    }

    fn hotkeys_page(&mut self, ui: &mut Ui, e: &mut Edits) {
        let rows = [
            (
                HotkeySlot::Quick,
                "Price check",
                self.app.config.hotkey_quick.clone(),
            ),
            (
                HotkeySlot::Close,
                "Close popup",
                self.app.config.hotkey_close.clone(),
            ),
            (
                HotkeySlot::Settings,
                "Open settings",
                self.app.config.hotkey_settings.clone(),
            ),
            (
                HotkeySlot::Macro,
                "Hideout macro",
                self.app.config.hotkey_macro.clone(),
            ),
            (
                HotkeySlot::Macro2,
                "Exit macro",
                self.app.config.hotkey_macro2.clone(),
            ),
        ];
        for (slot, label, current) in rows {
            let r = option_row(ui, label, "", tips::hotkey(slot));
            let macro_field = match slot {
                HotkeySlot::Macro => Some((&mut self.app.config.f5_command, "/hideout")),
                HotkeySlot::Macro2 => Some((&mut self.app.config.macro2_command, "/exit")),
                _ => None,
            };
            if let Some((command, preset)) = macro_field {
                e.changed |= macro_command(ui, r, label, command, preset);
            }
            let recording = self.app.recording_hotkey == Some(slot);
            let well = Rect::from_min_size(
                pos2(r.right() - 132.0, r.center().y - 13.0),
                vec2(132.0, 26.0),
            );
            let resp = ui
                .interact(well, Id::unique(("hotkey", label)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let p = ui.painter();
            well_at(p, well, resp.hovered() || recording);
            if recording {
                p.rect_filled(well.shrink(2.0), 0.0, dim(TAN, 0.34));
            }
            let (text, ink) = if recording {
                ("Press keys\u{2026}", CREAM)
            } else {
                (current.as_str(), VALUE)
            };
            write(
                p,
                well.center(),
                Align2::CENTER_CENTER,
                text,
                plain(14.5),
                ink,
            );
            tip(
                &resp,
                if recording {
                    "Press the new key combo, or Esc to cancel"
                } else {
                    "Click, then press the new key combo"
                },
            );
            if resp.clicked() {
                // Toggle: clicking the active row cancels, else (re)starts recording.
                self.app.recording_hotkey = if recording { None } else { Some(slot) };
            }
        }

        let r = option_row(
            ui,
            "Only fire hotkeys while POE2 is focused",
            "",
            tips::FOCUS,
        );
        if toggle(ui, r, &mut self.app.config.require_poe2_focus).changed() {
            e.changed = true;
            self.app.hotkeys.apply_config(&self.app.config);
        }
        let r = option_row(ui, "Read the keyboard directly", "", tips::DIRECT_KEYS);
        e.changed |= self.app.direct_keys(|on| {
            toggle(ui, r, on);
        });
    }

    fn display_page(&mut self, ui: &mut Ui, e: &mut Edits) {
        let r = option_row(ui, "Popup position", "", tips::POSITION);
        e.changed |= pick(
            ui,
            r,
            "settings-position",
            &mut self.app.config.position_mode,
            POSITION_MODES,
            tips::position,
        );
        if self.app.config.position_mode == "fixed" {
            let r = option_row(
                ui,
                "Fixed position",
                "pixels from the top left",
                tips::FIXED,
            );
            for (n, v) in [
                (1.0, &mut self.app.config.fixed_x),
                (0.0, &mut self.app.config.fixed_y),
            ] {
                let well = Rect::from_min_size(
                    pos2(r.right() - 74.0 - n * 79.0, r.center().y - 12.0),
                    vec2(74.0, 24.0),
                );
                e.changed |= kit::place(ui, well, Id::unique(("fixed", n as u8)), |ui| {
                    ui.add_sized(well.size(), egui::DragValue::new(v).speed(2))
                        .changed()
                });
            }
        }

        let r = option_row(ui, "Opacity", "", tips::OPACITY);
        let mut pct = (self.app.config.theme.opacity.clamp(0.0, 1.0) * 100.0).round();
        let text = format!("{pct:.0}%");
        let resp = slide(ui, r, &mut pct, 30.0..=100.0, &text);
        if resp.changed() {
            self.app.config.theme.opacity = pct / 100.0;
        }
        e.changed |= settled(&resp);

        ui.add_space(4.0);
        kit::bar(ui, "Colours", "also editable in config.json");
        ui.add_space(5.0);
        let presets = presets(DEFAULT_PRESET);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 35.0), Sense::hover());
        let gap = 5.0;
        let n = presets.len() as f32;
        let w = (r.width() - gap * (n - 1.0)) / n;
        for (i, preset) in presets.into_iter().enumerate() {
            let at = Rect::from_min_size(
                pos2(r.left() + i as f32 * (w + gap), r.top()),
                vec2(w, 31.0),
            );
            let button = button_at(ui, at, Id::unique(("preset", i)), preset.name, Glow::Amber);
            tip(&button, tips::PRESETS);
            if button.clicked() {
                self.app.config.theme = preset.theme;
                e.changed = true;
            }
        }

        let theme = &mut self.app.config.theme;
        let mut rows = [
            ("Accent (price)", ACCENT_ABOUT, &mut theme.accent_gold),
            ("Mod text", MOD_ABOUT, &mut theme.affix_blue),
            ("Online mark", ONLINE_ABOUT, &mut theme.online_dot),
            ("Field background", FIELD_ABOUT, &mut theme.header_bg),
            ("Popup background", FILL_ABOUT, &mut theme.overlay_fill),
            ("Popup border", STROKE_ABOUT, &mut theme.overlay_stroke),
        ];
        let (area, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 3.0 * 32.0), Sense::hover());
        let w = (area.width() - 6.0) * 0.5;
        for (i, (label, about, hex)) in rows.iter_mut().enumerate() {
            let at = vec2((i % 2) as f32 * (w + 6.0), (i / 2) as f32 * 32.0);
            let r = Rect::from_min_size(area.min + at, vec2(w, 30.0));
            if color_cell(ui, r, label, about, hex) {
                ui.data_mut(|d| d.insert_temp(Id::unique("settings-colour-save-pending"), true));
            }
        }
    }

    fn advanced_page(&mut self, ui: &mut Ui, e: &mut Edits) {
        // Read into the request URL at startup, so a change needs a restart.
        let r = option_row(ui, "Realm", "after a restart", tips::REALM);
        let mut realm = self.app.config.realm.clone().unwrap_or_else(|| "pc".into());
        if pick(ui, r, "settings-realm", &mut realm, REALMS, |_| "") {
            self.app.config.realm = (realm != "pc").then_some(realm);
            e.changed = true;
            e.restart = true;
        }
        tip_control(ui, Id::unique("settings-realm"), tips::REALM);

        let r = option_row(ui, "Log level", "after a restart", tips::LOG_LEVEL);
        if pick(
            ui,
            r,
            "settings-log-level",
            &mut self.app.config.log_level,
            LOG_LEVELS,
            tips::log_level,
        ) {
            e.changed = true;
            e.restart = true;
        }

        let r = option_row(ui, "Look for new versions", "", tips::UPDATES);
        e.changed |= toggle(ui, r, &mut self.app.config.update_check).changed();

        let r = option_row(ui, "Performance metrics in the log", "", tips::PERF);
        e.changed |= toggle(ui, r, &mut self.app.config.perf_metrics).changed();

        ui.add_space(6.0);
        kit::bar(ui, EXPERIMENTAL, "");
        let r = option_row(ui, READ_REWARDS, "", tips::READ_REWARDS);
        e.changed |= self.app.read_rewards(|on| {
            toggle(ui, r, on);
        });
        help(ui, &self.app.read_rewards_note());

        let file = help(ui, &format!("Settings file: {}", Config::path().display()));
        tip(&file, tips::CONFIG_FILE);
    }
}

const REALMS: &[(&str, &str)] = &[("pc", "PC"), ("sony", "PlayStation"), ("xbox", "Xbox")];

const MIN_PAGE_H: f32 = 268.0;

fn option_row(ui: &mut Ui, label: &str, note: &str, about: &str) -> Rect {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
    let r = r.with_max_y(r.bottom() - 1.0);
    let p = ui.painter();
    strip(p, r, ui.rect_contains_pointer(r));
    let name = write(
        p,
        pos2(r.left() + 12.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        caps(16.0),
        TAN,
    );
    let end = write(
        p,
        pos2(name.right() + 8.0, r.center().y + 0.5),
        Align2::LEFT_CENTER,
        note,
        plain(13.0),
        SOOT,
    );
    let controls = Rect::from_min_max(
        pos2((end.right() + 14.0).min(r.right() - 60.0), r.top()),
        pos2(r.right() - 9.0, r.bottom()),
    );
    let on_label = ui
        .ctx()
        .pointer_hover_pos()
        .is_some_and(|m| m.x < controls.left());
    if on_label {
        tip(&resp, about);
    }
    controls
}

fn control(r: Rect) -> Rect {
    Rect::from_min_size(
        pos2(r.right() - CONTROL_W, r.center().y - 13.0),
        vec2(CONTROL_W, 26.0),
    )
}

fn pick(
    ui: &mut Ui,
    r: Rect,
    id: &str,
    value: &mut String,
    choices: &[(&str, &str)],
    about: fn(&str) -> &'static str,
) -> bool {
    let shown = choices
        .iter()
        .find(|(id, _)| *id == value.as_str())
        .or(choices.first())
        .map_or("", |(_, label)| *label);
    let choices: Vec<Choice<String>> = choices
        .iter()
        .map(|(id, label)| Choice {
            value: (*id).to_string(),
            label,
            help: about(id),
        })
        .collect();
    let Some(chosen) = dropdown(ui, control(r), Id::unique(id), value, shown, &choices) else {
        return false;
    };
    *value = chosen;
    true
}

// For a dropdown whose options have no text of their own.
fn tip_control(ui: &Ui, id: Id, about: &str) {
    if let Some(resp) = ui.ctx().read_response(id) {
        tip(&resp, about);
    }
}

fn toggle(ui: &mut Ui, r: Rect, on: &mut bool) -> egui::Response {
    let at = Rect::from_center_size(pos2(r.right() - 13.0, r.center().y), Vec2::splat(20.0));
    kit::place(
        ui,
        at,
        Id::unique(("ring", at.min.y as i32, at.min.x as i32)),
        |ui| ring(ui, on),
    )
}

fn slide(
    ui: &mut Ui,
    r: Rect,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    text: &str,
) -> egui::Response {
    write(
        ui.painter(),
        r.right_center(),
        Align2::RIGHT_CENTER,
        text,
        plain(14.5),
        VALUE,
    );
    let w = 210.0;
    let at = Rect::from_min_size(
        pos2(r.right() - 50.0 - w, r.center().y - 11.0),
        vec2(w, 22.0),
    );
    kit::place(ui, at, Id::unique(("slider", at.min.y as i32)), |ui| {
        slider(ui, w, value, range)
    })
}

fn settled(resp: &egui::Response) -> bool {
    let held = resp.dragged() || resp.is_pointer_button_down_on();
    resp.drag_stopped() || resp.clicked() || (resp.changed() && !held)
}

fn help(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add_space(6.0);
    let shown = egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(12, 0))
        .show(ui, |ui| prose(ui, text, ASH, 13.5, Align::Min));
    ui.add_space(9.0);
    shown.response
}

fn macro_command(
    ui: &mut Ui,
    r: Rect,
    label: &str,
    command: &mut Option<String>,
    preset: &str,
) -> bool {
    let mut changed = false;
    let field = Rect::from_min_size(
        pos2(r.right() - 132.0 - 6.0 - 122.0, r.center().y - 13.0),
        vec2(122.0, 26.0),
    );
    if let Some(cmd) = command {
        let resp = entry(
            ui,
            field,
            cmd,
            &Entry {
                id: Id::unique(("macro", label)),
                hint: "command",
                center: false,
                password: false,
                live: true,
            },
        );
        tip(&resp, tips::MACRO);
        changed |= resp.changed();
    }
    let mut on = command.is_some();
    let at = Rect::from_min_max(r.min, pos2(field.left() - 2.0, r.bottom()));
    let tick = toggle(ui, at, &mut on);
    tip(&tick, tips::MACRO);
    if tick.changed() {
        *command = on.then(|| preset.to_string());
        changed = true;
    }
    changed
}

fn session_status(ui: &mut Ui, r: Rect, status: &SessionCheck, has_session: bool) {
    let (icon, color, text) = match status {
        SessionCheck::Idle if has_session => (
            ph::CHECK_CIRCLE,
            SOOT,
            "Session set. It validates by itself.".to_string(),
        ),
        SessionCheck::Idle => return,
        SessionCheck::Checking => (
            ph::HOURGLASS_MEDIUM,
            TAN,
            "Checking session\u{2026}".to_string(),
        ),
        SessionCheck::Valid(account) => (
            ph::CHECK_CIRCLE,
            mix_good(),
            account
                .as_ref()
                .map_or_else(|| "Valid".to_string(), |name| format!("Valid: {name}")),
        ),
        SessionCheck::Invalid => (ph::X_CIRCLE, BAD, SESSION_REFUSED.to_string()),
        SessionCheck::Malformed => (
            ph::X_CIRCLE,
            BAD,
            "Not a POESESSID (need 32 hex characters). Paste only the cookie value, \
             without a \"POESESSID=\" prefix, quotes, or spaces."
                .to_string(),
        ),
        SessionCheck::Unknown => (
            ph::WARNING,
            WARN,
            "Couldn't verify (network). The session may still be fine.".to_string(),
        ),
    };
    write(
        ui.painter(),
        r.center(),
        Align2::CENTER_CENTER,
        icon,
        plain(18.0),
        color,
    );
    let resp = ui.interact(r, Id::unique("session-status"), Sense::hover());
    tip(&resp, &text);
}

fn mix_good() -> Color32 {
    kit::mix(online_dot(), GOOD, 0.3)
}

fn color_cell(ui: &mut Ui, r: Rect, label: &str, about: &str, hex: &mut String) -> bool {
    let p = ui.painter();
    strip(p, r, ui.rect_contains_pointer(r));
    write(
        p,
        pos2(r.left() + 12.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        caps(15.0),
        TAN,
    );
    let shown = super::theme::effective(hex).unwrap_or(Color32::GRAY);
    let mut rgb = [shown.r(), shown.g(), shown.b()];
    let at = Rect::from_min_size(pos2(r.right() - 48.0, r.center().y - 9.0), vec2(40.0, 18.0));
    let name = r.with_max_x(at.left());
    let resp = ui.interact(name, Id::unique(("colour", label)), Sense::hover());
    tip(&resp, about);
    let changed = kit::place(ui, at, Id::unique(("swatch", label)), |ui| {
        ui.spacing_mut().interact_size = at.size();
        ui.color_edit_button_srgb(&mut rgb).changed()
    });
    if changed {
        *hex = to_hex(Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
    }
    changed
}
