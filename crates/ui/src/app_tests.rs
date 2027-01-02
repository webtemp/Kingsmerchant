use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use parser::ModSource;
use trade_api::{CurrencyDefinitions, ItemDefinitions, StatDefinitions};

use super::*;

mod advisor;
mod advisor_list;
mod advisor_sword;
mod craft;

const SID: &str = "0123456789abcdef0123456789abcdef";
const RING: &str = include_str!("../../parser/tests/items/rare_ring.txt");
const HELMET: &str = include_str!("../../parser/tests/items/rare_helmet_open_prefixes.txt");
const BOW: &str = include_str!("../../parser/tests/items/rare_bow_fractured_mirrored.txt");
const LINEAGE_GEM: &str = include_str!("../../parser/tests/items/lineage_gem.txt");
const UNIQUE: &str = "Item Class: Belts\nRarity: Unique\nHeadhunter\nHeavy Belt";
const CUIRASS: &str = r#"Item Class: Body Armours
Rarity: Rare
Sol Keep
Warlord Cuirass
--------
Quality: +20% (augmented)
Armour: 2249 (augmented)
--------
Requires: Level 80, 121 Str
--------
Sockets: S S S 
--------
Item Level: 82
--------
+270 to maximum Life (rune)
--------
{ Implicit Modifier — Armour, Elemental }
+22(15-25)% of Armour also applies to Elemental Damage
--------
{ Prefix Modifier "Abating" (Tier: 3) — Armour }
+233(222-248) to Armour
{ Desecrated Prefix Modifier "Hardened" (Tier: 1) — Armour }
+86(76-95) to Armour
41(39-42)% increased Armour
{ Prefix Modifier "Girded" (Tier: 3) — Armour }
89(80-91)% increased Armour
{ Fractured Suffix Modifier "of the Furnace" (Tier: 4) — Elemental, Fire, Resistance }
+28(26-30)% to Fire Resistance
{ Suffix Modifier "of Padding" (Tier: 3) — Armour, Elemental }
+36(32-37)% of Armour also applies to Elemental Damage
{ Suffix Modifier "of the Polar Bear" (Tier: 3) — Elemental, Cold, Resistance }
+33(31-35)% to Cold Resistance
--------
Corrupted
--------
Fractured Item"#;
const COOLDOWN: &str = "X-Rate-Limit-Policy: p\r\nX-Rate-Limit-Rules: Ip\r\n\
                        X-Rate-Limit-Ip: 50:10:60\r\nX-Rate-Limit-Ip-State: 1:10:30\r\n";

#[derive(Clone, Copy, Default)]
struct Market {
    ids: usize,
    total: u64,
    further_fail: bool,
    further_wait: bool,
}

// The answer to the searches whose body has all of `about`.
#[derive(Clone)]
struct Stall {
    about: Vec<String>,
    status: &'static str,
    headers: &'static str,
    listings: Vec<serde_json::Value>,
    total: usize,
}

#[derive(Default)]
struct Stalls {
    open: Vec<Stall>,
    searched: Vec<String>,
    closed: bool,
    picky: bool,
    // One of each currency in Exalted.
    rates: Vec<(&'static str, f64)>,
}

impl Stalls {
    fn search(stalls: &Mutex<Stalls>, body: &str) -> Option<(Stall, String)> {
        stalls.lock().unwrap().searched.push(body.to_string());
        while stalls.lock().unwrap().closed {
            std::thread::sleep(Duration::from_millis(5));
        }
        let stalls = stalls.lock().unwrap();
        if stalls.picky && body.matches(r#""type":"count""#).count() > 1 {
            let refused = r#"{"error":{"message":"Query is too complex"}}"#;
            let stall = Stall {
                about: Vec::new(),
                status: "400 Bad Request",
                headers: "",
                listings: Vec::new(),
                total: 0,
            };
            return Some((stall, refused.to_string()));
        }
        let about = |s: &Stall| s.about.iter().all(|part| body.contains(part));
        let at = stalls.open.iter().position(about)?;
        let stall = stalls.open[at].clone();
        let ids: Vec<String> = (1..=stall.listings.len()).map(|n| n.to_string()).collect();
        let found = serde_json::json!({
            "id": format!("stall{at}"), "result": ids, "total": stall.total,
        });
        Some((stall, found.to_string()))
    }

    fn fetch(stalls: &Mutex<Stalls>, path: &str) -> Option<String> {
        let at: usize = path.split("?query=stall").nth(1)?.parse().ok()?;
        let listings = &stalls.lock().unwrap().open[at].listings;
        Some(serde_json::json!({ "result": listings }).to_string())
    }

    fn rate(stalls: &Mutex<Stalls>, path: &str) -> Option<String> {
        let rates = &stalls.lock().unwrap().rates;
        let of = |id: &str| rates.iter().find(|(known, _)| *known == id);
        if path.ends_with("/Leagues") {
            let (_, divine) = of("divine")?;
            let leagues = serde_json::json!([{"Value": "Mirage", "DivinePrice": divine}]);
            return Some(leagues.to_string());
        }
        let id = path.split("/Currencies/").nth(1)?.split('?').next()?;
        let (id, rate) = of(id)?;
        Some(serde_json::json!({"ApiId": id, "CurrentPrice": rate}).to_string())
    }
}

struct Site {
    app: QuickModeApp,
    ctx: egui::Context,
    asked: Arc<Mutex<Vec<String>>>,
    market: Arc<Mutex<Market>>,
    stalls: Arc<Mutex<Stalls>>,
}

const VAAL: &str = r#"{"result":[{"id":"Currency","entries":[{"id":"vaal","text":"Vaal Orb","image":"/vaal.png"}]}]}"#;

fn search_answer(market: Market) -> String {
    if market.ids == 0 {
        return r#"{"id":"q","result":["a"],"total":1}"#.to_string();
    }
    let ids: Vec<String> = (1..=market.ids).map(|n| n.to_string()).collect();
    serde_json::json!({"id": "q", "result": ids, "total": market.total}).to_string()
}

fn fetch_answer(path: &str, market: &Mutex<Market>) -> Option<String> {
    let ids = path.split("/fetch/").nth(1)?.split('?').next()?;
    let places: Vec<usize> = ids.split(',').filter_map(|id| id.parse().ok()).collect();
    if places.first().is_some_and(|n| *n > 1) {
        while market.lock().unwrap().further_wait {
            std::thread::sleep(Duration::from_millis(5));
        }
        if market.lock().unwrap().further_fail {
            return None;
        }
    }
    let listing = |n: &usize| {
        serde_json::json!({"id": n.to_string(), "item": {}, "listing": {
            "account": {"name": format!("Seller{n}")},
            "price": {"type": "~price", "amount": n, "currency": "exalted"},
        }})
    };
    let listings: Vec<_> = places.iter().map(listing).collect();
    Some(serde_json::json!({ "result": listings }).to_string())
}

fn answer(
    mut stream: TcpStream,
    fetch_headers: &str,
    asked: &Mutex<Vec<String>>,
    market: &Mutex<Market>,
    stalls: &Mutex<Stalls>,
) -> Option<()> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let path = line.split_whitespace().nth(1)?.to_string();
    let mut length = 0;
    loop {
        line.clear();
        reader.read_line(&mut line).ok()?;
        if line.trim().is_empty() {
            break;
        }
        if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().ok()?;
        }
    }
    let mut sent = vec![0; length];
    reader.read_exact(&mut sent).ok()?;
    let searched = search_answer(*market.lock().unwrap());
    let rate = Stalls::rate(stalls, &path);
    let (fetched, stocked);
    let (status, headers, body) = if path.contains("/Currencies/arjuns-medal") {
        (
            "200 OK",
            "",
            r#"{"ApiId":"arjuns-medal","CurrentPrice":6.15,"IconUrl":"http://127.0.0.1/gem.png"}"#,
        )
    } else if path.contains("/trade2/search/") {
        match Stalls::search(stalls, &String::from_utf8_lossy(&sent)) {
            Some((stall, found)) => {
                stocked = found;
                (stall.status, stall.headers, stocked.as_str())
            }
            None => ("200 OK", "", searched.as_str()),
        }
    } else if path.contains("/trade2/fetch/") {
        asked.lock().unwrap().push(path.clone());
        fetched = Stalls::fetch(stalls, &path).or_else(|| fetch_answer(&path, market));
        match &fetched {
            Some(body) => ("200 OK", fetch_headers, body.as_str()),
            None => ("500 Internal Server Error", "", "{}"),
        }
    } else if let Some(rate) = &rate {
        ("200 OK", "", rate.as_str())
    } else if path == "/api/profile" {
        ("401 Unauthorized", "", "{}")
    } else {
        ("404 Not Found", "", "{}")
    };
    if !path.contains("/trade2/fetch/") {
        asked.lock().unwrap().push(path);
    }
    write!(
        stream,
        "HTTP/1.1 {status}\r\n{headers}Connection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .ok()
}

impl Site {
    fn new() -> Self {
        Self::with_fetch_headers("")
    }

    fn with_fetch_headers(headers: &'static str) -> Self {
        Self::with(headers, StatDefinitions::default())
    }

    fn with(headers: &'static str, stats: StatDefinitions) -> Self {
        Self::stocked(headers, stats, ItemDefinitions::default())
    }

    fn stocked(headers: &'static str, stats: StatDefinitions, items: ItemDefinitions) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&asked);
        let market = Arc::new(Mutex::new(Market::default()));
        let sold = Arc::clone(&market);
        let stalls = Arc::new(Mutex::new(Stalls::default()));
        let street = Arc::clone(&stalls);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (log, sold) = (Arc::clone(&log), Arc::clone(&sold));
                let street = Arc::clone(&street);
                std::thread::spawn(move || answer(stream, headers, &log, &sold, &street));
            }
        });

        let settings = Arc::new(RwLock::new(ImpersonateSettings {
            enabled: false,
            cf_clearance: None,
        }));
        let transport = ImpersonateTransport::new(
            ReqwestTransport::new("ui-test").unwrap(),
            Arc::clone(&settings),
        )
        .unwrap();
        let mut client_config = ClientConfig::new("Mirage");
        client_config.base_url.clone_from(&base);
        client_config.scout_base_url.clone_from(&base);
        client_config.market_base_url = format!("{base}/market");
        client_config.names_base_url.clone_from(&base);
        client_config.estimate_base_url = base;
        let client = Arc::new(TradeClient::new(
            transport,
            client_config,
            stats,
            items,
            CurrencyDefinitions::from_json(VAAL).unwrap(),
        ));
        client.set_poesessid(Some(SID.to_string()));
        let config = Config {
            league: "Mirage".to_string(),
            poesessid: Some(SID.to_string()),
            ..Config::default()
        };
        let hotkeys = HotkeyHandle::detached(&config);
        let mut app = QuickModeApp::new(
            tokio::runtime::Runtime::new().unwrap(),
            client,
            config,
            Vec::new(),
            channel().1,
            None,
            hotkeys,
            settings,
        );
        app.config_file = config::ConfigFile::new(PathBuf::from("/nonexistent/config.json"));
        app.session_status = SessionCheck::Valid(None);
        Site {
            app,
            ctx: egui::Context::default(),
            asked,
            market,
            stalls,
        }
    }

    fn selling(ids: usize, total: u64) -> Self {
        let mut site = Site::new().checked(Duration::ZERO);
        site.market.lock().unwrap().ids = ids;
        site.market.lock().unwrap().total = total;
        site.price_a_ring();
        site
    }

    fn turn_to(&mut self, page: usize) {
        self.app.turn_to(page, &self.ctx);
        self.until(|app| !app.pages.loading());
    }

    fn sellers(&self) -> Vec<String> {
        let shown = self.app.shown_listings();
        let name = |e: &&trade_api::ResultEntry| e.listing.account.name.clone();
        shown.iter().map(name).collect()
    }

    fn page(&self) -> Option<usize> {
        self.app.pager().map(|p| p.page)
    }

    // Searches, then fetches.
    fn requests(&self) -> (usize, usize) {
        let asked = self.asked.lock().unwrap();
        let count = |part: &str| asked.iter().filter(|p| p.contains(part)).count();
        (count("/trade2/search/"), count("/trade2/fetch/"))
    }

    fn checked(mut self, ago: Duration) -> Self {
        self.app.last_session_check = Some(Instant::now().checked_sub(ago).unwrap());
        self
    }

    fn price_a_ring(&mut self) {
        self.app.item_text = RING.to_string();
        self.app.start_price_check(&self.ctx);
        self.settle();
        assert!(matches!(self.app.phase, Phase::Done(_)));
    }

    fn settle(&mut self) {
        self.until(|app| {
            !matches!(app.phase, Phase::Loading)
                && !matches!(app.session_status, SessionCheck::Checking)
        });
    }

    fn until(&mut self, done: impl Fn(&QuickModeApp) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done(&self.app) {
            assert!(Instant::now() < end, "timed out");
            self.app.pump(&self.ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn session_checks(&self) -> usize {
        let asked = self.asked.lock().unwrap();
        asked.iter().filter(|p| *p == "/api/profile").count()
    }
}

#[test]
fn an_expired_session_is_noticed_with_the_results_it_spoiled() {
    let mut site = Site::new().checked(SESSION_FRESH * 2);
    site.price_a_ring();
    assert_eq!(site.app.results_anonymous, Some("expired or invalid"));
    let note = site.app.settings_note.clone().unwrap();
    assert!(note.contains("pathofexile2.com"), "{note}");
    let asked = site.asked.lock().unwrap().clone();
    let at = |part: &str| asked.iter().position(|p| p.contains(part)).unwrap();
    assert!(at("/fetch/") < at("/api/profile"), "{asked:?}");
}

#[test]
fn a_recent_session_check_is_not_repeated() {
    let mut site = Site::new().checked(Duration::ZERO);
    site.price_a_ring();
    site.price_a_ring();
    assert_eq!(site.session_checks(), 0);
    assert_eq!(site.app.results_anonymous, None);
}

#[test]
fn a_session_known_to_be_expired_is_not_asked_about_again() {
    let mut site = Site::new().checked(SESSION_FRESH * 2);
    site.app.session_status = SessionCheck::Invalid;
    site.price_a_ring();
    assert_eq!(site.session_checks(), 0);
    assert_eq!(site.app.results_anonymous, Some("expired or invalid"));
}

#[test]
fn no_session_check_during_a_rate_limit_cooldown() {
    let mut site = Site::with_fetch_headers(COOLDOWN).checked(SESSION_FRESH * 2);
    site.price_a_ring();
    assert!(site.app.client.retry_in().is_some());
    assert_eq!(site.session_checks(), 0);
}

#[test]
fn a_late_verdict_does_not_relabel_older_results() {
    let mut site = Site::new().checked(Duration::ZERO);
    site.price_a_ring();
    site.app.spawn_session_check(&site.ctx);
    site.settle();
    assert!(matches!(site.app.session_status, SessionCheck::Invalid));
    assert_eq!(site.app.results_anonymous, None);
}

#[test]
fn a_new_cookie_does_not_relabel_a_search_sent_with_the_old_one() {
    let mut site = Site::new().checked(Duration::ZERO);
    site.app.item_text = RING.to_string();
    site.app.start_price_check(&site.ctx);
    site.app.session_gen += 1;
    site.app.spawn_session_check(&site.ctx);
    site.settle();
    assert!(matches!(site.app.session_status, SessionCheck::Invalid));
    assert_eq!(site.app.results_anonymous, None);
}

#[test]
fn a_lineage_gem_is_priced_from_the_exchange() {
    let mut site = Site::new().checked(Duration::ZERO);
    site.app.item_text = LINEAGE_GEM.to_string();
    site.app.start_price_check(&site.ctx);
    site.until(|app| !matches!(app.scout_phase, ScoutPhase::Loading));
    assert!(matches!(&site.app.scout_phase, ScoutPhase::Done(p) if p.api_id == "arjuns-medal"));
    assert_eq!(
        site.app.icon_url.as_deref(),
        Some("http://127.0.0.1/gem.png")
    );
}

#[test]
fn a_lineage_gem_poe2scout_lacks_is_searched_as_an_item() {
    let mut site = Site::new().checked(Duration::ZERO);
    site.app.item_text = LINEAGE_GEM.replace("Arjun's Medal", "Nobody's Medal");
    site.app.start_price_check(&site.ctx);
    site.until(|app| matches!(app.phase, Phase::Done(_)));
    assert!(matches!(site.app.mode, PriceMode::Item));
    let asked = site.asked.lock().unwrap();
    assert!(!asked.iter().any(|p| p.contains("/trade2/exchange/")));
}

#[test]
fn a_currency_has_its_icon_without_poe2scout() {
    let mut site = Site::new().checked(Duration::ZERO);
    site.app.item_text = "Rarity: Currency\nVaal Orb\n".to_string();
    site.app.start_price_check(&site.ctx);
    site.until(|app| !matches!(app.scout_phase, ScoutPhase::Loading));
    assert!(matches!(site.app.scout_phase, ScoutPhase::NotFound));
    let icon = site.app.icon_url.as_deref().unwrap_or_default();
    assert!(icon.ends_with("/vaal.png"), "{icon}");
}

#[test]
fn an_item_nobody_lists_still_has_its_icon() {
    let mut site = Site::new().checked(Duration::ZERO);
    let art = [("Topaz Ring", "ring"), ("Headhunter", "belt")]
        .map(|(name, art)| (name.to_string(), art.to_string()));
    let icons = trade_api::icons::ItemIcons::new("http://127.0.0.1", art.into());
    site.price_a_ring();
    assert_eq!(site.app.icon_url, None);
    site.app.tx.send((0, Msg::Icons(icons))).unwrap();
    site.app.pump(&site.ctx);
    let ring = Some("http://127.0.0.1/ring.png");
    assert_eq!(site.app.icon_url.as_deref(), ring);
    for (text, icon) in [(UNIQUE, Some("http://127.0.0.1/belt.png")), (RING, ring)] {
        site.app.item_text = text.to_string();
        site.app.start_price_check(&site.ctx);
        assert_eq!(site.app.icon_url.as_deref(), icon);
    }
}

#[test]
fn only_a_loading_search_counts_as_queued() {
    let mut site = Site::new();
    let app = &mut site.app;
    for (phase, queued) in [
        (Phase::Loading, true),
        (Phase::Failed(String::new()), false),
        (Phase::Idle, false),
    ] {
        app.phase = phase;
        assert_eq!(app.if_queued(true, false), queued);
    }
    app.phase = Phase::Idle;
    app.mode = PriceMode::Exchange;
    app.scout_phase = ScoutPhase::Loading;
    assert!(!app.if_queued(true, false), "poe2scout is not rate limited");
    app.scout_phase = ScoutPhase::NotFound;
    app.exchange_phase = ExchangePhase::Loading;
    assert!(app.if_queued(true, false));
    app.exchange_phase = ExchangePhase::Failed(String::new());
    assert!(!app.if_queued(true, false));
}

#[test]
fn how_rolls_are_matched_is_remembered() {
    let dir = std::env::temp_dir().join(format!("kingsmerchant-match-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.json");
    let mut site = Site::with("", sword_stats());
    site.app.config_file = config::ConfigFile::new(path.clone());
    assert!(site
        .app
        .config_file
        .save_implicit(&site.app.config)
        .unwrap());

    site.app.config.damage_mode = trade_api::DamageMode::Exact;
    site.app.config.resistance_mode = trade_api::ResistanceMode::Total;
    site.app.filters_edited();
    let saved = Config::read_from(&path).unwrap().unwrap();
    assert_eq!(saved.damage_mode, trade_api::DamageMode::Exact);
    assert_eq!(saved.resistance_mode, trade_api::ResistanceMode::Total);

    site.app.item_text = SWORD.to_string();
    site.app.start_price_check(&site.ctx);
    assert_eq!(site.app.config.damage_mode, trade_api::DamageMode::Exact);

    let odd = Config::parse(&path, br#"{"damage_mode": "sideways", "league": "Mirage"}"#).unwrap();
    assert_eq!(odd.damage_mode, trade_api::DamageMode::WithPhysical);
    assert_eq!(odd.league, "Mirage");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn changes_made_while_the_config_was_broken_survive_the_fix() {
    let dir = std::env::temp_dir().join(format!("kingsmerchant-carry-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.json");
    let mut site = Site::new();
    let app = &mut site.app;
    app.config_file = config::ConfigFile::new(path.clone());
    assert!(app.config_file.save_implicit(&app.config).unwrap());

    std::fs::write(&path, "{").unwrap();
    app.config.cache_ttl_secs = 77;
    app.save_settings(None);
    assert!(app.config_file.invalid().is_some());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");

    let fixed = Config {
        hotkey_quick: "F9".to_string(),
        league: "Mirage".to_string(),
        poesessid: Some(SID.to_string()),
        ..Config::default()
    };
    std::fs::write(&path, serde_json::to_string(&fixed).unwrap()).unwrap();
    let seq = config::own_write_seq(&path);
    let read = Config::read_from(&path).unwrap().unwrap();
    app.apply_reloaded_config((Ok(read), seq), &site.ctx);

    let saved = Config::read_from(&path).unwrap().unwrap();
    for config in [&app.config, &saved] {
        assert_eq!(config.cache_ttl_secs, 77);
        assert_eq!(config.hotkey_quick, "F9");
    }
    assert!(app.config_file.invalid().is_none());
    assert_eq!(app.settings_note.as_deref(), Some(CARRIED_NOTE));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn typing_a_bound_switches_its_filter_on_and_clearing_it_off() {
    let mut site = Site::new().checked(Duration::ZERO);
    site.price_a_ring();
    let app = &mut site.app;
    app.equipment.push(EquipmentRow {
        key: "ev".to_string(),
        label: "Evasion Rating".to_string(),
        enabled: false,
        min: String::new(),
        max: String::new(),
    });
    app.remember_filter_texts();

    app.quality_filter.min = "2".to_string();
    app.equipment[0].max = "90".to_string();
    app.filters_edited();
    assert!(app.quality_filter.enabled && app.equipment[0].enabled);
    assert!(!app.ilvl_filter.enabled, "nobody touched the item level");
    assert!(app.filter_dirty);

    app.quality_filter.enabled = false;
    app.filters_edited();
    assert!(
        !app.quality_filter.enabled,
        "a tick is the user's to remove"
    );

    app.quality_filter.min = "20".to_string();
    app.equipment[0].max.clear();
    app.filters_edited();
    assert!(app.quality_filter.enabled && !app.equipment[0].enabled);
}

#[test]
fn only_a_different_search_is_run_again() {
    let mut site = Site::new().checked(Duration::ZERO);
    site.price_a_ring();
    let app = &mut site.app;

    app.filters_edited();
    assert!(!app.filter_dirty, "nothing changed");
    app.quality_filter.enabled = true;
    app.filters_edited();
    assert!(!app.filter_dirty, "a tick without a number filters nothing");
    app.quality_filter.min = "20".to_string();
    app.filters_edited();
    assert!(app.filter_dirty);
    app.quality_filter.min.clear();
    app.filters_edited();
    assert!(!app.filter_dirty, "back to what was searched");
    app.price_filter.currency = "divine".to_string();
    app.filters_edited();
    assert!(app.filter_dirty);

    app.rerun_query(&site.ctx);
    site.settle();
    site.app.filters_edited();
    assert!(!site.app.filter_dirty, "already searched for");
}

#[test]
fn bounds_stay_within_what_the_game_has() {
    let mut site = Site::new().checked(Duration::ZERO);
    site.price_a_ring();
    let app = &mut site.app;
    app.equipment = ["rune_sockets", "block", "ar"]
        .map(|key| EquipmentRow {
            key: key.to_string(),
            label: key.to_string(),
            enabled: false,
            min: String::new(),
            max: String::new(),
        })
        .into();
    app.filters.push(crate::model::StatFilterRow {
        id: "explicit.stat_1".to_string(),
        ..Default::default()
    });
    app.remember_filter_texts();
    let mut kept = |typed: &str| {
        let typed = || typed.to_string();
        app.ilvl_filter.min = typed();
        app.quality_filter.min = typed();
        app.waystone_filter.min = typed();
        app.price_filter.max = typed();
        app.filters[0].min = typed();
        for e in &mut app.equipment {
            e.max = typed();
        }
        app.filters_edited();
        [
            &app.ilvl_filter.min,
            &app.quality_filter.min,
            &app.waystone_filter.min,
            &app.equipment[0].max,
            &app.equipment[1].max,
            &app.equipment[2].max,
            &app.price_filter.max,
            &app.filters[0].min,
        ]
        .map(String::clone)
    };
    assert_eq!(kept("0"), ["0"; 8]);
    let most = ["100", "30", "16", "6", "100", "999", "999", "999"];
    assert_eq!(kept("999"), most);
    assert_eq!(kept("-5"), ["5", "5", "5", "5", "5", "5", "5", "-5"]);
    let decimal = kept("1,5x");
    assert_eq!(decimal[5..], ["1.5"; 3]);
    assert_eq!(kept("abc"), [""; 8]);
}

#[test]
fn empty_affix_filters_start_at_the_open_count() {
    let mut site = Site::new();
    for (text, want) in [
        (HELMET, vec![("# Empty Prefix Modifiers", "2", false)]),
        (BOW, vec![]),
    ] {
        site.app.item_text = text.to_string();
        site.app.start_price_check(&site.ctx);
        let rows: Vec<_> = site
            .app
            .filters
            .iter()
            .filter(|f| f.label.starts_with("# Empty"))
            .map(|f| (f.label.as_str(), f.min.as_str(), f.enabled))
            .collect();
        assert_eq!(rows, want);
    }
}

fn sellers(places: std::ops::RangeInclusive<usize>) -> Vec<String> {
    places.map(|n| format!("Seller{n}")).collect()
}

#[test]
fn a_page_costs_one_fetch_the_first_time_and_nothing_after() {
    let mut site = Site::selling(34, 247);
    assert_eq!(site.requests(), (1, 1));
    assert_eq!(site.sellers(), sellers(1..=10));

    site.turn_to(1);
    assert_eq!(site.requests(), (1, 2));
    assert_eq!(site.sellers(), sellers(11..=20));
    let asked = site.asked.lock().unwrap().clone();
    let fetch = "/api/trade2/fetch/11,12,13,14,15,16,17,18,19,20?query=q";
    assert!(asked.iter().any(|p| p.starts_with(fetch)), "{asked:?}");

    site.turn_to(3);
    assert_eq!(site.requests(), (1, 3));
    assert_eq!(site.sellers(), sellers(31..=34));

    for (page, expected) in [(0, 1..=10), (1, 11..=20), (3, 31..=34)] {
        site.app.turn_to(page, &site.ctx);
        assert!(!site.app.pages.loading());
        assert_eq!(site.sellers(), sellers(expected));
    }
    assert_eq!(site.requests(), (1, 3));
}

#[test]
fn the_pricing_setting_changes_the_price_without_a_new_search() {
    let mut site = Site::selling(34, 247);
    let sent = site.requests();
    for (pricing, size, amount, words) in [
        ("p25", 5, 3.25, "P25 of the first 10"),
        ("median", 3, 2.0, "median of the first 3"),
        ("median", 5, 3.0, "median of the first 5"),
        ("median", 10, 5.5, "median of the first 10"),
        ("trimmed", 5, 4.5, "trimmed average of 8"),
    ] {
        site.app.config.pricing = pricing.to_string();
        site.app.config.median_size = size;
        site.app.pump(&site.ctx);
        let Phase::Done(pc) = &site.app.phase else {
            panic!("no results");
        };
        assert_eq!(site.app.asking_price(pc).unwrap().amount, amount);
        assert_eq!(site.app.asking_words(pc), words);
    }
    assert_eq!(site.requests(), sent);
}

#[test]
fn a_bad_pricing_in_the_config_falls_back() {
    let json = br#"{"pricing": "cheapest", "median_size": 4}"#;
    let config = Config::parse(std::path::Path::new("config.json"), json).unwrap();
    assert_eq!((config.pricing.as_str(), config.median_size), ("p25", 5));
}

#[test]
fn turning_pages_leaves_the_first_page_and_its_price_alone() {
    let mut site = Site::selling(34, 247);
    let first = |app: &QuickModeApp| {
        let Phase::Done(pc) = &app.phase else {
            panic!("no results");
        };
        let ids: Vec<String> = pc.listings.iter().map(|e| e.id.clone()).collect();
        (ids, app.asking_price(pc).map(|p| (p.amount, p.currency)))
    };
    let before = first(&site.app);
    assert_eq!(before.0.len(), 10);
    assert!(before.1.is_some());
    for page in [1, 3, 0] {
        site.turn_to(page);
        assert_eq!(first(&site.app), before);
    }
}

#[test]
fn a_late_page_of_an_old_search_is_ignored() {
    let mut site = Site::selling(34, 247);
    let old = site.app.query_gen;
    site.market.lock().unwrap().further_wait = true;
    site.app.turn_to(1, &site.ctx);
    assert!(site.app.pages.loading());
    assert!(site.app.if_queued(true, false));
    site.app.rerun_query(&site.ctx);
    assert!(!site.app.pages.loading());
    site.settle();
    site.market.lock().unwrap().further_wait = false;

    let _ = site.app.tx.send((old, Msg::Page(1, Ok(Vec::new()))));
    site.app.pump(&site.ctx);
    assert_eq!(site.page(), Some(0));
    assert_eq!(site.sellers(), sellers(1..=10));
    site.turn_to(1);
    assert_eq!(
        site.sellers(),
        sellers(11..=20),
        "fetched for the new search"
    );
}

#[test]
fn a_page_that_failed_can_be_tried_again() {
    let mut site = Site::selling(34, 247);
    site.turn_to(1);
    site.market.lock().unwrap().further_fail = true;
    site.turn_to(2);
    assert!(matches!(site.app.shown_page(), pages::Page::Failed(_)));
    assert!(matches!(site.app.phase, Phase::Done(_)));
    let spent = site.requests();
    site.turn_to(1);
    assert_eq!(site.sellers(), sellers(11..=20), "still there");
    assert_eq!(site.requests(), spent);

    site.market.lock().unwrap().further_fail = false;
    site.turn_to(2);
    assert_eq!(site.sellers(), sellers(21..=30));
    assert_eq!(site.requests(), (spent.0, spent.1 + 1));
}

#[test]
fn every_new_search_starts_at_the_first_page() {
    let mut site = Site::selling(34, 247);
    site.turn_to(2);
    site.app.rerun_query(&site.ctx);
    site.settle();
    assert_eq!(site.page(), Some(0));
    assert_eq!(site.sellers(), sellers(1..=10));

    site.turn_to(2);
    site.price_a_ring();
    assert_eq!(site.page(), Some(0));
    assert_eq!(site.requests(), (3, 5));
}

#[test]
fn only_the_page_stopped_at_is_fetched_when_leafing_quickly() {
    let mut site = Site::selling(100, 247);
    site.market.lock().unwrap().further_wait = true;
    for page in 1..=6 {
        site.app.turn_to(page, &site.ctx);
    }
    site.market.lock().unwrap().further_wait = false;
    site.until(|app| !app.pages.loading());
    assert_eq!(site.sellers(), sellers(61..=70));
    assert_eq!(
        site.requests(),
        (1, 3),
        "the first page, the second and the seventh"
    );
}

#[test]
fn there_are_as_many_pages_as_the_search_gave_listings_for() {
    let pages = |ids, total| Site::selling(ids, total).app.pager().map(|p| p.pages);
    assert_eq!(pages(7, 7), None);
    assert_eq!(pages(10, 10), None);
    assert_eq!(pages(31, 31), Some(4));
    assert_eq!(pages(100, 100), Some(10));

    let mut site = Site::selling(100, 5310);
    assert_eq!(site.app.pager().map(|p| p.pages), Some(10));
    site.turn_to(9);
    let pager = site.app.pager().unwrap();
    assert_eq!(pager.range(), "91–100 of 5310");
    assert_eq!((pager.back(), pager.next()), (Some(8), None));
    assert!(pager.next_help().contains("first 100"));
    site.turn_to(10);
    assert_eq!(site.page(), Some(9), "there is no eleventh page");

    let mut site = Site::selling(31, 31);
    site.turn_to(3);
    assert_eq!(site.app.pager().unwrap().range(), "31 of 31");
}

#[test]
fn a_paste_without_text_says_so_and_keeps_the_session() {
    let mut site = Site::new();
    let ctx = site.ctx.clone();
    let sid = "0123456789abcdef0123456789abcdef";
    site.app.set_session_id(sid, &ctx);
    for nothing in [None, Some(" \n")] {
        site.app.settings_note = None;
        let gen = site.app.session_gen;
        site.app.apply_session_paste(gen, nothing, &ctx);
        assert_eq!(site.app.config.poesessid.as_deref(), Some(sid));
        assert!(site.app.settings_note.is_some());
    }
    site.app.note_refused_session(true);
    site.app.set_session_id("", &ctx);
    assert_eq!(site.app.settings_note, None);
}

const SWORD: &str = include_str!("../../parser/tests/items/rare_sword_crafted_desecrated.txt");

fn sword_stats() -> StatDefinitions {
    let physical = "#% increased Physical Damage";
    let accuracy = "# to Accuracy Rating";
    let adds = "Adds # to # Physical Damage";
    let list = [
        ("explicit", physical, 1),
        ("desecrated", physical, 1),
        ("fractured", physical, 1),
        ("explicit", accuracy, 2),
        ("desecrated", accuracy, 2),
        ("explicit", adds, 3),
        ("crafted", adds, 3),
    ];
    let entries = list.map(|(kind, text, n)| {
        serde_json::json!({"id": format!("{kind}.stat_{n}"), "text": text, "type": kind})
    });
    let doc = serde_json::json!({"result": [{"id": "all", "label": "All", "entries": entries}]});
    StatDefinitions::from_json(&doc.to_string()).unwrap()
}

#[test]
fn mods_are_searched_from_any_source_until_one_is_picked() {
    let mut site = Site::with("", sword_stats());
    site.app.item_text = SWORD.to_string();
    site.app.start_price_check(&site.ctx);
    let searched = |site: &Site| -> Vec<(String, Option<f64>)> {
        let rows = site.app.filters.iter().filter(|r| r.id.contains("stat_"));
        let picked = rows.map(crate::model::StatFilterRow::selection);
        picked.map(|s| (s.id, s.min)).collect()
    };
    let normal = [
        ("explicit.stat_1".to_string(), Some(226.0)),
        ("explicit.stat_2".to_string(), Some(128.0)),
        ("explicit.stat_3".to_string(), Some(43.0)),
    ];
    assert_eq!(searched(&site), normal);

    let physical = &mut site.app.filters[0];
    let sources = |row: &crate::model::StatFilterRow| {
        let sources = row.narrowings.iter().map(|n| n.source);
        sources.collect::<Vec<_>>()
    };
    assert_eq!(
        sources(physical),
        [ModSource::Fractured, ModSource::Desecrated]
    );
    physical.narrow(Some(ModSource::Desecrated));
    assert_eq!(physical.worded("Damage"), "Damage (desecrated only)");
    let desecrated = ("desecrated.stat_1".to_string(), Some(59.0));
    assert_eq!(searched(&site)[0], desecrated);

    let physical = &mut site.app.filters[0];
    physical.narrow(None);
    assert_eq!(searched(&site), normal);

    let physical = &mut site.app.filters[0];
    physical.min = "200".to_string();
    physical.narrow(Some(ModSource::Fractured));
    let typed = ("fractured.stat_1".to_string(), Some(200.0));
    assert_eq!(searched(&site)[0], typed);
}

#[test]
fn unrevealed_mods_are_offered_but_not_searched() {
    let mut site = Site::with("", sword_stats());
    site.app.item_text = "Item Class: Two Hand Swords\nRarity: Rare\nTempest Needle\nGreatsword\n\
        --------\nItem Level: 81\n--------\n\
        { Desecrated Prefix Modifier \"\" }\nDesecrated Prefix\n\
        { Desecrated Suffix Modifier \"\" }\nDesecrated Suffix\n"
        .to_string();
    site.app.start_price_check(&site.ctx);
    let rows = site.app.filters.iter();
    let unrevealed: Vec<_> = rows.filter(|r| r.id.contains("unrevealed")).collect();
    assert_eq!(unrevealed.len(), 2);
    assert!(unrevealed.iter().all(|r| !r.enabled && r.min == "1"));
}

fn popup_texts(site: &mut Site, events: Vec<egui::Event>) -> Vec<(String, f32)> {
    let mut events = Some(events);
    let mut texts = Vec::new();
    for _ in 0..30 {
        site.app.dress(&site.ctx, Surface::Popup);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 1300.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            events: events.take().unwrap_or_default(),
            ..Default::default()
        };
        let mut out = site.ctx.run_ui(input, |ctx| {
            site.app.show(ctx, Surface::Popup, 1024.0);
        });
        out.textures_delta.clear();
        texts = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t.galley.text().to_string(), t.pos.y)),
                _ => None,
            })
            .collect();
    }
    texts
}

#[test]
fn the_trade_site_look_shows_a_price_bar_and_no_card_of_your_own_item() {
    let mut site = Site::selling(10, 10);
    site.app.config.look = crate::looks::Look::TradeSite;
    site.app.item_text = CUIRASS.to_string();
    site.app.start_price_check(&site.ctx);
    site.settle();
    let heights = |texts: &[(String, f32)], want: &str| -> Vec<f32> {
        let found = texts.iter().filter(|(words, _)| words == want);
        found.map(|(_, y)| *y).collect()
    };
    let texts = popup_texts(&mut site, Vec::new());
    for gone in [
        "Your Item",
        "Warlord Cuirass",
        "+270 to maximum Life",
        "Requires Level 80, 121 Str",
    ] {
        assert!(heights(&texts, gone).is_empty(), "{gone} in {texts:?}");
    }
    for shown in [
        "Sol Keep Warlord Cuirass",
        "Price Estimate:",
        "3.25\u{d7}",
        "P25 of the first 10, 1 to 10",
    ] {
        assert_eq!(heights(&texts, shown).len(), 1, "{shown} in {texts:?}");
    }
    let bar = heights(&texts, "Price Estimate:");
    let listings = heights(&texts, "Exact Price:");
    let count = heights(&texts, "Showing 10 results");
    assert!(count[0] < bar[0] && bar[0] < listings[0], "{texts:?}");

    let scrolled = popup_texts(
        &mut site,
        vec![
            egui::Event::PointerMoved(egui::pos2(400.0, 800.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -400.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    assert_eq!(heights(&scrolled, "Price Estimate:"), bar);
    assert_ne!(heights(&scrolled, "Exact Price:"), listings);
}

const UNNAMED: &str = include_str!("../../parser/tests/items/unique_jewel_unidentified.txt");

fn copied_unnamed(uniques: &[&str]) -> Site {
    let mut entries = vec![serde_json::json!({"type": "Diamond"})];
    entries.extend(
        uniques
            .iter()
            .map(|n| serde_json::json!({"type": "Diamond", "name": n})),
    );
    let items = serde_json::json!({"result": [{"entries": entries}]}).to_string();
    let items = ItemDefinitions::from_json(&items).unwrap();
    let mut site = Site::stocked("", StatDefinitions::default(), items).checked(Duration::ZERO);
    site.app.item_text = UNNAMED.to_string();
    site.app.start_price_check(&site.ctx);
    site
}

fn searched(site: &Site) -> serde_json::Value {
    let filters = site.app.detailed_filters();
    let item = site.app.item.as_ref().unwrap();
    let request = trade_api::build_detailed_query(item, site.app.client.items(), &filters);
    serde_json::to_value(request).unwrap()["query"].take()
}

#[test]
fn an_unidentified_unique_is_not_searched_until_it_is_named() {
    let mut site = copied_unnamed(&["The Adorned", "Megalomaniac"]);
    let names = |site: &Site| site.app.unnamed.as_ref().map(|u| u.names.clone());
    assert_eq!(names(&site).unwrap(), ["Megalomaniac", "The Adorned"]);
    site.app.rerun_query(&site.ctx);
    assert_eq!(site.requests(), (0, 0));

    site.app.name_unique(&site.ctx, Some("The Adorned"));
    site.settle();
    assert_eq!(site.requests().0, 1);
    let query = searched(&site);
    assert_eq!(query["name"], "The Adorned");
    assert_eq!(query["type"], "Diamond");
    let misc = &query["filters"]["misc_filters"]["filters"];
    assert_eq!(misc["identified"]["option"], "false");

    assert_eq!(site.app.last_query_hash, None);
    site.app.start_price_check(&site.ctx);
    assert!(names(&site).is_some());
}

#[test]
fn a_base_with_one_unique_names_it_without_asking() {
    let mut site = copied_unnamed(&["The Adorned", "INCOMPLETE"]);
    assert!(site.app.unnamed.is_none());
    site.settle();
    assert_eq!(searched(&site)["name"], "The Adorned");
}

#[test]
fn an_unlisted_unidentified_unique_can_still_be_searched_by_its_base() {
    let mut site = copied_unnamed(&["The Adorned", "Megalomaniac"]);
    site.app.name_unique(&site.ctx, None);
    site.settle();
    let query = searched(&site);
    assert_eq!(query.get("name"), None);
    assert_eq!(query["type"], "Diamond");
}

#[test]
fn a_reward_read_off_the_screen_is_priced_like_a_copied_one() {
    let mut site = Site::new();
    let (tx, rx) = channel();
    site.app.hotkey_rx = rx;
    let read = |line: &str| Hotkey::Read {
        lines: vec![line.to_string()],
    };
    tx.send(read("nothing known here")).unwrap();
    site.app.pump(&site.ctx);
    assert!(site.app.hint.is_some() && site.app.item.is_none());

    tx.send(read("@ 1X Vaal Orb")).unwrap();
    site.app.pump(&site.ctx);
    assert!(site.app.hint.is_none());
    assert_eq!(site.app.exchange_want_id, "vaal");
}

#[test]
fn the_exact_base_is_searched_only_while_ticked() {
    const RINGS: &str = r#"{"result":[{"id":"accessory","label":"Accessories","entries":[
        {"type":"Topaz Ring"},{"type":"Ruby Ring"}]}]}"#;
    let items = ItemDefinitions::from_json(RINGS).unwrap();
    let mut site = Site::stocked("", StatDefinitions::default(), items).checked(Duration::ZERO);
    site.price_a_ring();
    let base = site.app.base_filter.as_ref().unwrap();
    assert_eq!(base.label(), "Base type: Topaz Ring");
    assert!(!base.enabled);
    assert!(searched(&site).get("type").is_none());
    let (wide, link) = (site.app.current_search(), site.app.trade_url());

    site.app.base_filter.as_mut().unwrap().enabled = true;
    site.app.filters_edited();
    assert!(site.app.filter_dirty);
    assert_eq!(searched(&site)["type"], "Topaz Ring");
    assert_ne!(site.app.current_search(), wide);
    assert_ne!(site.app.trade_url(), link);
    site.app.rerun_query(&site.ctx);
    site.settle();
    assert!(site.app.exact_base() && !site.app.filter_dirty);

    site.app.item_text = RING.replace("Topaz", "Ruby");
    site.app.start_price_check(&site.ctx);
    site.settle();
    let base = site.app.base_filter.as_ref().unwrap();
    assert_eq!((base.name.as_str(), base.enabled), ("Ruby Ring", false));

    site.app.item_text = UNIQUE.to_string();
    site.app.start_price_check(&site.ctx);
    site.settle();
    assert!(site.app.base_filter.is_none());
}
