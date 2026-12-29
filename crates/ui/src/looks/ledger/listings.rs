//! The table of offers, and what can be done with each one.

use egui::{pos2, vec2, Align, Color32, Id, Rect, Response, Sense, Shape, Stroke, Ui};
use egui_phosphor::regular as ph;
use serde_json::Value;
use trade_api::Presence;

use super::Screens;
use crate::looks::common::actions::send_chat_to_poe2;
use crate::looks::common::coins;
use crate::model::{fmt_amount, Phase};
use crate::pages::{Page, Pager, UNPRICED_PAGE};

use super::amount::UNDER_FIGURE;
use super::item_card::{item_preview, show_preview};
use super::paper::{
    bold, button, button_width, caption, form, icon, lines_of, rule, seed, set, set_block, set_cut,
    stamp, stamp_width, tip, tip_on, typed, wide, with_alpha, MARGIN, ROW_H,
};
use super::theme::{active, legible, mix};
use super::{Asked, TABLE_HEAD_H};

const FIGURE_X: f32 = 76.0;
const DOT_X: f32 = 154.0;
const SELLER_X: f32 = 166.0;
const PAGES_X: f32 = 282.0;
const AGE_X: f32 = 384.0;
const ICONS_X: f32 = 404.0;
const ICON_STEP: f32 = 23.5;

pub(super) struct Offer<'a> {
    pub(super) price: Option<(f64, &'a str)>,
    pub(super) presence: Presence,
    pub(super) seller: &'a str,
    pub(super) note: Option<String>,
    pub(super) indexed: Option<&'a str>,
    pub(super) whisper: Option<&'a str>,
    pub(super) character: Option<&'a str>,
    pub(super) hideout_token: Option<&'a str>,
    pub(super) item: Option<&'a Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum State {
    Corrupted,
    Unidentified,
    Mirrored,
    Sanctified,
}

impl State {
    pub(super) fn word(self) -> &'static str {
        match self {
            State::Corrupted => "Corrupted",
            State::Unidentified => "Unidentified",
            State::Mirrored => "Mirrored",
            State::Sanctified => "Sanctified",
        }
    }

    fn short(self) -> &'static str {
        match self {
            State::Corrupted => "Corr",
            State::Unidentified => "Unid",
            State::Mirrored => "Mirr",
            State::Sanctified => "Sanct",
        }
    }

    pub(super) fn ink(self, light: bool) -> Color32 {
        let (r, g, b) = match (self, light) {
            (State::Corrupted, true) => (0xb0, 0x24, 0x1c),
            (State::Corrupted, false) => (0xff, 0x8a, 0x80),
            (State::Unidentified, true) => (0x4a, 0x4c, 0x55),
            (State::Unidentified, false) => (0xd2, 0xd4, 0xdc),
            (State::Mirrored, true) => (0x1f, 0x4a, 0xb0),
            (State::Mirrored, false) => (0x9d, 0xb8, 0xff),
            (State::Sanctified, true) => (0x72, 0x25, 0x9a),
            (State::Sanctified, false) => (0xdc, 0xa8, 0xff),
        };
        Color32::from_rgb(r, g, b)
    }
}

/// Field names follow the trade item schema, where mirrored items are `duplicated`.
pub(super) fn listing_states(item: &Value) -> Vec<State> {
    let flag = |k: &str| item.get(k).and_then(Value::as_bool);
    let mut out = Vec::new();
    if flag("corrupted") == Some(true) {
        out.push(State::Corrupted);
    }
    // The field is present and `false` on unidentified items.
    if flag("identified") == Some(false) {
        out.push(State::Unidentified);
    }
    if flag("duplicated") == Some(true) || flag("mirrored") == Some(true) {
        out.push(State::Mirrored);
    }
    if flag("sanctified") == Some(true) {
        out.push(State::Sanctified);
    }
    out
}

pub(super) struct Hovered {
    index: usize,
    row: Rect,
    cut_currency: Option<Response>,
}

impl Screens<'_> {
    pub(super) fn listings_sheet(&self, ui: &mut Ui, r: Rect, asked: &mut Asked) {
        let median = match &self.app.phase {
            Phase::Done(pc) => self.app.asking_price(pc),
            _ => None,
        };
        let pager = self.app.pager();
        let (listings, note, failed) = match self.app.shown_page() {
            Page::Listings(listings) if listings.is_empty() && pager.is_some() => {
                (listings, Some(UNPRICED_PAGE.to_string()), false)
            }
            Page::Listings(listings) => (listings, None, false),
            Page::Loading(text) => (Vec::new(), Some(text), false),
            Page::Failed(text) => (Vec::new(), Some(text), true),
        };
        let offers: Vec<Offer> = listings
            .into_iter()
            .map(|e| {
                let l = &e.listing;
                Offer {
                    price: l.price.as_ref().map(|p| (p.amount, p.currency.as_str())),
                    presence: l.account.presence(),
                    seller: &l.account.name,
                    note: None,
                    indexed: l.indexed.as_deref(),
                    whisper: l.whisper.as_deref(),
                    character: l.account.last_character_name.as_deref(),
                    hideout_token: l.hideout_token.as_deref(),
                    item: Some(&e.item),
                }
            })
            .collect();
        let done = matches!(self.app.phase, Phase::Done(_)) && note.is_none();
        let usual = median.as_ref().map(|p| p.currency.as_str());
        let hovered = table(ui, r, &offers, usual, done, asked);
        if let Some(pager) = &pager {
            pages(ui, r.with_max_y(r.top() + TABLE_HEAD_H), pager, asked);
            if let Some(note) = note {
                page_note(ui, r, pager, &note, failed, asked);
            }
        }
        let Some(hovered) = hovered else { return };
        let offer = &offers[hovered.index];
        let Some(item) = offer.item else { return };
        let seller = offer.seller;
        let listed = match offer.indexed.and_then(age) {
            Some(age) if age == "now" => format!("Listed just now by {seller}"),
            Some(age) => format!("Listed {age} ago by {seller}"),
            None => format!("Listed by {seller}"),
        };
        // The slip can cover the big figure, so it repeats it.
        let median = median.map_or(String::new(), |p| {
            format!(
                "{} {} {}",
                self.app.pricing_name(),
                fmt_amount(p.amount),
                p.currency
            )
        });
        let figure = r.top() - UNDER_FIGURE;
        let row = hovered.row;
        let below = show_preview(ui, row, figure, &item_preview(item), [&listed, &median]);
        if let (Some(cell), Some((_, currency))) = (hovered.cut_currency, offer.price) {
            tip_on(ui, &cell, currency, !below);
        }
    }
}

fn pages(ui: &Ui, head: Rect, pager: &Pager, asked: &mut Asked) {
    let t = active();
    let ground = mix(t.sheets[0].to_opaque(), t.form, 0.17);
    let half = wide(ui, &pager.widest(), bold(11.5)) / 2.0 + 14.0;
    let mid = head.left() + PAGES_X;
    let at = pos2(mid, head.bottom() - 7.0);
    let range = pager.range();
    set(ui, at, Align::Center, &range, bold(11.5), t.ink);
    for (x, glyph, to, hint) in [
        (mid - half, ph::CARET_LEFT, pager.back(), "Previous page"),
        (
            mid + half,
            ph::CARET_RIGHT,
            pager.next(),
            &pager.next_help(),
        ),
    ] {
        let center = pos2(x, head.center().y);
        let id = Id::unique(("page", glyph));
        let response = if to.is_some() {
            icon(ui, center, id, glyph, 14.0, t.form, ground)
        } else {
            let faint = with_alpha(t.form, 0.35);
            let align = egui::Align2::CENTER_CENTER;
            ui.painter().text(center, align, glyph, form(14.0), faint);
            let dead = Rect::from_center_size(center, vec2(22.0, 22.0));
            ui.interact(dead, id, Sense::hover())
        };
        tip(ui, &response, hint);
        if response.clicked() {
            asked.page = to;
        }
    }
}

fn page_note(ui: &Ui, r: Rect, pager: &Pager, note: &str, failed: bool, asked: &mut Asked) {
    let t = active();
    let color = if failed { t.red } else { t.ink };
    let width = r.width() - 2.0 * MARGIN - 20.0;
    let lines = lines_of(ui, note, form(13.5), width, 3);
    let left = if lines > 1 {
        r.left() + MARGIN + 10.0
    } else {
        r.center().x - wide(ui, note, form(13.5)) / 2.0
    };
    let at = pos2(left, r.top() + TABLE_HEAD_H + ROW_H * 3.6);
    let words = set_block(ui, at, note, form(13.5), color, width, 3);
    if failed {
        let size = vec2(button_width(ui, "Try again"), 26.0);
        let spot = pos2(r.center().x, words.bottom() + 24.0);
        let spot = Rect::from_center_size(spot, size);
        if button(ui, spot, Id::unique("retry-page"), "Try again", false).clicked() {
            asked.page = Some(pager.page);
        }
    }
}

pub(super) fn table(
    ui: &mut Ui,
    r: Rect,
    offers: &[Offer],
    usual: Option<&str>,
    done: bool,
    asked: &mut Asked,
) -> Option<Hovered> {
    let t = active();
    let head = r.with_max_y(r.top() + TABLE_HEAD_H);
    head_strip(ui, head);
    let y = head.bottom() - 7.0;
    let at = |x: f32| pos2(r.left() + x, y);
    caption(ui, at(FIGURE_X), Align::Max, "Price");
    caption(ui, at(SELLER_X), Align::Min, "Seller");
    if offers.iter().any(|o| o.indexed.is_some()) {
        caption(ui, at(AGE_X), Align::Max, "Age");
    }
    let rows = ((r.bottom() - head.bottom()) / ROW_H).floor() as usize;
    let line = |i: usize| {
        let y = head.bottom() + i as f32 * ROW_H;
        Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), ROW_H))
    };
    let pointer = ui.input(|i| i.pointer.any_down());
    let mut hovered = None;
    for i in 0..rows {
        let row = line(i);
        let offer = offers.get(i);
        let hot = offer.is_some() && ui.rect_contains_pointer(row) && ui.ui_contains_pointer();
        if hot {
            ui.painter().rect_filled(row, 0.0, t.field);
        } else if i % 2 == 1 {
            ui.painter().rect_filled(row, 0.0, with_alpha(t.form, 0.09));
        }
        if let Some(offer) = offer {
            let cut_currency = offer_row(ui, row, i, offer, usual, hot, asked);
            let reading = row.with_max_x(r.left() + ICONS_X - 12.0);
            if hot && ui.rect_contains_pointer(reading) {
                hovered = Some(Hovered {
                    index: i,
                    row,
                    cut_currency,
                });
            }
        }
    }
    if done && offers.len() < rows {
        strike_out(ui, line(offers.len()).union(line(rows - 1)));
    }
    hovered.filter(|_| !pointer)
}

pub(super) fn head_strip(ui: &Ui, r: Rect) {
    let t = active();
    ui.painter().rect_filled(r, 0.0, with_alpha(t.form, 0.17));
    rule(ui, r.left()..=r.right(), r.top(), 1.0);
}

fn strike_out(ui: &Ui, r: Rect) {
    let t = active();
    let (l, right) = (r.left() + MARGIN + 4.0, r.right() - MARGIN - 4.0);
    let points = vec![
        pos2(l, r.top() + 12.0),
        pos2(right, r.top() + 12.0),
        pos2(l, r.bottom() - 10.0),
        pos2(right, r.bottom() - 10.0),
    ];
    if r.height() < 40.0 {
        return;
    }
    let ink = Stroke::new(1.2_f32, with_alpha(t.form, 0.5));
    ui.painter().add(Shape::line(points, ink));
}

fn offer_row(
    ui: &Ui,
    row: Rect,
    index: usize,
    offer: &Offer,
    usual: Option<&str>,
    hot: bool,
    asked: &mut Asked,
) -> Option<Response> {
    let t = active();
    let ground = if hot {
        t.field
    } else {
        t.sheets[0].to_opaque()
    };
    let (ink, soft) = if hot {
        (t.field_ink, t.field_soft)
    } else {
        (t.ink, t.soft)
    };
    let away = offer.presence == Presence::Offline;
    let y = row.top() + 16.5;
    let at = |x: f32| pos2(row.left() + x, y);
    let mut cut_currency = None;
    if let Some((amount, currency)) = offer.price {
        // The second ribbon colour: this price isn't in the currency of the median.
        let odd = usual.is_some_and(|u| u != currency);
        let color = if odd {
            legible(t.price, ground, 4.5)
        } else {
            ink
        };
        let figure = fmt_amount(amount);
        let coin = pos2(row.left() + 23.0, row.center().y);
        coins::paint(ui.painter(), coin, 19.0, currency);
        let size = coins::fitting(ui.painter(), &figure, 16.0, FIGURE_X - 36.0, typed);
        let figure_x = FIGURE_X.max(36.0 + wide(ui, &figure, typed(size)));
        set(ui, at(figure_x), Align::Max, &figure, typed(size), color);
        let width = DOT_X - figure_x - 18.0;
        let mut size = 13.5;
        while size > 10.0 && wide(ui, currency, typed(size)) > width {
            size -= 0.5;
        }
        let name = at(figure_x + 7.0);
        let (name, cut) = set_cut(ui, name, currency, typed(size), color, width);
        if cut {
            let cell = Rect::from_x_y_ranges(name.x_range(), row.y_range());
            cut_currency = Some(ui.interact(cell, Id::unique(("currency", index)), Sense::hover()));
        }
    } else {
        set(ui, at(FIGURE_X), Align::Max, "no price", form(12.0), soft);
    }

    presence_mark(
        ui,
        pos2(row.left() + DOT_X, row.center().y),
        offer.presence,
        hot,
    );
    let (name, _) = offer.seller.split_once('#').unwrap_or((offer.seller, ""));
    let ages = if offer.indexed.is_some() { 30.0 } else { 0.0 };
    let word = match offer.presence {
        Presence::Online => "",
        Presence::Afk => "AFK",
        Presence::Offline => "offline",
    };
    let states = offer.item.map_or_default(listing_states);
    let mut kept: f32 = ages + 2.0;
    kept += states
        .iter()
        .map(|s| stamp_width(ui, s.short(), 9.5) + 5.0)
        .sum::<f32>();
    if !word.is_empty() {
        kept += wide(ui, word, form(11.5)) + 6.0;
    }
    if let Some(note) = &offer.note {
        kept += wide(ui, note, form(11.5)) + 6.0;
    }
    let limit = AGE_X - kept - SELLER_X - 4.0;
    let color = if away { soft } else { ink };
    let (seller, _) = set_cut(ui, at(SELLER_X), name, typed(14.0), color, limit);
    let mut x = seller.right() - row.left() + 6.0;
    if !word.is_empty() {
        x = set(ui, at(x), Align::Min, word, form(11.5), soft).right() - row.left() + 6.0;
    }
    if let Some(note) = &offer.note {
        set(ui, at(AGE_X), Align::Max, note, form(11.5), soft);
    }
    if let Some(age) = offer.indexed.and_then(age) {
        set(ui, at(AGE_X), Align::Max, &age, form(12.0), soft);
    }

    let space = AGE_X - ages - x;
    let words: Vec<&str> = if states.len() == 1 && stamp_width(ui, states[0].word(), 9.5) <= space {
        vec![states[0].word()]
    } else {
        states.iter().map(|s| s.short()).collect()
    };
    let mut right = AGE_X - ages - 2.0;
    for (state, word) in states.iter().zip(words).rev() {
        let width = stamp_width(ui, word, 9.5);
        let tilt = if index.is_multiple_of(2) { -3.5 } else { 3.0 };
        let center = pos2(row.left() + right - width / 2.0, row.center().y);
        let color = legible(state.ink(t.light), ground, 4.5);
        stamp(ui, center, word, 9.5, tilt, color);
        right -= width + 5.0;
    }
    actions(ui, row, offer, hot, asked);
    cut_currency
}

fn presence_mark(ui: &Ui, center: egui::Pos2, presence: Presence, hot: bool) {
    let t = active();
    let ring = if hot { t.field_soft } else { t.soft };
    match presence {
        Presence::Online => {
            ui.painter().circle_filled(center, 4.2, t.online);
        }
        Presence::Afk => {
            let clip = Rect::from_min_max(center - vec2(6.0, 6.0), center + vec2(0.0, 6.0));
            ui.painter()
                .with_clip_rect(clip.intersect(ui.clip_rect()))
                .circle_filled(center, 4.0, t.online);
            ui.painter()
                .circle_stroke(center, 3.6, Stroke::new(1.3_f32, t.online));
        }
        Presence::Offline => {
            ui.painter()
                .circle_stroke(center, 3.6, Stroke::new(1.3_f32, ring));
        }
    }
}

fn actions(ui: &Ui, row: Rect, offer: &Offer, hot: bool, asked: &mut Asked) {
    let t = active();
    let ground = if hot {
        t.field
    } else {
        t.sheets[0].to_opaque()
    };
    let ink = legible(t.form, ground, 4.5);
    let ready = if hot { ink } else { mix(ink, ground, 0.42) };
    let missing = mix(ink, ground, 0.8);
    let at = |slot: u8| {
        pos2(
            row.left() + ICONS_X + f32::from(slot) * ICON_STEP,
            row.center().y,
        )
    };
    let id = |slot: u8| Id::unique(("offer", seed(offer.seller), row.top() as i32, slot));

    let mut chat = |slot: u8, glyph: &str, command: Option<String>, say: &str, hint: String| {
        let Some(command) = command else {
            let dead = Rect::from_center_size(at(slot), vec2(20.0, 20.0));
            let response = ui.interact(dead, id(slot), Sense::hover());
            ui.painter().text(
                at(slot),
                egui::Align2::CENTER_CENTER,
                glyph,
                form(15.0),
                missing,
            );
            tip(ui, &response, &hint);
            return;
        };
        let response = icon(ui, at(slot), id(slot), glyph, 15.0, ready, ground);
        tip(ui, &response, &hint);
        if response.clicked() {
            send_chat_to_poe2(command);
            asked.said = Some(say.to_string());
        }
    };
    let seller = offer.seller;
    let hint = |name: &str, on: bool, why: &str| {
        if on {
            format!("{name} (sends in POE2)")
        } else {
            format!("{name} ({why})")
        }
    };
    chat(
        0,
        ph::CHAT_CIRCLE_DOTS,
        offer.whisper.map(str::to_string),
        &format!("whisper to {seller}"),
        hint("Whisper", offer.whisper.is_some(), "unavailable"),
    );
    let known = offer.character.is_some();
    let invite = offer.character.map(|c| format!("/invite {c}"));
    chat(
        1,
        ph::USER_PLUS,
        invite.clone(),
        &invite.unwrap_or_default(),
        hint("Invite", known, "no character name"),
    );
    let trade = offer.character.map(|c| format!("/tradewith {c}"));
    chat(
        2,
        ph::HANDSHAKE,
        trade.clone(),
        &trade.unwrap_or_default(),
        hint("Trade", known, "no character name"),
    );
    // `/hideout <stranger>` is rejected by the game, so there is no fallback without a token.
    if let Some(token) = offer.hideout_token {
        let response = icon(ui, at(3), id(3), ph::HOUSE, 15.0, ready, ground);
        tip(
            ui,
            &response,
            "Teleport to seller's hideout (Instant Buyout)",
        );
        if response.clicked() {
            asked.teleport = Some(token.to_string());
            asked.said = Some(format!("teleport to {seller}"));
        }
    }
}

pub(super) fn heading(ui: &Ui, at: egui::Pos2, text: &str) {
    set(ui, at, Align::Min, text, bold(12.5), active().form);
}

fn unix_seconds(timestamp: &str) -> Option<i64> {
    let (date, time) = timestamp.split_once('T')?;
    let mut date = date.splitn(3, '-').map(str::parse::<i64>);
    let (y, m, d) = (date.next()?.ok()?, date.next()?.ok()?, date.next()?.ok()?);
    let mut time = time.get(..8)?.splitn(3, ':').map(str::parse::<i64>);
    let (hh, mm, ss) = (time.next()?.ok()?, time.next()?.ok()?, time.next()?.ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let year = y - era * 400;
    let day = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = era * 146_097 + year * 365 + year / 4 - year / 100 + day - 719_468;
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss)
}

fn age(timestamp: &str) -> Option<String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some(fmt_age(now as i64 - unix_seconds(timestamp)?))
}

fn fmt_age(seconds: i64) -> String {
    match seconds {
        i64::MIN..60 => "now".to_string(),
        60..3600 => format!("{}m", seconds / 60),
        3600..86_400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::{fmt_age, listing_states, unix_seconds, State};
    use serde_json::json;

    #[test]
    fn states_come_from_the_trade_flags() {
        let of = |item| listing_states(&item);
        assert_eq!(of(json!({"identified": true})), []);
        assert_eq!(
            of(json!({"identified": false, "corrupted": true})),
            [State::Corrupted, State::Unidentified]
        );
        assert_eq!(of(json!({"duplicated": true})), [State::Mirrored]);
        assert_eq!(of(json!({"sanctified": true})), [State::Sanctified]);
        assert_eq!(of(json!({})), []);
    }

    #[test]
    fn listing_ages_use_the_largest_whole_unit() {
        assert_eq!(unix_seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix_seconds("2000-02-29T12:00:01Z"), Some(951_825_601));
        assert_eq!(unix_seconds("2026-13-25T10:58:00Z"), None);
        assert_eq!(unix_seconds("yesterday"), None);
        let ages = [-5, 59, 60, 3599, 3600, 86_399, 200_000].map(fmt_age);
        assert_eq!(ages, ["now", "now", "1m", "59m", "1h", "23h", "2d"]);
    }
}
