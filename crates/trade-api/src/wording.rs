//! Finds a mod on the trade site when the game words or wraps it differently.

use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;

use crate::stat_text::strip_value_annotation;

/// The game's word, then the words the trade site lists the same stat under.
const OPPOSITES: &[(&str, &[&str])] = &[
    ("reduced", &["increased"]),
    ("increased", &["reduced"]),
    ("less", &["more"]),
    ("more", &["less"]),
    ("fewer", &["additional", "more"]),
    ("slower", &["faster"]),
    ("faster", &["slower"]),
    ("lose", &["gain", "recover", "regenerate"]),
    ("sooner", &["later"]),
    ("shorter", &["longer"]),
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Slot {
    Any,
    Minus,
    Number(f64),
}

#[derive(Debug, Clone, PartialEq)]
struct Shape {
    key: String,
    slots: Vec<Slot>,
}

impl Shape {
    fn of(text: &str) -> Self {
        static RE: OnceLock<Regex> = OnceLock::new();
        let re = RE.get_or_init(|| {
            Regex::new(r"(?P<any>[+-]?#)|(?P<number>[+-]?\d+(?:\.\d+)?)(?:\([^)]*\))?|(?P<word>[\p{L}']+)|(?P<sign>[%\[\]])")
                .expect("token regex")
        });
        let mut key: Vec<String> = Vec::new();
        let mut slots = Vec::new();
        for token in re.captures_iter(text) {
            if token.name("any").is_some() {
                let minus = token[0].starts_with('-');
                slots.push(if minus { Slot::Minus } else { Slot::Any });
                key.push("#".into());
            } else if let Some(n) = token.name("number") {
                slots.push(n.as_str().parse().map_or(Slot::Any, Slot::Number));
                key.push("#".into());
            } else if let Some(word) = token.name("word") {
                let word = word.as_str().to_lowercase();
                if word == "additional" && key.last().is_some_and(|w| w == "an") {
                    key.pop();
                    slots.push(Slot::Number(1.0));
                    key.push("#".into());
                }
                key.push(singular(&word));
            } else if let Some(sign) = token.name("sign") {
                key.push(sign.as_str().into());
            }
        }
        Shape {
            key: key.join(" "),
            slots,
        }
    }

    /// The numbers that fill the template's holes; its other numbers must be equal.
    fn fill(&self, line: &Shape) -> Option<Vec<f64>> {
        let mut values = Vec::new();
        for (wanted, has) in self.slots.iter().zip(&line.slots) {
            match (*wanted, *has) {
                (Slot::Any, Slot::Number(n)) => values.push(n),
                (Slot::Minus, Slot::Number(n)) => values.push(-n),
                (Slot::Number(a), Slot::Number(b)) if a.abs() == b.abs() => {}
                _ => return None,
            }
        }
        Some(values)
    }

    fn holes(&self) -> usize {
        self.slots
            .iter()
            .filter(|s| !matches!(s, Slot::Number(_)))
            .count()
    }

    fn reworded(&self, from: &str, to: &str) -> Option<Shape> {
        let words: Vec<&str> = self.key.split(' ').collect();
        let at = words.iter().position(|w| *w == from)?;
        let mut words = words;
        words[at] = to;
        Some(Shape {
            key: words.join(" "),
            slots: self.slots.clone(),
        })
    }
}

fn singular(word: &str) -> String {
    match word {
        "is" | "are" => return "is".into(),
        "has" | "have" => return "have".into(),
        "enemies" => return "enemy".into(),
        _ => {}
    }
    let stem = word
        .strip_suffix('s')
        .filter(|s| s.len() > 2 && !s.ends_with('s'));
    stem.unwrap_or(word).to_string()
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Found {
    pub(crate) id: String,
    pub(crate) stat_type: String,
    pub(crate) template: String,
    pub(crate) values: Vec<f64>,
}

#[derive(Debug)]
struct Listed {
    id: String,
    stat_type: String,
    template: String,
    shape: Shape,
}

#[derive(Debug, Default)]
pub(crate) struct Wordings {
    listed: Vec<Listed>,
    by_key: HashMap<String, Vec<usize>>,
    wrapped: HashMap<String, Vec<usize>>,
}

/// The game's wording, the site's, and the value: `+` as shown, `-` negated, `average`, a number,
/// or `x` for mods whose only filter on the site means something else. A fourth cell is the label.
/// `examples/wording_check/run.sh --rows` prints the ones that are missing.
const TABLE: &str = include_str!("wordings.tsv");

struct Reworded {
    label: Option<&'static str>,
    game: Shape,
    site: Shape,
    value: &'static str,
}

fn table() -> &'static HashMap<String, Vec<Reworded>> {
    static ROWS: OnceLock<HashMap<String, Vec<Reworded>>> = OnceLock::new();
    ROWS.get_or_init(|| {
        let mut rows: HashMap<String, Vec<Reworded>> = HashMap::new();
        for row in TABLE.lines() {
            let mut cells = row.split('\t');
            let (Some(game), Some(site), Some(value)) = (cells.next(), cells.next(), cells.next())
            else {
                continue;
            };
            if value == "x" {
                continue;
            }
            let own = Some(game).filter(|g| value.is_empty() && !g.contains('#'));
            let label = cells.next().or(own);
            let game = Shape::of(game);
            rows.entry(game.key.clone()).or_default().push(Reworded {
                label,
                game,
                site: Shape::of(site),
                value,
            });
        }
        rows
    })
}

impl Wordings {
    pub(crate) fn add(&mut self, id: &str, stat_type: &str, text: &str) {
        let shape = Shape::of(text);
        let at = self.listed.len();
        self.by_key.entry(shape.key.clone()).or_default().push(at);
        if text.contains('\n') {
            self.wrapped.entry(shape.key.clone()).or_default().push(at);
        }
        self.listed.push(Listed {
            id: id.into(),
            stat_type: stat_type.into(),
            template: text.split_whitespace().collect::<Vec<_>>().join(" "),
            shape,
        });
    }

    /// The stat these lines are together, if the trade site lists them as one.
    pub(crate) fn find_wrapped(&self, types: &[&str], lines: &[String]) -> Option<Found> {
        let text = lines.join(" ");
        let line = Shape::of(strip_value_annotation(&text));
        self.look_up(types, &line)
            .or_else(|| self.search(&self.wrapped, types, &line))
    }

    pub(crate) fn find(&self, types: &[&str], line: &str) -> Option<Found> {
        self.search(
            &self.by_key,
            types,
            &Shape::of(strip_value_annotation(line)),
        )
    }

    fn search(
        &self,
        index: &HashMap<String, Vec<usize>>,
        types: &[&str],
        line: &Shape,
    ) -> Option<Found> {
        if let Some(found) = self.pick(index, types, line) {
            return Some(found);
        }
        if let Some(found) = self.look_up(types, line) {
            return Some(found);
        }
        for (word, others) in OPPOSITES {
            for other in *others {
                let Some(turned) = line.reworded(word, other) else {
                    continue;
                };
                if let Some(mut found) = self.pick(index, types, &turned) {
                    found.values.iter_mut().for_each(|v| *v = -v.abs());
                    return Some(found);
                }
            }
        }
        self.certain(index, types, line)
    }

    fn look_up(&self, types: &[&str], line: &Shape) -> Option<Found> {
        table().get(&line.key)?.iter().find_map(|row| {
            let shown = row.game.fill(line)?;
            let rank = |l: &Listed| types.iter().position(|t| *t == l.stat_type);
            let same = self.by_key.get(&row.site.key)?.iter();
            let listed = same
                .map(|i| &self.listed[*i])
                .filter(|l| l.shape == row.site)
                .min_by_key(|l| rank(l).unwrap_or(types.len()))?;
            let values = match row.value {
                "" => Vec::new(),
                "+" => shown,
                "average" => vec![(shown.iter().sum::<f64>() / shown.len() as f64).floor()],
                "-" => shown.into_iter().map(|v| -v.abs()).collect(),
                fixed => vec![fixed.parse().ok()?],
            };
            let template = row.label.unwrap_or(&listed.template);
            Some(Found {
                id: listed.id.clone(),
                stat_type: listed.stat_type.clone(),
                template: template.to_string(),
                values,
            })
        })
    }

    /// "Always X" and plain "X" are listed as "#% chance to X".
    fn certain(
        &self,
        index: &HashMap<String, Vec<usize>>,
        types: &[&str],
        line: &Shape,
    ) -> Option<Found> {
        let what = line.key.strip_prefix("alway ").unwrap_or(&line.key);
        let mut slots = vec![Slot::Number(100.0)];
        slots.extend(&line.slots);
        ["# % chance to", "# %"].iter().find_map(|start| {
            let certain = Shape {
                key: format!("{start} {what}"),
                slots: slots.clone(),
            };
            self.pick(index, types, &certain)
        })
    }

    fn pick(
        &self,
        index: &HashMap<String, Vec<usize>>,
        types: &[&str],
        line: &Shape,
    ) -> Option<Found> {
        let rank = |l: &Listed| types.iter().position(|t| *t == l.stat_type);
        let (listed, values) = index
            .get(&line.key)?
            .iter()
            .map(|i| &self.listed[*i])
            .filter_map(|l| Some((l, l.shape.fill(line)?)))
            .min_by_key(|(l, _)| (rank(l).unwrap_or(types.len()), l.shape.holes()))?;
        Some(Found {
            id: listed.id.clone(),
            stat_type: listed.stat_type.clone(),
            template: listed.template.clone(),
            values,
        })
    }
}
