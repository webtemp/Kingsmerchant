//! The `trade2/data/stats` and `trade2/data/items` snapshots, and the lookups the query builder needs.

use std::collections::{HashMap, HashSet};

use parser::{Item, ModKind, ModSource, Modifier};
use serde::Deserialize;

use crate::error::Error;
use crate::stat_text::{self, canonical_ggg};
use crate::wording::{Found, Wordings};

#[derive(Debug, Deserialize)]
struct RawDoc<E> {
    result: Vec<RawGroup<E>>,
}

#[derive(Debug, Deserialize)]
struct RawGroup<E> {
    entries: Vec<E>,
}

#[derive(Debug, Deserialize)]
struct RawStat {
    id: String,
    text: String,
    #[serde(rename = "type")]
    stat_type: String,
}

#[derive(Debug, Deserialize)]
struct RawItem {
    #[serde(rename = "type")]
    type_line: String,
    name: Option<String>,
}

/// A resolved stat filter: the GGG id plus the rolled value(s) from the item.
#[derive(Debug, Clone, PartialEq)]
pub struct MappedStat {
    pub id: String,
    pub stat_type: String,
    pub values: Vec<f64>,
    pub template: String,
}

impl MappedStat {
    pub fn filter_value(&self) -> Option<f64> {
        match self.values[..] {
            // The trade site compares the average of such a pair.
            [low, high, ..] if self.template.contains("# to #") => Some(f64::midpoint(low, high)),
            _ => self.values.first().copied(),
        }
    }
}

/// The most lines the trade site has in one stat.
const MAX_WRAP: usize = 4;

/// Stat-id type prefixes whose mods are interchangeable affixes (prefix/suffix
/// rolls), so two of them with the same numeric stat are merged. `implicit`,
/// `enchant`, `rune`, `pseudo` and `sanctum` are deliberately excluded — they
/// are separate from affixes (and shown/handled on their own rows).
const MERGEABLE_TYPES: &[&str] = &["explicit", "crafted", "fractured", "desecrated"];

/// The type segment of a stat id, e.g. `explicit` in `explicit.stat_124859000`.
fn stat_id_type(id: &str) -> &str {
    id.split('.').next().unwrap_or(id)
}

/// The merge key for an affix stat: its numeric `stat_…` suffix, shared by every
/// source type. `None` for non-affix stats, which are never merged.
fn merge_key(stat: &MappedStat) -> Option<&str> {
    MERGEABLE_TYPES
        .contains(&stat_id_type(&stat.id))
        .then(|| stat.id.rsplit('.').next().unwrap_or(&stat.id))
}

/// Collapse affix mods that map to the same underlying stat into one filter,
/// summing their rolls element-wise. First appearance fixes row order; the kept
/// row prefers the plain `explicit` id (the most general on the market) over a
/// `crafted`/`fractured`/… variant so the search matches the widest pool.
fn merge_same_stat(stats: impl Iterator<Item = MappedStat>) -> Vec<MappedStat> {
    let mut out: Vec<MappedStat> = Vec::new();
    for stat in stats {
        let pos =
            merge_key(&stat).and_then(|key| out.iter().position(|e| merge_key(e) == Some(key)));
        let Some(i) = pos else {
            out.push(stat);
            continue;
        };
        let existing = &mut out[i];
        for (idx, v) in stat.values.iter().enumerate() {
            match existing.values.get_mut(idx) {
                Some(slot) => *slot += v,
                None => existing.values.push(*v),
            }
        }
        if stat_id_type(&stat.id) == "explicit" && stat_id_type(&existing.id) != "explicit" {
            existing.id = stat.id;
            existing.stat_type = stat.stat_type;
            existing.template = stat.template;
        }
    }
    out
}

/// The `trade2/data/stats` snapshot, indexed for lookup by affix type + text.
#[derive(Debug, Default)]
pub struct StatDefinitions {
    by_type_text: HashMap<(String, String), String>,
    by_text: HashMap<String, String>,
    ids: HashSet<String>,
    /// Stats the site lists more than once with the same text, by each of their ids.
    twins: HashMap<String, Vec<String>>,
    wordings: Wordings,
}

/// A mod's printed line, or the few it wraps over, with the stat they map to.
#[derive(Debug, Clone, PartialEq)]
pub struct MappedLine {
    pub text: String,
    pub stat: Option<MappedStat>,
}

impl From<Found> for MappedStat {
    fn from(found: Found) -> Self {
        MappedStat {
            id: found.id,
            stat_type: found.stat_type,
            values: found.values,
            template: found.template,
        }
    }
}

impl StatDefinitions {
    pub fn from_json(json: &str) -> Result<Self, Error> {
        let doc: RawDoc<RawStat> =
            serde_json::from_str(json).map_err(|e| Error::decode("data/stats", e))?;
        let mut defs = StatDefinitions::default();
        let mut same_text: HashMap<(&str, String), Vec<&str>> = HashMap::new();
        // Pass 1: index each stat by its exact (canonical) text. First wins.
        for group in &doc.result {
            for stat in &group.entries {
                defs.ids.insert(stat.id.clone());
                let key = canonical_ggg(&stat.text);
                defs.wordings.add(&stat.id, &stat.stat_type, &stat.text);
                if stat.text.contains("-#") {
                    continue;
                }
                let ids = same_text.entry((&stat.stat_type, key.clone())).or_default();
                if !ids.contains(&stat.id.as_str()) {
                    ids.push(&stat.id);
                }
                defs.by_type_text
                    .entry((stat.stat_type.clone(), key.clone()))
                    .or_insert_with(|| stat.id.clone());
                defs.by_text.entry(key).or_insert_with(|| stat.id.clone());
            }
        }
        for ids in same_text.values().filter(|ids| ids.len() > 1) {
            for id in ids {
                let others = ids.iter().filter(|other| *other != id);
                let twins = defs.twins.entry((*id).to_string()).or_default();
                twins.extend(others.map(|other| (*other).to_string()));
            }
        }
        // Pass 2: index a qualifier-stripped alias for stats whose trade text ends
        // in a parenthetical the in-game mod text omits (e.g. "… (Gold Piles)"),
        // so those mods still map to a filter instead of falling through as
        // unsearchable. Only when the stripped form is unambiguous (one id) and
        // never overriding an exact entry from pass 1.
        let mut tt_alias: HashMap<(String, String), HashSet<String>> = HashMap::new();
        let mut t_alias: HashMap<String, HashSet<String>> = HashMap::new();
        for group in &doc.result {
            for stat in &group.entries {
                let canon = canonical_ggg(&stat.text);
                let Some(stripped) = strip_trailing_qualifier(&canon) else {
                    continue;
                };
                tt_alias
                    .entry((stat.stat_type.clone(), stripped.to_string()))
                    .or_default()
                    .insert(stat.id.clone());
                t_alias
                    .entry(stripped.to_string())
                    .or_default()
                    .insert(stat.id.clone());
            }
        }
        for (key, ids) in tt_alias {
            if ids.len() == 1 {
                for id in &ids {
                    defs.wordings.add(id, &key.0, &key.1);
                }
                defs.by_type_text
                    .entry(key)
                    .or_insert_with(|| ids.into_iter().next().expect("len == 1"));
            }
        }
        for (key, ids) in t_alias {
            if ids.len() == 1 {
                defs.by_text
                    .entry(key)
                    .or_insert_with(|| ids.into_iter().next().expect("len == 1"));
            }
        }
        Ok(defs)
    }

    pub fn len(&self) -> usize {
        self.by_type_text.len()
    }

    pub fn lists(&self, id: &str) -> bool {
        self.ids.contains(id)
    }

    /// The other ids of a stat; an item carries only one of them.
    pub fn twins(&self, id: &str) -> &[String] {
        self.twins.get(id).map_or(&[], Vec::as_slice)
    }

    pub fn is_empty(&self) -> bool {
        self.by_type_text.is_empty()
    }

    /// Map all of an item's modifiers to GGG stat filters, choosing local-vs-global per stat.
    ///
    /// Affix mods that resolve to the *same* underlying stat — differing only by
    /// their `explicit`/`crafted`/`fractured`/… source prefix (e.g. a crafted and
    /// a hybrid "#% increased Evasion Rating") — are one stat to a buyer, so they
    /// collapse into a single filter with the rolls summed. See `merge_same_stat`.
    pub fn map_item(&self, item: &Item) -> Vec<MappedStat> {
        let ctx = LocalContext::for_item(item);
        let mapped = item
            .modifiers
            .iter()
            .flat_map(|m| self.map_modifier(m, ctx));
        merge_same_stat(mapped)
    }

    /// Resolve one [`Modifier`]'s stat lines to GGG stat filters; unmappable lines skipped.
    pub fn map_modifier(&self, modifier: &Modifier, ctx: LocalContext) -> Vec<MappedStat> {
        self.map_lines(modifier, ctx)
            .into_iter()
            .filter_map(|line| line.stat)
            .collect()
    }

    /// Each printed line of a [`Modifier`] with its stat, joining lines the trade site lists as one.
    pub fn map_lines(&self, modifier: &Modifier, ctx: LocalContext) -> Vec<MappedLine> {
        let types = preferred_types(&modifier.kind, modifier.source.as_ref());
        let mut out = Vec::new();
        let mut rest = modifier.stats.as_slice();
        while let [line, ..] = rest {
            let wrapped = (2..=rest.len().min(MAX_WRAP)).rev().find_map(|n| {
                let found = self.wordings.find_wrapped(&types, &rest[..n])?;
                Some((n, MappedStat::from(found)))
            });
            let (taken, stat) = if let Some((n, stat)) = wrapped {
                (n, Some(stat))
            } else {
                let qualified = ctx
                    .qualifier
                    .and_then(|q| self.wordings.find(&types, &format!("{line} ({q})")));
                let plain = || {
                    let local = ctx.prefer_local(line);
                    self.map_stat_line(&modifier.kind, modifier.source.as_ref(), line, local)
                };
                (1, qualified.map(MappedStat::from).or_else(plain))
            };
            out.push(MappedLine {
                text: rest[..taken].join(" "),
                stat,
            });
            rest = &rest[taken..];
        }
        out
    }

    /// Resolve a single stat line; when `prefer_local`, the `(Local)` variant is tried first.
    pub fn map_stat_line(
        &self,
        kind: &ModKind,
        source: Option<&ModSource>,
        line: &str,
        prefer_local: bool,
    ) -> Option<MappedStat> {
        let types = preferred_types(kind, source);
        for cand in stat_text::candidates(line) {
            if prefer_local {
                let local = format!("{} (Local)", cand.template);
                if let Some(mapped) = self.lookup(&types, &local, &cand.values) {
                    return Some(mapped);
                }
            }
            if let Some(mapped) = self.lookup(&types, &cand.template, &cand.values) {
                return Some(mapped);
            }
            // Some count mods only expose a singular "an additional X" presence filter.
            let fewer = cand.values.iter().any(|v| *v < 0.0);
            let singular = singular_additional_variant(&cand.template).filter(|_| !fewer);
            if let Some(singular) = singular {
                if let Some(mapped) = self.lookup(&types, &singular, &[]) {
                    return Some(mapped);
                }
            }
        }
        self.wordings.find(&types, line).map(MappedStat::from)
    }

    /// Explicit (prefix/suffix) stat lines on `item` that matched no trade filter, de-duplicated.
    pub fn unmapped_explicit_lines(&self, item: &Item) -> Vec<String> {
        let ctx = LocalContext::for_item(item);
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for m in item
            .modifiers
            .iter()
            .filter(|m| m.kind != ModKind::Implicit)
        {
            for line in self.map_lines(m, ctx) {
                let unmapped = line.stat.is_none() && !is_unrevealed_placeholder(&line.text);
                if unmapped && seen.insert(line.text.clone()) {
                    out.push(line.text);
                }
            }
        }
        out
    }

    /// Map a `Grants Skill: Level N <Skill>` property to its `skill.*` id, with level as the value.
    pub fn map_granted_skill(&self, value: &str) -> Option<MappedStat> {
        let rest = value.trim().strip_prefix("Level ")?;
        let (level, skill) = rest.split_once(' ')?;
        let level: f64 = level.trim().parse().ok()?;
        let template = format!("Grants Skill: Level # {}", skill.trim());
        let id = self
            .by_text
            .get(&stat_text::canonical_ggg(&template))?
            .clone();
        Some(MappedStat {
            id,
            stat_type: "skill".to_string(),
            values: vec![level],
            template,
        })
    }

    fn lookup(&self, types: &[&str], template: &str, values: &[f64]) -> Option<MappedStat> {
        for ty in types {
            if let Some(id) = self
                .by_type_text
                .get(&(ty.to_string(), template.to_string()))
            {
                return Some(MappedStat {
                    id: id.clone(),
                    stat_type: ty.to_string(),
                    values: values.to_vec(),
                    template: template.to_string(),
                });
            }
        }
        if let Some(id) = self.by_text.get(template) {
            let stat_type = id.split('.').next().unwrap_or("explicit").to_string();
            return Some(MappedStat {
                id: id.clone(),
                stat_type,
                values: values.to_vec(),
                template: template.to_string(),
            });
        }
        None
    }
}

/// Item context for choosing local-vs-global stat variants.
#[derive(Debug, Clone, Copy, Default)]
pub struct LocalContext {
    is_weapon: bool,
    is_armour_piece: bool,
    /// What the site puts in brackets after stats of this kind of item.
    qualifier: Option<&'static str>,
}

impl LocalContext {
    pub fn for_item(item: &Item) -> Self {
        let qualifier = match item.item_class.as_str() {
            "Charms" => Some("Charm"),
            "Life Flasks" | "Mana Flasks" => Some("Flask"),
            _ => None,
        };
        match crate::query::category_for(&item.item_class) {
            Some(c) => LocalContext {
                qualifier,
                is_weapon: c.starts_with("weapon."),
                is_armour_piece: c.starts_with("armour.") && c != "armour.quiver",
            },
            None => LocalContext {
                qualifier,
                ..LocalContext::default()
            },
        }
    }

    fn prefer_local(self, line: &str) -> bool {
        if is_defence_stat(line) {
            self.is_armour_piece
        } else {
            self.is_weapon
        }
    }
}

/// If a stat's trade text ends in a parenthetical qualifier that the in-game mod
/// text omits (e.g. `"#% increased Gold found in Map (Gold Piles)"`), return the
/// text without it so the mod can still be matched. `(Local)` is left alone — it
/// is matched the other way, by appending it to the item's template.
fn strip_trailing_qualifier(text: &str) -> Option<&str> {
    let trimmed = text.trim_end();
    let inner_end = trimmed.strip_suffix(')')?.len();
    let open = trimmed.rfind(" (")?;
    let qualifier = &trimmed[open + 2..inner_end];
    if qualifier.is_empty() || qualifier.contains('(') || qualifier.eq_ignore_ascii_case("Local") {
        return None;
    }
    let stripped = trimmed[..open].trim_end();
    (!stripped.is_empty()).then_some(stripped)
}

fn is_defence_stat(line: &str) -> bool {
    line.contains("Armour")
        || line.contains("Evasion Rating")
        || line.contains("Energy Shield")
        || line.contains("Block")
        || line.contains("Ward")
}

/// Placeholder stat lines POE2 prints for an unrevealed desecrated affix.
const UNREVEALED_PREFIX_LINE: &str = "Desecrated Prefix";
const UNREVEALED_SUFFIX_LINE: &str = "Desecrated Suffix";

pub fn is_unrevealed_placeholder(line: &str) -> bool {
    line == UNREVEALED_PREFIX_LINE || line == UNREVEALED_SUFFIX_LINE
}

/// Count an item's unrevealed desecrated modifiers as `(prefixes, suffixes)`.
pub fn unrevealed_affix_counts(item: &Item) -> (usize, usize) {
    let mut prefixes = 0;
    let mut suffixes = 0;
    for m in &item.modifiers {
        if m.stats.iter().any(|s| s == UNREVEALED_PREFIX_LINE) {
            prefixes += 1;
        } else if m.stats.iter().any(|s| s == UNREVEALED_SUFFIX_LINE) {
            suffixes += 1;
        }
    }
    (prefixes, suffixes)
}

fn source_type(source: ModSource) -> &'static str {
    match source {
        ModSource::Fractured => "fractured",
        ModSource::Crafted => "crafted",
        ModSource::Desecrated => "desecrated",
    }
}

/// The id that finds an explicit stat only on mods of one source.
pub fn source_only_id(id: &str, source: ModSource) -> Option<String> {
    let stat = id.strip_prefix("explicit.")?;
    Some(format!("{}.{stat}", source_type(source)))
}

/// The GGG stat-id prefixes to try for a parsed affix, the one to search first.
fn preferred_types(kind: &ModKind, source: Option<&ModSource>) -> Vec<&'static str> {
    match source {
        // The site's explicit filter finds these too; their own ids find nothing else.
        Some(source) => vec!["explicit", source_type(*source)],
        None => match kind {
            ModKind::Implicit => vec!["implicit", "explicit"],
            ModKind::Prefix | ModKind::Suffix | ModKind::Unique | ModKind::Other(_) => {
                vec!["explicit", "implicit"]
            }
        },
    }
}

/// Words that start a trailing clause after the counted noun phrase, so the
/// noun being singularised stops before them (e.g. `… waves of Hiveborn …`).
const TRAILING_CLAUSE_WORDS: &[&str] = &[
    "to", "of", "when", "after", "for", "from", "in", "with", "per", "around", "near", "while",
    "during", "that", "which",
];

/// Turn a `"… # additional <plural> [trailing]"` count template into the singular
/// `"… an additional <singular> [trailing]"` form GGG exposes as a presence filter.
fn singular_additional_variant(template: &str) -> Option<String> {
    let idx = template.find("# additional ")?;
    let head = &template[..idx];
    let rest = &template[idx + "# additional ".len()..];
    if rest.is_empty() {
        return None;
    }
    // The counted noun phrase runs up to any trailing clause ("… waves of …").
    let words: Vec<&str> = rest.split(' ').collect();
    let split = words
        .iter()
        .position(|w| TRAILING_CLAUSE_WORDS.contains(&w.to_ascii_lowercase().as_str()))
        .unwrap_or(words.len());
    if split == 0 {
        return None;
    }
    let noun_phrase = singularize_last_word(&words[..split].join(" "));
    let trailing = words[split..].join(" ");
    let mut out = format!("{head}an additional {noun_phrase}");
    if !trailing.is_empty() {
        out.push(' ');
        out.push_str(&trailing);
    }
    Some(out)
}

/// Singularise the last whitespace-separated word of `s` with simple English rules.
fn singularize_last_word(s: &str) -> String {
    let (head, last) = match s.rsplit_once(' ') {
        Some((h, l)) => (Some(h), l),
        None => (None, s),
    };
    let singular = if let Some(stem) = last.strip_suffix("ies") {
        format!("{stem}y")
    } else if last.ends_with("ses")
        || last.ends_with("xes")
        || last.ends_with("zes")
        || last.ends_with("ches")
        || last.ends_with("shes")
    {
        last[..last.len() - 2].to_string()
    } else if let Some(stem) = last.strip_suffix('s') {
        stem.to_string()
    } else {
        last.to_string()
    };
    match head {
        Some(h) => format!("{h} {singular}"),
        None => singular,
    }
}

/// The `trade2/data/items` snapshot: base types and unique → base lookups.
#[derive(Debug, Default)]
pub struct ItemDefinitions {
    bases: Vec<String>,
    unique_base: HashMap<String, String>,
    uniques_on: HashMap<String, Vec<String>>,
}

impl ItemDefinitions {
    pub fn from_json(json: &str) -> Result<Self, Error> {
        let doc: RawDoc<RawItem> =
            serde_json::from_str(json).map_err(|e| Error::decode("data/items", e))?;
        let mut bases: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        let mut unique_base = HashMap::new();
        let mut uniques_on: HashMap<String, Vec<String>> = HashMap::new();
        for group in doc.result {
            for item in group.entries {
                match item.name {
                    Some(name) => {
                        let names = uniques_on.entry(item.type_line.clone()).or_default();
                        if name != "INCOMPLETE" && !names.contains(&name) {
                            names.push(name.clone());
                        }
                        unique_base.entry(name).or_insert(item.type_line);
                    }
                    None => {
                        if seen.insert(item.type_line.clone()) {
                            bases.push(item.type_line);
                        }
                    }
                }
            }
        }
        bases.sort_by(|a, b| {
            word_count(b)
                .cmp(&word_count(a))
                .then_with(|| b.len().cmp(&a.len()))
        });
        Ok(ItemDefinitions {
            bases,
            unique_base,
            uniques_on,
        })
    }

    pub fn base_count(&self) -> usize {
        self.bases.len()
    }

    /// The base type of a unique by its rolled name.
    pub fn unique_base(&self, name: &str) -> Option<&str> {
        self.unique_base.get(name).map(String::as_str)
    }

    pub fn uniques_on(&self, base: &str) -> &[String] {
        self.uniques_on.get(base).map_or(&[], Vec::as_slice)
    }

    /// Resolve a raw base-type line to a base the trade API recognises.
    pub fn resolve_base(&self, raw: &str) -> Option<String> {
        if self.bases.iter().any(|b| b == raw) {
            return Some(raw.to_string());
        }
        self.split_magic_base(raw)
    }

    /// Split a magic item's fused name into its base type, preferring the run just before " of ".
    pub fn split_magic_base(&self, magic_name: &str) -> Option<String> {
        let words: Vec<&str> = magic_name.split_whitespace().collect();
        let head = words.split(|w| *w == "of").next().unwrap_or_default();
        let mut contained = self.bases.iter().filter(|b| contains_word_run(&words, b));
        (0..head.len())
            .map(|from| head[from..].join(" "))
            .find(|run| self.bases.contains(run))
            .or_else(|| contained.next().cloned())
    }
}

fn word_count(s: &str) -> usize {
    s.split_whitespace().count()
}

fn contains_word_run(words: &[&str], base: &str) -> bool {
    let base_words: Vec<&str> = base.split_whitespace().collect();
    if base_words.is_empty() || base_words.len() > words.len() {
        return false;
    }
    words
        .windows(base_words.len())
        .any(|w| w == base_words.as_slice())
}

#[cfg(test)]
mod tests {
    use super::{
        is_unrevealed_placeholder, singular_additional_variant, singularize_last_word,
        unrevealed_affix_counts,
    };

    #[test]
    fn counts_unrevealed_desecrated_affixes() {
        let text = "Item Class: Jewels\nRarity: Unique\nHeart of the Well\nDiamond\n--------\n\
             Item Level: 82\n--------\n\
             { Prefix Modifier \"\" }\nDesecrated Prefix\n\
             { Prefix Modifier \"\" }\nDesecrated Prefix\n\
             { Suffix Modifier \"\" }\nDesecrated Suffix\n\
             { Suffix Modifier \"\" }\nDesecrated Suffix\n";
        let item = parser::parse_item(text).expect("fixture parses");
        assert_eq!(unrevealed_affix_counts(&item), (2, 2));
        assert!(is_unrevealed_placeholder("Desecrated Prefix"));
        assert!(is_unrevealed_placeholder("Desecrated Suffix"));
        assert!(!is_unrevealed_placeholder("#% to Fire Resistance"));
    }

    #[test]
    fn singularises_trade_count_nouns() {
        assert_eq!(singularize_last_word("Rare Chests"), "Rare Chest");
        assert_eq!(singularize_last_word("Strongboxes"), "Strongbox");
        assert_eq!(singularize_last_word("Abysses"), "Abyss");
        assert_eq!(
            singularize_last_word("additional Abysses"),
            "additional Abyss"
        );
        assert_eq!(singularize_last_word("Shrine"), "Shrine");
    }

    #[test]
    fn builds_singular_additional_variant() {
        assert_eq!(
            singular_additional_variant("Map contains # additional Rare Chests").as_deref(),
            Some("Map contains an additional Rare Chest")
        );
        assert_eq!(
            singular_additional_variant("Map contains # additional Strongboxes").as_deref(),
            Some("Map contains an additional Strongbox")
        );
        assert_eq!(
            singular_additional_variant("#% increased Magic Monsters"),
            None
        );
    }

    #[test]
    fn singular_variant_keeps_trailing_clause() {
        // Breach-tablet count mods: noun is singularised, trailing clause kept.
        assert_eq!(
            singular_additional_variant(
                "Unstable Breaches in Map take # additional seconds to collapse after timer is filled"
            )
            .as_deref(),
            Some(
                "Unstable Breaches in Map take an additional second to collapse after timer is filled"
            )
        );
        assert_eq!(
            singular_additional_variant(
                "Breach Hives in Map have # additional waves of Hiveborn Monsters"
            )
            .as_deref(),
            Some("Breach Hives in Map have an additional wave of Hiveborn Monsters")
        );
        assert_eq!(
            singular_additional_variant(
                "Unstable Breaches in Map spawn # additional Rare Monsters when Stabilised"
            )
            .as_deref(),
            Some("Unstable Breaches in Map spawn an additional Rare Monster when Stabilised")
        );
    }
}
