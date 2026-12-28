use std::sync::{Arc, LazyLock};

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Galley, Id,
    LayerId, Layout, Order, Pos2, Rect, Response, Sense, Stroke, TextEdit, Ui, UiBuilder,
};
use egui_phosphor::regular as ph;

use super::theme::active;
use crate::looks::common::{field, icons};
use crate::pages::Pager;

pub(super) const PAD: f32 = 14.0;
pub(super) const ROW: f32 = 26.0;
pub(super) const RADIUS: u8 = 4;
const CONTROL_H: f32 = 24.0;

static STRONG: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("strong".into()));
static NUMERALS: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("numerals".into()));

pub(super) fn body(size: f32) -> FontId {
    FontId::proportional(size)
}

pub(super) fn strong(size: f32) -> FontId {
    FontId::new(size, STRONG.clone())
}

pub(super) fn numerals(size: f32) -> FontId {
    FontId::new(size, NUMERALS.clone())
}

pub(super) fn configure_style(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    let mut style = (*ctx.global_style()).clone();
    style.interaction.selectable_labels = false;
    style.spacing.item_spacing = vec2(8.0, 6.0);
    style.spacing.interact_size.y = 24.0;
    style.visuals.window_corner_radius = 6.0.into();
    style.visuals.menu_corner_radius = 6.0.into();
    ctx.set_global_style(style);
}

pub(crate) fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    icons::add_font(&mut fonts, egui_phosphor::Variant::Regular, 0.038);
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let faces: [(&str, &'static [u8], FontFamily); 3] = [
        (
            "barlow-medium",
            include_bytes!("fonts/BarlowSemiCondensed-Medium.ttf"),
            FontFamily::Proportional,
        ),
        (
            "barlow-semibold",
            include_bytes!("fonts/BarlowSemiCondensed-SemiBold.ttf"),
            STRONG.clone(),
        ),
        (
            "barlow-numerals",
            include_bytes!("fonts/BarlowCondensed-Bold.ttf"),
            NUMERALS.clone(),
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

pub(super) fn line(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = TextWrapping::truncate_at_width(max_width.max(1.0));
    ui.fonts_mut(|f| f.layout_job(job))
}

pub(super) fn put(ui: &Ui, at: Pos2, anchor: Align2, galley: Arc<Galley>) -> Rect {
    let rect = anchor.anchor_size(at, galley.size());
    ui.painter().galley(rect.min, galley, Color32::PLACEHOLDER);
    rect
}

pub(super) fn write(
    ui: &Ui,
    at: Pos2,
    anchor: Align2,
    text: &str,
    font: FontId,
    color: Color32,
) -> Rect {
    put(ui, at, anchor, line(ui, text, font, color, f32::INFINITY))
}

pub(super) fn baseline(ui: &Ui, font: FontId) -> f32 {
    line(ui, "1", font, Color32::WHITE, f32::INFINITY)
        .mesh_bounds
        .bottom()
}

pub(super) fn paragraph(ui: &mut Ui, text: &str, size: f32, color: Color32) -> Response {
    let width = ui.available_width();
    let galley = ui
        .painter()
        .layout(text.to_owned(), body(size), color, width);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, color);
    response
}

pub(super) fn region<R>(
    ui: &mut Ui,
    rect: Rect,
    layout: Layout,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
    add(&mut child)
}

pub(super) fn row<R>(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui, Rect) -> R) -> R {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    add(ui, rect)
}

pub(super) fn rtl(ui: &mut Ui, rect: Rect, gap: f32, add: impl FnOnce(&mut Ui)) {
    region(ui, rect, Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = gap;
        add(ui);
    });
}

pub(super) fn ltr(ui: &mut Ui, rect: Rect, gap: f32, add: impl FnOnce(&mut Ui)) {
    region(ui, rect, Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = gap;
        add(ui);
    });
}

fn surface_id() -> Id {
    Id::unique("surface-rect")
}

pub(crate) fn remember_surface(ctx: &egui::Context, rect: Rect) {
    ctx.data_mut(|d| d.insert_temp(surface_id(), rect));
}

pub(super) trait Explain {
    fn tip(self, text: impl AsRef<str>) -> Self;
}

impl Explain for Response {
    fn tip(self, text: impl AsRef<str>) -> Self {
        let muted = Id::unique("muted-tip");
        let was_clicked = self.ctx.data(|d| d.get_temp::<Id>(muted)) == Some(self.id);
        if self.clicked() {
            self.ctx.data_mut(|d| d.insert_temp(muted, self.id));
        } else if !self.contains_pointer() {
            if was_clicked {
                self.ctx.data_mut(|d| d.remove::<Id>(muted));
            }
        } else if !was_clicked && !self.dragged() && !text.as_ref().is_empty() {
            draw_tip(&self.ctx, self.rect, text.as_ref());
        }
        self
    }
}

fn draw_tip(ctx: &egui::Context, anchor: Rect, text: &str) {
    const EDGE: f32 = 4.0;
    let bounds = ctx
        .data(|d| d.get_temp::<Rect>(surface_id()))
        .unwrap_or_else(|| ctx.content_rect())
        .shrink(EDGE);
    let theme = active();
    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("tip")));
    let galley = painter.layout(text.to_owned(), body(13.5), theme.on_tip, 340.0);
    let size = galley.size() + vec2(16.0, 8.0);
    let below = anchor.bottom() + EDGE;
    let above = anchor.top() - EDGE - size.y;
    let y = if below + size.y <= bounds.bottom() || above < bounds.top() {
        below.min(bounds.bottom() - size.y).max(bounds.top())
    } else {
        above
    };
    let x = (anchor.center().x - size.x / 2.0)
        .min(bounds.right() - size.x)
        .max(bounds.left());
    let rect = Rect::from_min_size(pos2(x, y), size);
    painter.rect(
        rect,
        RADIUS,
        theme.tip,
        Stroke::new(1.0_f32, theme.overlay_stroke),
        egui::StrokeKind::Middle,
    );
    painter.galley(rect.min + vec2(8.0, 4.0), galley, theme.on_tip);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tone {
    Plain,
    Loud,
}

pub(super) fn button(ui: &mut Ui, label: &str, tone: Tone) -> Response {
    let theme = active();
    let font = strong(14.0);
    let size = line(ui, label, font.clone(), theme.ink, f32::INFINITY).size();
    let (rect, response) =
        ui.allocate_exact_size(vec2(size.x + 20.0, CONTROL_H + 2.0), Sense::click());
    let lit = response.hovered();
    let (fill, ink) = match tone {
        Tone::Loud => (if lit { theme.ink } else { theme.picked }, theme.on_picked),
        Tone::Plain => (theme.key(lit), theme.ink),
    };
    ui.painter().rect_filled(rect, RADIUS, fill);
    write(ui, rect.center(), Align2::CENTER_CENTER, label, font, ink);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub(super) fn icon(ui: &mut Ui, glyph: &str, size: f32, color: Color32, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(size + 8.0, size + 8.0), sense);
    let theme = active();
    let lit = enabled && response.hovered();
    if lit {
        ui.painter().rect_filled(rect, RADIUS, theme.key(true));
    }
    let color = if lit { theme.ink } else { color };
    write(
        ui,
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        body(size),
        color,
    );
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

pub(super) fn pager(ui: &mut Ui, rect: Rect, pager: &Pager) -> Option<usize> {
    let theme = active();
    let widest = line(ui, &pager.widest(), strong(14.0), theme.ink, f32::INFINITY);
    let reach = widest.size().x / 2.0 + 20.0;
    let range = pager.range();
    write(
        ui,
        rect.center(),
        Align2::CENTER_CENTER,
        &range,
        strong(14.0),
        theme.ink,
    );
    let mut asked = None;
    for (dx, glyph, to, tip) in [
        (-reach, ph::CARET_LEFT, pager.back(), "Previous page"),
        (reach, ph::CARET_RIGHT, pager.next(), &pager.next_help()),
    ] {
        let cell = Rect::from_center_size(rect.center() + vec2(dx, 0.0), vec2(24.0, 24.0));
        let color = if to.is_some() { theme.dim } else { theme.faint };
        let resp = region(ui, cell, Layout::left_to_right(Align::Center), |ui| {
            icon(ui, glyph, 16.0, color, to.is_some())
        });
        if resp.tip(tip).clicked() {
            asked = to;
        }
    }
    asked
}

pub(super) fn choices<T: PartialEq + Clone>(
    ui: &mut Ui,
    value: &mut T,
    options: impl IntoIterator<Item = (T, impl AsRef<str>, impl AsRef<str>)>,
) -> bool {
    choices_or(ui, value, None, options)
}

pub(super) fn choices_or<T: PartialEq + Clone>(
    ui: &mut Ui,
    value: &mut T,
    neutral: Option<&T>,
    options: impl IntoIterator<Item = (T, impl AsRef<str>, impl AsRef<str>)>,
) -> bool {
    let theme = active();
    let mut changed = false;
    let options: Vec<_> = options.into_iter().collect();
    let last = options.len().saturating_sub(1);
    let spacing = std::mem::replace(&mut ui.spacing_mut().item_spacing.x, 1.0);
    for (i, (option, label, tip)) in options.into_iter().enumerate() {
        let picked = *value == option;
        let font = if picked { strong(13.5) } else { body(13.5) };
        let width = line(ui, label.as_ref(), strong(13.5), theme.ink, f32::INFINITY)
            .size()
            .x;
        let (rect, response) =
            ui.allocate_exact_size(vec2(width + 16.0, CONTROL_H), Sense::click());
        let side = |on: bool| if on { RADIUS } else { 0 };
        let rounding = CornerRadius {
            nw: side(i == 0),
            sw: side(i == 0),
            ne: side(i == last),
            se: side(i == last),
        };
        let (fill, ink) = if picked && neutral == Some(&option) {
            (theme.key(true), theme.ink)
        } else if picked {
            (theme.picked, theme.on_picked)
        } else if response.hovered() {
            (theme.key(true), theme.ink)
        } else {
            (theme.key(false), theme.dim)
        };
        ui.painter().rect_filled(rect, rounding, fill);
        write(
            ui,
            rect.center(),
            Align2::CENTER_CENTER,
            label.as_ref(),
            font,
            ink,
        );
        let response = response.on_hover_cursor(CursorIcon::PointingHand).tip(tip);
        if response.clicked() && !picked {
            *value = option;
            changed = true;
        }
    }
    ui.spacing_mut().item_spacing.x = spacing;
    ui.add_space((spacing - 1.0).max(0.0));
    changed
}

pub(super) fn paint_tick(ui: &Ui, center: Pos2, on: bool, lit: bool) {
    let theme = active();
    let rect = Rect::from_center_size(center, vec2(16.0, 16.0));
    if on {
        ui.painter().rect_filled(rect, 3.0, theme.picked);
        let mark = [
            rect.min + vec2(4.0, 8.2),
            rect.min + vec2(7.0, 11.2),
            rect.min + vec2(12.2, 5.0),
        ];
        ui.painter().add(egui::Shape::line(
            mark.to_vec(),
            Stroke::new(2.0_f32, theme.on_picked),
        ));
    } else {
        ui.painter().rect(
            rect.shrink(0.5),
            3.0,
            theme.well,
            Stroke::new(1.0_f32, if lit { theme.ink } else { theme.faint }),
            egui::StrokeKind::Middle,
        );
    }
}

pub(super) fn tick_width(ui: &Ui, label: &str) -> f32 {
    let text = line(ui, label, body(14.5), Color32::WHITE, f32::INFINITY);
    16.0 + if label.is_empty() { 0.0 } else { 8.0 } + text.size().x
}

pub(super) fn tick(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let theme = active();
    let galley = line(ui, label, body(14.5), theme.ink, f32::INFINITY);
    let (rect, mut response) =
        ui.allocate_exact_size(vec2(tick_width(ui, label), CONTROL_H), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    paint_tick(
        ui,
        pos2(rect.left() + 8.0, rect.center().y),
        *on,
        response.hovered(),
    );
    put(ui, rect.right_center(), Align2::RIGHT_CENTER, galley);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub(super) struct Field<'a> {
    pub(super) hint: &'a str,
    pub(super) width: f32,
    pub(super) align: Align,
    pub(super) password: bool,
}

pub(super) fn number(hint: &str) -> Field<'_> {
    Field {
        hint,
        width: 52.0,
        align: Align::Center,
        password: false,
    }
}

impl Field<'_> {
    pub(super) fn show(self, ui: &mut Ui, text: &mut String) -> Response {
        let theme = active();
        let (rect, _) = ui.allocate_exact_size(vec2(self.width, CONTROL_H - 1.0), Sense::hover());
        let under = ui.painter().add(egui::Shape::Noop);
        let inner = rect.shrink2(vec2(6.0, 0.0));
        let layout = Layout::centered_and_justified(egui::Direction::TopDown);
        let edit = TextEdit::singleline(text)
            .frame(egui::Frame::NONE)
            .font(body(14.5))
            .text_color(theme.ground_ink)
            .hint_text(field::hint(self.hint, body(13.5), theme.ground_faint))
            .password(self.password)
            .align(egui::Align2([self.align, egui::Align::Center]))
            .min_size(vec2(0.0, rect.height()))
            .desired_width(inner.width());
        let response = region(ui, inner, layout, |ui| ui.add(edit));
        let edge = if response.has_focus() {
            theme.ground_ink
        } else if response.hovered() {
            theme.ground_dim
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().set(
            under,
            egui::epaint::RectShape::new(
                rect.shrink(0.5),
                RADIUS,
                theme.well,
                Stroke::new(1.0_f32, edge),
                egui::StrokeKind::Middle,
            ),
        );
        response
    }
}

pub(super) fn slider(
    ui: &mut Ui,
    width: f32,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    paint_track: impl FnOnce(&Ui, Rect, f32),
) -> Response {
    const KNOB: f32 = 7.0;
    let theme = active();
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, CONTROL_H), Sense::drag());
    let track = Rect::from_center_size(rect.center(), vec2(width, 6.0));
    let travel = track.x_range().shrink(KNOB);
    if let Some(at) = response.interact_pointer_pos() {
        let t = ((at.x - travel.min) / travel.span()).clamp(0.0, 1.0);
        let next = egui::lerp(range.clone(), t);
        if (next - *value).abs() > f32::EPSILON {
            *value = next;
            response.mark_changed();
        }
    }
    let t = ((*value - range.start()) / (range.end() - range.start())).clamp(0.0, 1.0);
    let knob = pos2(egui::lerp(travel, t), track.center().y);
    paint_track(ui, track, knob.x);
    let lit = response.hovered() || response.dragged();
    ui.painter().circle(
        knob,
        if lit { KNOB + 1.0 } else { KNOB },
        theme.ink,
        Stroke::new(2.0_f32, theme.well),
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub(super) fn plain_track(ui: &Ui, track: Rect, knob: f32) {
    let theme = active();
    ui.painter().rect_filled(track, 3.0, theme.well);
    ui.painter()
        .rect_filled(track.with_max_x(knob), 3.0, theme.dim);
}

pub(super) fn hairline(ui: &mut Ui, above: f32, below: f32) {
    ui.add_space(above);
    row(ui, 1.0, |ui, rect| {
        ui.painter()
            .rect_filled(rect, 0.0, active().overlay_stroke.gamma_multiply(0.6));
    });
    ui.add_space(below);
}
