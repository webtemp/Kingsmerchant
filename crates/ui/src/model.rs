//! Shared data types and pure (egui-free) helpers used across the UI.

use parser::{Item, ModKind, ModSource, Modifier, Rarity};
use trade_api::{
    source_only_id, EquipmentSelection, ExchangeCheck, ListingStatus, MiscState, PriceCheck,
    PriceEstimate, PriceFilter, ResultEntry, ScoutPrice, SessionStatus, StatSelection,
};

const MAX_AFFIXES_PER_GROUP: usize = 3;

/// Tablets and jewels cap at two prefixes and two suffixes (not six like normal gear).
const MAX_LOW_AFFIXES_PER_GROUP: usize = 2;

/// Open prefix and suffix slots on a rare item, as `(prefix, suffix)`; non-rares have none.
pub(crate) fn is_magic_flask(item: &Item) -> bool {
    let flask = matches!(
        item.item_class.as_str(),
        "Life Flasks" | "Mana Flasks" | "Charms"
    );
    flask && item.rarity == Rarity::Magic
}

pub(crate) fn open_affix_slots(item: &Item) -> (usize, usize) {
    let max = if is_magic_flask(item) {
        1
    } else if item.rarity != Rarity::Rare {
        return (0, 0);
    } else if matches!(item.item_class.as_str(), "Tablet" | "Jewels") {
        MAX_LOW_AFFIXES_PER_GROUP
    } else {
        MAX_AFFIXES_PER_GROUP
    };
    let open = |kind: ModKind, word: &str| {
        let used = item.modifiers.iter().filter(|m| m.kind == kind).count();
        max.saturating_add_signed(allowed_change(item, word))
            .saturating_sub(used)
    };
    (
        open(ModKind::Prefix, "Prefix"),
        open(ModKind::Suffix, "Suffix"),
    )
}

fn allowed_change(item: &Item, word: &str) -> isize {
    item.rune_mods
        .iter()
        .chain(item.modifiers.iter().flat_map(|m| &m.stats))
        .filter_map(|line| {
            let line = plain_line(line);
            let (number, rest) = line.split_once(' ')?;
            let rest = rest.strip_prefix(word)?.strip_prefix(" Modifier")?;
            rest.strip_prefix('s')
                .unwrap_or(rest)
                .strip_prefix(" allowed")?;
            number.parse::<isize>().ok()
        })
        .sum()
}

/// A waystone's map tier, parsed from its base type (`Waystone (Tier 16)`).
pub(crate) fn waystone_tier(item: &Item) -> Option<u32> {
    if item.item_class != "Waystones" {
        return None;
    }
    let base = item.base_type.as_deref()?;
    let open = base.find('(')?;
    let close = base.find(')')?;
    // `get` (not slicing) so a malformed `)( ` order yields None instead of panicking.
    let inner = base.get(open + 1..close)?;
    inner.split_whitespace().last()?.parse::<u32>().ok()
}

/// An unidentified unique whose base several uniques share.
pub(crate) struct Unnamed {
    pub item: parser::Item,
    pub names: Vec<String>,
}

/// Result of a background price check, sent back to the UI thread.
pub(crate) enum Msg {
    Result(Box<Result<PriceCheck, String>>),
    Page(usize, Result<Vec<ResultEntry>, String>),
    /// poeprices.info ML estimate (rares); `Ok(None)` = declined.
    Estimate(Box<Result<Option<PriceEstimate>, String>>),
    /// Bulk-exchange result for a stackable; fallback when poe2scout has no data.
    Exchange(Box<Result<ExchangeCheck, String>>),
    /// poe2scout economy price; `Ok(None)` = unknown → fall back to the exchange.
    Scout(Box<Result<Option<ScoutPrice>, String>>),
    Rates(String, Option<trade_api::Rates>),
    Icons(trade_api::icons::ItemIcons),
    Mods(trade_api::ModDefinitions),
    Teleport(Result<(), String>),
    SessionChecked(SessionStatus),
    ClipboardRead(Result<Option<String>, String>),
    SessionPaste(Option<String>),
    LatestVersion(String),
}

/// What the Settings panel shows beside the POESESSID field.
#[derive(Default, Clone)]
pub(crate) enum SessionCheck {
    #[default]
    Idle,
    /// Not a 32-hex POESESSID — never sent to the server.
    Malformed,
    Checking,
    Valid(Option<String>),
    Invalid,
    /// Couldn't confirm (offline / unexpected status).
    Unknown,
}

/// Which pricing path the loaded item uses.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PriceMode {
    Item,
    Exchange,
}

/// Background state of a bulk-exchange price check (the fallback path).
#[derive(Default)]
pub(crate) enum ExchangePhase {
    #[default]
    Idle,
    Loading,
    Done(ExchangeCheck),
    Failed(String),
}

/// Background state of the poe2scout lookup (the primary stackable price source).
#[derive(Default)]
pub(crate) enum ScoutPhase {
    #[default]
    Idle,
    Loading,
    Done(Box<ScoutPrice>),
    /// Reachable but no entry for this currency.
    NotFound,
    Failed(String),
}

#[derive(Default)]
pub(crate) enum Phase {
    #[default]
    Idle,
    Loading,
    Done(PriceCheck),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    Item,
    Text,
}

/// A source the site can narrow a mod to, with the minimum that fits it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Narrowing {
    pub(crate) source: ModSource,
    pub(crate) min: String,
}

/// One toggleable stat filter in the detailed panel. `min`/`max` are text buffers.
#[derive(Default)]
pub(crate) struct StatFilterRow {
    pub(crate) id: String,
    /// Canonical stat template, e.g. `#% to Fire Resistance`.
    pub(crate) label: String,
    pub(crate) enabled: bool,
    pub(crate) min: String,
    pub(crate) max: String,
    pub(crate) is_implicit: bool,
    pub(crate) origin: ModOrigin,
    pub(crate) values: Vec<f64>,
    // Indices into the item's modifiers.
    pub(crate) mods: Vec<usize>,
    /// Searched only on mods of this source; `None` finds them all.
    pub(crate) only: Option<ModSource>,
    pub(crate) narrowings: Vec<Narrowing>,
    pub(crate) whole_min: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ModOrigin {
    pub(crate) line: String,
    pub(crate) source: Option<ModSource>,
    pub(crate) tier: Option<u32>,
    pub(crate) detail: String,
}

impl ModOrigin {
    pub(crate) fn plain(line: impl Into<String>) -> Self {
        ModOrigin {
            line: line.into(),
            ..Default::default()
        }
    }

    pub(crate) fn of(template: &str, values: &[f64], from: &[(&Modifier, &str)]) -> Self {
        let line = match from {
            [(_, line)] => plain_line(line),
            [] => fill_template(template, values),
            [(_, first), ..] => {
                let plus = if first.starts_with('+') { "+" } else { "" };
                format!("{plus}{}", fill_template(template, values))
            }
        };
        let mut detail = Vec::new();
        for (m, raw) in from {
            detail.push(mod_title(m));
            detail.push((*raw).to_string());
        }
        let source = from.first().and_then(|(m, _)| m.source);
        ModOrigin {
            line,
            source: source.filter(|s| from.iter().all(|(m, _)| m.source == Some(*s))),
            tier: from.iter().find_map(|(m, _)| m.tier),
            detail: detail.join("\n"),
        }
    }
}

pub(crate) fn mod_title(m: &Modifier) -> String {
    let kind = match &m.kind {
        ModKind::Implicit => "Implicit",
        ModKind::Prefix => "Prefix",
        ModKind::Suffix => "Suffix",
        ModKind::Unique => "Unique",
        ModKind::Other(s) => s.as_str(),
    };
    let mut title = match m.source {
        Some(ModSource::Fractured) => format!("Fractured {}", kind.to_lowercase()),
        Some(ModSource::Crafted) => format!("Crafted {}", kind.to_lowercase()),
        Some(ModSource::Desecrated) => format!("Desecrated {}", kind.to_lowercase()),
        None => kind.to_string(),
    };
    if let Some(name) = &m.name {
        title.push_str(" \u{201c}");
        title.push_str(name);
        title.push('\u{201d}');
    }
    if let Some(tier) = m.tier {
        title.push_str(", tier ");
        title.push_str(&tier.to_string());
    }
    title
}

pub(crate) fn capitalised(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map_or_else(String::new, |c| {
        c.to_uppercase().collect::<String>() + chars.as_str()
    })
}

fn fill_template(template: &str, values: &[f64]) -> String {
    let mut values = values.iter();
    let mut out = String::with_capacity(template.len());
    for c in template.chars() {
        match (c, values.as_slice()) {
            ('#', [v, ..]) => {
                out.push_str(&fmt_amount(*v));
                values.next();
            }
            _ => out.push(c),
        }
    }
    out
}

pub(crate) fn plain_line(line: &str) -> String {
    let line = line.split(" \u{2014} Unscalable").next().unwrap_or(line);
    let mut out = String::with_capacity(line.len());
    let mut depth = 0u32;
    for c in line.chars() {
        let glued = out.chars().last().is_some_and(char::is_alphanumeric);
        match c {
            '(' if depth > 0 || glued => depth += 1,
            ')' if depth > 0 => depth -= 1,
            _ if depth > 0 => {}
            c => out.push(c),
        }
    }
    out
}

impl StatFilterRow {
    pub(crate) fn selection(&self) -> StatSelection {
        StatSelection {
            id: self
                .only
                .and_then(|source| source_only_id(&self.id, source))
                .unwrap_or_else(|| self.id.clone()),
            twins: Vec::new(),
            swaps: Vec::new(),
            enabled: self.enabled,
            min: parse_num(&self.min),
            max: parse_num(&self.max),
        }
    }

    pub(crate) fn narrow(&mut self, only: Option<ModSource>) {
        if self.min == self.fitting_min(self.only) {
            self.min = self.fitting_min(only).to_string();
        }
        self.only = only;
        self.enabled = true;
    }

    fn fitting_min(&self, only: Option<ModSource>) -> &str {
        let narrowed = self.narrowings.iter().find(|n| Some(n.source) == only);
        narrowed.map_or(&self.whole_min, |n| &n.min)
    }

    pub(crate) fn worded(&self, text: &str) -> String {
        match self.only {
            Some(source) => format!("{text} ({} only)", source_word(source)),
            None => text.to_string(),
        }
    }
}

pub(crate) fn source_word(source: ModSource) -> &'static str {
    match source {
        ModSource::Fractured => "fractured",
        ModSource::Crafted => "crafted",
        ModSource::Desecrated => "desecrated",
    }
}

/// A defence/offence equipment-property filter, built from parsed properties.
#[derive(Clone)]
pub(crate) struct EquipmentRow {
    /// Trade filter id (`ev`, `ar`, `es`, …).
    pub(crate) key: String,
    pub(crate) label: String,
    pub(crate) enabled: bool,
    pub(crate) min: String,
    pub(crate) max: String,
}

impl EquipmentRow {
    pub(crate) fn selection(&self) -> EquipmentSelection {
        EquipmentSelection {
            key: self.key.clone(),
            enabled: self.enabled,
            min: parse_num(&self.min),
            max: parse_num(&self.max),
        }
    }
}

/// Map a parsed item-property name to its trade equipment-filter id.
fn equipment_key(property_name: &str) -> Option<&'static str> {
    match property_name {
        "Armour" => Some("ar"),
        "Evasion Rating" => Some("ev"),
        "Energy Shield" => Some("es"),
        "Spirit" => Some("spirit"),
        "Ward" => Some("ward"),
        "Block" | "Block chance" => Some("block"),
        _ => None,
    }
}

/// First numeric run in a property value (`"1099 (augmented)"` → `1099`).
pub(crate) fn first_number(s: &str) -> Option<f64> {
    let start = s.find(|c: char| c.is_ascii_digit())?;
    let rest = &s[start..];
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// Build equipment-property filter rows from the item's defences, prefilled and ticked.
pub(crate) fn build_equipment_rows(
    item: &Item,
    percent: u32,
    exceptional: bool,
) -> Vec<EquipmentRow> {
    let mut rows: Vec<EquipmentRow> = item
        .properties
        .iter()
        .filter_map(|prop| {
            let key = equipment_key(&prop.name)?;
            let value = first_number(&prop.value)?;
            Some(EquipmentRow {
                key: key.to_string(),
                label: prop.name.clone(),
                enabled: true,
                min: fmt_amount(scaled_min(value, percent)),
                max: String::new(),
            })
        })
        .collect();

    // Rune sockets: default-on only on Exceptional bases, where the extra socket is the value.
    let sockets = socket_count(item);
    if sockets > 0 {
        rows.push(EquipmentRow {
            key: "rune_sockets".to_string(),
            label: "Sockets".to_string(),
            enabled: exceptional,
            min: sockets.to_string(),
            max: String::new(),
        });
    }
    rows
}

/// Number of rune sockets (count of `S` on the parsed `Sockets:` line).
fn socket_count(item: &Item) -> usize {
    item.sockets
        .as_deref()
        .map_or(0, |s| s.chars().filter(|c| *c == 'S').count())
}

/// The detailed-mode price-range filter inputs.
#[derive(Default)]
pub(crate) struct PriceFilterState {
    pub(crate) min: String,
    pub(crate) max: String,
    /// Currency id, or empty for "any".
    pub(crate) currency: String,
}

impl PriceFilterState {
    pub(crate) fn to_filter(&self) -> PriceFilter {
        PriceFilter {
            min: parse_num(&self.min),
            max: parse_num(&self.max),
            currency: if self.currency.is_empty() {
                None
            } else {
                Some(self.currency.clone())
            },
        }
    }
}

/// A single-value "≥ min" filter with an enable toggle.
#[derive(Default)]
pub(crate) struct MinFilter {
    pub(crate) enabled: bool,
    pub(crate) min: String,
}

impl MinFilter {
    pub(crate) fn new(enabled: bool, min: Option<u32>) -> Self {
        MinFilter {
            enabled,
            min: min.filter(|v| *v > 0).map_or_default(|v| v.to_string()),
        }
    }

    pub(crate) fn value(&self) -> Option<f64> {
        if self.enabled {
            parse_num(&self.min)
        } else {
            None
        }
    }
}

/// Keeps the search to the item's own base type.
#[derive(Debug, Clone)]
pub(crate) struct BaseFilter {
    pub(crate) name: String,
    pub(crate) enabled: bool,
}

impl BaseFilter {
    pub(crate) const HELP: &'static str = "Only search this base type, not every item of its kind";

    pub(crate) fn label(&self) -> String {
        format!("Base type: {}", self.name)
    }
}

/// Boolean item attributes for the Miscellaneous section (trade filter id, label).
pub(crate) const MISC_OPTIONS: &[(&str, &str)] = &[
    ("corrupted", "Corrupted"),
    ("crafted", "Crafted"),
    ("desecrated", "Desecrated"),
    ("fractured_item", "Fractured"),
    ("identified", "Identified"),
    ("mirrored", "Mirrored"),
    ("sanctified", "Sanctified"),
    ("twice_corrupted", "Twice Corrupted"),
];

/// A three-state Miscellaneous toggle: Any / Yes (require) / No (forbid).
pub(crate) struct MiscToggle {
    pub(crate) key: &'static str,
    pub(crate) label: &'static str,
    pub(crate) state: MiscState,
}

/// Parse a numeric filter buffer; blank or unparseable → no bound.
fn parse_num(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        t.parse().ok()
    }
}

/// Whitespace-collapsed clipboard text (the XWayland bridge isn't byte-stable).
pub(crate) fn normalize_item_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Stable hash of the whitespace-normalised item text, for de-duplicating repeated Ctrl+C.
pub(crate) fn item_hash(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    normalize_item_text(text).hash(&mut h);
    h.finish()
}

/// Map the configured trade-status string to a [`ListingStatus`] (default securable).
pub(crate) fn parse_status(s: &str) -> ListingStatus {
    match s.trim().to_ascii_lowercase().as_str() {
        "online" => ListingStatus::Online,
        "available" => ListingStatus::Available,
        "any" => ListingStatus::Any,
        _ => ListingStatus::Securable,
    }
}

pub(crate) fn fmt_amount(amount: f64) -> String {
    if amount.fract() == 0.0 {
        format!("{}", amount as i64)
    } else {
        // Up to 3 decimals, trailing zeros trimmed (no rounding, which would over-tighten).
        let places = if amount.abs() < 0.001 { 6 } else { 3 };
        format!("{amount:.places$}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

/// A headline price, rounded to what is worth reading at a glance.
pub(crate) fn fmt_figure(amount: f64) -> String {
    let scale = match amount.abs() {
        a if a >= 100.0 => 1.0,
        a if a >= 10.0 => 10.0,
        a if a >= 1.0 => 100.0,
        _ => 1000.0,
    };
    fmt_amount((amount * scale).round() / scale)
}

pub(crate) fn epoch_secs(timestamp: &str) -> Option<i64> {
    let (date, time) = timestamp.split_once('T')?;
    let mut date = date.splitn(3, '-').map(str::parse::<i64>);
    let (y, m, d) = (date.next()?.ok()?, date.next()?.ok()?, date.next()?.ok()?);
    let mut time = time.get(..8)?.splitn(3, ':').map(str::parse::<i64>);
    let (hh, mm, ss) = (time.next()?.ok()?, time.next()?.ok()?, time.next()?.ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss)
}

pub(crate) fn fmt_age(secs: i64) -> String {
    match secs {
        i64::MIN..60 => "now".to_string(),
        60..3600 => format!("{}m", secs / 60),
        3600..86_400 => format!("{}h", secs / 3600),
        _ => format!("{}d", secs / 86_400),
    }
}

/// Scale a rolled value to the filter-min percentage; integer rolls floor, fractions keep precision.
///
/// For a negative (downside) roll — e.g. `-72` from "reduced Amount Recovered"
/// stored as "increased" — scaling toward zero would make the filter *stricter*
/// than the item itself, so the item wouldn't match its own search. Clamp so the
/// min is never tighter than the roll.
pub(crate) fn scaled_min(rolled: f64, percent: u32) -> f64 {
    let mut scaled = rolled * f64::from(percent) / 100.0;
    if rolled < 0.0 {
        scaled = scaled.min(rolled);
    }
    if rolled.fract() == 0.0 {
        scaled.floor()
    } else {
        scaled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item_with(rarity: &str, prefixes: usize, suffixes: usize) -> Item {
        item_with_class("Rings", rarity, prefixes, suffixes)
    }

    fn item_with_class(class: &str, rarity: &str, prefixes: usize, suffixes: usize) -> Item {
        use std::fmt::Write as _;
        let mut text = format!(
            "Item Class: {class}\nRarity: {rarity}\nTest Name\nSapphire Ring\n--------\n\
             Item Level: 80\n--------\n"
        );
        for i in 0..prefixes {
            let _ = write!(
                text,
                "{{ Prefix Modifier \"P{i}\" }}\n+50 to maximum Life\n"
            );
        }
        for i in 0..suffixes {
            let _ = write!(
                text,
                "{{ Suffix Modifier \"S{i}\" }}\n+30% to Cold Resistance\n"
            );
        }
        parser::parse_item(&text).expect("fixture parses")
    }

    #[test]
    fn plain_line_drops_roll_ranges_only() {
        let plain = |s: &str| plain_line(s);
        assert_eq!(
            plain("Adds 22(21-24) to 36(32-37) Cold damage to Attacks"),
            "Adds 22 to 36 Cold damage to Attacks"
        );
        assert_eq!(
            plain("+3(4) to Level of all Minion Skills"),
            "+3 to Level of all Minion Skills"
        );
        assert_eq!(
            plain("Legacy of Diamond(Amethyst-Topaz) \u{2014} Unscalable Value"),
            "Legacy of Diamond"
        );
        assert_eq!(plain("Gold found (Gold Piles)"), "Gold found (Gold Piles)");
    }

    #[test]
    fn merged_mods_show_the_summed_roll_and_every_source() {
        let item = parser::parse_item(
            "Item Class: Rings\nRarity: Rare\nName\nTopaz Ring\n--------\nItem Level: 80\n--------\n\
             { Fractured Suffix Modifier \"of Ice\" (Tier: 2) }\n+30(28-32)% to Cold Resistance\n\
             { Suffix Modifier \"of Frost\" (Tier: 4) }\n+12(10-14)% to Cold Resistance\n",
        )
        .expect("parses");
        let from: Vec<_> = item
            .modifiers
            .iter()
            .map(|m| (m, m.stats[0].as_str()))
            .collect();
        let merged = ModOrigin::of("#% to Cold Resistance", &[42.0], &from);
        assert_eq!(merged.line, "+42% to Cold Resistance");
        assert_eq!(merged.source, None);
        assert!(merged.detail.contains("of Ice") && merged.detail.contains("of Frost"));

        let single = ModOrigin::of("#% to Cold Resistance", &[30.0], &from[..1]);
        assert_eq!(single.line, "+30% to Cold Resistance");
        assert_eq!(single.source, Some(ModSource::Fractured));
        assert_eq!(single.tier, Some(2));
    }

    #[test]
    fn open_affix_slots_counts_prefixes_and_suffixes_separately() {
        assert_eq!(open_affix_slots(&item_with("Rare", 1, 1)), (2, 2));
        assert_eq!(open_affix_slots(&item_with("Rare", 0, 0)), (3, 3));
        assert_eq!(open_affix_slots(&item_with("Rare", 3, 1)), (0, 2));
        assert_eq!(open_affix_slots(&item_with("Rare", 1, 3)), (2, 0));
        assert_eq!(open_affix_slots(&item_with("Rare", 3, 3)), (0, 0));
        assert_eq!(open_affix_slots(&item_with("Magic", 1, 0)), (0, 0));
        assert_eq!(open_affix_slots(&item_with("Normal", 0, 0)), (0, 0));
    }

    #[test]
    fn lines_that_change_the_affix_limit_are_counted() {
        let slots = |limits: &str| {
            let text = format!(
                "Item Class: Rings\nRarity: Rare\nName\nRuby Ring\n--------\n{limits}\n\
                 --------\n{{ Prefix Modifier \"P\" }}\n+50 to maximum Life\n"
            );
            open_affix_slots(&parser::parse_item(&text).expect("parses"))
        };
        assert_eq!(slots("+1 Suffix Modifier allowed (rune)"), (2, 4));
        assert_eq!(slots("+2 Prefix Modifiers allowed (rune)"), (4, 3));
        assert_eq!(
            slots("{ Implicit Modifier }\n+1 Prefix Modifier allowed\n-1 Suffix Modifier allowed"),
            (3, 2)
        );
        assert_eq!(
            slots("{ Implicit Modifier }\n-3 Prefix Modifiers allowed"),
            (0, 3)
        );
    }

    #[test]
    fn waystone_tier_is_parsed_for_waystones_only() {
        let ws = parser::parse_item(
            "Item Class: Waystones\nRarity: Rare\nEvil Bearings\nWaystone (Tier 16)\n--------\n\
             Item Level: 82\n",
        )
        .expect("parses");
        assert_eq!(waystone_tier(&ws), Some(16));

        let ring = item_with_class("Rings", "Rare", 1, 0);
        assert_eq!(waystone_tier(&ring), None);

        let weird = parser::parse_item(
            "Item Class: Waystones\nRarity: Rare\nName\nWeird )( Name\n--------\nItem Level: 82\n",
        )
        .expect("parses");
        assert_eq!(waystone_tier(&weird), None);
    }

    #[test]
    fn fmt_amount_trims_decimals_without_rounding() {
        assert_eq!(fmt_amount(5.0), "5");
        assert_eq!(fmt_amount(2.5), "2.5");
        assert_eq!(fmt_amount(0.17), "0.17");
        assert_eq!(fmt_amount(1.250), "1.25");
        assert_eq!(fmt_amount(0.0003), "0.0003");
    }

    #[test]
    fn fmt_figure_keeps_about_three_digits() {
        for (amount, text) in [
            (939.392, "939"),
            (19.0, "19"),
            (45.678, "45.7"),
            (2.516, "2.52"),
            (0.0073, "0.007"),
        ] {
            assert_eq!(fmt_figure(amount), text);
        }
    }

    #[test]
    fn epoch_secs_reads_trade_timestamps() {
        assert_eq!(epoch_secs("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(epoch_secs("2000-02-29T12:00:01Z"), Some(951_825_601));
        assert_eq!(epoch_secs("2026-12-25T10:58:00Z"), Some(1_798_196_280));
        assert_eq!(epoch_secs("2026-13-25T10:58:00Z"), None);
        assert_eq!(epoch_secs("yesterday"), None);
        assert_eq!(epoch_secs("2026-12-25Tnow"), None);
    }

    #[test]
    fn ages_use_the_largest_whole_unit() {
        let ages = [-5, 59, 60, 3599, 3600, 86_399, 200_000].map(fmt_age);
        assert_eq!(ages, ["now", "now", "1m", "59m", "1h", "23h", "2d"]);
    }

    #[test]
    fn scaled_min_floors_integers_but_keeps_fractions() {
        assert_eq!(scaled_min(132.0, 90), 118.0);
        assert_eq!(scaled_min(132.0, 100), 132.0);
        assert_eq!(scaled_min(2.5, 100), 2.5);
        assert!((scaled_min(2.5, 90) - 2.25).abs() < 1e-9);
    }

    #[test]
    fn scaled_min_does_not_tighten_negative_downside_rolls() {
        // A "-72" roll scaled to 90% must not become -65 (stricter than the
        // item itself); it stays at the roll so the item matches its own filter.
        assert_eq!(scaled_min(-72.0, 90), -72.0);
        assert_eq!(scaled_min(-72.0, 100), -72.0);
    }

    #[test]
    fn item_hash_is_whitespace_stable_but_craft_sensitive() {
        let base = "Item Class: Rings\nRarity: Rare\nHonour Spiral\nTopaz Ring\n\
                    --------\n+30% to Lightning Resistance";
        // Whitespace-only noise must NOT change the hash.
        let noisy = "Item Class: Rings\r\nRarity: Rare\nHonour Spiral\nTopaz Ring\n\
                     --------\n+30% to Lightning Resistance   ";
        assert_eq!(item_hash(base), item_hash(noisy));

        // Crafts (quality, socketed rune, added mod) must bust the cache.
        let quality = "Item Class: Rings\nRarity: Rare\nHonour Spiral\nTopaz Ring\n\
                       --------\nQuality: +20%\n--------\n+30% to Lightning Resistance";
        let runed = "Item Class: Rings\nRarity: Rare\nHonour Spiral\nTopaz Ring\n\
                     --------\n+30% to Lightning Resistance\n+10 to Strength (rune)";
        let exalted = "Item Class: Rings\nRarity: Rare\nHonour Spiral\nTopaz Ring\n\
                       --------\n+30% to Lightning Resistance\n+50 to maximum Life";
        assert_ne!(item_hash(base), item_hash(quality));
        assert_ne!(item_hash(base), item_hash(runed));
        assert_ne!(item_hash(base), item_hash(exalted));
    }

    #[test]
    fn tablets_cap_affixes_at_two_per_group() {
        assert_eq!(
            open_affix_slots(&item_with_class("Tablet", "Rare", 2, 2)),
            (0, 0)
        );
        assert_eq!(
            open_affix_slots(&item_with_class("Tablet", "Rare", 1, 2)),
            (1, 0)
        );
        assert_eq!(
            open_affix_slots(&item_with_class("Tablet", "Rare", 1, 1)),
            (1, 1)
        );
        assert_eq!(
            open_affix_slots(&item_with_class("Rings", "Rare", 2, 2)),
            (1, 1)
        );
    }

    #[test]
    fn jewels_cap_affixes_at_two_per_group() {
        assert_eq!(
            open_affix_slots(&item_with_class("Jewels", "Rare", 2, 1)),
            (0, 1)
        );
        assert_eq!(
            open_affix_slots(&item_with_class("Jewels", "Rare", 2, 2)),
            (0, 0)
        );
    }

    #[test]
    fn flasks_have_one_affix_per_group() {
        for class in ["Life Flasks", "Mana Flasks", "Charms"] {
            let open = |prefixes, suffixes| {
                open_affix_slots(&item_with_class(class, "Magic", prefixes, suffixes))
            };
            assert_eq!(open(1, 1), (0, 0), "{class}");
            assert_eq!(open(1, 0), (0, 1), "{class}");
            assert_eq!(open(0, 1), (1, 0), "{class}");
        }
        for class in ["Relics", "Rings"] {
            let item = item_with_class(class, "Magic", 1, 0);
            assert_eq!(open_affix_slots(&item), (0, 0), "{class}");
        }
    }

    #[test]
    fn waystones_use_the_standard_three_per_group_cap() {
        assert_eq!(
            open_affix_slots(&item_with_class("Waystones", "Rare", 2, 2)),
            (1, 1)
        );
        assert_eq!(
            open_affix_slots(&item_with_class("Waystones", "Rare", 3, 3)),
            (0, 0)
        );
    }
}
