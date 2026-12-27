use std::collections::HashMap;
use std::sync::Arc;

use parser::{Item, ModKind, ModSource, Modifier};
use trade_api::{LocalContext, MappedStat, StatDefinitions};

use super::Screens;
use crate::model::{fmt_amount, StatFilterRow};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ModOrigin {
    pub(super) line: String,
    pub(super) source: Option<ModSource>,
    pub(super) rank: Option<String>,
    pub(super) detail: String,
}

impl ModOrigin {
    pub(super) fn plain(line: impl Into<String>) -> Self {
        ModOrigin {
            line: line.into(),
            ..Self::default()
        }
    }

    pub(super) fn of(template: &str, values: &[f64], from: &[(&Modifier, &str)]) -> Self {
        let line = match from {
            [] => fill_template(template, values),
            [(_, line)] => without_roll_ranges(line),
            [(_, first), ..] => {
                let sign = if first.starts_with('+') { "+" } else { "" };
                format!("{sign}{}", fill_template(template, values))
            }
        };
        let shared = |pick: fn(&Modifier) -> Option<ModSource>| {
            let first = pick(from.first()?.0)?;
            from.iter()
                .all(|(m, _)| pick(m) == Some(first))
                .then_some(first)
        };
        let detail: Vec<String> = from
            .iter()
            .map(|(m, raw)| format!("{}\n{raw}", mod_title(m)))
            .collect();
        ModOrigin {
            line,
            source: shared(|m| m.source),
            rank: match from {
                [(m, _)] => mod_rank(m),
                _ => None,
            },
            detail: detail.join("\n"),
        }
    }
}

pub(super) fn mod_rank(m: &Modifier) -> Option<String> {
    let slot = match m.kind {
        ModKind::Prefix => 'P',
        ModKind::Suffix => 'S',
        _ => return None,
    };
    Some(
        m.tier
            .map_or_else(|| slot.to_string(), |t| format!("{slot}{t}")),
    )
}

pub(super) fn mod_title(m: &Modifier) -> String {
    let kind = match &m.kind {
        ModKind::Implicit => "Implicit",
        ModKind::Prefix => "Prefix",
        ModKind::Suffix => "Suffix",
        ModKind::Unique => "Unique",
        ModKind::Other(s) => s.as_str(),
    };
    let source = match m.source {
        Some(ModSource::Fractured) => "Fractured ",
        Some(ModSource::Crafted) => "Crafted ",
        Some(ModSource::Desecrated) => "Desecrated ",
        None => "",
    };
    let name = m
        .name
        .as_ref()
        .map_or_else(String::new, |n| format!(" \"{n}\""));
    let tier = m.tier.map_or_else(String::new, |t| format!(", tier {t}"));
    format!("{source}{kind}{name}{tier}")
}

pub(super) fn capitalised(s: &str) -> String {
    let mut chars = s.chars();
    chars
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

fn fill_template(template: &str, values: &[f64]) -> String {
    let mut parts = template.split('#');
    let mut out = parts.next().unwrap_or_default().to_string();
    let mut values = values.iter();
    for part in parts {
        match values.next() {
            Some(v) => out.push_str(&fmt_amount(*v)),
            None => out.push('#'),
        }
        out.push_str(part);
    }
    out
}

pub(super) fn without_roll_ranges(line: &str) -> String {
    let line = line.split(" \u{2014} Unscalable").next().unwrap_or(line);
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('(') {
        let (head, tail) = rest.split_at(open);
        out.push_str(head);
        let glued = head.ends_with(|c: char| c.is_alphanumeric());
        match tail.find(')') {
            Some(close) if glued => rest = &tail[close + 1..],
            _ => {
                out.push('(');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

type Origins = HashMap<String, ModOrigin>;
type Key = (Option<u64>, u64);

impl Screens<'_> {
    pub(super) fn origins(&self, ctx: &egui::Context) -> Arc<Origins> {
        let id = egui::Id::new("mod-origins");
        let key = (self.app.last_query_hash, self.app.craft.version());
        if let Some((have, origins)) = ctx.data(|d| d.get_temp::<(Key, Arc<Origins>)>(id)) {
            if have == key {
                return origins;
            }
        }
        let item = self.app.imagined_item();
        let origins = Arc::new(item.map_or_else(Origins::new, |item| {
            trace_mods(self.app.client.stats(), &item)
        }));
        ctx.data_mut(|d| d.insert_temp(id, (key, Arc::clone(&origins))));
        origins
    }
}

pub(super) fn untraced(row: &StatFilterRow) -> ModOrigin {
    ModOrigin::plain(capitalised(row.label.trim_start_matches("# ")))
}

fn trace_mods(stats: &StatDefinitions, item: &Item) -> Origins {
    let sources = mod_sources(stats, item);
    let mut out: Origins = stats
        .map_item(item)
        .into_iter()
        .map(|mapped| {
            let origin = origin_of(&mapped, &sources);
            (mapped.id, origin)
        })
        .collect();
    for prop in item.properties.iter().filter(|p| p.name == "Grants Skill") {
        if let Some(mapped) = stats.map_granted_skill(&prop.value) {
            let line = format!("Grants {}", prop.value);
            out.insert(mapped.id, ModOrigin::plain(line));
        }
    }
    out
}

struct ModLine<'a> {
    id: String,
    modifier: &'a Modifier,
    text: &'a str,
}

fn mod_sources<'a>(stats: &StatDefinitions, item: &'a Item) -> Vec<ModLine<'a>> {
    let ctx = LocalContext::for_item(item);
    let mut out = Vec::new();
    for modifier in &item.modifiers {
        for text in &modifier.stats {
            let alone = Modifier {
                stats: vec![text.clone()],
                ..modifier.clone()
            };
            if let Some(mapped) = stats.map_modifier(&alone, ctx).pop() {
                out.push(ModLine {
                    id: mapped.id,
                    modifier,
                    text,
                });
            }
        }
    }
    out
}

// Merged affixes keep one mod's id, so match across the affix id types.
fn affix_stat(id: &str) -> Option<&str> {
    let (kind, stat) = id.split_once('.')?;
    matches!(kind, "explicit" | "crafted" | "fractured" | "desecrated").then_some(stat)
}

fn origin_of(mapped: &MappedStat, sources: &[ModLine]) -> ModOrigin {
    let wanted = affix_stat(&mapped.id);
    let from: Vec<(&Modifier, &str)> = sources
        .iter()
        .filter(|s| s.id == mapped.id || (wanted.is_some() && affix_stat(&s.id) == wanted))
        .map(|s| (s.modifier, s.text))
        .collect();
    ModOrigin::of(&mapped.template, &mapped.values, &from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roll_ranges_are_dropped_and_real_parentheses_kept() {
        for (raw, shown) in [
            (
                "Adds 22(21-24) to 36(32-37) Cold damage to Attacks",
                "Adds 22 to 36 Cold damage to Attacks",
            ),
            (
                "+3(4) to Level of all Minion Skills",
                "+3 to Level of all Minion Skills",
            ),
            (
                "Legacy of Diamond(Amethyst-Topaz) \u{2014} Unscalable Value",
                "Legacy of Diamond",
            ),
            ("Gold found (Gold Piles)", "Gold found (Gold Piles)"),
            ("broken (never closed", "broken (never closed"),
        ] {
            assert_eq!(without_roll_ranges(raw), shown);
        }
    }

    #[test]
    fn a_merged_row_sums_the_rolls_and_lists_every_mod() {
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
        assert_eq!((merged.source, merged.rank), (None, None));
        assert!(merged.detail.contains("of Ice") && merged.detail.contains("of Frost"));

        let single = ModOrigin::of("#% to Cold Resistance", &[30.0], &from[..1]);
        assert_eq!(single.line, "+30% to Cold Resistance");
        assert_eq!(single.source, Some(ModSource::Fractured));
        assert_eq!(single.rank.as_deref(), Some("S2"));
    }
}
