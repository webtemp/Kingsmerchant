//! Aggregating listing prices for quick mode.

use crate::model::{Price, ResultEntry};

/// How the asking price is worked out from the cheapest listings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pricing {
    P25,
    Median(usize),
    Trimmed,
}

impl Pricing {
    /// How many of the cheapest listings it looks at.
    #[must_use]
    pub fn sample(self) -> usize {
        match self {
            Pricing::P25 => 10,
            Pricing::Median(n) => n,
            Pricing::Trimmed => 8,
        }
    }

    /// `prices` come cheapest first across currencies; `worth` is one unit of a currency in Exalted.
    pub fn of(self, prices: &[Price], worth: impl Fn(&str) -> Option<f64>) -> Option<Price> {
        let prices = &prices[..prices.len().min(self.sample())];
        match self {
            Pricing::P25 => quantile(prices, 0.25),
            Pricing::Trimmed if prices.len() > 2 => {
                let kept = &prices[1..prices.len() - 1];
                average(kept, worth).or_else(|| quantile(kept, 0.5))
            }
            Pricing::Median(_) | Pricing::Trimmed => quantile(prices, 0.5),
        }
    }
}

// Two neighbours in different currencies aren't blended; the cheaper one stands.
fn quantile(prices: &[Price], part: f64) -> Option<Price> {
    let at = part * prices.len().checked_sub(1)? as f64;
    let mut price = prices[at as usize].clone();
    if let Some(next) = prices.get(at as usize + 1) {
        if next.currency == price.currency {
            price.amount = tidy(price.amount + at.fract() * (next.amount - price.amount));
        }
    }
    Some(price)
}

// Three significant digits, but never fewer than the whole number has.
fn tidy(amount: f64) -> f64 {
    if amount <= 0.0 {
        return amount;
    }
    let step = 10_f64.powi((2 - amount.log10().floor() as i32).max(0));
    (amount * step).round() / step
}

fn average(prices: &[Price], worth: impl Fn(&str) -> Option<f64>) -> Option<Price> {
    let mut price = prices.get((prices.len().checked_sub(1)?) / 2)?.clone();
    let mut total = 0.0;
    for p in prices {
        total += if p.currency == price.currency {
            p.amount
        } else {
            p.amount * worth(&p.currency)? / worth(&price.currency).filter(|w| *w > 0.0)?
        };
    }
    price.amount = tidy(total / prices.len() as f64);
    Some(price)
}

/// The cheapest `n` priced listings (search is already price-ascending).
pub fn cheapest(entries: &[ResultEntry], n: usize) -> Vec<&ResultEntry> {
    entries
        .iter()
        .filter(|e| e.listing.price.is_some())
        .take(n)
        .collect()
}
