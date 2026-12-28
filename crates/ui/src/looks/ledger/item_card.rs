//! The item copy of the form, and the slip that shows a listing's item on hover:
//! one prints a parsed [`parser::Item`], the other the trade API's raw JSON.

use egui::{pos2, vec2, Align, Color32, Id, Rect, Sense, Stroke, Ui, Vec2};
use parser::{Item, ModKind, ModSource, Modifier};

use super::listings::{heading, listing_states, State};
use super::paper::{
    self, bold, form, lines_of, link, rule, seed, set, set_block, set_cut, set_marked, slip, stamp,
    stamp_width, surface, typed, wide, with_alpha, MARGIN,
};
use super::rows::affix_title;
use super::theme::{active, legible};
use super::Screens;
use crate::looks::common::colors::frame_color;
use crate::looks::common::icons;
use crate::looks::common::markup::{
    clean_mod_markup, flagged_cat, json_pairs, mod_line_text, ModCat,
};
use crate::looks::common::{dropdown, field};
use crate::model::View;

const FRACTURED: Color32 = Color32::from_rgb(0xa2, 0x91, 0x62);
const CRAFTED: Color32 = Color32::from_rgb(0x7c, 0xc8, 0xff);
const DESECRATED: Color32 = Color32::from_rgb(0xb5, 0xe4, 0x09);
const ENCHANT: Color32 = Color32::from_rgb(0xb4, 0xb4, 0xff);
const RUNE: Color32 = Color32::from_rgb(0xe6, 0xc2, 0x5a);

const TEXT: f32 = 12.5;
const LINE_H: f32 = 17.0;

pub(super) fn source_color(source: ModSource) -> Color32 {
    match source {
        ModSource::Fractured => FRACTURED,
        ModSource::Crafted => CRAFTED,
        ModSource::Desecrated => DESECRATED,
    }
}

impl Screens<'_> {
    pub(super) fn item_sheet(&mut self, ui: &mut Ui, r: Rect) {
        rule(ui, r.left()..=r.right(), r.top(), 1.0);
        let inner = r.shrink2(vec2(MARGIN, 8.0));
        if self.app.view == View::Text {
            self.text_box(ui, inner);
            return;
        }
        let Some(item) = &self.app.item else { return };
        paper::child(ui, inner, egui::Layout::top_down(Align::Min), |ui| {
            egui::ScrollArea::vertical()
                .scroll_source(dropdown::NO_DRAG)
                .id_salt("item")
                .auto_shrink([false, false])
                .show(ui, |ui| item_lines(ui, item));
        });
    }

    pub(super) fn text_box(&mut self, ui: &mut Ui, r: Rect) {
        let t = active();
        ui.painter().rect_filled(r, 0.0, t.field);
        ui.painter().rect_stroke(
            r,
            0.0,
            Stroke::new(1.0_f32, t.form),
            egui::StrokeKind::Middle,
        );
        paper::child(
            ui,
            r.shrink(1.0),
            egui::Layout::top_down(Align::Min),
            |ui| {
                egui::ScrollArea::vertical()
                    .scroll_source(dropdown::NO_DRAG)
                    .id_salt("item-text")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let rows = ((r.height() - 14.0) / 14.0).floor().max(1.0) as usize;
                        ui.add(
                            egui::TextEdit::multiline(&mut self.app.item_text)
                                .id(Id::unique("item-text-edit"))
                                .frame(egui::Frame::NONE.inner_margin(egui::Margin::same(8)))
                                .desired_rows(rows)
                                .desired_width(f32::INFINITY)
                                .font(typed(12.5))
                                .text_color(t.field_ink)
                                .hint_text(field::hint(
                                    "Paste an item's text here",
                                    typed(12.5),
                                    ui.visuals().weak_text_color(),
                                )),
                        );
                    });
            },
        );
    }

    pub(super) fn item_tools(&mut self, ui: &mut Ui, ctx: &egui::Context, r: Rect) {
        let y = r.top() + 25.0;
        let at = pos2(r.left(), y);
        let editing = self.app.view == View::Text;
        if editing {
            let price = link(
                ui,
                at,
                Align::Min,
                "Price this text",
                false,
                Id::unique("price"),
            );
            if price.clicked() {
                self.app.view = View::Item;
                self.app.start_price_check(ctx);
            }
            let at = pos2(price.rect.right() + 14.0, y);
            if link(
                ui,
                at,
                Align::Min,
                "Show item",
                false,
                Id::unique("show-item"),
            )
            .clicked()
            {
                self.app.view = View::Item;
            }
        } else {
            let read = link(
                ui,
                at,
                Align::Min,
                "Read clipboard",
                false,
                Id::unique("read-clipboard"),
            );
            if read.clicked() {
                self.app.read_clipboard(ctx);
            }
            let at = pos2(read.rect.right() + 14.0, y);
            if link(
                ui,
                at,
                Align::Min,
                "Edit as text",
                false,
                Id::unique("edit"),
            )
            .clicked()
            {
                self.app.view = View::Text;
            }
        }
    }
}

fn line(ui: &mut Ui, height: f32) -> Rect {
    let size = vec2(ui.available_width(), height);
    ui.allocate_exact_size(size, Sense::hover()).0
}

fn divider(ui: &mut Ui) {
    let r = line(ui, 9.0);
    rule(
        ui,
        r.x_range().min..=r.x_range().max - 10.0,
        r.center().y,
        0.6,
    );
}

fn item_lines(ui: &mut Ui, item: &Item) {
    let t = active();
    let facts = item_facts(item);
    let mut row = Rect::NOTHING;
    let mut left_free = true;
    for (label, value) in &facts {
        let need = wide(ui, label, bold(12.5)) + 8.0 + wide(ui, value, typed(13.0));
        let long = need > ui.available_width() / 2.0;
        if left_free || long {
            row = line(ui, 21.0);
        }
        let column = row.width() / 2.0;
        let (x, width) = match (left_free || long, long) {
            (true, true) => (row.left(), row.width()),
            (true, false) => (row.left(), column),
            _ => (row.left() + column, column),
        };
        left_free = long || !left_free;
        let base = row.top() + 15.0;
        heading(ui, pos2(x, base), label);
        let from = x + wide(ui, label, bold(12.5)) + 8.0;
        set_cut(
            ui,
            pos2(from, base),
            value,
            typed(13.0),
            t.ink,
            x + width - from - 6.0,
        );
    }
    for rune in &item.rune_mods {
        let text = rune.trim_end_matches("(rune)").trim();
        mod_line(ui, text, Some(RUNE), "Socketed");
    }
    if !item.description.is_empty() {
        if !facts.is_empty() {
            divider(ui);
        }
        for text in &item.description {
            mod_line(ui, text, None, "");
        }
    }
    let implicit = |m: &&Modifier| m.kind == ModKind::Implicit;
    let explicit = |m: &&Modifier| m.kind != ModKind::Implicit;
    for group in [
        item.modifiers.iter().filter(implicit).collect::<Vec<_>>(),
        item.modifiers.iter().filter(explicit).collect(),
    ] {
        if group.is_empty() {
            continue;
        }
        divider(ui);
        for m in group {
            for (i, stat) in m.stats.iter().enumerate() {
                let title = if i == 0 {
                    affix_title(m)
                } else {
                    String::new()
                };
                let stat = stat.trim_end_matches(" \u{2014} Unscalable Value");
                mod_line(ui, stat, m.source.map(source_color), &title);
            }
        }
    }
}

fn item_facts(item: &Item) -> Vec<(String, String)> {
    let mut facts: Vec<(String, String)> = Vec::new();
    if !item.item_class.is_empty() {
        facts.push(("Class".to_string(), item.item_class.clone()));
    }
    let req = &item.requirements;
    let needs: Vec<String> = [
        (req.level, ""),
        (req.strength, " str"),
        (req.dexterity, " dex"),
        (req.intelligence, " int"),
    ]
    .into_iter()
    .filter_map(|(v, name)| v.map(|v| format!("{v}{name}")))
    .collect();
    if !needs.is_empty() {
        let label = if req.level.is_some() {
            "Requires level"
        } else {
            "Requires"
        };
        facts.push((label.to_string(), needs.join(", ")));
    }
    for p in &item.properties {
        let value = p.value.replace(" (augmented)", "");
        facts.push((p.name.clone(), value));
    }
    let sockets = item
        .sockets
        .as_deref()
        .map_or(0, |s| s.chars().filter(|c| *c == 'S').count());
    if sockets > 0 {
        let filled = item.rune_mods.len().min(sockets);
        facts.push((
            "Sockets".to_string(),
            format!("{filled} of {sockets} filled"),
        ));
    }
    facts
}

fn mod_line(ui: &mut Ui, text: &str, mark: Option<Color32>, title: &str) {
    let t = active();
    let full = ui.available_width() - 10.0;
    let title_w = if title.is_empty() {
        0.0
    } else {
        wide(ui, title, form(11.0)) + 14.0
    };
    let width = full - title_w - 5.0;
    let rows = lines_of(ui, text, form(TEXT), width, 3);
    let r = line(ui, 4.0 + rows as f32 * 15.5);
    let at = pos2(r.left() + 4.0, r.top() + 13.5);
    match mark {
        Some(color) => {
            set_marked(ui, at, text, form(TEXT), color, width, 3, seed(text));
        }
        None => {
            set_block(ui, at, text, form(TEXT), t.mods, width, 3);
        }
    }
    let at = pos2(r.left() + full, at.y);
    set(ui, at, Align::Max, title, form(11.0), t.soft);
}

pub(super) fn show_icon(ui: &Ui, uri: &str, rect: Rect) {
    icons::centered(ui, uri, rect);
}

fn cat_word(cat: ModCat) -> &'static str {
    match cat {
        ModCat::Implicit => "implicit",
        ModCat::Enchant => "enchant",
        ModCat::Rune => "socketed",
        ModCat::Fractured => "fractured",
        ModCat::Crafted => "crafted",
        ModCat::Desecrated => "desecrated",
        ModCat::Explicit => "",
    }
}

fn cat_mark(cat: ModCat) -> Option<Color32> {
    match cat {
        ModCat::Fractured => Some(FRACTURED),
        ModCat::Crafted => Some(CRAFTED),
        ModCat::Enchant => Some(ENCHANT),
        ModCat::Desecrated => Some(DESECRATED),
        ModCat::Rune => Some(RUNE),
        ModCat::Implicit | ModCat::Explicit => None,
    }
}

/// The bits of a listing's item shown in the hover preview.
pub(super) struct ItemPreview {
    icon: Option<String>,
    name: Option<String>,
    base: Option<String>,
    /// Trade `frameType` (0 normal, 1 magic, 2 rare, 3 unique, …) → rarity colour.
    frame_type: u64,
    states: Vec<State>,
    foil: bool,
    properties: Vec<(String, String)>,
    requirements: String,
    sockets: usize,
    mods: Vec<(ModCat, String)>,
}

impl ItemPreview {
    fn facts(&self) -> String {
        let mut facts: Vec<String> = self
            .properties
            .iter()
            .map(|(name, value)| format!("{name} {value}"))
            .collect();
        if self.sockets > 0 {
            facts.push(format!("Sockets {}", self.sockets));
        }
        if !self.requirements.is_empty() {
            facts.push(format!("Requires {}", self.requirements));
        }
        facts.join(", ")
    }
}

/// Pull the previewable fields out of a fetch result's raw `item` JSON.
pub(super) fn item_preview(item: &serde_json::Value) -> ItemPreview {
    let s = |k: &str| {
        item.get(k)
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .filter(|t| !t.is_empty())
    };

    let properties = json_pairs(item, "properties");
    let requirements = json_pairs(item, "requirements")
        .into_iter()
        .map(|(name, val)| format!("{name} {val}"))
        .collect::<Vec<_>>()
        .join(", ");
    let sockets = item
        .get("sockets")
        .and_then(serde_json::Value::as_array)
        .map_or(0, Vec::len);

    // Pull from every mod field the trade API uses, keeping each line's origin.
    let mut mods = Vec::new();
    for (key, cat) in [
        ("implicitMods", ModCat::Implicit),
        ("enchantMods", ModCat::Enchant),
        ("runeMods", ModCat::Rune),
        ("fracturedMods", ModCat::Fractured),
        ("explicitMods", ModCat::Explicit),
        ("craftedMods", ModCat::Crafted),
        ("desecratedMods", ModCat::Desecrated),
        ("scourgeMods", ModCat::Explicit),
    ] {
        if let Some(arr) = item.get(key).and_then(serde_json::Value::as_array) {
            for entry in arr {
                if let Some(line) = mod_line_text(entry) {
                    mods.push((flagged_cat(entry).unwrap_or(cat), line));
                }
            }
        }
    }
    if mods.is_empty() {
        tracing::debug!(
            name = ?item.get("name").and_then(serde_json::Value::as_str),
            keys = ?item.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()),
            "item preview has no mods"
        );
    }

    ItemPreview {
        icon: s("icon"),
        name: s("name"),
        base: s("typeLine"),
        frame_type: item
            .get("frameType")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0),
        states: listing_states(item),
        foil: item.get("foilVariation").is_some(),
        properties,
        requirements,
        sockets,
        mods,
    }
}

const SLIP_W: f32 = 430.0;
const SLIP_PAD: f32 = 12.0;
const HEAD_H: f32 = 60.0;
const SHORT_HEAD_H: f32 = 30.0;

#[derive(Debug)]
struct Slot {
    short: bool,
    mods: usize,
    top: f32,
    height: f32,
    below: bool,
}

// Never over the hovered row, and off the big figure whenever a shorter head can manage it.
fn slot(row: Rect, bounds: Rect, figure: f32, rest: f32, mods: usize) -> Slot {
    let below = bounds.bottom() - row.bottom() - 4.0;
    let above = |top: f32| row.top() - 4.0 - top;
    let tall = |short: bool, mods: usize| {
        let head = if short { SHORT_HEAD_H } else { HEAD_H };
        let gap = if mods > 0 { 8.0 } else { 0.0 };
        head + rest + gap + mods as f32 * LINE_H
    };
    let clear = below.max(above(figure));
    let short = tall(false, mods) > clear && tall(true, mods) <= clear;
    let room = below.max(above(bounds.top()));
    let fits = ((room - tall(short, 1)) / LINE_H).floor().max(0.0) as usize + 1;
    let mods = mods.min(fits);
    let height = tall(short, mods);
    let below = height <= below;
    Slot {
        short,
        mods,
        top: if below {
            row.bottom() + 4.0
        } else {
            row.top() - 4.0 - height
        },
        height,
        below,
    }
}

pub(super) fn show_preview(
    ui: &Ui,
    row: Rect,
    figure: f32,
    item: &ItemPreview,
    foot: [&str; 2],
) -> bool {
    let bounds = surface(ui.ctx()).shrink(3.0);
    let facts = item.facts();
    let width = SLIP_W - 2.0 * SLIP_PAD;
    let fact_rows = if facts.is_empty() {
        0
    } else {
        lines_of(ui, &facts, form(TEXT), width, 3)
    };
    let rest = fact_rows as f32 * LINE_H + 28.0;
    let slot = slot(row, bounds, figure, rest, item.mods.len());
    let at = pos2(bounds.left() + 40.0, slot.top);
    let size = vec2(SLIP_W, slot.height);
    slip(ui.ctx(), Id::unique("item-preview"), at, size, |ui, r| {
        print_slip(ui, r, item, &facts, fact_rows, &slot, foot);
    });
    slot.below
}

fn print_slip(
    ui: &Ui,
    r: Rect,
    item: &ItemPreview,
    facts: &str,
    fact_rows: usize,
    slot: &Slot,
    [foot, median]: [&str; 2],
) {
    let t = active();
    let left = r.left() + SLIP_PAD;
    let width = r.width() - 2.0 * SLIP_PAD;
    let right = left + width;
    let (fits, short) = (slot.mods, slot.short);
    let mut x = left;
    if let Some(icon) = &item.icon {
        let (inset, size) = if short { (4.0, 24.0) } else { (10.0, 42.0) };
        let photo = Rect::from_min_size(pos2(left, r.top() + inset), Vec2::splat(size));
        show_icon(ui, icon, photo);
        x = photo.right() + 12.0;
    }
    let mut limit = right;
    let raised = if short { 4.0 } else { 0.0 };
    for state in &item.states {
        let half = stamp_width(ui, state.word(), 10.5) / 2.0;
        let color = legible(state.ink(t.light), t.field, 4.5);
        stamp(
            ui,
            pos2(limit - half, r.top() + 22.0 - raised),
            state.word(),
            10.5,
            -4.0,
            color,
        );
        limit -= half * 2.0 + 6.0;
    }
    if item.foil {
        let at = pos2(limit, r.top() + 26.0 - raised);
        limit = set(ui, at, Align::Max, "foil", form(TEXT), t.field_soft).left() - 8.0;
    }
    let color = frame_color(item.frame_type);
    let title = item.name.as_deref().or(item.base.as_deref()).unwrap_or("");
    let lines_two = item.name.is_some() && item.base.is_some();
    let line = match (short, lines_two) {
        (true, _) => 22.0,
        (false, true) => 27.0,
        (false, false) => 36.0,
    };
    let at = pos2(x + 4.0, r.top() + line);
    let title = on_card(ui, at, title, typed(15.5), Some(color), limit - x - 8.0);
    if let (Some(_), Some(base)) = (&item.name, &item.base) {
        let (at, room) = if short {
            let x = title.right() + 12.0;
            (pos2(x, at.y), limit - x)
        } else {
            (pos2(x + 1.0, r.top() + 47.0), right - x)
        };
        if room > 30.0 {
            set_cut(ui, at, base, form(TEXT), t.field_ink, room);
        }
    }
    let mut y = r.top() + if short { SHORT_HEAD_H } else { HEAD_H };
    if fact_rows > 0 {
        let at = pos2(left, y + 13.0);
        set_block(ui, at, facts, form(TEXT), t.field_soft, width, 3);
        y += fact_rows as f32 * LINE_H;
    }
    if fits > 0 {
        ui.painter().hline(
            left..=right,
            (y + 4.0).round() + 0.5,
            Stroke::new(0.8_f32, with_alpha(t.field_ink, 0.4)),
        );
        y += 8.0;
    }
    for (cat, text) in item.mods.iter().take(fits) {
        let base = y + 13.0;
        let word = set(
            ui,
            pos2(right, base),
            Align::Max,
            cat_word(*cat),
            form(11.0),
            t.field_soft,
        );
        let at = pos2(left + 4.0, base);
        let text = clean_mod_markup(text);
        on_card(
            ui,
            at,
            &text,
            form(TEXT),
            cat_mark(*cat),
            word.left() - at.x - 10.0,
        );
        y += LINE_H;
    }
    let hidden = item.mods.len() - fits;
    let foot = if hidden > 0 {
        format!("{hidden} more mods. {foot}")
    } else {
        foot.to_string()
    };
    let y = r.bottom() - 10.0;
    let median = set(ui, pos2(right, y), Align::Max, median, bold(12.0), t.price);
    let room = median.left() - left - 10.0;
    set_cut(ui, pos2(left, y), &foot, form(11.5), t.field_soft, room);
}

fn on_card(
    ui: &Ui,
    at: egui::Pos2,
    text: &str,
    font: egui::FontId,
    mark: Option<Color32>,
    w: f32,
) -> Rect {
    let t = active();
    let dark = super::theme::ink_on(t.field) != super::theme::ink_on(Color32::WHITE);
    match mark {
        Some(color) if dark || !t.light => {
            set_cut(ui, at, text, font, legible(color, t.field, 3.0), w).0
        }
        Some(color) => set_marked(ui, at, text, font, color, w, 1, seed(text)),
        None => set_cut(ui, at, text, font, legible(t.mods, t.field, 4.5), w).0,
    }
}

#[cfg(test)]
mod tests {
    use super::{item_lines, item_preview, pos2, slot, vec2, Rect, State};
    use crate::looks::common::markup::ModCat;

    #[test]
    fn the_slip_stays_inside_and_off_the_hovered_row() {
        let bounds = Rect::from_min_max(pos2(3.0, 3.0), pos2(497.0, 564.0));
        let (first_row, figure) = (254.0, 181.0);
        for (i, mods, facts) in
            (0..10_u8).flat_map(|i| (0..14).flat_map(move |m| (0..4_u8).map(move |f| (i, m, f))))
        {
            let top = first_row + 24.0 * f32::from(i);
            let row = Rect::from_min_size(pos2(0.0, top), vec2(500.0, 24.0));
            let slot = slot(row, bounds, figure, f32::from(facts) * 17.0 + 28.0, mods);
            let bottom = slot.top + slot.height;
            assert!(
                slot.top >= bounds.top() && bottom <= bounds.bottom(),
                "{i} {slot:?}"
            );
            assert!(
                bottom <= row.top() || slot.top >= row.bottom(),
                "{i} {slot:?}"
            );
            if mods <= 5 && facts <= 1 {
                assert!(slot.top >= figure && slot.mods == mods, "{i} {slot:?}");
            }
        }
    }

    /// Headless render: confirms the mod stat text reaches the paint output.
    #[test]
    fn item_copy_prints_mod_stats() {
        let text = "Item Class: Gloves\nRarity: Rare\nSoul Caress\nWar Wraps\n--------\n\
            Evasion Rating: 94\nEnergy Shield: 29\n--------\n\
            Requires: Level 65, 44 Dex, 44 Int\n--------\nItem Level: 82\n--------\n\
            { Prefix Modifier \"Incinerating\" (Tier: 3) }\nAdds 15 to 29 Fire damage to Attacks\n\
            { Prefix Modifier \"Virile\" (Tier: 2) }\n+109 to maximum Life\n\
            { Suffix Modifier \"of the Maelstrom\" (Tier: 3) }\n+33% to Lightning Resistance";
        let item = parser::parse_item(text).expect("parse");
        assert_eq!(item.modifiers.len(), 3, "parser sanity");

        let ctx = egui::Context::default();
        (super::super::DESIGN.style)(&ctx);
        let mut texts: Vec<String> = Vec::new();
        for _ in 0..2 {
            let out = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.set_max_width(450.0);
                    egui::Area::new(egui::Id::unique("t"))
                        .show(ui.ctx(), |ui| item_lines(ui, &item));
                });
            });
            texts.clear();
            for cs in &out.shapes {
                if let egui::epaint::Shape::Text(t) = &cs.shape {
                    texts.push(t.galley.text().to_string());
                }
            }
            out.drop_without_applying_deltas();
        }
        let joined = texts.join(" | ");
        assert!(
            joined.contains("Lightning Resistance"),
            "mod stat text missing from paint output — the item copy prints no stats"
        );
    }

    #[test]
    fn preview_extracts_properties_requirements_sockets_and_categorised_mods() {
        // Mirrors the live trade2 shape: object-form mods and `[link|display]` markup.
        let json = serde_json::json!({
            "typeLine": "Corsair Coat",
            "frameType": 2,
            "corrupted": true,
            "properties": [
                {"name": "[Evasion|Evasion Rating]", "values": [["1099", 1]]},
                {"name": "Ring", "values": []}
            ],
            "requirements": [
                {"name": "Level", "values": [["80", 0]]},
                {"name": "[Dexterity|Dex]", "values": [["121", 0]]}
            ],
            "sockets": [{"group": 0}, {"group": 1}],
            "implicitMods": [{"description": "5% increased Movement Speed"}],
            "explicitMods": [
                {"description": "+101 to [Accuracy|Accuracy] Rating", "hash": "x"},
                "+132 to maximum Life"
            ],
            "desecratedMods": [{"description": "+32 to [Dexterity|Dexterity]"}]
        });
        let p = item_preview(&json);

        assert_eq!(p.states, [State::Corrupted]);
        assert_eq!(p.sockets, 2);
        assert_eq!(p.base.as_deref(), Some("Corsair Coat"));
        assert_eq!(
            p.properties,
            vec![("Evasion Rating".to_string(), "1099".to_string())]
        );
        assert_eq!(p.requirements, "Level 80, Dex 121");
        assert_eq!(p.mods.len(), 4, "object-format mods must be extracted");
        assert_eq!(p.mods[0].0, ModCat::Implicit);
        assert_eq!(p.mods[1].0, ModCat::Explicit);
        assert!(p.mods[1].1.contains("Accuracy"));
        assert_eq!(p.mods[3].0, ModCat::Desecrated);
        assert!(p.mods[3].1.contains("Dexterity"));
    }

    #[test]
    fn preview_categorises_explicit_mods_by_flags() {
        let json = serde_json::json!({
            "explicitMods": [
                {"description": "fractured", "flags": {"fractured": true, "forgemarked": true}},
                {"description": "desecrated", "flags": {"desecrated": true}},
                {"description": "crafted", "flags": {"crafted": true}},
                {"description": "other flag", "flags": {"forgemarked": true}},
                {"description": "plain"}
            ]
        });
        let cats: Vec<ModCat> = item_preview(&json).mods.iter().map(|m| m.0).collect();
        assert_eq!(
            cats,
            [
                ModCat::Fractured,
                ModCat::Desecrated,
                ModCat::Crafted,
                ModCat::Explicit,
                ModCat::Explicit
            ]
        );
    }
}
