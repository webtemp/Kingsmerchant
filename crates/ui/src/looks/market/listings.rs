//! The shared results rows and their per-row chat-action buttons.

use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Ui};
use egui_phosphor::fill as ph;
use trade_api::{Presence, PriceCheck, ResultEntry};

use crate::looks::common::actions::send_chat_to_poe2;
use crate::looks::common::coins;
use crate::model::fmt_amount;
use crate::pages::{Page, Pager, UNPRICED_PAGE};
use crate::SHOWN;

use super::item_card::{
    item_preview, show_item_preview_at_cursor, ItemPreview, MIRRORED_TEXT, SANCTIFIED_TEXT,
};
use super::kit::{
    button_at, caps, coin, dim, elided, icon_button, market_bar, orb, paged_bar, place, plain,
    prose, put_galley, strip, surface, tip, tip_beside, write, Glow, IconButton, ASH, BAD, SOOT,
    TAN, VALUE, WARN,
};
use super::origin::capitalised;
use super::theme::online_dot as online_color;

pub(super) const ROW_H: f32 = 27.0;
const RESULTS: &str = "Search Results";

/// One results row (an item listing or an exchange offer).
pub(super) struct RowData {
    pub(super) amount: String,
    pub(super) currency: String,
    pub(super) presence: Presence,
    pub(super) seller: String,
    pub(super) whisper: Option<String>,
    pub(super) character: Option<String>,
    /// Instant Buyout teleport token; turns Hideout into a one-click teleport.
    pub(super) hideout_token: Option<String>,
    /// The listing's item for the hover preview; `None` for exchange offers.
    pub(super) item: Option<ItemPreview>,
    pub(super) note: String,
    pub(super) age: String,
    /// Notable item states (corrupted, unidentified, …) flagged prominently on
    /// the row so a cheap/odd listing isn't misread.
    pub(super) states: Vec<ListingState>,
}

/// A listing's notable state, shown in its in-game colour on the row.
#[derive(Clone, Copy)]
pub(super) enum ListingState {
    Corrupted,
    Unidentified,
    Mirrored,
    Sanctified,
}

impl ListingState {
    fn text(self) -> (&'static str, Color32) {
        match self {
            ListingState::Corrupted => ("Corrupted", BAD),
            ListingState::Unidentified => ("Unidentified", BAD),
            ListingState::Mirrored => ("Mirrored", MIRRORED_TEXT),
            ListingState::Sanctified => ("Sanctified", SANCTIFIED_TEXT),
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

// Days since 1970-01-01 of a proleptic Gregorian date.
fn epoch_days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let year = y.rem_euclid(400);
    let day = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146_097 + year * 365 + year / 4 - year / 100 + day - 719_468
}

fn listed_ago(indexed: &str, now: i64) -> Option<String> {
    let n = |a: usize, b: usize| indexed.get(a..b)?.parse::<i64>().ok();
    let at =
        epoch_days(n(0, 4)?, n(5, 7)?, n(8, 10)?) * 86_400 + n(11, 13)? * 3600 + n(14, 16)? * 60;
    let mins = ((now - at) / 60).max(1);
    Some(match mins {
        m if m < 60 => format!("{m}m"),
        m if m < 48 * 60 => format!("{}h", m / 60),
        m => format!("{}d", m / 1440),
    })
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn row_of(e: &ResultEntry, now: i64) -> RowData {
    let l = &e.listing;
    let price = l.price.as_ref();
    RowData {
        amount: price.map_or_else(|| "\u{2014}".to_string(), |p| fmt_amount(p.amount)),
        currency: price.map_or_default(|p| p.currency.clone()),
        presence: l.account.presence(),
        seller: l.account.name.clone(),
        note: String::new(),
        age: l
            .indexed
            .as_deref()
            .and_then(|at| listed_ago(at, now))
            .unwrap_or_default(),
        whisper: l.whisper.clone(),
        character: l.account.last_character_name.clone(),
        hideout_token: l.hideout_token.clone(),
        states: listing_states(&e.item),
        item: Some(item_preview(&e.item)),
    }
}

fn rows_of(listings: &[&ResultEntry]) -> Vec<RowData> {
    let now = unix_now();
    listings.iter().map(|e| row_of(e, now)).collect()
}

pub(super) fn show_results(
    ui: &mut Ui,
    pc: &PriceCheck,
    league: &str,
    copied: &mut Option<String>,
    teleport: &mut Option<String>,
) {
    let rows = rows_of(&pc.cheapest(SHOWN));
    let note = if rows.is_empty() {
        format!("{} listed", pc.total)
    } else {
        format!("cheapest {} of {}", rows.len(), pc.total)
    };
    market_bar(ui, RESULTS, &note, league);
    if rows.is_empty() {
        ui.add_space(14.0);
        let text = if pc.total > 0 {
            "Similar items are listed, but none of them has a price."
        } else {
            "Nothing on the market matches. Untick a modifier or lower its minimum, then search again."
        };
        prose(ui, text, VALUE, 14.5, egui::Align::Center);
        ui.add_space(8.0);
        return;
    }
    results_table(ui, &rows, copied, teleport);
}

pub(super) fn show_page(
    ui: &mut Ui,
    page: Page,
    pager: &Pager,
    league: &str,
    copied: &mut Option<String>,
    teleport: &mut Option<String>,
) -> Option<usize> {
    let mut asked = paged_bar(ui, RESULTS, pager, league);
    match page {
        Page::Listings(listings) if listings.is_empty() => {
            notice(ui, UNPRICED_PAGE, VALUE);
        }
        Page::Listings(listings) => {
            let rows = rows_of(&listings);
            results_table(ui, &rows, copied, teleport);
            empty_rows(ui, SHOWN - rows.len());
        }
        Page::Loading(text) => {
            let area = empty_rows(ui, SHOWN);
            let font = plain(14.5);
            write(
                ui.painter(),
                area.center(),
                Align2::CENTER_CENTER,
                &text,
                font,
                VALUE,
            );
        }
        Page::Failed(text) => {
            let words = notice(ui, &text, BAD);
            let r = Rect::from_center_size(words + vec2(0.0, 28.0), vec2(140.0, 33.0));
            let retry = button_at(ui, r, Id::unique("retry-page"), "Try Again", Glow::Amber);
            if retry.clicked() {
                asked = Some(pager.page);
            }
        }
    }
    asked
}

fn notice(ui: &mut Ui, text: &str, color: Color32) -> egui::Pos2 {
    let size = vec2(ui.available_width(), ROW_H * SHOWN as f32);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let words = area.shrink2(vec2(20.0, 0.0));
    let words = words.with_min_y(area.top() + area.height() * 0.36);
    place(ui, words, Id::unique("page-notice"), |ui| {
        prose(ui, text, color, 14.5, egui::Align::Center);
        ui.min_rect().center_bottom()
    })
}

fn empty_rows(ui: &mut Ui, count: usize) -> Rect {
    let size = vec2(ui.available_width(), ROW_H * count as f32);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    for i in 0..count {
        let r = Rect::from_min_size(
            area.min + vec2(0.0, i as f32 * ROW_H),
            vec2(area.width(), ROW_H - 1.0),
        );
        strip(ui.painter(), r, false);
    }
    area
}

pub(super) fn ghost_rows(ui: &mut Ui, text: &str, league: &str) {
    market_bar(ui, RESULTS, text, league);
    empty_rows(ui, SHOWN);
}

pub(super) fn results_table(
    ui: &mut Ui,
    rows: &[RowData],
    copied: &mut Option<String>,
    teleport: &mut Option<String>,
) {
    for (i, row) in rows.iter().enumerate() {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
        let r = r.with_max_y(r.bottom() - 1.0);
        // contains_pointer() triggers anywhere on the row, unlike hovered().
        let over = resp.contains_pointer();
        strip(ui.painter(), r, over);
        listing(ui, r, i, row);
        let actions = r.with_min_x(r.right() - 4.0 * ACTION - 6.0);
        action_buttons(ui, actions, i, row, over, copied, teleport);
        let on_actions = ui
            .ctx()
            .pointer_hover_pos()
            .is_some_and(|p| p.x >= actions.left());
        if let (Some(item), true, false) = (&row.item, over, on_actions) {
            show_item_preview_at_cursor(ui.ctx(), item);
        }
    }
}

const ACTION: f32 = 25.0;

fn listing(ui: &Ui, r: Rect, index: usize, row: &RowData) {
    let p = ui.painter();
    let mid = r.center().y;
    let gone = row.presence == Presence::Offline;
    let ink = |c: Color32| if gone { dim(c, 0.62) } else { c };
    write(
        p,
        pos2(r.left() + 80.0, mid),
        Align2::RIGHT_CENTER,
        &row.amount,
        plain(coins::fitting(p, &row.amount, 16.5, 49.0, plain)),
        ink(VALUE),
    );
    if !row.currency.is_empty() {
        orb(
            p,
            pos2(r.left() + 17.0, mid),
            22.0,
            coin(ui.ctx(), &row.currency),
        );
    }
    let currency = capitalised(&row.currency);
    let name = elided(p, &currency, caps(14.5), ink(TAN), 72.0);
    let cut = name.elided;
    let name = put_galley(p, pos2(r.left() + 87.0, mid), Align2::LEFT_CENTER, name);
    if cut {
        let cell = Rect::from_x_y_ranges(name.x_range(), r.y_range());
        let resp = ui.interact(cell, Id::unique(("currency", index)), Sense::hover());
        // Above the row it would land on the item preview.
        if cell.bottom() + 40.0 > surface(ui.ctx()).bottom() {
            tip_beside(&resp, &currency);
        } else {
            tip(&resp, &currency);
        }
    }

    let (word, tint) = match row.presence {
        Presence::Online => ("", online_color()),
        Presence::Afk => ("AFK", WARN),
        Presence::Offline => ("Offline", SOOT),
    };
    pawn(p, pos2(r.left() + 172.0, mid), tint);

    let right = r.right() - 4.0 * ACTION - 12.0;
    let age = write(
        p,
        pos2(right, mid),
        Align2::RIGHT_CENTER,
        &row.age,
        plain(13.0),
        SOOT,
    );
    let mut edge = right - 32.0_f32.max(age.width() + 8.0);
    if !row.note.is_empty() {
        let note = write(
            p,
            pos2(right, mid),
            Align2::RIGHT_CENTER,
            &row.note,
            plain(13.5),
            ASH,
        );
        edge = note.left() - 8.0;
    }
    for state in &row.states {
        let (text, color) = state.text();
        edge = write(
            p,
            pos2(edge, mid),
            Align2::RIGHT_CENTER,
            text,
            caps(13.5),
            color,
        )
        .left()
            - 8.0;
    }
    if !word.is_empty() {
        edge = write(
            p,
            pos2(edge, mid),
            Align2::RIGHT_CENTER,
            word,
            caps(13.5),
            tint,
        )
        .left()
            - 8.0;
    }
    let left = r.left() + 184.0;
    let seller = elided(p, &row.seller, plain(14.5), ink(VALUE), edge - left);
    put_galley(p, pos2(left, mid), Align2::LEFT_CENTER, seller);
}

fn pawn(p: &egui::Painter, c: egui::Pos2, color: Color32) {
    let shade = Color32::from_black_alpha(190);
    for (grow, tint, dy) in [(1.0, shade, 0.6), (0.0, color, 0.0)] {
        let c = c + vec2(0.0, dy);
        p.circle_filled(c + vec2(0.0, -3.9), 2.9 + grow, tint);
        p.add(egui::Shape::convex_polygon(
            vec![
                c + vec2(-1.2 - grow, -2.0),
                c + vec2(1.2 + grow, -2.0),
                c + vec2(3.1 + grow, 4.0),
                c + vec2(-3.1 - grow, 4.0),
            ],
            tint,
            egui::Stroke::NONE,
        ));
        p.rect_filled(
            Rect::from_center_size(c + vec2(0.0, 5.0), vec2(8.6, 2.2) + vec2(2.0, 2.0) * grow),
            0.5,
            tint,
        );
    }
}

fn action_buttons(
    ui: &mut Ui,
    r: Rect,
    index: usize,
    row: &RowData,
    over: bool,
    copied: &mut Option<String>,
    teleport: &mut Option<String>,
) {
    let slot = |n: usize| {
        Rect::from_center_size(
            pos2(r.left() + 3.0 + ACTION * (n as f32 + 0.5), r.center().y),
            vec2(23.0, 23.0),
        )
    };
    let id = |n: usize| Id::unique(("listing", index, n));
    let chat = |enabled: bool, icon: &'static str, help: &'static str| IconButton {
        icon,
        glow: Glow::Amber,
        enabled,
        quiet: !(over && enabled),
        help,
    };

    let whisper = chat(
        row.whisper.is_some(),
        ph::CHAT_CIRCLE_DOTS,
        if row.whisper.is_some() {
            "Whisper (sends in POE2)"
        } else {
            "Whisper (unavailable)"
        },
    );
    if icon_button(ui, slot(0), id(0), &whisper).clicked() {
        if let Some(w) = &row.whisper {
            send_chat_to_poe2(w.clone());
            *copied = Some(format!("whisper to {}", row.seller));
        }
    }
    let known = row.character.is_some();
    for (n, icon, ready, missing, command) in [
        (
            1,
            ph::USER_PLUS,
            "Invite (sends in POE2)",
            "Invite (no character name)",
            "/invite",
        ),
        (
            2,
            ph::HANDSHAKE,
            "Trade (sends in POE2)",
            "Trade (no character name)",
            "/tradewith",
        ),
    ] {
        let b = chat(known, icon, if known { ready } else { missing });
        if icon_button(ui, slot(n), id(n), &b).clicked() {
            if let Some(name) = &row.character {
                let line = format!("{command} {name}");
                send_chat_to_poe2(line.clone());
                *copied = Some(line);
            }
        }
    }
    // Only Instant-Buyout listings carry a teleport token; show the button only
    // then. `/hideout <stranger>` is rejected by the game ("You cannot currently
    // access this player's area"), so we never offer that dead-end fallback.
    if let Some(token) = &row.hideout_token {
        let b = IconButton {
            icon: ph::HOUSE_LINE,
            glow: Glow::Green,
            enabled: true,
            quiet: false,
            help: "Teleport to seller's hideout (Instant Buyout)",
        };
        if icon_button(ui, slot(3), id(3), &b).clicked() {
            *teleport = Some(token.clone());
            *copied = Some(format!("teleport to {}", row.seller));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{epoch_days, listed_ago};

    #[test]
    fn listing_age_is_short_and_survives_odd_input() {
        let noon = epoch_days(2026, 3, 1) * 86_400 + 12 * 3600;
        assert_eq!(epoch_days(1970, 1, 1), 0);
        assert_eq!(epoch_days(2000, 3, 1), 11_017);
        for (at, shown) in [
            ("2026-03-01T11:30:00Z", Some("30m")),
            ("2026-03-01T13:00:00Z", Some("1m")),
            ("2026-02-28T12:00:00Z", Some("24h")),
            ("2026-02-22T12:00:00Z", Some("7d")),
            ("yesterday", None),
            ("", None),
        ] {
            assert_eq!(listed_ago(at, noon).as_deref(), shown, "{at}");
        }
    }
}
