//! Checks every wording the game has for a mod against the trade site's stat list.
//! See `run.sh`.

use std::collections::{BTreeSet, HashMap, HashSet};

use parser::{ModKind, Modifier};
use regex::Regex;
use serde::Deserialize;
use trade_api::{LocalContext, StatDefinitions};

#[derive(Deserialize)]
struct Entry {
    #[serde(rename = "English")]
    wordings: Vec<Wording>,
    #[serde(default)]
    trade_stats: Vec<TradeStat>,
}

#[derive(Deserialize)]
struct Wording {
    condition: Vec<Condition>,
    index_handlers: Vec<Vec<String>>,
    string: String,
}

#[derive(Deserialize)]
struct Condition {
    min: Option<f64>,
    max: Option<f64>,
}

#[derive(Deserialize)]
struct TradeStat {
    id: String,
    text: String,
}

struct Case {
    text: String,
    values: Vec<f64>,
}

impl Wording {
    fn negates(&self, stat: usize) -> bool {
        self.index_handlers
            .get(stat)
            .is_some_and(|h| h.iter().any(|h| h.starts_with("negate")))
    }

    fn below_zero(&self, stat: usize) -> bool {
        let max = self.condition.get(stat).and_then(|c| c.max);
        max.map_or(self.negates(stat), |max| max < 0.0)
    }

    fn fixed(&self, stat: usize) -> Option<f64> {
        let c = self.condition.get(stat)?;
        c.min.filter(|min| c.max == Some(*min))
    }
}

fn plain(text: &str) -> String {
    let markup = Regex::new(r"\[(?:[^\]|]*\|)?([^\]]*)\]").unwrap();
    markup.replace_all(text, "$1").into_owned()
}

fn shape(text: &str) -> String {
    let text = text.replace(" (Local)", "").replace(['+', '-'], "");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn templated(text: &str) -> String {
    let hole = Regex::new(r"\{(\d*)[^}]*\}").unwrap();
    shape(&hole.replace_all(&plain(text), "#"))
}

fn sample(wording: &Wording, base: &Wording, ranged: bool) -> Case {
    let hole = Regex::new(r"\{(\d*)[^}]*\}").unwrap();
    let mut values = Vec::new();
    let mut next = 0;
    let text = plain(&wording.string);
    let text = hole.replace_all(&text, |c: &regex::Captures| {
        let stat = c[1].parse().unwrap_or(next);
        next = stat + 1;
        let size = wording
            .fixed(stat)
            .map_or(7.0 + 10.0 * stat as f64, f64::abs);
        let flipped = |flip: bool, n: f64| if flip && n != 0.0 { -n } else { n };
        let real = flipped(wording.below_zero(stat), size);
        let shown = flipped(wording.negates(stat), real);
        values.push(flipped(base.negates(stat), real));
        if ranged && wording.fixed(stat).is_none() {
            format!("{shown}({}-{})", shown - 2.0, shown + 2.0)
        } else {
            shown.to_string()
        }
    });
    Case {
        text: text.into_owned(),
        values,
    }
}

/// A line for `src/wordings.tsv`: the game's wording, the site's, and the value to search.
fn row(wording: &Wording, base: &Wording, values: &[f64]) -> String {
    let flat = |text: &str| {
        let hole = Regex::new(r"\{(\d*)[^}]*\}").unwrap();
        let text = plain(&hole.replace_all(text, "#"));
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let (game, site) = (flat(&wording.string), flat(&base.string));
    let value = match (game.contains('#'), site.contains('#')) {
        (_, false) => String::new(),
        (true, true) if values.iter().any(|v| *v < 0.0) => "-".into(),
        (true, true) => "+".into(),
        (false, true) => {
            let bound = wording.condition.iter().find_map(|c| c.min.or(c.max));
            bound.map_or(String::new(), |v| v.to_string())
        }
    };
    format!("{game}\t{site}\t{value}")
}

fn main() {
    let mut args = std::env::args().skip(1);
    let new_rows = std::env::args().any(|a| a == "--rows");
    let mut read = || std::fs::read_to_string(args.next().expect("a file")).expect("readable");
    let site = read();
    let stats = StatDefinitions::from_json(&site).expect("the trade site's stats");
    let listed = |id: &str| site.contains(&format!("{id:?}"));
    let entries: Vec<Entry> = serde_json::from_str(&read()).expect("the game's wordings");

    let mut ids_of: HashMap<String, HashSet<&str>> = HashMap::new();
    for entry in &entries {
        for wording in &entry.wordings {
            let ids = ids_of.entry(templated(&wording.string)).or_default();
            ids.extend(entry.trade_stats.iter().map(|t| t.id.as_str()));
        }
    }

    let (mut checked, mut right) = (0, 0);
    let mut problems = BTreeSet::new();
    let mut rows = BTreeSet::new();
    let known: HashSet<&str> = include_str!("../../src/wordings.tsv")
        .lines()
        .filter(|l| l.ends_with("\t\tx") || l.contains("\taverage\t"))
        .filter_map(|l| l.split('\t').next())
        .collect();
    let on_site = |e: &&Entry| e.trade_stats.iter().any(|t| listed(&t.id));
    for entry in entries.iter().filter(on_site) {
        let traded: HashSet<String> = entry.trade_stats.iter().map(|t| shape(&t.text)).collect();
        let is_traded = |w: &&Wording| traded.contains(&templated(&w.string));
        let Some(base) = entry.wordings.iter().find(is_traded) else {
            continue;
        };
        for wording in &entry.wordings {
            let own = templated(&wording.string);
            let twins = traded.len() > 1 && traded.contains(&own);
            let ids: HashSet<&str> = if twins {
                let same = entry.trade_stats.iter().filter(|t| shape(&t.text) == own);
                same.map(|t| t.id.as_str()).collect()
            } else {
                ids_of[&own].clone()
            };
            for ranged in [true, false] {
                let case = sample(wording, base, ranged);
                let modifier = Modifier {
                    kind: ModKind::Unique,
                    source: None,
                    name: None,
                    tier: None,
                    tags: Vec::new(),
                    stats: case.text.lines().map(|l| l.trim().to_string()).collect(),
                };
                checked += 1;
                let found = stats.map_modifier(&modifier, LocalContext::default());
                let what = match found.as_slice() {
                    [] => "missed",
                    [one, ..] if !ids.contains(one.id.as_str()) => "WRONG MOD",
                    [one, ..] if !case.values.is_empty() && !one.values.is_empty() => {
                        if one.values == case.values {
                            right += 1;
                            continue;
                        }
                        "WRONG VALUE"
                    }
                    _ => {
                        right += 1;
                        continue;
                    }
                };
                let got: Vec<_> = found.iter().map(|f| (&f.template, &f.values)).collect();
                let row = row(wording, base, &case.values);
                if row
                    .split('\t')
                    .next()
                    .is_some_and(|game| known.contains(game))
                {
                    continue;
                }
                rows.insert(row);
                problems.insert(format!(
                    "{what}\t{:?} {:?}\t{got:?}",
                    case.text, case.values
                ));
            }
        }
    }
    for problem in if new_rows { &rows } else { &problems } {
        println!("{problem}");
    }
    eprintln!("{right} of {checked} right, {} not", problems.len());
}
