use std::f32::consts::TAU;

use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Ui, Vec2};

use super::figures::brief;
use super::kit::{bold, line, mix, put, regular};
use super::theme::ink;
use crate::looks::common::coins;

pub(super) const RING: f32 = 12.0;
const SWEEP: f32 = 60.0 * TAU / 360.0;
const PARKED: f32 = 71.0 * TAU / 360.0;
const FLAG_INK: Color32 = Color32::from_rgb(0x12, 0x15, 0x16);
const ROOM: f32 = 194.0;
const NARROWEST: f64 = 1.25;

#[derive(Clone, Copy)]
pub(super) struct Dial {
    pub c: Pos2,
    pub r: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Side {
    Left,
    Right,
}

impl Dial {
    pub(super) fn face(&self) -> f32 {
        self.r - RING
    }

    pub(super) fn at(&self, side: Side, angle: f32, r: f32) -> Pos2 {
        let x = match side {
            Side::Left => -angle.cos(),
            Side::Right => angle.cos(),
        };
        self.c + vec2(x, -angle.sin()) * r
    }

    pub(super) fn reach(&self, y: f32, gap: f32) -> f32 {
        let r = self.r + gap;
        (r * r - (y - self.c.y).powi(2)).max(0.0).sqrt()
    }

    pub(super) fn angle_of(&self, p: Pos2) -> f32 {
        let d = p - self.c;
        (-d.y).atan2(d.x.abs())
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Scale {
    mid: f64,
    half: f64,
}

impl Scale {
    pub(super) fn around(mid: f64, values: impl Iterator<Item = f64>) -> Option<Scale> {
        if !(mid.is_finite() && mid > 0.0) {
            return None;
        }
        let widest = values
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| (v / mid).ln().abs())
            .fold(0.0, f64::max);
        Some(Scale {
            mid,
            half: (widest * 1.06).max(NARROWEST.ln()),
        })
    }

    pub(super) fn eased(mut self) -> Scale {
        self.half *= 1.7;
        self
    }

    pub(super) fn angle(&self, value: f64) -> f32 {
        if value <= 0.0 {
            return -SWEEP;
        }
        let turn = ((value / self.mid).ln() / self.half).clamp(-1.0, 1.0);
        turn as f32 * SWEEP
    }

    pub(super) fn value(&self, angle: f32) -> f64 {
        let turn = f64::from((angle / SWEEP).clamp(-1.0, 1.0));
        self.mid * (turn * self.half).exp()
    }

    pub(super) fn ends(&self) -> (f64, f64) {
        (self.mid * (-self.half).exp(), self.mid * self.half.exp())
    }
}

pub(super) fn coarse(value: f64) -> f64 {
    if value <= 0.0 || !value.is_finite() {
        return 0.0;
    }
    let unit = 10_f64.powi(value.log10().floor() as i32 - 1);
    let snapped = (value / unit).round() * unit;
    (snapped * 1000.0).round() / 1000.0
}

fn round_step(raw: f64) -> f64 {
    let unit = 10_f64.powi(raw.log10().floor() as i32);
    let n = raw / unit;
    let pick = [1.0, 2.0, 5.0, 10.0].into_iter().find(|s| n <= *s);
    unit * pick.unwrap_or(10.0)
}

pub(super) fn ticks(scale: &Scale) -> (Vec<f64>, Vec<f64>) {
    let (lo, hi) = scale.ends();
    let within = |v: &f64| *v >= lo * 0.9999 && *v <= hi * 1.0001;
    if hi / lo <= 5.0 {
        let step = round_step((hi - lo) / 10.0);
        let count = |step: f64| ((lo / step).ceil() as i64)..=((hi / step).floor() as i64);
        let major: Vec<f64> = count(step).map(|i| i as f64 * step).collect();
        let fine = step / 5.0;
        let minor = count(fine)
            .filter(|i| i % 5 != 0)
            .map(|i| i as f64 * fine)
            .collect();
        return (major, minor);
    }
    let decades = (lo.log10().floor() as i32)..=(hi.log10().ceil() as i32);
    let (mut major, mut minor) = (Vec::new(), Vec::new());
    for unit in decades.map(|d| 10_f64.powi(d)) {
        for n in 1..=9 {
            let v = unit * f64::from(n);
            if matches!(n, 1 | 2 | 5) {
                major.push(v);
            } else {
                minor.push(v);
            }
        }
    }
    major.retain(within);
    minor.retain(within);
    (major, minor)
}

pub(super) fn tidy(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

fn arc(dial: &Dial, side: Side, r: f32, (from, to): (f32, f32)) -> Vec<Pos2> {
    let steps = ((to - from).abs() * r / 4.0).ceil().max(2.0) as usize;
    (0..=steps)
        .map(|i| dial.at(side, from + (to - from) * i as f32 / steps as f32, r))
        .collect()
}

impl Dial {
    pub(super) fn paint_body(&self, p: &Painter) {
        let ink = ink();
        p.circle_filled(self.c, self.r, ink.enamel);
        p.circle_filled(self.c, self.face(), ink.dial);
        let lip = mix(ink.enamel, Color32::WHITE, 0.22);
        p.circle_stroke(self.c, self.r - 0.75, Stroke::new(1.0_f32, lip));
        let shade = mix(ink.enamel, Color32::BLACK, 0.45);
        p.circle_stroke(self.c, self.face(), Stroke::new(1.5_f32, shade));
    }

    pub(super) fn paint_scale(&self, ui: &Ui, scale: &Scale, numerals: Side) {
        let ink = ink();
        let p = ui.painter();
        let (major, minor) = ticks(scale);
        let edge = self.face() - 4.0;
        let tick = |v: f64, len: f32, w: f32, color: Color32| {
            for side in [Side::Left, Side::Right] {
                let a = scale.angle(v);
                p.line_segment(
                    [self.at(side, a, edge), self.at(side, a, edge - len)],
                    Stroke::new(w, color),
                );
            }
        };
        let gap = |a: f64, b: f64| (scale.angle(a) - scale.angle(b)).abs() * edge;
        if minor.windows(2).all(|w| gap(w[0], w[1]) >= 3.5) {
            for v in &minor {
                tick(*v, 5.0, 1.0, mix(ink.dial, ink.mark, 0.4));
            }
        }
        for v in &major {
            tick(*v, 10.0, 1.5, mix(ink.dial, ink.mark, 0.85));
        }
        let mut last: Option<f32> = None;
        for v in major {
            let a = scale.angle(v);
            let y = self.at(numerals, a, edge - 24.0).y;
            let near_pointer = (y - self.c.y).abs() < 17.0;
            if near_pointer || last.is_some_and(|l| (l - y).abs() < 15.0) {
                continue;
            }
            last = Some(y);
            let text = line(ui, brief(tidy(v)), regular(13.0), ink.mark);
            let anchor = match numerals {
                Side::Left => Align2::LEFT_CENTER,
                Side::Right => Align2::RIGHT_CENTER,
            };
            put(p, anchor, self.at(numerals, a, edge - 15.0), text);
        }
    }

    pub(super) fn paint_mark(&self, p: &Painter, side: Side, angle: f32, hot: bool) {
        let ink = ink();
        let (r0, r1, w) = if hot {
            (self.face() - 12.0, self.r + 2.0, 5.0)
        } else {
            (self.face() - 1.0, self.r, 3.0_f32)
        };
        p.line_segment(
            [self.at(side, angle, r0), self.at(side, angle, r1)],
            Stroke::new(w, ink.mark),
        );
    }

    pub(super) fn paint_guess(&self, p: &Painter, lo: f32, hi: f32) {
        let color = ink().guess;
        let (r0, r1) = (self.face() + 2.0, self.r - 2.0);
        let (n, lean) = (((hi - lo) * self.r / 5.0).ceil().max(1.0), 0.035);
        for i in 0..=n as usize {
            let a = lo + (hi - lo) * i as f32 / n;
            p.line_segment(
                [
                    self.at(Side::Left, (a - lean).max(lo), r0),
                    self.at(Side::Left, (a + lean).min(hi), r1),
                ],
                Stroke::new(1.75_f32, color),
            );
        }
        for r in [r0, r1] {
            p.add(Shape::line(
                arc(self, Side::Left, r, (lo, hi)),
                Stroke::new(1.5_f32, color),
            ));
        }
    }

    pub(super) fn paint_rest(&self, p: &Painter) {
        let ink = ink();
        let edge = self.face() - 4.0;
        for i in -12..=12_i32 {
            let a = i as f32 / 12.0 * SWEEP;
            let long = if i % 4 == 0 { 9.0 } else { 5.0 };
            for side in [Side::Left, Side::Right] {
                p.line_segment(
                    [self.at(side, a, edge), self.at(side, a, edge - long)],
                    Stroke::new(1.0_f32, mix(ink.dial, ink.mark, 0.36)),
                );
            }
        }
    }

    pub(super) fn paint_pointer(&self, p: &Painter, side: Side) {
        let out = match side {
            Side::Left => vec2(-1.0, 0.0),
            Side::Right => vec2(1.0, 0.0),
        };
        let tip = self.c + out * (self.face() - 3.0);
        let back = tip - out * 21.0;
        p.add(Shape::convex_polygon(
            vec![tip, back + vec2(0.0, 9.0), back - vec2(0.0, 9.0)],
            ink().accent,
            Stroke::NONE,
        ));
    }

    pub(super) fn paint_sweep(&self, ui: &Ui) {
        let turn = (ui.input(|i| i.time) / 1.4).fract() as f32 * TAU;
        let r = self.r - RING / 2.0;
        let accent = ink().accent;
        let enamel = ink().enamel;
        for i in 0..18 {
            let a = turn - i as f32 * 0.055;
            let at = |a: f32| self.c + Vec2::angled(a) * r;
            let color = mix(accent, enamel, i as f32 / 18.0);
            ui.painter()
                .line_segment([at(a), at(a - 0.06)], Stroke::new(RING - 5.0, color));
        }
        ui.ctx().request_repaint();
    }

    pub(super) fn paint_countdown(&self, p: &Painter, secs: u64) {
        let ink = ink();
        for i in 0..60_u64 {
            let a = i as f32 / 60.0 * TAU - TAU / 4.0;
            let out = Vec2::angled(a);
            let long = if i % 5 == 0 { 9.0 } else { 5.0 };
            let edge = self.face() - 4.0;
            let left = i < secs;
            let color = if left {
                super::theme::WARN
            } else {
                mix(ink.dial, ink.mark, 0.3)
            };
            p.line_segment(
                [self.c + out * edge, self.c + out * (edge - long)],
                Stroke::new(if left { 2.5_f32 } else { 1.0 }, color),
            );
        }
    }

    pub(super) fn paint_flag(&self, ui: &Ui, words: &str, color: Color32) {
        let half = 30.0;
        let w = self.face() - 26.0;
        let plate = Rect::from_center_size(self.c, vec2(w * 2.0, half * 2.0));
        let p = ui.painter().with_clip_rect(plate);
        p.rect_filled(plate, 0.0, color);
        let mut x = plate.left() - 80.0;
        while x < plate.right() {
            let lean = plate.height();
            p.add(Shape::convex_polygon(
                vec![
                    pos2(x, plate.bottom()),
                    pos2(x + lean, plate.top()),
                    pos2(x + lean + 13.0, plate.top()),
                    pos2(x + 13.0, plate.bottom()),
                ],
                FLAG_INK,
                Stroke::NONE,
            ));
            x += 26.0;
        }
        p.rect_filled(plate.shrink2(vec2(0.0, 10.0)), 0.0, color);
        put(
            &p,
            Align2::CENTER_CENTER,
            self.c,
            line(ui, words, bold(20.0), FLAG_INK),
        );
    }

    pub(super) fn paint_figure(&self, ui: &Ui, y: f32, figure: &str, largest: f32) {
        let color = ink().mark;
        let wide = |size: f32| line(ui, figure, bold(size), color).size().x;
        let size = (largest * ROOM / wide(largest).max(1.0))
            .min(largest)
            .floor();
        put(
            ui.painter(),
            Align2::CENTER_CENTER,
            self.c + vec2(0.0, y),
            line(ui, figure, bold(size), color),
        );
    }

    pub(super) fn paint_unit(&self, ui: &Ui, currency: &str) {
        let id = currency.to_lowercase();
        let size = coins::fitting(ui.painter(), &id, 21.0, ROOM - 30.0, bold);
        let word = line(ui, id.clone(), bold(size), ink().mark);
        let at = self.c + vec2(0.0, 38.0);
        let parts = vec![(id.as_str(), word)];
        coins::row(ui.painter(), at, egui::Align::Center, 26.0, 0.0, parts);
    }

    pub(super) fn paint_worth(&self, ui: &Ui, worth: &[(&'static str, String)]) {
        let at = self.c + vec2(0.0, 63.0);
        let (p, mark) = (ui.painter(), ink().mark);
        coins::figures(p, at, egui::Align::Center, 176.0, bold, mark, worth);
    }

    pub(super) fn paint_words(&self, ui: &Ui, y: f32, words: &str, font: FontId, color: Color32) {
        put(
            ui.painter(),
            Align2::CENTER_CENTER,
            self.c + vec2(0.0, y),
            line(ui, words, font, color),
        );
    }
}

pub(super) fn parked(up: bool) -> f32 {
    if up {
        PARKED
    } else {
        -PARKED
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_median_is_level_and_ratios_turn_equally() {
        let s = Scale::around(20.0, [10.0, 25.0].into_iter()).unwrap();
        assert_eq!(s.angle(20.0), 0.0);
        assert!((s.angle(40.0) + s.angle(10.0)).abs() < 1e-5);
        assert!(s.angle(10.0) > -SWEEP && s.angle(1.0) == -SWEEP);
        assert!((s.value(s.angle(12.5)) - 12.5).abs() < 1e-3);
    }

    #[test]
    fn identical_prices_still_get_a_scale() {
        let s = Scale::around(1.0, [1.0; 10].into_iter()).unwrap();
        let (lo, hi) = s.ends();
        assert!(lo < 0.85 && hi > 1.2);
        assert!(ticks(&s).0.len() >= 3);
        assert!(Scale::around(0.0, [1.0].into_iter()).is_none());
    }

    #[test]
    fn wide_scales_fall_back_to_one_two_five() {
        let s = Scale::around(20.0, [1.0, 300.0].into_iter()).unwrap();
        let (major, _) = ticks(&s);
        assert!(major.contains(&1.0) && major.contains(&50.0) && major.contains(&200.0));
        assert!(!major.contains(&3.0));
    }

    #[test]
    fn dragged_limits_keep_two_digits() {
        assert_eq!(coarse(17.38), 17.0);
        assert_eq!(coarse(1234.0), 1200.0);
        assert_eq!(coarse(0.0472), 0.047);
        assert_eq!(coarse(0.0), 0.0);
    }
}
