use egui::{pos2, vec2, Align2, Color32, CursorIcon, Id, Rect, Sense, Shape, Stroke, Ui};
use egui_phosphor::regular as ph;

use super::Screens;
use crate::asking::{MEDIAN_SIZES, PRICINGS};
use crate::config::{Config, MAX_CACHE_TTL_SECS};
use crate::looks::common::colors::{parse_hex, presets, to_hex};
use crate::looks::common::tips;
use crate::looks::common::updates::update_link;
use crate::looks::common::{
    copy_session_id, field, session_help, EXPERIMENTAL, READ_REWARDS, SESSION_REFUSED,
};
use crate::looks::LOOK_TIP;
use crate::model::SessionCheck;
use crate::HotkeySlot;

use super::gauge::{Dial, Side};
use super::kit::{
    self, block, bold, cap, field, fit, icon_key, line, mix, picker, picker_key, plate_key, put,
    regular, tip, word_key, Opens,
};
use super::theme::{ink, opaque, Theme, BAD, WARN};
use super::SETTINGS_WIDTH;

const DEFAULT_PRESET: &str = "Cockpit";
const RESTART_NOTE: &str = "Realm / log level apply after a restart.";

const HEIGHT: f32 = 338.0;
const NOTICE: f32 = 80.0;
const ROW: f32 = 31.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Search,
    Session,
    Popup,
    Keys,
    Look,
    Experimental,
}

const PAGES: &[(Page, &str)] = &[
    (Page::Search, "Search"),
    (Page::Session, "Session"),
    (Page::Popup, "Popup"),
    (Page::Keys, "Keys"),
    (Page::Look, "Colours"),
    (Page::Experimental, EXPERIMENTAL),
];

const TRADE_STATUSES: &[(&str, &str)] = &[
    ("securable", "Instant Buyout"),
    ("online", "Online (In Person)"),
    ("available", "Online + Buyout"),
    ("any", "Any"),
];

const REALMS: &[(&str, &str)] = &[("pc", "PC"), ("sony", "PlayStation"), ("xbox", "Xbox")];

const POSITION_MODES: &[(&str, &str)] = &[("center", "Centred"), ("fixed", "Fixed")];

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

const COLOUR_TIPS: [&str; 6] = [
    "The pointer on the price dial, and highlights such as switches, sliders and list arrows.",
    "The colour of ordinary mods, on the item and in the search filters.",
    "The lamp beside sellers who are online, and the ticks that show something worked.",
    "The face of the dial and open lists, if light or dark like Panel; if not, Panel is used.",
    "The background behind the settings and listings; the text turns light or dark to suit it.",
    "The thick rim round the dial, and the border round the panel and open lists.",
];

#[derive(Default)]
struct Edits {
    changed: bool,
    requery: bool,
    reseed: bool,
    restart: bool,
}

struct Sheet {
    dial: Dial,
    right: f32,
    y: f32,
}

impl Sheet {
    fn left(&self, y: f32) -> f32 {
        self.dial.c.x + self.dial.reach(y, 26.0)
    }

    fn row(&mut self, h: f32) -> Rect {
        let mid = self.y + h / 2.0;
        let rect = Rect::from_min_max(pos2(self.left(mid), self.y), pos2(self.right, self.y + h));
        self.y += h;
        rect
    }

    fn label(&mut self, ui: &Ui, text: &str, help: &str) -> Rect {
        let ink = ink();
        let rect = self.row(ROW);
        let words = line(ui, text, regular(14.0), ink.mark);
        let words = put(ui.painter(), Align2::LEFT_CENTER, rect.left_center(), words);
        if !help.is_empty() {
            let resp = ui.interact(
                words.expand(4.0),
                Id::unique(("help", text)),
                Sense::hover(),
            );
            tip(ui, &resp, help);
        }
        rect.with_min_x(words.right() + 10.0)
    }

    fn note(&mut self, ui: &Ui, text: &str) {
        let x = self.left(self.dial.c.y).max(self.left(self.y));
        let words = block(ui, text, regular(12.5), ink().dim, (self.right - x, 10));
        let at = pos2(self.left(self.y + 10.0), self.y + 2.0);
        let rect = put(ui.painter(), Align2::LEFT_TOP, at, words);
        self.y = rect.bottom() + 8.0;
    }
}

fn aside(ui: &Ui, rect: Rect, text: &str) {
    let words = line(ui, text, regular(12.5), ink().dim);
    put(ui.painter(), Align2::LEFT_CENTER, rect.left_center(), words);
}

fn pick(
    ui: &Ui,
    rect: Rect,
    id: &str,
    current: &str,
    options: &[(&str, &str)],
    help: fn(&str) -> &'static str,
) -> Option<String> {
    let shown = options
        .iter()
        .find(|(i, _)| *i == current)
        .map_or(current, |(_, l)| *l);
    let at = rect.right_center() + vec2(8.0, 0.0);
    let key = picker_key(ui, Align2::RIGHT_CENTER, at, shown, id, 210.0);
    if !help(current).is_empty() && !egui::Popup::is_any_open(ui.ctx()) {
        tip(ui, &key, help(current));
    }
    let list: Vec<(String, bool)> = options
        .iter()
        .map(|(i, l)| ((*l).to_string(), *i == current))
        .collect();
    let area = kit::bounds(ui.ctx());
    let opens = if rect.center().y > area.center().y {
        Opens::Up
    } else {
        Opens::Down
    };
    picker(ui, &key, opens, &list, |i| {
        Some(help(options[i].0)).filter(|words| !words.is_empty())
    })
    .map(|i| options[i].0.to_string())
    .filter(|id| id != current)
}

fn switch(ui: &Ui, rect: Rect, id: &str, on: &mut bool) -> egui::Response {
    let ink = ink();
    let slot = Rect::from_center_size(rect.right_center() - vec2(20.0, 0.0), vec2(40.0, 20.0));
    let resp = ui
        .interact(slot.expand(4.0), Id::unique(("switch", id)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        *on = !*on;
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.1);
    let p = ui.painter();
    p.rect_filled(slot, 10.0, mix(ink.faint, ink.accent, t));
    let knob = pos2(
        egui::lerp(slot.left() + 10.0..=slot.right() - 10.0, t),
        slot.center().y,
    );
    p.circle_filled(knob, 7.0, mix(ink.dim, ink.dial, t));
    resp
}

struct Moved {
    moved: bool,
    settled: bool,
}

fn fader(
    ui: &Ui,
    rect: Rect,
    id: &str,
    value: &mut u32,
    (lo, hi): (u32, u32),
    unit: &str,
) -> Moved {
    let ink = ink();
    let track = Rect::from_min_max(
        pos2(rect.right() - 196.0, rect.center().y - 9.0),
        pos2(rect.right() - 50.0, rect.center().y + 9.0),
    );
    let resp = ui
        .interact(
            track.expand2(vec2(6.0, 0.0)),
            Id::unique(id),
            Sense::click_and_drag(),
        )
        .on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal);
    let before = *value;
    if let Some(at) = resp.interact_pointer_pos() {
        let t = ((at.x - track.left()) / track.width()).clamp(0.0, 1.0);
        *value = lo + ((hi - lo) as f32 * t).round() as u32;
    }
    let t = (*value - lo.min(*value)) as f32 / (hi - lo) as f32;
    let x = egui::lerp(track.x_range(), t.min(1.0));
    let y = track.center().y;
    let p = ui.painter();
    p.hline(track.x_range(), y, Stroke::new(2.0_f32, ink.faint));
    p.hline(track.left()..=x, y, Stroke::new(2.0_f32, ink.mark));
    cap(p, pos2(x, y), resp.hovered() || resp.dragged());
    let words = line(ui, format!("{value}{unit}"), bold(14.0), ink.mark);
    put(p, Align2::RIGHT_CENTER, rect.right_center(), words);
    Moved {
        moved: *value != before,
        settled: resp.drag_stopped() || resp.clicked(),
    }
}

fn number(ui: &mut Ui, rect: Rect, id: &str, value: &mut i32) -> bool {
    let id = Id::unique(id);
    let draft = ui.data(|d| d.get_temp::<String>(id));
    let focused = ui.memory(|m| m.has_focus(id));
    let mut text = draft
        .filter(|_| focused)
        .unwrap_or_else(|| value.to_string());
    let changed = field(ui, rect, id, &mut text, "0").response.changed();
    let parsed = text.trim().parse::<i32>().ok();
    ui.data_mut(|d| d.insert_temp(id, text));
    match parsed.filter(|v| changed && *v != *value) {
        Some(v) => {
            *value = v;
            true
        }
        None => false,
    }
}

impl Screens<'_> {
    /// Render the settings surface body. Call [`pump`](Self::pump) first.
    pub(super) fn settings_content(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        super::theme::set_active(self.theme);
        kit::set_overhang(ui, 7.0, HEIGHT / 2.0);
        // Esc closes the settings panel when it has focus (via Wayland).
        let listing = egui::Popup::is_any_open(ui.ctx());
        if !listing && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.app.settings_close_requested = true;
        }
        let invalid = self.app.config_file.invalid().map(str::to_owned);
        let extra = if invalid.is_some() { NOTICE } else { 0.0 };
        let size = vec2(SETTINGS_WIDTH as f32, HEIGHT + extra);
        let (full, _) = ui.allocate_exact_size(size, Sense::hover());
        let dial = Dial {
            c: full.min + vec2(HEIGHT / 2.0, HEIGHT / 2.0),
            r: HEIGHT / 2.0,
        };
        dial.paint_body(ui.painter());
        let page = self.selector(ui, &dial);

        let ink = ink();
        let mut sheet = Sheet {
            dial,
            right: full.right() - 26.0,
            y: full.top() + 56.0,
        };
        let head = pos2(sheet.left(full.top() + 34.0), full.top() + 32.0);
        let title = PAGES
            .iter()
            .find(|(p, _)| *p == page)
            .map_or("", |(_, l)| *l);
        let title = line(ui, title, bold(18.0), ink.mark);
        put(ui.painter(), Align2::LEFT_CENTER, head, title);
        let at = pos2(full.right() - 27.0, full.top() + 30.0);
        let close = icon_key(ui, at, ph::X, "close", false);
        tip(ui, &close, "Close (Esc)");
        self.app.settings_close_requested |= close.clicked();
        let at = at - vec2(22.0, 0.0);
        let label = self.app.config.look.label();
        let look = plate_key(ui, Align2::RIGHT_CENTER, at, label, "look");
        tip(ui, &look, LOOK_TIP);
        if look.clicked() {
            self.app.open_look_picker();
        }

        let mut edits = Edits::default();
        match page {
            Page::Search => self.search_page(ui, &mut sheet, &mut edits),
            Page::Session => self.session_page(ui, &mut sheet, &mut edits, &ctx),
            Page::Popup => self.popup_page(ui, &mut sheet, &mut edits),
            Page::Keys => self.keys_page(ui, &mut sheet, &mut edits),
            Page::Look => self.look_page(ui, &mut sheet, &mut edits),
            Page::Experimental => self.experimental_page(ui, &mut sheet, &mut edits),
        }

        let y = full.top() + HEIGHT - 27.0;
        let x = sheet.left(y);
        let update = self.app.update_note();
        let update = update.filter(|_| self.app.settings_note.is_none() && invalid.is_none());
        let (words, color) = match (&self.app.settings_note, &update) {
            (Some(note), _) => (note.clone(), WARN),
            (None, Some(update)) => (update.clone(), ink.mark),
            (None, None) if invalid.is_some() => (String::new(), ink.dim),
            (None, None) => (Config::path().display().to_string(), ink.dim),
        };
        let version = line(
            ui,
            concat!("v", env!("APP_VERSION")),
            regular(12.5),
            ink.dim,
        );
        let version = put(
            ui.painter(),
            Align2::RIGHT_CENTER,
            pos2(sheet.right, y),
            version,
        );
        let room = version.left() - 14.0 - x;
        let foot = fit(ui, words.clone(), regular(12.5), color, room);
        let help = match &self.app.settings_note {
            Some(_) => words,
            None if foot.elided => format!("{words}\n\n{}", tips::CONFIG_FILE),
            None => tips::CONFIG_FILE.to_string(),
        };
        let foot = put(ui.painter(), Align2::LEFT_CENTER, pos2(x, y), foot);
        if update.is_some() {
            tip(ui, &update_link(ui, foot), tips::GET_UPDATE);
        } else {
            let resp = ui.interact(foot, Id::unique("foot"), Sense::hover());
            tip(ui, &resp, help);
        }
        if let Some(error) = invalid {
            let left = full.left() + HEIGHT / 2.0 + 22.0;
            let top = full.top() + HEIGHT - 4.0;
            let area = Rect::from_min_max(pos2(left, top), pos2(sheet.right, top + NOTICE - 10.0));
            self.config_invalid_notice(ui, area, &error);
        }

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

    fn selector(&mut self, ui: &Ui, dial: &Dial) -> Page {
        let ink = ink();
        let middle = (PAGES.len() - 1) as f32 / 2.0;
        let angle = |i: usize| (middle - i as f32) * 20.0_f32.to_radians();
        let id = Id::unique("settings-page");
        let mut current = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or(0);
        for (i, (_, word)) in PAGES.iter().enumerate() {
            let on = current == i;
            let at = dial.at(Side::Right, angle(i), dial.face() - 16.0);
            let hit = Rect::from_min_max(at - vec2(84.0, 19.0), at + vec2(8.0, 19.0));
            let resp = ui
                .interact(hit, Id::unique(("settings", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.clicked() {
                current = i;
                ui.data_mut(|d| d.insert_temp(id, i));
                self.app.recording_hotkey = None;
            }
            let color = if on || resp.hovered() {
                ink.mark
            } else {
                ink.dim
            };
            let font = if on { bold(16.0) } else { regular(15.0) };
            let words = line(ui, *word, font, color);
            put(ui.painter(), Align2::RIGHT_CENTER, at, words);
            let tick = if on {
                ink.accent
            } else {
                mix(ink.dial, ink.mark, 0.4)
            };
            let (from, to) = (dial.face() - 9.0, dial.face() - 3.0);
            ui.painter().line_segment(
                [
                    dial.at(Side::Right, angle(i), from),
                    dial.at(Side::Right, angle(i), to),
                ],
                Stroke::new(if on { 4.0_f32 } else { 1.5 }, tick),
            );
        }
        let turn = ui
            .ctx()
            .animate_value_with_time(Id::unique("selector"), angle(current), 0.14);
        let hub = Dial {
            c: dial.c - vec2(46.0, 0.0),
            r: 56.0,
        };
        let p = ui.painter();
        p.circle_filled(hub.c, hub.r, mix(ink.dial, ink.mark, 0.1));
        p.circle_stroke(
            hub.c,
            hub.r,
            Stroke::new(1.5_f32, mix(ink.dial, ink.mark, 0.35)),
        );
        let target = dial.at(Side::Right, turn, dial.face() - 90.0);
        let aim = (target - hub.c).normalized();
        let side = vec2(-aim.y, aim.x);
        let bar = |near: f32, far: f32, half: f32| {
            vec![
                hub.c + aim * near + side * half,
                hub.c + aim * far + side * half,
                hub.c + aim * far - side * half,
                hub.c + aim * near - side * half,
            ]
        };
        let grip = mix(ink.dial, ink.mark, 0.28);
        p.add(Shape::convex_polygon(
            bar(-50.0, 50.0, 11.0),
            grip,
            Stroke::NONE,
        ));
        p.add(Shape::convex_polygon(
            bar(26.0, 50.0, 2.0),
            ink.accent,
            Stroke::NONE,
        ));
        PAGES[current].0
    }

    fn search_page(&mut self, ui: &Ui, sheet: &mut Sheet, edits: &mut Edits) {
        let rect = sheet.label(ui, "League", tips::LEAGUE);
        if self.app.leagues.is_empty() {
            let league = fit(
                ui,
                &self.app.config.league,
                regular(13.5),
                ink().dim,
                rect.width(),
            );
            put(
                ui.painter(),
                Align2::RIGHT_CENTER,
                rect.right_center(),
                league,
            );
        } else {
            let options: Vec<(&str, &str)> = self
                .app
                .leagues
                .iter()
                .map(|l| (l.id.as_str(), l.text.as_str()))
                .collect();
            if let Some(id) = pick(
                ui,
                rect,
                "league",
                &self.app.config.league,
                &options,
                |_| "",
            ) {
                self.app.config.league = id;
                // An explicit pick pins the league (stops auto-resolve).
                self.app.config.league_pinned = true;
                self.app.client.set_league(self.app.config.league.clone());
                edits.changed = true;
                edits.requery = true;
            }
        }

        let rect = sheet.label(ui, "Realm", tips::REALM);
        aside(ui, rect, "after a restart");
        let current = self.app.config.realm.clone().unwrap_or_else(|| "pc".into());
        if let Some(id) = pick(ui, rect, "realm", &current, REALMS, |_| "") {
            self.app.config.realm = (id != "pc").then_some(id);
            edits.changed = true;
            edits.restart = true;
        }

        let rect = sheet.label(ui, "Listings", tips::SELLERS);
        if let Some(id) = pick(
            ui,
            rect,
            "status",
            &self.app.config.trade_status,
            TRADE_STATUSES,
            tips::sellers,
        ) {
            self.app.config.trade_status = id;
            edits.changed = true;
            edits.requery = true;
        }

        let rect = sheet.label(ui, "Roll tolerance", tips::TOLERANCE);
        let mut tolerance = 100_u32.saturating_sub(self.app.config.filter_min_percent);
        let drag = fader(ui, rect, "tolerance", &mut tolerance, (0, 20), "%");
        if drag.moved {
            self.app.config.filter_min_percent = 100 - tolerance.min(100);
        }
        // Commit only when adjusting finishes, so a drag fires one query.
        if drag.settled {
            edits.changed = true;
            edits.reseed = true;
        }

        let rect = sheet.label(ui, "Price estimate", tips::PRICING);
        if let Some(id) = pick(
            ui,
            rect,
            "pricing",
            &self.app.config.pricing,
            PRICINGS,
            tips::pricing,
        ) {
            self.app.config.pricing = id;
            edits.changed = true;
        }
        if self.app.config.pricing == "median" {
            let rect = sheet.label(ui, "Median of", tips::MEDIAN);
            let size = self.app.config.median_size.to_string();
            if let Some(id) = pick(ui, rect, "median", &size, MEDIAN_SIZES, tips::median_size) {
                self.app.config.median_size = id.parse().unwrap_or_default();
                edits.changed = true;
            }
        }

        let rect = sheet.label(ui, "Reuse a result for", tips::REUSE);
        let secs = &mut self.app.config.cache_ttl_secs;
        let drag = fader(ui, rect, "cache", secs, (0, MAX_CACHE_TTL_SECS), " s");
        edits.changed |= drag.settled;

        let rect = sheet.label(ui, "Implicit mods start switched off", tips::IMPLICITS);
        if switch(
            ui,
            rect,
            "implicits",
            &mut self.app.config.implicits_off_by_default,
        )
        .clicked()
        {
            edits.changed = true;
            edits.reseed = true;
        }
    }

    fn session_page(
        &mut self,
        ui: &mut Ui,
        sheet: &mut Sheet,
        edits: &mut Edits,
        ctx: &egui::Context,
    ) {
        let rect = sheet.label(ui, "POESESSID", tips::SESSION);
        let mut sid = self.app.config.poesessid.clone().unwrap_or_default();
        let show_id = Id::unique("show-poesessid");
        let mut show = ui.data(|d| d.get_temp::<bool>(show_id).unwrap_or(false));
        let mut x = rect.right() - 9.0;
        let mut paste = false;
        let eye = if show { ph::EYE_SLASH } else { ph::EYE };
        for (icon, word) in [
            (ph::CLIPBOARD, "Paste from clipboard"),
            (ph::COPY, "Copy to clipboard"),
            (eye, if show { "Hide" } else { "Show" }),
        ] {
            let key = icon_key(ui, pos2(x, rect.center().y), icon, word, false);
            tip(ui, &key, word);
            if key.clicked() {
                match icon {
                    ph::CLIPBOARD => paste = true,
                    ph::COPY => copy_session_id(&sid),
                    _ => {
                        show = !show;
                        ui.data_mut(|d| d.insert_temp(show_id, show));
                    }
                }
            }
            x -= 28.0;
        }
        session_lamp(
            ui,
            pos2(x, rect.center().y),
            &self.app.session_status,
            self.app.config.poesessid.is_some(),
        );
        let slot = Rect::from_min_max(
            pos2(rect.left(), rect.center().y - 12.0),
            pos2(x - 14.0, rect.center().y + 12.0),
        );
        let out = secret(ui, slot, "poesessid", &mut sid, "session cookie", show);
        let mut edited = out.changed();
        // egui 0.29 has no built-in TextEdit context menu, so provide one.
        out.context_menu(|ui| {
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
        sheet.note(ui, &session_help().replace("\n\n", "\n"));
        sheet.y += 4.0;

        let rect = sheet.label(ui, "Get past Cloudflare", tips::CLOUDFLARE);
        let mut pushed =
            switch(ui, rect, "impersonate", &mut self.app.config.impersonate).clicked();
        if self.app.config.impersonate {
            let rect = sheet.label(ui, "cf_clearance", tips::CLEARANCE);
            let mut cf = self.app.config.cf_clearance.clone().unwrap_or_default();
            let slot = rect.shrink2(vec2(0.0, 3.5));
            if secret(ui, slot, "cf-clearance", &mut cf, "cookie value", false).changed() {
                let trimmed = cf.trim().to_string();
                self.app.config.cf_clearance = (!trimmed.is_empty()).then_some(trimmed);
                pushed = true;
            }
            sheet.note(
                ui,
                "Found beside POESESSID. Paste it again every few hours.",
            );
        }
        if pushed {
            edits.changed = true;
            self.app.push_impersonate_settings();
        }
    }

    fn popup_page(&mut self, ui: &mut Ui, sheet: &mut Sheet, edits: &mut Edits) {
        let rect = sheet.label(ui, "Position", tips::POSITION);
        if let Some(id) = pick(
            ui,
            rect,
            "position",
            &self.app.config.position_mode,
            POSITION_MODES,
            tips::position,
        ) {
            self.app.config.position_mode = id;
            edits.changed = true;
        }
        if self.app.config.position_mode == "fixed" {
            let rect = sheet.label(ui, "From the top left", tips::FIXED);
            let slot = |n: f32| {
                let at = rect.right_center() - vec2(52.0 + n * 92.0, 12.0);
                Rect::from_min_size(at, vec2(52.0, 24.0))
            };
            for (n, name, value) in [
                (1.0, "x", &mut self.app.config.fixed_x),
                (0.0, "y", &mut self.app.config.fixed_y),
            ] {
                let slot = slot(n);
                let at = slot.left_center() - vec2(8.0, 0.0);
                let word = line(ui, name, regular(13.5), ink().dim);
                put(ui.painter(), Align2::RIGHT_CENTER, at, word);
                edits.changed |= number(ui, slot, name, value);
            }
        }
        if self.app.config.position_mode != "fixed" {
            sheet.note(
                ui,
                "Dragging any empty part of the popup moves it and keeps it there.",
            );
            sheet.y += 4.0;
        }

        let rect = sheet.label(ui, "Hotkeys only while POE2 is focused", tips::FOCUS);
        if switch(ui, rect, "focus", &mut self.app.config.require_poe2_focus).clicked() {
            edits.changed = true;
            self.app.hotkeys.apply_config(&self.app.config);
        }
        let rect = sheet.label(ui, "Read the keyboard directly", tips::DIRECT_KEYS);
        edits.changed |= self.app.direct_keys(|on| {
            switch(ui, rect, "direct-keys", on);
        });
        let rect = sheet.label(ui, "Look for new versions", tips::UPDATES);
        let check = &mut self.app.config.update_check;
        edits.changed |= switch(ui, rect, "updates", check).clicked();
        let rect = sheet.label(ui, "Log performance", tips::PERF);
        edits.changed |= switch(ui, rect, "perf", &mut self.app.config.perf_metrics).clicked();

        let rect = sheet.label(ui, "Log level", tips::LOG_LEVEL);
        aside(ui, rect, "after a restart");
        if let Some(id) = pick(
            ui,
            rect,
            "log-level",
            &self.app.config.log_level,
            LOG_LEVELS,
            tips::log_level,
        ) {
            self.app.config.log_level = id;
            edits.changed = true;
            edits.restart = true;
        }
    }

    fn keys_page(&mut self, ui: &mut Ui, sheet: &mut Sheet, edits: &mut Edits) {
        let c = &self.app.config;
        let rows = [
            (HotkeySlot::Quick, "Price an item", c.hotkey_quick.clone()),
            (HotkeySlot::Close, "Close the popup", c.hotkey_close.clone()),
            (HotkeySlot::Settings, "Settings", c.hotkey_settings.clone()),
            (HotkeySlot::Macro, "Hideout macro", c.hotkey_macro.clone()),
            (HotkeySlot::Macro2, "Exit macro", c.hotkey_macro2.clone()),
        ];
        for (slot, label, current) in rows {
            let rect = sheet.label(ui, label, tips::hotkey(slot));
            let command = match slot {
                HotkeySlot::Macro => Some((&mut self.app.config.f5_command, "/hideout")),
                HotkeySlot::Macro2 => Some((&mut self.app.config.macro2_command, "/exit")),
                _ => None,
            };
            let mut key_right = rect.right();
            if let Some((command, usual)) = command {
                key_right -= 158.0;
                let mut on = command.is_some();
                let toggle = switch(ui, rect, label, &mut on);
                tip(ui, &toggle, tips::MACRO);
                if toggle.clicked() {
                    *command = on.then(|| usual.to_string());
                    edits.changed = true;
                }
                if let Some(cmd) = command {
                    let min = pos2(key_right + 10.0, rect.center().y - 12.0);
                    let slot = Rect::from_min_size(min, vec2(98.0, 24.0));
                    let out = field(ui, slot, Id::unique(("macro", label)), cmd, usual);
                    tip(ui, &out.response, tips::MACRO);
                    edits.changed |= out.response.changed();
                }
            }
            let recording = self.app.recording_hotkey == Some(slot);
            let at = pos2(key_right, rect.center().y);
            if hotkey_key(ui, at, label, &current, recording) {
                self.app.recording_hotkey = if recording { None } else { Some(slot) };
            }
        }
        sheet.y += 4.0;
        sheet.note(
            ui,
            "Click a key, then press the new one. Esc cancels. The macros type their text into \
             the game's chat.",
        );
    }

    fn experimental_page(&mut self, ui: &mut Ui, sheet: &mut Sheet, edits: &mut Edits) {
        let rect = sheet.label(ui, READ_REWARDS, tips::READ_REWARDS);
        edits.changed |= self.app.read_rewards(|on| {
            switch(ui, rect, "read-rewards", on);
        });
        sheet.note(ui, &self.app.read_rewards_note());
    }

    fn look_page(&mut self, ui: &mut Ui, sheet: &mut Sheet, edits: &mut Edits) {
        let ink = ink();
        let rect = sheet.row(ROW);
        let mut x = rect.left() - 7.0;
        for preset in presets(DEFAULT_PRESET) {
            let at = pos2(x, rect.center().y);
            let on = Theme::from_config(&preset.theme) == self.theme;
            let key = word_key(ui, Align2::LEFT_CENTER, at, preset.name, preset.name, on);
            tip(ui, &key, tips::PRESETS);
            if key.clicked() {
                self.app.config.theme = preset.theme;
                edits.changed = true;
            }
            x = key.rect.right();
        }

        let rect = sheet.label(ui, "Opacity", tips::OPACITY);
        let mut pct = (self.app.config.theme.opacity.clamp(0.0, 1.0) * 100.0).round() as u32;
        // 30% floor so the popup can't vanish.
        let drag = fader(ui, rect, "opacity", &mut pct, (30, 100), "%");
        if drag.moved {
            self.app.config.theme.opacity = pct as f32 / 100.0;
        }
        edits.changed |= drag.settled;
        sheet.y += 4.0;

        let shown = Theme::from_config(&self.app.config.theme);
        let theme = &mut self.app.config.theme;
        let mut rows: [(&str, &mut String, Color32); 6] = [
            ("Pointer", &mut theme.accent_gold, shown.accent_gold),
            ("Mod text", &mut theme.affix_blue, shown.affix_blue),
            ("Online lamp", &mut theme.online_dot, shown.online_dot),
            ("Dial", &mut theme.header_bg, shown.header_bg),
            ("Panel", &mut theme.overlay_fill, shown.overlay_fill),
            ("Frame", &mut theme.overlay_stroke, shown.overlay_stroke),
        ];
        let chosen_id = Id::unique("colour-row");
        let mut chosen = ui.data(|d| d.get_temp::<usize>(chosen_id)).unwrap_or(0);
        let top = sheet.y;
        for (i, (label, _, color)) in rows.iter().enumerate() {
            let rect = sheet.row(25.0);
            let hit = Rect::from_min_size(rect.min - vec2(5.0, 0.0), vec2(126.0, 25.0));
            let resp = ui
                .interact(hit, Id::unique(("colour", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            tip(ui, &resp, COLOUR_TIPS[i]);
            if resp.clicked() {
                chosen = i;
                ui.data_mut(|d| d.insert_temp(chosen_id, i));
            }
            let on = chosen == i;
            let at = rect.left_center() + vec2(9.0, 0.0);
            let rim = if on { ink.accent } else { ink.dim };
            let width = if on { 2.0_f32 } else { 1.0 };
            ui.painter()
                .circle(at, 7.5, opaque(*color), Stroke::new(width, rim));
            let font = if on { bold(13.5) } else { regular(13.5) };
            let color = if on || resp.hovered() {
                ink.mark
            } else {
                ink.dim
            };
            let words = line(ui, *label, font, color);
            let at = at + vec2(16.0, 0.0);
            put(ui.painter(), Align2::LEFT_CENTER, at, words);
        }
        let (_, hex, color) = &mut rows[chosen];
        let area = Rect::from_min_max(
            pos2(sheet.right - 214.0, top + 2.0),
            pos2(sheet.right, top + 146.0),
        );
        let mixed = colour_mixer(ui, area, chosen, hex, *color);
        // A drag changes the colour every frame; save once on release.
        let pending_id = Id::unique("settings-colour-save-pending");
        let pending = mixed || ui.data(|d| d.get_temp::<bool>(pending_id).unwrap_or(false));
        let held = ui.input(|i| i.pointer.any_down());
        edits.changed |= pending && !held;
        ui.data_mut(|d| d.insert_temp(pending_id, pending && held));
    }

    fn config_invalid_notice(&mut self, ui: &Ui, area: Rect, error: &str) {
        let words = format!(
            "{} config.json is invalid, so changes here aren't being saved. Fix the file, or \
             overwrite it with the current settings.",
            ph::WARNING
        );
        let width = area.width() - 150.0;
        let words = block(ui, words, regular(13.0), WARN, (width, 3));
        let words = put(ui.painter(), Align2::LEFT_TOP, area.min, words);
        let detail = fit(ui, error, regular(12.5), ink().dim, width);
        let at = words.left_bottom() + vec2(0.0, 4.0);
        let detail = put(ui.painter(), Align2::LEFT_TOP, at, detail);
        let resp = ui.interact(detail, Id::unique("config-error"), Sense::hover());
        tip(ui, &resp, error);
        let at = pos2(area.right(), words.center().y);
        let key = plate_key(ui, Align2::RIGHT_CENTER, at, "Overwrite", "overwrite");
        tip(ui, &key, "The invalid file is backed up first");
        if key.clicked() {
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
}

fn secret(
    ui: &mut Ui,
    rect: Rect,
    id: &str,
    text: &mut String,
    hint: &str,
    show: bool,
) -> egui::Response {
    let ink = ink();
    ui.painter().rect_filled(rect, 4.0, ink.faint);
    let edit = egui::TextEdit::singleline(text)
        .id(Id::unique(id))
        .password(!show)
        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(7, 4)))
        .font(regular(13.0))
        .text_color(ink.mark)
        .align(egui::Align2::LEFT_CENTER)
        .hint_text(field::hint(hint, regular(13.0), ink.dim));
    let resp = ui.put(rect, edit);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(0.5),
            4.0,
            Stroke::new(1.0_f32, ink.accent),
            egui::StrokeKind::Middle,
        );
    }
    resp
}

fn session_lamp(ui: &Ui, at: egui::Pos2, status: &SessionCheck, has_session: bool) {
    let ink = ink();
    let (icon, color, words) = match status {
        SessionCheck::Idle if !has_session => return,
        // A stored session is not a verified one, so it stays grey until it validates.
        SessionCheck::Idle => (
            ph::CHECK_CIRCLE,
            ink.dim,
            "Session set. It is checked by itself.".to_string(),
        ),
        SessionCheck::Checking => (ph::HOURGLASS, WARN, "Checking the session".to_string()),
        SessionCheck::Valid(account) => (
            ph::CHECK_CIRCLE,
            ink.online,
            match account {
                Some(name) => format!("Valid, signed in as {name}"),
                None => "Valid".to_string(),
            },
        ),
        SessionCheck::Invalid => (ph::X_CIRCLE, BAD, SESSION_REFUSED.to_string()),
        SessionCheck::Malformed => (
            ph::X_CIRCLE,
            BAD,
            "Not a POESESSID, which is 32 hex characters. Paste only the cookie's value, \
             without \"POESESSID=\", quotes or spaces."
                .to_string(),
        ),
        SessionCheck::Unknown => (
            ph::WARNING,
            WARN,
            "Couldn't check it (network). The session may still be fine.".to_string(),
        ),
    };
    let rect = put(
        ui.painter(),
        Align2::CENTER_CENTER,
        at,
        line(ui, icon, regular(17.0), color),
    );
    let resp = ui.interact(rect.expand(4.0), Id::unique("session-lamp"), Sense::hover());
    tip(ui, &resp, words);
}

// Hue and saturation are kept apart from the hex, which loses them at black and grey.
fn colour_mixer(ui: &mut Ui, area: Rect, row: usize, hex: &mut String, shown: Color32) -> bool {
    use egui::ecolor::Hsva;
    let ink = ink();
    let shown = opaque(shown);
    let key = Id::unique(("mixer", row));
    let mut hsva = ui
        .data(|d| d.get_temp::<Hsva>(key))
        .filter(|h| Color32::from(*h) == shown)
        .unwrap_or_else(|| shown.into());
    let field_rect = Rect::from_min_max(area.min, area.max - vec2(0.0, 32.0));
    let square = field_rect.with_max_x(area.right() - 26.0);
    let strip = field_rect.with_min_x(area.right() - 16.0);
    let mut moved = false;

    let resp = ui
        .interact(square, key.with("square"), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::Crosshair);
    if let Some(p) = resp.interact_pointer_pos() {
        hsva.s = ((p.x - square.left()) / square.width()).clamp(0.0, 1.0);
        hsva.v = ((square.bottom() - p.y) / square.height()).clamp(0.0, 1.0);
        moved = true;
    }
    let resp = ui
        .interact(strip, key.with("strip"), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeVertical);
    if let Some(p) = resp.interact_pointer_pos() {
        hsva.h = ((p.y - strip.top()) / strip.height()).clamp(0.0, 0.999);
        moved = true;
    }

    let p = ui.painter();
    p.add(gradient(square, (16, 12), |x, y| {
        Hsva::new(hsva.h, x, 1.0 - y, 1.0).into()
    }));
    p.add(gradient(strip, (1, 36), |_, y| {
        Hsva::new(y, 0.85, 1.0, 1.0).into()
    }));
    let at = pos2(
        egui::lerp(square.x_range(), hsva.s),
        egui::lerp(square.bottom()..=square.top(), hsva.v),
    );
    let now = Color32::from(hsva);
    p.circle(at, 6.0, now, Stroke::new(2.0_f32, ink.mark));
    let y = egui::lerp(strip.y_range(), hsva.h);
    p.hline(
        strip.left() - 3.0..=strip.right() + 3.0,
        y,
        Stroke::new(3.0_f32, ink.mark),
    );
    if moved {
        ui.data_mut(|d| d.insert_temp(key, hsva));
    }

    let slot = Rect::from_min_max(pos2(area.left(), area.bottom() - 24.0), area.max);
    let id = key.with("hex");
    let focused = ui.memory(|m| m.has_focus(id));
    let mut text = ui
        .data(|d| d.get_temp::<String>(id))
        .filter(|_| focused)
        .unwrap_or_else(|| to_hex(shown));
    if field(ui, slot, id, &mut text, "#rrggbb").response.changed() {
        if let Some(c) = parse_hex(text.trim()) {
            *hex = to_hex(c);
            ui.data_mut(|d| d.insert_temp(id, text));
            return true;
        }
    }
    ui.data_mut(|d| d.insert_temp(id, text));
    if moved && now != shown {
        *hex = to_hex(now);
        return true;
    }
    false
}

fn gradient(rect: Rect, (nx, ny): (u32, u32), color: impl Fn(f32, f32) -> Color32) -> Shape {
    let mut mesh = egui::Mesh::default();
    for j in 0..=ny {
        for i in 0..=nx {
            let (x, y) = (i as f32 / nx as f32, j as f32 / ny as f32);
            mesh.colored_vertex(rect.min + rect.size() * vec2(x, y), color(x, y));
            if i < nx && j < ny {
                let at = j * (nx + 1) + i;
                mesh.add_triangle(at, at + 1, at + nx + 1);
                mesh.add_triangle(at + 1, at + nx + 2, at + nx + 1);
            }
        }
    }
    Shape::mesh(mesh)
}

fn hotkey_key(ui: &Ui, at: egui::Pos2, label: &str, current: &str, recording: bool) -> bool {
    let ink = ink();
    let (words, color) = if recording {
        ("press keys\u{2026}", ink.dial)
    } else {
        (current, ink.mark)
    };
    let words = fit(ui, words, bold(13.5), color, 120.0);
    let size = vec2(words.size().x.max(40.0) + 20.0, 25.0);
    let rect = Align2::RIGHT_CENTER.anchor_size(at, size);
    let resp = ui
        .interact(rect, Id::unique(("record", label)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let fill = if recording { ink.accent } else { ink.dial };
    let edge = if resp.hovered() { ink.mark } else { ink.dim };
    p.rect(
        rect.shrink(0.5),
        5.0,
        fill,
        Stroke::new(1.0_f32, edge),
        egui::StrokeKind::Middle,
    );
    put(p, Align2::CENTER_CENTER, rect.center(), words);
    let help = if recording {
        "Press the new keys, or Esc to cancel"
    } else {
        "Click, then press the new keys"
    };
    tip(ui, &resp, help);
    resp.clicked()
}
