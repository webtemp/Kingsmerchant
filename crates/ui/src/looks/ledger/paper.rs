//! The printed-form kit: type, ink marks and form controls, all painted by hand.

use std::f32::consts::TAU;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Galley, Id,
    Layout, Order, Pos2, Rect, Response, Sense, Shape, Stroke, TextEdit, Ui, UiBuilder, Vec2,
};
use egui_phosphor::regular as ph;

use super::theme::{active, ink_on, mix};
use crate::looks::common::{field, icons};

pub(super) const MARGIN: f32 = 14.0;
pub(super) const BAR_H: f32 = 36.0;
pub(super) const ROW_H: f32 = 24.0;
const TEETH_H: f32 = 4.0;
pub(super) const STACK: f32 = 4.0;
const MAX_SURFACE_HEIGHT: f32 = 1300.0;
const TIP_DELAY: f32 = 0.35;

static BOLD: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("bold".into()));
static IMPRINT: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("imprint".into()));

pub(super) fn form(size: f32) -> FontId {
    FontId::proportional(size)
}

pub(super) fn bold(size: f32) -> FontId {
    FontId::new(size, BOLD.clone())
}

pub(super) fn typed(size: f32) -> FontId {
    FontId::monospace(size)
}

fn imprint_face(size: f32) -> FontId {
    FontId::new(size, IMPRINT.clone())
}

fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    icons::add_font(&mut fonts, egui_phosphor::Variant::Regular, 0.075);
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let faces: [(&str, &'static [u8], FontFamily); 4] = [
        (
            "public-sans-medium",
            include_bytes!("fonts/PublicSans-Medium.ttf"),
            FontFamily::Proportional,
        ),
        (
            "public-sans-bold",
            include_bytes!("fonts/PublicSans-Bold.ttf"),
            BOLD.clone(),
        ),
        (
            "courier-prime-bold",
            include_bytes!("fonts/CourierPrime-Bold.ttf"),
            FontFamily::Monospace,
        ),
        (
            "bowlby-one",
            include_bytes!("fonts/BowlbyOne.ttf"),
            IMPRINT.clone(),
        ),
    ];
    for (name, bytes, family) in faces {
        fonts
            .font_data
            .insert(name.to_string(), egui::FontData::from_static(bytes).into());
        let mut stack = vec![name.to_string()];
        stack.extend(fallback.iter().cloned());
        fonts.families.insert(family, stack);
    }
    fonts
}

pub(super) fn dress(ui: &mut Ui) {
    let t = active();
    let ctx = ui.ctx().clone();
    let mut v = if t.light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    v.window_fill = t.field;
    v.panel_fill = t.field;
    v.extreme_bg_color = t.field;
    v.window_stroke = Stroke::new(1.0_f32, t.form);
    v.window_corner_radius = CornerRadius::same(2);
    v.menu_corner_radius = CornerRadius::same(2);
    v.popup_shadow = egui::Shadow::NONE;
    v.window_shadow = egui::Shadow::NONE;
    v.selection.bg_fill = mix(t.field, t.pen, 0.28);
    v.selection.stroke = Stroke::new(1.0_f32, t.field_ink);
    v.text_cursor.stroke = Stroke::new(1.6_f32, t.pen);
    v.override_text_color = None;
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(1);
        w.fg_stroke.color = t.field_ink;
        w.expansion = 0.0;
    }
    let wash = mix(t.field, t.form, 0.16);
    v.widgets.hovered.weak_bg_fill = wash;
    v.widgets.hovered.bg_fill = wash;
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    v.widgets.active.weak_bg_fill = wash;
    v.widgets.active.bg_stroke = Stroke::NONE;
    ctx.set_visuals(v);
    ui.set_style(ctx.global_style());
    ui.spacing_mut().item_spacing = Vec2::ZERO;
}

fn surface_id() -> Id {
    Id::unique("surface-rect")
}

pub(crate) fn configure_style(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    let mut style = (*ctx.global_style()).clone();
    style.interaction.selectable_labels = false;
    style.spacing.button_padding = vec2(8.0, 4.0);
    style.spacing.scroll.bar_width = 6.0;
    ctx.set_global_style(style);
}

pub(crate) fn frame(ui: &mut Ui, width: f32, render: impl FnOnce(&mut Ui)) {
    ui.set_min_width(width);
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    render(ui);
    let rect = ui.min_rect();
    let visible = rect.with_max_y(rect.max.y.min(MAX_SURFACE_HEIGHT));
    ui.data_mut(|d| d.insert_temp(surface_id(), visible));
}

pub(super) fn surface(ctx: &egui::Context) -> Rect {
    ctx.data(|d| d.get_temp(surface_id()))
        .unwrap_or_else(|| ctx.content_rect())
}

fn place(ui: &Ui, at: Pos2, align: Align, galley: Arc<Galley>) -> Rect {
    let size = galley.size();
    let base = galley
        .rows
        .first()
        .and_then(|r| r.glyphs.first())
        .map_or(size.y * 0.8, |g| g.pos.y);
    let x = match align {
        Align::Min => at.x,
        Align::Center => at.x - size.x / 2.0,
        Align::Max => at.x - size.x,
    };
    let rect = Rect::from_min_size(pos2(x, at.y - base), size);
    ui.painter().galley(rect.min, galley, Color32::PLACEHOLDER);
    rect
}

pub(super) fn set(
    ui: &Ui,
    at: Pos2,
    align: Align,
    text: &str,
    font: FontId,
    color: Color32,
) -> Rect {
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font, color));
    place(ui, at, align, galley)
}

pub(super) fn wide(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font, Color32::BLACK))
        .size()
        .x
}

fn block(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
    rows: usize,
) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.to_owned(), font, color, width.max(1.0));
    job.wrap = TextWrapping {
        max_width: width.max(1.0),
        max_rows: rows,
        break_anywhere: rows == 1,
        overflow_character: Some('…'),
    };
    ui.fonts_mut(|f| f.layout_job(job))
}

pub(super) fn set_cut(
    ui: &Ui,
    at: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> (Rect, bool) {
    let galley = block(ui, text, font, color, width, 1);
    let cut = galley.elided;
    (place(ui, at, Align::Min, galley), cut)
}

pub(super) fn set_block(
    ui: &Ui,
    at: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
    rows: usize,
) -> Rect {
    let galley = block(ui, text, font, color, width, rows);
    place(ui, at, Align::Min, galley)
}

pub(super) fn lines_of(ui: &Ui, text: &str, font: FontId, width: f32, rows: usize) -> usize {
    block(ui, text, font, Color32::BLACK, width, rows)
        .rows
        .len()
}

pub(super) fn caption(ui: &Ui, at: Pos2, align: Align, text: &str) -> Rect {
    set(ui, at, align, text, bold(11.0), active().form)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn set_marked(
    ui: &Ui,
    at: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
    rows: usize,
    seed: u64,
) -> Rect {
    let t = active();
    if !t.light {
        return set_block(ui, at, text, font, color, width, rows);
    }
    let slot = ui.painter().add(Shape::Noop);
    let ink = if color.is_opaque() {
        ink_on(color)
    } else {
        t.soft
    };
    let galley = block(ui, text, font, ink, width, rows);
    let lines: Vec<Rect> = galley
        .rows
        .iter()
        .map(egui::epaint::text::PlacedRow::rect)
        .collect();
    let rect = place(ui, at, Align::Min, galley);
    let swipes = lines
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let r = r.translate(rect.min.to_vec2()).shrink2(vec2(0.0, 1.5));
            swipe(r, color, seed.wrapping_add(i as u64))
        })
        .collect();
    ui.painter().set(slot, Shape::Vec(swipes));
    rect
}

fn swipe(r: Rect, color: Color32, seed: u64) -> Shape {
    let n = |k: u64| noise(seed, k);
    let points = vec![
        pos2(r.left() - 4.0 - 1.5 * n(1), r.top() + 1.0 + n(2)),
        pos2(r.right() + 4.0 + 2.0 * n(3), r.top() - 0.5 + n(4)),
        pos2(r.right() + 2.5 + 2.0 * n(5), r.bottom() + 0.5 * n(6)),
        pos2(r.left() - 3.0 - 2.0 * n(7), r.bottom() + 0.5 + n(8)),
    ];
    Shape::convex_polygon(points, color, Stroke::NONE)
}

pub(super) fn seed(of: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    of.hash(&mut h);
    h.finish()
}

fn noise(seed: u64, k: u64) -> f32 {
    let mixed = (seed ^ k.wrapping_mul(0x9E37_79B9_7F4A_7C15)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    ((mixed >> 40) & 0xffff) as f32 / 65_535.0
}

pub(super) fn sheet(rect: Rect, color: Color32, under: &[Color32]) -> Shape {
    let t = active();
    let mut shapes = Vec::new();
    let body = Rect::from_min_max(pos2(rect.left(), rect.top() + BAR_H), rect.max);
    let step = STACK / under.len().max(1) as f32;
    for (i, c) in under.iter().enumerate().rev() {
        let edge = body.right() + step * i as f32;
        let r = Rect::from_min_max(
            pos2(edge, body.top() + step * (i + 1) as f32),
            pos2(edge + step, body.bottom()),
        );
        shapes.push(Shape::rect_filled(r, 0.0, *c));
        let line = Stroke::new(0.6_f32, with_alpha(t.form, 0.55));
        shapes.push(Shape::line_segment([r.left_top(), r.left_bottom()], line));
    }
    shapes.push(Shape::rect_filled(body, 0.0, color));
    let bar = Rect::from_min_max(
        pos2(rect.left(), rect.top() + TEETH_H),
        pos2(rect.right(), body.top()),
    );
    shapes.push(Shape::rect_filled(bar, 0.0, t.bar));
    let mut x = rect.left() + 2.0;
    while x + 5.0 <= rect.right() {
        let tooth = Rect::from_min_size(pos2(x, rect.top()), vec2(5.0, TEETH_H));
        shapes.push(Shape::rect_filled(
            tooth,
            CornerRadius {
                nw: 1,
                ne: 1,
                sw: 0,
                se: 0,
            },
            t.bar,
        ));
        x += 8.0;
    }
    Shape::Vec(shapes)
}

pub(super) fn with_alpha(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a)
}

pub(super) fn rule(ui: &Ui, x: std::ops::RangeInclusive<f32>, y: f32, width: f32) {
    let y = y.round() + if width < 1.5 { 0.5 } else { 0.0 };
    ui.painter().hline(x, y, Stroke::new(width, active().form));
}

pub(super) fn rosette(ui: &Ui, rect: Rect, center: Pos2, radius: f32) {
    let t = active();
    let stroke = Stroke::new(0.7_f32, with_alpha(t.form, 0.18));
    let p = ui.painter().with_clip_rect(rect.shrink(2.0));
    for (petals, inner, outer) in [(9.0, 0.52, 1.0), (13.0, 0.3, 0.62), (7.0, 0.1, 0.36)] {
        for strand in 0..4_u8 {
            let shift = f32::from(strand) / 4.0 * TAU / petals;
            let points = (0..=300_u16)
                .map(|i| {
                    let a = f32::from(i) / 300.0 * TAU;
                    let wave = ((a + shift) * petals).sin() * 0.5 + 0.5;
                    let reach = radius * egui::lerp(inner..=outer, wave);
                    center + vec2(a.cos(), a.sin()) * reach
                })
                .collect();
            p.add(Shape::line(points, stroke));
        }
    }
}

fn halves(word: &str) -> Vec<&str> {
    let off = |i: usize| (2 * i + 1).abs_diff(word.len());
    let hyphen = word
        .match_indices('-')
        .map(|(i, _)| i)
        .min_by_key(|i| off(*i));
    hyphen.map_or(vec![word], |i| vec![&word[..=i], &word[i + 1..]])
}

pub(super) fn imprint(ui: &Ui, at: Pos2, figure: &str, word: &str, width: f32) -> (Rect, bool) {
    let t = active();
    let mut size = 66.0_f32;
    let mut word_size = 25.0_f32;
    let gap = 12.0;
    let word = word.to_uppercase();
    let mut lines = vec![word.as_str()];
    let measure = |lines: &[&str], size: f32, word_size: f32| {
        let word = lines.iter().map(|l| wide(ui, l, imprint_face(word_size)));
        wide(ui, figure, imprint_face(size)) + gap + word.fold(0.0, f32::max)
    };
    if measure(&lines, size, word_size) > width {
        lines = halves(&word);
    }
    let full = measure(&lines, size, word_size);
    if full > width {
        let k = (width / full).max(0.3);
        size = (size * k).floor();
        word_size = (word_size * k.sqrt()).floor();
        while measure(&lines, size, word_size) > width && (size > 22.0 || word_size > 9.0) {
            size = (size - 1.0).max(22.0);
            word_size = (word_size - 1.0).max(9.0);
        }
    }
    let number = set(ui, at, Align::Min, figure, imprint_face(size), t.price);
    let mut right = number.right();
    let mut cut = false;
    if !word.is_empty() {
        let x = right + gap;
        let room = width - (x - number.left());
        for (up, line) in lines.iter().rev().enumerate() {
            let at = pos2(x, at.y - up as f32 * word_size * 1.05);
            let (line, short) = set_cut(ui, at, line, imprint_face(word_size), t.price, room);
            right = right.max(line.right());
            cut |= short;
        }
    }
    let top = at.y - size * 0.78;
    // Small print would vanish under the stripes.
    let striped = if word_size < 20.0 {
        number.right()
    } else {
        right
    };
    let stripe = Stroke::new(1.1_f32, t.field);
    let mut y = at.y - 4.5;
    while y > top {
        ui.painter().hline(at.x - 2.0..=striped + 2.0, y, stripe);
        y -= 5.0;
    }
    let printed = Rect::from_min_max(pos2(at.x, top), pos2(right, at.y));
    (printed, cut)
}

fn turned(center: Pos2, half: Vec2, angle: f32) -> [Pos2; 4] {
    let rot = egui::emath::Rot2::from_angle(angle);
    [
        vec2(-half.x, -half.y),
        vec2(half.x, -half.y),
        vec2(half.x, half.y),
        vec2(-half.x, half.y),
    ]
    .map(|v| center + rot * v)
}

pub(super) fn stamp_width(ui: &Ui, text: &str, size: f32) -> f32 {
    stamp_galley(ui, text, size, Color32::BLACK).size().x + size * 1.1
}

fn stamp_galley(ui: &Ui, text: &str, size: f32, color: Color32) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    let format = egui::TextFormat {
        font_id: bold(size),
        extra_letter_spacing: size * 0.09,
        color,
        ..Default::default()
    };
    job.append(&text.to_uppercase(), 0.0, format);
    ui.fonts_mut(|f| f.layout_job(job))
}

pub(super) fn stamp(ui: &Ui, center: Pos2, text: &str, size: f32, degrees: f32, color: Color32) {
    let angle = degrees.to_radians();
    let galley = stamp_galley(ui, text, size, color);
    let half = galley.size() / 2.0;
    let rot = egui::emath::Rot2::from_angle(angle);
    let nudge = vec2(size * 0.045, size * 0.02);
    let mut shape = egui::epaint::TextShape::new(center - rot * (half - nudge), galley, color);
    shape.angle = angle;
    let frame = vec2(half.x + size * 0.5, size * 0.78);
    let p = ui.painter();
    p.add(Shape::closed_line(
        turned(center, frame, angle).to_vec(),
        Stroke::new((size * 0.11).max(1.1), color),
    ));
    if size > 18.0 {
        let inner = frame - Vec2::splat(size * 0.17);
        p.add(Shape::closed_line(
            turned(center, inner, angle).to_vec(),
            Stroke::new(1.0_f32, color),
        ));
    }
    p.add(shape);
}

pub(super) fn ring(ui: &Ui, rect: Rect, color: Color32, seed: u64) {
    let n = |k: u64| noise(seed, k) - 0.5;
    let half = vec2(rect.width() / 2.0 + 7.0, rect.height() / 2.0 + 1.5);
    let start = -2.3 + 0.5 * n(1);
    let turns = TAU * 1.07;
    let points = (0..=44_u8)
        .map(|i| {
            let u = f32::from(i) / 44.0;
            let a = start + turns * u;
            let swell =
                1.0 + 0.05 * (a * 2.0 + 3.0 * n(2)).sin() + 0.09 * (u - 0.5) * n(3).signum();
            rect.center() + vec2(a.cos() * half.x * swell, a.sin() * half.y * swell)
        })
        .collect();
    ui.painter()
        .add(Shape::line(points, Stroke::new(1.6_f32, color)));
}

fn tick_mark(ui: &Ui, center: Pos2, color: Color32, seed: u64) {
    let n = |k: u64| (noise(seed, k) - 0.5) * 2.0;
    let points = vec![
        center + vec2(-5.0 + n(1), -1.0 + n(2)),
        center + vec2(-2.2, 3.0),
        center + vec2(-1.2, 4.6 + 0.5 * n(3)),
        center + vec2(1.6, -1.4),
        center + vec2(8.0 + n(4), -9.0 + n(5)),
    ];
    ui.painter()
        .add(Shape::line(points, Stroke::new(2.1_f32, color)));
}

pub(super) fn tick(ui: &Ui, center: Pos2, hit: Rect, id: Id, on: &mut bool) -> Response {
    let mut response = ui.interact(hit, id, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let t = active();
    let hot = response.hovered();
    let square = Rect::from_center_size(center, Vec2::splat(13.0));
    ui.painter().rect_filled(square, 0.0, t.field);
    ui.painter().rect_stroke(
        square,
        0.0,
        Stroke::new(
            if hot { 1.8 } else { 1.0_f32 },
            if hot { t.pen } else { t.form },
        ),
        egui::StrokeKind::Middle,
    );
    if *on {
        tick_mark(ui, center, t.pen, seed(id));
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub(super) fn child<R>(
    ui: &mut Ui,
    rect: Rect,
    layout: Layout,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let mut ui = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
    add(&mut ui)
}

pub(super) fn field(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    text: &mut String,
    hint: &str,
    by_hand: bool,
) -> Response {
    let t = active();
    let focused = ui.memory(|m| m.has_focus(id));
    let hot = ui.rect_contains_pointer(rect);
    ui.painter().rect_filled(rect, 0.0, t.field);
    let edge = if focused {
        Stroke::new(1.8_f32, t.pen)
    } else {
        Stroke::new(
            1.0_f32,
            if hot {
                t.form
            } else {
                with_alpha(t.form, 0.55)
            },
        )
    };
    ui.painter()
        .rect_stroke(rect, 0.0, edge, egui::StrokeKind::Middle);
    let color = if by_hand { t.pen } else { t.field_ink };
    let edit = TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(5, 0)))
        .font(typed(14.0))
        .text_color(color)
        .align(egui::Align2([Align::Center, egui::Align::Center]))
        .hint_text(field::hint(
            hint,
            form(11.0),
            mix(t.field_soft, t.field, 0.25),
        ));
    child(ui, rect, Layout::left_to_right(Align::Center), |ui| {
        ui.add_sized(rect.size(), edit)
    })
}

pub(super) fn choose(
    ui: &Ui,
    at: Pos2,
    align: Align,
    options: &[(&str, &str)],
    picked: Option<usize>,
    id: Id,
) -> Option<usize> {
    const GAP: f32 = 20.0;
    const EDGE: f32 = 14.0;
    let t = active();
    let font = || form(13.0);
    let widths: Vec<f32> = options.iter().map(|(o, _)| wide(ui, o, font())).collect();
    let words: f32 = widths.iter().sum();
    let gaps = (options.len().max(2) - 1) as f32;
    let gap = if align == Align::Max {
        GAP
    } else {
        let room = ui.clip_rect().right() - EDGE - at.x - words;
        (room / gaps).clamp(GAP / 2.0, GAP)
    };
    let total = words + gap * gaps;
    let mut x = if align == Align::Max {
        at.x - total
    } else {
        at.x
    };
    let mut clicked = None;
    for (i, (option, hint)) in options.iter().enumerate() {
        let hit = Rect::from_min_max(
            pos2(x - gap / 2.0, at.y - 16.0),
            pos2(x + widths[i] + gap / 2.0, at.y + 8.0),
        );
        let response = ui
            .interact(hit, id.with(i), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let on = picked == Some(i);
        let hot = response.hovered();
        let color = if on || hot { t.ink } else { t.soft };
        let rect = set(ui, pos2(x, at.y), Align::Min, option, font(), color);
        if on {
            ring(ui, rect, t.pen, seed((option, i)));
        } else if hot {
            ring(ui, rect, with_alpha(t.pen, 0.3), seed((option, i)));
        }
        tip(ui, &response, hint);
        if response.clicked() {
            clicked = Some(i);
        }
        x += widths[i] + gap;
    }
    clicked
}

pub(super) fn button(ui: &Ui, rect: Rect, id: Id, text: &str, solid: bool) -> Response {
    let t = active();
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let solid = solid || response.hovered();
    if solid {
        ui.painter().rect_filled(rect, 1.0, t.form);
    }
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        1.0,
        Stroke::new(1.2_f32, t.form),
        egui::StrokeKind::Middle,
    );
    let color = if solid { ink_on(t.form) } else { t.form };
    let at = pos2(rect.center().x, rect.center().y + 4.5);
    set(ui, at, Align::Center, text, bold(12.5), color);
    response
}

pub(super) fn button_width(ui: &Ui, text: &str) -> f32 {
    wide(ui, text, bold(12.5)) + 22.0
}

pub(super) fn link(ui: &Ui, at: Pos2, align: Align, text: &str, away: bool, id: Id) -> Response {
    let t = active();
    let label = if away {
        format!("{text} {}", ph::ARROW_UP_RIGHT)
    } else {
        text.to_string()
    };
    let width = wide(ui, &label, bold(12.5));
    let x = if align == Align::Max {
        at.x - width
    } else {
        at.x
    };
    let hit = Rect::from_min_max(
        pos2(x - 5.0, at.y - 17.0),
        pos2(x + width + 5.0, at.y + 9.0),
    );
    let response = ui
        .interact(hit, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let color = if response.hovered() { t.pen } else { t.form };
    set(ui, pos2(x, at.y), Align::Min, &label, bold(12.5), color);
    let under = wide(ui, text, bold(12.5));
    let y = (at.y + 3.0).round() + 0.5;
    ui.painter()
        .hline(x..=x + under, y, Stroke::new(1.0_f32, color));
    response
}

pub(super) fn icon(
    ui: &Ui,
    center: Pos2,
    id: Id,
    glyph: &str,
    size: f32,
    color: Color32,
    on: Color32,
) -> Response {
    let hit = Rect::from_center_size(center, vec2(size + 8.0, size + 8.0));
    let response = ui
        .interact(hit, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let color = if response.hovered() {
        ui.painter().rect_filled(hit.shrink(0.5), 1.0, color);
        on
    } else {
        color
    };
    ui.painter()
        .text(center, Align2::CENTER_CENTER, glyph, form(size), color);
    response
}

pub(super) fn tip(ui: &Ui, response: &Response, text: &str) {
    tip_on(ui, response, text, true);
}

pub(super) fn tip_on(ui: &Ui, response: &Response, text: &str, below: bool) {
    if text.is_empty() || !response.hovered() || ui.input(|i| i.pointer.any_down()) {
        return;
    }
    let still = ui.input(|i| i.pointer.time_since_last_movement());
    if still < TIP_DELAY {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f32(TIP_DELAY - still + 0.01));
        return;
    }
    let bounds = surface(ui.ctx()).shrink(4.0);
    let anchor = response.rect;
    let galley = block(ui, text, form(12.0), active().field_ink, 280.0, 12);
    let size = galley.size() + vec2(16.0, 12.0);
    let below = below && anchor.bottom() + 6.0 + size.y <= bounds.bottom();
    let y = if below {
        anchor.bottom() + 6.0
    } else {
        (anchor.top() - 6.0 - size.y).max(bounds.top())
    };
    let x = (anchor.center().x - size.x / 2.0)
        .min(bounds.right() - size.x)
        .max(bounds.left());
    slip(ui.ctx(), Id::unique("tip"), pos2(x, y), size, |ui, rect| {
        ui.painter()
            .galley(rect.min + vec2(8.0, 6.0), galley, Color32::PLACEHOLDER);
    });
}

pub(super) fn slip(
    ctx: &egui::Context,
    id: Id,
    at: Pos2,
    size: Vec2,
    add: impl FnOnce(&mut Ui, Rect),
) {
    let t = active();
    egui::Area::new(id)
        .order(Order::Tooltip)
        .interactable(false)
        .constrain(false)
        .fixed_pos(at)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            ui.painter().rect_filled(rect, 1.0, t.field);
            ui.painter().rect_stroke(
                rect.shrink(0.5),
                1.0,
                Stroke::new(1.0_f32, t.form),
                egui::StrokeKind::Middle,
            );
            add(ui, rect);
        });
}
