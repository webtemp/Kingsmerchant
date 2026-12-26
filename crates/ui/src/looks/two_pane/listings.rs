//! The listing rows and their chat actions.

use egui::{pos2, vec2, Color32, Id, Rect, Sense, Ui};
use egui_phosphor::regular as ph;
use trade_api::{Presence, PriceCheck};

use crate::looks::common::actions::send_chat_to_poe2;
use crate::model::{epoch_secs, fmt_age, fmt_amount};

use super::kit::{
    centred_y, icon, icon_button_at, line, medium, regular, right_aligned, semibold, tip,
};
use super::market::{currency_color, PAD};
use super::theme::{accent_gold, fade, online_dot, Tone, WARN};
use crate::looks::common::coins;

pub(super) const ROW_H: f32 = 29.0;
const PRICE_W: f32 = 118.0;
const ACTION_W: f32 = 30.0;

pub(super) struct RowData {
    pub(super) amount: String,
    pub(super) currency: String,
    pub(super) presence: Presence,
    pub(super) seller: String,
    pub(super) note: String,
    pub(super) whisper: Option<String>,
    pub(super) character: Option<String>,
    /// Instant Buyout teleport token; turns Hideout into a one-click teleport.
    pub(super) hideout_token: Option<String>,
    /// Notable item states (corrupted, unidentified, …) flagged prominently on
    /// the row so a cheap/odd listing isn't misread.
    pub(super) states: Vec<ListingState>,
}

/// A listing's notable state, shown as a coloured tag on its row.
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
            ListingState::Unidentified => "unid",
            ListingState::Mirrored => "mirrored",
            ListingState::Sanctified => "sanctified",
        }
    }

    /// (background, text) — matches the item-card state pills.
    fn colors(self) -> (Color32, Color32) {
        match self {
            ListingState::Corrupted => (
                Color32::from_rgb(0x6e, 0x1f, 0x1f),
                Color32::from_rgb(0xff, 0xb3, 0xb3),
            ),
            ListingState::Unidentified => (
                Color32::from_rgb(0x3a, 0x3a, 0x44),
                Color32::from_rgb(0xd6, 0xd6, 0xde),
            ),
            ListingState::Mirrored => (
                Color32::from_rgb(0x24, 0x3a, 0x6e),
                Color32::from_rgb(0xc9, 0xd6, 0xff),
            ),
            ListingState::Sanctified => (
                Color32::from_rgb(0x52, 0x2e, 0x6e),
                Color32::from_rgb(0xe6, 0xcf, 0xff),
            ),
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

pub(super) fn listing_rows(pc: &PriceCheck, shown: usize) -> Vec<RowData> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    pc.cheapest(shown)
        .into_iter()
        .map(|e| {
            let l = &e.listing;
            let (amount, currency) = l.price.as_ref().map_or_else(
                || ("—".to_string(), String::new()),
                |p| (fmt_amount(p.amount), p.currency.clone()),
            );
            RowData {
                amount,
                currency,
                presence: l.account.presence(),
                seller: l.account.name.clone(),
                note: l
                    .indexed
                    .as_deref()
                    .and_then(epoch_secs)
                    .map(|at| fmt_age(now - at))
                    .unwrap_or_default(),
                whisper: l.whisper.clone(),
                character: l.account.last_character_name.clone(),
                hideout_token: l.hideout_token.clone(),
                states: listing_states(&e.item),
            }
        })
        .collect()
}

pub(super) struct Picked {
    pub(super) hovered: Option<usize>,
    pub(super) copied: Option<String>,
    pub(super) teleport: Option<String>,
}

pub(super) fn rows(
    ui: &Ui,
    top: f32,
    span: egui::Rangef,
    rows: &[RowData],
    common: &str,
    lit: Option<usize>,
) -> Picked {
    let mut picked = Picked {
        hovered: None,
        copied: None,
        teleport: None,
    };
    let teleports = rows.iter().any(|r| r.hideout_token.is_some());
    for (i, row) in rows.iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(span.min, top + i as f32 * ROW_H),
            vec2(span.span(), ROW_H),
        );
        let hovered = ui.rect_contains_pointer(rect);
        if hovered {
            picked.hovered = Some(i);
        }
        let look = RowLook {
            common,
            hovered,
            lit: hovered || lit == Some(i),
            teleports,
        };
        paint_row(ui, rect, i, row, &look);
        if hovered {
            actions(ui, rect, i, row, &mut picked);
        }
    }
    picked
}

struct RowLook<'a> {
    common: &'a str,
    hovered: bool,
    lit: bool,
    teleports: bool,
}

fn paint_row(ui: &Ui, rect: Rect, index: usize, row: &RowData, look: &RowLook) {
    let RowLook {
        common,
        hovered,
        lit,
        teleports,
    } = *look;
    let house = if teleports { 22.0 } else { 0.0 };
    let tone = Tone::of(ui);
    let painter = ui.painter();
    if lit {
        painter.rect_filled(rect, 0.0, tone.wash);
        let edge = Rect::from_min_size(rect.min, vec2(2.0, rect.height()));
        painter.rect_filled(edge, 0.0, accent_gold());
    }
    let (left, right, y) = (rect.left() + PAD, rect.right() - PAD, rect.center().y);
    let gone = row.presence == Presence::Offline;
    let price_ink = if gone { tone.ink2 } else { tone.ink };
    let size = coins::fitting(painter, &row.amount, 15.0, 64.0, semibold);
    let amount = line(ui, &row.amount, semibold(size), price_ink, f32::INFINITY);
    coins::paint(painter, pos2(left + 9.0, y), 19.0, &row.currency);
    let after = centred_y(painter, left + 24.0, y, amount);
    let unit_ink = if row.currency == common {
        tone.ink3
    } else {
        currency_color(&row.currency, tone)
    };
    let unit = line(
        ui,
        &row.currency,
        medium(12.5),
        unit_ink,
        left + PRICE_W - 8.0 - after,
    );
    let cut = unit.elided;
    let end = centred_y(painter, after + 5.0, y + 1.0, unit);
    if cut {
        let cell = Rect::from_x_y_ranges(after + 5.0..=end, rect.y_range());
        let id = Id::new(("currency", index));
        tip(ui.interact(cell, id, Sense::hover()), &row.currency);
    }

    let mut x = left + PRICE_W;
    let (dot, word) = match row.presence {
        Presence::Online => (online_dot(), ""),
        Presence::Afk => (WARN, "afk"),
        Presence::Offline => (fade(tone.ink3, 0.7), "offline"),
    };
    let at = pos2(x + 4.0, y);
    if gone {
        painter.circle_stroke(at, 3.0, egui::Stroke::new(1.3_f32, dot));
    } else {
        painter.circle_filled(at, 3.5, dot);
    }
    x += 16.0;

    let token = row.hideout_token.is_some();
    let reserved = if hovered {
        actions_width(row)
    } else {
        44.0 + house
    };
    let mut room = right - reserved - 6.0 - x;
    let tags: Vec<_> = row
        .states
        .iter()
        .map(|s| {
            let (bg, fg) = s.colors();
            let label = line(ui, s.label(), medium(11.0), fg, 90.0);
            room -= label.size().x + 18.0;
            (label, bg)
        })
        .collect();
    let word = (!word.is_empty()).then(|| line(ui, word, regular(12.0), dot, 60.0));
    if let Some(word) = &word {
        room -= word.size().x + 7.0;
    }
    let (name, code) = row.seller.split_once('#').unwrap_or((&row.seller, ""));
    let seller_ink = if gone { tone.ink3 } else { tone.ink2 };
    let name = line(ui, name, regular(13.0), seller_ink, room);
    room -= name.size().x;
    x = centred_y(painter, x, y, name);
    if !code.is_empty() {
        let code = line(ui, format!("#{code}"), regular(11.5), tone.ink3, 60.0);
        if code.size().x <= room {
            x = centred_y(painter, x + 1.0, y + 0.5, code);
        }
    }
    if let Some(word) = word {
        x = centred_y(painter, x + 7.0, y, word);
    }
    for (label, bg) in tags {
        x = super::kit::tag(painter, x + 6.0, y, label, bg);
    }

    if !hovered {
        let note = line(ui, &row.note, regular(12.0), tone.ink3, 70.0);
        right_aligned(painter, right - house, y, note);
        if token {
            let at = pos2(right - 7.0, y);
            icon(painter, at, ph::HOUSE_SIMPLE, 14.0, tone.ink3);
        }
    }
}

fn actions_width(row: &RowData) -> f32 {
    ACTION_W
        * if row.hideout_token.is_some() {
            4.0
        } else {
            3.0
        }
}

fn actions(ui: &Ui, rect: Rect, index: usize, row: &RowData, picked: &mut Picked) {
    let mut left = rect.right() - PAD + 6.0 - actions_width(row);
    let base = Id::new("listing").with(index);
    let mut next = |glyph: &str, help: &str, enabled: bool| {
        let slot = Rect::from_center_size(
            pos2(left + ACTION_W / 2.0, rect.center().y),
            vec2(ACTION_W - 2.0, ROW_H - 3.0),
        );
        left += ACTION_W;
        icon_button_at(ui, slot, base.with(glyph), glyph, help, enabled).clicked()
    };
    let whisper = if row.whisper.is_some() {
        "Whisper the seller in game"
    } else {
        "This listing has no whisper"
    };
    if next(ph::CHAT_CIRCLE_DOTS, whisper, row.whisper.is_some()) {
        if let Some(text) = &row.whisper {
            send_chat_to_poe2(text.clone());
            picked.copied = Some(format!("whisper to {}", row.seller));
        }
    }
    for (glyph, command, help) in [
        (ph::USER_PLUS, "/invite", "Invite to party"),
        (ph::HANDSHAKE, "/tradewith", "Send a trade request"),
    ] {
        let help = if row.character.is_some() {
            help
        } else {
            "No character name on this listing"
        };
        if next(glyph, help, row.character.is_some()) {
            if let Some(character) = &row.character {
                let command = format!("{command} {character}");
                send_chat_to_poe2(command.clone());
                picked.copied = Some(command);
            }
        }
    }
    // `/hideout <stranger>` is refused by the game, so only a teleport token earns the button.
    if let Some(token) = &row.hideout_token {
        if next(
            ph::HOUSE_SIMPLE,
            "Teleport to the seller's hideout (Instant Buyout)",
            true,
        ) {
            picked.teleport = Some(token.clone());
            picked.copied = Some(format!("teleport to {}", row.seller));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_come_from_the_item_flags() {
        let labels = |json: serde_json::Value| -> Vec<&'static str> {
            listing_states(&json).iter().map(|s| s.label()).collect()
        };
        assert_eq!(
            labels(serde_json::json!({"corrupted": true, "identified": false})),
            ["corrupted", "unid"]
        );
        assert_eq!(
            labels(serde_json::json!({"duplicated": true, "identified": true})),
            ["mirrored"]
        );
        assert_eq!(labels(serde_json::json!({})).len(), 0);
    }
}
