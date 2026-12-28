use std::sync::{Arc, LazyLock};

use egui::epaint::{Mesh, PathStroke};
use egui::text::{LayoutJob, TextWrapping};
use egui::{
    pos2, vec2, Align, Color32, FontFamily, FontId, Galley, Painter, Pos2, Rangef, Rect, Shape,
    Stroke, TextFormat, Vec2,
};

use super::theme::{accent_gold, bronze, faint, ground, ink, mix, DANGER};
use crate::looks::common::coins;
use crate::looks::common::icons;

pub(crate) const DISPLAY: &str = "display";
pub(crate) const CAPS: &str = "caps";

static DISPLAY_FAMILY: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name(DISPLAY.into()));
static CAPS_FAMILY: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name(CAPS.into()));

pub(super) fn display(size: f32) -> FontId {
    FontId::new(size, DISPLAY_FAMILY.clone())
}

pub(super) fn caps(size: f32) -> FontId {
    FontId::new(size, CAPS_FAMILY.clone())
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
    put(
        painter,
        at,
        align,
        galley(painter, text, font, color, f32::INFINITY),
    )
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

fn columns(painter: &Painter, x: Rangef, y: Rangef, stops: &[(f32, Color32)]) {
    let mut mesh = Mesh::default();
    for pair in stops.windows(2) {
        let [(a, from), (b, to)] = pair else { continue };
        let rect = Rect::from_x_y_ranges(
            (x.min + x.span() * a)..=(x.min + x.span() * b),
            y.min..=y.max,
        );
        quad(&mut mesh, rect, [*from; 2], [*to; 2]);
    }
    painter.add(Shape::mesh(mesh));
}

pub(super) fn fade_line(painter: &Painter, x: Rangef, y: f32, color: Color32) {
    let y = y.round();
    let clear = Color32::TRANSPARENT;
    let stops = [(0.0, clear), (0.3, color), (0.7, color), (1.0, clear)];
    columns(painter, x, Rangef::new(y, y + 1.0), &stops);
}

pub(super) fn taper(painter: &Painter, from: Pos2, to_x: f32, color: Color32) {
    let y = from.y.round();
    let range = Rangef::new(y, y + 1.0);
    let (near, far) = (color, Color32::TRANSPARENT);
    if to_x > from.x {
        let x = Rangef::new(from.x, to_x);
        columns(painter, x, range, &[(0.0, near), (1.0, far)]);
    } else {
        let x = Rangef::new(to_x, from.x);
        columns(painter, x, range, &[(0.0, far), (1.0, near)]);
    }
}

pub(super) fn band(painter: &Painter, rect: Rect, color: Color32) {
    let clear = Color32::TRANSPARENT;
    let stops = [(0.0, clear), (0.12, color), (0.8, color), (1.0, clear)];
    columns(painter, rect.x_range(), rect.y_range(), &stops);
}

pub(super) fn glow(painter: &Painter, center: Pos2, radius: Vec2, color: Color32) {
    const STEPS: u32 = 40;
    const RINGS: [(f32, f32); 5] = [
        (0.2, 0.82),
        (0.4, 0.5),
        (0.6, 0.24),
        (0.8, 0.07),
        (1.0, 0.0),
    ];
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color);
    for (reach, strength) in RINGS {
        for step in 0..STEPS {
            let angle = std::f32::consts::TAU * step as f32 / STEPS as f32;
            let at = center + vec2(angle.cos() * radius.x, angle.sin() * radius.y) * reach;
            mesh.colored_vertex(at, color.gamma_multiply(strength));
        }
    }
    for step in 0..STEPS {
        let next = (step + 1) % STEPS;
        mesh.add_triangle(0, 1 + step, 1 + next);
        for ring in 0..RINGS.len() as u32 - 1 {
            let (inner, outer) = (1 + ring * STEPS, 1 + (ring + 1) * STEPS);
            mesh.add_triangle(inner + step, outer + step, outer + next);
            mesh.add_triangle(inner + step, outer + next, inner + next);
        }
    }
    painter.add(Shape::mesh(mesh));
}

pub(super) fn diamond(painter: &Painter, c: Pos2, r: f32, fill: Color32, stroke: Stroke) {
    let points = vec![
        c + vec2(0.0, -r),
        c + vec2(r, 0.0),
        c + vec2(0.0, r),
        c + vec2(-r, 0.0),
    ];
    painter.add(Shape::convex_polygon(points, fill, stroke));
}

pub(super) fn chamfered(rect: Rect, cut: f32) -> Vec<Pos2> {
    let (l, r, t, b) = (rect.left(), rect.right(), rect.top(), rect.bottom());
    vec![
        pos2(l + cut, t),
        pos2(r - cut, t),
        pos2(r, t + cut),
        pos2(r, b - cut),
        pos2(r - cut, b),
        pos2(l + cut, b),
        pos2(l, b - cut),
        pos2(l, t + cut),
    ]
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Socket {
    Empty,
    Lit,
}

pub(super) fn socket(painter: &Painter, c: Pos2, state: Socket, hot: bool) {
    let r = 5.5;
    let gold = accent_gold();
    let rim = match (state, hot) {
        (Socket::Lit, _) | (_, true) => gold,
        (Socket::Empty, _) => faint(),
    };
    if state == Socket::Lit {
        glow(painter, c, Vec2::splat(r * 2.4), gold.gamma_multiply(0.38));
    }
    painter.circle(
        c,
        r,
        Color32::from_black_alpha(170),
        Stroke::new(1.2_f32, rim),
    );
    match state {
        Socket::Empty => {}
        Socket::Lit => {
            diamond(painter, c, 3.6, gold, Stroke::NONE);
            painter.circle_filled(c + vec2(-0.8, -0.9), 0.9, mix(gold, Color32::WHITE, 0.75));
        }
    }
}

pub(super) fn currency_color(id: &str) -> Color32 {
    match id.to_ascii_lowercase().as_str() {
        "exalted" => accent_gold(),
        "divine" => Color32::from_rgb(0xd5, 0xe2, 0xf4),
        "chaos" => Color32::from_rgb(0xb5, 0xbf, 0x9c),
        "annul" => Color32::from_rgb(0xc9, 0xc3, 0xd6),
        "mirror" => Color32::from_rgb(0xa8, 0xdc, 0xe6),
        "vaal" => DANGER,
        _ => ink(),
    }
}

pub(super) fn coin(painter: &Painter, c: Pos2, r: f32, id: &str) {
    if let Some(tex) = coins::texture(painter.ctx(), id) {
        coins::picture(painter, c, r * 2.7, tex);
        return;
    }
    let color = currency_color(id);
    let line = Stroke::new((r * 0.16).max(1.0), color);
    let dark = mix(ground(), color, 0.16);
    painter.circle(c, r, dark, line);
    let at = |turn: f32, reach: f32| {
        let a = std::f32::consts::TAU * turn;
        c + vec2(a.sin(), -a.cos()) * r * reach
    };
    match id.to_ascii_lowercase().as_str() {
        "exalted" => {
            diamond(painter, c, r * 0.56, color, Stroke::NONE);
        }
        "divine" => {
            for i in 0..4 {
                let turn = i as f32 / 8.0;
                let ends = [at(turn, 0.62), at(turn + 0.5, 0.62)];
                painter.line_segment(ends, Stroke::new((r * 0.13).max(0.9), color));
            }
        }
        "chaos" => {
            for i in 0..3 {
                painter.circle_filled(at(i as f32 / 3.0, 0.42), r * 0.2, color);
            }
        }
        _ => {
            painter.circle_filled(c, r * 0.32, color);
        }
    }
}

fn outline(painter: &Painter, rect: Rect, cut: f32, stroke: Stroke) {
    painter.add(Shape::closed_line(
        chamfered(rect, cut),
        PathStroke::from(stroke),
    ));
}

fn inner_shadow(painter: &Painter, rect: Rect, depth: f32, color: Color32) {
    let clear = Color32::TRANSPARENT;
    let mut mesh = Mesh::default();
    let (x, y) = (rect.x_range(), rect.y_range());
    let left = Rect::from_x_y_ranges(x.min..=x.min + depth, y);
    quad(&mut mesh, left, [color; 2], [clear; 2]);
    let right = Rect::from_x_y_ranges(x.max - depth..=x.max, y);
    quad(&mut mesh, right, [clear; 2], [color; 2]);
    let bottom = Rect::from_x_y_ranges(x, y.max - depth..=y.max);
    quad(&mut mesh, bottom, [clear, color], [clear, color]);
    painter.add(Shape::mesh(mesh));
}

pub(super) fn plate(painter: &Painter, rect: Rect, cut: f32, fill: Color32, stroke: Stroke) {
    let points = chamfered(rect, cut);
    painter.add(Shape::convex_polygon(points, fill, stroke));
}

pub(super) fn crest(painter: &Painter, c: Pos2, scale: f32) {
    let edge = Stroke::new(1.0_f32, mix(ground(), Color32::BLACK, 0.6));
    let (gold, dim) = (accent_gold(), mix(accent_gold(), ground(), 0.35));
    diamond(painter, c + vec2(-9.0, 0.5) * scale, 3.6 * scale, dim, edge);
    diamond(painter, c + vec2(9.0, 0.5) * scale, 3.6 * scale, dim, edge);
    diamond(painter, c, 6.4 * scale, gold, edge);
    diamond(
        painter,
        c,
        2.4 * scale,
        mix(gold, Color32::WHITE, 0.6),
        Stroke::NONE,
    );
}

pub(crate) const CREST: f32 = 6.0;

pub(super) fn configure_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    icons::add_font(&mut fonts, egui_phosphor::Variant::Regular, 0.238);
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let faces: [(&str, &'static [u8], FontFamily); 3] = [
        (
            "alegreya-sans",
            include_bytes!("fonts/AlegreyaSans-Medium.ttf"),
            FontFamily::Proportional,
        ),
        (
            CAPS,
            include_bytes!("fonts/AlegreyaSC-Medium.ttf"),
            FontFamily::Name(CAPS.into()),
        ),
        (
            DISPLAY,
            include_bytes!("fonts/AlegreyaSC-Bold.ttf"),
            FontFamily::Name(DISPLAY.into()),
        ),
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
    style.spacing.item_spacing = vec2(8.0, 0.0);
    style.spacing.scroll = egui::style::ScrollStyle::thin();
    style.animation_time = 0.06;
    style.interaction.selectable_labels = false;
    for (text, size) in [
        (egui::TextStyle::Body, 15.0),
        (egui::TextStyle::Button, 15.0),
        (egui::TextStyle::Small, 13.5),
        (egui::TextStyle::Monospace, 13.0),
    ] {
        if let Some(font) = style.text_styles.get_mut(&text) {
            font.size = size;
        }
    }
    ctx.set_global_style(style);
}

pub(crate) fn surface_frame(painter: &Painter, rect: Rect, fill: Color32, stroke: Color32) {
    let rect = Rect::from_min_max(rect.min + vec2(1.0, CREST), rect.max - vec2(1.0, 1.0));
    let alpha = f32::from(fill.a()) / 255.0;
    let dark = Color32::BLACK.gamma_multiply(alpha);
    plate(painter, rect, 13.0, dark, Stroke::new(1.0_f32, dark));
    plate(painter, rect.shrink(1.5), 12.5, fill, Stroke::NONE);
    inner_shadow(
        painter,
        rect.shrink(4.0),
        26.0,
        Color32::from_black_alpha((110.0 * alpha) as u8),
    );
    outline(painter, rect, 13.0, Stroke::new(1.2_f32, stroke));
    let inner = rect.shrink(4.0);
    let thin = Stroke::new(1.0_f32, stroke.gamma_multiply(0.42));
    outline(painter, inner, 11.0, thin);
    let stud = mix(bronze(), accent_gold(), 0.35);
    for (corner, dir) in [
        (rect.left_top(), vec2(1.0, 1.0)),
        (rect.right_top(), vec2(-1.0, 1.0)),
        (rect.left_bottom(), vec2(1.0, -1.0)),
        (rect.right_bottom(), vec2(-1.0, -1.0)),
    ] {
        diamond(painter, corner + dir * 8.2, 2.6, stud, Stroke::NONE);
    }
    crest(painter, pos2(rect.center().x, rect.top() + 1.5), 1.0);
}
