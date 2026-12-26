use std::time::{SystemTime, UNIX_EPOCH};

use egui::{pos2, vec2, Align2, Color32, Direction, Layout, Rect, Sense, Ui};
use egui_phosphor::regular as ph;
use trade_api::{ExchangeOffer, Presence, ResultEntry};

use super::Screens;
use crate::looks::common::actions::send_chat_to_poe2;
use crate::looks::common::coins;
use crate::model::{fmt_amount, ExchangePhase, Phase, PriceMode};
use crate::pages::{Page, Pager, UNPRICED_PAGE};
use crate::SHOWN;

use super::item_card::{item_preview, paint_preview, ItemPreview, PreviewLayout};
use super::kit::{self, body, line, numerals, paragraph, put, write, Explain, Tone, PAD, ROW};
use super::theme::{active, mix, readable, BAD, WARN};
use super::Outcome;

const PANE_W: f32 = 232.0;
const PAGER_H: f32 = 30.0;
const ACTION_W: f32 = 25.0;
const WARNING_INSET: f32 = 26.0;
const AFK: Color32 = Color32::from_rgb(0xff, 0xc8, 0x4b);

pub(super) struct Ask {
    pub(super) amount: Option<f64>,
    pub(super) unit: String,
    pub(super) presence: Presence,
    pub(super) states: Vec<ListingState>,
    seller: String,
    detail: Option<String>,
    whisper: Option<String>,
    character: Option<String>,
    hideout_token: Option<String>,
}

impl Ask {
    pub(super) fn new(amount: Option<f64>, unit: &str) -> Self {
        Ask {
            amount,
            unit: unit.to_string(),
            presence: Presence::Offline,
            states: Vec::new(),
            seller: String::new(),
            detail: None,
            whisper: None,
            character: None,
            hideout_token: None,
        }
    }

    fn from_listing(entry: &ResultEntry, now: i64) -> Self {
        let l = &entry.listing;
        let (amount, unit) = l
            .price
            .as_ref()
            .map_or((None, ""), |p| (Some(p.amount), p.currency.as_str()));
        Ask {
            presence: l.account.presence(),
            states: listing_states(&entry.item),
            seller: l.account.name.clone(),
            detail: l
                .indexed
                .as_deref()
                .and_then(parse_time)
                .map(|at| format!("listed {}", fmt_age(now - at))),
            whisper: l.whisper.clone(),
            character: l.account.last_character_name.clone(),
            hideout_token: l.hideout_token.clone(),
            ..Ask::new(amount, unit)
        }
    }

    fn from_offer(offer: &ExchangeOffer, pay: &str) -> Self {
        Ask {
            // Bulk-exchange offers only carry a boolean online flag (no AFK state).
            presence: if offer.online {
                Presence::Online
            } else {
                Presence::Offline
            },
            seller: offer.account.clone(),
            detail: offer.stock.map(|s| format!("{} in stock", fmt_amount(s))),
            whisper: offer.whisper.clone(),
            character: offer.character.clone(),
            ..Ask::new(Some(offer.unit_price), pay)
        }
    }

    pub(super) fn price_text(&self) -> String {
        self.amount.map_or_else(|| "?".to_string(), fmt_amount)
    }

    pub(super) fn presence_color(&self) -> Color32 {
        let theme = active();
        match self.presence {
            Presence::Online => theme.online_dot,
            Presence::Afk => AFK,
            Presence::Offline => mix(theme.header_bg, theme.ground_ink, 0.3),
        }
    }

    fn presence_word(&self) -> &'static str {
        match self.presence {
            Presence::Online => "online",
            Presence::Afk => "AFK",
            Presence::Offline => "offline",
        }
    }

    fn name(&self) -> &str {
        self.seller.split('#').next().unwrap_or(&self.seller)
    }

    pub(super) fn summary(&self) -> String {
        let mut out = format!(
            "{} {} from {}, {}",
            self.price_text(),
            self.unit,
            self.name(),
            self.presence_word()
        );
        for part in self
            .states
            .iter()
            .map(|s| s.label())
            .chain(self.detail.as_deref())
        {
            out.push_str(", ");
            out.push_str(part);
        }
        out
    }
}

pub(super) fn short_unit(currency: &str) -> &str {
    match currency {
        "exalted" => "ex",
        "divine" => "div",
        other => other,
    }
}

/// A listing's notable state, flagged so a cheap/odd listing isn't misread.
#[derive(Clone, Copy)]
pub(super) enum ListingState {
    Corrupted,
    Unidentified,
    Mirrored,
    Sanctified,
}

impl ListingState {
    fn label(self) -> &'static str {
        match self {
            ListingState::Corrupted => "corrupted",
            ListingState::Unidentified => "unidentified",
            ListingState::Mirrored => "mirrored",
            ListingState::Sanctified => "sanctified",
        }
    }

    pub(super) fn color(self) -> Color32 {
        match self {
            ListingState::Corrupted => Color32::from_rgb(0xf0, 0x6a, 0x6a),
            ListingState::Unidentified => Color32::from_rgb(0xb8, 0xb8, 0xc4),
            ListingState::Mirrored => Color32::from_rgb(0x8f, 0xab, 0xff),
            ListingState::Sanctified => Color32::from_rgb(0xc9, 0x9a, 0xf0),
        }
    }
}

/// Notable states of a listing's item, read from the result JSON. Field names
/// follow the PoE trade item schema (mirrored items are flagged `duplicated`);
/// `sanctified` is best-effort and may need the real key confirmed.
fn listing_states(item: &serde_json::Value) -> Vec<ListingState> {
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

// `2026-12-25T10:58:00Z`, always UTC on the trade API.
fn parse_time(s: &str) -> Option<i64> {
    let part = |range: std::ops::Range<usize>| s.get(range)?.parse::<i64>().ok();
    let (y, m, d) = (part(0..4)?, part(5..7)?, part(8..10)?);
    let (hour, min, sec) = (part(11..13)?, part(14..16)?, part(17..19)?);
    let y = if m <= 2 { y - 1 } else { y };
    let day_of_year = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = 365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + day_of_year;
    Some((days - 719_468) * 86_400 + hour * 3600 + min * 60 + sec)
}

fn fmt_age(secs: i64) -> String {
    match secs {
        i64::MIN..60 => "just now".to_string(),
        60..3600 => format!("{} m ago", secs / 60),
        3600..86_400 => format!("{} h ago", secs / 3600),
        _ => format!("{} d ago", secs / 86_400),
    }
}

impl Screens<'_> {
    pub(super) fn asks(&self) -> Vec<Ask> {
        match (self.app.mode, &self.app.phase, &self.app.exchange_phase) {
            (PriceMode::Item, Phase::Done(pc), _) => listed(&pc.cheapest(SHOWN)),
            (PriceMode::Exchange, _, ExchangePhase::Done(ex)) if self.on_exchange() => ex
                .cheapest(SHOWN)
                .iter()
                .map(|o| Ask::from_offer(o, &ex.pay_currency))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn listing_items(&self) -> Vec<ItemPreview> {
        self.app
            .shown_listings()
            .into_iter()
            .map(|e| item_preview(&e.item))
            .collect()
    }

    pub(super) fn listings_drawer(&mut self, ui: &mut Ui, out: &mut Outcome) {
        let theme = active();
        let loading = match self.app.mode {
            PriceMode::Item => matches!(self.app.phase, Phase::Loading),
            PriceMode::Exchange => matches!(self.app.exchange_phase, ExchangePhase::Loading),
        };
        if loading {
            let slots = if self.app.mode == PriceMode::Item {
                SHOWN
            } else {
                3
            };
            for _ in 0..slots {
                kit::row(ui, ROW, blank_row);
            }
            return;
        }
        let pager = self.app.pager();
        let asks = if pager.is_some() {
            listed(&self.app.shown_listings())
        } else {
            self.asks()
        };
        if asks.is_empty() && pager.is_none() {
            paragraph(ui, "No priced listings to show.", 14.5, theme.dim);
            return;
        }

        let items = self.listing_items();
        self.app.looks.strip.focused_listing = self
            .app
            .looks
            .strip
            .focused_listing
            .min(asks.len().saturating_sub(1));
        let full = ui.available_width();
        let with_pane = pager.is_some() || !items.is_empty();
        let list_w = if with_pane { full - PANE_W - PAD } else { full };
        let pane: Vec<PreviewLayout> = items
            .iter()
            .map(|item| PreviewLayout::new(ui, item, PANE_W - 20.0))
            .collect();
        let pane_h = pane.iter().map(PreviewLayout::height).fold(0.0, f32::max) + 16.0;
        let warning = self.anonymous_text().map(|text| {
            ui.painter()
                .layout(text, body(13.5), theme.dim, list_w - WARNING_INSET)
        });
        let rows_h = if pager.is_some() {
            SHOWN as f32 * ROW + PAGER_H
        } else {
            asks.len() as f32 * ROW
        };
        let list_h = rows_h + warning.as_ref().map_or(0.0, |w| w.size().y + 12.0);
        let height = if with_pane {
            // Turning pages never shrinks the popup.
            let (search, tallest) = &mut self.app.looks.strip.pane;
            if *search != self.app.query_gen {
                (*search, *tallest) = (self.app.query_gen, 0.0);
            }
            *tallest = tallest.max(pane_h);
            list_h.max(*tallest)
        } else {
            list_h
        };

        let (area, _) = ui.allocate_exact_size(vec2(full, height), Sense::hover());
        for (i, ask) in asks.iter().enumerate() {
            let rect = Rect::from_min_size(area.min + vec2(0.0, i as f32 * ROW), vec2(list_w, ROW));
            if ui.rect_contains_pointer(rect) {
                self.app.looks.strip.focused_listing = i;
            }
            let focused = self.app.looks.strip.focused_listing == i && !items.is_empty();
            listing_row(ui, rect, ask, focused, out);
        }
        if with_pane {
            let card =
                Rect::from_min_size(area.min + vec2(list_w + PAD, 0.0), vec2(PANE_W, height));
            let focused = self.app.looks.strip.focused_listing;
            if let (Some(item), Some(layout)) = (items.get(focused), pane.get(focused)) {
                paint_preview(ui, card, item, layout);
            } else {
                ui.painter().rect_filled(card, kit::RADIUS, theme.well);
            }
        }
        if let Some(pager) = &pager {
            let list = Rect::from_min_size(area.min, vec2(list_w, rows_h));
            self.page_state(ui, list.with_max_y(list.bottom() - PAGER_H), pager, out);
            let foot = list.with_min_y(list.bottom() - PAGER_H);
            out.page = kit::pager(ui, foot, pager).or(out.page);
        }

        if let Some(warning) = warning {
            let at = pos2(area.left(), area.bottom() - warning.size().y);
            write(
                ui,
                at + vec2(4.0, 1.0),
                Align2::LEFT_TOP,
                ph::WARNING,
                body(15.0),
                WARN,
            );
            put(ui, at + vec2(WARNING_INSET, 0.0), Align2::LEFT_TOP, warning);
        }
    }

    fn page_state(&self, ui: &mut Ui, rows: Rect, pager: &Pager, out: &mut Outcome) {
        let theme = active();
        let (text, color, retry) = match self.app.shown_page() {
            Page::Listings(listings) if !listings.is_empty() => return,
            Page::Listings(_) => (UNPRICED_PAGE.to_string(), theme.dim, false),
            Page::Loading(text) => {
                for i in 0..SHOWN {
                    let at = rows.min + vec2(0.0, i as f32 * ROW);
                    blank_row(ui, Rect::from_min_size(at, vec2(rows.width(), ROW)));
                }
                (text, theme.ink, false)
            }
            Page::Failed(text) => (text, readable(BAD, theme.overlay_fill), true),
        };
        let words = ui
            .painter()
            .layout(text, body(14.5), color, rows.width() - 30.0);
        let bed = Rect::from_center_size(rows.center(), words.size() + vec2(28.0, 12.0));
        ui.painter()
            .rect_filled(bed, kit::RADIUS, theme.overlay_fill);
        let words = put(ui, rows.center(), Align2::CENTER_CENTER, words);
        if retry {
            let spot = pos2(rows.center().x - 40.0, words.bottom() + 10.0);
            let spot = Rect::from_min_size(spot, vec2(80.0, 26.0));
            let layout = Layout::centered_and_justified(Direction::LeftToRight);
            let layout = layout.with_main_justify(false).with_cross_justify(false);
            let resp = kit::region(ui, spot, layout, |ui| {
                kit::button(ui, "Try again", Tone::Plain)
            });
            if resp.clicked() {
                out.page = Some(pager.page);
            }
        }
    }
}

fn listed(listings: &[&ResultEntry]) -> Vec<Ask> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    listings.iter().map(|e| Ask::from_listing(e, now)).collect()
}

fn blank_row(ui: &mut Ui, rect: Rect) {
    let rect = rect.shrink2(vec2(0.0, 3.0));
    ui.painter().rect_filled(rect, 3.0, active().key(false));
}

fn listing_row(ui: &mut Ui, rect: Rect, ask: &Ask, focused: bool, out: &mut Outcome) {
    const AMOUNT_RIGHT: f32 = 51.0;
    const SELLER_LEFT: f32 = 106.0;
    let theme = active();
    let lit = ui.rect_contains_pointer(rect);
    if lit || focused {
        ui.painter().rect_filled(rect, kit::RADIUS, theme.key(lit));
    }
    let mid = rect.center().y;
    let at = |x: f32| pos2(rect.left() + x, mid);

    let price = ask.price_text();
    let size = coins::fitting(ui.painter(), &price, 17.0, AMOUNT_RIGHT - 22.0, numerals);
    let price = line(ui, &price, numerals(size), theme.ink, f32::INFINITY);
    let amount_right = AMOUNT_RIGHT.max(22.0 + price.size().x);
    put(ui, at(amount_right), Align2::RIGHT_CENTER, price);
    coins::paint(ui.painter(), at(11.0), 18.0, &ask.unit);
    let name = short_unit(&ask.unit);
    let room = SELLER_LEFT - 20.0 - amount_right - 4.0;
    let size = coins::fitting(ui.painter(), name, 14.0, room, body).max(11.5);
    let unit = line(ui, name, body(size), theme.dim, room);
    let cut = unit.elided;
    let shown = put(ui, at(amount_right + 4.0), Align2::LEFT_CENTER, unit);
    if cut {
        let cell = Rect::from_x_y_ranges(shown.x_range(), rect.y_range());
        ui.interact(cell, ui.auto_id_with("unit"), Sense::hover())
            .tip(name);
    }

    let dot = at(SELLER_LEFT - 12.0);
    if ask.presence == Presence::Offline {
        ui.painter()
            .circle_stroke(dot, 3.5, egui::Stroke::new(1.5_f32, theme.faint));
    } else {
        ui.painter().circle_filled(dot, 4.0, ask.presence_color());
    }
    let dot_area = Rect::from_center_size(dot, vec2(16.0, rect.height()));
    ui.interact(dot_area, ui.auto_id_with("presence"), Sense::hover())
        .tip(ask.summary());

    let mut right = rect.right() - 4.0;
    kit::rtl(ui, rect.with_max_x(right), 0.0, |ui| {
        right = row_actions(ui, ask, lit, out);
    });
    right -= 6.0;
    let left = rect.left() + SELLER_LEFT;
    for (i, state) in ask.states.iter().enumerate() {
        let color = readable(state.color(), theme.overlay_fill);
        let word = line(ui, state.label(), body(13.5), color, 90.0);
        if i > 0 && right - word.size().x < left + 80.0 {
            break;
        }
        right = put(ui, pos2(right, mid), Align2::RIGHT_CENTER, word).left() - 8.0;
    }
    let seller_ink = if ask.presence == Presence::Offline {
        theme.dim
    } else {
        theme.ink
    };
    let name = line(ui, ask.name(), body(14.5), seller_ink, right - left);
    let shown = put(ui, pos2(left, mid), Align2::LEFT_CENTER, name);
    if ask.presence != Presence::Online {
        let word = line(
            ui,
            ask.presence_word(),
            body(13.0),
            theme.dim,
            f32::INFINITY,
        );
        if shown.right() + 8.0 + word.size().x <= right {
            put(
                ui,
                pos2(shown.right() + 8.0, mid + 0.5),
                Align2::LEFT_CENTER,
                word,
            );
        }
    }
    if ask.hideout_token.is_none() && ask.states.is_empty() && rect.width() > 500.0 {
        if let Some(detail) = &ask.detail {
            write(
                ui,
                pos2(right - 12.0, mid),
                Align2::RIGHT_CENTER,
                detail,
                body(13.5),
                theme.dim,
            );
        }
    }
}

fn row_actions(ui: &mut Ui, ask: &Ask, lit: bool, out: &mut Outcome) -> f32 {
    let theme = active();
    let seller = ask.name();
    let ink = if lit {
        theme.ink
    } else {
        mix(theme.ink, theme.dim, 0.5)
    };
    let slot = |ui: &mut Ui, glyph: &str, on: bool| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let color = if on {
            ink
        } else {
            mix(theme.faint, theme.header_bg, 0.45)
        };
        kit::icon(ui, glyph, ACTION_W - 8.0, color, on)
    };

    // The game rejects `/hideout <stranger>`, so only a token enables this.
    let teleport = slot(ui, ph::HOUSE_LINE, ask.hideout_token.is_some());
    let left_edge = teleport.rect.left() - 3.0 * ACTION_W;
    match &ask.hideout_token {
        Some(token) => {
            if teleport
                .tip(format!("Teleport to {seller}'s hideout and buy instantly"))
                .clicked()
            {
                out.teleport = Some(token.clone());
                out.copied = Some(format!("teleport to {seller}"));
            }
        }
        None => {
            teleport.tip("No hideout teleport for this listing");
        }
    }
    for (glyph, tip, command) in [
        (ph::HANDSHAKE, "Open a trade with", "/tradewith"),
        (ph::USER_PLUS, "Invite to party:", "/invite"),
    ] {
        let response = slot(ui, glyph, ask.character.is_some());
        match &ask.character {
            Some(character) => {
                if response.tip(format!("{tip} {seller}")).clicked() {
                    let command = format!("{command} {character}");
                    send_chat_to_poe2(command.clone());
                    out.copied = Some(command);
                }
            }
            None => {
                response.tip("No character name on this listing");
            }
        }
    }
    let whisper = slot(ui, ph::CHAT_CIRCLE_DOTS, ask.whisper.is_some());
    match &ask.whisper {
        Some(text) => {
            if whisper.tip(format!("Whisper {seller} to buy it")).clicked() {
                send_chat_to_poe2(text.clone());
                out.copied = Some(format!("whisper to {seller}"));
            }
        }
        None => {
            whisper.tip(if ask.hideout_token.is_some() {
                "Instant buyout, so there is nobody to whisper. Use the hideout teleport"
            } else {
                "No whisper for this listing"
            });
        }
    }
    left_edge
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_time_parses_as_unix_seconds() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("2000-03-01T00:00:00Z"), Some(951_868_800));
        assert_eq!(parse_time("2024-02-29T23:59:59Z"), Some(1_709_251_199));
        assert_eq!(parse_time("yesterday"), None);
        assert_eq!(parse_time("2024-02-2€T00:00:00Z"), None);
    }

    #[test]
    fn ages_read_in_the_largest_whole_unit() {
        assert_eq!(fmt_age(-5), "just now");
        assert_eq!(fmt_age(59), "just now");
        assert_eq!(fmt_age(120), "2 m ago");
        assert_eq!(fmt_age(7200), "2 h ago");
        assert_eq!(fmt_age(3 * 86_400), "3 d ago");
    }

    #[test]
    fn unidentified_and_mirrored_states_are_read_from_json() {
        let states = |json: serde_json::Value| -> Vec<&'static str> {
            listing_states(&json)
                .into_iter()
                .map(ListingState::label)
                .collect()
        };
        assert_eq!(
            states(serde_json::json!({"identified": false, "duplicated": true})),
            ["unidentified", "mirrored"]
        );
        assert_eq!(states(serde_json::json!({"identified": true})).len(), 0);
    }
}
