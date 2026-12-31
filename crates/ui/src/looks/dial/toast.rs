use egui::{pos2, vec2, Align2, Rect, Sense, Ui};

use super::gauge::Dial;
use super::kit::{block, bold, put, regular, set_overhang};
use super::theme::ink;
use super::Screens;
use super::TOAST_WIDTH;
use crate::looks::common::app_icon::app_icon;

const HEIGHT: f32 = 84.0;

impl Screens<'_> {
    pub(super) fn toast_content(&self, ui: &mut Ui) {
        super::theme::set_active(self.theme);
        set_overhang(ui, 9.0, HEIGHT / 2.0);
        let size = vec2(TOAST_WIDTH as f32, HEIGHT);
        let (full, _) = ui.allocate_exact_size(size, Sense::hover());
        let ink = ink();
        let dial = Dial {
            c: pos2(full.left() + HEIGHT / 2.0, full.center().y),
            r: HEIGHT / 2.0,
        };
        dial.paint_body(ui.painter());
        let icon = Rect::from_center_size(dial.c, vec2(42.0, 42.0));
        ui.put(
            icon,
            egui::Image::new(&app_icon(ui.ctx())).fit_to_exact_size(icon.size()),
        );
        let x = dial.c.x + dial.r + 14.0;
        let width = full.right() - x - 14.0;
        let title = block(
            ui,
            "Kingsmerchant is running",
            bold(15.0),
            ink.mark,
            (width, 1),
        );
        let hint = self.app.update_hint();
        let hint = hint
            .unwrap_or_else(|| format!("{} on an item to price it", self.app.config.hotkey_quick));
        let hint = block(ui, hint, regular(13.5), ink.dim, (width, 1));
        let y = full.center().y;
        put(ui.painter(), Align2::LEFT_BOTTOM, pos2(x, y + 1.0), title);
        put(ui.painter(), Align2::LEFT_TOP, pos2(x, y + 4.0), hint);
    }
}
