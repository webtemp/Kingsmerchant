//! Response-parser tests: decode recorded search/fetch JSON fixtures and assert fields + price aggregation.

use trade_api::model::{FetchResponse, SearchResponse};
use trade_api::price::{cheapest, median_price, median_sample};

fn fetch_entries() -> Vec<trade_api::ResultEntry> {
    let json = include_str!("fixtures/api/fetch_response.json");
    let parsed: FetchResponse = serde_json::from_str(json).expect("fetch fixture parses");
    parsed.result.into_iter().flatten().collect()
}

#[test]
fn parses_search_response() {
    let json = include_str!("fixtures/api/search_response.json");
    let resp: SearchResponse = serde_json::from_str(json).unwrap();
    assert_eq!(resp.id, "kA2eGYh9");
    assert_eq!(resp.total, 137);
    assert_eq!(resp.complexity, Some(14));
    assert_eq!(resp.result.len(), 5);
    assert_eq!(resp.result[0].len(), 64);
}

#[test]
fn parses_fetch_listings_with_prices_and_whispers() {
    let entries = fetch_entries();
    assert_eq!(entries.len(), 5);

    let first = &entries[0];
    assert_eq!(first.listing.account.name, "SellerOne#1111");
    assert_eq!(
        first.listing.account.last_character_name.as_deref(),
        Some("ZappyMcZap")
    );
    let price = first.listing.price.as_ref().unwrap();
    assert_eq!(price.amount, 2.0);
    assert_eq!(price.currency, "exalted");
    assert!(first
        .listing
        .whisper
        .as_ref()
        .unwrap()
        .starts_with("@SellerOne"));
}

#[test]
fn online_afk_and_offline_are_distinguished() {
    let entries = fetch_entries();
    assert!(entries[0].listing.is_online());
    assert!(!entries[1].listing.is_online());
    assert!(!entries[3].listing.is_online());
}

#[test]
fn null_priced_listing_decodes_without_a_price() {
    let entries = fetch_entries();
    let last = &entries[4];
    assert_eq!(last.listing.account.name, "SellerFive#5555");
    assert!(last.listing.price.is_none());
}

fn listed(prices: &[(f64, &str)]) -> Vec<trade_api::ResultEntry> {
    prices
        .iter()
        .map(|&(amount, currency)| {
            let price = (!currency.is_empty()).then(
                || serde_json::json!({"type": "~price", "amount": amount, "currency": currency}),
            );
            serde_json::from_value(serde_json::json!({
                "id": "a",
                "listing": {"account": {"name": "a"}, "price": price},
            }))
            .unwrap()
        })
        .collect()
}

const UNPRICED: (f64, &str) = (0.0, "");

fn median_of(prices: &[(f64, &str)]) -> (f64, String) {
    let median = median_price(&listed(prices)).unwrap();
    (median.amount, median.currency)
}

fn ex(amount: f64) -> (f64, &'static str) {
    (amount, "exalted")
}

fn chaos(amount: f64) -> (f64, &'static str) {
    (amount, "chaos")
}

fn div(amount: f64) -> (f64, &'static str) {
    (amount, "divine")
}

#[test]
fn median_is_the_middle_listing_whatever_its_currency() {
    let mixed = [
        ex(15.0),
        chaos(5.0),
        chaos(10.0),
        chaos(15.0),
        div(1.0),
        div(1.0),
        div(1.0),
        div(1.0),
        div(1.0),
        chaos(32.0),
    ];
    assert_eq!(median_of(&mixed), (1.0, "divine".to_string()));
    let odd = [ex(1.0), ex(2.0), chaos(7.0), div(1.0), div(2.0)];
    assert_eq!(median_of(&odd), (7.0, "chaos".to_string()));
}

#[test]
fn even_median_averages_only_within_one_currency() {
    let same = [ex(1.0), chaos(2.0), chaos(5.0), div(1.0)];
    assert_eq!(median_of(&same), (3.5, "chaos".to_string()));
    let different = [ex(1.0), chaos(20.0), div(1.0), div(2.0)];
    assert_eq!(median_of(&different), (20.0, "chaos".to_string()));
}

#[test]
fn median_skips_unpriced_listings() {
    let entries = listed(&[UNPRICED, ex(2.0), UNPRICED, ex(4.0), ex(9.0), UNPRICED]);
    assert_eq!(median_sample(&entries).count(), 3);
    assert_eq!(median_price(&entries).unwrap().amount, 4.0);
    assert!(median_price(&listed(&[UNPRICED, UNPRICED])).is_none());
}

#[test]
fn median_looks_at_the_first_ten_listings_only() {
    let mut prices: Vec<_> = (1..=10).map(|n| ex(f64::from(n))).collect();
    prices.extend((0..21).map(|_| div(50.0)));
    assert_eq!(median_of(&prices), (5.5, "exalted".to_string()));
    assert_eq!(median_sample(&listed(&prices)).count(), 10);

    prices[0] = UNPRICED;
    assert_eq!(median_of(&prices), (6.0, "exalted".to_string()));
    assert_eq!(median_sample(&listed(&prices)).count(), 9);
}

#[test]
fn median_of_fewer_than_ten_uses_them_all() {
    let entries = listed(&[ex(2.0), ex(3.0), div(1.0)]);
    assert_eq!(median_sample(&entries).count(), 3);
    assert_eq!(median_price(&entries).unwrap().amount, 3.0);
    assert_eq!(median_of(&[div(4.0)]), (4.0, "divine".to_string()));
}

#[test]
fn cheapest_keeps_search_order_and_skips_unpriced() {
    let entries = fetch_entries();
    let top = cheapest(&entries, 3);
    assert_eq!(top.len(), 3);
    assert!(top.iter().all(|e| e.listing.price.is_some()));
    assert_eq!(top[0].listing.account.name, "SellerOne#1111");
}

#[test]
fn empty_listing_set_has_no_median() {
    assert!(median_price(&[]).is_none());
}

#[test]
fn decodes_real_search_capture() {
    let json = include_str!("fixtures/api/search_response_real.json");
    let resp: SearchResponse = serde_json::from_str(json).expect("real search decodes");
    assert_ne!(resp.id.len(), 0);
    assert_ne!(resp.result.len(), 0);
    assert!(resp.result.iter().all(|id| id.len() == 64));
}

#[test]
fn decodes_real_fetch_capture_with_varied_currencies() {
    let json = include_str!("fixtures/api/fetch_response_real.json");
    let parsed: FetchResponse = serde_json::from_str(json).expect("real fetch decodes");
    let entries: Vec<_> = parsed.result.into_iter().flatten().collect();
    assert!(!entries.is_empty());
    for e in &entries {
        assert_ne!(e.listing.account.name.len(), 0);
        if let Some(p) = &e.listing.price {
            assert_ne!(p.currency.len(), 0);
        }
    }
    assert!(median_price(&entries).is_some());
}
