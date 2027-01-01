use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{pos2, vec2, Align, Color32, Galley, Id, Rect, Sense, Ui, UiBuilder};
use parser::Item;
use trade_api::{is_elemental_resistance, DamageMode, MiscState, ResistanceMode};

use super::item_card::{rank_color, source_mark};
use super::kit::{
    button_at, cell, checkbox, cut_right, group, halves, indented, label_cell, owned, press,
    select, tall_row, tick_cell, tip, Field, Kind, GAP, INDENT, PITCH, ROW,
};
use super::paint::{caps, chevron, fitted, galley, put, runs, text, FINE, WORDS};
use super::theme::{affix, dim, CREAM, HINT, VALUE};
use super::Screens;
use crate::looks::common::dropdown;
use crate::looks::common::markup::mod_rank;
use crate::looks::common::narrow::{narrow_menu, with_hint};
use crate::model::{plain_line, BaseFilter, MinFilter, StatFilterRow};
use crate::FILTER_DEBOUNCE;

const RESISTANCE_MODES: &[(ResistanceMode, &str, &str)] = &[
    (
        ResistanceMode::Fungible,
        "any",
        "Resistances: Any Element Counts",
    ),
    (
        ResistanceMode::Specific,
        "exact",
        "Resistances: Exact Elements",
    ),
    (ResistanceMode::Total, "total", "Resistances: Total Only"),
];

const RESISTANCE_HINT: &str = "\
Any element counts: fire, cold and lightning match each other by value. Finds the most items.
Exact elements: a fire roll only finds fire.
Total only: searches by the summed elemental resistance.";

const DAMAGE_MODES: &[(DamageMode, &str, &str)] = &[
    (
        DamageMode::AnyElement,
        "any",
        "Added Damage: Any Element Counts",
    ),
    (
        DamageMode::WithPhysical,
        "physical",
        "Added Damage: Physical Counts Too",
    ),
    (DamageMode::Exact, "exact", "Added Damage: Exact Type"),
];

const DAMAGE_HINT: &str = "\
Any element counts: a tier 2 lightning roll also finds tier 2 fire and cold.
Physical counts too: the same, but physical of that tier matches as well.
Exact type: a lightning roll only finds lightning.";

const PRICE_CURRENCIES: &[(&str, &str)] = &[
    ("", "Any Currency"),
    ("exalted", "Exalted Orb"),
    ("divine", "Divine Orb"),
    ("chaos", "Chaos Orb"),
];

const RARITIES: &[(&str, &str)] = &[
    ("any", "Any"),
    ("normal", "Normal"),
    ("magic", "Magic"),
    ("rare", "Rare"),
    ("unique", "Unique"),
];

const MISC_STATES: &[(MiscState, &str, &str)] = &[
    (MiscState::Any, "any", "Any"),
    (MiscState::Include, "yes", "Yes"),
    (MiscState::Exclude, "no", "No"),
];

const MARGIN: f32 = 10.0;
const BOUND: f32 = 48.0;
const LEADING: f32 = 15.0;
const STATS_MAX: f32 = 11.0 * PITCH;

#[derive(Default)]
struct Edits {
    changed: bool,
    search: bool,
}

impl Edits {
    fn bound(
        &mut self,
        ui: &mut Ui,
        field: &Field,
        rect: Rect,
        id: Id,
        on: bool,
        buf: &mut String,
    ) {
        let color = if on { VALUE } else { dim() };
        let resp = field.show(ui, rect, id, buf, color);
        self.changed |= resp.changed();
        self.search |= resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    }
}

fn match_row<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: &str,
    mode: &mut T,
    modes: &[(T, &str, &str)],
    hint: &str,
) -> bool {
    let entries: Vec<_> = modes
        .iter()
        .map(|(_, id, label)| ((*id).to_string(), (*label).to_string()))
        .collect();
    let now = modes.iter().find(|(m, ..)| m == mode);
    let mut picked = now.map_or("any", |(_, id, _)| id).to_string();
    let line = indented(ui);
    let (changed, resp) = select(ui, line, id, Align::Center, &entries, &mut picked, |_| "");
    tip(ui, &resp, hint);
    let picked = modes.iter().find(|(_, id, _)| *id == picked);
    if let (true, Some((new, ..))) = (changed, picked) {
        *mode = *new;
    }
    changed
}

impl Screens<'_> {
    pub(super) fn filter_panel(&mut self, ui: &mut Ui) -> bool {
        let mut edits = Edits::default();
        ui.add_space(5.0);
        let all = ui.available_rect_before_wrap();
        let mid = all.center().x;
        let columns = [
            all.with_min_x(all.left() + MARGIN).with_max_x(mid - 11.0),
            all.with_min_x(mid + 11.0).with_max_x(all.right() - MARGIN),
        ];
        let mut bottom = all.top();
        for (i, column) in columns.into_iter().enumerate() {
            let mut side = ui.new_child(UiBuilder::new().max_rect(column).id_salt(("filters", i)));
            if i == 0 {
                self.property_groups(&mut side, &mut edits);
            } else {
                self.stat_group(&mut side, &mut edits);
            }
            bottom = bottom.max(side.min_rect().bottom());
        }
        ui.allocate_space(vec2(all.width(), bottom - all.top()));
        if edits.changed {
            self.app.filters_edited();
        }
        edits.search
    }

    fn property_groups(&mut self, ui: &mut Ui, edits: &mut Edits) {
        self.type_group(ui, edits);
        if !self.app.equipment.is_empty() {
            let on = self.app.equipment.iter().any(|r| r.enabled);
            let head = group(ui, "Equipment Filters", "", on);
            tip(ui, &head, "Tick or untick all of these");
            if head.clicked() {
                self.app.equipment.iter_mut().for_each(|r| r.enabled = !on);
                edits.changed = true;
            }
            for (n, pair) in self.app.equipment.chunks_mut(2).enumerate() {
                let line = indented(ui);
                for (i, (row, mut spot)) in pair.iter_mut().zip(halves(line)).enumerate() {
                    let id = Id::unique(("equipment", 2 * n + i));
                    let high = cut_right(&mut spot, BOUND);
                    let low = cut_right(&mut spot, BOUND);
                    if tick_cell(ui, spot, &row.label, row.enabled, id).clicked() {
                        row.enabled = !row.enabled;
                        edits.changed = true;
                    }
                    let on = row.enabled;
                    edits.bound(ui, &Field::MIN, low, id.with("min"), on, &mut row.min);
                    edits.bound(ui, &Field::MAX, high, id.with("max"), on, &mut row.max);
                }
            }
        }
        if self.is_waystone() {
            let on = self.app.waystone_filter.enabled;
            if group(ui, "Waystone Filters", "", on).clicked() {
                self.app.waystone_filter.enabled = !on;
                edits.changed = true;
            }
            let [spot, _] = halves(indented(ui));
            least(
                ui,
                spot,
                "Waystone Tier",
                &mut self.app.waystone_filter,
                edits,
            );
        }
        self.misc_group(ui, edits);
        self.trade_group(ui, edits);
    }

    fn is_waystone(&self) -> bool {
        let item = self.app.item.as_ref();
        item.is_some_and(|i| i.item_class == "Waystones")
    }

    fn type_group(&mut self, ui: &mut Ui, edits: &mut Edits) {
        let app = &mut *self.app;
        let any = |rarity: &str| matches!(rarity, "" | "any");
        let on = app.ilvl_filter.enabled
            || app.quality_filter.enabled
            || app.exact_base()
            || !any(&app.rarity_filter);
        let head = group(ui, "Type Filters", "", on);
        tip(ui, &head, "Tick or untick all of these");
        if head.clicked() {
            for filter in [&mut app.ilvl_filter, &mut app.quality_filter] {
                filter.enabled = !on && !filter.min.is_empty();
            }
            if let Some(base) = &mut app.base_filter {
                base.enabled = !on;
            }
            if on {
                app.rarity_filter = "any".to_string();
            }
            edits.changed = true;
        }
        let mut line = indented(ui);
        let side = cut_right(&mut line, 2.0 * BOUND + 105.0);
        label_cell(ui, line, "Item Rarity", CREAM);
        let mut picked = app.rarity_filter.clone();
        if picked.is_empty() {
            picked = "any".to_string();
        }
        if select(
            ui,
            side,
            "rarity",
            Align::Center,
            &owned(RARITIES),
            &mut picked,
            |_| "",
        )
        .0
        {
            app.rarity_filter = picked;
            edits.changed = true;
        }
        let [level, quality] = halves(indented(ui));
        least(ui, level, "Item Level", &mut app.ilvl_filter, edits);
        least(ui, quality, "Item Quality", &mut app.quality_filter, edits);
        if let Some(base) = &mut app.base_filter {
            let id = Id::unique("base-type");
            let line = indented(ui);
            let resp = tick_cell(ui, line, &base.label(), base.enabled, id);
            tip(ui, &resp, BaseFilter::HELP);
            if resp.clicked() {
                base.enabled = !base.enabled;
                edits.changed = true;
            }
        }
    }

    fn misc_group(&mut self, ui: &mut Ui, edits: &mut Edits) {
        let set = self.app.misc.iter().filter(|m| m.state != MiscState::Any);
        let set = set.count();
        let open = &mut self.app.looks.trade_site.misc_open;
        if folding(ui, "Miscellaneous", set, open) {
            return;
        }
        let states: Vec<_> = MISC_STATES
            .iter()
            .map(|(_, id, label)| ((*id).to_string(), (*label).to_string()))
            .collect();
        for pair in self.app.misc.chunks_mut(2) {
            let line = indented(ui);
            for (m, mut spot) in pair.iter_mut().zip(halves(line)) {
                let side = cut_right(&mut spot, 2.0 * BOUND + 3.0);
                let color = if m.state == MiscState::Any {
                    dim()
                } else {
                    CREAM
                };
                label_cell(ui, spot, m.label, color);
                let known = MISC_STATES.iter().find(|(state, ..)| *state == m.state);
                let mut picked = known.map_or("any", |(_, id, _)| id).to_string();
                if select(ui, side, m.key, Align::Center, &states, &mut picked, |_| "").0 {
                    if let Some((state, ..)) = MISC_STATES.iter().find(|(_, id, _)| *id == picked) {
                        m.state = *state;
                        edits.changed = true;
                    }
                }
            }
        }
    }

    fn trade_group(&mut self, ui: &mut Ui, edits: &mut Edits) {
        let price = &mut self.app.price_filter;
        let set = [&price.min, &price.max, &price.currency];
        let set = usize::from(set.iter().any(|t| !t.is_empty()));
        let open = &mut self.app.looks.trade_site.trade_open;
        if folding(ui, "Trade Filters", set, open) {
            return;
        }
        let mut line = indented(ui);
        let high = cut_right(&mut line, BOUND);
        let low = cut_right(&mut line, BOUND);
        let unit = cut_right(&mut line, 150.0);
        label_cell(ui, line, "Buyout Price", CREAM);
        let units = owned(PRICE_CURRENCIES);
        let currency = &mut price.currency;
        edits.changed |= select(
            ui,
            unit,
            "price-unit",
            Align::Center,
            &units,
            currency,
            |_| "",
        )
        .0;
        let id = Id::unique("price-bound");
        edits.bound(ui, &Field::MIN, low, id.with("min"), true, &mut price.min);
        edits.bound(ui, &Field::MAX, high, id.with("max"), true, &mut price.max);
    }

    fn stat_group(&mut self, ui: &mut Ui, edits: &mut Edits) {
        let app = &mut *self.app;
        let lit = app.filters.iter().filter(|r| r.enabled).count();
        let aside = match app.filters.len() {
            0 => "(none on this item)".to_string(),
            all => format!("({lit} of {all})"),
        };
        let head = group(ui, "Stat Filters", &aside, lit > 0);
        tip(ui, &head, "Tick or untick all of these");
        if head.clicked() {
            app.filters.iter_mut().for_each(|r| r.enabled = lit == 0);
            edits.changed = true;
        }
        let ranked = app
            .filters
            .iter()
            .any(|r| rank_of(app.item.as_ref(), r).is_some());
        let item = app.item.as_ref();
        let area = egui::ScrollArea::vertical()
            .scroll_source(dropdown::NO_DRAG)
            .max_height(STATS_MAX)
            .min_scrolled_height(STATS_MAX)
            .auto_shrink([false, true]);
        area.show(ui, |ui| {
            let mut rows: Vec<_> = app.filters.iter_mut().enumerate().collect();
            rows.sort_by_key(|(_, row)| !row.is_implicit);
            for (i, row) in rows {
                let rank = rank_of(item, row);
                stat_row(ui, Id::unique(("stat", i)), row, rank, ranked, edits);
            }
            for line in &app.unfilterable_mods {
                unsearchable(ui, line);
            }
        });
        if app.filters.iter().any(|r| is_elemental_resistance(&r.id)) {
            let mode = &mut app.config.resistance_mode;
            edits.changed |= match_row(ui, "resistances", mode, RESISTANCE_MODES, RESISTANCE_HINT);
        }
        if app.has_added_damage() {
            let mode = &mut app.config.damage_mode;
            edits.changed |= match_row(ui, "damage", mode, DAMAGE_MODES, DAMAGE_HINT);
        }
    }

    pub(super) fn search_buttons(&mut self, ui: &mut Ui, ctx: &egui::Context) -> bool {
        let size = vec2(ui.available_width(), 42.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let line = Rect::from_center_size(rect.center(), vec2(rect.width() - 2.0 * MARGIN, 29.0));
        let site = line.with_max_x(line.left() + 190.0);
        let open = button_at(ui, site, "Open on Trade Site", Kind::Gold, "site");
        tip(ui, &open, "Open this exact search in your browser");
        if open.clicked() {
            self.open_trade_site();
        }
        let left = self.app.filter_dirty.then(|| {
            let due = self.app.filter_changed_at + FILTER_DEBOUNCE;
            due.saturating_duration_since(std::time::Instant::now())
        });
        let words = match left {
            Some(left) => {
                let next = std::time::Duration::from_millis(u64::from(left.subsec_millis()) + 1);
                ctx.request_repaint_after(next);
                format!("Search ({})", left.as_secs() + 1)
            }
            None => "Search".to_string(),
        };
        let spot = Rect::from_center_size(line.center(), vec2(330.0, line.height()));
        let search = button_at(ui, spot, &words, Kind::Search, "search");
        let help = "Search now. Edits also search by themselves after four seconds.";
        tip(ui, &search, help);

        let open = self.app.looks.trade_site.filters_open;
        let word = if open { "Hide Filters" } else { "Show Filters" };
        let mut rest = line;
        let fold = cut_right(&mut rest, 128.0);
        let clear = cut_right(&mut rest, 84.0);
        let resp = button_at(ui, fold.with_max_x(fold.right()), "", Kind::Search, "fold");
        let at = pos2(fold.left() + 14.0, fold.center().y + 5.0);
        text(ui.painter(), at, Align::Min, word, caps(WORDS), VALUE);
        let at = pos2(fold.right() - 15.0, fold.center().y);
        let point = vec2(0.0, if open { -5.0 } else { 5.0 });
        chevron(ui.painter(), at, point, VALUE);
        if resp.clicked() {
            self.app.looks.trade_site.filters_open = !open;
        }
        let resp = button_at(ui, clear, "Clear", Kind::Plain, "clear");
        tip(ui, &resp, "Untick every filter. The numbers stay.");
        if resp.clicked() {
            self.clear_filters();
        }
        search.clicked()
    }

    fn clear_filters(&mut self) {
        let app = &mut *self.app;
        app.filters.iter_mut().for_each(|r| r.enabled = false);
        app.equipment.iter_mut().for_each(|r| r.enabled = false);
        app.misc.iter_mut().for_each(|m| m.state = MiscState::Any);
        app.ilvl_filter.enabled = false;
        app.quality_filter.enabled = false;
        app.waystone_filter.enabled = false;
        app.rarity_filter = "any".to_string();
        if let Some(base) = &mut app.base_filter {
            base.enabled = false;
        }
        app.price_filter = crate::model::PriceFilterState::default();
        app.filters_edited();
    }
}

fn rank_of(item: Option<&Item>, row: &StatFilterRow) -> Option<String> {
    let [only] = row.mods[..] else { return None };
    mod_rank(item?.modifiers.get(only)?)
}

fn folding(ui: &mut Ui, words: &str, set: usize, open: &mut bool) -> bool {
    let aside = if set > 0 && !*open {
        format!("({set} set)")
    } else {
        String::new()
    };
    let head = group(ui, words, &aside, *open || set > 0);
    tip(ui, &head, if *open { "Fold" } else { "Unfold" });
    if head.clicked() {
        *open = !*open;
    }
    !*open
}

fn least(ui: &mut Ui, mut spot: Rect, name: &str, filter: &mut MinFilter, edits: &mut Edits) {
    let id = Id::unique(("least", name));
    let low = cut_right(&mut spot, 2.0 * BOUND + 3.0);
    if tick_cell(ui, spot, name, filter.enabled, id).clicked() {
        filter.enabled = !filter.enabled;
        edits.changed = true;
    }
    let on = filter.enabled;
    edits.bound(ui, &Field::MIN, low, id.with("min"), on, &mut filter.min);
}

fn stat_row(
    ui: &mut Ui,
    id: Id,
    row: &mut StatFilterRow,
    rank: Option<String>,
    ranked: bool,
    edits: &mut Edits,
) {
    let on = row.enabled;
    let shade = |color: Color32| {
        if on {
            color
        } else {
            color.gamma_multiply(0.55)
        }
    };
    let source = row.origin.source.map(source_mark);
    let mark = source
        .or(row.is_implicit.then(|| ("implicit", affix())))
        .map(|(word, color)| {
            let words = [(word, caps(FINE), shade(color))];
            runs(ui.painter(), &words, f32::INFINITY)
        });
    let color = if on { CREAM } else { dim() };
    let start = if ranked { 35.0 } else { 9.0 };
    let end = 8.0 + mark.as_ref().map_or(0.0, |m| m.size().x + 6.0);
    let room = ui.available_width() - INDENT - 2.0 * (BOUND + GAP) - start - end;
    let words = stat_words(ui, &row.worded(&row.origin.line), color, room);

    let more = words.rows.len().saturating_sub(1) as f32;
    let line = tall_row(ui, ROW + more * LEADING);
    let mut line = line.with_min_x(line.left() + INDENT);
    let tick = Rect::from_min_max(pos2(line.left() - INDENT, line.top()), line.left_bottom());
    let high = cut_right(&mut line, BOUND);
    let low = cut_right(&mut line, BOUND);
    let resp = press(ui, tick.union(line), id);
    if resp.clicked() {
        row.enabled = !row.enabled;
        edits.changed = true;
    }
    let mid = line.center().y;
    checkbox(ui, pos2(tick.left() + 8.0, mid), on, false, resp.hovered());
    cell(ui, line);
    if let (true, Some(rank)) = (ranked, rank) {
        let at = pos2(line.left() + 9.0, mid + 5.0);
        let color = shade(rank_color(&rank));
        text(ui.painter(), at, Align::Min, &rank, caps(FINE), color);
    }
    if let Some(mark) = mark {
        put(
            ui.painter(),
            pos2(line.right() - 8.0, mid + 5.0),
            Align::Max,
            mark,
        );
    }
    let at = pos2(line.left() + start, mid + 5.0 - more * LEADING / 2.0);
    put(ui.painter(), at, Align::Min, words);
    edits.bound(ui, &Field::MIN, low, id.with("min"), on, &mut row.min);
    edits.bound(ui, &Field::MAX, high, id.with("max"), on, &mut row.max);
    let searched = format!("Searches \u{201c}{}\u{201d}", row.label);
    let hint = if row.origin.detail.is_empty() {
        searched
    } else {
        format!("{}\n{searched}", row.origin.detail)
    };
    tip(ui, &resp, &with_hint(row, &hint));
    edits.changed |= narrow_menu(ui, tick.union(line), row);
}

fn stat_words(ui: &Ui, words: &str, color: Color32, room: f32) -> Arc<Galley> {
    let whole = |size: f32| galley(ui.painter(), words, caps(size), color, f32::INFINITY);
    let sizes = [WORDS, WORDS - 0.5, FINE];
    if let Some(fits) = sizes.map(whole).into_iter().find(|g| g.size().x <= room) {
        return fits;
    }
    let format = TextFormat {
        line_height: Some(LEADING),
        ..TextFormat::simple(caps(FINE), color)
    };
    let mut job = LayoutJob::single_section(words.to_owned(), format);
    job.wrap.max_width = room;
    job.wrap.max_rows = 3;
    ui.painter().layout_job(job)
}

fn unsearchable(ui: &mut Ui, words: &str) {
    let line = indented(ui);
    let resp = ui.interact(
        line,
        ui.scope_id().with(("unsearchable", words)),
        Sense::hover(),
    );
    cell(ui, line);
    let base = line.center().y + 5.0;
    let at = pos2(line.right() - 8.0, base);
    let aside = "not searchable";
    let end = text(ui.painter(), at, Align::Max, aside, caps(FINE), HINT).left();
    let left = line.left() + 9.0;
    let room = end - 8.0 - left;
    let words = fitted(
        ui.painter(),
        &plain_line(words),
        caps,
        WORDS,
        10.0,
        dim(),
        room,
    );
    put(ui.painter(), pos2(left, base), Align::Min, words);
    tip(
        ui,
        &resp,
        "The trade site has no filter for this line, so it can't narrow the search.",
    );
}
