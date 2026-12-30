//! End-to-end client flow over a mocked HTTP transport.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use parser::parse_item;
use trade_api::http::{HttpRequest, HttpResponse, HttpTransport, Method};
use trade_api::price::Pricing;
use trade_api::{
    ClientConfig, CurrencyDefinitions, Error, ItemDefinitions, QueryOptions, SessionStatus,
    StatDefinitions, TradeClient,
};

const RARE_RING: &str = "Item Class: Rings
Rarity: Rare
Honour Spiral
Topaz Ring
--------
{ Implicit Modifier - Elemental, Lightning, Resistance }
+30(20-30)% to Lightning Resistance";

fn rate_headers() -> Vec<(String, String)> {
    vec![
        (
            "X-Rate-Limit-Policy".into(),
            "trade-search-request-limit".into(),
        ),
        ("X-Rate-Limit-Rules".into(), "Ip".into()),
        (
            "X-Rate-Limit-Ip".into(),
            "5:10:60,15:60:300,30:300:1800".into(),
        ),
        (
            "X-Rate-Limit-Ip-State".into(),
            "1:10:0,1:60:0,1:300:0".into(),
        ),
    ]
}

fn ok(body: &str) -> HttpResponse {
    HttpResponse {
        status: 200,
        headers: rate_headers(),
        body: body.to_string(),
    }
}

struct MockTransport {
    responses: Mutex<VecDeque<HttpResponse>>,
    requests: Arc<Mutex<Vec<HttpRequest>>>,
}

impl MockTransport {
    fn new(responses: Vec<HttpResponse>) -> (Self, Arc<Mutex<Vec<HttpRequest>>>) {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let mock = MockTransport {
            responses: Mutex::new(responses.into()),
            requests: Arc::clone(&requests),
        };
        (mock, requests)
    }
}

#[async_trait]
impl HttpTransport for MockTransport {
    async fn execute(&self, request: HttpRequest) -> Result<HttpResponse, Error> {
        if request.url.contains("/currency-exchange/")
            || request.url.ends_with("/base_items.min.json")
        {
            return Ok(HttpResponse {
                status: 404,
                headers: rate_headers(),
                body: String::new(),
            });
        }
        self.requests.lock().unwrap().push(request);
        let resp = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .expect("mock ran out of queued responses");
        Ok(resp)
    }
}

fn defs() -> (StatDefinitions, ItemDefinitions) {
    (
        StatDefinitions::from_json(include_str!("fixtures/api/data_stats.json")).unwrap(),
        ItemDefinitions::from_json(include_str!("fixtures/api/data_items.json")).unwrap(),
    )
}

#[tokio::test]
async fn price_check_searches_then_fetches_and_aggregates() {
    let search = include_str!("fixtures/api/search_response.json");
    let fetch = include_str!("fixtures/api/fetch_response.json");
    let (transport, requests) = MockTransport::new(vec![ok(search), ok(fetch)]);
    let (stats, items) = defs();
    let client = TradeClient::new(
        transport,
        ClientConfig::new("Mirage"),
        stats,
        items,
        CurrencyDefinitions::default(),
    );

    let item = parse_item(RARE_RING).unwrap();
    let pc = client
        .price_check(&item, QueryOptions::default(), 10)
        .await
        .unwrap();

    assert_eq!(pc.query_id, "kA2eGYh9");
    assert_eq!(pc.total, 137);
    assert_eq!(pc.listings.len(), 5);
    assert_eq!(
        pc.asking_price(Pricing::Median(10), |_| None)
            .unwrap()
            .amount,
        5.0
    );
    assert_eq!(pc.cheapest(5).len(), 4);

    let reqs = requests.lock().unwrap();
    assert_eq!(reqs.len(), 2);

    assert_eq!(reqs[0].method, Method::Post);
    assert!(reqs[0].url.ends_with("/api/trade2/search/Mirage"));
    let body = reqs[0].body.as_ref().unwrap();
    assert!(body.contains("accessory.ring"));
    assert!(!body.contains("Topaz Ring"));

    assert_eq!(reqs[1].method, Method::Get);
    assert!(reqs[1].url.contains("/api/trade2/fetch/"));
    assert!(reqs[1].url.contains("query=kA2eGYh9"));
    assert!(reqs[1]
        .url
        .contains("a1b2c3d4e5f60718293a4b5c6d7e8f90112233445566778899aabbccddeeff00"));
}

#[tokio::test]
async fn a_further_page_is_one_fetch_of_ids_the_search_already_gave() {
    let ids: Vec<String> = (0..34).map(|i| format!("id{i:02}")).collect();
    let search = serde_json::json!({"id": "QID", "result": ids, "total": 247});
    let empty = r#"{"result":[]}"#;
    let (transport, requests) =
        MockTransport::new(vec![ok(&search.to_string()), ok(empty), ok(empty)]);
    let (stats, items) = defs();
    let client = TradeClient::new(
        transport,
        ClientConfig::new("Mirage"),
        stats,
        items,
        CurrencyDefinitions::default(),
    );

    let item = parse_item(RARE_RING).unwrap();
    let pc = client
        .price_check(&item, QueryOptions::default(), 10)
        .await
        .unwrap();
    assert_eq!(pc.ids, ids);
    client.fetch(&pc.ids[30..], &pc.query_id).await.unwrap();

    let reqs = requests.lock().unwrap();
    assert_eq!(reqs.len(), 3);
    assert_eq!(reqs[1].url.matches("id").count(), 10);
    assert_eq!(reqs[2].method, Method::Get);
    assert!(reqs[2].url.contains("/fetch/id30,id31,id32,id33?query=QID"));
}

#[tokio::test]
async fn fetch_batches_ids_in_groups_of_ten() {
    let empty = r#"{"result":[]}"#;
    let (transport, requests) = MockTransport::new(vec![ok(empty), ok(empty), ok(empty)]);
    let (stats, items) = defs();
    let client = TradeClient::new(
        transport,
        ClientConfig::new("Mirage"),
        stats,
        items,
        CurrencyDefinitions::default(),
    );

    let ids: Vec<String> = (0..23).map(|i| format!("id{i:02}")).collect();
    let listings = client.fetch(&ids, "QID").await.unwrap();
    assert!(listings.is_empty());

    let reqs = requests.lock().unwrap();
    assert_eq!(reqs.len(), 3);
    assert!(reqs.iter().all(|r| r.method == Method::Get));
    assert_eq!(reqs[0].url.matches("id").count(), 10);
    assert_eq!(reqs[2].url.matches("id").count(), 3);
}

#[tokio::test]
async fn realm_is_appended_to_search_and_fetch_urls() {
    let (transport, requests) = MockTransport::new(vec![ok(r#"{"id":"q","result":[],"total":0}"#)]);
    let (stats, items) = defs();
    let mut config = ClientConfig::new("Runes of Aldur");
    config.realm = Some("poe2".to_string());
    let client = TradeClient::new(
        transport,
        config,
        stats,
        items,
        CurrencyDefinitions::default(),
    );

    let item = parse_item(RARE_RING).unwrap();
    client
        .price_check(&item, QueryOptions::default(), 10)
        .await
        .unwrap();

    let reqs = requests.lock().unwrap();
    assert_eq!(reqs.len(), 1);
    assert!(reqs[0]
        .url
        .ends_with("/api/trade2/search/Runes%20of%20Aldur?realm=poe2"));
}

#[tokio::test(start_paused = true)]
async fn retries_through_a_429_then_succeeds() {
    let throttled = HttpResponse {
        status: 429,
        headers: rate_headers(),
        body: r#"{"error":{"code":3,"message":"Rate limit exceeded"}}"#.to_string(),
    };
    let good = ok(r#"{"id":"q2","result":[],"total":0}"#);
    let (transport, requests) = MockTransport::new(vec![throttled, good]);
    let (stats, items) = defs();
    let client = TradeClient::new(
        transport,
        ClientConfig::new("Mirage"),
        stats,
        items,
        CurrencyDefinitions::default(),
    );

    let item = parse_item(RARE_RING).unwrap();
    let req = trade_api::build_search_query(
        &item,
        client.stats(),
        client.items(),
        QueryOptions::default(),
    );
    let resp = client.search(&req).await.unwrap();
    assert_eq!(resp.id, "q2");
    assert_eq!(requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn api_error_status_surfaces_as_error() {
    let (transport, _requests) = MockTransport::new(vec![HttpResponse {
        status: 400,
        headers: rate_headers(),
        body: r#"{"error":{"code":2,"message":"Invalid query"}}"#.to_string(),
    }]);
    let (stats, items) = defs();
    let client = TradeClient::new(
        transport,
        ClientConfig::new("Mirage"),
        stats,
        items,
        CurrencyDefinitions::default(),
    );

    let item = parse_item(RARE_RING).unwrap();
    let req = trade_api::build_search_query(
        &item,
        client.stats(),
        client.items(),
        QueryOptions::default(),
    );
    let err = client.search(&req).await.unwrap_err();
    match err {
        Error::Api { status, .. } => assert_eq!(status, 400),
        other => panic!("expected Api error, got {other:?}"),
    }
}

fn client_with(transport: MockTransport) -> TradeClient<MockTransport> {
    let (stats, items) = defs();
    TradeClient::new(
        transport,
        ClientConfig::new("Mirage"),
        stats,
        items,
        CurrencyDefinitions::default(),
    )
}

#[tokio::test]
async fn malformed_poesessid_is_dropped_well_formed_is_sent() {
    let (transport, requests) = MockTransport::new(vec![ok(r#"{"id":"q","result":[],"total":0}"#)]);
    let client = client_with(transport);

    client.set_poesessid(Some("POESESSID=deadbeef".to_string()));
    assert!(
        !client.has_poesessid(),
        "a malformed session must not be stored"
    );

    let good = "0123456789abcdef0123456789abcdef";
    client.set_poesessid(Some(good.to_string()));
    assert!(client.has_poesessid());

    let item = parse_item(RARE_RING).unwrap();
    let req = trade_api::build_search_query(
        &item,
        client.stats(),
        client.items(),
        QueryOptions::default(),
    );
    client.search(&req).await.unwrap();

    let reqs = requests.lock().unwrap();
    assert!(reqs[0].headers.iter().any(|(k, v)| {
        k.eq_ignore_ascii_case("cookie") && v.contains(&format!("POESESSID={good}"))
    }));
}

#[tokio::test]
async fn validate_session_reports_valid_with_account() {
    let (transport, requests) =
        MockTransport::new(vec![ok(r#"{"name":"ExileBro","realm":"poe2"}"#)]);
    let client = client_with(transport);
    client.set_poesessid(Some("0123456789abcdef0123456789abcdef".to_string()));

    match client.validate_session().await {
        SessionStatus::Valid { account } => assert_eq!(account.as_deref(), Some("ExileBro")),
        other => panic!("expected Valid, got {other:?}"),
    }
    let reqs = requests.lock().unwrap();
    assert!(reqs[0].url.ends_with("/api/profile"));
    assert!(reqs[0]
        .headers
        .iter()
        .any(|(k, v)| k.eq_ignore_ascii_case("cookie") && v.contains("POESESSID=")));
}

#[tokio::test]
async fn validate_session_reports_invalid_on_401() {
    let denied = HttpResponse {
        status: 401,
        headers: rate_headers(),
        body: "Unauthorized".to_string(),
    };
    let (transport, _requests) = MockTransport::new(vec![denied]);
    let client = client_with(transport);
    client.set_poesessid(Some("0123456789abcdef0123456789abcdef".to_string()));
    assert_eq!(client.validate_session().await, SessionStatus::Invalid);
}

#[tokio::test]
async fn validate_session_without_a_session_does_not_call_the_network() {
    let (transport, requests) = MockTransport::new(vec![]);
    let client = client_with(transport);
    assert_eq!(client.validate_session().await, SessionStatus::Invalid);
    assert!(requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn scout_price_resolves_divine_rate_then_prices_currency() {
    let leagues = include_str!("fixtures/api/scout_leagues.json");
    let currency = include_str!("fixtures/api/scout_currency.json");
    let (transport, requests) = MockTransport::new(vec![ok(leagues), ok(currency)]);
    let client = client_with(transport);
    client.set_league("Runes of Aldur".to_string());

    let price = client
        .scout_price("preserved-cranium", "Preserved Cranium")
        .await
        .unwrap()
        .expect("a known currency is priced");

    assert_eq!(price.api_id, "preserved-cranium");
    assert_eq!(price.exalted, 654.0);
    assert_eq!(price.divine, Some(2.0));
    assert_eq!(price.divine_price, Some(327.0));
    assert_eq!(price.low, Some(640.0));
    assert_eq!(price.high, Some(668.0));

    let reqs = requests.lock().unwrap();
    assert_eq!(reqs.len(), 2);
    assert!(reqs[0].url.ends_with("/poe2/Leagues"));
    assert!(reqs[1].url.contains("/Currencies/preserved-cranium"));
    assert!(reqs[1].url.contains("ReferenceCurrency=exalted"));
}

#[tokio::test]
async fn rates_convert_a_price_into_exalted_chaos_and_divine() {
    let leagues = include_str!("fixtures/api/scout_leagues.json");
    let chaos = r#"{"ApiId":"chaos","CurrentPrice":15.0}"#;
    let vaal = r#"{"ApiId":"vaal","CurrentPrice":5.0}"#;
    let (transport, _) = MockTransport::new(vec![ok(leagues), ok(chaos), ok(vaal)]);
    let client = client_with(transport);
    client.set_league("Runes of Aldur".to_string());

    let rates = client.rates("vaal").await.expect("vaal has a rate");
    assert_eq!(
        rates.convert(6.0),
        [
            ("exalted", Some(30.0)),
            ("chaos", Some(2.0)),
            ("divine", Some(30.0 / 327.0)),
        ]
    );
    let divine = client.rates("divine").await.unwrap();
    assert_eq!(divine.convert(2.0)[0], ("exalted", Some(654.0)));
    assert_eq!(divine.convert(2.0)[2], ("divine", Some(2.0)));
}

#[tokio::test]
async fn rates_do_not_ask_again_right_after_a_miss() {
    for status in [404, 429, 500] {
        let refused = || HttpResponse {
            status,
            headers: rate_headers(),
            body: "{}".to_string(),
        };
        let mut replies = vec![ok(include_str!("fixtures/api/scout_leagues.json"))];
        replies.extend((0..20).map(|_| refused()));
        let (transport, requests) = MockTransport::new(replies);
        let client = client_with(transport);
        client.set_league("Runes of Aldur".to_string());
        for _ in 0..5 {
            client.rates("annul").await;
        }
        assert_eq!(requests.lock().unwrap().len(), 3, "status {status}");
    }
}

#[tokio::test]
async fn scout_price_caches_within_ttl() {
    let leagues = include_str!("fixtures/api/scout_leagues.json");
    let currency = include_str!("fixtures/api/scout_currency.json");
    let (transport, requests) = MockTransport::new(vec![ok(leagues), ok(currency)]);
    let client = client_with(transport);
    client.set_league("Runes of Aldur".to_string());

    let first = client
        .scout_price("preserved-cranium", "Preserved Cranium")
        .await
        .unwrap();
    let second = client
        .scout_price("preserved-cranium", "Preserved Cranium")
        .await
        .unwrap();
    assert_eq!(first, second);
    assert_eq!(requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn scout_price_returns_none_when_not_indexed() {
    let unknown = HttpResponse {
        status: 400,
        headers: rate_headers(),
        body: r#"{"detail":"unknown currency"}"#.to_string(),
    };
    let (transport, requests) = MockTransport::new(vec![
        ok(include_str!("fixtures/api/scout_leagues.json")),
        unknown,
    ]);
    let client = client_with(transport);

    let result = client
        .scout_price("totally-made-up-orb", "Totally Made Up Orb")
        .await
        .unwrap();
    assert!(result.is_none());
    assert_eq!(requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn definitions_fall_back_to_cache_when_rate_limited() {
    let dir = std::env::temp_dir().join(format!("km-defs-cache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let stats = include_str!("fixtures/api/data_stats.json");
    let items = include_str!("fixtures/api/data_items.json");
    let statics =
        r#"{"result":[{"id":"Currency","entries":[{"id":"divine","text":"Divine Orb"}]}]}"#;
    let empty = r#"{"result":[]}"#;
    let limited = || HttpResponse {
        status: 429,
        headers: rate_headers(),
        body: r#"{"error":{"code":3,"message":"Rate limit exceeded"}}"#.into(),
    };

    let (cold, _) = MockTransport::new(vec![limited()]);
    assert!(
        trade_api::fetch_definitions_cached(&cold, "https://x", &dir)
            .await
            .is_err()
    );

    let (warm, _) = MockTransport::new(vec![ok(stats), ok(items), ok(statics)]);
    let fresh = trade_api::fetch_definitions_cached(&warm, "https://x", &dir)
        .await
        .unwrap();

    let (offline, offline_reqs) = MockTransport::new(vec![limited()]);
    let cached = trade_api::fetch_definitions_cached(&offline, "https://x", &dir)
        .await
        .unwrap();
    assert_eq!(offline_reqs.lock().unwrap().len(), 1);
    assert_eq!(cached.0.len(), fresh.0.len());
    assert_eq!(cached.1.base_count(), fresh.1.base_count());
    assert_eq!(cached.2.len(), 1);

    let (hollow, _) = MockTransport::new(vec![ok(empty), ok(empty), ok(empty)]);
    let kept = trade_api::fetch_definitions_cached(&hollow, "https://x", &dir)
        .await
        .unwrap();
    assert_eq!(kept.0.len(), fresh.0.len());
    assert_eq!(kept.1.base_count(), fresh.1.base_count());
    assert_eq!(kept.2.len(), 1);
    assert!(std::fs::read_to_string(dir.join("static.json"))
        .unwrap()
        .contains("Divine Orb"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn validate_session_treats_cloudflare_challenge_as_unknown() {
    let challenge = HttpResponse {
        status: 403,
        headers: vec![("cf-mitigated".into(), "challenge".into())],
        body: "<html><title>Just a moment...</title></html>".into(),
    };
    let (transport, _requests) = MockTransport::new(vec![challenge]);
    let client = client_with(transport);
    client.set_poesessid(Some("0123456789abcdef0123456789abcdef".to_string()));
    assert!(matches!(
        client.validate_session().await,
        SessionStatus::Unknown(_)
    ));
}

#[tokio::test]
async fn validate_session_holds_off_during_a_cloudflare_cooldown() {
    let challenge = HttpResponse {
        status: 403,
        headers: vec![("cf-mitigated".into(), "challenge".into())],
        body: "<html><title>Just a moment...</title></html>".into(),
    };
    let (transport, requests) = MockTransport::new(vec![challenge]);
    let client = client_with(transport);
    client.set_poesessid(Some("0123456789abcdef0123456789abcdef".to_string()));
    let req = trade_api::build_search_query(
        &parse_item(RARE_RING).unwrap(),
        client.stats(),
        client.items(),
        QueryOptions::default(),
    );
    assert!(client.search(&req).await.is_err());
    assert!(matches!(
        client.validate_session().await,
        SessionStatus::Unknown(_)
    ));
    assert_eq!(requests.lock().unwrap().len(), 1);
}

fn search_request(client: &TradeClient<MockTransport>) -> trade_api::SearchRequest {
    trade_api::build_search_query(
        &parse_item(RARE_RING).unwrap(),
        client.stats(),
        client.items(),
        QueryOptions::default(),
    )
}

#[tokio::test(start_paused = true)]
async fn validate_session_challenge_starts_the_cloudflare_cooldown() {
    let challenge = HttpResponse {
        status: 403,
        headers: vec![("cf-mitigated".into(), "challenge".into())],
        body: "<html><title>Just a moment...</title></html>".into(),
    };
    let (transport, requests) =
        MockTransport::new(vec![challenge, ok(r#"{"id":"q","result":[],"total":0}"#)]);
    let client = client_with(transport);
    client.set_poesessid(Some("0123456789abcdef0123456789abcdef".to_string()));
    let start = tokio::time::Instant::now();

    assert!(matches!(
        client.validate_session().await,
        SessionStatus::Unknown(_)
    ));
    assert_eq!(client.retry_in(), Some(Duration::from_secs(30)));

    client.search(&search_request(&client)).await.unwrap();
    assert_eq!(start.elapsed(), Duration::from_secs(30));
    assert_eq!(requests.lock().unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn validate_session_honours_a_429_on_the_profile_endpoint() {
    let throttled = HttpResponse {
        status: 429,
        headers: vec![("Retry-After".into(), "120".into())],
        body: String::new(),
    };
    let (transport, requests) = MockTransport::new(vec![throttled]);
    let client = client_with(transport);
    client.set_poesessid(Some("0123456789abcdef0123456789abcdef".to_string()));

    assert!(matches!(
        client.validate_session().await,
        SessionStatus::Unknown(_)
    ));
    assert_eq!(client.retry_in(), Some(Duration::from_mins(2)));
    assert!(matches!(
        client.validate_session().await,
        SessionStatus::Unknown(_)
    ));
    assert_eq!(requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn scout_cache_is_per_league() {
    let leagues = include_str!("fixtures/api/scout_leagues.json");
    let currency = include_str!("fixtures/api/scout_currency.json");
    let (transport, requests) =
        MockTransport::new(vec![ok(leagues), ok(currency), ok(leagues), ok(currency)]);
    let client = client_with(transport);
    client.set_league("Runes of Aldur");

    let first = client
        .scout_price("preserved-cranium", "Preserved Cranium")
        .await
        .unwrap()
        .unwrap();
    client.set_league("Standard");
    let second = client
        .scout_price("preserved-cranium", "Preserved Cranium")
        .await
        .unwrap()
        .unwrap();

    assert_eq!(first.divine_price, Some(327.0));
    assert_eq!(second.divine_price, Some(425.5));
    let reqs = requests.lock().unwrap();
    assert_eq!(reqs.len(), 4);
    assert!(reqs[3].url.contains("/Leagues/Standard/Currencies/"));
}

struct StallingLeagues(MockTransport);

#[async_trait]
impl HttpTransport for StallingLeagues {
    async fn execute(&self, request: HttpRequest) -> Result<HttpResponse, Error> {
        if request.url.ends_with("/poe2/Leagues") {
            self.0.requests.lock().unwrap().push(request);
            return std::future::pending().await;
        }
        self.0.execute(request).await
    }
}

#[tokio::test(start_paused = true)]
async fn stalled_divine_rate_does_not_block_the_price() {
    let currency = include_str!("fixtures/api/scout_currency.json");
    let (mock, requests) = MockTransport::new(vec![ok(currency), ok(currency)]);
    let (stats, items) = defs();
    let client = TradeClient::new(
        StallingLeagues(mock),
        ClientConfig::new("Mirage"),
        stats,
        items,
        CurrencyDefinitions::default(),
    );

    let price = client
        .scout_price("preserved-cranium", "Preserved Cranium")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(price.exalted, 654.0);
    assert_eq!(price.divine_price, None);

    client
        .scout_price("other-orb", "Other Orb")
        .await
        .unwrap()
        .unwrap();
    let reqs = requests.lock().unwrap();
    let league_hits = reqs
        .iter()
        .filter(|r| r.url.ends_with("/poe2/Leagues"))
        .count();
    assert_eq!(league_hits, 1);
    assert_eq!(reqs.len(), 3);
}

struct GameExchange(MockTransport);

#[async_trait]
impl HttpTransport for GameExchange {
    async fn execute(&self, request: HttpRequest) -> Result<HttpResponse, Error> {
        const EX: &str = "Metadata/Items/Currency/CurrencyAddModToRare";
        if request.url.ends_with("/base_items.min.json") {
            return Ok(ok(r#"{"hide":{"name":"Incurable Hide"}}"#));
        }
        if request.url.contains("/currency-exchange/") {
            let seen = {
                let mut asked = self.0.requests.lock().unwrap();
                asked.push(request);
                asked
                    .iter()
                    .filter(|r| r.url.contains("/currency-exchange/"))
                    .count()
            };
            let sold = if seen == 1 { 0 } else { 10 };
            let markets = serde_json::json!([{"league": "Mirage", "market_pair": ["hide", EX],
                "volume_traded": {"hide": sold, EX: sold * 80}}]);
            return Ok(ok(&serde_json::json!({"markets": markets}).to_string()));
        }
        Ok(HttpResponse {
            status: 404,
            headers: rate_headers(),
            body: String::new(),
        })
    }
}

#[tokio::test]
async fn an_item_poe2scout_lacks_is_priced_from_the_last_trades_in_the_game() {
    let (mock, requests) = MockTransport::new(Vec::new());
    let (stats, items) = defs();
    let client = TradeClient::new(
        GameExchange(mock),
        ClientConfig::new("Mirage"),
        stats,
        items,
        CurrencyDefinitions::default(),
    );
    for _ in 0..2 {
        let price = client.scout_price("incurable-hide", "Incurable Hide").await;
        let price = price.unwrap().expect("traded two hours ago");
        assert_eq!((price.exalted, price.source()), (80.0, "in-game exchange"));
    }
    assert_eq!(requests.lock().unwrap().len(), 2);
}
