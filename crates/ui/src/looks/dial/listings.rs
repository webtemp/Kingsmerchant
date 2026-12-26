use egui::{pos2, vec2, Align2, Color32, CursorIcon, Id, Rect, Sense, Stroke, Ui};
use egui_phosphor::regular as ph;
use trade_api::{Presence, ResultEntry};

use crate::looks::common::actions::send_chat_to_poe2;

use super::figures::{brief, short_age};
use super::gauge::{parked, Scale, Side};
use super::kit::{bold, fit, lamp, line, mix, put, regular, tip};
use super::theme::{ink, WARN};
use super::Plan;
use crate::looks::common::coins;

const GROUP_GAP: f32 = 6.0;

pub(super) struct Offer {
    pub(super) price: Option<(f64, String)>,
    pub(super) presence: Presence,
    pub(super) seller: String,
    pub(super) note: String,
    pub(super) whisper: Option<String>,
    pub(super) character: Option<String>,
    /// Instant Buyout teleport token; turns Hideout into a one-click teleport.
    pub(super) hideout_token: Option<String>,
    pub(super) states: Vec<ListingState>,
}

#[derive(Clone, Copy)]
pub(super) enum ListingState {
    Corrupted,
    Unidentified,
    Mirrored,
    Sanctified,
}

impl ListingState {
    pub(super) fn label(self) -> &'static str {
        match self {
            ListingState::Corrupted => "corrupted",
            ListingState::Unidentified => "unid",
            ListingState::Mirrored => "mirrored",
            ListingState::Sanctified => "sanctified",
        }
    }

    pub(super) fn color(self) -> Color32 {
        match self {
            ListingState::Corrupted => Color32::from_rgb(0xff, 0x7b, 0x6e),
            ListingState::Unidentified => Color32::from_rgb(0xd6, 0xd6, 0xde),
            ListingState::Mirrored => Color32::from_rgb(0x9a, 0xb8, 0xff),
            ListingState::Sanctified => Color32::from_rgb(0xd0, 0xa6, 0xff),
        }
    }
}

/// Notable states of a listing's item, read from the result JSON. Field names
/// follow the PoE trade item schema (mirrored items are flagged `duplicated`);
/// `sanctified` is best-effort and may need the real key confirmed.
pub(super) fn listing_states(item: &serde_json::Value) -> Vec<ListingState> {
    let flag = |k: &str| {
        item.get(k)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    };
    let mut out = Vec::new();
    if flag("corrupted") {
        out.push(ListingState::Corrupted);
    }
    // The field is present and `false` on unidentified items.
    if item.get("identified").and_then(serde_json::Value::as_bool) == Some(false) {
        out.push(ListingState::Unidentified);
    }
    if flag("duplicated") || flag("mirrored") {
        out.push(ListingState::Mirrored);
    }
    if flag("sanctified") {
        out.push(ListingState::Sanctified);
    }
    out
}

pub(super) fn offer(e: &ResultEntry) -> Offer {
    let l = &e.listing;
    Offer {
        price: l.price.as_ref().map(|p| (p.amount, p.currency.clone())),
        presence: l.account.presence(),
        seller: l.account.name.clone(),
        note: l.indexed.as_deref().and_then(short_age).unwrap_or_default(),
        whisper: l.whisper.clone(),
        character: l.account.last_character_name.clone(),
        hideout_token: l.hideout_token.clone(),
        states: listing_states(&e.item),
    }
}

pub(super) fn short_unit(currency: &str) -> &str {
    match currency {
        "exalted" | "Exalted" => "ex",
        "divine" | "Divine" => "div",
        other => other,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Seat {
    OnScale,
    Above,
    Below,
}

pub(super) fn seat(offers: &[Offer], unit: &str) -> Vec<(usize, Seat)> {
    let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
    for (i, o) in offers.iter().enumerate() {
        let currency = o.price.as_ref().map_or("", |p| p.1.as_str());
        match groups.iter_mut().find(|g| g.0 == currency) {
            Some(g) => g.1.push(i),
            None => groups.push((currency, vec![i])),
        }
    }
    let rank = |g: &[usize]| g.iter().sum::<usize>() as f64 / g.len() as f64;
    let own = groups
        .iter()
        .find(|g| g.0 == unit)
        .map_or(-1.0, |g| rank(&g.1));
    groups.sort_by(|a, b| rank(&b.1).total_cmp(&rank(&a.1)));
    let amount = |i: usize| offers[i].price.as_ref().map_or(0.0, |p| p.0);
    let mut out = Vec::new();
    for (currency, mut members) in groups {
        let seat = if currency == unit {
            Seat::OnScale
        } else if rank(&members) > own {
            Seat::Above
        } else {
            Seat::Below
        };
        members.sort_by(|a, b| amount(*b).total_cmp(&amount(*a)).then(b.cmp(a)));
        out.extend(members.into_iter().map(|i| (i, seat)));
    }
    out
}

#[derive(Default)]
pub(super) struct Pressed {
    pub(super) copied: Option<String>,
    pub(super) teleport: Option<String>,
}

pub(super) struct Market<'a> {
    pub(super) offers: &'a [Offer],
    pub(super) unit: &'a str,
    pub(super) scale: Option<Scale>,
    pub(super) open: f32,
    pub(super) first: bool,
}

impl Market<'_> {
    pub(super) fn show(&self, ui: &Ui, plan: &Plan, pressed: &mut Pressed) -> Option<usize> {
        let seats = if self.first {
            seat(self.offers, self.unit)
        } else {
            self.seat_further()
        };
        let changes = seats.windows(2).filter(|w| w[0].1 != w[1].1).count();
        let height = seats.len() as f32 * plan.row_h + changes as f32 * GROUP_GAP;
        let mut y = plan.dial.c.y - height / 2.0 + plan.row_h / 2.0;
        let mut rows = Vec::with_capacity(seats.len());
        for (n, (i, seat)) in seats.iter().enumerate() {
            if n > 0 && seats[n - 1].1 != *seat {
                y += GROUP_GAP;
            }
            rows.push((*i, *seat, plan.right_row(y)));
            y += plan.row_h;
        }
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let free = !ui.memory(egui::Memory::any_popup_open);
        let over = pointer.filter(|_| free).and_then(|p| {
            rows.iter()
                .find(|(_, _, r)| r.contains(p))
                .map(|(i, ..)| *i)
                .or_else(|| self.mark_under(plan, &rows, p))
        });
        for (i, seat, rect) in &rows {
            self.lead(ui, plan, (*i, *seat), *rect, over == Some(*i));
        }
        for (i, _, rect) in &rows {
            row(ui, &self.offers[*i], *rect, over == Some(*i), pressed);
        }
        over
    }

    // The dial is drawn for the first page, so most listings after it are off its top end.
    fn seat_further(&self) -> Vec<(usize, Seat)> {
        let top = self.scale.map_or(0.0, |s| s.ends().1);
        let fits = |i: usize| {
            let price = self.offers[i].price.as_ref();
            price.is_some_and(|(amount, unit)| unit == self.unit && *amount <= top)
        };
        let (on, off): (Vec<usize>, Vec<usize>) =
            (0..self.offers.len()).rev().partition(|i| fits(*i));
        let off = off.into_iter().map(|i| (i, Seat::Above));
        off.chain(on.into_iter().map(|i| (i, Seat::OnScale)))
            .collect()
    }

    fn angle(&self, i: usize, seat: Seat) -> f32 {
        match (seat, &self.scale, &self.offers[i].price) {
            (Seat::OnScale, Some(scale), Some((amount, _))) => scale.angle(*amount) * self.open,
            (Seat::Below, ..) => parked(false),
            _ => parked(true),
        }
    }

    fn mark_under(
        &self,
        plan: &Plan,
        rows: &[(usize, Seat, Rect)],
        p: egui::Pos2,
    ) -> Option<usize> {
        let dial = &plan.dial;
        let r = (p - dial.c).length();
        if p.x < dial.c.x || r < dial.face() - 14.0 || r > dial.r + 6.0 {
            return None;
        }
        let at = dial.angle_of(p);
        let off = |(i, seat, _): &&(usize, Seat, Rect)| (self.angle(*i, *seat) - at).abs();
        rows.iter()
            .filter(|(_, seat, _)| *seat == Seat::OnScale)
            .min_by(|a, b| off(a).total_cmp(&off(b)))
            .filter(|row| off(row) < 0.06)
            .map(|(i, ..)| *i)
    }

    fn lead(&self, ui: &Ui, plan: &Plan, (i, seat): (usize, Seat), rect: Rect, hot: bool) {
        let ink = ink();
        let p = ui.painter();
        let angle = self.angle(i, seat);
        let from = plan.dial.at(Side::Right, angle, plan.dial.r + 1.0);
        let to = pos2(rect.left() + 3.0, rect.center().y);
        let color = if hot {
            ink.mark
        } else {
            mix(ink.face, ink.mark, 0.48)
        };
        let stroke = Stroke::new(if hot { 2.0_f32 } else { 1.0 }, color);
        if seat == Seat::OnScale {
            plan.dial.paint_mark(p, Side::Right, angle, hot);
            p.line_segment([from, to], stroke);
        } else {
            p.extend(egui::Shape::dashed_line(&[from, to], stroke, 3.0, 4.0));
        }
    }
}

fn row(ui: &Ui, o: &Offer, rect: Rect, hot: bool, pressed: &mut Pressed) {
    let ink = ink();
    let p = ui.painter();
    if hot {
        let wash = Rect::from_min_max(rect.left_top() + vec2(3.0, 0.0), rect.max);
        p.rect_filled(wash, 5.0, ink.faint);
    }
    let y = rect.center().y;
    let offline = o.presence == Presence::Offline;
    let body = if offline { ink.dim } else { ink.mark };
    let mut x = rect.left() + 9.0;
    let figure = match &o.price {
        Some((amount, currency)) => {
            coins::paint(p, pos2(x + 9.0, y), 18.0, currency);
            x += 22.0;
            brief(*amount)
        }
        None => "unpriced".to_string(),
    };
    let room = rect.left() + 73.0 - x;
    let size = coins::fitting(p, &figure, 15.0, room, bold);
    put(
        p,
        Align2::LEFT_CENTER,
        pos2(x, y),
        line(ui, figure, bold(size), body),
    );
    let name_x = rect.left() + 90.0;
    let lit = match o.presence {
        Presence::Online => Some(ink.online),
        Presence::Afk => Some(WARN),
        Presence::Offline => None,
    };
    lamp(p, pos2(name_x - 10.0, y), lit);

    let mut right = rect.right() - 4.0;
    if hot {
        right = actions(ui, o, rect, pressed);
    } else {
        let note = put(
            p,
            Align2::RIGHT_CENTER,
            pos2(right, y),
            line(ui, o.note.clone(), regular(12.5), ink.dim),
        );
        right = note.left().min(right - 24.0) - 8.0;
        if o.hideout_token.is_some() {
            let house = line(ui, ph::HOUSE, regular(14.0), ink.dim);
            let at = pos2(rect.right() - 42.0, y);
            right = put(p, Align2::CENTER_CENTER, at, house).left() - 7.0;
        }
    }
    let mut tags: Vec<(&str, Color32)> = Vec::new();
    if !hot {
        tags.extend(o.states.iter().map(|s| (s.label(), s.color())));
    }
    match o.presence {
        Presence::Afk => tags.push(("afk", WARN)),
        Presence::Offline => tags.push(("offline", ink.dim)),
        Presence::Online => {}
    }
    for (word, color) in tags {
        let word = line(ui, word, regular(12.5), color);
        right = put(p, Align2::RIGHT_CENTER, pos2(right, y), word).left() - 8.0;
    }
    let name = o.seller.split('#').next().unwrap_or(&o.seller);
    put(
        p,
        Align2::LEFT_CENTER,
        pos2(name_x, y),
        fit(ui, name, regular(13.5), body, right - name_x),
    );
}

fn actions(ui: &Ui, o: &Offer, rect: Rect, pressed: &mut Pressed) -> f32 {
    let name = o.seller.split('#').next().unwrap_or(&o.seller);
    let mut x = rect.right() - 15.0;
    let mut key = |icon: &str, word: &str, ready: bool| {
        let at = pos2(x, rect.center().y);
        x -= 27.0;
        action_key(ui, at, icon, &format!("{word} {name}"), ready)
    };
    let command = |verb: &str| o.character.as_ref().map(|c| format!("{verb} {c}"));
    let trade = command("/tradewith");
    if key(ph::HANDSHAKE, "Trade with", trade.is_some()) {
        if let Some(cmd) = trade {
            send_chat_to_poe2(cmd.clone());
            pressed.copied = Some(cmd);
        }
    }
    // Second from the right: exactly where the resting row draws the house.
    if let Some(token) = &o.hideout_token {
        if key(ph::HOUSE, "Teleport to the hideout of", true) {
            pressed.teleport = Some(token.clone());
            pressed.copied = Some(format!("teleport to {}", o.seller));
        }
    }
    let invite = command("/invite");
    if key(ph::USER_PLUS, "Invite", invite.is_some()) {
        if let Some(cmd) = invite {
            send_chat_to_poe2(cmd.clone());
            pressed.copied = Some(cmd);
        }
    }
    if key(ph::CHAT_CIRCLE_DOTS, "Whisper", o.whisper.is_some()) {
        if let Some(w) = &o.whisper {
            send_chat_to_poe2(w.clone());
            pressed.copied = Some(format!("whisper to {}", o.seller));
        }
    }
    x + 7.0
}

fn action_key(ui: &Ui, at: egui::Pos2, icon: &str, word: &str, ready: bool) -> bool {
    let ink = ink();
    let rect = Rect::from_center_size(at, vec2(26.0, 22.0));
    let resp = ui.interact(rect, Id::new(("action", icon, word)), Sense::click());
    let (fill, color) = match (ready, resp.hovered()) {
        (true, true) => (ink.accent, ink.dial),
        (true, false) => (mix(ink.face, ink.mark, 0.36), ink.mark),
        (false, _) => (Color32::TRANSPARENT, mix(ink.face, ink.mark, 0.45)),
    };
    ui.painter().rect_filled(rect.shrink(1.0), 5.0, fill);
    put(
        ui.painter(),
        Align2::CENTER_CENTER,
        at,
        line(ui, icon, regular(16.0), color),
    );
    if ready {
        tip(ui, &resp, word);
    } else {
        tip(ui, &resp, format!("{word}: not possible for this listing"));
    }
    if ready && resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    ready && resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offers(prices: &[(f64, &str)]) -> Vec<Offer> {
        let offer = |(amount, currency): &(f64, &str)| Offer {
            price: Some((*amount, (*currency).to_string())),
            presence: Presence::Online,
            seller: String::new(),
            note: String::new(),
            whisper: None,
            character: None,
            hideout_token: None,
            states: Vec::new(),
        };
        prices.iter().map(offer).collect()
    }

    #[test]
    fn other_currencies_sit_at_the_end_the_trade_site_ranked_them() {
        let dear = offers(&[
            (12.0, "ex"),
            (25.0, "ex"),
            (1.0, "div"),
            (45.0, "c"),
            (3.0, "div"),
        ]);
        let got = seat(&dear, "ex");
        assert_eq!(
            got,
            [
                (4, Seat::Above),
                (2, Seat::Above),
                (3, Seat::Above),
                (1, Seat::OnScale),
                (0, Seat::OnScale)
            ]
        );
        let cheap = offers(&[(5.0, "c"), (12.0, "ex"), (25.0, "ex")]);
        assert_eq!(seat(&cheap, "ex").last(), Some(&(0, Seat::Below)));
    }

    #[test]
    fn later_pages_leave_the_dial_at_its_top_end() {
        let offers = offers(&[(26.0, "ex"), (45.0, "c"), (90.0, "ex"), (1.0, "div")]);
        let market = Market {
            offers: &offers,
            unit: "ex",
            scale: Scale::around(19.0, [12.0, 30.0].into_iter()),
            open: 1.0,
            first: false,
        };
        let got = market.seat_further();
        let above = [3, 2, 1].map(|i| (i, Seat::Above));
        assert_eq!(got[..3], above);
        assert_eq!(got[3..], [(0, Seat::OnScale)]);
    }
}
