use egui::{pos2, vec2, Align2, Color32, CursorIcon, Rect, Sense, Ui};
use trade_api::{is_elemental_resistance, DamageMode, MiscState, ResistanceMode};

use super::Screens;
use crate::looks::common::dropdown;
use crate::looks::common::narrow::narrow_menu;
use crate::model::{BaseFilter, MinFilter};

use super::item_card::{source_text_color, stat_color};
use super::kit::{self, body, line, put, strong, Explain, Tone, RADIUS, ROW};
use super::theme::{active, mix};

const RESISTANCE_MODES: [(ResistanceMode, &str, &str); 3] = [
    (
        ResistanceMode::Fungible,
        "Any element",
        "Fire, Cold and Lightning count as interchangeable, matched by value, so you \
         see the widest pool of comparable items",
    ),
    (
        ResistanceMode::Specific,
        "Exact element",
        "Each element must match, so a Fire roll only finds Fire",
    ),
    (
        ResistanceMode::Total,
        "Total only",
        "Search by the summed total Elemental Resistance",
    ),
];

const DAMAGE_MODES: [(DamageMode, &str, &str); 3] = [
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
        "Exact",
        "A lightning roll only finds lightning.",
    ),
];

const PRICE_CURRENCIES: [(&str, &str, &str); 4] = [
    ("", "any", "Prices in any currency"),
    ("exalted", "ex", "Only prices in Exalted Orbs"),
    ("divine", "div", "Only prices in Divine Orbs"),
    ("chaos", "chaos", "Only prices in Chaos Orbs"),
];

/// `any` emits no rarity filter (search every rarity), matching the trade site.
const RARITIES: [(&str, &str); 5] = [
    ("any", "Any"),
    ("normal", "Normal"),
    ("magic", "Magic"),
    ("rare", "Rare"),
    ("unique", "Unique"),
];

const FIELD_W: f32 = 52.0;
const MAX_LIST_H: f32 = 16.0 * ROW;

fn match_row<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &str,
    mode: &mut T,
    modes: [(T, &'static str, &'static str); 3],
) -> bool {
    let mut changed = false;
    kit::row(ui, 30.0, |ui, rect| {
        let label = line(ui, label, body(14.5), active().dim, f32::INFINITY);
        let at = pos2(rect.left(), rect.top() + 12.0);
        let left = put(ui, at, Align2::LEFT_CENTER, label);
        let area = Rect::from_min_max(
            pos2(left.right() + 12.0, rect.top()),
            pos2(rect.right(), rect.top() + 24.0),
        );
        kit::ltr(ui, area, 0.0, |ui| changed = kit::choices(ui, mode, modes));
    });
    changed
}

impl Screens<'_> {
    pub(super) fn active_filter_count(&self) -> usize {
        let mins = [
            &self.app.ilvl_filter,
            &self.app.quality_filter,
            &self.app.waystone_filter,
        ];
        let price = &self.app.price_filter;
        self.app.filters.iter().filter(|f| f.enabled).count()
            + self.app.equipment.iter().filter(|e| e.enabled).count()
            + self
                .app
                .misc
                .iter()
                .filter(|m| m.state != MiscState::Any)
                .count()
            + mins.iter().filter(|m| m.value().is_some()).count()
            + usize::from(!price.min.trim().is_empty() || !price.max.trim().is_empty())
            + usize::from(self.app.exact_base())
    }

    pub(super) fn filters_drawer(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;

        if self
            .app
            .filters
            .iter()
            .any(|r| is_elemental_resistance(&r.id))
        {
            let mode = &mut self.app.config.resistance_mode;
            changed |= match_row(ui, "Match resistances by", mode, RESISTANCE_MODES);
        }
        if self.app.has_added_damage() {
            let mode = &mut self.app.config.damage_mode;
            changed |= match_row(ui, "Match added damage by", mode, DAMAGE_MODES);
        }

        let rows =
            self.app.equipment.len() + self.app.filters.len() + self.app.unfilterable_mods.len();
        egui::ScrollArea::vertical()
            .scroll_source(dropdown::NO_DRAG)
            .id_salt("mods")
            .max_height(MAX_LIST_H)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for e in &mut self.app.equipment {
                    let color = active().ink;
                    changed |= filter_row(
                        ui,
                        &mut e.enabled,
                        &e.label,
                        color,
                        "",
                        &mut e.min,
                        &mut e.max,
                    );
                }
                for f in &mut self.app.filters {
                    let note = if f.is_implicit { "implicit" } else { "" };
                    let color = match f.origin.source {
                        None => stat_color(&f.id),
                        source => source_text_color(source),
                    };
                    let text = f.worded(&f.label);
                    let top = ui.cursor().min;
                    changed |= filter_row(
                        ui,
                        &mut f.enabled,
                        &text,
                        color,
                        note,
                        &mut f.min,
                        &mut f.max,
                    );
                    let area = Rect::from_min_size(top, vec2(ui.available_width(), ROW));
                    changed |= narrow_menu(ui, area, f);
                }
                for text in &self.app.unfilterable_mods {
                    unsearchable_row(ui, text);
                }
            });

        if rows > 0 {
            kit::hairline(ui, 8.0, 8.0);
        }
        changed |= self.general_filters(ui);
        ui.add_space(6.0);
        changed |= self.misc_filters(ui);
        ui.add_space(10.0);

        if changed {
            self.app.filters_edited();
        }
        self.apply_row(ui)
    }

    fn apply_row(&self, ui: &mut Ui) -> bool {
        let mut requery = false;
        kit::row(ui, 26.0, |ui, rect| {
            let tone = if self.app.filter_dirty {
                Tone::Loud
            } else {
                Tone::Plain
            };
            let mut left = rect.left();
            kit::ltr(ui, rect, 0.0, |ui| {
                let response = kit::button(ui, "Apply now", tone);
                left = response.rect.right() + 10.0;
                requery = response.clicked();
            });
            let text = if self.app.filter_dirty {
                "or wait, it searches by itself 4 seconds after the last change"
            } else {
                "Changes apply by themselves after 4 seconds"
            };
            let galley = line(ui, text, body(13.5), active().dim, rect.right() - left);
            put(ui, pos2(left, rect.center().y), Align2::LEFT_CENTER, galley);
        });
        requery
    }

    fn general_filters(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        let theme = active();
        kit::row(ui, 28.0, |ui, rect| {
            kit::ltr(ui, rect, 6.0, |ui| {
                label(ui, "Price", theme.dim);
                changed |= kit::number("min")
                    .show(ui, &mut self.app.price_filter.min)
                    .changed();
                label(ui, "to", theme.dim);
                changed |= kit::number("max")
                    .show(ui, &mut self.app.price_filter.max)
                    .changed();
                ui.add_space(2.0);
                let options = PRICE_CURRENCIES.map(|(id, l, tip)| (id.to_string(), l, tip));
                let any = String::new();
                changed |=
                    kit::choices_or(ui, &mut self.app.price_filter.currency, Some(&any), options);
            });
            kit::rtl(ui, rect, 0.0, |ui| {
                changed |= min_filter(ui, "Item level", &mut self.app.ilvl_filter);
            });
        });
        kit::row(ui, 28.0, |ui, rect| {
            kit::ltr(ui, rect, 6.0, |ui| {
                label(ui, "Rarity", theme.dim);
                let options = RARITIES.map(|(id, l)| (id.to_string(), l, ""));
                let any = "any".to_string();
                changed |= kit::choices_or(ui, &mut self.app.rarity_filter, Some(&any), options);
            });
            let waystone = self
                .app
                .item
                .as_ref()
                .is_some_and(|i| i.item_class == "Waystones");
            kit::rtl(ui, rect, 18.0, |ui| {
                changed |= min_filter(ui, "Quality", &mut self.app.quality_filter);
                if waystone {
                    changed |= min_filter(ui, "Tier", &mut self.app.waystone_filter);
                }
            });
        });
        if let Some(base) = &mut self.app.base_filter {
            kit::row(ui, 28.0, |ui, rect| {
                kit::ltr(ui, rect, 6.0, |ui| {
                    let label = base.label();
                    changed |= kit::tick(ui, &mut base.enabled, &label)
                        .tip(BaseFilter::HELP)
                        .changed();
                });
            });
        }
        changed
    }

    fn misc_filters(&mut self, ui: &mut Ui) -> bool {
        const COLUMN_GAP: f32 = 28.0;
        let mut changed = false;
        let theme = active();
        for pair in self.app.misc.chunks_mut(2) {
            kit::row(ui, ROW, |ui, rect| {
                let width = (rect.width() - COLUMN_GAP) / 2.0;
                for (i, m) in pair.iter_mut().enumerate() {
                    let cell = Rect::from_min_size(
                        rect.min + vec2(i as f32 * (width + COLUMN_GAP), 0.0),
                        vec2(width, rect.height()),
                    );
                    let on = m.state != MiscState::Any;
                    let font = if on { strong(14.5) } else { body(14.5) };
                    let ink = if on { theme.ink } else { theme.dim };
                    let name = line(ui, m.label, font, ink, width);
                    put(ui, cell.left_center(), Align2::LEFT_CENTER, name);
                    let options = [
                        (MiscState::Any, "any", "Doesn't matter"),
                        (MiscState::Include, "yes", "Only items with this"),
                        (MiscState::Exclude, "no", "Only items without this"),
                    ];
                    kit::ltr(ui, cell.with_min_x(cell.right() - 102.0), 0.0, |ui| {
                        ui.push_id(m.key, |ui| {
                            changed |=
                                kit::choices_or(ui, &mut m.state, Some(&MiscState::Any), options);
                        });
                    });
                }
            });
        }
        changed
    }
}

fn label(ui: &mut Ui, text: &str, color: Color32) {
    let galley = line(ui, text, body(14.5), color, f32::INFINITY);
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    put(ui, rect.left_center(), Align2::LEFT_CENTER, galley);
}

fn filter_row(
    ui: &mut Ui,
    enabled: &mut bool,
    text: &str,
    color: Color32,
    note: &str,
    min: &mut String,
    max: &mut String,
) -> bool {
    const GAP: f32 = 4.0;
    let mut changed = false;
    kit::row(ui, ROW, |ui, rect| {
        let theme = active();
        let hit = rect.with_max_x(rect.right() - 2.0 * FIELD_W - GAP - 8.0);
        let response = ui
            .interact(hit, ui.auto_id_with("row"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if response.clicked() {
            *enabled = !*enabled;
            changed = true;
        }
        if response.hovered() {
            ui.painter()
                .rect_filled(hit.with_min_x(hit.left() - 4.0), RADIUS, theme.key(false));
        }
        let mid = rect.center().y;
        kit::paint_tick(
            ui,
            pos2(rect.left() + 8.0, mid),
            *enabled,
            response.hovered(),
        );
        let mut right = hit.right() - 8.0;
        if !note.is_empty() {
            let note = line(ui, note, body(13.5), theme.dim, f32::INFINITY);
            right = put(ui, pos2(right, mid), Align2::RIGHT_CENTER, note).left() - 8.0;
        }
        let ink = if *enabled {
            color
        } else {
            mix(color, theme.overlay_fill.to_opaque(), 0.35)
        };
        let left = rect.left() + 26.0;
        let galley = line(ui, text, body(14.5), ink, right - left);
        let elided = galley.elided;
        put(ui, pos2(left, mid), Align2::LEFT_CENTER, galley);
        if elided {
            response.tip(text);
        }

        let fields = rect.with_min_x(rect.right() - 2.0 * FIELD_W - GAP);
        kit::ltr(ui, fields, GAP, |ui| {
            for (hint, value) in [("min", min), ("max", max)] {
                if kit::number(hint).show(ui, value).changed() {
                    *enabled |= !value.trim().is_empty();
                    changed = true;
                }
            }
        });
    });
    changed
}

fn unsearchable_row(ui: &mut Ui, text: &str) {
    kit::row(ui, ROW, |ui, rect| {
        let theme = active();
        let mid = rect.center().y;
        let note = line(ui, "not searchable", body(13.5), theme.dim, f32::INFINITY);
        let right = put(ui, pos2(rect.right(), mid), Align2::RIGHT_CENTER, note).left() - 12.0;
        let left = rect.left() + 26.0;
        let galley = line(ui, text, body(14.5), theme.dim, right - left);
        put(ui, pos2(left, mid), Align2::LEFT_CENTER, galley);
        ui.interact(rect, ui.auto_id_with("row"), Sense::hover())
            .tip(format!(
                "{text}. The trade site has no filter for this mod, so it can't narrow the search"
            ));
    });
}

fn min_filter(ui: &mut Ui, text: &str, filter: &mut MinFilter) -> bool {
    let mut changed = false;
    let size = vec2(kit::tick_width(ui, text) + 6.0 + FIELD_W, 24.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    kit::ltr(ui, rect, 6.0, |ui| {
        changed |= kit::tick(ui, &mut filter.enabled, text)
            .tip(format!(
                "Only show listings with at least this {}",
                text.to_lowercase()
            ))
            .changed();
        if kit::number("min").show(ui, &mut filter.min).changed() {
            filter.enabled |= !filter.min.trim().is_empty();
            changed = true;
        }
    });
    changed
}
