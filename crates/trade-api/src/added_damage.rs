use serde::{Deserialize, Serialize};

use crate::mods::ModDefinitions;
use crate::query::StatSelection;

/// How rolls that add fire, cold or lightning damage are matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DamageMode {
    AnyElement,
    #[default]
    WithPhysical,
    Exact,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StatRange {
    pub id: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

const PHYSICAL: usize = 3;
const TYPES: [&str; 4] = ["fire", "cold", "lightning", "physical"];
const TO_ATTACKS: &[&str] = &[
    "explicit.stat_1573130764",
    "explicit.stat_4067062424",
    "explicit.stat_1754445556",
    "explicit.stat_3032590688",
];
const ON_WEAPONS: &[&str] = &[
    "explicit.stat_709508406",
    "explicit.stat_1037193709",
    "explicit.stat_3336890334",
    "explicit.stat_1940865751",
];

// "Gain #% of Damage as Extra": every type rolls the same values.
const AS_EXTRA: &[&str] = &[
    "explicit.stat_3015669065",
    "explicit.stat_2505884597",
    "explicit.stat_3278136794",
    "explicit.stat_4019237939",
];
const AS_EXTRA_WITH_SPELLS: &[&str] = &[
    "explicit.stat_1321054058",
    "explicit.stat_825116955",
    "explicit.stat_323800555",
];
const AS_EXTRA_WITHOUT_WARD: &[&str] = &[
    "explicit.stat_589361270",
    "explicit.stat_2888350852",
    "explicit.stat_457920946",
];

// Above the level of any tier: where the best roll of the best tier sits.
const TOP: f64 = 100.0;

fn family(id: &str) -> Option<(&'static [&'static str], usize)> {
    let families = [
        TO_ATTACKS,
        ON_WEAPONS,
        AS_EXTRA,
        AS_EXTRA_WITH_SPELLS,
        AS_EXTRA_WITHOUT_WARD,
    ];
    families
        .into_iter()
        .find_map(|ids| Some((ids, ids.iter().position(|i| *i == id)?)))
}

pub fn is_added_damage(id: &str) -> bool {
    family(id).is_some()
}

/// The rolls that count as much as `wanted`, itself included; empty when only it will do.
pub fn equal_damage(
    wanted: &StatSelection,
    mode: DamageMode,
    known: Option<(&ModDefinitions, &str)>,
) -> Vec<StatRange> {
    let Some((ids, own)) = family(&wanted.id) else {
        return Vec::new();
    };
    let members = match mode {
        DamageMode::Exact => return Vec::new(),
        DamageMode::AnyElement if own == PHYSICAL => return Vec::new(),
        DamageMode::AnyElement => 0..PHYSICAL,
        DamageMode::WithPhysical => 0..ids.len(),
    };
    let to_attacks = ids == TO_ATTACKS;
    let by_tier = to_attacks || ids == ON_WEAPONS;
    let ladder = |at: usize| {
        known.map_or_else(Vec::new, |(mods, base)| {
            ladder(mods, base, TYPES[at], to_attacks)
        })
    };
    let from = ladder(own);
    members
        .map(|at| {
            let to = ladder(at);
            let equal = |v: f64| {
                if at == own || !by_tier {
                    v
                } else {
                    (convert(&from, &to, v) * 2.0).floor() / 2.0
                }
            };
            StatRange {
                id: ids[at].to_string(),
                min: wanted.min.map(equal),
                max: wanted.max.map(equal),
            }
        })
        .collect()
}

/// `(level, lowest average)` of each tier, weakest first, ending with the best roll there is.
fn ladder(mods: &ModDefinitions, base: &str, damage: &str, to_attacks: bool) -> Vec<(f64, f64)> {
    let mut best: f64 = 0.0;
    let mut steps: Vec<(f64, f64)> = mods
        .rolling_on(base)
        .filter_map(|(level, text)| {
            let (low, high) = averages(text, damage, to_attacks)?;
            best = best.max(high);
            Some((f64::from(level), low))
        })
        .collect();
    if steps.is_empty() {
        return steps;
    }
    steps.sort_by(|a, b| a.0.total_cmp(&b.0));
    steps.push((TOP, best));
    steps
}

fn averages(text: &str, damage: &str, to_attacks: bool) -> Option<(f64, f64)> {
    let text = text.to_lowercase();
    let (small, rest) = text.strip_prefix("adds ")?.split_once(" to ")?;
    let (large, rest) = rest.split_once(' ')?;
    let rest = rest.strip_prefix(damage)?;
    let wanted = if to_attacks {
        " damage to attacks"
    } else {
        " damage"
    };
    let ((a, b), (c, d)) = (span(small)?, span(large)?);
    (rest == wanted).then_some((f64::midpoint(a, c), f64::midpoint(b, d)))
}

fn span(text: &str) -> Option<(f64, f64)> {
    let text = text.trim_matches(['(', ')']);
    let (low, high) = text.split_once('-').unwrap_or((text, text));
    Some((low.parse().ok()?, high.parse().ok()?))
}

fn convert(from: &[(f64, f64)], to: &[(f64, f64)], value: f64) -> f64 {
    let (Some(first), Some(last), Some(weakest), Some(best)) =
        (from.first(), from.last(), to.first(), to.last())
    else {
        return value;
    };
    if value <= first.1 {
        return value * weakest.1 / first.1;
    }
    if value >= last.1 {
        return value * best.1 / last.1;
    }
    let level = between(from.iter().map(|(level, low)| (*low, *level)), value);
    between(to.iter().copied(), level)
}

fn between(steps: impl Iterator<Item = (f64, f64)>, x: f64) -> f64 {
    let mut below: Option<(f64, f64)> = None;
    for (at, y) in steps {
        if x <= at {
            return below.map_or(y, |(x0, y0)| y0 + (y - y0) * (x - x0) / (at - x0));
        }
        below = Some((at, y));
    }
    below.map_or(x, |(_, y)| y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RING: &str = include_str!("../tests/fixtures/api/damage_mods.json");

    fn lightning(min: f64) -> StatSelection {
        StatSelection {
            id: TO_ATTACKS[2].to_string(),
            twins: Vec::new(),
            swaps: Vec::new(),
            enabled: true,
            min: Some(min),
            max: None,
        }
    }

    fn mins(min: f64, mode: DamageMode, base: &str) -> Vec<f64> {
        let mods = ModDefinitions::from_json(RING).unwrap();
        let equal = equal_damage(&lightning(min), mode, Some((&mods, base)));
        equal.iter().filter_map(|r| r.min).collect()
    }

    #[test]
    fn the_lowest_roll_of_a_tier_equals_the_lowest_of_the_others() {
        let mode = DamageMode::WithPhysical;
        assert_eq!(mins(24.5, mode, "Ring"), [26.5, 20.5, 24.5, 14.0]);
        assert_eq!(mins(30.5, mode, "Ring"), [31.0, 26.5, 30.5, 17.0]);
        assert_eq!(mins(37.5, mode, "Ring"), [37.0, 30.5, 37.5, 25.5]);
    }

    #[test]
    fn a_roll_inside_a_tier_lands_inside_the_same_tier() {
        assert_eq!(
            mins(26.0, DamageMode::AnyElement, "Ring"),
            [27.5, 22.0, 26.0]
        );
    }

    #[test]
    fn without_tiers_the_same_value_is_asked_for() {
        assert_eq!(mins(26.0, DamageMode::AnyElement, "Unknown"), [26.0; 3]);
        assert_eq!(
            equal_damage(&lightning(26.0), DamageMode::AnyElement, None).len(),
            3
        );
    }

    #[test]
    fn damage_gained_as_extra_counts_the_same_for_every_type() {
        let equal = |id: &str, mode| {
            let mut roll = lightning(53.0);
            roll.id = id.to_string();
            let equal = equal_damage(&roll, mode, None).into_iter();
            equal.map(|r| (r.id, r.min)).collect::<Vec<_>>()
        };
        let same = |ids: &[&str]| -> Vec<_> {
            let ids = ids.iter().map(|id| (id.to_string(), Some(53.0)));
            ids.collect()
        };
        let gained = AS_EXTRA[2];
        assert_eq!(equal(gained, DamageMode::WithPhysical), same(AS_EXTRA));
        assert_eq!(equal(gained, DamageMode::AnyElement), same(&AS_EXTRA[..3]));
        assert_eq!(equal(gained, DamageMode::Exact), []);
        for ids in [AS_EXTRA_WITH_SPELLS, AS_EXTRA_WITHOUT_WARD] {
            assert_eq!(equal(ids[0], DamageMode::WithPhysical), same(ids));
        }
    }

    #[test]
    fn exact_rolls_and_physical_ones_have_no_equal() {
        assert_eq!(mins(26.0, DamageMode::Exact, "Ring"), [0.0; 0]);
        let mut physical = lightning(20.0);
        physical.id = TO_ATTACKS[PHYSICAL].to_string();
        assert_eq!(equal_damage(&physical, DamageMode::AnyElement, None), []);
        assert_eq!(
            equal_damage(&physical, DamageMode::WithPhysical, None).len(),
            4
        );
    }
}
