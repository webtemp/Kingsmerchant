use egui::{pos2, vec2, Align, Color32, CursorIcon, Rect, Sense, Stroke, Ui, UiBuilder};
use egui_phosphor::regular as ph;

use super::Screens;
use crate::config::{Config, ThemeConfig};
use crate::looks::common::colors::{presets, to_hex};
use crate::looks::common::copy_session_id;
use crate::looks::LOOK_TIP;
use crate::model::SessionCheck;
use crate::HotkeySlot;

use super::kit::{
    dropdown, hairline, heading, icon_button, no_hints, note, notice, row_at, seal_button,
    segments, slider, tip, toggle, Field,
};
use super::paint::{body, caps, diamond, display, fade_line, galley, glow, plate, put, text};
use super::theme::{
    accent_gold, bronze, ground, header_bg, ink, mix, muted, online_dot, shown, DANGER, WARN,
};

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

const ROW: f32 = 32.0;
const PAGE: f32 = 416.0;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum SettingsTab {
    #[default]
    Trade,
    Search,
    Keys,
    Look,
    System,
}

const TABS: &[(SettingsTab, &str)] = &[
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
    /// Render the settings surface body. Call [`pump`](Self::pump) first.
    pub(super) fn settings_content(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        super::theme::install(&ctx, self.theme);
        // Esc closes the settings panel when it has focus (via Wayland).
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.app.settings_close_requested = true;
        }
        let mut edits = Edits::default();
        self.settings_title(ui);
        self.config_invalid_notice(ui);
        self.tab_bar(ui);

        let size = vec2(ui.available_width(), PAGE);
        let (page, _) = ui.allocate_exact_size(size, Sense::hover());
        let mut page = ui.new_child(UiBuilder::new().max_rect(page));
        egui::ScrollArea::vertical()
            .drag_to_scroll(false)
            .id_salt(self.app.looks.tooltip.settings_tab as u8)
            .max_height(PAGE)
            .auto_shrink([false, false])
            .show(&mut page, |ui| match self.app.looks.tooltip.settings_tab {
                SettingsTab::Trade => self.trade_page(ui, &ctx, &mut edits),
                SettingsTab::Search => self.search_page(ui, &mut edits),
                SettingsTab::Keys => self.keys_page(ui, &mut edits),
                SettingsTab::Look => self.look_page(ui, &mut edits),
                SettingsTab::System => self.system_page(ui, &mut edits),
            });

        hairline(ui, 9.0);
        let (words, color) = match &self.app.settings_note {
            // A note only on restart-required change or save failure; plain saves are silent.
            Some(note) => (note.as_str(), WARN),
            None => ("Changes are saved as you make them", muted()),
        };
        let (rect, _) = ui.allocate_exact_size(vec2(size.x, 24.0), Sense::hover());
        let g = galley(ui.painter(), words, body(14.5), color, size.x);
        let at = pos2(rect.center().x, rect.center().y + 5.0);
        let elided = g.elided;
        put(ui.painter(), at, Align::Center, g);
        if elided {
            let resp = ui.interact(rect, ui.id().with("note"), Sense::hover());
            tip(ui, &resp, words);
        }

        self.apply_edits(&edits, &ctx);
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

    fn settings_title(&mut self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
        let halo = accent_gold().gamma_multiply(0.14);
        glow(ui.painter(), rect.center(), vec2(200.0, 40.0), halo);
        let at = pos2(rect.center().x, rect.top() + 28.0);
        let font = display(24.0);
        text(
            ui.painter(),
            at,
            Align::Center,
            "Settings",
            font,
            accent_gold(),
        );
        let corner = Rect::from_min_size(pos2(rect.right() - 24.0, rect.top()), vec2(24.0, 24.0));
        let mut corner = ui.new_child(UiBuilder::new().max_rect(corner));
        if icon_button(&mut corner, ph::X, "Close (Esc)").clicked() {
            self.app.settings_close_requested = true;
        }
        let corner = Rect::from_min_size(rect.min, vec2(190.0, 26.0));
        let mut corner = ui.new_child(UiBuilder::new().max_rect(corner));
        let look = seal_button(&mut corner, &self.app.config.look.label(), false);
        tip(ui, &look, LOOK_TIP);
        if look.clicked() {
            self.app.open_look_picker();
        }
    }

    fn tab_bar(&mut self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        let line = bronze().gamma_multiply(0.8);
        fade_line(
            ui.painter(),
            rect.x_range().expand(8.0),
            rect.bottom() - 4.0,
            line,
        );
        let width = rect.width() / TABS.len() as f32;
        for (i, (tab, word)) in TABS.iter().enumerate() {
            let min = pos2(rect.left() + i as f32 * width, rect.top());
            let cell = Rect::from_min_size(min, vec2(width, rect.height()));
            let resp = ui.interact(cell, ui.id().with(word), Sense::click());
            if resp.clicked() {
                self.app.looks.tooltip.settings_tab = *tab;
                self.app.recording_hotkey = None;
            }
            let on = self.app.looks.tooltip.settings_tab == *tab;
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            let color = match (on, resp.hovered()) {
                (true, _) => accent_gold(),
                (_, true) => ink(),
                _ => muted(),
            };
            let at = pos2(cell.center().x, cell.top() + 19.0);
            text(ui.painter(), at, Align::Center, word, caps(17.0), color);
            if on {
                let c = pos2(cell.center().x, rect.bottom() - 3.5);
                glow(
                    ui.painter(),
                    c,
                    vec2(44.0, 14.0),
                    color.gamma_multiply(0.35),
                );
                diamond(ui.painter(), c, 4.4, color, Stroke::NONE);
            }
        }
        ui.add_space(6.0);
    }

    fn config_invalid_notice(&mut self, ui: &mut Ui) {
        let Some(error) = self.app.config_file.invalid().map(str::to_owned) else {
            return;
        };
        let words = "config.json is invalid, so changes here aren't being saved. \
                     Fix the file, or overwrite it with the current settings.";
        notice(ui, ph::WARNING, words, WARN);
        note(ui, &error);
        ui.add_space(6.0);
        let overwrite = seal_button(ui, "Overwrite config.json", false);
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
        ui.add_space(6.0);
    }

    fn trade_page(&mut self, ui: &mut Ui, ctx: &egui::Context, edits: &mut Edits) {
        setting(ui, "League", "", |ui| {
            let entries: Vec<_> = self
                .app
                .leagues
                .iter()
                .map(|l| (l.id.clone(), l.text.clone()))
                .collect();
            if entries.is_empty() {
                ui.label(&self.app.config.league);
                return;
            }
            let league = &mut self.app.config.league;
            if dropdown(ui, "settings-league", &entries, league, 280.0).0 {
                // An explicit pick pins the league (stops auto-resolve).
                self.app.config.league_pinned = true;
                self.app.client.set_league(self.app.config.league.clone());
                edits.changed = true;
                edits.requery = true;
            }
        });
        setting(ui, "Listings", "", |ui| {
            let options = owned(TRADE_STATUSES);
            if segments(
                ui,
                "status",
                &options,
                &mut self.app.config.trade_status,
                no_hints,
            ) {
                edits.changed = true;
                edits.requery = true;
            }
        });
        setting(ui, "Realm", "after a restart", |ui| {
            let options = [
                ("pc".to_string(), "PC"),
                ("sony".to_string(), "Sony"),
                ("xbox".to_string(), "Xbox"),
            ];
            let mut chosen = self.app.config.realm.clone().unwrap_or_else(|| "pc".into());
            if segments(ui, "realm", &options, &mut chosen, no_hints) {
                self.app.config.realm = (chosen != "pc").then_some(chosen);
                edits.changed = true;
                edits.restart = true;
            }
        });

        ui.add_space(4.0);
        heading(ui, "Session");
        self.session_row(ui, ctx, edits);
        ui.add_space(4.0);
        note(
            ui,
            "Optional: only the Instant Buyout teleport needs it. In your browser, open \
             DevTools, Application, Cookies, pathofexile.com and copy POESESSID. It is sent \
             only to pathofexile.com; treat it like a password.",
        );

        ui.add_space(4.0);
        heading(ui, "Cloudflare");
        let bypass = toggle(
            ui,
            &mut self.app.config.impersonate,
            "Bypass its bot check by impersonating Chrome",
        );
        tip(
            ui,
            &bypass,
            "Sends requests with a Chrome TLS fingerprint to pass Cloudflare's bot check. \
             Needs a cf_clearance cookie.",
        );
        let mut impersonate_changed = bypass.changed();
        if self.app.config.impersonate {
            setting(ui, "cf_clearance", "", |ui| {
                let mut cf = self.app.config.cf_clearance.clone().unwrap_or_default();
                let field = Field {
                    hint: "cookie value",
                    align: Align::Min,
                    password: true,
                };
                if field.sized(ui, 330.0, "cf", &mut cf).changed() {
                    let trimmed = cf.trim().to_string();
                    self.app.config.cf_clearance = (!trimmed.is_empty()).then_some(trimmed);
                    impersonate_changed = true;
                }
            });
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
        setting(ui, "POESESSID", "", |ui| {
            let mut sid = self.app.config.poesessid.clone().unwrap_or_default();
            let show_id = egui::Id::new("show-poesessid");
            let show = ui.data_mut(|d| d.get_temp::<bool>(show_id).unwrap_or(false));
            let mut paste = icon_button(ui, ph::CLIPBOARD, "Paste from the clipboard").clicked();
            if icon_button(ui, ph::COPY, "Copy to the clipboard").clicked() {
                copy_session_id(&sid);
            }
            let (eye, hint) = if show {
                (ph::EYE_SLASH, "Hide")
            } else {
                (ph::EYE, "Show")
            };
            if icon_button(ui, eye, hint).clicked() {
                ui.data_mut(|d| d.insert_temp(show_id, !show));
            }
            session_status(
                ui,
                &self.app.session_status,
                self.app.config.poesessid.is_some(),
            );
            let field = Field {
                hint: "trade-site session cookie",
                align: Align::Min,
                password: !show,
            };
            let resp = field.sized(ui, 290.0, "sid", &mut sid);
            let mut edited = resp.changed();
            // egui 0.29 has no built-in TextEdit context menu, so provide one.
            resp.context_menu(|ui| {
                if ui.button("Copy").clicked() {
                    copy_session_id(&sid);
                    ui.close_menu();
                }
                if ui.button("Cut").clicked() {
                    copy_session_id(&sid);
                    sid.clear();
                    edited = true;
                    ui.close_menu();
                }
                if ui.button("Paste").clicked() {
                    paste = true;
                    ui.close_menu();
                }
            });
            if edited {
                self.app.set_session_id(&sid, ctx);
                edits.changed = true;
            }
            if paste {
                self.app.paste_session_id(ctx);
            }
        });
    }

    fn search_page(&mut self, ui: &mut Ui, edits: &mut Edits) {
        setting(ui, "Roll tolerance", "", |ui| {
            let mut tolerance = 100u32.saturating_sub(self.app.config.filter_min_percent);
            let (_, settled) = slider(ui, 280.0, 0..=20, &mut tolerance, "%");
            self.app.config.filter_min_percent = 100 - tolerance.min(100);
            // Commit only when adjusting finishes, so a drag fires one query.
            if settled {
                edits.changed = true;
                edits.reseed = true;
            }
        });
        note(
            ui,
            "How far below each rolled value the search may go. 0% wants the exact roll; \
             more also finds slightly worse copies. Applies to the item on screen too.",
        );
        ui.add_space(8.0);
        setting(ui, "Reuse a price for", "", |ui| {
            let max = crate::config::MAX_CACHE_TTL_SECS;
            let (_, settled) = slider(ui, 280.0, 0..=max, &mut self.app.config.cache_ttl_secs, "s");
            edits.changed |= settled;
        });
        note(
            ui,
            "Checking the same unchanged item again within this time shows the last result \
             instead of asking the trade site. 0 always asks. Crafting changes the item, so a \
             crafted item is always searched again.",
        );
        ui.add_space(8.0);
        let implicits = &mut self.app.config.implicits_off_by_default;
        if toggle(ui, implicits, "Leave implicit mods unlit at first").changed() {
            edits.changed = true;
            edits.reseed = true;
        }
    }

    fn keys_page(&mut self, ui: &mut Ui, edits: &mut Edits) {
        ui.add_space(5.0);
        note(
            ui,
            "Click a hotkey, then press the new combination. Esc cancels.",
        );
        ui.add_space(4.0);
        let rows = [
            (
                HotkeySlot::Quick,
                "Price check",
                &self.app.config.hotkey_quick,
            ),
            (
                HotkeySlot::Close,
                "Close the popup",
                &self.app.config.hotkey_close,
            ),
            (
                HotkeySlot::Settings,
                "Open settings",
                &self.app.config.hotkey_settings,
            ),
            (
                HotkeySlot::Macro,
                "Hideout macro",
                &self.app.config.hotkey_macro,
            ),
            (
                HotkeySlot::Macro2,
                "Exit macro",
                &self.app.config.hotkey_macro2,
            ),
        ];
        let mut next = self.app.recording_hotkey;
        for (slot, label, current) in rows {
            let recording = self.app.recording_hotkey == Some(slot);
            setting(ui, label, "", |ui| {
                if hotkey_plate(ui, current, recording) {
                    // Clicking the active row cancels, else (re)starts recording.
                    next = (!recording).then_some(slot);
                }
            });
        }
        self.app.recording_hotkey = next;

        ui.add_space(4.0);
        heading(ui, "What the macros type");
        // Live: pump reads the command on press.
        edits.changed |= macro_row(
            ui,
            "Hideout macro",
            "/hideout",
            &mut self.app.config.f5_command,
        );
        edits.changed |= macro_row(
            ui,
            "Exit macro",
            "/exit",
            &mut self.app.config.macro2_command,
        );
        ui.add_space(10.0);
        let focus = &mut self.app.config.require_poe2_focus;
        if toggle(ui, focus, "Only listen while Path of Exile 2 has focus").changed() {
            edits.changed = true;
            self.app.hotkeys.apply_config(&self.app.config);
        }
    }

    fn look_page(&mut self, ui: &mut Ui, edits: &mut Edits) {
        let presets = presets(DEFAULT_PRESET);
        let gap = 8.0;
        let count = presets.len() as f32;
        let width = (ui.available_width() - gap * (count - 1.0)) / count;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::hover());
        for (i, preset) in presets.into_iter().enumerate() {
            let min = pos2(rect.left() + i as f32 * (width + gap), rect.top() + 2.0);
            let card = Rect::from_min_size(min, vec2(width, 60.0));
            if preset_card(ui, card, preset.name, &preset.theme, &self.app.config.theme) {
                self.app.config.theme = preset.theme;
                edits.changed = true;
            }
        }
        // 30% floor so the popup can't vanish.
        setting(ui, "Opacity", "", |ui| {
            let mut pct = (self.app.config.theme.opacity.clamp(0.0, 1.0) * 100.0).round() as u32;
            let (moved, settled) = slider(ui, 280.0, 30..=100, &mut pct, "%");
            if moved {
                self.app.config.theme.opacity = pct as f32 / 100.0;
            }
            edits.changed |= settled;
        });
        setting(ui, "Popup position", "", |ui| {
            let options = owned(POSITION_MODES);
            let mode = &mut self.app.config.position_mode;
            edits.changed |= segments(ui, "position", &options, mode, no_hints);
            if self.app.config.position_mode == "fixed" {
                ui.add_space(8.0);
                for (axis, value) in [
                    ("y ", &mut self.app.config.fixed_y),
                    ("x ", &mut self.app.config.fixed_x),
                ] {
                    let drag = egui::DragValue::new(value).speed(2).prefix(axis);
                    let resp = ui.add(drag);
                    edits.changed |= resp.changed();
                    tip(ui, &resp, "Drag any empty part of the popup to set it.");
                }
            }
        });
        self.colour_picker(ui, edits);
    }

    fn colour_picker(&mut self, ui: &mut Ui, edits: &mut Edits) {
        let theme = &mut self.app.config.theme;
        let slots: [(&str, &mut String); 6] = [
            ("Accent and price", &mut theme.accent_gold),
            ("Mod text", &mut theme.affix_blue),
            ("Online dot", &mut theme.online_dot),
            ("Card background", &mut theme.header_bg),
            ("Popup background", &mut theme.overlay_fill),
            ("Popup border", &mut theme.overlay_stroke),
        ];
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 276.0), Sense::hover());
        for (i, (name, hex)) in slots.iter().enumerate() {
            let min = pos2(rect.left(), rect.top() + 8.0 + i as f32 * 30.0);
            let cell = Rect::from_min_size(min, vec2(196.0, 28.0));
            let resp = ui.interact(cell, ui.id().with(name), Sense::click());
            if resp.clicked() {
                self.app.looks.tooltip.picked_colour = i;
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            let on = self.app.looks.tooltip.picked_colour == i;
            let color = match (on, resp.hovered()) {
                (true, _) => accent_gold(),
                (_, true) => ink(),
                _ => muted(),
            };
            let swatch =
                Rect::from_center_size(pos2(cell.left() + 13.0, cell.center().y), vec2(20.0, 20.0));
            let rim = if on { accent_gold() } else { bronze() };
            let fill = shown(hex).unwrap_or(Color32::GRAY);
            plate(ui.painter(), swatch, 5.0, fill, Stroke::new(1.2_f32, rim));
            let at = row_at(cell, 34.0);
            text(ui.painter(), at, Align::Min, name, body(15.0), color);
        }
        let side = Rect::from_min_max(pos2(rect.left() + 220.0, rect.top() + 6.0), rect.max);
        let mut side = ui.new_child(UiBuilder::new().max_rect(side));
        side.spacing_mut().slider_width = 190.0;
        side.spacing_mut().item_spacing = vec2(6.0, 4.0);
        let picked = self.app.looks.tooltip.picked_colour.min(slots.len() - 1);
        let hex = &mut *slots[picked].1;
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
        let pending_id = egui::Id::new("settings-colour-save-pending");
        let pending = moved || ui.data(|d| d.get_temp::<bool>(pending_id).unwrap_or(false));
        let held = ui.input(|i| i.pointer.any_down());
        edits.changed |= pending && !held;
        ui.data_mut(|d| d.insert_temp(pending_id, pending && held));
    }

    fn system_page(&mut self, ui: &mut Ui, edits: &mut Edits) {
        setting(ui, "Log level", "after a restart", |ui| {
            let options = owned(LOG_LEVELS);
            if segments(
                ui,
                "log",
                &options,
                &mut self.app.config.log_level,
                no_hints,
            ) {
                edits.changed = true;
                edits.restart = true;
            }
        });
        ui.add_space(4.0);
        let perf = toggle(
            ui,
            &mut self.app.config.perf_metrics,
            "Log performance metrics",
        );
        tip(
            ui,
            &perf,
            "Writes frame rate, slowest frame and resize count to the `perf` log once a \
             second. For tracking down lag; leave it off otherwise.",
        );
        edits.changed |= perf.changed();
        ui.add_space(8.0);
        setting(ui, "Version", "", |ui| {
            ui.label(env!("CARGO_PKG_VERSION"));
        });
        setting(ui, "Config file", "", |ui| {
            ui.label(Config::path().display().to_string());
        });
        note(
            ui,
            "You can also edit the file by hand while Kingsmerchant runs. Colours are #rrggbb.",
        );
    }
}

fn owned(options: &[(&str, &'static str)]) -> Vec<(String, &'static str)> {
    options
        .iter()
        .map(|(id, label)| ((*id).to_string(), *label))
        .collect()
}

fn setting(ui: &mut Ui, name: &str, aside: &str, add: impl FnOnce(&mut Ui)) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let at = row_at(rect, 0.0);
    let end = text(ui.painter(), at, Align::Min, name, body(15.5), ink()).right();
    let at = pos2(end + 8.0, at.y);
    text(ui.painter(), at, Align::Min, aside, body(13.5), muted());
    let layout = egui::Layout::right_to_left(Align::Center);
    let mut side = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
    add(&mut side);
}

fn macro_row(ui: &mut Ui, name: &str, default: &str, command: &mut Option<String>) -> bool {
    let mut changed = false;
    setting(ui, name, "", |ui| {
        if let Some(cmd) = command {
            let field = Field {
                hint: "command",
                align: Align::Min,
                password: false,
            };
            changed |= field.sized(ui, 200.0, name, cmd).changed();
        }
        let mut enabled = command.is_some();
        if toggle(ui, &mut enabled, "").changed() {
            *command = enabled.then(|| default.to_string());
            changed = true;
        }
    });
    changed
}

/// Capture happens in the overlay's keyboard handler; this only reports the click.
fn hotkey_plate(ui: &mut Ui, current: &str, recording: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(170.0, 26.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let gold = accent_gold();
    let (words, fill, line, color) = match (recording, resp.hovered()) {
        (true, _) => (
            "Press keys\u{2026}",
            mix(header_bg(), gold, 0.3),
            gold,
            gold,
        ),
        (_, true) => (current, mix(header_bg(), gold, 0.14), gold, ink()),
        _ => (current, header_bg(), bronze(), ink()),
    };
    if recording {
        glow(
            ui.painter(),
            rect.center(),
            vec2(120.0, 26.0),
            gold.gamma_multiply(0.3),
        );
    }
    let edge = Stroke::new(1.0_f32, line);
    plate(ui.painter(), rect.shrink(0.5), 5.0, fill, edge);
    let at = pos2(rect.center().x, rect.center().y + 5.0);
    text(ui.painter(), at, Align::Center, words, body(15.0), color);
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
    let resp = ui.interact(rect, ui.id().with(name), Sense::click());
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
        (true, _) => accent_gold(),
        (_, true) => ink(),
        _ => mix(hue(&preset.overlay_stroke), ground(), 0.2),
    };
    let painter = ui.painter();
    let fill = hue(&preset.overlay_fill);
    plate(painter, rect, 7.0, fill, Stroke::new(1.2_f32, rim));
    let clip = painter.with_clip_rect(rect.shrink(2.0));
    let heart = pos2(rect.center().x, rect.top() + 18.0);
    let bed = mix(hue(&preset.header_bg), hue(&preset.accent_gold), 0.18);
    glow(&clip, heart, vec2(rect.width() * 0.55, 26.0), bed);
    for (dx, hex) in [
        (-18.0, &preset.affix_blue),
        (0.0, &preset.accent_gold),
        (18.0, &preset.online_dot),
    ] {
        let r = if dx == 0.0 { 7.0 } else { 4.5 };
        diamond(painter, heart + vec2(dx, 2.0), r, hue(hex), Stroke::NONE);
    }
    let at = pos2(rect.center().x, rect.bottom() - 11.0);
    let tone = mix(
        Color32::from_rgb(0xe4, 0xdf, 0xd5),
        hue(&preset.accent_gold),
        0.3,
    );
    text(painter, at, Align::Center, name, caps(14.5), tone);
    resp.clicked()
}

fn session_status(ui: &mut Ui, status: &SessionCheck, has_session: bool) {
    let (icon, color, hint) = match status {
        SessionCheck::Idle if !has_session => return,
        // A stored session is not a verified one until it actually validates.
        SessionCheck::Idle => (
            ph::CHECK_CIRCLE,
            muted(),
            "Session set. It is checked automatically.".to_string(),
        ),
        SessionCheck::Checking => (
            ph::HOURGLASS,
            accent_gold(),
            "Checking the session\u{2026}".to_string(),
        ),
        SessionCheck::Valid(Some(name)) => {
            (ph::CHECK_CIRCLE, online_dot(), format!("Valid: {name}"))
        }
        SessionCheck::Valid(None) => (ph::CHECK_CIRCLE, online_dot(), "Valid".to_string()),
        SessionCheck::Invalid => (
            ph::X_CIRCLE,
            DANGER,
            "Invalid or expired. Paste your POESESSID again.".to_string(),
        ),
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
    let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 24.0), Sense::hover());
    let at = pos2(rect.center().x, rect.center().y + 6.0);
    text(ui.painter(), at, Align::Center, icon, body(17.0), color);
    tip(ui, &resp, &hint);
}
