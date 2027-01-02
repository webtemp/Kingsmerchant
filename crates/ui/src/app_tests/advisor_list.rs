use egui::{pos2, vec2, Event, Id, Pos2, Rect};

use super::craft::{helmet, priced, BELT, BOOTS, FIRE, HYBRID, PLAIN_ARMOUR};
use super::*;
use crate::advisor::{AdvisorState, Unready};
use crate::craft::Slot;
use trade_api::Affix;

const SCOUT: &str = "trade_filters";
const LIFE: &str = "explicit.stat_3299347043";
const MANA: &str = "explicit.stat_1050105434";
const HALF_USED: &str = "X-Rate-Limit-Policy: s\r\nX-Rate-Limit-Rules: Ip\r\n\
                         X-Rate-Limit-Ip: 10:60:60\r\nX-Rate-Limit-Ip-State: 6:60:0\r\n";
const COLD: &str = "{ Suffix Modifier \"of the Polar Bear\" (Tier: 3) }\n\
                    +25(21-25)% to Cold Resistance";
const LIGHTNING: &str = "{ Suffix Modifier \"of the Storm\" (Tier: 5) }\n\
                         +18(16-20)% to Lightning Resistance";
const WIDTH: f32 = 600.0;
const LIST_H: f32 = 6.5 * 28.0;

fn stall(about: &str, status: &'static str, headers: &'static str, listings: usize) -> Stall {
    let price = serde_json::json!({"type": "~price", "amount": 7, "currency": "exalted"});
    let one = |n: usize| {
        let account = serde_json::json!({"name": format!("Seller{n}")});
        let listing = serde_json::json!({"account": account, "price": price});
        serde_json::json!({"id": "x", "item": {}, "listing": listing})
    };
    Stall {
        about: vec![about.to_string()],
        status,
        headers,
        listings: (0..listings).map(one).collect(),
        total: listings,
    }
}

fn magic(name: &str, mods: &str) -> String {
    let rare = "Rare\nGhoul Star\nSentinel Greathelm";
    helmet(81, mods).replace(rare, &format!("Magic\n{name}"))
}

fn id(name: &str) -> Id {
    Id::unique(name)
}

struct Screen {
    height: f32,
    texts: Vec<(String, Rect)>,
}

impl Screen {
    fn says(&self, part: &str) -> bool {
        self.texts.iter().any(|(text, _)| text.contains(part))
    }

    fn exactly(&self, words: &str) -> Rect {
        let found = self.texts.iter().find(|(text, _)| text == words);
        found.unwrap_or_else(|| panic!("no `{words}`")).1
    }
}

impl Site {
    fn stocks(&self, stall: Stall) {
        self.stalls.lock().unwrap().open.push(stall);
    }

    fn shows(&mut self, events: Vec<Event>) -> Screen {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(WIDTH, 1600.0))),
            events,
            ..Default::default()
        };
        self.app.dress(&self.ctx, Surface::Popup);
        let mut height = 0.0;
        let app = &mut self.app;
        let out = self.ctx.clone().run_pass(input, |ctx| {
            height = app.show(ctx, Surface::Popup, WIDTH).height;
        });
        let text = |s: &egui::epaint::ClippedShape| match &s.shape {
            egui::Shape::Text(t) => Some((t.galley.text().to_string(), t.visual_bounding_rect())),
            _ => None,
        };
        let texts = out.shapes.iter().filter_map(text).collect();
        out.drop_without_applying_deltas();
        Screen { height, texts }
    }

    fn settled(&mut self) -> Screen {
        for _ in 0..3 {
            self.shows(Vec::new());
        }
        self.shows(Vec::new())
    }

    fn spot(&mut self, id: Id) -> Option<Rect> {
        self.settled();
        self.ctx.read_response(id).map(|resp| resp.rect)
    }

    fn click_on(&mut self, name: &str) -> Pos2 {
        let at = self.spot(id(name)).expect(name).center();
        self.click(at);
        at
    }

    fn scroll(&mut self, at: Pos2, by: f32) {
        self.shows(vec![Event::PointerMoved(at)]);
        self.shows(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, by),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        }]);
        for _ in 0..60 {
            self.shows(Vec::new());
        }
    }

    fn scan(&mut self) {
        self.click_on("ask-advisor");
        self.until(|app| !app.advisor.running());
        // Away from the button it was started with.
        self.shows(vec![Event::PointerMoved(pos2(300.0, 5.0))]);
    }

    fn line(&mut self, suggestion: usize) -> Rect {
        self.lines(&[suggestion])[0]
    }

    fn lines(&mut self, suggestions: &[usize]) -> Vec<Rect> {
        self.settled();
        let line = |id: &usize| self.ctx.read_response(Id::unique(("suggestion", *id)));
        suggestions
            .iter()
            .map(|id| line(id).unwrap().rect)
            .collect()
    }

    fn ranked(&self) -> Vec<usize> {
        self.app.suggestions().iter().map(|s| s.id).collect()
    }
}

#[test]
fn a_second_click_on_stop_finds_nothing_to_press() {
    let mut site = priced(HELMET);
    site.app.start_advisor(&site.ctx);
    site.until(|app| app.suggestions().len() == 2);
    site.stalls.lock().unwrap().closed = true;
    let at = site.click_on("advisor-stop");
    assert_eq!(site.app.advisor_state(), Some(AdvisorState::Stopped));
    let found = site.ranked();
    for _ in 0..3 {
        site.click(at);
        assert_eq!(site.app.advisor_state(), Some(AdvisorState::Stopped));
    }
    site.shows(vec![Event::PointerMoved(pos2(300.0, 5.0))]);
    site.click(at);
    assert_eq!(site.app.advisor_state(), Some(AdvisorState::Stopped));
    assert_eq!(site.ranked(), found);
    site.stalls.lock().unwrap().closed = false;
}

#[test]
fn a_click_meant_for_stop_leaves_the_finished_list() {
    let mut site = priced(HELMET);
    site.stalls.lock().unwrap().closed = true;
    site.app.start_advisor(&site.ctx);
    let stop = site.spot(id("advisor-stop")).unwrap();
    site.stalls.lock().unwrap().closed = false;
    site.until(|app| !app.advisor.running());
    site.app.pick_suggestion(site.ranked()[0], &site.ctx);
    let close = site.spot(id("advisor-close")).unwrap();
    let again = site.spot(id("advisor-again")).unwrap();
    for (button, name) in [(close, "close"), (again, "again")] {
        assert!(!button.intersects(stop), "{name}");
    }
    let found = site.ranked();
    for at in [stop.left_center(), stop.center(), stop.right_center()] {
        site.click(at);
        assert_eq!(site.app.advisor_state(), Some(AdvisorState::Finished));
        assert_eq!(site.ranked(), found);
    }
}

#[test]
fn a_second_click_on_close_starts_nothing() {
    for text in [
        HELMET,
        &helmet(81, ""),
        &magic("Sentinel Greathelm", ""),
        &helmet(
            81,
            &[PLAIN_ARMOUR, HYBRID, FIRE, COLD, LIGHTNING].join("\n"),
        ),
    ] {
        let mut site = priced(text);
        site.scan();
        let sent = site.requests();
        let at = site.click_on("advisor-close");
        assert_eq!(site.app.advisor_state(), None);
        site.click(at);
        site.click(at);
        assert_eq!(site.app.advisor_state(), None);
        assert!(!site.app.close_requested && site.app.craft.picker().is_none());
        assert_eq!(site.requests(), sent);

        site.click_on("ask-advisor");
        assert!(site.app.advisor.running(), "a moved pointer may start it");
    }
}

#[test]
fn a_second_click_on_the_start_button_leaves_the_scan_alone() {
    for text in [HELMET, &helmet(81, ""), &magic("Sentinel Greathelm", "")] {
        let mut site = priced(text);
        site.stalls.lock().unwrap().closed = true;
        let button = site.spot(id("ask-advisor")).unwrap();
        for x in [0.05, 0.3, 0.9, 0.98] {
            let at = pos2(button.left() + x * button.width(), button.center().y);
            site.click(at);
            site.click(at);
            assert!(site.app.advisor.running(), "{x}");
            assert!(site.app.craft.picker().is_none(), "{x}");
            site.app.drop_advice();
            site.shows(vec![Event::PointerMoved(pos2(300.0, 5.0))]);
        }
        site.stalls.lock().unwrap().closed = false;
    }
}

fn with_room() -> Vec<String> {
    let prefixes = [PLAIN_ARMOUR, HYBRID].join("\n");
    vec![
        HELMET.to_string(),
        helmet(81, ""),
        helmet(81, PLAIN_ARMOUR),
        helmet(81, &prefixes),
        helmet(81, &format!("{prefixes}\n{FIRE}\n{COLD}")),
        helmet(81, &format!("{prefixes}\n{FIRE}\n{COLD}\n{LIGHTNING}")),
        helmet(81, &format!("{FIRE}\n{COLD}")),
        magic("Sentinel Greathelm", ""),
        magic("Sentinel Greathelm of the Volcano", FIRE),
        magic("Girded Sentinel Greathelm", PLAIN_ARMOUR),
        BELT.to_string(),
        BOOTS.to_string(),
    ]
}

#[test]
fn a_clicked_suggestion_stays_under_the_pointer() {
    let mut tried = 0;
    for text in with_room() {
        let mut site = priced(&text);
        if !site.app.can_start_advisor() {
            continue;
        }
        tried += 1;
        site.stocks(stall(LIFE, "200 OK", "", 0));
        site.stocks(stall(MANA, "200 OK", "", 10));
        site.scan();
        let ids = site.ranked();
        let at = site.lines(&ids);
        for id in &ids {
            site.app.pick_suggestion(*id, &site.ctx);
            assert_eq!(site.lines(&ids), at, "picked\n{text}");
            site.settle();
            assert_eq!(site.lines(&ids), at, "answered\n{text}");
        }
        let last = *ids.last().unwrap();
        site.app.pick_suggestion(last, &site.ctx);
        assert!(!site.app.craft.any());
        assert_eq!(site.lines(&ids), at, "taken off\n{text}");
    }
    assert!(tried >= 10, "{tried}");
}

#[test]
fn clicking_one_spot_again_takes_the_same_mod_off() {
    for text in with_room() {
        let mut site = priced(&text);
        if !site.app.can_start_advisor() {
            continue;
        }
        site.scan();
        let first = site.ranked()[0];
        let at = site.line(first).center();
        site.click(at);
        let picked = |site: &Site| {
            let all = site.app.suggestions();
            all.iter().find(|s| s.picked).map(|s| s.id)
        };
        assert_eq!(picked(&site), Some(first), "{text}");
        site.settled();
        site.click(at);
        assert_eq!(picked(&site), None, "{text}");
        assert!(!site.app.craft.any(), "{text}");
    }
}

#[test]
fn a_place_is_kept_for_the_mod_to_pick() {
    let (hint, full) = ("Pick a mod below to see it here", "No room for another mod");
    let mut site = priced(HELMET);
    site.scan();
    assert!(site.settled().says(hint));
    site.app.pick_suggestion(site.ranked()[0], &site.ctx);
    let screen = site.settled();
    assert!(!screen.says(hint) && !screen.says(full));

    let mut site = priced(&magic("Girded Sentinel Greathelm", PLAIN_ARMOUR));
    site.scan();
    site.app.pick_suggestion(site.ranked()[0], &site.ctx);
    assert!(site.settled().says(full));
}

#[test]
fn no_gap_is_left_when_the_last_slot_is_filled() {
    for text in with_room() {
        let mut site = priced(&text);
        if !site.app.can_start_advisor() {
            continue;
        }
        let below = |site: &mut Site| {
            let screen = site.settled();
            let matched = if screen.says("Resistances") {
                30.0
            } else {
                0.0
            };
            screen.exactly("Search").top() - matched
        };
        let usual = below(&mut site) - site.spot(id("ask-advisor")).unwrap().bottom() - 1.0;
        let height = site.settled().height;
        site.scan();
        let before = below(&mut site);
        let rows = site.lines(&site.ranked());
        let tall = rows.last().unwrap().bottom() + 1.0 - rows[0].top();
        let list = if tall > LIST_H { LIST_H + 4.0 } else { tall };
        let more = if site.app.untried_mods() > 0 {
            31.0
        } else {
            0.0
        };
        let gap = before - rows[0].top() - list - more;
        assert!((gap - usual).abs() < 0.1, "{gap} {usual}\n{text}");
        for id in site.ranked() {
            site.app.pick_suggestion(id, &site.ctx);
            let compared = below(&mut site) - before;
            assert!((compared - 40.0).abs() < 0.1, "{compared}\n{text}");
        }
        site.app.forget_all_imagined(&site.ctx);
        site.click_on("advisor-close");
        assert_eq!(site.settled().height, height, "closed\n{text}");
    }
}

#[test]
fn a_new_list_opens_at_its_top() {
    let mut site = priced(&helmet(81, ""));
    site.scan();
    let first = site.line(site.ranked()[0]);
    site.scroll(first.center(), -60.0);
    assert!(site.line(site.ranked()[0]).top() < first.top() - 30.0);
    site.app.stop_advisor();
    assert!(site.line(site.ranked()[0]).top() < first.top() - 30.0);
    site.click_on("advisor-close");
    site.shows(vec![Event::PointerMoved(pos2(300.0, 5.0))]);
    site.scan();
    assert_eq!(site.line(site.ranked()[0]).top(), first.top());
}

#[test]
fn a_popup_too_tall_for_the_screen_scrolls_to_its_end() {
    let mut site = priced(HELMET);
    site.scan();
    let whole = site.settled();
    let (title, end) = (whole.exactly("EXALTED"), whole.exactly("Search Results"));
    site.app.limit_height(whole.height + 1.0);
    assert_eq!(site.settled().height, whole.height);
    assert_eq!(site.settled().exactly("Search Results"), end);

    site.app.limit_height(600.0);
    assert_eq!(site.settled().height, 600.0);
    site.scroll(pos2(300.0, 400.0), -2000.0);
    let scrolled = site.settled();
    assert_eq!(scrolled.height, 600.0);
    assert_eq!(scrolled.exactly("EXALTED"), title, "the price stays");
    let moved = end.top() - scrolled.exactly("Search Results").top();
    assert!((moved - (whole.height - 600.0)).abs() < 1.0, "{moved}");

    site.app.item_text = helmet(81, "");
    site.app.start_price_check(&site.ctx);
    site.settle();
    let next = site.settled();
    assert!(
        next.exactly("MODIFIERS").top() > title.bottom(),
        "at the top"
    );
}

#[test]
fn the_list_scrolls_before_the_popup_does() {
    let mut site = priced(&helmet(81, ""));
    site.scan();
    site.app.limit_height(700.0);
    let tabs = site.settled().exactly("MODIFIERS");
    let first = site.line(site.ranked()[0]);
    site.scroll(first.center(), -20.0);
    assert!(site.line(site.ranked()[0]).top() < first.top());
    assert_eq!(site.settled().exactly("MODIFIERS"), tabs);
}

#[test]
fn fewer_results_do_not_scroll_a_clicked_suggestion_away() {
    let mut site = priced(&helmet(81, ""));
    site.stocks(stall(LIFE, "200 OK", "", 10));
    site.stocks(stall("explicit.stat_", "200 OK", "", 0));
    site.scan();
    let ids = site.ranked();
    let (many, none) = (ids[0], *ids.last().unwrap());
    site.app.pick_suggestion(many, &site.ctx);
    let tall = site.settled().height;
    site.app.limit_height(tall - 120.0);
    site.scroll(pos2(300.0, 200.0), -2000.0);
    let at = site.line(none);
    site.app.pick_suggestion(none, &site.ctx);
    assert_eq!(site.line(none), at);
    site.scroll(pos2(300.0, 200.0), 2000.0);
    assert!(site.settled().height < tall - 120.0);
}

#[test]
fn the_mod_picker_stays_on_a_small_screen() {
    let mut site = priced(HELMET);
    site.app.limit_height(700.0);
    site.settled();
    site.app
        .craft
        .open_picker(Slot::Free(trade_api::Affix::Prefix));
    site.settled();
    let picker = site.ctx.memory(|m| m.area_rect(Id::unique("mod-picker")));
    let picker = picker.unwrap();
    assert!(
        picker.top() >= 0.0 && picker.bottom() <= 700.0,
        "{picker:?}"
    );
    assert!(site.settled().height <= 700.0);
}

#[test]
fn the_popup_is_held_only_for_those_who_ask() {
    let mut site = priced(HELMET);
    site.settled();
    assert_eq!(site.app.held_height(), None);
    site.scan();
    let height = site.settled().height;
    let held = site.app.held_height().unwrap();
    assert!(held > height);
    site.stocks(stall(MANA, "200 OK", "", 10));
    for id in site.ranked() {
        site.app.pick_suggestion(id, &site.ctx);
        let height = site.settled().height;
        assert!(height <= held, "{height} {held}");
    }
    site.click_on("advisor-close");
    site.settled();
    assert!(site.app.held_height().is_some(), "until it is shown again");
    site.app.looks.popped();
    site.settled();
    assert_eq!(site.app.held_height(), None);
}

#[test]
fn the_scrollbar_has_a_place_of_its_own() {
    for text in with_room() {
        let mut site = priced(&text);
        if !site.app.can_start_advisor() {
            continue;
        }
        site.scan();
        let ids = site.ranked();
        let rows = site.lines(&ids);
        let tall = rows.last().unwrap().bottom() - rows[0].top();
        let right = site.spot(id("advisor-close")).unwrap().right() + 4.0;
        let free = right - rows[0].right();
        let wanted = if tall > LIST_H { 12.0 } else { 0.0 };
        assert_eq!(free, wanted, "{tall}\n{text}");
    }
}

#[test]
fn a_few_tall_rows_make_the_list_scroll_too() {
    let accuracy = "{ Prefix Modifier \"Precise\" (Tier: 9) }\n+20(11-32) to Accuracy Rating";
    let mut site = priced(&format!("{HELMET}\n{accuracy}"));
    let stats = ["3299347043", "1050105434", "3484657501", "1062208444"];
    let hashes = stats.map(|stat| serde_json::json!([format!("explicit.stat_{stat}"), [0]]));
    let mut scout = stall(SCOUT, "200 OK", "", 1);
    scout.listings[0]["item"] = serde_json::json!({"extended": {"hashes": {"explicit": hashes}}});
    site.stocks(scout);
    site.scan();
    let ids = site.ranked();
    assert!(ids.len() as f32 * 28.0 < LIST_H);
    let rows = site.lines(&ids);
    assert!(rows.last().unwrap().bottom() - rows[0].top() > LIST_H);
    let close = site.spot(id("advisor-close")).unwrap();
    assert_eq!(rows[0].right(), close.right() + 4.0 - 12.0);
}

#[test]
fn asking_again_is_offered_only_for_something_new() {
    let mut site = priced(HELMET);
    site.scan();
    assert_eq!(site.spot(id("advisor-again")), None, "all was tried");
    let first = site.ranked()[0];
    site.app.pick_suggestion(first, &site.ctx);
    assert!(site.spot(id("advisor-again")).is_some());
    site.click_on("advisor-again");
    site.until(|app| !app.advisor.running());
    assert!(site.app.craft.any());
    assert_eq!(site.spot(id("advisor-again")), None, "it was asked with it");
    site.app.stop_advisor();

    let mut site = priced(HELMET);
    site.app.start_advisor(&site.ctx);
    site.until(|app| !app.suggestions().is_empty());
    site.app.stop_advisor();
    assert!(site.spot(id("advisor-again")).is_some(), "stopped");

    let mut site = priced(HELMET);
    site.stocks(stall(LIFE, "500 Internal Server Error", "", 0));
    site.stocks(stall(MANA, "500 Internal Server Error", "", 0));
    site.stocks(stall("explicit", "500 Internal Server Error", "", 0));
    site.scan();
    assert!(matches!(
        site.app.advisor_state(),
        Some(AdvisorState::EndedEarly(_))
    ));
    assert!(site.spot(id("advisor-again")).is_some(), "ended early");
}

#[test]
fn more_mods_are_offered_below_the_list() {
    let mut site = priced(&helmet(81, ""));
    site.stalls.lock().unwrap().closed = true;
    site.click_on("ask-advisor");
    assert_eq!(site.spot(id("advisor-more")), None);
    site.stalls.lock().unwrap().closed = false;
    site.until(|app| app.suggestions().len() > 1);
    let left = site.app.untried_mods();
    assert!(site
        .settled()
        .says(&format!("{left} more mods after these")));
    assert_eq!(site.spot(id("advisor-more")), None);
    site.until(|app| !app.advisor.running());
    assert!(site.settled().says(&format!("{left} more mods not tried")));
    let before = site.spot(id("advisor-more")).unwrap();

    site.stalls.lock().unwrap().closed = true;
    let at = site.click_on("advisor-more");
    assert!(site.app.advisor.running());
    let height = site.settled().height;
    site.click(at);
    site.click(at);
    assert!(site.app.advisor.running() && !site.app.craft.any());
    site.stalls.lock().unwrap().closed = false;
    site.until(|app| !app.advisor.running());
    assert_eq!(site.settled().height, height);
    assert_eq!(site.ranked().len(), 10 + left);
    assert_eq!(site.spot(id("advisor-more")), None, "all was tried");

    let mut site = priced(&helmet(81, ""));
    site.scan();
    let stop = site.spot(id("advisor-close")).unwrap();
    assert!(!before.intersects(stop));
    assert_eq!(
        site.spot(id("advisor-more")),
        Some(before),
        "the same place"
    );
}

#[test]
fn waiting_for_the_limit_shows_the_progress() {
    let mut site = priced(HELMET);
    site.stocks(stall(SCOUT, "200 OK", HALF_USED, 1));
    site.app.start_advisor(&site.ctx);
    site.until(|app| app.client.background_wait().is_some());
    site.until(|app| !app.advisor.queue().is_empty());
    let screen = site.settled();
    let (words, _) = screen
        .texts
        .iter()
        .find(|(t, _)| t.starts_with("Trying"))
        .unwrap();
    let wait = words.strip_prefix("Trying 1 of 7\u{2026} continues in ");
    assert!(wait.is_some_and(|w| w.ends_with(" s")), "{words}");
    site.app.stop_advisor();
}

#[test]
fn the_list_says_what_its_prices_mean() {
    let mut site = priced(HELMET);
    let mut life = stall(LIFE, "200 OK", "", 1);
    life.listings[0]["listing"]["price"]["currency"] = "mirror".into();
    site.stocks(life);
    site.scan();
    let screen = site.settled();
    assert!(screen.says(
        "Prices are for the item with the mod on it. \
         They say nothing about your chance of getting it."
    ));
    assert!(screen.says("no exchange rate"));
}

#[test]
fn mods_of_corrupted_items_can_be_compared_but_not_crafted() {
    let note = "Corrupted: you can compare other mods, but not craft them";
    let mut site = priced(&format!("{HELMET}\n--------\nCorrupted\n"));
    assert!(site.app.item.as_ref().unwrap().corrupted);
    assert!(site.app.free_slots(Affix::Prefix) > 0);
    assert_eq!(site.app.advisor_unready(), Some(Unready::Corrupted));
    site.app.start_advisor(&site.ctx);
    assert_eq!(site.app.advisor_state(), None);
    let screen = site.settled();
    assert!(screen.says(note) && !screen.says("What should I craft?"));

    let slot = Slot::Free(Affix::Prefix);
    let (choice, tier) = {
        let (at, choice) = site.app.choices(slot, "")[0];
        (at, choice.default_tier().unwrap())
    };
    site.app.imagine(slot, choice, tier, &site.ctx);
    site.settle();
    assert!(site.app.craft.any());
    assert!(site.settled().says(note));
    assert!(!priced(HELMET).settled().says(note));
}
