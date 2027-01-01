//! The settings surface. Edits persist on change; startup-only fields say so.

use egui::ecolor::Hsva;
use egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Rect, Sense, Stroke, Ui};
use egui_phosphor::regular as ph;

use super::Screens;
use super::SURFACE_ROUNDING;
use crate::asking::{MEDIAN_SIZES, PRICINGS};
use crate::config::{Config, ThemeConfig, MAX_CACHE_TTL_SECS};
use crate::looks::common::colors::{parse_hex, presets, to_hex};
use crate::looks::common::tips;
use crate::looks::common::updates::update_link;
use crate::looks::common::{
    copy_session_id, session_help, EXPERIMENTAL, READ_REWARDS, SESSION_REFUSED,
};
use crate::looks::LOOK_TIP;
use crate::model::SessionCheck;
use crate::HotkeySlot;

use super::kit::{
    self, body, line, numerals, paragraph, put, strong, write, Explain, Field, Tone, PAD, RADIUS,
};
use super::theme::{self, active, mix, Theme, BAD, WARN};

const DEFAULT_PRESET: &str = "Default Gold";
const RESTART_NOTE: &str = "Realm and log level apply after a restart.";

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum SettingsTab {
    #[default]
    Trade,
    Prices,
    Keys,
    Look,
    Advanced,
}

const TABS: [(SettingsTab, &str); 5] = [
    (SettingsTab::Trade, "Trade"),
    (SettingsTab::Prices, "Prices"),
    (SettingsTab::Keys, "Keys"),
    (SettingsTab::Look, "Colours"),
    (SettingsTab::Advanced, "Advanced"),
];

const REALMS: [(&str, &str); 3] = [("pc", "PC"), ("sony", "PlayStation"), ("xbox", "Xbox")];

const TRADE_STATUSES: [(&str, &str); 4] = [
    ("securable", "Instant buyout"),
    ("online", "In person"),
    ("available", "Both"),
    ("any", "Any"),
];

const POSITION_MODES: [(&str, &str); 2] = [("center", "Centered"), ("fixed", "Fixed")];

const UNFOLD_ABOUT: &str =
    "Which section is already open under the price when you check a new item.";

const UNFOLD: [(&str, &str, &str); 4] = [
    ("listings", "Listings", "Open with the listings unfolded"),
    ("filters", "Filters", "Open with the filters unfolded"),
    ("item", "Item", "Open with the item unfolded"),
    (
        "price",
        "Price only",
        "The smallest popup, everything else is a click away",
    ),
];

/// `auto` = error in release, debug in dev; the rest map to tracing levels.
const LOG_LEVELS: [(&str, &str); 7] = [
    ("auto", "Auto"),
    ("off", "Off"),
    ("error", "Error"),
    ("warn", "Warn"),
    ("info", "Info"),
    ("debug", "Debug"),
    ("trace", "Trace"),
];

const COLOURS: [(&str, &str); 6] = [
    (
        "Price",
        "The block behind the big price, and the line that marks it among the listing tiles.",
    ),
    (
        "Mod text",
        "The text of ordinary mods; crafted and other special mods keep the game's colours.",
    ),
    (
        "Online seller",
        "The mark that shows a seller is online, on the price tiles and in the listings.",
    ),
    (
        "Price plate",
        "The background behind the price and the top tabs; text boxes and tooltips take their \
         shade from it.",
    ),
    (
        "Popup background",
        "The background under the price, behind the listings, filters and these settings.",
    ),
    (
        "Popup border",
        "The thin line around the popup, between its sections and around these tooltips.",
    ),
];

const TAB_H: f32 = 40.0;
const BODY_H: f32 = 330.0;
const LABEL_W: f32 = 150.0;
const LINE_H: f32 = 34.0;

#[derive(Default)]
struct Edits {
    save: bool,
    requery: bool,
    reseed: bool,
    restart: bool,
}

impl Screens<'_> {
    /// Render the settings surface body. Call [`pump`](Self::pump) first.
    pub(super) fn settings_content(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        theme::set_active(self.theme);
        // Esc closes the settings panel when it has focus (via Wayland).
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.app.settings_close_requested = true;
        }
        let mut edits = Edits::default();
        self.settings_tabs(ui);
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(PAD as i8, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.config_invalid_notice(ui);
                ui.scope(|ui| {
                    ui.set_min_height(BODY_H);
                    match self.app.looks.strip.settings_tab {
                        SettingsTab::Trade => self.trade_tab(ui, &ctx, &mut edits),
                        SettingsTab::Prices => self.prices_tab(ui, &mut edits),
                        SettingsTab::Keys => self.keys_tab(ui, &mut edits),
                        SettingsTab::Look => self.look_tab(ui, &mut edits),
                        SettingsTab::Advanced => self.advanced_tab(ui, &mut edits),
                    }
                });
                self.settings_footer(ui);
            });

        if edits.save {
            self.app
                .save_settings(edits.restart.then_some(RESTART_NOTE));
        }
        // Re-seed re-prices on its own; a plain `requery` keeps the existing filters.
        if edits.reseed {
            self.app.reseed_filters(&ctx);
        } else if edits.requery {
            self.app.rerun_query(&ctx);
        }
    }

    fn settings_tabs(&mut self, ui: &mut Ui) {
        let theme = active();
        kit::row(ui, TAB_H, |ui, rect| {
            ui.painter().rect_filled(
                rect,
                CornerRadius {
                    nw: SURFACE_ROUNDING,
                    ne: SURFACE_ROUNDING,
                    ..CornerRadius::ZERO
                },
                theme.ground,
            );
            let mut x = rect.left();
            for (i, (tab, name)) in TABS.into_iter().enumerate() {
                let picked = self.app.looks.strip.settings_tab == tab;
                let width = line(ui, name, strong(15.5), theme.ink, f32::INFINITY)
                    .size()
                    .x
                    + 2.0 * PAD;
                let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(width, TAB_H));
                x = cell.right();
                let response = ui
                    .interact(cell, ui.scope_id().with(name), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                if picked {
                    let nw = if i == 0 { SURFACE_ROUNDING } else { 0 };
                    ui.painter().rect_filled(
                        cell,
                        CornerRadius {
                            nw,
                            ..CornerRadius::ZERO
                        },
                        theme.overlay_fill.to_opaque(),
                    );
                }
                let (font, ink) = match (picked, response.hovered()) {
                    (true, _) => (strong(15.5), theme.ink),
                    (false, true) => (body(15.5), theme.ground_ink),
                    (false, false) => (body(15.5), theme.ground_dim),
                };
                write(ui, cell.center(), Align2::CENTER_CENTER, name, font, ink);
                if response.clicked() {
                    self.app.looks.strip.settings_tab = tab;
                    self.app.recording_hotkey = None;
                }
            }
            kit::rtl(ui, rect.with_max_x(rect.right() - 8.0), 0.0, |ui| {
                if kit::icon(ui, ph::X, 17.0, theme.ground_dim, true)
                    .tip("Close (Esc)")
                    .clicked()
                {
                    self.app.settings_close_requested = true;
                }
                ui.add_space(8.0);
                let label = self.app.config.look.label();
                if kit::button(ui, &label, Tone::Loud).tip(LOOK_TIP).clicked() {
                    self.app.open_look_picker();
                }
            });
        });
    }

    fn settings_footer(&self, ui: &mut Ui) {
        let theme = active();
        kit::hairline(ui, 8.0, 8.0);
        kit::row(ui, 20.0, |ui, rect| {
            let version = write(
                ui,
                rect.right_center(),
                Align2::RIGHT_CENTER,
                concat!("Kingsmerchant ", env!("APP_VERSION")),
                body(13.5),
                theme.dim,
            );
            // A note only on restart-required change or save failure; plain saves are silent.
            let update = self.app.update_note();
            let (text, ink) = match (&self.app.settings_note, &update) {
                (Some(note), _) => (note.as_str(), WARN),
                (None, Some(update)) => (update.as_str(), theme.ink),
                (None, None) => ("", theme.dim),
            };
            let galley = line(
                ui,
                text,
                body(13.5),
                ink,
                version.left() - rect.left() - 16.0,
            );
            let elided = galley.elided;
            let shown = put(ui, rect.left_center(), Align2::LEFT_CENTER, galley);
            if self.app.settings_note.is_none() && update.is_some() {
                update_link(ui, shown).tip(tips::GET_UPDATE);
            } else if elided {
                ui.interact(shown, ui.scope_id().with("note"), Sense::hover())
                    .tip(text);
            }
        });
    }

    fn config_invalid_notice(&mut self, ui: &mut Ui) {
        let Some(error) = self.app.config_file.invalid().map(str::to_owned) else {
            return;
        };
        let theme = active();
        paragraph(
            ui,
            "config.json is invalid, so changes here aren't being saved. Fix the file, or \
             overwrite it with the current settings.",
            14.5,
            WARN,
        );
        paragraph(ui, &error, 13.5, theme.dim);
        ui.add_space(6.0);
        if kit::button(ui, "Overwrite config.json", Tone::Plain)
            .tip("The invalid file is backed up first")
            .clicked()
        {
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
        kit::hairline(ui, 10.0, 8.0);
    }

    fn trade_tab(&mut self, ui: &mut Ui, ctx: &egui::Context, edits: &mut Edits) {
        let theme = active();
        if self.app.leagues.is_empty() {
            explained(ui, "League", tips::LEAGUE, |ui| {
                note(ui, &self.app.config.league);
            });
        } else {
            let rows = self.app.leagues.len().div_ceil(2) as f32;
            kit::row(ui, rows * 28.0 + 6.0, |ui, rect| {
                let head = rect.with_max_y(rect.top() + 26.0);
                caption(ui, head, "League");
                name_tip(
                    ui,
                    head.with_max_x(rect.left() + LABEL_W - 10.0),
                    "League",
                    tips::LEAGUE,
                );
                let area = rect.with_min_x(rect.left() + LABEL_W - 10.0);
                kit::region(ui, area, egui::Layout::top_down(Align::Min), |ui| {
                    if super::league_choices(ui, &mut self.app.config.league, &self.app.leagues) {
                        // An explicit pick pins the league (stops auto-resolve).
                        self.app.config.league_pinned = true;
                        self.app.client.set_league(self.app.config.league.clone());
                        edits.save = true;
                        edits.requery = true;
                    }
                });
            });
        }

        explained(ui, "Realm", tips::REALM, |ui| {
            let mut realm = self.app.config.realm.clone().unwrap_or_else(|| "pc".into());
            let options = REALMS.map(|(id, l)| (id.to_string(), l, ""));
            if kit::choices(ui, &mut realm, options) {
                self.app.config.realm = (realm != "pc").then_some(realm);
                edits.save = true;
                edits.restart = true;
            }
            note(ui, "applies after a restart");
        });

        explained(ui, "Listings", tips::SELLERS, |ui| {
            let options = TRADE_STATUSES.map(|(id, l)| (id.to_string(), l, tips::sellers(id)));
            if kit::choices(ui, &mut self.app.config.trade_status, options) {
                edits.save = true;
                edits.requery = true;
            }
        });

        kit::hairline(ui, 6.0, 6.0);
        self.session_row(ui, ctx, edits);
        paragraph(ui, &session_help(), 13.5, theme.dim);
        kit::hairline(ui, 10.0, 6.0);

        let mut impersonate_changed = false;
        explained(ui, "Cloudflare", tips::CLOUDFLARE, |ui| {
            impersonate_changed = kit::tick(
                ui,
                &mut self.app.config.impersonate,
                "Impersonate Chrome to pass the bot check",
            )
            .tip(tips::CLOUDFLARE)
            .changed();
        });
        if self.app.config.impersonate {
            explained(ui, "cf_clearance", tips::CLEARANCE, |ui| {
                let mut cf = self.app.config.cf_clearance.clone().unwrap_or_default();
                if secret("cf_clearance cookie value", true)
                    .show(ui, &mut cf)
                    .changed()
                {
                    let trimmed = cf.trim().to_string();
                    self.app.config.cf_clearance = (!trimmed.is_empty()).then_some(trimmed);
                    impersonate_changed = true;
                }
            });
            paragraph(
                ui,
                "From the same cookie list. It is bound to your IP and browser and expires \
                 within hours, so it needs pasting again now and then.",
                13.5,
                theme.dim,
            );
        }
        if impersonate_changed {
            edits.save = true;
            self.app.push_impersonate_settings();
        }
    }

    fn session_row(&mut self, ui: &mut Ui, ctx: &egui::Context, edits: &mut Edits) {
        let theme = active();
        explained(ui, "POESESSID", tips::SESSION, |ui| {
            let mut sid = self.app.config.poesessid.clone().unwrap_or_default();
            let show_id = egui::Id::unique("show-poesessid");
            let mut show = ui.data_mut(|d| d.get_temp::<bool>(show_id).unwrap_or(false));
            let field = secret("trade site session cookie", !show).show(ui, &mut sid);
            let mut edited = field.changed();
            let (eye, eye_tip) = if show {
                (ph::EYE_SLASH, "Hide")
            } else {
                (ph::EYE, "Show")
            };
            if kit::icon(ui, eye, 17.0, theme.dim, true)
                .tip(eye_tip)
                .clicked()
            {
                show = !show;
                ui.data_mut(|d| d.insert_temp(show_id, show));
            }
            if kit::icon(ui, ph::COPY, 17.0, theme.dim, true)
                .tip("Copy to clipboard")
                .clicked()
            {
                copy_session_id(&sid);
            }
            let mut paste = kit::icon(ui, ph::CLIPBOARD, 17.0, theme.dim, true)
                .tip("Paste from clipboard")
                .clicked();
            session_status(
                ui,
                &self.app.session_status,
                self.app.config.poesessid.is_some(),
            );
            // egui 0.29 has no built-in TextEdit context menu, so provide one.
            field.context_menu(|ui| {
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
                edits.save = true;
            }
            if paste {
                self.app.paste_session_id(ctx);
            }
        });
    }

    fn prices_tab(&mut self, ui: &mut Ui, edits: &mut Edits) {
        let theme = active();
        explained(ui, "Popup opens with", UNFOLD_ABOUT, |ui| {
            if self.app.config.unfold.is_empty() {
                self.app.config.unfold = "listings".to_string();
            }
            let options = UNFOLD.map(|(id, l, tip)| (id.to_string(), l, tip));
            edits.save |= kit::choices(ui, &mut self.app.config.unfold, options);
        });
        kit::hairline(ui, 6.0, 6.0);

        explained(ui, "Roll tolerance", tips::TOLERANCE, |ui| {
            let mut tolerance = 100u32.saturating_sub(self.app.config.filter_min_percent) as f32;
            let response = kit::slider(ui, 240.0, &mut tolerance, 0.0..=20.0, kit::plain_track);
            self.app.config.filter_min_percent = 100 - (tolerance.round() as u32).min(100);
            note(ui, &format!("{}%", tolerance.round()));
            // Commit only when adjusting finishes, so a drag fires one query.
            if settled(&response) {
                edits.save = true;
                edits.reseed = true;
            }
        });
        paragraph(
            ui,
            "How far below your item's rolls a listing may be. 0% asks for the exact roll or \
             better; higher also finds slightly worse copies. Applies to the item on screen.",
            13.5,
            theme.dim,
        );
        ui.add_space(8.0);

        explained(ui, "Price estimate", tips::PRICING, |ui| {
            let options = PRICINGS
                .iter()
                .map(|(id, l)| (id.to_string(), l, tips::pricing(id)));
            edits.save |= kit::choices(ui, &mut self.app.config.pricing, options);
        });
        if self.app.config.pricing == "median" {
            explained(ui, "Median of", tips::MEDIAN, |ui| {
                let mut size = self.app.config.median_size.to_string();
                let options = MEDIAN_SIZES
                    .iter()
                    .map(|(id, l)| (id.to_string(), l, tips::median_size(id)));
                if kit::choices(ui, &mut size, options) {
                    self.app.config.median_size = size.parse().unwrap_or_default();
                    edits.save = true;
                }
            });
        }
        let help = self.app.config.pricing_help();
        paragraph(ui, help, 13.5, theme.dim);
        ui.add_space(8.0);

        explained(ui, "Reuse a price for", tips::REUSE, |ui| {
            let mut ttl = self.app.config.cache_ttl_secs as f32;
            let max = MAX_CACHE_TTL_SECS as f32;
            let response = kit::slider(ui, 240.0, &mut ttl, 0.0..=max, kit::plain_track);
            self.app.config.cache_ttl_secs = ttl.round() as u32;
            note(ui, &format!("{} s", ttl.round()));
            // Persist only when the adjustment settles, like the other sliders.
            edits.save |= settled(&response);
        });
        paragraph(
            ui,
            "Copying the same unchanged item again within this time shows the last result \
             instead of searching again. A crafted item always searches again.",
            13.5,
            theme.dim,
        );
        ui.add_space(8.0);

        explained(ui, "Implicit mods", tips::IMPLICITS, |ui| {
            if kit::tick(
                ui,
                &mut self.app.config.implicits_off_by_default,
                "Leave them out of the search until ticked",
            )
            .changed()
            {
                edits.save = true;
                edits.reseed = true;
            }
        });
    }

    fn keys_tab(&mut self, ui: &mut Ui, edits: &mut Edits) {
        let theme = active();
        paragraph(
            ui,
            "Click a key, then press the new combination. Esc cancels.",
            14.0,
            theme.dim,
        );
        ui.add_space(8.0);
        let c = &self.app.config;
        let rows = [
            (HotkeySlot::Quick, "Price check", c.hotkey_quick.clone()),
            (HotkeySlot::Close, "Close popup", c.hotkey_close.clone()),
            (
                HotkeySlot::Settings,
                "Open settings",
                c.hotkey_settings.clone(),
            ),
            (HotkeySlot::Macro, "Hideout macro", c.hotkey_macro.clone()),
            (HotkeySlot::Macro2, "Exit macro", c.hotkey_macro2.clone()),
        ];
        for (slot, name, current) in rows {
            explained(ui, name, tips::hotkey(slot), |ui| {
                let recording = self.app.recording_hotkey == Some(slot);
                if hotkey_button(ui, &current, recording) {
                    // Toggle: clicking the active row cancels, else (re)starts recording.
                    self.app.recording_hotkey = if recording { None } else { Some(slot) };
                }
                let (command, default) = match slot {
                    HotkeySlot::Macro => (&mut self.app.config.f5_command, "/hideout"),
                    HotkeySlot::Macro2 => (&mut self.app.config.macro2_command, "/exit"),
                    _ => return,
                };
                ui.add_space(8.0);
                let mut enabled = command.is_some();
                if kit::tick(ui, &mut enabled, "types")
                    .tip(tips::MACRO)
                    .changed()
                {
                    *command = enabled.then(|| default.to_string());
                    edits.save = true;
                }
                if let Some(command) = command {
                    let field = Field {
                        hint: default,
                        width: 170.0,
                        align: Align::Min,
                        password: false,
                    };
                    edits.save |= field.show(ui, command).tip(tips::MACRO).changed();
                }
            });
        }
        kit::hairline(ui, 6.0, 6.0);
        explained(ui, "Listen", tips::FOCUS, |ui| {
            if kit::tick(
                ui,
                &mut self.app.config.require_poe2_focus,
                "Only while POE2 is the focused window",
            )
            .changed()
            {
                edits.save = true;
                self.app.hotkeys.apply_config(&self.app.config);
            }
        });
        explained(ui, "Keyboard", tips::DIRECT_KEYS, |ui| {
            edits.save |= self.app.direct_keys(|on| {
                kit::tick(ui, on, "Read it directly");
            });
        });
    }

    fn look_tab(&mut self, ui: &mut Ui, edits: &mut Edits) {
        sample(ui);
        ui.add_space(12.0);

        kit::row(ui, 40.0, |ui, rect| {
            let presets = presets(DEFAULT_PRESET);
            let gap = 8.0;
            let n = presets.len() as f32;
            let width = (rect.width() - gap * (n - 1.0)) / n;
            for (i, preset) in presets.into_iter().enumerate() {
                let left = rect.left() + i as f32 * (width + gap);
                let cell = Rect::from_min_size(pos2(left, rect.top()), vec2(width, rect.height()));
                if preset_card(ui, cell, preset.name, &preset.theme, &self.app.config.theme) {
                    self.app.config.theme = preset.theme;
                    self.app.looks.strip.swatch = None;
                    edits.save = true;
                }
            }
        });
        ui.add_space(8.0);
        self.colour_editor(ui, edits);
        kit::hairline(ui, 8.0, 6.0);

        // 30% floor so the popup can't vanish.
        explained(ui, "Opacity", tips::OPACITY, |ui| {
            let mut pct = (self.app.config.theme.opacity.clamp(0.0, 1.0) * 100.0).round();
            let response = kit::slider(ui, 240.0, &mut pct, 30.0..=100.0, kit::plain_track);
            self.app.config.theme.opacity = pct.round() / 100.0;
            note(ui, &format!("{}%", pct.round()));
            edits.save |= settled(&response);
        });
        explained(ui, "Popup position", tips::POSITION, |ui| {
            let options = POSITION_MODES.map(|(id, l)| (id.to_string(), l, tips::position(id)));
            edits.save |= kit::choices(ui, &mut self.app.config.position_mode, options);
            if self.app.config.position_mode == "fixed" {
                ui.add_space(6.0);
                let theme = active();
                let widgets = &mut ui.visuals_mut().widgets;
                for state in [
                    &mut widgets.inactive,
                    &mut widgets.hovered,
                    &mut widgets.active,
                ] {
                    state.weak_bg_fill = theme.well;
                    state.fg_stroke.color = theme.ground_ink;
                }
                for (axis, value) in [
                    ("x", &mut self.app.config.fixed_x),
                    ("y", &mut self.app.config.fixed_y),
                ] {
                    note(ui, axis).tip(tips::FIXED);
                    let drag = egui::DragValue::new(value).speed(2);
                    edits.save |= ui.add(drag).tip(tips::FIXED).changed();
                }
                note(ui, "or drag the popup");
            }
        });
    }

    fn colour_editor(&mut self, ui: &mut Ui, edits: &mut Edits) {
        let theme = active();
        let selected = self.app.looks.strip.swatch.map_or(0, |(i, _)| i);
        let config = &mut self.app.config.theme;
        let mut slots: [&mut String; 6] = [
            &mut config.accent_gold,
            &mut config.affix_blue,
            &mut config.online_dot,
            &mut config.header_bg,
            &mut config.overlay_fill,
            &mut config.overlay_stroke,
        ];
        let mut picked = selected;
        let mut touched = false;
        kit::row(ui, 84.0, |ui, rect| {
            for (i, (name, about)) in COLOURS.into_iter().enumerate() {
                let cell = Rect::from_min_size(
                    rect.min + vec2((i % 2) as f32 * 150.0, (i / 2) as f32 * 28.0),
                    vec2(146.0, 26.0),
                );
                let response = ui
                    .interact(cell, ui.scope_id().with(("colour", i)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .tip(about);
                if i == selected || response.hovered() {
                    ui.painter()
                        .rect_filled(cell, RADIUS, theme.key(response.hovered()));
                }
                let dab = Rect::from_center_size(
                    pos2(cell.left() + 15.0, cell.center().y),
                    vec2(16.0, 16.0),
                );
                ui.painter().rect(
                    dab,
                    3.0,
                    parse_hex(slots[i]).unwrap_or(Color32::GRAY),
                    Stroke::new(1.0_f32, theme.faint),
                    egui::StrokeKind::Middle,
                );
                let font = if i == selected {
                    strong(14.0)
                } else {
                    body(14.0)
                };
                let label = line(ui, name, font, theme.ink, 112.0);
                put(
                    ui,
                    pos2(cell.left() + 30.0, cell.center().y),
                    Align2::LEFT_CENTER,
                    label,
                );
                if response.clicked() {
                    picked = i;
                }
            }

            let hex = &mut *slots[selected];
            let current = parse_hex(hex).unwrap_or(Color32::GRAY);
            let mut hsv = match self.app.looks.strip.swatch {
                Some((_, hsv)) if hsv_color(hsv) == current => hsv,
                _ => {
                    let c = Hsva::from(current);
                    [c.h, c.s, c.v]
                }
            };
            let right = rect.with_min_x(rect.left() + 318.0);
            let width = right.width() - 76.0;
            let mut moved = false;
            for (i, name) in ["Hue", "Saturation", "Brightness"].into_iter().enumerate() {
                let area = Rect::from_min_size(
                    right.min + vec2(0.0, i as f32 * 28.0 + 1.0),
                    vec2(right.width(), 24.0),
                );
                caption_dim(ui, area, name);
                let words = area.with_max_x(area.left() + 76.0);
                ui.interact(words, egui::Id::unique(("shade", i)), Sense::hover())
                    .tip(tips::SHADES[i]);
                kit::ltr(ui, area.with_min_x(area.left() + 76.0), 0.0, |ui| {
                    let base = hsv;
                    let mut value = hsv[i];
                    let response = kit::slider(ui, width, &mut value, 0.0..=1.0, |ui, track, _| {
                        gradient(ui, track, |t| {
                            let mut c = base;
                            c[i] = t;
                            if i == 0 {
                                c = [t, 0.85, 0.95];
                            }
                            hsv_color(c)
                        });
                    });
                    if response.changed() {
                        hsv[i] = value;
                        moved = true;
                    }
                });
            }
            if moved {
                *hex = to_hex(hsv_color(hsv));
                touched = true;
            }
            self.app.looks.strip.swatch = Some((picked, hsv));
        });
        if picked != selected {
            self.app.looks.strip.swatch = None;
            let current = parse_hex(slots[picked]).unwrap_or(Color32::GRAY);
            let c = Hsva::from(current);
            self.app.looks.strip.swatch = Some((picked, [c.h, c.s, c.v]));
        }
        // A drag changes the colour every frame; save once on release.
        let pending_id = egui::Id::unique("settings-colour-save-pending");
        let pending = touched || ui.data(|d| d.get_temp::<bool>(pending_id).unwrap_or(false));
        let held = ui.input(|i| i.pointer.any_down());
        edits.save |= pending && !held;
        ui.data_mut(|d| d.insert_temp(pending_id, pending && held));
    }

    fn advanced_tab(&mut self, ui: &mut Ui, edits: &mut Edits) {
        let theme = active();
        explained(ui, "Log level", tips::LOG_LEVEL, |ui| {
            let options = LOG_LEVELS.map(|(id, l)| (id.to_string(), l, tips::log_level(id)));
            if kit::choices(ui, &mut self.app.config.log_level, options) {
                edits.save = true;
                edits.restart = true;
            }
        });
        paragraph(ui, "Applies after a restart.", 13.5, theme.dim);
        ui.add_space(8.0);
        explained(ui, "Updates", tips::UPDATES, |ui| {
            let check = &mut self.app.config.update_check;
            edits.save |= kit::tick(ui, check, "Look for new versions once a day").changed();
        });
        explained(ui, "Performance", tips::PERF, |ui| {
            edits.save |= kit::tick(
                ui,
                &mut self.app.config.perf_metrics,
                "Log frame rate and resizes every second",
            )
            .changed();
        });
        paragraph(
            ui,
            "For tracking down lag. Leave it off for normal play.",
            13.5,
            theme.dim,
        );
        kit::hairline(ui, 12.0, 10.0);
        paragraph(ui, EXPERIMENTAL, 15.0, theme.ink);
        explained(ui, "Rewards", tips::READ_REWARDS, |ui| {
            edits.save |= self.app.read_rewards(|on| {
                kit::tick(ui, on, READ_REWARDS);
            });
        });
        paragraph(ui, &self.app.read_rewards_note(), 13.5, theme.dim);
        kit::hairline(ui, 12.0, 10.0);
        paragraph(
            ui,
            "Everything here lives in one file you can also edit by hand, colours as #rrggbb:",
            14.0,
            theme.dim,
        );
        ui.add_space(4.0);
        paragraph(ui, &Config::path().display().to_string(), 14.0, theme.ink)
            .tip(tips::CONFIG_FILE);
    }
}

fn settled(response: &egui::Response) -> bool {
    response.drag_stopped() || (response.changed() && !response.dragged())
}

fn hsv_color([h, s, v]: [f32; 3]) -> Color32 {
    Hsva::new(h, s, v, 1.0).into()
}

fn secret(hint: &str, password: bool) -> Field<'_> {
    Field {
        hint,
        width: 240.0,
        align: Align::Min,
        password,
    }
}

fn session_status(ui: &mut Ui, status: &SessionCheck, has_session: bool) {
    let theme = active();
    let (glyph, color, text) = match status {
        SessionCheck::Idle if !has_session => return,
        SessionCheck::Idle => (
            ph::CHECK_CIRCLE,
            theme.dim,
            "Set, it will be checked by itself".to_string(),
        ),
        SessionCheck::Checking => (ph::HOURGLASS, theme.dim, "Checking".to_string()),
        SessionCheck::Valid(account) => (
            ph::CHECK_CIRCLE,
            theme.online_dot,
            account
                .as_ref()
                .map_or_else(|| "Valid".to_string(), |name| format!("Valid, {name}")),
        ),
        SessionCheck::Invalid => (ph::X_CIRCLE, BAD, SESSION_REFUSED.to_string()),
        SessionCheck::Malformed => (
            ph::X_CIRCLE,
            BAD,
            "Not a POESESSID (it is 32 hex characters). Paste only the cookie value: no \
             \"POESESSID=\" prefix, quotes or spaces"
                .to_string(),
        ),
        SessionCheck::Unknown => (
            ph::WARNING,
            WARN,
            "Couldn't verify it (network), it may still be fine".to_string(),
        ),
    };
    let mark = kit::icon(ui, glyph, 17.0, color, false).tip(&text);
    let room = (ui.max_rect().right() - mark.rect.right()).max(0.0);
    let short = text.split([',', '(']).next().unwrap_or(&text).trim();
    let galley = line(ui, short, body(13.5), color, room);
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    put(ui, rect.min, Align2::LEFT_TOP, galley);
}

fn caption(ui: &Ui, rect: Rect, text: &str) {
    write(
        ui,
        rect.left_center(),
        Align2::LEFT_CENTER,
        text,
        body(14.5),
        active().ink,
    );
}

fn caption_dim(ui: &Ui, rect: Rect, text: &str) {
    write(
        ui,
        rect.left_center(),
        Align2::LEFT_CENTER,
        text,
        body(13.5),
        active().dim,
    );
}

fn note(ui: &mut Ui, text: &str) -> egui::Response {
    let galley = line(ui, text, body(13.5), active().dim, f32::INFINITY);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
    put(ui, rect.min, Align2::LEFT_TOP, galley);
    response
}

fn name_tip(ui: &Ui, words: Rect, label: &str, text: &str) {
    ui.interact(words, egui::Id::unique(("about", label)), Sense::hover())
        .tip(text);
}

fn explained(ui: &mut Ui, label: &str, text: &str, add: impl FnOnce(&mut Ui)) {
    kit::row(ui, LINE_H, |ui, rect| {
        caption(ui, rect, label);
        name_tip(ui, rect.with_max_x(rect.left() + LABEL_W), label, text);
        kit::ltr(ui, rect.with_min_x(rect.left() + LABEL_W), 8.0, add);
    });
}

fn hotkey_button(ui: &mut Ui, current: &str, recording: bool) -> bool {
    let theme = active();
    let (rect, response) = ui.allocate_exact_size(vec2(140.0, 26.0), Sense::click());
    let (fill, ink, text) = if recording {
        (theme.ink, theme.on_picked, "Press keys")
    } else {
        (theme.key(response.hovered()), theme.ink, current)
    };
    ui.painter().rect_filled(rect, RADIUS, fill);
    let galley = line(ui, text, strong(14.0), ink, rect.width() - 12.0);
    put(ui, rect.center(), Align2::CENTER_CENTER, galley);
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .tip("Click, then press the new keys")
        .clicked()
}

fn preset_card(
    ui: &Ui,
    cell: Rect,
    name: &str,
    preset: &ThemeConfig,
    current: &ThemeConfig,
) -> bool {
    let theme = active();
    let colours = Theme::from_config(preset);
    let response = ui
        .interact(cell, ui.scope_id().with(name), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().rect_filled(cell, RADIUS, colours.header_bg);
    let slab = cell.with_max_x(cell.left() + 34.0);
    ui.painter().rect_filled(
        slab,
        CornerRadius {
            nw: RADIUS,
            sw: RADIUS,
            ..CornerRadius::ZERO
        },
        colours.accent_gold,
    );
    write(
        ui,
        slab.center(),
        Align2::CENTER_CENTER,
        "19",
        numerals(20.0),
        colours.on_accent,
    );
    let label = line(
        ui,
        name,
        strong(13.5),
        colours.ground_ink,
        cell.width() - 48.0,
    );
    put(
        ui,
        pos2(slab.right() + 8.0, cell.center().y),
        Align2::LEFT_CENTER,
        label,
    );
    let same = preset.accent_gold == current.accent_gold
        && preset.overlay_fill == current.overlay_fill
        && preset.header_bg == current.header_bg;
    let edge = if same || response.hovered() {
        theme.ink
    } else {
        colours.overlay_stroke
    };
    ui.painter().rect_stroke(
        cell,
        RADIUS,
        Stroke::new(if same { 2.0 } else { 1.0_f32 }, edge),
        egui::StrokeKind::Middle,
    );
    response.tip(tips::PRESETS).clicked()
}

fn sample(ui: &mut Ui) {
    let theme = active();
    kit::row(ui, 56.0, |ui, rect| {
        ui.painter().rect(
            rect,
            RADIUS,
            theme.ground,
            Stroke::new(1.0_f32, theme.overlay_stroke),
            egui::StrokeKind::Middle,
        );
        let slab = rect.with_max_x(rect.left() + 118.0);
        ui.painter().rect_filled(
            slab,
            CornerRadius {
                nw: RADIUS,
                sw: RADIUS,
                ..CornerRadius::ZERO
            },
            theme.accent_gold,
        );
        let number = write(
            ui,
            pos2(slab.left() + PAD, slab.center().y),
            Align2::LEFT_CENTER,
            "19",
            numerals(42.0),
            theme.on_accent,
        );
        write(
            ui,
            pos2(number.right() + 5.0, slab.center().y + 7.0),
            Align2::LEFT_CENTER,
            "exalted",
            strong(15.0),
            theme.on_accent,
        );
        let left = slab.right() + PAD;
        write(
            ui,
            pos2(left, rect.top() + 18.0),
            Align2::LEFT_CENTER,
            "+33% to Lightning Resistance",
            body(14.5),
            theme.affix_blue,
        );
        let dot = pos2(left + 4.0, rect.top() + 39.0);
        ui.painter().circle_filled(dot, 4.0, theme.online_dot);
        write(
            ui,
            pos2(left + 14.0, dot.y),
            Align2::LEFT_CENTER,
            "Seller, online",
            body(14.0),
            theme.ground_dim,
        );
        write(
            ui,
            pos2(rect.right() - PAD, rect.center().y),
            Align2::RIGHT_CENTER,
            "How prices will look",
            body(13.5),
            theme.ground_dim,
        );
    });
}

fn gradient(ui: &Ui, track: Rect, color: impl Fn(f32) -> Color32) {
    const STEPS: u32 = 24;
    let mut mesh = egui::Mesh::default();
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        let x = egui::lerp(track.x_range(), t);
        let c = color(t);
        mesh.colored_vertex(pos2(x, track.top()), c);
        mesh.colored_vertex(pos2(x, track.bottom()), c);
        if i > 0 {
            let n = i * 2;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n, n + 1);
        }
    }
    ui.painter().add(mesh);
    let theme = active();
    ui.painter().rect_stroke(
        track.expand(0.5),
        2.0,
        Stroke::new(1.0_f32, mix(theme.header_bg, theme.ink, 0.2)),
        egui::StrokeKind::Middle,
    );
}
