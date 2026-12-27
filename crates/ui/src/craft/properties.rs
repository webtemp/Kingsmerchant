use parser::Item;
use trade_api::Affix;

use crate::model::{first_number, plain_line};

const NAMES: [&str; 6] = [
    "Armour",
    "Evasion",
    "Evasion Rating",
    "Energy Shield",
    "Block chance",
    "Spirit",
];
const NORMAL_MAX_QUALITY: i32 = 20;

#[derive(Debug, PartialEq)]
pub(super) enum Value {
    Same,
    Exact(f64),
    Unknown,
}

// As seen on real items; none of them tells what quality does to block.
#[derive(Clone, Copy)]
enum Quality {
    Multiplies,
    Ignored,
    Untold,
}

struct Property {
    flat: &'static str,
    increased: &'static [&'static str],
    quality: Quality,
}

fn property(name: &str) -> Option<Property> {
    use Quality::{Ignored, Multiplies, Untold};
    let (flat, increased, quality): (_, &[&str], _) = match name {
        "Armour" => ("Armour", &["Armour"], Multiplies),
        "Evasion Rating" => ("Evasion Rating", &["Evasion Rating", "Evasion"], Multiplies),
        "Energy Shield" => ("maximum Energy Shield", &["Energy Shield"], Multiplies),
        "Spirit" => ("Spirit", &["Spirit"], Ignored),
        "Block" | "Block chance" => ("Block chance", &["Block chance"], Untold),
        _ => return None,
    };
    Some(Property {
        flat,
        increased,
        quality,
    })
}

#[derive(Debug, Default, PartialEq)]
struct Parts {
    flat: i64,
    increased: i64,
    unclear: Vec<String>,
}

impl Parts {
    fn of(item: &Item, property: &Property) -> Self {
        let mut parts = Parts::default();
        for line in &item.rune_mods {
            parts.add(line.trim_end_matches(" (rune)"), property);
        }
        let from_runes = parts != Parts::default();
        for modifier in &item.modifiers {
            for line in &modifier.stats {
                let line = plain_line(line);
                let over_quality = item.quality > Some(NORMAL_MAX_QUALITY)
                    && Affix::of(&modifier.kind).is_some()
                    && line.ends_with("to Maximum Quality");
                if over_quality || from_runes && line.contains("effect of Socketed") {
                    parts.unclear.push(line);
                } else {
                    parts.add(&line, property);
                }
            }
        }
        parts
    }

    fn add(&mut self, line: &str, property: &Property) {
        let (number, what) = line.split_once(' ').unwrap_or((line, ""));
        let (kind, names) = what.split_once(' ').unwrap_or((what, ""));
        let listed: Vec<&str> = names.split(", ").flat_map(|n| n.split(" and ")).collect();
        let affected = listed.iter().all(|n| NAMES.contains(n))
            && listed.iter().any(|n| property.increased.contains(n));
        let (sum, amount) = match kind {
            "to" if names == property.flat => (&mut self.flat, Some(number)),
            "increased" if affected => (&mut self.increased, number.strip_suffix('%')),
            "reduced" | "more" | "less" if affected => (&mut self.flat, None),
            _ if number == "Has" && what.contains(property.flat) => (&mut self.flat, None),
            _ => return,
        };
        match amount.and_then(|a| a.parse::<i64>().ok()) {
            Some(amount) => *sum += amount,
            None => self.unclear.push(line.to_string()),
        }
    }
}

pub(super) fn imagined_value(real: &Item, imagined: &Item, name: &str) -> Value {
    let Some(property) = property(name) else {
        return Value::Same;
    };
    let before = Parts::of(real, &property);
    let after = Parts::of(imagined, &property);
    if before == after {
        return Value::Same;
    }
    let shown = real.properties.iter().find(|p| p.name == name);
    let shown = shown.and_then(|p| first_number(&p.value));
    let quality = match property.quality {
        Quality::Ignored => Some(0),
        Quality::Multiplies => Some(real.quality.unwrap_or(0)),
        Quality::Untold => real.quality.is_none_or(|q| q == 0).then_some(0),
    };
    let (Some(shown), Some(quality)) = (shown, quality) else {
        return Value::Unknown;
    };
    value(shown as i64, i64::from(quality), &before, &after).map_or(Value::Unknown, Value::Exact)
}

fn value(shown: i64, quality: i64, before: &Parts, after: &Parts) -> Option<f64> {
    if !(before.unclear.is_empty() && after.unclear.is_empty()) {
        return None;
    }
    let raised = |base: i64, parts: &Parts| {
        let exact = (base + parts.flat) * (100 + parts.increased) * (100 + quality);
        (exact + 5_000) / 10_000
    };
    let about = shown * 10_000 / ((100 + before.increased) * (100 + quality)) - before.flat;
    let near = (about - 1).max(0)..=about + 1;
    let bases: Vec<i64> = near.filter(|b| raised(*b, before) == shown).collect();
    match bases[..] {
        [base] => Some(raised(base, after) as f64).filter(|v| *v > 0.0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str) -> Item {
        let dir = env!("CARGO_MANIFEST_DIR");
        let path = format!("{dir}/../parser/tests/items/{name}.txt");
        parser::parse_item(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn piece(properties: &str, mods: &str) -> Item {
        let text = format!(
            "Item Class: Shields\nRarity: Rare\nGhoul Star\nSome Shield\n--------\n{properties}\n\
             --------\nItem Level: 80\n--------\n{mods}"
        );
        parser::parse_item(&text).unwrap()
    }

    fn bare(item: &Item, name: &str) -> Value {
        let mut bare = item.clone();
        bare.modifiers.clear();
        imagined_value(item, &bare, name)
    }

    #[test]
    fn samples_come_down_to_the_base_in_the_game_data() {
        for (file, name, base, quality) in [
            ("magic_focus", "Energy Shield", 52.0, 0.0),
            ("rare_body_armour", "Evasion Rating", 451.0, 20.0),
            ("rare_helmet", "Evasion Rating", 311.0, 20.0),
            ("rare_helmet_emdash", "Evasion Rating", 311.0, 20.0),
            ("unique_gloves", "Energy Shield", 34.0, 20.0),
            ("unique_helmet", "Evasion Rating", 19.0, 0.0),
            ("unique_shield", "Armour", 50.0, 0.0),
            ("unique_shield", "Block chance", 26.0, 0.0),
            // Quality 20, which Spirit does not follow.
            ("unique_sceptre_unusable", "Spirit", 100.0, 0.0),
            // The game data now says 209.
            ("rare_boots", "Evasion Rating", 200.0, 20.0),
        ] {
            let expected = (base * (100.0 + quality) / 100.0_f64).round();
            assert_eq!(bare(&sample(file), name), Value::Exact(expected), "{file}");
        }
    }

    #[test]
    fn mods_that_leave_a_property_alone_change_nothing() {
        for (file, name) in [
            ("rare_gloves_fractured", "Evasion Rating"),
            ("rare_gloves_fractured", "Energy Shield"),
            ("rare_helmet_open_prefixes", "Armour"),
            ("rare_sceptre", "Spirit"),
        ] {
            assert_eq!(bare(&sample(file), name), Value::Same, "{file}");
        }
        let similar = piece(
            "Armour: 100",
            "{ Suffix Modifier \"a\" }\n+20(15-20)% of Armour also applies to Elemental Damage\n\
             { Suffix Modifier \"b\" }\n30% increased Armour and Evasion Rating while on Low Life",
        );
        assert_eq!(bare(&similar, "Armour"), Value::Same);
    }

    #[test]
    fn runes_add_to_the_other_increases() {
        let armour = "{ Prefix Modifier \"a\" }\n50(40-50)% increased Armour and Evasion";
        let rune = "20% increased Armour, Evasion and Energy Shield (rune)\n--------\n";
        let item = piece("Quality: +20%\nArmour: 204", &format!("{rune}{armour}"));
        assert_eq!(bare(&item, "Armour"), Value::Exact(144.0));

        let stronger = "{ Suffix Modifier \"b\" }\n60% increased effect of Socketed Augment Items";
        let item = piece("Armour: 170", &format!("{rune}{armour}\n{stronger}"));
        assert_eq!(bare(&item, "Armour"), Value::Unknown);
        let item = piece("Armour: 150", &format!("{armour}\n{stronger}"));
        assert_eq!(bare(&item, "Armour"), Value::Exact(100.0));
    }

    #[test]
    fn what_cannot_be_known_is_not_guessed() {
        let armour = "{ Prefix Modifier \"a\" }\n50(40-50)% increased Armour";
        let block = "{ Prefix Modifier \"a\" }\n30(28-30)% increased Block chance";
        let per_level = "{ Prefix Modifier \"b\" }\nHas +2 to Armour per player level";
        let quality = "{ Prefix Modifier \"b\" }\n+10% to Maximum Quality";
        for (properties, mods, name, expected) in [
            ("Armour: 150", armour.to_string(), "Armour", Some(100.0)),
            ("Armour: 151", armour.to_string(), "Armour", None),
            (
                "Armour: 450",
                format!("{armour}\n{per_level}"),
                "Armour",
                None,
            ),
            (
                "Quality: +30%\nArmour: 195",
                format!("{armour}\n{quality}"),
                "Armour",
                None,
            ),
            (
                "Block chance: 33%",
                block.to_string(),
                "Block chance",
                Some(25.0),
            ),
            (
                "Quality: +20%\nBlock chance: 33%",
                block.to_string(),
                "Block chance",
                None,
            ),
        ] {
            let found = bare(&piece(properties, &mods), name);
            let expected = expected.map_or(Value::Unknown, Value::Exact);
            assert_eq!(found, expected, "{properties} {mods}");
        }
    }
}
