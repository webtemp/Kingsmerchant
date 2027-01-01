//! The two filter copies: the item's own lines, and everything else a search can ask for.

use egui::{pos2, vec2, Align, Color32, Id, Rect, Sense, Ui};
use parser::ModSource;
use trade_api::{is_elemental_resistance, DamageMode, MiscState, ResistanceMode};

use super::Screens;
use crate::looks::common::dropdown;
use crate::looks::common::narrow::{narrow_menu, with_hint};
use crate::model::{BaseFilter, MinFilter};

use super::amount::{row_at, ruled};
use super::item_card::source_color;
use super::listings::{head_strip, heading};
use super::paper::{
    self, caption, choose, field, form, lines_of, set, set_block, set_marked, tick, tip,
    with_alpha, MARGIN, ROW_H,
};
use super::rows::without_ranges;
use super::theme::{active, mix};
use super::TABLE_HEAD_H;

const RESISTANCE_MODES: &[(ResistanceMode, &str, &str)] = &[
    (
        ResistanceMode::Fungible,
        "any element",
        "Any element counts: searches Fire/Cold/Lightning as interchangeable, \
         matched by value so you see the widest pool of comparable items.",
    ),
    (
        ResistanceMode::Specific,
        "exact",
        "Each element must match exactly: a Fire roll only finds Fire.",
    ),
    (
        ResistanceMode::Total,
        "total",
        "Search by the summed +#% total Elemental Resistance only.",
    ),
];

const DAMAGE_MODES: &[(DamageMode, &str, &str)] = &[
    (
        DamageMode::AnyElement,
        "any element",
        "Fire, cold and lightning count as the same, matched by tier: a tier 2 lightning \
         roll also finds tier 2 fire and cold.",
    ),
    (
        DamageMode::WithPhysical,
        "any + physical",
        "The same, but physical of that tier counts too.",
    ),
    (
        DamageMode::Exact,
        "exact",
        "A lightning roll only finds lightning.",
    ),
];

const PRICE_CURRENCIES: &[(&str, &str)] = &[
    ("", "any"),
    ("exalted", "exalted"),
    ("divine", "divine"),
    ("chaos", "chaos"),
];

/// `any` emits no rarity filter (search every rarity), matching the trade site.
const RARITIES: &[(&str, &str)] = &[
    ("any", "any"),
    ("normal", "normal"),
    ("magic", "magic"),
    ("rare", "rare"),
    ("unique", "unique"),
];

const LABEL_X: f32 = 42.0;
const LABEL_W: f32 = 304.0;
const TIER_X: f32 = 375.0;
const FIELD_W: f32 = 49.0;
const FIELD_H: f32 = 20.0;
const TWO_LINES_H: f32 = 39.0;
const GROUP_GAP: f32 = 7.0;
const MODE_H: f32 = 29.0;
const PLAIN_H: f32 = 19.0;
const MORE_ROW_H: f32 = 30.0;
const MISC_ROW_H: f32 = 25.0;
const LABEL_SIZE: f32 = 13.0;

fn label_width(tag: &str) -> f32 {
    if tag.len() > 3 {
        LABEL_W - 16.0
    } else {
        LABEL_W
    }
}

fn mod_tag(tier: Option<u32>, implicit: bool) -> String {
    match tier {
        _ if implicit => "implicit".to_string(),
        Some(tier) => format!("T{tier}"),
        None => String::new(),
    }
}

fn row_height(ui: &Ui, text: &str, width: f32) -> f32 {
    if lines_of(ui, text, form(LABEL_SIZE), width, 2) > 1 {
        TWO_LINES_H
    } else {
        ROW_H
    }
}

struct Line<'a> {
    text: &'a str,
    color: Color32,
    source: Option<ModSource>,
    tag: String,
    hint: &'a str,
}

struct Bounds<'a> {
    on: &'a mut bool,
    min: &'a mut String,
    max: &'a mut String,
    seed: &'a str,
}

impl Screens<'_> {
    fn has_resistances(&self) -> bool {
        self.app
            .filters
            .iter()
            .any(|r| is_elemental_resistance(&r.id))
    }

    pub(super) fn mods_height(&self, ui: &Ui) -> f32 {
        let origins = self
            .app
            .looks
            .ledger
            .printed
            .iter()
            .flat_map(|p| &p.origins);
        let mods: f32 = origins
            .zip(&self.app.filters)
            .map(|(o, f)| row_height(ui, &o.line, label_width(&mod_tag(o.tier, f.is_implicit))))
            .sum();
        let mods = if self.app.filters.is_empty() {
            ROW_H
        } else {
            mods
        };
        let modes = [self.has_resistances(), self.app.has_added_damage()];
        let mode = modes.iter().filter(|on| **on).count() as f32 * MODE_H;
        let stats = if self.app.equipment.is_empty() {
            0.0
        } else {
            GROUP_GAP + self.app.equipment.len() as f32 * ROW_H
        };
        let plain = if self.app.unfilterable_mods.is_empty() {
            0.0
        } else {
            GROUP_GAP + (self.app.unfilterable_mods.len() + 1) as f32 * PLAIN_H
        };
        TABLE_HEAD_H + 6.0 + mods + mode + stats + plain
    }

    pub(super) fn mods_sheet(&mut self, ui: &mut Ui, r: Rect) {
        let head = r.with_max_y(r.top() + TABLE_HEAD_H);
        head_strip(ui, head);
        let y = head.bottom() - 7.0;
        let right = r.right() - MARGIN;
        caption(ui, pos2(r.left() + LABEL_X, y), Align::Min, "Must have");
        let max_mid = right - FIELD_W / 2.0;
        caption(ui, pos2(max_mid, y), Align::Center, "Max");
        caption(ui, pos2(max_mid - FIELD_W - 4.0, y), Align::Center, "Min");

        let area = Rect::from_min_max(pos2(r.left(), head.bottom()), r.max);
        let total = self.mods_height(ui) - TABLE_HEAD_H;
        let top_down = egui::Layout::top_down(Align::Min);
        let changed = paper::child(ui, area, top_down, |ui| {
            egui::ScrollArea::vertical()
                .scroll_source(dropdown::NO_DRAG)
                .id_salt("mods")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let size = vec2(area.width(), total.max(area.height()));
                    let (all, _) = ui.allocate_exact_size(size, Sense::hover());
                    self.mod_lines(ui, all)
                })
                .inner
        });
        self.touch(changed);
    }

    fn mod_lines(&mut self, ui: &mut Ui, r: Rect) -> bool {
        let t = active();
        let Some(printed) = &self.app.looks.ledger.printed else {
            return false;
        };
        let mut changed = false;
        let mut y = r.top() + 4.0;
        if self.app.filters.is_empty() {
            let at = pos2(r.left() + LABEL_X, y + 17.0);
            let text = "This item has no mods the trade site can filter by.";
            set(ui, at, Align::Min, text, form(LABEL_SIZE), t.soft);
            y += ROW_H;
        }
        if self.has_resistances() {
            let row = row_at(r, y, MODE_H);
            let options: Vec<(&str, &str)> =
                RESISTANCE_MODES.iter().map(|(_, l, h)| (*l, *h)).collect();
            let picked = RESISTANCE_MODES
                .iter()
                .position(|(m, ..)| *m == self.app.config.resistance_mode);
            let base = row.top() + 18.0;
            heading(ui, pos2(r.left() + LABEL_X, base), "Resistances");
            let at = pos2(r.right() - MARGIN - 8.0, base);
            let id = Id::unique("resistance-mode");
            if let Some(i) = choose(ui, at, Align::Max, &options, picked, id) {
                self.app.config.resistance_mode = RESISTANCE_MODES[i].0;
                changed = true;
            }
            y += MODE_H;
        }
        if self.app.has_added_damage() {
            let row = row_at(r, y, MODE_H);
            let options: Vec<(&str, &str)> =
                DAMAGE_MODES.iter().map(|(_, l, h)| (*l, *h)).collect();
            let picked = DAMAGE_MODES
                .iter()
                .position(|(m, ..)| *m == self.app.config.damage_mode);
            let base = row.top() + 18.0;
            heading(ui, pos2(r.left() + LABEL_X, base), "Added damage");
            let at = pos2(r.right() - MARGIN - 8.0, base);
            let id = Id::unique("damage-mode");
            if let Some(i) = choose(ui, at, Align::Max, &options, picked, id) {
                self.app.config.damage_mode = DAMAGE_MODES[i].0;
                changed = true;
            }
            y += MODE_H;
        }
        let rows = self.app.filters.iter_mut().zip(&printed.origins);
        for (i, ((f, origin), seed)) in rows.zip(&printed.mods).enumerate() {
            let tag = mod_tag(origin.tier, f.is_implicit);
            let text = f.worded(&origin.line);
            let hint = with_hint(f, &origin.detail);
            let row = row_at(r, y, row_height(ui, &text, label_width(&tag)));
            let line = Line {
                text: &text,
                color: t.mods,
                source: origin.source,
                tag,
                hint: &hint,
            };
            let mut bounds = Bounds {
                on: &mut f.enabled,
                min: &mut f.min,
                max: &mut f.max,
                seed,
            };
            changed |= bound_row(ui, row, Id::unique(("mod", i)), &line, &mut bounds);
            changed |= narrow_menu(ui, row, f);
            y = row.bottom();
        }
        if !self.app.equipment.is_empty() {
            ruled(ui, r, y + GROUP_GAP / 2.0);
            y += GROUP_GAP;
        }
        for (i, (e, seed)) in self
            .app
            .equipment
            .iter_mut()
            .zip(&printed.stats)
            .enumerate()
        {
            let line = Line {
                text: &e.label,
                color: t.ink,
                source: None,
                tag: String::new(),
                hint: "",
            };
            let mut bounds = Bounds {
                on: &mut e.enabled,
                min: &mut e.min,
                max: &mut e.max,
                seed,
            };
            let row = row_at(r, y, ROW_H);
            changed |= bound_row(ui, row, Id::unique(("stat", i)), &line, &mut bounds);
            y = row.bottom();
        }
        if !self.app.unfilterable_mods.is_empty() {
            ruled(ui, r, y + GROUP_GAP / 2.0);
            y += GROUP_GAP;
            let x = r.left() + LABEL_X;
            heading(ui, pos2(x, y + 14.0), "The trade site can't filter by");
            for line in &self.app.unfilterable_mods {
                y += PLAIN_H;
                let width = r.right() - MARGIN - x;
                let at = pos2(x, y + 14.0);
                paper::set_cut(ui, at, &without_ranges(line), form(12.5), t.soft, width);
            }
        }
        changed
    }

    pub(super) fn more_height(&self) -> f32 {
        let rows =
            3 + usize::from(self.is_waystone()) + usize::from(self.app.base_filter.is_some());
        rows as f32 * MORE_ROW_H
            + GROUP_GAP * 2.0
            + 24.0
            + self.app.misc.len().div_ceil(2) as f32 * MISC_ROW_H
    }

    fn is_waystone(&self) -> bool {
        self.app
            .item
            .as_ref()
            .is_some_and(|i| i.item_class == "Waystones")
    }

    pub(super) fn more_sheet(&mut self, ui: &mut Ui, r: Rect) {
        let t = active();
        let Some(printed) = &self.app.looks.ledger.printed else {
            return;
        };
        let left = r.left() + MARGIN;
        let label_x = left + 92.0;
        let mut changed = false;
        paper::rule(ui, r.left()..=r.right(), r.top(), 1.0);
        let mut y = r.top() + 6.0;

        let row = row_at(r, y, MORE_ROW_H);
        let base = row.top() + 19.0;
        heading(ui, pos2(left, base), "Price");
        let price = &mut self.app.price_filter;
        let min = field_at(label_x, row, FIELD_W + 6.0);
        changed |= field(
            ui,
            min,
            Id::unique("price-min"),
            &mut price.min,
            "min",
            true,
        )
        .changed();
        let to = pos2(min.right() + 13.0, base);
        set(ui, to, Align::Center, "to", form(13.0), t.soft);
        let max = field_at(min.right() + 26.0, row, FIELD_W + 6.0);
        changed |= field(
            ui,
            max,
            Id::unique("price-max"),
            &mut price.max,
            "max",
            true,
        )
        .changed();
        let options: Vec<(&str, &str)> = PRICE_CURRENCIES.iter().map(|(_, l)| (*l, "")).collect();
        let picked = PRICE_CURRENCIES
            .iter()
            .position(|(id, _)| *id == price.currency);
        let at = pos2(r.right() - MARGIN - 8.0, base);
        if let Some(i) = choose(ui, at, Align::Max, &options, picked, Id::unique("price-in")) {
            price.currency = PRICE_CURRENCIES[i].0.to_string();
            changed = true;
        }
        y += MORE_ROW_H;

        let row = row_at(r, y, MORE_ROW_H);
        heading(ui, pos2(left, row.top() + 19.0), "Rarity");
        let options: Vec<(&str, &str)> = RARITIES.iter().map(|(_, l)| (*l, "")).collect();
        let picked = RARITIES
            .iter()
            .position(|(id, _)| *id == self.app.rarity_filter)
            .or(Some(0));
        let at = pos2(label_x + 8.0, row.top() + 19.0);
        if let Some(i) = choose(ui, at, Align::Min, &options, picked, Id::unique("rarity")) {
            self.app.rarity_filter = RARITIES[i].0.to_string();
            changed = true;
        }
        y += MORE_ROW_H;

        let row = row_at(r, y, MORE_ROW_H);
        let half = r.center().x + 10.0;
        changed |= least(
            ui,
            left,
            half - 24.0,
            row,
            "Item level",
            &mut self.app.ilvl_filter,
            &printed.ilvl,
        );
        let edge = r.right() - MARGIN;
        changed |= least(
            ui,
            half,
            edge,
            row,
            "Quality",
            &mut self.app.quality_filter,
            &printed.quality,
        );
        y += MORE_ROW_H;
        if self.is_waystone() {
            let row = row_at(r, y, MORE_ROW_H);
            let end = half - 24.0;
            changed |= least(
                ui,
                left,
                end,
                row,
                "Waystone tier",
                &mut self.app.waystone_filter,
                &printed.waystone,
            );
            y += MORE_ROW_H;
        }
        if let Some(base) = &mut self.app.base_filter {
            let row = row_at(r, y, MORE_ROW_H);
            changed |= only_base(ui, left, row, base);
            y += MORE_ROW_H;
        }

        y += GROUP_GAP;
        ruled(ui, r, y);
        y += GROUP_GAP;
        let note = "Ring yes or no. Leave both alone if you don't mind.";
        set(
            ui,
            pos2(left, y + 13.0),
            Align::Min,
            note,
            form(12.0),
            t.soft,
        );
        y += 24.0;
        let lines = self.app.misc.len().div_ceil(2);
        for (i, m) in self.app.misc.iter_mut().enumerate() {
            let second = i >= lines;
            let x = if second { half } else { left };
            let end = if second { edge } else { half - 24.0 };
            let row_y = y + (i % lines) as f32 * MISC_ROW_H;
            let base = row_y + 16.0;
            let ink = if m.state == MiscState::Any {
                t.soft
            } else {
                t.ink
            };
            set(ui, pos2(x, base), Align::Min, m.label, form(13.0), ink);
            let picked = match m.state {
                MiscState::Any => None,
                MiscState::Include => Some(0),
                MiscState::Exclude => Some(1),
            };
            let options = [("yes", ""), ("no", "")];
            let at = pos2(end - 8.0, base);
            let id = Id::unique(("misc", m.key));
            if let Some(i) = choose(ui, at, Align::Max, &options, picked, id) {
                m.state = match (i, m.state) {
                    (0, MiscState::Include) | (1, MiscState::Exclude) => MiscState::Any,
                    (0, _) => MiscState::Include,
                    _ => MiscState::Exclude,
                };
                changed = true;
            }
        }
        self.touch(changed);
    }

    fn touch(&mut self, changed: bool) {
        if changed {
            self.app.filters_edited();
        }
    }
}

fn field_at(x: f32, row: Rect, width: f32) -> Rect {
    let y = (row.center().y - FIELD_H / 2.0).round();
    Rect::from_min_size(pos2(x.round() + 0.5, y + 0.5), vec2(width, FIELD_H))
}

fn bound_row(ui: &mut Ui, row: Rect, id: Id, line: &Line, bounds: &mut Bounds) -> bool {
    let t = active();
    if ui.rect_contains_pointer(row) {
        ui.painter().rect_filled(row, 0.0, with_alpha(t.form, 0.09));
    }
    let text_at = pos2(row.left() + LABEL_X, row.top() + 16.5);
    let on = *bounds.on;
    let width = label_width(&line.tag);
    let text = if let Some(source) = line.source {
        let color = match (on, t.light) {
            (true, _) => source_color(source),
            (false, true) => with_alpha(source_color(source), 0.5),
            (false, false) => mix(source_color(source), t.sheets[1], 0.4),
        };
        let font = form(LABEL_SIZE);
        set_marked(
            ui,
            text_at,
            line.text,
            font,
            color,
            width,
            2,
            paper::seed(id),
        )
    } else {
        let color = if on { line.color } else { t.soft };
        let font = form(LABEL_SIZE);
        set_block(ui, text_at, line.text, font, color, width, 2)
    };
    let tag_at = pos2(row.left() + TIER_X, text_at.y);
    set(ui, tag_at, Align::Max, &line.tag, form(11.0), t.soft);
    let hit = Rect::from_min_max(row.min, pos2(text.right() + 6.0, row.bottom()));
    let center = pos2(row.left() + MARGIN + 9.0, row.top() + 12.0);
    let response = tick(ui, center, hit, id, bounds.on);
    let mut changed = response.changed();
    tip(ui, &response, line.hint);

    let right = row.right() - MARGIN;
    let first = row.with_max_y(row.top() + ROW_H);
    let max = field_at(right - FIELD_W, first, FIELD_W);
    let min = field_at(right - 2.0 * FIELD_W - 4.0, first, FIELD_W);
    let edited = *bounds.min != bounds.seed;
    changed |= field(ui, min, id.with("min"), bounds.min, "", edited).changed();
    changed |= field(ui, max, id.with("max"), bounds.max, "", true).changed();
    changed
}

fn only_base(ui: &mut Ui, left: f32, row: Rect, base: &mut BaseFilter) -> bool {
    let t = active();
    let color = if base.enabled { t.ink } else { t.soft };
    let at = pos2(left + 26.0, row.top() + 19.0);
    let word = set(ui, at, Align::Min, &base.label(), form(13.0), color);
    let hit = Rect::from_min_max(
        pos2(left - 4.0, row.top()),
        pos2(word.right() + 4.0, row.bottom()),
    );
    let mark = pos2(left + 8.0, row.center().y);
    let id = Id::unique("base-type");
    tick(ui, mark, hit, id, &mut base.enabled).changed()
}

fn least(
    ui: &mut Ui,
    left: f32,
    right: f32,
    row: Rect,
    label: &str,
    filter: &mut MinFilter,
    seed: &str,
) -> bool {
    let t = active();
    let id = Id::unique(("least", label));
    let base = row.top() + 19.0;
    let color = if filter.enabled { t.ink } else { t.soft };
    let text = format!("{label} at least");
    let word = set(
        ui,
        pos2(left + 26.0, base),
        Align::Min,
        &text,
        form(13.0),
        color,
    );
    let hit = Rect::from_min_max(
        pos2(left - 4.0, row.top()),
        pos2(word.right() + 4.0, row.bottom()),
    );
    let mark = pos2(left + 8.0, row.center().y);
    let mut changed = tick(ui, mark, hit, id, &mut filter.enabled).changed();
    let rect = field_at(right - FIELD_W, row, FIELD_W);
    let edited = filter.min != seed;
    changed |= field(ui, rect, id.with("min"), &mut filter.min, "", edited).changed();
    changed
}
