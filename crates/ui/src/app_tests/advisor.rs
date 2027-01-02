use serde_json::{json, Value};
use trade_api::{Affix, ModDefinitions, ResistanceMode};

use super::craft::PREFIX;
use super::craft::{
    bow, helmet, price, priced, priced_with_rates, without_mods, Dice, BELT, BOOTS, COAT, FIRE,
    HYBRID, MODS, PLAIN_ARMOUR,
};
use super::*;
use crate::advisor::{AdvisorState, Idea, Suggestion, Unready};
use crate::craft::{Imagined, Outcome, Slot};

const SCOUT: &str = "trade_filters";
const LIFE: &str = "explicit.stat_3299347043";
const MANA: &str = "explicit.stat_1050105434";
const ACCURACY: &str = "explicit.stat_803737631";
const ARMOUR: &str = "explicit.stat_3484657501";
const ARMOUR_RAISED: &str = "explicit.stat_1062208444";
const HALF_USED: &str = "X-Rate-Limit-Policy: s\r\nX-Rate-Limit-Rules: Ip\r\n\
                         X-Rate-Limit-Ip: 10:60:60\r\nX-Rate-Limit-Ip-State: 6:60:0\r\n";

fn listing(amount: f64, currency: &str, mods: &[&str]) -> Value {
    let mut hashes = json!({});
    for id in mods {
        let group = &mut hashes[id.split('.').next().unwrap()];
        let known = group.as_array().cloned().unwrap_or_default();
        *group = [known, vec![json!([id, [0]])]].concat().into();
    }
    json!({
        "id": "x",
        "item": {"extended": {"hashes": hashes}},
        "listing": {
            "account": {"name": "Seller"},
            "price": {"type": "~price", "amount": amount, "currency": currency},
        },
    })
}

fn about(parts: &[&str]) -> Stall {
    Stall {
        about: parts.iter().map(ToString::to_string).collect(),
        status: "200 OK",
        headers: "",
        listings: Vec::new(),
        total: 0,
    }
}

impl Stall {
    fn sells(mut self, listings: Vec<Value>) -> Self {
        self.total = listings.len();
        self.listings = listings;
        self
    }

    fn at(self, amount: f64, currency: &str) -> Self {
        self.sells(vec![listing(amount, currency, &[]); 3])
    }

    fn fails(mut self, status: &'static str) -> Self {
        self.status = status;
        self
    }
}

impl Site {
    fn open(&self, stall: Stall) {
        self.stalls.lock().unwrap().open.push(stall);
    }

    // Dearer versions of the item, one for each list of mods.
    fn dearer_have(&self, mods: &[&[&str]]) {
        let listings = mods.iter().map(|mods| listing(9.0, "exalted", mods));
        self.open(about(&[SCOUT]).sells(listings.collect()));
    }

    fn close(&self, closed: bool) {
        self.stalls.lock().unwrap().closed = closed;
    }

    fn bodies(&self) -> Vec<Value> {
        let stalls = self.stalls.lock().unwrap();
        let read = |body: &String| serde_json::from_str(body).unwrap();
        stalls.searched.iter().map(read).collect()
    }

    fn advise(&mut self) {
        self.app.start_advisor(&self.ctx);
        self.until(|app| !app.advisor.running());
    }

    fn until_tried(&mut self, count: usize) {
        self.until(|app| app.suggestions().len() == count);
    }

    fn advised(&self) -> Vec<&str> {
        self.app.suggestions().iter().map(|s| s.text).collect()
    }

    fn suggested(&self, part: &str) -> Suggestion<'_> {
        let all = self.app.suggestions();
        let found = all.into_iter().find(|s| s.text.ends_with(part));
        found.unwrap_or_else(|| panic!("no `{part}`"))
    }

    fn pick(&mut self, part: &str) {
        let id = self.suggested(part).id;
        self.app.pick_suggestion(id, &self.ctx);
    }

    fn picked(&self) -> Vec<&str> {
        let all = self.app.suggestions();
        all.iter().filter(|s| s.picked).map(|s| s.text).collect()
    }

    fn shown_price(&self) -> Option<trade_api::Price> {
        let Phase::Done(found) = &self.app.phase else {
            return None;
        };
        self.app.asking_price(found)
    }

    fn screen(&self) -> String {
        let app = &self.app;
        let rows = app.filters.iter().map(|f| (&f.label, &f.mods, f.only));
        let rows: Vec<_> = rows.collect();
        format!(
            "{:?} {:?} {rows:?} {:?} {:?} {} {} {:?}",
            self.state(),
            self.properties(),
            app.unfilterable_mods,
            app.filter_texts,
            app.filter_dirty,
            app.craft.version(),
            app.craft.mods(),
        )
    }
}

// Life is worth 5, mana 2 and flat armour 9, in Exalted.
fn stocked() -> Site {
    let site = priced(HELMET);
    site.dearer_have(&[&[LIFE], &[LIFE, MANA], &[ARMOUR]]);
    site.open(about(&[LIFE]).at(5.0, "exalted"));
    site.open(about(&[MANA]).at(2.0, "exalted"));
    site.open(about(&[ARMOUR]).at(9.0, "exalted"));
    site
}

const BY_GAIN: [&str; 7] = [
    "+(191-221) to Armour",
    "+(160-179) to maximum Life",
    "(39-42)% increased Armour, +(42-49) to maximum Life",
    "+(125-149) to maximum Mana",
    "(39-42)% increased Armour, +(33-39) to maximum Mana",
    "+(451-550) to Accuracy Rating",
    "(92-100)% increased Armour",
];

#[test]
fn mods_are_ranked_by_what_they_add_to_the_price() {
    let mut site = stocked();
    assert_eq!(site.app.advisor_state(), None);
    assert!(site.app.can_start_advisor());
    site.advise();
    assert_eq!(site.app.advisor_state(), Some(AdvisorState::Finished));
    assert_eq!(site.app.advisor_baseline(), Some(price(1.0)));
    assert_eq!(site.advised(), BY_GAIN);
    let life = site.suggested("maximum Life");
    assert_eq!((life.affix, life.tier), (Affix::Prefix, 1));
    assert_eq!(life.outcome, Outcome::Price(price(5.0)));
    assert_eq!((life.gain, life.listings), (Some(4.0), 3));
    assert!(!life.few_listings && !life.picked);
    assert_eq!(
        site.requests(),
        (9, 9),
        "the item, the scout and seven mods"
    );
}

#[test]
fn one_request_follows_the_other() {
    let mut site = stocked();
    site.advise();
    let asked = site.asked.lock().unwrap();
    let trade = asked.iter().filter(|p| p.contains("/trade2/"));
    let kinds: Vec<bool> = trade.map(|p| p.contains("/search/")).collect();
    assert_eq!(kinds.len(), 18);
    assert!(kinds.chunks(2).all(|pair| pair == [true, false]));
}

#[test]
fn results_stream_in_while_the_scan_runs() {
    let mut site = stocked();
    site.close(true);
    site.app.start_advisor(&site.ctx);
    assert!(site.app.advisor.running() && site.app.suggestions().is_empty());
    let looking = AdvisorState::LookingForIdeas;
    assert_eq!(site.app.advisor_state(), Some(looking));
    site.close(false);
    site.until_tried(1);
    site.until(|app| matches!(app.advisor_state(), Some(AdvisorState::Trying { .. })));
    let Some(AdvisorState::Trying { number, of }) = site.app.advisor_state() else {
        unreachable!();
    };
    assert!(number >= 2 && of == 7, "{number} of {of}");
    site.until(|app| !app.advisor.running());
}

fn first_stat(idea: &Idea) -> String {
    format!("explicit.{}", idea.gives[0].stats[0])
}

// An item with room for all mods, and those of them with a stat of their own.
fn open_helmet(count: usize) -> (Site, Vec<(usize, String)>) {
    let mut site = priced(&helmet(81, ""));
    site.app.start_advisor(&site.ctx);
    let known = site.app.advisor.ideas();
    site.app.drop_advice();
    let gives = |idea: &Idea, stat: &String| idea.gives.iter().any(|g| g.stats.contains(stat));
    let with = |stat: &String| known.iter().filter(|k| gives(k, stat)).count();
    let alone = |i: &usize| known[*i].gives.len() == 1 && with(&known[*i].gives[0].stats[0]) == 1;
    let found = (0..known.len()).filter(alone).take(count);
    let found = found.map(|i| (i, first_stat(&known[i]))).collect();
    (site, found)
}

#[test]
fn the_mods_most_dearer_items_have_are_tried_first_and_ten_at_once() {
    let (mut site, wanted) = open_helmet(9);
    let votes = [1, 3, 1, 2, 1, 1, 1, 1, 1];
    let has = |on: usize| -> Vec<&str> {
        let voted = wanted.iter().zip(votes).filter(|(_, votes)| on < *votes);
        voted.map(|((_, id), _)| id.as_str()).collect()
    };
    site.dearer_have(&[&has(0), &has(1), &has(2)]);
    site.advise();
    let order = [1, 3, 0, 2, 4, 5, 6, 7, 8].map(|i: usize| wanted[i].0);
    assert_eq!(site.app.advisor.queue()[..9], order);
    assert_eq!(site.app.suggestions().len(), 10);
}

#[test]
fn mods_that_cheap_items_have_too_are_tried_last() {
    let (mut site, wanted) = open_helmet(3);
    let [common, rare, cheap] = [0, 1, 2].map(|i| wanted[i].1.as_str());
    let alike = [&[common, cheap][..], &[common, cheap], &[common]];
    let alike = alike.map(|mods| listing(1.0, "exalted", mods));
    site.open(about(&[]).sells(alike.to_vec()));
    site.app.rerun_query(&site.ctx);
    site.settle();
    site.stalls.lock().unwrap().open.clear();
    site.dearer_have(&[&[common, rare], &[common], &[common, cheap]]);
    site.advise();
    let queue = site.app.advisor.queue();
    assert_eq!(queue[0], wanted[1].0);
    let last = |at: usize| queue.iter().position(|id| *id == wanted[at].0).unwrap();
    assert!(
        last(2) > 10,
        "a third have it, of the cheap ones two thirds"
    );
}

#[test]
fn ideas_come_from_dearer_and_from_much_dearer_items() {
    let mut site = priced(HELMET);
    let much = r#""price":{"min":4"#;
    site.open(about(&[SCOUT, much]).sells(vec![listing(9.0, "exalted", &[MANA]); 2]));
    let mut some = about(&[SCOUT]).sells(vec![listing(2.0, "exalted", &[LIFE])]);
    some.total = 500;
    site.open(some);
    site.advise();
    let prices: Vec<Value> = site.bodies()[1..3]
        .iter()
        .map(|b| b["query"]["filters"]["trade_filters"]["filters"]["price"].clone())
        .collect();
    assert_eq!(prices, [json!({"min": 1.5}), json!({"min": 4})]);
    let known = site.app.advisor.ideas();
    let queue = site.app.advisor.queue();
    assert_eq!([0, 1].map(|at| first_stat(&known[queue[at]])), [MANA, LIFE]);
    assert_eq!(site.requests().0, 1 + 2 + 7);
}

#[test]
fn more_mods_are_tried_on_request_without_looking_for_ideas_again() {
    let (mut site, wanted) = open_helmet(1);
    site.dearer_have(&[&[wanted[0].1.as_str()]]);
    site.app.try_more(&site.ctx);
    assert_eq!(site.app.advisor_state(), None);
    site.advise();
    let queue = site.app.advisor.queue();
    let all = queue.len();
    assert!((11..20).contains(&all), "{all}");
    assert_eq!(site.app.untried_mods(), all - 10);
    let first: Vec<String> = site.advised().iter().map(ToString::to_string).collect();
    let sent = site.requests().0;
    site.app.try_more(&site.ctx);
    assert_eq!(site.app.untried_mods(), 0, "those after these");
    let state = site.app.advisor_state();
    assert_eq!(
        state,
        Some(AdvisorState::Trying {
            number: 11,
            of: all
        })
    );
    site.app.try_more(&site.ctx);
    site.until(|app| !app.advisor.running());
    assert_eq!(site.app.advisor.queue(), queue);
    assert_eq!(site.requests().0, sent + all - 10);
    let found = site.app.suggestions();
    assert_eq!(found.len(), all);
    assert!(first.iter().all(|f| found.iter().any(|s| s.text == f)));
    assert!(found.iter().all(|s| s.outcome != Outcome::Failed), "kept");
    site.app.try_more(&site.ctx);
    assert_eq!(site.app.advisor_state(), Some(AdvisorState::Finished));
}

#[test]
fn a_stopped_scan_can_go_on() {
    let (mut site, _) = open_helmet(0);
    site.app.start_advisor(&site.ctx);
    site.until_tried(2);
    site.close(true);
    site.app.stop_advisor();
    let tried = site.app.suggestions().len();
    let all = site.app.advisor.queue().len();
    assert_eq!(site.app.untried_mods(), all - tried);
    site.close(false);
    site.app.try_more(&site.ctx);
    site.until(|app| !app.advisor.running());
    assert_eq!(site.app.suggestions().len(), (tried + 10).min(all));
}

#[test]
fn wanted_mods_are_followed_by_the_others() {
    let mut site = priced(HELMET);
    site.dearer_have(&[&[MANA], &[MANA, ACCURACY], &["explicit.unheard_of"]]);
    site.advise();
    let known = site.app.advisor.ideas();
    let queue = site.app.advisor.queue();
    assert_eq!(queue.len(), known.len());
    let stat = |at: usize| first_stat(&known[queue[at]]);
    assert_eq!([stat(0), stat(1)], [MANA, ACCURACY]);
    assert!(queue[2..].is_sorted());
}

#[test]
fn without_ideas_the_mods_are_tried_in_their_own_order() {
    let in_order: Vec<usize> = (0..7).collect();
    let mut site = priced(HELMET);
    site.dearer_have(&[]);
    site.advise();
    assert_eq!(site.app.advisor.queue(), in_order);

    let mut site = priced(HELMET);
    site.open(about(&[SCOUT]).fails("500 Internal Server Error"));
    site.advise();
    assert_eq!(site.app.advisor.queue(), in_order);
    assert_eq!(site.app.advisor_state(), Some(AdvisorState::Finished));
}

#[test]
fn a_stat_the_item_has_gets_a_vote_only_for_one_more_mod_of_it() {
    let first = |hashes: &[Value]| {
        let mut site = priced(&helmet(81, HYBRID));
        let sold = |hashes: &Value| {
            let mut listing = listing(9.0, "exalted", &[]);
            listing["item"]["extended"]["hashes"]["explicit"] = hashes.clone();
            listing
        };
        site.open(about(&[SCOUT]).sells(hashes.iter().map(sold).collect()));
        site.advise();
        let known = site.app.advisor.ideas();
        known[site.app.advisor.queue()[0]].text.clone()
    };
    let (life, mana) = ("+(160-179) to maximum Life", "+(125-149) to maximum Mana");
    let own = json!([[LIFE, [0]]]);
    let other = json!([[LIFE, [0]], [MANA, [1]]]);
    assert_eq!(first(&[own.clone(), own, other.clone()]), mana);
    let more = json!([[LIFE, [0, 1]]]);
    assert_eq!(first(&[more.clone(), more, other]), life);
    let broken = [
        json!([[LIFE]]),
        json!([[LIFE, 7]]),
        json!([7, []]),
        json!([[MANA]]),
    ];
    assert_eq!(first(&broken), mana);
}

#[test]
fn a_mod_gets_votes_wherever_the_site_files_it() {
    for source in ["explicit", "fractured", "desecrated", "crafted"] {
        let filed = LIFE.replace("explicit", source);
        let mut site = priced(HELMET);
        let mut dearer = listing(9.0, "exalted", &[&filed]);
        dearer["item"]["extended"]["hashes"][source] = json!([[filed, null]]);
        site.open(about(&[SCOUT]).sells(vec![dearer]));
        site.advise();
        let first = &site.app.advisor.ideas()[site.app.advisor.queue()[0]];
        assert_eq!(first.text, "+(160-179) to maximum Life", "{source}");
    }
    for source in ["implicit", "rune", "enchant"] {
        let mut site = priced(HELMET);
        let filed = ACCURACY.replace("explicit", source);
        site.dearer_have(&[&[&filed]]);
        site.advise();
        assert!(site.app.advisor.queue().is_sorted(), "{source} is no vote");
    }
}

#[test]
fn a_mod_the_item_has_counts_wherever_it_came_from() {
    for source in ["Fractured", "Desecrated", "Crafted"] {
        let own = HYBRID.replace("Prefix", &format!("{source} Prefix"));
        let filed = LIFE.replace("explicit", &source.to_lowercase());
        let mut site = priced(&helmet(81, &own));
        site.dearer_have(&[&[&filed], &[&filed], &[&filed, MANA], &[&filed, LIFE, MANA]]);
        site.advise();
        let ideas = site.app.advisor.ideas();
        let queue = site.app.advisor.queue();
        let first = [0, 1].map(|at| first_stat(&ideas[queue[at]]));
        assert_eq!(first, [MANA, LIFE], "{source}");
    }
}

#[test]
fn prefixes_and_suffixes_take_turns_when_filling_up() {
    let mut site = priced(&helmet(81, ""));
    site.dearer_have(&[]);
    site.advise();
    let known = site.app.advisor.ideas();
    let queue = site.app.advisor.queue();
    let slots: Vec<Slot> = queue.iter().map(|i| known[*i].imagined.slot).collect();
    assert_eq!(slots[..10], [PREFIX, Slot::Free(Affix::Suffix)].repeat(5));
    for half in [0, 1] {
        let own: Vec<usize> = queue[..10].iter().skip(half).step_by(2).copied().collect();
        assert!(own.is_sorted(), "{own:?}");
    }
}

#[test]
fn a_mod_of_two_stats_needs_both() {
    let mut site = priced(HELMET);
    site.dearer_have(&[&[ARMOUR_RAISED, LIFE], &[ARMOUR_RAISED]]);
    site.advise();
    let known = site.app.advisor.ideas();
    let queue = site.app.advisor.queue();
    let texts: Vec<&str> = queue.iter().map(|i| known[*i].text.as_str()).collect();
    assert_eq!(texts[0], "(92-100)% increased Armour", "on both");
    assert_eq!(texts[1], "+(160-179) to maximum Life");
    assert_eq!(
        texts[2],
        "(39-42)% increased Armour, +(42-49) to maximum Life"
    );
}

#[test]
fn mods_that_are_searched_alike_are_tried_once() {
    let mut site = priced(&helmet(81, PLAIN_ARMOUR));
    let (fire, cold) = ("explicit.stat_3372524247", "explicit.stat_4220027924");
    site.dearer_have(&[&[fire, cold, LIFE], &[cold, MANA], &[cold]]);
    let elements = |site: &Site| -> Vec<String> {
        let (known, queue) = (site.app.advisor.ideas(), site.app.advisor.queue());
        let texts = queue.iter().map(|id| known[*id].text.clone());
        let one = |t: &String| {
            ["Fire", "Cold", "Lightning"]
                .iter()
                .any(|e| t.ends_with(&format!("{e} Resistance")))
        };
        texts.filter(one).collect()
    };
    site.advise();
    assert_eq!(elements(&site), ["+(36-40)% to Cold Resistance"]);

    site.app.config.resistance_mode = ResistanceMode::Specific;
    site.app.filters_edited();
    site.app.rerun_query(&site.ctx);
    site.settle();
    site.advise();
    assert_eq!(elements(&site).len(), 3);
}

#[test]
fn dearer_items_are_looked_for_with_or_without_room() {
    let mut site = priced(HELMET);
    let row = site.at("# Empty Prefix Modifiers");
    site.app.filters[row].enabled = true;
    site.app.filters_edited();
    site.app.rerun_query(&site.ctx);
    site.settle();
    site.advise();
    let bodies = site.bodies();
    let mut wanted = bodies[1].clone();
    let text = |body: &Value| body.to_string();
    assert!(text(&wanted).contains("number_of_empty_prefix_mods"));
    let enabled = |f: &&crate::model::StatFilterRow| f.enabled && !f.id.contains("number_of_empty");
    let own: Vec<String> = site
        .app
        .filters
        .iter()
        .filter(enabled)
        .map(|f| f.id.clone())
        .collect();
    assert_eq!(own.len(), 4);
    let asked = &bodies[2]["query"]["stats"];
    assert_eq!(asked.as_array().unwrap().len(), 1);
    assert_eq!(
        (&asked[0]["type"], &asked[0]["value"]),
        (&json!("count"), &json!({"min": 2}))
    );
    let ids: Vec<&str> = asked[0]["filters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect();
    assert!(
        own.iter().all(|id| ids.contains(&id.as_str())),
        "half of its own mods"
    );
    wanted["query"]["stats"] = asked.clone();
    let floor = json!({"min": 1.5});
    wanted["query"]["filters"]["trade_filters"] = json!({"filters": {"price": floor}});
    assert_eq!(bodies[2], wanted);
    assert!(!text(&bodies[2]).contains("number_of_empty"));
    assert!(text(&bodies[3]).contains("number_of_empty"));
}

fn scouted_price(site: &mut Site) -> Option<Value> {
    site.app.start_advisor(&site.ctx);
    let scouts = matches!(
        site.app.advisor_state(),
        Some(AdvisorState::LookingForIdeas)
    );
    if !scouts {
        return None;
    }
    let asked = site.bodies().len();
    site.until(|app| !app.suggestions().is_empty());
    let price = &site.bodies()[asked.min(2)]["query"]["filters"]["trade_filters"];
    Some(price["filters"]["price"].clone())
}

#[test]
fn a_price_range_of_the_user_bounds_the_scout() {
    let scout = |min: &str, max: &str, currency: &str| {
        let mut site = priced_with_rates(HELMET, &[("chaos", 0.5)]);
        site.until(|app| app.in_exalted("chaos").is_some());
        let filter = &mut site.app.price_filter;
        (filter.min, filter.max) = (min.to_string(), max.to_string());
        filter.currency = currency.to_string();
        site.app.filters_edited();
        site.app.rerun_query(&site.ctx);
        site.settle();
        scouted_price(&mut site)
    };
    let most = Some(json!({"min": 1.5, "max": 20, "option": "exalted"}));
    assert_eq!(scout("", "20", "exalted"), most);
    assert_eq!(
        scout("1", "20", ""),
        Some(json!({"min": 1.5, "max": 20})),
        "any currency"
    );
    let least = Some(json!({"min": 4, "option": "exalted"}));
    assert_eq!(scout("4", "", "exalted"), least);
    let exact = Some(json!({"min": 1.5, "max": 1.5, "option": "exalted"}));
    assert_eq!(scout("", "1.5", "exalted"), exact);
    assert_eq!(
        scout("", "1.4", "exalted"),
        None,
        "nothing dearer is allowed"
    );
    let chaos = Some(json!({"min": 3, "max": 20, "option": "chaos"}));
    assert_eq!(scout("", "20", "chaos"), chaos);
    assert_eq!(
        scout("", "", "chaos"),
        Some(json!({"min": 3, "option": "chaos"}))
    );
    assert_eq!(scout("", "20", "divine"), None, "worth nobody knows");
}

#[test]
fn dearer_items_are_looked_for_in_every_currency_once_the_rate_is_known() {
    let scout = |rates: &[(&'static str, f64)]| {
        let mut site = priced_with_rates(HELMET, rates);
        site.open(about(&[]).at(4.0, "regal"));
        site.app.rerun_query(&site.ctx);
        site.settle();
        site.until(|app| rates.is_empty() || app.in_exalted("regal").is_some());
        scouted_price(&mut site)
    };
    assert_eq!(scout(&[("regal", 0.25)]), Some(json!({"min": 1.5})));
    let unknown = Some(json!({"min": 6, "option": "regal"}));
    assert_eq!(scout(&[]), unknown);
}

// Without its first two prefixes and its first suffix.
fn roomy(text: &str) -> String {
    let mut out = String::new();
    let (mut prefixes, mut suffixes, mut skipping) = (0, 0, false);
    for line in text.lines() {
        if line.starts_with(['{', '-']) {
            prefixes += usize::from(line.contains("Prefix Modifier"));
            suffixes += usize::from(line.contains("Suffix Modifier"));
            skipping = line.contains("Prefix Modifier") && prefixes <= 2
                || line.contains("Suffix Modifier") && suffixes == 1;
        }
        if !skipping {
            out += line;
            out += "\n";
        }
    }
    out
}

#[test]
fn starting_a_scan_changes_nothing_on_screen() {
    let worn = helmet(81, &format!("{HYBRID}\n{FIRE}"));
    for text in [HELMET, &worn, &roomy(COAT)] {
        let mut site = priced(text);
        site.imagine_tier(PREFIX, "", 1);
        let min = &mut site.app.filters[0].min;
        *min = "3".to_string();
        site.app.filters_edited();
        site.app.rerun_query(&site.ctx);
        site.settle();
        let (before, shown) = (site.screen(), site.shown_price());
        site.close(true);
        site.app.start_advisor(&site.ctx);
        assert_eq!(site.screen(), before);
        assert!(!site.app.advisor.ideas().is_empty());
        site.close(false);
        site.until(|app| !app.advisor.running());
        assert_eq!(site.screen(), before);
        assert_eq!(site.shown_price(), shown);
    }
}

fn edit_something(site: &mut Site, dice: &mut Dice) {
    let row = dice.roll(site.app.filters.len());
    let row = &mut site.app.filters[row];
    match dice.roll(3) {
        0 => row.enabled = !row.enabled,
        1 => row.min = dice.roll(60).to_string(),
        _ => row.max = (60 + dice.roll(60)).to_string(),
    }
    if let Some(defence) = site.app.equipment.first_mut() {
        defence.min = (100 + dice.roll(900)).to_string();
    }
    site.app.filters_edited();
}

#[test]
fn a_mod_is_searched_as_if_it_was_imagined_by_hand() {
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
    let armour = helmet(81, &format!("{PLAIN_ARMOUR}\n{FIRE}"));
    let worn = [BELT, BOOTS, COAT, &bow()].map(roomy);
    for text in [HELMET, &armour]
        .into_iter()
        .chain(worn.iter().map(String::as_str))
    {
        let mut site = priced(text);
        let mut compared = 0;
        for round in 0..4 {
            edit_something(&mut site, &mut dice);
            if round == 2 {
                let free = |affix: &Affix| site.app.free_slots(*affix) > 0;
                let free = [Affix::Prefix, Affix::Suffix].into_iter().find(free);
                let slot = Slot::Free(free.unwrap());
                let choice = site.app.choices(slot, "")[0].0;
                site.app.imagine(slot, choice, 1, &site.ctx);
                edit_something(&mut site, &mut dice);
            }
            site.app.rerun_query(&site.ctx);
            site.settle();
            site.app.start_advisor(&site.ctx);
            let known = site.app.advisor.ideas();
            compared += known.len();
            for idea in known {
                let before = site.app.laid();
                let Imagined { slot, choice, tier } = idea.imagined;
                site.app.imagine(slot, choice, tier, &site.ctx);
                assert_eq!(site.app.current_search().as_ref(), Some(&idea.search));
                assert_eq!(site.app.detailed_filters(), idea.filters, "{}", idea.text);
                site.app.lay_back(before);
            }
        }
        assert!(compared > 10, "{compared} for {text}");
    }
}

#[test]
fn a_picked_suggestion_shows_its_results_without_a_request() {
    let mut site = stocked();
    let real = site.state();
    site.advise();
    let sent = site.requests();
    for (part, amount) in [("maximum Life", 5.0), ("maximum Mana", 2.0)] {
        site.pick(part);
        assert_eq!(site.picked(), [site.suggested(part).text]);
        assert_eq!(site.shown_price(), Some(price(amount)));
        assert_eq!(site.app.craft.mods().len(), 1, "the other one is replaced");
        assert!(!site.app.filter_dirty);
        assert_eq!(site.advised(), BY_GAIN, "the list stays");
    }
    assert_eq!(site.app.comparison().unwrap().now, Some(price(1.0)));
    site.pick("maximum Mana");
    assert!(site.picked().is_empty() && !site.app.craft.any());
    assert_eq!((site.state(), site.shown_price()), (real, Some(price(1.0))));
    site.wait_out_the_delay();
    assert_eq!(site.requests(), sent);
}

#[test]
fn picking_does_not_disturb_a_running_scan() {
    let mut site = stocked();
    site.app.start_advisor(&site.ctx);
    site.until_tried(1);
    site.close(true);
    let first = site.advised()[0].to_string();
    site.pick(&first);
    assert!(site.app.advisor.running());
    site.close(false);
    site.until(|app| !app.advisor.running());
    assert_eq!(site.advised(), BY_GAIN);
    assert_eq!(site.picked(), [first]);
    assert_eq!(site.requests().0, 9);
}

#[test]
fn a_pick_goes_back_to_filters_of_mods_that_were_imagined_before() {
    let mut site = priced(HELMET);
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    let room = site.at("# Empty Prefix Modifiers");
    site.app.filters[room].enabled = true;
    site.app.filters_edited();
    site.app.rerun_query(&site.ctx);
    site.settle();
    let before = site.state();
    site.advise();
    let sent = site.requests();
    site.pick("maximum Mana");
    assert!(site.shown("# Empty Prefix Modifiers").is_none());
    site.pick("to Armour");
    assert!(!site.app.filter_dirty);
    site.pick("to Armour");
    assert_eq!(site.state(), before);
    assert!(!site.app.filter_dirty);
    assert_eq!(site.app.craft.mods().len(), 1);
    assert_eq!(site.requests(), sent);
}

#[test]
fn a_pick_can_be_changed_by_hand() {
    let mut site = stocked();
    site.advise();
    site.pick("maximum Life");
    site.app.set_imagined_tier(0, 1, &site.ctx);
    assert!(
        site.picked().is_empty(),
        "another tier than the suggested one"
    );
    assert_eq!(site.advised(), BY_GAIN);
    let life = site.at("# to maximum Life");
    site.app.filters[life].min = "100".to_string();
    site.app.filters_edited();
    assert_eq!(site.advised(), BY_GAIN);

    site.pick("maximum Life");
    assert_eq!(site.picked(), ["+(160-179) to maximum Life"]);
    assert_eq!(site.shown_price(), Some(price(5.0)));
    site.app.forget_imagined(0, &site.ctx);
    assert_eq!(site.picked(), [] as [&str; 0]);
    assert_eq!(site.advised(), BY_GAIN);
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    assert!(
        site.app.suggestions().is_empty(),
        "not one of the suggestions"
    );
}

#[test]
fn whatever_changes_the_search_clears_the_suggestions() {
    type Edit = fn(&mut Site);
    let edits: [(&str, Edit); 9] = [
        ("a filter", |site| {
            site.app.filters[0].min = "5".to_string();
            site.app.filters_edited();
        }),
        ("a misc filter", |site| {
            site.app.misc[0].state = trade_api::MiscState::Include;
            site.app.filters_edited();
        }),
        ("the price", |site| {
            site.app.price_filter.max = "50".to_string();
            site.app.filters_edited();
        }),
        ("how rolls match", |site| {
            site.app.config.resistance_mode = ResistanceMode::Specific;
            site.app.filters_edited();
        }),
        ("the listings setting", |site| {
            site.app.config.trade_status = "any".to_string();
            site.app.rerun_query(&site.ctx);
        }),
        ("the minimum roll", |site| {
            site.app.config.filter_min_percent = 90;
            site.app.reseed_filters(&site.ctx);
        }),
        ("the league", |site| {
            site.app.config.league = "Standard".to_string();
            site.app.rerun_query(&site.ctx);
        }),
        ("another mod", |site| {
            site.imagine_tier(PREFIX, "+(451-550) to Accuracy Rating", 2);
        }),
        ("the look", |site| site.app.look_changed(&site.ctx)),
    ];
    for (what, edit) in edits {
        for pick in [false, true] {
            let mut site = stocked();
            site.app.start_advisor(&site.ctx);
            site.until_tried(1);
            if pick {
                let id = site.app.suggestions()[0].id;
                site.app.pick_suggestion(id, &site.ctx);
            }
            edit(&mut site);
            assert_eq!(site.app.advisor_state(), None, "{what}");
            assert!(site.app.suggestions().is_empty(), "{what}");
        }
    }
}

#[test]
fn a_late_answer_of_a_cleared_scan_is_ignored() {
    let late = |site: &Site, gen: u64| {
        let found = trade_api::PriceCheck {
            query_id: "late".to_string(),
            ids: Vec::new(),
            total: 0,
            listings: Vec::new(),
            simplified: false,
        };
        let late = Msg::Advised(Box::new(Ok(found)));
        site.app.tx.send((gen, late)).unwrap();
    };
    let mut site = stocked();
    site.close(true);
    site.app.start_advisor(&site.ctx);
    let old = site.app.advisor.gen();
    site.app.item_text = helmet(81, FIRE);
    site.app.start_price_check(&site.ctx);
    assert_eq!(site.app.advisor_state(), None);
    late(&site, old);
    site.app.pump(&site.ctx);
    assert_eq!(site.app.advisor_state(), None);
    site.close(false);
    site.settle();

    site.close(true);
    site.app.start_advisor(&site.ctx);
    late(&site, old);
    site.app.pump(&site.ctx);
    assert_eq!(
        site.app.advisor_state(),
        Some(AdvisorState::LookingForIdeas)
    );
    site.close(false);
}

#[test]
fn a_league_changed_without_a_search_gets_no_answers_of_the_old_one() {
    let mut site = stocked();
    site.close(true);
    site.app.start_advisor(&site.ctx);
    site.app.config.league = "Standard".to_string();
    site.close(false);
    site.until(|app| !app.advisor.running());
    assert_eq!(site.app.advisor_state(), None);
}

#[test]
fn stopping_keeps_what_was_found() {
    let mut site = stocked();
    site.app.start_advisor(&site.ctx);
    site.until_tried(1);
    site.close(true);
    let found = site.advised()[0].to_string();
    site.app.stop_advisor();
    assert_eq!(site.app.advisor_state(), Some(AdvisorState::Stopped));
    site.close(false);
    std::thread::sleep(Duration::from_millis(100));
    site.app.pump(&site.ctx);
    assert_eq!(site.advised(), [found.as_str()]);
    site.pick(&found);
    assert_eq!(site.picked(), [found]);
    assert!(!site.app.filter_dirty);
    site.app.stop_advisor();
    assert_eq!(site.app.advisor_state(), Some(AdvisorState::Stopped));
}

#[test]
fn asking_again_counts_the_picked_mod_as_part_of_the_item() {
    let mut site = priced(HELMET);
    site.dearer_have(&[&[LIFE], &[MANA], &[ARMOUR]]);
    site.open(about(&[LIFE, MANA]).at(12.0, "exalted"));
    site.open(about(&[LIFE, ARMOUR]).at(7.0, "exalted"));
    site.open(about(&[LIFE]).at(5.0, "exalted"));
    site.open(about(&[MANA]).at(2.0, "exalted"));
    site.advise();
    site.pick("maximum Life");
    site.advise();
    assert_eq!(site.app.advisor_baseline(), Some(price(5.0)));
    assert!(site.picked().is_empty(), "it is part of the item now");
    let mana = site.suggested("maximum Mana");
    assert_eq!(
        (mana.outcome, mana.gain),
        (Outcome::Price(price(12.0)), Some(7.0))
    );
    assert!(!site.advised().contains(&"+(160-179) to maximum Life"));

    site.pick("maximum Mana");
    assert_eq!(site.shown_price(), Some(price(12.0)));
    assert!(!site.app.can_start_advisor(), "no room is left");
    site.pick("maximum Mana");
    assert_eq!(site.shown_price(), Some(price(5.0)));
    assert!(site.app.can_start_advisor());
}

#[test]
fn a_scan_needs_a_price_and_room() {
    let mut site = priced(HELMET);
    site.app.filters[0].min = "5".to_string();
    site.app.filters_edited();
    assert!(!site.app.can_start_advisor(), "not searched yet");
    site.app.start_advisor(&site.ctx);
    assert_eq!(site.app.advisor_state(), None);
    site.app.rerun_query(&site.ctx);
    assert!(!site.app.can_start_advisor(), "not answered yet");
    site.settle();
    assert!(site.app.can_start_advisor());

    site.open(about(&[]));
    site.app.rerun_query(&site.ctx);
    site.settle();
    assert!(!site.app.can_start_advisor(), "nobody sells one");

    let full = priced(super::craft::BOW);
    assert!(!full.app.can_start_advisor());
}

#[test]
fn an_old_price_has_to_be_searched_again_before_a_scan() {
    let mut site = stocked();
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    site.app.answers.age_by(Duration::from_mins(11));
    site.app.forget_all_imagined(&site.ctx);
    assert_eq!(site.shown_price(), Some(price(1.0)));
    assert_eq!(site.app.advisor_unready(), Some(Unready::OldPrice));
    site.app.start_advisor(&site.ctx);
    assert_eq!(site.app.advisor_state(), None);
    site.app.rerun_query(&site.ctx);
    assert_eq!(site.app.advisor_unready(), Some(Unready::NoPrice));
    site.settle();
    assert_eq!(site.app.advisor_unready(), None);
}

#[test]
fn mods_that_load_after_the_first_search_lead_to_another_one() {
    let mut site = without_mods();
    site.sells_for(1);
    let speed = "{ Suffix Modifier \"of Acclaim\" (Tier: 1) — Attack, Speed }\n\
                 17(17-19)% increased Attack Speed\n";
    let sword = bow()
        .replace(speed, "")
        .replace("Militant Bow", "Greatsword");
    site.copy(&sword.replace("Class: Bows", "Class: Two Hand Swords"));
    assert_eq!(site.app.advisor_unready(), Some(Unready::NoRoom));
    site.app
        .offer_mods(ModDefinitions::from_json(MODS).unwrap());
    assert!(site.app.filter_dirty && !site.app.can_start_advisor());
    site.wait_out_the_delay();
    assert!(site.app.can_start_advisor());
    site.app.start_advisor(&site.ctx);
    assert!(site.app.advisor.running());

    let mut site = without_mods();
    site.sells_for(1);
    site.copy(HELMET);
    site.app
        .offer_mods(ModDefinitions::from_json(MODS).unwrap());
    assert!(!site.app.filter_dirty, "nothing to search for again");
    assert!(site.app.can_start_advisor());
}

#[test]
fn being_turned_away_ends_the_scan_and_keeps_what_was_found() {
    for status in ["429 Too Many Requests", "503 Just a moment"] {
        let mut site = priced(HELMET);
        site.dearer_have(&[&[LIFE, MANA, ARMOUR], &[LIFE]]);
        site.open(about(&[LIFE]).at(5.0, "exalted"));
        let mut away = about(&[]).fails(status);
        if status.starts_with("503") {
            away.headers = "cf-mitigated: challenge\r\n";
        }
        site.open(away);
        site.advise();
        let Some(AdvisorState::EndedEarly(why)) = site.app.advisor_state() else {
            panic!("{status}");
        };
        assert!(why.contains(&status[..3]), "{why}");
        assert_eq!(site.advised(), ["+(160-179) to maximum Life"]);
        assert_eq!(site.requests().0, 4, "no retry");
    }
}

#[test]
fn a_failure_is_marked_and_two_in_a_row_end_the_scan() {
    let broken = "500 Internal Server Error";
    let mut site = priced(HELMET);
    site.dearer_have(&[
        &[LIFE, MANA, ARMOUR, ACCURACY],
        &[LIFE, MANA, ARMOUR],
        &[LIFE, MANA],
        &[LIFE],
    ]);
    site.open(about(&[LIFE]).fails(broken));
    site.open(about(&[ARMOUR]).fails(broken));
    site.open(about(&[MANA]).at(2.0, "exalted"));
    site.open(about(&[ACCURACY]).fails(broken));
    site.advise();
    let Some(AdvisorState::EndedEarly(why)) = site.app.advisor_state() else {
        panic!("went on");
    };
    assert!(why.contains("500"), "{why}");
    let texts = site.advised();
    assert_eq!(texts.len(), 4);
    assert_eq!(texts[0], "+(125-149) to maximum Mana");
    assert_eq!(site.suggested("maximum Life").outcome, Outcome::Failed);

    site.stalls.lock().unwrap().open[1] = about(&[LIFE]).at(5.0, "exalted");
    site.pick("maximum Life");
    assert!(site.app.filter_dirty, "searched like any other mod");
    site.wait_out_the_delay();
    assert_eq!(site.picked(), ["+(160-179) to maximum Life"]);
    assert_eq!(site.suggested("maximum Life").gain, Some(4.0));
}

#[test]
fn prices_in_other_currencies_are_compared_in_exalted() {
    let mut site = priced_with_rates(HELMET, &[("chaos", 0.5), ("divine", 300.0)]);
    site.dearer_have(&[&[LIFE, MANA, ARMOUR, ACCURACY, ARMOUR_RAISED]]);
    site.open(about(&[ARMOUR_RAISED, LIFE]));
    site.open(about(&[ARMOUR_RAISED, MANA]).sells(vec![listing(8.0, "chaos", &[])]));
    site.open(about(&[LIFE]).at(40.0, "chaos"));
    site.open(about(&[MANA]).at(2.0, "divine"));
    site.open(about(&[ARMOUR]).at(900.0, "mirror"));
    site.open(about(&[ACCURACY]).fails("500 Internal Server Error"));
    site.open(about(&[ARMOUR_RAISED]).at(50.0, "exalted"));
    site.advise();
    site.until(|app| {
        ["chaos", "divine"]
            .iter()
            .all(|id| app.in_exalted(id).is_some())
    });
    let found = site.app.suggestions();
    let told: Vec<_> = found
        .iter()
        .map(|s| (s.text, s.gain, s.few_listings))
        .collect();
    assert_eq!(
        told,
        [
            ("+(125-149) to maximum Mana", Some(599.0), false),
            ("(92-100)% increased Armour", Some(49.0), false),
            ("+(160-179) to maximum Life", Some(19.0), false),
            (
                "(39-42)% increased Armour, +(33-39) to maximum Mana",
                Some(3.0),
                true
            ),
            ("+(191-221) to Armour", None, false),
            ("+(451-550) to Accuracy Rating", None, false),
            (
                "(39-42)% increased Armour, +(42-49) to maximum Life",
                None,
                false
            ),
        ]
    );
    let outcome = |at: usize| &found[at].outcome;
    assert!(matches!(outcome(4), Outcome::Price(p) if p.currency == "mirror"));
    assert_eq!(
        (outcome(5), outcome(6)),
        (&Outcome::Failed, &Outcome::Unpriced)
    );
}

#[test]
fn picking_a_suggestion_keeps_the_gains_of_all_the_others() {
    let rates = [("regal", 0.25), ("annul", 80.0), ("chaos", 0.5)];
    let mut site = priced_with_rates(HELMET, &rates);
    site.dearer_have(&[&[LIFE, MANA, ARMOUR]]);
    site.open(about(&[ARMOUR_RAISED]));
    site.open(about(&[LIFE]).at(5.0, "exalted"));
    site.open(about(&[MANA]).at(2.0, "annul"));
    site.open(about(&[ARMOUR]).at(9.0, "chaos"));
    site.open(about(&[]).at(4.0, "regal"));
    site.app.rerun_query(&site.ctx);
    site.settle();
    site.advise();
    site.until(|app| app.suggestions()[..3].iter().all(|s| s.gain.is_some()));
    let gains = |site: &Site| -> Vec<(String, Option<f64>)> {
        let all = site.app.suggestions().into_iter().take(3);
        all.map(|s| (s.text.to_string(), s.gain)).collect()
    };
    let before = gains(&site);
    let told: Vec<f64> = before.iter().filter_map(|(_, gain)| *gain).collect();
    assert_eq!(told, [636.0, 16.0, 14.0], "in Regal");
    for (part, currency) in [
        ("maximum Mana", "annul"),
        ("maximum Life", "exalted"),
        ("to Armour", "chaos"),
    ] {
        site.pick(part);
        assert_eq!(gains(&site), before, "{part} at once");
        site.until(|app| app.rates.as_ref().is_some_and(|r| r.currency == currency));
        assert_eq!(gains(&site), before, "{part}");
        let worth = |id| site.app.worth(id, 1.0)[0].1;
        assert!(worth(currency).is_some());
        assert_eq!(worth("regal"), None, "only what is on screen is converted");
    }
}

#[test]
fn rates_of_another_league_are_not_used() {
    let mut site = priced_with_rates(HELMET, &[("chaos", 0.5)]);
    site.until(|app| app.in_exalted("chaos").is_some());
    site.app.config.league = "Standard".to_string();
    assert_eq!(site.app.in_exalted("chaos"), None);
    site.app.config.league = "Mirage".to_string();
    assert_eq!(site.app.in_exalted("chaos"), Some(0.5));
}

#[test]
fn another_way_to_price_ranks_again_without_a_request() {
    let mut site = priced(HELMET);
    let asks = |prices: [f64; 3]| prices.map(|p| listing(p, "exalted", &[])).to_vec();
    site.dearer_have(&[&[LIFE, MANA, ARMOUR]]);
    site.open(about(&[LIFE]).sells(asks([2.0, 2.0, 9.0])));
    site.open(about(&[MANA]).sells(asks([1.0, 8.0, 9.0])));
    site.open(about(&[ARMOUR]).sells(asks([1.0, 1.0, 1.0])));
    site.app.config.pricing = "median".to_string();
    site.advise();
    assert_eq!(site.advised()[0], "+(125-149) to maximum Mana");
    let sent = site.requests();
    site.app.config.pricing = "p25".to_string();
    site.stalls.lock().unwrap().open.clear();
    assert_eq!(site.suggested("maximum Life").gain, Some(1.0));
    assert_eq!(site.requests(), sent);
}

#[test]
fn a_scan_leaves_half_of_the_limit_and_does_not_look_rate_limited() {
    let mut site = priced(HELMET);
    let mut scout = about(&[SCOUT]).sells(vec![listing(9.0, "exalted", &[LIFE])]);
    scout.headers = HALF_USED;
    site.open(scout);
    site.app.start_advisor(&site.ctx);
    let waits = |app: &QuickModeApp| app.client.background_wait().is_some();
    site.until(waits);
    let Some(AdvisorState::WaitingForLimit { seconds, next }) = site.app.advisor_state() else {
        panic!("went on");
    };
    assert!((55..=60).contains(&seconds), "{seconds}");
    assert_eq!(next, Some((1, 7)));
    assert_eq!(site.app.client.retry_in(), None);
    assert_eq!(
        tray_state(site.app.client.retry_in(), None),
        platform::TrayState::Listening
    );
    assert_eq!(site.requests(), (2, 2), "what was found is fetched at once");

    site.app.rerun_query(&site.ctx);
    site.settle();
    assert_eq!(site.requests(), (3, 3), "the user does not wait");
    assert!(waits(&site.app));
    site.app.stop_advisor();
    assert_eq!(site.app.advisor_state(), Some(AdvisorState::Stopped));
    site.until(|app| !waits(app));
}

#[test]
fn a_lockout_of_the_user_ends_a_waiting_scan() {
    let mut site = priced(HELMET);
    let mut scout = about(&[SCOUT]).sells(vec![listing(9.0, "exalted", &[LIFE])]);
    scout.headers = HALF_USED;
    site.open(scout);
    site.app.start_advisor(&site.ctx);
    site.until(|app| app.client.background_wait().is_some());
    let mut away = about(&[]).fails("503 Just a moment");
    away.headers = "cf-mitigated: challenge\r\n";
    site.open(away);
    site.app.rerun_query(&site.ctx);
    site.until(|app| !app.advisor.running());
    let Some(AdvisorState::EndedEarly(why)) = site.app.advisor_state() else {
        panic!("went on");
    };
    assert!(why.contains("rate limited"), "{why}");
    assert_eq!(
        site.requests().0,
        3,
        "the item, the scout and the user's own"
    );
}

const TWO_RESISTANCES: &str = "{ Suffix Modifier \"of the Volcano\" (Tier: 3) }\n\
                               +32(31-35)% to Fire Resistance\n\
                               { Suffix Modifier \"of the Polar Bear\" (Tier: 3) }\n\
                               +25(21-25)% to Cold Resistance";
#[test]
fn a_scan_asks_for_what_is_too_complex_no_more_than_once() {
    for (baseline_refused, more) in [(true, 0), (false, 1)] {
        let mut site = priced(&helmet(81, &format!("{HYBRID}\n{TWO_RESISTANCES}")));
        site.stalls.lock().unwrap().picky = true;
        if baseline_refused {
            site.app.rerun_query(&site.ctx);
            site.settle();
            assert!(matches!(site.app.phase, Phase::Done(_)));
        }
        site.dearer_have(&[&[MANA, ARMOUR, ACCURACY]]);
        let before = site.requests().0;
        site.advise();
        assert_eq!(site.app.advisor_state(), Some(AdvisorState::Finished));
        let found = site.app.suggestions();
        assert!(found.iter().all(|s| s.listings == 1));
        assert_eq!((found.len(), site.requests().0 - before), (10, 11 + more));
    }
}

#[test]
fn a_changed_session_ends_the_scan() {
    for session in ["", "fedcba9876543210fedcba9876543210"] {
        let mut site = stocked();
        site.close(true);
        site.app.start_advisor(&site.ctx);
        site.app.set_session_id(session, &site.ctx);
        assert_eq!(site.app.advisor_state(), None);
        site.close(false);
        site.app.pump(&site.ctx);
        assert!(site.app.can_start_advisor());
    }
}

#[test]
fn a_scan_spares_its_own_answers_and_forgets_older_ones() {
    let mut site = stocked();
    site.advise();
    let first = site.suggested("maximum Life").id;
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 2);
    let life = site.at("# to maximum Life");
    for min in 1..=14 {
        site.app.filters[life].min = min.to_string();
        site.app.filters_edited();
        site.wait_out_the_delay();
    }
    assert_eq!(site.app.answers.count(), 16);
    site.app.forget_all_imagined(&site.ctx);
    site.stalls.lock().unwrap().open.clear();
    site.dearer_have(&[]);
    site.advise();
    assert_eq!(site.app.suggestions().len(), 7);
    assert_eq!(site.app.answers.count(), 16);
    let sent = site.requests();
    let ids: Vec<usize> = site.app.suggestions().iter().map(|s| s.id).collect();
    assert!(ids.contains(&first));
    for id in ids.into_iter().chain([first, first]) {
        site.app.pick_suggestion(id, &site.ctx);
        assert!(!site.app.filter_dirty);
    }
    assert!(!site.app.craft.any());
    assert_eq!(site.requests(), sent);
}

#[test]
fn a_mod_already_searched_is_not_searched_again() {
    let mut site = stocked();
    site.imagine_tier(PREFIX, "+(160-179) to maximum Life", 1);
    site.wait_out_the_delay();
    site.app.forget_all_imagined(&site.ctx);
    assert_eq!(site.requests().0, 2);
    site.advise();
    assert_eq!(site.advised(), BY_GAIN);
    assert_eq!(site.requests().0, 9);
    site.app.answers.age_by(Duration::from_mins(11));
    site.app.rerun_query(&site.ctx);
    site.settle();
    site.advise();
    assert_eq!(site.requests().0, 18, "too old by now");
}

#[test]
fn a_picked_suggestion_that_got_old_is_searched_once() {
    let mut site = stocked();
    site.advise();
    let sent = site.requests().0;
    site.app.answers.age_by(Duration::from_mins(11));
    site.pick("maximum Life");
    assert!(site.app.filter_dirty);
    site.wait_out_the_delay();
    assert_eq!(site.requests().0, sent + 1);
    assert_eq!(site.picked(), ["+(160-179) to maximum Life"]);
    assert_eq!(site.advised(), BY_GAIN);
    assert_eq!(site.shown_price(), Some(price(5.0)));
}

#[test]
fn answers_of_a_scan_remember_which_session_they_had() {
    let expired = Some("expired or invalid");
    let anonymous = |site: &mut Site| {
        site.pick("maximum Life");
        let told = site.app.results_anonymous;
        site.pick("maximum Life");
        told
    };
    let mut site = stocked();
    site.advise();
    assert_eq!(anonymous(&mut site), None);

    let mut site = stocked();
    site.app.session_status = SessionCheck::Invalid;
    site.advise();
    assert_eq!(anonymous(&mut site), expired);
    assert_eq!(site.app.results_anonymous, None, "the item had one");

    let mut site = stocked().checked(SESSION_FRESH * 2);
    site.advise();
    site.settle();
    assert_eq!(site.session_checks(), 1);
    assert_eq!(
        anonymous(&mut site),
        expired,
        "noticed with the first answer"
    );

    let mut site = stocked();
    site.app.session_status = SessionCheck::Checking;
    site.close(true);
    site.app.start_advisor(&site.ctx);
    site.close(false);
    site.until_tried(3);
    let verdict = Msg::SessionChecked(trade_api::SessionStatus::Invalid);
    site.app.tx.send((site.app.session_gen, verdict)).unwrap();
    site.app.pump(&site.ctx);
    assert_eq!(anonymous(&mut site), expired, "told later");
}

impl Site {
    fn press(&mut self, id: egui::Id) {
        let at = self.place(id);
        self.click(at);
    }

    fn press_row(&mut self, part: &str) {
        let id = self.suggested(part).id;
        self.press(egui::Id::unique(("suggestion", id)));
    }

    fn drawn(&mut self, id: &str) -> bool {
        for _ in 0..3 {
            self.draw();
        }
        let resp = self.ctx.read_response(egui::Id::unique(id));
        resp.is_some()
    }
}

#[test]
fn the_button_is_offered_only_for_an_item_with_room() {
    assert!(priced(HELMET).drawn("ask-advisor"));
    assert!(!priced(super::craft::BOW).drawn("ask-advisor"));
}

#[test]
fn clicks_start_a_scan_pick_a_mod_and_close_the_list() {
    let mut site = stocked();
    site.press(egui::Id::unique("ask-advisor"));
    assert!(site.app.advisor.running());
    site.until(|app| !app.advisor.running());
    assert!(!site.drawn("ask-advisor"), "the list is in its place");

    site.press_row("maximum Life");
    assert_eq!(site.picked(), ["+(160-179) to maximum Life"]);
    site.press_row("maximum Life");
    assert!(site.picked().is_empty() && !site.app.craft.any());

    site.press(egui::Id::unique("advisor-close"));
    assert_eq!(site.app.advisor_state(), None);
    assert!(site.drawn("ask-advisor"));
}

#[test]
fn the_stop_button_keeps_the_list() {
    let mut site = stocked();
    site.close(true);
    site.app.start_advisor(&site.ctx);
    site.press(egui::Id::unique("advisor-stop"));
    assert_eq!(site.app.advisor_state(), Some(AdvisorState::Stopped));
    site.close(false);
}
