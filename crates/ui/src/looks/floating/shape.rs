use egui::epaint::Mesh;
use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use super::theme;

pub(super) const PITCH: f32 = 31.0;
pub(super) const GAP: f32 = 3.0;
const HEIGHT: f32 = PITCH - GAP;
const SEAM: f32 = GAP / 2.0;
const HALO: f32 = 7.0;
const CORNER: f32 = 4.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(super) enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Dial {
    pub(super) center: Pos2,
    pub(super) cut: f32,
}

impl Dial {
    fn near(&self, y: f32) -> f32 {
        let dy = y - self.center.y;
        (self.cut * self.cut - dy * dy).max(0.0).sqrt().max(SEAM)
    }

    pub(super) fn blade(&self, side: Side, top: f32, length: f32) -> Blade {
        let bottom = top + HEIGHT;
        let closest = self.center.y.clamp(top, bottom);
        let near = self.near(closest);
        Blade {
            dial: *self,
            side,
            top,
            bottom,
            near,
            far: near + length,
            cut: true,
            tip: HEIGHT / 2.0,
            shift: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Blade {
    dial: Dial,
    pub(super) side: Side,
    top: f32,
    bottom: f32,
    near: f32,
    far: f32,
    cut: bool,
    tip: f32,
    shift: f32,
}

impl Blade {
    fn x(&self, distance: f32) -> f32 {
        let d = distance + self.shift;
        match self.side {
            Side::Left => self.dial.center.x - d,
            Side::Right => self.dial.center.x + d,
        }
    }

    pub(super) fn rect(&self) -> Rect {
        Rect::from_two_pos(
            pos2(self.x(self.near), self.top),
            pos2(self.x(self.far), self.bottom),
        )
    }

    pub(super) fn inner(&self) -> Rect {
        let rect = self.rect();
        let (tip, dock) = (self.tip.clamp(8.0, 12.0), if self.cut { 10.0 } else { 8.0 });
        match self.side {
            Side::Left => rect
                .with_min_x(rect.min.x + tip)
                .with_max_x(rect.max.x - dock),
            Side::Right => rect
                .with_min_x(rect.min.x + dock)
                .with_max_x(rect.max.x - tip),
        }
    }

    pub(super) fn shifted(mut self, by: f32) -> Self {
        self.shift += by;
        self
    }

    pub(super) fn tall(mut self, rows: usize) -> Self {
        self.bottom = self.top + PITCH * rows as f32 - GAP;
        let closest = self.dial.center.y.clamp(self.top, self.bottom);
        let length = self.far - self.near;
        self.near = self.dial.near(closest);
        self.far = self.near + length;
        self
    }

    pub(super) fn split(&self, weights: &[f32]) -> Vec<Blade> {
        let total: f32 = weights.iter().sum();
        let count = weights.len();
        let room = self.far - self.near - GAP * count.saturating_sub(1) as f32;
        let mut pieces = Vec::with_capacity(count);
        let mut at = match self.side {
            Side::Left => self.far,
            Side::Right => self.near,
        };
        for (i, weight) in weights.iter().enumerate() {
            let width = room * weight / total;
            let mut piece = *self;
            let (inner, outer) = match self.side {
                Side::Left => (i + 1 == count, i == 0),
                Side::Right => (i == 0, i + 1 == count),
            };
            match self.side {
                Side::Left => {
                    piece.far = at;
                    piece.near = at - width;
                    at -= width + GAP;
                }
                Side::Right => {
                    piece.near = at;
                    piece.far = at + width;
                    at += width + GAP;
                }
            }
            piece.cut = self.cut && inner;
            piece.tip = if outer { self.tip } else { CORNER };
            pieces.push(piece);
        }
        pieces
    }

    fn edges(&self) -> Vec<(f32, f32, f32)> {
        let height = self.bottom - self.top;
        let tip = self.tip.min(height / 2.0);
        let mut ys = Vec::new();
        for k in 0..=6 {
            let a = k as f32 / 6.0 * std::f32::consts::FRAC_PI_2;
            ys.push(tip * (1.0 - a.cos()));
            ys.push(height - tip * (1.0 - a.cos()));
        }
        let steps = (height / 6.0).ceil() as usize;
        ys.extend((1..steps).map(|k| height * k as f32 / steps as f32));
        ys.extend([1.0, 2.5, height - 1.0, height - 2.5]);
        ys.sort_by(f32::total_cmp);
        ys.dedup_by(|a, b| (*a - *b).abs() < 0.05);
        let inset = |y: f32, r: f32| {
            let d = (r - y.min(height - y)).clamp(0.0, r);
            r - (r * r - d * d).max(0.0).sqrt()
        };
        ys.into_iter()
            .map(|dy| {
                let y = self.top + dy;
                let near = if self.cut {
                    self.dial.near(y) + inset(dy, 2.5)
                } else {
                    self.near + inset(dy, CORNER)
                };
                (y, near, self.far - inset(dy, tip))
            })
            .collect()
    }

    pub(super) fn paint(&self, painter: &Painter, fill: Color32, rim: Color32) {
        let edges = self.edges();
        let lit = theme::lit();
        let columns = [(0.0, 0.16 * lit), (26.0, 0.075 * lit), (90.0, 0.0)];
        let mut mesh = Mesh::default();
        let stride = columns.len() as u32 + 1;
        for (y, near, far) in &edges {
            for (at, glow) in columns {
                let d = (self.near + at).min(*far);
                let d = if at == 0.0 { *near } else { d.max(*near) };
                let falloff = ((d - self.dial.near(*y)) / 90.0).clamp(0.0, 1.0);
                let glow = glow * (1.0 - falloff);
                mesh.colored_vertex(pos2(self.x(d), *y), tint(fill, theme::accent(), glow));
            }
            mesh.colored_vertex(pos2(self.x(*far), *y), fill);
        }
        for row in 0..edges.len() as u32 - 1 {
            for col in 0..stride - 1 {
                let a = row * stride + col;
                mesh.add_triangle(a, a + 1, a + stride);
                mesh.add_triangle(a + 1, a + stride + 1, a + stride);
            }
        }
        let outline = self.outline(&edges);
        painter.add(halo(&outline, fill.a()));
        painter.add(mesh);
        painter.add(Shape::closed_line(outline, Stroke::new(1.0_f32, rim)));
    }

    fn outline(&self, edges: &[(f32, f32, f32)]) -> Vec<Pos2> {
        let near = edges.iter().map(|(y, near, _)| pos2(self.x(*near), *y));
        let far = edges.iter().map(|(y, _, far)| pos2(self.x(*far), *y));
        let mut points: Vec<Pos2> = far.collect();
        points.extend(near.rev());
        if self.side == Side::Left {
            points.reverse();
        }
        points
    }
}

fn halo(outline: &[Pos2], alpha: u8) -> Shape {
    let count = outline.len();
    let mut mesh = Mesh::default();
    let shade = Color32::from_black_alpha((f32::from(alpha) * 0.34) as u8);
    for i in 0..count {
        let (a, b) = (outline[(i + count - 1) % count], outline[(i + 1) % count]);
        let along = (b - a).normalized();
        let out = vec2(along.y, -along.x);
        mesh.colored_vertex(outline[i], shade);
        mesh.colored_vertex(outline[i] + out * HALO, Color32::TRANSPARENT);
    }
    let count = count as u32;
    for i in 0..count {
        let j = (i + 1) % count;
        mesh.add_triangle(2 * i, 2 * i + 1, 2 * j);
        mesh.add_triangle(2 * i + 1, 2 * j + 1, 2 * j);
    }
    mesh.into()
}

pub(super) fn tint(base: Color32, toward: Color32, amount: f32) -> Color32 {
    let mix = |a: u8, b: u8| f32::from(a) + (f32::from(b) - f32::from(a)) * amount;
    let k = f32::from(base.a()) / 255.0;
    let unmultiply = |v: u8| {
        if k > 0.0 {
            (f32::from(v) / k).min(255.0) as u8
        } else {
            0
        }
    };
    let base = [base.r(), base.g(), base.b()].map(unmultiply);
    Color32::from_rgb(
        mix(base[0], toward.r()) as u8,
        mix(base[1], toward.g()) as u8,
        mix(base[2], toward.b()) as u8,
    )
    .gamma_multiply(k)
}

pub(super) fn lamp(painter: &Painter, center: Pos2, radius: f32, core: Color32, edge: Color32) {
    const SEGMENTS: u32 = 120;
    if radius < 1.0 {
        return;
    }
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center - vec2(0.0, radius * 0.18), core);
    let rings = [(0.62, tint(core, edge, 0.28)), (1.0, edge)];
    for i in 0..SEGMENTS {
        let dir = Vec2::angled(i as f32 / SEGMENTS as f32 * std::f32::consts::TAU);
        for (at, color) in rings {
            mesh.colored_vertex(center + dir * (radius * at - 0.5), color);
        }
        mesh.colored_vertex(center + dir * (radius + 0.5), Color32::TRANSPARENT);
    }
    for i in 0..SEGMENTS {
        let (a, b) = (1 + 3 * i, 1 + 3 * ((i + 1) % SEGMENTS));
        mesh.add_triangle(0, a, b);
        for k in 0..2 {
            mesh.add_triangle(a + k, a + k + 1, b + k);
            mesh.add_triangle(a + k + 1, b + k + 1, b + k);
        }
    }
    painter.add(mesh);
}

pub(super) fn round_halo(painter: &Painter, center: Pos2, radius: f32, alpha: u8) {
    let points: Vec<Pos2> = (0..96)
        .map(|i| center + radius * Vec2::angled(i as f32 / 96.0 * std::f32::consts::TAU))
        .collect();
    painter.add(halo(&points, alpha));
}

pub(super) fn arc(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    from: f32,
    sweep: f32,
    stroke: Stroke,
) {
    let steps = (sweep.abs() * 96.0).ceil().max(2.0) as usize;
    let points = (0..=steps)
        .map(|i| {
            let turn = from + sweep * i as f32 / steps as f32 - 0.25;
            center + radius * Vec2::angled(turn * std::f32::consts::TAU)
        })
        .collect();
    painter.add(Shape::line(points, stroke));
}

pub(super) fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIAL: Dial = Dial {
        center: pos2(500.0, 200.0),
        cut: 130.0,
    };

    #[test]
    fn blades_never_reach_into_the_dial() {
        for row in 0..12 {
            let top = 14.0 + PITCH * row as f32;
            for side in [Side::Left, Side::Right] {
                let blade = DIAL.blade(side, top, 350.0);
                for (y, near, far) in blade.edges() {
                    assert!(far > near);
                    let from_center = near.hypot(y - DIAL.center.y);
                    assert!(
                        from_center >= DIAL.cut - 0.01,
                        "row {row} cuts into the dial"
                    );
                }
                assert!((blade.rect().width() - 350.0).abs() < 0.01);
            }
        }
    }

    #[test]
    fn split_pieces_run_left_to_right_and_fill_the_blade() {
        for side in [Side::Left, Side::Right] {
            let blade = DIAL.blade(side, 190.0, 300.0);
            let pieces = blade.split(&[1.0, 2.0, 1.0]);
            assert!((pieces[0].rect().left() - blade.rect().left()).abs() < 0.01);
            assert!((pieces[2].rect().right() - blade.rect().right()).abs() < 0.01);
            for pair in pieces.windows(2) {
                let gap = pair[1].rect().left() - pair[0].rect().right();
                assert!((gap - GAP).abs() < 0.01);
            }
            let inner = pieces.iter().filter(|p| p.cut).count();
            assert_eq!(inner, 1, "only the piece beside the dial follows its curve");
        }
    }
}
