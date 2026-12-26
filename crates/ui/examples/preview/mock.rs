use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use anyhow::Result;

const LISTINGS: &str = include_str!("listings.json");
const EXCHANGE: &str = include_str!("../../../trade-api/tests/fixtures/api/exchange_response.json");
const LEAGUES: &str = r#"{"result":[{"id":"Conquerors of Wraeclast","text":"Conquerors of Wraeclast"},{"id":"HC Conquerors of Wraeclast","text":"HC Conquerors of Wraeclast"},{"id":"Standard","text":"Standard"},{"id":"Hardcore","text":"Hardcore"}]}"#;
const ESTIMATE: &str =
    r#"{"error":0,"currency":"exalted","min":15.0,"max":28.0,"pred_confidence_score":84.2}"#;
const SCOUT_LEAGUES: &str =
    r#"[{"Value":"Standard","ShortName":"standard","IsCurrent":true,"DivinePrice":327.0}]"#;
const SCOUT_PRICE: &str = r#"{"ApiId":"vaal","Text":"Vaal Orb","CategoryApiId":"currency","CurrentPrice":2.4,"IconUrl":"https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvQ3VycmVuY3lWYWFsIiwic2NhbGUiOjEsInJlYWxtIjoicG9lMiJ9XQ/72bc84396c/CurrencyVaal.png","PriceLogs":[{"Time":"2026-12-19T00:00:00Z","Price":1.9,"Quantity":4210},{"Time":"2026-12-20T00:00:00Z","Price":2.0,"Quantity":3980},{"Time":"2026-12-21T00:00:00Z","Price":2.2,"Quantity":5120},{"Time":"2026-12-22T00:00:00Z","Price":2.1,"Quantity":4875},{"Time":"2026-12-23T00:00:00Z","Price":2.3,"Quantity":5240},{"Time":"2026-12-24T00:00:00Z","Price":2.5,"Quantity":6010},{"Time":"2026-12-25T00:00:00Z","Price":2.4,"Quantity":5530}]}"#;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mode {
    Normal,
    NoScout,
    Stall,
    Empty,
    Error,
    RateLimited,
}

pub(crate) fn serve(mode: Mode, art: bool) -> Result<String> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let base = format!("http://{}", listener.local_addr()?);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let _ = handle(stream, mode, art);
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
            Mode::Normal | Mode::NoScout => {
                let ids: Vec<String> = (1..=10).map(|i| format!("{i:x}").repeat(64)).collect();
                let body = serde_json::json!({"id": "q", "result": ids, "total": 247});
                (200, body.to_string())
            }
        };
    }
    if path.starts_with("/api/trade2/fetch") {
        let listings = if art {
            LISTINGS.to_string()
        } else {
            LISTINGS.replace("\"icon\":", "\"hidden\":")
        };
        return (200, listings);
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

fn handle(mut stream: TcpStream, mode: Mode, art: bool) -> Result<()> {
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
    let (status, reply) = respond(path, mode, art);
    let retry = if status == 429 {
        "Retry-After: 30\r\n"
    } else {
        ""
    };
    write!(
        stream,
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n{retry}Content-Length: {}\r\nConnection: close\r\n\r\n",
        reply.len()
    )?;
    stream.write_all(reply.as_bytes())?;
    Ok(())
}
