use egui::{FontData, FontDefinitions, FontFamily, Ui};

use super::kit;

pub(crate) const POPUP_WIDTH: u32 = 1024;
pub(crate) const SETTINGS_WIDTH: u32 = 860;
pub(crate) const TOAST_WIDTH: u32 = 400;

const MEDIUM: &[u8] = include_bytes!("fonts/AsapCondensed-Medium.ttf");
const BOLD: &[u8] = include_bytes!("fonts/AsapCondensed-Bold.ttf");

pub(crate) fn frame(ui: &mut Ui, width: f32, render: impl FnOnce(&mut Ui)) {
    kit::take_solid(ui.ctx());
    ui.set_width(width);
    render(ui);
    kit::note_surface_height(ui.ctx(), ui.min_rect().height());
}

pub(crate) fn configure_style(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (name, bytes, family) in [
        ("asap-medium", MEDIUM, FontFamily::Proportional),
        ("asap-bold", BOLD, FontFamily::Name(kit::BOLD.into())),
    ] {
        let data = FontData::from_static(bytes);
        fonts.font_data.insert(name.to_owned(), data);
        let mut names = vec![name.to_owned()];
        names.extend(fallback.iter().cloned());
        fonts.families.insert(family, names);
    }
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style.interaction.selectable_labels = false;
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    ctx.set_style(style);
}
