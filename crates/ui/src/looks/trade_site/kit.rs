use egui::{
    pos2, vec2, Align, Color32, CursorIcon, Id, LayerId, Order, Rect, Response, Sense, TextEdit,
    Ui, UiBuilder, Vec2,
};
use egui_phosphor::fill as ph;

use super::paint::{
    body, bordered, caps, caret, chevron, cross, fitted, float, galley, heavy, paragraph, put,
    sans, swap_arrows, text, FINE, WORDS,
};
use super::theme::{
    accent, box_edge, dim, field, ground, lighter, line, mix, row, tab as tab_fill, tab_edge,
    BUTTON, BUTTON_EDGE, CREAM, HINT, TEXT, VALUE,
};
use crate::looks::common::dropdown;
use crate::looks::common::field::hint;
use crate::pages::Pager;

pub(super) const ROW: f32 = 25.0;
pub(super) const GAP: f32 = 3.0;
pub(super) const PITCH: f32 = ROW + GAP;
pub(super) const TABS: f32 = 32.0;
const TIP_DELAY: f64 = 0.3;

pub(super) fn surface_rect(ctx: &egui::Context) -> Rect {
    ctx.data(|d| d.get_temp::<Rect>(Id::unique("surface-rect")))
        .unwrap_or_else(|| ctx.content_rect())
}

pub(super) fn set_surface_rect(ctx: &egui::Context, rect: Rect) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("surface-rect"), rect));
}

pub(super) fn lingering(ui: &Ui, resp: &Response) -> bool {
    let behind = resp.layer_id.order < Order::Foreground && egui::Popup::is_any_open(ui.ctx());
    let quiet = ui.input(|i| i.pointer.any_down()) || behind;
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
    tip_at(ui, resp, words, false);
}

fn tip_at(ui: &Ui, resp: &Response, words: &str, beside: bool) {
    if words.is_empty() || !lingering(ui, resp) {
        return;
    }
    let ctx = ui.ctx();
    let bounds = surface_rect(ctx).shrink(6.0);
    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("tip")));
    let room = resp.rect.left() - bounds.left() - 26.0;
    let beside = beside && room >= 160.0;
    let width = if beside { room.min(320.0) } else { 320.0 };
    let galley = paragraph(&painter, words, body(14.5), TEXT, width, Align::Min);
    let size = galley.size() + vec2(20.0, 12.0);
    let x = (resp.rect.center().x - size.x / 2.0)
        .min(bounds.right() - size.x)
        .max(bounds.left());
    let below = resp.rect.bottom() + 5.0;
    let y = if below + size.y <= bounds.bottom() {
        below
    } else {
        (resp.rect.top() - 5.0 - size.y).max(bounds.top())
    };
    let at = if beside {
        let lowest = bounds.bottom() - size.y;
        pos2(resp.rect.left() - 6.0 - size.x, resp.rect.top().min(lowest))
    } else {
        pos2(x, y)
    };
    let rect = Rect::from_min_size(at.round(), size);
    float(&painter, rect);
    painter.galley(rect.min + vec2(10.0, 6.0), galley, TEXT);
}

pub(super) fn press(ui: &Ui, rect: Rect, id: Id) -> Response {
    let resp = ui.interact(rect, id, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

pub(super) fn next_row(ui: &mut Ui) -> Rect {
    tall_row(ui, ROW)
}

pub(super) fn tall_row(ui: &mut Ui, height: f32) -> Rect {
    let size = vec2(ui.available_width(), height + GAP);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    rect.with_max_y(rect.bottom() - GAP)
}

pub(super) fn cut_right(rect: &mut Rect, width: f32) -> Rect {
    let cut = rect.with_min_x(rect.right() - width);
    rect.max.x = cut.left() - GAP;
    cut
}

pub(super) fn halves(rect: Rect) -> [Rect; 2] {
    let mid = rect.center().x;
    [
        rect.with_max_x(mid - GAP / 2.0),
        rect.with_min_x(mid + GAP / 2.0),
    ]
}

pub(super) enum Mark {
    Glyph(&'static str),
    Swap,
    Cross,
    None,
}

pub(super) struct Tab<'a> {
    pub(super) mark: Mark,
    pub(super) word: &'a str,
    pub(super) on: bool,
}

impl Tab<'_> {
    const PAD: f32 = 10.0;
    const MARK: f32 = 24.0;

    pub(super) fn width(&self, ui: &Ui) -> f32 {
        let words = galley(
            ui.painter(),
            self.word,
            caps(WORDS),
            accent(),
            f32::INFINITY,
        );
        let mark = match self.mark {
            Mark::None => 0.0,
            _ if self.word.is_empty() => 14.0,
            _ => Self::MARK,
        };
        (2.0 * Self::PAD + mark + words.size().x).ceil()
    }

    pub(super) fn show(&self, ui: &Ui, left: f32, top: f32, salt: &str) -> Response {
        let rect = Rect::from_min_size(pos2(left, top), vec2(self.width(ui), TABS));
        let resp = press(ui, rect, ui.scope_id().with(("tab", salt)));
        let quiet = mix(tab_fill(), Color32::BLACK, 0.86);
        let fill = match (self.on, resp.hovered()) {
            (true, _) => tab_fill(),
            (_, true) => mix(tab_fill(), Color32::BLACK, 0.5),
            _ => quiet,
        };
        ui.painter().rect_filled(rect, 0.0, fill);
        let color = if resp.hovered() && !self.on {
            lighter(accent(), 0.3)
        } else {
            accent()
        };
        let mid = pos2(rect.left() + Self::PAD + 7.0, rect.center().y);
        match self.mark {
            Mark::Glyph(icon) => {
                let at = pos2(mid.x, mid.y + 7.0);
                text(ui.painter(), at, Align::Center, icon, body(16.0), VALUE);
            }
            Mark::Swap => swap_arrows(ui.painter(), mid + vec2(0.0, 1.0)),
            Mark::Cross => cross(ui.painter(), mid, 4.5, VALUE),
            Mark::None => {}
        }
        let at = pos2(rect.right() - Self::PAD, mid.y + 5.0);
        text(ui.painter(), at, Align::Max, self.word, caps(WORDS), color);
        resp
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Search,
    Plain,
    Gold,
}

pub(super) fn button_at(ui: &Ui, rect: Rect, words: &str, kind: Kind, salt: &str) -> Response {
    let resp = press(ui, rect, ui.scope_id().with(("button", salt)));
    let (fill, edge, color) = match kind {
        Kind::Search => (BUTTON, BUTTON_EDGE, VALUE),
        Kind::Plain => (field(), field(), TEXT),
        Kind::Gold => (tab_fill(), tab_edge(), accent()),
    };
    let lit = if resp.hovered() { 0.12 } else { 0.0 };
    bordered(ui.painter(), rect, lighter(fill, lit), lighter(edge, lit));
    let words = fitted(
        ui.painter(),
        words,
        caps,
        WORDS,
        10.0,
        color,
        rect.width() - 8.0,
    );
    let at = pos2(rect.center().x, rect.center().y + 5.0);
    put(ui.painter(), at, Align::Center, words);
    resp
}

pub(super) fn button_width(ui: &Ui, words: &str) -> f32 {
    let words = galley(ui.painter(), words, caps(WORDS), TEXT, f32::INFINITY);
    (words.size().x + 30.0).ceil()
}

pub(super) fn button(ui: &mut Ui, words: &str, kind: Kind) -> Response {
    let size = vec2(button_width(ui, words), 28.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    button_at(ui, rect, words, kind, words)
}

pub(super) const SMALL: f32 = 20.0;

pub(super) fn small_width(ui: &Ui, words: &str) -> f32 {
    let words = galley(ui.painter(), words, sans(11.5), accent(), f32::INFINITY);
    (words.size().x + 11.0).ceil()
}

pub(super) fn small_button(ui: &Ui, rect: Rect, id: Id, words: &str, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let resp = ui.interact(rect, id, sense);
    let hot = enabled && resp.contains_pointer();
    if hot {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let fill = lighter(field(), if hot { 0.14 } else { 0.0 });
    let edge = lighter(field(), if hot { 0.4 } else { 0.18 });
    bordered(ui.painter(), rect, fill, edge);
    let color = if enabled {
        accent()
    } else {
        mix(accent(), field(), 0.65)
    };
    let at = pos2(rect.center().x, rect.center().y + 4.0);
    text(ui.painter(), at, Align::Center, words, sans(11.5), color);
    resp
}

pub(super) fn badge(ui: &Ui, rect: Rect, words: &str, fill: Color32) {
    bordered(ui.painter(), rect, fill, lighter(fill, 0.22));
    let at = pos2(rect.center().x, rect.center().y + 3.5);
    text(ui.painter(), at, Align::Center, words, heavy(9.5), VALUE);
}

pub(super) fn icon_button(ui: &mut Ui, icon: &str, hint: &str) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(26.0, ROW), Sense::hover());
    let resp = press(ui, rect, ui.scope_id().with(("icon", icon)));
    let lit = if resp.hovered() { 0.14 } else { 0.0 };
    ui.painter().rect_filled(rect, 0.0, lighter(field(), lit));
    let at = rect.center() + vec2(0.0, 5.5);
    let color = if resp.hovered() { VALUE } else { accent() };
    text(ui.painter(), at, Align::Center, icon, body(15.0), color);
    tip(ui, &resp, hint);
    resp
}

pub(super) fn checkbox(ui: &Ui, center: egui::Pos2, on: bool, head: bool, hot: bool) {
    let rect = Rect::from_center_size(center.round(), Vec2::splat(15.0));
    let edge = match (hot, head) {
        (true, _) => accent(),
        (_, true) => box_edge(),
        _ => mix(box_edge(), ground(), 0.35),
    };
    let stroke = egui::Stroke::new(1.6_f32, edge);
    ui.painter().rect(
        rect.shrink(0.8),
        0.0,
        ground(),
        stroke,
        egui::StrokeKind::Middle,
    );
    if on {
        ui.painter().rect_filled(rect.shrink(4.0), 0.0, VALUE);
    }
}

pub(super) fn label_cell(ui: &Ui, rect: Rect, words: &str, color: Color32) -> Rect {
    cell(ui, rect);
    let words = fitted(
        ui.painter(),
        words,
        caps,
        WORDS,
        10.0,
        color,
        rect.width() - 16.0,
    );
    let at = pos2(rect.left() + 10.0, rect.center().y + 5.0);
    put(ui.painter(), at, Align::Min, words)
}

pub(super) fn cell(ui: &Ui, rect: Rect) {
    ui.painter().rect_filled(rect, 0.0, row());
    let edge = rect.with_max_x(rect.left() + 1.0);
    ui.painter().rect_filled(edge, 0.0, box_edge());
}

pub(super) fn tick_cell(ui: &Ui, rect: Rect, words: &str, on: bool, id: Id) -> Response {
    let resp = press(ui, rect, id);
    cell(ui, rect);
    checkbox(
        ui,
        pos2(rect.left() + 15.0, rect.center().y),
        on,
        false,
        resp.hovered(),
    );
    let color = if on { CREAM } else { dim() };
    let room = rect.width() - 32.0;
    let words = fitted(ui.painter(), words, caps, WORDS, 10.0, color, room);
    let at = pos2(rect.left() + 28.0, rect.center().y + 5.0);
    put(ui.painter(), at, Align::Min, words);
    resp
}

pub(super) fn group(ui: &mut Ui, words: &str, aside: &str, on: bool) -> Response {
    let rect = next_row(ui);
    let resp = press(ui, rect, ui.scope_id().with(("group", words)));
    let mid = rect.center().y;
    checkbox(ui, pos2(rect.left() + 8.0, mid), on, true, resp.hovered());
    let at = pos2(rect.left() + INDENT + 2.0, mid + 5.0);
    let end = text(ui.painter(), at, Align::Min, words, caps(WORDS), CREAM).right();
    let at = pos2(end + 6.0, mid + 5.0);
    text(ui.painter(), at, Align::Min, aside, caps(FINE), HINT);
    let under = Rect::from_min_max(pos2(rect.left() + INDENT, rect.bottom() - 1.0), rect.max);
    ui.painter().rect_filled(under, 0.0, line());
    resp
}

pub(super) fn heading(ui: &mut Ui, words: &str) {
    let rect = next_row(ui);
    let at = pos2(rect.left() + 10.0, rect.center().y + 5.0);
    text(ui.painter(), at, Align::Min, words, caps(WORDS), CREAM);
    let under = rect.with_min_y(rect.bottom() - 1.0);
    ui.painter().rect_filled(under, 0.0, line());
}

pub(super) const INDENT: f32 = 24.0;

pub(super) fn indented(ui: &mut Ui) -> Rect {
    let rect = next_row(ui);
    rect.with_min_x(rect.left() + INDENT)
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

    pub(super) fn show(
        &self,
        ui: &mut Ui,
        rect: Rect,
        id: Id,
        buf: &mut String,
        color: Color32,
    ) -> Response {
        let focused = ui.memory(|m| m.has_focus(id));
        let hot = ui.rect_contains_pointer(rect);
        let lit = if hot { 0.05 } else { 0.0 };
        let fill = lighter(field(), lit);
        let edge = if focused { BUTTON_EDGE } else { fill };
        bordered(ui.painter(), rect, fill, edge);
        let mut inner = ui.new_child(UiBuilder::new().max_rect(rect));
        let numeric = self.align == Align::Center;
        let font = if numeric { caps(WORDS) } else { body(14.5) };
        inner.add_sized(
            rect.size(),
            TextEdit::singleline(buf)
                .id(id)
                .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(5, 1)))
                .password(self.password)
                .font(font.clone())
                .text_color(color)
                .hint_text(hint(self.hint, font, HINT))
                .align(egui::Align2([self.align, Align::Center]))
                .desired_width(rect.width()),
        )
    }
}

pub(super) fn select(
    ui: &Ui,
    rect: Rect,
    salt: &str,
    align: Align,
    entries: &[(String, String)],
    value: &mut String,
    about: fn(&str) -> &'static str,
) -> (bool, Response) {
    let id = Id::unique(("select", salt));
    let label = entries
        .iter()
        .find(|(key, _)| key == value)
        .map_or(value.as_str(), |(_, label)| label.as_str())
        .to_owned();
    let resp = press(ui, rect, id.with("box"));
    let open = egui::Popup::is_id_open(ui.ctx(), id);
    select_box(ui, rect, &label, align, open, resp.hovered(), TEXT);
    if resp.clicked() {
        egui::Popup::toggle_id(ui.ctx(), id);
    }
    dropdown::keep_open(ui.ctx(), id);
    if !open {
        tip(ui, &resp, about(value));
        return (false, resp);
    }
    let picked = select_list(ui, id, rect, entries, value, about);
    if resp.clicked_elsewhere() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        egui::Popup::close_all(ui.ctx());
    }
    let changed = picked.as_ref().is_some_and(|p| p != value);
    if let Some(picked) = picked {
        *value = picked;
    }
    (changed, resp)
}

pub(super) fn select_box(
    ui: &Ui,
    rect: Rect,
    label: &str,
    align: Align,
    open: bool,
    hot: bool,
    color: Color32,
) {
    let fill = lighter(field(), if hot { 0.06 } else { 0.0 });
    let edge = if open { BUTTON_EDGE } else { fill };
    bordered(ui.painter(), rect, fill, edge);
    let room = rect.width() - if align == Align::Center { 44.0 } else { 34.0 };
    let words = fitted(ui.painter(), label, caps, WORDS, 10.0, color, room);
    let x = match align {
        Align::Center => rect.center().x - 6.0,
        _ => rect.left() + 11.0,
    };
    let at = pos2(x, rect.center().y + 5.0);
    put(ui.painter(), at, align, words);
    let at = pos2(rect.right() - 15.0, rect.center().y);
    caret(ui.painter(), at, open, HINT);
}

fn select_list(
    ui: &Ui,
    id: Id,
    anchor: Rect,
    entries: &[(String, String)],
    value: &str,
    about: fn(&str) -> &'static str,
) -> Option<String> {
    const LINE: f32 = 24.0;
    let widest = entries
        .iter()
        .map(|(_, label)| {
            galley(ui.painter(), label, caps(WORDS), TEXT, 340.0)
                .size()
                .x
        })
        .fold(0.0, f32::max);
    let width = (widest + 32.0).max(anchor.width());
    let want = entries.len() as f32 * LINE + 2.0;
    let bounds = surface_rect(ui.ctx()).shrink(4.0);
    let below = bounds.bottom() - anchor.bottom();
    let above = anchor.top() - bounds.top();
    let (height, top) = if below >= want || below >= above {
        (want.min(below), anchor.bottom())
    } else {
        let height = want.min(above);
        (height, anchor.top() - height)
    };
    let left = anchor.left().min(bounds.right() - width).max(bounds.left());
    let rect = Rect::from_min_size(pos2(left, top).round(), vec2(width, height));
    let mut picked = None;
    egui::Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(rect.min)
        .constrain(false)
        .fade_in(false)
        .show(ui.ctx(), |ui| {
            ui.set_min_size(rect.size());
            bordered(ui.painter(), rect, field(), BUTTON_EDGE);
            let inner = rect.shrink(1.0);
            let mut list = ui.new_child(UiBuilder::new().max_rect(inner));
            egui::ScrollArea::vertical()
                .scroll_source(dropdown::NO_DRAG)
                .max_height(inner.height())
                .auto_shrink([false, true])
                .show(&mut list, |ui| {
                    for (key, label) in entries {
                        let size = vec2(ui.available_width(), LINE);
                        let (row, resp) = ui.allocate_exact_size(size, Sense::click());
                        let on = key == value;
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            let slate = lighter(line().to_opaque(), 0.02);
                            ui.painter().rect_filled(row, 0.0, slate);
                        }
                        let color = if on || resp.hovered() { VALUE } else { TEXT };
                        let at = pos2(row.left() + 11.0, row.center().y + 5.0);
                        let words = galley(ui.painter(), label, caps(WORDS), color, 340.0);
                        put(ui.painter(), at, Align::Min, words);
                        if on {
                            let mark = row.with_max_x(row.left() + 3.0);
                            ui.painter().rect_filled(mark, 0.0, accent());
                        }
                        tip_at(ui, &resp, about(key), true);
                        if resp.clicked() {
                            picked = Some(key.clone());
                        }
                    }
                });
        });
    picked
}

pub(super) fn owned(options: &[(&str, &str)]) -> Vec<(String, String)> {
    options
        .iter()
        .map(|(id, label)| ((*id).to_string(), (*label).to_string()))
        .collect()
}

pub(super) fn slider(
    ui: &Ui,
    rect: Rect,
    salt: &str,
    range: std::ops::RangeInclusive<u32>,
    value: &mut u32,
    suffix: &str,
) -> (bool, bool) {
    let resp = ui.interact(
        rect,
        ui.scope_id().with(("slider", salt)),
        Sense::click_and_drag(),
    );
    ui.painter().rect_filled(rect, 0.0, field());
    let (x0, x1) = (rect.left() + 14.0, rect.right() - 64.0);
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
    }
    let track = Rect::from_min_max(pos2(x0, y - 1.0), pos2(x1, y + 1.0));
    ui.painter().rect_filled(track, 0.0, lighter(field(), 0.25));
    ui.painter()
        .rect_filled(track.with_max_x(x), 0.0, tab_edge());
    let knob = Rect::from_center_size(pos2(x.round(), y), vec2(8.0, 15.0));
    let fill = if hot {
        lighter(accent(), 0.3)
    } else {
        accent()
    };
    ui.painter().rect_filled(knob, 0.0, fill);
    let label = format!("{value}{suffix}");
    let at = pos2(rect.right() - 10.0, y + 5.0);
    text(ui.painter(), at, Align::Max, &label, caps(WORDS), VALUE);
    (changed, resp.drag_stopped() || resp.clicked())
}

pub(super) fn pager(ui: &Ui, center: egui::Pos2, pager: &Pager, asked: &mut Option<usize>) {
    let words = |range: &str| format!("Showing {range} results");
    let widest = words(&pager.widest());
    let half = galley(ui.painter(), &widest, caps(WORDS), TEXT, f32::INFINITY)
        .size()
        .x
        / 2.0;
    let at = center + vec2(0.0, 5.0);
    let shown = words(&pager.range());
    text(ui.painter(), at, Align::Center, &shown, caps(WORDS), TEXT);
    let hint = pager.next_help();
    for (dir, to, hint) in [
        (-1.0, pager.back(), "Previous page"),
        (1.0, pager.next(), hint.as_str()),
    ] {
        let at = center + vec2(dir * (half + 20.0), 0.0);
        let spot = Rect::from_center_size(at, vec2(26.0, 22.0));
        let id = ui.scope_id().with(("page", dir > 0.0));
        let sense = if to.is_some() {
            Sense::click()
        } else {
            Sense::hover()
        };
        let resp = ui.interact(spot, id, sense);
        let color = match (to, resp.contains_pointer()) {
            (None, _) => mix(TEXT, ground(), 0.75),
            (_, true) => {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                VALUE
            }
            _ => accent(),
        };
        chevron(ui.painter(), at, vec2(dir * 5.0, 0.0), color);
        tip(ui, &resp, hint);
        if resp.clicked() {
            *asked = to;
        }
    }
}

pub(super) fn notice(ui: &mut Ui, icon: &str, words: &str, color: Color32) -> Response {
    let width = ui.available_width();
    let room = width - 48.0;
    let g = paragraph(ui.painter(), words, body(14.5), color, room, Align::Min);
    let size = vec2(width, g.size().y + 12.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let bed = mix(ground(), color, 0.1);
    ui.painter().rect_filled(rect, 0.0, bed);
    let at = rect.min + vec2(12.0, 22.0);
    text(ui.painter(), at, Align::Min, icon, body(16.0), color);
    ui.painter().galley(rect.min + vec2(36.0, 6.0), g, color);
    resp
}

pub(super) fn note(ui: &mut Ui, words: &str) {
    let width = ui.available_width() - 20.0;
    let g = paragraph(ui.painter(), words, body(14.0), HINT, width, Align::Min);
    let size = vec2(ui.available_width(), g.size().y + 10.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = rect.min + vec2(10.0, 3.0);
    ui.painter().galley(at, g, HINT);
}

pub(super) const WARNING: &str = ph::WARNING;
