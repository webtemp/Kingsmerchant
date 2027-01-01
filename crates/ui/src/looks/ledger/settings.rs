//! The settings surface. Edits persist on change; startup-only fields are
//! flagged "after a restart".

use egui::{pos2, vec2, Align, Color32, CursorIcon, Id, Rect, Response, Sense, Shape, Stroke, Ui};
use egui_phosphor::regular as ph;

use super::Screens;
use crate::asking::{MEDIAN_SIZES, PRICINGS};
use crate::config::Config;
use crate::looks::common::colors::{parse_hex, presets, to_hex};
use crate::looks::common::dropdown;
use crate::looks::common::tips;
use crate::looks::common::updates::update_link;
use crate::looks::common::{
    copy_session_id, field, session_help, EXPERIMENTAL, READ_REWARDS, SESSION_REFUSED,
};
use crate::looks::LOOK_TIP;
use crate::model::SessionCheck;
use crate::HotkeySlot;

use super::listings::heading;
use super::paper::{
    self, bold, button, button_width, choose, field, form, icon, lines_of, ring, rule, seed, set,
    set_block, set_cut, tick, tip, typed, wide, with_alpha, MARGIN,
};
use super::theme::{active, ink_on, legible, shown_colors, Theme};

const DEFAULT_PRESET: &str = "Ledger Green";
const RESTART_NOTE: &str = "Realm / log level apply after a restart.";

const REALMS: &[(&str, &str)] = &[("pc", ""), ("sony", ""), ("xbox", "")];

const TRADE_STATUSES: &[(&str, &str)] = &[
    ("securable", "Instant Buyout"),
    ("online", "Online (In Person)"),
    ("available", "Online + Buyout"),
    ("any", "Any"),
];

const POSITION_MODES: &[(&str, &str)] = &[("center", "center"), ("fixed", "fixed")];

/// `auto` = error in release, debug in dev; the rest map to tracing levels.
const LOG_LEVELS: &[&str] = &["auto", "off", "error", "warn", "info", "debug", "trace"];

const COLORS: [(&str, &str); 6] = [
    (
        "Price",
        "The big printed price, and any listing priced in another currency than the rest.",
    ),
    (
        "Mod text",
        "The text of ordinary mods; crafted and other special mods keep the game's colours.",
    ),
    (
        "Online dot",
        "The dot that marks a seller as online, half filled when away.",
    ),
    (
        "Boxes",
        "The background of the price box, text fields, tick boxes, menus and these tooltips.",
    ),
    (
        "Paper",
        "The colour of the paper the popup and these settings are printed on.",
    ),
    (
        "Form ink",
        "The top bar, ruled lines, headings, links and buttons.",
    ),
];

const LABEL_W: f32 = 142.0;
const LINE_H: f32 = 32.0;
const SCROLL_H: f32 = 574.0;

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
        super::theme::set_active(self.theme);
        paper::dress(ui);
        // Esc closes the settings panel when it has focus (via Wayland).
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.app.settings_close_requested = true;
        }
        let top = ui.cursor().min;
        let under = ui.painter().add(Shape::Noop);
        self.settings_head(ui);
        self.config_invalid_notice(ui);

        let mut edits = Edits::default();
        egui::ScrollArea::vertical()
            .scroll_source(dropdown::NO_DRAG)
            .max_height(SCROLL_H)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                self.trade_section(ui, &ctx, &mut edits);
                self.search_section(ui, &mut edits);
                self.popup_section(ui, &mut edits);
                self.hotkey_section(ui, &mut edits);
                self.look_section(ui, &mut edits);
                self.trouble_section(ui, &mut edits);
                self.experimental_section(ui, &mut edits);
                line(ui, 10.0);
            });
        self.settings_foot(ui);

        let t = active();
        let sheet = Rect::from_min_max(top, pos2(ui.max_rect().right(), ui.cursor().min.y));
        ui.painter()
            .set(under, paper::sheet(sheet, t.sheets[0], &[]));

        if edits.save {
            self.app
                .save_settings(edits.restart.then_some(RESTART_NOTE));
        }
        // Re-seed re-prices on its own; a plain `requery` keeps the existing filters.
        if edits.reseed {
            self.app.reseed_filters(&ctx);
            self.app.looks.ledger.printed = None;
        } else if edits.requery {
            self.app.rerun_query(&ctx);
        }
    }

    fn settings_head(&mut self, ui: &mut Ui) {
        let t = active();
        let on = ink_on(t.bar);
        let r = line(ui, paper::BAR_H);
        let at = pos2(r.left() + MARGIN, r.top() + 25.0);
        set(ui, at, Align::Min, "Settings", bold(14.0), on);
        let center = pos2(r.right() - 22.0, r.top() + 20.5);
        let close = icon(
            ui,
            center,
            Id::unique("close-settings"),
            ph::X,
            15.0,
            on,
            t.bar,
        );
        tip(ui, &close, "Close (Esc)");
        if close.clicked() {
            self.app.settings_close_requested = true;
        }

        let label = self.app.config.look.label();
        let width = paper::button_width(ui, &label);
        let place = Rect::from_min_size(
            pos2(r.right() - 48.0 - width, r.top() + 8.0),
            vec2(width, 25.0),
        );
        let look = ui
            .interact(place, Id::unique("look"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        white_box(ui, place, look.hovered());
        let at = pos2(place.center().x, place.center().y + 4.5);
        set(ui, at, Align::Center, &label, bold(12.5), t.field_ink);
        tip(ui, &look, LOOK_TIP);
        if look.clicked() {
            self.app.open_look_picker();
        }
    }

    fn config_invalid_notice(&mut self, ui: &mut Ui) {
        let Some(error) = self.app.config_file.invalid().map(str::to_owned) else {
            return;
        };
        let t = active();
        let width = ui.max_rect().width() - 2.0 * MARGIN;
        let rows = lines_of(ui, &error, form(12.0), width, 3);
        let r = line(ui, 84.0 + rows as f32 * 15.0);
        ui.painter().rect_filled(r, 0.0, t.field);
        let red = legible(t.red, t.field, 4.5);
        let half = paper::stamp_width(ui, "Invalid", 13.0) / 2.0;
        let mark = pos2(r.left() + MARGIN + half + 2.0, r.top() + 24.0);
        paper::stamp(ui, mark, "Invalid", 13.0, -4.0, red);
        let x = mark.x + half + 14.0;
        let text = "config.json doesn't parse, so changes here aren't being saved. Fix the file, \
                    or overwrite it with the current settings.";
        let at = pos2(x, r.top() + 20.0);
        set_block(
            ui,
            at,
            text,
            form(12.5),
            t.field_ink,
            r.right() - MARGIN - x,
            2,
        );
        let at = pos2(r.left() + MARGIN, r.top() + 57.0);
        set_block(ui, at, &error, form(12.0), t.field_soft, width, 3);
        let size = vec2(button_width(ui, "Overwrite config.json"), 24.0);
        let place = pos2(r.left() + MARGIN, r.bottom() - 31.0);
        let id = Id::unique("overwrite-config");
        let press = button(
            ui,
            Rect::from_min_size(place, size),
            id,
            "Overwrite config.json",
            false,
        );
        tip(ui, &press, "The invalid file is backed up first");
        if press.clicked() {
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

    fn settings_foot(&self, ui: &mut Ui) {
        let t = active();
        let r = line(ui, 30.0);
        rule(ui, r.left()..=r.right(), r.top(), 1.0);
        let at = pos2(r.left() + MARGIN, r.top() + 20.0);
        let version = set(
            ui,
            pos2(r.right() - MARGIN, at.y),
            Align::Max,
            concat!("v", env!("APP_VERSION")),
            form(11.5),
            t.soft,
        );
        let width = version.left() - at.x - 14.0;
        if let Some(note) = &self.app.settings_note {
            set_cut(ui, at, note, bold(12.0), t.ink, width);
        } else if let Some(update) = self.app.update_note() {
            let (shown, _) = set_cut(ui, at, &update, bold(12.0), t.pen, width);
            tip(ui, &update_link(ui, shown), tips::GET_UPDATE);
        } else {
            let path = Config::path().display().to_string();
            let (shown, _) = set_cut(ui, at, &path, form(11.5), t.soft, width);
            let response = ui.interact(shown, Id::unique("config-path"), Sense::hover());
            tip(ui, &response, tips::CONFIG_FILE);
        }
    }

    fn trade_section(&mut self, ui: &mut Ui, ctx: &egui::Context, edits: &mut Edits) {
        let t = active();
        section(ui, "Trade site");

        let r = explained(ui, "League", "", tips::LEAGUE);
        if self.app.leagues.is_empty() {
            let at = pos2(r.left(), r.top() + 21.0);
            set(
                ui,
                at,
                Align::Min,
                &self.app.config.league,
                typed(14.0),
                t.soft,
            );
        } else {
            let label = format!("{}  {}", self.app.config.league, ph::CARET_DOWN);
            let size = vec2(wide(ui, &label, form(13.0)) + 20.0, 24.0);
            let place = Rect::from_min_size(pos2(r.left(), r.top() + 4.0), size);
            let id = Id::unique("settings-league");
            let response = ui
                .interact(place, id, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            white_box(ui, place, response.hovered());
            let at = pos2(place.left() + 10.0, r.top() + 20.5);
            set(ui, at, Align::Min, &label, form(13.0), t.field_ink);
            let options: Vec<(String, String)> = self
                .app
                .leagues
                .iter()
                .map(|l| (l.id.clone(), l.text.clone()))
                .collect();
            let chosen = super::menu(ui, &response, &options, &self.app.config.league);
            if let Some(league) = chosen.filter(|l| *l != self.app.config.league) {
                self.app.config.league = league;
                // An explicit pick pins the league (stops auto-resolve).
                self.app.config.league_pinned = true;
                self.app.client.set_league(self.app.config.league.clone());
                edits.save = true;
                edits.requery = true;
            }
        }

        let r = explained(ui, "Realm", "after a restart", tips::REALM);
        let current = self.app.config.realm.as_deref().unwrap_or("pc");
        let picked = REALMS.iter().position(|(id, _)| *id == current);
        if let Some(i) = pick(ui, r, REALMS, picked, "realm") {
            let chosen = REALMS[i].0;
            if chosen != current {
                self.app.config.realm = (chosen != "pc").then(|| chosen.to_string());
                edits.save = true;
                edits.restart = true;
            }
        }

        let r = explained(ui, "Show sellers", "", tips::SELLERS);
        let options: Vec<(&str, &str)> = TRADE_STATUSES
            .iter()
            .map(|(id, l)| (*l, tips::sellers(id)))
            .collect();
        let picked = TRADE_STATUSES
            .iter()
            .position(|(id, _)| *id == self.app.config.trade_status)
            .or(Some(0));
        if let Some(i) = pick(ui, r, &options, picked, "status") {
            if self.app.config.trade_status != TRADE_STATUSES[i].0 {
                self.app.config.trade_status = TRADE_STATUSES[i].0.to_string();
                edits.save = true;
                edits.requery = true;
            }
        }

        self.session_line(ui, ctx, edits);
        help(ui, &session_help());

        let bypass = ticked(
            ui,
            "Cloudflare bypass (impersonate Chrome)",
            tips::CLOUDFLARE,
            &mut self.app.config.impersonate,
        );
        let mut pushed = bypass;
        if self.app.config.impersonate {
            let r = explained(ui, "cf_clearance", "", tips::CLEARANCE);
            let mut cf = self.app.config.cf_clearance.clone().unwrap_or_default();
            let place = Rect::from_min_size(pos2(r.left(), r.top() + 4.0), vec2(250.0, 24.0));
            let id = Id::unique("cf-clearance");
            if secret(ui, place, id, &mut cf, "cf_clearance cookie value", true).changed() {
                let trimmed = cf.trim().to_string();
                self.app.config.cf_clearance = (!trimmed.is_empty()).then_some(trimmed);
                pushed = true;
            }
            help(
                ui,
                "Browser DevTools, Application, Cookies, pathofexile.com, cf_clearance. Bound to \
                 your IP and browser, and it expires in a few hours, so it needs re-pasting now \
                 and then.",
            );
        }
        if pushed {
            edits.save = true;
            self.app.push_impersonate_settings();
        }
    }

    fn session_line(&mut self, ui: &mut Ui, ctx: &egui::Context, edits: &mut Edits) {
        let t = active();
        let r = explained(ui, "POESESSID", "", tips::SESSION);
        let mut sid = self.app.config.poesessid.clone().unwrap_or_default();
        let show_id = Id::unique("show-poesessid");
        let mut show = ui.data(|d| d.get_temp::<bool>(show_id).unwrap_or(false));
        let place = Rect::from_min_size(pos2(r.left(), r.top() + 4.0), vec2(250.0, 24.0));
        let id = Id::unique("poesessid");
        let response = secret(ui, place, id, &mut sid, "trade-site session cookie", !show);
        let mut edited = response.changed();
        let mut paste = false;
        let y = r.top() + 16.0;
        let mut x = place.right() + 18.0;
        let ground = t.sheets[0].to_opaque();
        let mut tool = |glyph: &str, hint: &str| {
            let id = id.with(glyph);
            let response = icon(ui, pos2(x, y), id, glyph, 16.0, t.form, ground);
            tip(ui, &response, hint);
            x += 27.0;
            response.clicked()
        };
        let (eye, word) = if show {
            (ph::EYE_SLASH, "Hide")
        } else {
            (ph::EYE, "Show")
        };
        if tool(eye, word) {
            show = !show;
        }
        if tool(ph::COPY, "Copy to clipboard") {
            copy_session_id(&sid);
        }
        paste |= tool(ph::CLIPBOARD, "Paste from clipboard");
        ui.data_mut(|d| d.insert_temp(show_id, show));
        session_mark(
            ui,
            pos2(x + 2.0, y),
            &self.app.session_status,
            self.app.config.poesessid.is_some(),
        );
        // egui 0.29 has no built-in TextEdit context menu, so provide one.
        response.context_menu(|ui| {
            ui.style_mut().spacing.button_padding = vec2(12.0, 5.0);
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
    }

    fn search_section(&mut self, ui: &mut Ui, edits: &mut Edits) {
        section(ui, "Searching");
        let r = explained(ui, "Roll tolerance", "", tips::TOLERANCE);
        let mut tolerance = 100_u32.saturating_sub(self.app.config.filter_min_percent);
        let label = format!("{tolerance}%");
        // Commit only when adjusting finishes, so a drag fires one query.
        let (at, done) = scale(
            ui,
            r,
            "tolerance",
            tolerance as f32 / 20.0,
            20,
            &label,
            tips::TOLERANCE,
        );
        if let Some(at) = at {
            tolerance = (at * 20.0).round() as u32;
            self.app.config.filter_min_percent = 100 - tolerance.min(100);
        }
        edits.save |= done;
        edits.reseed |= done;

        let r = explained(ui, "Price estimate", "", tips::PRICING);
        let options: Vec<(&str, &str)> = PRICINGS
            .iter()
            .map(|(id, l)| (*l, tips::pricing(id)))
            .collect();
        let picked = PRICINGS
            .iter()
            .position(|(id, _)| *id == self.app.config.pricing);
        if let Some(i) = pick(ui, r, &options, picked, "pricing") {
            self.app.config.pricing = PRICINGS[i].0.to_string();
            edits.save = true;
        }
        if self.app.config.pricing == "median" {
            let r = explained(ui, "Median of", "", tips::MEDIAN);
            let options: Vec<(&str, &str)> = MEDIAN_SIZES
                .iter()
                .map(|(id, l)| (*l, tips::median_size(id)))
                .collect();
            let size = self.app.config.median_size.to_string();
            let picked = MEDIAN_SIZES.iter().position(|(id, _)| *id == size);
            if let Some(i) = pick(ui, r, &options, picked, "median-size") {
                self.app.config.median_size = MEDIAN_SIZES[i].0.parse().unwrap_or_default();
                edits.save = true;
            }
        }
        help(ui, self.app.config.pricing_help());

        let r = explained(ui, "Cache lifetime", "", tips::REUSE);
        let max = crate::config::MAX_CACHE_TTL_SECS;
        let ttl = self.app.config.cache_ttl_secs;
        let label = format!("{ttl} s");
        let at = ttl as f32 / max as f32;
        let (at, done) = scale(ui, r, "cache", at, 12, &label, tips::REUSE);
        if let Some(at) = at {
            self.app.config.cache_ttl_secs = (at * max as f32).round() as u32;
        }
        edits.save |= done;

        let implicits = &mut self.app.config.implicits_off_by_default;
        if ticked(
            ui,
            "Leave implicit mods unticked",
            tips::IMPLICITS,
            implicits,
        ) {
            edits.save = true;
            edits.reseed = true;
        }
    }

    fn popup_section(&mut self, ui: &mut Ui, edits: &mut Edits) {
        let t = active();
        section(ui, "Popup");
        let r = explained(ui, "Position", "", tips::POSITION);
        let picked = POSITION_MODES
            .iter()
            .position(|(id, _)| *id == self.app.config.position_mode)
            .or(Some(0));
        let options: Vec<(&str, &str)> = POSITION_MODES
            .iter()
            .map(|(id, l)| (*l, tips::position(id)))
            .collect();
        if let Some(i) = pick(ui, r, &options, picked, "position") {
            if self.app.config.position_mode != POSITION_MODES[i].0 {
                self.app.config.position_mode = POSITION_MODES[i].0.to_string();
                edits.save = true;
            }
        }
        if self.app.config.position_mode != "fixed" {
            return;
        }
        let mut x = r.left() + 140.0;
        for (name, value) in [
            ("x", &mut self.app.config.fixed_x),
            ("y", &mut self.app.config.fixed_y),
        ] {
            let at = pos2(x, r.top() + 20.5);
            let label = set(ui, at, Align::Min, name, form(13.0), t.ink);
            let words = ui.interact(
                label.expand(4.0),
                Id::unique(("about", name)),
                Sense::hover(),
            );
            tip(ui, &words, tips::FIXED);
            let place =
                Rect::from_min_size(pos2(label.right() + 6.0, r.top() + 4.0), vec2(58.0, 24.0));
            let hot = ui.rect_contains_pointer(place);
            white_box(ui, place, hot);
            let drag = egui::DragValue::new(value).speed(2);
            let layout = egui::Layout::left_to_right(Align::Center);
            edits.save |= paper::child(ui, place, layout, |ui| {
                ui.style_mut().drag_value_text_style = egui::TextStyle::Monospace;
                let widgets = &mut ui.visuals_mut().widgets;
                for w in [&mut widgets.inactive, &mut widgets.hovered] {
                    w.weak_bg_fill = Color32::TRANSPARENT;
                    w.bg_stroke = Stroke::NONE;
                }
                let response = ui.add_sized(place.size(), drag);
                tip(ui, &response, tips::FIXED);
                response.changed()
            });
            x = place.right() + 14.0;
        }
        help(
            ui,
            "Or drag any empty part of the popup to where you want it.",
        );
    }

    fn hotkey_section(&mut self, ui: &mut Ui, edits: &mut Edits) {
        section(ui, "Hotkeys");
        help(
            ui,
            "Click a key, then press the new combination. Esc cancels.",
        );
        let keys = [
            (
                HotkeySlot::Quick,
                "Price check",
                self.app.config.hotkey_quick.clone(),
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
        ];
        for (slot, label, current) in keys {
            let r = explained(ui, label, "", tips::hotkey(slot));
            let recording = self.app.recording_hotkey == Some(slot);
            if key_box(ui, r, label, &current, recording) {
                self.app.recording_hotkey = if recording { None } else { Some(slot) };
            }
            let (command, default) = match slot {
                HotkeySlot::Macro => (&mut self.app.config.f5_command, "/hideout"),
                HotkeySlot::Macro2 => (&mut self.app.config.macro2_command, "/exit"),
                _ => continue,
            };
            let x = r.left() + 146.0;
            let mut on = command.is_some();
            let mark = pos2(x + 8.0, r.top() + 16.0);
            let word = "types";
            let word_w = wide(ui, word, form(13.0));
            let hit =
                Rect::from_min_max(pos2(x - 4.0, r.top()), pos2(x + 26.0 + word_w, r.bottom()));
            let response = tick(ui, mark, hit, Id::unique(("macro-on", label)), &mut on);
            tip(ui, &response, tips::MACRO);
            if response.changed() {
                *command = on.then(|| default.to_string());
                edits.save = true;
            }
            let ink = if on { active().ink } else { active().soft };
            let at = pos2(x + 24.0, r.top() + 20.5);
            set(ui, at, Align::Min, word, form(13.0), ink);
            if let Some(text) = command {
                let from = at.x + word_w + 10.0;
                let place =
                    Rect::from_min_max(pos2(from, r.top() + 4.0), pos2(r.right(), r.top() + 28.0));
                let edited = text != default;
                let id = Id::unique(("macro", label));
                let response = field(ui, place, id, text, "chat command", edited);
                tip(ui, &response, tips::MACRO);
                edits.save |= response.changed();
            }
        }
        let focus = &mut self.app.config.require_poe2_focus;
        if ticked(
            ui,
            "Only fire hotkeys while POE2 is focused",
            tips::FOCUS,
            focus,
        ) {
            edits.save = true;
            self.app.hotkeys.apply_config(&self.app.config);
        }
        edits.save |= self.app.direct_keys(|on| {
            ticked(ui, "Read the keyboard directly", tips::DIRECT_KEYS, on);
        });
    }

    fn look_section(&mut self, ui: &mut Ui, edits: &mut Edits) {
        section(ui, "Paper and ink");
        let r = line(ui, 78.0);
        let shown = shown_colors(&self.app.config.theme);
        let all = presets(DEFAULT_PRESET);
        let gap = 14.0;
        let width = (r.width() - 2.0 * MARGIN - gap * (all.len() - 1) as f32) / all.len() as f32;
        for (i, preset) in all.into_iter().enumerate() {
            let x = r.left() + MARGIN + i as f32 * (width + gap);
            let place = Rect::from_min_size(pos2(x, r.top() + 10.0), vec2(width, 42.0));
            let on = shown_colors(&preset.theme) == shown;
            if sample(
                ui,
                place,
                preset.name,
                &Theme::from_config(&preset.theme),
                on,
            ) {
                self.app.config.theme = preset.theme;
                self.app.looks.ledger.swatch = None;
                edits.save = true;
            }
        }

        let r = explained(ui, "Opacity", "", tips::OPACITY);
        let percent = (self.app.config.theme.opacity.clamp(0.0, 1.0) * 100.0).round();
        // 30% floor so the popup can't vanish.
        let at = (percent - 30.0) / 70.0;
        let label = format!("{percent}%");
        let (moved, done) = scale(ui, r, "opacity", at, 7, &label, tips::OPACITY);
        if let Some(at) = moved {
            self.app.config.theme.opacity = (30.0 + at * 70.0).round() / 100.0;
        }
        edits.save |= done;
        self.colors(ui, edits);
        help(ui, "Colours can also be edited as #rrggbb in config.json.");
    }

    fn colors(&mut self, ui: &mut Ui, edits: &mut Edits) {
        let t = active();
        let shown = shown_colors(&self.app.config.theme);
        for pair in [[0, 1, 2], [3, 4, 5]] {
            let r = line(ui, 28.0);
            let step = (r.width() - 2.0 * MARGIN) / 3.0;
            for (column, i) in pair.into_iter().enumerate() {
                let x = r.left() + MARGIN + step * column as f32;
                let hit = Rect::from_min_size(pos2(x, r.top()), vec2(step - 6.0, r.height()));
                let response = ui
                    .interact(hit, Id::unique(("color", i)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                let patch = Rect::from_min_size(pos2(x, r.top() + 6.0), vec2(26.0, 16.0));
                let (name, about) = COLORS[i];
                tip(ui, &response, about);
                ui.painter().rect_filled(patch, 0.0, shown[i]);
                let edge = Stroke::new(if response.hovered() { 1.8 } else { 1.0_f32 }, t.ink);
                ui.painter()
                    .rect_stroke(patch, 0.0, edge, egui::StrokeKind::Middle);
                let at = pos2(patch.right() + 10.0, r.top() + 18.5);
                let word = set(ui, at, Align::Min, name, form(13.0), t.ink);
                let open = self
                    .app
                    .looks
                    .ledger
                    .swatch
                    .is_some_and(|(open, _)| open == i);
                if open {
                    ring(ui, word, t.pen, seed(i));
                }
                if response.clicked() {
                    let hsva = egui::ecolor::Hsva::from(shown[i]);
                    self.app.looks.ledger.swatch = (!open).then_some((i, [hsva.h, hsva.s, hsva.v]));
                }
            }
        }
        let mut moved = false;
        if let Some((i, mut hsv)) = self.app.looks.ledger.swatch {
            let names = ["Hue", "Strength", "Brightness"];
            for (k, name) in names.into_iter().enumerate() {
                let r = explained(ui, name, "", tips::SHADES[k]);
                let label = format!("{:.0}", hsv[k] * 100.0);
                let track = |u: f32| {
                    let mut c = hsv;
                    c[k] = u;
                    Color32::from(egui::ecolor::Hsva::new(c[0], c[1], c[2], 1.0))
                };
                tint_track(ui, r, &track);
                let (at, _) = scale(ui, r, name, hsv[k], 1, &label, "");
                if let Some(at) = at {
                    hsv[k] = at;
                    moved = true;
                }
            }
            if moved {
                self.app.looks.ledger.swatch = Some((i, hsv));
                let color = Color32::from(egui::ecolor::Hsva::new(hsv[0], hsv[1], hsv[2], 1.0));
                *self.color_slot(i) = to_hex(color);
            }
            let r = explained(ui, "Code", "", tips::HEX);
            let id = Id::unique("color-code");
            let place = Rect::from_min_size(pos2(r.left(), r.top() + 4.0), vec2(92.0, 24.0));
            let kept = ui.data(|d| d.get_temp::<String>(id));
            let mut code = kept
                .filter(|_| ui.memory(|m| m.has_focus(id)))
                .unwrap_or_else(|| to_hex(shown_colors(&self.app.config.theme)[i]));
            if field(ui, place, id, &mut code, "", false).changed() {
                if let Some(color) = parse_hex(code.trim()) {
                    let hsva = egui::ecolor::Hsva::from(color);
                    self.app.looks.ledger.swatch = Some((i, [hsva.h, hsva.s, hsva.v]));
                    *self.color_slot(i) = to_hex(color);
                    moved = true;
                }
            }
            ui.data_mut(|d| d.insert_temp(id, code));
        }
        // A drag changes the colour every frame; save once on release.
        let pending_id = Id::unique("settings-colour-save-pending");
        let pending = moved || ui.data(|d| d.get_temp::<bool>(pending_id).unwrap_or(false));
        let held = ui.input(|i| i.pointer.any_down());
        edits.save |= pending && !held;
        ui.data_mut(|d| d.insert_temp(pending_id, pending && held));
    }

    fn color_slot(&mut self, i: usize) -> &mut String {
        let theme = &mut self.app.config.theme;
        match i {
            0 => &mut theme.accent_gold,
            1 => &mut theme.affix_blue,
            2 => &mut theme.online_dot,
            3 => &mut theme.header_bg,
            4 => &mut theme.overlay_fill,
            _ => &mut theme.overlay_stroke,
        }
    }

    fn experimental_section(&mut self, ui: &mut Ui, edits: &mut Edits) {
        section(ui, EXPERIMENTAL);
        edits.save |= self.app.read_rewards(|on| {
            ticked(ui, READ_REWARDS, tips::READ_REWARDS, on);
        });
        help(ui, &self.app.read_rewards_note());
    }

    fn trouble_section(&mut self, ui: &mut Ui, edits: &mut Edits) {
        section(ui, "Updates and troubleshooting");
        let check = &mut self.app.config.update_check;
        edits.save |= ticked(ui, "Look for new versions", tips::UPDATES, check);
        edits.save |= ticked(
            ui,
            "Performance metrics in the log",
            tips::PERF,
            &mut self.app.config.perf_metrics,
        );
        let r = explained(ui, "Log level", "after a restart", tips::LOG_LEVEL);
        let picked = LOG_LEVELS
            .iter()
            .position(|id| *id == self.app.config.log_level)
            .or(Some(0));
        let options: Vec<(&str, &str)> = LOG_LEVELS
            .iter()
            .map(|id| (*id, tips::log_level(id)))
            .collect();
        if let Some(i) = pick(ui, r, &options, picked, "log-level") {
            if self.app.config.log_level != LOG_LEVELS[i] {
                self.app.config.log_level = LOG_LEVELS[i].to_string();
                edits.save = true;
                edits.restart = true;
            }
        }
    }
}

fn line(ui: &mut Ui, height: f32) -> Rect {
    let size = vec2(ui.max_rect().width(), height);
    ui.allocate_exact_size(size, Sense::hover()).0
}

fn section(ui: &mut Ui, title: &str) {
    let t = active();
    let r = line(ui, 38.0);
    let strip = r.with_min_y(r.top() + 9.0).with_max_y(r.bottom() - 6.0);
    ui.painter()
        .rect_filled(strip, 0.0, with_alpha(t.form, 0.17));
    rule(ui, strip.left()..=strip.right(), strip.top(), 1.0);
    heading(ui, pos2(strip.left() + MARGIN, strip.bottom() - 7.0), title);
}

fn labelled(ui: &mut Ui, label: &str, note: &str) -> Rect {
    let t = active();
    let r = line(ui, LINE_H);
    let left = r.left() + MARGIN;
    let base = if note.is_empty() { 20.5 } else { 15.0 };
    set(
        ui,
        pos2(left, r.top() + base),
        Align::Min,
        label,
        form(13.0),
        t.ink,
    );
    set(
        ui,
        pos2(left, r.top() + 28.0),
        Align::Min,
        note,
        form(11.0),
        t.soft,
    );
    Rect::from_min_max(
        pos2(left + LABEL_W, r.top()),
        pos2(r.right() - MARGIN - 6.0, r.bottom()),
    )
}

fn explained(ui: &mut Ui, label: &str, note: &str, about: &str) -> Rect {
    let r = labelled(ui, label, note);
    let words = r.with_min_x(r.left() - LABEL_W).with_max_x(r.left());
    let whole = ui.interact(words, Id::unique(("about", label)), Sense::hover());
    tip(ui, &whole, about);
    r
}

const HELP_LINES: usize = 12;

fn help(ui: &mut Ui, text: &str) {
    let width = ui.max_rect().width() - 2.0 * MARGIN - 6.0;
    let rows = lines_of(ui, text, form(12.0), width, HELP_LINES);
    let r = line(ui, rows as f32 * 15.0 + 8.0);
    let at = pos2(r.left() + MARGIN, r.top() + 13.0);
    set_block(ui, at, text, form(12.0), active().soft, width, HELP_LINES);
}

fn ticked(ui: &mut Ui, label: &str, hint: &str, on: &mut bool) -> bool {
    let t = active();
    let r = line(ui, 28.0);
    let left = r.left() + MARGIN;
    let at = pos2(left + 26.0, r.top() + 18.5);
    let word = set(ui, at, Align::Min, label, form(13.0), t.ink);
    let hit = Rect::from_min_max(pos2(left, r.top()), pos2(word.right() + 6.0, r.bottom()));
    let mark = pos2(left + 8.0, r.center().y);
    let response = tick(ui, mark, hit, Id::unique(("tick", label)), on);
    tip(ui, &response, hint);
    response.changed()
}

fn pick(
    ui: &Ui,
    r: Rect,
    options: &[(&str, &str)],
    picked: Option<usize>,
    id: &str,
) -> Option<usize> {
    let at = pos2(r.left() + 8.0, r.top() + 20.5);
    choose(
        ui,
        at,
        Align::Min,
        options,
        picked,
        Id::unique(("pick", id)),
    )
}

fn white_box(ui: &Ui, r: Rect, hot: bool) {
    let t = active();
    ui.painter().rect_filled(r, 0.0, t.field);
    let edge = if hot {
        t.form
    } else {
        with_alpha(t.form, 0.55)
    };
    ui.painter()
        .rect_stroke(r, 0.0, Stroke::new(1.0_f32, edge), egui::StrokeKind::Middle);
}

fn secret(ui: &mut Ui, r: Rect, id: Id, text: &mut String, hint: &str, hide: bool) -> Response {
    let t = active();
    let focused = ui.memory(|m| m.has_focus(id));
    white_box(ui, r, ui.rect_contains_pointer(r));
    if focused {
        ui.painter().rect_stroke(
            r,
            0.0,
            Stroke::new(1.8_f32, t.pen),
            egui::StrokeKind::Middle,
        );
    }
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .password(hide)
        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(7, 0)))
        .font(typed(13.0))
        .text_color(t.pen)
        .align(egui::Align2::LEFT_CENTER)
        .hint_text(field::hint(hint, form(12.0), t.field_soft));
    let layout = egui::Layout::left_to_right(Align::Center);
    paper::child(ui, r, layout, |ui| ui.add_sized(r.size(), edit))
}

fn key_box(ui: &Ui, r: Rect, label: &str, current: &str, recording: bool) -> bool {
    let t = active();
    let place = Rect::from_min_size(pos2(r.left(), r.top() + 4.0), vec2(124.0, 24.0));
    let response = ui
        .interact(place, Id::unique(("key", label)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    white_box(ui, place, response.hovered());
    let (text, font, color) = if recording {
        ui.painter().rect_stroke(
            place,
            0.0,
            Stroke::new(1.8_f32, t.pen),
            egui::StrokeKind::Middle,
        );
        ("press keys", form(13.0), t.pen)
    } else {
        (current, typed(14.0), t.field_ink)
    };
    let at = pos2(place.center().x, place.center().y + 4.5);
    set(ui, at, Align::Center, text, font, color);
    let hint = if recording {
        "Press the new key combo, or Esc to cancel"
    } else {
        "Click, then press the new key combo"
    };
    tip(ui, &response, hint);
    response.clicked()
}

fn track_of(r: Rect) -> Rect {
    Rect::from_min_max(
        pos2(r.left() + 6.0, r.top() + 8.0),
        pos2(r.right() - 58.0, r.top() + 24.0),
    )
}

fn tint_track(ui: &Ui, r: Rect, color: &dyn Fn(f32) -> Color32) {
    let track = track_of(r);
    let band = Rect::from_min_max(
        pos2(track.left(), track.bottom() - 9.0),
        pos2(track.right(), track.bottom() - 1.0),
    );
    let steps = 64_u8;
    let width = band.width() / f32::from(steps);
    for i in 0..steps {
        let x = band.left() + f32::from(i) * width;
        let part = Rect::from_min_size(pos2(x, band.top()), vec2(width + 0.5, band.height()));
        let u = f32::from(i) / f32::from(steps - 1);
        ui.painter().rect_filled(part, 0.0, color(u));
    }
}

fn scale(
    ui: &Ui,
    r: Rect,
    id: &str,
    at: f32,
    divisions: u8,
    label: &str,
    hint: &str,
) -> (Option<f32>, bool) {
    let t = active();
    let track = track_of(r);
    let hit = track.expand2(vec2(8.0, 4.0));
    let response = ui
        .interact(hit, Id::unique(("scale", id)), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal);
    let moved = (response.dragged() || response.clicked())
        .then(|| response.interact_pointer_pos())
        .flatten()
        .map(|p| ((p.x - track.left()) / track.width()).clamp(0.0, 1.0));
    let done = response.drag_stopped() || response.clicked();
    let at = moved.unwrap_or(at).clamp(0.0, 1.0);
    let foot = track.bottom() - 0.5;
    rule(ui, track.left()..=track.right(), foot, 1.0);
    for i in 0..=divisions {
        let x = track.left() + track.width() * f32::from(i) / f32::from(divisions);
        let tall = if i == 0 || i == divisions || i * 2 == divisions {
            8.0
        } else {
            5.0
        };
        ui.painter()
            .vline(x, foot - tall..=foot, Stroke::new(1.0_f32, t.form));
    }
    let x = track.left() + track.width() * at;
    let hot = response.hovered() || response.dragged();
    let width = if hot { 3.4 } else { 2.6_f32 };
    let mark = [
        pos2(x + 1.5, track.top() - 2.0),
        pos2(x - 0.5, track.bottom() + 4.0),
    ];
    ui.painter()
        .line_segment(mark, Stroke::new(width + 2.0, with_alpha(t.field, 0.9)));
    ui.painter().line_segment(mark, Stroke::new(width, t.pen));
    let value = pos2(r.right(), r.top() + 20.5);
    set(ui, value, Align::Max, label, typed(14.0), t.ink);
    if !response.dragged() {
        tip(ui, &response, hint);
    }
    (moved, done)
}

fn sample(ui: &Ui, r: Rect, name: &str, look: &Theme, on: bool) -> bool {
    let t = active();
    let hit = r.with_max_y(r.bottom() + 20.0);
    let response = ui
        .interact(hit, Id::unique(("preset", name)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    p.rect_filled(r, 0.0, look.sheets[0].to_opaque());
    p.rect_filled(r.with_max_y(r.top() + 8.0), 0.0, look.bar);
    let amount = Rect::from_min_max(
        pos2(r.left() + 7.0, r.top() + 14.0),
        pos2(r.center().x, r.bottom() - 7.0),
    );
    p.rect_filled(amount, 0.0, look.field);
    p.rect_stroke(
        amount,
        0.0,
        Stroke::new(1.0_f32, look.form),
        egui::StrokeKind::Middle,
    );
    for i in 0..3_u8 {
        let y = r.top() + 19.0 + f32::from(i) * 7.0;
        let ink = if i == 0 { look.mods } else { look.ink };
        p.hline(
            r.center().x + 9.0..=r.right() - 9.0 - 8.0 * f32::from(i % 2),
            y,
            Stroke::new(2.0_f32, ink),
        );
    }
    let at = pos2(amount.center().x, amount.bottom() - 4.5);
    set(ui, at, Align::Center, "19", bold(16.0), look.price);
    let edge = if response.hovered() { 2.0 } else { 1.0_f32 };
    ui.painter()
        .rect_stroke(r, 0.0, Stroke::new(edge, t.ink), egui::StrokeKind::Middle);
    let at = pos2(r.center().x, r.bottom() + 16.0);
    let word = set(ui, at, Align::Center, name, form(12.5), t.ink);
    if on {
        ring(ui, word, t.pen, seed(name));
    }
    tip(ui, &response, tips::PRESETS);
    response.clicked()
}

fn session_mark(ui: &Ui, center: egui::Pos2, status: &SessionCheck, stored: bool) {
    let t = active();
    let (glyph, color, hint) = match status {
        // A stored session is not a verified one until it validates by itself.
        SessionCheck::Idle if !stored => return,
        SessionCheck::Idle => (
            ph::CHECK_CIRCLE,
            t.soft,
            "Session set. It validates by itself.".to_string(),
        ),
        SessionCheck::Checking => (
            ph::HOURGLASS_MEDIUM,
            t.soft,
            "Checking session…".to_string(),
        ),
        SessionCheck::Valid(account) => (
            ph::CHECK_CIRCLE,
            t.online,
            account
                .as_ref()
                .map_or("Valid".to_string(), |name| format!("Valid: {name}")),
        ),
        SessionCheck::Invalid => (ph::X_CIRCLE, t.red, SESSION_REFUSED.to_string()),
        SessionCheck::Malformed => (
            ph::X_CIRCLE,
            t.red,
            "Not a POESESSID (need 32 hex chars). Paste only the cookie value: no \
             \"POESESSID=\" prefix, quotes, or spaces."
                .to_string(),
        ),
        SessionCheck::Unknown => (
            ph::WARNING,
            t.red,
            "Couldn't verify (network). The session may still be fine.".to_string(),
        ),
    };
    let rect = Rect::from_center_size(center, vec2(24.0, 24.0));
    let response = ui.interact(rect, Id::unique("session-mark"), Sense::hover());
    ui.painter().text(
        center,
        egui::Align2::CENTER_CENTER,
        glyph,
        form(18.0),
        color,
    );
    tip(ui, &response, &hint);
}
