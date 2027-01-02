use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use tokio::time::Instant;
use trade_api::http::{HttpRequest, HttpResponse, HttpTransport};
use trade_api::{
    ClientConfig, CurrencyDefinitions, DetailedFilters, Error, ItemDefinitions, PriceCheck,
    StatDefinitions, StatSelection, TradeClient,
};

const SEARCHES: &str = "5:10:60,15:60:300,30:300:1800,300:21600:3600";
const FETCHES: &str = "12:4:10,16:12:300,50:300:300,1000:21600:1800";
const SESSION: &str = "0123456789abcdef0123456789abcdef";
const TOO_COMPLEX: &str = r#"{"error":{"code":2,"message":"Query is too complex"}}"#;

struct Sent {
    at: Instant,
    search: bool,
    cookie: bool,
    body: String,
}

type Refusal = fn(&str) -> Option<(u16, Option<u64>)>;

struct Live {
    sent: Mutex<Vec<Sent>>,
    searches: &'static str,
    refusal: Mutex<Refusal>,
}

struct Transport(Arc<Live>);

#[async_trait]
impl HttpTransport for Transport {
    async fn execute(&self, request: HttpRequest) -> Result<HttpResponse, Error> {
        let search = request.url.contains("/search/");
        let asked = request.body.unwrap_or_default();
        self.0.sent.lock().unwrap().push(Sent {
            at: Instant::now(),
            search,
            cookie: request.headers.iter().any(|(k, _)| k == "Cookie"),
            body: asked.clone(),
        });
        let (policy, limit) = if search {
            ("trade-search-request-limit", self.0.searches)
        } else {
            ("trade-fetch-request-limit", FETCHES)
        };
        let windows = limit.split(',').map(|b| b.split(':').nth(1).unwrap());
        let unused: Vec<String> = windows.map(|window| format!("0:{window}:0")).collect();
        let mut headers = vec![
            ("X-Rate-Limit-Policy".to_string(), policy.to_string()),
            ("X-Rate-Limit-Rules".to_string(), "Ip".to_string()),
            ("X-Rate-Limit-Ip".to_string(), limit.to_string()),
            ("X-Rate-Limit-Ip-State".to_string(), unused.join(",")),
        ];
        let refused = self.0.refusal.lock().unwrap()(&asked).filter(|_| search);
        let (status, retry) = refused.unwrap_or((200, None));
        headers.extend(retry.map(|secs| ("Retry-After".to_string(), secs.to_string())));
        let body = match (status, search) {
            (200, true) => r#"{"id":"q","result":["a"],"total":1}"#,
            (200, false) => r#"{"result":[]}"#,
            (400, _) => TOO_COMPLEX,
            _ => "{}",
        };
        Ok(HttpResponse {
            status,
            headers,
            body: body.to_string(),
        })
    }
}

type Client = Arc<TradeClient<Transport>>;

fn live(searches: &'static str) -> (Client, Arc<Live>) {
    let live = Arc::new(Live {
        sent: Mutex::default(),
        searches,
        refusal: Mutex::new(|_| None),
    });
    let client = TradeClient::new(
        Transport(Arc::clone(&live)),
        ClientConfig::new("Mirage"),
        StatDefinitions::default(),
        ItemDefinitions::default(),
        CurrencyDefinitions::default(),
    );
    (Arc::new(client), live)
}

impl Live {
    fn refuse(&self, refusal: Refusal) {
        *self.refusal.lock().unwrap() = refusal;
    }

    fn count(&self) -> usize {
        self.sent.lock().unwrap().len()
    }

    fn at(&self, search: bool) -> Vec<Instant> {
        let sent = self.sent.lock().unwrap();
        let same = sent.iter().filter(|s| s.search == search);
        same.map(|s| s.at).collect()
    }

    fn most_searches_within(&self, secs: u64) -> usize {
        let at = self.at(true);
        let window = |from: &Instant| {
            let until = *from + Duration::from_secs(secs);
            at.iter().filter(|t| (*from..until).contains(t)).count()
        };
        at.iter().map(window).max().unwrap_or_default()
    }
}

fn ring() -> parser::Item {
    let text = "Item Class: Rings\nRarity: Rare\nHonour Spiral\nTopaz Ring\n";
    parser::parse_item(text).unwrap()
}

async fn by_hand(client: &Client) -> Result<PriceCheck, Error> {
    let filters = DetailedFilters::default();
    client.price_check_detailed(&ring(), &filters, 10).await
}

async fn in_background(client: &Client) -> Result<PriceCheck, Error> {
    let filters = DetailedFilters::default();
    let simplify = AtomicBool::new(false);
    client
        .price_check_in_background(&ring(), &filters, 10, &simplify)
        .await
}

#[tokio::test(start_paused = true)]
async fn background_checks_use_no_more_than_half_of_any_limit() {
    let (client, live) = live(SEARCHES);
    for _ in 0..25 {
        in_background(&client).await.unwrap();
    }
    let most = [10, 60, 300].map(|secs| live.most_searches_within(secs));
    assert_eq!(most, [2, 7, 15], "of 5, 15 and 30");
}

#[tokio::test(start_paused = true)]
async fn the_user_never_waits_after_a_background_check() {
    for limit in [SEARCHES, "4:10:60", "3:10:60", "2:10:60"] {
        for checks in 1..=12 {
            let (client, _) = live(limit);
            for _ in 0..checks {
                in_background(&client).await.unwrap();
            }
            let start = Instant::now();
            by_hand(&client).await.unwrap();
            assert_eq!(Instant::now(), start, "{limit} after {checks}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_lockout_ends_background_checks_instead_of_being_waited_out() {
    let (client, live) = live(SEARCHES);
    live.refuse(|_| Some((429, Some(1800))));
    by_hand(&client).await.unwrap_err();
    live.refuse(|_| None);
    let (start, sent) = (Instant::now(), live.count());
    let err = in_background(&client).await.unwrap_err();
    assert!(err.is_lockout(), "{err:?}");
    assert_eq!((Instant::now(), live.count()), (start, sent));
}

#[tokio::test(start_paused = true)]
async fn a_lockout_during_a_background_wait_ends_it() {
    let (client, live) = live(SEARCHES);
    in_background(&client).await.unwrap();
    in_background(&client).await.unwrap();
    let waiting = tokio::spawn({
        let client = Arc::clone(&client);
        async move { in_background(&client).await }
    });
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(client.background_wait(), Some(Duration::from_secs(7)));
    live.refuse(|_| Some((503, Some(4))));
    by_hand(&client).await.unwrap_err();
    let (start, sent) = (Instant::now(), live.count());
    let err = waiting.await.unwrap().unwrap_err();
    assert!(err.is_lockout(), "{err:?}");
    assert!(start.elapsed() <= Duration::from_secs(1));
    assert_eq!(live.count(), sent);
    assert_eq!(client.background_wait(), None);
}

#[tokio::test(start_paused = true)]
async fn a_session_removed_during_a_background_wait_is_not_sent() {
    let (client, live) = live(SEARCHES);
    client.set_poesessid(Some(SESSION.to_string()));
    in_background(&client).await.unwrap();
    in_background(&client).await.unwrap();
    let waiting = tokio::spawn({
        let client = Arc::clone(&client);
        async move { in_background(&client).await }
    });
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(live.count(), 4);
    client.set_poesessid(None);
    waiting.await.unwrap().unwrap();
    let cookies: Vec<bool> = live.sent.lock().unwrap().iter().map(|s| s.cookie).collect();
    assert_eq!(cookies, [true, true, true, true, false, false]);
}

fn resistances() -> DetailedFilters {
    let ids = ["3372524247", "4220027924", "1671376347"];
    let stats = ids.iter().zip([10.0, 20.0, 30.0]);
    let stats = stats.map(|(id, min)| StatSelection {
        id: format!("explicit.stat_{id}"),
        enabled: true,
        min: Some(min),
        max: None,
        twins: Vec::new(),
        swaps: Vec::new(),
    });
    DetailedFilters {
        stats: stats.collect(),
        ..Default::default()
    }
}

fn choices_in(body: &str) -> usize {
    body.matches(r#""type":"count""#).count()
}

#[tokio::test(start_paused = true)]
async fn a_search_found_too_complex_once_is_sent_simplified_from_then_on() {
    let (client, live) = live(SEARCHES);
    client.set_poesessid(Some(SESSION.to_string()));
    let filters = resistances();
    let full = client.detailed_request(&ring(), &filters);
    let full = serde_json::to_string(&full).unwrap();
    assert!(choices_in(&full) >= 3, "{full}");
    live.refuse(|body| (choices_in(body) >= 3).then_some((400, None)));

    let simplify = AtomicBool::new(false);
    for _ in 0..3 {
        let found = client
            .price_check_in_background(&ring(), &filters, 10, &simplify)
            .await
            .unwrap();
        assert!(found.simplified);
    }
    assert_eq!(live.at(true).len(), 4);
    let sent = live.sent.lock().unwrap();
    assert_eq!(sent.iter().filter(|s| s.body == full).count(), 1);
}
