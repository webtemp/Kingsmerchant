use egui::{pos2, vec2, Align, Rect, Sense, Ui};

use super::paint::{body, caps, galley, put, text};
use super::theme::{accent, tab, TEXT};
use super::Screens;
use crate::looks::common::app_icon::app_icon;

pub(super) const HEAD: f32 = 28.0;

impl Screens<'_> {
    pub(super) fn toast_content(&self, ui: &mut Ui) {
        super::theme::install(ui.ctx(), self.theme);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 68.0), Sense::hover());
        let head = rect.with_max_y(rect.top() + HEAD);
        let words = "Kingsmerchant is Ready";
        let title = galley(ui.painter(), words, caps(14.0), accent(), f32::INFINITY);
        let plate = head.with_max_x(head.left() + title.size().x + 72.0);
        ui.painter().rect_filled(plate, 0.0, tab());
        let line = Rect::from_min_max(head.left_bottom() - vec2(0.0, 1.0), head.max);
        ui.painter().rect_filled(line, 0.0, tab());
        let icon = Rect::from_min_size(rect.min + vec2(8.0, 6.0), vec2(40.0, 40.0));
        let left = icon.right() + 10.0;
        put(
            ui.painter(),
            pos2(left, head.center().y + 5.0),
            Align::Min,
            title,
        );
        let icon = icon.translate(vec2(0.0, 8.0));
        egui::Image::new(&app_icon(ui.ctx())).paint_at(ui, icon);
        let words = self.app.update_hint().unwrap_or_else(|| {
            let key = &self.app.config.hotkey_quick;
            format!("{key} on an item to learn its price")
        });
        let at = pos2(left, head.bottom() + 25.0);
        text(ui.painter(), at, Align::Min, &words, body(15.0), TEXT);
    }
}
