use egui::{pos2, vec2, Pos2, Rect, Sense, Ui};

use super::kit::{self, centred_y, line, medium, regular, semibold};
use super::theme::Tone;
use super::Screens;
use super::SURFACE_ROUNDING;
use crate::looks::common::app_icon::app_icon;

const TOAST_H: f32 = 80.0;

impl Screens<'_> {
    pub(super) fn toast_content(&self, ui: &mut Ui) {
        super::theme::set_active(self.theme);
        let tone = Tone::stage();
        tone.install(ui);
        let size = vec2(ui.available_width(), TOAST_H);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        ui.painter()
            .rect_filled(rect, SURFACE_ROUNDING, super::theme::stage_fill());
        let mark =
            Rect::from_center_size(pos2(rect.left() + 42.0, rect.center().y), vec2(44.0, 44.0));
        paint_icon(ui, mark);
        let left = rect.left() + 78.0;
        let title = line(
            ui,
            "Kingsmerchant is running",
            semibold(15.0),
            tone.ink,
            250.0,
        );
        centred_y(ui.painter(), left, rect.top() + 26.0, title);
        let slot = Rect::from_min_size(pos2(left, rect.top() + 41.0), vec2(250.0, 26.0));
        if let Some(hint) = self.app.update_hint() {
            let hint = line(ui, &hint, medium(13.0), tone.ink2, slot.width());
            centred_y(ui.painter(), left, slot.center().y, hint);
            return;
        }
        let mut keys = ui.new_child(egui::UiBuilder::new().max_rect(slot));
        kit::keycaps(&mut keys, &self.app.config.hotkey_quick);
        let after = keys.min_rect().right() + 8.0;
        let hint = line(
            ui,
            "prices an item",
            medium(13.0),
            tone.ink2,
            rect.right() - after - 10.0,
        );
        centred_y(ui.painter(), after, slot.center().y, hint);
    }
}

pub(super) fn app_identity(ui: &mut Ui, at: Pos2) {
    let tone = Tone::of(ui);
    paint_icon(ui, Rect::from_min_size(at, vec2(40.0, 40.0)));
    let name = line(ui, "Kingsmerchant", semibold(17.0), tone.ink, 220.0);
    centred_y(ui.painter(), at.x + 50.0, at.y + 11.0, name);
    let version = concat!("Version ", env!("APP_VERSION"));
    let version = line(ui, version, regular(13.0), tone.ink3, 220.0);
    centred_y(ui.painter(), at.x + 50.0, at.y + 32.0, version);
}

pub(super) fn paint_icon(ui: &Ui, rect: Rect) {
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    let icon = app_icon(ui.ctx());
    ui.painter()
        .image(icon.id(), rect, uv, egui::Color32::WHITE);
}
