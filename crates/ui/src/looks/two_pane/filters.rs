//! The search side of the popup: the item's own lines, each one a filter.

use egui::text::LayoutJob;
use egui::{pos2, vec2, Align, Color32, Id, Rect, Sense, Ui, Vec2};
use egui_phosphor::regular as ph;
use parser::Item;
use trade_api::{is_elemental_resistance, DamageMode, MiscState, ResistanceMode};

use super::Screens;
use crate::looks::common::field;
use crate::looks::common::narrow::{narrow_menu, with_hint};
use crate::model::{fmt_amount, BaseFilter, MinFilter, StatFilterRow};

use super::item_card::{mod_header, source_text_color, stat_text};
use super::kit::{
    self, centred_y, checkmark, field, icon, line, medium, number_job, regular, right_aligned,
    segmented, select, semibold, tip,
};
use super::theme::{accent_gold, fade, mix, Tone};

const RESISTANCE_MODES: &[(ResistanceMode, &str, &str)] = &[
    (
        ResistanceMode::Fungible,
        "Any element",
        "Fire, Cold and Lightning count as the same, matched by value.",
    ),
    (
        ResistanceMode::Specific,
        "Same element",
        "A Fire roll only finds Fire.",
    ),
    (
        ResistanceMode::Total,
        "Total",
        "Only the sum of all elemental resistance counts.",
    ),
];

const DAMAGE_MODES: &[(DamageMode, &str, &str)] = &[
    (
        DamageMode::AnyElement,
        "Any element",
        "Fire, cold and lightning count as the same, matched by tier: a tier 2 lightning \
         roll also finds tier 2 fire and cold.",
    ),
    (
        DamageMode::WithPhysical,
        "Any + physical",
        "The same, but physical of that tier counts too.",
    ),
    (
        DamageMode::Exact,
        "Same type",
        "A lightning roll only finds lightning.",
    ),
];

const ROW_H: f32 = 27.0;
const MARK_W: f32 = 24.0;
const MIN_W: f32 = 46.0;
const MAX_W: f32 = 42.0;
const DASH_W: f32 = 10.0;
pub(super) const RANGE_W: f32 = MIN_W + DASH_W + MAX_W;
const BLEED: f32 = 8.0;

const PRICE_CURRENCIES: &[(&str, &str)] = &[
    ("", "Any currency"),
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

fn match_row<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &str,
    id: &str,
    mode: &mut T,
    modes: &[(T, &str, &str)],
) -> bool {
    let tone = Tone::of(ui);
    let current = modes.iter().position(|(m, ..)| m == mode).unwrap_or(0);
    let options: Vec<_> = modes.iter().map(|(_, l, h)| (*l, *h)).collect();
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
    let label = line(ui, label, regular(13.0), tone.ink3, width);
    let after = centred_y(ui.painter(), rect.left() + MARK_W, rect.center().y, label);
    let slot = Rect::from_min_max(pos2(after + 4.0, rect.top()), rect.max);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(slot));
    match select(&mut child, id, current, &options, None) {
        Some(i) if i != current => {
            *mode = modes[i].0;
            true
        }
        _ => false,
    }
}

impl Screens<'_> {
    pub(super) fn mod_filters(&mut self, ui: &mut Ui) -> bool {
        let tone = Tone::of(ui);
        let mut changed = false;
        let item = self.app.item.as_ref();
        for (i, row) in self.app.filters.iter_mut().enumerate() {
            let looks = ModLook::of(row, item);
            let top = ui.cursor().min;
            changed |= range_row(
                ui,
                RangeRow {
                    id: Id::unique("mod-filter").with(i),
                    text: &looks.text,
                    color: looks.color,
                    note: &looks.note,
                    help: &looks.help,
                    compact: false,
                    enabled: &mut row.enabled,
                    min: Some(&mut row.min),
                    max: Some(&mut row.max),
                },
            );
            let end = pos2(ui.max_rect().right(), ui.min_rect().bottom());
            changed |= narrow_menu(ui, Rect::from_min_max(top, end), row);
        }
        for text in &self.app.unfilterable_mods {
            read_only_row(ui, text);
        }
        if self.app.filters.is_empty() && self.app.unfilterable_mods.is_empty() {
            let text = "No modifiers to search by on this item.";
            let text = line(ui, text, regular(13.0), tone.ink3, ui.available_width());
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
            centred_y(ui.painter(), rect.left(), rect.center().y, text);
        }
        if self
            .app
            .filters
            .iter()
            .any(|r| is_elemental_resistance(&r.id))
        {
            let mode = &mut self.app.config.resistance_mode;
            changed |= match_row(
                ui,
                "Match resistances",
                "resistance-mode",
                mode,
                RESISTANCE_MODES,
            );
        }
        if self.app.has_added_damage() {
            let mode = &mut self.app.config.damage_mode;
            changed |= match_row(ui, "Match added damage", "damage-mode", mode, DAMAGE_MODES);
        }
        ui.add_space(8.0);
        let rule = ui.available_rect_before_wrap();
        kit::hairline(ui, rule.x_range().into(), rule.top());
        ui.add_space(8.0);
        changed | self.base_filters(ui)
    }

    fn base_filters(&mut self, ui: &mut Ui) -> bool {
        let tone = Tone::of(ui);
        let is_waystone = self
            .app
            .item
            .as_ref()
            .is_some_and(|i| i.item_class == "Waystones");
        let mut cells: Vec<RangeRow> = self
            .app
            .equipment
            .iter_mut()
            .map(|row| RangeRow {
                id: Id::unique("base-filter").with(&row.key),
                text: match row.label.as_str() {
                    "Evasion Rating" => "Evasion",
                    label => label,
                },
                color: tone.ink2,
                note: "",
                help: "",
                compact: true,
                enabled: &mut row.enabled,
                min: Some(&mut row.min),
                max: Some(&mut row.max),
            })
            .collect();
        let tier = is_waystone.then_some(("Waystone tier", &mut self.app.waystone_filter));
        let rest = [
            ("Item level", &mut self.app.ilvl_filter),
            ("Quality", &mut self.app.quality_filter),
        ];
        for (text, filter) in tier.into_iter().chain(rest) {
            let MinFilter { enabled, min } = filter;
            cells.push(RangeRow {
                id: Id::unique("base-filter").with(text),
                text,
                color: tone.ink2,
                note: "",
                help: "",
                compact: true,
                enabled,
                min: Some(min),
                max: None,
            });
        }
        let label = self.app.base_filter.as_ref().map(BaseFilter::label);
        if let (Some(base), Some(label)) = (&mut self.app.base_filter, &label) {
            cells.push(RangeRow {
                id: Id::unique("base-filter").with("base-type"),
                text: label,
                color: tone.ink2,
                note: "",
                help: BaseFilter::HELP,
                compact: true,
                enabled: &mut base.enabled,
                min: None,
                max: None,
            });
        }
        let area = ui.available_rect_before_wrap();
        let gap = 24.0;
        let half = (area.width() - gap) / 2.0;
        let mut changed = false;
        let count = cells.len();
        for (i, cell) in cells.into_iter().enumerate() {
            let at = vec2((i % 2) as f32 * (half + gap), (i / 2) as f32 * ROW_H);
            let slot = Rect::from_min_size(area.min + at, vec2(half, ROW_H));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(slot).id_salt(i));
            changed |= range_row(&mut child, cell);
        }
        let height = count.div_ceil(2) as f32 * ROW_H;
        ui.allocate_exact_size(vec2(area.width(), height), Sense::hover());
        changed
    }

    pub(super) fn extra_filter_count(&self) -> usize {
        let own_rarity = self.app.item.as_ref().map_or_default(rarity_id);
        let misc = self
            .app
            .misc
            .iter()
            .filter(|m| m.state != MiscState::Any)
            .count();
        let price = !self.app.price_filter.min.trim().is_empty()
            || !self.app.price_filter.max.trim().is_empty();
        misc + usize::from(price) + usize::from(self.app.rarity_filter != own_rarity)
    }

    pub(super) fn extra_filters(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        labelled(ui, "Price", |ui| {
            let current = PRICE_CURRENCIES
                .iter()
                .position(|(id, _)| *id == self.app.price_filter.currency)
                .unwrap_or(0);
            let options = labels(PRICE_CURRENCIES);
            if let Some(i) = select(ui, "price-currency", current, &options, Some(128.0)) {
                changed |= i != current;
                self.app.price_filter.currency = PRICE_CURRENCIES[i].0.to_string();
            }
            ui.add_space(6.0);
            changed |= field(ui, &mut self.app.price_filter.max, "max", 58.0).changed();
            ui.add_space(6.0);
            changed |= field(ui, &mut self.app.price_filter.min, "min", 58.0).changed();
        });
        labelled(ui, "Rarity", |ui| {
            let current = RARITIES
                .iter()
                .position(|(id, _)| *id == self.app.rarity_filter)
                .unwrap_or(0);
            let options = labels(RARITIES);
            if let Some(i) = select(ui, "rarity-filter", current, &options, Some(128.0)) {
                changed |= i != current;
                self.app.rarity_filter = RARITIES[i].0.to_string();
            }
        });
        ui.add_space(8.0);
        let rule = ui.available_rect_before_wrap();
        kit::hairline(ui, rule.x_range().into(), rule.top());
        ui.add_space(6.0);
        for m in &mut self.app.misc {
            const STATES: [MiscState; 3] = [MiscState::Any, MiscState::Include, MiscState::Exclude];
            labelled(ui, m.label, |ui| {
                let current = STATES.iter().position(|s| *s == m.state).unwrap_or(0);
                if let Some(i) = segmented(ui, m.key, current, &["Any", "Yes", "No"]) {
                    m.state = STATES[i];
                    changed = true;
                }
            });
        }
        changed
    }

    pub(super) fn your_rolls(&self) -> std::collections::HashMap<String, String> {
        self.app
            .filters
            .iter()
            .filter(|r| !r.is_implicit && !r.values.is_empty())
            .filter_map(|r| {
                let key = r.id.rsplit('.').next()?.to_string();
                let rolls: Vec<String> = r.values.iter().map(|v| fmt_amount(*v)).collect();
                Some((key, rolls.join("–")))
            })
            .collect()
    }
}

fn labels(options: &[(&'static str, &'static str)]) -> Vec<(&'static str, &'static str)> {
    options.iter().map(|(_, label)| (*label, "")).collect()
}

fn rarity_id(item: &Item) -> String {
    match item.rarity {
        parser::Rarity::Normal => "normal",
        parser::Rarity::Magic => "magic",
        parser::Rarity::Rare => "rare",
        parser::Rarity::Unique => "unique",
        _ => "",
    }
    .to_string()
}

pub(super) fn labelled(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    let tone = Tone::of(ui);
    let size = vec2(ui.available_width(), 33.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let label = line(ui, label, regular(13.0), tone.ink2, size.x);
    centred_y(ui.painter(), rect.left(), rect.center().y, label);
    let layout = egui::Layout::right_to_left(Align::Center);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    add(&mut child);
}

struct ModLook {
    text: String,
    color: Color32,
    note: String,
    help: String,
}

impl ModLook {
    fn of(row: &StatFilterRow, item: Option<&Item>) -> ModLook {
        let mods: Vec<_> = item
            .into_iter()
            .flat_map(|i| row.mods.iter().filter_map(|m| i.modifiers.get(*m)))
            .collect();
        let source = mods.iter().find_map(|m| m.source);
        let tier = match mods[..] {
            [only] => only.tier.map(|t| format!("T{t}")),
            _ => None,
        };
        let note = if row.is_implicit {
            "implicit".to_string()
        } else {
            tier.unwrap_or_default()
        };
        let help = mods
            .iter()
            .map(|m| format!("{}\n{}", mod_header(m), m.stats.join("\n")))
            .collect::<Vec<_>>()
            .join("\n\n");
        ModLook {
            text: row.worded(&stat_text(&row.label, &row.values)),
            color: source_text_color(source),
            note,
            help: with_hint(row, &help),
        }
    }
}

struct RangeRow<'a> {
    id: Id,
    text: &'a str,
    color: Color32,
    note: &'a str,
    help: &'a str,
    compact: bool,
    enabled: &'a mut bool,
    min: Option<&'a mut String>,
    max: Option<&'a mut String>,
}

fn range_row(ui: &mut Ui, row: RangeRow) -> bool {
    let tone = Tone::of(ui);
    let width = ui.available_width();
    let color = if *row.enabled {
        row.color
    } else {
        mix(tone.bg, row.color, 0.7)
    };
    let compact = row.compact;
    let range_w = match (&row.min, &row.max) {
        (None, _) => 0.0,
        (_, None) => MIN_W,
        _ => RANGE_W,
    };
    let mut job = if compact {
        LayoutJob::simple_singleline(row.text.to_string(), regular(13.0), color)
    } else {
        number_job(row.text, &regular(13.0), &semibold(13.0), color)
    };
    job.wrap.max_width = width - MARK_W - 4.0 - if compact { MIN_W.min(range_w) } else { RANGE_W };
    job.wrap.max_rows = if compact { 1 } else { 2 };
    job.wrap.break_anywhere = compact;
    let text = ui.fonts_mut(|f| f.layout_job(job));
    let height = (text.size().y + 12.0).max(ROW_H).round();
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());

    let ids = (row.id.with("min"), row.id.with("max"));
    let editing = ui.memory(|m| m.has_focus(ids.0) || m.has_focus(ids.1));
    let popup = egui::Popup::is_any_open(ui.ctx());
    let hot = editing || (!popup && ui.rect_contains_pointer(rect.expand2(vec2(BLEED, 0.0))));
    if hot {
        ui.painter()
            .rect_filled(rect.expand2(vec2(BLEED, 0.0)), 6.0, tone.wash);
    }

    let mut changed = false;
    let label_rect = rect.with_max_x(rect.right() - range_w - 4.0);
    let resp = ui.interact(label_rect, row.id.with("toggle"), Sense::click());
    if resp.clicked() {
        *row.enabled = !*row.enabled;
        changed = true;
    }
    if resp.has_focus() {
        let ring = egui::Stroke::new(1.0_f32, tone.ink3);
        ui.painter()
            .rect_stroke(label_rect.expand(2.0), 6.0, ring, egui::StrokeKind::Middle);
    }
    let mark = Rect::from_center_size(pos2(rect.left() + 7.5, rect.center().y), Vec2::splat(15.0));
    checkmark(ui.painter(), mark, *row.enabled, row.color, tone);
    let text_x = rect.left() + MARK_W;
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if compact && hot && row.max.is_some() {
        let clip = Rect::from_min_max(
            pos2(text_x, rect.top()),
            pos2(rect.right() - RANGE_W - 4.0, rect.bottom()),
        );
        centred_y(
            &ui.painter().with_clip_rect(clip),
            text_x,
            rect.center().y,
            text,
        );
    } else {
        centred_y(ui.painter(), text_x, rect.center().y, text);
    }
    kit::tip_beside(resp, row.help);
    let Some(min) = row.min else {
        return changed;
    };

    let cy = rect.center().y;
    let max_shown = row.max.as_ref().is_some_and(|m| !m.trim().is_empty());
    let has_max = row.max.is_some();
    let right = rect.right();
    let slot = |from: f32, w: f32| Rect::from_min_size(pos2(from, cy - 11.0), vec2(w, 22.0));
    let note_column = !compact;
    let min_slot = if hot && has_max || note_column || max_shown {
        slot(right - RANGE_W, MIN_W)
    } else {
        slot(right - MIN_W, MIN_W)
    };
    if hot {
        let well = min_slot.with_max_x(right);
        let edge = if editing {
            egui::Stroke::new(1.0_f32, fade(accent_gold(), 0.8))
        } else {
            egui::Stroke::NONE
        };
        ui.painter()
            .rect(well, 5.0, tone.well, edge, egui::StrokeKind::Middle);
    }
    let value_ink = if *row.enabled {
        tone.ink
    } else {
        mix(tone.bg, tone.ink, 0.6)
    };
    let mut edit =
        |ui: &mut Ui, id: Id, text: &mut String, rect: Rect, hint: &str, align: Align| {
            let hint = if hot { hint } else { "" };
            let edit = egui::TextEdit::singleline(text)
                .id(id)
                .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(5, 2)))
                .font(medium(13.0))
                .text_color(value_ink)
                .align(egui::Align2([align, egui::Align::Center]))
                .hint_text(field::hint(hint, medium(13.0), tone.ink3));
            changed |= kit::place(ui, rect, edit).changed();
        };
    let filled = !min.trim().is_empty();
    let align = if hot { Align::Center } else { Align::RIGHT };
    let min_rect = if hot || max_shown {
        min_slot
    } else {
        min_slot.translate(vec2(-6.0, 0.0))
    };
    edit(ui, ids.0, min, min_rect, "min", align);
    if let Some(max) = row.max {
        if hot || max_shown {
            let at = slot(right - MAX_W, MAX_W);
            edit(
                ui,
                ids.1,
                max,
                at,
                "max",
                if hot { Align::Center } else { Align::LEFT },
            );
            let dash = line(ui, "–", regular(13.0), tone.ink3, 20.0);
            let x = right - MAX_W - DASH_W / 2.0 - dash.size().x / 2.0;
            centred_y(ui.painter(), x, cy, dash);
        }
    }
    if !hot && !max_shown {
        if filled {
            let plus = line(ui, "+", medium(13.0), mix(tone.bg, value_ink, 0.65), 20.0);
            centred_y(ui.painter(), min_rect.right() - 4.0, cy, plus);
        }
        if !row.note.is_empty() {
            let note = line(ui, row.note, regular(12.0), tone.ink3, 48.0);
            right_aligned(ui.painter(), right, cy, note);
        }
    }
    changed
}

fn without_rolls(text: &str) -> String {
    let text = text.trim_end_matches("— Unscalable Value").trim_end();
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('(') {
        let range = after.split_once(')').filter(|(inside, _)| {
            before.ends_with(char::is_alphanumeric) && inside.trim_start_matches('-').contains('-')
        });
        out.push_str(before);
        if let Some((_, tail)) = range {
            rest = tail;
        } else {
            out.push('(');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn read_only_row(ui: &mut Ui, text: &str) {
    let tone = Tone::of(ui);
    let width = ui.available_width();
    let mut job = LayoutJob::simple(
        without_rolls(text),
        regular(13.0),
        tone.ink3,
        width - MARK_W - RANGE_W,
    );
    job.wrap.max_rows = 2;
    let text = ui.fonts_mut(|f| f.layout_job(job));
    let height = (text.size().y + 12.0).max(ROW_H).round();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let y = rect.center().y;
    icon(
        ui.painter(),
        pos2(rect.left() + 7.5, y),
        ph::MINUS,
        12.0,
        tone.ink3,
    );
    centred_y(ui.painter(), rect.left() + MARK_W, y, text);
    let note = line(ui, "not searchable", regular(12.0), tone.ink3, 96.0);
    right_aligned(ui.painter(), rect.right(), y, note);
    tip(
        resp,
        "The trade site has no filter for this modifier, so it can't narrow the search.",
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roll_ranges_are_dropped_and_other_brackets_kept() {
        for (raw, shown) in [
            (
                "30(26-30)% Chance to gain a Charge",
                "30% Chance to gain a Charge",
            ),
            (
                "Legacy of Quicksilver(Amethyst-Topaz) — Unscalable Value",
                "Legacy of Quicksilver",
            ),
            ("-5(-8--3) to Rage (Local)", "-5 to Rage (Local)"),
            ("uses remaining (Tablets", "uses remaining (Tablets"),
        ] {
            assert_eq!(without_rolls(raw), shown);
        }
    }
}
