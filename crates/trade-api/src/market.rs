//! Trades made on the in-game Currency Exchange, published hourly by GGG.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;

use crate::client::{get_body, write_atomic};
use crate::error::Error;
use crate::http::HttpTransport;

pub const DEFAULT_BASE_URL: &str = "https://web.poecdn.com/api/currency-exchange/poe2";
pub const HOUR: u64 = 3600;
const NAMES_MAX_AGE: Duration = Duration::from_hours(24);

const PAID_IN: [(&str, &str); 3] = [
    (
        "Metadata/Items/Currency/CurrencyAddModToRare",
        "Exalted Orb",
    ),
    ("Metadata/Items/Currency/CurrencyRerollRare", "Chaos Orb"),
    ("Metadata/Items/Currency/CurrencyModValues", "Divine Orb"),
];
const LEAST_SHARE: f64 = 0.02;
const PLENTY: f64 = 100.0;
const NEAR_VALUE: std::ops::RangeInclusive<f64> = 0.5..=2.0;

/// What an item is traded for in each currency's own market.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PairPrices {
    pub exalted: Option<f64>,
    pub chaos: Option<f64>,
    pub divine: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MarketPrice {
    /// The price in the busiest of its markets, converted to Exalted.
    pub value: f64,
    pub sells_for: PairPrices,
    pub sold: f64,
    /// Exalted per Divine.
    pub divine_price: Option<f64>,
    /// When the hour these trades were made in ended, in Unix seconds.
    pub until: u64,
}

#[derive(Debug, Clone, Copy, Default)]
struct Traded {
    items: f64,
    paid: f64,
}

impl Traded {
    fn rate(self) -> Option<f64> {
        (self.items > 0.0 && self.paid > 0.0).then_some(self.paid / self.items)
    }
}

/// Item names by game id.
pub type Names = HashMap<String, String>;

/// One hour of trades in one league.
#[derive(Debug, Clone, Default)]
pub struct Market {
    until: u64,
    chaos: Option<f64>,
    divine: Option<f64>,
    traded: HashMap<String, [Traded; 3]>,
}

impl Market {
    pub fn from_json(json: &str, league: &str, names: &Names, hour: u64) -> Result<Self, Error> {
        #[derive(Deserialize)]
        struct Digest {
            markets: Vec<Pair>,
        }
        #[derive(Deserialize)]
        struct Pair {
            league: String,
            market_pair: [String; 2],
            volume_traded: HashMap<String, f64>,
        }
        let digest: Digest =
            serde_json::from_str(json).map_err(|e| Error::decode("currency exchange", e))?;
        let mut market = Market {
            until: hour + HOUR,
            ..Market::default()
        };
        for pair in digest.markets {
            if !pair.league.eq_ignore_ascii_case(league.trim()) {
                continue;
            }
            let [one, two] = &pair.market_pair;
            let volume = |id: &String| pair.volume_traded.get(id).copied().unwrap_or(0.0);
            for (item, pay) in [(one, two), (two, one)] {
                let Some(i) = PAID_IN.iter().position(|(id, _)| id == pay) else {
                    continue;
                };
                let traded = Traded {
                    items: volume(item),
                    paid: volume(pay),
                };
                if i == 0 && item == PAID_IN[1].0 {
                    market.chaos = traded.rate();
                }
                if i == 0 && item == PAID_IN[2].0 {
                    market.divine = traded.rate();
                }
                if let Some(name) = names.get(item) {
                    let known = &mut market.traded.entry(name.clone()).or_default()[i];
                    known.items += traded.items;
                    known.paid += traded.paid;
                }
            }
        }
        Ok(market)
    }

    pub fn knows_divine(&self) -> bool {
        self.divine.is_some()
    }

    /// Leaves out a market with few trades or an odd price, unless most of the item sells there.
    pub fn price(&self, name: &str, divine_price: Option<f64>) -> Option<MarketPrice> {
        let traded = self.traded.get(name)?;
        let divine = self.divine.or(divine_price);
        let in_exalted = [Some(1.0), self.chaos, divine];
        let own = PAID_IN.iter().position(|(_, own)| *own == name);
        let worth = |i: usize| Some((traded[i].rate()?, in_exalted[i]?));
        let value = if own == Some(0) {
            1.0
        } else {
            (0..3)
                .filter_map(|i| worth(i).map(|(rate, ex)| (traded[i].paid * ex, rate * ex)))
                .max_by(|a, b| a.0.total_cmp(&b.0))?
                .1
        };
        let sold: f64 = traded.iter().map(|t| t.items).sum();
        let [exalted, chaos, divine_pair] = [0, 1, 2].map(|i| {
            if own == Some(i) {
                return Some(1.0);
            }
            let (rate, ex) = worth(i)?;
            let near = NEAR_VALUE.contains(&(rate * ex / value));
            let items = traded[i].items;
            let enough = items >= sold * LEAST_SHARE || items >= PLENTY;
            let most = items * 2.0 > sold;
            (most || (near && enough)).then_some(rate)
        });
        Some(MarketPrice {
            value,
            sells_for: PairPrices {
                exalted,
                chaos,
                divine: divine_pair,
            },
            sold,
            divine_price: divine,
            until: self.until,
        })
    }
}

pub async fn fetch_market<T: HttpTransport>(
    transport: &T,
    base_url: &str,
    league: &str,
    names: &Names,
    hour: u64,
) -> Result<Market, Error> {
    let json = get_body(transport, &format!("{base_url}/{hour}")).await?;
    Market::from_json(&json, league, names, hour)
}

/// Load the names, from `cache_dir` when they are less than a day old.
pub async fn fetch_names<T: HttpTransport>(
    transport: &T,
    base_url: &str,
    cache_dir: Option<&Path>,
) -> Result<Names, Error> {
    let file = cache_dir.map(|dir| dir.join("names.json"));
    let saved = file.as_ref().and_then(|file| {
        let names: Names = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
        let at = std::fs::metadata(file).and_then(|m| m.modified());
        let recent = at.is_ok_and(|at| at.elapsed().is_ok_and(|age| age < NAMES_MAX_AGE));
        (!names.is_empty()).then_some((names, recent))
    });
    if let Some((names, true)) = saved {
        return Ok(names);
    }
    match download_names(transport, base_url).await {
        Ok(names) => {
            if let Some(file) = file {
                let json = serde_json::to_string(&names).unwrap_or_default();
                if let Err(e) = write_atomic(&file, &json) {
                    tracing::warn!(error = %e, "could not cache the item names");
                }
            }
            Ok(names)
        }
        Err(e) => saved.map(|(names, _)| names).ok_or(e),
    }
}

async fn download_names<T: HttpTransport>(transport: &T, base_url: &str) -> Result<Names, Error> {
    #[derive(Deserialize)]
    struct Entry {
        #[serde(default)]
        name: Option<String>,
    }
    let json = get_body(transport, &format!("{base_url}/base_items.min.json")).await?;
    let entries: HashMap<String, Entry> =
        serde_json::from_str(&json).map_err(|e| Error::decode("item names", e))?;
    Ok(entries
        .into_iter()
        .filter_map(|(id, e)| Some((id, e.name.filter(|n| !n.is_empty())?)))
        .collect())
}

/// Unix seconds as `2026-12-30T18:00:00Z`.
pub(crate) fn stamp(secs: u64) -> String {
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    let (h, m, s) = (rest / 3600, rest % 3600 / 60, rest % 60);
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    const EX: &str = PAID_IN[0].0;
    const CHAOS: &str = PAID_IN[1].0;
    const DIVINE: &str = PAID_IN[2].0;

    fn market(pairs: &[(&str, f64, &str, f64)]) -> Market {
        let markets: Vec<_> = pairs
            .iter()
            .map(|(a, x, b, y)| {
                serde_json::json!({"league": "L", "market_pair": [a, b],
                    "volume_traded": {*a: x, *b: y}})
            })
            .collect();
        let names = [("hide", "Incurable Hide"), (EX, "Exalted Orb")];
        let names = names.map(|(id, name)| (id.to_string(), name.to_string()));
        let json = serde_json::json!({"next_change_id": 1, "markets": markets}).to_string();
        Market::from_json(&json, "L", &names.into(), 0).unwrap()
    }

    #[test]
    fn each_currency_has_its_own_price() {
        let market = market(&[
            ("hide", 1255.0, EX, 110_816.0),
            (CHAOS, 54162.0, "hide", 12702.0),
            ("hide", 4562.0, DIVINE, 1288.0),
            (CHAOS, 1000.0, EX, 27000.0),
            (DIVINE, 10.0, EX, 3790.0),
        ]);
        let price = market.price("Incurable Hide", None).unwrap();
        assert!((price.sells_for.exalted.unwrap() - 88.3).abs() < 0.1);
        assert!((price.sells_for.chaos.unwrap() - 4.264).abs() < 0.001);
        assert!((price.sells_for.divine.unwrap() - 0.282).abs() < 0.001);
        assert!((price.value - 115.1).abs() < 0.1);
        let exalted = market.price("Exalted Orb", None).unwrap();
        assert_eq!((exalted.value, exalted.sells_for.exalted), (1.0, Some(1.0)));
        assert_eq!(market.price("Unknown", None), None);
    }

    #[test]
    fn odd_and_rare_trades_do_not_set_the_price() {
        let rate = (CHAOS, 1000.0, EX, 27000.0);
        let busy = (CHAOS, 5000.0, "hide", 1000.0);
        let most = market(&[rate, busy, ("hide", 1100.0, EX, 1100.0)]);
        let most = most.price("Incurable Hide", None).unwrap();
        assert_eq!(most.sells_for.exalted, Some(1.0));
        for odd in [("hide", 900.0, EX, 900.0), ("hide", 2.0, EX, 270.0)] {
            let price = market(&[rate, busy, odd]).price("Incurable Hide", None);
            let price = price.unwrap();
            assert_eq!((price.value, price.sells_for.exalted), (135.0, None));
        }
        let idle = market(&[rate, (CHAOS, 0.0, "hide", 0.0)]);
        assert_eq!(idle.price("Incurable Hide", None), None);
    }

    #[test]
    fn stamps_are_utc_dates() {
        assert_eq!(stamp(1_798_653_600), "2026-12-30T18:00:00Z");
        assert_eq!(stamp(1_709_164_800), "2024-02-29T00:00:00Z");
    }
}
