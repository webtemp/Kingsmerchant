//! The loaded item in full ([`parser::Item`]) and the card for a listing's item (trade API JSON).

use std::sync::Arc;

use egui::{pos2, vec2, Align2, Color32, Galley, Layout, Rect, Stroke, Ui};
use egui_phosphor::regular as ph;
use parser::{Item, ModKind, ModSource, Modifier};

use super::Screens;
use crate::looks::common::colors::{frame_color, rarity_color};
use crate::looks::common::dropdown;
use crate::looks::common::icons;
use crate::looks::common::markup::{
    clean_mod_markup, flagged_cat, json_pairs, mod_line_text, ModCat,
};
use crate::looks::common::potential::potential_text;
use crate::model::View;

use super::kit::{self, body, line, paragraph, put, strong, Explain, Tone, RADIUS};
use super::theme::{active, mix, readable};
use super::Outcome;

const PROP_COLOR: Color32 = Color32::from_rgb(0x9f, 0xc3, 0xdd);
const FRACTURED_TEXT: Color32 = Color32::from_rgb(0xa2, 0x91, 0x62);
const CRAFTED_TEXT: Color32 = Color32::from_rgb(0x7c, 0xc8, 0xff);
const ENCHANT_TEXT: Color32 = Color32::from_rgb(0xb4, 0xb4, 0xff);
const DESECRATED_TEXT: Color32 = Color32::from_rgb(0xb5, 0xe4, 0x09);
const RUNE_TEXT: Color32 = Color32::from_rgb(0xe6, 0xc2, 0x5a);
const CORRUPTED_TEXT: Color32 = Color32::from_rgb(0xf0, 0x6a, 0x6a);
const MIRRORED_TEXT: Color32 = Color32::from_rgb(0x8f, 0xab, 0xff);
const FOIL_TEXT: Color32 = Color32::from_rgb(0xe6, 0xc2, 0x5a);

const ITEM_ICON: f32 = 48.0;
const LINE_GAP: f32 = 3.0;

impl Screens<'_> {
    pub(super) fn item_drawer(&mut self, ui: &mut Ui, ctx: &egui::Context, out: &mut Outcome) {
        kit::row(ui, 26.0, |ui, rect| {
            kit::ltr(ui, rect, 0.0, |ui| {
                kit::choices(
                    ui,
                    &mut self.app.view,
                    [(View::Item, "Item", ""), (View::Text, "Text", "")],
                );
            });
            kit::rtl(ui, rect, 8.0, |ui| {
                if self.app.item.is_some()
                    && kit::button(
                        ui,
                        &format!("Craft of Exile {}", ph::ARROW_UP_RIGHT),
                        Tone::Plain,
                    )
                    .tip("Open this item in Craft of Exile's crafting simulator")
                    .clicked()
                {
                    out.open_url = Some(self.app.craft_of_exile_url());
                }
                self.read_clipboard_button(ui, ctx);
            });
        });
        ui.add_space(10.0);
        match self.app.view {
            View::Text => self.item_text_editor(ui, ctx),
            View::Item => {
                if let Some(item) = &self.app.item {
                    item_card(ui, item, self.app.icon_url.as_deref());
                } else {
                    let text = if self.app.item_text.trim().is_empty() {
                        "Nothing copied yet. Hover an item in the game and copy it."
                    } else {
                        "The copied text isn't a POE2 item. Switch to Text to edit it."
                    };
                    paragraph(ui, text, 14.5, active().dim);
                }
            }
        }
    }

    fn item_text_editor(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let theme = active();
        egui::Frame::NONE
            .fill(theme.well)
            .corner_radius(RADIUS)
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .scroll_source(dropdown::NO_DRAG)
                    .max_height(300.0)
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut self.app.item_text)
                                .frame(
                                    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(4, 2)),
                                )
                                .desired_rows(8)
                                .desired_width(f32::INFINITY)
                                .text_color(theme.ground_ink)
                                .font(egui::FontId::monospace(13.0)),
                        );
                    });
            });
        ui.add_space(8.0);
        kit::row(ui, 26.0, |ui, rect| {
            kit::ltr(ui, rect, 0.0, |ui| {
                if kit::button(ui, "Price this text", Tone::Loud).clicked() {
                    self.app.start_price_check(ctx);
                    if self.app.item.is_some() {
                        self.app.view = View::Item;
                    } else {
                        self.app.looks.strip.drawer_item = self.app.last_query_hash;
                    }
                }
            });
        });
    }
}

fn item_card(ui: &mut Ui, item: &Item, icon_url: Option<&str>) {
    let theme = active();
    let full = ui.available_width();
    let top = ui.cursor().min;
    let mut width = full;
    if let Some(url) = icon_url {
        width -= ITEM_ICON + 12.0;
        let at = pos2(top.x + full - ITEM_ICON, top.y);
        show_icon(ui, url, Rect::from_min_size(at, vec2(ITEM_ICON, ITEM_ICON)));
    }

    let mut facts = vec![(meta_text(item), theme.dim)];
    facts.extend(potential_text(item).map(|text| (text, PROP_COLOR)));
    facts.extend(state_words(item));
    facts.retain(|(text, _)| !text.is_empty());
    flow(ui, &facts, width);

    let props: Vec<(String, Color32)> = item
        .properties
        .iter()
        .map(|p| (format!("{} {}", p.name, p.value), PROP_COLOR))
        .chain(socket_text(item).map(|s| (s, PROP_COLOR)))
        .collect();
    if !props.is_empty() {
        ui.add_space(4.0);
        flow(ui, &props, width);
    }
    let bottom = top.y + ITEM_ICON + 4.0;
    if icon_url.is_some() && ui.cursor().top() < bottom {
        ui.add_space(bottom - ui.cursor().top());
    }

    if !item.description.is_empty() {
        kit::hairline(ui, 6.0, 7.0);
        for text in &item.description {
            paragraph(ui, text, 14.5, PROP_COLOR);
            ui.add_space(LINE_GAP);
        }
    }
    let (implicit, explicit): (Vec<_>, Vec<_>) = item
        .modifiers
        .iter()
        .partition(|m| m.kind == ModKind::Implicit);
    if !item.rune_mods.is_empty() || !implicit.is_empty() {
        kit::hairline(ui, 6.0, 5.0);
        for rune in &item.rune_mods {
            let text = rune.trim_end_matches("(rune)").trim();
            mod_line(ui, text, RUNE_TEXT, "socketed", RUNE_TEXT);
        }
        for m in implicit {
            render_mod(ui, m);
        }
    }
    if !explicit.is_empty() {
        kit::hairline(ui, 6.0, 5.0);
        for m in explicit {
            render_mod(ui, m);
        }
    }
}

fn flow(ui: &mut Ui, parts: &[(String, Color32)], width: f32) {
    const GAP: f32 = 14.0;
    const LINE: f32 = 19.0;
    let left = ui.cursor().left();
    let mut x = 0.0;
    let mut y = ui.cursor().top();
    let start = y;
    for (text, color) in parts {
        let galley = line(ui, text, body(14.0), *color, width);
        if x > 0.0 && x + galley.size().x > width {
            x = 0.0;
            y += LINE;
        }
        let w = galley.size().x;
        put(ui, pos2(left + x, y), Align2::LEFT_TOP, galley);
        x += w + GAP;
    }
    if !parts.is_empty() {
        ui.add_space(y - start + LINE);
    }
}

fn state_words(item: &Item) -> Vec<(String, Color32)> {
    let theme = active();
    let mut out: Vec<(String, Color32)> = [
        (item.corrupted, "Corrupted", CORRUPTED_TEXT),
        (item.mirrored, "Mirrored", MIRRORED_TEXT),
        (item.fractured, "Fractured", FRACTURED_TEXT),
        (item.unidentified, "Unidentified", theme.ink),
    ]
    .into_iter()
    .filter(|(on, ..)| *on)
    .map(|(_, word, color)| (word.to_string(), color))
    .collect();
    out.extend(item.flags.iter().map(|flag| {
        let color = if flag.starts_with("Foil") {
            FOIL_TEXT
        } else {
            theme.ink
        };
        (flag.clone(), color)
    }));
    out
}

fn meta_text(item: &Item) -> String {
    let mut meta: Vec<String> = Vec::new();
    if !item.item_class.is_empty() {
        meta.push(item.item_class.clone());
    }
    if let Some(ilvl) = item.item_level {
        meta.push(format!("item level {ilvl}"));
    }
    if let Some(q) = item.quality {
        meta.push(format!("quality +{q}%"));
    }
    let req = &item.requirements;
    let needs: Vec<String> = [
        (req.level, "level"),
        (req.strength, "Str"),
        (req.dexterity, "Dex"),
        (req.intelligence, "Int"),
    ]
    .into_iter()
    .filter_map(|(value, word)| {
        let value = value?;
        Some(if word == "level" {
            format!("{word} {value}")
        } else {
            format!("{value} {word}")
        })
    })
    .collect();
    if !needs.is_empty() {
        meta.push(format!("needs {}", needs.join(", ")));
    }
    meta.join(", ")
}

fn socket_text(item: &Item) -> Option<String> {
    let count = item
        .sockets
        .as_deref()
        .map_or(0, |s| s.chars().filter(|c| *c == 'S').count());
    let filled = item.rune_mods.len().min(count);
    (count > 0).then(|| format!("Sockets {filled}/{count} filled"))
}

fn mod_line(ui: &mut Ui, text: &str, color: Color32, note: &str, note_color: Color32) {
    kit::row(ui, 21.0, |ui, rect| {
        let mid = rect.center().y;
        let note = line(ui, note, body(13.5), note_color, 260.0);
        let right = put(ui, pos2(rect.right(), mid), Align2::RIGHT_CENTER, note).left();
        let galley = line(ui, text, body(14.5), color, right - rect.left() - 12.0);
        let elided = galley.elided;
        let shown = put(ui, pos2(rect.left(), mid), Align2::LEFT_CENTER, galley);
        if elided {
            let id = ui.auto_id_with("mod");
            ui.interact(shown, id, egui::Sense::hover()).tip(text);
        }
    });
}

fn render_mod(ui: &mut Ui, m: &Modifier) {
    let theme = active();
    let color = source_text_color(m.source);
    let note = mod_note(m);
    for (i, stat) in m.stats.iter().enumerate() {
        let note = if i == 0 { note.as_str() } else { "" };
        let note_color = if m.source.is_some() { color } else { theme.dim };
        mod_line(ui, stat, color, note, note_color);
    }
}

fn mod_note(m: &Modifier) -> String {
    let source = m.source.map(|s| match s {
        ModSource::Desecrated => "desecrated",
        ModSource::Fractured => "fractured",
        ModSource::Crafted => "crafted",
    });
    let kind = match &m.kind {
        ModKind::Implicit => "implicit",
        ModKind::Prefix => "prefix",
        ModKind::Suffix => "suffix",
        ModKind::Unique => "",
        ModKind::Other(s) => s.as_str(),
    };
    let what = format!("{} {kind}", source.unwrap_or_default());
    let tier = m.tier.map_or_default(|t| format!("T{t}"));
    [m.name.as_deref().unwrap_or_default(), what.trim(), &tier]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn stat_color(id: &str) -> Color32 {
    match id.split('.').next() {
        Some("fractured") => FRACTURED_TEXT,
        Some("crafted") => CRAFTED_TEXT,
        Some("desecrated") => DESECRATED_TEXT,
        Some("enchant") => ENCHANT_TEXT,
        Some("rune") => RUNE_TEXT,
        _ => active().affix_blue,
    }
}

pub(super) fn source_text_color(source: Option<ModSource>) -> Color32 {
    match source {
        Some(ModSource::Fractured) => FRACTURED_TEXT,
        Some(ModSource::Crafted) => CRAFTED_TEXT,
        Some(ModSource::Desecrated) => DESECRATED_TEXT,
        None => active().affix_blue,
    }
}

pub(super) fn title_color(ui: &Ui, item: &Item) -> Color32 {
    if is_foil(item) {
        foil_shimmer(ui.input(|i| i.time))
    } else {
        readable(rarity_color(&item.rarity), active().header_bg)
    }
}

/// Whether the item copied as a foil unique (a `"Foil …"` flag).
fn is_foil(item: &Item) -> bool {
    item.flags.iter().any(|f| f.starts_with("Foil"))
}

/// A slowly-cycling holographic colour for a foil title, given the egui clock (s).
fn foil_shimmer(time: f64) -> Color32 {
    let hue = (time / 7.0).rem_euclid(1.0) as f32;
    egui::ecolor::Hsva::new(hue, 0.45, 1.0, 1.0).into()
}

fn show_icon(ui: &mut Ui, uri: &str, area: Rect) {
    kit::region(
        ui,
        area,
        Layout::centered_and_justified(egui::Direction::TopDown),
        |ui| {
            ui.add(
                egui::Image::new(uri)
                    .fit_to_exact_size(area.size())
                    .show_loading_spinner(false),
            )
        },
    );
    let ctx = ui.ctx();
    icons::track(ctx, uri);
}

fn cat_word(cat: ModCat) -> Option<&'static str> {
    match cat {
        ModCat::Implicit => Some("implicit"),
        ModCat::Enchant => Some("enchant"),
        ModCat::Rune => Some("socketed"),
        ModCat::Fractured => Some("fractured"),
        ModCat::Crafted => Some("crafted"),
        ModCat::Desecrated => Some("desecrated"),
        ModCat::Explicit => None,
    }
}

fn cat_text_color(cat: ModCat) -> Color32 {
    match cat {
        ModCat::Fractured => FRACTURED_TEXT,
        ModCat::Crafted => CRAFTED_TEXT,
        ModCat::Enchant => ENCHANT_TEXT,
        ModCat::Desecrated => DESECRATED_TEXT,
        ModCat::Rune => RUNE_TEXT,
        ModCat::Implicit | ModCat::Explicit => active().affix_blue,
    }
}

/// The bits of a listing's item shown beside the list.
pub(super) struct ItemPreview {
    icon: Option<String>,
    name: Option<String>,
    base: Option<String>,
    /// Trade `frameType` (0 normal, 1 magic, 2 rare, 3 unique, …) → rarity colour.
    frame_type: u64,
    corrupted: bool,
    foil: bool,
    properties: Vec<(String, String)>,
    requirements: String,
    sockets: usize,
    mods: Vec<(ModCat, String)>,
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
        .join(" · ");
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
        corrupted: item
            .get("corrupted")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        foil: item.get("foilVariation").is_some(),
        properties,
        requirements,
        sockets,
        mods,
    }
}

const PREVIEW_ICON: f32 = 40.0;

pub(super) struct PreviewLayout {
    lines: Vec<(f32, Arc<Galley>)>,
    rules: Vec<f32>,
    height: f32,
}

impl PreviewLayout {
    pub(super) fn new(ui: &Ui, item: &ItemPreview, width: f32) -> Self {
        let theme = active();
        let color = readable(frame_color(item.frame_type), theme.header_bg);
        let mut out = PreviewLayout {
            lines: Vec::new(),
            rules: Vec::new(),
            height: 0.0,
        };
        let head_w = width - item.icon.as_ref().map_or(0.0, |_| PREVIEW_ICON + 8.0);
        if let Some(name) = &item.name {
            out.push(ui, name, strong(15.5), color, head_w);
        }
        if let Some(base) = &item.base {
            out.push(ui, base, body(14.0), color, head_w);
        }
        if item.icon.is_some() {
            out.height = out.height.max(PREVIEW_ICON);
        }
        if item.corrupted {
            out.push(ui, "Corrupted", strong(13.5), CORRUPTED_TEXT, width);
        }
        if item.foil {
            out.push(ui, "Foil", strong(13.5), FOIL_TEXT, width);
        }
        let mut facts: Vec<String> = item
            .properties
            .iter()
            .map(|(name, value)| format!("{name} {value}"))
            .collect();
        if item.sockets > 0 {
            facts.push(format!("Sockets {}", item.sockets));
        }
        if !facts.is_empty() || !item.requirements.is_empty() {
            out.rule();
        }
        for fact in &facts {
            out.push(ui, fact, body(13.5), PROP_COLOR, width);
        }
        if !item.requirements.is_empty() {
            let needs = format!("Requires {}", item.requirements);
            out.push(ui, &needs, body(13.0), theme.ground_dim, width);
        }
        if !item.mods.is_empty() {
            out.rule();
            for (cat, text) in &item.mods {
                let text = clean_mod_markup(text);
                let text = match cat_word(*cat) {
                    Some(word) => format!("{text} ({word})"),
                    None => text,
                };
                out.push(ui, &text, body(13.5), cat_text_color(*cat), width);
                out.height += 1.0;
            }
        }
        out
    }

    fn push(&mut self, ui: &Ui, text: &str, font: egui::FontId, color: Color32, width: f32) {
        let galley = ui.painter().layout(text.to_owned(), font, color, width);
        let h = galley.size().y;
        self.lines.push((self.height, galley));
        self.height += h + 1.0;
    }

    fn rule(&mut self) {
        self.rules.push(self.height + 4.0);
        self.height += 9.0;
    }

    pub(super) fn height(&self) -> f32 {
        self.height
    }
}

pub(super) fn paint_preview(ui: &mut Ui, card: Rect, item: &ItemPreview, layout: &PreviewLayout) {
    let theme = active();
    ui.painter().rect_filled(card, RADIUS, theme.well);
    let inner = card.shrink2(vec2(10.0, 8.0));
    if let Some(icon) = &item.icon {
        let at = pos2(inner.right() - PREVIEW_ICON, inner.top());
        show_icon(
            ui,
            icon,
            Rect::from_min_size(at, vec2(PREVIEW_ICON, PREVIEW_ICON)),
        );
    }
    for y in &layout.rules {
        ui.painter().hline(
            inner.x_range(),
            inner.top() + y,
            Stroke::new(1.0_f32, mix(theme.header_bg, theme.ground_ink, 0.2)),
        );
    }
    for (y, galley) in &layout.lines {
        put(
            ui,
            inner.min + vec2(0.0, *y),
            Align2::LEFT_TOP,
            Arc::clone(galley),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{item_card, item_preview, mod_note};
    use crate::looks::common::markup::ModCat;

    /// Headless render: confirms the mod stat text reaches the paint output.
    #[test]
    fn item_card_renders_mod_stats() {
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
                        .show(ui.ctx(), |ui| item_card(ui, &item, None));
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
            "mod stat text missing from paint output — card renders no stats"
        );
    }

    #[test]
    fn mod_note_names_the_affix_its_source_and_tier() {
        let mut m = parser::Modifier {
            kind: parser::ModKind::Prefix,
            source: Some(parser::ModSource::Crafted),
            name: Some("Virile".to_string()),
            tier: Some(2),
            tags: Vec::new(),
            stats: Vec::new(),
        };
        assert_eq!(mod_note(&m), "Virile, crafted prefix, T2");
        (m.source, m.name, m.tier) = (None, None, None);
        assert_eq!(mod_note(&m), "prefix");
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

        assert!(p.corrupted);
        assert_eq!(p.sockets, 2);
        assert_eq!(p.base.as_deref(), Some("Corsair Coat"));
        assert_eq!(
            p.properties,
            vec![("Evasion Rating".to_string(), "1099".to_string())]
        );
        assert_eq!(p.requirements, "Level 80 · Dex 121");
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
