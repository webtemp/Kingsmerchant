use std::collections::HashMap;
use std::fmt::Write as _;

use parser::{Item, ModKind, ModSource, Modifier};
use trade_api::{LocalContext, MappedStat, StatDefinitions};

use crate::model::{build_equipment_rows, fmt_amount, StatFilterRow};

use super::figures::bound_of;

#[derive(Default)]
pub(super) struct Rolled {
    pub(super) text: String,
    pub(super) roll: Option<f64>,
    pub(super) range: Option<(f64, f64)>,
    pub(super) source: Option<ModSource>,
    pub(super) origin: String,
}

#[derive(Default)]
pub(super) struct Rolls {
    stats: HashMap<String, Rolled>,
    gear: HashMap<String, f64>,
}

impl Rolls {
    pub(super) fn read(item: &Item, defs: &StatDefinitions, rows: &[StatFilterRow]) -> Rolls {
        let lines = ItemLines::new(item, defs);
        let mut stats = HashMap::new();
        for mapped in defs.map_item(item) {
            let rolled = lines.behind(&mapped);
            stats.entry(mapped.id).or_insert(rolled);
        }
        let skills = item.properties.iter().filter(|p| p.name == "Grants Skill");
        for mapped in skills.filter_map(|p| defs.map_granted_skill(&p.value)) {
            let rolled = Rolled {
                text: fill_template(&mapped.template, &mapped.values),
                roll: mapped.filter_value(),
                ..Rolled::default()
            };
            stats.entry(mapped.id).or_insert(rolled);
        }
        for row in rows {
            stats.entry(row.id.clone()).or_insert_with(|| Rolled {
                text: sentence(row.label.trim_start_matches("# ")),
                roll: bound_of(&row.min),
                ..Rolled::default()
            });
        }
        let gear = build_equipment_rows(item, 100, false)
            .into_iter()
            .filter_map(|row| Some((row.label, bound_of(&row.min)?)))
            .collect();
        Rolls { stats, gear }
    }

    pub(super) fn stat(&self, id: &str) -> Option<&Rolled> {
        self.stats.get(id)
    }

    pub(super) fn gear(&self, label: &str) -> Option<f64> {
        self.gear.get(label).copied()
    }
}

fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

struct ItemLines<'a>(Vec<(&'a Modifier, String, MappedStat)>);

impl<'a> ItemLines<'a> {
    fn new(item: &'a Item, stats: &StatDefinitions) -> Self {
        let local = LocalContext::for_item(item);
        let lines = item.modifiers.iter().flat_map(|m| {
            let lines = stats.map_lines(m, local).into_iter();
            lines.filter_map(move |line| Some((m, line.text, line.stat?)))
        });
        ItemLines(lines.collect())
    }

    fn behind(&self, row: &MappedStat) -> Rolled {
        let found: Vec<_> = self.0.iter().filter(|l| same_stat(&l.2, row)).collect();
        let text = match found[..] {
            [(_, line, _)] => plain_line(line),
            _ => fill_template(&row.template, &row.values),
        };
        let range = found
            .iter()
            .map(|(_, line, _)| roll_range(line))
            .try_fold((0.0, 0.0), |sum, r| r.map(|r| (sum.0 + r.0, sum.1 + r.1)))
            .filter(|_| !found.is_empty())
            .map(|(lo, hi)| match row.filter_value() {
                Some(v) if v < 0.0 && lo > 0.0 => (-hi, -lo),
                _ => (lo, hi),
            });
        let source = match found[..] {
            [(m, ..)] => m.source,
            _ => None,
        };
        let origin: Vec<String> = found.iter().map(|(m, line, _)| origin(m, line)).collect();
        Rolled {
            text,
            roll: row.filter_value(),
            range,
            source,
            origin: origin.join("\n"),
        }
    }
}

fn same_stat(source: &MappedStat, row: &MappedStat) -> bool {
    let affix = |m: &MappedStat| !matches!(m.stat_type.as_str(), "implicit" | "enchant" | "rune");
    let key = |m: &MappedStat| m.id.rsplit('.').next().map(str::to_string);
    affix(source) == affix(row) && key(source) == key(row)
}

fn origin(m: &Modifier, line: &str) -> String {
    let slot = match &m.kind {
        ModKind::Implicit => "Implicit",
        ModKind::Prefix => "Prefix",
        ModKind::Suffix => "Suffix",
        ModKind::Unique => "Unique",
        ModKind::Other(s) => s.as_str(),
    };
    let mut out = match m.source {
        Some(ModSource::Desecrated) => format!("Desecrated {}", slot.to_lowercase()),
        Some(ModSource::Fractured) => format!("Fractured {}", slot.to_lowercase()),
        Some(ModSource::Crafted) => format!("Crafted {}", slot.to_lowercase()),
        None => slot.to_string(),
    };
    if let Some(name) = &m.name {
        let _ = write!(out, " \u{201c}{name}\u{201d}");
    }
    if let Some(tier) = m.tier {
        let _ = write!(out, ", tier {tier}");
    }
    if let Some((lo, hi)) = roll_range(line) {
        let _ = write!(out, ", rolls {} to {}", fmt_amount(lo), fmt_amount(hi));
    }
    out
}

fn range_spans(line: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut from = 0;
    while let Some(open) = line[from..].find('(').map(|i| i + from) {
        let Some(close) = line[open..].find(')').map(|i| i + open) else {
            break;
        };
        if line[..open].ends_with(|c: char| c.is_ascii_digit()) {
            spans.push((open, close + 1));
        }
        from = close + 1;
    }
    spans
}

pub(super) fn plain_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut at = 0;
    for (open, close) in range_spans(line) {
        out.push_str(&line[at..open]);
        at = close;
    }
    out.push_str(&line[at..]);
    let cut = ["\u{2014}", "\u{2013}", "-"].iter().find_map(|dash| {
        let i = out.rfind(dash)?;
        let note = out[i + dash.len()..].trim();
        note.eq_ignore_ascii_case("unscalable value").then_some(i)
    });
    if let Some(i) = cut {
        out.truncate(i);
    }
    out.trim_end().to_string()
}

fn roll_range(line: &str) -> Option<(f64, f64)> {
    let mut spans = range_spans(line).into_iter();
    let (first, second) = (spans.next()?, spans.next());
    let range = span_of(line, first)?;
    // "Adds 1(1-3) to 51(48-59)" is filtered by its average.
    match second.filter(|(open, _)| {
        let between =
            line[first.1..*open].trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
        between == " to "
    }) {
        Some(second) => {
            let (lo, hi) = span_of(line, second)?;
            Some((f64::midpoint(range.0, lo), f64::midpoint(range.1, hi)))
        }
        None => Some(range),
    }
}

fn span_of(line: &str, (open, close): (usize, usize)) -> Option<(f64, f64)> {
    let inner = &line[open + 1..close - 1];
    let dash = inner.get(1..)?.find('-')? + 1;
    let lo: f64 = inner[..dash].trim().parse().ok()?;
    let hi: f64 = inner[dash + 1..].trim().parse().ok()?;
    Some((lo.min(hi), lo.max(hi)))
}

fn fill_template(template: &str, values: &[f64]) -> String {
    let mut values = values.iter();
    let mut out = String::with_capacity(template.len() + 8);
    for c in template.chars() {
        match values.as_slice().first().filter(|_| c == '#') {
            Some(v) => {
                out.push_str(&fmt_amount(*v));
                values.next();
            }
            None => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_line_drops_ranges_and_notes_but_keeps_other_brackets() {
        for (line, want) in [
            (
                "Adds 22(21-24) to 36(32-37) Cold damage to Attacks",
                "Adds 22 to 36 Cold damage to Attacks",
            ),
            ("+3(4) to Level of all Skills", "+3 to Level of all Skills"),
            (
                "60% increased effect \u{2014} Unscalable Value",
                "60% increased effect",
            ),
            ("Has a thing (Local)", "Has a thing (Local)"),
            ("Broken 5(1-2", "Broken 5(1-2"),
        ] {
            assert_eq!(plain_line(line), want);
        }
    }

    #[test]
    fn roll_range_is_ascending_and_averages_a_pair() {
        assert_eq!(roll_range("24(20-24) to 36(33-36)"), Some((26.5, 30.0)));
        assert_eq!(roll_range("72(80-70)% reduced"), Some((70.0, 80.0)));
        assert_eq!(roll_range("-5(-9--3) to X"), Some((-9.0, -3.0)));
        assert_eq!(roll_range("+3(4) to Level"), None);
        assert_eq!(roll_range("no numbers"), None);
    }

    #[test]
    fn fill_template_puts_values_in_order() {
        assert_eq!(
            fill_template("Adds # to # Fire", &[3.0, 5.5]),
            "Adds 3 to 5.5 Fire"
        );
        assert_eq!(fill_template("#% to X", &[]), "#% to X");
    }
}
