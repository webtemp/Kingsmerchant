use std::time::{SystemTime, UNIX_EPOCH};

use egui::{pos2, vec2, Color32, Id, Rect, Sense, Ui};
use egui_phosphor::regular as ph;
use trade_api::{Presence, PriceCheck};

use crate::looks::common::actions::send_chat_to_poe2;
use crate::model::fmt_amount;

use super::words::{epoch_secs, fmt_age};
use crate::looks::common::coins;
use crate::SHOWN;

use super::item_card::{item_preview, ItemPreview, Tag};
use super::kit::{self, bold, medium};
use super::shape::{Blade, Side};
use super::theme;
use super::wings::Wings;

const AMOUNT: f32 = 62.0;
const UNIT: f32 = 50.0;
const ACTION: f32 = 29.0;

pub(super) struct Offer {
    amount: String,
    unit: String,
    presence: Presence,
    seller: String,
    aside: String,
    whisper: Option<String>,
    character: Option<String>,
    // Only Instant Buyout listings carry one; `/hideout <stranger>` is refused by the game.
    hideout_token: Option<String>,
    pub(super) item: Option<ItemPreview>,
}

pub(super) struct Deal<'a> {
    pub(super) copied: &'a mut Option<String>,
    pub(super) teleport: &'a mut Option<String>,
}

pub(super) fn listing_offers(pc: &PriceCheck) -> Vec<Offer> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    pc.cheapest(SHOWN)
        .into_iter()
        .map(|entry| {
            let listing = &entry.listing;
            let price = listing.price.as_ref();
            let indexed = listing.indexed.as_deref().and_then(epoch_secs);
            Offer {
                amount: price.map_or_else(|| "—".to_string(), |p| fmt_amount(p.amount)),
                unit: price.map(|p| p.currency.clone()).unwrap_or_default(),
                presence: listing.account.presence(),
                seller: listing.account.name.clone(),
                aside: indexed.map(|at| fmt_age(now - at)).unwrap_or_default(),
                whisper: listing.whisper.clone(),
                character: listing.account.last_character_name.clone(),
                hideout_token: listing.hideout_token.clone(),
                item: Some(item_preview(&entry.item)),
            }
        })
        .collect()
}

pub(super) fn exchange_offers(offers: &[trade_api::ExchangeOffer], pay: &str) -> Vec<Offer> {
    offers
        .iter()
        .map(|o| Offer {
            amount: fmt_amount(o.unit_price),
            unit: pay.to_lowercase(),
            // Bulk-exchange offers only carry a boolean online flag (no AFK state).
            presence: if o.online {
                Presence::Online
            } else {
                Presence::Offline
            },
            seller: o.account.clone(),
            aside: o
                .stock
                .map(|s| format!("stock {}", fmt_amount(s)))
                .unwrap_or_default(),
            whisper: o.whisper.clone(),
            character: o.character.clone(),
            hideout_token: None,
            item: None,
        })
        .collect()
}

fn open_id() -> Id {
    Id::new("open-offer")
}

pub(super) fn show_offers(
    ui: &mut Ui,
    wings: &Wings,
    offers: &[Offer],
    from: usize,
    usual_unit: &str,
    result: u64,
    deal: &mut Deal,
) -> Option<usize> {
    let (for_result, mut open) = ui
        .data(|d| d.get_temp::<(u64, usize)>(open_id()))
        .unwrap_or((result, 0));
    if for_result != result || open >= offers.len() {
        open = 0;
    }
    let teleports = offers.iter().any(|o| o.hideout_token.is_some());
    let mut hovered = None;
    for (i, offer) in offers.iter().enumerate() {
        let Some(blade) = wings.row(ui, Side::Right, from + i) else {
            continue;
        };
        let reach = blade.rect().expand2(vec2(0.0, super::shape::GAP / 2.0));
        if ui.rect_contains_pointer(reach) {
            hovered = Some(i);
            open = i;
        }
        let row = Row {
            offer,
            open: open == i,
            hovered: hovered == Some(i),
            usual: offer.unit == usual_unit,
            teleports,
        };
        row.draw(ui, &blade, i, deal);
    }
    ui.set_opacity(1.0);
    ui.data_mut(|d| d.insert_temp(open_id(), (result, open)));
    hovered
}

struct Row<'a> {
    offer: &'a Offer,
    open: bool,
    hovered: bool,
    usual: bool,
    teleports: bool,
}

impl Row<'_> {
    fn draw(&self, ui: &mut Ui, blade: &Blade, index: usize, deal: &mut Deal) {
        let offer = self.offer;
        let fill = if self.hovered {
            theme::raised().gamma_multiply(kit::alpha())
        } else {
            theme::ink()
        };
        blade.paint(ui.painter(), fill, theme::rim());
        let rect = blade.inner();
        let away = offer.presence == Presence::Offline && !self.hovered;
        let strong = if away { theme::dim() } else { theme::text() };

        let coin = pos2(rect.min.x + 9.0, rect.center().y);
        coins::paint(ui.painter(), coin, 19.0, &offer.unit);
        let size = coins::fitting(ui.painter(), &offer.amount, 18.0, AMOUNT - 22.0, bold);
        let amount = kit::line(ui, &[(&offer.amount, bold(size), strong)], AMOUNT);
        let spot = rect.with_max_x(rect.min.x + AMOUNT);
        kit::right(ui.painter(), spot, amount);
        let unit_color = match offer.unit.as_str() {
            _ if self.usual => theme::dim(),
            "divine" => theme::DIVINE,
            "chaos" => theme::CHAOS,
            _ => theme::text(),
        };
        let unit = kit::line(ui, &[(&offer.unit, medium(15.0), unit_color)], UNIT);
        let spot = rect.with_min_x(rect.min.x + AMOUNT + 5.0);
        let cut = unit.elided;
        let shown = kit::left(ui.painter(), spot, unit);
        if cut {
            let cell = Rect::from_x_y_ranges(shown.x_range(), blade.rect().y_range());
            let id = Id::new("offer-unit").with(index);
            kit::tip(ui, &ui.interact(cell, id, Sense::hover()), &offer.unit);
        }

        let x = rect.min.x + AMOUNT + UNIT + 17.0;
        presence_dot(ui, pos2(x, rect.center().y), offer.presence);
        let mut rest = rect.with_min_x(x + 10.0);
        rest.max.x = if self.open {
            self.actions(ui, blade, rect, index, deal)
        } else {
            self.aside(ui, rect)
        } - 8.0;

        let (name, number) = match offer.seller.split_once('#') {
            Some((name, number)) => (name, format!("#{number}")),
            None => (offer.seller.as_str(), String::new()),
        };
        let mut runs = vec![
            (name, medium(15.0), strong),
            (number.as_str(), medium(13.0), theme::faint()),
        ];
        let afk = (offer.presence == Presence::Afk)
            .then(|| kit::line(ui, &[("afk", medium(13.0), theme::WARN)], f32::INFINITY));
        let room = rest.width() - afk.as_ref().map_or(0.0, |afk| afk.size().x + 7.0);
        if kit::line(ui, &runs, f32::INFINITY).size().x > room {
            runs.pop();
        }
        let name = kit::left(ui.painter(), rest, kit::line(ui, &runs, room));
        if let Some(afk) = afk {
            kit::left(ui.painter(), rest.with_min_x(name.right() + 7.0), afk);
        }
    }

    fn aside(&self, ui: &Ui, rect: Rect) -> f32 {
        let offer = self.offer;
        let painter = ui.painter();
        let aside = kit::line(ui, &[(&offer.aside, medium(13.0), theme::dim())], 80.0);
        let house = if self.teleports { 24.0 } else { 0.0 };
        let mut x = kit::right(painter, rect.with_max_x(rect.max.x - house), aside).left();
        if offer.hideout_token.is_some() {
            let c = pos2(rect.max.x + 6.0 - ACTION / 2.0, rect.center().y);
            let spot = Rect::from_center_size(c, vec2(16.0, 16.0));
            kit::draw_icon(painter, spot, ph::HOUSE, 15.0, theme::accent());
        }
        for (name, color) in offer.states() {
            let galley = kit::line(ui, &[(name, medium(13.0), *color)], 90.0);
            x = kit::right(painter, rect.with_max_x(x - 8.0), galley).left();
        }
        x
    }

    fn actions(&self, ui: &Ui, blade: &Blade, rect: Rect, index: usize, deal: &mut Deal) -> f32 {
        let offer = self.offer;
        let mut x = rect.max.x + 6.0;
        let id = Id::new("offer-action").with(index);
        let mut spot = || {
            x -= ACTION;
            Rect::from_min_size(
                pos2(x, blade.rect().min.y),
                vec2(ACTION, blade.rect().height()),
            )
        };
        if let Some(token) = &offer.hideout_token {
            let help = "Teleport to the seller's hideout (Instant Buyout)";
            if kit::icon_button(ui, spot(), id.with("hideout"), ph::HOUSE, help, true) {
                *deal.teleport = Some(token.clone());
                *deal.copied = Some(format!("teleport to {}", offer.seller));
            }
        }
        let command = |verb: &str| offer.character.as_ref().map(|c| format!("/{verb} {c}"));
        for (icon, name, chat) in [
            (ph::HANDSHAKE, "Trade", command("tradewith")),
            (ph::USER_PLUS, "Invite", command("invite")),
        ] {
            let help = match &chat {
                Some(chat) => format!("{name}: sends {chat}"),
                None => format!("{name}: this listing has no character name"),
            };
            if kit::icon_button(ui, spot(), id.with(name), icon, &help, chat.is_some()) {
                if let Some(chat) = chat {
                    send_chat_to_poe2(chat.clone());
                    *deal.copied = Some(chat);
                }
            }
        }
        let help = if offer.whisper.is_some() {
            "Whisper the seller"
        } else {
            "Whisper: this listing doesn't take whispers"
        };
        let live = offer.whisper.is_some();
        if kit::icon_button(
            ui,
            spot(),
            id.with("whisper"),
            ph::CHAT_CIRCLE_DOTS,
            help,
            live,
        ) {
            if let Some(whisper) = &offer.whisper {
                send_chat_to_poe2(whisper.clone());
                *deal.copied = Some(format!("whisper to {}", offer.seller));
            }
        }
        x
    }
}

impl Offer {
    fn states(&self) -> &[Tag] {
        self.item.as_ref().map_or(&[], |item| &item.states)
    }
}

fn presence_dot(ui: &Ui, center: egui::Pos2, presence: Presence) {
    let painter = ui.painter();
    match presence {
        Presence::Online => painter.circle_filled(center, 4.0, theme::online()),
        Presence::Afk => painter.circle_filled(center, 4.0, theme::WARN),
        Presence::Offline => {
            painter.circle_stroke(center, 3.5, egui::Stroke::new(1.5_f32, theme::faint()))
        }
    };
}

pub(super) fn facts(ui: &mut Ui, wings: &Wings, rows: &[(&str, String, Color32)]) {
    for (i, (name, value, color)) in rows.iter().enumerate() {
        let Some(blade) = wings.row(ui, Side::Right, i) else {
            continue;
        };
        blade.paint(ui.painter(), theme::ink(), theme::rim());
        let rect = blade.inner();
        let name = kit::line(ui, &[(name, medium(15.0), theme::dim())], 150.0);
        kit::left(ui.painter(), rect, name);
        let rest = rect.with_min_x(rect.min.x + 132.0);
        let value = kit::line(ui, &[(value, bold(16.0), *color)], rest.width());
        kit::left(ui.painter(), rest, value);
    }
    ui.set_opacity(1.0);
}
