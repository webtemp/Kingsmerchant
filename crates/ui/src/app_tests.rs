use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use trade_api::{CurrencyDefinitions, ItemDefinitions, StatDefinitions};

use super::*;

const SID: &str = "0123456789abcdef0123456789abcdef";
const RING: &str = include_str!("../../parser/tests/items/rare_ring.txt");
const LINEAGE_GEM: &str = include_str!("../../parser/tests/items/lineage_gem.txt");
const UNIQUE: &str = "Item Class: Belts\nRarity: Unique\nHeadhunter\nHeavy Belt";
const COOLDOWN: &str = "X-Rate-Limit-Policy: p\r\nX-Rate-Limit-Rules: Ip\r\n\
                        X-Rate-Limit-Ip: 50:10:60\r\nX-Rate-Limit-Ip-State: 1:10:30\r\n";

struct Site {
    app: QuickModeApp,
    ctx: egui::Context,
    asked: Arc<Mutex<Vec<String>>>,
}

const VAAL: &str = r#"{"result":[{"id":"Currency","entries":[{"id":"vaal","text":"Vaal Orb","image":"/vaal.png"}]}]}"#;

fn answer(mut stream: TcpStream, fetch_headers: &str, asked: &Mutex<Vec<String>>) -> Option<()> {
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
    reader.read_exact(&mut vec![0; length]).ok()?;
    let (status, headers, body) = if path.contains("/Currencies/arjuns-medal") {
        (
            "200 OK",
            "",
            r#"{"ApiId":"arjuns-medal","CurrentPrice":6.15,"IconUrl":"http://127.0.0.1/gem.png"}"#,
        )
    } else if path.contains("/trade2/search/") {
        ("200 OK", "", r#"{"id":"q","result":["a"],"total":1}"#)
    } else if path.contains("/trade2/fetch/") {
        ("200 OK", fetch_headers, r#"{"result":[]}"#)
    } else if path == "/api/profile" {
        ("401 Unauthorized", "", "{}")
    } else {
        ("404 Not Found", "", "{}")
    };
    asked.lock().unwrap().push(path);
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
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&asked);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let log = Arc::clone(&log);
                std::thread::spawn(move || answer(stream, headers, &log));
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
        client_config.estimate_base_url = base;
        let client = Arc::new(TradeClient::new(
            transport,
            client_config,
            StatDefinitions::default(),
            ItemDefinitions::default(),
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
        }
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
        label: String::new(),
        enabled: false,
        min: String::new(),
        max: String::new(),
        is_implicit: false,
        origin: crate::model::ModOrigin::default(),
        values: Vec::new(),
        mods: Vec::new(),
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
