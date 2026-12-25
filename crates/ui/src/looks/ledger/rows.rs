//! What this design keeps between frames: the sheet on top and the rows as first filled in.

use parser::{Item, ModKind, ModSource, Modifier};
use trade_api::{LocalContext, StatDefinitions};

use super::Screens;
use crate::model::{fmt_amount, StatFilterRow};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Sheet {
    #[default]
    Listings,
    Mods,
    More,
    Item,
}

#[derive(Default)]
pub(crate) struct State {
    pub(super) sheet: Sheet,
    // The colour open in Settings, as HSV so its hue survives greys.
    pub(super) swatch: Option<(usize, [f32; 3])>,
    pub(super) printed: Option<Printed>,
}

impl State {
    pub(crate) fn next_item(&mut self) {
        self.sheet = Sheet::default();
        self.printed = None;
    }
}

#[derive(Default)]
pub(super) struct Printed {
    pub(super) origins: Vec<ModOrigin>,
    pub(super) mods: Vec<String>,
    pub(super) stats: Vec<String>,
    pub(super) ilvl: String,
    pub(super) quality: String,
    pub(super) waystone: String,
}

impl Screens<'_> {
    pub(super) fn print_rows(&mut self) {
        let Some(item) = &self.app.item else { return };
        let fits = |p: &Printed| {
            p.mods.len() == self.app.filters.len() && p.stats.len() == self.app.equipment.len()
        };
        if self.app.looks.ledger.printed.as_ref().is_some_and(fits) {
            return;
        }
        self.app.looks.ledger.printed = Some(Printed {
            origins: origins(self.app.client.stats(), item, &self.app.filters),
            mods: self.app.filters.iter().map(|f| f.min.clone()).collect(),
            stats: self.app.equipment.iter().map(|e| e.min.clone()).collect(),
            ilvl: self.app.ilvl_filter.min.clone(),
            quality: self.app.quality_filter.min.clone(),
            waystone: self.app.waystone_filter.min.clone(),
        });
    }
}

fn origins(stats: &StatDefinitions, item: &Item, rows: &[StatFilterRow]) -> Vec<ModOrigin> {
    let sources = mod_sources(stats, item);
    let mapped = stats.map_item(item);
    rows.iter()
        .map(|row| {
            let from: Vec<(&Modifier, &str)> = sources
                .iter()
                .filter(|(id, ..)| affix_key(id) == affix_key(&row.id))
                .map(|(_, m, line)| (*m, *line))
                .collect();
            if let Some(m) = mapped.iter().find(|m| m.id == row.id) {
                return ModOrigin::of(&m.template, &m.values, &from);
            }
            let rolled: Vec<f64> = row.min.parse().into_iter().collect();
            ModOrigin::plain(fill_template(row.label.trim_start_matches("# "), &rolled))
        })
        .collect()
}

fn affix_key(id: &str) -> (bool, &str) {
    match id.split_once('.') {
        Some(("explicit" | "crafted" | "fractured" | "desecrated", stat)) => (true, stat),
        _ => (false, id),
    }
}

fn mod_sources<'a>(
    stats: &StatDefinitions,
    item: &'a Item,
) -> Vec<(String, &'a Modifier, &'a str)> {
    let local = LocalContext::for_item(item);
    item.modifiers
        .iter()
        .flat_map(|m| m.stats.iter().map(move |line| (m, line)))
        .filter_map(|(m, line)| {
            let single = Modifier {
                stats: vec![line.clone()],
                ..m.clone()
            };
            let mapped = stats.map_modifier(&single, local).pop()?;
            Some((mapped.id, m, line.as_str()))
        })
        .collect()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ModOrigin {
    pub(super) line: String,
    pub(super) source: Option<ModSource>,
    pub(super) tier: Option<u32>,
    pub(super) detail: String,
}

impl ModOrigin {
    pub(super) fn plain(line: impl Into<String>) -> Self {
        ModOrigin {
            line: line.into(),
            ..Default::default()
        }
    }

    pub(super) fn of(template: &str, values: &[f64], from: &[(&Modifier, &str)]) -> Self {
        let line = match from {
            [(_, line)] => without_ranges(line),
            _ => fill_template(template, values),
        };
        let source = from.first().and_then(|(m, _)| m.source);
        ModOrigin {
            line,
            source: source.filter(|s| from.iter().all(|(m, _)| m.source == Some(*s))),
            tier: from.iter().find_map(|(m, _)| m.tier),
            detail: from
                .iter()
                .map(|(m, line)| format!("{}\n{line}", affix_title(m)))
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }
}

pub(super) fn affix_title(m: &Modifier) -> String {
    let mut title = match &m.kind {
        ModKind::Implicit => "Implicit".to_string(),
        ModKind::Prefix => "Prefix".to_string(),
        ModKind::Suffix => "Suffix".to_string(),
        ModKind::Unique => "Unique".to_string(),
        ModKind::Other(s) => s.clone(),
    };
    if let Some(name) = &m.name {
        title.push(' ');
        title.push_str(name);
    }
    if let Some(tier) = m.tier {
        title.push_str(" T");
        title.push_str(&tier.to_string());
    }
    title
}

fn fill_template(template: &str, values: &[f64]) -> String {
    let mut parts = template.split('#');
    let mut out = parts.next().unwrap_or_default().to_string();
    for (i, part) in parts.enumerate() {
        match values.get(i) {
            Some(v) => out.push_str(&fmt_amount(*v)),
            None => out.push('#'),
        }
        out.push_str(part);
    }
    out
}

pub(super) fn without_ranges(line: &str) -> String {
    let line = line.split(" \u{2014} Unscalable").next().unwrap_or(line);
    let mut out = String::with_capacity(line.len());
    let mut depth = 0_u32;
    for c in line.chars() {
        let glued = out.chars().last().is_some_and(char::is_alphanumeric);
        match c {
            '(' if depth > 0 || glued => depth += 1,
            ')' if depth > 0 => depth -= 1,
            _ if depth > 0 => {}
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolled_lines_lose_their_ranges_only() {
        assert_eq!(
            without_ranges("Adds 22(21-24) to 36(32-37) Cold damage to Attacks"),
            "Adds 22 to 36 Cold damage to Attacks"
        );
        assert_eq!(
            without_ranges("60% increased effect of Socketed Augment Items — Unscalable Value"),
            "60% increased effect of Socketed Augment Items"
        );
        assert_eq!(
            without_ranges("Gold found (Gold Piles)"),
            "Gold found (Gold Piles)"
        );
    }

    #[test]
    fn a_merged_row_shows_the_sum_and_names_every_affix() {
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
        assert_eq!(merged.line, "42% to Cold Resistance");
        assert_eq!(merged.source, None);
        assert!(merged.detail.contains("of Ice") && merged.detail.contains("of Frost"));

        let single = ModOrigin::of("#% to Cold Resistance", &[30.0], &from[..1]);
        assert_eq!(single.line, "+30% to Cold Resistance");
        assert_eq!(single.source, Some(ModSource::Fractured));
        assert_eq!(single.tier, Some(2));
    }
}
