//! Right-click a mod row to search it on fractured, crafted or desecrated mods only.

use egui::{pos2, vec2, Id, Rect, Sense, Ui};

use crate::model::{source_word, StatFilterRow};

pub(crate) const HINT: &str = "Right-click to search only one kind, like fractured";

pub(crate) fn with_hint(row: &StatFilterRow, text: &str) -> String {
    match (row.narrowings.is_empty(), text.is_empty()) {
        (true, _) => text.to_string(),
        (false, true) => HINT.to_string(),
        (false, false) => format!("{text}\n{HINT}"),
    }
}

pub(crate) fn narrow_menu(ui: &mut Ui, area: Rect, row: &mut StatFilterRow) -> bool {
    if row.narrowings.is_empty() {
        return false;
    }
    let menu = Id::new(("narrow", &row.id));
    let asked = ui.input(|i| i.pointer.secondary_clicked()) && ui.rect_contains_pointer(area);
    if let Some(at) = ui.ctx().pointer_interact_pos().filter(|_| asked) {
        ui.data_mut(|d| d.insert_temp(menu, at));
        ui.memory_mut(|m| m.open_popup(menu));
    }
    if !ui.memory(|m| m.is_popup_open(menu)) {
        return false;
    }
    let at = ui.data(|d| d.get_temp(menu)).unwrap_or(area.center());
    let spot = Rect::from_min_size(pos2(at.x - 4.0, at.y - 4.0), vec2(150.0, 8.0));
    let anchor = ui.interact(spot, menu.with("anchor"), Sense::hover());
    let close = egui::PopupCloseBehavior::CloseOnClick;
    let mut picked = None;
    egui::popup_below_widget(ui, menu, &anchor, close, |ui| {
        let mut choice = |ui: &mut Ui, only, words: &str| {
            if ui.selectable_label(row.only == only, words).clicked() {
                picked = Some(only);
            }
        };
        choice(ui, None, "Any kind");
        for n in &row.narrowings {
            let words = format!("Only {}", source_word(n.source));
            choice(ui, Some(n.source), &words);
        }
    });
    let Some(only) = picked.filter(|only| *only != row.only) else {
        return false;
    };
    row.narrow(only);
    true
}
