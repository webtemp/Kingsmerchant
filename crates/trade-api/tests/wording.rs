//! Mods the game words or wraps differently from the trade site.

use parser::{parse_item, Item};
use serde_json::json;
use trade_api::{LocalContext, StatDefinitions};

const LISTED: &[(&str, &str)] = &[
    ("explicit.additional", "Require # additional enemies to be Surrounded"),
    ("explicit.revive", "Minions Revive #% faster"),
    ("explicit.per100", "#% increased Spell Damage per 100 maximum Life"),
    ("explicit.dex25", "#% increased Attack Speed per 25 Dexterity"),
    ("explicit.pierce", "Bolts Pierce # additional target"),
    ("explicit.poison", "#% chance to Poison on Hit with this weapon"),
    ("explicit.daze", "Dazes on Hit"),
    ("explicit.phys", "#% increased Physical Damage"),
    ("explicit.armour", "#% increased Armour"),
    ("explicit.evasion", "#% increased Evasion Rating"),
    ("explicit.both", "Alternating every 5 seconds:\n#% increased Armour\n#% increased Evasion Rating"),
    ("explicit.sacrifice", "Spells you cast remove #% of your maximum Life from a nearby \nMinion to deal #% more Damage"),
    ("explicit.recharge", "-# second to base Energy Shield Recharge delay"),
    ("explicit.charm", "#% increased Duration (Charm)"),
    ("explicit.flask", "#% increased Duration (Flask)"),
    ("explicit.lightning", "Lightning Damage of Enemies Hitting you is Lucky"),
    ("explicit.during", "Lightning Damage of Enemies Hitting you is Lucky during effect"),
    ("explicit.physical", "Physical Damage of Enemies Hitting you is Lucky"),
    ("explicit.ground", "Wind Skills which can be boosted by Elemental Ground Surfaces count\nas being boosted by Chilled Ground"),
    ("explicit.chance", "Wind Skills which can be boosted by Elemental Ground Surfaces have #% chance\nto count as being boosted by Ignited Ground"),
    ("explicit.ruby", "You can only Socket # Ruby Jewel in this item"),
];

fn stats() -> StatDefinitions {
    let entries: Vec<_> = LISTED
        .iter()
        .map(|(id, text)| json!({"id": id, "text": text, "type": "explicit"}))
        .collect();
    let doc = json!({"result": [{"id": "explicit", "label": "Explicit", "entries": entries}]});
    StatDefinitions::from_json(&doc.to_string()).unwrap()
}

fn item(class: &str, lines: &str) -> Item {
    let text = format!(
        "Item Class: {class}\nRarity: Unique\nTest\nBase\n--------\nItem Level: 79\n--------\n\
         {{ Unique Modifier }}\n{lines}\n"
    );
    parse_item(&text).unwrap()
}

fn mapped(class: &str, lines: &str) -> Vec<(String, Vec<f64>)> {
    let found = stats().map_item(&item(class, lines));
    let name = |id: String| id.trim_start_matches("explicit.").to_string();
    found.into_iter().map(|m| (name(m.id), m.values)).collect()
}

#[test]
fn other_wordings_find_the_same_stat() {
    for (line, id, values) in [
        (
            "Require 3(4-2) fewer enemies to be Surrounded",
            "additional",
            vec![-3.0],
        ),
        ("Minions Revive 50(50-30)% slower", "revive", vec![-50.0]),
        (
            "6% increased Spell Damage per 100 maximum Life",
            "per100",
            vec![6.0],
        ),
        ("Bolts Pierce 2 additional targets", "pierce", vec![2.0]),
        ("Bolts Pierce an additional target", "pierce", vec![1.0]),
        (
            "Always Poison on Hit with this weapon",
            "poison",
            vec![100.0],
        ),
        ("15(10-20)% chance to Daze on Hit", "daze", vec![]),
        ("No Physical Damage", "phys", vec![-100.0]),
        (
            "-2 seconds to base Energy Shield Recharge delay",
            "recharge",
            vec![2.0],
        ),
    ] {
        assert_eq!(
            mapped("Helmets", line),
            [(id.to_string(), values)],
            "{line}"
        );
    }
}

#[test]
fn a_wrapped_mod_is_one_stat() {
    let lines = "Alternating every 5 seconds:\n40% increased Armour\n30% increased Evasion Rating";
    assert_eq!(
        mapped("Helmets", lines),
        [("both".to_string(), vec![40.0, 30.0])]
    );

    let wrapped = "Spells you cast remove 10% of your maximum Life from a nearby\n\
                   Minion to deal 50(40-60)% more Damage";
    assert_eq!(
        mapped("Wands", wrapped),
        [("sacrifice".to_string(), vec![10.0, 50.0])]
    );

    let item = item("Wands", wrapped);
    let lines = stats().map_lines(&item.modifiers[0], LocalContext::for_item(&item));
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].text, wrapped.replace('\n', " "));
}

#[test]
fn neighbouring_mods_stay_apart() {
    let lines = "40% increased Armour\n30% increased Evasion Rating";
    let apart = [
        ("armour".to_string(), vec![40.0]),
        ("evasion".to_string(), vec![30.0]),
    ];
    assert_eq!(mapped("Helmets", lines), apart);
}

#[test]
fn a_different_mod_is_never_a_match() {
    for line in [
        "1% increased Attack Speed per 20 Dexterity",
        "You can only Socket 1 Sapphire Jewel in this item",
    ] {
        assert_eq!(mapped("Helmets", line), [], "{line}");
        assert_eq!(
            stats().unmapped_explicit_lines(&item("Helmets", line)),
            [line]
        );
    }
}

#[test]
fn duration_follows_the_kind_of_item() {
    let line = "20(16-20)% increased Duration";
    assert_eq!(mapped("Charms", line), [("charm".to_string(), vec![20.0])]);
    assert_eq!(
        mapped("Life Flasks", line),
        [("flask".to_string(), vec![20.0])]
    );
    assert_eq!(mapped("Helmets", line), []);
}

#[test]
fn unlucky_is_found_under_lucky_and_keeps_its_wording() {
    for (class, line, id) in [
        (
            "Belts",
            "Lightning Damage of Enemies Hitting you is Unlucky",
            "lightning",
        ),
        (
            "Charms",
            "Lightning Damage of Enemies Hitting you is Unlucky during effect",
            "during",
        ),
        (
            "Shields",
            "Physical Damage of Enemies Hitting you is Unlucky",
            "physical",
        ),
    ] {
        let found = stats().map_item(&item(class, line));
        assert_eq!(found.len(), 1, "{line}");
        assert_eq!(found[0].id, format!("explicit.{id}"));
        assert_eq!(found[0].template, line);
        assert_eq!(found[0].values, [0.0; 0]);
    }
}

#[test]
fn any_ground_is_found_under_the_one_the_site_names() {
    for ground in ["Ignited", "Shocked", "Chilled"] {
        let start = "Wind Skills which can be boosted by Elemental Ground Surfaces count";
        let end = format!("as being boosted by {ground} Ground");
        let line = format!("{start}\n{end} — Unscalable Value");
        let found = stats().map_item(&item("Rings", &line));
        assert_eq!(found.len(), 1, "{ground}");
        assert_eq!(found[0].id, "explicit.ground");
        assert_eq!(found[0].template, format!("{start} {end}"));
    }
}

#[test]
fn three_ground_chances_are_searched_by_their_average() {
    let line = "Wind Skills which can be boosted by Elemental Ground Surfaces have:\n\
                22(25-50)% chance to count as being boosted by Ignited Ground,\n\
                23(25-50)% chance to count as being boosted by Shocked Ground,\n\
                25(25-50)% chance to count as being boosted by Chilled Ground";
    assert_eq!(mapped("Rings", line), [("chance".to_string(), vec![23.0])]);
}
