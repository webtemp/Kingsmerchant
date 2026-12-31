use std::sync::Arc;

use egui::text::LayoutJob;
use egui::{
    pos2, vec2, Color32, ColorImage, Context, CursorIcon, FontFamily, FontId, Galley, Id, Margin,
    Pos2, Rect, Response, Sense, Stroke, TextureHandle, TextureOptions, Ui, Vec2,
};
use egui_phosphor::regular as ph;

use super::{surface_area, two_pane, Look, SurfaceFrame};
use crate::QuickModeApp;

pub(super) const WIDTH: u32 = 1300;
const PAD: f32 = 28.0;
const GAP: f32 = 16.0;
const COLUMNS: usize = 4;
const CARD: Vec2 = vec2((WIDTH as f32 - 2.0 * PAD - 3.0 * GAP) / 4.0, 348.0);
const PICTURE: Vec2 = vec2(CARD.x - 2.0 * INSET, 256.0);
const INSET: f32 = 9.0;
const HEAD: f32 = 74.0;

pub(super) const GROUND: Color32 = Color32::from_rgb(0x1c, 0x1d, 0x20);
pub(super) const CARD_FILL: Color32 = Color32::from_rgb(0x27, 0x29, 0x2d);
pub(super) const CARD_HOVER: Color32 = Color32::from_rgb(0x30, 0x33, 0x38);
pub(super) const WELL: Color32 = Color32::from_rgb(0x12, 0x13, 0x15);
pub(super) const EDGE: Color32 = Color32::from_rgb(0x42, 0x45, 0x4b);
pub(super) const INK: Color32 = Color32::from_rgb(0xf0, 0xf1, 0xf3);
pub(super) const SOFT: Color32 = Color32::from_rgb(0xb2, 0xb6, 0xbd);
pub(super) const PICKED: Color32 = Color32::from_rgb(0x7c, 0xc4, 0xff);
pub(super) const WARN: Color32 = Color32::from_rgb(0xff, 0xb4, 0x54);

pub(super) fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub(super) fn plain(size: f32) -> FontId {
    FontId::proportional(size)
}

pub(super) fn configure_style(ctx: &Context) {
    ctx.set_fonts(two_pane::fonts());
    ctx.global_style_mut(|style| {
        style.interaction.selectable_labels = false;
        style.spacing.item_spacing = Vec2::ZERO;
    });
}

pub(super) fn show(app: &mut QuickModeApp, ctx: &Context, width: f32) -> SurfaceFrame {
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.settings_close_requested = true;
    }
    let area = surface_area().show(ctx, |ui| {
        egui::Frame::NONE
            .fill(GROUND)
            .stroke(Stroke::new(1.0_f32, EDGE))
            .corner_radius(10.0)
            .inner_margin(Margin {
                bottom: PAD as i8,
                ..Margin::symmetric(PAD as i8, 0)
            })
            .show(ui, |ui| {
                ui.set_width(width - 2.0 * PAD);
                head(app, ui);
                cards(app, ui);
            });
    });
    SurfaceFrame::of(&area.response)
}

fn head(app: &mut QuickModeApp, ui: &mut Ui) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEAD), Sense::hover());
    let close = Rect::from_center_size(pos2(row.right() - 15.0, row.center().y), Vec2::splat(30.0));
    if button(ui, close, ph::X, "close").clicked() {
        app.settings_close_requested = true;
    }
    let settings = Rect::from_min_size(close.left_top() - vec2(108.0, 0.0), vec2(96.0, 30.0));
    if button(ui, settings, "Settings", "settings").clicked() {
        app.picking_look = false;
    }
    let price = Rect::from_min_size(settings.left_top() - vec2(140.0, 0.0), vec2(128.0, 30.0));
    if button(ui, price, "Back to price", "price").clicked() {
        app.pop_requested = true;
    }

    let title = text(ui, "Choose your look", bold(21.0), INK, 400.0);
    let room = price.left() - row.left() - 20.0;
    let (words, color) = advice(app);
    let words = text(ui, &words, plain(13.5), color, room);
    let top = row.center().y - (title.size().y + 3.0 + words.size().y) / 2.0;
    let under = top + title.size().y + 3.0;
    ui.painter().galley(pos2(row.left(), top), title, INK);
    ui.painter().galley(pos2(row.left(), under), words, color);
}

fn advice(app: &QuickModeApp) -> (String, Color32) {
    if app.config_file.invalid().is_some() {
        let words = "config.json has a mistake in it, so your choice can't be saved. \
                     Settings can overwrite the file.";
        return (words.to_string(), WARN);
    }
    match &app.settings_note {
        Some(note) => (note.clone(), WARN),
        None => (
            "Click one to use it from now on. Each look keeps its own colours.".to_string(),
            SOFT,
        ),
    }
}

fn cards(app: &mut QuickModeApp, ui: &mut Ui) {
    let left = ui.cursor().left();
    let mut picked = None;
    for (n, row) in Look::ALL.chunks(COLUMNS).enumerate() {
        if n > 0 {
            ui.add_space(GAP);
        }
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), CARD.y), Sense::hover());
        let span = row.len() as f32 * (CARD.x + GAP) - GAP;
        let mut x = left + (area.width() - span) / 2.0;
        for look in row {
            let rect = Rect::from_min_size(pos2(x.round(), area.top()), CARD);
            if card(ui, rect, *look, *look == app.config.look).clicked() {
                picked = Some(*look);
            }
            x += CARD.x + GAP;
        }
    }
    if let Some(look) = picked {
        app.pick_look(look, ui.ctx());
    }
}

fn card(ui: &Ui, rect: Rect, look: Look, current: bool) -> Response {
    let design = look.design();
    let resp = ui
        .interact(rect, Id::unique(("look", design.id)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let fill = if resp.hovered() {
        CARD_HOVER
    } else {
        CARD_FILL
    };
    let edge = match (current, resp.hovered()) {
        (true, _) => Stroke::new(2.0_f32, PICKED),
        (false, true) => Stroke::new(1.0_f32, SOFT),
        (false, false) => Stroke::new(1.0_f32, EDGE),
    };
    let p = ui.painter();
    p.rect(rect, 8.0, fill, edge, egui::StrokeKind::Middle);

    let well = Rect::from_min_size(rect.min + Vec2::splat(INSET), PICTURE);
    p.rect_filled(well, 4.0, WELL);
    let picture = picture(ui.ctx(), look);
    let size = picture.resolution_vec2();
    let at = (well.center() - size / 2.0).round();
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    p.image(
        picture.id(),
        Rect::from_min_size(at, size),
        uv,
        Color32::WHITE,
    );

    let name = text(ui, design.name, bold(16.0), INK, PICTURE.x);
    let mut y = well.bottom() + 9.0;
    if current {
        let tag = format!("{}  In use", ph::CHECK);
        let tag = text(ui, &tag, plain(13.5), PICKED, PICTURE.x);
        let at = pos2(well.right() - tag.size().x, y + 2.0);
        p.galley(at, tag, PICKED);
    }
    let name_h = name.size().y;
    p.galley(pos2(well.left(), y), name, INK);
    y += name_h + 3.0;
    let line = text(ui, design.line, plain(13.5), SOFT, PICTURE.x);
    p.galley(pos2(well.left(), y), line, SOFT);
    resp
}

pub(super) fn text(ui: &Ui, words: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let job = LayoutJob::simple(words.to_owned(), font, color, width);
    ui.painter().layout_job(job)
}

pub(super) fn button(ui: &Ui, rect: Rect, words: &str, id: &str) -> Response {
    let resp = ui
        .interact(rect, Id::unique(("picker", id)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let fill = if resp.hovered() {
        CARD_HOVER
    } else {
        CARD_FILL
    };
    ui.painter().rect(
        rect,
        6.0,
        fill,
        Stroke::new(1.0_f32, EDGE),
        egui::StrokeKind::Middle,
    );
    let words = text(ui, words, plain(14.0), INK, rect.width());
    let at = rect.center() - words.size() / 2.0;
    ui.painter().galley(at, words, INK);
    resp
}

fn picture(ctx: &Context, look: Look) -> TextureHandle {
    let design = look.design();
    let id = Id::unique(("look-picture", design.id));
    if let Some(picture) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return picture;
    }
    let texture = ctx.load_texture(design.id, decode(design.picture), TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    texture
}

fn decode(png: &[u8]) -> ColorImage {
    let Ok(image) = image::load_from_memory(png) else {
        return ColorImage::example();
    };
    let image = image.into_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, image.as_raw())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_has_a_picture_that_fits_its_card_and_a_short_line() {
        for look in Look::ALL {
            let design = look.design();
            let picture = image::load_from_memory(design.picture).unwrap();
            let size = vec2(picture.width() as f32, picture.height() as f32);
            assert!(size.x <= PICTURE.x && size.y <= PICTURE.y, "{}", design.id);
            assert!(size.x == PICTURE.x || size.y == PICTURE.y, "{}", design.id);
            assert!((20..=70).contains(&design.line.len()), "{}", design.id);
        }
    }
}
