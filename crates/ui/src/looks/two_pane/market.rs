//! The price side of the popup: headline price, price axis, and the states without results.

use egui::{pos2, vec2, Color32, Id, Pos2, Rect, Sense, Shape, Stroke, Ui};
use egui_phosphor::regular as ph;
use trade_api::{PriceCheck, PriceEstimate};

use crate::model::fmt_amount;

use super::kit::{
    self, centred_y, icon, line, medium, on_baseline, para, regular, right_aligned, semibold, tip,
    Look,
};
use super::theme::{accent_gold, affix_blue, fade, mix, Tone};
use crate::looks::common::coins;

pub(super) const PAD: f32 = 22.0;
pub(super) const HERO_H: f32 = 62.0;
pub(super) const AXIS_H: f32 = 64.0;
const DOT: f32 = 4.0;
const DIVINE: Color32 = Color32::from_rgb(0x9f, 0xb4, 0xff);
const CHAOS: Color32 = Color32::from_rgb(0xe8, 0xa1, 0x62);

pub(super) struct Hero<'a> {
    pub(super) number: &'a str,
    pub(super) over: &'a str,
    pub(super) unit: &'a str,
    pub(super) color: Color32,
    pub(super) coin: &'a str,
    pub(super) worth: Vec<(&'static str, String)>,
}

fn worth_table(ui: &Ui, right: f32, base: f32, worth: &[(&'static str, String)]) -> f32 {
    let tone = Tone::of(ui);
    let set = |text: &str, font, ink| line(ui, text, font, ink, f32::INFINITY);
    let cells: Vec<_> = worth
        .iter()
        .map(|(id, figure)| {
            let figure = set(figure, semibold(15.0), tone.ink);
            (*id, figure, set(id, medium(13.0), tone.ink3))
        })
        .collect();
    let figures = cells.iter().map(|c| c.1.size().x).fold(0.0, f32::max);
    let names = right - cells.iter().map(|c| c.2.size().x).fold(0.0, f32::max);
    let left = names - figures - 5.0 - 24.0;
    let mut y = base - 20.0 * cells.len().saturating_sub(1) as f32;
    for (id, figure, name) in cells {
        coins::paint(ui.painter(), pos2(left + 9.0, y), 19.0, id);
        right_aligned(ui.painter(), names - 5.0, y, figure);
        centred_y(ui.painter(), names, y + 0.5, name);
        y += 20.0;
    }
    left
}

pub(super) fn hero(ui: &Ui, at: Pos2, width: f32, hero: &Hero) {
    let tone = Tone::of(ui);
    let (mut at, mut width) = (at, width);
    if !hero.worth.is_empty() {
        width = worth_table(ui, at.x + width, at.y + 50.0, &hero.worth) - at.x - 12.0;
    }
    if !hero.coin.is_empty() {
        coins::paint(ui.painter(), at + vec2(21.0, 28.0), 42.0, hero.coin);
        at.x += 51.0;
        width -= 51.0;
    }
    let natural = |text: &str, font| line(ui, text, font, hero.color, f32::INFINITY).size().x;
    let side = natural(hero.unit, medium(23.0)).max(natural(hero.over, medium(12.5)));
    let number = |size: f32| line(ui, hero.number, semibold(size), hero.color, f32::INFINITY);
    let number = [62.0, 50.0, 40.0, 30.0]
        .into_iter()
        .map(number)
        .find(|g| g.size().x + side.min(110.0) + 12.0 <= width)
        .unwrap_or_else(|| number(24.0));
    let room = (width - number.size().x - 12.0).max(40.0);
    let size = coins::fitting(ui.painter(), hero.unit, 23.0, room, medium).max(13.0);
    let unit = line(ui, hero.unit, medium(size), fade(hero.color, 0.82), room);
    let over = para(ui, hero.over, medium(12.5), tone.ink3, room);
    let lift = over
        .rows
        .iter()
        .skip(1)
        .map(|row| row.height())
        .sum::<f32>();
    let base = at.y + 50.0;
    let painter = ui.painter();
    let right = on_baseline(painter, pos2(at.x - 2.0, base), number);
    on_baseline(painter, pos2(right + 10.0, base - 30.0 - lift), over);
    let cut = unit.elided;
    let end = on_baseline(painter, pos2(right + 9.0, base), unit);
    if cut {
        let spot = Rect::from_x_y_ranges(right + 9.0..=end, base - 20.0..=base + 6.0);
        let id = Id::unique("median-currency");
        tip(ui.interact(spot, id, Sense::hover()), hero.unit);
    }
}

pub(super) fn currency_color(currency: &str, tone: Tone) -> Color32 {
    match currency.to_ascii_lowercase().as_str() {
        "divine" => DIVINE,
        "chaos" => CHAOS,
        "exalted" => mix(accent_gold(), tone.ink3, 0.55),
        _ => tone.ink2,
    }
}

pub(super) struct Mark {
    pub(super) amount: f64,
    pub(super) currency: String,
}

pub(super) struct Axis<'a> {
    pub(super) marks: &'a [Mark],
    pub(super) currency: &'a str,
    pub(super) median: Option<f64>,
    pub(super) estimate: Option<&'a PriceEstimate>,
    pub(super) estimate_loading: bool,
}

pub(super) struct AxisLayout {
    dots: Vec<Pos2>,
    rect: Rect,
    base: f32,
    track: std::ops::RangeInclusive<f32>,
    scale: Scale,
}

#[derive(Clone, Copy)]
struct Scale {
    lo: f64,
    hi: f64,
    left: f32,
    right: f32,
}

impl Scale {
    fn new(values: impl Iterator<Item = f64>, left: f32, right: f32) -> Option<Scale> {
        let (lo, hi) = values
            .filter(|v| v.is_finite() && *v > 0.0)
            .fold((f64::INFINITY, 0.0_f64), |(lo, hi), v| {
                (lo.min(v), hi.max(v))
            });
        (hi > 0.0).then_some(Scale {
            lo,
            hi,
            left,
            right,
        })
    }

    fn x(self, v: f64) -> f32 {
        let span = (self.hi / self.lo).ln();
        if span < 1e-6 {
            return f32::midpoint(self.left, self.right);
        }
        let t = ((v.max(self.lo) / self.lo).ln() / span) as f32;
        egui::lerp(self.left..=self.right, t.clamp(0.0, 1.0))
    }
}

impl Axis<'_> {
    fn own_estimate(&self) -> Option<&PriceEstimate> {
        self.estimate.filter(|e| {
            let spelled = e.currency.to_ascii_lowercase();
            self.currency.eq_ignore_ascii_case(&spelled)
                || (spelled.len() >= 2 && self.currency.to_ascii_lowercase().starts_with(&spelled))
        })
    }

    pub(super) fn layout(&self, rect: Rect) -> AxisLayout {
        let elsewhere = self.marks.iter().any(|m| m.currency != self.currency);
        let right = rect.right() - if elsewhere { 92.0 } else { 0.0 };
        let track = rect.left()..=right;
        let estimate = self.own_estimate();
        let values = self
            .marks
            .iter()
            .filter(|m| m.currency == self.currency)
            .map(|m| m.amount)
            .chain(estimate.into_iter().flat_map(|e| [e.min, e.max]));
        let scale =
            Scale::new(values, rect.left() + DOT + 2.0, right - DOT - 2.0).unwrap_or(Scale {
                lo: 1.0,
                hi: 1.0,
                left: rect.left(),
                right,
            });
        let base = rect.top() + 34.0;
        let others = self
            .marks
            .iter()
            .filter(|m| m.currency != self.currency)
            .count();
        let step = (74.0 / others.max(1) as f32).min(14.0);
        let mut placed: Vec<Pos2> = Vec::new();
        let mut other = 0;
        for mark in self.marks {
            let (x, own) = if mark.currency == self.currency {
                (scale.x(mark.amount), true)
            } else {
                other += 1;
                let first = rect.right() - DOT - 2.0 - (others as f32 - 1.0) * step;
                (first + (other - 1) as f32 * step, false)
            };
            let level = placed
                .iter()
                .filter(|p| own && (p.x - x).abs() < DOT * 2.0 + 1.0)
                .count();
            let rise = (level as f32 * (DOT * 2.0 + 1.5)).min(24.0);
            placed.push(pos2(x, base - DOT - 4.0 - rise));
        }
        AxisLayout {
            dots: placed,
            rect,
            base,
            track,
            scale,
        }
    }

    pub(super) fn paint(&self, ui: &Ui, layout: &AxisLayout, hot: Option<usize>) -> Vec<Shape> {
        let tone = Tone::of(ui);
        let mut shapes = Vec::new();
        let base = layout.base;
        let axis = Stroke::new(1.0_f32, mix(tone.line, tone.ink, 0.16));
        shapes.push(Shape::hline(layout.track.clone(), base, axis));
        let right = *layout.track.end();
        if right < layout.rect.right() {
            shapes.push(Shape::hline(right + 10.0..=layout.rect.right(), base, axis));
        }
        if let Some(median) = self.median {
            let x = layout.scale.x(median);
            let post = Stroke::new(2.0_f32, accent_gold());
            shapes.push(Shape::line_segment(
                [pos2(x, layout.rect.top()), pos2(x, base + 5.0)],
                post,
            ));
        }
        if let Some(e) = self.own_estimate() {
            let band = Rect::from_min_max(
                pos2(layout.scale.x(e.min), base + 5.0),
                pos2(layout.scale.x(e.max), base + 9.0),
            );
            shapes.push(Shape::rect_filled(band, 2.0, fade(affix_blue(), 0.75)));
        }
        for (i, (mark, at)) in self.marks.iter().zip(&layout.dots).enumerate() {
            let own = mark.currency == self.currency;
            let color = if own {
                tone.ink2
            } else {
                currency_color(&mark.currency, tone)
            };
            if hot == Some(i) {
                shapes.push(Shape::circle_filled(*at, DOT + 3.5, fade(color, 0.28)));
                shapes.push(Shape::circle_filled(*at, DOT + 0.5, tone.ink));
            } else if own {
                shapes.push(Shape::circle_filled(*at, DOT, color));
            } else {
                shapes.push(Shape::circle_stroke(
                    *at,
                    DOT - 0.6,
                    Stroke::new(1.5_f32, color),
                ));
            }
        }
        shapes
    }

    pub(super) fn labels(&self, ui: &Ui, layout: &AxisLayout) {
        let tone = Tone::of(ui);
        let painter = ui.painter();
        let y = layout.base + 21.0;
        let own = || self.marks.iter().filter(|m| m.currency == self.currency);
        let (left, right) = (*layout.track.start(), *layout.track.end());
        let mut span = (left, right);
        let amounts = own().map(|m| m.amount);
        let lo = amounts.clone().fold(f64::INFINITY, f64::min);
        let hi = amounts.fold(0.0, f64::max);
        if hi > lo {
            let label = |v: f64| line(ui, fmt_amount(v), medium(12.0), tone.ink3, 80.0);
            span.0 = centred_y(painter, left, y, label(lo));
            span.1 = right_aligned(painter, right, y, label(hi));
        }
        let mut others: Vec<&str> = Vec::new();
        for mark in self.marks.iter().filter(|m| m.currency != self.currency) {
            if !others.contains(&mark.currency.as_str()) {
                others.push(&mark.currency);
            }
        }
        if !others.is_empty() {
            let others = others.join(", ");
            let text = line(ui, &others, medium(12.0), tone.ink3, 82.0);
            let (cut, size) = (text.elided, text.size());
            let x = right_aligned(painter, layout.rect.right(), y, text);
            if cut {
                let spot = Rect::from_min_size(pos2(x, y - size.y / 2.0), size);
                let id = Id::unique("other-currencies");
                tip(ui.interact(spot, id, Sense::hover()), &others);
            }
        }
        let room = span.1 - span.0 - 20.0;
        let (text, center) = if self.estimate_loading {
            (
                line(ui, "asking poeprices…", regular(12.0), tone.ink3, room),
                f32::midpoint(left, right),
            )
        } else if let Some(e) = self.estimate {
            let center = match self.own_estimate() {
                Some(e) => f32::midpoint(layout.scale.x(e.min), layout.scale.x(e.max)),
                None => f32::midpoint(left, right),
            };
            let named = self.own_estimate().is_none();
            let text = estimate_text(e, named);
            (line(ui, text, medium(12.0), affix_blue(), room), center)
        } else {
            return;
        };
        let half = text.size().x / 2.0;
        let x = center.clamp(
            span.0 + 10.0 + half,
            (span.1 - 10.0 - half).max(span.0 + 10.0 + half),
        );
        centred_y(painter, x - half, y, text);
    }
}

impl AxisLayout {
    pub(super) fn dot_under_pointer(&self, ui: &Ui) -> Option<usize> {
        if !ui.rect_contains_pointer(self.rect) {
            return None;
        }
        let pos = ui.input(|i| i.pointer.latest_pos())?;
        self.dots
            .iter()
            .enumerate()
            .map(|(i, d)| (i, d.distance(pos)))
            .filter(|(_, d)| *d < 9.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }
}

pub(super) fn estimate_text(e: &PriceEstimate, with_currency: bool) -> String {
    let range = format!("{}–{}", fmt_amount(e.min), fmt_amount(e.max));
    let unit = if with_currency {
        format!(" {}", e.currency)
    } else {
        String::new()
    };
    let sure = e.confidence.map_or_default(|c| format!(", {c:.0}% sure"));
    format!("poeprices {range}{unit}{sure}")
}

pub(super) fn marks(pc: &PriceCheck, shown: usize) -> Vec<Mark> {
    pc.cheapest(shown)
        .into_iter()
        .filter_map(|e| e.listing.price.as_ref())
        .map(|p| Mark {
            amount: p.amount,
            currency: p.currency.clone(),
        })
        .collect()
}

pub(super) struct Notice<'a> {
    pub(super) glyph: &'a str,
    pub(super) color: Color32,
    pub(super) title: &'a str,
    pub(super) body: &'a str,
    pub(super) action: Option<(&'a str, &'a str)>,
}

pub(super) fn notice(ui: &mut Ui, at: Pos2, width: f32, notice: &Notice) -> (bool, f32) {
    let tone = Tone::of(ui);
    let painter = ui.painter().clone();
    icon(
        &painter,
        at + vec2(13.0, 13.0),
        notice.glyph,
        26.0,
        notice.color,
    );
    let title = para(ui, notice.title, semibold(24.0), tone.ink, width);
    let mut y = at.y + 40.0;
    let title_h = title.size().y;
    painter.galley(pos2(at.x, y), title, tone.ink);
    y += title_h + 8.0;
    if !notice.body.is_empty() {
        let mut job = egui::text::LayoutJob::simple(
            notice.body.to_string(),
            regular(14.0),
            tone.ink2,
            width.min(380.0),
        );
        job.wrap.max_rows = 7;
        let body = ui.fonts_mut(|f| f.layout_job(job));
        let body_h = body.size().y;
        painter.galley(pos2(at.x, y), body, tone.ink2);
        y += body_h + 18.0;
    }
    let mut clicked = false;
    if let Some((glyph, label)) = notice.action {
        let slot = Rect::from_min_size(pos2(at.x, y), vec2(width, kit::CONTROL_H));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(slot));
        clicked = kit::button(&mut child, glyph, label, Look::Soft).clicked();
        y += kit::CONTROL_H;
    }
    (clicked, y)
}

fn skeleton_bar(ui: &Ui) -> impl Fn(f32, f32, f32, f32, f32) + '_ {
    let tone = Tone::of(ui);
    let glow = kit::pulse(ui.ctx());
    move |x: f32, y: f32, w: f32, h: f32, k: f32| {
        let fill = mix(tone.bg, tone.ink, egui::lerp(0.05..=0.11, glow) * k);
        ui.painter()
            .rect_filled(Rect::from_min_size(pos2(x, y), vec2(w, h)), 4.0, fill);
    }
}

pub(super) fn skeleton(ui: &Ui, left: f32, right: f32, hero_top: f32, rows_top: f32, rows: usize) {
    let bar = skeleton_bar(ui);
    bar(left, hero_top + 6.0, 74.0, 44.0, 1.4);
    bar(left + 86.0, hero_top + 32.0, 84.0, 18.0, 1.2);
    bar(left, rows_top - 38.0, right - left, 2.0, 1.2);
    skeleton_rows(ui, left, right, rows_top, rows);
}

pub(super) fn skeleton_rows(ui: &Ui, left: f32, right: f32, rows_top: f32, rows: usize) {
    let bar = skeleton_bar(ui);
    let widths = [96.0, 132.0, 88.0, 118.0, 104.0];
    for i in 0..rows {
        let y = rows_top + i as f32 * super::listings::ROW_H + 9.0;
        let k = 1.0 - i as f32 / rows as f32 * 0.7;
        bar(left, y, 78.0, 11.0, k);
        bar(left + 118.0, y, widths[i % widths.len()], 11.0, k);
        bar(right - 24.0, y, 24.0, 11.0, k);
    }
}

pub(super) fn sparkline(ui: &Ui, rect: Rect, values: &[f64]) {
    let tone = Tone::of(ui);
    let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if values.len() < 2 || !lo.is_finite() || !hi.is_finite() {
        return;
    }
    let plot = Rect::from_min_max(rect.min + vec2(0.0, 6.0), rect.max - vec2(42.0, 6.0));
    let y = |v: f64| {
        let t = if hi > lo {
            ((v - lo) / (hi - lo)) as f32
        } else {
            0.5
        };
        egui::lerp(plot.bottom()..=plot.top(), t)
    };
    let step = plot.width() / (values.len() - 1) as f32;
    let points: Vec<Pos2> = values
        .iter()
        .enumerate()
        .map(|(i, v)| pos2(plot.left() + i as f32 * step, y(*v)))
        .collect();
    let gold = accent_gold();
    let floor = plot.bottom() + 6.0;
    let mut area = egui::epaint::Mesh::default();
    for (i, p) in points.iter().enumerate() {
        let strength = 0.22 * (floor - p.y) / (floor - plot.top());
        area.colored_vertex(*p, fade(gold, strength));
        area.colored_vertex(pos2(p.x, floor), Color32::TRANSPARENT);
        if i > 0 {
            let b = i as u32 * 2;
            area.add_triangle(b - 2, b - 1, b);
            area.add_triangle(b - 1, b, b + 1);
        }
    }
    let painter = ui.painter();
    painter.add(area);
    let last = points[points.len() - 1];
    painter.add(Shape::line(points, Stroke::new(2.0_f32, gold)));
    painter.circle_filled(last, 7.0, fade(gold, 0.25));
    painter.circle_filled(last, 3.5, gold);
    let label = |v: f64| line(ui, fmt_amount(v), medium(12.0), tone.ink3, 60.0);
    if hi > lo {
        right_aligned(painter, rect.right(), plot.top(), label(hi));
        right_aligned(painter, rect.right(), plot.bottom(), label(lo));
    }
}

pub(super) fn strip(ui: &mut Ui, rect: Rect, strip: &Strip) -> bool {
    let tone = Tone::of(ui);
    let painter = ui.painter().clone();
    let y = rect.center().y;
    let mut left = rect.left();
    if !strip.glyph.is_empty() {
        icon(
            &painter,
            pos2(left + 7.0, y),
            strip.glyph,
            15.0,
            strip.color,
        );
        left += 21.0;
    }
    let mut right = rect.right();
    let mut clicked = false;
    if let Some(label) = strip.action {
        let text = line(ui, label, medium(12.5), tone.ink, 160.0);
        let slot = Rect::from_min_max(
            pos2(right - text.size().x - 16.0, y - 12.0),
            pos2(right + 8.0, y + 12.0),
        );
        let resp = ui.interact(
            slot,
            ui.scope_id().with("strip-action"),
            egui::Sense::click(),
        );
        let fill = if resp.hovered() {
            mix(tone.wash, tone.ink, 0.12)
        } else {
            tone.wash
        };
        painter.rect_filled(slot, 6.0, fill);
        centred_y(&painter, slot.left() + 12.0, y, text);
        clicked = resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked();
        right = slot.left() - 10.0;
    }
    let text = line(ui, strip.text, regular(12.5), strip.ink, right - left);
    let elided = text.elided;
    centred_y(&painter, left, y, text);
    if elided {
        let slot = Rect::from_min_max(pos2(left, rect.top()), pos2(right, rect.bottom()));
        let resp = ui.interact(slot, ui.scope_id().with("strip-text"), egui::Sense::hover());
        kit::tip(resp, strip.text);
    }
    clicked
}

pub(super) struct Strip<'a> {
    pub(super) glyph: &'a str,
    pub(super) color: Color32,
    pub(super) ink: Color32,
    pub(super) text: &'a str,
    pub(super) action: Option<&'a str>,
}

pub(super) const WAITING: &str = ph::HOURGLASS_MEDIUM;

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(amount: f64, currency: &str) -> Mark {
        Mark {
            amount,
            currency: currency.to_string(),
        }
    }

    fn axis<'a>(marks: &'a [Mark], estimate: Option<&'a PriceEstimate>) -> Axis<'a> {
        Axis {
            marks,
            currency: "exalted",
            median: None,
            estimate,
            estimate_loading: false,
        }
    }

    const RECT: Rect = Rect {
        min: Pos2::ZERO,
        max: pos2(400.0, 60.0),
    };

    #[test]
    fn dots_follow_price_order_and_stay_inside() {
        let marks: Vec<Mark> = [1.0, 2.0, 2.0, 2.0, 900.0]
            .map(|a| mark(a, "exalted"))
            .into_iter()
            .chain([mark(1.0, "divine"), mark(45.0, "chaos")])
            .collect();
        let layout = axis(&marks, None).layout(RECT);
        assert_eq!(layout.dots.len(), marks.len());
        assert!(layout.dots.windows(2).all(|w| w[0].x <= w[1].x));
        assert!(layout.dots.iter().all(|d| RECT.contains(*d)));
        assert!(layout.dots[2].y < layout.dots[1].y, "equal prices stack");
    }

    #[test]
    fn identical_or_free_prices_do_not_break_the_scale() {
        for marks in [
            vec![mark(5.0, "exalted"), mark(5.0, "exalted")],
            vec![mark(0.0, "exalted")],
            vec![],
        ] {
            let layout = axis(&marks, None).layout(RECT);
            assert!(layout.dots.iter().all(|d| RECT.contains(*d)));
        }
    }

    #[test]
    fn estimate_shares_the_axis_only_in_the_same_currency() {
        let marks = [mark(10.0, "exalted")];
        let estimate = |currency: &str| PriceEstimate {
            min: 1.0,
            max: 2.0,
            currency: currency.to_string(),
            confidence: Some(84.2),
        };
        let (same, other) = (estimate("exalted"), estimate("divine"));
        assert!(axis(&marks, Some(&same)).own_estimate().is_some());
        assert!(axis(&marks, Some(&other)).own_estimate().is_none());
        assert_eq!(estimate_text(&same, false), "poeprices 1–2, 84% sure");
        assert_eq!(
            estimate_text(&other, true),
            "poeprices 1–2 divine, 84% sure"
        );
    }
}
