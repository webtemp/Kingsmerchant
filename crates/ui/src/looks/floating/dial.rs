use std::time::Duration;

use egui::{pos2, vec2, Align, Align2, Color32, FontId, Pos2, Response, Stroke, Ui};

use super::kit::{bold, medium};
use super::shape::{arc, ease_out, lamp, round_halo, tint};
use super::wings::BEZEL;
use super::{kit, theme};
use crate::looks::common::coins;

pub(super) const FACE: f32 = BEZEL - 10.0;
const OPENING: f32 = 0.24;
const COUNTDOWN_STEPS: u32 = 8;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Ring {
    Still,
    Sweep,
    Left { part: f32, color: Color32 },
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mood {
    Lit,
    Stale,
    Dark,
}

pub(super) struct Face {
    pub(super) mood: Mood,
    pub(super) opened: f32,
    pub(super) ring: Ring,
    pub(super) above: String,
    pub(super) main: String,
    pub(super) unit: String,
    pub(super) below: Vec<String>,
    pub(super) numeral: bool,
    pub(super) worth: Option<Vec<(&'static str, String)>>,
}

impl Face {
    pub(super) fn message(main: &str, below: &[&str]) -> Self {
        Face {
            mood: Mood::Dark,
            opened: f32::MAX,
            ring: Ring::Still,
            above: String::new(),
            main: main.to_string(),
            unit: String::new(),
            below: below.iter().map(ToString::to_string).collect(),
            numeral: false,
            worth: None,
        }
    }

    pub(super) fn with_ring(mut self, ring: Ring) -> Self {
        self.ring = ring;
        self
    }

    pub(super) fn opening(&self) -> bool {
        self.mood == Mood::Lit && self.opened < OPENING
    }
}

fn chord(dy: f32) -> f32 {
    2.0 * ((FACE - 7.0).powi(2) - dy * dy).max(0.0).sqrt()
}

pub(super) fn countdown(left: Duration, whole: Duration) -> (f32, Duration) {
    let part = left.as_secs_f32() / whole.as_secs_f32();
    let steps = (part * COUNTDOWN_STEPS as f32).ceil();
    let step = whole / COUNTDOWN_STEPS;
    let until_next = left.saturating_sub(step.mul_f32((steps - 1.0).max(0.0)));
    (steps / COUNTDOWN_STEPS as f32, until_next)
}

fn glow(face: &Face) -> f32 {
    match face.mood {
        Mood::Lit => ease_out(face.opened / OPENING),
        Mood::Stale => 0.6,
        Mood::Dark => 0.0,
    }
}

pub(super) fn light(face: &Face) {
    theme::set_lit(glow(face));
}

pub(super) fn draw(ui: &Ui, center: Pos2, face: &Face, response: &Response) {
    let painter = ui.painter();
    let ink = theme::ink();
    round_halo(painter, center, BEZEL, ink.a());
    painter.circle(center, BEZEL, ink, Stroke::new(1.0_f32, theme::rim()));

    let accent = theme::accent();
    let solid_ink = theme::ink().to_opaque();
    let color = match face.mood {
        Mood::Dark => theme::text(),
        Mood::Lit | Mood::Stale => theme::on(accent),
    };
    match face.mood {
        Mood::Dark => {}
        Mood::Stale => {
            let core = tint(solid_ink, accent, 0.62);
            lamp(painter, center, FACE, core, tint(solid_ink, accent, 0.5));
        }
        Mood::Lit => {
            let core = if response.hovered() {
                tint(accent, Color32::WHITE, 0.5)
            } else {
                accent
            };
            let edge = tint(accent, solid_ink, 0.17);
            lamp(
                painter,
                center,
                FACE * ease_out(face.opened / OPENING),
                core,
                edge,
            );
        }
    }

    let track = f32::midpoint(BEZEL, FACE);
    match face.ring {
        Ring::Still => {}
        Ring::Sweep => {
            let turn = (ui.input(|i| i.time) / 1.1).fract() as f32;
            let base = Stroke::new(3.0_f32, theme::text().gamma_multiply(0.12));
            painter.circle_stroke(center, track, base);
            arc(
                painter,
                center,
                track,
                turn,
                0.24,
                Stroke::new(4.0_f32, accent),
            );
            ui.ctx().request_repaint();
        }
        Ring::Left { part, color } => {
            let base = Stroke::new(3.0_f32, theme::text().gamma_multiply(0.12));
            painter.circle_stroke(center, track, base);
            arc(
                painter,
                center,
                track,
                0.0,
                part,
                Stroke::new(4.0_f32, color),
            );
        }
    }

    let soft = color.gamma_multiply(0.78);
    if face.numeral {
        numeral(ui, center, face, color, soft);
    } else {
        words(ui, center, face, color, soft);
    }
}

fn numeral(ui: &Ui, center: Pos2, face: &Face, color: Color32, soft: Color32) {
    let size = [104.0, 88.0, 74.0, 62.0, 50.0, 40.0]
        .into_iter()
        .find(|s| kit::width(ui, &face.main, bold(*s)) <= chord(24.0) - 6.0)
        .unwrap_or(34.0);
    let at = |dy: f32| pos2(center.x, center.y + dy);
    write(ui, at(-66.0), &face.above, medium(15.0), soft);
    write(ui, at(-14.0), &face.main, bold(size), color);
    let mut top = 67.0;
    let room = chord(52.0) - 40.0;
    let size = coins::fitting(ui.painter(), &face.unit, 26.0, room, bold).max(13.0);
    if let Some(worth) = &face.worth {
        let unit = kit::line(ui, &[(&face.unit, bold(size), color)], room);
        let parts = vec![(face.unit.as_str(), unit)];
        coins::row(ui.painter(), at(41.0), Align::Center, 28.0, 0.0, parts);
        let room = chord(74.0) - 4.0;
        coins::figures(
            ui.painter(),
            at(66.0),
            Align::Center,
            room,
            bold,
            color,
            worth,
        );
        top = 86.0;
    } else {
        write(ui, at(43.0), &face.unit, bold(size), color);
    }
    for (i, text) in face.below.iter().enumerate() {
        write(ui, at(top + 17.0 * i as f32), text, medium(14.0), soft);
    }
}

fn words(ui: &Ui, center: Pos2, face: &Face, color: Color32, soft: Color32) {
    let size = [34.0, 30.0, 26.0, 22.0]
        .into_iter()
        .find(|s| kit::width(ui, &face.main, bold(*s)) <= chord(20.0) - 10.0)
        .unwrap_or(19.0);
    let count = face.below.len() as f32;
    let top = center.y - 9.0 * count;
    write(ui, pos2(center.x, top), &face.main, bold(size), color);
    for (i, text) in face.below.iter().enumerate() {
        let y = top + 30.0 + 19.0 * i as f32;
        write(ui, pos2(center.x, y), text, medium(15.0), soft);
    }
}

fn write(ui: &Ui, center: Pos2, text: &str, font: FontId, color: Color32) {
    if text.is_empty() {
        return;
    }
    let galley = kit::line(ui, &[(text, font, color)], 2.0 * FACE);
    let pos = Align2::CENTER_CENTER.anchor_size(center, galley.size()).min;
    ui.painter().galley(pos + vec2(0.0, 0.0), galley, color);
}

#[cfg(test)]
mod tests {
    use super::countdown;
    use std::time::Duration;

    #[test]
    fn countdown_steps_down_and_wakes_at_each_step() {
        let whole = Duration::from_secs(4);
        assert_eq!(countdown(whole, whole), (1.0, Duration::from_millis(500)));
        let (part, wake) = countdown(Duration::from_millis(1200), whole);
        assert!((part - 0.375).abs() < 1e-6);
        assert_eq!(wake, Duration::from_millis(200));
        assert!(countdown(Duration::ZERO, whole).0 <= 0.0);
    }
}
