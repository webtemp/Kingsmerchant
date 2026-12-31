use crate::added_damage::StatRange;
use crate::query::{ResistanceMode, StatSelection};

const WITH_CHAOS: [&str; 3] = ["stat_378817135", "stat_3393628375", "stat_3465022881"];
const TWO_ELEMENTS: [&str; 3] = ["stat_2915988346", "stat_3441501978", "stat_4277795662"];
pub(crate) const PSEUDO_CHAOS: &str = "pseudo.pseudo_total_chaos_resistance";

fn family(id: &str) -> Option<(&str, &'static [&'static str; 3])> {
    let (source, stat) = id.split_once('.')?;
    let ids = match source {
        "explicit" => [&WITH_CHAOS, &TWO_ELEMENTS].as_slice(),
        "fractured" | "desecrated" => [&WITH_CHAOS].as_slice(),
        "implicit" => [&TWO_ELEMENTS].as_slice(),
        _ => return None,
    };
    let ids = ids.iter().find(|ids| ids.contains(&stat))?;
    Some((source, ids))
}

/// Whether `id` is one modifier that gives two resistances.
pub(crate) fn is_combined(id: &str) -> bool {
    family(id).is_some()
}

pub(crate) fn is_any_source_with_chaos(id: &str) -> bool {
    id.strip_prefix("explicit.")
        .is_some_and(|stat| WITH_CHAOS.contains(&stat))
}

/// The combined resistances that count as much as `wanted`, itself included.
pub fn equal_resistances(wanted: &StatSelection, mode: ResistanceMode) -> Vec<StatRange> {
    if mode != ResistanceMode::Fungible {
        return Vec::new();
    }
    let Some((source, ids)) = family(&wanted.id) else {
        return Vec::new();
    };
    let range = |stat: &&str| StatRange {
        id: format!("{source}.{stat}"),
        min: wanted.min,
        max: wanted.max,
    };
    ids.iter().map(range).collect()
}
