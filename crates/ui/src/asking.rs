use trade_api::price::Pricing;
use trade_api::{ExchangeCheck, Price, PriceCheck};

use crate::config::Config;
use crate::QuickModeApp;

pub(crate) const PRICINGS: &[(&str, &str)] = &[
    ("p25", "P25"),
    ("median", "Median"),
    ("trimmed", "Trimmed average"),
];
pub(crate) const MEDIAN_SIZES: &[(&str, &str)] = &[
    ("3", "Cheapest 3"),
    ("5", "Cheapest 5"),
    ("10", "Cheapest 10"),
];
pub(crate) const DEFAULT_MEDIAN_SIZE: u32 = 5;

impl Config {
    pub(crate) fn pricing(&self) -> Pricing {
        match self.pricing.as_str() {
            "median" => Pricing::Median(self.median_size as usize),
            "trimmed" => Pricing::Trimmed,
            _ => Pricing::P25,
        }
    }

    pub(crate) fn pricing_help(&self) -> &'static str {
        match self.pricing() {
            Pricing::P25 => "A quarter of the 10 cheapest listings ask less than this.",
            Pricing::Median(_) => "The middle price of the cheapest listings.",
            Pricing::Trimmed => {
                "The average of the 8 cheapest listings, without the lowest and the highest."
            }
        }
    }
}

impl QuickModeApp {
    pub(crate) fn asking_price(&self, found: &PriceCheck) -> Option<Price> {
        found.asking_price(self.config.pricing(), |id| self.in_exalted(id))
    }

    pub(crate) fn asking_words(&self, found: &PriceCheck) -> String {
        let count = found.cheapest(self.config.pricing().sample()).len();
        self.sample_words(count, "price", "")
    }

    pub(crate) fn asking_offer(&self, found: &ExchangeCheck) -> Option<f64> {
        found.asking_price(self.config.pricing())
    }

    pub(crate) fn offer_words(&self, found: &ExchangeCheck) -> String {
        self.sample_words(self.offers_seen(found), "offer", " offers")
    }

    pub(crate) fn offers_seen(&self, found: &ExchangeCheck) -> usize {
        found.cheapest(self.config.pricing().sample()).len()
    }

    pub(crate) fn pricing_name(&self) -> &'static str {
        match self.config.pricing() {
            Pricing::P25 => "P25",
            Pricing::Median(_) => "median",
            Pricing::Trimmed => "trimmed average",
        }
    }

    fn sample_words(&self, count: usize, one: &str, many: &str) -> String {
        match count {
            1 => format!("the only {one}"),
            n if self.config.pricing() == Pricing::Trimmed => {
                format!("trimmed average of {n}{many}")
            }
            n => format!("{} of the first {n}{many}", self.pricing_name()),
        }
    }
}
