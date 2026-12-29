use egui::{pos2, vec2, Align, Color32, Rect, Sense, Ui};
use parser::Rarity;
use trade_api::PriceCheck;

use super::kit::{button_at, tip, Kind};
use super::paint::{
    across, body, caps, dusk, fitted, galley, paragraph, put, runs, text, FINE, WORDS,
};
use super::results::{Money, EDGE};
use super::theme::{
    accent, active, ground, lighter, mix, tab, tab_edge, CREAM, DANGER, HINT, TAN, TEXT, WARN,
};
use super::Screens;
use crate::looks::common::coins;
use crate::model::{capitalised, fmt_amount, ExchangePhase, Phase, PriceMode, ScoutPhase};
use crate::{QuickModeApp, SHOWN};

enum Verdict {
    Price {
        label: &'static str,
        amount: f64,
        currency: String,
        under: String,
    },
    Working {
        title: String,
        under: String,
    },
    Words {
        title: String,
        under: String,
        color: Color32,
        retry: bool,
    },
}

const HEIGHT: f32 = 56.0;
const GAP: f32 = 16.0;

fn spread(prices: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    let (lo, hi) = prices.fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
    (hi > lo).then_some((lo, hi))
}

fn with_spread(words: &str, spread: Option<(f64, f64)>) -> String {
    let words = capitalised(words);
    match spread {
        Some((lo, hi)) => format!("{words}, {} to {}", fmt_amount(lo), fmt_amount(hi)),
        None => words,
    }
}

impl Screens<'_> {
    pub(super) fn price_bar(&mut self, ui: &mut Ui) {
        let size = vec2(ui.available_width(), HEIGHT);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        bed(ui, rect);
        let mut line = rect.shrink2(vec2(EDGE, 0.0));
        if self.guesses() {
            line.max.x = self.estimate(ui, line) - GAP;
        }
        match self.verdict() {
            Verdict::Price {
                label,
                amount,
                currency,
                under,
            } => {
                let money = Money {
                    amount,
                    name: self.currency_name(&currency),
                    id: currency,
                };
                self.price(ui, line, label, &money, &under);
            }
            Verdict::Working { title, under } => {
                words(ui, line, &title, &under, CREAM);
                working(ui, rect);
            }
            Verdict::Words {
                title,
                under,
                color,
                retry,
            } => {
                if retry {
                    let mid = pos2(line.right() - 55.0, line.center().y);
                    let spot = Rect::from_center_size(mid, vec2(110.0, 28.0));
                    if button_at(ui, spot, "Try again", Kind::Search, "retry").clicked() {
                        self.ask_again(ui.ctx());
                    }
                    line.max.x = spot.left() - GAP;
                }
                words(ui, line, &title, &under, color);
            }
        }
    }

    fn price(&self, ui: &Ui, line: Rect, label: &str, money: &Money, under: &str) {
        let p = ui.painter();
        let mid = line.center().y;
        let label = galley(p, label, caps(15.0), CREAM, f32::INFINITY);
        let under = fitted(p, under, caps, WORDS, 10.0, TAN, line.width() / 2.0);
        let left = line.left() + label.size().x + 10.0;
        let room = line.right() - under.size().x - 2.0 * GAP - left;
        put(p, pos2(line.left(), mid + 6.0), Align::Min, label);
        let gold = lighter(accent(), 0.15);
        let end = money.show(ui, pos2(left, mid), Align::Min, 26.0, room, gold);
        divide(ui, end + GAP, line);
        let left = end + 2.0 * GAP;
        put(p, pos2(left, mid - 5.0), Align::Min, under);
        let worth = self.app.price_elsewhere(&money.id, money.amount);
        let parts = worth
            .iter()
            .map(|(id, figure)| {
                let words = [(figure.as_str(), caps(WORDS), TEXT)];
                (*id, runs(p, &words, f32::INFINITY))
            })
            .collect();
        coins::row(p, pos2(left, mid + 12.0), Align::Min, 18.0, 16.0, parts);
    }

    fn guesses(&self) -> bool {
        let rare = |i: &parser::Item| i.rarity == Rarity::Rare;
        self.app.mode == PriceMode::Item
            && self.app.item.as_ref().is_some_and(rare)
            && (self.app.estimate_loading || self.app.estimate.is_some())
    }

    fn ask_again(&mut self, ctx: &egui::Context) {
        match self.app.mode {
            PriceMode::Item => self.app.rerun_query(ctx),
            PriceMode::Exchange => self.app.spawn_exchange_query(ctx),
        }
    }

    fn estimate(&self, ui: &Ui, line: Rect) -> f32 {
        let blue = Color32::from_rgb(0x7e, 0xc8, 0xff);
        let p = ui.painter();
        let guess = self.app.estimate.as_ref().map(|est| {
            let (lo, hi) = (fmt_amount(est.min), fmt_amount(est.max));
            let range = format!("{lo}\u{2013}{hi} {}", capitalised(&est.currency));
            let sure = est.confidence.map_or_default(|c| format!(", {c:.0}% sure"));
            (range, sure)
        });
        let (range, sure) = guess
            .as_ref()
            .map_or(("", "still guessing\u{2026}"), |(range, sure)| {
                (range, sure)
            });
        let parts = [(range, caps(WORDS), blue), (sure, caps(WORDS), HINT)];
        let mid = line.center().y;
        let title = "poeprices guess";
        let at = pos2(line.right(), mid - 5.0);
        let spot = text(p, at, Align::Max, title, caps(FINE), HINT);
        let at = pos2(line.right(), mid + 16.0);
        let spot = spot.union(put(p, at, Align::Max, runs(p, &parts, 260.0)));
        let resp = ui.interact(spot, ui.scope_id().with("estimate"), Sense::hover());
        tip(
            ui,
            &resp,
            "A machine-learning estimate from poeprices.info, separate from the live listings.",
        );
        divide(ui, spot.left() - GAP, line);
        spot.left() - GAP
    }

    pub(super) fn counts_down(&self) -> bool {
        let waiting = match self.app.mode {
            PriceMode::Item => matches!(self.app.phase, Phase::Loading),
            PriceMode::Exchange => matches!(self.app.exchange_phase, ExchangePhase::Loading),
        };
        waiting && self.app.item.is_some() && !self.between_items()
    }

    fn verdict(&self) -> Verdict {
        if let (Some(wait), true) = (self.app.client.retry_in(), self.counts_down()) {
            let secs = (wait.as_millis() as u64).div_ceil(1000);
            return Verdict::Words {
                title: format!("Trying again in {secs}s"),
                under: "Rate limited: the trade site is holding us back for a moment".to_string(),
                color: WARN,
                retry: false,
            };
        }
        if let Phase::Failed(e) = &self.app.phase {
            return failed(e);
        }
        match self.app.mode {
            PriceMode::Item => self.item_verdict(),
            PriceMode::Exchange => self.exchange_verdict(),
        }
    }

    fn item_verdict(&self) -> Verdict {
        match &self.app.phase {
            Phase::Done(pc) => priced(self.app, pc),
            _ => Verdict::Working {
                title: "Searching".to_string(),
                under: "Asking the trade site for similar items".to_string(),
            },
        }
    }

    fn exchange_verdict(&self) -> Verdict {
        let working = |under: &str| Verdict::Working {
            title: "Searching".to_string(),
            under: under.to_string(),
        };
        match (&self.app.scout_phase, &self.app.exchange_phase) {
            (ScoutPhase::Done(p), _) => Verdict::Price {
                label: "Going Rate:",
                amount: p.exalted,
                currency: "exalted".to_string(),
                under: match (p.low, p.high) {
                    (Some(lo), Some(hi)) if hi > lo => {
                        format!("each, overall {} to {}", fmt_amount(lo), fmt_amount(hi))
                    }
                    _ => "Each".to_string(),
                },
            },
            (ScoutPhase::Loading, _) => working("Checking the poe2scout economy"),
            (_, ExchangePhase::Loading) => working("Checking the official exchange"),
            (_, ExchangePhase::Failed(e)) | (ScoutPhase::Failed(e), ExchangePhase::Idle) => {
                failed(e)
            }
            (_, ExchangePhase::Done(ex)) => match self.app.asking_offer(ex) {
                Some(median) => {
                    let prices = ex.cheapest(SHOWN).iter().map(|o| o.unit_price);
                    let words = self.app.offer_words(ex);
                    Verdict::Price {
                        label: "Price Estimate:",
                        amount: median,
                        currency: ex.pay_currency.clone(),
                        under: with_spread(&format!("each, {words}"), spread(prices)),
                    }
                }
                None => Verdict::Words {
                    title: "No offers".to_string(),
                    under: format!(
                        "Nobody sells it for {}. Try paying with something else.",
                        self.currency_name(&ex.pay_currency)
                    ),
                    color: CREAM,
                    retry: false,
                },
            },
            _ => working("Waiting for the exchange"),
        }
    }
}

fn bed(ui: &Ui, rect: Rect) {
    let alpha = f32::from(active().ground.a()) / 255.0;
    let shade = mix(ground(), tab(), 0.55).gamma_multiply(alpha);
    ui.painter()
        .rect_filled(rect, 0.0, ground().gamma_multiply(alpha));
    dusk(ui.painter(), rect, shade, shade);
    for y in [rect.top(), rect.bottom() - 1.0] {
        let edge = Rect::from_x_y_ranges(rect.x_range(), y..=y + 1.0);
        ui.painter().rect_filled(edge, 0.0, tab_edge());
    }
}

fn divide(ui: &Ui, x: f32, line: Rect) {
    let rule = Rect::from_center_size(pos2(x.round(), line.center().y), vec2(1.0, 32.0));
    ui.painter().rect_filled(rule, 0.0, tab_edge());
}

fn words(ui: &Ui, line: Rect, title: &str, under: &str, color: Color32) {
    let p = ui.painter();
    let at = pos2(line.left(), line.center().y - 5.0);
    let title = fitted(p, title, caps, 19.0, 13.0, color, line.width());
    put(p, at, Align::Min, title);
    let told = fitted(p, under, body, 15.0, 13.0, TEXT, line.width());
    let cut = told.elided;
    let spot = put(p, at + vec2(0.0, 21.0), Align::Min, told);
    if cut {
        let resp = ui.interact(spot, ui.scope_id().with("verdict"), Sense::hover());
        tip(ui, &resp, under);
    }
}

fn priced(app: &QuickModeApp, pc: &PriceCheck) -> Verdict {
    let Some(median) = app.asking_price(pc) else {
        let (title, under) = if pc.total == 0 {
            (
                "Nothing like it",
                "No listing matches every ticked filter. Untick one, or lower a number.",
            )
        } else {
            (
                "No asking price",
                "Matching items are listed, but none of them names a price.",
            )
        };
        return Verdict::Words {
            title: title.to_string(),
            under: under.to_string(),
            color: CREAM,
            retry: false,
        };
    };
    let shown = pc.cheapest(SHOWN);
    let prices = shown.iter().filter_map(|e| e.listing.price.as_ref());
    let alike = prices.filter(|p| p.currency == median.currency);
    Verdict::Price {
        label: "Price Estimate:",
        amount: median.amount,
        under: with_spread(&app.asking_words(pc), spread(alike.map(|p| p.amount))),
        currency: median.currency,
    }
}

fn failed(error: &str) -> Verdict {
    Verdict::Words {
        title: "The search failed".to_string(),
        under: capitalised(error),
        color: DANGER,
        retry: true,
    }
}

fn working(ui: &Ui, bar: Rect) {
    const GLINT: f32 = 180.0;
    let track = bar.with_min_y(bar.bottom() - 2.0);
    let t = (ui.input(|i| i.time) * 0.5).rem_euclid(1.0) as f32;
    let clear = Color32::TRANSPARENT;
    let head = track.left() + (track.width() + GLINT) * t - GLINT;
    let glint = Rect::from_min_size(pos2(head, track.top()), vec2(GLINT, 2.0));
    let clip = ui.painter().with_clip_rect(track);
    across(&clip, glint, &[(0.0, clear), (0.5, accent()), (1.0, clear)]);
    ui.ctx().request_repaint();
}

pub(super) fn message(ui: &mut Ui, title: &str, under: &str, color: Color32) {
    let width = ui.available_width();
    ui.add_space(26.0);
    let words = galley(ui.painter(), title, caps(24.0), color, width - 40.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    let at = pos2(rect.center().x, rect.top() + 24.0);
    put(ui.painter(), at, Align::Center, words);
    let mut under = under.to_owned();
    if under.chars().count() > 260 {
        under = under.chars().take(258).collect::<String>() + "\u{2026}";
    }
    let room = width - 80.0;
    let g = paragraph(ui.painter(), &under, body(16.0), TEXT, room, Align::Center);
    let size = vec2(width, g.size().y + 14.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().galley(rect.center_top(), g, TEXT);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spread_is_only_told_when_there_is_one() {
        let of =
            |prices: &[f64]| with_spread("median of the first 3", spread(prices.iter().copied()));
        assert_eq!(of(&[12.0, 15.5, 20.0]), "Median of the first 3, 12 to 20");
        assert_eq!(of(&[12.0, 12.0]), "Median of the first 3");
        assert_eq!(of(&[]), "Median of the first 3");
    }
}
