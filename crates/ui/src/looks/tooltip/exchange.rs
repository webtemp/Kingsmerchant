use egui::{vec2, Align, Sense, Ui};
use egui_phosphor::regular as ph;
use trade_api::{ExchangeOffer, ScoutPrice};

use super::Screens;
use crate::looks::common::links::{exchange_page_url, exchange_url};
use crate::model::{fmt_amount, ExchangePhase, Phase, ScoutPhase};
use crate::SHOWN;

use super::kit::{no_hints, notice, row_at, segments, ROW};
use super::listings::{ledger, ledger_skeleton, LedgerActions, RowData};
use super::paint::{body, text};
use super::theme::{ink, muted, WARN};

const PAY_CURRENCIES: &[(&str, &str)] = &[
    ("exalted", "Exalted"),
    ("divine", "Divine"),
    ("chaos", "Chaos"),
];

impl Screens<'_> {
    pub(super) fn exchange_content(&mut self, ui: &mut Ui, ctx: &egui::Context) -> LedgerActions {
        if matches!(self.app.phase, Phase::Failed(_)) {
            return LedgerActions::default();
        }
        let warning = match &self.app.scout_phase {
            ScoutPhase::Idle | ScoutPhase::Loading => {
                scout_rows(
                    ui,
                    &[
                        ("", String::new()),
                        ("", String::new()),
                        ("", String::new()),
                    ],
                );
                return LedgerActions::default();
            }
            ScoutPhase::Done(price) => {
                self.scout_numbers(ui, price);
                return LedgerActions::default();
            }
            ScoutPhase::NotFound => (
                "poe2scout has no economy data for this item, so these are offers from the \
                 official exchange. They are often stale: the in-game Currency Exchange is \
                 more reliable.",
                None,
            ),
            ScoutPhase::Failed(cause) => (
                "poe2scout is unavailable, so these are offers from the official exchange. \
                 They are often stale: the in-game Currency Exchange is more reliable.",
                Some(cause.clone()),
            ),
        };
        ui.add_space(8.0);
        let shown = notice(ui, ph::WARNING, warning.0, WARN);
        if let Some(cause) = &warning.1 {
            super::kit::tip(ui, &shown, cause);
        }
        self.exchange_offers(ui, ctx)
    }

    fn scout_numbers(&self, ui: &mut Ui, price: &ScoutPrice) {
        let mut rows = Vec::new();
        if let Some(rate) = price.divine_price {
            rows.push((
                "One divine is worth",
                format!("{} exalted", fmt_amount(rate)),
            ));
        }
        if let Some(volume) = price.volume {
            rows.push(("Listed lately", format!("about {}", fmt_amount(volume))));
        }
        let mut source = "poe2scout".to_string();
        if let Some(secs) = self.app.last_query_at.map(|t| t.elapsed().as_secs()) {
            source = format!("{source}, asked {}", fmt_ago(secs));
        }
        rows.push(("Source", source));
        if let Some(as_of) = &price.as_of {
            rows.push(("Latest sample", day_of(as_of).to_string()));
        }
        scout_rows(ui, &rows);
    }

    fn exchange_offers(&mut self, ui: &mut Ui, ctx: &egui::Context) -> LedgerActions {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(80.0, 32.0), Sense::hover());
            let at = row_at(rect, 0.0);
            text(
                ui.painter(),
                at,
                Align::Min,
                "Paying with",
                body(15.0),
                ink(),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let options: Vec<_> = PAY_CURRENCIES
                    .iter()
                    .map(|(id, label)| ((*id).to_string(), *label))
                    .collect();
                if segments(ui, "pay", &options, &mut self.app.pay_currency, no_hints) {
                    self.app.spawn_exchange_query(ctx);
                }
            });
        });
        match &self.app.exchange_phase {
            ExchangePhase::Loading => {
                self.ledger_header(ui, "Asking the exchange");
                ledger_skeleton(ui);
                LedgerActions::default()
            }
            ExchangePhase::Idle | ExchangePhase::Failed(_) => LedgerActions::default(),
            ExchangePhase::Done(ex) => {
                let offers = ex.cheapest(SHOWN);
                if offers.is_empty() {
                    return LedgerActions::default();
                }
                let words = if offers.len() == ex.offers.len() {
                    format!("All {} offers", offers.len())
                } else {
                    format!("Cheapest {} of {}", offers.len(), ex.offers.len())
                };
                if self.ledger_header(ui, &words) {
                    self.app.settings_requested = true;
                }
                ledger(ui, &exchange_rows(offers, &ex.pay_currency))
            }
        }
    }

    pub(super) fn offers_listed(&self) -> bool {
        matches!(
            self.app.scout_phase,
            ScoutPhase::NotFound | ScoutPhase::Failed(_)
        ) && match &self.app.exchange_phase {
            ExchangePhase::Loading => true,
            ExchangePhase::Done(ex) => !ex.offers.is_empty(),
            ExchangePhase::Idle | ExchangePhase::Failed(_) => false,
        }
    }

    pub(super) fn exchange_link(&self) -> String {
        match &self.app.exchange_phase {
            ExchangePhase::Done(ex) if !matches!(self.app.scout_phase, ScoutPhase::Done(_)) => {
                exchange_url(&self.app.config.league, &ex.id)
            }
            _ => exchange_page_url(&self.app.config.league),
        }
    }
}

fn scout_rows(ui: &mut Ui, rows: &[(&str, String)]) {
    ui.add_space(6.0);
    for (name, value) in rows {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let at = row_at(rect, 0.0);
        text(ui.painter(), at, Align::Min, name, body(15.0), muted());
        let at = row_at(rect, rect.width());
        text(ui.painter(), at, Align::Max, value, body(15.0), ink());
    }
}

fn day_of(stamp: &str) -> &str {
    stamp.split('T').next().unwrap_or(stamp)
}

fn fmt_ago(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s ago")
    } else {
        format!("{}m ago", secs / 60)
    }
}

fn exchange_rows<'a>(offers: &'a [ExchangeOffer], pay: &'a str) -> Vec<RowData<'a>> {
    offers
        .iter()
        .map(|o| RowData {
            key: &o.account,
            amount: Some(o.unit_price),
            currency: pay,
            // Bulk-exchange offers only carry a boolean online flag (no AFK state).
            presence: if o.online {
                trade_api::Presence::Online
            } else {
                trade_api::Presence::Offline
            },
            seller: &o.account,
            aside: o
                .stock
                .map(|s| format!("{} in stock", fmt_amount(s)))
                .unwrap_or_default(),
            whisper: o.whisper.as_deref(),
            character: o.character.as_deref(),
            hideout_token: None,
            item: None,
        })
        .collect()
}
