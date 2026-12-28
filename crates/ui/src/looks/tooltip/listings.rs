use egui::{pos2, vec2, Align, Color32, CursorIcon, Id, Rect, Sense, Ui};
use egui_phosphor::regular as ph;
use trade_api::{Presence, ResultEntry};

use super::Screens;
use crate::looks::common::actions::send_chat_to_poe2;
use crate::looks::common::coins;
use crate::model::fmt_amount;
use crate::pages::{Page, Pager, UNPRICED_PAGE};
use crate::{CopyStatus, SHOWN};

use super::item_card::{json_states, listing_facts, show_facts};
use super::kit::{self, float_plate, row_at, seal_button, tip, ROW};
use super::paint::{band, body, caps, coin, currency_color, galley, paragraph, put, text};
use super::theme::{accent_gold, bronze, faint, ink, mix, muted, online_dot, DANGER, WARN};

const AMOUNT_EDGE: f32 = 62.0;
const SELLER_LEFT: f32 = 146.0;

pub(super) struct RowData<'a> {
    pub(super) key: &'a str,
    pub(super) amount: Option<f64>,
    pub(super) currency: &'a str,
    pub(super) presence: Presence,
    pub(super) seller: &'a str,
    pub(super) aside: String,
    pub(super) whisper: Option<&'a str>,
    pub(super) character: Option<&'a str>,
    /// Instant Buyout token; only these rows offer the hideout teleport.
    pub(super) hideout_token: Option<&'a str>,
    pub(super) item: Option<&'a serde_json::Value>,
}

#[derive(Default)]
pub(super) struct LedgerActions {
    pub(super) sent: Option<String>,
    pub(super) teleport: Option<String>,
    pub(super) hot: Option<(f64, String)>,
    pub(super) page: Option<usize>,
}

pub(super) fn listing_rows<'a>(listings: &[&'a ResultEntry]) -> Vec<RowData<'a>> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    listings
        .iter()
        .map(|e| {
            let l = &e.listing;
            RowData {
                key: &e.id,
                amount: l.price.as_ref().map(|p| p.amount),
                currency: l.price.as_ref().map_or("", |p| p.currency.as_str()),
                presence: l.account.presence(),
                seller: &l.account.name,
                aside: l
                    .indexed
                    .as_deref()
                    .and_then(|at| age(at, now))
                    .unwrap_or_default(),
                whisper: l.whisper.as_deref(),
                character: l.account.last_character_name.as_deref(),
                hideout_token: l.hideout_token.as_deref(),
                item: Some(&e.item),
            }
        })
        .collect()
}

fn age(indexed: &str, now: i64) -> Option<String> {
    let number = |range: std::ops::Range<usize>| indexed.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute) = (number(11..13)?, number(14..16)?);
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = shifted.div_euclid(400);
    let of_era = shifted.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    let minutes = ((now - days * 86_400 - hour * 3600 - minute * 60) / 60).max(0);
    Some(match minutes {
        0..60 => format!("{}m", minutes.max(1)),
        60..1440 => format!("{}h", minutes / 60),
        _ => format!("{}d", minutes / 1440),
    })
}

impl Screens<'_> {
    pub(super) fn ledger_header(&self, ui: &mut Ui, words: &str) -> bool {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        let failed = matches!(self.app.copy_status, Some(CopyStatus::Failed(_)));
        let words = if failed { "" } else { words };
        let base = pos2(rect.left(), rect.bottom() - 10.0);
        let color = mix(ink(), accent_gold(), 0.45);
        let title = text(ui.painter(), base, Align::Min, words, caps(16.0), color);
        self.header_aside(ui, rect, title.right() + 20.0, failed)
    }

    fn header_aside(&self, ui: &Ui, rect: Rect, left: f32, whole: bool) -> bool {
        let at = pos2(rect.right(), rect.bottom() - 10.0);
        if let Some((icon, words, color)) = self.status_words() {
            let (at, align, room) = if whole {
                (pos2(rect.left(), at.y), Align::Min, rect.width())
            } else {
                (at, Align::Max, rect.right() - left)
            };
            let words = format!("{icon} {words}");
            let g = galley(ui.painter(), &words, body(14.5), color, room);
            let elided = g.elided;
            let spot = put(ui.painter(), at, align, g);
            if elided {
                let resp = ui.interact(spot, ui.scope_id().with("status"), Sense::hover());
                tip(ui, &resp, &words);
            }
            return false;
        }
        let Some(reason) = self.app.results_anonymous else {
            return false;
        };
        let words = format!("{} Anonymous search", ph::WARNING);
        let g = galley(ui.painter(), &words, body(14.0), WARN, rect.right() - left);
        let spot = put(ui.painter(), at, Align::Max, g);
        let resp = ui.interact(spot, ui.scope_id().with("anonymous"), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let words = format!(
            "Searched without a session: POESESSID is {reason}, so hideout teleport is \
             unavailable. Click to open Settings."
        );
        tip(ui, &resp, &words);
        resp.clicked()
    }

    pub(super) fn paged_ledger(&mut self, ui: &mut Ui, pager: &Pager) -> LedgerActions {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        let mut page = None;
        let left = kit::pager(ui, rect, pager, &mut page);
        let to_settings = self.header_aside(ui, rect, left + 16.0, false);
        let top = ui.cursor().top();
        let mut acts = LedgerActions::default();
        match self.app.shown_page() {
            Page::Listings(listings) if listings.is_empty() => {
                words(ui, UNPRICED_PAGE, muted());
            }
            Page::Listings(listings) => acts = ledger(ui, &listing_rows(&listings)),
            Page::Loading(text) => {
                ledger_skeleton(ui);
                let over = Rect::from_min_max(pos2(rect.left(), top), ui.min_rect().max);
                let g = galley(ui.painter(), &text, body(15.0), ink(), over.width());
                let bed = Rect::from_center_size(over.center(), g.size() + vec2(28.0, 12.0));
                float_plate(ui.painter(), bed);
                ui.painter().galley(bed.min + vec2(14.0, 6.0), g, ink());
            }
            Page::Failed(text) => {
                words(ui, &text, DANGER);
                ui.vertical_centered(|ui| {
                    if seal_button(ui, "Try again", false).clicked() {
                        page = Some(pager.page);
                    }
                });
            }
        }
        let left = top + SHOWN as f32 * ROW - ui.cursor().top();
        ui.add_space(left.max(0.0));
        self.app.settings_requested |= to_settings;
        if pager.page > 0 {
            acts.hot = None;
        }
        LedgerActions { page, ..acts }
    }

    pub(super) fn status_words(&self) -> Option<(&'static str, String, Color32)> {
        match self.app.copy_status.as_ref()? {
            CopyStatus::Sent(what) => {
                Some((ph::CHECK_CIRCLE, format!("Sent {what}"), online_dot()))
            }
            CopyStatus::Failed(e) => Some((ph::WARNING, e.clone(), DANGER)),
        }
    }
}

fn words(ui: &mut Ui, words: &str, color: Color32) {
    ui.add_space(SHOWN as f32 * ROW * 0.34);
    let width = ui.available_width();
    let g = paragraph(ui.painter(), words, body(15.0), color, width, Align::Center);
    let (rect, _) = ui.allocate_exact_size(vec2(width, g.size().y + 10.0), Sense::hover());
    ui.painter().galley(rect.center_top(), g, color);
}

pub(super) fn ledger_skeleton(ui: &mut Ui) {
    for i in 0..SHOWN {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let y = rect.center().y;
        let color = bronze().gamma_multiply(0.22);
        let seller = 110.0 + (i * 37 % 60) as f32;
        for (x, w) in [
            (AMOUNT_EDGE - 20.0, 20.0),
            (AMOUNT_EDGE + 8.0, 46.0),
            (SELLER_LEFT + 14.0, seller),
            (rect.width() - 24.0, 24.0),
        ] {
            let bar = Rect::from_min_size(pos2(rect.left() + x, y - 3.0), vec2(w, 6.0));
            ui.painter().rect_filled(bar, 0.0, color);
        }
    }
}

pub(super) fn ledger(ui: &mut Ui, rows: &[RowData]) -> LedgerActions {
    let mut out = LedgerActions::default();
    let mut hovered = None;
    let teleports = rows.iter().any(|r| r.hideout_token.is_some());
    for (i, row) in rows.iter().enumerate() {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let hot = ui.rect_contains_pointer(rect);
        if i > 0 {
            let line = Rect::from_min_size(rect.min, vec2(rect.width(), 1.0));
            ui.painter()
                .rect_filled(line, 0.0, bronze().gamma_multiply(0.13));
        }
        if hot {
            band(ui.painter(), rect, accent_gold().gamma_multiply(0.13));
            out.hot = row.amount.map(|a| (a, row.currency.to_string()));
        }
        price_cell(ui, rect, Id::unique(("currency", i)), row);
        let edge = if hot {
            row_actions(ui, rect, Id::unique(("ledger", i)), row, &mut out)
        } else {
            row_asides(ui, rect, row, teleports)
        };
        seller_cell(ui, rect, row, edge);
        if hot {
            let at = ui.input(|i| i.pointer.hover_pos());
            if at.is_some_and(|p| p.x < edge - 6.0) {
                hovered = row.item.map(|item| (row.key, item, rect));
            }
        }
    }
    if let Some((key, item, rect)) = hovered {
        show_facts(ui.ctx(), &listing_facts(key, item), rect);
    }
    out
}

fn price_cell(ui: &Ui, rect: Rect, id: Id, row: &RowData) {
    let tone = currency_color(row.currency);
    let at = row_at(rect, AMOUNT_EDGE);
    let amount = row
        .amount
        .map_or_else(|| "\u{2014}".to_string(), fmt_amount);
    let bright = mix(tone, Color32::WHITE, 0.35);
    let size = coins::fitting(ui.painter(), &amount, 17.0, AMOUNT_EDGE - 20.0, body);
    text(ui.painter(), at, Align::Max, &amount, body(size), bright);
    if !row.currency.is_empty() {
        let c = pos2(rect.left() + 9.0, rect.center().y);
        coin(ui.painter(), c, 6.5, row.currency);
    }
    let at = row_at(rect, AMOUNT_EDGE + 6.0);
    let color = mix(tone, muted(), 0.4);
    let g = galley(ui.painter(), row.currency, caps(15.0), color, 66.0);
    let cut = g.elided;
    let name = put(ui.painter(), at, Align::Min, g);
    if cut {
        let cell = Rect::from_x_y_ranges(name.x_range(), rect.y_range());
        tip(ui, &ui.interact(cell, id, Sense::hover()), row.currency);
    }
}

fn seller_cell(ui: &Ui, rect: Rect, row: &RowData, edge: f32) {
    let (dot, word) = match row.presence {
        Presence::Online => (online_dot(), ""),
        Presence::Afk => (WARN, "away"),
        Presence::Offline => (faint(), "offline"),
    };
    let c = pos2(rect.left() + SELLER_LEFT, rect.center().y);
    ui.painter().circle_filled(c, 3.4, dot);
    let at = row_at(rect, SELLER_LEFT + 11.0);
    let color = if row.presence == Presence::Offline {
        muted()
    } else {
        ink()
    };
    let word_w = if word.is_empty() {
        0.0
    } else {
        galley(ui.painter(), word, caps(13.5), dot, 80.0).size().x + 8.0
    };
    let room = edge - at.x - 10.0 - word_w;
    let g = galley(ui.painter(), row.seller, body(15.0), color, room);
    let end = put(ui.painter(), at, Align::Min, g).right();
    if !word.is_empty() {
        let at = pos2(end + 8.0, at.y);
        let tone = if row.presence == Presence::Afk {
            WARN
        } else {
            muted()
        };
        text(ui.painter(), at, Align::Min, word, caps(13.5), tone);
    }
}

fn row_asides(ui: &Ui, rect: Rect, row: &RowData, teleports: bool) -> f32 {
    let base = row_at(rect, 0.0).y;
    let mut x = rect.right();
    if teleports {
        x -= 20.0;
    }
    if !row.aside.is_empty() {
        let at = pos2(x, base);
        text(
            ui.painter(),
            at,
            Align::Max,
            &row.aside,
            body(14.0),
            muted(),
        );
        x -= 34.0;
    }
    if row.hideout_token.is_some() {
        let at = pos2(rect.right(), base + 0.5);
        text(
            ui.painter(),
            at,
            Align::Max,
            ph::HOUSE,
            body(14.0),
            accent_gold(),
        );
    }
    for (word, color) in row.item.map_or_default(json_states).iter().rev() {
        let at = pos2(x, base);
        x = text(ui.painter(), at, Align::Max, word, caps(13.5), *color).left() - 8.0;
    }
    x
}

fn row_actions(ui: &Ui, rect: Rect, id: Id, row: &RowData, out: &mut LedgerActions) -> f32 {
    let seller = row.seller;
    let mut x = rect.right();
    let mut act = |word: &str, hint: &str, enabled: bool, strong: bool| -> bool {
        let g = galley(ui.painter(), word, caps(15.0), ink(), f32::INFINITY);
        let cell = Rect::from_min_max(
            pos2(x - g.size().x - 10.0, rect.top()),
            pos2(x, rect.bottom()),
        );
        x = cell.left();
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let resp = ui.interact(cell, id.with(word), sense);
        let color = match (enabled, resp.contains_pointer(), strong) {
            (false, ..) => faint(),
            (_, true, _) => mix(accent_gold(), Color32::WHITE, 0.45),
            (_, _, true) => accent_gold(),
            _ => ink(),
        };
        if enabled && resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let at = pos2(cell.center().x, row_at(rect, 0.0).y);
        text(ui.painter(), at, Align::Center, word, caps(15.0), color);
        tip(ui, &resp, hint);
        resp.clicked()
    };
    // `/hideout <stranger>` is rejected by the game, so only token rows get this.
    if let Some(token) = row.hideout_token {
        let hint = "Teleport to the seller's hideout (Instant Buyout)";
        if act("Hideout", hint, true, true) {
            out.teleport = Some(token.to_string());
            out.sent = Some(format!("teleport to {seller}"));
        }
    }
    let known = row.character.is_some();
    let nameless = "The listing names no character";
    let hint = if known {
        "Sends /tradewith in the game"
    } else {
        nameless
    };
    if act("Trade", hint, known, false) {
        if let Some(c) = row.character {
            let command = format!("/tradewith {c}");
            send_chat_to_poe2(command.clone());
            out.sent = Some(command);
        }
    }
    let hint = if known {
        "Sends /invite in the game"
    } else {
        nameless
    };
    if act("Invite", hint, known, false) {
        if let Some(c) = row.character {
            let command = format!("/invite {c}");
            send_chat_to_poe2(command.clone());
            out.sent = Some(command);
        }
    }
    let hint = if row.whisper.is_some() {
        "Sends the whisper in the game"
    } else {
        "This listing takes no whisper"
    };
    let offered = row.whisper.is_some() || row.hideout_token.is_none();
    if offered && act("Whisper", hint, row.whisper.is_some(), false) {
        if let Some(w) = row.whisper {
            send_chat_to_poe2(w.to_string());
            out.sent = Some(format!("whisper to {seller}"));
        }
    }
    x
}

#[cfg(test)]
mod tests {
    use super::age;

    #[test]
    fn listing_age_is_short_and_survives_odd_input() {
        let noon = 1_798_200_000;
        assert_eq!(age("2026-12-25T11:59:30Z", noon).as_deref(), Some("1m"));
        assert_eq!(age("2026-12-25T10:58:00Z", noon).as_deref(), Some("1h"));
        assert_eq!(age("2026-12-23T09:00:00Z", noon).as_deref(), Some("2d"));
        assert_eq!(age("2026-02-28T12:00:00Z", noon).as_deref(), Some("300d"));
        assert_eq!(age("2027-01-01T00:00:00Z", noon).as_deref(), Some("1m"));
        assert_eq!(age("yesterday", noon), None);
        assert_eq!(age("", noon), None);
    }
}
