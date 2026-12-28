use egui::{
    pos2, vec2, Align, Color32, CursorIcon, Id, LayerId, Order, Pos2, Rect, Response, Sense,
    Stroke, TextEdit, Ui, UiBuilder, Vec2,
};
use egui_phosphor::regular as ph;

use super::paint::{
    band, body, caps, diamond, fade_line, galley, glow, paragraph, plate, put, socket, text, Socket,
};
use super::theme::{accent_gold, bronze, faint, ground, header_bg, ink, mix, muted};
use crate::looks::common::{dropdown, field};
use crate::pages::Pager;

pub(super) const ROW: f32 = 24.0;
const TIP_DELAY: f64 = 0.3;

pub(super) fn surface_rect(ctx: &egui::Context) -> Rect {
    ctx.data(|d| d.get_temp::<Rect>(Id::unique("surface-rect")))
        .unwrap_or_else(|| ctx.content_rect())
}

pub(crate) fn set_surface_rect(ctx: &egui::Context, rect: Rect) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("surface-rect"), rect));
}

pub(super) fn lingering(ui: &Ui, resp: &Response) -> bool {
    let quiet = ui.input(|i| i.pointer.any_down()) || egui::Popup::is_any_open(ui.ctx());
    if quiet || !ui.is_enabled() || !resp.contains_pointer() {
        return false;
    }
    let ctx = ui.ctx();
    let now = ui.input(|i| i.time);
    let since = ctx.data_mut(|d| {
        let slot = d.get_temp_mut_or_insert_with(Id::unique("tip-since"), || (resp.id, now));
        if slot.0 != resp.id {
            *slot = (resp.id, now);
        }
        slot.1
    });
    let left = TIP_DELAY - (now - since);
    if left > 0.0 {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
    }
    left <= 0.0
}

pub(super) fn tip(ui: &Ui, resp: &Response, words: &str) {
    if !lingering(ui, resp) {
        return;
    }
    let ctx = ui.ctx();
    let bounds = surface_rect(ctx).shrink(8.0);
    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("tip")));
    let galley = paragraph(&painter, words, body(14.0), ink(), 300.0, Align::Min);
    let size = galley.size() + vec2(22.0, 14.0);
    let x = (resp.rect.center().x - size.x / 2.0)
        .min(bounds.right() - size.x)
        .max(bounds.left());
    let below = resp.rect.bottom() + 6.0;
    let y = if below + size.y <= bounds.bottom() {
        below
    } else {
        (resp.rect.top() - 6.0 - size.y).max(bounds.top())
    };
    let rect = Rect::from_min_size(pos2(x, y).round(), size);
    float_plate(&painter, rect);
    painter.galley(rect.min + vec2(11.0, 7.0), galley, ink());
}

pub(super) fn float_plate(painter: &egui::Painter, rect: Rect) {
    let shade = Color32::from_black_alpha(90);
    painter.rect_filled(rect.expand(3.0).translate(vec2(0.0, 2.0)), 5.0, shade);
    let fill = mix(header_bg(), Color32::BLACK, 0.25);
    plate(painter, rect, 5.0, fill, Stroke::new(1.0_f32, bronze()));
}

fn pressable(ui: &Ui, resp: &Response) -> Color32 {
    if !ui.is_enabled() {
        return faint();
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        return mix(accent_gold(), Color32::WHITE, 0.2);
    }
    muted()
}

pub(super) fn icon_button(ui: &mut Ui, icon: &str, hint: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    let color = pressable(ui, &resp);
    let g = galley(ui.painter(), icon, body(17.0), color, 40.0);
    ui.painter()
        .galley((rect.center() - g.size() / 2.0).round(), g, color);
    tip(ui, &resp, hint);
    resp
}

pub(super) fn pager(ui: &Ui, rect: Rect, pager: &Pager, asked: &mut Option<usize>) -> f32 {
    let color = mix(ink(), accent_gold(), 0.45);
    let widest = galley(ui.painter(), &pager.widest(), caps(16.0), color, 300.0);
    let mid = rect.bottom() - 15.0;
    let back = Rect::from_center_size(pos2(rect.left() + 7.0, mid), Vec2::splat(24.0));
    let next = back.translate(vec2(widest.size().x + 28.0, 0.0));
    let at = pos2(
        f32::midpoint(back.right(), next.left()),
        rect.bottom() - 10.0,
    );
    let range = pager.range();
    text(ui.painter(), at, Align::Center, &range, caps(16.0), color);
    for (cell, icon, to, hint) in [
        (back, ph::CARET_LEFT, pager.back(), "Previous page"),
        (next, ph::CARET_RIGHT, pager.next(), &pager.next_help()),
    ] {
        let sense = if to.is_some() {
            Sense::click()
        } else {
            Sense::hover()
        };
        let resp = ui.interact(cell, ui.scope_id().with(icon), sense);
        let color = if to.is_some() {
            pressable(ui, &resp)
        } else {
            faint().gamma_multiply(0.6)
        };
        let at = pos2(cell.center().x, mid + 6.0);
        text(ui.painter(), at, Align::Center, icon, body(17.0), color);
        tip(ui, &resp, hint);
        if resp.clicked() {
            *asked = to;
        }
    }
    next.right()
}

pub(super) fn word_width(ui: &Ui, icon: bool, word: &str) -> f32 {
    let g = galley(ui.painter(), word, caps(15.0), ink(), f32::INFINITY);
    g.size().x + if icon { 20.0 } else { 0.0 } + 4.0
}

pub(super) fn word_button(ui: &mut Ui, icon: Option<&str>, word: &str) -> Response {
    let lead = if icon.is_some() { 20.0 } else { 0.0 };
    let size = vec2(word_width(ui, icon.is_some(), word), ROW);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let color = pressable(ui, &resp);
    let base = rect.center().y + 5.0;
    if let Some(icon) = icon {
        let at = pos2(rect.left() + 2.0, base + 1.0);
        text(ui.painter(), at, Align::Min, icon, body(15.0), color);
    }
    let at = pos2(rect.left() + 2.0 + lead, base);
    text(ui.painter(), at, Align::Min, word, caps(15.0), color);
    if resp.hovered() {
        fade_line(ui.painter(), rect.x_range(), base + 5.0, accent_gold());
    }
    resp
}

pub(super) fn seal_button(ui: &mut Ui, word: &str, strong: bool) -> Response {
    let gold = accent_gold();
    let g = galley(ui.painter(), word, caps(15.0), ink(), f32::INFINITY);
    let size = vec2(g.size().x + 26.0, ROW);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hot = resp.hovered();
    if hot {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let (fill, line, color) = match (strong, hot) {
        (true, false) => (gold, gold, mix(ground(), Color32::BLACK, 0.4)),
        (true, true) => (
            mix(gold, Color32::WHITE, 0.25),
            gold,
            mix(ground(), Color32::BLACK, 0.4),
        ),
        (false, true) => (mix(header_bg(), gold, 0.22), gold, gold),
        (false, false) => (header_bg(), bronze(), mix(ink(), gold, 0.4)),
    };
    let rect = rect.shrink2(vec2(0.5, 0.5));
    plate(ui.painter(), rect, 5.0, fill, Stroke::new(1.0_f32, line));
    let at = pos2(rect.center().x, rect.center().y + 5.0);
    text(ui.painter(), at, Align::Center, word, caps(15.0), color);
    resp
}

pub(super) fn segments<T: PartialEq + Clone>(
    ui: &mut Ui,
    salt: &str,
    options: &[(T, &str)],
    value: &mut T,
    hints: impl Fn(&T) -> Option<&'static str>,
) -> bool {
    const PAD: f32 = 9.0;
    let words: Vec<_> = options
        .iter()
        .map(|(_, word)| galley(ui.painter(), word, caps(14.5), ink(), f32::INFINITY))
        .collect();
    let total: f32 = words.iter().map(|g| g.size().x + 2.0 * PAD).sum();
    let (rect, _) = ui.allocate_exact_size(vec2(total, ROW), Sense::hover());
    let mut x = rect.left();
    let mut changed = false;
    for ((option, word), g) in options.iter().zip(words) {
        let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(g.size().x + 2.0 * PAD, ROW));
        x = cell.right();
        let resp = ui.interact(cell, ui.scope_id().with((salt, word)), Sense::click());
        if resp.clicked() && *value != *option {
            *value = option.clone();
            changed = true;
        }
        let on = *value == *option;
        let color = if on {
            accent_gold()
        } else {
            pressable(ui, &resp)
        };
        let base = pos2(cell.center().x, cell.center().y + 5.0);
        if on {
            let c = pos2(cell.center().x, base.y + 5.0);
            fade_line(ui.painter(), cell.x_range(), c.y, accent_gold());
            diamond(
                ui.painter(),
                c + vec2(0.0, 0.5),
                2.6,
                accent_gold(),
                Stroke::NONE,
            );
        }
        text(ui.painter(), base, Align::Center, word, caps(14.5), color);
        if let Some(hint) = hints(option) {
            tip(ui, &resp, hint);
        }
    }
    changed
}

pub(super) fn no_hints<T>(_: &T) -> Option<&'static str> {
    None
}

pub(super) fn toggle(ui: &mut Ui, on: &mut bool, word: &str) -> Response {
    let g = galley(ui.painter(), word, body(15.0), ink(), f32::INFINITY);
    let gap = if word.is_empty() { 0.0 } else { 7.0 };
    let size = vec2(16.0 + gap + g.size().x, ROW);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let state = if *on { Socket::Lit } else { Socket::Empty };
    let c = pos2(rect.left() + 8.0, rect.center().y);
    socket(ui.painter(), c, state, resp.hovered());
    let color = if *on { ink() } else { muted() };
    let at = pos2(rect.left() + 16.0 + gap, rect.center().y + 5.0);
    text(ui.painter(), at, Align::Min, word, body(15.0), color);
    resp
}

pub(super) struct Field<'a> {
    pub(super) hint: &'a str,
    pub(super) align: Align,
    pub(super) password: bool,
}

impl Field<'_> {
    pub(super) const MIN: Field<'static> = Field {
        hint: "min",
        align: Align::Center,
        password: false,
    };
    pub(super) const MAX: Field<'static> = Field {
        hint: "max",
        ..Self::MIN
    };

    pub(super) fn show(&self, ui: &mut Ui, rect: Rect, id: Id, buf: &mut String) -> Response {
        let focused = ui.memory(|m| m.has_focus(id));
        let hot = ui.rect_contains_pointer(rect);
        let dark = Color32::from_black_alpha(150);
        ui.painter().rect_filled(rect, 0.0, dark);
        let line = match (focused, hot) {
            (true, _) => accent_gold(),
            (false, true) => mix(bronze(), accent_gold(), 0.5),
            _ => bronze(),
        };
        let rule = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 1.0), rect.max);
        ui.painter().rect_filled(rule, 0.0, line);
        let mut inner = ui.new_child(UiBuilder::new().max_rect(rect));
        inner.add_sized(
            rect.size(),
            TextEdit::singleline(buf)
                .id(id)
                .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(6, 1)))
                .password(self.password)
                .font(body(15.0))
                .text_color(ink())
                .hint_text(field::hint(self.hint, body(15.0), faint()))
                .align(egui::Align2([self.align, egui::Align::Center]))
                .desired_width(rect.width()),
        )
    }

    pub(super) fn sized(&self, ui: &mut Ui, width: f32, salt: &str, buf: &mut String) -> Response {
        let (rect, _) = ui.allocate_exact_size(vec2(width, ROW - 2.0), Sense::hover());
        let id = ui.scope_id().with(salt);
        self.show(ui, rect, id, buf)
    }
}

pub(super) fn dropdown(
    ui: &mut Ui,
    salt: &str,
    entries: &[(String, String)],
    value: &mut String,
    max_width: f32,
) -> (bool, Response) {
    let id = Id::unique(("dropdown", salt));
    let label = entries
        .iter()
        .find(|(key, _)| key == value || value.is_empty())
        .map_or(value.as_str(), |(_, label)| label.as_str())
        .to_owned();
    let g = galley(ui.painter(), &label, caps(15.0), ink(), max_width - 20.0);
    let size = vec2(g.size().x + 20.0, ROW);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let open = egui::Popup::is_id_open(ui.ctx(), id);
    let color = if open {
        accent_gold()
    } else {
        pressable(ui, &resp)
    };
    let g = galley(ui.painter(), &label, caps(15.0), color, max_width - 20.0);
    let base = rect.center().y + 5.0;
    put(ui.painter(), pos2(rect.left() + 2.0, base), Align::Min, g);
    let icon = if open { ph::CARET_UP } else { ph::CARET_DOWN };
    let at = pos2(rect.right() - 1.0, base);
    text(ui.painter(), at, Align::Max, icon, body(12.0), color);
    if resp.clicked() {
        egui::Popup::toggle_id(ui.ctx(), id);
    }
    dropdown::keep_open(ui.ctx(), id);
    if !open {
        return (false, resp);
    }
    let picked = dropdown_list(ui, id, rect, entries, value);
    if resp.clicked_elsewhere() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        egui::Popup::close_all(ui.ctx());
    }
    let changed = picked.as_ref().is_some_and(|p| p != value);
    if let Some(picked) = picked {
        *value = picked;
    }
    (changed, resp)
}

fn dropdown_list(
    ui: &Ui,
    id: Id,
    anchor: Rect,
    entries: &[(String, String)],
    value: &str,
) -> Option<String> {
    const PAD: f32 = 6.0;
    let widest = entries
        .iter()
        .map(|(_, label)| {
            galley(ui.painter(), label, caps(15.0), ink(), 320.0)
                .size()
                .x
        })
        .fold(anchor.width() - 24.0, f32::max);
    let width = widest + 34.0;
    let want = entries.len() as f32 * ROW + 2.0 * PAD;
    let bounds = surface_rect(ui.ctx()).shrink(8.0);
    let below = bounds.bottom() - anchor.bottom() - 4.0;
    let above = anchor.top() - 4.0 - bounds.top();
    let (height, top) = if below >= want || below >= above {
        (want.min(below), anchor.bottom() + 4.0)
    } else {
        let height = want.min(above);
        (height, anchor.top() - 4.0 - height)
    };
    let left = (anchor.left() - 8.0)
        .min(bounds.right() - width)
        .max(bounds.left());
    let rect = Rect::from_min_size(pos2(left, top).round(), vec2(width, height));
    let mut picked = None;
    egui::Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(rect.min)
        .constrain(false)
        .fade_in(false)
        .show(ui.ctx(), |ui| {
            ui.set_min_size(rect.size());
            float_plate(ui.painter(), rect);
            let inner = rect.shrink2(vec2(2.0, PAD));
            let mut list = ui.new_child(UiBuilder::new().max_rect(inner));
            list.spacing_mut().item_spacing = Vec2::ZERO;
            egui::ScrollArea::vertical()
                .scroll_source(dropdown::NO_DRAG)
                .max_height(inner.height())
                .auto_shrink([false, true])
                .show(&mut list, |ui| {
                    for (key, label) in entries {
                        let size = vec2(inner.width(), ROW);
                        let (row, resp) = ui.allocate_exact_size(size, Sense::click());
                        let on = key == value;
                        if resp.hovered() {
                            band(ui.painter(), row, accent_gold().gamma_multiply(0.16));
                        }
                        let color = if on {
                            accent_gold()
                        } else {
                            pressable(ui, &resp)
                        };
                        let base = row.center().y + 5.0;
                        if on {
                            let c = pos2(row.left() + 10.0, row.center().y);
                            diamond(ui.painter(), c, 3.0, accent_gold(), Stroke::NONE);
                        }
                        let at = pos2(row.left() + 20.0, base);
                        text(ui.painter(), at, Align::Min, label, caps(15.0), color);
                        if resp.clicked() {
                            picked = Some(key.clone());
                        }
                    }
                });
        });
    picked
}

pub(super) fn slider(
    ui: &mut Ui,
    width: f32,
    range: std::ops::RangeInclusive<u32>,
    value: &mut u32,
    suffix: &str,
) -> (bool, bool) {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, ROW), Sense::click_and_drag());
    let rail = Rect::from_min_max(rect.min, pos2(rect.right() - 54.0, rect.bottom()));
    let (x0, x1) = (rail.left() + 7.0, rail.right() - 7.0);
    let (lo, hi) = (*range.start() as f32, *range.end() as f32);
    let mut changed = false;
    if resp.dragged() || resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            let t = ((p.x - x0) / (x1 - x0)).clamp(0.0, 1.0);
            let next = (lo + t * (hi - lo)).round() as u32;
            changed = next != *value;
            *value = next;
        }
    }
    let y = rect.center().y.round();
    let t = ((*value as f32 - lo) / (hi - lo)).clamp(0.0, 1.0);
    let x = x0 + t * (x1 - x0);
    let hot = resp.hovered() || resp.dragged();
    if hot {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        glow(
            ui.painter(),
            pos2(x, y),
            Vec2::splat(14.0),
            accent_gold().gamma_multiply(0.4),
        );
    }
    let track = Rect::from_min_max(pos2(x0, y - 1.0), pos2(x1, y + 1.0));
    ui.painter()
        .rect_filled(track, 0.0, faint().gamma_multiply(0.7));
    let done = Rect::from_min_max(track.min, pos2(x, y + 1.0));
    ui.painter().rect_filled(done, 0.0, accent_gold());
    let edge = Stroke::new(1.0_f32, mix(ground(), Color32::BLACK, 0.5));
    diamond(ui.painter(), pos2(x, y), 6.5, accent_gold(), edge);
    let label = format!("{value}{suffix}");
    let at = pos2(rect.right(), y + 5.0);
    text(ui.painter(), at, Align::Max, &label, body(15.0), ink());
    (changed, resp.drag_stopped() || resp.clicked())
}

pub(super) fn heading(ui: &mut Ui, word: &str) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    let base = pos2(rect.left(), rect.bottom() - 9.0);
    let color = mix(ink(), accent_gold(), 0.45);
    text(ui.painter(), base, Align::Min, word, caps(16.5), color)
}

pub(super) fn notice(ui: &mut Ui, icon: &str, words: &str, color: Color32) -> Response {
    let width = ui.available_width();
    let g = paragraph(
        ui.painter(),
        words,
        body(14.5),
        color,
        width - 24.0,
        Align::Min,
    );
    let size = vec2(width, g.size().y + 6.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let at = rect.min + vec2(2.0, 18.0);
    text(ui.painter(), at, Align::Min, icon, body(15.0), color);
    ui.painter().galley(rect.min + vec2(24.0, 3.0), g, color);
    resp
}

pub(super) fn note(ui: &mut Ui, words: &str) {
    let width = ui.available_width();
    let g = paragraph(ui.painter(), words, body(13.5), muted(), width, Align::Min);
    let (rect, _) = ui.allocate_exact_size(vec2(width, g.size().y), Sense::hover());
    ui.painter().galley(rect.min, g, muted());
}

pub(super) fn hairline(ui: &mut Ui, height: f32) {
    let size = vec2(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let color = bronze().gamma_multiply(0.75);
    fade_line(ui.painter(), rect.x_range(), rect.center().y, color);
}

pub(super) fn row_at(rect: Rect, dx: f32) -> Pos2 {
    pos2(rect.left() + dx, rect.center().y + 5.0)
}
