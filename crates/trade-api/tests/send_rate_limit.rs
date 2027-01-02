//! `TradeClient::send` rate-limit gating under a paused tokio clock.

use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use tokio::time::Instant;
use trade_api::http::{HttpRequest, HttpResponse, HttpTransport};
use trade_api::{
    ClientConfig, CurrencyDefinitions, DetailedFilters, Error, ItemDefinitions, PriceCheck,
    StatDefinitions, TradeClient,
};

type Sent = Arc<Mutex<Vec<Instant>>>;

const REFUSED: u16 = 0;
const TIMED_OUT: u16 = 1;

struct Recorder {
    statuses: Mutex<VecDeque<u16>>,
    headers: Vec<(String, String)>,
    sent: Sent,
}

#[async_trait]
impl HttpTransport for Recorder {
    async fn execute(&self, request: HttpRequest) -> Result<HttpResponse, Error> {
        self.sent.lock().unwrap().push(Instant::now());
        let status = self.statuses.lock().unwrap().pop_front().unwrap_or(200);
        match status {
            REFUSED => return Err(Error::Connect("connection refused".into())),
            TIMED_OUT => return Err(Error::Transport("the request timed out".into())),
            _ => {}
        }
        Ok(HttpResponse {
            status,
            headers: self.headers.clone(),
            body: if request.url.contains("/search/") {
                r#"{"id":"q","result":["a"],"total":1}"#.into()
            } else {
                r#"{"result":[]}"#.into()
            },
        })
    }
}

fn client(statuses: &[u16], extra: &[(&str, &str)]) -> (TradeClient<Recorder>, Sent) {
    client_limited("2:10:60", statuses, extra)
}

fn client_limited(
    limit: &str,
    statuses: &[u16],
    extra: &[(&str, &str)],
) -> (TradeClient<Recorder>, Sent) {
    let mut headers: Vec<(String, String)> = vec![
        (
            "X-Rate-Limit-Policy".into(),
            "trade-fetch-request-limit".into(),
        ),
        ("X-Rate-Limit-Rules".into(), "Ip".into()),
        ("X-Rate-Limit-Ip".into(), limit.into()),
        ("X-Rate-Limit-Ip-State".into(), "0:10:0".into()),
    ];
    headers.extend(extra.iter().map(|(k, v)| ((*k).into(), (*v).into())));
    let sent = Sent::default();
    let transport = Recorder {
        statuses: Mutex::new(statuses.iter().copied().collect()),
        headers,
        sent: Arc::clone(&sent),
    };
    let client = TradeClient::new(
        transport,
        ClientConfig::new("Mirage"),
        StatDefinitions::default(),
        ItemDefinitions::default(),
        CurrencyDefinitions::default(),
    );
    (client, sent)
}

#[tokio::test(start_paused = true)]
async fn concurrent_sends_never_exceed_the_bucket() {
    let (client, sent) = client(&[], &[]);
    let ids = vec!["a".to_string()];
    client.fetch(&ids, "q").await.unwrap();

    let (a, b, c, d) = tokio::join!(
        client.fetch(&ids, "q"),
        client.fetch(&ids, "q"),
        client.fetch(&ids, "q"),
        client.fetch(&ids, "q"),
    );
    for r in [a, b, c, d] {
        r.unwrap();
    }

    let sent = sent.lock().unwrap();
    assert_eq!(sent.len(), 5);
    for w in sent.windows(3) {
        assert!(w[2] - w[0] >= Duration::from_secs(10), "{sent:?}");
    }
}

fn ids() -> Vec<String> {
    vec!["a".to_string()]
}

#[tokio::test(start_paused = true)]
async fn bare_429_backs_off_exponentially_and_keeps_retry_in() {
    let (client, sent) = client_limited("100:10:60", &[429, 429, 429], &[]);
    let err = client.fetch(&ids(), "q").await.unwrap_err();
    assert!(matches!(err, Error::Api { status: 429, .. }), "{err:?}");

    let sent = sent.lock().unwrap();
    assert_eq!(sent.len(), 3);
    assert_eq!(sent[1] - sent[0], Duration::from_secs(2));
    assert_eq!(sent[2] - sent[1], Duration::from_secs(4));
    assert_eq!(client.retry_in(), Some(Duration::from_secs(8)));
}

#[tokio::test(start_paused = true)]
async fn absurd_retry_after_fails_fast() {
    let (client, sent) = client(&[429, 429, 429], &[("Retry-After", "18446744073709551615")]);
    let start = Instant::now();
    let err = client.fetch(&ids(), "q").await.unwrap_err();
    assert!(
        matches!(err, Error::RateLimited { wait } if wait == Duration::from_hours(1)),
        "{err:?}"
    );
    assert_eq!(Instant::now(), start);
    assert_eq!(sent.lock().unwrap().len(), 1);
    assert_eq!(client.retry_in(), Some(Duration::from_hours(1)));
}

#[tokio::test(start_paused = true)]
async fn long_bucket_wait_fails_fast() {
    let (client, sent) = client_limited("1:300:0", &[], &[]);
    client.fetch(&ids(), "q").await.unwrap();
    let start = Instant::now();
    let err = client.fetch(&ids(), "q").await.unwrap_err();
    assert!(
        matches!(err, Error::RateLimited { wait } if wait == Duration::from_mins(5)),
        "{err:?}"
    );
    assert_eq!(Instant::now(), start);
    assert_eq!(sent.lock().unwrap().len(), 1);
    assert_eq!(client.retry_in(), None);
}

#[tokio::test(start_paused = true)]
async fn retry_in_is_none_unless_a_send_waits() {
    let (client, sent) = client(&[], &[]);
    client.fetch(&ids(), "q").await.unwrap();
    assert_eq!(client.retry_in(), None);
    client.fetch(&ids(), "q").await.unwrap();
    assert_eq!(client.retry_in(), None);

    client.fetch(&ids(), "q").await.unwrap();
    let sent = sent.lock().unwrap();
    assert_eq!(sent[2] - sent[0], Duration::from_secs(10));
    assert_eq!(client.retry_in(), None);
}

#[tokio::test(start_paused = true)]
async fn aborted_send_leaves_the_limiter_clean() {
    let (client, sent) = client(&[], &[]);
    let client = Arc::new(client);
    let t0 = Instant::now();
    client.fetch(&ids(), "q").await.unwrap();
    client.fetch(&ids(), "q").await.unwrap();

    let spawn = || {
        let c = Arc::clone(&client);
        tokio::spawn(async move { c.fetch(&ids(), "q").await })
    };
    let lone = spawn();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(client.retry_in(), Some(Duration::from_secs(9)));
    lone.abort();
    assert!(lone.await.unwrap_err().is_cancelled());
    assert_eq!(client.retry_in(), None);

    let (aborted, waiting) = (spawn(), spawn());
    tokio::time::sleep(Duration::from_secs(1)).await;
    aborted.abort();
    assert!(aborted.await.unwrap_err().is_cancelled());
    assert_eq!(client.retry_in(), Some(Duration::from_secs(8)));

    waiting.await.unwrap().unwrap();
    assert_eq!(client.retry_in(), None);
    client.fetch(&ids(), "q").await.unwrap();

    let ten = t0 + Duration::from_secs(10);
    assert_eq!(*sent.lock().unwrap(), vec![t0, t0, ten, ten]);
    assert_eq!(client.retry_in(), None);
}

#[tokio::test(start_paused = true)]
async fn refused_connections_do_not_burn_the_budget() {
    let (client, sent) = client(&[200, REFUSED, REFUSED, REFUSED], &[]);
    client.fetch(&ids(), "q").await.unwrap();
    for _ in 0..3 {
        let err = client.fetch(&ids(), "q").await.unwrap_err();
        assert!(matches!(err, Error::Connect(_)), "{err:?}");
    }
    let start = Instant::now();
    client.fetch(&ids(), "q").await.unwrap();
    assert_eq!(Instant::now(), start);
    assert_eq!(sent.lock().unwrap().len(), 5);
}

#[tokio::test(start_paused = true)]
async fn timeouts_keep_their_slot() {
    let (client, sent) = client(&[200, TIMED_OUT], &[]);
    client.fetch(&ids(), "q").await.unwrap();
    let err = client.fetch(&ids(), "q").await.unwrap_err();
    assert!(matches!(err, Error::Transport(_)), "{err:?}");
    let start = Instant::now();
    client.fetch(&ids(), "q").await.unwrap();
    assert_eq!(Instant::now() - start, Duration::from_secs(10));
    assert_eq!(sent.lock().unwrap().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn teleport_on_a_full_bucket_fails_fast() {
    let (client, sent) = client_limited("1:10:0", &[], &[]);
    client.teleport_to_hideout("tok").await.unwrap();
    let start = Instant::now();
    let err = client.teleport_to_hideout("tok").await.unwrap_err();
    assert!(
        matches!(err, Error::RateLimited { wait } if wait == Duration::from_secs(10)),
        "{err:?}"
    );
    assert_eq!(Instant::now(), start);
    assert_eq!(sent.lock().unwrap().len(), 1);
    assert_eq!(client.retry_in(), None);
}

#[tokio::test(start_paused = true)]
async fn teleport_does_not_retry_a_429() {
    let (client, sent) = client_limited("100:10:60", &[429, 200], &[]);
    let start = Instant::now();
    let err = client.teleport_to_hideout("tok").await.unwrap_err();
    assert!(matches!(err, Error::Api { status: 429, .. }), "{err:?}");
    assert_eq!(Instant::now(), start);
    assert_eq!(sent.lock().unwrap().len(), 1);
    assert_eq!(client.retry_in(), Some(Duration::from_secs(2)));
}

async fn background(client: &TradeClient<Recorder>) -> Result<PriceCheck, Error> {
    let text = "Item Class: Rings\nRarity: Rare\nHonour Spiral\nTopaz Ring\n";
    let item = parser::parse_item(text).unwrap();
    let filters = DetailedFilters::default();
    let simplify = AtomicBool::new(false);
    client
        .price_check_in_background(&item, &filters, 10, &simplify)
        .await
}

#[tokio::test(start_paused = true)]
async fn background_checks_do_not_wait_for_unknown_limits() {
    let (client, sent) = client_limited("", &[], &[]);
    let start = Instant::now();
    for _ in 0..5 {
        background(&client).await.unwrap();
    }
    assert_eq!(Instant::now(), start);
    assert_eq!(sent.lock().unwrap().len(), 10);
}

#[tokio::test(start_paused = true)]
async fn a_background_wait_leaves_the_user_half_and_is_no_rate_limit() {
    let (client, sent) = client_limited("6:10:60", &[], &[]);
    let client = Arc::new(client);
    let t0 = Instant::now();
    background(&client).await.unwrap();
    client.fetch(&ids(), "q").await.unwrap();
    client.fetch(&ids(), "q").await.unwrap();

    let scan = tokio::spawn({
        let client = Arc::clone(&client);
        async move { background(&client).await }
    });
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(sent.lock().unwrap().len(), 4);
    assert_eq!(client.background_wait(), Some(Duration::from_secs(9)));
    assert_eq!(client.retry_in(), None);

    client.fetch(&ids(), "q").await.unwrap();
    assert_eq!(Instant::now() - t0, Duration::from_secs(1), "no wait");

    scan.await.unwrap().unwrap();
    let sent = sent.lock().unwrap();
    assert_eq!(sent[5] - t0, Duration::from_secs(10));
    assert_eq!(client.background_wait(), None);
}

#[tokio::test(start_paused = true)]
async fn an_aborted_background_wait_is_forgotten() {
    let (client, sent) = client(&[], &[]);
    let client = Arc::new(client);
    background(&client).await.unwrap();
    let scan = tokio::spawn({
        let client = Arc::clone(&client);
        async move { background(&client).await }
    });
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(client.background_wait(), Some(Duration::from_secs(9)));
    scan.abort();
    assert!(scan.await.unwrap_err().is_cancelled());
    assert_eq!(client.background_wait(), None);
    assert_eq!(sent.lock().unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_background_check_turned_away_is_not_sent_again() {
    let (client, sent) = client_limited("100:10:60", &[429], &[]);
    let err = background(&client).await.unwrap_err();
    assert!(err.is_lockout(), "{err:?}");
    assert_eq!(sent.lock().unwrap().len(), 1);
    assert_eq!(client.retry_in(), Some(Duration::from_secs(2)));
}
