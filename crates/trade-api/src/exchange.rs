//! POE2 bulk currency exchange: price stackables via `POST /api/trade2/exchange/{league}`.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::model::{Account, Price, Status};
use crate::price::Pricing;

const ICON_HOST: &str = "https://web.poecdn.com";

/// The `trade2/data/static` snapshot: display name → short exchange id.
#[derive(Debug, Default)]
pub struct CurrencyDefinitions {
    by_name: HashMap<String, CurrencyEntry>,
    icons: HashMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct CurrencyEntry {
    pub id: String,
    pub text: String,
}

#[derive(Deserialize)]
struct StaticDoc {
    #[serde(default)]
    result: Vec<StaticGroup>,
}

#[derive(Deserialize)]
struct StaticGroup {
    #[serde(default)]
    entries: Vec<StaticEntry>,
}

#[derive(Deserialize)]
struct StaticEntry {
    id: String,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    image: Option<String>,
}

impl CurrencyDefinitions {
    pub fn from_json(json: &str) -> Result<Self, Error> {
        let doc: StaticDoc =
            serde_json::from_str(json).map_err(|e| Error::decode("data/static", e))?;
        let mut by_name = HashMap::new();
        let mut icons = HashMap::new();
        for group in doc.result {
            for entry in group.entries {
                if let Some(path) = entry.image.filter(|p| p.starts_with('/')) {
                    icons.insert(entry.id.clone(), format!("{ICON_HOST}{path}"));
                }
                if let Some(text) = entry.text {
                    by_name
                        .entry(text.clone())
                        .or_insert(CurrencyEntry { id: entry.id, text });
                }
            }
        }
        Ok(CurrencyDefinitions { by_name, icons })
    }

    /// Exchange entry for an item display name, if it's a known exchangeable currency.
    pub fn lookup(&self, name: &str) -> Option<&CurrencyEntry> {
        self.by_name.get(name.trim())
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.by_name.keys().map(String::as_str)
    }

    /// Icon URL for an exchange id such as `exalted`.
    pub fn icon(&self, id: &str) -> Option<&str> {
        self.icons.get(id).map(String::as_str)
    }

    /// Display name for an exchange id.
    pub fn name_of(&self, id: &str) -> Option<&str> {
        self.by_name
            .values()
            .find(|e| e.id == id)
            .map(|e| e.text.as_str())
    }

    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
}

#[derive(Serialize)]
struct ExchangeRequest {
    query: ExchangeQuery,
    sort: ExchangeSort,
    engine: &'static str,
}

#[derive(Serialize)]
struct ExchangeQuery {
    status: Status,
    have: Vec<String>,
    want: Vec<String>,
}

#[derive(Serialize)]
struct ExchangeSort {
    have: String,
}

/// Serialised request body for `POST /api/trade2/exchange/{league}`, cheapest first.
pub fn exchange_body(want_id: &str, pay: &str, status_option: &str) -> Result<String, Error> {
    let request = ExchangeRequest {
        query: ExchangeQuery {
            status: Status::new(status_option),
            have: vec![pay.to_string()],
            want: vec![want_id.to_string()],
        },
        sort: ExchangeSort {
            have: "asc".to_string(),
        },
        engine: "new",
    };
    serde_json::to_string(&request).map_err(|e| Error::decode("exchange request", e))
}

#[derive(Deserialize)]
struct ExchangeResponse {
    #[serde(default)]
    id: String,
    #[serde(default, deserialize_with = "map_or_empty_list")]
    result: HashMap<String, RawListingWrap>,
}

// The API sends `"result":[]` instead of `{}` when nothing is listed.
fn map_or_empty_list<'de, D>(de: D) -> Result<HashMap<String, RawListingWrap>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum MapOrList {
        Map(HashMap<String, RawListingWrap>),
        List(Vec<serde::de::IgnoredAny>),
    }
    Ok(match MapOrList::deserialize(de)? {
        MapOrList::Map(m) => m,
        MapOrList::List(items) if items.is_empty() => HashMap::new(),
        MapOrList::List(_) => return Err(serde::de::Error::custom("non-empty result list")),
    })
}

#[derive(Deserialize)]
struct RawListingWrap {
    listing: RawListing,
}

#[derive(Deserialize)]
struct RawListing {
    #[serde(default)]
    indexed: Option<String>,
    account: Account,
    #[serde(default)]
    offers: Vec<RawOffer>,
    #[serde(default)]
    whisper: Option<String>,
}

#[derive(Deserialize)]
struct RawOffer {
    exchange: RawSide,
    item: RawSide,
}

#[derive(Deserialize)]
struct RawSide {
    currency: String,
    amount: f64,
    #[serde(default)]
    stock: Option<f64>,
    #[serde(default)]
    whisper: Option<String>,
}

/// A priced bulk-exchange result: offers for one item, in one pay currency, cheapest-first.
#[derive(Debug, Clone)]
pub struct ExchangeCheck {
    pub id: String,
    pub want_id: String,
    pub pay_currency: String,
    pub offers: Vec<ExchangeOffer>,
}

/// One bulk-exchange offer (a single seller's ratio).
#[derive(Debug, Clone)]
pub struct ExchangeOffer {
    pub unit_price: f64,
    pub stock: Option<f64>,
    pub account: String,
    pub character: Option<String>,
    pub online: bool,
    pub indexed: Option<String>,
    pub whisper: Option<String>,
}

impl ExchangeCheck {
    pub fn asking_price(&self, pricing: Pricing) -> Option<f64> {
        let offers = self.cheapest(pricing.sample()).iter();
        let prices: Vec<Price> = offers
            .map(|o| Price {
                type_: String::new(),
                amount: o.unit_price,
                currency: self.pay_currency.clone(),
            })
            .collect();
        pricing.of(&prices, |_| None).map(|p| p.amount)
    }

    pub fn cheapest(&self, n: usize) -> &[ExchangeOffer] {
        &self.offers[..n.min(self.offers.len())]
    }
}

/// Parse an exchange response, keeping only `pay`-currency offers, cheapest-first.
pub fn parse_exchange(json: &str, want_id: &str, pay: &str) -> Result<ExchangeCheck, Error> {
    let resp: ExchangeResponse =
        serde_json::from_str(json).map_err(|e| Error::decode("exchange response", e))?;

    let mut offers = Vec::new();
    for wrap in resp.result.into_values() {
        let listing = wrap.listing;
        let online = listing.account.is_online();
        let account = listing.account.name.clone();
        let character = listing.account.last_character_name.clone();
        for offer in &listing.offers {
            if offer.exchange.currency != pay || offer.item.amount <= 0.0 {
                continue;
            }
            offers.push(ExchangeOffer {
                unit_price: offer.exchange.amount / offer.item.amount,
                stock: offer.item.stock,
                account: account.clone(),
                character: character.clone(),
                online,
                indexed: listing.indexed.clone(),
                whisper: build_whisper(listing.whisper.as_deref(), &offer.item, &offer.exchange),
            });
        }
    }
    // Cheapest first; account name as a stable tiebreaker.
    offers.sort_by(|a, b| {
        a.unit_price
            .partial_cmp(&b.unit_price)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.account.cmp(&b.account))
    });

    Ok(ExchangeCheck {
        id: resp.id,
        want_id: want_id.to_string(),
        pay_currency: pay.to_string(),
        offers,
    })
}

/// Build the ready-to-paste whisper from the exchange templates.
fn build_whisper(template: Option<&str>, item: &RawSide, pay: &RawSide) -> Option<String> {
    let template = template?;
    let item_part = item
        .whisper
        .as_deref()?
        .replace("{0}", &fmt_amount(item.amount));
    let pay_part = pay
        .whisper
        .as_deref()?
        .replace("{0}", &fmt_amount(pay.amount));
    Some(
        template
            .replace("{0}", &item_part)
            .replace("{1}", &pay_part),
    )
}

fn fmt_amount(amount: f64) -> String {
    if amount.fract() == 0.0 {
        format!("{}", amount as i64)
    } else {
        format!("{amount}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_result_list_means_no_offers() {
        let json = r#"{"id":"abc","complexity":null,"result":[],"total":0}"#;
        let check = parse_exchange(json, "mirror", "wisdom").unwrap();
        assert!(check.offers.is_empty());
    }

    const STATIC: &str = r#"{"result":[
        {"id":"Currency","label":"Currency","entries":[
            {"id":"exalted","text":"Exalted Orb","image":"/img/ex.png"},
            {"id":"divine","text":"Divine Orb"}
        ]},
        {"id":"Runes","label":"Runes","entries":[
            {"id":"farruls-rune-of-the-chase","text":"Farrul's Rune of the Chase"}
        ]}
    ]}"#;

    #[test]
    fn asking_price_looks_at_the_cheapest_offers_only() {
        let offer = |unit_price| ExchangeOffer {
            unit_price,
            stock: None,
            account: String::new(),
            character: None,
            online: true,
            indexed: None,
            whisper: None,
        };
        let mut check = ExchangeCheck {
            id: String::new(),
            want_id: String::new(),
            pay_currency: String::new(),
            offers: (1..=31).map(|n| offer(f64::from(n))).collect(),
        };
        assert_eq!(check.asking_price(Pricing::Median(10)), Some(5.5));
        assert_eq!(check.asking_price(Pricing::Median(3)), Some(2.0));
        assert_eq!(check.asking_price(Pricing::P25), Some(3.25));
        assert_eq!(check.asking_price(Pricing::Trimmed), Some(4.5));
        check.offers.truncate(3);
        assert_eq!(check.asking_price(Pricing::Median(10)), Some(2.0));
        check.offers.clear();
        assert_eq!(check.asking_price(Pricing::Median(10)), None);
    }

    #[test]
    fn static_lookup_maps_name_to_id() {
        let defs = CurrencyDefinitions::from_json(STATIC).unwrap();
        assert_eq!(defs.len(), 3);
        assert_eq!(defs.lookup("Exalted Orb").unwrap().id, "exalted");
        assert_eq!(
            defs.lookup("Farrul's Rune of the Chase").unwrap().id,
            "farruls-rune-of-the-chase"
        );
        assert!(defs.lookup("Some Rare Ring").is_none());
        assert_eq!(
            defs.icon("exalted"),
            Some("https://web.poecdn.com/img/ex.png")
        );
        assert_eq!(defs.icon("divine"), None);
    }

    #[test]
    fn request_body_shape() {
        let body = exchange_body("farruls-rune-of-the-chase", "exalted", "online").unwrap();
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["query"]["want"][0], "farruls-rune-of-the-chase");
        assert_eq!(v["query"]["have"][0], "exalted");
        assert_eq!(v["query"]["status"]["option"], "online");
        assert_eq!(v["engine"], "new");
    }

    #[test]
    fn parses_real_exchange_response_fixture() {
        let json = include_str!("../tests/fixtures/api/exchange_response.json");
        let check = parse_exchange(json, "farruls-rune-of-the-chase", "exalted").unwrap();
        assert_eq!(check.id, "5n2ORePVta");
        assert!(!check.offers.is_empty());
        assert!(check
            .offers
            .windows(2)
            .all(|w| w[0].unit_price <= w[1].unit_price));
        let first = &check.offers[0];
        assert!(first.unit_price > 0.0);
        let whisper = first.whisper.as_deref().unwrap_or("");
        assert!(whisper.starts_with('@') && !whisper.contains("{0}") && !whisper.contains("{1}"));
    }

    #[test]
    fn parse_computes_unit_price_sorts_and_builds_whisper() {
        let json = r#"{"id":"AbC123","result":{
            "k1":{"listing":{"indexed":"2026-06-15T11:00:00Z",
                "account":{"name":"seller_b#1","lastCharacterName":"Bee","online":{"league":"L"}},
                "offers":[{"exchange":{"currency":"exalted","amount":3,"whisper":"{0} Exalted Orb"},
                           "item":{"currency":"rune","amount":1,"stock":4,"whisper":"{0} Rune"}}],
                "whisper":"@Bee hi {0} for {1}"}},
            "k2":{"listing":{
                "account":{"name":"seller_a#2","online":{"status":"afk"}},
                "offers":[{"exchange":{"currency":"exalted","amount":1,"whisper":"{0} Exalted Orb"},
                           "item":{"currency":"rune","amount":1,"stock":1,"whisper":"{0} Rune"}}],
                "whisper":"@Aay hi {0} for {1}"}},
            "k3":{"listing":{
                "account":{"name":"seller_c#3"},
                "offers":[{"exchange":{"currency":"divine","amount":1,"whisper":"{0} Divine Orb"},
                           "item":{"currency":"rune","amount":1,"whisper":"{0} Rune"}}],
                "whisper":"@Cee hi {0} for {1}"}}
        }}"#;
        let check = parse_exchange(json, "rune", "exalted").unwrap();
        assert_eq!(check.id, "AbC123");
        assert_eq!(check.offers.len(), 2);
        assert_eq!(check.offers[0].unit_price, 1.0);
        assert_eq!(check.offers[1].unit_price, 3.0);
        assert_eq!(check.asking_price(Pricing::Median(10)), Some(2.0));
        assert_eq!(
            check.offers[0].whisper.as_deref(),
            Some("@Aay hi 1 Rune for 1 Exalted Orb")
        );
        assert!(!check.offers[0].online);
        assert!(check.offers[1].online);
    }
}
