#![allow(clippy::many_single_char_names)]

use std::sync::Arc;
use std::time::Duration;

use egui::epaint::{Mesh, TextShape, Vertex, WHITE_UV};
use egui::{
    pos2, vec2, Align2, Color32, FontFamily, FontId, Galley, Id, Painter, Pos2, Rect, Response,
    Sense, Shape, Stroke, Ui, Vec2,
};
use egui_phosphor::fill as ph;

use super::super::common::{coins, dropdown, field, icons};
use super::art::{blit, flipped, mirrored, tile, Art, FULL};
use super::theme::{accent_gold, header_bg, overlay_fill, overlay_stroke};
use crate::pages::Pager;

pub(super) const CREAM: Color32 = Color32::from_rgb(0xf0, 0xe8, 0xd2);
pub(super) const TAN: Color32 = Color32::from_rgb(0xcb, 0xc0, 0xa0);
pub(super) const VALUE: Color32 = Color32::from_rgb(0xe6, 0xe5, 0xe1);
pub(super) const ASH: Color32 = Color32::from_rgb(0x96, 0x93, 0x8b);
pub(super) const SOOT: Color32 = Color32::from_rgb(0x66, 0x64, 0x5e);
pub(super) const BONE: Color32 = Color32::from_rgb(0xcb, 0xc6, 0xae);
pub(super) const WARN: Color32 = Color32::from_rgb(0xe2, 0xa6, 0x4c);
pub(super) const BAD: Color32 = Color32::from_rgb(0xe6, 0x5a, 0x48);
pub(super) const GOOD: Color32 = Color32::from_rgb(0x9c, 0xc8, 0x6a);

pub(super) const EDGE: f32 = 6.0;
pub(super) const PAD: f32 = 10.0;

pub(super) fn caps(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("caps".into()))
}

pub(super) fn plain(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub(super) fn trajan(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("plate".into()))
}

pub(super) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let ch = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

pub(super) fn dim(c: Color32, k: f32) -> Color32 {
    mix(Color32::BLACK, c, k)
}

fn strip_fill() -> Color32 {
    let f = overlay_fill().to_opaque();
    let up = |c: u8, d: u8| c.saturating_add(d);
    Color32::from_rgb(up(f.r(), 14), up(f.g(), 12), up(f.b(), 9))
}

fn brass() -> Color32 {
    mix(
        Color32::from_rgb(0x5c, 0x52, 0x40),
        overlay_stroke().to_opaque(),
        0.45,
    )
}

pub(super) fn galley(p: &Painter, text: &str, font: FontId, color: Color32) -> Arc<Galley> {
    p.layout_no_wrap(text.to_owned(), font, color)
}

pub(super) fn elided(p: &Painter, text: &str, font: FontId, color: Color32, w: f32) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(w.max(8.0));
    p.layout_job(job)
}

pub(super) fn fitted_lines(
    p: &Painter,
    text: &str,
    size: f32,
    color: Color32,
    w: f32,
) -> Arc<Galley> {
    let full = galley(p, text, caps(size), color);
    if full.size().x <= w {
        return full;
    }
    let least = 14.0;
    if full.size().x * least / size <= w {
        return galley(p, text, caps(size * w / full.size().x - 0.05), color);
    }
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), caps(least), color, w);
    job.wrap.max_rows = 2;
    p.layout_job(job)
}

pub(super) fn put_galley(p: &Painter, at: Pos2, align: Align2, g: Arc<Galley>) -> Rect {
    let rect = align.anchor_size(at, g.size());
    let mut shade = TextShape::new(rect.min + vec2(0.0, 1.0), Arc::clone(&g), Color32::BLACK);
    shade.override_text_color = Some(Color32::from_black_alpha(210));
    p.add(shade);
    p.galley(rect.min, g, Color32::WHITE);
    rect
}

pub(super) fn write(
    p: &Painter,
    at: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    color: Color32,
) -> Rect {
    let g = galley(p, text, font, color);
    put_galley(p, at, align, g)
}

pub(super) fn runs(p: &Painter, parts: &[(&str, FontId, Color32)], w: f32) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob {
        wrap: egui::text::TextWrapping::truncate_at_width(w),
        ..Default::default()
    };
    for (text, font, color) in parts {
        let mut format = egui::TextFormat::simple(font.clone(), *color);
        format.valign = egui::Align::Center;
        job.append(text, 0.0, format);
    }
    p.layout_job(job)
}

fn quad(mesh: &mut Mesh, r: Rect, c: [Color32; 4]) {
    let i = mesh.vertices.len() as u32;
    for (pos, color) in [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
    .into_iter()
    .zip(c)
    {
        mesh.vertices.push(Vertex {
            pos,
            uv: WHITE_UV,
            color,
        });
    }
    mesh.indices
        .extend_from_slice(&[i, i + 1, i + 2, i, i + 2, i + 3]);
}

pub(super) fn grade(p: &Painter, r: Rect, top: Color32, bottom: Color32) {
    let mut m = Mesh::default();
    quad(&mut m, r, [top, top, bottom, bottom]);
    p.add(m);
}

pub(super) fn fade(p: &Painter, r: Rect, left: Color32, right: Color32) {
    let mut m = Mesh::default();
    quad(&mut m, r, [left, right, right, left]);
    p.add(m);
}

pub(super) fn rule(p: &Painter, x: egui::Rangef, y: f32, color: Color32) {
    p.rect_filled(Rect::from_x_y_ranges(x, y..=y + 1.0), 0.0, color);
}

fn poly(p: &Painter, points: &[Pos2], color: Color32) {
    let mut m = Mesh::default();
    for pos in points {
        m.vertices.push(Vertex {
            pos: *pos,
            uv: WHITE_UV,
            color,
        });
    }
    for i in 1..points.len() as u32 - 1 {
        m.indices.extend_from_slice(&[0, i, i + 1]);
    }
    p.add(m);
}

pub(super) fn additive(c: Color32, k: f32) -> Color32 {
    let ch = |v: u8| (f32::from(v) * k).clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(ch(c.r()), ch(c.g()), ch(c.b()), 0)
}

fn window(p: &Painter, r: Rect, fill: Color32, stroke: Color32) -> Vec<Shape> {
    let art = Art::get(p.ctx());
    let solid = f32::from(fill.a()) / 255.0;
    let veil = Color32::WHITE.gamma_multiply(solid);
    let mut out = Vec::new();
    let edge = stroke.to_opaque();
    out.push(Shape::rect_filled(
        r,
        0.0,
        Color32::from_black_alpha(fill.a()),
    ));
    let mut m = Mesh::with_texture(art.cloth.id());
    let inner = r.shrink(4.0);
    let mut y = inner.top();
    while y < inner.bottom() {
        let h = 256.0_f32.min(inner.bottom() - y);
        let mut x = inner.left();
        while x < inner.right() {
            let w = 256.0_f32.min(inner.right() - x);
            m.add_rect_with_uv(
                Rect::from_min_size(pos2(x, y), vec2(w, h)),
                Rect::from_min_size(Pos2::ZERO, vec2(w, h) / 256.0),
                veil,
            );
            x += w;
        }
        y += h;
    }
    out.push(m.into());
    for (inset, width, color) in [
        (1.5, 1.0_f32, mix(edge, CREAM, 0.12)),
        (2.5, 1.0, dim(edge, 0.62)),
        (5.5, 1.0, dim(edge, 0.55)),
    ] {
        out.push(Shape::rect_stroke(
            r.shrink(inset),
            0.0,
            Stroke::new(width, color),
            egui::StrokeKind::Middle,
        ));
    }
    let s = 30.0;
    let c = r.shrink(6.0);
    for (at, uv) in [
        (c.left_top(), FULL),
        (c.right_top() - vec2(s, 0.0), mirrored(FULL)),
        (c.left_bottom() - vec2(0.0, s), flipped(FULL)),
        (c.right_bottom() - vec2(s, s), flipped(mirrored(FULL))),
    ] {
        let mut m = Mesh::with_texture(art.corner.id());
        m.add_rect_with_uv(
            Rect::from_min_size(at, Vec2::splat(s)),
            uv,
            Color32::from_white_alpha(150),
        );
        out.push(m.into());
    }
    out
}

pub(super) struct Crown<'a> {
    pub title: &'a str,
    pub coin: Option<egui::TextureId>,
    pub lit: f32,
    pub busy: bool,
    pub waited: Option<Duration>,
    pub height: f32,
    pub plaque: Vec2,
    /// Bright title in a dark well, instead of one engraved in the gold.
    pub well: bool,
}

pub(super) fn crown(ui: &mut Ui, c: &Crown) -> Rect {
    let art = Art::get(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), c.height + c.plaque.y * 0.5),
        Sense::hover(),
    );
    let p = ui.painter();
    let band = Rect::from_min_size(rect.min, vec2(rect.width(), c.height));
    let shown = rect.width() / 592.0;
    let uv = Rect::from_x_y_ranges(
        0.5 - shown * 0.5..=0.5 + shown * 0.5,
        0.0..=(c.height / 112.0).min(1.0),
    );
    blit(p, &art.frieze, band, uv, Color32::WHITE);
    let flicker = if c.busy {
        let t = ui.input(|i| i.time) as f32;
        0.74 + 0.16 * (t * 7.3).sin() + 0.10 * (t * 17.0 + 1.0).sin()
    } else {
        1.0
    };
    let glow = (255.0 * c.lit * flicker).clamp(0.0, 255.0) as u8;
    let heat = Color32::from_rgba_premultiplied(glow, glow, glow, glow);
    blit(p, &art.fire, band, uv, heat);
    grade(
        p,
        Rect::from_min_max(pos2(band.left(), band.bottom() - 26.0), band.max),
        Color32::TRANSPARENT,
        Color32::from_black_alpha(190),
    );
    let gilt = dim(accent_gold(), 0.52);
    rule(p, band.x_range(), band.bottom() - 2.0, Color32::BLACK);
    rule(p, band.x_range(), band.bottom() - 1.0, gilt);
    rule(p, band.x_range(), band.bottom(), dim(gilt, 0.4));

    let plaque = Rect::from_center_size(pos2(rect.center().x, band.bottom()), c.plaque);
    plaque_at(p, &art, plaque, c, 0.72 + 0.28 * c.lit);
    if c.busy {
        ui.ctx().request_repaint();
    }
    rect
}

fn plaque_at(p: &Painter, art: &Art, r: Rect, crown: &Crown, lit: f32) {
    let &Crown {
        title,
        coin,
        busy,
        waited,
        well,
        ..
    } = crown;
    let shade = |k: f32| {
        let v = (255.0 * k).clamp(0.0, 255.0) as u8;
        Color32::from_rgb(v, v, v)
    };
    let gold = Rect::from_min_max(r.min + vec2(9.0, 5.0), r.max - vec2(9.0, 5.0));
    for grow in [7.0, 4.0, 2.0] {
        p.rect_filled(gold.expand(grow), grow, Color32::from_black_alpha(80));
    }
    let uv = Rect::from_min_size(
        pos2(0.06, 0.1),
        vec2(gold.width() / 512.0 * 0.92, gold.height() / 160.0 * 1.6),
    );
    blit(p, &art.leaf, gold, uv, shade(lit));
    let dark = Color32::from_rgba_premultiplied(18, 9, 0, 175);
    let ends = gold.width() * 0.26;
    fade(
        p,
        gold.with_max_x(gold.left() + ends),
        dark,
        Color32::TRANSPARENT,
    );
    fade(
        p,
        gold.with_min_x(gold.right() - ends),
        Color32::TRANSPARENT,
        dark,
    );
    let rim = Color32::from_rgba_premultiplied(26, 13, 0, 130);
    grade(
        p,
        gold.with_max_y(gold.top() + 9.0),
        rim,
        Color32::TRANSPARENT,
    );
    grade(
        p,
        gold.with_min_y(gold.bottom() - 11.0),
        Color32::TRANSPARENT,
        rim,
    );
    let heart = additive(accent_gold(), 0.20 * lit);
    let mid = Rect::from_center_size(gold.center(), vec2(gold.width() * 0.56, gold.height()));
    fade(
        p,
        mid.with_max_x(mid.center().x),
        Color32::TRANSPARENT,
        heart,
    );
    fade(
        p,
        mid.with_min_x(mid.center().x),
        heart,
        Color32::TRANSPARENT,
    );
    if well {
        dark_well(p, gold);
    }
    if busy {
        let t = p.ctx().input(|i| i.time) as f32;
        let at = gold.left() + (t * 0.55).fract() * (gold.width() + 120.0) - 60.0;
        let beam = additive(accent_gold(), 0.34);
        let clip = p.with_clip_rect(gold);
        let b = Rect::from_center_size(pos2(at, gold.center().y), vec2(120.0, gold.height()));
        fade(&clip, b.with_max_x(at), Color32::TRANSPARENT, beam);
        fade(&clip, b.with_min_x(at), beam, Color32::TRANSPARENT);
    }

    let w = 74.0;
    let metal = shade(0.3 + 0.7 * lit);
    let left = Rect::from_min_size(r.min - vec2(9.0, 0.0), vec2(w, r.height()));
    let right = Rect::from_min_size(pos2(r.right() + 9.0 - w, r.top()), vec2(w, r.height()));
    let column = Rect::from_min_max(pos2(0.985, 0.0), pos2(0.995, 1.0));
    let rail = Rect::from_x_y_ranges(left.right()..=right.left(), r.y_range());
    blit(p, &art.bracket, rail, column, metal);
    blit(p, &art.bracket, left, FULL, metal);
    blit(p, &art.bracket, right, mirrored(FULL), metal);

    if well {
        lit_title(p, gold, title, coin, r.width() - 72.0, lit);
    } else {
        engraved_title(p, gold, title, r.width() - 96.0, lit);
    }
    if let Some(waited) = waited {
        p.text(
            pos2(r.right() + 44.0, r.bottom() - 3.0),
            Align2::RIGHT_BOTTOM,
            format!("{:.1} s", waited.as_secs_f32()),
            plain(14.0),
            mix(accent_gold(), CREAM, 0.35),
        );
    }
}

const COIN: f32 = 50.0;

fn dark_well(p: &Painter, gold: Rect) {
    let well = gold.shrink2(vec2(20.0, 3.0));
    let ink = Color32::from_rgb(10, 7, 4);
    let core = well.shrink2(vec2(34.0, 0.0));
    p.rect_filled(core, 0.0, ink);
    fade(p, well.with_max_x(core.left()), Color32::TRANSPARENT, ink);
    fade(p, well.with_min_x(core.right()), ink, Color32::TRANSPARENT);
}

fn lit_title(
    p: &Painter,
    gold: Rect,
    title: &str,
    coin: Option<egui::TextureId>,
    room: f32,
    lit: f32,
) {
    let (figure, unit) = match title.split_once(' ') {
        Some((n, u)) if n.starts_with(|c: char| c.is_ascii_digit()) => (n, u),
        _ => ("", title),
    };
    let layout = |k: f32| {
        if figure.is_empty() {
            let color = mix(accent_gold(), CREAM, 0.35 + 0.4 * lit);
            return vec![galley(p, unit, trajan(33.0 * k), color)];
        }
        let bright = Color32::from_rgb(255, 250, 232);
        let gold = mix(accent_gold(), CREAM, 0.25);
        vec![
            galley(p, figure, trajan(46.0 * k), bright),
            galley(p, &unit.to_uppercase(), trajan(46.0 * k), gold),
        ]
    };
    let gap = 15.0;
    let coin_w = if coin.is_some() { COIN + 8.0 } else { 0.0 };
    let room = room - coin_w;
    let width = |parts: &[Arc<Galley>]| {
        let ink: f32 = parts.iter().map(|g| g.mesh_bounds.width()).sum();
        ink + gap * (parts.len() - 1) as f32
    };
    let mut parts = layout(1.0);
    if width(&parts) > room {
        parts = layout((room / width(&parts)).max(0.35));
    }
    let total = width(&parts) + coin_w;
    let c = gold.center();
    let halo = Rect::from_center_size(c, vec2(total + 60.0, gold.height() - 8.0));
    let heat = additive(accent_gold(), 0.22 * lit);
    fade(p, halo.with_max_x(c.x), Color32::TRANSPARENT, heat);
    fade(p, halo.with_min_x(c.x), heat, Color32::TRANSPARENT);

    let top = c.y - parts[parts.len() - 1].mesh_bounds.center().y;
    let mut x = c.x - total * 0.5 + coin_w;
    if let Some(tex) = coin {
        orb(p, pos2(c.x - (total - COIN) * 0.5, c.y), COIN, tex);
    }
    for g in parts {
        let ink = g.mesh_bounds;
        let at = pos2(x - ink.left(), top).round();
        x += ink.width() + gap;
        let mut shadow = TextShape::new(at + vec2(0.0, 2.0), Arc::clone(&g), Color32::BLACK);
        shadow.override_text_color = Some(Color32::BLACK);
        p.add(shadow);
        p.add(TextShape::new(at, g, Color32::WHITE));
    }
}

fn engraved_title(p: &Painter, gold: Rect, title: &str, room: f32, lit: f32) {
    let mut size = 33.0;
    let mut g = galley(p, title, trajan(size), Color32::BLACK);
    if g.size().x > room {
        size = (size * room / g.size().x).max(17.0);
        g = galley(p, title, trajan(size), Color32::BLACK);
    }
    let at = Align2::CENTER_CENTER.anchor_size(gold.center() + vec2(0.0, size * 0.045), g.size());
    let mut lip = TextShape::new(at.min + vec2(0.0, 1.0), Arc::clone(&g), Color32::BLACK);
    lip.override_text_color = Some(additive(mix(accent_gold(), CREAM, 0.6), 0.34 * lit));
    p.add(lip);
    let mut ink = TextShape::new(at.min, g, Color32::BLACK);
    ink.override_text_color = Some(Color32::from_rgb(9, 3, 0));
    p.add(ink);
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Disc {
    Close,
    Gear,
    Palette,
}

pub(super) fn disc(ui: &mut Ui, center: Pos2, kind: Disc, help: &str) -> bool {
    let art = Art::get(ui.ctx());
    let r = Rect::from_center_size(center, Vec2::splat(30.0));
    let resp = ui
        .interact(r, ui.scope_id().with(("disc", kind as u8)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    let k = if resp.hovered() { 255 } else { 205 };
    let tint = Color32::from_rgb(k, k, k);
    p.circle_filled(
        center + vec2(0.0, 1.5),
        15.0,
        Color32::from_black_alpha(130),
    );
    blit(
        p,
        if kind == Disc::Close {
            &art.enamel
        } else {
            &art.jet
        },
        r,
        FULL,
        tint,
    );
    blit(p, &art.ring, r, FULL, tint);
    let ink = if resp.hovered() {
        CREAM
    } else {
        mix(BONE, TAN, 0.4)
    };
    if kind == Disc::Close {
        for s in [1.0, -1.0] {
            let d = vec2(4.6, 4.6 * s);
            p.line_segment(
                [center - d, center + d],
                Stroke::new(4.0_f32, Color32::from_black_alpha(170)),
            );
            p.line_segment([center - d, center + d], Stroke::new(2.0_f32, ink));
            for e in [-1.0, 1.0] {
                p.circle_filled(center + d * e, 1.5, ink);
            }
        }
    } else {
        write(
            p,
            center,
            Align2::CENTER_CENTER,
            if kind == Disc::Gear {
                egui_phosphor::fill::GEAR_SIX
            } else {
                egui_phosphor::fill::PALETTE
            },
            plain(16.0),
            ink,
        );
    }
    tip(&resp, help);
    resp.clicked()
}

#[derive(Clone, Copy)]
pub(super) enum Metal {
    Leaf(Color32),
    Lattice(Color32),
    Plain(Color32),
}

pub(super) fn nameplate(p: &Painter, r: Rect, metal: Metal) {
    let art = Art::get(p.ctx());
    let (tex, tint, trim) = match metal {
        Metal::Leaf(c) => (&art.plate_leaf, c, 0.5),
        Metal::Lattice(c) => (&art.plate_lattice, c, 0.5),
        Metal::Plain(c) => (&art.plate_plain, c, 0.4),
    };
    let mid = r.center().y;
    let earth = mix(tint, Color32::from_rgb(0xa8, 0x8e, 0x70), 0.5);
    grade(p, r.with_max_y(mid), dim(earth, 0.09), dim(earth, 0.18));
    grade(p, r.with_min_y(mid), dim(earth, 0.075), dim(earth, 0.03));
    let w = 66.0 * r.height() / 50.0;
    let cell = 48.0 * r.height() / 50.0;
    let field = r.shrink2(vec2(w * 0.45, 0.0));
    let n = (field.width() / cell).ceil() as i32 | 1;
    for i in 0..n {
        let x = r.center().x + (i as f32 - n as f32 * 0.5) * cell;
        let away = ((x + cell * 0.5 - r.center().x).abs() / (field.width() * 0.5)).min(1.0);
        let c = dim(earth, 0.15 * (1.0 - away.powi(4)));
        blit(
            p,
            &art.plate_mid,
            Rect::from_min_size(pos2(x, r.top()), vec2(cell, r.height() * 0.5)),
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 0.5)),
            Color32::from_rgba_premultiplied(c.r(), c.g(), c.b(), 0),
        );
    }
    let column = Rect::from_min_max(pos2(0.985, 0.0), pos2(0.995, 1.0));
    let rail = Rect::from_x_y_ranges(r.left() + w..=r.right() - w, r.y_range());
    blit(p, tex, rail, column, tint);
    blit(
        p,
        tex,
        Rect::from_min_size(r.min, vec2(w, r.height())),
        FULL,
        tint,
    );
    blit(
        p,
        tex,
        Rect::from_min_size(pos2(r.right() - w, r.top()), vec2(w, r.height())),
        mirrored(FULL),
        tint,
    );
    p.rect_stroke(
        r.shrink(0.5),
        0.0,
        Stroke::new(1.0_f32, dim(tint, trim)),
        egui::StrokeKind::Middle,
    );
}

pub(super) fn bar(ui: &mut Ui, title: &str, note: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 29.0), Sense::hover());
    let p = ui.painter();
    bar_at(p, r);
    write(
        p,
        pos2(r.left() + 10.0, r.center().y - 0.5),
        Align2::LEFT_CENTER,
        title,
        caps(17.0),
        CREAM,
    );
    write(
        p,
        pos2(r.right() - 10.0, r.center().y - 0.5),
        Align2::RIGHT_CENTER,
        note,
        plain(13.5),
        TAN,
    );
    resp
}

pub(super) fn market_bar(ui: &mut Ui, title: &str, note: &str, league: &str) {
    let resp = bar(ui, title, note);
    let side = galley(ui.painter(), note, plain(13.5), TAN).size().x;
    league_name(ui, &resp, title, side, league);
}

fn league_name(ui: &Ui, bar: &Response, title: &str, side: f32, league: &str) {
    let (p, r) = (ui.painter(), bar.rect);
    let title = galley(p, title, caps(17.0), CREAM).size().x;
    let sides = title.max(side) + 22.0;
    if galley(p, league, plain(13.5), ASH).size().x > r.width() - 2.0 * sides {
        return;
    }
    let at = r.center() - vec2(0.0, 0.5);
    let name = write(p, at, Align2::CENTER_CENTER, league, plain(13.5), ASH);
    let name = ui.interact(name, bar.id.with("league"), Sense::hover());
    tip(&name, "Change the league in Settings");
}

pub(super) fn paged_bar(ui: &mut Ui, title: &str, pager: &Pager, league: &str) -> Option<usize> {
    const ARROW: f32 = 26.0;
    let resp = bar(ui, title, "");
    let r = resp.rect;
    let mid = r.center().y - 0.5;
    let words = galley(ui.painter(), &pager.widest(), plain(13.5), TAN);
    let words = words.size().x + 8.0;
    let arrow = |x: f32| Rect::from_center_size(pos2(x, mid), vec2(ARROW, 24.0));
    let next = arrow(r.right() - 3.0 - ARROW * 0.5);
    let back = arrow(next.left() - words - ARROW * 0.5);
    let at = pos2(f32::midpoint(back.right(), next.left()), mid);
    let range = pager.range();
    write(
        ui.painter(),
        at,
        Align2::CENTER_CENTER,
        &range,
        plain(13.5),
        TAN,
    );
    let mut asked = None;
    for (r, icon, to, help) in [
        (back, ph::CARET_LEFT, pager.back(), "Previous page"),
        (next, ph::CARET_RIGHT, pager.next(), &pager.next_help()),
    ] {
        let b = IconButton {
            icon,
            glow: Glow::Amber,
            enabled: to.is_some(),
            quiet: to.is_none(),
            help,
        };
        if icon_button(ui, r, resp.id.with(icon), &b).clicked() {
            asked = to;
        }
    }
    league_name(ui, &resp, title, r.right() - back.left(), league);
    asked
}

pub(super) fn bar_at(p: &Painter, r: Rect) {
    let art = Art::get(p.ctx());
    let body = Rect::from_min_max(r.min + vec2(0.0, 1.0), r.max - vec2(0.0, 2.0));
    tile(
        p,
        &art.damask,
        body,
        vec2(256.0, body.height()),
        Color32::WHITE,
    );
    let edge = brass();
    rule(p, r.x_range(), r.top(), dim(edge, 0.9));
    rule(p, r.x_range(), r.bottom() - 2.0, Color32::from_rgb(6, 3, 0));
    rule(p, r.x_range(), r.bottom() - 1.0, dim(edge, 0.7));
}

pub(super) fn strip(p: &Painter, r: Rect, hot: bool) {
    let art = Art::get(p.ctx());
    let base = strip_fill();
    let lift = if hot { mix(base, CREAM, 0.08) } else { base };
    p.rect_filled(r, 0.0, dim(lift, 0.88));
    p.rect_filled(r.with_max_y(r.center().y), 0.0, lift);
    let weave = overlay_fill();
    let weave = f32::from(weave.r().max(weave.g()).max(weave.b()));
    let grain = dim(Color32::from_rgb(190, 180, 165), 18.0 / weave.max(18.0));
    let grain = Color32::from_rgba_premultiplied(grain.r(), grain.g(), grain.b(), 0);
    let shift = (r.top() * 0.37).fract();
    let mut x = r.left();
    while x < r.right() {
        let w = 256.0_f32.min(r.right() - x);
        let uv = Rect::from_min_size(pos2(0.0, shift * 0.8), vec2(w / 256.0, r.height() / 256.0));
        blit(
            p,
            &art.cloth,
            Rect::from_min_size(pos2(x, r.top()), vec2(w, r.height())),
            uv,
            grain,
        );
        x += w;
    }
    fade(
        p,
        r.with_min_x(r.left() + r.width() * 0.45),
        Color32::TRANSPARENT,
        Color32::from_black_alpha(95),
    );
    rule(p, r.x_range(), r.top(), mix(lift, CREAM, 0.05));
    rule(p, r.x_range(), r.bottom() - 1.0, dim(lift, 0.3));
    let edge = r.with_max_x(r.left() + 1.0);
    p.rect_filled(edge, 0.0, mix(lift, CREAM, 0.17));
}

pub(super) fn lead(p: &Painter, at: Pos2, icon: (&str, Color32), words: (&str, Color32)) -> Rect {
    let middle = at + vec2(16.0, 0.0);
    write(
        p,
        middle,
        Align2::CENTER_CENTER,
        icon.0,
        plain(14.0),
        icon.1,
    );
    let start = at + vec2(32.0, 0.0);
    write(p, start, Align2::LEFT_CENTER, words.0, caps(15.0), words.1)
}

pub(super) fn well_at(p: &Painter, r: Rect, hot: bool) {
    let edge = brass();
    p.rect_filled(r, 0.0, Color32::from_rgb(0x12, 0x0e, 0x09));
    p.rect_filled(r.shrink(1.0), 0.0, header_bg());
    let line = if hot {
        mix(edge, CREAM, 0.4)
    } else {
        dim(edge, 0.86)
    };
    p.rect_stroke(
        r.shrink(1.0),
        0.0,
        Stroke::new(1.0_f32, line),
        egui::StrokeKind::Middle,
    );
    grade(
        p,
        Rect::from_min_max(r.min + vec2(2.0, 2.0), pos2(r.right() - 2.0, r.top() + 5.0)),
        Color32::from_black_alpha(140),
        Color32::TRANSPARENT,
    );
}

// Unlike `Ui::put`, leaves the parent's cursor where it was.
pub(super) fn place<R>(ui: &mut Ui, r: Rect, salt: Id, add: impl FnOnce(&mut Ui) -> R) -> R {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(salt));
    add(&mut child)
}

// Its bar shows without the pointer over it, so what is below is not missed.
pub(super) fn scrolled<R>(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    most: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let usual = ui.spacing().scroll;
    ui.spacing_mut().scroll.dormant_handle_opacity = 0.6;
    let shown = egui::ScrollArea::vertical()
        .id_salt(salt)
        .scroll_source(dropdown::NO_DRAG)
        .max_height(most)
        .min_scrolled_height(most)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().scroll = usual;
            add(ui)
        });
    ui.spacing_mut().scroll = usual;
    shown.inner
}

pub(super) struct Entry<'a> {
    pub id: Id,
    pub hint: &'a str,
    pub center: bool,
    pub password: bool,
    pub live: bool,
}

pub(super) fn entry(ui: &mut Ui, r: Rect, text: &mut String, e: &Entry) -> Response {
    let focused = ui.memory(|m| m.has_focus(e.id));
    let hot = focused || ui.rect_contains_pointer(r);
    well_at(ui.painter(), r, hot);
    let font = plain(14.5);
    let color = if e.live { VALUE } else { SOOT };
    let hint = field::hint(e.hint, caps(13.0), SOOT);
    let inner = r.shrink2(vec2(2.0, 0.0));
    let edit = egui::TextEdit::singleline(text)
        .id(e.id)
        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(5, 0)))
        .font(font)
        .text_color(color)
        .hint_text(hint)
        .password(e.password)
        .min_size(inner.size())
        .desired_width(inner.width() - 10.0)
        .align(if e.center {
            Align2::CENTER_CENTER
        } else {
            Align2::LEFT_CENTER
        });
    place(ui, inner, e.id, |ui| ui.add(edit))
}

pub(super) fn tick(ui: &mut Ui, r: Rect, id: Id, on: &mut bool) -> Response {
    let mut resp = ui
        .interact(r.expand2(vec2(5.0, 5.0)), id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let p = ui.painter();
    let edge = brass();
    let line = if resp.hovered() {
        mix(edge, CREAM, 0.5)
    } else {
        mix(edge, CREAM, 0.1)
    };
    p.rect_filled(r, 0.0, Color32::BLACK);
    p.rect_stroke(
        r.shrink(0.5),
        0.0,
        Stroke::new(1.0_f32, line),
        egui::StrokeKind::Middle,
    );
    p.rect_filled(r.shrink(2.0), 0.0, dim(edge, 0.24));
    if *on {
        let at = |x: f32, y: f32| r.min + vec2(x * r.width(), y * r.height());
        let mark = vec![at(0.24, 0.52), at(0.44, 0.76), at(0.82, 0.20)];
        let glow = additive(accent_gold(), 0.24);
        p.add(Shape::line(mark.clone(), Stroke::new(6.0_f32, glow)));
        p.add(Shape::line(
            mark.clone(),
            Stroke::new(3.4_f32, Color32::from_black_alpha(150)),
        ));
        p.add(Shape::line(
            mark,
            Stroke::new(2.1_f32, mix(BONE, accent_gold(), 0.25)),
        ));
    }
    resp
}

pub(super) fn ring(ui: &mut Ui, on: &mut bool) -> Response {
    let (r, mut resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let p = ui.painter();
    let edge = mix(brass(), CREAM, if resp.hovered() { 0.75 } else { 0.42 });
    p.circle_filled(r.center(), 9.0, Color32::BLACK);
    p.circle_stroke(r.center(), 8.4, Stroke::new(1.4_f32, edge));
    if *on {
        p.circle_filled(r.center(), 7.0, additive(accent_gold(), 0.16));
        p.circle_filled(r.center(), 4.6, dim(accent_gold(), 0.72));
        p.circle_filled(
            r.center() - vec2(1.0, 1.3),
            2.2,
            mix(accent_gold(), CREAM, 0.5),
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn slider(
    ui: &mut Ui,
    width: f32,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
) -> Response {
    let (r, mut resp) = ui.allocate_exact_size(vec2(width, 22.0), Sense::click_and_drag());
    let (lo, hi) = (*range.start(), *range.end());
    let track = Rect::from_center_size(r.center(), vec2(r.width() - 12.0, 11.0));
    if let Some(at) = resp.interact_pointer_pos() {
        let t = ((at.x - track.left()) / track.width()).clamp(0.0, 1.0);
        let next = (lo + t * (hi - lo)).round();
        if (next - *value).abs() > f32::EPSILON {
            *value = next;
            resp.mark_changed();
        }
    }
    let t = ((*value - lo) / (hi - lo)).clamp(0.0, 1.0);
    let x = track.left() + t * track.width();
    let p = ui.painter();
    let edge = brass();
    p.rect_filled(track, 5.5, Color32::BLACK);
    let full = Rect::from_min_max(track.min + vec2(2.0, 2.0), pos2(x, track.bottom() - 2.0));
    if full.width() > 1.0 {
        let gold = accent_gold();
        p.rect_filled(full, 3.5, dim(gold, 0.36));
        p.rect_filled(full.with_max_y(full.center().y), 3.0, dim(gold, 0.50));
    }
    p.rect_stroke(
        track.shrink(0.5),
        5.5,
        Stroke::new(1.0_f32, mix(edge, CREAM, 0.12)),
        egui::StrokeKind::Middle,
    );
    let c = pos2(x, track.center().y);
    let (w, h) = if resp.hovered() || resp.dragged() {
        (8.0, 10.0)
    } else {
        (7.0, 9.0)
    };
    let (n, e, s, o) = (
        c - vec2(0.0, h),
        c + vec2(w, 0.0),
        c + vec2(0.0, h),
        c - vec2(w, 0.0),
    );
    let gold = accent_gold();
    poly(
        p,
        &[
            n - vec2(0.0, 2.0),
            e + vec2(2.0, 0.0),
            s + vec2(0.0, 2.0),
            o - vec2(2.0, 0.0),
        ],
        Color32::from_black_alpha(220),
    );
    poly(p, &[n, c, o], mix(gold, CREAM, 0.45));
    poly(p, &[n, e, c], dim(gold, 0.82));
    poly(p, &[o, c, s], dim(gold, 0.60));
    poly(p, &[c, e, s], dim(gold, 0.36));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn triangle_down(p: &Painter, c: Pos2, color: Color32) {
    poly(
        p,
        &[
            c + vec2(-5.0, -2.5),
            c + vec2(5.0, -2.5),
            c + vec2(0.0, 3.5),
        ],
        color,
    );
}

pub(super) struct Choice<'a, T> {
    pub value: T,
    pub label: &'a str,
    pub help: &'a str,
}

pub(super) fn dropdown<T: PartialEq + Clone>(
    ui: &mut Ui,
    r: Rect,
    id: Id,
    current: &T,
    shown: &str,
    choices: &[Choice<T>],
) -> Option<T> {
    let resp = ui
        .interact(r, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let popup = id.with("list");
    let open = egui::Popup::is_id_open(ui.ctx(), popup);
    let p = ui.painter();
    well_at(p, r, resp.hovered() || open);
    let arrow = mix(
        brass(),
        CREAM,
        if resp.hovered() || open { 0.55 } else { 0.3 },
    );
    triangle_down(p, pos2(r.right() - 13.0, r.center().y), arrow);
    let g = elided(p, shown, plain(14.5), VALUE, r.width() - 34.0);
    put_galley(
        p,
        pos2(r.left() + 9.0, r.center().y),
        Align2::LEFT_CENTER,
        g,
    );
    if resp.clicked() {
        egui::Popup::toggle_id(ui.ctx(), popup);
    }
    if !open {
        let chosen = choices.iter().find(|c| c.value == *current);
        tip(&resp, chosen.map_or("", |c| c.help));
    }
    let mut picked = None;
    dropdown::below(ui, popup, &resp, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let widest = choices
            .iter()
            .map(|c| galley(ui.painter(), c.label, plain(14.5), CREAM).size().x + 16.0)
            .fold(ui.available_width(), f32::max)
            .min(surface(ui.ctx()).right() - 12.0 - r.left());
        for c in choices {
            let (row, hit) = ui.allocate_exact_size(vec2(widest, 25.0), Sense::click());
            let p = ui.painter();
            if hit.hovered() {
                p.rect_filled(row, 0.0, dim(brass(), 0.62));
            }
            let color = if hit.hovered() || c.value == *current {
                CREAM
            } else {
                ASH
            };
            let g = elided(p, c.label, plain(14.5), color, row.width() - 14.0);
            put_galley(
                p,
                pos2(row.left() + 8.0, row.center().y),
                Align2::LEFT_CENTER,
                g,
            );
            tip_beside(&hit, c.help);
            if hit.clicked() {
                picked = Some(c.value.clone());
            }
        }
    });
    picked.filter(|v| v != current)
}

const TAB_STEPS: usize = 14;

fn tab_inset(t: f32) -> f32 {
    let shoulder = (1.0 - t / 0.16).max(0.0);
    13.0 * (1.0 - t.powi(3)) + 4.0 * shoulder * shoulder
}

pub(super) fn tabs<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, String)],
) -> bool {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 33.0), Sense::hover());
    let p = ui.painter().clone();
    let art = Art::get(ui.ctx());
    let font = caps(13.5);
    let widths: Vec<f32> = items
        .iter()
        .map(|(_, label)| {
            galley(&p, &label.to_uppercase(), font.clone(), CREAM)
                .size()
                .x
                + 42.0
        })
        .collect();
    let lap = 9.0;
    let total = widths.iter().sum::<f32>() - lap * (items.len().saturating_sub(1)) as f32;
    let edge = brass();
    let floor = row.bottom() - 2.0;
    let mut x = row.center().x - total * 0.5;
    let mut changed = false;
    let mut placed = Vec::new();
    for ((value, label), w) in items.iter().zip(&widths) {
        let r = Rect::from_min_max(pos2(x, row.top() + 3.0), pos2(x + w, floor));
        x += w - lap;
        let resp = ui
            .interact(
                r.shrink2(vec2(lap * 0.5, 0.0)),
                ui.scope_id().with(("tab", label)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.clicked() && *value != *current {
            *current = *value;
            changed = true;
        }
        placed.push((*value, label, r, resp.hovered()));
    }
    let draw = |r: Rect, label: &str, on: bool, hot: bool| {
        let (top, low) = if on {
            (
                Color32::from_rgb(0x34, 0x30, 0x2d),
                Color32::from_rgb(0x1f, 0x1c, 0x1a),
            )
        } else if hot {
            (
                Color32::from_rgb(0x26, 0x24, 0x21),
                Color32::from_rgb(0x19, 0x17, 0x16),
            )
        } else {
            (
                Color32::from_rgb(0x1d, 0x1b, 0x19),
                Color32::from_rgb(0x12, 0x11, 0x10),
            )
        };
        let mut body = Mesh::default();
        let mut grain = Mesh::with_texture(art.cloth.id());
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for i in 0..=TAB_STEPS {
            let t = i as f32 / TAB_STEPS as f32;
            let y = r.top() + t * r.height();
            let (a, b) = (
                pos2(r.left() + tab_inset(t), y),
                pos2(r.right() - tab_inset(t), y),
            );
            left.push(a);
            right.push(b);
            for pos in [a, b] {
                body.vertices.push(Vertex {
                    pos,
                    uv: WHITE_UV,
                    color: mix(top, low, t),
                });
                grain.vertices.push(Vertex {
                    pos,
                    uv: ((pos - r.min) / 256.0).to_pos2(),
                    color: Color32::from_rgba_premultiplied(210, 205, 200, 0),
                });
            }
            if i > 0 {
                let k = 2 * i as u32;
                for m in [&mut body, &mut grain] {
                    m.indices
                        .extend_from_slice(&[k - 2, k - 1, k, k - 1, k, k + 1]);
                }
            }
        }
        p.add(body);
        p.add(grain);
        let rim = if on {
            mix(low, CREAM, 0.30)
        } else {
            mix(low, CREAM, 0.13)
        };
        let mut outline: Vec<Pos2> = left.into_iter().rev().collect();
        outline.extend(right);
        p.add(Shape::line(outline, Stroke::new(1.0_f32, rim)));
        let ink = if on {
            Color32::from_rgb(0xd6, 0xd2, 0xc6)
        } else if hot {
            TAN
        } else {
            Color32::from_rgb(0x8a, 0x87, 0x80)
        };
        write(
            &p,
            r.center() + vec2(0.0, 0.5),
            Align2::CENTER_CENTER,
            &label.to_uppercase(),
            font.clone(),
            ink,
        );
    };
    for (value, label, r, hot) in &placed {
        if *value != *current {
            draw(*r, label, false, *hot);
        }
    }
    rule(&p, row.x_range(), floor, dim(edge, 0.9));
    rule(&p, row.x_range(), floor + 1.0, Color32::BLACK);
    if let Some((_, label, r, _)) = placed.iter().find(|t| t.0 == *current) {
        draw(r.with_max_y(floor + 2.0), label, true, false);
    }
    changed
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Glow {
    Amber,
    Green,
    Red,
}

impl Glow {
    fn colors(self) -> (Color32, Color32) {
        match self {
            Glow::Amber => {
                let g = accent_gold();
                (dim(g, 0.31), dim(g, 0.47))
            }
            Glow::Green => (
                Color32::from_rgb(0x1e, 0x40, 0x16),
                Color32::from_rgb(0x3e, 0x72, 0x28),
            ),
            Glow::Red => (
                Color32::from_rgb(0x52, 0x14, 0x0c),
                Color32::from_rgb(0x8e, 0x2c, 0x18),
            ),
        }
    }
}

fn button_body(p: &Painter, r: Rect, glow: Glow, hot: bool, down: bool) {
    let (low, line) = glow.colors();
    let k = if down {
        0.6
    } else if hot {
        1.35
    } else {
        1.0
    };
    let boost = |c: Color32| {
        let ch = |v: u8| (f32::from(v) * k).min(255.0) as u8;
        Color32::from_rgb(ch(c.r()), ch(c.g()), ch(c.b()))
    };
    let split = r.top() + r.height() * 0.42;
    p.rect_filled(r, 0.0, Color32::from_rgb(0x0c, 0x0c, 0x0a));
    grade(
        p,
        Rect::from_min_max(r.min, pos2(r.right(), r.top() + r.height() * 0.17)),
        boost(dim(low, 0.36)),
        boost(dim(low, 0.72)),
    );
    grade(
        p,
        r.with_min_y(split),
        Color32::from_rgb(0x13, 0x12, 0x0f),
        boost(low),
    );
    rule(p, r.x_range(), r.bottom() - 3.0, boost(line));
}

pub(super) fn button_at(ui: &mut Ui, r: Rect, id: Id, label: &str, glow: Glow) -> Response {
    let resp = ui
        .interact(r, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let art = Art::get(ui.ctx());
    let p = ui.painter();
    let (hot, down) = (resp.hovered(), resp.is_pointer_button_down_on());
    p.rect_filled(r, 2.0, Color32::BLACK);
    button_body(p, r.shrink2(vec2(4.0, 3.0)), glow, hot, down);
    let w = 26.0 * r.height() / 40.0;
    let tint = if hot {
        Color32::WHITE
    } else {
        Color32::from_gray(200)
    };
    let column = Rect::from_min_max(pos2(0.96, 0.0), pos2(0.985, 1.0));
    blit(
        p,
        &art.cap,
        Rect::from_x_y_ranges(r.left() + w..=r.right() - w, r.y_range()),
        column,
        tint,
    );
    blit(p, &art.cap, r.with_max_x(r.left() + w), FULL, tint);
    blit(
        p,
        &art.cap,
        r.with_min_x(r.right() - w),
        mirrored(FULL),
        tint,
    );
    let ink = if hot { CREAM } else { mix(TAN, CREAM, 0.35) };
    let size = (r.height() * 0.46).min(16.5);
    write(
        p,
        r.center() + vec2(0.0, if down { 1.5 } else { 0.5 }),
        Align2::CENTER_CENTER,
        label,
        trajan(size),
        ink,
    );
    resp
}

pub(super) fn button(ui: &mut Ui, label: &str, min_width: f32) -> Response {
    let w = galley(ui.painter(), label, trajan(15.0), CREAM).size().x + 44.0;
    let (id, r) = ui.allocate_space(vec2(w.max(min_width), 33.0));
    button_at(ui, r, id, label, Glow::Amber)
}

fn pinched(r: Rect) -> Vec<Pos2> {
    let (l, t, b, o) = (r.left(), r.top(), r.bottom(), r.right());
    let (cy, n) = (r.center().y, r.height() * 0.09);
    let k = r.height() * 0.2;
    vec![
        pos2(l + 2.0, t),
        pos2(o - 2.0, t),
        pos2(o, t + 2.0),
        pos2(o, cy - k),
        pos2(o - n, cy),
        pos2(o, cy + k),
        pos2(o, b - 2.0),
        pos2(o - 2.0, b),
        pos2(l + 2.0, b),
        pos2(l, b - 2.0),
        pos2(l, cy + k),
        pos2(l + n, cy),
        pos2(l, cy - k),
        pos2(l, t + 2.0),
    ]
}

#[derive(Clone, Copy)]
pub(super) struct IconButton<'a> {
    pub icon: &'a str,
    pub glow: Glow,
    pub enabled: bool,
    pub quiet: bool,
    pub help: &'a str,
}

pub(super) fn icon_button(ui: &mut Ui, r: Rect, id: Id, b: &IconButton) -> Response {
    let sense = if b.enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let mut resp = ui.interact(r, id, sense);
    if b.enabled {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    let hot = b.enabled && resp.hovered();
    let down = resp.is_pointer_button_down_on();
    let p = ui.painter();
    if !b.quiet || hot {
        p.rect_filled(r, 2.0, Color32::BLACK);
        button_body(p, r.shrink(2.0), b.glow, hot, down);
        let line = mix(brass(), CREAM, if hot { 0.55 } else { 0.3 });
        p.add(Shape::closed_line(
            pinched(r.shrink(1.0)),
            Stroke::new(1.2_f32, line),
        ));
    }
    let ink = if !b.enabled {
        dim(SOOT, 0.55)
    } else if hot {
        CREAM
    } else if b.quiet {
        dim(BONE, 0.56)
    } else {
        BONE
    };
    write(
        p,
        r.center() + vec2(0.0, if down { 1.0 } else { 0.0 }),
        Align2::CENTER_CENTER,
        b.icon,
        plain(r.height() * 0.6),
        ink,
    );
    tip(&resp, b.help);
    resp
}

pub(super) fn hairline(ui: &mut Ui, color: Color32, width: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 11.0), Sense::hover());
    let c = r.center();
    let p = ui.painter();
    let half = width * 0.5;
    let y = egui::Rangef::new(c.y - 0.5, c.y + 0.5);
    fade(
        p,
        Rect::from_x_y_ranges(c.x - half..=c.x, y),
        Color32::TRANSPARENT,
        color,
    );
    fade(
        p,
        Rect::from_x_y_ranges(c.x..=c.x + half, y),
        color,
        Color32::TRANSPARENT,
    );
}

pub(super) fn centered(ui: &mut Ui, parts: &[(&str, FontId, Color32)], gap: f32) -> Response {
    centered_past(ui, 0.0, parts, gap)
}

pub(super) fn centered_past(
    ui: &mut Ui,
    left: f32,
    parts: &[(&str, FontId, Color32)],
    gap: f32,
) -> Response {
    let w = ui.available_width();
    let g = runs(ui.painter(), parts, w - left);
    let (r, resp) = ui.allocate_exact_size(vec2(w, g.size().y + gap), Sense::hover());
    let r = r.with_min_x(r.left() + left);
    let cut = g.elided;
    put_galley(ui.painter(), r.center(), Align2::CENTER_CENTER, g);
    if cut {
        let full: String = parts.iter().map(|(t, ..)| *t).collect();
        tip(&resp, &full);
    }
    resp
}

pub(super) fn prose(ui: &mut Ui, text: &str, color: Color32, size: f32, align: egui::Align) {
    let w = ui.available_width();
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), plain(size), color, w);
    job.halign = align;
    let g = ui.painter().layout_job(job);
    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y + 2.0), Sense::hover());
    let x = if align == egui::Align::Center {
        r.center().x
    } else {
        r.left()
    };
    let mut shade = TextShape::new(pos2(x, r.top() + 1.0), Arc::clone(&g), Color32::BLACK);
    shade.override_text_color = Some(Color32::BLACK);
    ui.painter().add(shade);
    ui.painter().galley(pos2(x, r.top()), g, color);
}

const TIP_WIDTH: f32 = 330.0;

pub(super) fn tip(resp: &Response, text: &str) {
    tip_at(resp, text, false);
}

pub(super) fn tip_beside(resp: &Response, text: &str) {
    tip_at(resp, text, true);
}

fn tip_at(resp: &Response, text: &str, beside: bool) {
    if text.is_empty() {
        return;
    }
    let ctx = &resp.ctx;
    let key = Id::unique("tip");
    let open = ctx.data(|d| d.get_temp::<Id>(key)) == Some(resp.id);
    let behind_menu = resp.layer_id.order < egui::Order::Foreground && open_menus_bottom(ctx) > 0.0;
    if behind_menu || !resp.contains_pointer() || ctx.input(|i| i.pointer.any_down()) {
        if open {
            ctx.data_mut(|d| d.remove::<Id>(key));
        }
        return;
    }
    if !open {
        let delay = ctx.global_style().interaction.tooltip_delay;
        let still = ctx.input(|i| i.pointer.time_since_last_movement());
        if still < delay {
            ctx.request_repaint_after_secs(delay - still);
            return;
        }
        ctx.data_mut(|d| d.insert_temp(key, resp.id));
    }
    let layer = egui::LayerId::new(egui::Order::Tooltip, key);
    let p = ctx.layer_painter(layer);
    let bounds = surface(ctx).shrink(4.0);
    let room = (resp.rect.left() - bounds.left()).max(bounds.right() - resp.rect.right()) - 29.0;
    let width = if beside && room >= 160.0 {
        room.min(TIP_WIDTH)
    } else {
        TIP_WIDTH
    };
    let g = p.layout(text.to_owned(), plain(13.5), VALUE, width);
    let size = g.size() + vec2(20.0, 13.0);
    let below = resp.rect.bottom() + 5.0;
    let above = resp.rect.top() - 5.0 - size.y;
    let y = if below + size.y <= bounds.bottom() || above < bounds.top() {
        below.min(bounds.bottom() - size.y).max(bounds.top())
    } else {
        above
    };
    let x = (resp.rect.center().x - size.x * 0.5)
        .min(bounds.right() - size.x)
        .max(bounds.left());
    let left = resp.rect.left() - 9.0 - size.x;
    let right = resp.rect.right() + 9.0;
    let level = resp
        .rect
        .top()
        .min(bounds.bottom() - size.y)
        .max(bounds.top());
    let at = if beside && left >= bounds.left() {
        pos2(left, level)
    } else if beside && right + size.x <= bounds.right() {
        pos2(right, level)
    } else {
        pos2(x, y)
    };
    let r = Rect::from_min_size(at, size);
    p.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(3, 3, 4, 246));
    p.rect_stroke(
        r.shrink(0.5),
        0.0,
        Stroke::new(1.0_f32, brass()),
        egui::StrokeKind::Middle,
    );
    p.rect_stroke(
        r.shrink(2.5),
        0.0,
        Stroke::new(1.0_f32, dim(brass(), 0.35)),
        egui::StrokeKind::Middle,
    );
    p.galley(r.min + vec2(10.0, 6.0), g, VALUE);
}

const SURFACE: &str = "surface-rect";

pub(crate) fn surface_frame(
    ui: &mut Ui,
    width: f32,
    fill: Color32,
    stroke: Color32,
    render: impl FnOnce(&mut Ui),
) {
    let ctx = ui.ctx().clone();
    let back = ui.painter().add(Shape::Noop);
    egui::Frame::NONE.inner_margin(EDGE).show(ui, |ui| {
        ui.set_width(width - 2.0 * EDGE);
        render(ui);
        let menus = open_menus_bottom(&ctx) + 4.0;
        ui.expand_to_include_y(menus.max(ui.min_rect().bottom()));
    });
    let rect = ui.min_rect();
    ctx.data_mut(|d| d.insert_temp(Id::unique(SURFACE), rect));
    let frame = window(ui.painter(), rect, fill, stroke);
    ui.painter().set(back, Shape::Vec(frame));
}

pub(crate) fn configure_style(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    let mut look = (*ctx.global_style()).clone();
    style(&mut look);
    ctx.set_global_style(look);
}

pub(super) fn surface(ctx: &egui::Context) -> Rect {
    ctx.data(|d| d.get_temp(Id::unique(SURFACE)))
        .unwrap_or_else(|| ctx.content_rect())
}

fn open_menus_bottom(ctx: &egui::Context) -> f32 {
    ctx.memory(|m| {
        m.areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|l| l.order == egui::Order::Foreground)
            .filter_map(|l| m.area_rect(l.id))
            .fold(0.0_f32, |b, r| b.max(r.bottom()))
    })
}

pub(in crate::looks) static TEXT_FACE: &[u8] = include_bytes!("assets/fonts/KingsmerchantText.ttf");
pub(in crate::looks) static CAPS_FACE: &[u8] = include_bytes!("assets/fonts/KingsmerchantCaps.ttf");

pub(super) fn fonts() -> egui::FontDefinitions {
    use egui::FontData;
    let mut fonts = egui::FontDefinitions::default();
    icons::add_font(&mut fonts, egui_phosphor::Variant::Fill, 0.107);
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let faces: [(&str, &'static [u8], FontFamily); 3] = [
        ("km-text", TEXT_FACE, FontFamily::Proportional),
        ("km-caps", CAPS_FACE, FontFamily::Name("caps".into())),
        (
            "km-plate",
            include_bytes!("assets/fonts/KingsmerchantPlate.ttf"),
            FontFamily::Name("plate".into()),
        ),
    ];
    for (name, bytes, family) in faces {
        fonts
            .font_data
            .insert(name.to_owned(), FontData::from_static(bytes).into());
        let mut chain = vec![name.to_owned()];
        chain.extend(fallback.iter().cloned());
        fonts.families.insert(family, chain);
    }
    fonts
}

fn style(style: &mut egui::Style) {
    use egui::TextStyle;
    style.text_styles = [
        (TextStyle::Small, plain(13.0)),
        (TextStyle::Body, plain(14.5)),
        (TextStyle::Button, plain(14.5)),
        (TextStyle::Heading, caps(18.0)),
        (TextStyle::Monospace, FontId::monospace(12.5)),
    ]
    .into();
    style.spacing.item_spacing = vec2(6.0, 0.0);
    style.spacing.button_padding = vec2(8.0, 4.0);
    style.spacing.menu_margin = egui::Margin::same(2);
    style.interaction.selectable_labels = false;
    style.interaction.tooltip_delay = 0.35;
    let v = &mut style.visuals;
    *v = egui::Visuals::dark();
    let line = Stroke::new(1.0_f32, Color32::from_rgb(0x6a, 0x60, 0x4c));
    v.override_text_color = None;
    v.window_corner_radius = 0.0.into();
    v.menu_corner_radius = 0.0.into();
    v.window_fill = Color32::from_rgb(4, 4, 5);
    v.window_stroke = line;
    v.popup_shadow = egui::Shadow::NONE;
    v.window_shadow = egui::Shadow::NONE;
    v.extreme_bg_color = Color32::from_rgb(8, 8, 9);
    v.selection.bg_fill = Color32::from_rgb(0x5a, 0x4a, 0x2a);
    v.selection.stroke = Stroke::new(1.0_f32, CREAM);
    v.text_cursor.stroke = Stroke::new(1.5_f32, CREAM);
    for (w, fg, bg) in [
        (
            &mut v.widgets.noninteractive,
            VALUE,
            Color32::from_rgb(10, 10, 10),
        ),
        (&mut v.widgets.inactive, TAN, Color32::from_rgb(20, 18, 15)),
        (
            &mut v.widgets.hovered,
            CREAM,
            Color32::from_rgb(0x3f, 0x37, 0x2a),
        ),
        (
            &mut v.widgets.active,
            CREAM,
            Color32::from_rgb(0x2c, 0x26, 0x1c),
        ),
        (
            &mut v.widgets.open,
            CREAM,
            Color32::from_rgb(0x2c, 0x26, 0x1c),
        ),
    ] {
        w.corner_radius = 0.0.into();
        w.expansion = 0.0;
        w.fg_stroke = Stroke::new(1.0_f32, fg);
        w.bg_fill = bg;
        w.weak_bg_fill = bg;
        w.bg_stroke = line;
    }
}

pub(super) fn coin(ctx: &egui::Context, id: &str) -> egui::TextureId {
    coins::texture(ctx, id).unwrap_or_else(|| Art::get(ctx).orb(&id.to_lowercase()).id())
}

pub(super) fn orb(p: &Painter, center: Pos2, size: f32, tex: egui::TextureId) {
    let r = Rect::from_center_size(center, Vec2::splat(size));
    p.circle_filled(
        center + vec2(0.0, 1.0),
        size * 0.42,
        Color32::from_black_alpha(140),
    );
    p.image(tex, r, FULL, Color32::WHITE);
}
