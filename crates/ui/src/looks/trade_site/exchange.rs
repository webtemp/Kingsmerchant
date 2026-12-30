use egui::{pos2, vec2, Align, Color32, Rect, Sense, Stroke, Ui, UiBuilder};
use trade_api::{ExchangeOffer, Presence, ScoutPrice};

use super::kit::{
    button_at, cell, cut_right, heading, label_cell, next_row, notice, press, tip, Kind, WARNING,
};
use super::paint::{bordered, caps, fitted, put, text, FINE, WORDS};
use super::results::{fact_row, ghosts, line_row, Acts, Money, Row, FACT};
use super::theme::{accent, box_edge, field, lighter, row, tab_edge, CREAM, HINT, TEXT, WARN};
use super::Screens;
use crate::looks::common::links::{exchange_page_url, exchange_url};
use crate::looks::common::{coins, icons};
use crate::model::{fmt_amount, fmt_figure, ExchangePhase, Phase, ScoutPhase};
use crate::SHOWN;

const PAY: [&str; 3] = ["exalted", "divine", "chaos"];
const MARGIN: f32 = 10.0;
const COIN: f32 = 36.0;
const LINES: f32 = 320.0;

const STALE: &str = "These are offers from the official exchange. They are often stale: \
                     the in-game Currency Exchange is more reliable.";

impl Screens<'_> {
    pub(super) fn exchange_page(&mut self, ui: &mut Ui, ctx: &egui::Context) -> Acts {
        ui.add_space(5.0);
        self.want_and_have(ui, ctx);
        let size = vec2(ui.available_width(), 42.0);
        let (line, _) = ui.allocate_exact_size(size, Sense::hover());
        let spot = Rect::from_center_size(line.center(), vec2(260.0, 29.0));
        let open = button_at(ui, spot, "Open on Trade Site", Kind::Gold, "site");
        tip(
            ui,
            &open,
            "Open the official currency exchange in your browser",
        );
        if open.clicked() {
            self.open_trade_site();
        }
        let warning = match &self.app.scout_phase {
            ScoutPhase::NotFound => Some(("poe2scout does not know this item.", None)),
            ScoutPhase::Failed(cause) => Some(("poe2scout is unavailable.", Some(cause.clone()))),
            _ => None,
        };
        if let Some((words, cause)) = warning {
            let shown = notice(ui, WARNING, &format!("{words} {STALE}"), WARN);
            tip(ui, &shown, cause.as_deref().unwrap_or_default());
        }
        let words = self.exchange_words();
        self.results_bar(ui, &words, None);
        self.price_bar(ui);
        let mut acts = Acts::default();
        if matches!(self.app.phase, Phase::Failed(_)) {
            return acts;
        }
        match (&self.app.scout_phase, &self.app.exchange_phase) {
            (ScoutPhase::Done(price), _) => {
                let margin = egui::Margin {
                    left: MARGIN as i8,
                    right: MARGIN as i8,
                    top: 8,
                    bottom: 6,
                };
                egui::Frame::NONE
                    .inner_margin(margin)
                    .show(ui, |ui| self.economy(ui, price));
            }
            (ScoutPhase::NotFound | ScoutPhase::Failed(_), ExchangePhase::Loading) => {
                ghosts(ui, LINES, "Asking the exchange");
            }
            (ScoutPhase::NotFound | ScoutPhase::Failed(_), ExchangePhase::Done(ex)) => {
                let name = self.currency_name(&ex.pay_currency);
                for (i, offer) in ex.cheapest(SHOWN).iter().enumerate() {
                    let row = offer_row(offer, &ex.pay_currency, &name);
                    line_row(ui, i + 1, &row, &mut acts);
                }
            }
            _ => {}
        }
        acts
    }

    fn exchange_words(&self) -> String {
        match (&self.app.scout_phase, &self.app.exchange_phase) {
            (ScoutPhase::Done(p), _) => format!("Prices from: {}", p.source()),
            (_, ExchangePhase::Done(ex)) => {
                let (shown, all) = (ex.cheapest(SHOWN).len(), ex.offers.len());
                format!("Showing {shown} of {all} offers")
            }
            _ => String::new(),
        }
    }

    fn want_and_have(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let all = ui.available_rect_before_wrap();
        let mid = all.center().x;
        let columns = [
            all.with_min_x(all.left() + MARGIN).with_max_x(mid - 10.0),
            all.with_min_x(mid + 10.0).with_max_x(all.right() - MARGIN),
        ];
        let mut bottom = all.top();
        for (i, column) in columns.into_iter().enumerate() {
            let mut side = ui.new_child(UiBuilder::new().max_rect(column).id_salt(("bulk", i)));
            if i == 0 {
                self.wanted(&mut side);
            } else {
                self.offered(&mut side, ctx);
            }
            bottom = bottom.max(side.min_rect().bottom());
        }
        ui.allocate_space(vec2(all.width(), bottom - all.top()));
    }

    fn wanted(&self, ui: &mut Ui) {
        heading(ui, "Items I Want");
        let item = self.app.item.as_ref();
        let class = item.map_or("Currency", |i| i.item_class.as_str());
        let bar = next_row(ui);
        label_cell(ui, bar, class, CREAM);
        let size = vec2(ui.available_width(), COIN + 6.0);
        let (line, _) = ui.allocate_exact_size(size, Sense::hover());
        let spot = Rect::from_min_size(line.min + vec2(0.0, 3.0), vec2(COIN, COIN));
        bordered(ui.painter(), spot, row(), tab_edge());
        if let Some(icon) = &self.app.icon_url {
            icons::centered(ui, icon, spot.shrink(3.0));
        }
        let name = item.and_then(|i| i.name.as_deref().or(i.base_type.as_deref()));
        let left = spot.right() + 10.0;
        let words = fitted(
            ui.painter(),
            name.unwrap_or("Unknown item"),
            caps,
            15.0,
            11.0,
            TEXT,
            line.right() - left,
        );
        let at = pos2(left, spot.center().y + 5.0);
        put(ui.painter(), at, Align::Min, words);
    }

    fn offered(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        heading(ui, "Items I Have");
        let bar = next_row(ui);
        label_cell(ui, bar, "Currency", CREAM);
        let size = vec2(ui.available_width(), COIN + 6.0);
        let (line, _) = ui.allocate_exact_size(size, Sense::hover());
        let worth = match &self.app.scout_phase {
            ScoutPhase::Done(p) => Some(self.app.sells_for(p)),
            _ => None,
        };
        let each = line.width() / PAY.len() as f32;
        for (i, id) in PAY.into_iter().enumerate() {
            let min = line.min + vec2(i as f32 * each, 3.0);
            let whole = Rect::from_min_size(min, vec2(each - 4.0, COIN));
            let spot = whole.with_max_x(whole.left() + COIN);
            let (words, on) = if let Some(worth) = &worth {
                let value = worth.iter().find(|(known, _)| *known == id);
                let value = value.and_then(|(_, value)| *value);
                let figure = value.map_or_else(|| "\u{2014}".to_string(), fmt_figure);
                (figure, false)
            } else {
                let short = self.currency_name(id);
                let short = short.trim_end_matches(" Orb").to_string();
                let resp = press(ui, whole, ui.scope_id().with(("pay", id)));
                if resp.hovered() {
                    let glow = lighter(field(), 0.1);
                    ui.painter().rect_filled(spot, 0.0, glow);
                }
                tip(ui, &resp, "Show offers that take this");
                if resp.clicked() && self.app.pay_currency != id {
                    self.app.pay_currency = id.to_string();
                    self.app.spawn_exchange_query(ctx);
                }
                (short, self.app.pay_currency == id)
            };
            let edge = if on { accent() } else { box_edge() };
            let fill = if on { field() } else { Color32::TRANSPARENT };
            bordered(ui.painter(), spot, fill, edge);
            coins::paint(ui.painter(), spot.center(), COIN - 8.0, id);
            let left = spot.right() + 7.0;
            let color = if on { accent() } else { TEXT };
            let room = whole.right() - left;
            let words = fitted(ui.painter(), &words, caps, WORDS, 10.0, color, room);
            let at = pos2(left, spot.center().y + 5.0);
            put(ui.painter(), at, Align::Min, words);
        }
    }

    fn economy(&self, ui: &mut Ui, price: &ScoutPrice) {
        if let Some(worth) = self.app.stack_worth(price) {
            fact_row(ui, "Your Stack", &worth);
        }
        if let Some(rate) = price.divine_price {
            let words = format!("{} Exalted", fmt_amount(rate));
            fact_row(ui, "One Divine Is Worth", &words);
        }
        if let Some(volume) = price.volume {
            let words = format!("About {}", fmt_amount(volume));
            fact_row(ui, "Traded Lately", &words);
        }
        if price.history.len() > 1 {
            history_row(ui, &price.history);
        }
        if let Some(as_of) = &price.as_of {
            let day = as_of.split('T').next().unwrap_or(as_of);
            fact_row(ui, "Latest Sample", day);
        }
        if let Some(secs) = self.app.last_query_at.map(|t| t.elapsed().as_secs()) {
            let words = if secs < 60 {
                format!("{}, {secs}s ago", price.source())
            } else {
                format!("{}, {}m ago", price.source(), secs / 60)
            };
            fact_row(ui, "Asked", &words);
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

fn history_row(ui: &mut Ui, history: &[(String, f64)]) {
    let mut rect = next_row(ui);
    let side = cut_right(&mut rect, FACT);
    label_cell(ui, rect, "Overall Value", CREAM);
    cell(ui, side);
    ui.painter().rect_filled(side, 0.0, field());
    let values: Vec<f64> = history.iter().map(|(_, v)| *v).collect();
    let (lo, hi) = values
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    let base = side.center().y + 5.0;
    for (x, align, value) in [
        (side.left() + 10.0, Align::Min, values[0]),
        (side.right() - 10.0, Align::Max, values[values.len() - 1]),
    ] {
        let words = fmt_figure(value);
        text(ui.painter(), pos2(x, base), align, &words, caps(FINE), HINT);
    }
    let plot = side.shrink2(vec2(48.0, 5.0));
    let step = plot.width() / (values.len() - 1) as f32;
    let points = values.iter().enumerate().map(|(i, v)| {
        let up = if hi > lo { (v - lo) / (hi - lo) } else { 0.5 };
        pos2(
            plot.left() + step * i as f32,
            plot.bottom() - plot.height() * up as f32,
        )
    });
    let line = egui::Shape::line(points.collect(), Stroke::new(1.6_f32, accent()));
    ui.painter().add(line);
}

fn offer_row<'a>(offer: &'a ExchangeOffer, pay: &str, name: &str) -> Row<'a> {
    Row {
        key: &offer.account,
        price: Some(Money {
            amount: offer.unit_price,
            id: pay.to_string(),
            name: name.to_string(),
        }),
        exact: true,
        // Bulk-exchange offers only carry a boolean online flag (no AFK state).
        presence: if offer.online {
            Presence::Online
        } else {
            Presence::Offline
        },
        seller: &offer.account,
        aside: offer
            .stock
            .map_or_default(|s| format!("{} in stock", fmt_amount(s))),
        whisper: offer.whisper.as_deref(),
        character: offer.character.as_deref(),
        hideout_token: None,
        item: None,
    }
}
