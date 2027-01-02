use std::borrow::Cow;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use parser::{Item, ModSource, Modifier, Rarity};
use trade_api::{Affix, LocalContext, ModDefinitions, Origin, Price};

use crate::answers::Search;
use crate::model::{
    build_equipment_rows, fmt_amount, open_affix_slots, scaled_min, EquipmentRow, Phase,
    StatFilterRow,
};
use crate::query::affix_key;
use crate::QuickModeApp;

mod properties;

use properties::{imagined_value, Value};

const DEFAULT_TIER: u32 = 2;
// Escape reaches the popup as a key and as the close hotkey, in either order.
const ESCAPE_ECHO: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Slot {
    Free(Affix),
    // Index into the item's own modifiers.
    Swap(usize),
}

pub(crate) struct Choice {
    pub(crate) affix: Affix,
    pub(crate) origin: Origin,
    groups: Vec<String>,
    pub(crate) tiers: Vec<Tier>,
}

pub(crate) struct Tier {
    pub(crate) level: u32,
    pub(crate) reachable: bool,
    pub(crate) text: String,
    pub(crate) modifier: Modifier,
}

impl Tier {
    pub(crate) fn number(&self) -> u32 {
        self.modifier.tier.unwrap_or_default()
    }

    pub(crate) fn name(&self) -> &str {
        self.modifier.name.as_deref().unwrap_or_default()
    }

    pub(crate) fn line(&self) -> String {
        self.text.replace('\n', ", ")
    }
}

impl Choice {
    pub(crate) fn default_tier(&self) -> Option<usize> {
        let usual = |t: &Tier| t.reachable && t.number() >= DEFAULT_TIER;
        self.tiers.iter().position(usual).or(self.best_tier())
    }

    pub(crate) fn tag(&self) -> Option<&'static str> {
        match self.origin {
            Origin::Normal => None,
            Origin::League => Some("league"),
            Origin::Desecrated => Some("desecrated"),
            Origin::Essence => Some("essence"),
        }
    }

    pub(crate) fn best_tier(&self) -> Option<usize> {
        self.tiers.iter().position(|t| t.reachable)
    }

    // An item has at most one desecrated and one crafted mod.
    fn excludes(&self, groups: &[String], source: Option<ModSource>) -> bool {
        let same = source.is_some() && source == self.origin.source();
        same || self.groups.iter().any(|g| groups.contains(g))
    }

    fn matches(&self, search: &str) -> bool {
        if search.trim().is_empty() {
            return true;
        }
        let tag = self.tag().unwrap_or_default();
        let words = |tier: &Tier| format!("{} {} {tag}", tier.text, tier.name()).to_lowercase();
        let known: Vec<String> = self.tiers.iter().map(words).collect();
        let search = search.to_lowercase();
        search
            .split_whitespace()
            .all(|word| known.iter().any(|k| k.contains(word)))
    }
}

struct Own {
    groups: Vec<String>,
    source: Option<ModSource>,
}

struct Bench {
    choices: Vec<Choice>,
    own: Vec<Own>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Imagined {
    pub(crate) slot: Slot,
    pub(crate) choice: usize,
    pub(crate) tier: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Part {
    Own(usize),
    Imagined(usize, usize),
    // A row without mods is told apart by what it counts.
    Count(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct RowKey {
    stat: String,
    parts: Vec<Part>,
}

impl RowKey {
    fn imagined(&self) -> bool {
        self.parts.iter().any(|p| matches!(p, Part::Imagined(..)))
    }

    fn only_imagined(&self) -> bool {
        self.parts.iter().all(|p| matches!(p, Part::Imagined(..)))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Fields {
    enabled: bool,
    min: String,
    max: String,
    only: Option<ModSource>,
}

impl Fields {
    fn of(row: &StatFilterRow) -> Self {
        Fields {
            enabled: row.enabled,
            min: row.min.clone(),
            max: row.max.clone(),
            only: row.only,
        }
    }

    fn put(self, row: &mut StatFilterRow) {
        row.enabled = self.enabled;
        row.min = self.min;
        row.max = self.max;
        row.only = self.only;
    }

    fn of_property(row: &EquipmentRow) -> Self {
        Fields {
            enabled: row.enabled,
            min: row.min.clone(),
            max: row.max.clone(),
            only: None,
        }
    }

    fn put_property(self, row: &mut EquipmentRow) {
        row.enabled = self.enabled;
        row.min = self.min;
        row.max = self.max;
    }
}

#[derive(Debug, Clone)]
struct Known {
    seed: Fields,
    now: Fields,
}

impl Known {
    fn moved_to(&self, seed: &Fields, imagined: bool) -> Fields {
        let min = if self.now.min == self.seed.min {
            seed.min.clone()
        } else {
            shifted(&self.now.min, &self.seed.min, &seed.min)
        };
        let max = match self.now.max.as_str() {
            "" => seed.max.clone(),
            max if max == self.seed.max => seed.max.clone(),
            max => shifted(max, &self.seed.min, &seed.min),
        };
        Fields {
            enabled: imagined || self.now.enabled,
            min,
            max,
            only: self.now.only,
        }
    }
}

#[derive(Clone)]
struct PropertyRow {
    seed: Fields,
    // The real item's row, while imagined mods change it.
    real: Option<Known>,
}

impl PropertyRow {
    fn follow(&mut self, row: &mut EquipmentRow, seed: Option<Fields>) {
        let shown = Known {
            seed: self.seed.clone(),
            now: Fields::of_property(row),
        };
        let real = self.real.take().unwrap_or_else(|| shown.clone());
        let Some(seed) = seed else {
            self.seed = real.seed;
            real.now.put_property(row);
            return;
        };
        let off = |seed: &Fields| *seed == Fields::default();
        let from = if off(&shown.seed) { &real } else { &shown };
        let fields = if seed == shown.seed {
            shown.now
        } else if off(&seed) {
            Fields::default()
        } else if from.now.min.is_empty() {
            from.now.clone()
        } else {
            from.moved_to(&seed, false)
        };
        fields.put_property(row);
        self.seed = seed;
        self.real = Some(real);
    }
}

fn shifted(typed: &str, from: &str, to: &str) -> String {
    let number = |text: &str| match text {
        "" => Some(0.0),
        text => text.parse::<f64>().ok(),
    };
    let (Some(value), Some(from), Some(target)) = (number(typed), number(from), number(to)) else {
        return typed.to_string();
    };
    let moved = value + target - from;
    if moved > 0.0 || target <= 0.0 {
        fmt_amount(moved)
    } else if typed.is_empty() {
        String::new()
    } else {
        to.to_string()
    }
}

struct Rows {
    rows: Vec<StatFilterRow>,
    seeds: Vec<(RowKey, Fields)>,
    known: HashMap<RowKey, Known>,
}

// The filters of some imagined mods, to return to exactly.
pub(crate) struct Laid {
    mods: Vec<Imagined>,
    filters: Vec<StatFilterRow>,
    seeds: Vec<(RowKey, Fields)>,
    kept: HashMap<RowKey, Known>,
    equipment: Vec<EquipmentRow>,
    properties: Vec<PropertyRow>,
}

pub(crate) struct Picker {
    // None when the row has no real mod left to swap.
    pub(crate) slot: Option<Slot>,
    pub(crate) row: RowCraft,
    pub(crate) search: String,
    pub(crate) at: usize,
    pub(crate) opened: bool,
    pub(crate) tallest: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Outcome {
    Waiting,
    Failed,
    Unpriced,
    Price(Price),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Comparison {
    pub(crate) now: Option<Price>,
    pub(crate) minutes: Option<u64>,
    pub(crate) then: Outcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RowCraft {
    None,
    Swap(Vec<usize>),
    // Index into the imagined modifiers.
    Imagined(usize),
    // Several mods add up to the row, at least one of them imagined.
    Shared {
        own: Vec<usize>,
        imagined: Vec<usize>,
    },
}

impl RowCraft {
    pub(crate) fn imagined(&self) -> &[usize] {
        match self {
            RowCraft::Imagined(at) => std::slice::from_ref(at),
            RowCraft::Shared { imagined, .. } => imagined,
            RowCraft::None | RowCraft::Swap(_) => &[],
        }
    }
}

#[derive(Default)]
pub(crate) struct Craft {
    definitions: Option<ModDefinitions>,
    bench: Option<Bench>,
    mods: Vec<Imagined>,
    seeds: Vec<(RowKey, Fields)>,
    real: Vec<RowKey>,
    kept: HashMap<RowKey, Known>,
    properties: Vec<PropertyRow>,
    picker: Option<Picker>,
    unseen: Option<usize>,
    escaped: Option<Instant>,
    version: u64,
}

impl Craft {
    pub(crate) fn definitions(&self) -> Option<&ModDefinitions> {
        self.definitions.as_ref()
    }

    pub(crate) fn next_item(&mut self) {
        *self = Craft {
            definitions: self.definitions.take(),
            escaped: self.escaped,
            version: self.version.wrapping_add(1),
            ..Craft::default()
        };
    }

    pub(crate) fn any(&self) -> bool {
        !self.mods.is_empty()
    }

    pub(crate) fn mods(&self) -> &[Imagined] {
        &self.mods
    }

    pub(crate) fn ready(&self) -> bool {
        self.bench.is_some()
    }

    pub(crate) fn version(&self) -> u64 {
        self.version
    }

    pub(crate) fn take_unseen(&mut self) -> Option<usize> {
        self.unseen.take()
    }

    pub(crate) fn picker(&self) -> Option<&Picker> {
        self.picker.as_ref()
    }

    pub(crate) fn picker_mut(&mut self) -> Option<&mut Picker> {
        self.picker.as_mut()
    }

    pub(crate) fn open_picker(&mut self, slot: Slot) {
        self.open(Some(slot), RowCraft::None);
    }

    pub(crate) fn open_row_picker(&mut self, row: RowCraft) {
        let (RowCraft::Swap(own) | RowCraft::Shared { own, .. }) = &row else {
            return;
        };
        self.open(own.first().copied().map(Slot::Swap), row);
    }

    fn open(&mut self, slot: Option<Slot>, row: RowCraft) {
        self.picker = Some(Picker {
            slot,
            row,
            search: String::new(),
            at: 0,
            opened: true,
            tallest: 0.0,
        });
    }

    pub(crate) fn close_picker(&mut self) {
        self.picker = None;
    }

    pub(crate) fn escape_picker(&mut self) {
        self.picker = None;
        self.escaped = Some(Instant::now());
    }

    pub(crate) fn takes_close(&mut self) -> bool {
        let echo = self.escaped.take();
        self.picker.take().is_some() || echo.is_some_and(|at| at.elapsed() < ESCAPE_ECHO)
    }

    fn choice(&self, mods: &Imagined) -> Option<&Choice> {
        self.bench.as_ref()?.choices.get(mods.choice)
    }

    fn modifier(&self, mods: &Imagined) -> Option<&Modifier> {
        Some(&self.choice(mods)?.tiers.get(mods.tier)?.modifier)
    }

    pub(crate) fn with_mods(&self, item: &Item, mods: &[Imagined]) -> Item {
        let mut item = item.clone();
        for (mods, modifier) in mods.iter().filter_map(|m| Some((m, self.modifier(m)?))) {
            match mods.slot {
                Slot::Swap(i) => item.modifiers[i] = modifier.clone(),
                Slot::Free(_) => item.modifiers.push(modifier.clone()),
            }
        }
        item
    }

    fn own_left(&self) -> impl Iterator<Item = &Own> {
        let own = self.bench.iter().flat_map(|b| b.own.iter().enumerate());
        own.filter(|(i, _)| !self.mods.iter().any(|m| m.slot == Slot::Swap(*i)))
            .map(|(_, own)| own)
    }

    // A mod that came back may rule out one imagined while it was gone.
    fn drop_conflicts(&mut self) {
        while let Some(at) = self.mods.iter().position(|m| {
            self.choice(m).is_some_and(|c| {
                self.own_left()
                    .any(|own| c.excludes(&own.groups, own.source))
            })
        }) {
            self.mods.remove(at);
        }
    }
}

fn imagined_at(mods: &[Imagined], own: usize, index: usize) -> Option<usize> {
    let is_free = |m: &Imagined| matches!(m.slot, Slot::Free(_));
    if index < own {
        return mods.iter().position(|m| m.slot == Slot::Swap(index));
    }
    let mut free = mods.iter().enumerate().filter(|(_, m)| is_free(m));
    free.nth(index - own).map(|(at, _)| at)
}

fn changeable(item: &Item) -> bool {
    let sealed = |flag: &String| matches!(flag.as_str(), "Sanctified" | "Unmodifiable");
    matches!(item.rarity, Rarity::Rare | Rarity::Magic)
        && !(item.mirrored || item.unidentified || item.basic_format)
        && !item.flags.iter().any(sealed)
}

fn swappable(modifier: &Modifier) -> bool {
    Affix::of(&modifier.kind).is_some() && modifier.source != Some(ModSource::Fractured)
}

impl QuickModeApp {
    pub fn offer_mods(&mut self, definitions: ModDefinitions) {
        self.craft.definitions = Some(definitions);
        self.drop_advice();
        if !self.craft.any() {
            self.set_up_bench();
        }
        // They can change which added damage counts as equal.
        if matches!(self.phase, Phase::Loading | Phase::Done(_)) {
            self.filters_edited();
        }
    }

    pub(crate) fn set_up_bench(&mut self) {
        self.craft.bench = self.item.as_ref().and_then(|item| self.bench_for(item));
    }

    pub(crate) fn rolled_base(&self, known: &ModDefinitions, item: &Item) -> Option<String> {
        let raw = item.base_type.as_deref().or(item.name.as_deref())?;
        if known.knows(raw) {
            return Some(raw.to_string());
        }
        self.client.items().resolve_base(raw)
    }

    fn bench_for(&self, item: &Item) -> Option<Bench> {
        let known = self.craft.definitions.as_ref()?;
        changeable(item).then_some(())?;
        let base = self.rolled_base(known, item)?;
        let local = LocalContext::for_item(item);
        let mut choices = Vec::new();
        // Bones and the essences with mods of their own only work on rare items.
        let magic = item.rarity == Rarity::Magic;
        let families = known.rollable(&base).into_iter();
        for family in families.filter(|f| !magic || f.origin.source().is_none()) {
            let tier = |(at, tier): (usize, &trade_api::ModTier)| {
                let modifier = family.lowest(at)?;
                let lines = self.client.stats().map_lines(&modifier, local);
                let searchable = lines.iter().all(|line| {
                    let digits = line.text.contains(|c: char| c.is_ascii_digit());
                    let stat = line.stat.as_ref();
                    stat.is_some_and(|stat| !stat.values.is_empty() || !digits)
                });
                searchable.then(|| Tier {
                    level: tier.level,
                    reachable: item.item_level.is_none_or(|has| tier.level <= has),
                    text: tier.text.clone(),
                    modifier,
                })
            };
            let tiers: Vec<Tier> = family.tiers.iter().enumerate().filter_map(tier).collect();
            let choice = Choice {
                affix: family.affix,
                origin: family.origin,
                tiers,
                groups: family.groups,
            };
            if choice.default_tier().is_some() {
                choices.push(choice);
            }
        }
        let own = item.modifiers.iter().map(|m| Own {
            groups: known.groups_of(&base, m),
            source: m.source,
        });
        (!choices.is_empty()).then(|| Bench {
            choices,
            own: own.collect(),
        })
    }

    pub(crate) fn imagined_item(&self) -> Option<Cow<'_, Item>> {
        let item = self.item.as_ref()?;
        Some(if self.craft.any() {
            Cow::Owned(self.craft.with_mods(item, &self.craft.mods))
        } else {
            Cow::Borrowed(item)
        })
    }

    pub(crate) fn free_slots(&self, affix: Affix) -> usize {
        let item = self.imagined_item().filter(|_| self.craft.ready());
        let (prefixes, suffixes) = item.map_or((0, 0), |item| open_affix_slots(&item));
        match affix {
            Affix::Prefix => prefixes,
            Affix::Suffix => suffixes,
        }
    }

    pub(crate) fn choices(&self, slot: Slot, search: &str) -> Vec<(usize, &Choice)> {
        let (Some(bench), Some(item)) = (&self.craft.bench, &self.item) else {
            return Vec::new();
        };
        let affix = match slot {
            Slot::Free(affix) => Some(affix),
            Slot::Swap(i) => item.modifiers.get(i).and_then(|m| Affix::of(&m.kind)),
        };
        let out = |i: usize| {
            let leaving = |m: &Imagined| m.slot == Slot::Swap(i);
            slot == Slot::Swap(i) || self.craft.mods.iter().any(leaving)
        };
        let own = bench.own.iter().enumerate();
        let own = own.filter(|(i, _)| !out(*i));
        let own = own.map(|(_, own)| (&own.groups, own.source));
        let others = self
            .craft
            .mods
            .iter()
            .filter(|m| matches!(m.slot, Slot::Free(_)) || m.slot != slot);
        let others = others.filter_map(|m| self.craft.choice(m));
        let others = others.map(|c| (&c.groups, c.origin.source()));
        let taken: Vec<_> = own.chain(others).collect();
        let fits = |c: &Choice| {
            Some(c.affix) == affix
                && !taken
                    .iter()
                    .any(|(groups, source)| c.excludes(groups, *source))
                && c.matches(search)
        };
        let all = bench.choices.iter().enumerate();
        all.filter(|(_, c)| fits(c)).collect()
    }

    pub(crate) fn imagine(&mut self, slot: Slot, choice: usize, tier: usize, ctx: &egui::Context) {
        let fits = self.choices(slot, "").iter().any(|(i, c)| {
            let tier = c.tiers.get(tier);
            *i == choice && tier.is_some_and(|t| t.reachable)
        });
        let room = match slot {
            Slot::Free(affix) => self.free_slots(affix) > 0,
            Slot::Swap(i) => self.can_swap(i),
        };
        if !(fits && room) {
            return;
        }
        let new = Imagined { slot, choice, tier };
        let at = self.craft.mods.iter().position(|m| m.slot == slot);
        let at = at.filter(|_| matches!(slot, Slot::Swap(_)));
        let at = at.unwrap_or(self.craft.mods.len());
        self.craft
            .mods
            .splice(at..(at + 1).min(self.craft.mods.len()), [new]);
        self.craft.unseen = Some(at);
        self.mods_imagined(ctx);
    }

    fn can_swap(&self, index: usize) -> bool {
        let modifiers = self.item.as_ref().map(|item| &item.modifiers);
        let modifier = modifiers.and_then(|m| m.get(index));
        self.craft.ready() && modifier.is_some_and(swappable)
    }

    pub(crate) fn imagined_tiers(&self, at: usize) -> Option<(usize, &Choice)> {
        let mods = self.craft.mods.get(at)?;
        Some((mods.tier, self.craft.choice(mods)?))
    }

    pub(crate) fn swapped_out(&self, at: usize) -> Option<&Modifier> {
        match self.craft.mods.get(at)?.slot {
            Slot::Swap(i) => self.item.as_ref()?.modifiers.get(i),
            Slot::Free(_) => None,
        }
    }

    pub(crate) fn set_imagined_tier(&mut self, at: usize, tier: usize, ctx: &egui::Context) {
        let reachable = self
            .imagined_tiers(at)
            .and_then(|(_, choice)| choice.tiers.get(tier))
            .is_some_and(|t| t.reachable);
        if reachable {
            self.craft.mods[at].tier = tier;
            self.mods_imagined(ctx);
        }
    }

    pub(crate) fn forget_imagined(&mut self, at: usize, ctx: &egui::Context) {
        if at < self.craft.mods.len() {
            self.craft.mods.remove(at);
            self.craft.drop_conflicts();
            self.mods_imagined(ctx);
        }
    }

    pub(crate) fn forget_all_imagined(&mut self, ctx: &egui::Context) {
        self.craft.close_picker();
        if self.craft.any() {
            self.craft.mods.clear();
            self.mods_imagined(ctx);
        }
    }

    pub(crate) fn row_craft(&self, row: &StatFilterRow) -> RowCraft {
        let (Some(item), true) = (&self.item, self.craft.ready()) else {
            return RowCraft::None;
        };
        let count = item.modifiers.len();
        let placed = |i: &usize| imagined_at(&self.craft.mods, count, *i);
        let mut imagined: Vec<usize> = row.mods.iter().filter_map(placed).collect();
        imagined.sort_unstable();
        let own = row.mods.iter().copied().filter(|i| placed(i).is_none());
        let own: Vec<usize> = own.filter(|i| self.can_swap(*i)).collect();
        match (imagined.as_slice(), own.is_empty()) {
            ([], true) => RowCraft::None,
            ([], false) => RowCraft::Swap(own),
            ([at], true) => RowCraft::Imagined(*at),
            _ => RowCraft::Shared { own, imagined },
        }
    }

    pub(crate) fn line_craft(&self, line: &str) -> RowCraft {
        let Some(item) = &self.item else {
            return RowCraft::None;
        };
        let has = |m: &Modifier| m.stats.iter().any(|s| s == line);
        let behind = (0..item.modifiers.len()).filter(|i| has(&item.modifiers[*i]));
        let swaps: Vec<usize> = behind.filter(|i| self.can_swap(*i)).collect();
        if swaps.is_empty() {
            RowCraft::None
        } else {
            RowCraft::Swap(swaps)
        }
    }

    pub(crate) fn seed_rows(&mut self) {
        self.craft.seeds.clear();
        self.craft.kept.clear();
        self.filters.clear();
        if let Some(item) = &self.item {
            let exceptional = self.is_exceptional_base(item);
            self.equipment =
                build_equipment_rows(item, self.config.filter_min_percent, exceptional);
        }
        let rows = self.equipment.iter();
        let as_filled = rows.map(|row| PropertyRow {
            seed: Fields::of_property(row),
            real: None,
        });
        self.craft.properties = as_filled.collect();
        // The real item first, to know what its filters go back to.
        let mods = std::mem::take(&mut self.craft.mods);
        self.lay_out_rows();
        let keys = self.craft.seeds.iter().map(|(key, _)| key.clone());
        self.craft.real = keys.collect();
        if !mods.is_empty() {
            self.craft.mods = mods;
            self.lay_out_rows();
        }
    }

    fn lay_out_rows(&mut self) {
        let Some(item) = &self.item else {
            return;
        };
        let Rows { rows, seeds, known } = self.rows_with(item, &self.craft.mods);
        let shown = |key: &RowKey| seeds.iter().any(|(k, _)| k == key);
        let left_out = |key: &RowKey| self.craft.real.contains(key) && !shown(key);
        self.craft.kept = known.into_iter().filter(|(k, _)| left_out(k)).collect();
        self.craft.seeds = seeds;
        self.craft.version = self.craft.version.wrapping_add(1);
        self.filters = rows;
        if let Some(item) = self.imagined_item() {
            self.unfilterable_mods = self.client.stats().unmapped_explicit_lines(&item);
        }
        self.lay_out_properties();
    }

    fn lay_out_properties(&mut self) {
        if let Some(item) = &self.item {
            let laid = self.properties_with(item, &self.craft.mods);
            (self.equipment, self.craft.properties) = laid;
        }
    }

    fn properties_with(
        &self,
        item: &Item,
        mods: &[Imagined],
    ) -> (Vec<EquipmentRow>, Vec<PropertyRow>) {
        let imagined = self.craft.with_mods(item, mods);
        let percent = self.config.filter_min_percent;
        let seed = |row: &EquipmentRow| match imagined_value(item, &imagined, &row.label) {
            Value::Same => None,
            Value::Unknown => Some(Fields::default()),
            Value::Exact(value) => Some(Fields {
                enabled: true,
                min: fmt_amount(scaled_min(value, percent)),
                max: String::new(),
                only: None,
            }),
        };
        let (mut rows, mut properties) = (self.equipment.clone(), self.craft.properties.clone());
        for (row, property) in rows.iter_mut().zip(&mut properties) {
            property.follow(row, seed(row));
        }
        (rows, properties)
    }

    fn rows_with(&self, item: &Item, mods: &[Imagined]) -> Rows {
        let own = item.modifiers.len();
        let mut known = self.craft.kept.clone();
        let shown = self.filters.iter().zip(&self.craft.seeds);
        for (row, (key, seed)) in shown.clone() {
            let (seed, now) = (seed.clone(), Fields::of(row));
            known.insert(key.clone(), Known { seed, now });
        }

        let changed = self.craft.with_mods(item, mods);
        let placed = |i: usize| imagined_at(mods, own, i);
        let mut rows = self.build_filter_rows(&changed, |i| placed(i).is_some());
        let mut seeds = Vec::new();
        for row in &mut rows {
            let part = |i: &usize| match placed(*i) {
                Some(at) => Part::Imagined(mods[at].choice, mods[at].tier),
                None => Part::Own(*i),
            };
            let key = RowKey {
                stat: affix_key(&row.id).1.to_string(),
                parts: if row.mods.is_empty() {
                    vec![Part::Count(row.min.clone())]
                } else {
                    row.mods.iter().map(part).collect()
                },
            };
            let seed = Fields::of(row);
            let fields = match known.get(&key) {
                Some(same) if same.seed == seed => Some(same.now.clone()),
                Some(same) => Some(same.moved_to(&seed, false)),
                None if key.only_imagined() => None,
                None => {
                    let same = |k: &&RowKey| k.stat == key.stat;
                    let on_screen = shown.clone().map(|(_, (k, _))| k).find(same);
                    let before = on_screen.or_else(|| self.craft.kept.keys().find(same));
                    let before = before.and_then(|k| known.get(k));
                    before.map(|b| b.moved_to(&seed, key.imagined()))
                }
            };
            if let Some(fields) = fields {
                fields.put(row);
            }
            seeds.push((key, seed));
        }
        Rows { rows, seeds, known }
    }

    pub(crate) fn mods_imagined(&mut self, ctx: &egui::Context) {
        self.lay_out_rows();
        self.remember_filter_texts();
        self.filters_edited();
        self.recall_answer(!self.craft.any(), ctx);
    }

    pub(crate) fn filters_with(
        &self,
        mods: &[Imagined],
    ) -> Option<(Vec<StatFilterRow>, Vec<EquipmentRow>)> {
        let item = self.item.as_ref()?;
        let rows = self.rows_with(item, mods).rows;
        Some((rows, self.properties_with(item, mods).0))
    }

    pub(crate) fn search_with(&self, mods: &[Imagined]) -> Option<Search> {
        let (rows, equipment) = self.filters_with(mods)?;
        self.search_for(&rows, &equipment)
    }

    pub(crate) fn real_search(&self) -> Option<Search> {
        self.search_with(&[])
    }

    pub(crate) fn laid(&self) -> Laid {
        Laid {
            mods: self.craft.mods.clone(),
            filters: self.filters.clone(),
            seeds: self.craft.seeds.clone(),
            kept: self.craft.kept.clone(),
            equipment: self.equipment.clone(),
            properties: self.craft.properties.clone(),
        }
    }

    pub(crate) fn lay_back(&mut self, laid: Laid) {
        self.craft.mods = laid.mods;
        self.filters = laid.filters;
        self.craft.seeds = laid.seeds;
        self.craft.kept = laid.kept;
        self.equipment = laid.equipment;
        self.craft.properties = laid.properties;
    }

    pub(crate) fn comparison(&self) -> Option<Comparison> {
        if !self.craft.any() {
            return None;
        }
        let real = self.real_search();
        let real = real.and_then(|search| self.answers.find(&search));
        let old = real.filter(|r| r.outdated());
        let then = match &self.phase {
            _ if self.filter_dirty => Outcome::Waiting,
            Phase::Done(found) => self
                .asking_price(found)
                .map_or(Outcome::Unpriced, Outcome::Price),
            Phase::Failed(_) => Outcome::Failed,
            Phase::Loading | Phase::Idle => Outcome::Waiting,
        };
        Some(Comparison {
            now: real.and_then(|r| self.asking_price(&r.found)),
            minutes: old.map(|r| r.age().as_secs() / 60),
            then,
        })
    }
}

#[cfg(test)]
impl QuickModeApp {
    pub(crate) fn craft_pool(&self, wording: &str) -> usize {
        let bench = self.craft.bench.as_ref().expect("nothing to add");
        let named = |c: &Choice| c.tiers[0].line() == wording;
        bench.choices.iter().position(named).expect("no such mod")
    }
}
