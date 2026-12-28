use egui::text::LayoutJob;
use egui::{Color32, FontId};

// egui recolours a plain or rich hint; a laid out one keeps its own colour and font.
pub(crate) fn hint(text: &str, font: FontId, color: Color32) -> LayoutJob {
    LayoutJob::simple_singleline(text.to_owned(), font, color)
}
