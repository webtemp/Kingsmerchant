use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;

const LISTINGS: &str = include_str!("listings.json");
const EXCHANGE: &str = include_str!("../../../trade-api/tests/fixtures/api/exchange_response.json");
const LEAGUES: &str = r#"{"result":[{"id":"Conquerors of Wraeclast","text":"Conquerors of Wraeclast"},{"id":"HC Conquerors of Wraeclast","text":"HC Conquerors of Wraeclast"},{"id":"Standard","text":"Standard"},{"id":"Hardcore","text":"Hardcore"}]}"#;
const ESTIMATE: &str =
    r#"{"error":0,"currency":"exalted","min":15.0,"max":28.0,"pred_confidence_score":84.2}"#;
const SCOUT_LEAGUES: &str =
    r#"[{"Value":"Standard","ShortName":"standard","IsCurrent":true,"DivinePrice":327.0}]"#;
const NAMES: &str = r#"{"vaal":{"name":"Vaal Orb"}}"#;
const TRADES: &str = r#"{"markets":[
{"league":"Standard","market_pair":["Metadata/Items/Currency/CurrencyAddModToRare","vaal"],"volume_traded":{"Metadata/Items/Currency/CurrencyAddModToRare":1700,"vaal":1000}},
{"league":"Standard","market_pair":["Metadata/Items/Currency/CurrencyRerollRare","vaal"],"volume_traded":{"Metadata/Items/Currency/CurrencyRerollRare":1700,"vaal":10000}},
{"league":"Standard","market_pair":["Metadata/Items/Currency/CurrencyRerollRare","Metadata/Items/Currency/CurrencyAddModToRare"],"volume_traded":{"Metadata/Items/Currency/CurrencyRerollRare":100,"Metadata/Items/Currency/CurrencyAddModToRare":1540}}]}"#;
const SCOUT_PRICE: &str = r#"{"ApiId":"vaal","Text":"Vaal Orb","CategoryApiId":"currency","CurrentPrice":2.4,"IconUrl":"https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvQ3VycmVuY3lWYWFsIiwic2NhbGUiOjEsInJlYWxtIjoicG9lMiJ9XQ/72bc84396c/CurrencyVaal.png","PriceLogs":[{"Time":"2026-12-19T00:00:00Z","Price":1.9,"Quantity":4210},{"Time":"2026-12-20T00:00:00Z","Price":2.0,"Quantity":3980},{"Time":"2026-12-21T00:00:00Z","Price":2.2,"Quantity":5120},{"Time":"2026-12-22T00:00:00Z","Price":2.1,"Quantity":4875},{"Time":"2026-12-23T00:00:00Z","Price":2.3,"Quantity":5240},{"Time":"2026-12-24T00:00:00Z","Price":2.5,"Quantity":6010},{"Time":"2026-12-25T00:00:00Z","Price":2.4,"Quantity":5530}]}"#;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mode {
    Normal,
    NoScout,
    Stall,
    Empty,
    Error,
    RateLimited,
    FirstUnpriced,
    SecondPage(Trouble),
    Crafting(Scan),
}

// How the craft advisor's scan goes after a few mods.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Scan {
    Finishes,
    Waits,
    TurnedAway,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Trouble {
    Slow,
    FailsOnce,
    Unpriced,
    Limited,
}

// What the searches of a scan find: (price, currency, listed). The first three are the item and the scouts.
const SCANNED: [(u32, &str, usize); 11] = [
    (20, "exalted", 247),
    (60, "exalted", 88),
    (160, "exalted", 52),
    (45, "exalted", 131),
    (2, "divine", 18),
    (26, "exalted", 2),
    (0, "exalted", 0),
    (32, "exalted", 64),
    (18, "exalted", 40),
    (95, "exalted", 1),
    (24, "exalted", 12),
];
const HALF_USED: &str = "X-Rate-Limit-Policy: s\r\nX-Rate-Limit-Rules: Ip\r\n\
    X-Rate-Limit-Ip: 10:60:60\r\nX-Rate-Limit-Ip-State: 6:60:0\r\n";
const LISTED: usize = 34;
const PER_PAGE: usize = 10;

pub(crate) fn serve(mode: Mode, art: bool) -> Result<String> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let base = format!("http://{}", listener.local_addr()?);
    let searches = Arc::new(AtomicUsize::new(0));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let searches = Arc::clone(&searches);
            std::thread::spawn(move || {
                let _ = handle(stream, mode, art, &searches);
            });
        }
    });
    Ok(base)
}

fn definitions(name: &str) -> (u16, String) {
    let dir = std::env::var("UI_PREVIEW_DEFINITIONS").unwrap_or_default();
    match std::fs::read_to_string(format!("{dir}/{name}.json")) {
        Ok(body) => (200, body),
        Err(e) => (500, format!("definitions `{dir}/{name}.json`: {e}")),
    }
}

pub(crate) fn saved_mods() -> Option<trade_api::ModDefinitions> {
    let (_, json) = definitions("mods");
    trade_api::ModDefinitions::from_json(&json)
}

pub(crate) fn saved_icons() -> Option<trade_api::icons::ItemIcons> {
    let (_, json) = definitions("icons");
    let paths = serde_json::from_str(&json).ok()?;
    let site = trade_api::icons::DEFAULT_BASE_URL;
    Some(trade_api::icons::ItemIcons::new(site, paths))
}

fn respond(path: &str, mode: Mode, art: bool) -> (u16, String) {
    if let Some(name) = path.strip_prefix("/api/trade2/data/") {
        return match name {
            "leagues" => (200, LEAGUES.to_string()),
            _ => definitions(name),
        };
    }
    if path.starts_with("/api/trade2/search") {
        return match mode {
            Mode::Stall => {
                std::thread::sleep(Duration::from_mins(1));
                (504, String::new())
            }
            Mode::Empty => (200, r#"{"id":"q","result":[],"total":0}"#.to_string()),
            Mode::Error => (
                500,
                r#"{"error":{"code":8,"message":"Internal error"}}"#.to_string(),
            ),
            Mode::RateLimited => (
                429,
                r#"{"error":{"code":3,"message":"Rate limit exceeded"}}"#.to_string(),
            ),
            Mode::Normal
            | Mode::NoScout
            | Mode::FirstUnpriced
            | Mode::SecondPage(_)
            | Mode::Crafting(_) => {
                let ids: Vec<String> = (0..LISTED).map(|i| format!("{i:064}")).collect();
                let body = serde_json::json!({"id": "q", "result": ids, "total": 247});
                (200, body.to_string())
            }
        };
    }
    if let Some(rest) = path.strip_prefix("/api/trade2/fetch/") {
        let (ids, query) = rest.split_once('?').unwrap_or((rest, ""));
        return fetch(ids, query, mode, art);
    }
    if path.starts_with("/api/trade2/exchange") {
        return (200, EXCHANGE.to_string());
    }
    if path.starts_with("/api?") {
        return (200, ESTIMATE.to_string());
    }
    if path == "/api/profile" {
        return (200, r#"{"name":"Exile#0000"}"#.to_string());
    }
    if path == "/poe2/Leagues" {
        return (200, SCOUT_LEAGUES.to_string());
    }
    if path == "/base_items.min.json" {
        return (200, NAMES.to_string());
    }
    if path.starts_with("/market/") && mode != Mode::NoScout {
        return (200, TRADES.to_string());
    }
    if path.starts_with("/poe2/Leagues/") && mode != Mode::NoScout {
        let id = path.split(['/', '?']).nth(5).unwrap_or_default();
        return (
            200,
            match id {
                "chaos" => r#"{"ApiId":"chaos","CurrentPrice":15.4}"#.to_string(),
                "divine" => r#"{"ApiId":"divine","CurrentPrice":327.0}"#.to_string(),
                _ => SCOUT_PRICE.to_string(),
            },
        );
    }
    (404, "{}".to_string())
}

fn scanned(search: usize, scan: Scan) -> (u16, String, &'static str) {
    if search > 0 {
        std::thread::sleep(Duration::from_millis(700));
    }
    if search == 6 && scan == Scan::TurnedAway {
        return (403, String::new(), "cf-mitigated: challenge\r\n");
    }
    if search == 8 {
        return (500, "{}".to_string(), "");
    }
    let total = SCANNED[search % SCANNED.len()].2;
    let ids: Vec<String> = (0..total.min(PER_PAGE))
        .map(|i| format!("{i:064}"))
        .collect();
    let body = serde_json::json!({"id": format!("scan{search}"), "result": ids, "total": total});
    let headers = match scan {
        Scan::Waits if search == 5 => HALF_USED,
        _ => "",
    };
    (200, body.to_string(), headers)
}

fn fetch(ids: &str, query: &str, mode: Mode, art: bool) -> (u16, String) {
    static FAILED: AtomicBool = AtomicBool::new(false);
    let scan = query.split("query=scan").nth(1).unwrap_or_default();
    let scan = scan.split('&').next().and_then(|n| n.parse::<usize>().ok());
    let places: Vec<usize> = ids.split(',').filter_map(|id| id.parse().ok()).collect();
    let second = places.first() == Some(&PER_PAGE);
    let trouble = match mode {
        Mode::SecondPage(trouble) if second => Some(trouble),
        _ => None,
    };
    match trouble {
        Some(Trouble::Slow) => std::thread::sleep(Duration::from_mins(1)),
        Some(Trouble::Limited) => return (429, "{}".to_string()),
        Some(Trouble::FailsOnce) if !FAILED.swap(true, Ordering::Relaxed) => {
            let body = r#"{"error":{"code":8,"message":"Internal error"}}"#;
            return (500, body.to_string());
        }
        _ => {}
    }
    let canned = if art {
        LISTINGS.to_string()
    } else {
        LISTINGS.replace("\"icon\":", "\"hidden\":")
    };
    let canned: serde_json::Value = serde_json::from_str(&canned).unwrap_or_default();
    let listings: Vec<_> = places
        .into_iter()
        .map(|n| {
            let page = n / PER_PAGE;
            let mut listing = canned["result"][(n + page) % PER_PAGE].clone();
            if page > 0 {
                let name = format!("Page{}Seller{}", page + 1, n + 1);
                listing["listing"]["account"]["name"] = format!("{name}#0000").into();
                listing["listing"]["account"]["lastCharacterName"] = name.clone().into();
                listing["listing"]["price"]["currency"] = "divine".into();
                listing["listing"]["price"]["amount"] = (n as f64 / 2.0 - 1.5).into();
                listing["item"]["name"] = name.into();
            }
            if let (Mode::Crafting(_), Some(search)) = (mode, scan) {
                let (amount, currency, _) = SCANNED[search % SCANNED.len()];
                listing["listing"]["price"]["amount"] = amount.into();
                listing["listing"]["price"]["currency"] = currency.into();
                // Attack and melee skills, and Vampiric Sand Disks.
                if search == 1 || search == 2 {
                    listing["item"]["extended"]["hashes"] = serde_json::json!({
                        "crafted": [["crafted.stat_3035140377", [0]]],
                        "explicit": [
                            ["explicit.stat_9187492", [0]],
                            ["explicit.stat_2092597503", [1]],
                            ["explicit.stat_4084872391", [1]],
                        ],
                    });
                }
            }
            if trouble == Some(Trouble::Unpriced) || (mode == Mode::FirstUnpriced && page == 0) {
                listing["listing"]["price"] = serde_json::Value::Null;
            }
            listing
        })
        .collect();
    (200, serde_json::json!({ "result": listings }).to_string())
}

fn handle(mut stream: TcpStream, mode: Mode, art: bool, searches: &AtomicUsize) -> Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = v.trim().parse()?;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let mut parts = first.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or("/"));
    if method == "POST" || path.starts_with("/api/trade2/whisper") {
        eprintln!(
            "{method} {} {}",
            path.split('?').next().unwrap_or(path),
            String::from_utf8_lossy(&body)
        );
    }
    let (status, reply, extra) = match mode {
        Mode::Crafting(scan) if path.starts_with("/api/trade2/search") => {
            scanned(searches.fetch_add(1, Ordering::Relaxed), scan)
        }
        _ => {
            let (status, reply) = respond(path, mode, art);
            let retry = match status {
                429 => "Retry-After: 30\r\n",
                _ => "",
            };
            (status, reply, retry)
        }
    };
    write!(
        stream,
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n",
        reply.len()
    )?;
    stream.write_all(reply.as_bytes())?;
    Ok(())
}
