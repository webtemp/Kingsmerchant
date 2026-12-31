use egui::{pos2, vec2, Align2, Color32, Rect, Sense, Ui};

use super::kit::{body, line, put, strong, write, PAD};
use super::theme::active;
use super::Screens;
use super::SURFACE_ROUNDING;
use crate::looks::common::app_icon::app_icon;

const TOAST_H: f32 = 80.0;

impl Screens<'_> {
    pub(super) fn toast_content(&self, ui: &mut Ui) {
        super::theme::set_active(self.theme);
        let theme = active();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), TOAST_H), Sense::hover());
        ui.painter()
            .rect_filled(rect, SURFACE_ROUNDING, theme.ground);
        let icon = Rect::from_center_size(
            pos2(rect.left() + PAD + 26.0, rect.center().y),
            vec2(52.0, 52.0),
        );
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter()
            .image(app_icon(ui.ctx()).id(), icon, uv, Color32::WHITE);
        let left = icon.right() + PAD;
        write(
            ui,
            pos2(left, rect.top() + 28.0),
            Align2::LEFT_CENTER,
            "Kingsmerchant is ready",
            strong(18.0),
            theme.ground_ink,
        );
        let hint = self.app.update_hint().unwrap_or_else(|| {
            let key = &self.app.config.hotkey_quick;
            format!("{key} on an item shows its price")
        });
        let hint = line(
            ui,
            &hint,
            body(15.0),
            theme.ground_dim,
            rect.right() - PAD - left,
        );
        put(ui, pos2(left, rect.top() + 51.0), Align2::LEFT_CENTER, hint);
    }
}
