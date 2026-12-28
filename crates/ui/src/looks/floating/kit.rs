use std::sync::Arc;

use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat, TextWrapping};
use egui::{
    pos2, vec2, Align, Align2, Color32, FontFamily, FontId, Galley, Id, Painter, Rect, Response,
    Sense, Stroke, TextEdit, Ui,
};
use egui_phosphor::regular as ph;

use crate::looks::common::field;
use crate::pages::Pager;

use super::shape::{Blade, PITCH};
use super::theme;

const TIP_DELAY: f64 = 0.7;
const ICON_TIP_DELAY: f64 = 0.15;
const TIP_WIDTH: f32 = 300.0;

pub(crate) const BOLD: &str = "bold";

pub(super) fn medium(size: f32) -> FontId {
    FontId::proportional(size)
}

pub(super) fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

pub(super) type Run<'a> = (&'a str, FontId, Color32);

pub(super) fn line(ui: &Ui, runs: &[Run], width: f32) -> Arc<Galley> {
    let mut job = LayoutJob {
        wrap: TextWrapping {
            max_width: width,
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        },
        ..LayoutJob::default()
    };
    for (text, font, color) in runs {
        let format = TextFormat {
            valign: Align::Center,
            ..TextFormat::simple(font.clone(), *color)
        };
        job.append(text, 0.0, format);
    }
    ui.fonts_mut(|f| f.layout_job(job))
}

pub(super) fn width(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.fonts_mut(|f| {
        f.layout_no_wrap(text.to_owned(), font, Color32::WHITE)
            .size()
            .x
    })
}

pub(super) fn shrink(ui: &Ui, text: &str, size: f32, room: f32, color: Color32) -> Arc<Galley> {
    let size = [size, size - 1.0, size - 2.0]
        .into_iter()
        .find(|s| width(ui, text, medium(*s)) <= room)
        .unwrap_or(size - 2.0);
    line(ui, &[(text, medium(size), color)], room)
}

pub(super) fn wrap(ui: &Ui, text: &str, size: f32, room: f32) -> Vec<String> {
    let galley = ui.fonts_mut(|f| f.layout(text.to_owned(), medium(size), Color32::WHITE, room));
    galley
        .rows
        .iter()
        .map(|row| row.text().trim().to_string())
        .filter(|row| !row.is_empty())
        .collect()
}

pub(super) fn left(painter: &Painter, rect: Rect, galley: Arc<Galley>) -> Rect {
    let pos = pos2(rect.min.x, rect.center().y - galley.size().y / 2.0);
    let size = galley.size();
    painter.galley(pos, galley, theme::text());
    Rect::from_min_size(pos, size)
}

pub(super) fn right(painter: &Painter, rect: Rect, galley: Arc<Galley>) -> Rect {
    let size = galley.size();
    let pos = pos2(rect.max.x - size.x, rect.center().y - size.y / 2.0);
    painter.galley(pos, galley, theme::text());
    Rect::from_min_size(pos, size)
}

pub(super) fn middle(painter: &Painter, rect: Rect, galley: Arc<Galley>) {
    let pos = rect.center() - galley.size() / 2.0;
    painter.galley(pos, galley, theme::text());
}

pub(super) fn hit(ui: &Ui, rect: Rect, id: Id) -> Response {
    ui.interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn surface_height_id() -> Id {
    Id::unique("surface-height")
}

pub(crate) fn note_surface_height(ctx: &egui::Context, height: f32) {
    ctx.data_mut(|d| d.insert_temp(surface_height_id(), height));
}

pub(super) fn tip(ui: &Ui, response: &Response, text: &str) {
    tip_after(ui, response, text, TIP_DELAY);
}

fn tip_after(ui: &Ui, response: &Response, text: &str, delay: f64) {
    if !response.hovered() || text.is_empty() {
        return;
    }
    let ctx = ui.ctx();
    let now = ctx.input(|i| i.time);
    let since_id = Id::unique("tip-since");
    let since = ctx.data(|d| d.get_temp::<(Id, f64, f64)>(since_id));
    let started = match since {
        Some((id, started, seen)) if id == response.id && now - seen < 0.5 => started,
        _ => now,
    };
    let started = if response.clicked() {
        f64::INFINITY
    } else {
        started
    };
    ctx.data_mut(|d| d.insert_temp(since_id, (response.id, started, now)));
    if started.is_infinite() {
        return;
    }
    if now - started < delay {
        let left = delay - (now - started);
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left + 0.01));
        return;
    }
    let height = ctx
        .data(|d| d.get_temp::<f32>(surface_height_id()))
        .unwrap_or(400.0);
    let bounds = Rect::from_min_size(egui::Pos2::ZERO, vec2(ctx.content_rect().width(), height));
    let above = response.rect.top() > height / 2.0;
    let (pos, pivot) = if above {
        (
            response.rect.center_top() - vec2(0.0, 5.0),
            Align2::CENTER_BOTTOM,
        )
    } else {
        (
            response.rect.center_bottom() + vec2(0.0, 5.0),
            Align2::CENTER_TOP,
        )
    };
    egui::Area::new(Id::unique("tip"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .fixed_pos(pos)
        .pivot(pivot)
        .constrain_to(bounds.shrink(2.0))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(theme::accent())
                .stroke(Stroke::new(1.0_f32, theme::ink()))
                .corner_radius(10.0)
                .inner_margin(egui::Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.set_max_width(TIP_WIDTH);
                    let color = theme::on(theme::accent());
                    ui.label(egui::RichText::new(text).font(medium(14.0)).color(color));
                });
        });
}

pub(super) fn icon_button(
    ui: &Ui,
    rect: Rect,
    id: Id,
    icon: &str,
    tooltip: &str,
    live: bool,
) -> bool {
    if !live {
        let response = ui.interact(rect, id, Sense::hover());
        draw_icon(
            ui.painter(),
            rect,
            icon,
            17.0,
            theme::faint().gamma_multiply(0.6),
        );
        tip_after(ui, &response, tooltip, ICON_TIP_DELAY);
        return false;
    }
    let response = hit(ui, rect, id);
    let color = if response.hovered() {
        let radius = rect.height().min(rect.width()) / 2.0;
        ui.painter()
            .circle_filled(rect.center(), radius - 1.0, theme::accent());
        theme::on(theme::accent())
    } else {
        theme::text()
    };
    draw_icon(ui.painter(), rect, icon, 17.0, color);
    tip_after(ui, &response, tooltip, ICON_TIP_DELAY);
    response.clicked()
}

pub(super) fn draw_icon(painter: &Painter, rect: Rect, icon: &str, size: f32, color: Color32) {
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        medium(size),
        color,
    );
}

pub(super) struct Key<'a> {
    pub(super) id: Id,
    pub(super) icon: Option<&'a str>,
    pub(super) text: &'a str,
    pub(super) tip: &'a str,
    pub(super) active: bool,
}

pub(super) fn key(ui: &Ui, blade: &Blade, key: &Key) -> bool {
    let response = hit(ui, blade.rect(), key.id);
    let (fill, color) = match (key.active, response.hovered()) {
        (true, _) => (theme::raised().gamma_multiply(alpha()), theme::accent()),
        (false, true) => (theme::raised().gamma_multiply(alpha()), theme::text()),
        (false, false) => (theme::ink(), theme::dim()),
    };
    blade.paint(ui.painter(), fill, theme::rim());
    let icon = key.icon.map_or_default(|i| format!("{i}  "));
    let runs = [
        (icon.as_str(), medium(15.0), color),
        (key.text, medium(15.0), color),
    ];
    let rect = blade.inner();
    let galley = line(ui, &runs, rect.width() + 4.0);
    middle(ui.painter(), rect, galley);
    tip(ui, &response, key.tip);
    response.clicked()
}

pub(super) fn pager(ui: &Ui, blade: &Blade, pager: &Pager, asked: &mut Option<usize>) {
    blade.paint(ui.painter(), theme::ink(), theme::rim());
    let rect = blade.rect().shrink2(vec2(3.0, 0.0));
    let id = Id::unique("pager");
    let (back, next) = (
        rect.with_max_x(rect.min.x + 28.0),
        rect.with_min_x(rect.max.x - 28.0),
    );
    let range = pager.range();
    let runs = [(range.as_str(), medium(15.0), theme::text())];
    let words = rect.with_min_x(back.max.x).with_max_x(next.min.x);
    middle(ui.painter(), words, line(ui, &runs, words.width() + 4.0));
    for (spot, icon, to, help) in [
        (back, ph::CARET_LEFT, pager.back(), "Previous page"),
        (next, ph::CARET_RIGHT, pager.next(), &pager.next_help()),
    ] {
        if icon_button(ui, spot, id.with(icon), icon, help, to.is_some()) {
            *asked = to;
        }
    }
}

pub(super) fn alpha() -> f32 {
    f32::from(theme::ink().a()) / 255.0
}

pub(super) fn options<T: Copy + PartialEq>(
    ui: &Ui,
    rect: Rect,
    id: Id,
    choices: &[(T, &str, &str)],
    current: T,
) -> Option<T> {
    let font = medium(14.0);
    let widths: Vec<f32> = choices
        .iter()
        .map(|(_, label, _)| width(ui, label, font.clone()) + 14.0)
        .collect();
    let total: f32 = widths.iter().sum();
    let squeeze = (rect.width() / total).min(1.0);
    let mut x = rect.max.x - total * squeeze;
    let mut picked = None;
    for (i, ((value, label, help), w)) in choices.iter().zip(widths).enumerate() {
        let cell = Rect::from_min_size(pos2(x, rect.min.y), vec2(w * squeeze, rect.height()));
        x += w * squeeze;
        let response = hit(ui, cell, id.with(i));
        let chosen = *value == current;
        let color = if chosen {
            let pill = cell.shrink2(vec2(1.0, 4.0));
            ui.painter()
                .rect_filled(pill, pill.height() / 2.0, theme::accent());
            theme::on(theme::accent())
        } else if response.hovered() {
            theme::text()
        } else {
            theme::dim()
        };
        let galley = line(ui, &[(label, font.clone(), color)], cell.width());
        middle(ui.painter(), cell, galley);
        tip(ui, &response, help);
        if response.clicked() && !chosen {
            picked = Some(*value);
        }
    }
    picked
}

pub(super) struct Field<'a> {
    pub(super) id: Id,
    pub(super) hint: &'a str,
    pub(super) align: Align,
    pub(super) color: Color32,
    pub(super) secret: bool,
}

pub(super) fn field(ui: &mut Ui, rect: Rect, value: &mut String, field: &Field) -> Response {
    let well = rect.shrink2(vec2(0.0, 4.0));
    let focused = ui.memory(|m| m.has_focus(field.id));
    let hovered = ui.rect_contains_pointer(well);
    let fill = if focused || hovered { 0.16 } else { 0.07 };
    ui.painter()
        .rect_filled(well, 5.0, theme::text().gamma_multiply(fill));
    if focused {
        ui.painter().rect_stroke(
            well,
            5.0,
            Stroke::new(1.0_f32, theme::accent()),
            egui::StrokeKind::Middle,
        );
    }
    let response = ui.put(
        rect.shrink2(vec2(5.0, 4.0)),
        TextEdit::singleline(value)
            .id(field.id)
            .frame(egui::Frame::NONE)
            .font(medium(15.0))
            .text_color(field.color)
            .hint_text(field::hint(field.hint, medium(15.0), theme::faint()))
            .align(egui::Align2([field.align, egui::Align::Center]))
            .password(field.secret)
            .desired_width(rect.width() - 10.0),
    );
    select_all_on_first_click(ui, &response, value);
    response
}

fn select_all_on_first_click(ui: &Ui, response: &Response, value: &str) {
    let fresh = Id::unique("field-fresh");
    if response.gained_focus() {
        ui.data_mut(|d| d.insert_temp(fresh, response.id));
    }
    if response.clicked() && ui.data(|d| d.get_temp::<Id>(fresh)) == Some(response.id) {
        ui.data_mut(|d| d.remove::<Id>(fresh));
        if let Some(mut state) = TextEdit::load_state(ui.ctx(), response.id) {
            let all = CCursorRange::two(CCursor::new(0), CCursor::new(value.chars().count()));
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), response.id);
        }
    }
}

pub(super) fn switch(ui: &Ui, rect: Rect, id: Id, on: &mut bool) -> bool {
    let response = hit(ui, rect, id);
    if response.clicked() {
        *on = !*on;
    }
    let track = Rect::from_center_size(pos2(rect.max.x - 17.0, rect.center().y), vec2(34.0, 18.0));
    let k = ui.ctx().animate_bool_with_time(id, *on, 0.1);
    let fill = super::shape::tint(theme::raised(), theme::accent(), k);
    ui.painter().rect_filled(track, 9.0, fill);
    if !*on {
        ui.painter().rect_stroke(
            track,
            9.0,
            Stroke::new(1.0_f32, theme::faint()),
            egui::StrokeKind::Middle,
        );
    }
    let x = egui::lerp(track.left() + 9.0..=track.right() - 9.0, k);
    let knob = if *on {
        theme::on(theme::accent())
    } else {
        theme::dim()
    };
    ui.painter()
        .circle_filled(pos2(x, track.center().y), 6.0, knob);
    response.clicked()
}

pub(super) struct Slid {
    pub(super) moved: bool,
    pub(super) settled: bool,
}

pub(super) fn slider(
    ui: &Ui,
    rect: Rect,
    id: Id,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    paint_track: impl Fn(&Painter, Rect),
) -> Slid {
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let track = Rect::from_center_size(rect.center(), vec2(rect.width() - 14.0, 6.0));
    let (low, high) = (*range.start(), *range.end());
    let mut moved = false;
    if response.dragged() || response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let at = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
            let next = low + (high - low) * at;
            moved = (next - *value).abs() > f32::EPSILON;
            *value = next;
        }
    }
    paint_track(ui.painter(), track);
    let at = ((*value - low) / (high - low)).clamp(0.0, 1.0);
    let knob = pos2(track.left() + track.width() * at, track.center().y);
    let radius = if response.hovered() || response.dragged() {
        8.0
    } else {
        7.0
    };
    ui.painter().circle(
        knob,
        radius,
        theme::accent(),
        Stroke::new(2.0_f32, theme::on(theme::accent())),
    );
    Slid {
        moved,
        settled: response.drag_stopped() || response.clicked(),
    }
}

pub(super) fn plain_track(at: f32) -> impl Fn(&Painter, Rect) {
    move |painter, track| {
        painter.rect_filled(track, 3.0, theme::text().gamma_multiply(0.2));
        let filled = track.with_max_x(track.left() + track.width() * at.clamp(0.0, 1.0));
        painter.rect_filled(filled, 3.0, theme::accent().gamma_multiply(0.7));
    }
}

pub(super) fn capsule(ui: &Ui, center: egui::Pos2, runs: &[Run], id: Id, opens: bool) -> Response {
    let galley = line(ui, runs, ui.max_rect().width() - 60.0);
    let rect = Rect::from_center_size(
        center,
        vec2(galley.size().x + 34.0, PITCH - super::shape::GAP),
    );
    solid(ui.ctx(), rect);
    let response = if opens {
        hit(ui, rect, id)
    } else {
        ui.interact(rect, id, Sense::hover())
    };
    let fill = if opens && response.hovered() {
        theme::raised().gamma_multiply(alpha())
    } else {
        theme::ink()
    };
    let rounding = rect.height() / 2.0;
    let shadow = egui::epaint::Shadow {
        offset: [0, 0],
        blur: 8,
        spread: 1,
        color: Color32::from_black_alpha((90.0 * alpha()) as u8),
    };
    ui.painter().add(shadow.as_shape(rect, rounding));
    ui.painter().rect(
        rect,
        rounding,
        fill,
        Stroke::new(1.0_f32, theme::rim()),
        egui::StrokeKind::Middle,
    );
    middle(ui.painter(), rect, galley);
    response
}

fn solid_id() -> Id {
    Id::unique("solid-parts")
}

pub(crate) fn solid(ctx: &egui::Context, rect: Rect) {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<Rect>>(solid_id())
            .push(rect);
    });
}

pub(crate) fn take_solid(ctx: &egui::Context) -> Vec<Rect> {
    ctx.data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<Vec<Rect>>(solid_id())))
}
