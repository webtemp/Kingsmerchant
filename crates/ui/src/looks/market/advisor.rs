use std::sync::Arc;

use egui::{pos2, vec2, Align, Align2, Color32, Galley, Id, Painter, Pos2, Rect, Sense, Ui, Vec2};
use egui_phosphor::fill as ph;
use trade_api::{Affix, Price};

use super::craft::{offer_ink, tier_tag, COMPARISON_H, IMAGINED};
use super::filters::{text_h, BAR_W, MATCH_H, ROW_H};
use super::item_card::rank_color;
use super::kit::{
    self, bar_at, button_at, caps, fitted_lines, galley, icon_button, plain, prose, put_galley,
    scrolled, strip, tip, write, Glow, IconButton, ASH, CREAM, GOOD, SOOT, VALUE, WARN,
};
use super::origin::capitalised;
use super::{listings, Screens};
use crate::advisor::{AdvisorState, Suggestion, Unready};
use crate::craft::Outcome;
use crate::model::{fmt_figure, Phase};
use crate::SHOWN;

const HEAD_H: f32 = 31.0;
const NOTE_H: f32 = 20.0;
// Half a row shows that there is more to scroll to.
const LIST_H: f32 = 6.5 * ROW_H;
const TEXT_X: f32 = 36.0;
const GAIN_W: f32 = 58.0;
const NO_RATE: &str = "no exchange rate";
const NO_RATE_W: f32 = 96.0;
const PRICE_W: f32 = 70.0;
const NO_PRICE_W: f32 = 100.0;
const COIN: f32 = 18.0;
const GAIN_COIN: f32 = 15.0;

#[derive(Clone, Copy)]
enum Wish {
    Start,
    Stop,
    Close,
    More,
    Pick(usize),
}

#[derive(Default)]
pub(super) struct Place {
    scans: u32,
    // The most that any of its mods makes the filters above the list take.
    above: Option<f32>,
    pub(super) room: Option<f32>,
    pressed: Option<Pos2>,
}

impl Screens<'_> {
    pub(super) fn advisor_panel(&mut self, ui: &mut Ui) {
        let wish = match self.app.advisor_state() {
            None => self.advisor_button(ui),
            Some(state) => {
                let wish = self.advisor_head(ui, &state);
                wish.or(self.advisor_list(ui, &state))
            }
        };
        if let Some(wish) = wish {
            self.grant(wish, ui);
        }
    }

    fn grant(&mut self, wish: Wish, ui: &Ui) {
        let place = &mut self.app.looks.market.advice;
        if !matches!(wish, Wish::Pick(_)) {
            place.pressed = ui.input(|i| i.pointer.interact_pos());
        }
        match wish {
            Wish::Start => {
                place.scans = place.scans.wrapping_add(1);
                place.above = None;
                self.app.start_advisor(ui.ctx());
            }
            Wish::Stop => self.app.stop_advisor(),
            Wish::Close => self.app.drop_advice(),
            Wish::More => self.app.try_more(ui.ctx()),
            Wish::Pick(id) => self.app.pick_suggestion(id, ui.ctx()),
        }
    }

    // What a click moved under the pointer must not get the next one too.
    pub(super) fn stop_second_click(&mut self, ui: &Ui) {
        let around = |at: Pos2| Rect::from_center_size(at, Vec2::splat(24.0));
        let pointer = ui.ctx().pointer_latest_pos();
        let pressed = &mut self.app.looks.market.advice.pressed;
        *pressed = pressed.filter(|at| pointer.is_some_and(|p| around(*at).contains(p)));
        if let Some(at) = *pressed {
            ui.interact(around(at), Id::unique("second-click"), Sense::click());
        }
    }

    fn has_free_slot(&self) -> bool {
        let free = |affix| self.app.free_slots(affix) > 0;
        free(Affix::Prefix) || free(Affix::Suffix)
    }

    // The rows that go when the last slot is filled.
    pub(super) fn offers_h(&self) -> f32 {
        let add = self.has_free_slot();
        let ask = self.app.advisor_state().is_none()
            && !matches!(
                self.app.advisor_unready(),
                Some(Unready::NoRoom | Unready::Corrupted)
            );
        f32::from(u8::from(add) + u8::from(ask)) * ROW_H
    }

    // A picked mod takes a row above the list; kept free before, the list stays where it is.
    pub(super) fn room_for_a_pick(&mut self, ui: &mut Ui, top: f32) {
        if self.app.advisor_state().is_none() {
            self.app.looks.market.advice.above = None;
            return;
        }
        let used = ui.cursor().top() - top;
        let known = self.app.looks.market.advice.above;
        let most = known.unwrap_or_else(|| self.most_above(ui)).max(used);
        self.app.looks.market.advice.above = Some(most);
        if most - used < 1.0 {
            return;
        }
        let words = match self.app.advice_taken() {
            true if !self.has_free_slot() => "No room for another mod",
            false if !self.app.suggestions().is_empty() => "Pick a mod below to see it here",
            _ => "",
        };
        let r = blank(ui, most - used);
        let center = Align2::CENTER_CENTER;
        write(ui.painter(), r.center(), center, words, plain(13.5), SOOT);
    }

    fn most_above(&self, ui: &Ui) -> f32 {
        let ideas = self.app.mods_with_ideas();
        let tall = ideas.iter().map(|mods| self.modifiers_h(ui, mods));
        tall.fold(0.0, f32::max)
    }

    // With room for all that can still appear, the popup needs to move only once.
    pub(super) fn hold_popup(&mut self, height: f32) {
        let more = self.still_to_come();
        let tallest = self.app.looks.tallest();
        let room = &mut self.app.looks.market.advice.room;
        if more.is_some() || room.is_some() {
            *room = Some((height + more.unwrap_or_default()).min(tallest));
        }
    }

    fn still_to_come(&self) -> Option<f32> {
        let list = match self.app.advisor_state()? {
            AdvisorState::LookingForIdeas | AdvisorState::WaitingForLimit { next: None, .. } => {
                NOTE_H + LIST_H + HEAD_H
            }
            _ => 0.0,
        };
        let comparison = if self.app.craft.any() {
            0.0
        } else {
            COMPARISON_H
        };
        let listed = match &self.app.phase {
            Phase::Done(found) if self.app.pager().is_none() => found.cheapest(SHOWN).len(),
            Phase::Done(_) | Phase::Loading => SHOWN,
            _ => 0,
        };
        let listings = (SHOWN - listed) as f32 * listings::ROW_H;
        Some(list + comparison + MATCH_H + listings)
    }

    // Fewer results must not scroll away what is under the pointer.
    pub(super) fn keep_scrolled(&self, ui: &mut Ui, most: f32) {
        let view = ui.clip_rect().top();
        if self.app.looks.market.advice.room.is_some() && ui.min_rect().top() < view {
            ui.expand_to_include_y(view + most);
        }
    }

    fn advisor_button(&self, ui: &mut Ui) -> Option<Wish> {
        let unready = self.app.advisor_unready();
        match unready {
            Some(Unready::NoRoom) => return None,
            Some(Unready::Corrupted) => {
                let words = "Corrupted: you can compare other mods, but not craft them";
                note_line(ui, words, ASH);
                return None;
            }
            _ => {}
        }
        let ready = unready.is_none();
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
        let r = area.with_max_y(area.bottom() - 1.0);
        let (sense, cursor) = if ready {
            (Sense::click(), egui::CursorIcon::PointingHand)
        } else {
            (Sense::hover(), egui::CursorIcon::Default)
        };
        let resp = ui.interact(r, Id::unique("ask-advisor"), sense);
        let resp = resp.on_hover_cursor(cursor);
        let hot = ready && resp.hovered();
        let ink = if ready { offer_ink(hot) } else { SOOT };
        strip(ui.painter(), r, hot);
        let words = ("What should I craft?", ink);
        kit::lead(ui.painter(), r.left_center(), (ph::SPARKLE, ink), words);
        tip(&resp, start_help(unready));
        resp.clicked().then_some(Wish::Start)
    }

    fn advisor_head(&self, ui: &mut Ui, state: &AdvisorState) -> Option<Wish> {
        let size = vec2(ui.available_width(), HEAD_H);
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        let r = area.with_max_y(area.bottom() - 1.0);
        bar_at(ui.painter(), r);
        let at = r.left_center() - vec2(0.0, 0.5);
        let (icon, words) = ((ph::SPARKLE, IMAGINED), (&*state_words(state), CREAM));
        let words = kit::lead(ui.painter(), at, icon, words);
        if matches!(state, AdvisorState::WaitingForLimit { .. }) {
            let resp = ui.interact(words, Id::unique("advisor-wait"), Sense::hover());
            let why = "Half of the trade site's limit is left for your own searches";
            tip(&resp, why);
        }
        self.head_buttons(ui, r, state)
    }

    // Each has a place of its own: a click meant for one must not reach the next.
    fn head_buttons(&self, ui: &mut Ui, r: Rect, state: &AdvisorState) -> Option<Wish> {
        let top = r.center().y - 13.0;
        let button =
            |left: f32, width: f32| Rect::from_min_size(pos2(left, top), vec2(width, 25.0));
        let close_at = button(r.right() - 29.0, 25.0);
        if running(state) {
            let at = button(close_at.left() - 88.0, 82.0);
            let resp = button_at(ui, at, Id::unique("advisor-stop"), "Stop", Glow::Amber);
            tip(&resp, "Stop trying mods and keep what was found");
            return resp.clicked().then_some(Wish::Stop);
        }
        let close = IconButton {
            icon: ph::X,
            glow: Glow::Red,
            enabled: true,
            quiet: false,
            help: "Close this list. A mod you picked stays on the item",
        };
        if icon_button(ui, close_at, Id::unique("advisor-close"), &close).clicked() {
            return Some(Wish::Close);
        }
        let cut_short = *state != AdvisorState::Finished;
        if !(cut_short || self.app.advice_taken()) || !self.app.can_start_advisor() {
            return None;
        }
        let at = button(r.left() + 136.0, 112.0);
        let id = Id::unique("advisor-again");
        let resp = button_at(ui, at, id, "Ask Again", Glow::Amber);
        tip(&resp, "Start over with the item as it is shown now");
        resp.clicked().then_some(Wish::Start)
    }

    fn advisor_list(&self, ui: &mut Ui, state: &AdvisorState) -> Option<Wish> {
        let found = self.app.suggestions();
        let coming = still_coming(state);
        let mut picked = None;
        if !found.is_empty() || coming > 0 {
            let note = "Prices are for the item with the mod on it. \
                        They say nothing about your chance of getting it.";
            note_line(ui, note, ASH);
            picked = self.suggestion_rows(ui, &found, coming);
            picked = picked.or(self.more_row(ui, state));
        } else if *state == AdvisorState::Finished {
            note_line(ui, "There was nothing to try.", ASH);
        }
        if let AdvisorState::EndedEarly(why) = state {
            note_line(ui, why, WARN);
        }
        picked
    }

    fn more_row(&self, ui: &mut Ui, state: &AdvisorState) -> Option<Wish> {
        let left = self.app.untried_mods();
        if left == 0 {
            return None;
        }
        let size = vec2(ui.available_width(), HEAD_H);
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        let r = area.with_max_y(area.bottom() - 1.0);
        strip(ui.painter(), r, false);
        let mods = if left == 1 { "mod" } else { "mods" };
        let what = if running(state) {
            "after these"
        } else {
            "not tried"
        };
        let words = format!("{left} more {mods} {what}");
        let at = r.left_center() + vec2(TEXT_X, 0.0);
        write(
            ui.painter(),
            at,
            Align2::LEFT_CENTER,
            &words,
            plain(14.0),
            ASH,
        );
        if running(state) {
            return None;
        }
        let at = pos2(r.right() - 104.0, r.center().y - 12.5);
        let at = Rect::from_min_size(at, vec2(100.0, 25.0));
        let resp = button_at(ui, at, Id::unique("advisor-more"), "Try More", Glow::Amber);
        tip(&resp, "Try the next mods and add them to this list");
        resp.clicked().then_some(Wish::More)
    }

    fn suggestion_rows(&self, ui: &mut Ui, found: &[Suggestion], coming: usize) -> Option<Wish> {
        let now = self.app.advisor_baseline();
        let columns = Columns::of(found, now.as_ref());
        let p = ui.painter().clone();
        let laid = |width: f32| -> Vec<Row> {
            let row = |s| Row::new(&p, s, now.as_ref(), columns, width);
            found.iter().map(row).collect()
        };
        let mut rows = laid(ui.available_width());
        let tall: f32 = rows.iter().map(|r| text_h(&r.text)).sum();
        // Rows still to come hold their place, so what is below doesn't keep moving.
        let scrolls = tall + coming as f32 * ROW_H > LIST_H;
        if scrolls {
            rows = laid(ui.available_width() - BAR_W);
        }
        let scan = self.app.looks.market.advice.scans;
        let picked = scrolled(ui, ("advice", scan), LIST_H, |ui| {
            if scrolls {
                ui.set_max_width(ui.available_width() - BAR_W);
            }
            let picked = rows.iter().filter_map(|row| row.show(ui)).last();
            for _ in 0..coming {
                blank(ui, ROW_H);
            }
            picked
        });
        ui.add_space(if scrolls { 4.0 } else { 0.0 });
        picked.map(Wish::Pick)
    }
}

fn start_help(unready: Option<Unready>) -> &'static str {
    match unready {
        None => {
            "Tries the mods that more expensive items like this one have and ranks them by price, \
             in one to two minutes, or longer if you asked just before"
        }
        Some(Unready::OldPrice) => "The price is old. Press Search first",
        Some(_) => "Needs a finished search with a price to compare with",
    }
}

fn running(state: &AdvisorState) -> bool {
    matches!(
        state,
        AdvisorState::LookingForIdeas
            | AdvisorState::Trying { .. }
            | AdvisorState::WaitingForLimit { .. }
    )
}

fn still_coming(state: &AdvisorState) -> usize {
    match state {
        AdvisorState::Trying { number, of }
        | AdvisorState::WaitingForLimit {
            next: Some((number, of)),
            ..
        } => (of + 1).saturating_sub(*number),
        _ => 0,
    }
}

const LOOKING: &str = "Looking for ideas\u{2026}";
// Every scan has many short waits; counting each down looks like a loop.
const LONG_WAIT: u64 = 25;

fn state_words(state: &AdvisorState) -> String {
    match state {
        AdvisorState::LookingForIdeas => LOOKING.to_string(),
        AdvisorState::Trying { number, of } => format!("Trying {number} of {of}\u{2026}"),
        AdvisorState::WaitingForLimit { seconds, next } => {
            let doing = next.map_or_else(
                || LOOKING.to_string(),
                |(number, of)| format!("Trying {number} of {of}\u{2026}"),
            );
            if *seconds > LONG_WAIT {
                format!("{doing} continues in {seconds} s")
            } else {
                doing
            }
        }
        AdvisorState::Finished => "Done".to_string(),
        AdvisorState::Stopped => "Stopped".to_string(),
        AdvisorState::EndedEarly(_) => "Ended early".to_string(),
    }
}

fn blank(ui: &mut Ui, tall: f32) -> Rect {
    let size = vec2(ui.available_width(), tall);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let r = area.with_max_y(area.bottom() - 1.0);
    strip(ui.painter(), r, false);
    r
}

fn note_line(ui: &mut Ui, words: &str, ink: Color32) {
    ui.add_space(2.0);
    prose(ui, words, ink, 12.5, Align::Center);
    ui.add_space(2.0);
}

#[derive(Clone, Copy)]
struct Columns {
    gain: f32,
    // For the coin of a gain counted in another currency than its price.
    coin: f32,
}

impl Columns {
    fn of(found: &[Suggestion], now: Option<&Price>) -> Self {
        let priced = |s: &&Suggestion| matches!(s.outcome, Outcome::Price(_));
        let other = |s: &Suggestion| {
            let currency = now.map(|now| &now.currency);
            matches!(&s.outcome, Outcome::Price(p) if currency.is_some_and(|c| *c != p.currency))
        };
        let unrated = found.iter().filter(priced).any(|s| s.gain.is_none());
        Columns {
            gain: if unrated { NO_RATE_W } else { GAIN_W },
            coin: if found.iter().any(other) {
                GAIN_COIN + 3.0
            } else {
                0.0
            },
        }
    }
}

struct Row<'a> {
    s: &'a Suggestion<'a>,
    now: Option<&'a Price>,
    columns: Columns,
    text: Arc<Galley>,
    aside: Option<Arc<Galley>>,
}

impl<'a> Row<'a> {
    fn new(
        p: &Painter,
        s: &'a Suggestion<'a>,
        now: Option<&'a Price>,
        columns: Columns,
        width: f32,
    ) -> Self {
        let few = s
            .few_listings
            .then(|| format!("only {} listed", s.listings));
        let tag = s.tag.map(str::to_string);
        let words: Vec<String> = tag.into_iter().chain(few).collect();
        let words = (!words.is_empty()).then(|| words.join(" \u{b7} "));
        let aside = words.map(|words| galley(p, &words, plain(12.5), ASH));
        let mut row = Row {
            s,
            now,
            columns,
            text: galley(p, "", plain(12.5), ASH),
            aside,
        };
        let aside = row.aside.as_ref().map_or(0.0, |aside| aside.size().x + 8.0);
        let room = width - TEXT_X - row.figures_w() - aside - 14.0;
        row.text = fitted_lines(p, s.text, 15.0, row.ink(), room);
        row
    }

    fn price(&self) -> Option<&'a Price> {
        match &self.s.outcome {
            Outcome::Price(price) => Some(price),
            _ => None,
        }
    }

    fn figures_w(&self) -> f32 {
        match self.price() {
            Some(_) => PRICE_W + self.columns.gain + self.columns.coin,
            None => NO_PRICE_W,
        }
    }

    fn ink(&self) -> Color32 {
        match (self.s.picked, self.price()) {
            (true, _) => IMAGINED,
            (false, Some(_)) => VALUE,
            (false, None) => ASH,
        }
    }

    fn show(&self, ui: &mut Ui) -> Option<usize> {
        let size = vec2(ui.available_width(), text_h(&self.text));
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        let r = area.with_max_y(area.bottom() - 1.0);
        let resp = ui
            .interact(r, Id::unique(("suggestion", self.s.id)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        tip(&resp, &self.help());
        self.paint(ui.painter(), r, resp.hovered());
        resp.clicked().then_some(self.s.id)
    }

    fn paint(&self, p: &Painter, r: Rect, hovered: bool) {
        strip(p, r, hovered || self.s.picked);
        if self.s.picked {
            p.rect_filled(r.with_max_x(r.left() + 3.0), 0.0, IMAGINED);
        }
        let tag = tier_tag(self.s.affix, self.s.tier);
        let ink = match (self.s.picked, self.price()) {
            (true, _) => IMAGINED,
            (false, Some(_)) => rank_color(&tag),
            (false, None) => SOOT,
        };
        let at = r.left_center() + vec2(19.0, 0.0);
        write(p, at, Align2::CENTER_CENTER, &tag, caps(13.0), ink);
        let edge = r.right_center() - vec2(8.0, 0.0);
        self.figures(p, edge);
        if let Some(aside) = &self.aside {
            let at = edge - vec2(self.figures_w() + 4.0, 0.0);
            put_galley(p, at, Align2::RIGHT_CENTER, Arc::clone(aside));
        }
        let at = r.left_center() + vec2(TEXT_X, 0.0);
        put_galley(p, at, Align2::LEFT_CENTER, Arc::clone(&self.text));
    }

    fn figures(&self, p: &Painter, edge: Pos2) {
        let right = Align2::RIGHT_CENTER;
        let Some(price) = self.price() else {
            let words = match self.s.outcome {
                Outcome::Failed => "search failed",
                _ if self.s.listings == 0 => "none listed",
                _ => "no price",
            };
            write(p, edge, right, words, plain(13.5), ASH);
            return;
        };
        let gain_at = edge - vec2(self.columns.coin, 0.0);
        let coin = gain_at - vec2(self.columns.gain + COIN * 0.5, 0.0);
        kit::orb(p, coin, COIN, kit::coin(p.ctx(), &price.currency));
        let at = coin - vec2(COIN * 0.5 + 4.0, 0.0);
        write(p, at, right, &fmt_figure(price.amount), plain(16.0), VALUE);

        let Some(gain) = self.s.gain else {
            write(p, gain_at, right, NO_RATE, plain(12.5), ASH);
            return;
        };
        let ink = if gain > 0.0 { GOOD } else { ASH };
        write(p, gain_at, right, &signed(gain), plain(16.0), ink);
        if let Some(now) = self.now.filter(|now| now.currency != price.currency) {
            let at = edge - vec2(GAIN_COIN * 0.5, 0.0);
            kit::orb(p, at, GAIN_COIN, kit::coin(p.ctx(), &now.currency));
        }
    }

    fn help(&self) -> String {
        let full = self.text.elided.then(|| self.s.text.to_string());
        let price = self.price().map(|price| {
            let figure = fmt_figure(price.amount);
            let priced = format!("{figure} {}", capitalised(&price.currency));
            match (self.s.gain, self.now) {
                (Some(gain), Some(now)) => {
                    let unit = capitalised(&now.currency);
                    format!("{priced}: {} {unit} against the item now", signed(gain))
                }
                _ => format!("{priced}: no exchange rate to compare it with"),
            }
        });
        let click = match (self.s.picked, &self.s.outcome) {
            (true, _) => "Click to take it off again",
            (false, Outcome::Failed) => "Click to try this search again",
            (false, _) => "Click to put it on the item and see its listings",
        };
        let lines = [full, price, Some(click.to_string())];
        lines.into_iter().flatten().collect::<Vec<_>>().join("\n")
    }
}

fn signed(gain: f64) -> String {
    let sign = if gain > 0.0 { "+" } else { "" };
    format!("{sign}{}", fmt_figure(gain))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_waits_are_not_counted_down() {
        let words = |seconds, next| state_words(&AdvisorState::WaitingForLimit { seconds, next });
        assert_eq!(words(2, None), LOOKING);
        assert_eq!(words(8, Some((3, 10))), "Trying 3 of 10\u{2026}");
        assert_eq!(
            words(80, Some((3, 10))),
            "Trying 3 of 10\u{2026} continues in 80 s"
        );
    }
}
