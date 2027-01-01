use trade_api::{Affix, ItemDefinitions, ModDefinitions, ModFamily};

const ITEMS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../parser/tests/items");
const HELMET: &str = "Sentinel Greathelm";

fn mods() -> ModDefinitions {
    ModDefinitions::from_json(include_str!("fixtures/api/mods.json")).unwrap()
}

fn groups(families: &[ModFamily], affix: Affix) -> Vec<String> {
    let families = families.iter().filter(|f| f.affix == affix);
    let mut groups: Vec<_> = families.flat_map(|f| f.groups.clone()).collect();
    groups.sort();
    groups.dedup();
    groups
}

#[test]
fn a_helmet_rolls_the_mods_of_its_base() {
    let families = mods().rollable(HELMET);
    assert_eq!(groups(&families, Affix::Prefix).len(), 8);
    let suffixes = groups(&families, Affix::Suffix);
    assert_eq!(suffixes.len(), 13);
    for group in ["FireResistance", "ChaosResistance", "Strength"] {
        assert!(suffixes.iter().any(|g| g == group), "{group}");
    }
    assert!(!suffixes.iter().any(|g| g == "Dexterity"));
    assert_eq!(mods().rollable("Vaal Orb").len(), 0);
}

#[test]
fn tiers_count_down_from_the_highest_level() {
    for family in mods().rollable(HELMET) {
        let numbers: Vec<u32> = family.tiers.iter().map(|t| t.tier).collect();
        assert_eq!(numbers, (1..=numbers.len() as u32).collect::<Vec<_>>());
        assert!(family.tiers.windows(2).all(|t| t[0].level > t[1].level));
    }
}

// A magic item's name has its base in the middle.
const MAGIC_BASES: &str = r#"{"result":[{"id":"any","label":"Any","entries":[
    {"type":"Cultist Focus"},{"type":"Sapphire"},{"type":"Serrated Quiver"},
    {"type":"Branched Spear"},{"type":"Disintegrating Maul"},{"type":"Volatile Wand"},{"type":"Colossal Life Flask"}]}]}"#;

// Mods whose tier the data numbers differently or no longer lets roll on that base.
const CHANGED: [(&str, &str); 10] = [
    ("magic_quiver.txt", "Flaming"),
    ("magic_wand.txt", "Professor's"),
    ("rare_belt.txt", "Ulaman's"),
    ("rare_gloves_fractured.txt", "of Fury"),
    ("rare_jewel.txt", "of Annihilating"),
    ("rare_sceptre.txt", "of the Overseer"),
    ("rare_sceptre_crafted.txt", "of the Slavedriver"),
    ("rare_sword_crafted_desecrated.txt", ""),
    ("rare_sword_granted_skill.txt", "of Blood"),
    ("rare_sword_granted_skill.txt", "of the Essence"),
];

#[test]
fn tier_numbers_agree_with_the_game() {
    let mods = mods();
    let bases = ItemDefinitions::from_json(MAGIC_BASES).unwrap();
    let (mut agreed, mut differ) = (0, Vec::new());
    let mut files: Vec<_> = std::fs::read_dir(ITEMS).unwrap().collect();
    files.sort_by_key(|f| f.as_ref().unwrap().file_name());
    for file in files {
        let path = file.unwrap().path();
        let Ok(item) = parser::parse_item(&std::fs::read_to_string(&path).unwrap()) else {
            continue;
        };
        let raw = item.base_type.clone().or_else(|| item.name.clone());
        let raw = raw.unwrap_or_default();
        let base = bases.resolve_base(&raw).unwrap_or(raw);
        if !mods.knows(&base) {
            continue;
        }
        let families = mods.rollable(&base);
        for modifier in item.modifiers.iter().filter(|m| m.tier.is_some()) {
            let groups = mods.groups_of(&base, modifier);
            let known = families.iter().filter(|f| f.groups == groups);
            let same_name = |t: &&trade_api::ModTier| Some(&t.name) == modifier.name.as_ref();
            let tiers = known.flat_map(|f| f.tiers.iter().filter(same_name));
            let tiers: Vec<u32> = tiers.map(|t| t.tier).collect();
            if tiers == [modifier.tier.unwrap()] {
                agreed += 1;
            } else {
                let file = path.file_name().unwrap().to_string_lossy().into_owned();
                differ.push((file, modifier.name.clone().unwrap_or_default()));
            }
        }
    }
    let differ: Vec<_> = differ.iter().map(|(f, n)| (&**f, &**n)).collect();
    assert_eq!(differ, CHANGED);
    assert_eq!(agreed, 94);
}

#[test]
fn a_mod_on_an_item_is_recognised_by_its_wording() {
    let item = include_str!("../../parser/tests/items/rare_helmet_open_prefixes.txt");
    let item = parser::parse_item(item).unwrap();
    let mods = mods();
    let groups: Vec<_> = item
        .modifiers
        .iter()
        .map(|m| mods.groups_of(HELMET, m).join(","))
        .collect();
    assert_eq!(
        groups[1..],
        ["FireResistance", "LightningResistance", "ChaosResistance"]
    );
    assert!(groups[0].starts_with("ItemFoundRarityIncrease"));
}

#[test]
fn a_tier_is_written_at_its_lowest_roll() {
    let families = mods().rollable(HELMET);
    let fire = families.iter().find(|f| f.groups == ["FireResistance"]);
    let fire = fire.unwrap();
    let third = fire.lowest(2).unwrap();
    assert_eq!(third.stats, ["+31(31-35)% to Fire Resistance"]);
    assert_eq!(third.name.as_deref(), Some("of the Volcano"));
    assert_eq!(third.tier, Some(3));
    assert!(fire.lowest(99).is_none());
}

#[test]
fn flasks_and_charms_roll_only_their_own_mods() {
    let recovery = ["FlaskRecoveryAmount", "FlaskRecoverySpeed"];
    for (base, own) in [
        (
            "Ultimate Life Flask",
            "(91-100)% more Recovery if used while on Low Life",
        ),
        (
            "Ultimate Mana Flask",
            "(91-100)% more Recovery if used while on Low Mana",
        ),
        ("Ruby Charm", "(36-40)% increased Duration"),
    ] {
        let families = mods().rollable(base);
        let prefixes = groups(&families, Affix::Prefix);
        assert!(recovery.iter().all(|g| prefixes.iter().any(|p| p == g)));
        assert!(!prefixes.iter().any(|g| g == "IncreasedLife"), "{base}");
        assert_eq!(
            groups(&families, Affix::Suffix),
            [
                "FlaskChargesUsed",
                "FlaskGainCharge",
                "FlaskNumCharges",
                "FlaskRechargeRate"
            ]
        );
        let best: Vec<_> = families.iter().map(|f| f.tiers[0].text.as_str()).collect();
        assert!(best.contains(&own), "{base}");
    }
    let helmet = mods().rollable(HELMET);
    assert!(!groups(&helmet, Affix::Suffix).contains(&"FlaskChargesUsed".to_string()));
}
