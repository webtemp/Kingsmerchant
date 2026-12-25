//! The pricing view for stackables (currency/runes/fragments/…), priced from
//! poe2scout with the official bulk exchange kept only as a fallback.

use egui::{pos2, vec2, Align, Layout, Rect, Ui, UiBuilder};
use egui_phosphor::regular as ph;
use trade_api::{ExchangeOffer, ScoutPrice};

use super::Screens;
use crate::looks::common::links::{exchange_page_url, exchange_url};
use crate::model::{epoch_secs, fmt_amount, ExchangePhase, Phase, ScoutPhase};
use crate::{CopyStatus, SHOWN};

use super::kit::{
    self, button, centred_y, line, medium, para, regular, right_aligned, select, Look,
};
use super::listings::{self, RowData, ROW_H};
use super::market::{self, Axis, Hero, Mark, Notice, Strip, AXIS_H, HERO_H, PAD};
use super::theme::{accent_gold, online_dot, Tone, BAD, WARN};
use super::{whole_secs, Outcome};

const PAY_CURRENCIES: &[(&str, &str)] = &[
    ("exalted", "Exalted"),
    ("divine", "Divine"),
    ("chaos", "Chaos"),
];

impl Screens<'_> {
    pub(super) fn exchange_content(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        top: f32,
        out: &mut Outcome,
    ) -> f32 {
        let area = Rect::from_min_max(
            pos2(rect.left() + PAD, top),
            pos2(rect.right() - PAD, rect.bottom()),
        );
        if let Phase::Failed(error) = &self.app.phase {
            return Self::trouble(ui, area, "Couldn't get a price", error, out);
        }
        match &self.app.scout_phase {
            ScoutPhase::Idle | ScoutPhase::Loading => {
                market::skeleton(ui, area.left(), area.right(), top, top + 116.0, 2);
                top + 196.0
            }
            ScoutPhase::Done(price) => self.scout_price(ui, area, price, out),
            ScoutPhase::NotFound => self.exchange_offers(ui, rect, area, None, out),
            ScoutPhase::Failed(cause) => {
                let cause = cause.clone();
                self.exchange_offers(ui, rect, area, Some(&cause), out)
            }
        }
    }

    fn trouble(ui: &mut Ui, area: Rect, title: &str, error: &str, out: &mut Outcome) -> f32 {
        let trouble = Notice {
            glyph: ph::CLOUD_SLASH,
            color: BAD,
            title,
            body: &super::capitalised(error),
            action: Some((ph::ARROW_CLOCKWISE, "Try again")),
        };
        let at = area.min + vec2(0.0, 8.0);
        let (retry, bottom) = market::notice(ui, at, area.width(), &trouble);
        out.search |= retry;
        bottom + 18.0
    }

    fn scout_price(&self, ui: &mut Ui, area: Rect, price: &ScoutPrice, out: &mut Outcome) -> f32 {
        let tone = Tone::of(ui);
        let hero = Hero {
            number: &fmt_amount(price.exalted),
            over: "economy price",
            unit: "exalted",
            color: accent_gold(),
        };
        let after = market::hero(ui, area.min, area.width(), &hero);
        if let Some(divine) = price.divine {
            let color = market::currency_color("divine", tone);
            let room = area.right() - after - 16.0;
            let worth = line(
                ui,
                format!("{} divine", fmt_amount(divine)),
                medium(15.0),
                color,
                room,
            );
            let y = area.top() + 42.0;
            right_aligned(ui.painter(), area.right(), y, worth);
        }
        let mut y = area.top() + HERO_H + 10.0;
        if price.history.len() > 1 {
            let chart = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), 64.0));
            let prices: Vec<f64> = price.history.iter().map(|h| h.1).collect();
            market::sparkline(ui, chart, &prices);
            y = chart.bottom() + 12.0;
        }

        let mut facts: Vec<(&str, String)> = Vec::new();
        if let (Some(lo), Some(hi)) = (price.low, price.high) {
            if hi > lo {
                let range = format!("{} – {} exalted", fmt_amount(lo), fmt_amount(hi));
                facts.push(("Recent range", range));
            }
        }
        if let Some(volume) = price.volume {
            facts.push(("Recently listed", format!("about {}", fmt_amount(volume))));
        }
        if let Some(rate) = price.divine_price {
            facts.push(("1 divine", format!("{} exalted", fmt_amount(rate))));
        }
        if let Some(as_of) = &price.as_of {
            facts.push(("Latest sample", sample_date(as_of)));
        }
        for (name, value) in facts {
            let name = line(ui, name, regular(13.0), tone.ink3, 150.0);
            centred_y(ui.painter(), area.left(), y + 11.0, name);
            let value = line(ui, value, medium(13.0), tone.ink2, area.width() - 150.0);
            right_aligned(ui.painter(), area.right(), y + 11.0, value);
            y += 22.0;
        }

        y += 10.0;
        kit::hairline(ui, area.x_range().into(), y);
        let ago = self
            .app
            .last_query_at
            .map(|t| format!(", {}", fmt_ago(t.elapsed().as_secs())))
            .unwrap_or_default();
        let from = line(
            ui,
            format!("poe2scout{ago}"),
            regular(12.5),
            tone.ink3,
            200.0,
        );
        centred_y(ui.painter(), area.left(), y + 25.0, from);
        let slot = Rect::from_min_size(
            pos2(area.left(), y + 10.0),
            vec2(area.width() + 8.0, kit::CONTROL_H),
        );
        let mut foot = ui.new_child(
            UiBuilder::new()
                .max_rect(slot)
                .layout(Layout::right_to_left(Align::Center)),
        );
        let open = button(&mut foot, ph::ARROW_SQUARE_OUT, "Trade site", Look::Plain);
        if kit::tip(open, "Open this league's currency exchange").clicked() {
            out.open = Some(exchange_page_url(&self.app.config.league));
        }
        y + 50.0
    }

    fn exchange_offers(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        area: Rect,
        cause: Option<&str>,
        out: &mut Outcome,
    ) -> f32 {
        let tone = Tone::of(ui);
        let ctx = ui.ctx().clone();
        let paying = Rect::from_min_size(pos2(area.right() - 200.0, area.top()), vec2(210.0, 26.0));
        let mut paying = ui.new_child(
            UiBuilder::new()
                .max_rect(paying)
                .layout(Layout::right_to_left(Align::Center))
                .id_salt("paying"),
        );
        let current = PAY_CURRENCIES
            .iter()
            .position(|(id, _)| *id == self.app.pay_currency)
            .unwrap_or(0);
        let options: Vec<_> = PAY_CURRENCIES.iter().map(|(_, l)| (*l, "")).collect();
        let picked = select(&mut paying, "pay-currency", current, &options, None);
        let label = line(ui, "Pay with", regular(13.0), tone.ink3, 80.0);
        right_aligned(
            ui.painter(),
            paying.min_rect().left() - 2.0,
            paying.max_rect().center().y,
            label,
        );
        if let Some(i) = picked.filter(|i| *i != current) {
            self.app.pay_currency = PAY_CURRENCIES[i].0.to_string();
            self.app.spawn_exchange_query(&ctx);
        }

        let why = match cause {
            None => "poe2scout doesn't track this item, so these are player offers.",
            Some(_) => "poe2scout is unavailable, so these are player offers.",
        };
        let caution =
            format!("{why} They are often stale; the in-game Currency Exchange is more reliable.");
        let mut y;
        match &self.app.exchange_phase {
            ExchangePhase::Idle | ExchangePhase::Loading => {
                let rows_top = area.top() + HERO_H + AXIS_H + 10.0;
                market::skeleton(ui, area.left(), area.right(), area.top(), rows_top, 3);
                y = rows_top + 3.0 * ROW_H;
            }
            ExchangePhase::Failed(error) => {
                let at = area.with_min_y(area.top() + 30.0);
                y = Self::trouble(ui, at, "The exchange didn't answer", error, out);
            }
            ExchangePhase::Done(ex) => {
                let pay = pay_label(&ex.pay_currency);
                let unit = pay.to_lowercase();
                if let Some(median) = ex.median_unit_price() {
                    let hero = Hero {
                        number: &fmt_amount(median),
                        over: "median, each",
                        unit: &unit,
                        color: accent_gold(),
                    };
                    market::hero(ui, area.min, area.width(), &hero);
                    let marks: Vec<Mark> = ex
                        .cheapest(SHOWN)
                        .iter()
                        .map(|o| Mark {
                            amount: o.unit_price,
                            currency: unit.clone(),
                        })
                        .collect();
                    let axis = Axis {
                        marks: &marks,
                        currency: &unit,
                        median: Some(median),
                        estimate: None,
                        estimate_loading: false,
                    };
                    let top = area.top() + HERO_H;
                    let layout = axis.layout(Rect::from_min_max(
                        pos2(area.left(), top),
                        pos2(area.right(), top + AXIS_H),
                    ));
                    let canvas = ui.painter().add(egui::Shape::Noop);
                    axis.labels(ui, &layout);
                    let pointed = layout.dot_under_pointer(ui);
                    let rows = exchange_rows(ex.cheapest(SHOWN), &unit);
                    let rows_top = top + AXIS_H + 10.0;
                    let picked =
                        listings::rows(ui, rows_top, rect.x_range(), &rows, &unit, pointed);
                    let hot = picked.hovered.or(pointed);
                    ui.painter()
                        .set(canvas, egui::Shape::Vec(axis.paint(ui, &layout, hot)));
                    out.copied = picked.copied.or(out.copied.take());
                    y = rows_top + rows.len() as f32 * ROW_H;
                } else {
                    let empty = Notice {
                        glyph: ph::BINOCULARS,
                        color: tone.ink3,
                        title: &format!("Nobody sells it for {unit}"),
                        body: "Try another pay currency.",
                        action: None,
                    };
                    let at = area.min + vec2(0.0, 28.0);
                    y = market::notice(ui, at, area.width(), &empty).1;
                }
            }
        }

        y += 12.0;
        let caution = para(ui, caution, regular(12.5), tone.ink3, area.width());
        let caution_h = caution.size().y;
        ui.painter()
            .galley(pos2(area.left(), y), caution, tone.ink3);
        if let Some(cause) = cause {
            let slot = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), caution_h));
            let resp = ui.interact(slot, ui.id().with("scout-cause"), egui::Sense::hover());
            kit::tip(resp, cause);
        }
        y += caution_h + 12.0;
        self.exchange_foot(ui, area, y, out)
    }

    fn exchange_foot(&self, ui: &mut Ui, area: Rect, y: f32, out: &mut Outcome) -> f32 {
        let tone = Tone::of(ui);
        kit::hairline(ui, area.x_range().into(), y);
        let link = Rect::from_min_size(
            pos2(area.right() - 172.0, y + 8.0),
            vec2(180.0, kit::CONTROL_H),
        );
        let mut foot = ui.new_child(
            UiBuilder::new()
                .max_rect(link)
                .layout(Layout::right_to_left(Align::Center))
                .id_salt("exchange-foot"),
        );
        let open = button(
            &mut foot,
            ph::ARROW_SQUARE_OUT,
            "Exchange page",
            Look::Plain,
        );
        if kit::tip(open, "Open the currency exchange in your browser").clicked() {
            out.open = Some(match &self.app.exchange_phase {
                ExchangePhase::Done(ex) => exchange_url(&self.app.config.league, &ex.id),
                _ => exchange_page_url(&self.app.config.league),
            });
        }
        let text;
        let strip = match (
            &self.app.copy_status,
            self.app.client.retry_in(),
            &self.app.exchange_phase,
        ) {
            (Some(CopyStatus::Sent(what)), ..) => {
                text = format!("Sent {what} to POE2");
                (ph::CHECK_CIRCLE, online_dot(), tone.ink)
            }
            (Some(CopyStatus::Failed(error)), ..) => {
                text = error.clone();
                (ph::WARNING, BAD, BAD)
            }
            (None, Some(wait), _) => {
                text = format!("Rate limited, {} s to go", whole_secs(wait));
                (market::WAITING, WARN, tone.ink2)
            }
            (None, None, ExchangePhase::Done(ex)) => {
                text = match ex.offers.len() {
                    0 => String::new(),
                    1 => "1 offer".to_string(),
                    n if n > SHOWN => format!("Cheapest {SHOWN} of {n} offers"),
                    n => format!("{n} offers"),
                };
                ("", tone.ink3, tone.ink3)
            }
            _ => {
                text = String::new();
                ("", tone.ink3, tone.ink3)
            }
        };
        let slot = Rect::from_min_max(
            pos2(area.left(), y + 8.0),
            pos2(foot.min_rect().left() - 8.0, y + 8.0 + kit::CONTROL_H),
        );
        let strip = Strip {
            glyph: strip.0,
            color: strip.1,
            ink: strip.2,
            text: &text,
            action: None,
        };
        market::strip(ui, slot, &strip);
        y + 48.0
    }
}

fn sample_date(as_of: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let date = as_of.split('T').next().unwrap_or(as_of);
    let parts: Vec<&str> = date.split('-').collect();
    let month = parts
        .get(1)
        .and_then(|m| m.parse::<usize>().ok())
        .and_then(|m| MONTHS.get(m.wrapping_sub(1)));
    match (epoch_secs(as_of), month, &parts[..]) {
        (Some(_), Some(month), [_, _, day]) => format!("{month} {}", day.trim_start_matches('0')),
        _ => as_of.to_string(),
    }
}

fn fmt_ago(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s ago")
    } else {
        format!("{}m ago", secs / 60)
    }
}

fn pay_label(id: &str) -> &str {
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
                .map(|s| format!("{} in stock", fmt_amount(s)))
                .unwrap_or_default(),
            whisper: o.whisper.clone(),
            character: o.character.clone(),
            hideout_token: None,
            states: Vec::new(),
        })
        .collect()
}
