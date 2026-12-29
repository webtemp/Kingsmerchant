use std::sync::Arc;

use egui::epaint::RectShape;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    pos2, vec2, Align2, Color32, CursorIcon, FontFamily, FontId, Galley, Id, LayerId, Order,
    Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2,
};
use egui_phosphor::regular as ph;

use super::theme::ink;
use crate::looks::common::{dropdown, field, icons};
use crate::pages::Pager;

pub(super) const FRAME: f32 = 6.0;
pub(super) const CORNER: f32 = 16.0;
const TIP_DELAY: f64 = 0.35;

pub(in crate::looks) static PLAIN_FACE: &[u8] = include_bytes!("fonts/B612-Regular.ttf");
pub(in crate::looks) static HEAVY_FACE: &[u8] = include_bytes!("fonts/B612-Bold.ttf");

fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    icons::add_font(&mut fonts, egui_phosphor::Variant::Regular, 0.08);
    fonts.font_data.insert(
        "b612".into(),
        egui::FontData::from_static(PLAIN_FACE).into(),
    );
    fonts.font_data.insert(
        "b612-bold".into(),
        egui::FontData::from_static(HEAVY_FACE).into(),
    );
    let body = fonts.families.entry(FontFamily::Proportional).or_default();
    let mut bold = body.clone();
    body.insert(0, "b612".into());
    bold.insert(0, "b612-bold".into());
    fonts.families.insert(bold_family(), bold);
    fonts
}

pub(crate) fn configure_style(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    let mut style = (*ctx.global_style()).clone();
    style.interaction.selectable_labels = false;
    style.spacing.button_padding = vec2(10.0, 5.0);
    for (text, size) in [
        (egui::TextStyle::Body, 13.5),
        (egui::TextStyle::Button, 13.5),
        (egui::TextStyle::Small, 12.0),
    ] {
        style.text_styles.insert(text, regular(size));
    }
    ctx.set_global_style(style);
}

fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub(super) fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

pub(super) fn bold(size: f32) -> FontId {
    FontId::new(size, bold_family())
}

pub(super) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let part = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Color32::from_rgb(part(a.r(), b.r()), part(a.g(), b.g()), part(a.b(), b.b()))
}

pub(super) fn luma(c: Color32) -> f32 {
    (0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b())) / 255.0
}

fn readable(color: Color32) -> Color32 {
    let ink = ink();
    let level = luma(color);
    if luma(ink.face) < 0.5 || level < 0.42 || color == ink.dial || color == Color32::PLACEHOLDER {
        return color;
    }
    mix(Color32::BLACK, color, 0.36 / level)
}

pub(super) fn line(ui: &Ui, text: impl Into<String>, font: FontId, color: Color32) -> Arc<Galley> {
    ui.fonts_mut(|f| f.layout_no_wrap(text.into(), font, readable(color)))
}

pub(super) fn fit(
    ui: &Ui,
    text: impl Into<String>,
    font: FontId,
    color: Color32,
    width: f32,
) -> Arc<Galley> {
    block(ui, text, font, color, (width, 1))
}

pub(super) fn squeeze(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> Arc<Galley> {
    let whole = line(ui, text, font.clone(), color);
    if whole.size().x <= width {
        return whole;
    }
    let words: Vec<&str> = text.split(' ').collect();
    for from in 2..words.len() {
        if words[from - 1].contains(|c: char| c.is_ascii_digit()) {
            break;
        }
        let shorter = format!("{} \u{2026} {}", words[0], words[from..].join(" "));
        let shorter = line(ui, shorter, font.clone(), color);
        if shorter.size().x <= width {
            return shorter;
        }
    }
    fit(ui, text, font, color, width)
}

pub(super) fn block(
    ui: &Ui,
    text: impl Into<String>,
    font: FontId,
    color: Color32,
    (width, rows): (f32, usize),
) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(text.into(), TextFormat::simple(font, readable(color)));
    job.wrap = TextWrapping {
        max_width: width.max(8.0),
        max_rows: rows,
        break_anywhere: rows == 1,
        ..Default::default()
    };
    ui.fonts_mut(|f| f.layout_job(job))
}

pub(super) fn put(p: &Painter, anchor: Align2, at: Pos2, galley: Arc<Galley>) -> Rect {
    let rect = anchor.anchor_size(at, galley.size());
    let min = pos2(rect.min.x.round(), rect.min.y.round());
    let rect = Rect::from_min_size(min, galley.size());
    p.galley(min, galley, Color32::PLACEHOLDER);
    rect
}

pub(super) fn bounds(ctx: &egui::Context) -> Rect {
    ctx.data(|d| d.get_temp(Id::unique("surface-rect")))
        .unwrap_or_else(|| ctx.content_rect())
}

pub(super) fn set_overhang(ui: &Ui, by: f32, left: f32) {
    ui.data_mut(|d| d.insert_temp(Id::unique("surface-overhang"), vec2(left, by)));
}

pub(crate) fn surface(
    ui: &mut Ui,
    width: f32,
    fill: Color32,
    frame: Color32,
    render: impl FnOnce(&mut Ui),
) {
    ui.set_width(width);
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let backing = ui.painter().add(Shape::Noop);
    render(ui);
    let whole = ui.min_rect();
    let overhang = ui
        .data(|d| d.get_temp::<Vec2>(Id::unique("surface-overhang")))
        .unwrap_or(Vec2::ZERO);
    ui.data_mut(|d| d.insert_temp(Id::unique("surface-rect"), whole));
    let mut body = whole.shrink2(vec2(0.0, overhang.y));
    body.min.x += overhang.x;
    let shapes = vec![
        Shape::Rect(RectShape::filled(
            body.shrink(FRAME - 0.5),
            CORNER - FRAME,
            fill,
        )),
        Shape::Rect(RectShape::stroke(
            body.shrink(FRAME / 2.0),
            CORNER - FRAME / 2.0,
            Stroke::new(FRAME, frame),
            egui::StrokeKind::Middle,
        )),
    ];
    ui.painter().set(backing, Shape::Vec(shapes));
}

pub(super) fn tip(ui: &Ui, resp: &Response, text: impl Into<String>) {
    tip_at(ui, resp, text, None);
}

fn tip_at(ui: &Ui, resp: &Response, text: impl Into<String>, beside: Option<Rect>) {
    if !resp.hovered() || resp.dragged() || resp.is_pointer_button_down_on() {
        return;
    }
    let key = Id::unique("tip-since");
    let now = ui.input(|i| i.time);
    let since = ui
        .data(|d| d.get_temp::<(Id, f64)>(key))
        .filter(|(id, _)| *id == resp.id)
        .map_or(now, |(_, t)| t);
    ui.data_mut(|d| d.insert_temp(key, (resp.id, since)));
    let left = TIP_DELAY - (now - since);
    if left > 0.0 {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(left));
        return;
    }
    let ink = ink();
    let area = bounds(ui.ctx());
    let galley = block(ui, text, regular(12.5), ink.dial, (290.0, 12));
    let size = galley.size() + vec2(18.0, 12.0);
    let above = resp.rect.top() - size.y - 6.0;
    let y = if above >= area.top() + 2.0 {
        above
    } else {
        (resp.rect.bottom() + 6.0).min(area.bottom() - size.y - 2.0)
    };
    let x = (resp.rect.center().x - size.x / 2.0)
        .clamp(area.left() + 4.0, (area.right() - size.x - 4.0).max(4.0));
    let (x, y) = match beside.map(|list| list.left() - size.x - 6.0) {
        Some(left) if left >= area.left() + 4.0 => {
            let lowest = area.bottom() - size.y - 2.0;
            (left, resp.rect.top().min(lowest))
        }
        _ => (x, y),
    };
    let rect = Rect::from_min_size(pos2(x.round(), y.round()), size);
    let p = ui
        .ctx()
        .layer_painter(LayerId::new(Order::Tooltip, Id::unique("tip")));
    p.rect(
        rect,
        6.0,
        ink.mark,
        Stroke::new(1.0_f32, ink.dial),
        egui::StrokeKind::Middle,
    );
    p.galley(rect.min + vec2(9.0, 6.0), galley, ink.dial);
}

pub(super) fn icon_key(
    ui: &Ui,
    at: Pos2,
    icon: &str,
    id: impl egui::AsIdSalt,
    on: bool,
) -> Response {
    let rect = Rect::from_center_size(at, vec2(26.0, 24.0));
    let resp = ui
        .interact(rect, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let ink = ink();
    if resp.hovered() {
        ui.painter().rect_filled(rect, 6.0, ink.faint);
    }
    let color = if resp.hovered() {
        ink.mark
    } else if on {
        ink.accent
    } else {
        ink.dim
    };
    put(
        ui.painter(),
        Align2::CENTER_CENTER,
        rect.center(),
        line(ui, icon, regular(17.0), color),
    );
    resp
}

pub(super) fn pager(ui: &Ui, left: Pos2, pager: &Pager, asked: &mut Option<usize>) -> f32 {
    let ink = ink();
    let widest = line(ui, pager.widest(), regular(13.0), ink.mark);
    let back = left + vec2(11.0, 0.0);
    let next = back + vec2(widest.size().x + 30.0, 0.0);
    let range = line(ui, pager.range(), regular(13.0), ink.mark);
    let mid = back + (next - back) / 2.0;
    put(ui.painter(), Align2::CENTER_CENTER, mid, range);
    for (at, icon, to, help) in [
        (back, ph::CARET_LEFT, pager.back(), "Previous page"),
        (next, ph::CARET_RIGHT, pager.next(), &pager.next_help()),
    ] {
        let resp = if to.is_some() {
            icon_key(ui, at, icon, icon, false)
        } else {
            let icon = line(ui, icon, regular(17.0), mix(ink.face, ink.mark, 0.25));
            put(ui.painter(), Align2::CENTER_CENTER, at, icon);
            let dead = Rect::from_center_size(at, vec2(26.0, 24.0));
            ui.interact(dead, ui.scope_id().with(help), Sense::hover())
        };
        tip(ui, &resp, help);
        if resp.clicked() {
            *asked = to;
        }
    }
    next.x + 13.0
}

pub(super) fn word_key(
    ui: &Ui,
    anchor: Align2,
    at: Pos2,
    word: impl Into<String>,
    id: impl egui::AsIdSalt,
    on: bool,
) -> Response {
    let ink = ink();
    let font = if on { bold(13.0) } else { regular(13.0) };
    let probe = line(ui, word, font, Color32::PLACEHOLDER);
    let rect = anchor.anchor_size(at, vec2(probe.size().x + 14.0, 24.0));
    let resp = ui
        .interact(rect, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if resp.hovered() {
        ui.painter().rect_filled(rect, 6.0, ink.faint);
    }
    let color = if on || resp.hovered() {
        ink.mark
    } else {
        ink.dim
    };
    let min = rect.center() - probe.size() / 2.0;
    ui.painter()
        .galley_with_override_text_color(pos2(min.x.round(), min.y.round()), probe, color);
    if on {
        let y = rect.bottom() - 1.0;
        ui.painter().hline(
            rect.left() + 7.0..=rect.right() - 7.0,
            y,
            Stroke::new(2.0_f32, ink.accent),
        );
    }
    resp
}

pub(super) fn plate_key(
    ui: &Ui,
    anchor: Align2,
    at: Pos2,
    word: impl Into<String>,
    id: impl egui::AsIdSalt,
) -> Response {
    let ink = ink();
    let word = line(ui, word, bold(13.0), ink.dial);
    let rect = anchor.anchor_size(at, vec2(word.size().x + 24.0, 27.0));
    let resp = ui
        .interact(rect, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let fill = if resp.hovered() { ink.accent } else { ink.mark };
    ui.painter().rect_filled(rect, 6.0, fill);
    put(ui.painter(), Align2::CENTER_CENTER, rect.center(), word);
    resp
}

pub(super) fn lamp(p: &Painter, at: Pos2, lit: Option<Color32>) {
    let ink = ink();
    match lit {
        Some(color) => {
            p.circle_filled(at, 5.0, color);
        }
        None => {
            p.circle_stroke(
                at,
                4.25,
                Stroke::new(1.5_f32, mix(ink.face, ink.mark, 0.42)),
            );
        }
    }
}

pub(super) fn field(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    text: &mut String,
    hint: &str,
) -> egui::text_edit::TextEditOutput {
    let ink = ink();
    ui.painter().rect_filled(rect, 4.0, ink.faint);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(5.0, 0.0))));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .min_size(vec2(0.0, rect.height()))
        .font(regular(13.0))
        .text_color(ink.mark)
        .align(egui::Align2::LEFT_CENTER)
        .hint_text(field::hint(hint, regular(13.0), ink.dim))
        .desired_width(rect.width() - 10.0);
    let out = edit.show(&mut child);
    if out.response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(0.5),
            4.0,
            Stroke::new(1.0_f32, ink.accent),
            egui::StrokeKind::Middle,
        );
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Opens {
    Up,
    Down,
}

pub(super) fn picker(
    ui: &Ui,
    resp: &Response,
    opens: Opens,
    options: &[(String, bool)],
    help: impl Fn(usize) -> Option<&'static str>,
) -> Option<usize> {
    let popup = resp.id.with("list");
    if resp.clicked() {
        egui::Popup::toggle_id(ui.ctx(), popup);
    }
    dropdown::keep_open(ui.ctx(), popup);
    if !egui::Popup::is_id_open(ui.ctx(), popup) {
        return None;
    }
    let ink = ink();
    let area = bounds(ui.ctx());
    let width = options
        .iter()
        .map(|(o, _)| {
            line(ui, o.clone(), regular(13.0), Color32::PLACEHOLDER)
                .size()
                .x
        })
        .fold(resp.rect.width() - 24.0, f32::max)
        + 40.0;
    let row_h = 25.0;
    let room = match opens {
        Opens::Up => resp.rect.top() - area.top() - 6.0,
        Opens::Down => area.bottom() - resp.rect.bottom() - 6.0,
    };
    let height = (options.len() as f32 * row_h + 10.0).min(room);
    let x = (resp.rect.right() - width).max(area.left() + 4.0);
    let y = match opens {
        Opens::Up => resp.rect.top() - height - 2.0,
        Opens::Down => resp.rect.bottom() + 2.0,
    };
    let rect = Rect::from_min_size(pos2(x, y), vec2(width, height));
    let mut picked = None;
    let list = egui::Area::new(popup)
        .order(Order::Foreground)
        .fixed_pos(rect.min)
        .show(ui.ctx(), |ui| {
            ui.allocate_rect(rect, Sense::click());
            ui.painter().rect(
                rect,
                8.0,
                ink.dial,
                Stroke::new(1.5_f32, ink.enamel),
                egui::StrokeKind::Middle,
            );
            let inner = rect.shrink(5.0);
            let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            egui::ScrollArea::vertical()
                .scroll_source(dropdown::NO_DRAG)
                .max_height(inner.height())
                .show(&mut inside, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    for (i, (label, current)) in options.iter().enumerate() {
                        let (r, resp) =
                            ui.allocate_exact_size(vec2(inner.width(), row_h), Sense::click());
                        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                        if resp.hovered() {
                            ui.painter().rect_filled(r, 5.0, ink.faint);
                        }
                        let dot = r.left_center() + vec2(11.0, 0.0);
                        if *current {
                            ui.painter().circle_filled(dot, 3.5, ink.accent);
                        }
                        let color = if *current || resp.hovered() {
                            ink.mark
                        } else {
                            ink.dim
                        };
                        put(
                            ui.painter(),
                            Align2::LEFT_CENTER,
                            r.left_center() + vec2(22.0, 0.0),
                            line(ui, label.clone(), regular(13.0), color),
                        );
                        if let Some(help) = help(i) {
                            tip_at(ui, &resp, help, Some(rect));
                        }
                        if resp.clicked() {
                            picked = Some(i);
                        }
                    }
                });
        });
    let away = resp.clicked_elsewhere() && list.response.clicked_elsewhere();
    let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
    if picked.is_some() || away || escape {
        egui::Popup::close_all(ui.ctx());
    }
    picked
}

pub(super) fn picker_key(
    ui: &Ui,
    anchor: Align2,
    at: Pos2,
    value: &str,
    id: impl egui::AsIdSalt,
    max_w: f32,
) -> Response {
    let ink = ink();
    let text = fit(ui, value, regular(13.0), ink.mark, max_w - 28.0);
    let rect = anchor.anchor_size(at, vec2(text.size().x + 30.0, 24.0));
    let resp = ui
        .interact(rect, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if resp.hovered() {
        ui.painter().rect_filled(rect, 6.0, ink.faint);
    }
    put(
        ui.painter(),
        Align2::LEFT_CENTER,
        rect.left_center() + vec2(8.0, 0.0),
        text,
    );
    let tip = rect.right_center() + vec2(-11.0, 2.5);
    ui.painter().add(Shape::convex_polygon(
        vec![tip, tip + vec2(-4.5, -5.5), tip + vec2(4.5, -5.5)],
        ink.accent,
        Stroke::NONE,
    ));
    resp
}

pub(super) fn cap(p: &Painter, at: Pos2, hot: bool) {
    let ink = ink();
    let size = if hot { vec2(6.0, 12.0) } else { vec2(5.0, 9.0) };
    p.rect(
        Rect::from_center_size(at, size),
        1.5,
        ink.accent,
        Stroke::new(1.0_f32, ink.face),
        egui::StrokeKind::Middle,
    );
}
