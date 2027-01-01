//! The settings surface. Edits persist on change; startup-only fields say so.

use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, Id, Layout, Rect, Sense, Stroke, Ui,
    UiBuilder,
};
use egui_phosphor::regular as ph;

use super::Screens;
use super::SURFACE_ROUNDING;
use crate::asking::{MEDIAN_SIZES, PRICINGS};
use crate::config::{Config, ThemeConfig};
use crate::looks::common::colors::{parse_hex, presets, to_hex};
use crate::looks::common::dropdown;
use crate::looks::common::tips;
use crate::looks::common::updates::update_link;
use crate::looks::common::{copy_session_id, field, session_help, EXPERIMENTAL, READ_REWARDS};
use crate::looks::LOOK_TIP;
use crate::model::SessionCheck;
use crate::HotkeySlot;

use super::kit::{
    self, centred_y, field, icon, icon_button, line, medium, para, regular, right_aligned, select,
    semibold, switch,
};
use super::theme::{accent_gold, fade, mix, online_dot, stage_fill, Tone, BAD, WARN};

const DEFAULT_PRESET: &str = "Default Gold";
const RESTART_NOTE: &str = "Realm / log level apply after a restart.";

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum SettingsPage {
    #[default]
    General,
    Account,
    Hotkeys,
    Appearance,
}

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

const REALMS: [&str; 3] = ["pc", "sony", "xbox"];
const PAGES: [(SettingsPage, &str, &str); 4] = [
    (SettingsPage::General, ph::SLIDERS_HORIZONTAL, "General"),
    (SettingsPage::Account, ph::USER_CIRCLE, "Account"),
    (SettingsPage::Hotkeys, ph::KEYBOARD, "Hotkeys"),
    (SettingsPage::Appearance, ph::PALETTE, "Appearance"),
];

const CONTROL_W: f32 = 170.0;
const NAV_W: f32 = 186.0;
const PAD: f32 = 26.0;
const HEAD_H: f32 = 62.0;
const PAGE_H: f32 = 476.0;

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
        super::theme::set_active(self.theme);
        let popup = egui::Popup::is_any_open(ui.ctx());
        if !popup && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.app.settings_close_requested = true;
        }
        let mut edits = Edits::default();
        self.config_invalid_notice(ui);

        let origin = ui.cursor().min;
        let size = vec2(ui.available_width(), HEAD_H + PAGE_H);
        let rect = Rect::from_min_size(origin, size);
        let split = rect.left() + NAV_W;
        self.nav(ui, rect.with_max_x(split));

        let page = rect.with_min_x(split);
        let mut pane = ui.new_child(UiBuilder::new().max_rect(page).id_salt("page"));
        Tone::panel().install(&mut pane);
        let tone = Tone::of(&pane);
        let title = line(
            &pane,
            title_of(self.app.looks.two_pane.settings_page),
            semibold(20.0),
            tone.ink,
            300.0,
        );
        centred_y(pane.painter(), page.left() + PAD, page.top() + 32.0, title);
        let close = Rect::from_min_size(
            pos2(page.right() - 38.0, page.top() + 12.0),
            vec2(28.0, 28.0),
        );
        let mut corner = pane.new_child(UiBuilder::new().max_rect(close).id_salt("close"));
        if icon_button(&mut corner, ph::X, "Close (Esc)").clicked() {
            self.app.settings_close_requested = true;
        }

        let body = Rect::from_min_max(
            pos2(page.left() + PAD, page.top() + HEAD_H),
            pos2(page.right() - PAD, page.bottom() - 34.0),
        );
        let version = line(
            &pane,
            concat!("v", env!("APP_VERSION")),
            regular(12.0),
            tone.ink3,
            100.0,
        );
        right_aligned(pane.painter(), body.right(), page.bottom() - 21.0, version);
        super::scroll(
            &mut pane,
            body,
            title_of(self.app.looks.two_pane.settings_page),
            tone.bg,
            |ui| match self.app.looks.two_pane.settings_page {
                SettingsPage::General => self.general_page(ui, &mut edits),
                SettingsPage::Account => self.account_page(ui, &ctx, &mut edits),
                SettingsPage::Hotkeys => self.hotkeys_page(ui, &mut edits),
                SettingsPage::Appearance => self.appearance_page(ui, &mut edits),
            },
        );
        ui.allocate_rect(rect, Sense::hover());

        if edits.changed {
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

    fn config_invalid_notice(&mut self, ui: &mut Ui) {
        let Some(error) = self.app.config_file.invalid().map(str::to_owned) else {
            return;
        };
        let text = format!(
            "config.json is invalid, so changes here aren't being saved. Fix the file, or \
             overwrite it with the current settings (the invalid one is backed up).\n{error}"
        );
        if !super::banner(ui, ph::WARNING, &text, Some("Overwrite")) {
            return;
        }
        self.app.settings_note = Some(match self.app.config_file.save_explicit(&self.app.config) {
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

    fn nav(&mut self, ui: &mut Ui, rect: Rect) {
        let r = if rect.top() > 0.0 {
            0
        } else {
            SURFACE_ROUNDING
        };
        let corners = CornerRadius {
            nw: r,
            sw: SURFACE_ROUNDING,
            ..CornerRadius::ZERO
        };
        ui.painter().rect_filled(rect, corners, stage_fill());
        let mut nav = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("nav"));
        let tone = Tone::stage();
        tone.install(&mut nav);
        let mark = Rect::from_min_size(rect.min + vec2(18.0, 18.0), vec2(28.0, 28.0));
        super::toast::paint_icon(&nav, mark);
        let name = line(&nav, "Kingsmerchant", semibold(14.0), tone.ink, 130.0);
        centred_y(nav.painter(), mark.right() + 9.0, mark.center().y, name);

        for (i, (page, glyph, label)) in PAGES.iter().enumerate() {
            let top = rect.top() + HEAD_H + i as f32 * 36.0;
            let row = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), 36.0));
            let resp = nav.interact(row, nav.scope_id().with(label), Sense::click());
            let active = self.app.looks.two_pane.settings_page == *page;
            if active || resp.hovered() || resp.has_focus() {
                nav.painter().rect_filled(row, 0.0, tone.wash);
            }
            if active {
                let edge = Rect::from_min_size(row.min, vec2(2.0, row.height()));
                nav.painter().rect_filled(edge, 0.0, accent_gold());
            }
            let ink = if active { tone.ink } else { tone.ink2 };
            let y = row.center().y;
            icon(nav.painter(), pos2(row.left() + 32.0, y), glyph, 17.0, ink);
            let label = line(&nav, *label, medium(13.5), ink, 120.0);
            centred_y(nav.painter(), row.left() + 52.0, y, label);
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.app.looks.two_pane.settings_page = *page;
                self.app.recording_hotkey = None;
            }
        }

        let top = rect.top() + HEAD_H + PAGES.len() as f32 * 36.0 + 16.0;
        let card = Rect::from_min_size(
            pos2(rect.left() + 12.0, top),
            vec2(rect.width() - 24.0, 52.0),
        );
        self.look_card(&nav, card);

        let left = rect.left() + 20.0;
        let room = rect.width() - 34.0;
        let update = self.app.update_note();
        let link = update.is_some()
            && self.app.settings_note.is_none()
            && self.app.config_file.invalid().is_none();
        let (note, ink) = match &self.app.settings_note {
            Some(note) => (note.clone(), tone.ink),
            None if self.app.config_file.invalid().is_some() => {
                ("Changes aren't being saved.".to_string(), WARN)
            }
            None => (update.unwrap_or_default(), tone.ink),
        };
        let note = para(&nav, note, regular(12.0), ink, room);
        let at = pos2(left, rect.bottom() - 14.0 - note.size().y);
        let shown = Rect::from_min_size(at, note.size());
        nav.painter().galley(at, note, ink);
        if link {
            kit::tip(update_link(&nav, shown), tips::GET_UPDATE);
        }
    }

    fn look_card(&mut self, ui: &Ui, rect: Rect) {
        let tone = Tone::of(ui);
        let resp = ui
            .interact(rect, ui.scope_id().with("look"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let lit = resp.hovered() || resp.has_focus();
        let edge = if lit { accent_gold() } else { tone.line };
        ui.painter().rect(
            rect,
            8.0,
            tone.wash,
            Stroke::new(1.0_f32, edge),
            egui::StrokeKind::Middle,
        );
        let left = rect.left() + 12.0;
        let room = rect.width() - 44.0;
        let label = line(ui, "Look", regular(12.0), tone.ink2, room);
        centred_y(ui.painter(), left, rect.top() + 17.0, label);
        let name = self.app.config.look.design().name;
        let name = line(ui, name, semibold(14.0), tone.ink, room);
        centred_y(ui.painter(), left, rect.top() + 34.0, name);
        let caret = pos2(rect.right() - 16.0, rect.center().y);
        icon(ui.painter(), caret, ph::CARET_RIGHT, 14.0, tone.ink2);
        if kit::tip(resp, LOOK_TIP).clicked() {
            self.app.open_look_picker();
        }
    }

    fn general_page(&mut self, ui: &mut Ui, edits: &mut Edits) {
        explained(ui, "League", tips::LEAGUE, "", |ui| {
            if self.app.leagues.is_empty() {
                let tone = Tone::of(ui);
                ui.label(egui::RichText::new(&self.app.config.league).color(tone.ink3));
                return;
            }
            let options: Vec<(&str, &str)> = self
                .app
                .leagues
                .iter()
                .map(|l| (l.text.as_str(), ""))
                .collect();
            let known = self
                .app
                .leagues
                .iter()
                .position(|l| l.id == self.app.config.league);
            let current = known.unwrap_or(usize::MAX);
            if let Some(i) = select(ui, "league", current, &options, Some(CONTROL_W)) {
                if i != current {
                    self.app.config.league.clone_from(&self.app.leagues[i].id);
                    // An explicit pick pins the league (stops auto-resolve).
                    self.app.config.league_pinned = true;
                    self.app.client.set_league(self.app.config.league.clone());
                    edits.changed = true;
                    edits.requery = true;
                }
            }
        });
        explained(ui, "Realm", tips::REALM, "Applies after a restart", |ui| {
            let realm = self.app.config.realm.as_deref().unwrap_or("pc");
            let current = REALMS.iter().position(|r| *r == realm).unwrap_or(0);
            let options = [("PC", ""), ("PlayStation", ""), ("Xbox", "")];
            if let Some(i) = select(ui, "realm", current, &options, Some(CONTROL_W)) {
                if i != current {
                    self.app.config.realm = (i != 0).then(|| REALMS[i].to_string());
                    edits.changed = true;
                    edits.restart = true;
                }
            }
        });
        let help = "Which sellers a search includes";
        explained(ui, "Listings", tips::SELLERS, help, |ui| {
            if pick(
                ui,
                "status",
                TRADE_STATUSES,
                &mut self.app.config.trade_status,
                tips::sellers,
            ) {
                edits.changed = true;
                edits.requery = true;
            }
        });
        let help = "Drag any empty part of the popup to fix it in place";
        explained(ui, "Popup position", tips::POSITION, help, |ui| {
            edits.changed |= pick(
                ui,
                "position",
                POSITION_MODES,
                &mut self.app.config.position_mode,
                tips::position,
            );
        });
        if self.app.config.position_mode == "fixed" {
            let help = "Pixels from the top left";
            explained(ui, "Fixed at", tips::FIXED, help, |ui| {
                for (prefix, value) in [
                    ("y ", &mut self.app.config.fixed_y),
                    ("x ", &mut self.app.config.fixed_x),
                ] {
                    let drag = egui::DragValue::new(value).speed(2).prefix(prefix);
                    edits.changed |= ui.add_sized(vec2(72.0, 26.0), drag).changed();
                    ui.add_space(6.0);
                }
            });
        }
        let help = "How far below your roll each minimum starts";
        explained(ui, "Roll tolerance", tips::TOLERANCE, help, |ui| {
            let mut tolerance = 100u32.saturating_sub(self.app.config.filter_min_percent);
            let resp = slider(ui, &mut tolerance, 0..=20, |v| format!("{v}%"));
            self.app.config.filter_min_percent = 100 - tolerance.min(100);
            // Commit only when adjusting finishes, so a drag fires one query.
            if settled(&resp) {
                edits.changed = true;
                edits.reseed = true;
            }
        });
        explained(
            ui,
            "Price estimate",
            tips::PRICING,
            self.app.config.pricing_help(),
            |ui| {
                let value = &mut self.app.config.pricing;
                edits.changed |= pick(ui, "pricing", PRICINGS, value, tips::pricing);
            },
        );
        if self.app.config.pricing == "median" {
            explained(ui, "Median of", tips::MEDIAN, "", |ui| {
                let mut size = self.app.config.median_size.to_string();
                if pick(
                    ui,
                    "median-size",
                    MEDIAN_SIZES,
                    &mut size,
                    tips::median_size,
                ) {
                    self.app.config.median_size = size.parse().unwrap_or_default();
                    edits.changed = true;
                }
            });
        }
        let help = "How long a repeat check reuses its result";
        explained(ui, "Cache lifetime", tips::REUSE, help, |ui| {
            let range = 0..=crate::config::MAX_CACHE_TTL_SECS;
            let resp = slider(
                ui,
                &mut self.app.config.cache_ttl_secs,
                range,
                |v| match v {
                    0 => "Off".to_string(),
                    v => format!("{v} s"),
                },
            );
            edits.changed |= settled(&resp);
        });
        let label = "Leave implicit modifiers unticked";
        explained(ui, label, tips::IMPLICITS, "", |ui| {
            if switch(ui, &mut self.app.config.implicits_off_by_default).changed() {
                edits.changed = true;
                edits.reseed = true;
            }
        });
        let help = "Asks GitHub once a day";
        explained(ui, "Look for new versions", tips::UPDATES, help, |ui| {
            edits.changed |= switch(ui, &mut self.app.config.update_check).changed();
        });
        let help = "Logs frame rate and resizes once a second, for diagnosing lag";
        explained(ui, "Performance metrics", tips::PERF, help, |ui| {
            edits.changed |= switch(ui, &mut self.app.config.perf_metrics).changed();
        });
        let help = "Applies after a restart";
        explained(ui, "Log level", tips::LOG_LEVEL, help, |ui| {
            if pick(
                ui,
                "log-level",
                LOG_LEVELS,
                &mut self.app.config.log_level,
                tips::log_level,
            ) {
                edits.changed = true;
                edits.restart = true;
            }
        });
        ui.add_space(8.0);
        rule(ui);
        ui.add_space(8.0);
        let title = line(ui, EXPERIMENTAL, semibold(14.0), Tone::of(ui).ink, 200.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        centred_y(ui.painter(), rect.left(), rect.center().y, title);
        explained(ui, READ_REWARDS, tips::READ_REWARDS, "", |ui| {
            edits.changed |= self.app.read_rewards(|on| {
                switch(ui, on);
            });
        });
        fine_print(ui, &self.app.read_rewards_note());
        ui.add_space(8.0);
        let path = format!("Saved in {}", Config::path().display());
        kit::tip(fine_print(ui, &path), tips::CONFIG_FILE);
        ui.add_space(8.0);
    }

    fn account_page(&mut self, ui: &mut Ui, ctx: &egui::Context, edits: &mut Edits) {
        let tone = Tone::of(ui);
        let title = line(ui, "POESESSID", semibold(14.0), tone.ink, 200.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        let after = centred_y(ui.painter(), rect.left(), rect.center().y, title);
        name_tip(ui, rect.with_max_x(after), "POESESSID", tips::SESSION);
        let has_session = self.app.config.poesessid.is_some();
        if let Some((glyph, color, text)) = session_state(&self.app.session_status, has_session) {
            let y = rect.center().y;
            icon(ui.painter(), pos2(after + 18.0, y), glyph, 15.0, color);
            let text = line(ui, text, regular(12.5), color, rect.right() - after - 32.0);
            centred_y(ui.painter(), after + 30.0, y, text);
        }
        ui.add_space(4.0);
        self.session_field(ui, ctx, edits);
        ui.add_space(8.0);
        fine_print(ui, &session_help());
        ui.add_space(14.0);
        rule(ui);
        let help = "Passes the trade site's bot check by posing as Chrome";
        let mut bypass = explained(ui, "Cloudflare bypass", tips::CLOUDFLARE, help, |ui| {
            switch(ui, &mut self.app.config.impersonate).changed()
        });
        if self.app.config.impersonate {
            explained(ui, "cf_clearance", tips::CLEARANCE, "", |ui| {
                let mut value = self.app.config.cf_clearance.clone().unwrap_or_default();
                if secret_field(ui, "cf", &mut value, "Cookie value", 260.0, false).changed() {
                    let trimmed = value.trim().to_string();
                    self.app.config.cf_clearance = (!trimmed.is_empty()).then_some(trimmed);
                    bypass = true;
                }
            });
            fine_print(
                ui,
                "Found beside POESESSID under the name cf_clearance. It is tied to your IP \
                 address and browser and expires within hours, so it needs pasting again now \
                 and then.",
            );
        }
        if bypass {
            edits.changed = true;
            self.app.push_impersonate_settings();
        }
    }

    fn session_field(&mut self, ui: &mut Ui, ctx: &egui::Context, edits: &mut Edits) {
        let mut sid = self.app.config.poesessid.clone().unwrap_or_default();
        let show_id = Id::unique("show-poesessid");
        let mut show = ui.data(|d| d.get_temp::<bool>(show_id).unwrap_or(false));
        let mut edited = false;
        let mut paste = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let width = ui.available_width() - 3.0 * 32.0;
            let resp = secret_field(
                ui,
                "sid",
                &mut sid,
                "Trade site session cookie",
                width,
                show,
            );
            edited = resp.changed();
            let (eye, help) = if show {
                (ph::EYE_SLASH, "Hide")
            } else {
                (ph::EYE, "Show")
            };
            if icon_button(ui, eye, help).clicked() {
                show = !show;
                ui.data_mut(|d| d.insert_temp(show_id, show));
            }
            if icon_button(ui, ph::COPY, "Copy").clicked() {
                copy_session_id(&sid);
            }
            paste = icon_button(ui, ph::CLIPBOARD_TEXT, "Paste").clicked();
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
        });
        if edited {
            self.app.set_session_id(&sid, ctx);
            edits.changed = true;
        }
        if paste {
            self.app.paste_session_id(ctx);
        }
    }

    fn hotkeys_page(&mut self, ui: &mut Ui, edits: &mut Edits) {
        fine_print(
            ui,
            "Click a shortcut, then press the new keys. Esc cancels.",
        );
        ui.add_space(6.0);
        for (slot, label, help) in [
            (HotkeySlot::Quick, "Price check", ""),
            (HotkeySlot::Close, "Close popup", ""),
            (
                HotkeySlot::Settings,
                "Open settings",
                "Works from any window",
            ),
        ] {
            explained(ui, label, tips::hotkey(slot), help, |ui| {
                self.binding(ui, slot);
            });
        }
        ui.add_space(6.0);
        rule(ui);
        for (slot, label, default) in [
            (HotkeySlot::Macro, "Hideout macro", "/hideout"),
            (HotkeySlot::Macro2, "Exit macro", "/exit"),
        ] {
            let help = "Sends this line to chat";
            explained(ui, label, tips::hotkey(slot), help, |ui| {
                self.binding(ui, slot);
                ui.add_space(10.0);
                let command = if slot == HotkeySlot::Macro {
                    &mut self.app.config.f5_command
                } else {
                    &mut self.app.config.macro2_command
                };
                if let Some(command) = command {
                    let resp = field(ui, command, "", 118.0);
                    edits.changed |= kit::tip(resp, tips::MACRO).changed();
                    ui.add_space(10.0);
                }
                let mut enabled = command.is_some();
                if kit::tip(switch(ui, &mut enabled), tips::MACRO).changed() {
                    *command = enabled.then(|| default.to_string());
                    edits.changed = true;
                }
            });
        }
        ui.add_space(6.0);
        rule(ui);
        let help = "Leaves these keys alone in every other window";
        explained(ui, "Only while POE2 is focused", tips::FOCUS, help, |ui| {
            if switch(ui, &mut self.app.config.require_poe2_focus).changed() {
                edits.changed = true;
                self.app.hotkeys.apply_config(&self.app.config);
            }
        });
        let label = "Read the keyboard directly";
        let help = "Only if your hotkeys don't work";
        explained(ui, label, tips::DIRECT_KEYS, help, |ui| {
            edits.changed |= self.app.direct_keys(|on| {
                switch(ui, on);
            });
        });
    }

    fn binding(&mut self, ui: &mut Ui, slot: HotkeySlot) {
        let tone = Tone::of(ui);
        let current = match slot {
            HotkeySlot::Quick => &self.app.config.hotkey_quick,
            HotkeySlot::Macro => &self.app.config.hotkey_macro,
            HotkeySlot::Macro2 => &self.app.config.hotkey_macro2,
            HotkeySlot::Close => &self.app.config.hotkey_close,
            HotkeySlot::Settings => &self.app.config.hotkey_settings,
        };
        let recording = self.app.recording_hotkey == Some(slot);
        let (text, ink) = if recording {
            ("Press keys…".to_string(), Tone::on(accent_gold()).ink)
        } else {
            (current.replace('+', " + "), tone.ink)
        };
        let (rect, resp) = ui.allocate_exact_size(vec2(116.0, 28.0), Sense::click());
        let fill = if recording {
            accent_gold()
        } else if resp.hovered() || resp.has_focus() {
            mix(tone.wash, tone.ink, 0.14)
        } else {
            mix(tone.wash, tone.ink, 0.06)
        };
        ui.painter()
            .rect_filled(rect, 6.0, mix(fill, Color32::BLACK, 0.3));
        let cap = rect.with_max_y(rect.bottom() - 2.5);
        ui.painter().rect_filled(cap, 6.0, fill);
        let text = line(ui, text, semibold(12.5), ink, 108.0);
        let x = cap.center().x - text.size().x / 2.0;
        centred_y(ui.painter(), x, cap.center().y, text);
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        if kit::tip(resp, "Click, then press the new keys").clicked() {
            self.app.recording_hotkey = if recording { None } else { Some(slot) };
        }
    }

    fn appearance_page(&mut self, ui: &mut Ui, edits: &mut Edits) {
        let presets = presets(DEFAULT_PRESET);
        let gap = 12.0;
        let width = (ui.available_width() - gap * 3.0) / 4.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for preset in presets {
                let active = same_theme(&preset.theme, &self.app.config.theme);
                if preset_tile(ui, width, preset.name, &preset.theme, active) {
                    self.app.config.theme = preset.theme;
                    edits.changed = true;
                }
            }
        });
        ui.add_space(14.0);
        let help = "Lower lets the game show through; text stays solid";
        explained(ui, "Background opacity", tips::OPACITY, help, |ui| {
            let mut percent =
                (self.app.config.theme.opacity.clamp(0.0, 1.0) * 100.0).round() as u32;
            let resp = slider(ui, &mut percent, 30..=100, |v| format!("{v}%"));
            self.app.config.theme.opacity = percent as f32 / 100.0;
            edits.changed |= settled(&resp);
        });
        ui.add_space(4.0);
        rule(ui);
        ui.add_space(4.0);
        let theme = &mut self.app.config.theme;
        let colours = [
            (
                "Price and accents",
                "The big price, and highlights such as buttons, switches, tabs and the price chart.",
                &mut theme.accent_gold,
            ),
            (
                "Modifier text",
                "The text of ordinary mods on items, and the poeprices estimate.",
                &mut theme.affix_blue,
            ),
            (
                "Online sellers",
                "The dot that marks a seller as online, and the ticks that show something worked.",
                &mut theme.online_dot,
            ),
            (
                "Price pane",
                "The background of the left pane with the price and listings, and of this page list.",
                &mut theme.header_bg,
            ),
            (
                "Search pane",
                "The background of the right pane with the filters, these settings, menus and \
                 tooltips.",
                &mut theme.overlay_fill,
            ),
            (
                "Border",
                "The thin line around the edge of the popup.",
                &mut theme.overlay_stroke,
            ),
        ];
        let area = ui.available_rect_before_wrap();
        let half = (area.width() - 24.0) / 2.0;
        let mut touched = false;
        for (i, (label, about, hex)) in colours.into_iter().enumerate() {
            let at = vec2((i % 2) as f32 * (half + 24.0), (i / 2) as f32 * 38.0);
            let slot = Rect::from_min_size(area.min + at, vec2(half, 38.0));
            touched |= colour_cell(ui, slot, label, about, hex);
        }
        ui.allocate_exact_size(vec2(area.width(), 3.0 * 38.0), Sense::hover());
        ui.add_space(8.0);
        fine_print(
            ui,
            "Rarity and crafted, fractured and desecrated colours always follow the game.",
        );
        // A picker drag changes the colour every frame; save once on release.
        let pending_id = Id::unique("settings-colour-save-pending");
        let pending = touched || ui.data(|d| d.get_temp::<bool>(pending_id).unwrap_or(false));
        let held = ui.input(|i| i.pointer.any_down());
        edits.changed |= pending && !held;
        ui.data_mut(|d| d.insert_temp(pending_id, pending && held));
    }
}

fn title_of(page: SettingsPage) -> &'static str {
    PAGES.iter().find(|p| p.0 == page).map_or("", |p| p.2)
}

fn session_state(
    status: &SessionCheck,
    has_session: bool,
) -> Option<(&'static str, Color32, String)> {
    let grey = Color32::from_gray(0xa0);
    Some(match status {
        SessionCheck::Idle if has_session => {
            (ph::CHECK_CIRCLE, grey, "Set, not checked yet".to_string())
        }
        SessionCheck::Idle => return None,
        SessionCheck::Checking => (ph::HOURGLASS_MEDIUM, grey, "Checking…".to_string()),
        SessionCheck::Valid(Some(name)) => (
            ph::CHECK_CIRCLE,
            online_dot(),
            format!("Signed in as {name}"),
        ),
        SessionCheck::Valid(None) => (ph::CHECK_CIRCLE, online_dot(), "Valid".to_string()),
        SessionCheck::Invalid => (
            ph::X_CIRCLE,
            BAD,
            "Expired or invalid. Paste a fresh one.".to_string(),
        ),
        SessionCheck::Malformed => (
            ph::X_CIRCLE,
            BAD,
            "Needs 32 hex characters: just the value, no name or quotes".to_string(),
        ),
        SessionCheck::Unknown => (
            ph::WARNING,
            WARN,
            "Couldn't check (network). It may still be fine.".to_string(),
        ),
    })
}

fn row<R>(ui: &mut Ui, label: &str, help: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let tone = Tone::of(ui);
    let width = ui.available_width();
    let height = if help.is_empty() { 38.0 } else { 46.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let label = line(ui, label, medium(13.5), tone.ink, width);
    if help.is_empty() {
        centred_y(ui.painter(), rect.left(), rect.center().y, label);
    } else {
        centred_y(ui.painter(), rect.left(), rect.center().y - 8.0, label);
        let help = line(ui, help, regular(12.0), tone.ink3, width - 150.0);
        centred_y(ui.painter(), rect.left(), rect.center().y + 9.0, help);
    }
    let layout = Layout::right_to_left(Align::Center);
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
    add(&mut child)
}

fn name_tip(ui: &Ui, words: Rect, label: &str, text: &str) {
    let resp = ui.interact(words, Id::unique(("about", label)), Sense::hover());
    kit::tip(resp, text);
}

fn explained<R>(
    ui: &mut Ui,
    label: &str,
    text: &str,
    help: &str,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let start = ui.cursor().min;
    let mut controls = start.x;
    let shown = row(ui, label, help, |ui| {
        let shown = add(ui);
        controls = ui.min_rect().left();
        shown
    });
    let end = pos2(controls - 8.0, ui.min_rect().bottom());
    name_tip(ui, Rect::from_min_max(start, end), label, text);
    shown
}

fn rule(ui: &mut Ui) {
    let rect = ui.available_rect_before_wrap();
    kit::hairline(ui, rect.x_range().into(), rect.top());
    ui.add_space(6.0);
}

fn fine_print(ui: &mut Ui, text: &str) -> egui::Response {
    let tone = Tone::of(ui);
    let text = para(ui, text, regular(12.5), tone.ink3, ui.available_width());
    let (rect, resp) = ui.allocate_exact_size(text.size(), Sense::hover());
    ui.painter().galley(rect.min, text, tone.ink3);
    resp
}

fn pick(
    ui: &mut Ui,
    salt: &str,
    options: &[(&str, &str)],
    value: &mut String,
    about: fn(&str) -> &'static str,
) -> bool {
    let current = options.iter().position(|(id, _)| id == value).unwrap_or(0);
    let labels: Vec<_> = options
        .iter()
        .map(|(id, label)| (*label, about(id)))
        .collect();
    match select(ui, salt, current, &labels, Some(CONTROL_W)) {
        Some(i) if i != current => {
            *value = options[i].0.to_string();
            true
        }
        _ => false,
    }
}

fn slider(
    ui: &mut Ui,
    value: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    shown: impl Fn(u32) -> String,
) -> egui::Response {
    let tone = Tone::of(ui);
    let (text, _) = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::hover());
    let before = *value;
    let resp = ui
        .scope(|ui| {
            ui.spacing_mut().slider_width = CONTROL_W - 44.0;
            ui.spacing_mut().slider_rail_height = 4.0;
            let v = ui.visuals_mut();
            v.selection.bg_fill = accent_gold();
            v.widgets.inactive.bg_fill = tone.well;
            let (lo, hi) = (*range.start() as f32, *range.end() as f32);
            let slider = egui::Slider::new(value, range)
                .show_value(false)
                .trailing_fill(true);
            let resp = ui.add(slider);
            let travel = resp.rect.x_range().shrink(resp.rect.height() / 2.5);
            let x = egui::lerp(travel.min..=travel.max, (*value as f32 - lo) / (hi - lo));
            let lit = resp.hovered() || resp.dragged() || resp.has_focus();
            let color = if lit {
                Color32::WHITE
            } else {
                mix(tone.bg, tone.ink, 0.85)
            };
            let at = pos2(x, resp.rect.center().y);
            ui.painter().circle_filled(at, 8.0, color);
            resp
        })
        .inner;
    let text_now = line(
        ui,
        shown(if resp.changed() { *value } else { before }),
        medium(13.0),
        tone.ink,
        60.0,
    );
    right_aligned(ui.painter(), text.right(), text.center().y, text_now);
    resp
}

fn settled(resp: &egui::Response) -> bool {
    resp.drag_stopped() || (resp.changed() && !resp.dragged())
}

fn secret_field(
    ui: &mut Ui,
    salt: &str,
    text: &mut String,
    hint: &str,
    width: f32,
    show: bool,
) -> egui::Response {
    let tone = Tone::of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
    let backdrop = ui.painter().add(egui::Shape::Noop);
    let edit = egui::TextEdit::singleline(text)
        .id_salt(salt)
        .password(!show)
        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 4)))
        .font(medium(13.0))
        .align(egui::Align2::LEFT_CENTER)
        .hint_text(field::hint(hint, medium(13.0), tone.ink3));
    let resp = kit::place(ui, rect, edit);
    let stroke = if resp.has_focus() {
        Stroke::new(1.0_f32, accent_gold())
    } else {
        Stroke::NONE
    };
    let shape =
        egui::epaint::RectShape::new(rect, 6.0, tone.well, stroke, egui::StrokeKind::Middle);
    ui.painter().set(backdrop, shape);
    resp
}

fn same_theme(a: &ThemeConfig, b: &ThemeConfig) -> bool {
    let key = |t: &ThemeConfig| {
        [
            &t.accent_gold,
            &t.affix_blue,
            &t.online_dot,
            &t.header_bg,
            &t.overlay_fill,
            &t.overlay_stroke,
        ]
        .map(|hex| parse_hex(hex))
    };
    key(a) == key(b)
}

fn preset_tile(ui: &mut Ui, width: f32, name: &str, theme: &ThemeConfig, active: bool) -> bool {
    let tone = Tone::of(ui);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 98.0), Sense::click());
    let colour = |hex: &str| parse_hex(hex).unwrap_or(Color32::GRAY);
    let card = rect.with_max_y(rect.top() + 72.0);
    let split = card.left() + card.width() * 0.54;
    let painter = ui.painter();
    painter.rect_filled(card, 7.0, colour(&theme.overlay_fill));
    let left_corners = CornerRadius {
        nw: 7,
        sw: 7,
        ..CornerRadius::ZERO
    };
    painter.rect_filled(
        card.with_max_x(split),
        left_corners,
        colour(&theme.header_bg),
    );
    let gold = colour(&theme.accent_gold);
    let number = line(ui, "19", semibold(22.0), gold, 40.0);
    centred_y(painter, card.left() + 9.0, card.top() + 19.0, number);
    let bar = |x: f32, y: f32, w: f32, c: Color32| {
        let bar = Rect::from_min_size(pos2(x, y), vec2(w, 3.0));
        painter.rect_filled(bar, 1.5, c);
    };
    for (i, w) in [24.0, 17.0, 21.0].into_iter().enumerate() {
        let y = card.top() + 40.0 + i as f32 * 9.0;
        painter.circle_filled(
            pos2(card.left() + 12.0, y + 1.5),
            1.8,
            colour(&theme.online_dot),
        );
        bar(card.left() + 18.0, y, w, fade(Color32::WHITE, 0.45));
    }
    let affix = colour(&theme.affix_blue);
    for (i, w) in [0.72, 0.5, 0.64, 0.42, 0.58].into_iter().enumerate() {
        let room = card.right() - split - 16.0;
        bar(
            split + 8.0,
            card.top() + 14.0 + i as f32 * 11.0,
            room * w,
            affix,
        );
    }
    let ring = if active {
        Stroke::new(2.0_f32, accent_gold())
    } else if resp.hovered() || resp.has_focus() {
        Stroke::new(1.0_f32, tone.ink3)
    } else {
        Stroke::new(1.0_f32, colour(&theme.overlay_stroke))
    };
    painter.rect_stroke(card, 7.0, ring, egui::StrokeKind::Middle);
    let ink = if active { tone.ink } else { tone.ink2 };
    let name = line(ui, name, medium(12.5), ink, width);
    centred_y(painter, rect.left() + 1.0, rect.bottom() - 11.0, name);
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    kit::tip(resp, tips::PRESETS).clicked()
}

fn colour_cell(ui: &Ui, rect: Rect, label: &str, about: &str, hex: &mut String) -> bool {
    let tone = Tone::of(ui);
    let id = Id::unique("theme-colour").with(label);
    let resp = ui.interact(rect, id, Sense::click());
    let open = egui::Popup::is_id_open(ui.ctx(), id);
    if open || resp.hovered() || resp.has_focus() {
        let wash = rect.expand2(vec2(8.0, -2.0));
        ui.painter().rect_filled(wash, 6.0, tone.wash);
    }
    let current = parse_hex(hex).unwrap_or(Color32::GRAY);
    let y = rect.center().y;
    let at = pos2(rect.left() + 11.0, y);
    ui.painter().circle_filled(at, 10.0, current);
    let ring = Stroke::new(1.0_f32, mix(tone.line, tone.ink, 0.25));
    ui.painter().circle_stroke(at, 10.0, ring);
    let label = line(ui, label, medium(13.0), tone.ink, 150.0);
    centred_y(ui.painter(), rect.left() + 32.0, y, label);
    let code = line(ui, hex.as_str(), regular(12.5), tone.ink3, 70.0);
    right_aligned(ui.painter(), rect.right(), y, code);
    if kit::tip(resp.clone(), about)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        egui::Popup::toggle_id(ui.ctx(), id);
    }
    dropdown::keep_open(ui.ctx(), id);
    if !egui::Popup::is_id_open(ui.ctx(), id) {
        return false;
    }
    let mut picked = current;
    let page = ui.clip_rect();
    let (pos, pivot) = if rect.center().x < page.center().x {
        (rect.right_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER)
    } else {
        (rect.left_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER)
    };
    let area = egui::Area::new(id.with("picker"))
        .order(egui::Order::Foreground)
        .constrain_to(kit::surface_rect(ui.ctx()).shrink(8.0))
        .pivot(pivot)
        .fixed_pos(pos)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style())
                .fill(tone.raised)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.spacing_mut().slider_width = 210.0;
                    egui::color_picker::color_picker_color32(
                        ui,
                        &mut picked,
                        egui::color_picker::Alpha::Opaque,
                    )
                })
                .inner
        });
    if resp.clicked_elsewhere() && area.response.clicked_elsewhere()
        || ui.input(|i| i.key_pressed(egui::Key::Escape))
    {
        egui::Popup::close_all(ui.ctx());
    }
    if area.inner && picked != current {
        *hex = to_hex(picked);
        return true;
    }
    false
}
