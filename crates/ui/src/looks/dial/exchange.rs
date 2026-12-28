use egui::{pos2, vec2, Align2, Rect, Sense, Shape, Stroke, Ui};
use egui_phosphor::regular as ph;
use trade_api::{ExchangeCheck, Presence, ScoutPrice};

use super::Screens;
use crate::looks::common::links::{exchange_page_url, exchange_url};
use crate::model::{ExchangePhase, Phase, ScoutPhase};
use crate::SHOWN;

use super::figures::{figure, fmt_count, round_to};
use super::gauge::{Scale, Side};
use super::kit::{block, bold, fit, line, mix, put, regular, tip, word_key};
use super::listings::{Market, Offer};
use super::theme::{ink, BAD, WARN};
use super::{message, say, settle, Outcome, Page, Plan};

const PAY_CURRENCIES: &[(&str, &str)] = &[
    ("exalted", "Exalted"),
    ("divine", "Divine"),
    ("chaos", "Chaos"),
];

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

impl Screens<'_> {
    pub(super) fn exchange_content(
        &mut self,
        ui: &mut Ui,
        plan: &Plan,
        ctx: &egui::Context,
        out: &mut Outcome,
    ) {
        if let Phase::Failed(e) = &self.app.phase {
            plan.dial.paint_flag(ui, "NO READING", BAD);
            message(ui, plan, "Couldn't price this", e);
            self.left_wing(ui, plan, ctx);
            return;
        }
        if self.app.awaiting_copy {
            plan.dial.paint_sweep(ui);
            say(ui, plan, "Reading item", "");
            self.left_wing(ui, plan, ctx);
            return;
        }
        if self.page(ui) == Page::Filters {
            self.left_head(ui, plan);
            self.page_keys(
                ui,
                plan,
                &[
                    (Page::Filters, "Price"),
                    (Page::Item, "Item"),
                    (Page::Text, "Text"),
                ],
            );
        } else {
            self.left_wing(ui, plan, ctx);
        }
        match &self.app.scout_phase {
            ScoutPhase::Idle => say(ui, plan, "Waiting", ""),
            ScoutPhase::Loading => {
                plan.dial.paint_sweep(ui);
                say(ui, plan, "Checking", "poe2scout economy");
            }
            ScoutPhase::Done(price) => {
                let from = self.scout_reading(ui, plan, price) + 10.0;
                let site = format!("Currency exchange {}", ph::ARROW_SQUARE_OUT);
                let url = exchange_page_url(&self.app.config.league);
                let right = site_key(ui, plan, site, url, out) - 6.0;
                self.notices(ui, plan, from, right);
            }
            ScoutPhase::NotFound => {
                let why = "poe2scout has no price for this, so these are player offers from \
                           the trade site.";
                self.exchange_fallback(ui, plan, ctx, why, out);
            }
            ScoutPhase::Failed(cause) => {
                let why = format!(
                    "poe2scout is unavailable, so these are player offers from the trade site. \
                     ({cause})"
                );
                self.exchange_fallback(ui, plan, ctx, &why, out);
            }
        }
    }

    fn left_head(&self, ui: &mut Ui, plan: &Plan) {
        if let Some(item) = &self.app.item {
            super::item_card::item_head(ui, plan, item, self.app.icon_url.as_deref());
        }
    }

    fn scout_reading(&self, ui: &Ui, plan: &Plan, price: &ScoutPrice) -> f32 {
        let ink = ink();
        let dial = &plan.dial;
        let span = price.history.iter().map(|h| h.1);
        let span = span.chain(price.low).chain(price.high);
        let Some(scale) = Scale::around(price.exalted, span).map(Scale::eased) else {
            dial.paint_flag(ui, "NO READING", WARN);
            return plan.right_start(plan.foot_y);
        };
        dial.paint_scale(ui, &scale, Side::Right);
        dial.paint_pointer(ui.painter(), Side::Right);
        dial.paint_words(ui, -78.0, "economy price", regular(13.0), ink.mark);
        dial.paint_figure(ui, -21.0, &figure(price.exalted), 92.0);
        dial.paint_unit(ui, "exalted");
        dial.paint_worth(ui, &self.app.equivalents("exalted", price.exalted));
        if self.page(ui) == Page::Filters {
            trace(ui, plan, &scale, price);
        }
        self.scout_facts(ui, plan, &scale, price)
    }

    fn scout_facts(&self, ui: &Ui, plan: &Plan, scale: &Scale, price: &ScoutPrice) -> f32 {
        let ink = ink();
        let mut rows: Vec<(Option<f64>, String, String)> = Vec::new();
        let ranged = price.low.zip(price.high).filter(|(lo, hi)| hi > lo);
        if let Some((_, hi)) = ranged {
            rows.push((Some(hi), format!("{} ex", figure(hi)), "recent high".into()));
        }
        let stack = self.app.item.as_ref().and_then(|i| i.stack_size);
        if let Some(stack) = stack.filter(|s| s.count > 1) {
            let worth = price.exalted * f64::from(stack.count);
            let mut value = format!("{} ex", fmt_count(round_to(worth, 1)));
            if let Some(rate) = price.divine_price.filter(|r| worth >= *r) {
                value = format!("{} div", fmt_count(round_to(worth / rate, 2)));
            }
            let what = format!("your stack of {}", fmt_count(f64::from(stack.count)));
            rows.push((None, value, what));
        }
        if let Some(rate) = price.divine_price {
            if price.exalted > 0.0 && price.exalted < rate {
                let n = fmt_count((rate / price.exalted).round());
                rows.push((None, n, "of these for 1 divine".into()));
            }
            rows.push((
                None,
                format!("{} ex", fmt_count(rate)),
                "for 1 divine".into(),
            ));
        }
        if let Some(volume) = price.volume {
            rows.push((None, fmt_count(volume), "listed recently".into()));
        }
        if let Some((lo, _)) = ranged {
            rows.push((Some(lo), format!("{} ex", figure(lo)), "recent low".into()));
        }
        let step = 30.0;
        let mut y = plan.dial.c.y - step * (rows.len() as f32 - 1.0) / 2.0;
        for (at, value, what) in rows {
            let x = plan.right_start(y);
            if let Some(v) = at {
                let angle = scale.angle(v);
                plan.dial
                    .paint_mark(ui.painter(), Side::Right, angle, false);
                let from = plan.dial.at(Side::Right, angle, plan.dial.r + 1.0);
                ui.painter().line_segment(
                    [from, pos2(x + 3.0, y)],
                    Stroke::new(1.0_f32, mix(ink.face, ink.mark, 0.38)),
                );
            }
            let value = line(ui, value, bold(15.0), ink.mark);
            put(ui.painter(), Align2::LEFT_CENTER, pos2(x + 9.0, y), value);
            let what = line(ui, what, regular(13.5), ink.dim);
            put(ui.painter(), Align2::LEFT_CENTER, pos2(x + 96.0, y), what);
            y += step;
        }
        let mut source = "via poe2scout".to_string();
        if let Some(secs) = self.app.last_query_at.map(|t| t.elapsed().as_secs()) {
            source = match secs {
                ..60 => format!("{source}, just now"),
                _ => format!("{source}, {}m ago", secs / 60),
            };
        }
        let at = pos2(plan.right_start(plan.foot_y) + 4.0, plan.foot_y);
        let source = line(ui, source, regular(12.5), ink.dim);
        let rect = put(ui.painter(), Align2::LEFT_CENTER, at, source);
        if let Some(stamp) = &price.as_of {
            let resp = ui.interact(rect, egui::Id::unique("as-of"), Sense::hover());
            tip(ui, &resp, format!("Latest sample: {}", day(stamp)));
        }
        rect.right()
    }

    fn exchange_fallback(
        &mut self,
        ui: &mut Ui,
        plan: &Plan,
        ctx: &egui::Context,
        why: &str,
        out: &mut Outcome,
    ) {
        if self.page(ui) == Page::Filters {
            self.pay_page(ui, plan, ctx, why);
        }
        let pay = pay_label(&self.app.pay_currency);
        let limited = self.app.client.retry_in().is_some();
        match &self.app.exchange_phase {
            ExchangePhase::Idle => say(ui, plan, "Waiting", "for the exchange"),
            ExchangePhase::Loading | ExchangePhase::Failed(_) if limited => {
                self.countdown(ui, plan);
            }
            ExchangePhase::Loading => {
                plan.dial.paint_sweep(ui);
                say(ui, plan, "Checking", "player offers");
            }
            ExchangePhase::Failed(e) => {
                plan.dial.paint_flag(ui, "NO READING", BAD);
                message(ui, plan, "The exchange search failed", e);
            }
            ExchangePhase::Done(ex) => {
                let offers = exchange_offers(ex);
                let scale = ex.median_unit_price().and_then(|m| {
                    Scale::around(m, ex.offers.iter().take(SHOWN).map(|o| o.unit_price))
                });
                if let (Some(m), Some(scale)) = (ex.median_unit_price(), scale) {
                    let ink = ink();
                    let market = Market {
                        offers: &offers,
                        unit: &ex.pay_currency,
                        scale: Some(scale),
                        open: settle(ui, self.app.exchange_gen, true),
                        first: true,
                    };
                    market.show(ui, plan, &mut out.pressed);
                    let dial = &plan.dial;
                    dial.paint_scale(ui, &scale, Side::Right);
                    dial.paint_pointer(ui.painter(), Side::Right);
                    let small = regular(13.0);
                    let words = match ex.median_count() {
                        1 => "the only offer".to_string(),
                        n => {
                            let lead = "median of the";
                            dial.paint_words(ui, -99.0, lead, small.clone(), ink.mark);
                            format!("first {n} offers")
                        }
                    };
                    dial.paint_words(ui, -78.0, &words, small.clone(), ink.mark);
                    dial.paint_figure(ui, -21.0, &figure(m), 92.0);
                    dial.paint_unit(ui, &ex.pay_currency);
                    dial.paint_worth(ui, &self.app.equivalents(&ex.pay_currency, m));
                    dial.paint_words(ui, 84.0, "each", small, ink.dim);
                } else {
                    plan.dial.paint_flag(ui, "NO OFFERS", WARN);
                    let title = format!("Nobody sells this for {}", pay.to_lowercase());
                    message(ui, plan, &title, "Try paying with another currency.");
                }
                let site = format!("Exchange page {}", ph::ARROW_SQUARE_OUT);
                let url = exchange_url(&self.app.config.league, &ex.id);
                site_key(ui, plan, site, url, out);
            }
        }
        let from = plan.right_start(plan.foot_y) + 4.0;
        self.notices(ui, plan, from, plan.right_edge - 130.0);
    }

    fn pay_page(&mut self, ui: &Ui, plan: &Plan, ctx: &egui::Context, why: &str) {
        let ink = ink();
        let width = plan.left_reach(plan.dial.c.y) - plan.left_edge - 4.0;
        let mut y = plan.rows_top + 10.0;
        let label = line(ui, "Pay with", bold(13.5), ink.mark);
        let label = put(
            ui.painter(),
            Align2::LEFT_CENTER,
            pos2(plan.left_edge, y + 4.0),
            label,
        );
        let mut x = label.right() + 10.0;
        let mut chosen = None;
        for (id, word) in PAY_CURRENCIES {
            let on = self.app.pay_currency == *id;
            let at = pos2(x, y + 4.0);
            let key = word_key(ui, Align2::LEFT_CENTER, at, *word, ("pay", *id), on);
            if key.clicked() && !on {
                chosen = Some((*id).to_string());
            }
            x = key.rect.right() + 2.0;
        }
        y += 34.0;
        let stale = "These prices are often stale. For currency, the in-game Currency Exchange \
                     is more reliable.";
        for (text, color) in [(stale, WARN), (why, ink.dim)] {
            let words = block(ui, text, regular(13.5), color, (width, 5));
            let at = pos2(plan.left_edge, y);
            y = put(ui.painter(), Align2::LEFT_TOP, at, words).bottom() + 12.0;
        }
        if let Some(pay) = chosen {
            self.app.pay_currency = pay;
            self.app.spawn_exchange_query(ctx);
        }
    }
}

fn trace(ui: &Ui, plan: &Plan, scale: &Scale, price: &ScoutPrice) {
    let ink = ink();
    let p = ui.painter();
    let dial = &plan.dial;
    let level = |v: f64| dial.at(Side::Left, scale.angle(v), dial.r).y;
    if price.history.len() < 2 {
        let words = "poe2scout has no price history for this yet.";
        let width = plan.left_reach(dial.c.y) - plan.left_edge;
        let words = fit(ui, words, regular(13.5), ink.dim, width);
        put(
            p,
            Align2::LEFT_CENTER,
            pos2(plan.left_edge, dial.c.y),
            words,
        );
        return;
    }
    let (left, right) = (plan.left_edge + 6.0, plan.left_reach(dial.c.y) - 10.0);
    let last = price.history.len() - 1;
    let points: Vec<egui::Pos2> = price
        .history
        .iter()
        .enumerate()
        .map(|(i, (_, v))| {
            let x = egui::lerp(left..=right, i as f32 / last as f32);
            pos2(x, level(*v))
        })
        .collect();
    let now = dial.at(Side::Left, 0.0, dial.r);
    p.add(Shape::dashed_line(
        &[points[last], now],
        Stroke::new(1.5_f32, ink.accent),
        3.0,
        3.0,
    ));
    for (i, at) in points.iter().enumerate() {
        let grid = Stroke::new(1.0_f32, ink.faint);
        p.vline(at.x, plan.rows_top + 12.0..=plan.rows_top + 214.0, grid);
        if i == 0 || i == last || (last > 3 && i == last / 2) {
            let anchor = match i {
                0 => Align2::LEFT_CENTER,
                i if i == last => Align2::RIGHT_CENTER,
                _ => Align2::CENTER_CENTER,
            };
            let stamp = line(ui, day(&price.history[i].0), regular(12.0), ink.dim);
            let nudge = match i {
                0 => -6.0,
                i if i == last => 6.0,
                _ => 0.0,
            };
            put(p, anchor, pos2(at.x + nudge, plan.rows_top + 226.0), stamp);
        }
    }
    p.add(Shape::line(
        points.clone(),
        Stroke::new(2.5_f32, ink.accent),
    ));
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let area = Rect::from_x_y_ranges(left - 14.0..=right + 14.0, plan.left_rows().y_range());
    let near = pointer.filter(|q| area.contains(*q)).map(|q| {
        let gap = |i: &usize| (points[*i].x - q.x).abs();
        (0..=last)
            .min_by(|a, b| gap(a).total_cmp(&gap(b)))
            .unwrap_or(last)
    });
    for (i, at) in points.iter().enumerate() {
        let r = if near == Some(i) { 5.0 } else { 3.5 };
        p.circle(*at, r, ink.face, Stroke::new(2.0_f32, ink.accent));
    }
    let named: Vec<usize> = match near {
        Some(i) => vec![i],
        None => ends(&price.history),
    };
    for i in named {
        let (stamp, v) = &price.history[i];
        let mut words = figure(*v);
        if near.is_some() {
            words = format!("{words} ex, {}", day(stamp));
        }
        let words = line(ui, words, bold(13.0), ink.mark);
        let half = words.size().x / 2.0;
        let x = points[i].x.clamp(left + half - 6.0, right - half + 8.0);
        let back =
            Rect::from_center_size(pos2(x, points[i].y - 15.0), words.size() + vec2(6.0, 0.0));
        p.rect_filled(back, 3.0, ink.face);
        put(p, Align2::CENTER_CENTER, back.center(), words);
    }
}

fn ends(history: &[(String, f64)]) -> Vec<usize> {
    let by = |a: &usize, b: &usize| history[*a].1.total_cmp(&history[*b].1);
    let (lo, hi) = ((0..history.len()).min_by(by), (0..history.len()).max_by(by));
    let mut out: Vec<usize> = lo.into_iter().chain(hi).collect();
    out.dedup();
    out
}

fn site_key(ui: &Ui, plan: &Plan, words: String, url: String, out: &mut Outcome) -> f32 {
    let at = pos2(plan.right_edge + 3.0, plan.foot_y);
    let key = word_key(ui, Align2::RIGHT_CENTER, at, words, "exchange-site", false);
    tip(
        ui,
        &key,
        "Open the official currency exchange in the browser",
    );
    if key.clicked() {
        out.open_url = Some(url);
    }
    key.rect.left()
}

fn day(stamp: &str) -> String {
    let part = |r: std::ops::Range<usize>| stamp.get(r).and_then(|s| s.parse::<usize>().ok());
    match (part(5..7), part(8..10)) {
        (Some(m @ 1..=12), Some(d)) => format!("{d} {}", MONTHS[m - 1]),
        _ => stamp.to_string(),
    }
}

fn pay_label(id: &str) -> &str {
    PAY_CURRENCIES
        .iter()
        .find(|(i, _)| *i == id)
        .map_or("Exalted", |(_, l)| *l)
}

fn exchange_offers(ex: &ExchangeCheck) -> Vec<Offer> {
    ex.cheapest(SHOWN)
        .iter()
        .map(|o| {
            let stock = o.stock.map(|s| format!("{} in stock", fmt_count(s)));
            Offer {
                price: Some((o.unit_price, ex.pay_currency.clone())),
                // Bulk-exchange offers only carry a boolean online flag (no AFK state).
                presence: if o.online {
                    Presence::Online
                } else {
                    Presence::Offline
                },
                seller: o.account.clone(),
                note: stock.unwrap_or_default(),
                whisper: o.whisper.clone(),
                character: o.character.clone(),
                hideout_token: None,
                states: Vec::new(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_shorten_to_a_day() {
        assert_eq!(day("2026-12-19T00:00:00Z"), "19 Dec");
        assert_eq!(day("soon"), "soon");
    }
}
