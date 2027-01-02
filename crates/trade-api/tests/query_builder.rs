//! Request-builder tests: parsed item + definition subsets → the search body we POST.

use parser::parse_item;
use trade_api::{
    build_detailed_query, build_search_query, category_for, optional_base, DetailedFilters,
    EquipmentSelection, ItemDefinitions, ListingStatus, MiscSelection, MiscState, PriceFilter,
    QueryOptions, ResistanceMode, StatDefinitions, StatSelection, StatValue,
};

const FIRE_RES: &str = "explicit.stat_3372524247";
const COLD_RES: &str = "explicit.stat_4220027924";
const LIGHTNING_RES: &str = "explicit.stat_1671376347";
const PSEUDO_TOTAL_ELE: &str = "pseudo.pseudo_total_elemental_resistance";

fn sel(id: &str, min: f64) -> StatSelection {
    StatSelection {
        id: id.to_string(),
        twins: Vec::new(),
        swaps: Vec::new(),
        enabled: true,
        min: Some(min),
        max: None,
    }
}

fn min_i64(value: Option<&StatValue>) -> Option<i64> {
    value?.min.as_ref()?.as_i64()
}

fn stats() -> StatDefinitions {
    StatDefinitions::from_json(include_str!("fixtures/api/data_stats.json")).unwrap()
}

fn items() -> ItemDefinitions {
    ItemDefinitions::from_json(include_str!("fixtures/api/data_items.json")).unwrap()
}

const RARE_RING: &str = "Item Class: Rings
Rarity: Rare
Honour Spiral
Topaz Ring
--------
Item Level: 79
--------
{ Implicit Modifier - Elemental, Lightning, Resistance }
+30(20-30)% to Lightning Resistance
--------
{ Prefix Modifier \"Adroit\" (Tier: 1) - Evasion }
+221(203-233) to Evasion Rating
{ Suffix Modifier \"of the Thunderhead\" (Tier: 5) - Elemental, Lightning, Resistance }
+23(21-25)% to Lightning Resistance";

const MAGIC_WAND: &str = "Item Class: Wands
Rarity: Magic
Professor's Volatile Wand of Expertise
--------
Requires: Level 58, 103 Int
--------
{ Prefix Modifier \"Professor's\" (Tier: 5) - Damage, Caster }
63(55-64)% increased Spell Damage
{ Suffix Modifier \"of Expertise\" (Tier: 5) - Caster, Speed }
17(17-20)% increased Cast Speed";

const UNIQUE_BELT: &str = "Item Class: Belts
Rarity: Unique
Mageblood
Utility Belt
--------
Item Level: 84";

const NORMAL_RING: &str = "Item Class: Rings
Rarity: Normal
Prismatic Ring
--------
Item Level: 80
--------
{ Implicit Modifier }
+8(7-10)% to all Elemental Resistances";

#[test]
fn normal_item_keeps_exact_base_and_normal_rarity() {
    let item = parse_item(NORMAL_RING).unwrap();
    let req = build_search_query(&item, &stats(), &items(), QueryOptions::default());
    assert_eq!(req.query.type_.as_deref(), Some("Prismatic Ring"));
    assert_eq!(req.query.name, None);
    let tf = &req.query.filters.type_filters.as_ref().unwrap().filters;
    assert_eq!(tf.category.as_ref().unwrap().option, "accessory.ring");
    assert_eq!(tf.rarity.as_ref().unwrap().option, "normal");
}

#[test]
fn category_mapping_covers_common_classes() {
    assert_eq!(category_for("Rings"), Some("accessory.ring"));
    assert_eq!(category_for("Wands"), Some("weapon.wand"));
    assert_eq!(category_for("Quarterstaves"), Some("weapon.warstaff"));
    assert_eq!(category_for("Body Armours"), Some("armour.chest"));
    assert_eq!(category_for("Waystones"), Some("map.waystone"));
    assert_eq!(category_for("Totally Made Up Class"), None);
}

#[test]
fn rare_ring_query_searches_by_category_not_base_type() {
    let item = parse_item(RARE_RING).unwrap();
    let req = build_search_query(&item, &stats(), &items(), QueryOptions::default());

    let query = &req.query;
    assert_eq!(query.type_, None);
    assert_eq!(query.name, None);
    let category = &query
        .filters
        .type_filters
        .as_ref()
        .unwrap()
        .filters
        .category;
    assert_eq!(category.as_ref().unwrap().option, "accessory.ring");

    let filters = &query.stats[0].filters;
    assert_eq!(filters.len(), 3);
    assert!(filters.iter().all(|f| f.disabled));
    let ids: Vec<&str> = filters.iter().map(|f| f.id.as_str()).collect();
    assert!(ids.contains(&"implicit.stat_1671376347"));
    assert!(ids.contains(&"explicit.stat_2144192055"));
}

#[test]
fn rare_ring_query_snapshot() {
    let item = parse_item(RARE_RING).unwrap();
    let req = build_search_query(&item, &stats(), &items(), QueryOptions::default());
    insta::assert_json_snapshot!(req);
}

#[test]
fn magic_wand_base_is_split_out_of_the_fused_name() {
    let item = parse_item(MAGIC_WAND).unwrap();
    assert_eq!(item.base_type, None);
    let req = build_search_query(&item, &stats(), &items(), QueryOptions::default());
    assert_eq!(req.query.type_.as_deref(), Some("Volatile Wand"));
    assert_eq!(req.query.name, None);
}

#[test]
fn magic_wand_query_snapshot() {
    let item = parse_item(MAGIC_WAND).unwrap();
    let req = build_search_query(&item, &stats(), &items(), QueryOptions::default());
    insta::assert_json_snapshot!(req);
}

#[test]
fn unique_query_sets_both_name_and_type() {
    let item = parse_item(UNIQUE_BELT).unwrap();
    let req = build_search_query(&item, &stats(), &items(), QueryOptions::default());
    assert_eq!(req.query.name.as_deref(), Some("Mageblood"));
    assert_eq!(req.query.type_.as_deref(), Some("Utility Belt"));
    let category = &req
        .query
        .filters
        .type_filters
        .as_ref()
        .unwrap()
        .filters
        .category;
    assert_eq!(category.as_ref().unwrap().option, "accessory.belt");
}

#[test]
fn enabled_stat_filters_carry_min_values() {
    let item = parse_item(RARE_RING).unwrap();
    let opts = QueryOptions {
        include_stats: true,
        stats_disabled: false,
        ..QueryOptions::default()
    };
    let req = build_search_query(&item, &stats(), &items(), opts);
    let filters = &req.query.stats[0].filters;
    assert!(filters.iter().all(|f| !f.disabled));
    let res = filters
        .iter()
        .find(|f| f.id == "implicit.stat_1671376347")
        .unwrap();
    let min = res.value.as_ref().unwrap().min.as_ref().unwrap();
    assert_eq!(min.as_i64(), Some(30));
}

#[test]
fn securable_status_selects_instant_buyout_listings() {
    let item = parse_item(RARE_RING).unwrap();
    let opts = QueryOptions {
        status: ListingStatus::Securable,
        ..QueryOptions::default()
    };
    let req = build_search_query(&item, &stats(), &items(), opts);
    assert_eq!(req.query.status.option, "securable");
    let online = build_search_query(&item, &stats(), &items(), QueryOptions::default());
    assert_eq!(online.query.status.option, "online");
}

#[test]
fn detailed_query_emits_selections_with_disabled_reflecting_the_toggle() {
    let item = parse_item(RARE_RING).unwrap();
    let selections = vec![
        StatSelection {
            id: "implicit.stat_1671376347".to_string(),
            twins: Vec::new(),
            swaps: Vec::new(),
            enabled: true,
            min: Some(25.0),
            max: None,
        },
        StatSelection {
            id: "explicit.stat_2144192055".to_string(),
            twins: Vec::new(),
            swaps: Vec::new(),
            enabled: false,
            min: None,
            max: None,
        },
    ];
    let req = build_detailed_query(
        &item,
        &items(),
        &DetailedFilters {
            stats: selections,
            resistance_mode: ResistanceMode::Specific,
            ..Default::default()
        },
    );

    assert_eq!(req.query.type_, None);
    let category = &req
        .query
        .filters
        .type_filters
        .as_ref()
        .unwrap()
        .filters
        .category;
    assert_eq!(category.as_ref().unwrap().option, "accessory.ring");

    let filters = &req.query.stats[0].filters;
    assert_eq!(filters.len(), 2);
    let enabled = filters
        .iter()
        .find(|f| f.id == "implicit.stat_1671376347")
        .unwrap();
    assert!(!enabled.disabled);
    assert_eq!(
        enabled
            .value
            .as_ref()
            .unwrap()
            .min
            .as_ref()
            .unwrap()
            .as_i64(),
        Some(25)
    );
    let disabled = filters
        .iter()
        .find(|f| f.id == "explicit.stat_2144192055")
        .unwrap();
    assert!(disabled.disabled);
    assert!(disabled.value.is_none());

    assert!(req.query.filters.trade_filters.is_none());
}

#[test]
fn detailed_query_attaches_price_range_filter() {
    let item = parse_item(RARE_RING).unwrap();
    let price = PriceFilter {
        min: Some(1.0),
        max: Some(20.0),
        currency: Some("exalted".to_string()),
    };
    let req = build_detailed_query(
        &item,
        &items(),
        &DetailedFilters {
            price,
            ..Default::default()
        },
    );

    let price = req
        .query
        .filters
        .trade_filters
        .as_ref()
        .unwrap()
        .filters
        .price
        .as_ref()
        .unwrap();
    assert_eq!(price.min.as_ref().unwrap().as_i64(), Some(1));
    assert_eq!(price.max.as_ref().unwrap().as_i64(), Some(20));
    assert_eq!(price.option.as_deref(), Some("exalted"));
    assert_eq!(req.query.stats.len(), 0);
}

#[test]
fn a_price_currency_filters_without_a_range() {
    let price = PriceFilter {
        currency: Some("divine".to_string()),
        ..Default::default()
    };
    let filters = DetailedFilters {
        price,
        ..Default::default()
    };
    let req = build_detailed_query(&parse_item(RARE_RING).unwrap(), &items(), &filters);
    let price = req
        .query
        .filters
        .trade_filters
        .unwrap()
        .filters
        .price
        .unwrap();
    assert_eq!(price.option.as_deref(), Some("divine"));
    assert!(price.min.is_none() && price.max.is_none());
}

#[test]
fn detailed_query_with_nothing_active_is_a_bare_base_search() {
    let item = parse_item(RARE_RING).unwrap();
    let req = build_detailed_query(&item, &items(), &DetailedFilters::default());
    assert_eq!(req.query.stats.len(), 0);
    assert!(req.query.filters.trade_filters.is_none());
    assert!(req.query.filters.equipment_filters.is_none());
    assert_eq!(req.query.type_, None);
    let category = &req
        .query
        .filters
        .type_filters
        .as_ref()
        .unwrap()
        .filters
        .category;
    assert_eq!(category.as_ref().unwrap().option, "accessory.ring");
}

#[test]
fn detailed_query_rarity_defaults_to_item_then_honours_override() {
    let item = parse_item(RARE_RING).unwrap();

    let req = build_detailed_query(&item, &items(), &DetailedFilters::default());
    let tf = &req.query.filters.type_filters.as_ref().unwrap().filters;
    assert_eq!(tf.rarity.as_ref().unwrap().option, "rare");

    let req = build_detailed_query(
        &item,
        &items(),
        &DetailedFilters {
            rarity: Some("magic".to_string()),
            ..Default::default()
        },
    );
    let tf = &req.query.filters.type_filters.as_ref().unwrap().filters;
    assert_eq!(tf.rarity.as_ref().unwrap().option, "magic");

    let req = build_detailed_query(
        &item,
        &items(),
        &DetailedFilters {
            rarity: Some("any".to_string()),
            ..Default::default()
        },
    );
    let tf = &req.query.filters.type_filters.as_ref().unwrap().filters;
    assert!(tf.rarity.is_none());
}

#[test]
fn detailed_query_attaches_enabled_equipment_filters() {
    let item = parse_item(RARE_RING).unwrap();
    let req = build_detailed_query(
        &item,
        &items(),
        &DetailedFilters {
            equipment: vec![
                EquipmentSelection {
                    key: "ev".to_string(),
                    enabled: true,
                    min: Some(1099.0),
                    max: None,
                },
                EquipmentSelection {
                    key: "ar".to_string(),
                    enabled: false,
                    min: Some(50.0),
                    max: None,
                },
            ],
            ..Default::default()
        },
    );
    let eq = &req
        .query
        .filters
        .equipment_filters
        .as_ref()
        .unwrap()
        .filters;
    assert_eq!(eq.len(), 1);
    assert_eq!(eq["ev"].min.as_ref().unwrap().as_i64(), Some(1099));
    assert!(!eq.contains_key("ar"));
}

#[test]
fn detailed_query_attaches_waystone_tier_map_filter() {
    let item = parse_item(RARE_RING).unwrap();
    let req = build_detailed_query(
        &item,
        &items(),
        &DetailedFilters {
            waystone_tier: Some(16.0),
            ..Default::default()
        },
    );
    let map = &req.query.filters.map_filters.as_ref().unwrap().filters;
    assert_eq!(min_i64(map.map_tier.as_ref()), Some(16));

    let bare = build_detailed_query(&item, &items(), &DetailedFilters::default());
    assert!(bare.query.filters.map_filters.is_none());
}

#[test]
fn detailed_query_carries_sockets_and_quality() {
    let item = parse_item(RARE_RING).unwrap();
    let req = build_detailed_query(
        &item,
        &items(),
        &DetailedFilters {
            equipment: vec![EquipmentSelection {
                key: "rune_sockets".to_string(),
                enabled: true,
                min: Some(3.0),
                max: None,
            }],
            quality: Some(23.0),
            item_level: Some(82.0),
            ..Default::default()
        },
    );
    let eq = &req
        .query
        .filters
        .equipment_filters
        .as_ref()
        .unwrap()
        .filters;
    assert_eq!(eq["rune_sockets"].min.as_ref().unwrap().as_i64(), Some(3));
    let tf = &req.query.filters.type_filters.as_ref().unwrap().filters;
    assert_eq!(
        tf.quality.as_ref().unwrap().min.as_ref().unwrap().as_i64(),
        Some(23)
    );
    assert_eq!(
        tf.ilvl.as_ref().unwrap().min.as_ref().unwrap().as_i64(),
        Some(82)
    );
}

#[test]
fn detailed_query_carries_checked_misc_filters() {
    let item = parse_item(RARE_RING).unwrap();
    let req = build_detailed_query(
        &item,
        &items(),
        &DetailedFilters {
            misc: vec![
                MiscSelection {
                    key: "corrupted".to_string(),
                    state: MiscState::Include,
                },
                MiscSelection {
                    key: "mirrored".to_string(),
                    state: MiscState::Any,
                },
                MiscSelection {
                    key: "identified".to_string(),
                    state: MiscState::Exclude,
                },
            ],
            ..Default::default()
        },
    );
    let misc = &req.query.filters.misc_filters.as_ref().unwrap().filters;
    assert_eq!(misc.len(), 2);
    assert_eq!(misc["corrupted"].option, "true");
    assert_eq!(misc["identified"].option, "false");
    assert!(!misc.contains_key("mirrored"));
}

#[test]
fn detailed_query_snapshot() {
    let item = parse_item(RARE_RING).unwrap();
    let selections = vec![StatSelection {
        id: "implicit.stat_1671376347".to_string(),
        twins: Vec::new(),
        swaps: Vec::new(),
        enabled: true,
        min: Some(25.0),
        max: Some(30.0),
    }];
    let price = PriceFilter {
        min: Some(5.0),
        max: None,
        currency: Some("exalted".to_string()),
    };
    let req = build_detailed_query(
        &item,
        &items(),
        &DetailedFilters {
            stats: selections,
            equipment: vec![EquipmentSelection {
                key: "ev".to_string(),
                enabled: true,
                min: Some(1099.0),
                max: None,
            }],
            price,
            resistance_mode: ResistanceMode::Specific,
            ..Default::default()
        },
    );
    insta::assert_json_snapshot!(req);
}

fn fungible_query(stats: Vec<StatSelection>) -> trade_api::SearchRequest {
    let item = parse_item(RARE_RING).unwrap();
    build_detailed_query(
        &item,
        &items(),
        &DetailedFilters {
            stats,
            ..Default::default()
        },
    )
}

#[test]
fn fungible_single_resistance_becomes_one_count_group() {
    let req = fungible_query(vec![sel(FIRE_RES, 30.0)]);

    assert_eq!(req.query.stats.len(), 1);
    let group = &req.query.stats[0];
    assert_eq!(group.type_, "count");
    assert_eq!(min_i64(group.value.as_ref()), Some(1));
    let ids: Vec<&str> = group.filters.iter().map(|f| f.id.as_str()).collect();
    assert!(ids.contains(&"pseudo.pseudo_total_fire_resistance"));
    assert!(ids.contains(&"pseudo.pseudo_total_cold_resistance"));
    assert!(ids.contains(&"pseudo.pseudo_total_lightning_resistance"));
    for f in &group.filters {
        assert_eq!(min_i64(f.value.as_ref()), Some(30));
        assert!(!f.disabled);
    }
}

#[test]
fn fungible_two_resistances_use_cumulative_counts() {
    let req = fungible_query(vec![sel(FIRE_RES, 42.0), sel(COLD_RES, 22.0)]);

    assert_eq!(req.query.stats.len(), 2);
    let group_at = |threshold| {
        req.query
            .stats
            .iter()
            .find(|g| min_i64(g.filters[0].value.as_ref()) == Some(threshold))
            .unwrap()
    };
    assert_eq!(group_at(42).type_, "count");
    assert_eq!(min_i64(group_at(42).value.as_ref()), Some(1));
    assert_eq!(min_i64(group_at(22).value.as_ref()), Some(2));
}

#[test]
fn fungible_same_value_resistances_collapse_to_one_group() {
    let req = fungible_query(vec![sel(FIRE_RES, 30.0), sel(LIGHTNING_RES, 30.0)]);

    assert_eq!(req.query.stats.len(), 1);
    assert_eq!(min_i64(req.query.stats[0].value.as_ref()), Some(2));
}

#[test]
fn total_mode_sums_resistances_into_one_pseudo_filter() {
    let item = parse_item(RARE_RING).unwrap();
    let req = build_detailed_query(
        &item,
        &items(),
        &DetailedFilters {
            stats: vec![sel(FIRE_RES, 42.0), sel(COLD_RES, 22.0)],
            resistance_mode: ResistanceMode::Total,
            ..Default::default()
        },
    );

    assert_eq!(req.query.stats.len(), 1);
    let group = &req.query.stats[0];
    assert_eq!(group.type_, "and");
    assert_eq!(group.filters.len(), 1);
    assert_eq!(group.filters[0].id, PSEUDO_TOTAL_ELE);
    assert_eq!(min_i64(group.filters[0].value.as_ref()), Some(64));
}

#[test]
fn fungible_keeps_non_resistance_stats_in_an_and_group() {
    let req = fungible_query(vec![
        sel(FIRE_RES, 30.0),
        sel("explicit.stat_2144192055", 200.0),
    ]);

    assert_eq!(req.query.stats.len(), 2);
    let and = req.query.stats.iter().find(|g| g.type_ == "and").unwrap();
    assert_eq!(and.filters.len(), 1);
    assert_eq!(and.filters[0].id, "explicit.stat_2144192055");
    assert!(req.query.stats.iter().any(|g| g.type_ == "count"));
}

#[test]
fn stats_can_be_omitted_entirely() {
    let item = parse_item(RARE_RING).unwrap();
    let opts = QueryOptions {
        include_stats: false,
        stats_disabled: true,
        ..QueryOptions::default()
    };
    let req = build_search_query(&item, &stats(), &items(), opts);
    assert_eq!(req.query.stats.len(), 0);
}

#[test]
fn a_resistance_wanted_from_one_source_stays_its_own_filter() {
    let only = FIRE_RES.replace("explicit.", "fractured.");
    let req = fungible_query(vec![sel(&only, 30.0)]);

    assert_eq!(req.query.stats.len(), 1);
    assert_eq!(req.query.stats[0].type_, "and");
    assert_eq!(req.query.stats[0].filters[0].id, only);
}

#[test]
fn a_mod_the_site_lists_twice_is_found_under_either_id() {
    let stats = StatDefinitions::from_json(
        r##"{"result":[{"entries":[
            {"id":"explicit.stat_3984865854","text":"#% increased Spirit","type":"explicit"},
            {"id":"explicit.stat_1416406066","text":"#% increased Spirit","type":"explicit"},
            {"id":"fractured.stat_1416406066","text":"#% increased Spirit","type":"fractured"}
        ]}]}"##,
    )
    .unwrap();
    let (first, second) = ("explicit.stat_3984865854", "explicit.stat_1416406066");
    assert_eq!(stats.twins(first), [second]);
    assert_eq!(stats.twins(second), [first]);
    assert_eq!(stats.twins("fractured.stat_1416406066"), [""; 0]);

    let spirit = |enabled| StatSelection {
        twins: stats.twins(first).to_vec(),
        enabled,
        ..sel(first, 13.0)
    };
    let req = fungible_query(vec![sel("explicit.stat_1", 64.0), spirit(true)]);
    let [and, either] = req.query.stats.as_slice() else {
        panic!("{:?}", req.query.stats);
    };
    assert_eq!((and.type_.as_str(), and.filters.len()), ("and", 1));
    assert_eq!(either.type_, "count");
    assert_eq!(min_i64(either.value.as_ref()), Some(1));
    let ids: Vec<&str> = either.filters.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, [first, second]);
    assert!(either
        .filters
        .iter()
        .all(|f| min_i64(f.value.as_ref()) == Some(13)));

    let off = fungible_query(vec![spirit(false)]);
    assert_eq!(off.query.stats.len(), 1);
    assert!(off.query.stats[0].filters[0].disabled);
}

#[test]
fn every_shield_and_talisman_class_is_known() {
    for (class, category) in [
        ("Tower Shields", "armour.towershield"),
        ("Targes", "armour.targe"),
        ("Crest Shields", "armour.crestshield"),
        ("Bucklers", "armour.buckler"),
        ("Talismans", "weapon.talisman"),
        ("Traps", "weapon.trap"),
        ("Fishing Rods", "weapon.rod"),
    ] {
        assert_eq!(category_for(class), Some(category), "{class}");
    }
}

#[test]
fn a_shield_searches_for_its_own_armour() {
    let stats = StatDefinitions::from_json(
        r##"{"result":[{"entries":[
        {"id":"explicit.global","text":"#% increased Armour","type":"explicit"},
        {"id":"explicit.local","text":"#% increased Armour (Local)","type":"explicit"}
        ]}]}"##,
    )
    .unwrap();
    let text = include_str!("../../parser/tests/items/unique_tower_shield.txt");
    for class in ["Tower Shields", "Targes", "Crest Shields"] {
        let item = parse_item(&text.replace("Tower Shields", class)).unwrap();
        let ids: Vec<_> = stats.map_item(&item).into_iter().map(|s| s.id).collect();
        assert_eq!(ids, ["explicit.local"], "{class}");
    }
}

const FIRE_ADDED: &str = "explicit.stat_1573130764";
const COLD_ADDED: &str = "explicit.stat_4067062424";
const LIGHTNING_ADDED: &str = "explicit.stat_1754445556";

fn swappable(id: &str, min: f64) -> StatSelection {
    let mut roll = sel(id, min);
    roll.swaps = trade_api::equal_damage(&roll, trade_api::DamageMode::AnyElement, None);
    roll
}

#[test]
fn added_damage_of_any_element_is_one_count_group() {
    let req = fungible_query(vec![swappable(LIGHTNING_ADDED, 26.0)]);
    let [group] = req.query.stats.as_slice() else {
        panic!("{:?}", req.query.stats);
    };
    assert_eq!(group.type_, "count");
    assert_eq!(min_i64(group.value.as_ref()), Some(1));
    let ids: Vec<&str> = group.filters.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, [FIRE_ADDED, COLD_ADDED, LIGHTNING_ADDED]);
}

#[test]
fn a_weaker_second_roll_asks_for_two_of_that_strength() {
    let rolls = vec![
        swappable(LIGHTNING_ADDED, 26.0),
        swappable(FIRE_ADDED, 12.0),
    ];
    let req = fungible_query(rolls);
    let asked: Vec<_> = req
        .query
        .stats
        .iter()
        .map(|g| {
            (
                min_i64(g.filters[0].value.as_ref()),
                min_i64(g.value.as_ref()),
            )
        })
        .collect();
    assert_eq!(asked, [(Some(26), Some(1)), (Some(12), Some(2))]);
}

#[test]
fn added_damage_that_is_off_stays_an_ordinary_filter() {
    let mut off = swappable(LIGHTNING_ADDED, 26.0);
    off.enabled = false;
    let req = fungible_query(vec![off]);
    assert_eq!(req.query.stats.len(), 1);
    assert_eq!(req.query.stats[0].type_, "and");
    assert!(req.query.stats[0].filters[0].disabled);
}

fn simple_query(stats: Vec<StatSelection>) -> trade_api::SearchRequest {
    let item = parse_item(RARE_RING).unwrap();
    let filters = DetailedFilters {
        stats,
        ..Default::default()
    };
    trade_api::build_simple_query(&item, &items(), &filters)
}

fn asked(req: &trade_api::SearchRequest) -> Vec<(String, usize, Option<i64>)> {
    let groups = req.query.stats.iter();
    groups
        .map(|g| (g.type_.clone(), g.filters.len(), min_i64(g.value.as_ref())))
        .collect()
}

#[test]
fn some_of_the_stats_can_be_enough() {
    let asks = |least: u32, stats: Vec<StatSelection>| {
        let item = parse_item(RARE_RING).unwrap();
        let filters = DetailedFilters {
            stats,
            at_least: Some(least),
            ..Default::default()
        };
        asked(&trade_api::build_detailed_query(&item, &items(), &filters))
    };
    let stats = || {
        let mut off = sel("explicit.stat_4", 5.0);
        off.enabled = false;
        vec![
            sel("explicit.stat_3372524247", 30.0),
            swappable(FIRE_ADDED, 7.0),
            sel("explicit.stat_3", 5.0),
            off,
        ]
    };
    let count = "count".to_string();
    assert_eq!(asks(2, stats()), [(count.clone(), 3, Some(2))]);
    assert_eq!(asks(9, stats()), [(count, 3, Some(3))]);
    assert_eq!(asks(0, Vec::new()), []);
}

#[test]
fn a_search_too_complex_for_the_site_asks_for_the_best_rolls_exactly() {
    let rolls = || {
        vec![
            swappable(LIGHTNING_ADDED, 30.0),
            swappable(FIRE_ADDED, 7.0),
            swappable(COLD_ADDED, 20.0),
            sel("explicit.stat_1", 30.0),
            sel("explicit.stat_2", 30.0),
        ]
    };
    assert!(fungible_query(rolls()).complexity() > 100);
    let req = simple_query(rolls());
    assert!(req.complexity() <= 100, "{}", req.complexity());
    let count = "count".to_string();
    assert_eq!(
        asked(&req),
        [("and".to_string(), 4, None), (count, 3, Some(3))]
    );
    let exact: Vec<&str> = req.query.stats[0]
        .filters
        .iter()
        .map(|f| f.id.as_str())
        .collect();
    assert_eq!(exact[2..], [LIGHTNING_ADDED, COLD_ADDED]);
}

#[test]
fn three_different_resistances_fit_too() {
    let rolls = || {
        vec![
            sel(FIRE_RES, 40.0),
            sel(COLD_RES, 30.0),
            sel(LIGHTNING_RES, 20.0),
        ]
    };
    assert!(fungible_query(rolls()).complexity() > 100);
    let req = simple_query(rolls());
    assert!(req.complexity() <= 100, "{}", req.complexity());
    assert!(req.query.stats.iter().any(|g| g.type_ == "count"));
}

#[test]
fn a_search_that_fits_is_left_alone() {
    let rolls = || vec![swappable(LIGHTNING_ADDED, 30.0), sel(FIRE_RES, 30.0)];
    assert_eq!(simple_query(rolls()), fungible_query(rolls()));
}

fn combined(id: &str, min: f64, mode: ResistanceMode) -> StatSelection {
    let mut roll = sel(id, min);
    roll.swaps = trade_api::equal_resistances(&roll, mode);
    roll
}

const FIRE_CHAOS: &str = "explicit.stat_378817135";
const COLD_CHAOS: &str = "explicit.stat_3393628375";
const LIGHTNING_CHAOS: &str = "explicit.stat_3465022881";

#[test]
fn a_combined_chaos_resistance_finds_all_three_elements() {
    let roll = combined(LIGHTNING_CHAOS, 13.0, ResistanceMode::Fungible);
    let req = fungible_query(vec![roll]);
    let [group] = req.query.stats.as_slice() else {
        panic!("{:?}", req.query.stats);
    };
    assert_eq!(group.type_, "count");
    assert_eq!(min_i64(group.value.as_ref()), Some(1));
    let ids: Vec<&str> = group.filters.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, [FIRE_CHAOS, COLD_CHAOS, LIGHTNING_CHAOS]);
    assert!(group
        .filters
        .iter()
        .all(|f| min_i64(f.value.as_ref()) == Some(13)));
}

#[test]
fn a_combined_resistance_is_only_swapped_within_its_kind() {
    let swaps = |id: &str, mode| -> Vec<String> {
        let roll = combined(id, 13.0, mode);
        roll.swaps.into_iter().map(|r| r.id).collect()
    };
    let any = ResistanceMode::Fungible;
    assert_eq!(
        swaps("desecrated.stat_3465022881", any),
        [
            "desecrated.stat_378817135",
            "desecrated.stat_3393628375",
            "desecrated.stat_3465022881"
        ]
    );
    assert_eq!(swaps("implicit.stat_2915988346", any).len(), 3);
    assert!(!swaps("explicit.stat_2915988346", any).contains(&FIRE_CHAOS.to_string()));
    assert_eq!(swaps(LIGHTNING_CHAOS, ResistanceMode::Specific).len(), 0);
    assert_eq!(swaps(LIGHTNING_CHAOS, ResistanceMode::Total).len(), 0);
    assert_eq!(swaps("explicit.stat_3372524247", any).len(), 0);
}

#[test]
fn a_combined_chaos_resistance_that_does_not_fit_asks_for_the_chaos_part() {
    let mut rolls: Vec<_> = (0..9)
        .map(|n| sel(&format!("explicit.other_{n}"), 5.0))
        .collect();
    rolls.push(combined(LIGHTNING_CHAOS, 13.0, ResistanceMode::Fungible));
    rolls.push(sel("explicit.stat_3372524247", 44.0));
    let filters = DetailedFilters {
        stats: rolls,
        resistance_mode: ResistanceMode::Fungible,
        ..DetailedFilters::default()
    };
    let item = parse_item(RARE_RING).unwrap();
    let req = trade_api::build_simple_query(&item, &items(), &filters);
    let ids: Vec<&str> = req
        .query
        .stats
        .iter()
        .flat_map(|g| &g.filters)
        .map(|f| f.id.as_str())
        .collect();
    assert!(
        ids.contains(&"pseudo.pseudo_total_chaos_resistance"),
        "{ids:?}"
    );
    assert!(!ids.contains(&LIGHTNING_CHAOS), "{ids:?}");
    assert!(req.complexity() <= 100);
}

#[test]
fn a_rare_is_kept_to_its_own_base_only_when_asked() {
    let wand = |rarity: &str, name: &str| {
        parse_item(&format!("Item Class: Wands\nRarity: {rarity}\n{name}")).unwrap()
    };
    let body = |item: &parser::Item, exact_base| {
        let filters = DetailedFilters {
            exact_base,
            ..Default::default()
        };
        serde_json::to_value(build_detailed_query(item, &items(), &filters)).unwrap()
    };
    for base in ["Volatile Wand", "Exceptional Volatile Wand"] {
        let rare = wand("Rare", &format!("Pain Fang\n{base}"));
        let known = optional_base(&rare, &items());
        assert_eq!(known.as_deref(), Some("Volatile Wand"));
        let (wide, mut exact) = (body(&rare, false), body(&rare, true));
        assert!(wide["query"].get("type").is_none());
        assert_eq!(exact["query"]["type"], "Volatile Wand");
        exact["query"].as_object_mut().unwrap().remove("type");
        assert_eq!(wide, exact, "nothing else changes");
    }

    let unknown = wand("Rare", "Pain Fang\nNew Stick");
    assert_eq!(optional_base(&unknown, &items()), None);
    for other in [
        wand("Magic", "Professor's Volatile Wand of Expertise"),
        wand("Normal", "Volatile Wand"),
        wand("Unique", "Some Name\nVolatile Wand"),
    ] {
        assert_eq!(optional_base(&other, &items()), None);
        assert_eq!(body(&other, false)["query"]["type"], "Volatile Wand");
        assert_eq!(body(&other, false), body(&other, true));
    }
}
