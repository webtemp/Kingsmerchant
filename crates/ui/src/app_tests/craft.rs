use trade_api::{Affix, ItemDefinitions, ModDefinitions, ResistanceMode, StatDefinitions};

use super::*;
use crate::craft::{Comparison, Outcome, RowCraft, Slot};
use crate::model::StatFilterRow;

pub(super) const MODS: &str = include_str!("../../../trade-api/tests/fixtures/api/mods.json");
const STATS: &str = include_str!("../../../trade-api/tests/fixtures/api/mod_stats.json");
pub(super) const COAT: &str = include_str!("../../../parser/tests/items/rare_body_armour.txt");
pub(super) const BOW: &str = include_str!("../../../parser/tests/items/rare_bow_corrupted.txt");
pub(super) const PREFIX: Slot = Slot::Free(Affix::Prefix);
const SUFFIX: Slot = Slot::Free(Affix::Suffix);
const EMPTY_PREFIXES: &str = "# Empty Prefix Modifiers";
const RARITY: &str = "#% increased Rarity of Items found";
const ARMOUR: &str = "#% increased Armour (Local)";
const LIFE: &str = "# to maximum Life";

pub(super) fn helmet(level: u32, mods: &str) -> String {
    format!(
        "Item Class: Helmets\nRarity: Rare\nGhoul Star\nSentinel Greathelm\n--------\n\
         Armour: 274\n--------\nItem Level: {level}\n--------\n{mods}\n"
    )
}

pub(super) const FIRE: &str =
    "{ Suffix Modifier \"of the Volcano\" (Tier: 3) }\n+32(31-35)% to Fire Resistance";
const FROZEN: &str =
    "{ Fractured Suffix Modifier \"of Magma\" (Tier: 2) }\n+38(36-40)% to Fire Resistance";
pub(super) const PLAIN_ARMOUR: &str =
    "{ Prefix Modifier \"Girded\" (Tier: 2) }\n85(80-91)% increased Armour";
pub(super) const HYBRID: &str = "{ Prefix Modifier \"Octopus'\" (Tier: 2) }\n\
                      35(33-38)% increased Armour\n+40(33-41) to maximum Life";

fn armoured(shown: u32, mods: &str) -> String {
    helmet(81, mods).replace("Armour: 274", &format!("Armour: {shown}"))
}

pub(super) fn bow() -> String {
    BOW.replace("--------\nCorrupted", "")
}

const BASES: &str = r#"{"result":[{"id":"any","label":"Any","entries":[
    {"type":"Ultimate Life Flask"},{"type":"Ultimate Mana Flask"},{"type":"Ruby Charm"},
    {"type":"Sentinel Greathelm"},{"type":"Topaz Ring"},{"type":"Militant Bow"},
    {"type":"Sapphire"},{"type":"Waystone (Tier 15)"}]}]}"#;
const INSTANT: &str =
    "{ Prefix Modifier \"Effervescent\" (Tier: 2) }\n24(24-27)% of Recovery applied Instantly";
const FEWER_CHARGES: &str =
    "{ Suffix Modifier \"of the Distiller\" (Tier: 3) }\n24(26-24)% reduced Charges per use";

fn flask(class: &str, name: &str, mods: &str) -> String {
    format!(
        "Item Class: {class}\nRarity: Magic\n{name}\n--------\nQuality: +7% (augmented)\n\
         --------\nItem Level: 81\n--------\n{mods}\n"
    )
}

fn life_flask() -> String {
    let name = "Effervescent Ultimate Life Flask of the Distiller";
    flask("Life Flasks", name, &format!("{INSTANT}\n{FEWER_CHARGES}"))
}

fn magic_helmet(name: &str, mods: &str) -> String {
    let rare = "Rare\nGhoul Star\nSentinel Greathelm";
    helmet(81, mods).replace(rare, &format!("Magic\n{name}"))
}

pub(super) fn without_mods() -> Site {
    let stats = StatDefinitions::from_json(STATS).unwrap();
    let bases = ItemDefinitions::from_json(BASES).unwrap();
    let mut site = Site::stocked("", stats, bases);
    site.app.session_status = SessionCheck::Valid(None);
    site.checked(Duration::ZERO)
}

fn unpriced(text: &str) -> Site {
    let mut site = without_mods();
    site.app
        .offer_mods(ModDefinitions::from_json(MODS).unwrap());
    site.app.item_text = text.to_string();
    site
}

pub(super) fn priced(text: &str) -> Site {
    priced_with_rates(text, &[])
}

pub(super) fn priced_with_rates(text: &str, rates: &[(&'static str, f64)]) -> Site {
    let mut site = unpriced(text);
    site.stalls.lock().unwrap().rates = rates.to_vec();
    site.sells_for(1);
    site.app.start_price_check(&site.ctx);
    site.settle();
    site
}

impl Site {
    // `ids` listings that cost 1, 2, 3 and so on.
    pub(super) fn sells_for(&mut self, ids: usize) {
        let mut market = self.market.lock().unwrap();
        (market.ids, market.total) = (ids, ids as u64);
    }

    pub(super) fn copy(&mut self, text: &str) {
        self.app.item_text = text.to_string();
        self.app.start_price_check(&self.ctx);
        self.settle();
    }

    fn texts(&self, slot: Slot, search: &str) -> Vec<String> {
        let choices = self.app.choices(slot, search);
        let usual = choices
            .iter()
            .map(|(_, c)| c.tiers[c.default_tier().unwrap()].line());
        usual.collect()
    }

    fn find(&self, slot: Slot, wording: &str) -> usize {
        let choices = self.app.choices(slot, "");
        let found = choices
            .iter()
            .find(|(_, c)| c.tiers[0].line().ends_with(wording));
        found.unwrap_or_else(|| panic!("no `{wording}`")).0
    }

    pub(super) fn imagine_tier(&mut self, slot: Slot, wording: &str, number: u32) {
        let choice = self.find(slot, wording);
        let choices = self.app.choices(slot, "");
        let (_, known) = choices.iter().find(|(i, _)| *i == choice).unwrap();
        let tier = known.tiers.iter().position(|t| t.number() == number);
        self.app.imagine(slot, choice, tier.unwrap(), &self.ctx);
    }

    fn row(&self, label: &str) -> &StatFilterRow {
        self.shown(label).unwrap_or_else(|| panic!("no `{label}`"))
    }

    pub(super) fn shown(&self, label: &str) -> Option<&StatFilterRow> {
        self.app.filters.iter().find(|f| f.label == label)
    }

    fn min(&self, label: &str) -> &str {
        &self.row(label).min
    }

    pub(super) fn state(&self) -> Vec<(String, bool, String, String)> {
        let rows = self.app.filters.iter();
        rows.map(|f| (f.id.clone(), f.enabled, f.min.clone(), f.max.clone()))
            .collect()
    }

    pub(super) fn properties(&self) -> Vec<(&str, bool, &str, &str)> {
        let rows = self.app.equipment.iter();
        rows.map(|e| (e.key.as_str(), e.enabled, e.min.as_str(), e.max.as_str()))
            .collect()
    }

    fn defence(&self) -> (bool, &str, &str) {
        let (_, enabled, min, max) = self.properties()[0];
        (enabled, min, max)
    }

    fn modifier(&self, wording: &str) -> usize {
        let modifiers = &self.app.item.as_ref().unwrap().modifiers;
        let has = |m: &parser::Modifier| m.stats.iter().any(|s| s.ends_with(wording));
        modifiers.iter().position(has).unwrap()
    }

    pub(super) fn draw(&mut self) {
        self.frame(Vec::new());
    }

    fn pause_editing(&mut self) {
        let long_ago = Instant::now().checked_sub(FILTER_DEBOUNCE * 2).unwrap();
        self.app.filter_changed_at = long_ago;
    }
}

pub(super) fn price(amount: f64) -> trade_api::Price {
    trade_api::Price {
        type_: "~price".to_string(),
        amount,
        currency: "exalted".to_string(),
    }
}

#[test]
fn a_mod_is_added_at_the_low_end_of_tier_two() {
    let mut site = priced(HELMET);
    assert_eq!(site.app.free_slots(Affix::Prefix), 2);
    assert_eq!(site.app.free_slots(Affix::Suffix), 0);
    let life = site.find(PREFIX, "to maximum Life");
    assert_eq!(
        site.texts(PREFIX, "athlete"),
        ["+(140-159) to maximum Life"]
    );
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    let row = site.row(LIFE);
    assert_eq!((row.min.as_str(), row.enabled), ("140", true));
    assert_eq!(site.app.row_craft(row), RowCraft::Imagined(0));
    assert!(site.app.choices(PREFIX, "").iter().all(|(i, _)| *i != life));

    site.app.set_imagined_tier(0, 0, &site.ctx);
    assert_eq!(site.min(LIFE), "160");
}

#[test]
fn tiers_above_the_item_level_are_out_of_reach() {
    let site = priced(&helmet(50, ""));
    let usual = |search: &str| {
        let found = site.app.choices(PREFIX, search);
        let (_, choice) = found[0];
        choice.tiers[choice.default_tier().unwrap()].number()
    };
    assert_eq!(usual("rotund"), 4, "level 46 is the best this one reaches");
    assert_eq!(usual("hoarder"), 2);
    assert!(!site.app.choices(PREFIX, "rotund")[0].1.tiers[0].reachable);

    let mut site = priced(&helmet(50, ""));
    let life = site.find(PREFIX, "+(160-179) to maximum Life");
    site.app.imagine(PREFIX, life, 0, &site.ctx);
    assert!(!site.app.craft.any(), "nor can it be forced");

    let low = priced(&helmet(1, ""));
    let armour = low.app.choices(PREFIX, "% increased armour");
    assert!(armour.is_empty(), "nothing this low: {}", armour.len());
}

#[test]
fn a_search_needs_every_word() {
    let site = priced(HELMET);
    let hybrid = "(33-38)% increased Armour, +(33-41) to maximum Life";
    assert_eq!(site.texts(PREFIX, "life ARMOUR"), [hybrid]);
    assert_eq!(site.texts(PREFIX, "life").len(), 2);
    assert_eq!(site.texts(PREFIX, "life gibberish").len(), 0);
}

#[test]
fn a_group_is_used_once_and_free_again_for_a_swap() {
    let site = priced(&helmet(81, FIRE));
    let wording = "to Fire Resistance";
    let has = |slot| site.texts(slot, "fire resistance").len();
    assert_eq!(has(SUFFIX), 0, "already on the item");
    assert_eq!(has(Slot::Swap(site.modifier(wording))), 1);
    let swap = Slot::Swap(site.modifier(wording));
    let kinds = site.app.choices(swap, "");
    assert!(kinds.iter().all(|(_, c)| c.affix == Affix::Suffix));
}

#[test]
fn bringing_a_mod_back_takes_off_what_it_rules_out() {
    let mut site = priced(&helmet(81, FIRE));
    let fire = Slot::Swap(site.modifier("to Fire Resistance"));
    site.imagine_tier(fire, "to Strength", 2);
    site.imagine_tier(SUFFIX, "to Fire Resistance", 2);
    assert_eq!(site.min("#% to Fire Resistance"), "36");
    site.app.forget_imagined(0, &site.ctx);
    assert!(!site.app.craft.any());
    assert_eq!(site.min("#% to Fire Resistance"), "32");
    assert!(site.shown("# to Strength").is_none());
}

#[test]
fn equal_stats_share_a_row_and_its_sum() {
    let rarity = "{ Prefix Modifier \"Hoarder's\" (Tier: 1) }\n\
                  17(16-19)% increased Rarity of Items found";
    let mut site = priced(&helmet(81, rarity));
    let real = site.state();
    site.imagine_tier(SUFFIX, "Rarity of Items found", 1);
    assert_eq!(site.min(RARITY), "32", "17 and 15");
    site.app.set_imagined_tier(0, 1, &site.ctx);
    assert_eq!(site.min(RARITY), "28", "17 and 11");
    let rows = site.app.filters.iter().filter(|f| f.label == RARITY);
    assert_eq!(rows.count(), 1);

    let prefix = Slot::Swap(site.modifier("Rarity of Items found"));
    site.imagine_tier(prefix, "+(160-179) to maximum Life", 2);
    assert_eq!(site.min(RARITY), "11", "only the suffix is left");
    site.app.forget_all_imagined(&site.ctx);
    assert_eq!(site.state(), real);
}

#[test]
fn swapping_one_of_two_equal_stats_subtracts_only_its_part() {
    let mut site = priced(&helmet(81, &format!("{PLAIN_ARMOUR}\n{HYBRID}")));
    assert_eq!(site.min(ARMOUR), "120");
    let RowCraft::Swap(both) = site.app.row_craft(site.row(ARMOUR)) else {
        panic!("nothing to swap");
    };
    assert_eq!(both.len(), 2);
    site.imagine_tier(Slot::Swap(both[0]), "Armour, +(33-39) to maximum Mana", 2);
    assert_eq!(
        site.min(ARMOUR),
        "68",
        "35 of the real hybrid and 33 of the new one"
    );
    site.app.forget_imagined(0, &site.ctx);
    assert_eq!(site.min(ARMOUR), "120");
    site.imagine_tier(Slot::Swap(both[1]), "+(451-550) to Accuracy Rating", 2);
    assert_eq!(site.min(ARMOUR), "85");
    assert!(site.shown(LIFE).is_none(), "gone with the hybrid");
}

#[test]
fn a_hybrid_comes_and_goes_as_one() {
    let mut site = priced(HELMET);
    let real = site.state();
    site.imagine_tier(PREFIX, "Armour, +(42-49) to maximum Life", 2);
    for (label, min) in [(ARMOUR, "33"), (LIFE, "33")] {
        assert_eq!(site.min(label), min);
        assert_eq!(site.app.row_craft(site.row(label)), RowCraft::Imagined(0));
    }
    assert_eq!(site.min(EMPTY_PREFIXES), "1");
    site.app.forget_imagined(0, &site.ctx);
    assert_eq!(site.state(), real);
}

#[test]
fn a_minimum_roll_setting_scales_only_what_is_real() {
    let mut site = unpriced(HELMET);
    site.app.config.filter_min_percent = 50;
    site.app.start_price_check(&site.ctx);
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    assert_eq!(site.min(LIFE), "140");
    assert_eq!(site.min("#% to Fire Resistance"), "16");

    site.app.config.filter_min_percent = 100;
    site.app.reseed_filters(&site.ctx);
    assert_eq!(site.min(LIFE), "140", "a setting does not drop the mod");
    assert_eq!(site.min("#% to Fire Resistance"), "32");
}

#[test]
fn a_reduction_is_bounded_from_above() {
    let mut site = priced(&helmet(81, ""));
    site.imagine_tier(SUFFIX, "reduced Attribute Requirements", 2);
    let row = site.row("#% increased Attribute Requirements");
    assert_eq!((row.min.as_str(), row.max.as_str()), ("", "-30"));
}

#[test]
fn an_added_resistance_is_matched_like_a_real_one() {
    let mut site = priced(&helmet(81, PLAIN_ARMOUR));
    site.imagine_tier(SUFFIX, "to Cold Resistance", 2);
    let row = site.row("#% to Cold Resistance");
    assert!(row.enabled && trade_api::is_elemental_resistance(&row.id));
    assert_eq!(row.min, "36");
    let filters = site.app.detailed_filters();
    let sent = filters.stats.iter().find(|s| s.id == row.id).unwrap();
    assert_eq!((sent.enabled, sent.min), (true, Some(36.0)));
    assert_eq!(filters.resistance_mode, ResistanceMode::default());
}

#[test]
fn filled_slots_leave_the_empty_count() {
    let mut site = priced(HELMET);
    assert_eq!(site.min(EMPTY_PREFIXES), "2");
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    assert_eq!(site.min(EMPTY_PREFIXES), "1");
    site.imagine_tier(PREFIX, "+(125-149) to maximum Mana", 2);
    assert!(site.shown(EMPTY_PREFIXES).is_none());
    assert_eq!(site.app.free_slots(Affix::Prefix), 0);

    let armour = site.app.craft_pool("+(191-221) to Armour");
    site.app.imagine(PREFIX, armour, 1, &site.ctx);
    assert_eq!(site.app.free_slots(Affix::Prefix), 0, "no fourth prefix");
    assert!(site.shown("# to Armour").is_none());
    let fire = Slot::Swap(site.modifier("to Fire Resistance"));
    site.imagine_tier(fire, "to Strength", 1);
    assert!(site.shown(EMPTY_PREFIXES).is_none(), "a swap fills nothing");
    site.app.forget_all_imagined(&site.ctx);
    assert_eq!(site.min(EMPTY_PREFIXES), "2");
}

#[test]
fn what_the_user_typed_survives_the_mods() {
    let mut site = priced(HELMET);
    let at = |site: &Site, label: &str| {
        let rows = &site.app.filters;
        rows.iter().position(|f| f.label == label).unwrap()
    };
    let (rarity, fire) = (at(&site, RARITY), at(&site, "#% to Fire Resistance"));
    site.app.filters[rarity].min = "10".to_string();
    site.app.filters[fire].enabled = false;
    site.app.filters_edited();
    let edited = site.state();

    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    assert_eq!(site.min(RARITY), "10");
    assert!(!site.row("#% to Fire Resistance").enabled);
    let swap = Slot::Swap(site.modifier("Rarity of Items found"));
    site.imagine_tier(swap, "+(125-149) to maximum Mana", 2);
    assert!(site.shown(RARITY).is_none());
    site.app.forget_all_imagined(&site.ctx);
    assert_eq!(site.state(), edited);
}

#[test]
fn only_changeable_mods_of_changeable_rares_are_offered() {
    let site = priced(&helmet(81, &format!("{FROZEN}\n{PLAIN_ARMOUR}")));
    let fire = site.modifier("to Fire Resistance");
    assert_eq!(
        site.app.row_craft(site.row("#% to Fire Resistance")),
        RowCraft::None
    );
    assert!(matches!(
        site.app.row_craft(site.row(ARMOUR)),
        RowCraft::Swap(_)
    ));
    let mut site = site;
    let strength = site.app.craft_pool("+(31-33) to Strength");
    site.app.imagine(Slot::Swap(fire), strength, 1, &site.ctx);
    assert!(!site.app.craft.any());

    let real = helmet(81, FIRE);
    let unidentified = helmet(81, "Unidentified");
    let unique = real.replace("Rarity: Rare", "Rarity: Unique");
    let other = real.replace("Sentinel Greathelm", "Unheard Of");
    for text in [
        format!("{real}--------\nMirrored\n"),
        unidentified,
        unique,
        other,
    ] {
        let site = priced(&text);
        assert!(!site.app.craft.ready(), "{text}");
        assert_eq!(site.app.free_slots(Affix::Prefix), 0);
        let rows = site.app.filters.iter();
        assert!(rows
            .into_iter()
            .all(|f| site.app.row_craft(f) == RowCraft::None));
    }
}

#[test]
fn without_the_mod_data_nothing_is_offered() {
    let mut site = unpriced(HELMET);
    site.app.craft = crate::craft::Craft::default();
    site.app.start_price_check(&site.ctx);
    site.settle();
    assert!(!site.app.craft.ready());
    assert_eq!(site.app.free_slots(Affix::Prefix), 0);
    assert!(site.app.choices(PREFIX, "").is_empty());
    site.draw();

    let mods = ModDefinitions::from_json(MODS).unwrap();
    site.app.tx.send((0, Msg::Mods(mods))).unwrap();
    site.app.pump(&site.ctx);
    assert!(site.app.craft.ready(), "offered as soon as it has loaded");
    assert_eq!(site.app.free_slots(Affix::Prefix), 2);
    assert!(ModDefinitions::from_json("{}").is_none());
    assert!(ModDefinitions::from_json("not json").is_none());
}

#[test]
fn quick_changes_cost_one_search_and_undone_ones_none() {
    let mut site = priced(HELMET);
    site.draw();
    assert_eq!(site.requests().0, 1);
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    site.imagine_tier(PREFIX, "+(125-149) to maximum Mana", 2);
    site.app.set_imagined_tier(0, 0, &site.ctx);
    let fire = Slot::Swap(site.modifier("to Fire Resistance"));
    site.imagine_tier(fire, "to Strength", 1);
    site.draw();
    assert_eq!(site.app.query_gen, 1, "not before the pause");
    site.pause_editing();
    site.draw();
    site.draw();
    site.settle();
    assert_eq!(site.requests().0, 2);

    site.app.set_imagined_tier(0, 1, &site.ctx);
    site.app.set_imagined_tier(0, 0, &site.ctx);
    site.pause_editing();
    site.draw();
    site.settle();
    assert_eq!(site.requests().0, 2, "the same mods again");

    site.app.forget_all_imagined(&site.ctx);
    site.pause_editing();
    site.draw();
    site.settle();
    assert_eq!(site.requests().0, 2, "the real item was searched before");
}

#[test]
fn the_real_price_is_remembered_and_not_searched_again() {
    let mut site = priced(HELMET);
    assert_eq!(site.app.comparison(), None);
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    let waiting = Comparison {
        now: Some(price(1.0)),
        minutes: None,
        then: Outcome::Waiting,
    };
    assert_eq!(site.app.comparison().as_ref(), Some(&waiting));

    site.sells_for(9);
    site.app.rerun_query(&site.ctx);
    assert_eq!(site.app.comparison(), Some(waiting));
    site.settle();
    let both = Comparison {
        now: Some(price(1.0)),
        minutes: None,
        then: Outcome::Price(price(3.0)),
    };
    assert_eq!(site.app.comparison(), Some(both));

    site.app.forget_all_imagined(&site.ctx);
    assert_eq!(site.app.comparison(), None);
    let Phase::Done(found) = &site.app.phase else {
        panic!("the results are back");
    };
    assert_eq!(site.app.asking_price(found), Some(price(1.0)));
    assert_eq!(site.requests().0, 2);
}

#[test]
fn an_unfinished_imagined_search_does_not_replace_the_real_results() {
    let mut site = priced(HELMET);
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    site.sells_for(9);
    site.app.rerun_query(&site.ctx);
    site.app.forget_all_imagined(&site.ctx);
    assert!(matches!(site.app.phase, Phase::Done(_)));
    std::thread::sleep(Duration::from_millis(200));
    site.app.pump(&site.ctx);
    let Phase::Done(found) = &site.app.phase else {
        panic!("still there");
    };
    assert_eq!(site.app.asking_price(found), Some(price(1.0)));
}

#[test]
fn a_price_that_does_not_compare_is_not_shown() {
    let now = |site: &Site| site.app.comparison().unwrap().now;
    let mut site = priced(HELMET);
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    assert_eq!(now(&site), Some(price(1.0)));

    site.app.config.resistance_mode = ResistanceMode::Specific;
    site.app.filters_edited();
    assert_eq!(now(&site), None, "another way to match resistances");
    site.app.config.resistance_mode = ResistanceMode::default();
    site.app.filters_edited();
    assert_eq!(now(&site), Some(price(1.0)));

    site.app.config.league = "Standard".to_string();
    site.app.rerun_query(&site.ctx);
    site.settle();
    assert_eq!(now(&site), None, "another league");
    assert!(site.app.craft.any(), "the mods stay");
    site.app.forget_all_imagined(&site.ctx);
    assert!(site.app.filter_dirty, "nothing known to go back to");
}

#[test]
fn a_new_item_starts_clean_and_the_same_one_keeps_its_mods() {
    let mut site = priced(HELMET);
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    site.app.craft.open_picker(PREFIX);
    let (tx, rx) = channel();
    site.app.hotkey_rx = rx;
    let again = |text: &str| Hotkey::Item {
        text: text.to_string(),
    };
    tx.send(again(HELMET)).unwrap();
    site.app.pump(&site.ctx);
    assert!(site.app.craft.any() && site.app.craft.picker().is_none());

    site.copy(&helmet(81, FIRE));
    assert!(!site.app.craft.any() && site.app.craft.ready());
    assert_eq!(site.app.comparison(), None);
    assert!(site.shown(LIFE).is_none());
    site.copy(HELMET);
    assert!(site.shown(LIFE).is_none());
    site.copy("not an item");
    assert!(!site.app.craft.ready());
}

#[test]
fn imagined_mods_stay_out_of_everything_but_the_search() {
    let mut site = priced(HELMET);
    let modifiers = |site: &Site| site.app.item.as_ref().unwrap().modifiers.clone();
    let (real, link) = (modifiers(&site), site.app.craft_of_exile_url());
    let estimates = |site: &Site| {
        let asked = site.asked.lock().unwrap();
        asked.iter().filter(|p| p.contains("api.php")).count()
    };
    let before = estimates(&site);
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    site.app.rerun_query(&site.ctx);
    site.settle();
    assert_eq!(modifiers(&site), real);
    assert_eq!(site.app.item_text, HELMET);
    assert_eq!(site.app.craft_of_exile_url(), link);
    assert_eq!(estimates(&site), before);
}

#[test]
fn another_look_shows_the_real_item() {
    let mut site = priced(HELMET);
    let real = site.state();
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    site.app.look_changed(&site.ctx);
    assert!(!site.app.craft.any());
    assert_eq!(site.state(), real);
    assert!(!site.app.filter_dirty);
}

#[test]
fn escape_closes_the_picker_before_the_popup() {
    let mut site = priced(HELMET);
    let (tx, rx) = channel();
    site.app.hotkey_rx = rx;
    let closes = |site: &mut Site| {
        tx.send(Hotkey::Close).unwrap();
        site.app.pump(&site.ctx);
        site.app.take_close_request()
    };
    site.app.craft.open_picker(PREFIX);
    assert!(!closes(&mut site));
    assert!(site.app.craft.picker().is_none());
    assert!(closes(&mut site));

    site.app.craft.open_picker(PREFIX);
    site.app.craft.escape_picker();
    assert!(!closes(&mut site), "the same key press");
    assert!(closes(&mut site));

    site.app.craft.open_picker(PREFIX);
    site.app.alt_held = true;
    assert!(closes(&mut site), "Alt+Tab leaves for good");
}

#[test]
fn a_newer_version_is_announced_unless_switched_off() {
    let mut site = priced(HELMET);
    let app = &mut site.app;
    app.offer_update("0.0.1".to_string());
    assert_eq!(app.update_note(), None);
    app.offer_update("999.0.0".to_string());
    assert!(app.update_note().unwrap().contains("999.0.0"));
    app.config.update_check = false;
    assert_eq!(app.update_note(), None);
    assert_eq!(app.update_hint(), None);
}

#[test]
fn reading_the_keyboard_directly_is_explained_first() {
    let mut site = priced(HELMET);
    let app = &mut site.app;
    assert!(!app.direct_keys(|on| *on = true));
    assert!(app.asking_direct_keys.is_some());
    assert_eq!(app.config.key_source, platform::KeySource::X11);

    app.settings_close_requested = true;
    assert!(app.take_settings_close_request());
    assert!(app.asking_direct_keys.is_none());

    app.config.key_source = platform::KeySource::Evdev;
    assert!(app.direct_keys(|on| *on = false), "off needs no question");
    assert!(app.asking_direct_keys.is_none());
    assert_eq!(app.config.key_source, platform::KeySource::X11);
}

#[test]
fn a_defence_loses_what_is_swapped_out() {
    let mut site = priced(&armoured(507, PLAIN_ARMOUR));
    let plain = Slot::Swap(site.modifier("increased Armour"));
    site.imagine_tier(plain, "+(160-179) to maximum Life", 2);
    assert_eq!(site.defence(), (true, "274", ""));
    site.app.forget_imagined(0, &site.ctx);
    assert_eq!(site.defence(), (true, "507", ""));

    let mut site = priced(COAT);
    assert_eq!(site.defence(), (true, "1099", ""));
    let evasion = Slot::Swap(site.modifier("increased Evasion Rating"));
    site.imagine_tier(evasion, "to Evasion Rating", 2);
    assert_eq!(
        site.defence(),
        (true, "718", ""),
        "(451 + 147) at 20% quality"
    );
    site.imagine_tier(evasion, "increased Evasion Rating", 2);
    assert_eq!(
        site.defence(),
        (true, "1039", ""),
        "451, 92% and 20% quality"
    );
}

#[test]
fn a_defence_gains_what_is_added() {
    let mut site = priced(&helmet(81, FIRE));
    site.imagine_tier(PREFIX, "+(191-221) to Armour", 2);
    assert_eq!(site.defence(), (true, "434", ""));
    site.imagine_tier(PREFIX, "(92-100)% increased Armour", 2);
    assert_eq!(site.defence(), (true, "781", ""), "(274 + 160) and 80%");
    site.imagine_tier(PREFIX, "Armour, +(42-49) to maximum Life", 2);
    assert_eq!(site.defence(), (true, "924", ""), "the hybrid adds its 33%");
    site.app.set_imagined_tier(0, 0, &site.ctx);
    assert_eq!(site.defence(), (true, "990", ""), "(274 + 191) and 113%");
    site.app.forget_all_imagined(&site.ctx);
    assert_eq!(site.defence(), (true, "274", ""));
}

#[test]
fn a_hybrid_swapped_out_takes_its_share_of_the_defence() {
    let mut site = priced(&armoured(603, &format!("{PLAIN_ARMOUR}\n{HYBRID}")));
    let hybrid = Slot::Swap(site.modifier("to maximum Life"));
    site.imagine_tier(hybrid, "+(160-179) to maximum Life", 2);
    assert_eq!(site.defence(), (true, "507", ""));
    site.imagine_tier(hybrid, "Armour, +(33-39) to maximum Mana", 2);
    assert_eq!(site.defence(), (true, "597", ""), "85% and 33%");
}

#[test]
fn weapons_have_no_property_filter_to_go_wrong() {
    let mut site = priced(&bow());
    let sockets = [("rune_sockets", false, "2", "")];
    assert_eq!(site.properties(), sockets);
    let damage = Slot::Swap(site.modifier("% increased Physical Damage"));
    site.imagine_tier(damage, "to Accuracy Rating", 2);
    let speed = Slot::Swap(site.modifier("increased Attack Speed"));
    site.imagine_tier(speed, "to Dexterity", 2);
    assert_eq!(site.properties(), sockets);
    assert_eq!(site.app.applied_filters().equipment.len(), 0);
}

#[test]
fn a_defence_that_cannot_be_known_is_switched_off() {
    let mut site = priced(&armoured(275, PLAIN_ARMOUR));
    site.imagine_tier(SUFFIX, "to Strength", 1);
    assert_eq!(site.defence(), (true, "275", ""), "not touched by this one");
    let plain = Slot::Swap(site.modifier("increased Armour"));
    site.imagine_tier(plain, "+(160-179) to maximum Life", 2);
    assert_eq!(site.defence(), (false, "", ""), "no base gives 275");

    site.app.equipment[0].min = "150".to_string();
    site.app.filters_edited();
    site.app.set_imagined_tier(1, 0, &site.ctx);
    assert_eq!(site.defence(), (true, "150", ""), "typed since");
    site.app.forget_imagined(1, &site.ctx);
    assert_eq!(site.defence(), (true, "275", ""));
}

#[test]
fn an_edited_defence_keeps_the_edit() {
    let mut site = priced(COAT);
    let evasion = Slot::Swap(site.modifier("increased Evasion Rating"));
    site.app.equipment[0].min = "1000".to_string();
    site.app.equipment[0].max = "1200".to_string();
    site.app.filters_edited();
    site.imagine_tier(evasion, "to Evasion Rating", 2);
    assert_eq!(
        site.defence(),
        (true, "619", "819"),
        "381 less, like the seed"
    );
    site.app.equipment[0].min = "700".to_string();
    site.app.filters_edited();
    site.imagine_tier(evasion, "to Evasion Rating", 1);
    assert_eq!(site.defence(), (true, "736", "855"), "36 more");
    site.app.forget_all_imagined(&site.ctx);
    assert_eq!(site.defence(), (true, "1000", "1200"));

    site.app.equipment[0].enabled = false;
    site.app.filters_edited();
    site.imagine_tier(evasion, "to Evasion Rating", 2);
    assert!(!site.defence().0, "off stays off");
    site.app.forget_all_imagined(&site.ctx);
    site.app.equipment[0].min.clear();
    site.app.equipment[0].max.clear();
    site.app.filters_edited();
    site.imagine_tier(evasion, "to Evasion Rating", 2);
    assert_eq!(site.defence(), (false, "", ""), "and empty stays empty");
}

#[test]
fn going_back_to_the_real_defence_costs_no_search() {
    let mut site = priced(COAT);
    site.draw();
    let evasion = Slot::Swap(site.modifier("increased Evasion Rating"));
    site.imagine_tier(evasion, "to Evasion Rating", 2);
    let now = |site: &Site| site.app.comparison().unwrap().now;
    assert_eq!(now(&site), Some(price(1.0)));
    site.pause_editing();
    site.draw();
    site.settle();
    assert_eq!(site.requests().0, 2);
    let sent = &site.app.searched.equipment;
    assert_eq!((sent.len(), sent[0].min), (1, Some(718.0)));
    assert_eq!(now(&site), Some(price(1.0)));
    site.app.equipment[0].min = "700".to_string();
    site.app.filters_edited();
    assert_eq!(now(&site), Some(price(1.0)), "the real one is as it was");

    site.app.forget_all_imagined(&site.ctx);
    assert_eq!(site.defence(), (true, "1099", ""));
    assert!(!site.app.filter_dirty);
    site.pause_editing();
    site.draw();
    site.settle();
    assert_eq!(site.requests().0, 2);
}

#[test]
fn an_imagined_defence_follows_the_minimum_roll_setting() {
    let mut site = priced(HELMET);
    site.imagine_tier(PREFIX, "+(191-221) to Armour", 2);
    site.app.config.filter_min_percent = 50;
    site.app.reseed_filters(&site.ctx);
    assert_eq!(site.defence(), (true, "217", ""));
    site.app.forget_all_imagined(&site.ctx);
    assert_eq!(site.defence(), (true, "137", ""));
}

pub(super) const BELT: &str = include_str!("../../../parser/tests/items/rare_belt.txt");
pub(super) const BOOTS: &str = include_str!("../../../parser/tests/items/rare_boots.txt");

impl Site {
    pub(super) fn at(&self, label: &str) -> usize {
        let rows = &self.app.filters;
        rows.iter().position(|f| f.label == label).unwrap()
    }

    fn frame(&mut self, events: Vec<egui::Event>) {
        let size = egui::vec2(600.0, 1600.0);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        self.app.dress(&self.ctx, Surface::Popup);
        let app = &mut self.app;
        let out = self.ctx.clone().run_pass(input, |ctx| {
            app.show(ctx, Surface::Popup, 600.0);
        });
        out.drop_without_applying_deltas();
    }

    pub(super) fn click(&mut self, pos: egui::Pos2) {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for event in [egui::Event::PointerMoved(pos), button(true), button(false)] {
            self.frame(vec![event]);
        }
        self.frame(Vec::new());
    }

    pub(super) fn place(&mut self, id: egui::Id) -> egui::Pos2 {
        // What is read back is two frames old.
        for _ in 0..3 {
            self.draw();
        }
        self.ctx.read_response(id).expect("not drawn").rect.center()
    }

    pub(super) fn wait_out_the_delay(&mut self) {
        self.pause_editing();
        self.draw();
        self.draw();
        self.settle();
    }
}

#[test]
fn an_edited_empty_count_survives_an_added_mod() {
    let mut site = priced(HELMET);
    let row = site.at(EMPTY_PREFIXES);
    site.app.filters[row].min = "1".to_string();
    site.app.filters_edited();
    site.app.rerun_query(&site.ctx);
    site.settle();
    let edited = site.state();
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    assert_eq!(site.app.comparison().unwrap().now, Some(price(1.0)));
    site.app.forget_all_imagined(&site.ctx);
    assert_eq!(site.state(), edited);
    assert!(!site.app.filter_dirty);
}

#[test]
fn mods_that_change_nothing_in_the_search_show_its_price() {
    let done = Comparison {
        now: Some(price(1.0)),
        minutes: None,
        then: Outcome::Price(price(1.0)),
    };
    let mut site = priced(HELMET);
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    let life = site.at(LIFE);
    site.app.filters[life].enabled = false;
    site.app.filters_edited();
    assert_eq!(site.app.comparison(), Some(done.clone()));

    let mut site = priced(BOOTS);
    let speed = Slot::Swap(site.modifier("increased Movement Speed"));
    site.imagine_tier(speed, "increased Movement Speed", 1);
    assert_eq!(site.app.comparison(), Some(done));
}

#[test]
fn a_filter_off_by_default_comes_back_off() {
    let mut site = priced(BELT);
    let real = site.state();
    let regeneration = site.modifier("Life Regeneration per second");
    let label = "# Life Regeneration per second";
    assert!(!site.row(label).enabled);
    site.imagine_tier(Slot::Swap(regeneration), "Life Regeneration per second", 3);
    site.app.config.filter_min_percent = 90;
    site.app.reseed_filters(&site.ctx);
    site.app.config.filter_min_percent = 100;
    site.app.reseed_filters(&site.ctx);
    site.app.forget_all_imagined(&site.ctx);
    assert!(!site.row(label).enabled);
    assert_eq!(site.state(), real);
}

#[test]
fn another_tab_closes_the_picker() {
    let mut site = priced(HELMET);
    let button = site.place(egui::Id::unique(("add-mod", Affix::Prefix)));
    site.click(button);
    assert!(site.app.craft.picker().is_some());
    site.click(egui::pos2(205.0, 330.0));
    assert!(site.app.craft.picker().is_none());
}

#[test]
fn the_swap_button_closes_its_own_picker() {
    let mut site = priced(HELMET);
    let button = site.place(egui::Id::unique(("stat", 0)).with("swap"));
    site.click(button);
    assert!(site.app.craft.picker().is_some());
    site.click(button);
    assert!(site.app.craft.picker().is_none());
}

#[test]
fn a_late_session_verdict_reaches_the_remembered_search() {
    let mut site = unpriced(HELMET);
    site.app.session_status = SessionCheck::Checking;
    site.sells_for(1);
    site.app.start_price_check(&site.ctx);
    site.until(|app| matches!(app.phase, Phase::Done(_)));
    assert_eq!(site.app.results_anonymous, None);
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    site.app.rerun_query(&site.ctx);
    site.until(|app| matches!(app.phase, Phase::Done(_)));
    let verdict = Msg::SessionChecked(trade_api::SessionStatus::Invalid);
    let gen = site.app.session_gen;
    site.app.tx.send((gen, verdict)).unwrap();
    site.app.pump(&site.ctx);
    assert_eq!(site.app.results_anonymous, Some("expired or invalid"));
    site.app.forget_all_imagined(&site.ctx);
    assert!(!site.app.filter_dirty);
    assert_eq!(site.app.results_anonymous, Some("expired or invalid"));
}

#[test]
fn an_answered_search_is_not_sent_again() {
    let mut site = priced(HELMET);
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    site.wait_out_the_delay();
    site.app.set_imagined_tier(0, 0, &site.ctx);
    site.wait_out_the_delay();
    assert_eq!(site.requests().0, 3);
    site.app.set_imagined_tier(0, 1, &site.ctx);
    site.wait_out_the_delay();
    assert_eq!(site.requests().0, 3, "an earlier tier");
    site.app.forget_all_imagined(&site.ctx);
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    site.wait_out_the_delay();
    assert_eq!(site.requests().0, 3, "the same mod again");
}

#[test]
fn equal_requests_are_one_search() {
    let mut site = priced(&helmet(81, PLAIN_ARMOUR));
    assert_eq!(site.app.config.resistance_mode, ResistanceMode::Fungible);
    site.imagine_tier(SUFFIX, "to Fire Resistance", 2);
    site.wait_out_the_delay();
    site.app.forget_all_imagined(&site.ctx);
    site.imagine_tier(SUFFIX, "to Cold Resistance", 2);
    site.wait_out_the_delay();
    assert_eq!(site.requests().0, 2, "any element matches either");
    site.app.config.resistance_mode = ResistanceMode::Specific;
    site.app.filters_edited();
    site.wait_out_the_delay();
    assert_eq!(site.requests().0, 3);
}

#[test]
fn an_answer_is_reused_for_ten_minutes_and_the_real_one_always() {
    let mut site = priced(HELMET);
    site.sells_for(5);
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    site.wait_out_the_delay();
    site.app.forget_all_imagined(&site.ctx);
    site.app.answers.age_by(Duration::from_mins(11));
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    assert!(site.app.filter_dirty);
    site.wait_out_the_delay();
    assert_eq!(site.requests().0, 3, "too old");
    site.app.answers.age_by(Duration::from_hours(5));
    site.app.forget_all_imagined(&site.ctx);
    assert!(!site.app.filter_dirty);
    site.wait_out_the_delay();
    assert_eq!(site.requests().0, 3, "the real item");
    site.app.rerun_query(&site.ctx);
    site.settle();
    assert_eq!(site.requests().0, 4, "Search always searches");
}

#[test]
fn few_answers_are_kept_and_the_real_one_is_among_them() {
    let mut site = priced(HELMET);
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    let life = site.at(LIFE);
    for min in 1..=20 {
        site.app.filters[life].min = min.to_string();
        site.app.filters_edited();
        site.wait_out_the_delay();
    }
    assert_eq!(site.requests().0, 21);
    assert_eq!(site.app.answers.count(), 16);
    site.app.forget_all_imagined(&site.ctx);
    assert!(!site.app.filter_dirty);
    assert_eq!(site.requests().0, 21);
}

#[test]
fn a_reused_answer_brings_its_pages() {
    let mut site = unpriced(HELMET);
    site.sells_for(34);
    site.app.start_price_check(&site.ctx);
    site.settle();
    site.turn_to(1);
    let second = site.sellers();
    site.sells_for(5);
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    site.wait_out_the_delay();
    assert_eq!(site.page(), None);
    site.app.forget_all_imagined(&site.ctx);
    let before = site.requests();
    assert_eq!(site.page(), Some(0));
    site.turn_to(1);
    assert_eq!(site.sellers(), second);
    assert_eq!(site.requests(), before);
}

#[test]
fn a_league_and_an_item_have_their_own_answers() {
    let mut site = priced(HELMET);
    site.app.config.league = "Hardcore".to_string();
    site.app.filter_dirty = true;
    assert!(!site.app.recall_answer(true, &site.ctx));
    site.copy(&helmet(81, FIRE));
    assert_eq!(site.app.answers.count(), 1);
}

#[test]
fn the_now_price_tells_its_age_after_ten_minutes() {
    let mut site = priced(HELMET);
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    let minutes = |site: &Site| site.app.comparison().unwrap().minutes;
    assert_eq!(minutes(&site), None);
    site.app.answers.age_by(Duration::from_mins(9));
    assert_eq!(minutes(&site), None);
    site.app.answers.age_by(Duration::from_mins(16));
    assert_eq!(minutes(&site), Some(25));
    site.wait_out_the_delay();
    assert_eq!(minutes(&site), Some(25), "the other search is no refresh");

    site.app.forget_all_imagined(&site.ctx);
    site.app.rerun_query(&site.ctx);
    site.settle();
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    assert_eq!(minutes(&site), None);
}

#[test]
fn every_mod_behind_a_shared_row_is_in_reach() {
    let mut site = priced(&helmet(81, ""));
    site.imagine_tier(PREFIX, "Rarity of Items found", 1);
    site.imagine_tier(SUFFIX, "Rarity of Items found", 1);
    let (own, imagined) = (Vec::new(), vec![0, 1]);
    let shared = RowCraft::Shared { own, imagined };
    assert_eq!(site.app.row_craft(site.row(RARITY)), shared);
    site.app.craft.open_row_picker(shared);
    let first = egui::Id::unique(("shared-mod", 0_usize));
    let button = site.place(first.with(1_usize));
    site.click(button);
    assert_eq!(site.app.imagined_tiers(0).unwrap().0, 1);
    assert_eq!(site.app.imagined_tiers(1).unwrap().0, 0);
    assert!(site.app.craft.picker().is_some());
    let button = site.place(first.with("forget"));
    site.click(button);
    assert_eq!(
        site.app.row_craft(site.row(RARITY)),
        RowCraft::Imagined(0),
        "the suffix is left"
    );
    assert_eq!(site.min(RARITY), "15");

    let mut site = priced(&helmet(
        81,
        "{ Prefix Modifier \"Hoarder's\" (Tier: 1) }\n\
         17(16-19)% increased Rarity of Items found",
    ));
    let own = vec![site.modifier("Rarity of Items found")];
    site.imagine_tier(SUFFIX, "Rarity of Items found", 1);
    let imagined = vec![0];
    let shared = RowCraft::Shared { own, imagined };
    assert_eq!(site.app.row_craft(site.row(RARITY)), shared);
}

#[test]
fn commas_of_a_mod_are_not_line_ends() {
    let site = priced(HELMET);
    let hybrid = "Armour, +(42-49) to maximum Life";
    let choice = site.find(PREFIX, hybrid);
    let choices = site.app.choices(PREFIX, "");
    let (_, choice) = choices.iter().find(|(i, _)| *i == choice).unwrap();
    assert_eq!(choice.tiers[0].text.lines().count(), 2);
    for (_, choice) in &choices {
        for tier in &choice.tiers {
            let stats = &tier.modifier.stats;
            assert_eq!(tier.text.lines().count(), stats.len(), "{}", tier.text);
        }
    }
}

#[test]
fn an_added_mod_is_brought_into_view_once() {
    let mut site = priced(HELMET);
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    site.draw();
    assert_eq!(site.app.craft.take_unseen(), None);
}

pub(super) struct Dice(pub(super) u64);

impl Dice {
    pub(super) fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides.max(1) as u64) as usize
    }
}

fn edit_one(site: &mut Site, dice: &mut Dice, rows: &[usize]) {
    if rows.is_empty() {
        return;
    }
    let row = &mut site.app.filters[rows[dice.roll(rows.len())]];
    match dice.roll(3) {
        0 => row.enabled = !row.enabled,
        1 => row.min = dice.roll(60).to_string(),
        _ => row.max = (60 + dice.roll(60)).to_string(),
    }
    site.app.filters_edited();
}

#[test]
fn whatever_is_tried_the_real_item_comes_back() {
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
    let armour = helmet(81, &format!("{PLAIN_ARMOUR}\n{HYBRID}\n{FIRE}"));
    for text in [HELMET, &armour, COAT, BELT, BOOTS] {
        let mut site = priced(text);
        for _ in 0..8 {
            let all: Vec<usize> = (0..site.app.filters.len()).collect();
            edit_one(&mut site, &mut dice, &all);
            if let Some(defence) = site.app.equipment.first_mut() {
                defence.min = (100 + dice.roll(900)).to_string();
                site.app.filters_edited();
            }
            site.app.rerun_query(&site.ctx);
            site.settle();
            let (real, properties) = (site.state(), format!("{:?}", site.properties()));
            let Phase::Done(found) = &site.app.phase else {
                panic!("no result");
            };
            let now = site.app.asking_price(found);
            let sent = site.requests().0;
            for _ in 0..12 {
                let count = site.app.item.as_ref().unwrap().modifiers.len();
                let slot = match dice.roll(count + 4) {
                    i if i < count => Slot::Swap(i),
                    i if i % 2 == 0 => PREFIX,
                    _ => SUFFIX,
                };
                let choices = site.app.choices(slot, "");
                let known: Vec<_> = choices.iter().map(|(i, c)| (*i, c.tiers.len())).collect();
                match dice.roll(6) {
                    0 => site.app.forget_imagined(dice.roll(3), &site.ctx),
                    1 => site
                        .app
                        .set_imagined_tier(dice.roll(3), dice.roll(4), &site.ctx),
                    2 => {
                        let imagined = |f| !site.app.row_craft(f).imagined().is_empty();
                        let rows = site.app.filters.iter().enumerate();
                        let rows = rows.filter(|(_, f)| imagined(f)).map(|(i, _)| i);
                        let rows: Vec<usize> = rows.collect();
                        edit_one(&mut site, &mut dice, &rows);
                    }
                    _ if known.is_empty() => {}
                    _ => {
                        let (choice, tiers) = known[dice.roll(known.len())];
                        let tier = dice.roll(tiers);
                        site.app.imagine(slot, choice, tier, &site.ctx);
                    }
                }
                if let Some(prices) = site.app.comparison() {
                    assert_eq!(prices.now, now, "the real search is recognised");
                }
            }
            if dice.roll(2) == 0 {
                site.app.forget_all_imagined(&site.ctx);
            }
            while site.app.craft.any() {
                site.app.forget_imagined(0, &site.ctx);
            }
            assert_eq!(site.state(), real);
            assert_eq!(format!("{:?}", site.properties()), properties);
            assert!(!site.app.filter_dirty);
            assert_eq!(site.requests().0, sent);
        }
    }
}

#[test]
fn both_mods_of_a_flask_can_be_swapped() {
    let mut site = priced(&life_flask());
    let real = site.state();
    let (instant, charges) = (
        "#% of Recovery applied Instantly",
        "#% increased Charges per use",
    );
    for label in [instant, charges] {
        let craft = site.app.row_craft(site.row(label));
        assert!(matches!(craft, RowCraft::Swap(_)), "{label}");
    }
    let prefix = Slot::Swap(site.modifier("applied Instantly"));
    site.imagine_tier(prefix, "increased Amount Recovered", 2);
    assert!(site.shown(instant).is_none());
    assert_eq!(site.min("#% increased Amount Recovered"), "71");

    let suffix = Slot::Swap(site.modifier("reduced Charges per use"));
    site.imagine_tier(suffix, "reduced Charges per use", 2);
    let row = site.row(charges);
    assert_eq!((row.min.as_str(), row.max.as_str()), ("", "-27"));
    site.draw();

    site.app.forget_all_imagined(&site.ctx);
    assert_eq!(site.state(), real);
}

#[test]
fn a_flask_has_room_for_one_mod_of_each_kind() {
    for (class, name, mods) in [
        ("Life Flasks", "Effervescent Ultimate Life Flask", INSTANT),
        ("Mana Flasks", "Effervescent Ultimate Mana Flask", INSTANT),
        (
            "Charms",
            "Analyst's Ruby Charm",
            "{ Prefix Modifier \"Analyst's\" (Tier: 4) }\n22(21-25)% increased Duration",
        ),
    ] {
        let mut site = priced(&flask(class, name, mods));
        assert_eq!(site.app.free_slots(Affix::Prefix), 0, "{class}");
        assert_eq!(site.app.free_slots(Affix::Suffix), 1, "{class}");
        assert!(site.shown("# Empty Suffix Modifiers").is_none());
        site.imagine_tier(SUFFIX, "increased Charges gained", 2);
        assert_eq!(site.min("#% increased Charges gained"), "55", "{class}");
        assert_eq!(site.app.free_slots(Affix::Suffix), 0, "{class}");
    }
}

#[test]
fn a_magic_item_of_any_name_has_room_for_one_mod_of_each_kind() {
    let both = format!("{PLAIN_ARMOUR}\n{FIRE}");
    for (name, mods, open) in [
        ("Sentinel Greathelm", "", (1, 1)),
        ("Girded Sentinel Greathelm", PLAIN_ARMOUR, (0, 1)),
        ("Sentinel Greathelm of the Volcano", FIRE, (1, 0)),
        (
            "Exceptional Girded Sentinel Greathelm of the Volcano",
            &both,
            (0, 0),
        ),
    ] {
        let site = priced(&magic_helmet(name, mods));
        assert!(site.app.craft.ready(), "{name}");
        let free = [Affix::Prefix, Affix::Suffix].map(|affix| site.app.free_slots(affix));
        assert_eq!(free, [open.0, open.1], "{name}");
    }
    for (class, name) in [
        ("Rings", "Topaz Ring"),
        ("Bows", "Militant Bow"),
        ("Jewels", "Sapphire"),
    ] {
        let site = priced(&flask(class, name, ""));
        assert!(!site.texts(PREFIX, "").is_empty(), "{class}");
        assert!(!site.texts(SUFFIX, "").is_empty(), "{class}");
    }
}

#[test]
fn a_magic_item_is_searched_as_before_until_a_mod_is_imagined() {
    let text = magic_helmet("Sentinel Greathelm of the Volcano", FIRE);
    let mut plain = without_mods();
    plain.sells_for(1);
    plain.copy(&text);
    let mut site = priced(&text);
    assert!(site.app.craft.ready() && !plain.app.craft.ready());
    assert_eq!(site.app.applied_filters(), plain.app.applied_filters());
    assert_eq!(site.state(), plain.state());

    site.imagine_tier(PREFIX, "increased Armour", 2);
    assert_eq!(site.app.rarity_filter, "magic");
    assert!(site.shown(EMPTY_PREFIXES).is_none());
    assert_eq!(site.app.free_slots(Affix::Prefix), 0);
    let swap = Slot::Swap(site.modifier("to Fire Resistance"));
    site.imagine_tier(swap, "to Strength", 2);
    assert!(site.shown("#% to Fire Resistance").is_none());

    site.app.forget_all_imagined(&site.ctx);
    assert_eq!(site.app.applied_filters(), plain.app.applied_filters());
}

#[test]
fn a_sealed_magic_item_or_one_without_mods_cannot_be_changed() {
    let helmet = magic_helmet("Sentinel Greathelm of the Volcano", FIRE);
    let waystone = flask("Waystones", "Waystone (Tier 15)", "");
    for text in [
        format!("{helmet}--------\nMirrored\n"),
        format!("{helmet}--------\nSanctified\n"),
        format!("{helmet}--------\nUnmodifiable\n"),
        magic_helmet("Sentinel Greathelm", "Unidentified"),
        waystone,
    ] {
        assert!(!priced(&text).app.craft.ready(), "{text}");
    }
}
