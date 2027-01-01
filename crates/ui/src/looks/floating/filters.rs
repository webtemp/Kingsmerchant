use egui::{pos2, vec2, Align, Color32, Id, Rect, Stroke, Ui};
use egui_phosphor::regular as ph;

use trade_api::{is_elemental_resistance, DamageMode, MiscState, ResistanceMode};

use super::Screens;
use crate::looks::common::narrow::narrow_menu;

use super::item_card::source_color;
use super::kit::{self, bold, medium, Field};
use super::shape::{Blade, Side};
use super::theme::{self, affix};
use super::wings::Wings;

pub(super) const UNDOCKED: f32 = 14.0;
pub(super) const MORE_ROWS: usize = 6;
const CHIPS_PER_ROW: usize = 2;
const FIELD: f32 = 40.0;

const RESISTANCE_MODES: &[(ResistanceMode, &str, &str)] = &[
    (
        ResistanceMode::Fungible,
        "any element",
        "Fire, cold and lightning count as interchangeable, matched by value, \
         so you see the widest pool of comparable items.",
    ),
    (
        ResistanceMode::Specific,
        "exact",
        "Each element must match: a fire roll only finds fire.",
    ),
    (
        ResistanceMode::Total,
        "total",
        "Search only by the summed total elemental resistance.",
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

const PRICE_CURRENCIES: &[(&str, &str, &str)] = &[
    ("", "any", "Prices in any currency"),
    ("exalted", "exalted", ""),
    ("divine", "divine", ""),
    ("chaos", "chaos", ""),
];

/// `any` emits no rarity filter (search every rarity), matching the trade site.
const RARITIES: &[(&str, &str, &str)] = &[
    ("any", "any", "Search every rarity"),
    ("normal", "normal", ""),
    ("magic", "magic", ""),
    ("rare", "rare", ""),
    ("unique", "unique", ""),
];

struct Bound<'a> {
    id: Id,
    label: String,
    color: Color32,
    enabled: &'a mut bool,
    min: Option<&'a mut String>,
    max: Option<&'a mut String>,
    docks: bool,
}

pub(super) fn chip_sizes(count: usize) -> Vec<usize> {
    let rows = count.div_ceil(CHIPS_PER_ROW);
    (0..rows)
        .map(|row| count / rows + usize::from(row < count % rows))
        .collect()
}

fn short_label(label: &str) -> &str {
    label.strip_suffix(" Rating").unwrap_or(label)
}

impl Screens<'_> {
    fn is_waystone(&self) -> bool {
        self.app
            .item
            .as_ref()
            .is_some_and(|i| i.item_class == "Waystones")
    }

    fn chip_count(&self) -> usize {
        self.app.equipment.len()
            + 2
            + usize::from(self.is_waystone())
            + usize::from(self.app.base_filter.is_some())
    }

    fn has_resistance(&self) -> bool {
        self.app
            .filters
            .iter()
            .any(|r| is_elemental_resistance(&r.id))
    }

    pub(super) fn filter_rows(&self) -> usize {
        chip_sizes(self.chip_count()).len()
            + usize::from(self.has_resistance())
            + usize::from(self.app.has_added_damage())
            + self.app.filters.len().max(1)
            + self.app.unfilterable_mods.len()
    }

    pub(super) fn active_elsewhere(&self) -> usize {
        let price = &self.app.price_filter;
        let priced = [&price.min, &price.max, &price.currency]
            .iter()
            .any(|v| !v.is_empty());
        let misc = self.app.misc.iter().filter(|m| m.state != MiscState::Any);
        misc.count() + usize::from(priced)
    }

    fn mark_changed(&mut self, changed: bool) {
        if changed {
            self.app.filters_edited();
        }
    }

    pub(super) fn filters_page(&mut self, ui: &mut Ui, wings: &Wings) {
        let mut changed = false;
        let mut row = 0;
        let sizes = chip_sizes(self.chip_count());
        let waystone = self.is_waystone();
        let resistance = self.has_resistance();
        {
            let mut chips: Vec<Bound> = Vec::new();
            for (i, r) in self.app.equipment.iter_mut().enumerate() {
                chips.push(Bound {
                    id: Id::unique("equipment").with(i),
                    label: short_label(&r.label).to_string(),
                    color: theme::text(),
                    enabled: &mut r.enabled,
                    min: Some(&mut r.min),
                    max: Some(&mut r.max),
                    docks: false,
                });
            }
            for (on, label, filter) in [
                (waystone, "Tier", &mut self.app.waystone_filter),
                (true, "Item level", &mut self.app.ilvl_filter),
                (true, "Quality", &mut self.app.quality_filter),
            ] {
                if on {
                    chips.push(Bound {
                        id: Id::unique("general").with(label),
                        label: label.to_string(),
                        color: theme::text(),
                        enabled: &mut filter.enabled,
                        min: Some(&mut filter.min),
                        max: None,
                        docks: false,
                    });
                }
            }
            if let Some(base) = &mut self.app.base_filter {
                chips.push(Bound {
                    id: Id::unique("general").with("base-type"),
                    label: base.label(),
                    color: theme::text(),
                    enabled: &mut base.enabled,
                    min: None,
                    max: None,
                    docks: false,
                });
            }
            let mut chips = chips.into_iter();
            for size in sizes {
                let these: Vec<Bound> = chips.by_ref().take(size).collect();
                if let Some(blade) = wings.row(ui, Side::Left, row) {
                    let weights = vec![1.0; size];
                    for (piece, chip) in blade.split(&weights).iter().zip(these) {
                        changed |= bound(ui, wings, piece, chip);
                    }
                }
                row += 1;
            }
        }

        if resistance {
            if let Some(blade) = wings.row(ui, Side::Left, row) {
                blade.paint(ui.painter(), theme::ink(), theme::rim());
                wings.content(ui);
                let rect = blade.inner();
                let label = kit::line(ui, &[("Resistances", medium(15.0), theme::dim())], 90.0);
                kit::left(ui.painter(), rect, label);
                let id = Id::unique("resistance-mode");
                let mode = self.app.config.resistance_mode;
                if let Some(mode) = kit::options(ui, rect, id, RESISTANCE_MODES, mode) {
                    self.app.config.resistance_mode = mode;
                    changed = true;
                }
            }
            row += 1;
        }

        if self.app.has_added_damage() {
            if let Some(blade) = wings.row(ui, Side::Left, row) {
                blade.paint(ui.painter(), theme::ink(), theme::rim());
                wings.content(ui);
                let rect = blade.inner();
                let label = kit::line(ui, &[("Added damage", medium(15.0), theme::dim())], 110.0);
                kit::left(ui.painter(), rect, label);
                let id = Id::unique("damage-mode");
                let mode = self.app.config.damage_mode;
                if let Some(mode) = kit::options(ui, rect, id, DAMAGE_MODES, mode) {
                    self.app.config.damage_mode = mode;
                    changed = true;
                }
            }
            row += 1;
        }

        if self.app.filters.is_empty() {
            if let Some(blade) = wings.row(ui, Side::Left, row) {
                let text = "No mods to search by on this item";
                plain_row(ui, wings, &blade, text, theme::dim(), "");
            }
            row += 1;
        }
        for (i, r) in self.app.filters.iter_mut().enumerate() {
            if let Some(blade) = wings.row(ui, Side::Left, row) {
                let label = r.worded(&r.origin.line);
                let source = r.origin.source;
                let stat = Bound {
                    id: Id::unique("stat").with(i),
                    label: if r.is_implicit {
                        format!("{label} (implicit)")
                    } else {
                        label
                    },
                    color: if source.is_some() {
                        source_color(source)
                    } else {
                        affix()
                    },
                    enabled: &mut r.enabled,
                    min: Some(&mut r.min),
                    max: Some(&mut r.max),
                    docks: true,
                };
                changed |= bound(ui, wings, &blade, stat);
                changed |= narrow_menu(ui, blade.rect(), r);
            }
            row += 1;
        }

        for line in &self.app.unfilterable_mods {
            if let Some(blade) = wings.row(ui, Side::Left, row) {
                let help =
                    "The trade site has no filter for this mod, so it can't narrow the search.";
                plain_row(ui, wings, &blade, line, theme::faint(), help);
            }
            row += 1;
        }
        ui.set_opacity(1.0);
        self.mark_changed(changed);
    }

    pub(super) fn more_page(&mut self, ui: &mut Ui, wings: &Wings) {
        let mut changed = false;
        if let Some(blade) = wings.row(ui, Side::Left, 0) {
            blade.paint(ui.painter(), theme::ink(), theme::rim());
            wings.content(ui);
            let rect = blade.inner();
            let label = kit::line(ui, &[("Price", medium(15.0), theme::text())], 60.0);
            kit::left(ui.painter(), rect, label);
            let mut spot = Rect::from_min_size(
                pos2(rect.min.x + 40.0, rect.min.y),
                vec2(FIELD + 6.0, rect.height()),
            );
            let id = Id::unique("price-filter");
            changed |= number(
                ui,
                spot,
                id.with("min"),
                &mut self.app.price_filter.min,
                "min",
            );
            spot = spot.translate(vec2(FIELD + 18.0, 0.0));
            changed |= number(
                ui,
                spot,
                id.with("max"),
                &mut self.app.price_filter.max,
                "max",
            );
            let dash = pos2(spot.min.x - 6.0, rect.center().y);
            let anchor = egui::Align2::CENTER_CENTER;
            ui.painter()
                .text(dash, anchor, "–", medium(15.0), theme::dim());
            let rest = rect.with_min_x(spot.max.x + 6.0);
            let current = self.app.price_filter.currency.clone();
            if let Some(c) = kit::options(ui, rest, id, PRICE_CURRENCIES, current.as_str()) {
                self.app.price_filter.currency = c.to_string();
                changed = true;
            }
        }
        if let Some(blade) = wings.row(ui, Side::Left, 1) {
            blade.paint(ui.painter(), theme::ink(), theme::rim());
            wings.content(ui);
            let rect = blade.inner();
            let label = kit::line(ui, &[("Rarity", medium(15.0), theme::text())], 60.0);
            kit::left(ui.painter(), rect, label);
            let current = match self.app.rarity_filter.as_str() {
                "" => "any",
                other => other,
            }
            .to_string();
            let id = Id::unique("rarity-filter");
            if let Some(r) = kit::options(ui, rect, id, RARITIES, current.as_str()) {
                self.app.rarity_filter = r.to_string();
                changed = true;
            }
        }
        for (i, pair) in self.app.misc.chunks_mut(2).enumerate() {
            let Some(blade) = wings.row(ui, Side::Left, 2 + i) else {
                continue;
            };
            for (piece, m) in blade.split(&[1.0, 1.0]).iter().zip(pair) {
                changed |= tri_state(ui, wings, piece, m.key, m.label, &mut m.state);
            }
        }
        ui.set_opacity(1.0);
        self.mark_changed(changed);
    }
}

fn plain_row(ui: &mut Ui, wings: &Wings, blade: &Blade, text: &str, color: Color32, help: &str) {
    blade.paint(ui.painter(), theme::ink(), theme::rim());
    wings.content(ui);
    let rect = blade.inner();
    let galley = kit::shrink(ui, text, 15.0, rect.width(), color);
    kit::left(ui.painter(), rect, galley);
    let id = Id::unique("plain-row").with(text);
    let response = ui.interact(blade.rect(), id, egui::Sense::hover());
    kit::tip(ui, &response, help);
}

fn number(ui: &mut Ui, rect: Rect, id: Id, value: &mut String, hint: &str) -> bool {
    let field = Field {
        id,
        hint,
        align: Align::Center,
        color: theme::text(),
        secret: false,
    };
    kit::field(ui, rect, value, &field).changed()
}

fn tick(ui: &Ui, center: egui::Pos2, on: f32) {
    let painter = ui.painter();
    if on < 1.0 {
        let ring = Stroke::new(1.5_f32, theme::faint());
        painter.circle_stroke(center, 4.0, ring);
    }
    if on > 0.0 {
        painter.circle_filled(center, 5.0 * on, theme::accent());
    }
}

fn bound(ui: &mut Ui, wings: &Wings, blade: &Blade, bound: Bound) -> bool {
    let mut changed = false;
    let on = ui
        .ctx()
        .animate_bool_with_time(bound.id.with("on"), *bound.enabled, 0.12);
    let blade = if bound.docks {
        blade.shifted(UNDOCKED * (1.0 - on))
    } else {
        *blade
    };
    let toggle = kit::hit(ui, blade.rect(), bound.id);
    if toggle.clicked() {
        *bound.enabled = !*bound.enabled;
        changed = true;
    }
    let fill = if ui.rect_contains_pointer(blade.rect()) {
        theme::raised().gamma_multiply(kit::alpha())
    } else {
        theme::ink()
    };
    let painted = ui.painter().opacity();
    blade.paint(ui.painter(), fill, theme::rim());
    wings.content(ui);
    let rect = blade.inner();
    let y = rect.center().y;
    tick(ui, pos2(rect.min.x + 5.0, y), on);

    let strength = 0.5 + 0.5 * on;
    let mut right = rect.max.x;
    let open_id = Id::unique("open-max");
    if let Some(max) = bound.max {
        let opened = ui.data(|d| d.get_temp::<Id>(open_id)) == Some(bound.id);
        if opened || !max.is_empty() {
            let spot = Rect::from_x_y_ranges(right - FIELD..=right, rect.y_range());
            let id = bound.id.with("max");
            changed |= number(ui, spot, id, max, "max");
            let focused = ui.memory(|m| m.has_focus(id));
            if opened && !focused && max.is_empty() && ui.input(|i| i.pointer.any_pressed()) {
                ui.data_mut(|d| d.remove::<Id>(open_id));
            }
            right -= FIELD + 11.0;
            ui.painter().text(
                pos2(right + 5.5, y),
                egui::Align2::CENTER_CENTER,
                "–",
                medium(15.0),
                theme::dim(),
            );
        } else {
            let spot = Rect::from_x_y_ranges(right - 13.0..=right + 3.0, rect.y_range());
            let plus = kit::hit(ui, spot, bound.id.with("plus"));
            let color = if plus.hovered() {
                theme::accent()
            } else {
                theme::dim()
            };
            draw_plus(ui, spot, color);
            kit::tip(ui, &plus, "Set a maximum too");
            if plus.clicked() {
                ui.data_mut(|d| d.insert_temp(open_id, bound.id));
                ui.memory_mut(|m| m.request_focus(bound.id.with("max")));
            }
            right -= 15.0;
        }
    } else if bound.min.is_some() {
        let spot = Rect::from_x_y_ranges(right - 13.0..=right + 3.0, rect.y_range());
        draw_plus(ui, spot, theme::dim());
        right -= 15.0;
    }
    if let Some(min) = bound.min {
        let spot = Rect::from_x_y_ranges(right - FIELD..=right, rect.y_range());
        changed |= number(ui, spot, bound.id.with("min"), min, "min");
        right -= FIELD + 6.0;
    }

    let room = Rect::from_x_y_ranges(rect.min.x + 17.0..=right, rect.y_range());
    let color = bound.color.gamma_multiply(strength);
    let galley = kit::shrink(ui, &bound.label, 15.0, room.width(), color);
    if galley.elided {
        kit::tip(ui, &toggle, &bound.label);
    }
    kit::left(ui.painter(), room, galley);
    ui.set_opacity(painted);
    changed
}

fn draw_plus(ui: &Ui, spot: Rect, color: Color32) {
    let anchor = egui::Align2::CENTER_CENTER;
    let center = spot.center() - vec2(0.0, 1.5);
    ui.painter().text(center, anchor, "+", bold(16.0), color);
}

fn tri_state(
    ui: &mut Ui,
    wings: &Wings,
    blade: &Blade,
    key: &str,
    label: &str,
    state: &mut MiscState,
) -> bool {
    let painted = ui.painter().opacity();
    let response = kit::hit(ui, blade.rect(), Id::unique("misc").with(key));
    let next = match (response.clicked(), response.secondary_clicked(), *state) {
        (true, _, MiscState::Any) | (_, true, MiscState::Exclude) => Some(MiscState::Include),
        (true, _, MiscState::Include) | (_, true, MiscState::Any) => Some(MiscState::Exclude),
        (true, _, MiscState::Exclude) | (_, true, MiscState::Include) => Some(MiscState::Any),
        _ => None,
    };
    if let Some(next) = next {
        *state = next;
    }
    let fill = if response.hovered() {
        theme::raised().gamma_multiply(kit::alpha())
    } else {
        theme::ink()
    };
    blade.paint(ui.painter(), fill, theme::rim());
    wings.content(ui);
    let rect = blade.inner();
    let mark = Rect::from_min_size(rect.min, vec2(12.0, rect.height()));
    let (word, color, name) = match state {
        MiscState::Any => {
            tick(ui, mark.center(), 0.0);
            ("any", theme::faint(), theme::dim())
        }
        MiscState::Include => {
            tick(ui, mark.center(), 1.0);
            ("yes", theme::accent(), theme::text())
        }
        MiscState::Exclude => {
            kit::draw_icon(ui.painter(), mark, ph::PROHIBIT, 15.0, theme::BAD);
            ("no", theme::BAD, theme::text())
        }
    };
    let word = kit::line(ui, &[(word, bold(14.0), color)], 30.0);
    let end = kit::right(ui.painter(), rect, word).left();
    let room = Rect::from_x_y_ranges(rect.min.x + 18.0..=end - 6.0, rect.y_range());
    let galley = kit::shrink(ui, label, 15.0, room.width(), name);
    kit::left(ui.painter(), room, galley);
    kit::tip(
        ui,
        &response,
        "Click for any, yes (must have it), no (must not)",
    );
    ui.set_opacity(painted);
    next.is_some()
}

#[cfg(test)]
mod tests {
    use super::chip_sizes;

    #[test]
    fn chips_spread_evenly_over_as_few_rows_as_fit() {
        assert_eq!(chip_sizes(2), [2]);
        assert_eq!(chip_sizes(3), [2, 1]);
        assert_eq!(chip_sizes(5), [2, 2, 1]);
        assert_eq!(chip_sizes(6), [2, 2, 2]);
    }
}
