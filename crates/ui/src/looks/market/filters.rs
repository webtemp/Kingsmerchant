//! The filter tabs (modifiers, properties, miscellaneous) and the search row.

use std::sync::Arc;

use egui::{pos2, vec2, Align2, Color32, Galley, Id, Rect, Sense, Ui};
use egui_phosphor::fill as ph;

use trade_api::{is_elemental_resistance, DamageMode, MiscState, ResistanceMode};

use super::Screens;
use crate::craft::{Imagined, RowCraft};
use crate::looks::common::dropdown;
use crate::looks::common::narrow::{narrow_menu, with_hint};
use crate::model::{open_affix_slots, BaseFilter, MinFilter, StatFilterRow, View};

use super::craft::{CRAFT_W, IMAGINED};
use super::item_card::{self, rank_color, source_color};
use super::kit::{
    button_at, caps, dim, dropdown, elided, entry, fitted_lines, icon_button, plain, put_galley,
    strip, tick, tip, well_at, write, Choice, Entry, Glow, IconButton, ASH, CREAM, SOOT, TAN,
};
use super::origin::{trace_mods, untraced, without_roll_ranges, ModOrigin, Origins};
use super::FilterTab;

const RESISTANCE_MODES: &[Choice<ResistanceMode>] = &[
    Choice {
        value: ResistanceMode::Fungible,
        label: "Any element",
        help: "Any element counts: searches Fire/Cold/Lightning as interchangeable, \
               matched by value so you see the widest pool of comparable items.",
    },
    Choice {
        value: ResistanceMode::Specific,
        label: "Exact",
        help: "Each element must match exactly: a Fire roll only finds Fire.",
    },
    Choice {
        value: ResistanceMode::Total,
        label: "Total",
        help: "Search by the summed +#% total Elemental Resistance only.",
    },
];

const MODE_W: f32 = 118.0;
const DAMAGE_W: f32 = 272.0;

const DAMAGE_MODES: &[Choice<DamageMode>] = &[
    Choice {
        value: DamageMode::AnyElement,
        label: "Any element",
        help: "Fire, cold and lightning count as the same, matched by tier: a tier 2 lightning \
         roll also finds tier 2 fire and cold.",
    },
    Choice {
        value: DamageMode::WithPhysical,
        label: "Any + physical",
        help: "The same, but physical of that tier counts too.",
    },
    Choice {
        value: DamageMode::Exact,
        label: "Exact",
        help: "A lightning roll only finds lightning.",
    },
];

const PRICE_CURRENCIES: &[(&str, &str)] = &[
    ("", "Any"),
    ("exalted", "Exalted"),
    ("divine", "Divine"),
    ("chaos", "Chaos"),
];

/// `any` emits no rarity filter (search every rarity), matching the trade site.
const RARITIES: &[(&str, &str)] = &[
    ("any", "Any"),
    ("normal", "Normal"),
    ("magic", "Magic"),
    ("rare", "Rare"),
    ("unique", "Unique"),
];

const MISC_CHOICES: [(MiscState, &str); 3] = [
    (MiscState::Any, "Any"),
    (MiscState::Include, "Yes"),
    (MiscState::Exclude, "No"),
];

pub(super) const ROW_H: f32 = 28.0;
const PLAIN_H: f32 = ROW_H - 3.0;
const EMPTY_H: f32 = ROW_H + 8.0;
pub(super) const MATCH_H: f32 = ROW_H + 2.0;
const FIELD_W: f32 = 52.0;
const TEXT_X: f32 = 60.0;
const TAG_X: f32 = 42.0;
const FIELD_H: f32 = 24.0;
const TICK: f32 = 15.0;
const MODS_MAX_H: f32 = 12.0 * ROW_H;
pub(super) const BAR_W: f32 = 12.0;

// Of the filter tabs, as tall as seen; shorter ones pad to it so the listings stay put.
#[derive(Default)]
pub(super) struct Heights {
    others: f32,
    modifiers: f32,
    advised: f32,
}

fn named(choices: &'static [(&'static str, &'static str)]) -> Vec<Choice<'static, String>> {
    choices
        .iter()
        .map(|(id, label)| Choice {
            value: (*id).to_string(),
            label,
            help: "",
        })
        .collect()
}

fn label_of(choices: &'static [(&'static str, &'static str)], id: &str) -> &'static str {
    choices
        .iter()
        .find(|(i, _)| *i == id)
        .map_or("Any", |(_, label)| label)
}

fn match_cell<T: Copy + PartialEq>(
    ui: &mut Ui,
    (cell, width): (Rect, f32),
    label: &str,
    id: Id,
    current: T,
    modes: &[Choice<T>],
) -> Option<T> {
    let y = cell.center().y;
    let label = write(
        ui.painter(),
        pos2(cell.left(), y),
        Align2::LEFT_CENTER,
        label,
        caps(15.0),
        TAN,
    );
    let left = label.right() + 10.0;
    let width = (cell.right() - 4.0 - left).min(width);
    let well = Rect::from_min_size(pos2(left, y - 13.0), vec2(width, 26.0));
    let shown = modes.iter().find(|c| c.value == current);
    dropdown(ui, well, id, &current, shown.map_or("", |c| c.label), modes)
}

impl Screens<'_> {
    pub(super) fn active_filters(&self) -> (usize, usize) {
        let mins = [
            &self.app.ilvl_filter,
            &self.app.quality_filter,
            &self.app.waystone_filter,
        ];
        let price = &self.app.price_filter;
        let props = mins.iter().filter(|f| f.value().is_some()).count()
            + self.app.equipment.iter().filter(|e| e.enabled).count()
            + usize::from(
                [&price.min, &price.max, &price.currency]
                    .iter()
                    .any(|t| !t.is_empty()),
            )
            + usize::from(self.app.exact_base());
        let misc = self.app.misc.iter().filter(|m| m.state != MiscState::Any);
        (props, misc.count())
    }

    pub(super) fn filter_body(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        if self.app.view == View::Text {
            self.text_tab(ui, ctx);
            return;
        }
        if self.app.looks.market.filter_tab == FilterTab::Item {
            if let Some(item) = &self.app.item {
                item_card::tooltip(ui, item);
            }
            return;
        }
        let top = ui.cursor().top();
        let advised = self.app.advisor_state().is_some();
        let offers = self.offers_h();
        let changed = match self.app.looks.market.filter_tab {
            FilterTab::Properties => self.properties_tab(ui),
            FilterTab::Misc => self.misc_tab(ui),
            FilterTab::General | FilterTab::Item => self.modifiers_tab(ui),
        };
        let used = ui.cursor().top() - top;
        let market = &mut self.app.looks.market;
        let tabs = &mut market.tabs;
        match (market.filter_tab, advised) {
            (FilterTab::General, true) => tabs.advised = used,
            (FilterTab::General, false) => tabs.modifiers = tabs.modifiers.max(used - offers),
            _ => tabs.others = tabs.others.max(used),
        }
        let modifiers = if advised {
            tabs.advised
        } else {
            tabs.modifiers + offers
        };
        ui.add_space((modifiers.max(tabs.others) - used).max(0.0));
        if changed {
            self.app.filters_edited();
        }
    }

    // The modifiers up to the advisor's list, were these imagined.
    pub(super) fn modifiers_h(&self, ui: &Ui, mods: &[Imagined]) -> f32 {
        let (Some(item), Some((rows, _))) = (&self.app.item, self.app.filters_with(mods)) else {
            return 0.0;
        };
        let item = self.app.craft.with_mods(item, mods);
        let stats = self.app.client.stats();
        let origins = trace_mods(stats, &item);
        let scrolls = rows_scroll(rows.len());
        let width = ui.available_width() - if scrolls { BAR_W } else { 0.0 };
        let tall = |f: &StatFilterRow| {
            let origin = origin_in(&origins, f);
            text_h(&stat_text(ui, width, f, &origin, CRAFT_W, ASH).1)
        };
        let filters = match rows.iter().map(tall).sum::<f32>() {
            _ if rows.is_empty() => EMPTY_H,
            all if scrolls => all.min(MODS_MAX_H),
            all => all,
        };
        let plain = stats.unmapped_explicit_lines(&item).len() as f32 * PLAIN_H;
        let add = if open_affix_slots(&item) == (0, 0) {
            0.0
        } else {
            ROW_H
        };
        filters + plain + add
    }

    fn modifiers_tab(&mut self, ui: &mut Ui) -> bool {
        let top = ui.cursor().top();
        let mut changed = false;
        if self.app.filters.is_empty() {
            let (r, _) = row(ui, EMPTY_H);
            write(
                ui.painter(),
                r.center(),
                Align2::CENTER_CENTER,
                "This item has no modifiers to search by.",
                plain(14.5),
                ASH,
            );
        }
        let scrolls = rows_scroll(self.app.filters.len());
        let origins = self.origins(ui.ctx());
        let gutter = if self.app.craft.ready() { CRAFT_W } else { 0.0 };
        let (mut act, mut anchor) = (None, None);
        let unseen = self.app.craft.take_unseen();
        let mut filters = std::mem::take(&mut self.app.filters);
        let mut list = |ui: &mut Ui| {
            if scrolls {
                ui.set_max_width(ui.available_width() - BAR_W);
            }
            let mut added = Rect::NOTHING;
            for (i, f) in filters.iter_mut().enumerate() {
                let origin = origin_in(&origins, f);
                let craft = self.app.row_craft(f);
                let imagined = craft.imagined();
                let (r, edited) = stat_row(ui, i, f, &origin, gutter, !imagined.is_empty());
                changed |= edited;
                if unseen.is_some_and(|at| imagined.contains(&at)) {
                    added = added.union(r);
                }
                let id = Id::unique(("stat", i));
                if let RowCraft::Imagined(at) = craft {
                    let tag = pos2(r.left() + TAG_X, r.center().y);
                    let tag = Rect::from_center_size(tag, vec2(27.0, 20.0));
                    act = act.take().or(self.tier_button(ui, tag, id, at));
                }
                act = act.take().or(self.craft_button(ui, r, id, &craft));
                if self.picks_for(&craft) {
                    anchor = Some(r);
                }
            }
            if scrolls && added.is_positive() {
                ui.scroll_to_rect(added.expand(4.0), None);
            }
        };
        if scrolls {
            egui::ScrollArea::vertical()
                .scroll_source(dropdown::NO_DRAG)
                .max_height(MODS_MAX_H)
                .auto_shrink([false, true])
                .show(ui, list);
        } else {
            list(ui);
        }
        self.app.filters = filters;

        for (i, line) in self.app.unfilterable_mods.iter().enumerate() {
            let (r, resp) = row(ui, PLAIN_H);
            let p = ui.painter();
            let craft = self.app.line_craft(line);
            let line = without_roll_ranges(line);
            let g = elided(p, &line, caps(14.5), SOOT, r.width() - 160.0 - gutter);
            put_galley(
                p,
                pos2(r.left() + TEXT_X, r.center().y),
                Align2::LEFT_CENTER,
                g,
            );
            if i == 0 {
                write(
                    p,
                    pos2(r.right() - 8.0 - gutter, r.center().y),
                    Align2::RIGHT_CENTER,
                    "not searchable",
                    plain(13.0),
                    SOOT,
                );
            }
            tip(
                &resp,
                &format!(
                    "{line}\nThe trade site has no filter for this, so it can't narrow the search."
                ),
            );
            let id = Id::unique(("plain", i));
            act = act.or(self.craft_button(ui, r, id, &craft));
            if self.picks_for(&craft) {
                anchor = Some(r);
            }
        }
        let anchor = self.add_row(ui).or(anchor);
        self.room_for_a_pick(ui, top);
        self.advisor_panel(ui);

        let mods = &self.app.filters;
        let resistances = mods.iter().any(|r| is_elemental_resistance(&r.id));
        let damage = self.app.has_added_damage();
        if resistances || damage {
            let (r, _) = row(ui, MATCH_H);
            let left = r.with_min_x(r.left() + TEXT_X);
            let right = r.with_min_x(r.right() - DAMAGE_W);
            if resistances {
                let current = self.app.config.resistance_mode;
                let id = Id::unique("resistance-mode");
                let picked = match_cell(
                    ui,
                    (left, MODE_W),
                    "Resistances",
                    id,
                    current,
                    RESISTANCE_MODES,
                );
                if let Some(mode) = picked {
                    self.app.config.resistance_mode = mode;
                    changed = true;
                }
            }
            if damage {
                let cell = if resistances { right } else { left };
                let current = self.app.config.damage_mode;
                let id = Id::unique("damage-mode");
                if let Some(mode) = match_cell(
                    ui,
                    (cell, MODE_W + 34.0),
                    "Added damage",
                    id,
                    current,
                    DAMAGE_MODES,
                ) {
                    self.app.config.damage_mode = mode;
                    changed = true;
                }
            }
        }
        if let Some(anchor) = anchor {
            act = act.or(self.picker(ui, anchor));
        }
        if let Some(act) = act {
            self.craft_act(act, ui.ctx());
        }
        changed
    }

    pub(super) fn picks_for(&self, craft: &RowCraft) -> bool {
        let open = self.app.craft.picker();
        *craft != RowCraft::None && open.is_some_and(|open| open.row == *craft)
    }

    fn properties_tab(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        let is_waystone = self
            .app
            .item
            .as_ref()
            .is_some_and(|i| i.item_class == "Waystones");
        let has_base = self.app.base_filter.is_some();
        let count = 5 + usize::from(is_waystone) + usize::from(has_base) + self.app.equipment.len();
        let mut grid = Grid::new(ui, count);

        let r = grid.next();
        cell_label(ui, r, 12.0, "Price", true);
        let price = &mut self.app.price_filter;
        changed |= fields(
            ui,
            r,
            Id::unique("price"),
            true,
            &mut price.min,
            Some(&mut price.max),
        );

        let r = grid.next();
        cell_label(ui, r, 12.0, "Priced in", true);
        let id = Id::unique("price-currency");
        let shown = label_of(PRICE_CURRENCIES, &price.currency);
        let choices = named(PRICE_CURRENCIES);
        if let Some(c) = dropdown(ui, cell_well(r), id, &price.currency, shown, &choices) {
            price.currency = c;
            changed = true;
        }

        let r = grid.next();
        cell_label(ui, r, 12.0, "Item Rarity", true);
        let id = Id::unique("rarity-filter");
        let shown = label_of(RARITIES, &self.app.rarity_filter);
        let choices = named(RARITIES);
        if let Some(c) = dropdown(
            ui,
            cell_well(r),
            id,
            &self.app.rarity_filter,
            shown,
            &choices,
        ) {
            self.app.rarity_filter = c;
            changed = true;
        }

        changed |= min_cell(ui, grid.next(), "Item Level", &mut self.app.ilvl_filter);
        changed |= min_cell(
            ui,
            grid.next(),
            "Item Quality",
            &mut self.app.quality_filter,
        );
        if is_waystone {
            changed |= min_cell(
                ui,
                grid.next(),
                "Waystone Tier",
                &mut self.app.waystone_filter,
            );
        }
        if let Some(base) = &mut self.app.base_filter {
            changed |= base_cell(ui, grid.next(), base);
        }
        for row in &mut self.app.equipment {
            let r = grid.next();
            changed |= cell_tick(ui, r, &row.label, &mut row.enabled);
            let on = row.enabled;
            changed |= fields(
                ui,
                r,
                Id::unique(("bound", &row.label)),
                on,
                &mut row.min,
                Some(&mut row.max),
            );
        }
        changed
    }

    fn misc_tab(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        let mut grid = Grid::new(ui, self.app.misc.len());
        for m in &mut self.app.misc {
            let r = grid.next();
            cell_label(ui, r, 12.0, m.label, m.state != MiscState::Any);
            let well = cell_well(r);
            well_at(ui.painter(), well, false);
            let w = (well.width() - 4.0) / 3.0;
            for (i, (state, label)) in MISC_CHOICES.into_iter().enumerate() {
                let part = Rect::from_min_size(
                    well.min + vec2(2.0 + w * i as f32, 2.0),
                    vec2(w, well.height() - 4.0),
                );
                let resp = ui
                    .interact(part, Id::unique(("misc", m.key, i)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let on = m.state == state;
                if on {
                    let fill = if state == MiscState::Any { 0.17 } else { 0.34 };
                    ui.painter().rect_filled(part, 0.0, dim(TAN, fill));
                }
                let ink = if on || resp.hovered() { CREAM } else { SOOT };
                write(
                    ui.painter(),
                    part.center(),
                    Align2::CENTER_CENTER,
                    label,
                    plain(14.0),
                    ink,
                );
                if resp.clicked() && !on {
                    m.state = state;
                    changed = true;
                }
            }
        }
        changed
    }

    /// The search button and outside links. Returns `true` to re-run the search.
    pub(super) fn search_row(&mut self, ui: &mut Ui) -> bool {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
        let c = r.center();
        let main = Rect::from_center_size(c, vec2(250.0, 36.0));
        let go = button_at(ui, main, Id::unique("apply-now"), "Search", Glow::Amber);
        tip(&go, "Search again now with these filters");
        if self.app.filter_dirty {
            write(
                ui.painter(),
                pos2(r.left() + 4.0, c.y),
                Align2::LEFT_CENTER,
                "Filters changed\u{2026}",
                plain(13.5),
                TAN,
            );
        }
        let s = 34.0;
        let globe = Rect::from_center_size(pos2(r.right() - s * 0.5, c.y), vec2(s, s));
        self.trade_site_button(ui, globe);
        let craft = IconButton {
            icon: ph::HAMMER,
            glow: Glow::Amber,
            enabled: true,
            quiet: false,
            help: "Open this item in Craft of Exile's crafting simulator",
        };
        let hammer = globe.translate(vec2(-s - 7.0, 0.0));
        if icon_button(ui, hammer, Id::unique("craft-of-exile"), &craft).clicked() {
            let url = self.app.craft_of_exile_url();
            self.open_and_close(&url);
        }
        go.clicked()
    }
}

fn row(ui: &mut Ui, h: f32) -> (Rect, egui::Response) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let r = r.with_max_y(r.bottom() - 1.0);
    let hot = ui.rect_contains_pointer(r);
    strip(ui.painter(), r, hot);
    (r, resp)
}

fn rows_scroll(count: usize) -> bool {
    count as f32 * ROW_H > MODS_MAX_H
}

fn origin_in(origins: &Origins, f: &StatFilterRow) -> ModOrigin {
    let known = origins.get(&f.id).cloned();
    known.unwrap_or_else(|| untraced(f))
}

fn stat_text(
    ui: &Ui,
    width: f32,
    f: &StatFilterRow,
    origin: &ModOrigin,
    gutter: f32,
    color: Color32,
) -> (String, Arc<Galley>) {
    let room = width - TEXT_X - 2.0 * FIELD_W - 16.0 - gutter;
    let line = f.worded(&origin.line);
    let text = fitted_lines(ui.painter(), &line, 15.5, color, room);
    (line, text)
}

pub(super) fn text_h(text: &Galley) -> f32 {
    if text.rows.len() > 1 {
        ROW_H + 14.0
    } else {
        ROW_H
    }
}

fn stat_row(
    ui: &mut Ui,
    index: usize,
    f: &mut StatFilterRow,
    origin: &ModOrigin,
    gutter: f32,
    imagined: bool,
) -> (Rect, bool) {
    let color = if imagined {
        IMAGINED
    } else {
        source_color(origin.source)
    };
    let color = if f.enabled { color } else { dim(color, 0.5) };
    let (line, text) = stat_text(ui, ui.available_width(), f, origin, gutter, color);
    let (r, resp) = row(ui, text_h(&text));
    let mid = r.center().y;
    let id = Id::unique(("stat", index));
    let boxed = Rect::from_center_size(pos2(r.left() + 16.0, mid), egui::Vec2::splat(TICK));
    let mut changed = tick(ui, boxed, id.with("on"), &mut f.enabled).changed();
    let on = f.enabled;
    let faded = |c: Color32| if on { c } else { dim(c, 0.5) };

    let p = ui.painter();
    if imagined {
        p.rect_filled(r.with_max_x(r.left() + 3.0), 0.0, IMAGINED);
    }
    let tag = origin.rank.as_deref().unwrap_or_default();
    let tag = match f.is_implicit {
        true => "Imp",
        false if imagined => "",
        false if f.id.starts_with("skill.") => "Gem",
        false => tag,
    };
    let tag_color = if f.is_implicit { TAN } else { rank_color(tag) };
    write(
        p,
        pos2(r.left() + TAG_X, mid),
        Align2::CENTER_CENTER,
        tag,
        caps(13.0),
        faded(tag_color),
    );
    let left = r.left() + TEXT_X;
    let cut = text.elided;
    put_galley(p, pos2(left, mid), Align2::LEFT_CENTER, text);

    let left_of_gutter = r.with_max_x(r.right() - gutter);
    let fields_left = left_of_gutter.right() - 2.0 * FIELD_W - 8.0;
    let tagged = if imagined { 0.0 } else { 30.0 };
    let over_text = ui
        .ctx()
        .pointer_hover_pos()
        .is_some_and(|m| m.x > left - tagged && m.x < fields_left);
    if over_text {
        let detail = match (&origin.detail, cut) {
            (d, _) if !d.is_empty() => d.clone(),
            (_, true) => line,
            _ => String::new(),
        };
        tip(&resp, &with_hint(f, &detail));
    }
    let (min, max) = (&mut f.min, &mut f.max);
    changed |= fields(ui, left_of_gutter, id, on, min, Some(max));
    changed |= narrow_menu(ui, r.with_max_x(fields_left), f);
    (r, changed)
}

fn fields(
    ui: &mut Ui,
    r: Rect,
    salt: Id,
    live: bool,
    min: &mut String,
    max: Option<&mut String>,
) -> bool {
    let top = r.center().y - FIELD_H * 0.5;
    let at = |n: f32| {
        Rect::from_min_size(
            pos2(r.right() - 4.0 - n * FIELD_W - (n - 1.0) * 3.0, top),
            vec2(FIELD_W, FIELD_H),
        )
    };
    let style = |hint, side| Entry {
        id: salt.with(side),
        hint,
        center: true,
        password: false,
        live,
    };
    let mut changed = entry(ui, at(2.0), min, &style("Min", 0)).changed();
    if let Some(max) = max {
        changed |= entry(ui, at(1.0), max, &style("Max", 1)).changed();
    }
    changed
}

struct Grid {
    area: Rect,
    next: usize,
}

const CELL_H: f32 = 31.0;
const GUTTER: f32 = 6.0;

impl Grid {
    fn new(ui: &mut Ui, cells: usize) -> Self {
        let rows = cells.div_ceil(2) as f32;
        let (area, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), rows * CELL_H), Sense::hover());
        Grid { area, next: 0 }
    }

    fn next(&mut self) -> Rect {
        let (col, row) = ((self.next % 2) as f32, (self.next / 2) as f32);
        self.next += 1;
        let w = (self.area.width() - GUTTER) * 0.5;
        Rect::from_min_size(
            self.area.min + vec2(col * (w + GUTTER), row * CELL_H),
            vec2(w, CELL_H - 2.0),
        )
    }
}

fn cell_well(r: Rect) -> Rect {
    let w = 2.0 * FIELD_W + 3.0;
    Rect::from_min_size(
        pos2(r.right() - 4.0 - w, r.center().y - FIELD_H * 0.5),
        vec2(w, FIELD_H),
    )
}

fn cell_label(ui: &Ui, r: Rect, inset: f32, label: &str, live: bool) {
    cell_words(ui, r, inset, label, live, 2.0 * FIELD_W + 14.0);
}

fn cell_words(ui: &Ui, r: Rect, inset: f32, label: &str, live: bool, taken: f32) {
    let p = ui.painter();
    strip(p, r, ui.rect_contains_pointer(r));
    let ink = if live { TAN } else { dim(TAN, 0.62) };
    let room = r.width() - inset - taken;
    let g = elided(p, label, caps(15.0), ink, room);
    put_galley(
        p,
        pos2(r.left() + inset, r.center().y),
        Align2::LEFT_CENTER,
        g,
    );
}

fn base_cell(ui: &mut Ui, r: Rect, base: &mut BaseFilter) -> bool {
    let label = base.label();
    cell_words(ui, r, 32.0, &label, base.enabled, 8.0);
    let hover = ui.interact(r, Id::unique("base-type-row"), Sense::hover());
    tip(&hover, &format!("{label}\n{}", BaseFilter::HELP));
    cell_box(ui, r, "Base type", &mut base.enabled)
}

fn cell_tick(ui: &mut Ui, r: Rect, label: &str, on: &mut bool) -> bool {
    cell_label(ui, r, 32.0, label, *on);
    cell_box(ui, r, label, on)
}

fn cell_box(ui: &mut Ui, r: Rect, label: &str, on: &mut bool) -> bool {
    let boxed =
        Rect::from_center_size(pos2(r.left() + 16.0, r.center().y), egui::Vec2::splat(TICK));
    tick(ui, boxed, Id::unique(("cell", label)), on).changed()
}

fn min_cell(ui: &mut Ui, r: Rect, label: &str, filter: &mut MinFilter) -> bool {
    let mut changed = cell_tick(ui, r, label, &mut filter.enabled);
    changed |= fields(
        ui,
        r,
        Id::unique(("bound", label)),
        filter.enabled,
        &mut filter.min,
        None,
    );
    changed
}
