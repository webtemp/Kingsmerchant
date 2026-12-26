//! Aggregating listing prices for quick mode.

use crate::model::{Price, ResultEntry};

pub const MEDIAN_SAMPLE: usize = 10;

pub fn median_sample(entries: &[ResultEntry]) -> impl Iterator<Item = &Price> {
    entries
        .iter()
        .take(MEDIAN_SAMPLE)
        .filter_map(|e| e.listing.price.as_ref())
}

/// Middle price of the sample, which the search returns cheapest first across currencies.
pub fn median_price(entries: &[ResultEntry]) -> Option<Price> {
    let prices: Vec<&Price> = median_sample(entries).collect();
    let mid = prices.len() / 2;
    let upper = *prices.get(mid)?;
    if !prices.len().is_multiple_of(2) {
        return Some(upper.clone());
    }
    let mut median = prices[mid - 1].clone();
    if median.currency == upper.currency {
        median.amount = f64::midpoint(median.amount, upper.amount);
    }
    Some(median)
}

/// The cheapest `n` priced listings (search is already price-ascending).
pub fn cheapest(entries: &[ResultEntry], n: usize) -> Vec<&ResultEntry> {
    entries
        .iter()
        .filter(|e| e.listing.price.is_some())
        .take(n)
        .collect()
}
