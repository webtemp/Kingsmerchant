use egui::{Color32, ColorImage, RichText, TextureHandle, TextureOptions};

use super::theme::accent_gold;
use crate::QuickModeApp;

const HINT_COLOR: Color32 = Color32::from_rgb(0xc8, 0xca, 0xd4);
const ICON_PX: usize = 64;
const ICON_ARGB: &[u8] = include_bytes!("../../../../assets/tray/icon64.argb");

impl QuickModeApp {
    pub fn toast_content(&self, ui: &mut egui::Ui) {
        super::theme::set_active(self.theme);
        ui.horizontal(|ui| {
            ui.add(egui::Image::new(&app_icon(ui.ctx())).fit_to_exact_size(egui::vec2(48.0, 48.0)));
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.add_space(5.0);
                ui.label(
                    RichText::new("Kingsmerchant is running")
                        .color(accent_gold())
                        .strong()
                        .size(16.0),
                );
                ui.label(
                    RichText::new(format!(
                        "{} on an item to price-check",
                        self.config.hotkey_quick
                    ))
                    .color(HINT_COLOR),
                );
            });
        });
    }
}

fn app_icon(ctx: &egui::Context) -> TextureHandle {
    let id = egui::Id::new("toast-icon");
    if let Some(icon) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return icon;
    }
    let icon = ctx.load_texture("toast-icon", icon_image(), TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, icon.clone()));
    icon
}

fn icon_image() -> ColorImage {
    let rgba: Vec<u8> = ICON_ARGB
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[1], p[2], p[3], p[0]])
        .collect();
    ColorImage::from_rgba_unmultiplied([ICON_PX, ICON_PX], &rgba)
}

#[cfg(test)]
mod tests {
    use super::{icon_image, ICON_PX};

    #[test]
    fn icon_decodes_with_transparent_corners_and_opaque_centre() {
        let icon = icon_image();
        assert_eq!(icon.size, [ICON_PX, ICON_PX]);
        assert_eq!(icon[(0, 0)].a(), 0);
        assert_eq!(icon[(ICON_PX / 2, ICON_PX / 2)].a(), 255);
    }
}
