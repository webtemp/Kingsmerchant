use egui::{pos2, vec2, Align2, Sense, Vec2};

use super::art::FULL;
use super::kit::{caps, plain, write, CREAM, TAN};
use super::Screens;
use crate::looks::common::app_icon::app_icon;

impl Screens<'_> {
    pub(super) fn toast_content(&self, ui: &mut egui::Ui) {
        super::theme::set_active(self.theme);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 70.0), Sense::hover());
        let icon = app_icon(ui.ctx());
        let hint = self.app.update_hint().unwrap_or_else(|| {
            let key = &self.app.config.hotkey_quick;
            format!("{key} on an item to price-check")
        });
        let p = ui.painter();
        super::kit::bar_at(p, r.with_max_y(r.top() + 35.0));
        write(
            p,
            pos2(r.left() + 74.0, r.top() + 17.0),
            Align2::LEFT_CENTER,
            "Kingsmerchant is running",
            caps(16.5),
            CREAM,
        );
        write(
            p,
            pos2(r.left() + 74.0, r.top() + 52.0),
            Align2::LEFT_CENTER,
            &hint,
            plain(14.0),
            TAN,
        );
        let slot =
            egui::Rect::from_center_size(pos2(r.left() + 37.0, r.center().y), Vec2::splat(58.0));
        super::kit::well_at(p, slot, false);
        super::art::blit(p, &icon, slot.shrink(5.0), FULL, egui::Color32::WHITE);
    }
}
