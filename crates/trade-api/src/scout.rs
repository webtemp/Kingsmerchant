//! Currency economy data from poe2scout (unofficial, <https://poe2scout.com>).
//!
//! poe2scout publishes a computed economy price per currency that tracks the
//! in-game Currency Exchange better than the official cheapest-listing API. We
//! cache hard, send a contact User-Agent, and fail gracefully.

use std::collections::HashMap;

use serde::Deserialize;

use crate::error::Error;
use crate::http::{percent_encode, HttpRequest, HttpResponse, HttpTransport, Method};

/// Default poe2scout API host (scheme + host, no trailing slash).
pub const DEFAULT_BASE_URL: &str = "https://api.poe2scout.com";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ScoutLeague {
    #[serde(rename = "Value")]
    pub league_name: String,
    /// Exalted Orbs per Divine Orb. Optional for low-volume leagues.
    #[serde(default)]
    pub divine_price: Option<f64>,
    #[serde(default)]
    pub is_current: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ScoutCurrency {
    pub api_id: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub category_api_id: Option<String>,
    /// Computed price, in the requested `ReferenceCurrency`.
    #[serde(default)]
    pub current_price: Option<f64>,
    #[serde(default)]
    pub price_logs: Vec<Option<ScoutPriceLog>>,
    #[serde(default)]
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ScoutPriceLog {
    #[serde(default)]
    pub time: Option<String>,
    #[serde(default)]
    pub price: Option<f64>,
    #[serde(default)]
    pub quantity: Option<f64>,
}

/// A currency priced from poe2scout, in both Exalted and Divine.
#[derive(Debug, Clone, PartialEq)]
pub struct ScoutPrice {
    pub api_id: String,
    pub text: Option<String>,
    pub icon_url: Option<String>,
    pub exalted: f64,
    /// All its trades together, converted to Exalted. The history is in this too.
    pub value: f64,
    pub sells_for: PairPrices,
    pub divine: Option<f64>,
    /// Exalted-per-Divine rate used for the conversion.
    pub divine_price: Option<f64>,
    pub low: Option<f64>,
    pub high: Option<f64>,
    /// Latest listed quantity, a rough liquidity hint.
    pub volume: Option<f64>,
    pub as_of: Option<String>,
    /// Logged prices with their timestamps, oldest first.
    pub history: Vec<(String, f64)>,
}

/// What one unit of a currency, one Chaos and one Divine are each worth in Exalted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rates {
    pub unit: f64,
    pub chaos: Option<f64>,
    pub divine: Option<f64>,
}

impl Rates {
    /// `amount` of the currency, in Exalted, Chaos and Divine.
    #[must_use]
    pub fn convert(&self, amount: f64) -> [(&'static str, Option<f64>); 3] {
        let exalted = amount * self.unit;
        [
            ("exalted", Some(exalted)),
            ("chaos", self.chaos.map(|r| exalted / r)),
            ("divine", self.divine.map(|r| exalted / r)),
        ]
    }
}

/// Turn a display name into poe2scout's `ApiId` slug.
/// `"Farrul's Rune of the Chase"` → `farruls-rune-of-the-chase`.
#[must_use]
pub fn slugify(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut pending_hyphen = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            if pending_hyphen && !out.is_empty() {
                out.push('-');
            }
            pending_hyphen = false;
            out.push(ch.to_ascii_lowercase());
        } else if ch.is_alphanumeric() {
            if pending_hyphen && !out.is_empty() {
                out.push('-');
            }
            pending_hyphen = false;
            out.extend(ch.to_lowercase());
        } else if ch.is_whitespace() || ch == '-' || ch == '_' {
            pending_hyphen = true;
        }
    }
    out
}

pub fn parse_leagues(json: &str) -> Result<Vec<ScoutLeague>, Error> {
    serde_json::from_str(json).map_err(|e| Error::decode("poe2scout leagues", e))
}

/// The Divine rate for `league`, if poe2scout lists that league.
#[must_use]
pub fn resolve_divine_price(leagues: &[ScoutLeague], league: &str) -> Option<f64> {
    leagues
        .iter()
        .find(|l| l.league_name.trim().eq_ignore_ascii_case(league.trim()))
        .and_then(|l| l.divine_price)
}

/// Parse a `Currencies/{ApiId}` body (in Exalted) into a [`ScoutPrice`].
pub fn parse_currency(json: &str, divine_price: Option<f64>) -> Result<ScoutPrice, Error> {
    let raw: ScoutCurrency =
        serde_json::from_str(json).map_err(|e| Error::decode("poe2scout currency", e))?;
    Ok(price_from_currency(&raw, divine_price))
}

/// Build a [`ScoutPrice`] from a raw currency (in Exalted), converting to Divine.
#[must_use]
pub fn price_from_currency(raw: &ScoutCurrency, divine_price: Option<f64>) -> ScoutPrice {
    let exalted = raw.current_price.unwrap_or(0.0);
    let divine = divine_price.filter(|d| *d > 0.0).map(|d| exalted / d);

    let logs: Vec<&ScoutPriceLog> = raw.price_logs.iter().flatten().collect();
    let prices: Vec<f64> = logs
        .iter()
        .filter_map(|l| l.price)
        .filter(|p| p.is_finite())
        .collect();
    let low = prices.iter().copied().reduce(f64::min);
    let high = prices.iter().copied().reduce(f64::max);
    let volume = logs.iter().rev().find_map(|l| l.quantity);
    let as_of = logs
        .iter()
        .rev()
        .find_map(|l| l.time.clone())
        .or_else(|| logs.iter().find_map(|l| l.time.clone()));

    let mut history: Vec<(String, f64)> = logs
        .iter()
        .filter_map(|l| Some((l.time.clone()?, l.price?)))
        .filter(|(_, p)| p.is_finite())
        .collect();
    history.sort_by(|a, b| a.0.cmp(&b.0));

    ScoutPrice {
        api_id: raw.api_id.clone(),
        text: raw.text.clone(),
        icon_url: raw.icon_url.clone(),
        exalted,
        value: exalted,
        sells_for: PairPrices::default(),
        divine,
        divine_price: divine_price.filter(|d| *d > 0.0),
        low,
        high,
        volume,
        as_of,
        history,
    }
}

/// What an item is traded for in each currency's own market.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PairPrices {
    pub exalted: Option<f64>,
    pub chaos: Option<f64>,
    pub divine: Option<f64>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Traded {
    items: f64,
    paid: f64,
}

/// The last hour of the in-game exchange: by item, what was traded for Exalted, Chaos and Divine.
#[derive(Debug, Clone, Default)]
pub struct Pairs(HashMap<String, [Traded; 3]>);

const PAID_IN: [&str; 3] = ["exalted", "chaos", "divine"];
const LEAST_SHARE: f64 = 0.02;
const NEAR_VALUE: std::ops::RangeInclusive<f64> = 0.5..=2.0;

impl Pairs {
    pub fn from_json(json: &str) -> Result<Self, Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Pair {
            currency_one: Side,
            currency_two: Side,
            currency_one_data: Data,
            currency_two_data: Data,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Side {
            api_id: String,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Data {
            volume_traded: f64,
        }
        let raw: Vec<Pair> =
            serde_json::from_str(json).map_err(|e| Error::decode("poe2scout pairs", e))?;
        let mut pairs: HashMap<String, [Traded; 3]> = HashMap::new();
        for pair in raw {
            let one = (
                pair.currency_one.api_id,
                pair.currency_one_data.volume_traded,
            );
            let two = (
                pair.currency_two.api_id,
                pair.currency_two_data.volume_traded,
            );
            for (item, pay) in [(&one, &two), (&two, &one)] {
                if let Some(i) = PAID_IN.iter().position(|id| *id == pay.0) {
                    let traded = pairs.entry(item.0.clone()).or_default();
                    traded[i] = Traded {
                        items: item.1,
                        paid: pay.1,
                    };
                }
            }
        }
        Ok(Pairs(pairs))
    }

    fn rate(&self, item: &str, paid_in: usize) -> Option<f64> {
        let traded = self.0.get(item)?[paid_in];
        (traded.items > 0.0 && traded.paid > 0.0).then_some(traded.paid / traded.items)
    }

    /// Leaves out pairs with too few trades, or a price far from the item's overall value.
    fn prices(&self, item: &str, value: f64, divine_price: Option<f64>) -> PairPrices {
        let Some(traded) = self.0.get(item) else {
            return PairPrices::default();
        };
        let all: f64 = traded.iter().map(|t| t.items).sum();
        let in_exalted = [Some(1.0), self.rate("chaos", 0), divine_price];
        let [exalted, chaos, divine] = [0, 1, 2].map(|i| {
            let rate = self.rate(item, i)?;
            let near = NEAR_VALUE.contains(&(rate * in_exalted[i]? / value));
            (near && traded[i].items >= all * LEAST_SHARE).then_some(rate)
        });
        PairPrices {
            exalted,
            chaos,
            divine,
        }
    }
}

impl ScoutPrice {
    #[must_use]
    pub fn with_pairs(mut self, pairs: &Pairs) -> Self {
        self.sells_for = pairs.prices(&self.api_id, self.value, self.divine_price);
        self.exalted = self.sells_for.exalted.unwrap_or(self.value);
        self
    }
}

pub async fn fetch_pairs<T: HttpTransport>(
    transport: &T,
    base_url: &str,
    league: &str,
) -> Result<Pairs, Error> {
    let league = percent_encode(league);
    let resp = get(
        transport,
        &format!("{base_url}/poe2/Leagues/{league}/SnapshotPairs"),
    )
    .await?;
    Pairs::from_json(&ok_or_api_error(resp)?.body)
}

/// Fetch the league list (for the Divine rate).
pub async fn fetch_leagues<T: HttpTransport>(
    transport: &T,
    base_url: &str,
) -> Result<Vec<ScoutLeague>, Error> {
    let resp = get(transport, &format!("{base_url}/poe2/Leagues")).await?;
    let resp = ok_or_api_error(resp)?;
    parse_leagues(&resp.body)
}

/// Fetch one currency by its slug `api_id`, priced in `reference`. `Ok(None)`
/// when the slug isn't a known currency.
pub async fn fetch_currency<T: HttpTransport>(
    transport: &T,
    base_url: &str,
    league: &str,
    api_id: &str,
    reference: &str,
) -> Result<Option<ScoutCurrency>, Error> {
    let url = format!(
        "{base_url}/poe2/Leagues/{}/Currencies/{}?ReferenceCurrency={}",
        percent_encode(league),
        percent_encode(api_id),
        percent_encode(reference),
    );
    let resp = get(transport, &url).await?;
    // 400/404 both mean "unknown id, try the next candidate".
    if resp.status == 404 || resp.status == 400 {
        return Ok(None);
    }
    let resp = ok_or_api_error(resp)?;
    let cur: ScoutCurrency =
        serde_json::from_str(&resp.body).map_err(|e| Error::decode("poe2scout currency", e))?;
    // A null price means no recent trades; let the caller fall back to the exchange.
    Ok(cur.current_price.is_some().then_some(cur))
}

async fn get<T: HttpTransport>(transport: &T, url: &str) -> Result<HttpResponse, Error> {
    transport
        .execute(HttpRequest {
            method: Method::Get,
            url: url.to_string(),
            headers: Vec::new(),
            body: None,
        })
        .await
}

fn ok_or_api_error(resp: HttpResponse) -> Result<HttpResponse, Error> {
    if resp.is_success() {
        Ok(resp)
    } else {
        Err(Error::Api {
            status: resp.status,
            body: resp.body,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(one: (&str, f64), two: (&str, f64)) -> serde_json::Value {
        serde_json::json!({
            "CurrencyOne": {"ApiId": one.0}, "CurrencyOneData": {"VolumeTraded": one.1},
            "CurrencyTwo": {"ApiId": two.0}, "CurrencyTwoData": {"VolumeTraded": two.1},
        })
    }

    fn priced(value: f64, pairs: &[serde_json::Value]) -> ScoutPrice {
        let raw = format!(r#"{{"ApiId":"liquid-despair","CurrentPrice":{value}}}"#);
        let pairs = Pairs::from_json(&serde_json::json!(pairs).to_string()).unwrap();
        parse_currency(&raw, Some(393.6))
            .unwrap()
            .with_pairs(&pairs)
    }

    #[test]
    fn each_currency_has_its_own_price() {
        let price = priced(
            57.7,
            &[
                pair(("chaos", 5676.0), ("liquid-despair", 2661.0)),
                pair(("divine", 18.0), ("liquid-despair", 129.0)),
                pair(("liquid-despair", 489.0), ("exalted", 19668.0)),
                pair(("chaos", 1000.0), ("exalted", 27000.0)),
            ],
        );
        assert!((price.exalted - 40.22).abs() < 0.01, "{price:?}");
        assert!((price.sells_for.chaos.unwrap() - 2.133).abs() < 0.001);
        assert!((price.sells_for.divine.unwrap() - 0.1395).abs() < 0.001);
        assert_eq!(price.value, 57.7);
    }

    #[test]
    fn odd_and_rare_trades_do_not_set_the_price() {
        let odd = pair(("exalted", 404.0), ("liquid-despair", 1709.0));
        let price = priced(57.7, &[odd]);
        assert_eq!((price.exalted, price.sells_for.exalted), (57.7, None));
        let few = pair(("exalted", 50.0), ("liquid-despair", 1.0));
        let many = pair(("chaos", 5676.0), ("liquid-despair", 2661.0));
        assert_eq!(priced(57.7, &[few, many]).exalted, 57.7);
        assert_eq!(priced(57.7, &[]).exalted, 57.7);
    }

    #[test]
    fn null_current_price_parses() {
        let json = r#"{"ApiId":"x","CurrentPrice":null,"PriceLogs":[null]}"#;
        let cur: ScoutCurrency = serde_json::from_str(json).unwrap();
        assert_eq!(cur.current_price, None);
    }

    #[test]
    fn history_is_oldest_first_and_skips_gaps() {
        let json = r#"{"ApiId":"x","CurrentPrice":2.4,"PriceLogs":[
            {"Time":"2026-12-25T00:00:00Z","Price":2.4,"Quantity":1},
            null,
            {"Time":"2026-12-23T00:00:00Z","Price":2.1,"Quantity":1},
            {"Time":"2026-12-24T00:00:00Z","Price":null,"Quantity":1}
        ]}"#;
        let raw: ScoutCurrency = serde_json::from_str(json).unwrap();
        let prices: Vec<f64> = price_from_currency(&raw, None)
            .history
            .iter()
            .map(|h| h.1)
            .collect();
        assert_eq!(prices, [2.1, 2.4]);
    }

    #[test]
    fn slugify_matches_poe2scout_ids() {
        assert_eq!(slugify("Preserved Cranium"), "preserved-cranium");
        assert_eq!(
            slugify("Farrul's Rune of the Chase"),
            "farruls-rune-of-the-chase"
        );
        assert_eq!(slugify("Exalted Orb"), "exalted-orb");
        assert_eq!(slugify("Divine Orb"), "divine-orb");
        assert_eq!(slugify("Maven's Writ"), "mavens-writ");
        assert_eq!(slugify("  Chaos   Orb  "), "chaos-orb");
        assert_eq!(slugify("Vaal—Orb"), "vaalorb");
    }

    #[test]
    fn resolve_divine_price_never_borrows_another_league() {
        let leagues = vec![
            ScoutLeague {
                league_name: "Standard".into(),
                divine_price: Some(100.0),
                is_current: false,
            },
            ScoutLeague {
                league_name: "Rise of the Abyssal".into(),
                divine_price: Some(327.0),
                is_current: true,
            },
        ];
        assert_eq!(
            resolve_divine_price(&leagues, "Rise of the Abyssal"),
            Some(327.0)
        );
        assert_eq!(resolve_divine_price(&leagues, "Standard"), Some(100.0));
        assert_eq!(resolve_divine_price(&leagues, "Nonexistent"), None);
    }

    #[test]
    fn parse_leagues_reads_divine_price() {
        let json = r#"[
            {"Value":"Runes of Aldur","DivinePrice":191.2,"IsCurrent":true},
            {"Value":"Standard","DivinePrice":425.5,"IsCurrent":false}
        ]"#;
        let leagues = parse_leagues(json).unwrap();
        assert_eq!(leagues.len(), 2);
        assert_eq!(leagues[0].league_name, "Runes of Aldur");
        assert!(leagues[0].is_current);
        assert_eq!(leagues[0].divine_price, Some(191.2));
        assert_eq!(
            resolve_divine_price(&leagues, "Runes of Aldur"),
            Some(191.2)
        );
    }

    #[test]
    fn parse_currency_converts_exalted_to_divine_and_finds_range() {
        let json = r#"{
            "ApiId":"divine-orb","Text":"Divine Orb","CategoryApiId":"currency",
            "CurrentPrice":327.0,"IconUrl":"https://img/divine.png",
            "PriceLogs":[
                {"Time":"2026-06-18T00:00:00Z","Price":320.0,"Quantity":12},
                null,
                {"Time":"2026-06-18T06:00:00Z","Price":330.0,"Quantity":8}
            ]
        }"#;
        let p = parse_currency(json, Some(327.0)).unwrap();
        assert_eq!(p.api_id, "divine-orb");
        assert_eq!(p.exalted, 327.0);
        assert_eq!(p.divine, Some(1.0));
        assert_eq!(p.low, Some(320.0));
        assert_eq!(p.high, Some(330.0));
        assert_eq!(p.volume, Some(8.0));
        assert_eq!(p.as_of.as_deref(), Some("2026-06-18T06:00:00Z"));
    }

    #[test]
    fn parse_currency_without_divine_rate_leaves_divine_none() {
        let json = r#"{"ApiId":"chaos-orb","CurrentPrice":2.5,"PriceLogs":[]}"#;
        let p = parse_currency(json, None).unwrap();
        assert_eq!(p.exalted, 2.5);
        assert_eq!(p.divine, None);
        assert_eq!(p.divine_price, None);
        assert_eq!(p.low, None);
        assert_eq!(p.high, None);
        let p0 = parse_currency(json, Some(0.0)).unwrap();
        assert_eq!(p0.divine, None);
    }
}
