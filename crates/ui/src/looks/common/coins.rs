use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{pos2, vec2, Align, Align2, Color32, Context, FontId, Galley, Id, Painter, Pos2, Rect};
use egui::{TextureId, Vec2};
use trade_api::ScoutPrice;

use super::icons;
use crate::model::{fmt_figure, PriceMode, ScoutPhase};
use crate::{Client, QuickModeApp};

const LEAD: f32 = 4.0;

fn shelf() -> Id {
    Id::unique("currency-icons")
}

pub(crate) fn share(ctx: &Context, client: &Arc<Client>) {
    ctx.data_mut(|d| d.insert_temp(shelf(), Arc::clone(client)));
}

pub(crate) fn texture(ctx: &Context, currency: &str) -> Option<TextureId> {
    let client = ctx.data(|d| d.get_temp::<Arc<Client>>(shelf()))?;
    let uri = client.currencies().icon(&currency.to_lowercase())?;
    icons::small_icon(ctx, uri)
}

pub(crate) fn picture(p: &Painter, c: Pos2, size: f32, tex: TextureId) {
    let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    let spot = Rect::from_center_size(c, Vec2::splat(size));
    p.image(tex, spot, whole, Color32::WHITE);
}

/// The game's icon for a currency, or its initial on a disc until that has loaded.
pub(crate) fn paint(p: &Painter, c: Pos2, size: f32, currency: &str) {
    if let Some(tex) = texture(p.ctx(), currency) {
        picture(p, c, size, tex);
        return;
    }
    let Some(initial) = currency.chars().next() else {
        return;
    };
    p.circle_filled(c, size * 0.45, Color32::from_rgb(0x3a, 0x36, 0x30));
    p.text(
        c,
        Align2::CENTER_CENTER,
        initial.to_uppercase(),
        FontId::proportional(size * 0.6),
        Color32::from_rgb(0xf0, 0xe8, 0xd2),
    );
}

pub(crate) fn words(p: &Painter, parts: &[(&str, FontId, Color32)]) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    for (text, font, color) in parts {
        job.append(text, 0.0, TextFormat::simple(font.clone(), *color));
    }
    p.layout_job(job)
}

/// `largest`, or the biggest smaller size at which `text` fits `room`.
pub(crate) fn fitting(
    p: &Painter,
    text: &str,
    largest: f32,
    room: f32,
    font: impl Fn(f32) -> FontId,
) -> f32 {
    let mut size = largest;
    while size > 8.0 && words(p, &[(text, font(size), Color32::WHITE)]).size().x > room {
        size -= 0.5;
    }
    size
}

fn span(parts: &[(&str, Arc<Galley>)], coin: f32, gap: f32) -> f32 {
    let each: f32 = parts.iter().map(|(_, g)| coin + LEAD + g.size().x).sum();
    each + gap * parts.len().saturating_sub(1) as f32
}

pub(crate) fn row(
    p: &Painter,
    at: Pos2,
    align: Align,
    coin: f32,
    gap: f32,
    parts: Vec<(&str, Arc<Galley>)>,
) -> Rect {
    let total = span(&parts, coin, gap);
    let left = at.x - total * align.to_factor();
    let mut x = left;
    for (currency, text) in parts {
        paint(p, pos2(x + coin * 0.5, at.y), coin, currency);
        x += coin + LEAD;
        let size = text.size();
        p.galley(pos2(x, at.y - size.y * 0.5), text, Color32::PLACEHOLDER);
        x += size.x + gap;
    }
    Rect::from_min_size(pos2(left, at.y - coin * 0.5), vec2(total, coin))
}

/// Icons with bare figures, shrunk together until they fit `room`.
pub(crate) fn figures(
    p: &Painter,
    at: Pos2,
    align: Align,
    room: f32,
    font: impl Fn(f32) -> FontId,
    color: Color32,
    worth: &[(&'static str, String)],
) {
    let mut size = 14.0;
    loop {
        let parts: Vec<_> = worth
            .iter()
            .map(|(id, figure)| (*id, words(p, &[(figure, font(size), color)])))
            .collect();
        let (coin, gap) = (size * 1.25, size * 0.65);
        if span(&parts, coin, gap) <= room || size <= 9.0 {
            row(p, at, align, coin, gap, parts);
            return;
        }
        size -= 0.5;
    }
}

impl QuickModeApp {
    /// `amount` of `own` in Exalted, Chaos and Divine, leaving out `own` itself.
    pub(crate) fn equivalents(&self, own: &str, amount: f64) -> Vec<(&'static str, String)> {
        words_for(self.worth(&own.to_lowercase(), amount), own)
    }

    pub(crate) fn price_elsewhere(&self, own: &str, amount: f64) -> Vec<(&'static str, String)> {
        match (self.mode, &self.scout_phase) {
            (PriceMode::Exchange, ScoutPhase::Done(price)) => self.also_sells_for(price),
            _ => self.equivalents(own, amount),
        }
    }

    pub(crate) fn also_sells_for(&self, price: &ScoutPrice) -> Vec<(&'static str, String)> {
        words_for(self.sells_for(price), "exalted")
    }

    pub(crate) fn stack_count(&self) -> Option<u32> {
        let stack = self.item.as_ref()?.stack_size?;
        (stack.count > 1).then_some(stack.count)
    }

    pub(crate) fn stack_worth(&self, price: &ScoutPrice) -> Option<String> {
        let count = self.stack_count()?;
        let [_, _, (_, divine)] = self.sells_for(price);
        Some(stack_words(count, price.exalted, divine))
    }
}

fn stack_words(count: u32, exalted: f64, divine: Option<f64>) -> String {
    let all = f64::from(count);
    let words = format!("{count} for {} ex", fmt_figure(exalted * all));
    match divine.map(|d| d * all).filter(|d| *d >= 1.0) {
        Some(d) => format!("{words} ({} div)", fmt_figure(d)),
        None => words,
    }
}

fn words_for(worth: [(&'static str, Option<f64>); 3], own: &str) -> Vec<(&'static str, String)> {
    worth
        .into_iter()
        .filter(|(id, _)| !id.eq_ignore_ascii_case(own))
        .map(|(id, value)| {
            let figure = match value {
                None => "\u{2014}".to_string(),
                Some(v) if v < 0.001 => "<0.001".to_string(),
                Some(v) => fmt_figure(v),
            };
            (id, figure)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::stack_words;

    #[test]
    fn a_stack_is_worth_all_its_items() {
        assert_eq!(stack_words(8, 1.5, Some(0.004)), "8 for 12 ex");
        assert_eq!(stack_words(8, 88.3, Some(0.28)), "8 for 706 ex (2.24 div)");
        assert_eq!(stack_words(3, 0.25, None), "3 for 0.75 ex");
    }
}
