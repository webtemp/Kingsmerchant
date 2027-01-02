use serde_json::{json, Value};
use trade_api::{Affix, ItemDefinitions, ModDefinitions, StatDefinitions};

use super::*;
use crate::craft::Slot;

const SWORD: &str = include_str!("../../../parser/tests/items/rare_greatsword_open_suffixes.txt");
const MODS: &str = include_str!("../../../trade-api/tests/fixtures/api/sword_mods.json");
const STATS: &str = include_str!("../../../trade-api/tests/fixtures/api/sword_stats.json");
const BASES: &str = r#"{"result":[{"id":"weapon","label":"Weapon","entries":[
    {"type":"Greatsword"}]}]}"#;
const SUFFIX: Slot = Slot::Free(Affix::Suffix);
const MELEE: &str = "+5 to Level of all Melee Skills";
const ATTACK: &str = "+3 to Level of all Attack Skills";
const VAMPIRIC: &str =
    "Your Sand Disks are Vampiric, Trigger Blood Pool when your Sand Disks expire";

fn sword(text: &str) -> Site {
    let stats = StatDefinitions::from_json(STATS).unwrap();
    let bases = ItemDefinitions::from_json(BASES).unwrap();
    let mut site = Site::stocked("", stats, bases);
    site.app.session_status = SessionCheck::Valid(None);
    let mut site = site.checked(Duration::ZERO);
    site.app
        .offer_mods(ModDefinitions::from_json(MODS).unwrap());
    site.sells_for(1);
    site.app.item_text = text.to_string();
    site.app.start_price_check(&site.ctx);
    site.settle();
    site
}

fn tagged(site: &Site, slot: Slot, tag: Option<&str>) -> Vec<String> {
    let choices = site.app.choices(slot, "").into_iter();
    let tagged = choices.filter(|(_, c)| c.tag() == tag);
    tagged
        .map(|(_, c)| c.tiers[c.best_tier().unwrap()].line())
        .collect()
}

#[test]
fn all_that_can_be_added_to_a_sword_is_an_idea() {
    let mut site = sword(SWORD);
    assert_eq!(site.app.free_slots(Affix::Prefix), 0);
    site.app.start_advisor(&site.ctx);
    let ideas = site.app.advisor.ideas();
    assert!(ideas.iter().all(|i| i.imagined.slot == SUFFIX));
    let with = |tag: Option<&str>| -> Vec<&str> {
        let tagged = ideas.iter().filter(|i| i.tag == tag);
        tagged.map(|i| i.text.as_str()).collect()
    };
    assert!(with(None).contains(&MELEE));
    assert_eq!(with(None).len(), 18, "all but the mana leech it has");
    assert_eq!(
        with(Some("essence")),
        [
            ATTACK,
            "(20-25)% chance to gain Onslaught on Killing Hits with this Weapon"
        ]
    );
    assert_eq!(
        with(Some("league")),
        [
            "Strikes deal Splash Damage",
            VAMPIRIC,
            "Trigger Flesh Chunks on kill",
            "Trigger Impaling Blade when you Heavy Stun an enemy",
        ]
    );
    assert_eq!(
        with(Some("desecrated")),
        [
            "+(2-4) to Buried Blade Limit",
            "(8-15)% increased Cost Efficiency of Attacks",
            "(20-30)% increased Duration of Damaging Ailments on Enemies",
            "(10-20)% increased Mana Cost Efficiency of Channelling Skills",
            "(5-10)% increased Spirit Reservation Efficiency of Skills",
            "(15-25)% increased Surrounded Area of Effect",
            "(15-20)% of Skill Mana Costs Converted to Life Costs",
            "(30-20)% reduced Movement Speed Penalty while Readied",
            "Sword Skills used from Ready Stance have (12-20)% chance to be Echoed",
        ]
    );
    for idea in &ideas {
        let body =
            serde_json::to_string(&idea.filters.stats.iter().map(|s| &s.id).collect::<Vec<_>>())
                .unwrap();
        for given in &idea.gives {
            let asked = |s: &String| body.contains(&format!("explicit.{s}"));
            assert!(given.stats.iter().any(asked), "{}", idea.text);
        }
    }
}

// How often two-hand swords at 1.5 and 4 times the price had each, of 100 in January 2027.
const ON_DEARER: [(&str, usize); 12] = [
    ("explicit.stat_9187492", 34),
    ("explicit.stat_3695891184", 19),
    ("crafted.stat_3035140377", 18),
    ("explicit.stat_2557965901", 16),
    ("explicit.stat_210067635", 16),
    ("explicit.stat_3261801346", 10),
    ("explicit.stat_1368271171", 10),
    ("explicit.stat_4080418644", 7),
    ("explicit.stat_518292764", 7),
    ("explicit.stat_3639275092", 7),
    ("explicit.stat_2092597503", 4),
    ("explicit.stat_4084872391", 4),
];

fn listings(count: usize, mods: &[(&str, usize)]) -> Vec<Value> {
    let mut hashes = vec![json!({}); count];
    let mut next = 0;
    for (id, times) in mods {
        // The two lines of one mod come together.
        if *id == "explicit.stat_4084872391" {
            next -= times;
        }
        for _ in 0..*times {
            let group = &mut hashes[next % count][id.split('.').next().unwrap()];
            let known = group.as_array().cloned().unwrap_or_default();
            *group = [known, vec![json!([id, [0]])]].concat().into();
            next += 1;
        }
    }
    let one = |hashes: Value| {
        json!({
            "id": "x",
            "item": {"extended": {"hashes": hashes}},
            "listing": {
                "account": {"name": "Seller"},
                "price": {"type": "~price", "amount": 274, "currency": "exalted"},
            },
        })
    };
    hashes.into_iter().map(one).collect()
}

#[test]
fn the_best_mods_of_dearer_swords_are_tried_first() {
    let mut site = sword(SWORD);
    let stall = |about: &[&str], listings: Vec<Value>, total: usize| Stall {
        about: about.iter().map(ToString::to_string).collect(),
        status: "200 OK",
        headers: "",
        listings,
        total,
    };
    let half = ON_DEARER.map(|(id, times)| (id, times / 2));
    let alike = [
        ("crafted.stat_3035140377", 1),
        ("explicit.stat_210067635", 1),
        ("explicit.stat_4080418644", 1),
    ];
    let stalls = vec![
        stall(&["\"price\":{\"min\":411"], listings(50, &half), 1123),
        stall(&["\"price\":{\"min\":1096"], listings(50, &half), 658),
        stall(&[], listings(3, &alike), 3),
    ];
    site.stalls.lock().unwrap().open = stalls;
    site.app.rerun_query(&site.ctx);
    site.settle();
    site.app.start_advisor(&site.ctx);
    site.until(|app| !app.advisor.running());
    let (ideas, queue) = (site.app.advisor.ideas(), site.app.advisor.queue());
    let first: Vec<&str> = queue[..10]
        .iter()
        .map(|id| ideas[*id].text.as_str())
        .collect();
    assert_eq!(first[0], MELEE);
    for wanted in [ATTACK, VAMPIRIC] {
        assert!(first.contains(&wanted), "{first:?}");
    }
    let strength = queue
        .iter()
        .position(|id| ideas[*id].text.ends_with("to Strength"));
    assert!(strength.unwrap() >= 10, "cheap swords have it as often");
    assert_eq!(site.app.untried_mods(), 23);
}

#[test]
fn an_item_has_one_desecrated_and_one_crafted_mod_at_most() {
    let mana = "{ Suffix Modifier \"of the Arid\"";
    let of =
        |source: &str| SWORD.replace(mana, &mana.replace("Suffix", &format!("{source} Suffix")));
    let count = |site: &Site, slot| {
        ["desecrated", "essence", "league"].map(|tag| tagged(site, slot, Some(tag)).len())
    };
    assert_eq!(count(&sword(SWORD), SUFFIX), [9, 2, 4]);
    let worn = sword(&of("Desecrated"));
    assert_eq!(count(&worn, SUFFIX), [0, 2, 4]);
    assert_eq!(count(&worn, Slot::Swap(4)), [9, 2, 4], "it goes");
    assert_eq!(count(&sword(&of("Crafted")), SUFFIX), [9, 0, 4]);

    let mut site = sword(SWORD);
    let (bone, choice) = site.app.choices(SUFFIX, "desecrated")[0];
    let tier = choice.best_tier().unwrap();
    site.app.imagine(SUFFIX, bone, tier, &site.ctx);
    assert_eq!(site.app.craft.mods().len(), 1);
    assert_eq!(count(&site, SUFFIX), [0, 2, 4]);
}

#[test]
fn a_magic_item_gets_no_mods_made_for_rare_ones() {
    let (head, mods) = SWORD.split_once("{ Prefix").unwrap();
    let magic = head.replace(
        "Rare\nPain Fang\nGreatsword",
        "Magic\nDeliberate Greatsword",
    );
    let first = mods.lines().take(2).collect::<Vec<_>>().join("\n");
    let site = sword(&format!("{magic}{{ Prefix{first}\n"));
    assert_eq!(site.app.free_slots(Affix::Suffix), 1);
    assert_eq!(tagged(&site, SUFFIX, Some("league")).len(), 4);
    for rare in ["desecrated", "essence"] {
        assert!(tagged(&site, SUFFIX, Some(rare)).is_empty(), "{rare}");
    }
}

#[test]
fn the_picker_starts_below_the_best_tier_and_the_advisor_at_it() {
    let site = sword(SWORD);
    let choices = site.app.choices(SUFFIX, "melee skills");
    let [(_, melee)] = choices[..] else {
        panic!("{}", choices.len());
    };
    let line = |at: Option<usize>| melee.tiers[at.unwrap()].line();
    assert_eq!(line(melee.best_tier()), MELEE);
    assert_eq!(line(melee.default_tier()), MELEE.replace('5', "4"));

    let low = sword(&SWORD.replace("Item Level: 83", "Item Level: 80"));
    let choices = low.app.choices(SUFFIX, "melee skills");
    let melee = choices[0].1;
    assert_eq!(melee.tiers[melee.best_tier().unwrap()].number(), 2);
}
