//! Stackables (currency/runes/fragments/…): priced from poe2scout, with the
//! official bulk exchange kept only as a fallback.

use egui::{Id, Ui};
use trade_api::ScoutPrice;

use super::Screens;
use crate::looks::common::links::{exchange_page_url, percent_encode};
use crate::model::{fmt_amount, ExchangePhase, ScoutPhase};
use crate::SHOWN;

use super::dial::{Face, Mood, Ring};
use super::kit::{self, medium};
use super::listings::exchange_offers;
use super::shape::Side;
use super::wings::{age, Wings};
use super::words::fmt_age;
use super::{theme, Fact, Seen};

const PAY_CURRENCIES: &[(&str, &str, &str)] = &[
    ("exalted", "exalted", ""),
    ("divine", "divine", ""),
    ("chaos", "chaos", ""),
];

impl Screens<'_> {
    pub(super) fn exchange_seen(&self) -> Seen {
        match &self.app.scout_phase {
            ScoutPhase::Idle => Seen::Nothing,
            ScoutPhase::Loading => Seen::Waiting(7),
            ScoutPhase::Done(price) => Seen::Facts(self.scout_facts(price)),
            ScoutPhase::NotFound | ScoutPhase::Failed(_) => match &self.app.exchange_phase {
                ExchangePhase::Idle | ExchangePhase::Loading => Seen::Waiting(7),
                ExchangePhase::Failed(e) => Seen::Trouble(e.clone()),
                ExchangePhase::Done(ex) => {
                    Seen::Offers(exchange_offers(ex.cheapest(SHOWN), &ex.pay_currency))
                }
            },
        }
    }

    pub(super) fn exchange_face(&self) -> Face {
        let opened = age(self.app.looks.floating.result_at);
        match &self.app.scout_phase {
            ScoutPhase::Idle => Face::message("Waiting", &["for an item"]),
            ScoutPhase::Loading => {
                Face::message("Looking up", &["the poe2scout price"]).with_ring(Ring::Sweep)
            }
            ScoutPhase::Done(price) => Face {
                mood: Mood::Lit,
                opened,
                ring: Ring::Still,
                above: "each".to_string(),
                main: fmt_amount(price.exalted),
                unit: "exalted".to_string(),
                below: Vec::new(),
                numeral: true,
                worth: Some(self.app.also_sells_for(price)),
            },
            ScoutPhase::NotFound | ScoutPhase::Failed(_) => match &self.app.exchange_phase {
                ExchangePhase::Idle | ExchangePhase::Loading => {
                    Face::message("Looking up", &["exchange offers"]).with_ring(Ring::Sweep)
                }
                ExchangePhase::Failed(_) => Face::message("Failed", &["click to try again"]),
                ExchangePhase::Done(ex) => {
                    let Some(median) = self.app.asking_offer(ex) else {
                        let none = format!("for {}", ex.pay_currency);
                        return Face::message("No offers", &[&none, "try another currency"]);
                    };
                    Face {
                        mood: Mood::Lit,
                        opened,
                        ring: Ring::Still,
                        above: format!("{}, each", self.app.pricing_name()),
                        main: fmt_amount(median),
                        unit: ex.pay_currency.clone(),
                        below: vec![match self.app.offers_seen(ex) {
                            1 => "the only offer".to_string(),
                            count => format!("of the first {count} offers"),
                        }],
                        numeral: true,
                        worth: Some(self.app.equivalents(&ex.pay_currency, median)),
                    }
                }
            },
        }
    }

    fn scout_facts(&self, price: &ScoutPrice) -> Vec<Fact> {
        let text = theme::text();
        let mut facts: Vec<Fact> = Vec::new();
        if let Some(worth) = self.app.stack_worth(price) {
            facts.push(("Your stack", worth, text));
        }
        if let (Some(low), Some(high)) = (price.low, price.high) {
            if high > low {
                let range = format!("{} – {} exalted", fmt_amount(low), fmt_amount(high));
                facts.push(("Overall value", range, text));
            }
        }
        if let Some(rate) = price.divine_price {
            facts.push(("1 divine", format!("{} exalted", fmt_amount(rate)), text));
        }
        if let Some(volume) = price.volume {
            facts.push((
                "Traded lately",
                format!("about {}", fmt_amount(volume)),
                text,
            ));
        }
        if let Some(as_of) = &price.as_of {
            let day = as_of.split('T').next().unwrap_or(as_of);
            facts.push(("Latest sample", day.to_string(), text));
        }
        if let Some(at) = self.app.last_query_at {
            let ago = match fmt_age(at.elapsed().as_secs() as i64).as_str() {
                "now" => "just now".to_string(),
                ago => format!("{ago} ago"),
            };
            facts.push(("Checked", ago, text));
        }
        facts.push(("Source", price.source().to_string(), text));
        facts
    }

    pub(super) fn exchange_fallback(&self) -> bool {
        matches!(
            self.app.scout_phase,
            ScoutPhase::NotFound | ScoutPhase::Failed(_)
        )
    }

    pub(super) fn pay_row(&mut self, ui: &mut Ui, wings: &Wings) {
        let Some(blade) = wings.row(ui, Side::Right, 0) else {
            return;
        };
        blade.paint(ui.painter(), theme::ink(), theme::rim());
        let rect = blade.inner();
        let label = kit::line(ui, &[("Pay with", medium(15.0), theme::dim())], 90.0);
        kit::left(ui.painter(), rect, label);
        let current = self.app.pay_currency.clone();
        let id = Id::unique("pay-currency");
        if let Some(pay) = kit::options(ui, rect, id, PAY_CURRENCIES, current.as_str()) {
            self.app.pay_currency = pay.to_string();
            self.app.spawn_exchange_query(&ui.ctx().clone());
        }
        ui.set_opacity(1.0);
    }

    pub(super) fn exchange_page(&self) -> String {
        match &self.app.exchange_phase {
            ExchangePhase::Done(ex) if self.exchange_fallback() => format!(
                "{}/{}",
                exchange_page_url(&self.app.config.league),
                percent_encode(&ex.id)
            ),
            _ => exchange_page_url(&self.app.config.league),
        }
    }
}
