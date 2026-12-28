use egui::containers::scroll_area::{DragScroll, ScrollSource};
use egui::{Align, Frame, Id, Layout, Popup, PopupCloseBehavior, RectAlign, Response, Ui};

pub(crate) const NO_DRAG: ScrollSource = ScrollSource {
    scroll_bar: true,
    drag: DragScroll::Never,
    mouse_wheel: true,
};

pub(crate) fn below<R>(
    ui: &Ui,
    id: Id,
    anchor: &Response,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let frame = Frame::popup(ui.style());
    let width = anchor.rect.width() - frame.total_margin().sum().x;
    Popup::from_response(anchor)
        .id(id)
        .open_memory(None)
        .close_behavior(PopupCloseBehavior::CloseOnClick)
        .align(RectAlign::BOTTOM_START)
        .align_alternatives(&[])
        .gap(0.0)
        .layout(Layout::top_down_justified(Align::LEFT))
        .width(width)
        .frame(frame)
        .show(|ui| {
            ui.set_min_width(width);
            content(ui)
        })
        .map(|shown| shown.inner)
}

// egui drops an open popup that nothing claimed since the last frame.
pub(crate) fn keep_open(ctx: &egui::Context, id: Id) {
    if Popup::is_id_open(ctx, id) {
        Popup::open_id(ctx, id);
    }
}
