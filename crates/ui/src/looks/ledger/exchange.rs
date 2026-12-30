//! The pricing view for stackables (currency/runes/fragments/…), priced from
//! poe2scout with the official bulk exchange kept only as a fallback.

use egui::{pos2, Align, Id, Rect, Ui};
use trade_api::{ExchangeOffer, Presence, ScoutPrice};

use super::Screens;
use crate::looks::common::links::percent_encode;
use crate::model::{fmt_amount, ExchangePhase, ScoutPhase};
use crate::SHOWN;

use super::amount::row_at;
use super::listings::{heading, table, Offer};
use super::paper::{choose, form, rule, set, set_block, tip, typed, MARGIN};
use super::theme::active;
use super::Asked;

const SCOUT_BODY_H: f32 = 132.0;
const FACT_H: f32 = 23.0;
const PAY_H: f32 = 76.0;

const PAY_CURRENCIES: &[(&str, &str)] = &[
    ("exalted", "exalted"),
    ("divine", "divine"),
    ("chaos", "chaos"),
];

impl Screens<'_> {
    pub(super) fn exchange_sheet(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        r: Rect,
        asked: &mut Asked,
    ) {
        rule(ui, r.left()..=r.right(), r.top(), 1.0);
        match &self.app.scout_phase {
            ScoutPhase::Idle | ScoutPhase::Loading => self.facts(ui, r, None),
            ScoutPhase::Done(price) => self.facts(ui, r, Some(price)),
            ScoutPhase::NotFound | ScoutPhase::Failed(_) => self.offers(ui, ctx, r, asked),
        }
    }

    pub(super) fn scout_height(&self) -> f32 {
        let stack = self.app.stack_count().map_or(0.0, |_| FACT_H);
        SCOUT_BODY_H + stack
    }

    fn facts(&self, ui: &Ui, r: Rect, price: Option<&ScoutPrice>) {
        let t = active();
        let range = price.and_then(|p| match (p.low, p.high) {
            (Some(lo), Some(hi)) if hi > lo => {
                Some(format!("{} to {} exalted", fmt_amount(lo), fmt_amount(hi)))
            }
            _ => None,
        });
        let sample = price
            .and_then(|p| p.as_of.as_deref())
            .map(|at| at.split_once('T').map_or(at, |(date, _)| date).to_string());
        let read = self
            .app
            .last_query_at
            .zip(price)
            .map(|(at, p)| format!("{}, {}", p.source(), fmt_ago(at.elapsed().as_secs())));
        let facts = [
            ("Overall value", range),
            (
                "Traded lately",
                price
                    .and_then(|p| p.volume)
                    .map(|v| format!("about {}", fmt_amount(v))),
            ),
            (
                "One divine is",
                price
                    .and_then(|p| p.divine_price)
                    .map(|v| format!("{} exalted", fmt_amount(v))),
            ),
            ("Latest sample", sample),
            ("Source", read),
        ];
        let stack = self.app.stack_count().map(|_| {
            let worth = price.and_then(|p| self.app.stack_worth(p));
            ("Your stack", worth)
        });
        for (i, (label, value)) in stack.into_iter().chain(facts).enumerate() {
            let row = row_at(r, r.top() + 6.0 + i as f32 * FACT_H, FACT_H);
            let base = row.top() + 17.0;
            heading(ui, pos2(r.left() + MARGIN, base), label);
            let x = r.left() + 138.0;
            rule(ui, x..=r.right() - MARGIN, base + 4.0, 0.6);
            let value = value.unwrap_or_default();
            set(
                ui,
                pos2(x + 4.0, base),
                Align::Min,
                &value,
                typed(14.0),
                t.ink,
            );
        }
    }

    /// The official bulk-exchange listings, shown only when poe2scout has nothing.
    fn offers(&mut self, ui: &mut Ui, ctx: &egui::Context, r: Rect, asked: &mut Asked) {
        let t = active();
        let base = r.top() + 22.0;
        heading(ui, pos2(r.left() + MARGIN, base), "Pay with");
        let options: Vec<(&str, &str)> = PAY_CURRENCIES.iter().map(|(_, l)| (*l, "")).collect();
        let picked = PAY_CURRENCIES
            .iter()
            .position(|(id, _)| *id == self.app.pay_currency);
        let at = pos2(r.left() + MARGIN + 84.0, base);
        if let Some(i) = choose(ui, at, Align::Min, &options, picked, Id::unique("pay-with")) {
            if picked != Some(i) {
                self.app.pay_currency = PAY_CURRENCIES[i].0.to_string();
                self.app.spawn_exchange_query(ctx);
            }
        }
        let (why, cause) = match &self.app.scout_phase {
            ScoutPhase::Failed(cause) => ("poe2scout is unavailable", cause.as_str()),
            _ => ("poe2scout has no data for this item", ""),
        };
        let note = format!(
            "{why}, so these are player offers from the official exchange. They are often \
             stale: the in-game Currency Exchange is more reliable."
        );
        let width = r.width() - 2.0 * MARGIN;
        let at = pos2(r.left() + MARGIN, base + 24.0);
        let text = set_block(ui, at, &note, form(12.0), t.ink, width, 2);
        if !cause.is_empty() {
            let hover = ui.interact(text, Id::unique("scout-cause"), egui::Sense::hover());
            tip(ui, &hover, cause);
        }

        let done = match &self.app.exchange_phase {
            ExchangePhase::Done(ex) => Some(ex),
            _ => None,
        };
        let pay = done.map_or("", |ex| pay_label(&ex.pay_currency));
        let offers: Vec<Offer> =
            done.map_or_default(|ex| ex.cheapest(SHOWN).iter().map(|o| offer(o, pay)).collect());
        let area = Rect::from_min_max(pos2(r.left(), r.top() + PAY_H), r.max);
        table(ui, area, &offers, Some(pay), done.is_some(), asked);
    }

    pub(super) fn exchange_link(&self) -> String {
        let league = percent_encode(&self.app.config.league);
        let base = format!("https://www.pathofexile.com/trade2/exchange/poe2/{league}");
        match (&self.app.scout_phase, &self.app.exchange_phase) {
            (ScoutPhase::NotFound | ScoutPhase::Failed(_), ExchangePhase::Done(ex)) => {
                format!("{base}/{}", ex.id)
            }
            _ => base,
        }
    }
}

fn offer<'a>(o: &'a ExchangeOffer, pay: &'a str) -> Offer<'a> {
    Offer {
        price: Some((o.unit_price, pay)),
        // Bulk-exchange offers only carry a boolean online flag (no AFK state).
        presence: if o.online {
            Presence::Online
        } else {
            Presence::Offline
        },
        seller: &o.account,
        note: o.stock.map(|s| format!("{} in stock", fmt_amount(s))),
        indexed: None,
        whisper: o.whisper.as_deref(),
        character: o.character.as_deref(),
        hideout_token: None,
        item: None,
    }
}

fn fmt_ago(secs: u64) -> String {
    if secs < 60 {
        format!("read {secs} s ago")
    } else {
        format!("read {} min ago", secs / 60)
    }
}

pub(super) fn pay_label(id: &str) -> &str {
    PAY_CURRENCIES
        .iter()
        .find(|(i, _)| *i == id)
        .map_or("exalted", |(_, l)| *l)
}
