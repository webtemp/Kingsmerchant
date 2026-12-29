use std::sync::{Arc, LazyLock};

use egui::epaint::{Mesh, Vertex};
use egui::text::{LayoutJob, TextWrapping};
use egui::{
    pos2, vec2, Align, Color32, FontFamily, FontId, Galley, Id, Painter, Pos2, Rangef, Rect, Shape,
    Stroke, TextFormat, TextureHandle, Vec2,
};

use super::theme::{active, ground, lighter, line, mix, sky, TEXT};
use crate::looks::common::icons;
use crate::looks::{dial, market};

static CAPS: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("caps".into()));
static SANS: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("sans".into()));
static HEAVY: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("heavy".into()));

pub(super) const WORDS: f32 = 13.0;
pub(super) const FINE: f32 = 12.0;

pub(super) fn caps(size: f32) -> FontId {
    FontId::new(size, CAPS.clone())
}

pub(super) fn sans(size: f32) -> FontId {
    FontId::new(size, SANS.clone())
}

pub(super) fn heavy(size: f32) -> FontId {
    FontId::new(size, HEAVY.clone())
}

pub(super) fn body(size: f32) -> FontId {
    FontId::proportional(size)
}

pub(super) fn galley(
    painter: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> Arc<Galley> {
    runs(painter, &[(text, font, color)], max_width)
}

pub(super) fn runs(
    painter: &Painter,
    parts: &[(&str, FontId, Color32)],
    max_width: f32,
) -> Arc<Galley> {
    let mut job = LayoutJob {
        wrap: TextWrapping::truncate_at_width(max_width.max(1.0)),
        break_on_newline: false,
        ..Default::default()
    };
    for (text, font, color) in parts {
        let format = TextFormat {
            valign: Align::BOTTOM,
            ..TextFormat::simple(font.clone(), *color)
        };
        job.append(text, 0.0, format);
    }
    painter.layout_job(job)
}

pub(super) fn paragraph(
    painter: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
    align: Align,
) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.to_owned(), font, color, width);
    job.halign = align;
    painter.layout_job(job)
}

fn baseline(galley: &Galley) -> f32 {
    galley
        .rows
        .first()
        .and_then(|r| r.glyphs.last())
        .map_or(galley.size().y * 0.75, |g| {
            // An icon stands on its own font's line, not on the text's.
            g.pos.y + g.font_face_ascent - g.font_ascent
                + 0.5 * (g.font_height - g.font_face_height)
        })
}

pub(super) fn put(painter: &Painter, at: Pos2, align: Align, galley: Arc<Galley>) -> Rect {
    let size = galley.size();
    let x = at.x - align.to_factor() * size.x;
    let min = pos2(x.round(), (at.y - baseline(&galley)).round());
    painter.galley(min, galley, Color32::PLACEHOLDER);
    Rect::from_min_size(min, size)
}

pub(super) fn text(
    painter: &Painter,
    at: Pos2,
    align: Align,
    text: &str,
    font: FontId,
    color: Color32,
) -> Rect {
    let words = galley(painter, text, font, color, f32::INFINITY);
    put(painter, at, align, words)
}

pub(super) fn fitted(
    painter: &Painter,
    text: &str,
    font: impl Fn(f32) -> FontId,
    largest: f32,
    least: f32,
    color: Color32,
    room: f32,
) -> Arc<Galley> {
    let mut size = largest;
    loop {
        let words = galley(painter, text, font(size), color, room);
        if !words.elided || size <= least {
            return words;
        }
        size -= 0.5;
    }
}

// `Color32::from_white_alpha` brightens the white it returns.
pub(super) fn veil(alpha: u8) -> Color32 {
    Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha)
}

fn quad(mesh: &mut Mesh, rect: Rect, left: [Color32; 2], right: [Color32; 2]) {
    let first = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_top(), left[0]);
    mesh.colored_vertex(rect.left_bottom(), left[1]);
    mesh.colored_vertex(rect.right_top(), right[0]);
    mesh.colored_vertex(rect.right_bottom(), right[1]);
    mesh.add_triangle(first, first + 1, first + 2);
    mesh.add_triangle(first + 1, first + 3, first + 2);
}

pub(super) fn across(painter: &Painter, rect: Rect, stops: &[(f32, Color32)]) {
    let mut mesh = Mesh::default();
    for pair in stops.windows(2) {
        let [(a, from), (b, to)] = pair else { continue };
        let x = |t: f32| rect.left() + rect.width() * t;
        let part = Rect::from_x_y_ranges(x(*a)..=x(*b), rect.y_range());
        quad(&mut mesh, part, [*from; 2], [*to; 2]);
    }
    painter.add(Shape::mesh(mesh));
}

pub(super) fn down(painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    quad(&mut mesh, rect, [top, bottom], [top, bottom]);
    painter.add(Shape::mesh(mesh));
}

pub(super) fn separator(painter: &Painter, center: Pos2, half: f32) {
    let bronze = Color32::from_rgb(0x78, 0x58, 0x26);
    let clear = Color32::TRANSPARENT;
    let y = center.y.round();
    let x = Rangef::new(center.x - half, center.x + half);
    let stops = |c: Color32| [(0.0, clear), (0.35, c), (0.65, c), (1.0, clear)];
    let upper = Rect::from_x_y_ranges(x, y - 1.0..=y);
    across(painter, upper, &stops(bronze));
    let lower = upper.translate(vec2(0.0, 1.0));
    across(painter, lower, &stops(bronze.gamma_multiply(0.45)));
}

fn noise(x: i32, y: i32) -> f32 {
    let mut n = (x.wrapping_mul(374_761_393)).wrapping_add(y.wrapping_mul(668_265_263)) as u32;
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    f32::from((n >> 16) as u16) / 65_535.0
}

fn smooth(x: f32, y: f32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (tx, ty) = (ease(x - x0), ease(y - y0));
    let at = |dx: i32, dy: i32| noise(x0 as i32 + dx, y0 as i32 + dy);
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * tx;
    let low = at(0, 1) + (at(1, 1) - at(0, 1)) * tx;
    top + (low - top) * ty
}

// Long flat streaks of cloud, in grey so the theme can colour them.
fn clouds(ctx: &egui::Context) -> TextureHandle {
    const SIZE: [usize; 2] = [256, 256];
    let id = Id::unique("clouds");
    if let Some(known) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return known;
    }
    let mut pixels = Vec::with_capacity(SIZE[0] * SIZE[1]);
    for y in 0..SIZE[1] {
        for x in 0..SIZE[0] {
            let (x, y) = (x as f32, y as f32);
            let bend = smooth(x / 60.0, y / 40.0 + 90.0) * 26.0;
            let y = y + bend;
            let sum = smooth(x / 70.0, y / 17.0) * 0.55
                + smooth(x / 31.0 + 40.0, y / 7.0) * 0.3
                + smooth(x / 12.0, y / 3.0 + 70.0) * 0.15;
            let shade = 0.35 + 0.65 * ((sum - 0.25) / 0.5).clamp(0.0, 1.0);
            pixels.push(Color32::from_gray((shade * 255.0) as u8));
        }
    }
    let image = egui::ColorImage::new(SIZE, pixels);
    let made = ctx.load_texture("clouds", image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, made.clone()));
    made
}

pub(super) fn dusk(painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::with_texture(clouds(painter.ctx()).id());
    for (pos, color) in [
        (rect.left_top(), top),
        (rect.right_top(), top),
        (rect.left_bottom(), bottom),
        (rect.right_bottom(), bottom),
    ] {
        let uv = pos2(pos.x / 1024.0, pos.y / 1024.0);
        mesh.vertices.push(Vertex { pos, uv, color });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(Shape::mesh(mesh));
}

pub(super) fn surface_frame(painter: &Painter, rect: Rect, tabs: f32) {
    let theme = active();
    painter.rect_filled(rect, 0.0, theme.ground);
    let alpha = f32::from(theme.ground.a()) / 255.0;
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), tabs));
    let shade = |k: f32| mix(ground(), sky(), k).gamma_multiply(alpha);
    dusk(painter, head, shade(1.0), shade(0.8));
    painter.rect_stroke(
        rect.shrink(0.5),
        0.0,
        Stroke::new(1.0_f32, theme.line),
        egui::StrokeKind::Middle,
    );
}

pub(super) fn bordered(painter: &Painter, rect: Rect, fill: Color32, edge: Color32) {
    painter.rect(
        rect.shrink(0.5),
        0.0,
        fill,
        Stroke::new(1.0_f32, edge),
        egui::StrokeKind::Middle,
    );
}

pub(super) fn caret(painter: &Painter, center: Pos2, up: bool, color: Color32) {
    let tip = if up { -2.5 } else { 2.5 };
    let points = vec![
        center + vec2(-5.0, -tip),
        center + vec2(5.0, -tip),
        center + vec2(0.0, tip),
    ];
    painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
}

pub(super) fn chevron(painter: &Painter, center: Pos2, point: Vec2, color: Color32) {
    let side = vec2(point.y, point.x) * 1.0;
    let points = vec![
        center - point * 0.5 + side,
        center + point * 0.5,
        center - point * 0.5 - side,
    ];
    painter.add(Shape::line(points, Stroke::new(2.6_f32, color)));
}

pub(super) fn cross(painter: &Painter, center: Pos2, r: f32, color: Color32) {
    let stroke = Stroke::new(r * 0.62, color);
    painter.line_segment([center - vec2(r, r), center + vec2(r, r)], stroke);
    painter.line_segment([center + vec2(-r, r), center + vec2(r, -r)], stroke);
}

fn arrow(painter: &Painter, from: Pos2, to: Pos2, color: Color32) {
    let along = (to - from).normalized();
    let side = along.rot90() * 3.4;
    let neck = to - along * 4.2;
    painter.line_segment([from, neck], Stroke::new(2.0_f32, color));
    let head = vec![to, neck + side, neck - side];
    painter.add(Shape::convex_polygon(head, color, Stroke::NONE));
}

pub(super) const RED: Color32 = Color32::from_rgb(0xd8, 0x46, 0x2c);

pub(super) fn swap_arrows(painter: &Painter, center: Pos2) {
    let c = center;
    let upper = [c + vec2(3.0, -3.0), c + vec2(-7.0, -3.0)];
    arrow(painter, upper[0], upper[1], RED);
    let grey = Color32::from_rgb(0x9a, 0x94, 0x90);
    arrow(painter, c + vec2(-3.0, 3.5), c + vec2(7.0, 3.5), grey);
}

pub(super) fn sort_mark(painter: &Painter, center: Pos2) {
    let gold = Color32::from_rgb(0xd7, 0xbe, 0x8e);
    for (i, w) in [6.0, 8.0, 12.0].into_iter().enumerate() {
        let at = center + vec2(-8.0, -4.0 + 4.0 * i as f32);
        let bar = Rect::from_min_size(at, vec2(w, 2.0));
        painter.rect_filled(bar, 0.0, gold);
    }
    arrow(
        painter,
        center + vec2(4.0, -8.0),
        center + vec2(4.0, 2.0),
        RED,
    );
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Frame {
    #[default]
    Normal,
    Magic,
    Rare,
    Unique,
    Gem,
    Currency,
}

struct Metal {
    corner: Color32,
    bright: Color32,
    mid: Color32,
    dark: Color32,
    fill: Color32,
}

impl Frame {
    fn metal(self) -> Metal {
        let rgb = Color32::from_rgb;
        let (bright, fill) = match self {
            Frame::Normal => (rgb(0xa4, 0xa2, 0x9c), rgb(0x2c, 0x2b, 0x2a)),
            Frame::Magic => (rgb(0x7c, 0x84, 0xc4), rgb(0x20, 0x22, 0x38)),
            Frame::Rare => (rgb(0xb4, 0x9a, 0x48), rgb(0x38, 0x2e, 0x24)),
            Frame::Unique => (rgb(0xb0, 0x64, 0x30), rgb(0x36, 0x21, 0x17)),
            Frame::Gem => (rgb(0x3c, 0xa0, 0x98), rgb(0x14, 0x2c, 0x2b)),
            Frame::Currency => (rgb(0xac, 0x9b, 0x78), rgb(0x30, 0x2a, 0x20)),
        };
        let black = Color32::BLACK;
        let corner = match self {
            Frame::Rare => rgb(0x46, 0x2e, 0x0a),
            _ => mix(bright, black, 0.68),
        };
        Metal {
            corner,
            bright,
            mid: mix(bright, black, 0.25),
            dark: mix(bright, black, 0.55),
            fill,
        }
    }

    fn ornate(self) -> bool {
        matches!(self, Frame::Rare | Frame::Unique)
    }
}

pub(super) fn nameplate(painter: &Painter, rect: Rect, frame: Frame) {
    let metal = frame.metal();
    let painter = &painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let mid = rect.center().y.round();
    let upper = Rect::from_min_max(rect.min, pos2(rect.right(), mid));
    let lower = Rect::from_min_max(pos2(rect.left(), mid), rect.max);
    let black = Color32::BLACK;
    down(painter, upper, mix(metal.fill, black, 0.45), metal.fill);
    let low = mix(metal.fill, black, 0.5);
    down(painter, lower, low, mix(metal.fill, black, 0.72));
    lattice(painter, upper, lower, metal.fill);
    for (y, color) in [
        (rect.top(), metal.bright),
        (rect.top() + 1.0, metal.dark),
        (rect.top() + 2.0, metal.mid),
        (rect.top() + 3.0, metal.mid),
        (rect.top() + 4.0, mix(metal.dark, black, 0.3)),
        (rect.bottom() - 4.0, mix(metal.dark, black, 0.3)),
        (rect.bottom() - 3.0, metal.mid),
        (rect.bottom() - 2.0, mix(metal.mid, metal.dark, 0.4)),
        (rect.bottom() - 1.0, metal.dark),
    ] {
        let line = Rect::from_x_y_ranges(rect.x_range(), y..=y + 1.0);
        painter.rect_filled(line, 0.0, color);
    }
    for side in [1.0, -1.0] {
        corner(painter, rect, side, frame, &metal);
    }
}

fn lattice(painter: &Painter, upper: Rect, lower: Rect, fill: Color32) {
    let stroke = Stroke::new(1.4_f32, lighter(fill, 0.1).gamma_multiply(0.38));
    let faint = Stroke::new(1.4_f32, lighter(fill, 0.1).gamma_multiply(0.12));
    let step = 34.0;
    let count = (upper.width() / step).ceil() as i32 / 2 + 1;
    for i in -count..=count {
        let x = upper.center().x + i as f32 * step;
        for half in [-1.0, 1.0] {
            for (band, stroke, foot, head) in [
                (upper, stroke, upper.bottom(), upper.top() + 5.0),
                (lower, faint, lower.top(), lower.bottom() - 5.0),
            ] {
                if band.height() < 8.0 {
                    continue;
                }
                let curve = [
                    pos2(x + half * step * 0.5, foot),
                    pos2(x + half * step * 0.42, f32::midpoint(foot, head)),
                    pos2(x + half * step * 0.2, f32::midpoint(foot, head)),
                    pos2(x, head),
                ];
                painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                    curve,
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ));
            }
        }
    }
}

fn corner(painter: &Painter, rect: Rect, side: f32, frame: Frame, metal: &Metal) {
    let edge = if side > 0.0 {
        rect.left()
    } else {
        rect.right()
    };
    let mid = rect.center().y;
    let at = |x: f32, y: f32| pos2(edge + side * x, mid + y);
    let half = rect.height() / 2.0;
    let reach = if frame.ornate() { 30.0 } else { 20.0 };
    let shade = Rect::from_two_pos(at(0.0, 4.0 - half), at(reach + 16.0, half - 4.0));
    let (dark, clear) = (Color32::from_black_alpha(170), Color32::TRANSPARENT);
    let (left, right) = if side > 0.0 {
        (dark, clear)
    } else {
        (clear, dark)
    };
    across(painter, shade, &[(0.0, left), (1.0, right)]);
    let arc = |reach: f32, rx: f32, ry: f32| -> Vec<Pos2> {
        (0..=24)
            .map(|i| {
                let turn = std::f32::consts::PI * (i as f32 / 24.0 - 0.5);
                at(reach - rx * turn.cos(), ry * turn.sin())
            })
            .collect()
    };
    let outer = arc(reach * 0.6, reach * 0.6 - 1.0, half);
    let inner = arc(reach, reach - 5.0, half - 3.0);
    let mut brown = Mesh::default();
    for pair in inner.windows(2) {
        let [a, b] = pair else { continue };
        let first = brown.vertices.len() as u32;
        for p in [pos2(edge, a.y), *a, pos2(edge, b.y), *b] {
            brown.colored_vertex(p, metal.corner);
        }
        brown.add_triangle(first, first + 1, first + 2);
        brown.add_triangle(first + 1, first + 3, first + 2);
    }
    painter.add(Shape::mesh(brown));
    let shine = lighter(metal.bright, 0.22);
    painter.add(Shape::line(outer, Stroke::new(1.5_f32, shine)));
    painter.add(Shape::line(inner, Stroke::new(1.5_f32, metal.mid)));
    painter.vline(
        edge + side * 0.5,
        rect.y_range(),
        Stroke::new(1.0_f32, metal.bright),
    );
    match frame {
        Frame::Rare => leaves(painter, &at, metal),
        Frame::Unique => knot(painter, &at, metal),
        _ => {
            let r = 4.0;
            let stud = vec![at(9.0, -r), at(9.0 + r, 0.0), at(9.0, r), at(9.0 - r, 0.0)];
            let rim = Stroke::new(1.0_f32, metal.dark);
            painter.add(Shape::convex_polygon(stud, metal.bright, rim));
        }
    }
}

fn leaves(painter: &Painter, at: &dyn Fn(f32, f32) -> Pos2, metal: &Metal) {
    let rim = Stroke::new(0.8_f32, mix(metal.dark, Color32::BLACK, 0.4));
    let gold = mix(metal.bright, Color32::from_rgb(0xff, 0xd0, 0x40), 0.35);
    let leaf = |from: Vec2, to: Vec2, width: f32, color: Color32| {
        let along = to - from;
        let out = along.rot90().normalized() * width;
        let p = |t: f32, k: f32| {
            let v = from + along * t + out * k;
            at(v.x, v.y)
        };
        let points = vec![
            p(0.0, 0.0),
            p(0.3, 0.8),
            p(0.6, 0.9),
            p(1.0, 0.0),
            p(0.6, -0.9),
            p(0.3, -0.8),
        ];
        painter.add(Shape::convex_polygon(points, color, rim));
    };
    let deep = mix(gold, Color32::BLACK, 0.35);
    for flip in [1.0, -1.0] {
        let v = |x: f32, y: f32| vec2(x, y * flip);
        leaf(v(10.0, 3.0), v(16.0, 13.5), 3.0, deep);
        leaf(v(16.0, 2.0), v(24.0, 12.0), 3.2, gold);
        leaf(v(24.0, 1.0), v(29.0, 6.0), 1.8, gold);
    }
    painter.line_segment([at(5.0, 0.0), at(28.0, 0.0)], Stroke::new(1.8_f32, deep));
    leaf(vec2(24.0, 0.0), vec2(38.0, 0.0), 2.8, lighter(gold, 0.15));
    painter.circle(at(12.0, 0.0), 2.4, gold, rim);
}

fn knot(painter: &Painter, at: &dyn Fn(f32, f32) -> Pos2, metal: &Metal) {
    let under = Stroke::new(3.2_f32, mix(metal.dark, Color32::BLACK, 0.6));
    for (lean, reach, color) in [
        (1.05_f32, 14.0, metal.mid),
        (-1.05, 14.0, metal.mid),
        (0.55, 20.0, metal.bright),
        (-0.55, 20.0, metal.bright),
        (0.0, 27.0, lighter(metal.bright, 0.12)),
    ] {
        let turn = egui::emath::Rot2::from_angle(lean);
        let side = |bow: f32| {
            (0..=10).map(move |i| {
                let t = i as f32 / 10.0;
                let v = turn * vec2(reach * t, bow * (t * std::f32::consts::PI).sin());
                at(10.0 + v.x, v.y)
            })
        };
        let petal: Vec<Pos2> = side(3.6).chain(side(-3.6).rev()).collect();
        painter.add(Shape::line(petal.clone(), under));
        painter.add(Shape::line(petal, Stroke::new(1.4_f32, color)));
    }
    painter.circle_filled(at(10.0, 0.0), 2.6, metal.bright);
}

pub(super) fn configure_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    icons::add_font(&mut fonts, egui_phosphor::Variant::Fill, 0.107);
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let faces: [(&str, &'static [u8], FontFamily); 4] = [
        ("km-text", market::TEXT_FACE, FontFamily::Proportional),
        ("km-caps", market::CAPS_FACE, CAPS.clone()),
        ("b612", dial::PLAIN_FACE, SANS.clone()),
        ("b612-bold", dial::HEAVY_FACE, HEAVY.clone()),
    ];
    for (name, bytes, family) in faces {
        let data = egui::FontData::from_static(bytes);
        fonts.font_data.insert(name.to_owned(), data.into());
        let mut chain = vec![name.to_owned()];
        chain.extend(fallback.iter().cloned());
        fonts.families.insert(family, chain);
    }
    ctx.set_fonts(fonts);

    let mut style = (*ctx.global_style()).clone();
    style.spacing.item_spacing = Vec2::ZERO;
    style.spacing.scroll = egui::style::ScrollStyle::solid();
    style.spacing.scroll.bar_width = 8.0;
    style.spacing.scroll.bar_inner_margin = 0.0;
    style.spacing.scroll.bar_outer_margin = 0.0;
    style.animation_time = 0.06;
    style.interaction.selectable_labels = false;
    for (text, font) in [
        (egui::TextStyle::Body, body(15.0)),
        (egui::TextStyle::Button, body(15.0)),
        (egui::TextStyle::Small, body(13.0)),
        (egui::TextStyle::Monospace, FontId::monospace(13.0)),
    ] {
        style.text_styles.insert(text, font);
    }
    ctx.set_global_style(style);
}

pub(super) fn float(painter: &Painter, rect: Rect) {
    let shade = Color32::from_black_alpha(110);
    painter.rect_filled(rect.expand(3.0).translate(vec2(0.0, 2.0)), 3.0, shade);
    let fill = mix(ground(), Color32::from_rgb(0x10, 0x10, 0x12), 0.8);
    bordered(painter, rect, fill, mix(line().to_opaque(), TEXT, 0.12));
}
