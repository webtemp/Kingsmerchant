use std::time::Instant;

use egui::{pos2, vec2, Id, Pos2, Rect, Ui};

use super::shape::{ease_out, Blade, Dial, Side, GAP, PITCH};
use super::{kit, theme};

pub(super) const BEZEL: f32 = 122.0;
pub(super) const PAD: f32 = 8.0;
const DEPLOY: f32 = 0.17;
const STAGGER: f32 = 0.1;
const SWAP: f32 = 0.13;
const HIDDEN_SHIFT: f32 = 44.0;

pub(super) struct Wings {
    pub(super) dial: Dial,
    top: f32,
    body: usize,
    lengths: [f32; 2],
    ages: [f32; 2],
    scroll: [f32; 2],
    swap: f32,
}

fn index(side: Side) -> usize {
    match side {
        Side::Left => 0,
        Side::Right => 1,
    }
}

pub(super) fn age(since: Option<Instant>) -> f32 {
    since.map_or(f32::MAX, |t| t.elapsed().as_secs_f32())
}

fn turned(input: &egui::InputState) -> f32 {
    let notch = |event: &egui::Event| match event {
        egui::Event::MouseWheel { delta, .. } => Some(delta.y),
        _ => None,
    };
    input.events.iter().filter_map(notch).sum()
}

impl Wings {
    pub(super) fn new(center: Pos2, body: usize, lengths: [f32; 2], ages: [f32; 2]) -> Self {
        Wings {
            dial: Dial {
                center,
                cut: BEZEL + 5.0,
            },
            top: center.y - PITCH * (body + 2) as f32 / 2.0 + GAP / 2.0,
            body,
            lengths,
            ages,
            scroll: [0.0; 2],
            swap: 1.0,
        }
    }

    pub(super) fn half_height(body: usize) -> f32 {
        (PITCH * (body + 2) as f32 / 2.0).max(BEZEL)
    }

    pub(super) fn animating(&self) -> bool {
        self.swap < 1.0 || self.ages.iter().any(|age| *age < DEPLOY + STAGGER)
    }

    pub(super) fn body_rows(&self) -> usize {
        self.body
    }

    // Lets the wheel turn a wing whose rows don't all fit.
    pub(super) fn scrollable(&mut self, ui: &Ui, side: Side, key: Id, rows: usize) {
        let hidden = rows.saturating_sub(self.body) as f32;
        let id = Id::unique("wing-scroll").with(key);
        let mut target = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
        if hidden > 0.0 && ui.rect_contains_pointer(self.wing_rect(side)) {
            let wheel = ui.input(turned);
            if wheel != 0.0 {
                target -=
                    (wheel / 40.0).clamp(-3.0, 3.0).signum() * (wheel.abs() / 40.0).ceil().min(3.0);
            }
        }
        target = target.clamp(0.0, hidden);
        ui.data_mut(|d| d.insert_temp(id, target));
        self.scroll[index(side)] = ui
            .ctx()
            .animate_value_with_time(id.with("at"), target, 0.12);
    }

    pub(super) fn hidden_below(&self, side: Side, rows: usize) -> usize {
        let last = self.scroll[index(side)] + self.body as f32;
        (rows as f32 - last).max(0.0).round() as usize
    }

    fn wing_rect(&self, side: Side) -> Rect {
        let far = self.dial.cut + self.lengths[index(side)];
        let edge = match side {
            Side::Left => self.dial.center.x - far,
            Side::Right => self.dial.center.x + far,
        };
        let height = PITCH * (self.body + 2) as f32;
        Rect::from_two_pos(
            pos2(self.dial.center.x, self.top),
            pos2(edge, self.top + height),
        )
    }

    pub(super) fn bottom(&self) -> f32 {
        (self.top + PITCH * (self.body + 2) as f32).max(self.dial.center.y + BEZEL + GAP)
    }

    pub(super) fn swap_content(&mut self, ui: &Ui, key: Id) {
        let id = Id::unique("wing-content");
        let now = ui.input(|i| i.time);
        let since = match ui.data(|d| d.get_temp::<(Id, f64)>(id)) {
            Some((shown, since)) if shown == key => since,
            Some(_) => {
                ui.data_mut(|d| d.insert_temp(id, (key, now)));
                now
            }
            None => {
                ui.data_mut(|d| d.insert_temp(id, (key, 0.0)));
                0.0
            }
        };
        self.swap = ((now - since) as f32 / SWAP).clamp(0.0, 1.0);
    }

    pub(super) fn content(&self, ui: &mut Ui) {
        let faded = 0.25 + 0.75 * ease_out(self.swap);
        ui.multiply_opacity(faded);
    }

    fn at(&self, ui: &mut Ui, side: Side, row: f32) -> Blade {
        let i = index(side);
        let top = self.top + PITCH * row;
        let blade = self.dial.blade(side, top, self.lengths[i]);
        let half = PITCH * (self.body + 2) as f32 / 2.0;
        let away = ((top + PITCH / 2.0 - self.dial.center.y) / half).abs();
        let out = ease_out((self.ages[i] - STAGGER * away) / DEPLOY);
        ui.set_opacity(out);
        blade.shifted(-HIDDEN_SHIFT * (1.0 - out))
    }

    pub(super) fn header(&self, ui: &mut Ui, side: Side) -> Blade {
        self.at(ui, side, 0.0)
    }

    pub(super) fn footer(&self, ui: &mut Ui, side: Side) -> Blade {
        self.at(ui, side, (self.body + 1) as f32)
    }

    pub(super) fn row(&self, ui: &mut Ui, side: Side, row: usize) -> Option<Blade> {
        let at = row as f32 - self.scroll[index(side)];
        let last = self.body as f32 - 1.0;
        let seen = (1.0 + at).min(1.0 + last - at).clamp(0.0, 1.0);
        if seen < 0.05 {
            return None;
        }
        let blade = self.at(ui, side, at + 1.0);
        ui.multiply_opacity(seen);
        Some(blade)
    }

    pub(super) fn ghosts(&self, ui: &mut Ui, side: Side, used: std::ops::Range<usize>) {
        for row in (0..self.body).filter(|row| !used.contains(row)) {
            let blade = self.at(ui, side, row as f32 + 1.0);
            blade.paint(
                ui.painter(),
                theme::ink().gamma_multiply(0.42),
                theme::rim().gamma_multiply(0.5),
            );
        }
        ui.set_opacity(1.0);
    }

    pub(super) fn note_solid(&self, ui: &Ui) {
        let rows = self.body + 2;
        for row in 0..rows {
            let top = self.top + PITCH * row as f32;
            for side in [Side::Left, Side::Right] {
                let blade = self.dial.blade(side, top, self.lengths[index(side)]);
                let far = blade.rect();
                let across = Rect::from_two_pos(
                    pos2(self.dial.center.x, top),
                    pos2(
                        if side == Side::Left {
                            far.left() - super::filters::UNDOCKED
                        } else {
                            far.right()
                        },
                        top + PITCH,
                    ),
                );
                kit::solid(ui.ctx(), across);
            }
        }
        note_round(ui, self.dial.center, BEZEL);
    }
}

fn note_round(ui: &Ui, center: Pos2, radius: f32) {
    const BANDS: usize = 12;
    let step = 2.0 * radius / BANDS as f32;
    for band in 0..BANDS {
        let top = center.y - radius + step * band as f32;
        let closest = center.y.clamp(top, top + step) - center.y;
        let half = (radius * radius - closest * closest).max(0.0).sqrt();
        let rect = Rect::from_min_size(pos2(center.x - half, top), vec2(2.0 * half, step));
        kit::solid(ui.ctx(), rect);
    }
}
