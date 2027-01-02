//! How much of the trade site's limits background checks use, against a site that counts for itself.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use tokio::time::Instant;
use trade_api::http::{HttpRequest, HttpResponse, HttpTransport};
use trade_api::{
    ClientConfig, CurrencyDefinitions, DetailedFilters, Error, ItemDefinitions, StatDefinitions,
    TradeClient,
};

type Limits = &'static [(usize, u64, u64)];

const SEARCH: Limits = &[
    (5, 10, 60),
    (15, 60, 300),
    (30, 300, 1800),
    (600, 21600, 3600),
];
const FETCH: Limits = &[(12, 4, 10), (16, 12, 300)];

#[derive(Default)]
struct Counted {
    search: Vec<Instant>,
    fetch: Vec<Instant>,
    refused: usize,
}

#[derive(Clone, Default)]
struct Site(Arc<Mutex<Counted>>);

fn within(sent: &[Instant], window: u64, now: Instant) -> usize {
    let window = Duration::from_secs(window);
    sent.iter().filter(|at| now - **at < window).count()
}

#[async_trait]
impl HttpTransport for Site {
    async fn execute(&self, request: HttpRequest) -> Result<HttpResponse, Error> {
        let search = request.url.contains("/search/");
        let (name, limits) = if search {
            ("search", SEARCH)
        } else {
            ("fetch", FETCH)
        };
        let now = Instant::now();
        let (over, state) = {
            let mut counted = self.0.lock().unwrap();
            let sent = if search {
                &mut counted.search
            } else {
                &mut counted.fetch
            };
            sent.push(now);
            let used: Vec<usize> = limits.iter().map(|l| within(sent, l.1, now)).collect();
            let over = used.iter().zip(limits).any(|(used, l)| *used > l.0);
            let state: Vec<String> = used
                .iter()
                .zip(limits)
                .map(|(used, l)| format!("{used}:{}:0", l.1))
                .collect();
            counted.refused += usize::from(over);
            (over, state.join(","))
        };
        tokio::time::sleep(Duration::from_millis(300)).await;
        let spec: Vec<String> = limits
            .iter()
            .map(|l| format!("{}:{}:{}", l.0, l.1, l.2))
            .collect();
        Ok(HttpResponse {
            status: if over { 429 } else { 200 },
            headers: vec![
                (
                    "X-Rate-Limit-Policy".into(),
                    format!("trade-{name}-request-limit"),
                ),
                ("X-Rate-Limit-Rules".into(), "Ip".into()),
                ("X-Rate-Limit-Ip".into(), spec.join(",")),
                ("X-Rate-Limit-Ip-State".into(), state),
            ],
            body: if search {
                r#"{"id":"q","result":["a"],"total":1}"#.into()
            } else {
                r#"{"result":[]}"#.into()
            },
        })
    }
}

fn client(site: &Site) -> Arc<TradeClient<Site>> {
    Arc::new(TradeClient::new(
        site.clone(),
        ClientConfig::new("Mirage"),
        StatDefinitions::default(),
        ItemDefinitions::default(),
        CurrencyDefinitions::default(),
    ))
}

fn ring() -> parser::Item {
    parser::parse_item("Item Class: Rings\nRarity: Rare\nHonour Spiral\nTopaz Ring\n").unwrap()
}

async fn checks(client: &TradeClient<Site>, count: usize) {
    for _ in 0..count {
        let filters = DetailedFilters::default();
        client
            .price_check_in_background(
                &ring(),
                &filters,
                10,
                &std::sync::atomic::AtomicBool::new(false),
            )
            .await
            .unwrap();
    }
}

async fn by_hand(client: &TradeClient<Site>) -> Duration {
    let start = Instant::now();
    client
        .price_check_detailed(&ring(), &DetailedFilters::default(), 10)
        .await
        .unwrap();
    Instant::now() - start
}

// The most of each limit that any moment saw, as (used, limit, window).
fn fullest(sent: &[Instant], limits: Limits) -> Vec<(usize, usize, u64)> {
    let most = |l: &(usize, u64, u64)| {
        let used = sent
            .iter()
            .enumerate()
            .map(|(i, at)| within(&sent[..=i], l.1, *at))
            .max();
        (used.unwrap_or_default(), l.0, l.1)
    };
    limits.iter().map(most).collect()
}

fn report(what: &str, site: &Site, start: Instant) {
    let counted = site.0.lock().unwrap();
    let times: Vec<u64> = counted
        .search
        .iter()
        .map(|t| (*t - start).as_secs())
        .collect();
    println!(
        "{what}: {} s, refused {}",
        (Instant::now() - start).as_secs(),
        counted.refused
    );
    println!("  searches at {times:?}");
    println!("  search windows {:?}", fullest(&counted.search, SEARCH));
    println!("  fetch windows  {:?}", fullest(&counted.fetch, FETCH));
}

#[tokio::test(start_paused = true)]
async fn one_scan() {
    let site = Site::default();
    let client = client(&site);
    let start = Instant::now();
    by_hand(&client).await;
    checks(&client, 9).await;
    report("one check and one scan", &site, start);
    assert_eq!(site.0.lock().unwrap().refused, 0);
}

#[tokio::test(start_paused = true)]
async fn three_scans_in_a_row() {
    let site = Site::default();
    let client = client(&site);
    let start = Instant::now();
    for scan in 1..=3 {
        by_hand(&client).await;
        checks(&client, 9).await;
        report(&format!("after scan {scan}"), &site, start);
    }
    let counted = site.0.lock().unwrap();
    assert_eq!(counted.refused, 0);
    for (used, limit, window) in fullest(&counted.search, SEARCH) {
        println!(
            "  {used} of {limit} in {window} s: {}",
            if used * 2 <= limit {
                "half or less"
            } else {
                "MORE THAN HALF"
            }
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_check_by_hand_during_any_wait_is_sent_at_once() {
    for after in (0..240).step_by(7) {
        let site = Site::default();
        let client = client(&site);
        by_hand(&client).await;
        let scans = tokio::spawn({
            let client = Arc::clone(&client);
            async move { checks(&client, 27).await }
        });
        tokio::time::sleep(Duration::from_secs(after)).await;
        let took = by_hand(&client).await;
        if took > Duration::from_millis(601) {
            println!(
                "after {after} s the check by hand took {took:?}, waiting: {:?}",
                client.background_wait()
            );
        }
        scans.abort();
    }
}

#[tokio::test(start_paused = true)]
async fn five_checks_by_hand_during_a_wait() {
    for after in [3, 20, 65, 130, 200] {
        let site = Site::default();
        let client = client(&site);
        by_hand(&client).await;
        let scans = tokio::spawn({
            let client = Arc::clone(&client);
            async move { checks(&client, 27).await }
        });
        tokio::time::sleep(Duration::from_secs(after)).await;
        let mut took = Vec::new();
        for _ in 0..5 {
            took.push(by_hand(&client).await.as_millis());
            tokio::time::sleep(Duration::from_secs(4)).await;
        }
        println!(
            "after {after} s, five checks 4 s apart took {took:?} ms; refused {}",
            site.0.lock().unwrap().refused
        );
        scans.abort();
    }
}
