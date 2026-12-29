use egui::text::LayoutJob;
use egui::{pos2, vec2, Align, Color32, Context, CursorIcon, Id, Rect, Sense, Stroke, Ui, Vec2};
use egui_phosphor::regular as ph;

use super::common::icons;
use super::picker::{
    bold, button, plain, text, CARD_FILL, CARD_HOVER, EDGE, GROUND, INK, SOFT, WARN, WELL,
};
use super::{surface_area, SurfaceFrame};
use crate::QuickModeApp;

const PAD: f32 = 20.0;
const GAP: f32 = 12.0;
const COLUMNS: usize = 4;
const CARD: Vec2 = vec2(172.0, 178.0);
const INSET: f32 = 8.0;
const WELL_H: f32 = 116.0;
const HEAD: f32 = 74.0;
const FOOT: f32 = 58.0;

pub(super) fn width(choices: usize) -> u32 {
    let across = choices.clamp(3, COLUMNS) as f32;
    (across * (CARD.x + GAP) - GAP + 2.0 * PAD) as u32
}

pub(super) fn show(app: &mut QuickModeApp, ctx: &Context, width: f32) -> SurfaceFrame {
    let area = surface_area().show(ctx, |ui| {
        egui::Frame::NONE
            .fill(GROUND)
            .stroke(Stroke::new(1.0_f32, EDGE))
            .corner_radius(10.0)
            .inner_margin(egui::Margin::symmetric(PAD as i8, 0))
            .show(ui, |ui| {
                ui.set_width(width - 2.0 * PAD);
                head(app, ui);
                cards(app, ui);
                foot(app, ui);
            });
    });
    SurfaceFrame::of(&area.response)
}

fn head(app: &mut QuickModeApp, ui: &mut Ui) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEAD), Sense::hover());
    let close = Rect::from_center_size(pos2(row.right() - 15.0, row.center().y), Vec2::splat(30.0));
    if button(ui, close, ph::X, "close").clicked() {
        app.close_requested = true;
    }
    let room = close.left() - row.left() - 12.0;
    let title = text(ui, "Which unique is it?", bold(20.0), INK, room);
    let (words, color) = match &app.hint {
        Some(hint) => (hint.as_str(), WARN),
        None => ("Pick the picture that matches your item in the game.", SOFT),
    };
    let words = text(ui, words, plain(13.5), color, room);
    let top = row.center().y - (title.size().y + 3.0 + words.size().y) / 2.0;
    let under = top + title.size().y + 3.0;
    ui.painter().galley(pos2(row.left(), top), title, INK);
    ui.painter().galley(pos2(row.left(), under), words, color);
}

fn cards(app: &mut QuickModeApp, ui: &mut Ui) {
    let names = app.unnamed.as_ref().map(|u| u.names.clone());
    let names = names.unwrap_or_default();
    let mut picked = None;
    for (n, row) in names.chunks(COLUMNS).enumerate() {
        if n > 0 {
            ui.add_space(GAP);
        }
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), CARD.y), Sense::hover());
        let span = row.len() as f32 * (CARD.x + GAP) - GAP;
        let mut x = area.center().x - span / 2.0;
        for name in row {
            let rect = Rect::from_min_size(pos2(x.round(), area.top()), CARD);
            if card(ui, rect, name, app.icons.url(name).as_deref()) {
                picked = Some(name);
            }
            x += CARD.x + GAP;
        }
    }
    if let Some(name) = picked {
        app.name_unique(ui.ctx(), Some(name));
    }
}

fn card(ui: &Ui, rect: Rect, name: &str, icon: Option<&str>) -> bool {
    let resp = ui
        .interact(rect, Id::unique(("unique", name)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let (fill, edge) = if resp.hovered() {
        (CARD_HOVER, SOFT)
    } else {
        (CARD_FILL, EDGE)
    };
    let p = ui.painter();
    let edge = Stroke::new(1.0_f32, edge);
    p.rect(rect, 8.0, fill, edge, egui::StrokeKind::Middle);
    let well = Rect::from_min_size(
        rect.min + Vec2::splat(INSET),
        vec2(rect.width() - 2.0 * INSET, WELL_H),
    );
    p.rect_filled(well, 4.0, WELL);
    if let Some(uri) = icon {
        icons::centered(ui, uri, well.shrink(8.0));
    } else {
        let words = text(ui, "No picture", plain(13.5), SOFT, well.width());
        p.galley(well.center() - words.size() / 2.0, words, SOFT);
    }
    let mut words = LayoutJob::simple(name.to_owned(), bold(14.5), INK, well.width());
    words.halign = Align::Center;
    let words = p.layout_job(words);
    let under = Rect::from_min_max(pos2(well.left(), well.bottom()), rect.max);
    let at = pos2(well.center().x, under.center().y - words.size().y / 2.0);
    p.galley(at, words, Color32::WHITE);
    resp.clicked()
}

fn foot(app: &mut QuickModeApp, ui: &mut Ui) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), FOOT), Sense::hover());
    let all = Rect::from_center_size(row.center(), vec2(270.0, 30.0));
    if button(ui, all, "None of these, search them all", "all").clicked() {
        app.name_unique(ui.ctx(), None);
    }
}
