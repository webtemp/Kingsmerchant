//! Hand-painted building blocks shared by every surface.

use std::sync::Arc;
use std::time::Duration;

use egui::epaint::{Mesh, RectShape};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    pos2, vec2, Align2, Area, Color32, Context, CornerRadius, FontFamily, FontId, Galley, Id,
    Order, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2,
};
use egui_phosphor::regular as ph;

use super::theme::{accent_gold, fade, mix, Tone};
use crate::looks::common::{dropdown, field, icons};
use crate::pages::Pager;

const TIP_DELAY: f32 = 0.35;
pub(super) const CONTROL_H: f32 = 30.0;
const OPTION_H: f32 = 28.0;

pub(super) fn configure_style(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    let mut style = (*ctx.global_style()).clone();
    style.spacing.item_spacing = vec2(8.0, 6.0);
    style.spacing.scroll.floating = true;
    style.spacing.scroll.bar_width = 6.0;
    style.animation_time = 0.1;
    for (text, font) in [
        (egui::TextStyle::Body, FontId::proportional(13.0)),
        (egui::TextStyle::Small, FontId::proportional(11.5)),
        (egui::TextStyle::Monospace, FontId::monospace(12.0)),
    ] {
        style.text_styles.insert(text, font);
    }
    ctx.set_global_style(style);
}

pub(crate) fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    icons::add_font(&mut fonts, egui_phosphor::Variant::Regular, 0.0);
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (family, name, data) in [
        (
            FontFamily::Proportional,
            "instrument",
            &include_bytes!("fonts/InstrumentSans-Regular.ttf")[..],
        ),
        (
            FontFamily::Name("medium".into()),
            "instrument-medium",
            &include_bytes!("fonts/InstrumentSans-Medium.ttf")[..],
        ),
        (
            FontFamily::Name("semibold".into()),
            "instrument-semibold",
            &include_bytes!("fonts/InstrumentSans-SemiBold.ttf")[..],
        ),
    ] {
        fonts
            .font_data
            .insert(name.to_string(), egui::FontData::from_static(data).into());
        let mut stack = vec![name.to_string()];
        stack.extend(fallback.iter().cloned());
        fonts.families.insert(family, stack);
    }
    fonts.families.insert(
        FontFamily::Name("icons".into()),
        vec!["phosphor".to_string()],
    );
    fonts
}

pub(super) fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

pub(super) fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

pub(super) fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub(crate) fn set_surface_rect(ctx: &Context, rect: Rect) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("surface-rect"), rect));
}

pub(super) fn surface_rect(ctx: &Context) -> Rect {
    ctx.data(|d| d.get_temp(Id::unique("surface-rect")))
        .unwrap_or_else(|| ctx.content_rect())
}

pub(super) fn line(
    ui: &Ui,
    text: impl Into<String>,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = TextWrapping::truncate_at_width(max_width.max(1.0));
    ui.fonts_mut(|f| f.layout_job(job))
}

pub(super) fn para(
    ui: &Ui,
    text: impl Into<String>,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> Arc<Galley> {
    ui.fonts_mut(|f| f.layout(text.into(), font, color, max_width))
}

fn baseline(galley: &Galley) -> f32 {
    galley
        .rows
        .first()
        .and_then(|r| r.glyphs.first())
        .map_or(galley.size().y, |g| g.pos.y)
}

pub(super) fn on_baseline(painter: &Painter, at: Pos2, galley: Arc<Galley>) -> f32 {
    let right = at.x + galley.size().x;
    painter.galley(at - vec2(0.0, baseline(&galley)), galley, Color32::WHITE);
    right
}

pub(super) fn centred_y(painter: &Painter, x: f32, y: f32, galley: Arc<Galley>) -> f32 {
    let right = x + galley.size().x;
    let top = (y - galley.size().y / 2.0).round();
    painter.galley(pos2(x.round(), top), galley, Color32::WHITE);
    right
}

pub(super) fn right_aligned(painter: &Painter, right: f32, y: f32, galley: Arc<Galley>) -> f32 {
    let left = right - galley.size().x;
    centred_y(painter, left, y, galley);
    left
}

pub(super) fn icon(painter: &Painter, center: Pos2, glyph: &str, size: f32, color: Color32) {
    painter.text(
        center,
        Align2::CENTER_CENTER,
        glyph,
        FontId::new(size, FontFamily::Name("icons".into())),
        color,
    );
}

pub(super) fn hairline(ui: &Ui, x: std::ops::RangeInclusive<f32>, y: f32) {
    ui.painter()
        .hline(x, y, Stroke::new(1.0_f32, Tone::of(ui).line));
}

pub(super) fn number_job(text: &str, font: &FontId, strong: &FontId, color: Color32) -> LayoutJob {
    let bright = mix(color, Color32::WHITE, 0.45);
    let bright = fade(bright, f32::from(color.a()) / 255.0);
    let mut job = LayoutJob::default();
    let mut rest = text;
    while !rest.is_empty() {
        let numeric = |c: char| c.is_ascii_digit() || matches!(c, '.' | '%' | '+' | '-' | '–');
        let in_number = rest.starts_with(numeric) && rest.contains(|c: char| c.is_ascii_digit());
        let end = rest
            .find(|c: char| numeric(c) != in_number)
            .unwrap_or(rest.len());
        let first = rest.chars().next().map_or(1, char::len_utf8);
        let (head, tail) = rest.split_at(end.max(first));
        let numbered = in_number && head.contains(|c: char| c.is_ascii_digit());
        let (font, color) = if numbered {
            (strong.clone(), bright)
        } else {
            (font.clone(), color)
        };
        job.append(head, 0.0, TextFormat::simple(font, color));
        rest = tail;
    }
    job
}

pub(super) fn tip(resp: Response, text: &str) -> Response {
    tip_at(resp, text, false)
}

pub(super) fn tip_beside(resp: Response, text: &str) -> Response {
    tip_at(resp, text, true)
}

fn tip_at(resp: Response, text: &str, beside: bool) -> Response {
    let ctx = resp.ctx.clone();
    let key = Id::unique("tip-owner");
    let owner = ctx.data(|d| d.get_temp::<Id>(key));
    let busy = egui::Popup::is_any_open(&ctx) || ctx.input(|i| i.pointer.any_down());
    if text.is_empty() || busy || !resp.contains_pointer() {
        if owner == Some(resp.id) {
            ctx.data_mut(|d| d.remove::<Id>(key));
        }
        return resp;
    }
    if owner != Some(resp.id) {
        let still = ctx.input(|i| i.pointer.time_since_last_movement());
        if still < TIP_DELAY {
            ctx.request_repaint_after(Duration::from_secs_f32(TIP_DELAY - still));
            return resp;
        }
        ctx.data_mut(|d| d.insert_temp(key, resp.id));
    }
    let surface = surface_rect(&ctx).shrink(6.0);
    let above = resp.rect.bottom() + 60.0 > surface.bottom();
    let (pos, pivot) = if beside {
        (
            resp.rect.left_center() - vec2(14.0, 0.0),
            Align2::RIGHT_CENTER,
        )
    } else if above {
        (
            resp.rect.center_top() - vec2(0.0, 6.0),
            Align2::CENTER_BOTTOM,
        )
    } else {
        (
            resp.rect.center_bottom() + vec2(0.0, 6.0),
            Align2::CENTER_TOP,
        )
    };
    Area::new(Id::unique("tip").with(resp.id))
        .order(Order::Tooltip)
        .interactable(false)
        .constrain_to(surface)
        .fixed_pos(pos)
        .pivot(pivot)
        .show(&ctx, |ui| {
            let tone = Tone::panel();
            let galley = para(ui, text, regular(12.5), tone.ink, 270.0);
            let (rect, _) =
                ui.allocate_exact_size(galley.size() + vec2(18.0, 12.0), Sense::hover());
            floating(ui.painter(), rect, 6.0, tone);
            ui.painter()
                .galley(rect.min + vec2(9.0, 6.0), galley, tone.ink);
        });
    resp
}

fn floating(painter: &Painter, rect: Rect, rounding: f32, tone: Tone) {
    let shadow = egui::Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(110),
    };
    painter.add(shadow.as_shape(rect, rounding));
    painter.rect(
        rect,
        rounding,
        tone.raised,
        Stroke::new(1.0_f32, mix(tone.line, tone.ink, 0.12)),
        egui::StrokeKind::Middle,
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    Primary,
    Soft,
    Plain,
}

pub(super) fn button(ui: &mut Ui, glyph: &str, text: &str, look: Look) -> Response {
    let tone = Tone::of(ui);
    let galley = line(ui, text, medium(13.0), Color32::PLACEHOLDER, 400.0);
    let pad = if look == Look::Plain { 8.0 } else { 12.0 };
    let icon_w = match (glyph.is_empty(), text.is_empty()) {
        (true, _) => 0.0,
        (false, true) => 14.0,
        (false, false) => 20.0,
    };
    let size = vec2(pad * 2.0 + icon_w + galley.size().x, CONTROL_H);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hot = resp.hovered() || resp.has_focus();
    let (fill, ink) = match look {
        Look::Primary => {
            let gold = accent_gold();
            let fill = if hot {
                mix(gold, Color32::WHITE, 0.18)
            } else {
                gold
            };
            (fill, Tone::on(gold).ink)
        }
        Look::Soft if hot => (mix(tone.wash, tone.ink, 0.1), tone.ink),
        Look::Soft => (mix(tone.wash, tone.ink, 0.02), tone.ink),
        Look::Plain if hot => (tone.wash, tone.ink),
        Look::Plain => (Color32::TRANSPARENT, tone.ink2),
    };
    let ink = if ui.is_enabled() { ink } else { fade(ink, 0.4) };
    let painter = ui.painter();
    painter.rect_filled(rect, 6.0, fill);
    let mut x = rect.left() + pad;
    if !glyph.is_empty() {
        icon(painter, pos2(x + 7.0, rect.center().y), glyph, 15.0, ink);
        x += icon_w;
    }
    let y = (rect.center().y - galley.size().y / 2.0).round();
    painter.galley(pos2(x, y), galley, ink);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn icon_button(ui: &mut Ui, glyph: &str, help: &str) -> Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
    let id = ui.scope_id().with(("icon", glyph, help));
    icon_button_at(ui, rect, id, glyph, help, true)
}

pub(super) fn icon_button_at(
    ui: &Ui,
    rect: Rect,
    id: Id,
    glyph: &str,
    help: &str,
    enabled: bool,
) -> Response {
    let tone = Tone::of(ui);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let resp = ui.interact(rect, id, sense);
    let hot = enabled && (resp.hovered() || resp.has_focus());
    if hot {
        ui.painter()
            .rect_filled(rect, 6.0, mix(tone.wash, tone.ink, 0.12));
    }
    let ink = match (enabled, hot) {
        (false, _) => fade(tone.ink3, 0.45),
        (true, true) => tone.ink,
        (true, false) => tone.ink2,
    };
    icon(ui.painter(), rect.center(), glyph, 16.0, ink);
    let resp = if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    };
    tip(resp, help)
}

pub(super) fn pager(ui: &Ui, right: f32, y: f32, pager: &Pager) -> Option<usize> {
    let tone = Tone::of(ui);
    let widest = line(ui, pager.widest(), regular(13.0), tone.ink2, 200.0);
    let next = Rect::from_center_size(pos2(right - 8.0, y), Vec2::splat(24.0));
    let back = next.translate(vec2(-widest.size().x - 32.0, 0.0));
    let range = line(ui, pager.range(), regular(13.0), tone.ink2, 200.0);
    let mid = f32::midpoint(back.right(), next.left());
    centred_y(ui.painter(), mid - range.size().x / 2.0, y, range);
    let mut asked = None;
    for (slot, glyph, to, help) in [
        (back, ph::CARET_LEFT, pager.back(), "Previous page"),
        (next, ph::CARET_RIGHT, pager.next(), &pager.next_help()),
    ] {
        let id = ui.scope_id().with(("page", glyph));
        if icon_button_at(ui, slot, id, glyph, help, to.is_some()).clicked() {
            asked = to;
        }
    }
    asked
}

pub(super) fn select(
    ui: &mut Ui,
    salt: &str,
    selected: usize,
    options: &[(&str, &str)],
    width: Option<f32>,
) -> Option<usize> {
    let tone = Tone::of(ui);
    let id = ui.scope_id().with(("select", salt));
    let label = options.get(selected).map_or("", |o| o.0);
    let max_label = width.map_or(260.0, |w| w - 36.0);
    let galley = line(ui, label, medium(13.0), Color32::PLACEHOLDER, max_label);
    let wide = width.unwrap_or(galley.size().x + 34.0);
    let height = if width.is_some() { CONTROL_H } else { 26.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(wide, height), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let open = egui::Popup::is_id_open(ui.ctx(), id);
    let hot = open || resp.hovered() || resp.has_focus();
    let fill = match (width.is_some(), hot) {
        (true, false) => tone.well,
        (true, true) => mix(tone.well, tone.ink, 0.06),
        (false, true) => tone.wash,
        (false, false) => Color32::TRANSPARENT,
    };
    ui.painter().rect_filled(rect, 6.0, fill);
    let ink = if hot { tone.ink } else { tone.ink2 };
    let y = (rect.center().y - galley.size().y / 2.0).round();
    ui.painter()
        .galley(pos2(rect.left() + 10.0, y), galley, ink);
    icon(
        ui.painter(),
        pos2(rect.right() - 13.0, rect.center().y),
        ph::CARET_DOWN,
        11.0,
        tone.ink3,
    );
    if resp.clicked() {
        egui::Popup::toggle_id(ui.ctx(), id);
    }
    dropdown::keep_open(ui.ctx(), id);
    if !egui::Popup::is_id_open(ui.ctx(), id) {
        tip(resp, options.get(selected).map_or("", |o| o.1));
        return None;
    }
    select_popup(ui, id, &resp, selected, options, tone)
}

fn select_popup(
    ui: &Ui,
    id: Id,
    anchor: &Response,
    selected: usize,
    options: &[(&str, &str)],
    tone: Tone,
) -> Option<usize> {
    const HELP_W: f32 = 250.0;
    let rows: Vec<_> = options
        .iter()
        .map(|(label, help)| {
            let label = line(ui, *label, medium(13.0), tone.ink, 320.0);
            let help =
                (!help.is_empty()).then(|| para(ui, *help, regular(12.0), tone.ink3, HELP_W));
            let height = help.as_ref().map_or(OPTION_H, |h| h.size().y + 30.0);
            (label, help, height)
        })
        .collect();
    let widest = rows
        .iter()
        .map(|(l, h, _)| l.size().x.max(h.as_ref().map_or(0.0, |h| h.size().x)))
        .fold(0.0, f32::max);
    let width = (widest + 46.0).max(anchor.rect.width());
    let surface = surface_rect(ui.ctx()).shrink(6.0);
    let height = rows.iter().map(|r| r.2).sum::<f32>() + 8.0;
    let shown = height.min(surface.height());
    let below = anchor.rect.bottom() + 4.0 + shown <= surface.bottom()
        || anchor.rect.top() - 4.0 - shown < surface.top();
    let (pos, pivot) = if below {
        (anchor.rect.left_bottom() + vec2(0.0, 4.0), Align2::LEFT_TOP)
    } else {
        (anchor.rect.left_top() - vec2(0.0, 4.0), Align2::LEFT_BOTTOM)
    };
    let mut picked = None;
    let area = Area::new(id)
        .order(Order::Foreground)
        .constrain_to(surface)
        .fixed_pos(pos)
        .pivot(pivot)
        .show(ui.ctx(), |ui| {
            tone.install(ui);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let (frame, _) = ui.allocate_exact_size(vec2(width, shown), Sense::hover());
            floating(ui.painter(), frame, 8.0, tone);
            let inner = frame.shrink(4.0);
            let mut list = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            egui::ScrollArea::vertical()
                .scroll_source(dropdown::NO_DRAG)
                .max_height(inner.height())
                .show(&mut list, |ui| {
                    for (i, (label, help, height)) in rows.into_iter().enumerate() {
                        let size = vec2(inner.width(), height);
                        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                        if resp.hovered() {
                            ui.painter()
                                .rect_filled(rect, 5.0, mix(tone.wash, tone.ink, 0.06));
                        }
                        let y = rect.top() + OPTION_H / 2.0;
                        centred_y(ui.painter(), rect.left() + 10.0, y, label);
                        if let Some(help) = help {
                            let at = pos2(rect.left() + 10.0, rect.top() + OPTION_H - 4.0);
                            ui.painter().galley(at, help, tone.ink3);
                        }
                        if i == selected {
                            let at = pos2(rect.right() - 13.0, y);
                            icon(ui.painter(), at, ph::CHECK, 13.0, accent_gold());
                        }
                        if resp.clicked() {
                            picked = Some(i);
                        }
                    }
                });
        });
    let outside = anchor.clicked_elsewhere() && area.response.clicked_elsewhere();
    if picked.is_some() || outside || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        egui::Popup::close_all(ui.ctx());
    }
    picked
}

pub(super) fn tabs(
    ui: &mut Ui,
    salt: &str,
    active: usize,
    labels: &[(&str, usize)],
) -> Option<usize> {
    let tone = Tone::of(ui);
    let mut clicked = None;
    let mut target = None;
    let top = ui.cursor().min;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        for (i, (label, count)) in labels.iter().enumerate() {
            let galley = line(ui, *label, medium(13.0), Color32::PLACEHOLDER, 200.0);
            let badge = if *count > 0 { 20.0 } else { 0.0 };
            let size = vec2(galley.size().x + badge, 30.0);
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
            let reach = ui.interact(
                rect.expand2(vec2(9.0, 0.0)),
                resp.id.with("reach"),
                Sense::click(),
            );
            let resp = resp
                .union(reach)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let ink = if i == active {
                tone.ink
            } else if resp.hovered() || resp.has_focus() {
                tone.ink2
            } else {
                tone.ink3
            };
            let y = (rect.center().y - galley.size().y / 2.0).round();
            let text_right = rect.left() + galley.size().x;
            ui.painter().galley(pos2(rect.left(), y), galley, ink);
            if *count > 0 {
                let at = pos2(text_right + 12.0, rect.center().y);
                ui.painter().circle_filled(at, 7.5, accent_gold());
                ui.painter().text(
                    at,
                    Align2::CENTER_CENTER,
                    count,
                    semibold(10.5),
                    Tone::on(accent_gold()).ink,
                );
            }
            if i == active {
                target = Some(rect.x_range());
            }
            if resp.clicked() {
                clicked = Some(i);
            }
        }
    });
    if let Some(span) = target {
        let id = ui.scope_id().with(("tabs", salt));
        let left = ui
            .ctx()
            .animate_value_with_time(id.with("l"), span.min, 0.12);
        let right = ui
            .ctx()
            .animate_value_with_time(id.with("r"), span.max, 0.12);
        let y = top.y + 30.0;
        let bar = Rect::from_min_max(pos2(left, y - 1.0), pos2(right, y + 1.0));
        ui.painter().rect_filled(bar, 1.0, accent_gold());
    }
    clicked
}

pub(super) fn segmented(ui: &mut Ui, salt: &str, active: usize, labels: &[&str]) -> Option<usize> {
    const CELL: f32 = 42.0;
    let tone = Tone::of(ui);
    let size = vec2(CELL * labels.len() as f32, 24.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 6.0, tone.well);
    let id = ui.scope_id().with(("segmented", salt));
    let x = ui
        .ctx()
        .animate_value_with_time(id, active as f32 * CELL, 0.1);
    let thumb = Rect::from_min_size(rect.min + vec2(x, 0.0), vec2(CELL, 24.0)).shrink(2.0);
    let lit = active > 0;
    let fill = if lit {
        accent_gold()
    } else {
        mix(tone.wash, tone.ink, 0.1)
    };
    ui.painter().rect_filled(thumb, 5.0, fill);
    let mut clicked = None;
    for (i, label) in labels.iter().enumerate() {
        let cell = Rect::from_min_size(rect.min + vec2(i as f32 * CELL, 0.0), vec2(CELL, 24.0));
        let resp = ui.interact(cell, id.with(i), Sense::click());
        let ink = match (i == active, resp.hovered()) {
            (true, _) if lit => Tone::on(accent_gold()).ink,
            (true, _) | (false, true) => tone.ink,
            (false, false) => tone.ink3,
        };
        ui.painter().text(
            cell.center(),
            Align2::CENTER_CENTER,
            label,
            medium(12.5),
            ink,
        );
        if resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            clicked = Some(i);
        }
    }
    clicked.filter(|i| *i != active)
}

pub(super) fn switch(ui: &mut Ui, on: &mut bool) -> Response {
    let tone = Tone::of(ui);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.1);
    let track = mix(tone.well, accent_gold(), t);
    ui.painter().rect_filled(rect, 10.0, track);
    let x = egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, t);
    let knob = mix(tone.ink3, Tone::on(accent_gold()).ink, t);
    ui.painter()
        .circle_filled(pos2(x, rect.center().y), 7.0, knob);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            12.0,
            Stroke::new(1.0_f32, tone.ink3),
            egui::StrokeKind::Middle,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn checkmark(painter: &Painter, rect: Rect, on: bool, color: Color32, tone: Tone) {
    if on {
        painter.rect_filled(rect, 4.0, fade(color, 0.24));
        let at = |x: f32, y: f32| rect.min + vec2(x, y) * rect.width();
        painter.add(Shape::line(
            vec![at(0.24, 0.52), at(0.43, 0.70), at(0.76, 0.31)],
            Stroke::new(1.7_f32, color),
        ));
    } else {
        let ring = Stroke::new(1.0_f32, mix(tone.line, tone.ink, 0.22));
        painter.rect_stroke(rect.shrink(0.5), 4.0, ring, egui::StrokeKind::Middle);
    }
}

pub(super) fn place(ui: &mut Ui, rect: Rect, widget: impl egui::Widget) -> Response {
    // Unlike `ui.put`, this leaves the parent's cursor alone.
    let layout = egui::Layout::centered_and_justified(egui::Direction::TopDown);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    child.add(widget)
}

pub(super) fn field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let tone = Tone::of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
    let backdrop = ui.painter().add(Shape::Noop);
    let edit = egui::TextEdit::singleline(text)
        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 4)))
        .font(medium(13.0))
        .align(egui::Align2::LEFT_CENTER)
        .hint_text(field::hint(hint, medium(13.0), fade(tone.ink3, 0.8)));
    let resp = place(ui, rect, edit);
    let stroke = if resp.has_focus() {
        Stroke::new(1.0_f32, accent_gold())
    } else {
        Stroke::NONE
    };
    let shape = RectShape::new(rect, 6.0, tone.well, stroke, egui::StrokeKind::Middle);
    ui.painter().set(backdrop, shape);
    resp
}

pub(super) fn tag(painter: &Painter, left: f32, y: f32, label: Arc<Galley>, bg: Color32) -> f32 {
    let size = vec2(label.size().x + 12.0, 17.0);
    let rect = Rect::from_min_size(pos2(left, y - size.y / 2.0), size);
    painter.rect_filled(rect, 4.0, bg);
    centred_y(painter, left + 6.0, y, label);
    rect.right()
}

pub(super) fn keycaps(ui: &mut Ui, combo: &str) {
    let tone = Tone::of(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for key in combo.split('+') {
            let galley = line(ui, key, semibold(12.5), tone.ink, 120.0);
            let width = (galley.size().x + 14.0).max(26.0);
            let (rect, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(rect, 6.0, mix(tone.bg, tone.ink, 0.28));
            let cap = Rect::from_min_max(rect.min, rect.max - vec2(0.0, 3.0));
            painter.rect_filled(cap, 5.0, mix(tone.bg, tone.ink, 0.15));
            let x = cap.center().x - galley.size().x / 2.0;
            centred_y(painter, x, cap.center().y, galley);
        }
    });
}

pub(super) fn pulse(ctx: &Context) -> f32 {
    ctx.request_repaint();
    let t = ctx.input(|i| i.time);
    (0.5 + 0.5 * (t * 4.0).sin()) as f32
}

pub(super) fn sweep(ui: &Ui) {
    let ctx = ui.ctx();
    ctx.request_repaint();
    let track = surface_rect(ctx);
    let (left, right) = (track.left() + 12.0, track.right() - 12.0);
    let t = (ctx.input(|i| i.time) / 1.15).fract() as f32;
    let len = (right - left) * 0.32;
    let head = left + t * (right - left + len);
    let gold = accent_gold();
    let clear = Color32::TRANSPARENT;
    let at = |x: f32| x.clamp(left, right);
    let mut mesh = Mesh::default();
    let tint = |x: f32| {
        let k = 1.0 - ((head - x) / len).clamp(0.0, 1.0);
        if k <= 0.0 {
            clear
        } else {
            fade(gold, k)
        }
    };
    let (a, b) = (at(head - len), at(head));
    if b <= a {
        return;
    }
    for (x, y) in [(a, 0.0), (b, 0.0), (b, 2.0), (a, 2.0)] {
        mesh.colored_vertex(pos2(x, track.top() + y), tint(x));
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(mesh);
}

pub(super) fn glow(
    painter: &Painter,
    rect: Rect,
    rounding: CornerRadius,
    color: Color32,
    peak: f32,
) {
    let inset = |r: f32, dy: f32| {
        if dy < r {
            r - (r * r - (r - dy) * (r - dy)).max(0.0).sqrt()
        } else {
            0.0
        }
    };
    let mut mesh = Mesh::default();
    let steps = 48_u32;
    for i in 0..=steps {
        let k = (i as f32 / steps as f32).powi(2);
        let dy = 0.5 + k * (rect.height() - 0.5);
        let tint = fade(color, peak * (1.0 - k).powi(2));
        let y = rect.top() + dy;
        mesh.colored_vertex(
            pos2(rect.left() + inset(f32::from(rounding.nw), dy) + 0.5, y),
            tint,
        );
        mesh.colored_vertex(
            pos2(rect.right() - inset(f32::from(rounding.ne), dy) - 0.5, y),
            tint,
        );
        if i > 0 {
            let b = i * 2;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b, b + 1);
        }
    }
    painter.add(mesh);
}

pub(super) fn fade_out(painter: &Painter, rect: Rect, bg: Color32) {
    let mut mesh = Mesh::default();
    let clear = fade(bg, 0.0);
    mesh.colored_vertex(rect.left_top(), clear);
    mesh.colored_vertex(rect.right_top(), clear);
    mesh.colored_vertex(rect.left_bottom(), bg);
    mesh.colored_vertex(rect.right_bottom(), bg);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_job_keeps_the_text_and_splits_out_numbers() {
        let (font, strong) = (FontId::proportional(13.0), FontId::proportional(14.0));
        for text in [
            "Adds 22 to 36 Cold damage",
            "+23% to Lightning Resistance",
            "Mage's Legacy of - nothing",
            "",
        ] {
            let job = number_job(text, &font, &strong, Color32::GRAY);
            assert_eq!(job.text, text);
        }
        let job = number_job("Adds 22 to 36 Cold", &font, &strong, Color32::GRAY);
        let numbers: Vec<&str> = job
            .sections
            .iter()
            .filter(|s| s.format.font_id == strong)
            .map(|s| &job.text[s.byte_range.start.0..s.byte_range.end.0])
            .collect();
        assert_eq!(numbers, ["22", "36"]);
    }
}
