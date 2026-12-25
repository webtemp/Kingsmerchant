use egui::{vec2, Align, Rect, Sense, Ui};

use super::paint::{body, display, galley, glow, put, text};
use super::theme::{accent_gold, ink, mix, muted};
use super::Screens;
use crate::looks::common::app_icon::app_icon;

impl Screens<'_> {
    pub(super) fn toast_content(&self, ui: &mut Ui) {
        super::theme::install(ui.ctx(), self.theme);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
        let icon = Rect::from_center_size(
            egui::pos2(rect.left() + 26.0, rect.center().y),
            vec2(48.0, 48.0),
        );
        let halo = accent_gold().gamma_multiply(0.22);
        glow(ui.painter(), icon.center(), vec2(60.0, 42.0), halo);
        egui::Image::new(&app_icon(ui.ctx())).paint_at(ui, icon);
        let left = rect.left() + 66.0;
        let gold = mix(accent_gold(), ink(), 0.15);
        let at = egui::pos2(left, rect.top() + 23.0);
        let title = "Kingsmerchant is ready";
        text(ui.painter(), at, Align::Min, title, display(18.0), gold);
        let at = egui::pos2(left, rect.top() + 43.0);
        let words = format!(
            "{} on an item to learn its price",
            self.app.config.hotkey_quick
        );
        let room = rect.right() - left;
        let g = galley(ui.painter(), &words, body(14.5), muted(), room);
        put(ui.painter(), at, Align::Min, g);
    }
}
