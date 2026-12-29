use egui::{pos2, vec2, Align, Color32, CursorIcon, Rect, Sense, Ui, Vec2};
use egui_phosphor::fill as ph;
use trade_api::{Presence, ResultEntry};

use super::item_card::{float_card, listing_facts, listing_states, Facts, CARD};
use super::kit::{self, badge, button, cell, press, small_button, small_width, tip, Kind, SMALL};
use super::paint::{
    body, caps, dusk, fitted, galley, paragraph, put, runs, sans, sort_mark, text, veil, FINE,
    WORDS,
};
use super::theme::{
    accent, active, dim, ground, lighter, line, mix, online, sky, AFK, DANGER, HINT, OFFLINE, TAN,
    TEXT, VALUE, WARN,
};
use super::Screens;
use crate::looks::common::actions::send_chat_to_poe2;
use crate::looks::common::coins;
use crate::looks::common::dropdown;
use crate::looks::common::icons;
use crate::model::{capitalised, epoch_secs, fmt_amount};
use crate::pages::{Page, Pager, UNPRICED_PAGE};
use crate::{CopyStatus, SHOWN};

pub(super) const EDGE: f32 = 12.0;
const BAR: f32 = 8.0;
pub(super) const FACT: f32 = 369.0;
const BOX: f32 = 60.0;
const LINE: f32 = 32.0;
const LISTED: Color32 = Color32::from_rgb(0xfe, 0xf1, 0xc6);

pub(super) struct Money {
    pub(super) amount: f64,
    pub(super) id: String,
    pub(super) name: String,
}

pub(super) struct Row<'a> {
    pub(super) key: &'a str,
    pub(super) price: Option<Money>,
    pub(super) exact: bool,
    pub(super) presence: Presence,
    pub(super) seller: &'a str,
    pub(super) aside: String,
    pub(super) whisper: Option<&'a str>,
    pub(super) character: Option<&'a str>,
    pub(super) hideout_token: Option<&'a str>,
    pub(super) item: Option<&'a serde_json::Value>,
}

#[derive(Default)]
pub(super) struct Acts {
    pub(super) sent: Option<String>,
    pub(super) teleport: Option<String>,
    pub(super) page: Option<usize>,
}

#[derive(Clone, Copy)]
enum Act {
    Hideout,
    Whisper,
    Invite,
    Trade,
}

struct Offer {
    act: Act,
    long: &'static str,
    short: &'static str,
    hint: &'static str,
    enabled: bool,
}

pub(super) fn listed(secs: i64) -> String {
    let (count, unit) = match secs {
        i64::MIN..60 => return "listed just now".to_string(),
        60..3600 => (secs / 60, "minute"),
        3600..86_400 => (secs / 3600, "hour"),
        _ => (secs / 86_400, "day"),
    };
    let many = if count == 1 { "" } else { "s" };
    format!("listed {count} {unit}{many} ago")
}

fn since(indexed: &str) -> Option<String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    Some(listed(now - epoch_secs(indexed)?))
}

fn stripe(i: usize) -> Color32 {
    let base = mix(ground(), sky(), 0.2);
    let grey = Color32::from_gray(0x60);
    mix(base, grey, if i.is_multiple_of(2) { 0.03 } else { 0.11 })
}

fn backdrop(ui: &Ui, rect: Rect, i: usize) {
    let alpha = f32::from(active().ground.a()) / 255.0;
    let shade = lighter(stripe(i), 0.035).gamma_multiply(alpha);
    ui.painter()
        .rect_filled(rect, 0.0, ground().gamma_multiply(alpha));
    dusk(ui.painter(), rect, shade, shade);
}

fn price_bed(ui: &Ui, rect: Rect) {
    ui.painter().rect_filled(rect, 0.0, veil(26));
}

struct Columns {
    picture: Rect,
    card: f32,
    price: Rect,
}

fn columns(row: Rect) -> Columns {
    let card = row.center().x + BAR / 2.0 - CARD / 2.0;
    let side = card - row.left() - BAR - 2.0 * EDGE;
    let column = |left: f32| Rect::from_x_y_ranges(left..=left + side, row.y_range());
    Columns {
        picture: column(row.left() + BAR + EDGE),
        card,
        price: column(card + CARD + EDGE),
    }
}

fn price_box(ui: &Ui, rect: Rect, row: &Row) {
    price_bed(ui, rect);
    let mid = rect.center().x;
    let Some(money) = &row.price else {
        let at = pos2(mid, rect.center().y + 5.0);
        text(
            ui.painter(),
            at,
            Align::Center,
            "No price set",
            caps(WORDS),
            TAN,
        );
        return;
    };
    let label = if row.exact {
        "Exact Price:"
    } else {
        "Asking Price:"
    };
    let at = pos2(mid, rect.top() + 21.0);
    text(ui.painter(), at, Align::Center, label, caps(WORDS), TAN);
    money.show(
        ui,
        pos2(mid, rect.top() + 42.0),
        Align::Center,
        14.0,
        rect.width() - 64.0,
        TAN,
    );
    let mark = rect.right_center() + vec2(-16.0, 0.0);
    sort_mark(ui.painter(), mark);
    let spot = Rect::from_center_size(mark, Vec2::splat(20.0));
    let resp = ui.interact(spot, ui.scope_id().with(("sort", row.key)), Sense::hover());
    tip(ui, &resp, "Cheapest first");
}

impl Money {
    pub(super) fn show(
        &self,
        ui: &Ui,
        at: egui::Pos2,
        align: Align,
        size: f32,
        room: f32,
        color: Color32,
    ) -> f32 {
        let coin = size * 1.6;
        let amount = format!("{}\u{d7}", fmt_amount(self.amount));
        let set = |size: f32| {
            let part = |words: &str| galley(ui.painter(), words, caps(size), color, f32::INFINITY);
            (part(&amount), part(&self.name))
        };
        let mut size = size;
        let (mut number, mut name) = set(size);
        while number.size().x + name.size().x + coin + 8.0 > room && size > 9.0 {
            size -= 0.5;
            (number, name) = set(size);
        }
        let total = number.size().x + name.size().x + coin + 8.0;
        let left = at.x - align.to_factor() * total;
        let base = at.y + size * 0.36;
        let end = put(ui.painter(), pos2(left, base), Align::Min, number).right();
        let at = pos2(end + 4.0 + coin / 2.0, at.y);
        coins::paint(ui.painter(), at, coin, &self.id);
        let at = pos2(at.x + coin / 2.0 + 4.0, base);
        put(ui.painter(), at, Align::Min, name).right()
    }
}

fn presence(row: &Row) -> (&'static str, Color32) {
    match row.presence {
        Presence::Online => ("Online", online()),
        Presence::Afk => ("AFK", AFK),
        Presence::Offline => ("Offline", OFFLINE),
    }
}

fn offers(row: &Row) -> Vec<Offer> {
    let known = row.character.is_some();
    let nameless = "The listing names no character";
    let named = |hint| if known { hint } else { nameless };
    let mut out = Vec::new();
    // `/hideout <stranger>` is rejected by the game, so only token rows get this.
    if row.hideout_token.is_some() {
        out.push(Offer {
            act: Act::Hideout,
            long: "Travel to Hideout",
            short: "Hideout",
            hint: "Teleport to the seller's hideout (Instant Buyout)",
            enabled: true,
        });
    }
    if row.whisper.is_some() || row.hideout_token.is_none() {
        out.push(Offer {
            act: Act::Whisper,
            long: "Direct Whisper",
            short: "Whisper",
            hint: if row.whisper.is_some() {
                "Sends the whisper in the game"
            } else {
                "This listing takes no whisper"
            },
            enabled: row.whisper.is_some(),
        });
    }
    out.push(Offer {
        act: Act::Invite,
        long: "Invite",
        short: "Invite",
        hint: named("Sends /invite in the game"),
        enabled: known,
    });
    out.push(Offer {
        act: Act::Trade,
        long: "Trade",
        short: "Trade",
        hint: named("Sends /tradewith in the game"),
        enabled: known,
    });
    out
}

fn perform(act: Act, row: &Row, out: &mut Acts) {
    let mut command = |word: &str| {
        if let Some(name) = row.character {
            let command = format!("/{word} {name}");
            send_chat_to_poe2(command.clone());
            out.sent = Some(command);
        }
    };
    match act {
        Act::Invite => command("invite"),
        Act::Trade => command("tradewith"),
        Act::Whisper => {
            if let Some(whisper) = row.whisper {
                send_chat_to_poe2(whisper.to_string());
                out.sent = Some(format!("whisper to {}", row.seller));
            }
        }
        Act::Hideout => {
            out.teleport = row.hideout_token.map(str::to_string);
            out.sent = Some(format!("teleport to {}", row.seller));
        }
    }
}

fn offer_button(ui: &Ui, rect: Rect, words: &str, offer: &Offer, row: &Row, out: &mut Acts) {
    let id = ui.scope_id().with((row.key, offer.long));
    let resp = small_button(ui, rect, id, words, offer.enabled);
    tip(ui, &resp, offer.hint);
    if resp.clicked() {
        perform(offer.act, row, out);
    }
}

fn seller_line(ui: &Ui, rect: Rect, row: &Row, aside: &str) {
    let gap = if aside.is_empty() { 0.0 } else { 6.0 };
    let aside = galley(ui.painter(), aside, sans(11.0), LISTED, 170.0);
    let room = rect.width() - aside.size().x - gap - 2.0;
    let name = fitted(ui.painter(), row.seller, body, 15.0, 13.0, accent(), room);
    let cut = name.elided;
    let left = rect.center().x - (name.size().x + gap + aside.size().x) / 2.0;
    let at = pos2(left, rect.center().y + 5.0);
    put(ui.painter(), at + vec2(0.6, 0.0), Align::Min, name.clone());
    let spot = put(ui.painter(), at, Align::Min, name);
    put(
        ui.painter(),
        pos2(spot.right() + gap, at.y),
        Align::Min,
        aside,
    );
    if cut {
        let resp = ui.interact(
            spot,
            ui.scope_id().with(("seller", row.key)),
            Sense::hover(),
        );
        tip(ui, &resp, row.seller);
    }
}

pub(super) fn card_row(ui: &mut Ui, i: usize, row: &Row, out: &mut Acts) {
    let Some(item) = row.item else { return };
    let mut facts = listing_facts(item);
    if let Some(money) = &row.price {
        let kind = if row.exact { "~price" } else { "~b/o" };
        facts = facts.with_note(format!("{kind} {} {}", fmt_amount(money.amount), money.id));
    }
    let card = facts.card(ui.painter(), CARD);
    let height = (card.size.y + 14.0).max(156.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    backdrop(ui, rect, i);
    let Columns {
        picture,
        card: left,
        price,
    } = columns(rect);
    facts.paint(ui.painter(), pos2(left, rect.top() + 7.0), &card);
    facts.picture(ui, picture);

    let (word, color) = presence(row);
    let offers = offers(row);
    let mut lines = vec![(46.0, Vec::new())];
    for offer in &offers {
        let width = small_width(ui, offer.short);
        let (used, line) = lines.last_mut().expect("starts with one line");
        if *used + 4.0 + width > price.width() {
            lines.push((width, vec![(offer, width)]));
        } else {
            *used += 4.0 + width;
            line.push((offer, width));
        }
    }
    let total = BOX + 46.0 + lines.len() as f32 * (SMALL + 4.0);
    let top = (rect.center().y - total / 2.0).round();
    let bed = Rect::from_min_size(pos2(price.left(), top), vec2(price.width(), BOX));
    price_box(ui, bed, row);
    let name = Rect::from_min_size(bed.left_bottom() + vec2(0.0, 5.0), vec2(bed.width(), 20.0));
    seller_line(ui, name, row, "");
    let at = pos2(name.center().x, name.bottom() + 12.0);
    text(
        ui.painter(),
        at,
        Align::Center,
        &row.aside,
        sans(11.0),
        LISTED,
    );
    let mut y = name.bottom() + 21.0;
    for (i, (used, line)) in lines.iter().enumerate() {
        let mut x = (price.center().x - used / 2.0).round();
        if i == 0 {
            let tag = Rect::from_min_size(pos2(x, y), vec2(46.0, SMALL));
            badge(ui, tag, word, color);
            x = tag.right() + 4.0;
        }
        for (offer, width) in line {
            let spot = Rect::from_min_size(pos2(x, y), vec2(*width, SMALL));
            offer_button(ui, spot, offer.short, offer, row, out);
            x = spot.right() + 4.0;
        }
        y += SMALL + 4.0;
    }
}

pub(super) fn line_row(ui: &mut Ui, i: usize, row: &Row, out: &mut Acts) -> Option<Rect> {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, LINE), Sense::hover());
    backdrop(ui, rect, i);
    let hot = ui.rect_contains_pointer(rect);
    if hot {
        ui.painter().rect_filled(rect, 0.0, veil(10));
    }
    let base = rect.center().y + 5.0;
    let mut right = rect.right() - EDGE;
    let offers = offers(row);
    for offer in offers.iter().rev() {
        let width = small_width(ui, offer.short);
        let min = pos2(right - width, rect.center().y - SMALL / 2.0);
        let spot = Rect::from_min_size(min, vec2(width, SMALL));
        offer_button(ui, spot, offer.short, offer, row, out);
        right = spot.left() - 4.0;
    }
    let (word, color) = presence(row);
    right = right.min(rect.right() - 196.0);
    let tag = Rect::from_min_max(
        pos2(right - 46.0, rect.center().y - SMALL / 2.0),
        pos2(right, rect.center().y + SMALL / 2.0),
    );
    badge(ui, tag, word, color);

    let price_w = 200.0;
    let price_x = if row.item.is_some() { 310.0 } else { EDGE };
    if let Some(item) = row.item {
        let facts = listing_facts(item);
        name_cell(
            ui,
            rect.with_max_x(rect.left() + price_x - 6.0),
            &facts,
            item,
        );
    }
    let bed = Rect::from_min_size(
        pos2(rect.left() + price_x, rect.top() + 3.0),
        vec2(price_w, LINE - 6.0),
    );
    price_bed(ui, bed);
    if let Some(money) = &row.price {
        money.show(ui, bed.center(), Align::Center, 14.0, price_w - 12.0, TAN);
    } else {
        let at = pos2(bed.center().x, base);
        let words = "No price set";
        text(ui.painter(), at, Align::Center, words, caps(WORDS), TAN);
    }
    let mut seller = Rect::from_min_max(
        pos2(bed.right() + 6.0, rect.top()),
        pos2(tag.left() - 6.0, rect.bottom()),
    );
    seller.min.x = seller.min.x.max(seller.max.x - 330.0);
    seller_line(ui, seller, row, &row.aside);
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let over_item = pointer.is_some_and(|p| hot && p.x < tag.left());
    (over_item && row.item.is_some()).then_some(rect)
}

fn name_cell(ui: &Ui, rect: Rect, facts: &Facts, item: &serde_json::Value) {
    let spot = Rect::from_center_size(pos2(rect.left() + 26.0, rect.center().y), Vec2::splat(28.0));
    if let Some(icon) = &facts.icon {
        icons::centered(ui, icon, spot);
    }
    let mut right = rect.right();
    let base = rect.center().y + 5.0;
    for (word, color) in listing_states(item) {
        let at = pos2(right, base);
        right = text(ui.painter(), at, Align::Max, word, caps(FINE), color).left() - 6.0;
    }
    let mut parts = Vec::new();
    for (i, name) in facts.names.iter().enumerate() {
        let color = if i == 0 {
            facts.color
        } else {
            mix(facts.color, ground(), 0.35)
        };
        if i > 0 {
            parts.push(("  ", caps(WORDS), color));
        }
        parts.push((name.as_str(), caps(WORDS), color));
    }
    let left = spot.right() + 8.0;
    let words = runs(ui.painter(), &parts, right - left);
    put(ui.painter(), pos2(left, base), Align::Min, words);
}

pub(super) fn ghosts(ui: &mut Ui, height: f32, words: &str) {
    const EACH: f32 = 170.0;
    let size = vec2(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let clip = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let faint = veil(9);
    for i in 0..(height / EACH).ceil() as usize {
        let top = rect.top() + i as f32 * EACH;
        let row = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), EACH));
        let row = row.intersect(rect);
        backdrop(ui, row, i);
        let at = columns(row.with_max_x(row.right() - BAR));
        let plate = Rect::from_min_size(pos2(at.card, top + 7.0), vec2(CARD, 49.0));
        clip.rect_filled(plate, 0.0, faint);
        for (n, w) in [180.0, 240.0, 200.0, 260.0].into_iter().enumerate() {
            let at = pos2(plate.center().x, plate.bottom() + 20.0 + 20.0 * n as f32);
            clip.rect_filled(Rect::from_center_size(at, vec2(w, 7.0)), 0.0, faint);
        }
        let bed = Rect::from_min_size(
            pos2(at.price.left(), top + 40.0),
            vec2(at.price.width(), BOX),
        );
        clip.rect_filled(bed, 0.0, faint);
    }
    if !words.is_empty() {
        over(ui, rect, words, TEXT);
    }
}

fn over(ui: &Ui, rect: Rect, words: &str, color: Color32) {
    let room = rect.width().min(460.0);
    let g = galley(ui.painter(), words, caps(14.0), color, room);
    let bed = Rect::from_center_size(rect.center(), g.size() + vec2(36.0, 18.0));
    super::paint::bordered(ui.painter(), bed, ground(), line().to_opaque());
    let at = pos2(bed.center().x, bed.center().y + 5.0);
    put(ui.painter(), at, Align::Center, g);
}

fn plain_words(ui: &mut Ui, height: f32, words: &str, color: Color32) {
    let width = ui.available_width();
    let g = paragraph(ui.painter(), words, body(16.0), color, 520.0, Align::Center);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    backdrop(ui, rect, 0);
    let at = pos2(rect.center().x, rect.center().y - 30.0 - g.size().y / 2.0);
    ui.painter().galley(at, g, color);
}

impl Screens<'_> {
    pub(super) fn currency_name(&self, id: &str) -> String {
        let currencies = self.app.client.currencies();
        let known = currencies.name_of(&id.to_lowercase());
        known.map_or_else(|| capitalised(id), str::to_string)
    }

    fn listing_rows<'a>(&self, listings: &[&'a ResultEntry]) -> Vec<Row<'a>> {
        listings
            .iter()
            .map(|e| {
                let l = &e.listing;
                Row {
                    key: &e.id,
                    price: l.price.as_ref().map(|p| Money {
                        amount: p.amount,
                        id: p.currency.clone(),
                        name: self.currency_name(&p.currency),
                    }),
                    exact: l.price.as_ref().is_some_and(|p| p.type_ == "~price"),
                    presence: l.account.presence(),
                    seller: &l.account.name,
                    aside: l.indexed.as_deref().and_then(since).unwrap_or_default(),
                    whisper: l.whisper.as_deref(),
                    character: l.account.last_character_name.as_deref(),
                    hideout_token: l.hideout_token.as_deref(),
                    item: Some(&e.item),
                }
            })
            .collect()
    }

    pub(super) fn results_bar(&mut self, ui: &mut Ui, words: &str, pager: Option<&Pager>) {
        let size = vec2(ui.available_width(), 27.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let bed = mix(mix(ground(), sky(), 0.3), Color32::from_gray(0x60), 0.1);
        let alpha = f32::from(active().ground.a()) / 255.0;
        ui.painter()
            .rect_filled(rect, 0.0, bed.gamma_multiply(alpha));
        let mut page = None;
        if let Some(pager) = pager {
            kit::pager(ui, rect.center(), pager, &mut page);
        } else {
            let at = pos2(rect.center().x, rect.center().y + 5.0);
            text(ui.painter(), at, Align::Center, words, caps(WORDS), TEXT);
        }
        if let Some(page) = page {
            self.app.turn_to(page, ui.ctx());
        }
        self.bar_aside(ui, rect);
        if self.app.mode == crate::model::PriceMode::Item {
            self.view_marks(ui, rect);
        }
    }

    fn bar_aside(&mut self, ui: &Ui, rect: Rect) {
        let at = pos2(rect.left() + EDGE, rect.center().y + 5.0);
        let room = rect.width() / 2.0 - 165.0;
        if let Some((icon, words, color)) = self.status_words() {
            let words = format!("{icon} {words}");
            let g = galley(ui.painter(), &words, body(14.5), color, room);
            let spot = put(ui.painter(), at, Align::Min, g);
            let resp = ui.interact(spot, ui.scope_id().with("status"), Sense::hover());
            tip(ui, &resp, &words);
            return;
        }
        let Some(reason) = self.app.results_anonymous else {
            return;
        };
        let words = format!("{} Anonymous search", ph::WARNING);
        let g = galley(ui.painter(), &words, body(14.5), WARN, room);
        let spot = put(ui.painter(), at, Align::Min, g);
        let resp = ui.interact(spot, ui.scope_id().with("anonymous"), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let words = format!(
            "Searched without a session: POESESSID is {reason}, so hideout teleport is \
             unavailable. Click to open Settings."
        );
        tip(ui, &resp, &words);
        self.app.settings_requested |= resp.clicked();
    }

    fn view_marks(&mut self, ui: &Ui, rect: Rect) {
        let short = &mut self.app.looks.trade_site.short_rows;
        for (i, (lines, hint)) in [
            (true, "One line per listing. Point at one to see its item."),
            (false, "Whole items"),
        ]
        .into_iter()
        .enumerate()
        {
            let at = pos2(rect.right() - 22.0 - 32.0 * i as f32, rect.center().y + 1.0);
            let spot = Rect::from_center_size(at, vec2(28.0, 24.0));
            let resp = press(ui, spot, ui.scope_id().with(("view", lines)));
            let color = match (*short == lines, resp.hovered()) {
                (true, _) => accent(),
                (_, true) => VALUE,
                _ => HINT,
            };
            let sheet = Rect::from_center_size(at, vec2(17.0, 12.0));
            let stroke = egui::Stroke::new(1.2_f32, color);
            ui.painter()
                .rect_stroke(sheet, 0.0, stroke, egui::StrokeKind::Middle);
            let rules: &[f32] = if lines { &[-2.0, 2.0] } else { &[0.0] };
            for y in rules {
                ui.painter()
                    .hline(sheet.x_range(), sheet.center().y + y, stroke);
            }
            let top = sheet.center_top() + vec2(0.0, -2.0);
            super::paint::caret(ui.painter(), top, true, color);
            tip(ui, &resp, hint);
            if resp.clicked() {
                *short = lines;
            }
        }
    }

    pub(super) fn listings(&mut self, ui: &mut Ui, room: f32) -> Acts {
        let mut acts = Acts::default();
        let page = self.app.pager().map_or(0, |p| p.page);
        match self.app.shown_page() {
            Page::Listings(listings) if listings.is_empty() => {
                let height = self.list_height(room);
                plain_words(ui, height, UNPRICED_PAGE, HINT);
            }
            Page::Listings(listings) => {
                let rows = self.listing_rows(&listings);
                let area = self
                    .scroll(room)
                    .show(ui, |ui| self.rows(ui, &rows, &mut acts));
                self.app.looks.trade_site.list_height = Some(area.inner_rect.height());
            }
            Page::Loading(words) => {
                let height = self.list_height(room);
                ghosts(ui, height, &words);
            }
            Page::Failed(words) => {
                let height = self.list_height(room);
                let top = ui.cursor().top();
                plain_words(ui, height, &words, DANGER);
                let mid = pos2(ui.max_rect().center().x, top + height / 2.0 + 24.0);
                let spot = Rect::from_center_size(mid, vec2(120.0, 28.0));
                let mut spot = ui.new_child(egui::UiBuilder::new().max_rect(spot));
                if button(&mut spot, "Try again", Kind::Search).clicked() {
                    acts.page = Some(page);
                }
            }
        }
        acts
    }

    fn scroll(&self, room: f32) -> egui::ScrollArea {
        let page = self.app.pager().map_or(0, |p| p.page);
        let short = self.app.looks.trade_site.short_rows;
        egui::ScrollArea::vertical()
            .id_salt(("results", page, short, self.app.last_query_hash))
            .scroll_source(dropdown::NO_DRAG)
            .max_height(room)
            .min_scrolled_height(room)
            .auto_shrink([false, true])
    }

    fn rows(&self, ui: &mut Ui, rows: &[Row], acts: &mut Acts) {
        let mut pointed = None;
        for (i, row) in rows.iter().enumerate() {
            if self.app.looks.trade_site.short_rows {
                if let Some(at) = line_row(ui, i + 1, row, acts) {
                    pointed = Some((i, at));
                }
            } else {
                card_row(ui, i + 1, row, acts);
            }
        }
        if let Some((i, at)) = pointed {
            if let Some(item) = rows[i].item {
                let facts = listing_facts(item);
                float_card(ui.ctx(), &facts, at, at.left() + 48.0);
            }
        }
    }

    pub(super) fn status_words(&self) -> Option<(&'static str, String, Color32)> {
        match self.app.copy_status.as_ref()? {
            CopyStatus::Sent(what) => {
                let green = lighter(online(), 0.45);
                Some((ph::CHECK_CIRCLE, format!("Sent {what}"), green))
            }
            CopyStatus::Failed(e) => Some((ph::WARNING, e.clone(), DANGER)),
        }
    }

    pub(super) fn count_words(shown: usize, total: u64) -> String {
        if total <= SHOWN as u64 {
            let many = if total == 1 { "" } else { "s" };
            format!("Showing {total} result{many}")
        } else {
            format!("Showing 1\u{2013}{shown} of {total} results")
        }
    }
}

pub(super) fn fact_row(ui: &mut Ui, name: &str, value: &str) {
    let mut rect = kit::next_row(ui);
    let side = kit::cut_right(&mut rect, FACT);
    kit::label_cell(ui, rect, name, super::theme::CREAM);
    cell(ui, side);
    ui.painter().rect_filled(side, 0.0, super::theme::field());
    let words = fitted(
        ui.painter(),
        value,
        caps,
        WORDS,
        10.0,
        TEXT,
        side.width() - 16.0,
    );
    let at = pos2(side.center().x, side.center().y + 5.0);
    put(ui.painter(), at, Align::Center, words);
}

pub(super) fn quiet(ui: &Ui, rect: Rect, words: &str) {
    let at = pos2(rect.center().x, rect.center().y + 5.0);
    text(ui.painter(), at, Align::Center, words, caps(WORDS), dim());
}

#[cfg(test)]
mod tests {
    use super::{listed, since};

    #[test]
    fn ages_are_worded_like_the_site() {
        assert_eq!(listed(20), "listed just now");
        assert_eq!(listed(-90), "listed just now");
        assert_eq!(listed(60), "listed 1 minute ago");
        assert_eq!(listed(17 * 60), "listed 17 minutes ago");
        assert_eq!(listed(3 * 3600 + 5), "listed 3 hours ago");
        assert_eq!(listed(26 * 3600), "listed 1 day ago");
        assert_eq!(listed(300 * 86_400), "listed 300 days ago");
        assert_eq!(since("yesterday"), None);
    }
}
