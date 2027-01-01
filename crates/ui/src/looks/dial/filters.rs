use std::sync::Arc;

use egui::text::{CCursor, CCursorRange};
use egui::{pos2, vec2, Align2, Color32, CursorIcon, Galley, Id, Rect, Sense, Stroke, Ui};
use egui_phosphor::regular as ph;
use parser::ModSource;
use trade_api::{is_elemental_resistance, DamageMode, MiscState, ResistanceMode};

use super::Screens;
use crate::looks::common::narrow::{narrow_menu, with_hint};
use crate::model::{fmt_amount, BaseFilter, EquipmentRow, MinFilter, StatFilterRow};

use super::figures::bound_of;
use super::kit::{
    block, bold, cap, field, lamp, line, mix, picker, picker_key, put, regular, squeeze, tip, Opens,
};
use super::rolls::{plain_line, Rolled, Rolls};
use super::theme::{affix_blue, ink};
use super::{Plan, ROWS};

const SECOND_LINE: f32 = 17.0;

pub(super) const FRACTURED: Color32 = Color32::from_rgb(0xa2, 0x91, 0x62);
pub(super) const CRAFTED: Color32 = Color32::from_rgb(0x7c, 0xc8, 0xff);
pub(super) const DESECRATED: Color32 = Color32::from_rgb(0xb5, 0xe4, 0x09);

const RESISTANCE_MODES: &[(ResistanceMode, &str, &str)] = &[
    (
        ResistanceMode::Fungible,
        "Resists: any element",
        "Fire, Cold and Lightning count as interchangeable and match by value, \
         so you see the widest pool of comparable items.",
    ),
    (
        ResistanceMode::Specific,
        "Resists: exact",
        "Each element must match, so a Fire roll only finds Fire.",
    ),
    (
        ResistanceMode::Total,
        "Resists: total",
        "Searches by the summed elemental resistance only.",
    ),
];

const DAMAGE_MODES: &[(DamageMode, &str, &str)] = &[
    (
        DamageMode::AnyElement,
        "Dmg: any element",
        "Fire, cold and lightning count as the same, matched by tier: a tier 2 lightning \
         roll also finds tier 2 fire and cold.",
    ),
    (
        DamageMode::WithPhysical,
        "Dmg: any + physical",
        "The same, but physical of that tier counts too.",
    ),
    (
        DamageMode::Exact,
        "Dmg: exact",
        "A lightning roll only finds lightning.",
    ),
];

const PRICE_CURRENCIES: &[(&str, &str)] = &[
    ("", "any currency"),
    ("exalted", "exalted"),
    ("divine", "divine"),
    ("chaos", "chaos"),
];

const RARITIES: &[(&str, &str)] = &[
    ("any", "Any rarity"),
    ("normal", "Normal"),
    ("magic", "Magic"),
    ("rare", "Rare"),
    ("unique", "Unique"),
];

pub(super) fn can_limit_in(currency: &str) -> bool {
    !currency.is_empty() && PRICE_CURRENCIES.iter().any(|(id, _)| *id == currency)
}

#[derive(Clone, Copy)]
enum Cell {
    Stat(usize),
    Gear(usize),
    Tier,
    Level,
    Quality,
    Rarity,
    Base,
    Resistances,
    Damage,
}

enum Row {
    Whole(Cell),
    Halves(Cell, Option<Cell>),
    Note(usize),
}

impl Screens<'_> {
    fn filter_rows(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = (0..self.app.filters.len())
            .map(|i| Row::Whole(Cell::Stat(i)))
            .collect();
        rows.extend((0..self.app.unfilterable_mods.len()).map(Row::Note));
        let mut small: Vec<Cell> = (0..self.app.equipment.len()).map(Cell::Gear).collect();
        if self
            .app
            .item
            .as_ref()
            .is_some_and(|i| i.item_class == "Waystones")
        {
            small.push(Cell::Tier);
        }
        small.extend([Cell::Level, Cell::Quality, Cell::Rarity]);
        if self.app.base_filter.is_some() {
            small.push(Cell::Base);
        }
        if self
            .app
            .filters
            .iter()
            .any(|r| is_elemental_resistance(&r.id))
        {
            small.push(Cell::Resistances);
        }
        if self.app.has_added_damage() {
            small.push(Cell::Damage);
        }
        rows.extend(
            small
                .chunks(2)
                .map(|pair| Row::Halves(pair[0], pair.get(1).copied())),
        );
        rows
    }

    pub(super) fn filters_page(&mut self, ui: &mut Ui, plan: &Plan) {
        let Some(kept) = self.kept(ui) else {
            return;
        };
        let rolls = &kept.rolls;
        let rows = self.filter_rows();
        let scroll = plan.scroll(ui, "filters", rows.len());
        let mut changed = false;
        let mut spare = (ROWS as f32 - rows.len() as f32) * plan.row_h;
        let mut from = -scroll;
        for row in rows {
            let text = match row {
                Row::Whole(Cell::Stat(i)) => rolls.stat(&self.app.filters[i].id).map(|r| &r.text),
                Row::Note(i) => Some(&self.app.unfilterable_mods[i]),
                _ => None,
            };
            let room = plan.left_span(from, plan.row_h).width() - 22.0;
            let long = text.is_some_and(|t| {
                line(ui, t.as_str(), regular(13.5), Color32::PLACEHOLDER)
                    .size()
                    .x
                    > room
            });
            let extra = if long && spare >= SECOND_LINE {
                SECOND_LINE
            } else {
                0.0
            };
            spare -= extra;
            let rect = plan.left_span(from, plan.row_h + extra);
            from += plan.row_h + extra;
            if !plan.shows(rect) {
                continue;
            }
            match row {
                Row::Whole(cell) => changed |= self.cell(ui, rect, cell, rolls),
                Row::Halves(a, b) => {
                    let mid = plan.left_middle();
                    changed |= self.cell(ui, rect.with_max_x(mid - 9.0), a, rolls);
                    if let Some(b) = b {
                        let right = rect.right().min(mid + 9.0 + 162.0);
                        changed |=
                            self.cell(ui, rect.with_min_x(mid + 9.0).with_max_x(right), b, rolls);
                    }
                }
                Row::Note(i) => note(ui, rect, &self.app.unfilterable_mods[i]),
            }
        }
        self.mark_changed(changed);
    }

    pub(super) fn mark_changed(&mut self, changed: bool) {
        if changed {
            self.app.filters_edited();
        }
    }

    fn cell(&mut self, ui: &mut Ui, rect: Rect, cell: Cell, rolls: &Rolls) -> bool {
        match cell {
            Cell::Stat(i) => {
                let row = &mut self.app.filters[i];
                match rolls.stat(&row.id) {
                    Some(rolled) => stat_cell(ui, rect, i, row, rolled),
                    None => false,
                }
            }
            Cell::Gear(i) => {
                let row = &mut self.app.equipment[i];
                gear_cell(ui, rect, i, row, rolls.gear(&row.label))
            }
            Cell::Level => {
                let roll = self
                    .app
                    .item
                    .as_ref()
                    .and_then(|i| i.item_level)
                    .map(f64::from);
                let filter = &mut self.app.ilvl_filter;
                min_cell(ui, rect, "Item level", filter, roll, (0.0, 100.0))
            }
            Cell::Quality => {
                let roll = self
                    .app
                    .item
                    .as_ref()
                    .and_then(|i| i.quality)
                    .map(f64::from);
                let top = roll.unwrap_or(0.0).max(20.0) + 5.0;
                let filter = &mut self.app.quality_filter;
                min_cell(ui, rect, "Quality", filter, roll, (0.0, top))
            }
            Cell::Tier => {
                let filter = &mut self.app.waystone_filter;
                min_cell(ui, rect, "Waystone tier", filter, None, (0.0, 16.0))
            }
            Cell::Rarity => {
                let current = RARITIES
                    .iter()
                    .position(|(id, _)| *id == self.app.rarity_filter);
                let picked = choice(ui, rect, "rarity", current, RARITIES.iter().map(|r| r.1));
                let changed = picked.is_some_and(|i| self.app.rarity_filter != RARITIES[i].0);
                if let Some(i) = picked {
                    self.app.rarity_filter = RARITIES[i].0.to_string();
                }
                changed
            }
            Cell::Base => {
                let base = self.app.base_filter.as_mut();
                base.is_some_and(|base| base_cell(ui, rect, base))
            }
            Cell::Resistances => {
                let current = RESISTANCE_MODES
                    .iter()
                    .position(|(m, ..)| *m == self.app.config.resistance_mode);
                let labels = RESISTANCE_MODES.iter().map(|m| m.1);
                let picked = choice(ui, rect, "resistances", current, labels);
                let changed = picked
                    .is_some_and(|i| self.app.config.resistance_mode != RESISTANCE_MODES[i].0);
                if let Some(i) = picked {
                    self.app.config.resistance_mode = RESISTANCE_MODES[i].0;
                }
                changed
            }
            Cell::Damage => {
                let current = DAMAGE_MODES
                    .iter()
                    .position(|(m, ..)| *m == self.app.config.damage_mode);
                let labels = DAMAGE_MODES.iter().map(|m| m.1);
                let picked = choice(ui, rect, "damage", current, labels);
                let changed =
                    picked.is_some_and(|i| self.app.config.damage_mode != DAMAGE_MODES[i].0);
                if let Some(i) = picked {
                    self.app.config.damage_mode = DAMAGE_MODES[i].0;
                }
                changed
            }
        }
    }

    pub(super) fn limits_page(&mut self, ui: &mut Ui, plan: &Plan) {
        let ink = ink();
        let mut changed = false;
        let rect = plan.left_row(0);
        let y = rect.center().y;
        put(
            ui.painter(),
            Align2::LEFT_CENTER,
            pos2(rect.left(), y),
            line(ui, "Price", bold(13.5), ink.mark),
        );
        let mut x = rect.left() + 48.0;
        for (name, value) in [
            ("min", &mut self.app.price_filter.min),
            ("max", &mut self.app.price_filter.max),
        ] {
            let slot = Rect::from_min_size(pos2(x, y - 10.0), vec2(52.0, 20.0));
            changed |= field(ui, slot, Id::unique(("price", name)), value, name)
                .response
                .changed();
            x += 60.0;
        }
        let current = PRICE_CURRENCIES
            .iter()
            .position(|(id, _)| *id == self.app.price_filter.currency)
            .unwrap_or(0);
        let key = picker_key(
            ui,
            Align2::LEFT_CENTER,
            pos2(x, y),
            PRICE_CURRENCIES[current].1,
            "price-currency",
            140.0,
        );
        let options: Vec<(String, bool)> = PRICE_CURRENCIES
            .iter()
            .enumerate()
            .map(|(i, (_, l))| ((*l).to_string(), i == current))
            .collect();
        if let Some(i) = picker(ui, &key, Opens::Down, &options, |_| None) {
            changed |= i != current;
            self.app.price_filter.currency = PRICE_CURRENCIES[i].0.to_string();
        }
        for (n, m) in self.app.misc.iter_mut().enumerate() {
            let rect = plan.left_row(n + 1);
            let rect = rect.translate(vec2(0.0, plan.row_h * 0.5));
            changed |= state_switch(ui, rect, m.label, &mut m.state);
        }
        self.mark_changed(changed);
    }

    pub(super) fn limits_set(&self) -> usize {
        let price = &self.app.price_filter;
        self.app
            .misc
            .iter()
            .filter(|m| m.state != MiscState::Any)
            .count()
            + usize::from(!price.min.is_empty() || !price.max.is_empty())
    }
}

fn note(ui: &Ui, rect: Rect, text: &str) {
    let ink = ink();
    let text = plain_line(text);
    let at = pos2(rect.left(), rect.center().y - 2.0);
    let mark = line(ui, ph::PROHIBIT, regular(13.0), ink.dim);
    put(ui.painter(), Align2::LEFT_CENTER, at - vec2(1.0, 0.0), mark);
    let words = words_for(ui, &text, ink.dim, rect.width() - 20.0, rect.height());
    let at = at + vec2(18.0, 0.0);
    put(ui.painter(), Align2::LEFT_CENTER, at, words);
    let resp = ui.interact(rect, Id::unique(("note", &text)), Sense::hover());
    tip(
        ui,
        &resp,
        format!("{text}\nThe trade site has no filter for this, so it can't narrow the search."),
    );
}

fn words_for(ui: &Ui, text: &str, color: Color32, room: f32, height: f32) -> Arc<Galley> {
    if height > 30.0 {
        return block(ui, text, regular(13.5), color, (room, 2));
    }
    let whole = line(ui, text, regular(13.5), color);
    if whole.size().x <= room {
        return whole;
    }
    squeeze(ui, text, regular(12.5), color, room)
}

fn choice(
    ui: &Ui,
    rect: Rect,
    id: &str,
    current: Option<usize>,
    labels: impl Iterator<Item = &'static str>,
) -> Option<usize> {
    let options: Vec<(String, bool)> = labels
        .enumerate()
        .map(|(i, l)| (l.to_string(), Some(i) == current))
        .collect();
    let value = current.map_or("Any rarity", |i| options[i].0.as_str());
    let at = pos2(rect.left() + 10.0, rect.center().y - 1.0);
    let key = picker_key(ui, Align2::LEFT_CENTER, at, value, id, rect.width());
    picker(ui, &key, Opens::Up, &options, |i| match id {
        "resistances" => Some(RESISTANCE_MODES[i].2),
        "damage" => Some(DAMAGE_MODES[i].2),
        _ => None,
    })
}

struct Bound<'a> {
    id: Id,
    text: &'a str,
    aside: &'static str,
    ink: Color32,
    enabled: &'a mut bool,
    min: &'a mut String,
    max: Option<&'a mut String>,
    roll: Option<f64>,
    span: Option<(f64, f64)>,
    about: String,
}

fn stat_cell(ui: &mut Ui, rect: Rect, i: usize, row: &mut StatFilterRow, rolled: &Rolled) -> bool {
    let color = match rolled.source {
        Some(ModSource::Fractured) => FRACTURED,
        Some(ModSource::Crafted) => CRAFTED,
        Some(ModSource::Desecrated) => DESECRATED,
        None => affix_blue(),
    };
    let set = [bound_of(&row.min), bound_of(&row.max)];
    let about = if rolled.origin.is_empty() {
        rolled.text.clone()
    } else {
        format!("{}\n{}", rolled.text, rolled.origin)
    };
    let about = with_hint(row, &about);
    let text = row.worded(&rolled.text);
    let changed = bound(
        ui,
        rect,
        Bound {
            id: Id::unique(("stat", i)),
            text: &text,
            aside: if row.is_implicit { "implicit" } else { "" },
            ink: color,
            enabled: &mut row.enabled,
            span: gauge_span(rolled.roll, rolled.range, set),
            min: &mut row.min,
            max: Some(&mut row.max),
            roll: rolled.roll,
            about,
        },
    );
    narrow_menu(ui, rect, row) || changed
}

fn gear_cell(ui: &mut Ui, rect: Rect, i: usize, row: &mut EquipmentRow, roll: Option<f64>) -> bool {
    let set = [bound_of(&row.min), bound_of(&row.max)];
    bound(
        ui,
        rect,
        Bound {
            id: Id::unique(("gear", i)),
            text: row.label.trim_end_matches(" Rating"),
            aside: "",
            ink: ink().mark,
            enabled: &mut row.enabled,
            span: gauge_span(roll, None, set),
            min: &mut row.min,
            max: Some(&mut row.max),
            roll,
            about: on_item(&row.label, roll),
        },
    )
}

fn min_cell(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    filter: &mut MinFilter,
    roll: Option<f64>,
    span: (f64, f64),
) -> bool {
    bound(
        ui,
        rect,
        Bound {
            id: Id::unique(("min", label)),
            text: label,
            aside: "",
            ink: ink().mark,
            enabled: &mut filter.enabled,
            min: &mut filter.min,
            max: None,
            roll,
            span: Some(span),
            about: on_item(label, roll),
        },
    )
}

fn base_cell(ui: &mut Ui, rect: Rect, base: &mut BaseFilter) -> bool {
    let ink = ink();
    let y = rect.center().y - 3.5;
    let resp = ui
        .interact(rect, Id::unique("base-type"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        base.enabled = !base.enabled;
    }
    lamp(
        ui.painter(),
        pos2(rect.left() + 5.0, y),
        base.enabled.then_some(ink.mark),
    );
    let color = if base.enabled || resp.hovered() {
        ink.mark
    } else {
        mix(ink.face, ink.mark, 0.74)
    };
    let label = base.label();
    let words = words_for(ui, &label, color, rect.width() - 18.0, rect.height());
    let at = pos2(rect.left() + 18.0, y);
    put(ui.painter(), Align2::LEFT_CENTER, at, words);
    tip(ui, &resp, format!("{label}\n{}", BaseFilter::HELP));
    resp.clicked()
}

fn on_item(label: &str, roll: Option<f64>) -> String {
    match roll {
        Some(v) => format!("{label}: {} on this item", fmt_amount(v)),
        None => label.to_string(),
    }
}

fn gauge_span(
    roll: Option<f64>,
    range: Option<(f64, f64)>,
    set: [Option<f64>; 2],
) -> Option<(f64, f64)> {
    let anchor = roll.or(set[0])?;
    let room = if range.is_some() { 1.0 } else { 1.15 };
    let known = [Some(anchor * room), range.map(|r| r.0), range.map(|r| r.1)];
    let (lo, hi) = known
        .into_iter()
        .chain(set)
        .flatten()
        .fold((0.0_f64, 0.0_f64), |(lo, hi), v| (lo.min(v), hi.max(v)));
    (hi > lo).then_some((lo, hi))
}

fn step_for(roll: f64) -> f64 {
    if roll.fract() == 0.0 {
        1.0
    } else if (roll * 10.0).fract().abs() < 1e-6 {
        0.1
    } else {
        0.01
    }
}

fn bound(ui: &mut Ui, rect: Rect, b: Bound<'_>) -> bool {
    let ink = ink();
    let mut changed = false;
    let editing_key = Id::unique("editing");
    let editing = ui.data(|d| d.get_temp::<Id>(editing_key)) == Some(b.id);
    let text_y = rect.center().y - 3.5;
    let gauge_y = rect.bottom() - 3.0;
    let left = rect.left() + 18.0;

    let lit = b.enabled.then_some(b.ink);
    lamp(ui.painter(), pos2(rect.left() + 5.0, text_y), lit);

    let (min_id, max_id) = (b.id.with("lo"), b.id.with("hi"));
    let typed = b.min.chars().count();
    let mut right = rect.right();
    let mut room = right + 2.0;
    let value_ink = if *b.enabled { ink.mark } else { ink.dim };
    let hovered = ui.rect_contains_pointer(rect.expand2(vec2(4.0, 0.0)));
    let told = b.max.as_ref().is_some_and(|m| m.trim().is_empty())
        && b.roll.is_some_and(|r| fmt_amount(r) == *b.min)
        && b.text.contains(b.min.as_str());
    let blank = b.span.is_none() && b.min.is_empty() && b.max.is_some();
    let resting = told || blank;
    let shown = if resting && !hovered {
        String::new()
    } else {
        value_text(b.min, b.max.as_deref())
    };
    let value = line(ui, shown, bold(13.5), value_ink);
    let value_rect = Rect::from_min_max(
        pos2(right - value.size().x.max(14.0) - 6.0, rect.top()),
        pos2(right + 4.0, gauge_y - 5.0),
    );
    if editing {
        let slots = if b.max.is_some() { 2.0 } else { 1.0 };
        right -= slots * 48.0;
        room = right;
    } else {
        right = if value.is_empty() {
            rect.right() + 2.0
        } else {
            value_rect.left()
        };
        if !resting {
            room = right;
        }
    }

    let label_rect = Rect::from_min_max(
        pos2(rect.left() - 4.0, rect.top()),
        pos2(right - 2.0, gauge_y - 5.0),
    );
    let label = ui
        .interact(label_rect, b.id.with("label"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if label.clicked() {
        *b.enabled = !*b.enabled;
        changed = true;
    }
    let color = match (*b.enabled, label.hovered()) {
        (_, true) => ink.mark,
        (true, _) => b.ink,
        (false, _) => mix(ink.face, b.ink, 0.74),
    };
    let aside = line(ui, b.aside, regular(12.0), ink.dim);
    let room = room - left - 6.0 - aside.size().x;
    let words = words_for(ui, b.text, color, room, rect.height());
    let words = put(ui.painter(), Align2::LEFT_CENTER, pos2(left, text_y), words);
    put(
        ui.painter(),
        Align2::LEFT_CENTER,
        pos2(words.right() + 6.0, text_y),
        aside,
    );
    let verb = if *b.enabled {
        "Click to leave it out of the search."
    } else {
        "Click to search for it."
    };
    tip(ui, &label, format!("{}\n{verb}", b.about));

    if let Some(span) = b.span {
        let max = b.max.as_deref().and_then(|m| bound_of(m));
        let track =
            Rect::from_min_max(pos2(left, gauge_y - 5.0), pos2(rect.right(), gauge_y + 5.0));
        let gauge = Gauge {
            id: b.id.with("gauge"),
            span,
            roll: b.roll,
            max,
            ink: b.ink,
            live: *b.enabled,
        };
        if let Some(v) = gauge.show(ui, track, bound_of(b.min)) {
            let step = b.roll.map_or(1.0, step_for);
            let snapped = fmt_amount(((v / step).round() * step * 1000.0).round() / 1000.0);
            if *b.min != snapped {
                *b.min = snapped;
                *b.enabled = true;
                changed = true;
            }
        }
    }

    if editing {
        let mut x = right + 4.0;
        let mut boxes = vec![(min_id, b.min, "min")];
        if let Some(max) = b.max {
            boxes.push((max_id, max, "max"));
        }
        for (id, text, hint) in boxes {
            let slot = Rect::from_min_size(pos2(x, rect.top()), vec2(44.0, 18.0));
            if field(ui, slot, id, text, hint).response.changed() {
                *b.enabled = true;
                changed = true;
            }
            x += 48.0;
        }
        let focus = ui.memory(egui::Memory::focused);
        if focus != Some(min_id) && focus != Some(max_id) {
            ui.data_mut(|d| d.remove::<Id>(editing_key));
        }
    } else {
        let resp = ui
            .interact(value_rect, b.id.with("value"), Sense::click())
            .on_hover_cursor(CursorIcon::Text);
        if resp.hovered() || (resting && hovered) {
            let fill = if resp.hovered() { ink.faint } else { ink.face };
            ui.painter()
                .rect_filled(value_rect.expand2(vec2(1.0, -1.0)), 4.0, fill);
        }
        put(
            ui.painter(),
            Align2::RIGHT_CENTER,
            pos2(rect.right(), text_y),
            value,
        );
        tip(ui, &resp, "Click to type a minimum or maximum");
        if resp.clicked() {
            ui.data_mut(|d| d.insert_temp(editing_key, b.id));
            ui.memory_mut(|m| m.request_focus(min_id));
            let all = CCursorRange::two(CCursor::new(0), CCursor::new(typed));
            let mut state = egui::text_edit::TextEditState::default();
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), min_id);
        }
    }
    changed
}

fn value_text(min: &str, max: Option<&String>) -> String {
    match (min.trim(), max.map_or("", |m| m.trim())) {
        ("", "") => "any".to_string(),
        (min, "") => format!("{min}+"),
        ("", max) => format!("\u{2264}{max}"),
        (min, max) => format!("{min}\u{2013}{max}"),
    }
}

struct Gauge {
    id: Id,
    span: (f64, f64),
    roll: Option<f64>,
    max: Option<f64>,
    ink: Color32,
    live: bool,
}

impl Gauge {
    fn show(&self, ui: &Ui, track: Rect, min: Option<f64>) -> Option<f64> {
        let ink = ink();
        let (lo, hi) = self.span;
        let y = track.center().y;
        let x_of = |v: f64| {
            let t = ((v - lo) / (hi - lo)).clamp(0.0, 1.0) as f32;
            egui::lerp(track.x_range(), t)
        };
        let resp = ui
            .interact(track, self.id, Sense::drag())
            .on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal);
        let hot = resp.hovered() || resp.dragged();
        let p = ui.painter();
        p.hline(
            track.x_range(),
            y,
            Stroke::new(1.0_f32, mix(ink.face, ink.mark, 0.3)),
        );
        let from = x_of(min.unwrap_or(lo));
        if self.live {
            let to = self.max.map_or(track.right(), x_of);
            p.hline(from..=to.max(from), y, Stroke::new(2.0_f32, self.ink));
            if let Some(max) = self.max {
                let x = x_of(max);
                p.vline(x, y - 4.0..=y + 4.0, Stroke::new(2.0_f32, self.ink));
            }
        }
        if let Some(roll) = self.roll {
            let x = x_of(roll);
            p.vline(x, y - 4.0..=y + 3.0, Stroke::new(1.0_f32, ink.dim));
        }
        if self.live || hot {
            cap(p, pos2(from, y), hot);
        }
        let at = resp.interact_pointer_pos().filter(|_| resp.dragged())?;
        let t = f64::from((at.x - track.left()) / track.width()).clamp(0.0, 1.0);
        Some(lo + (hi - lo) * t)
    }
}

fn state_switch(ui: &Ui, rect: Rect, label: &str, state: &mut MiscState) -> bool {
    const STOP: f32 = 22.0;
    let ink = ink();
    let y = rect.center().y;
    let before = *state;
    let text_ink = if *state == MiscState::Any {
        ink.dim
    } else {
        ink.mark
    };
    put(
        ui.painter(),
        Align2::LEFT_CENTER,
        pos2(rect.left(), y),
        line(ui, label, regular(13.5), text_ink),
    );
    let slot = Rect::from_min_size(pos2(rect.left() + 118.0, y - 8.0), vec2(STOP * 3.0, 16.0));
    ui.painter().rect_filled(slot, 8.0, ink.faint);
    let mut named = *state;
    for (i, value) in [MiscState::Exclude, MiscState::Any, MiscState::Include]
        .into_iter()
        .enumerate()
    {
        let stop = Rect::from_min_size(
            slot.min + vec2(i as f32 * STOP, 0.0),
            vec2(STOP, slot.height()),
        );
        let resp = ui
            .interact(stop, Id::unique(("switch", label, i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if resp.clicked() {
            *state = value;
        }
        if resp.hovered() {
            named = value;
        }
        let p = ui.painter();
        if before == value {
            let fill = if value == MiscState::Any {
                ink.dim
            } else {
                ink.accent
            };
            p.rect_filled(stop.shrink2(vec2(1.0, 2.0)), 6.0, fill);
        } else {
            let hot = if resp.hovered() { ink.mark } else { ink.dim };
            p.circle_filled(stop.center(), 1.75, hot);
        }
    }
    let word = match named {
        MiscState::Any => "either way",
        MiscState::Include => "must be",
        MiscState::Exclude => "must not be",
    };
    let color = if *state == MiscState::Any {
        ink.dim
    } else {
        ink.mark
    };
    put(
        ui.painter(),
        Align2::LEFT_CENTER,
        pos2(slot.right() + 10.0, y),
        line(ui, word, regular(13.0), color),
    );
    *state != before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gauges_run_from_zero_to_the_best_roll() {
        let none = [None, None];
        let span = |roll, range, set| gauge_span(roll, range, set);
        assert_eq!(
            span(Some(22.0), Some((21.0, 24.0)), none),
            Some((0.0, 24.0))
        );
        assert_eq!(
            span(Some(-72.0), Some((-80.0, -70.0)), none),
            Some((-80.0, 0.0))
        );
        assert_eq!(span(None, None, none), None);
        assert_eq!(span(Some(0.0), None, none), None);
        let raised = span(Some(10.0), Some((5.0, 12.0)), [Some(30.0), None]);
        assert_eq!(raised, Some((0.0, 30.0)));
    }

    #[test]
    fn bounds_read_as_plain_text() {
        let max = "30".to_string();
        assert_eq!(value_text("22", Some(&String::new())), "22+");
        assert_eq!(value_text("22", Some(&max)), "22\u{2013}30");
        assert_eq!(value_text(" ", Some(&max)), "\u{2264}30");
        assert_eq!(value_text("", None), "any");
    }
}
