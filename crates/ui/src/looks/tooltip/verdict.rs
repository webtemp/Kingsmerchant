use egui::{
    pos2, vec2, Align, Color32, CursorIcon, Painter, Pos2, Rangef, Rect, Sense, Stroke, Ui, Vec2,
};
use parser::{Item, ModSource, Rarity};
use trade_api::{PriceCheck, PriceEstimate};

use super::Screens;
use crate::looks::common::colors::rarity_color;
use crate::model::{capitalised, fmt_amount, ExchangePhase, Phase, PriceMode, ScoutPhase};

use super::item_card::{is_foil, item_facts, show_facts, show_icon};
use super::kit::{lingering, seal_button, tip};
use super::paint::{
    body, caps, coin, currency_color, diamond, display, fade_line, galley, glow, paragraph, put,
    runs, taper, text,
};
use super::theme::{accent_gold, bronze, faint, ground, header_bg, ink, mix, muted, DANGER, WARN};

const ESTIMATE_BLUE: Color32 = Color32::from_rgb(0x7e, 0xc8, 0xff);
const PLAQUE: f32 = 178.0;
const ESTIMATE: f32 = 20.0;
const BLANK: f32 = 138.0;

enum Headline {
    Price {
        amount: f64,
        currency: String,
        aside: Option<String>,
        under: String,
        scale: Option<Scale>,
    },
    Working {
        title: String,
        under: String,
    },
    Words {
        title: String,
        under: String,
        color: Color32,
    },
}

struct Scale {
    marks: Vec<(f64, usize)>,
    at: f64,
    band: Option<(f64, f64)>,
    unit: String,
    seller_marks: bool,
}

impl Screens<'_> {
    pub(super) fn plaque(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let headline = self.headline();
        let rare = self.app.mode == PriceMode::Item
            && self
                .app
                .item
                .as_ref()
                .is_some_and(|i| i.rarity == Rarity::Rare);
        let has_estimate = rare && (self.app.estimate_loading || self.app.estimate.is_some());
        let height = match (&self.app.item, has_estimate) {
            (None, _) => BLANK,
            (_, true) => PLAQUE + ESTIMATE,
            (_, false) => PLAQUE,
        };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        self.paint_ground(ui, rect);
        self.nameplate(ui, rect);
        let mid = rect.center().x;
        match &headline {
            Headline::Price {
                amount,
                currency,
                aside,
                under,
                scale,
            } => {
                let base = pos2(mid, rect.top() + 101.0);
                price_line(
                    ui.painter(),
                    base,
                    rect,
                    *amount,
                    currency,
                    aside.as_deref(),
                );
                let at = pos2(mid, rect.top() + 122.0);
                text(ui.painter(), at, Align::Center, under, body(14.5), muted());
                if let Some(scale) = scale {
                    let hot = self.app.looks.tooltip.hot_price.as_ref();
                    let hot = hot.filter(|(_, c)| *c == scale.unit).map(|(a, _)| *a);
                    scale.paint(ui, rect, rect.top() + 146.0, hot);
                }
            }
            Headline::Working { title, under } => {
                let end = words(ui.painter(), rect, title, under, accent_gold());
                sweep(ui, rect, end + 20.0);
            }
            Headline::Words {
                title,
                under,
                color,
            } => {
                let end = words(ui.painter(), rect, title, under, *color);
                let fresh = self.app.item.is_none() && self.app.hint.is_none();
                if fresh && matches!(self.app.phase, Phase::Idle) {
                    let version = concat!("version ", env!("CARGO_PKG_VERSION"));
                    let at = pos2(mid, end + 18.0);
                    text(
                        ui.painter(),
                        at,
                        Align::Center,
                        version,
                        caps(13.5),
                        muted(),
                    );
                }
            }
        }
        if has_estimate && !self.between_items() {
            let at = pos2(mid, rect.bottom() - 9.0);
            estimate_line(ui, at, self.app.estimate.as_ref());
        }
        if self.app.hint.is_some() && self.app.item.is_some() && !self.app.awaiting_copy {
            let size = vec2(200.0, 24.0);
            let spot = Rect::from_center_size(pos2(mid, rect.top() + 154.0), size);
            let mut spot = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(spot)
                    .layout(egui::Layout::top_down(Align::Center)),
            );
            if seal_button(&mut spot, "Back to the last item", false).clicked() {
                self.app.hint = None;
                ctx.request_repaint();
            }
        }
    }

    fn paint_ground(&self, ui: &Ui, rect: Rect) {
        let tint = self
            .app
            .item
            .as_ref()
            .map_or(accent_gold(), |i| rarity_color(&i.rarity));
        let wide = Rect::from_min_max(
            pos2(rect.left() - 13.0, rect.top() - 40.0),
            pos2(rect.right() + 13.0, rect.bottom()),
        );
        let painter = ui.painter().with_clip_rect(wide);
        let drop = if self.app.item.is_some() { 74.0 } else { 48.0 };
        let heart = pos2(rect.center().x, rect.top() + drop);
        let bed = mix(header_bg(), accent_gold(), 0.06).gamma_multiply(0.95);
        glow(&painter, heart, vec2(rect.width() * 0.62, 128.0), bed);
        let halo = mix(tint, accent_gold(), 0.4).gamma_multiply(0.2);
        glow(&painter, heart, vec2(rect.width() * 0.42, 74.0), halo);
        let line = mix(bronze(), tint, 0.25);
        fade_line(ui.painter(), rect.x_range(), rect.bottom() - 1.0, line);
    }

    fn nameplate(&self, ui: &mut Ui, rect: Rect) {
        let mid = rect.center().x;
        let Some(item) = self.app.item.as_ref().filter(|_| !self.between_items()) else {
            return;
        };
        let color = if is_foil(item) {
            foil_shimmer(ui.input(|i| i.time))
        } else {
            rarity_color(&item.rarity)
        };
        let title = item.name.as_deref().or(item.base_type.as_deref());
        let title = title.unwrap_or("Unknown item");
        let g = galley(
            ui.painter(),
            title,
            display(19.0),
            color,
            rect.width() - 20.0,
        );
        let name = put(ui.painter(), pos2(mid, rect.top() + 20.0), Align::Center, g);

        let gap = "  \u{b7}  ";
        let mut parts = Vec::new();
        let kind = match &item.name {
            Some(_) => item.base_type.as_deref(),
            None => (!item.item_class.is_empty()).then_some(item.item_class.as_str()),
        };
        if let Some(kind) = kind {
            parts.push((kind, caps(14.5), mix(color, ink(), 0.22)));
        }
        let states = item_states(item);
        for (word, tone) in &states {
            if !parts.is_empty() {
                parts.push((gap, caps(14.5), faint()));
            }
            parts.push((word, caps(14.5), *tone));
        }
        let g = runs(ui.painter(), &parts, rect.width() - 16.0);
        let kind = put(ui.painter(), pos2(mid, rect.top() + 38.0), Align::Center, g);
        let resp = ui.interact(name.union(kind), ui.id().with("nameplate"), Sense::hover());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Help);
        }
        if lingering(ui, &resp) {
            show_facts(ui.ctx(), &item_facts(item), rect);
        }
        if self.app.mode == PriceMode::Exchange {
            if let Some(url) = &self.app.icon_url {
                let corner = pos2(name.left() - 50.0, rect.top() - 5.0);
                let spot = Rect::from_min_size(corner, Vec2::splat(40.0));
                let mut spot = ui.new_child(egui::UiBuilder::new().max_rect(spot));
                show_icon(&mut spot, url, 40.0);
            }
        }
    }

    fn headline(&self) -> Headline {
        if self.app.awaiting_copy {
            return Headline::Working {
                title: "Reading the item".to_string(),
                under: "Waiting for the game to copy it".to_string(),
            };
        }
        if let Some(hint) = &self.app.hint {
            let (title, under) = hint.split_once(" \u{2014} ").unwrap_or(("Missed", hint));
            return Headline::Words {
                title: title.to_string(),
                under: capitalised(under),
                color: WARN,
            };
        }
        if let Phase::Failed(e) = &self.app.phase {
            let (title, under) = failure(e);
            return Headline::Words {
                title,
                under,
                color: DANGER,
            };
        }
        if let (Some(wait), true) = (self.app.client.retry_in(), self.plaque_counts_down()) {
            let secs = (wait.as_millis() as u64).div_ceil(1000);
            return Headline::Words {
                title: format!("Trying again in {secs}s"),
                under: "Rate limited: the trade site is holding us back for a moment".to_string(),
                color: WARN,
            };
        }
        match self.app.mode {
            PriceMode::Item => self.item_headline(),
            PriceMode::Exchange => self.exchange_headline(),
        }
    }

    pub(super) fn plaque_counts_down(&self) -> bool {
        let waiting = match self.app.mode {
            PriceMode::Item => matches!(self.app.phase, Phase::Loading),
            PriceMode::Exchange => matches!(self.app.exchange_phase, ExchangePhase::Loading),
        };
        waiting && !self.app.awaiting_copy && self.app.hint.is_none()
    }

    fn item_headline(&self) -> Headline {
        match &self.app.phase {
            Phase::Loading => Headline::Working {
                title: "Searching".to_string(),
                under: "Asking the trade site for items like this one".to_string(),
            },
            Phase::Done(pc) => self.priced(pc),
            _ => Headline::Words {
                title: "Kingsmerchant".to_string(),
                under: format!(
                    "Hover an item and press {} to learn its price",
                    self.app.config.hotkey_quick
                ),
                color: accent_gold(),
            },
        }
    }

    fn priced(&self, pc: &PriceCheck) -> Headline {
        let Some(median) = pc.median_price() else {
            let none = pc.total == 0;
            return Headline::Words {
                title: if none {
                    "Nothing like it"
                } else {
                    "No asking price"
                }
                .to_string(),
                under: if none {
                    "No listing matches every lit line. Put one out, or lower a number."
                } else {
                    "Matching items are listed, but none of them names a price."
                }
                .to_string(),
                color: ink(),
            };
        };
        let shown = pc.cheapest(crate::SHOWN);
        let mut marks: Vec<(f64, usize)> = Vec::new();
        for price in shown.iter().filter_map(|e| e.listing.price.as_ref()) {
            if price.currency != median.currency {
                continue;
            }
            match marks.iter_mut().find(|(a, _)| *a == price.amount) {
                Some((_, n)) => *n += 1,
                None => marks.push((price.amount, 1)),
            }
        }
        let same: usize = marks.iter().map(|(_, n)| n).sum();
        let under = if same == shown.len() {
            format!("median of the {same} cheapest")
        } else {
            format!(
                "median of the {same} cheapest priced in {}",
                median.currency
            )
        };
        let band = self
            .app
            .estimate
            .as_ref()
            .filter(|e| e.currency == median.currency)
            .map(|e| (e.min, e.max));
        Headline::Price {
            amount: median.amount,
            currency: median.currency.clone(),
            aside: None,
            under,
            scale: Some(Scale {
                marks,
                at: median.amount,
                band,
                unit: median.currency,
                seller_marks: true,
            }),
        }
    }

    fn exchange_headline(&self) -> Headline {
        let working = |under: &str| Headline::Working {
            title: "Searching".to_string(),
            under: under.to_string(),
        };
        match (&self.app.scout_phase, &self.app.exchange_phase) {
            (ScoutPhase::Done(p), _) => {
                let scale = match (p.low, p.high) {
                    (Some(lo), Some(hi)) if hi > lo => Some(Scale {
                        marks: vec![(lo, 1), (hi, 1)],
                        at: p.exalted,
                        band: None,
                        unit: "exalted".to_string(),
                        seller_marks: false,
                    }),
                    _ => None,
                };
                Headline::Price {
                    amount: p.exalted,
                    currency: "exalted".to_string(),
                    aside: p.divine.map(|d| format!("{} divine", fmt_amount(d))),
                    under: if scale.is_some() {
                        "each, against its recent low and high"
                    } else {
                        "each"
                    }
                    .to_string(),
                    scale,
                }
            }
            (ScoutPhase::Loading, _) => working("Checking the poe2scout economy"),
            (_, ExchangePhase::Loading) => working("Checking the official exchange"),
            (_, ExchangePhase::Failed(e)) => {
                let (title, under) = failure(e);
                Headline::Words {
                    title,
                    under,
                    color: DANGER,
                }
            }
            (_, ExchangePhase::Done(ex)) => {
                let Some(median) = ex.median_unit_price() else {
                    return Headline::Words {
                        title: "No offers".to_string(),
                        under: format!(
                            "Nobody sells it for {}. Try paying with something else.",
                            ex.pay_currency
                        ),
                        color: ink(),
                    };
                };
                let mut marks: Vec<(f64, usize)> = Vec::new();
                for offer in ex.cheapest(crate::SHOWN) {
                    match marks.iter_mut().find(|(a, _)| *a == offer.unit_price) {
                        Some((_, n)) => *n += 1,
                        None => marks.push((offer.unit_price, 1)),
                    }
                }
                Headline::Price {
                    amount: median,
                    currency: ex.pay_currency.clone(),
                    aside: None,
                    under: format!("each, median of {} offers", ex.offers.len()),
                    scale: Some(Scale {
                        marks,
                        at: median,
                        band: None,
                        unit: ex.pay_currency.clone(),
                        seller_marks: true,
                    }),
                }
            }
            (ScoutPhase::Failed(e), ExchangePhase::Idle) => Headline::Words {
                title: "No price".to_string(),
                under: capitalised(e),
                color: DANGER,
            },
            _ => working("Waiting for the exchange"),
        }
    }
}

fn failure(error: &str) -> (String, String) {
    let title = if error.starts_with("Not a POE2 item") {
        "Not an item"
    } else if error.starts_with("Clipboard") {
        "Nothing to read"
    } else {
        "The search failed"
    };
    let plain = error.strip_prefix("Not a POE2 item: ").unwrap_or(error);
    (title.to_string(), capitalised(&readable(plain)))
}

pub(super) fn readable(error: &str) -> String {
    let unwrapped = error.find('{').and_then(|at| {
        let (lead, body) = error.split_at(at);
        let body: serde_json::Value = serde_json::from_str(body).ok()?;
        let message = body.pointer("/error/message")?.as_str()?;
        Some(format!("{lead}{message}"))
    });
    unwrapped.unwrap_or_else(|| error.to_string())
}

pub(super) fn item_states(item: &Item) -> Vec<(String, Color32)> {
    use super::item_card::{CORRUPTED, FOIL, FRACTURED_TEXT, MIRRORED, SANCTIFIED};
    let mut out = Vec::new();
    if item.corrupted {
        let twice = item.flags.iter().any(|f| f == "Twice Corrupted");
        let word = if twice {
            "Twice corrupted"
        } else {
            "Corrupted"
        };
        out.push((word.to_string(), CORRUPTED));
    }
    if item.mirrored {
        out.push(("Mirrored".to_string(), MIRRORED));
    }
    if item.fractured
        || item
            .modifiers
            .iter()
            .any(|m| m.source == Some(ModSource::Fractured))
    {
        out.push(("Fractured".to_string(), FRACTURED_TEXT));
    }
    if item.unidentified {
        out.push(("Unidentified".to_string(), CORRUPTED));
    }
    for flag in item.flags.iter().filter(|f| *f != "Twice Corrupted") {
        let color = match flag.as_str() {
            "Sanctified" => SANCTIFIED,
            f if f.starts_with("Foil") => FOIL,
            _ => ink(),
        };
        out.push((flag.clone(), color));
    }
    out
}

fn foil_shimmer(time: f64) -> Color32 {
    let hue = (time / 7.0).rem_euclid(1.0) as f32;
    egui::ecolor::Hsva::new(hue, 0.45, 1.0, 1.0).into()
}

fn price_line(
    painter: &Painter,
    base: Pos2,
    rect: Rect,
    amount: f64,
    currency: &str,
    aside: Option<&str>,
) {
    let tone = currency_color(currency);
    let bright = mix(tone, Color32::WHITE, 0.3);
    let coin_r = 13.0;
    let gaps = 2.0 * coin_r + 12.0 + 10.0;
    let amount = fmt_amount(amount);
    let aside = aside.map(|a| format!("\u{2248} {a}"));
    let set = |k: f32| {
        let part = |words: &str, font, color| galley(painter, words, font, color, f32::INFINITY);
        let number = part(&amount, display(56.0 * k), bright);
        let unit = part(currency, caps(27.0 * k), tone);
        let aside = aside.as_ref().map(|a| part(a, caps(18.0 * k), ink()));
        let aside_w = aside.as_ref().map_or(0.0, |g| g.size().x + 14.0);
        let total = gaps + number.size().x + unit.size().x + aside_w;
        (total, k, number, unit, aside)
    };
    let sizes = [1.0, 0.85, 0.7, 0.55];
    let fits = sizes.iter().map(|k| set(*k)).find(|s| s.0 <= rect.width());
    let (total, k, number, unit, aside) = fits.unwrap_or_else(|| set(0.45));
    let left = (base.x - total / 2.0).max(rect.left());
    let coin_at = pos2(left + coin_r, base.y - 17.5);
    glow(
        painter,
        coin_at,
        Vec2::splat(26.0),
        tone.gamma_multiply(0.22),
    );
    coin(painter, coin_at, coin_r, currency);
    let x = left + 2.0 * coin_r + 12.0;
    let shadow = pos2(x + 1.0, base.y + 2.0);
    let dark = Color32::from_black_alpha(170);
    text(
        painter,
        shadow,
        Align::Min,
        &amount,
        display(56.0 * k),
        dark,
    );
    let end = put(painter, pos2(x, base.y), Align::Min, number).right();
    let end = put(painter, pos2(end + 10.0, base.y), Align::Min, unit).right();
    let end = aside.map_or(end, |g| {
        put(painter, pos2(end + 14.0, base.y), Align::Min, g).right()
    });
    let y = base.y - 17.0;
    let line = mix(bronze(), accent_gold(), 0.3);
    for (from, to) in [(left - 20.0, rect.left()), (end + 20.0, rect.right())] {
        if (from - to).abs() > 24.0 && (from < base.x) == (to < from) {
            taper(painter, pos2(from, y), to, line);
            diamond(painter, pos2(from, y + 0.5), 3.4, line, Stroke::NONE);
        }
    }
}

fn words(painter: &Painter, rect: Rect, title: &str, under: &str, color: Color32) -> f32 {
    let mid = rect.center().x;
    let top = if rect.height() < PLAQUE {
        rect.top() - 32.0
    } else {
        rect.top()
    };
    let g = galley(painter, title, display(34.0), color, rect.width());
    let title = put(painter, pos2(mid, top + 92.0), Align::Center, g);
    let line = mix(bronze(), accent_gold(), 0.3);
    for (from, to) in [
        (title.left() - 18.0, rect.left()),
        (title.right() + 18.0, rect.right()),
    ] {
        if (from - to).abs() > 24.0 {
            let y = top + 82.0;
            taper(painter, pos2(from, y), to, line);
            diamond(painter, pos2(from, y + 0.5), 3.4, line, Stroke::NONE);
        }
    }
    let mut under = under.to_owned();
    if under.chars().count() > 170 {
        under = under.chars().take(168).collect::<String>() + "\u{2026}";
    }
    let g = paragraph(
        painter,
        &under,
        body(15.0),
        muted(),
        rect.width() - 40.0,
        Align::Center,
    );
    let end = top + 103.0 + g.size().y;
    painter.galley(pos2(mid, top + 103.0), g, muted());
    end
}

fn sweep(ui: &Ui, rect: Rect, y: f32) {
    let x = rect.x_range().shrink(56.0);
    fade_line(ui.painter(), x, y, mix(bronze(), ground(), 0.2));
    let t = (ui.input(|i| i.time) * 0.55).rem_euclid(1.0) as f32;
    let eased = t * t * (3.0 - 2.0 * t);
    let at = pos2(x.min + eased * x.span(), y + 0.5);
    let strength = (t * std::f32::consts::PI).sin();
    let gold = accent_gold().gamma_multiply(strength);
    glow(ui.painter(), at, vec2(60.0, 9.0), gold.gamma_multiply(0.6));
    diamond(ui.painter(), at, 5.0, gold, Stroke::NONE);
    ui.ctx().request_repaint();
}

impl Scale {
    fn paint(&self, ui: &Ui, rect: Rect, y: f32, hot: Option<f64>) {
        let painter = ui.painter();
        let axis = rect.x_range().shrink(64.0);
        let ends = self.marks.iter().map(|(a, _)| *a).chain([self.at]);
        let ends = ends.chain(self.band.into_iter().flat_map(|(a, b)| [a, b]));
        let (lo, hi) = ends.fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let place = |v: f64| -> f32 {
            if hi <= lo {
                return axis.center();
            }
            let t = if lo > 0.0 {
                (v / lo).ln() / (hi / lo).ln()
            } else {
                (v - lo) / (hi - lo)
            };
            axis.min + t as f32 * axis.span()
        };
        fade_line(painter, axis.expand(56.0), y, bronze());
        if let Some((a, b)) = self.band {
            let blue = ESTIMATE_BLUE;
            let strip = Rangef::new(place(a), place(b).max(place(a) + 2.0));
            let strip = Rect::from_x_y_ranges(strip, y - 3.0..=y + 4.0);
            painter.rect_filled(strip, 0.0, blue.gamma_multiply(0.2));
            for x in [strip.left(), strip.right()] {
                painter.vline(x, y - 6.0..=y + 7.0, Stroke::new(1.2_f32, blue));
            }
        }
        let c = |v: f64| pos2(place(v), y + 0.5);
        for (amount, count) in &self.marks {
            let r = (3.6 + 1.1 * (*count as f32 - 1.0)).min(7.5);
            let lit = hot == Some(*amount);
            let rim = if lit {
                accent_gold()
            } else {
                mix(bronze(), ink(), 0.35)
            };
            if lit {
                let halo = accent_gold().gamma_multiply(0.55);
                glow(painter, c(*amount), Vec2::splat(16.0), halo);
            }
            let fill = if lit { accent_gold() } else { ground() };
            painter.circle(c(*amount), r, fill, Stroke::new(1.4_f32, rim));
        }
        let halo = accent_gold().gamma_multiply(0.4);
        glow(painter, c(self.at), Vec2::splat(17.0), halo);
        let edge = Stroke::new(1.2_f32, mix(ground(), Color32::BLACK, 0.5));
        diamond(painter, c(self.at), 6.2, accent_gold(), edge);
        self.labels(ui, rect, y, &place);
    }

    fn labels(&self, ui: &Ui, rect: Rect, y: f32, place: &dyn Fn(f64) -> f32) {
        let amounts = || self.marks.iter().map(|(a, _)| *a);
        let lo = amounts().fold(f64::MAX, f64::min);
        let hi = amounts().fold(f64::MIN, f64::max);
        if hi > lo {
            for v in [lo, hi] {
                let at = pos2(place(v), y + 20.0);
                let words = fmt_amount(v);
                text(ui.painter(), at, Align::Center, &words, body(14.0), muted());
            }
        }
        if !self.seller_marks {
            return;
        }
        let zone = Rect::from_x_y_ranges(rect.x_range(), y - 10.0..=y + 11.0);
        let Some(pointer) = ui.input(|i| i.pointer.hover_pos()) else {
            return;
        };
        let near = self
            .marks
            .iter()
            .min_by(|a, b| {
                let d = |v: f64| (place(v) - pointer.x).abs();
                d(a.0).total_cmp(&d(b.0))
            })
            .filter(|(a, _)| (place(*a) - pointer.x).abs() < 9.0 && zone.contains(pointer));
        if let Some((amount, count)) = near {
            let spot = Rect::from_center_size(pos2(place(*amount), y), Vec2::splat(18.0));
            let resp = ui.interact(
                spot,
                ui.id().with(("mark", amount.to_bits())),
                Sense::hover(),
            );
            let noun = if *count == 1 { "listing" } else { "listings" };
            let words = format!("{count} {noun} at {} {}", fmt_amount(*amount), self.unit);
            tip(ui, &resp, &words);
        }
    }
}

fn estimate_line(ui: &Ui, at: Pos2, estimate: Option<&PriceEstimate>) {
    let font = || body(14.5);
    let Some(est) = estimate else {
        let words = "poeprices is thinking of a number\u{2026}";
        text(ui.painter(), at, Align::Center, words, font(), muted());
        return;
    };
    let range = format!(
        "{}\u{2013}{} {}",
        fmt_amount(est.min),
        fmt_amount(est.max),
        est.currency
    );
    let sure = est
        .confidence
        .map(|c| format!(", {c:.0}% sure"))
        .unwrap_or_default();
    let blue = mix(ESTIMATE_BLUE, ink(), 0.15);
    let parts = [
        ("poeprices guesses ", font(), muted()),
        (range.as_str(), font(), blue),
        (sure.as_str(), font(), muted()),
    ];
    let g = runs(ui.painter(), &parts, 440.0);
    let spot = put(ui.painter(), at, Align::Center, g);
    let resp = ui.interact(spot, ui.id().with("estimate"), Sense::hover());
    tip(
        ui,
        &resp,
        "A machine-learning estimate from poeprices.info, separate from the live listings. \
         The blue bracket marks it on the line above.",
    );
}
