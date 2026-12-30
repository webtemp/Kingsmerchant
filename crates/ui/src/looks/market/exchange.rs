//! The pricing view for stackables (currency/runes/fragments/…), priced from
//! poe2scout with the official bulk exchange kept only as a fallback.

use egui::{pos2, vec2, Align, Align2, Id, Rect, Sense, Ui};
use trade_api::{ExchangeOffer, ScoutPrice};

use super::Screens;
use crate::looks::common::coins::fitting;
use crate::looks::common::links::{exchange_page_url, exchange_url};
use crate::model::{fmt_amount, ExchangePhase, ScoutPhase};
use crate::SHOWN;

use super::kit::{
    button, caps, dropdown, elided, market_bar, plain, prose, put_galley, strip, tip, write,
    Choice, BAD, TAN, VALUE, WARN,
};
use super::listings::{ghost_rows, results_table, RowData};

const PAY_CURRENCIES: &[(&str, &str)] = &[
    ("exalted", "Exalted"),
    ("divine", "Divine"),
    ("chaos", "Chaos"),
];

impl Screens<'_> {
    /// Render the stackable pricing view: poe2scout figures, else the exchange fallback.
    pub(super) fn exchange_content(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        copied: &mut Option<String>,
        open_trade: &mut Option<String>,
    ) {
        ui.add_space(8.0);
        match &self.app.scout_phase {
            ScoutPhase::Idle => {}
            ScoutPhase::Loading => {
                market_bar(
                    ui,
                    "Market Ratio",
                    "asking poe2scout",
                    &self.app.config.league,
                );
            }
            ScoutPhase::Done(price) => self.scout_figures(ui, price, open_trade),
            ScoutPhase::NotFound => {
                self.exchange_fallback(
                    ui,
                    ctx,
                    "poe2scout has no price for this item, so these are official exchange offers.",
                    copied,
                    open_trade,
                );
            }
            ScoutPhase::Failed(cause) => {
                let why = format!(
                    "poe2scout is unavailable ({}), so these are official exchange offers.",
                    cause.lines().next().unwrap_or("no reply")
                );
                self.exchange_fallback(ui, ctx, &why, copied, open_trade);
            }
        }
    }

    fn scout_figures(&self, ui: &mut Ui, price: &ScoutPrice, open_trade: &mut Option<String>) {
        market_bar(ui, "Market Ratio", price.source(), &self.app.config.league);
        let mut facts: Vec<(&str, String)> = Vec::new();
        if let Some(worth) = self.app.stack_worth(price) {
            facts.push(("Your stack", worth));
        }
        if let (Some(lo), Some(hi)) = (price.low, price.high) {
            if hi > lo {
                facts.push((
                    "Overall value",
                    format!("{} \u{2013} {} ex", fmt_amount(lo), fmt_amount(hi)),
                ));
            }
        }
        if let Some(vol) = price.volume {
            facts.push(("Traded lately", format!("~{}", fmt_amount(vol))));
        }
        if let Some(rate) = price.divine_price {
            facts.push(("1 Divine", format!("{} ex", fmt_amount(rate))));
        }
        if let Some(secs) = self.app.last_query_at.map(|t| t.elapsed().as_secs()) {
            facts.push(("Updated", fmt_ago(secs)));
        }
        if let Some(as_of) = &price.as_of {
            facts.push(("Latest sample", sample_time(as_of)));
        }
        if let Some(name) = &price.text {
            facts.push(("Priced as", name.clone()));
        }
        fact_grid(ui, &facts);
        ui.add_space(9.0);
        ui.vertical_centered(|ui| {
            let open = button(ui, "Open on Trade Site", 250.0);
            tip(
                &open,
                "Opens the official currency exchange for this league",
            );
            if open.clicked() {
                *open_trade = Some(exchange_page_url(&self.app.config.league));
            }
        });
    }

    fn exchange_fallback(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        why: &str,
        copied: &mut Option<String>,
        open_trade: &mut Option<String>,
    ) {
        prose(ui, why, WARN, 13.5, Align::Center);
        prose(
            ui,
            "Player prices are often stale. The in-game Currency Exchange is more reliable.",
            WARN,
            13.5,
            Align::Center,
        );
        ui.add_space(7.0);

        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 31.0), Sense::hover());
        let r = r.with_max_y(r.bottom() - 2.0);
        strip(ui.painter(), r, false);
        write(
            ui.painter(),
            pos2(r.left() + 12.0, r.center().y),
            Align2::LEFT_CENTER,
            "Pay with",
            caps(15.0),
            TAN,
        );
        let well = Rect::from_min_size(
            pos2(r.right() - 144.0, r.center().y - 12.0),
            vec2(140.0, 24.0),
        );
        let choices: Vec<Choice<String>> = PAY_CURRENCIES
            .iter()
            .map(|(id, label)| Choice {
                value: (*id).to_string(),
                label,
                help: "",
            })
            .collect();
        let shown = pay_label(&self.app.pay_currency);
        let id = Id::unique("pay-currency");
        if let Some(pay) = dropdown(ui, well, id, &self.app.pay_currency, shown, &choices) {
            self.app.pay_currency = pay;
            self.app.spawn_exchange_query(ctx);
        }
        ui.add_space(5.0);

        match &self.app.exchange_phase {
            ExchangePhase::Idle => {}
            ExchangePhase::Loading => {
                ghost_rows(ui, "Checking the exchange", &self.app.config.league);
            }
            ExchangePhase::Failed(e) => {
                market_bar(ui, "Offers", "", &self.app.config.league);
                ui.add_space(12.0);
                prose(ui, e, BAD, 14.5, Align::Center);
                ui.add_space(6.0);
            }
            ExchangePhase::Done(ex) => {
                let pay = pay_label(&ex.pay_currency);
                let rows = exchange_rows(ex.cheapest(SHOWN), &ex.pay_currency);
                let note = format!("cheapest {} of {}", rows.len(), ex.offers.len());
                market_bar(ui, "Offers", &note, &self.app.config.league);
                if rows.is_empty() {
                    ui.add_space(12.0);
                    prose(
                        ui,
                        &format!("No {pay} offers. Try a different pay currency."),
                        VALUE,
                        14.5,
                        Align::Center,
                    );
                    ui.add_space(6.0);
                }
                results_table(ui, &rows, copied, &mut None);
                self.anonymous_results_banner(ui);
                ui.add_space(9.0);
                ui.vertical_centered(|ui| {
                    let open = button(ui, "Open Exchange Page", 250.0);
                    tip(
                        &open,
                        "Opens these offers on the official exchange in your browser",
                    );
                    if open.clicked() {
                        *open_trade = Some(exchange_url(&self.app.config.league, &ex.id));
                    }
                });
            }
        }
    }
}

fn fact_grid(ui: &mut Ui, facts: &[(&str, String)]) {
    let gap = 6.0;
    let height = 29.0;
    let rows = facts.len().div_ceil(2) as f32;
    let (area, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), rows * height), Sense::hover());
    let width = (area.width() - gap) * 0.5;
    let p = ui.painter();
    for (i, (label, value)) in facts.iter().enumerate() {
        let at = vec2((i % 2) as f32 * (width + gap), (i / 2) as f32 * height);
        let r = Rect::from_min_size(area.min + at, vec2(width, height - 1.0));
        strip(p, r, false);
        let used = write(
            p,
            pos2(r.left() + 12.0, r.center().y),
            Align2::LEFT_CENTER,
            label,
            caps(15.0),
            TAN,
        );
        let room = r.right() - used.right() - 24.0;
        let size = fitting(p, value, 14.5, room, plain);
        let shown = elided(p, value, plain(size), VALUE, room);
        put_galley(
            p,
            pos2(r.right() - 11.0, r.center().y),
            Align2::RIGHT_CENTER,
            shown,
        );
    }
}

fn sample_time(as_of: &str) -> String {
    as_of
        .get(..16)
        .filter(|s| s.as_bytes()[10] == b'T')
        .map_or_else(|| as_of.to_string(), |s| s.replace('T', " "))
}

fn fmt_ago(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s ago")
    } else {
        format!("{}m ago", secs / 60)
    }
}

pub(super) fn pay_label(id: &str) -> &'static str {
    PAY_CURRENCIES
        .iter()
        .find(|(i, _)| *i == id)
        .map_or("Exalted", |(_, l)| *l)
}

fn exchange_rows(offers: &[ExchangeOffer], pay: &str) -> Vec<RowData> {
    offers
        .iter()
        .map(|o| RowData {
            amount: fmt_amount(o.unit_price),
            currency: pay.to_string(),
            // Bulk-exchange offers only carry a boolean online flag (no AFK state).
            presence: if o.online {
                trade_api::Presence::Online
            } else {
                trade_api::Presence::Offline
            },
            seller: o.account.clone(),
            note: o
                .stock
                .map_or_default(|s| format!("stock {}", fmt_amount(s))),
            age: String::new(),
            whisper: o.whisper.clone(),
            character: o.character.clone(),
            hideout_token: None,
            item: None,
            states: Vec::new(),
        })
        .collect()
}
