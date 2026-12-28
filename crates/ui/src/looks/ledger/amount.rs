//! The two boxes every copy of the form repeats: what the article is, and what it fetches.

use egui::{pos2, vec2, Align, Color32, Id, Rect, Sense, Stroke, Ui, Vec2};
use parser::{Item, Rarity};

use super::paper::{
    caption, form, imprint, lines_of, rosette, rule, set, set_block, set_cut, set_marked, stamp,
    stamp_width, tip, typed, MARGIN,
};
use super::theme::{active, legible};
use super::Screens;
use super::{band, item_card, pulse};
use crate::looks::common::coins;
use crate::looks::common::colors::rarity_color;
use crate::looks::common::potential::potential_text;
use crate::model::{fmt_amount, ExchangePhase, Phase, PriceMode, ScoutPhase};

const ARTICLE_H: f32 = 62.0;
const AMOUNT_H: f32 = 134.0;
const WORTH_H: f32 = 28.0;
// From the bottom of the big figure to the bottom of the amount box.
pub(super) const UNDER_FIGURE: f32 = 10.0 + WORTH_H + 13.0;
const PHOTO: f32 = 44.0;
const ASIDE_W: f32 = 148.0;

enum Amount {
    Price {
        amount: f64,
        figure: String,
        word: String,
        basis: String,
    },
    Waiting(String),
    Nil(String),
    Held(u64),
    Void(String),
    Blank(String),
}

struct Aside {
    title: &'static str,
    figure: String,
    note: String,
}

impl Screens<'_> {
    pub(super) fn article(&self, ui: &mut Ui) {
        let Some(item) = &self.app.item else { return };
        let t = active();
        let r = band(ui, ARTICLE_H);
        let photo =
            Rect::from_min_size(pos2(r.left() + MARGIN, r.top() + 11.0), Vec2::splat(PHOTO));
        let p = ui.painter();
        p.rect_filled(photo, 0.0, t.field);
        if let Some(url) = &self.app.icon_url {
            item_card::show_icon(ui, url, photo.shrink(2.0));
        } else {
            let faint = Stroke::new(1.0_f32, super::paper::with_alpha(t.form, 0.2));
            p.line_segment([photo.left_top(), photo.right_bottom()], faint);
            p.line_segment([photo.right_top(), photo.left_bottom()], faint);
        }
        ui.painter().rect_stroke(
            photo,
            0.0,
            Stroke::new(1.0_f32, t.form),
            egui::StrokeKind::Middle,
        );

        let right = r.right() - MARGIN;
        let mut limit = right;
        let mut facts_end = right;
        if let Some(count) = self.listed() {
            let y = r.top() + 23.0;
            let word = caption(ui, pos2(right, y), Align::Max, "Listed now");
            let at = pos2(right, y + 21.0);
            let red = legible(t.price, t.sheets[0].to_opaque(), 4.0);
            let number = set(ui, at, Align::Max, &count, typed(21.0), red);
            limit = word.left().min(number.left()) - 12.0;
            facts_end = number.left() - 12.0;
        }
        for (word, color) in item_states(item, t.light) {
            let half = stamp_width(ui, word, 11.0) / 2.0;
            let tilt = if word.len() % 2 == 0 { -5.0 } else { 4.0 };
            stamp(
                ui,
                pos2(limit - half, r.top() + 24.0),
                word,
                11.0,
                tilt,
                color,
            );
            limit -= 2.0 * half + 8.0;
        }

        let x = photo.right() + 14.0;
        let title = item
            .name
            .as_deref()
            .or(item.base_type.as_deref())
            .unwrap_or("Unknown item");
        let color = rarity_color(&item.rarity);
        let mut size = 18.0;
        while size > 13.0 && super::paper::wide(ui, title, typed(size)) > limit - x {
            size -= 1.0;
        }
        set_marked(
            ui,
            pos2(x, r.top() + 28.0),
            title,
            typed(size),
            color,
            limit - x,
            1,
            7,
        );
        let mut facts = Vec::new();
        if let (Some(_), Some(base)) = (&item.name, &item.base_type) {
            facts.push(base.clone());
        } else if !item.item_class.is_empty() {
            facts.push(item.item_class.clone());
        }
        facts.extend(
            item.flags
                .iter()
                .filter(|f| !f.eq_ignore_ascii_case("sanctified"))
                .cloned(),
        );
        if item.fractured {
            facts.push("fractured".to_string());
        }
        if let Some(level) = item.item_level {
            facts.push(format!("ilvl {level}"));
        }
        if let Some(q) = item.quality {
            facts.push(format!("{q}% quality"));
        }
        facts.extend(potential_text(item));
        let at = pos2(x, r.top() + 50.0);
        let facts = facts.join(", ");
        let (line, cut) = set_cut(ui, at, &facts, form(12.5), t.ink, facts_end - x);
        if cut {
            let response = ui.interact(line, Id::unique("facts"), Sense::hover());
            tip(ui, &response, &facts);
        }
    }

    fn listed(&self) -> Option<String> {
        match self.app.mode {
            PriceMode::Item => match &self.app.phase {
                Phase::Done(pc) => Some(pc.total.to_string()),
                _ => None,
            },
            PriceMode::Exchange => match &self.app.exchange_phase {
                ExchangePhase::Done(ex) => Some(ex.offers.len().to_string()),
                _ => None,
            },
        }
    }

    pub(super) fn amount(&self, ui: &mut Ui) {
        let t = active();
        let r = band(ui, AMOUNT_H);
        let r = Rect::from_min_max(
            pos2(r.left() + MARGIN, r.top() + 4.0),
            pos2(r.right() - MARGIN, r.bottom() - 10.0),
        );
        ui.painter().rect_filled(r, 0.0, t.field);
        let state = self.amount_state();
        let whole = r;
        let r = if let Amount::Price { amount, word, .. } = &state {
            self.worth_line(ui, r, word, *amount);
            r.with_max_y(r.bottom() - WORTH_H)
        } else {
            r
        };
        let aside = self.aside();
        let split = if aside.is_some() {
            r.right() - ASIDE_W
        } else {
            r.right()
        };
        let main = r.with_max_x(split);
        if !matches!(state, Amount::Nil(_) | Amount::Held(_) | Amount::Void(_)) {
            rosette(
                ui,
                main,
                pos2(main.right() - 50.0, main.center().y + 6.0),
                92.0,
            );
        }
        ui.painter().rect_stroke(
            whole.shrink(1.0),
            0.0,
            Stroke::new(2.0_f32, t.form),
            egui::StrokeKind::Middle,
        );
        let title = if self.app.mode == PriceMode::Exchange
            && matches!(self.app.scout_phase, ScoutPhase::Done(_))
        {
            "Going rate"
        } else {
            "Median asking price"
        };
        on_field(ui, pos2(main.left() + 11.0, main.top() + 18.0), title, true);
        fill_amount(ui, main, state);
        if let Some(aside) = aside {
            ui.painter()
                .vline(split, r.y_range(), Stroke::new(1.0_f32, t.form));
            let x = split + 11.0;
            let width = ASIDE_W - 18.0;
            on_field(ui, pos2(x, r.top() + 18.0), aside.title, true);
            let mut size = 23.0;
            while size > 13.0 && super::paper::wide(ui, &aside.figure, typed(size)) > width {
                size -= 1.0;
            }
            let at = pos2(x, r.top() + 50.0);
            set(ui, at, Align::Min, &aside.figure, typed(size), t.field_ink);
            set_block(
                ui,
                pos2(x, r.top() + 71.0),
                &aside.note,
                form(12.0),
                t.field_soft,
                width,
                1,
            );
        }
    }

    fn worth_line(&self, ui: &Ui, r: Rect, own: &str, amount: f64) {
        let t = active();
        let top = r.bottom() - WORTH_H;
        ui.painter()
            .hline(r.x_range(), top, Stroke::new(1.0_f32, t.form));
        on_field(ui, pos2(r.left() + 11.0, top + 18.0), "Worth", true);
        let worth = self.app.equivalents(own, amount);
        let parts = worth
            .iter()
            .map(|(id, figure)| {
                let name = format!(" {id}");
                let figure = (figure.as_str(), typed(15.0), t.field_ink);
                let name = (name.as_str(), form(12.5), t.field_soft);
                (*id, coins::words(ui.painter(), &[figure, name]))
            })
            .collect();
        let at = pos2(r.left() + 62.0, top + WORTH_H * 0.5);
        coins::row(ui.painter(), at, Align::Min, 20.0, 18.0, parts);
    }

    fn amount_state(&self) -> Amount {
        let held = self
            .app
            .client
            .retry_in()
            .map(|wait| Amount::Held((wait.as_millis() as u64).div_ceil(1000)));
        if self.app.item.is_none() {
            return self.idle_state();
        }
        if let Phase::Failed(e) = &self.app.phase {
            return held.unwrap_or_else(|| Amount::Void(e.clone()));
        }
        let state = match self.app.mode {
            PriceMode::Item => self.item_amount(),
            PriceMode::Exchange => self.exchange_amount(),
        };
        match state {
            Amount::Waiting(_) | Amount::Void(_) => held.unwrap_or(state),
            _ => state,
        }
    }

    fn idle_state(&self) -> Amount {
        if self.app.awaiting_copy {
            return Amount::Waiting("Waiting for the game to copy the item".to_string());
        }
        if let Some(hint) = &self.app.hint {
            return Amount::Blank(hint.clone());
        }
        if let Phase::Failed(e) = &self.app.phase {
            return Amount::Void(e.clone());
        }
        Amount::Blank(format!(
            "Hover an item in the game and press {} to price it.",
            self.app.config.hotkey_quick
        ))
    }

    fn item_amount(&self) -> Amount {
        match &self.app.phase {
            Phase::Idle => Amount::Blank("Waiting for an item.".to_string()),
            Phase::Loading => Amount::Waiting("Asking the trade site".to_string()),
            Phase::Failed(e) => Amount::Void(e.clone()),
            Phase::Done(pc) => match pc.median_price() {
                Some(p) => Amount::Price {
                    amount: p.amount,
                    figure: fmt_amount(p.amount),
                    basis: match pc.median_count() {
                        1 => "the only price".to_string(),
                        n => format!("of the first {n}"),
                    },
                    word: p.currency,
                },
                None if pc.total > 0 => Amount::Nil(
                    "Similar items are listed, but none of them has a price.".to_string(),
                ),
                None => Amount::Nil(
                    "Nobody is selling one like it. Untick a mod or lower its minimum on the \
                     Mods sheet."
                        .to_string(),
                ),
            },
        }
    }

    fn exchange_amount(&self) -> Amount {
        match &self.app.scout_phase {
            ScoutPhase::Idle => return Amount::Blank("Waiting for an item.".to_string()),
            ScoutPhase::Loading => {
                return Amount::Waiting("Asking poe2scout for the going rate".to_string())
            }
            ScoutPhase::Done(price) => {
                return Amount::Price {
                    amount: price.exalted,
                    figure: fmt_amount(price.exalted),
                    word: "exalted".to_string(),
                    basis: String::new(),
                }
            }
            ScoutPhase::NotFound | ScoutPhase::Failed(_) => {}
        }
        match &self.app.exchange_phase {
            ExchangePhase::Idle | ExchangePhase::Loading => {
                Amount::Waiting("Asking the currency exchange".to_string())
            }
            ExchangePhase::Failed(e) => Amount::Void(e.clone()),
            ExchangePhase::Done(ex) => {
                let pay = super::exchange::pay_label(&ex.pay_currency);
                match ex.median_unit_price() {
                    Some(m) => Amount::Price {
                        amount: m,
                        figure: fmt_amount(m),
                        word: pay.to_string(),
                        basis: match ex.median_count() {
                            1 => "the only offer, for one".to_string(),
                            n => format!("of the first {n} offers, for one"),
                        },
                    },
                    None => Amount::Nil(format!(
                        "No offers in {pay}. Try a different pay currency below."
                    )),
                }
            }
        }
    }

    fn aside(&self) -> Option<Aside> {
        let item = self.app.item.as_ref()?;
        if self.app.mode == PriceMode::Exchange {
            return None;
        }
        if item.rarity != Rarity::Rare {
            return None;
        }
        let title = "poeprices estimate";
        let Some(est) = &self.app.estimate else {
            let (figure, note) = if self.app.estimate_loading {
                ("...", "Asking poeprices")
            } else {
                ("none", "It gave no price")
            };
            return Some(Aside {
                title,
                figure: figure.to_string(),
                note: note.to_string(),
            });
        };
        let sure = est.confidence.map_or_default(|c| format!(", {c:.0}% sure"));
        Some(Aside {
            title,
            figure: format!("{}-{}", fmt_amount(est.min), fmt_amount(est.max)),
            note: format!("{}{sure}", est.currency),
        })
    }
}

fn on_field(ui: &Ui, at: egui::Pos2, text: &str, heading: bool) {
    let t = active();
    let (font, color) = if heading {
        (super::paper::bold(11.0), legible(t.form, t.field, 4.5))
    } else {
        (form(12.0), t.field_soft)
    };
    set(ui, at, Align::Min, text, font, color);
}

fn fill_amount(ui: &Ui, r: Rect, state: Amount) {
    let t = active();
    let left = r.left() + 11.0;
    let width = r.width() - 24.0;
    match state {
        Amount::Price {
            figure,
            word,
            basis,
            ..
        } => {
            let y = r.bottom() - 13.0;
            coins::paint(ui.painter(), pos2(left + 22.0, y - 25.0), 44.0, &word);
            let at = pos2(left + 53.0, y);
            let (printed, cut) = imprint(ui, at, &figure, &word, width - 53.0);
            if cut {
                let response = ui.interact(printed, Id::unique("headline"), Sense::hover());
                tip(ui, &response, &format!("{figure} {word}"));
            }
            let title = super::paper::wide(ui, "Median asking price", super::paper::bold(11.0));
            let at = pos2(left + title + 8.0, r.top() + 18.0);
            let room = r.right() - at.x - 8.0;
            let (line, cut) = set_cut(ui, at, &basis, form(11.0), t.field_soft, room);
            if cut {
                let response = ui.interact(line, Id::unique("basis"), Sense::hover());
                tip(ui, &response, &basis);
            }
        }
        Amount::Waiting(text) => {
            let stars = "*".repeat(pulse(ui, 9));
            let at = pos2(left, r.top() + 60.0);
            set(ui, at, Align::Min, &stars, typed(36.0), t.price);
            on_field(ui, pos2(left, r.bottom() - 13.0), &text, false);
        }
        Amount::Nil(text) => {
            let (done, _) = imprint(ui, pos2(left, r.bottom() - 13.0), "NIL", "", width * 0.5);
            let x = done.right() + 16.0;
            message(ui, r, x, &text, t.field_ink);
        }
        Amount::Held(seconds) => {
            let red = legible(t.red, t.field, 4.5);
            stamp(
                ui,
                pos2(left + 58.0, r.center().y + 9.0),
                "Held",
                25.0,
                -7.0,
                red,
            );
            let text = format!(
                "Rate limited by the trade site. The next search can go out in {seconds} s."
            );
            message(ui, r, left + 134.0, &text, t.field_ink);
        }
        Amount::Void(text) => {
            let red = legible(t.red, t.field, 4.5);
            stamp(
                ui,
                pos2(left + 58.0, r.center().y + 9.0),
                "Void",
                25.0,
                -7.0,
                red,
            );
            message(ui, r, left + 134.0, &text, t.field_ink);
        }
        Amount::Blank(text) => {
            message(
                ui,
                r.with_max_x(r.right() - 116.0),
                left,
                &text,
                t.field_ink,
            );
        }
    }
}

fn message(ui: &Ui, r: Rect, x: f32, text: &str, color: Color32) {
    let width = r.right() - x - 12.0;
    let rows = lines_of(ui, text, form(13.0), width, 4);
    let y = r.center().y + 13.5 - (rows as f32 - 1.0) * 8.0;
    set_block(ui, pos2(x, y), text, form(13.0), color, width, 4);
}

pub(super) fn item_states(item: &Item, light: bool) -> Vec<(&'static str, Color32)> {
    use super::listings::State;
    let sanctified = item
        .flags
        .iter()
        .any(|f| f.eq_ignore_ascii_case("sanctified"));
    [
        (item.corrupted, State::Corrupted),
        (item.mirrored, State::Mirrored),
        (item.unidentified, State::Unidentified),
        (sanctified, State::Sanctified),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, state)| (state.word(), state.ink(light)))
    .collect()
}

pub(super) fn ruled(ui: &Ui, r: Rect, y: f32) {
    rule(ui, r.left() + MARGIN..=r.right() - MARGIN, y, 1.0);
}

pub(super) fn row_at(r: Rect, y: f32, height: f32) -> Rect {
    Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), height))
}
