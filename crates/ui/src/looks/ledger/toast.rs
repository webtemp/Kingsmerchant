use egui::{pos2, vec2, Align, Rect, Sense, Vec2};

use super::paper::{self, bold, form, set, typed};
use super::theme::{active, ink_on};
use super::Screens;
use crate::looks::common::app_icon::app_icon;

const TOAST_H: f32 = 98.0;

impl Screens<'_> {
    pub(super) fn toast_content(&self, ui: &mut egui::Ui) {
        super::theme::set_active(self.theme);
        paper::dress(ui);
        let t = active();
        let size = vec2(ui.max_rect().width(), TOAST_H);
        let (r, _) = ui.allocate_exact_size(size, Sense::hover());
        ui.painter().add(paper::sheet(r, t.sheets[0], &[]));
        let on = ink_on(t.bar);
        let at = pos2(r.left() + paper::MARGIN, r.top() + 25.0);
        set(
            ui,
            at,
            Align::Min,
            "Kingsmerchant is running",
            bold(14.0),
            on,
        );

        let icon = Rect::from_min_size(
            pos2(r.left() + paper::MARGIN, r.top() + paper::BAR_H + 9.0),
            Vec2::splat(44.0),
        );
        egui::Image::new(&app_icon(ui.ctx())).paint_at(ui, icon);
        let x = icon.right() + 14.0;
        let y = icon.top() + 19.0;
        if let Some(hint) = self.app.update_hint() {
            set(ui, pos2(x, y + 9.0), Align::Min, &hint, form(13.0), t.ink);
            return;
        }
        let key = set(
            ui,
            pos2(x + 4.0, y),
            Align::Min,
            &self.app.config.hotkey_quick,
            typed(17.0),
            t.ink,
        );
        paper::ring(ui, key, t.pen, 5);
        set(
            ui,
            pos2(x, y + 21.0),
            Align::Min,
            "over an item to price it",
            form(13.0),
            t.ink,
        );
    }
}
