use egui::{pos2, vec2, Id, Pos2, Rect, Stroke, Ui};

use super::kit::{self, bold, medium};
use super::shape::{ease_out, lamp, round_halo, tint, Dial, Side, PITCH};
use super::theme;
use super::Screens;
use crate::looks::common::app_icon::app_icon;

const DISC: f32 = 36.0;
const LENGTH: f32 = 236.0;
const HEIGHT: f32 = 84.0;
const DEPLOY: f64 = 0.25;

impl Screens<'_> {
    pub(super) fn toast_content(&self, ui: &mut Ui) {
        theme::set_active(self.theme);
        theme::set_lit(1.0);
        let width = ui.max_rect().width();
        ui.allocate_rect(
            Rect::from_min_size(Pos2::ZERO, vec2(width, HEIGHT)),
            egui::Sense::hover(),
        );
        let now = ui.input(|i| i.time);
        let born =
            ui.data_mut(|d| *d.get_temp_mut_or_insert_with(Id::unique("toast-born"), || now));
        let out = ease_out(((now - born) / DEPLOY) as f32);
        if out < 1.0 {
            ui.ctx().request_repaint();
        }

        let cut = DISC + 4.0;
        let center = pos2(f32::midpoint(width - LENGTH - cut, DISC), HEIGHT / 2.0);
        let dial = Dial { center, cut };
        let hint = self.app.update_hint();
        let hint = hint.unwrap_or_else(|| {
            format!("{} over an item to price it", self.app.config.hotkey_quick)
        });
        let rows = [
            ("Kingsmerchant is running", bold(17.0), theme::accent()),
            (hint.as_str(), medium(15.0), theme::text()),
        ];
        ui.set_opacity(out);
        for (i, run) in rows.into_iter().enumerate() {
            let top = center.y - PITCH + PITCH * i as f32 + 1.5;
            let blade = dial
                .blade(Side::Right, top, LENGTH)
                .shifted(-50.0 * (1.0 - out));
            blade.paint(ui.painter(), theme::ink(), theme::rim());
            let rect = blade.inner();
            kit::left(ui.painter(), rect, kit::line(ui, &[run], rect.width()));
        }
        ui.set_opacity(1.0);

        let ink = theme::ink();
        round_halo(ui.painter(), center, DISC, ink.a());
        let rim = Stroke::new(1.0_f32, theme::rim());
        ui.painter().circle(center, DISC, ink, rim);
        let edge = tint(theme::accent(), ink.to_opaque(), 0.17);
        lamp(ui.painter(), center, DISC - 4.0, theme::accent(), edge);
        let icon = Rect::from_center_size(center, vec2(42.0, 42.0));
        ui.put(
            icon,
            egui::Image::new(&app_icon(ui.ctx())).fit_to_exact_size(icon.size()),
        );
    }
}
