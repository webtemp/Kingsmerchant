use egui::{pos2, vec2, Align, Color32, CursorIcon, Id, Rect, Sense, Ui};
use egui_phosphor::regular as ph;
use parser::ModSource;
use trade_api::{is_elemental_resistance, MiscState, ResistanceMode};

use super::Screens;
use crate::looks::common::dropdown;
use crate::looks::common::narrow::{narrow_menu, with_hint};
use crate::model::{plain_line, MinFilter, StatFilterRow};

use super::kit::{
    dropdown, hairline, no_hints, row_at, seal_button, segments, surface_rect, tip, word_button,
    Field, ROW,
};
use super::paint::{band, body, caps, galley, put, socket, text, Socket};
use super::theme::{accent_gold, affix_blue, faint, ink, mix, muted};

const RESISTANCE_MODES: &[(ResistanceMode, &str)] = &[
    (ResistanceMode::Fungible, "Any element"),
    (ResistanceMode::Specific, "Exact"),
    (ResistanceMode::Total, "Total"),
];

const RESISTANCE_HINTS: &[(ResistanceMode, &str)] = &[
    (
        ResistanceMode::Fungible,
        "Fire, cold and lightning count as the same roll, matched by value. \
         Finds the widest set of comparable items.",
    ),
    (
        ResistanceMode::Specific,
        "Each element must match: a fire roll only finds fire.",
    ),
    (
        ResistanceMode::Total,
        "Search only by the summed total elemental resistance.",
    ),
];

const PRICE_CURRENCIES: &[(&str, &str)] = &[
    ("", "Any"),
    ("exalted", "Exalted"),
    ("divine", "Divine"),
    ("chaos", "Chaos"),
];

/// `any` emits no rarity filter (search every rarity), matching the trade site.
const RARITIES: &[(&str, &str)] = &[
    ("any", "Any rarity"),
    ("normal", "Normal"),
    ("magic", "Magic"),
    ("rare", "Rare"),
    ("unique", "Unique"),
];

const MISC_STATES: &[(MiscState, &str)] = &[
    (MiscState::Any, "Any"),
    (MiscState::Include, "Yes"),
    (MiscState::Exclude, "No"),
];

const FIELD: f32 = 50.0;
const LINES_MAX: f32 = 432.0;

#[derive(Default)]
struct Edits {
    changed: bool,
    search: bool,
}

struct Line<'a> {
    text: &'a str,
    color: Color32,
    mark: Option<String>,
    hint: String,
}

impl Screens<'_> {
    pub(super) fn filter_panel(&mut self, ui: &mut Ui) -> bool {
        let mut edits = Edits::default();
        self.lines_header(ui, &mut edits);
        if self.app.looks.tooltip.lines_open {
            self.facts_row(ui, &mut edits);
            let list = egui::ScrollArea::vertical()
                .scroll_source(dropdown::NO_DRAG)
                .max_height(LINES_MAX)
                .auto_shrink([false, true]);
            list.show(ui, |ui| self.item_lines(ui, &mut edits));
        }
        if self.app.looks.tooltip.more_filters {
            self.filter_drawer(ui, &mut edits);
        }
        if edits.changed {
            self.app.filters_edited();
        }
        edits.search
    }

    fn lines_header(&mut self, ui: &mut Ui, edits: &mut Edits) {
        let total = self.app.filters.len() + self.app.equipment.len();
        let lit = self.app.filters.iter().filter(|r| r.enabled).count()
            + self.app.equipment.iter().filter(|r| r.enabled).count();
        let words = if total == 0 {
            "No lines to match".to_string()
        } else {
            format!("Matching {lit} of {total} lines")
        };
        ui.horizontal(|ui| {
            ui.set_height(30.0);
            let caret = if self.app.looks.tooltip.lines_open {
                ph::CARET_DOWN
            } else {
                ph::CARET_RIGHT
            };
            let title = word_button(ui, Some(caret), &words);
            tip(ui, &title, "Fold or unfold the item's lines");
            if title.clicked() {
                self.app.looks.tooltip.lines_open = !self.app.looks.tooltip.lines_open;
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let again = seal_button(ui, "Search again", self.app.filter_dirty);
                tip(
                    ui,
                    &again,
                    "Search now. Edits also search by themselves after four seconds.",
                );
                edits.search |= again.clicked();
                ui.add_space(6.0);
                let used = self.drawer_count();
                let word = if used > 0 {
                    format!("More filters ({used})")
                } else {
                    "More filters".to_string()
                };
                let more = word_button(ui, None, &word);
                tip(ui, &more, "Price range, corrupted, mirrored and so on");
                if more.clicked() {
                    self.app.looks.tooltip.more_filters = !self.app.looks.tooltip.more_filters;
                }
            });
        });
    }

    fn drawer_count(&self) -> usize {
        let price = &self.app.price_filter;
        let ranged = !(price.min.is_empty() && price.max.is_empty() && price.currency.is_empty());
        let misc = self.app.misc.iter().filter(|m| m.state != MiscState::Any);
        misc.count()
            + usize::from(ranged)
            + usize::from(self.app.resistance_mode != ResistanceMode::default())
    }

    fn facts_row(&mut self, ui: &mut Ui, edits: &mut Edits) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let waystone = self
                .app
                .item
                .as_ref()
                .is_some_and(|i| i.item_class == "Waystones");
            fact(ui, "Item level", &mut self.app.ilvl_filter, edits);
            fact(ui, "Quality", &mut self.app.quality_filter, edits);
            if waystone {
                fact(ui, "Tier", &mut self.app.waystone_filter, edits);
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let mut picked = self.app.rarity_filter.clone();
                let entries: Vec<_> = RARITIES
                    .iter()
                    .map(|(id, label)| ((*id).to_string(), (*label).to_string()))
                    .collect();
                let (changed, resp) = dropdown(ui, "rarity", &entries, &mut picked, 110.0);
                tip(ui, &resp, "Which rarity to compare against");
                if changed {
                    self.app.rarity_filter = picked;
                    edits.changed = true;
                }
            });
        });
    }

    fn item_lines(&mut self, ui: &mut Ui, edits: &mut Edits) {
        if !self.app.equipment.is_empty() {
            hairline(ui, 7.0);
        }
        for (i, row) in self.app.equipment.iter_mut().enumerate() {
            let line = Line {
                text: &row.label,
                color: mix(ink(), muted(), 0.35),
                mark: None,
                hint: String::new(),
            };
            let key = Id::unique(("equipment", i));
            line.show(ui, key, &mut row.enabled, &mut row.min, &mut row.max, edits);
        }
        if !self.app.filters.is_empty() {
            hairline(ui, 7.0);
        }
        let implicits = self.app.filters.iter().filter(|r| r.is_implicit).count();
        for (at, (i, row)) in in_card_order(&mut self.app.filters).into_iter().enumerate() {
            if at > 0 && at == implicits {
                hairline(ui, 7.0);
            }
            let words = row.worded(&row.origin.line);
            let line = Line {
                text: &words,
                color: source_color(row.origin.source),
                mark: if row.is_implicit {
                    Some("implicit".to_string())
                } else {
                    row.origin.tier.map(|t| format!("T{t}"))
                },
                hint: with_hint(row, &stat_hint(row)),
            };
            let key = Id::unique(("stat", i));
            let top = ui.cursor().min;
            line.show(ui, key, &mut row.enabled, &mut row.min, &mut row.max, edits);
            let area = Rect::from_min_size(top, vec2(ui.available_width(), ROW));
            edits.changed |= narrow_menu(ui, area, row);
        }
        for line in &self.app.unfilterable_mods {
            unsearchable(ui, line);
        }
    }

    fn filter_drawer(&mut self, ui: &mut Ui, edits: &mut Edits) {
        hairline(ui, 11.0);
        ui.horizontal(|ui| {
            label(ui, "Asking price", 92.0);
            let price = &mut self.app.price_filter;
            for (field, salt, buf) in [
                (Field::MIN, "price-min", &mut price.min),
                (Field::MAX, "price-max", &mut price.max),
            ] {
                let resp = field.sized(ui, 48.0, salt, buf);
                edits.changed |= resp.changed();
                edits.search |= entered(ui, &resp);
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let options: Vec<_> = PRICE_CURRENCIES
                    .iter()
                    .map(|(id, label)| ((*id).to_string(), *label))
                    .collect();
                let currency = &mut price.currency;
                edits.changed |= segments(ui, "price-currency", &options, currency, no_hints);
            });
        });
        if self
            .app
            .filters
            .iter()
            .any(|r| is_elemental_resistance(&r.id))
        {
            ui.horizontal(|ui| {
                label(ui, "Match resistances by", 160.0);
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let mode = &mut self.app.resistance_mode;
                    let hint = |mode: &ResistanceMode| {
                        let known = RESISTANCE_HINTS.iter().find(|(m, _)| m == mode);
                        known.map(|(_, words)| *words)
                    };
                    edits.changed |= segments(ui, "resistances", RESISTANCE_MODES, mode, hint);
                });
            });
        }
        ui.add_space(4.0);
        let half = ui.available_width() / 2.0;
        for pair in self.app.misc.chunks_mut(2) {
            let (row, _) = ui.allocate_exact_size(vec2(2.0 * half, ROW), Sense::hover());
            for (i, m) in pair.iter_mut().enumerate() {
                let left = row.left() + i as f32 * (half + 8.0);
                let cell = Rect::from_min_size(pos2(left, row.top()), vec2(half - 8.0, ROW));
                let mut cell = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(cell)
                        .layout(egui::Layout::left_to_right(Align::Center)),
                );
                let color = if m.state == MiscState::Any {
                    muted()
                } else {
                    ink()
                };
                let at = row_at(cell.max_rect(), 0.0);
                text(ui.painter(), at, Align::Min, m.label, body(14.5), color);
                cell.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    edits.changed |= segments(ui, m.key, MISC_STATES, &mut m.state, no_hints);
                });
            }
        }
        ui.add_space(4.0);
    }
}

fn in_card_order(rows: &mut [StatFilterRow]) -> Vec<(usize, &mut StatFilterRow)> {
    let mut rows: Vec<_> = rows.iter_mut().enumerate().collect();
    rows.sort_by_key(|(_, row)| !row.is_implicit);
    rows
}

fn stat_hint(row: &StatFilterRow) -> String {
    let searched = format!("Searches \u{201c}{}\u{201d}", row.label);
    if row.origin.detail.is_empty() {
        searched
    } else {
        format!("{}\n{searched}", row.origin.detail)
    }
}

pub(super) fn source_color(source: Option<ModSource>) -> Color32 {
    match source {
        Some(ModSource::Fractured) => super::item_card::FRACTURED_TEXT,
        Some(ModSource::Crafted) => super::item_card::CRAFTED_TEXT,
        Some(ModSource::Desecrated) => super::item_card::DESECRATED_TEXT,
        None => affix_blue(),
    }
}

fn entered(ui: &Ui, resp: &egui::Response) -> bool {
    resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

fn label(ui: &mut Ui, words: &str, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
    let at = row_at(rect, 0.0);
    text(ui.painter(), at, Align::Min, words, body(14.5), ink());
}

fn bounds_text(min: &str, max: &str) -> String {
    match (min.trim(), max.trim()) {
        ("", "") => "any".to_string(),
        (min, "") => format!("{min}+"),
        ("", max) => format!("up to {max}"),
        (min, max) => format!("{min}\u{2013}{max}"),
    }
}

fn unsearchable(ui: &mut Ui, line: &str) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let at = row_at(rect, 24.0);
    let words = plain_line(line);
    let width = rect.width() - 110.0;
    let g = galley(ui.painter(), &words, body(15.0), muted(), width);
    put(ui.painter(), at, Align::Min, g);
    let at = pos2(rect.right(), at.y);
    text(
        ui.painter(),
        at,
        Align::Max,
        "not searchable",
        body(13.5),
        muted(),
    );
    tip(
        ui,
        &resp,
        "The trade site has no filter for this line, so it can't narrow the search.",
    );
}

fn fact(ui: &mut Ui, name: &str, filter: &mut MinFilter, edits: &mut Edits) {
    let id = ui.scope_id().with(name);
    let words = galley(ui.painter(), name, body(15.0), ink(), f32::INFINITY);
    let name_w = 24.0 + words.size().x;
    let size = vec2(name_w + 8.0 + 38.0, ROW);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        filter.enabled = !filter.enabled;
        edits.changed = true;
    }
    let focused = ui.memory(|m| m.has_focus(id));
    let hot = resp.contains_pointer() || ui.rect_contains_pointer(rect);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let state = if filter.enabled {
        Socket::Lit
    } else {
        Socket::Empty
    };
    let c = pos2(rect.left() + 8.0, rect.center().y);
    socket(ui.painter(), c, state, resp.hovered());
    let color = if filter.enabled { ink() } else { muted() };
    let at = row_at(rect, 24.0);
    text(ui.painter(), at, Align::Min, name, body(15.0), color);
    let cell = Rect::from_min_max(
        pos2(rect.left() + name_w + 6.0, rect.top() + 1.0),
        rect.max - vec2(0.0, 1.0),
    );
    if hot || focused {
        let resp = Field::MIN.show(ui, cell, id, &mut filter.min);
        edits.changed |= resp.changed();
        edits.search |= entered(ui, &resp);
    } else {
        let words = bounds_text(&filter.min, "");
        let at = pos2(cell.left() + 2.0, at.y);
        text(ui.painter(), at, Align::Min, &words, body(15.0), color);
    }
}

impl Line<'_> {
    fn show(
        &self,
        ui: &mut Ui,
        key: Id,
        enabled: &mut bool,
        min: &mut String,
        max: &mut String,
        edits: &mut Edits,
    ) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let resp = ui.interact(rect, key, Sense::click());
        if resp.clicked() {
            *enabled = !*enabled;
            edits.changed = true;
        }
        let (min_id, max_id) = (key.with("min"), key.with("max"));
        let focused = ui.memory(|m| m.has_focus(min_id) || m.has_focus(max_id));
        let hot = ui.rect_contains_pointer(rect) && surface_rect(ui.ctx()).intersects(rect);
        if hot || focused {
            band(ui.painter(), rect, accent_gold().gamma_multiply(0.1));
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let state = if *enabled { Socket::Lit } else { Socket::Empty };
        let c = pos2(rect.left() + 8.0, rect.center().y);
        socket(ui.painter(), c, state, resp.hovered());

        let base = row_at(rect, 24.0);
        let right = rect.right();
        let fields = Rect::from_min_max(
            pos2(right - 2.0 * FIELD - 6.0, rect.top() + 1.0),
            pos2(right, rect.bottom() - 1.0),
        );
        let editing = hot || focused;
        let edge = if editing {
            let gap = vec2(FIELD, fields.height());
            let low = Rect::from_min_size(fields.min, gap);
            let high = Rect::from_min_size(fields.min + vec2(FIELD + 6.0, 0.0), gap);
            for (field, cell, id, buf) in [
                (Field::MIN, low, min_id, &mut *min),
                (Field::MAX, high, max_id, &mut *max),
            ] {
                let resp = field.show(ui, cell, id, buf);
                edits.changed |= resp.changed();
                edits.search |= entered(ui, &resp);
            }
            fields.left()
        } else {
            let color = if *enabled { ink() } else { faint() };
            let set = |x: f32, align, words: &str| {
                text(
                    ui.painter(),
                    pos2(x, base.y),
                    align,
                    words,
                    body(15.5),
                    color,
                )
                .left()
            };
            let (low, high) = (fields.left() + FIELD, right - FIELD);
            match (min.is_empty(), max.is_empty()) {
                (false, false) => {
                    set(high, Align::Min, max);
                    set(low, Align::Max, &format!("{min} \u{2013}"))
                }
                (true, false) => set(high, Align::Min, &bounds_text(min, max)),
                (_, true) => set(low, Align::Max, &bounds_text(min, max)),
            }
        };
        let mark_left = self.mark.as_ref().map_or(edge, |mark| {
            let color = if *enabled { muted() } else { faint() };
            let at = pos2((edge - 10.0).min(right - 42.0), base.y);
            text(ui.painter(), at, Align::Max, mark, caps(13.0), color).left()
        });
        let color = if *enabled {
            self.color
        } else {
            mix(self.color, faint(), 0.72)
        };
        let room = mark_left - base.x - 10.0;
        let words = fitted(ui, self.text, color, room);
        put(ui.painter(), base, Align::Min, words);
        if !focused && !self.hint.is_empty() {
            tip(ui, &resp, &self.hint);
        }
    }
}

fn fitted(ui: &Ui, words: &str, color: Color32, room: f32) -> std::sync::Arc<egui::Galley> {
    for size in [15.5, 14.5, 13.5] {
        let g = galley(ui.painter(), words, body(size), color, room);
        if !g.elided {
            return g;
        }
    }
    galley(ui.painter(), words, body(13.5), color, room)
}
