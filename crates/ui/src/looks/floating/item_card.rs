use egui::{Color32, Id, Rect, Sense, Ui};
use parser::{Item, ModKind, ModSource, Modifier};

use super::kit::{self, bold, medium};
use super::shape::{Blade, Side};
use super::theme::{self, affix};
use super::wings::Wings;
use crate::looks::common::colors::{frame_color, rarity_color};
use crate::looks::common::icons;
use crate::looks::common::markup::{
    clean_mod_markup, flagged_cat, json_pairs, mod_line_text, ModCat,
};
use crate::looks::common::potential::potential_text;

const PROPERTY: Color32 = rgb(0x9c, 0xc3, 0xdf);
const FRACTURED: Color32 = rgb(0xa2, 0x91, 0x62);
const CRAFTED: Color32 = rgb(0x7c, 0xc8, 0xff);
const ENCHANT: Color32 = rgb(0xb4, 0xb4, 0xff);
const DESECRATED: Color32 = rgb(0xb5, 0xe4, 0x09);
const RUNE: Color32 = rgb(0xe6, 0xc2, 0x5a);

const CORRUPTED_TAG: (&str, Color32) = ("corrupted", rgb(0xff, 0x7d, 0x73));
const MIRRORED_TAG: (&str, Color32) = ("mirrored", rgb(0x9f, 0xb8, 0xff));
const FRACTURED_TAG: (&str, Color32) = ("fractured", rgb(0xc8, 0xb5, 0x80));
const UNIDENTIFIED_TAG: (&str, Color32) = ("unidentified", rgb(0xd0, 0xd4, 0xda));
const SANCTIFIED_TAG: (&str, Color32) = ("sanctified", rgb(0xd9, 0xb3, 0xff));
const FOIL_TAG: (&str, Color32) = ("foil", rgb(0xff, 0xe0, 0x90));
const PLAIN_TAG: Color32 = rgb(0xc4, 0xca, 0xd2);

const TEXT: f32 = 15.0;
const PROSE: f32 = 14.0;
const PAIRS_CHARS: usize = 46;

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub(super) type Tag = (String, Color32);

pub(super) enum Line {
    Text {
        text: String,
        color: Color32,
        note: String,
        more: String,
    },
    Pairs(Vec<(String, String)>),
    Tags(Vec<Tag>),
}

impl Line {
    fn text(text: impl Into<String>, color: Color32) -> Self {
        Line::Text {
            text: text.into(),
            color,
            note: String::new(),
            more: String::new(),
        }
    }
}

pub(super) struct Sheet {
    icon: Option<String>,
    title: String,
    base: String,
    color: Color32,
    tags: Vec<Tag>,
    pub(super) lines: Vec<Line>,
}

impl Sheet {
    pub(super) fn header(&self, ui: &mut Ui, blade: &Blade) {
        let mut rect = blade.inner();
        if let Some(icon) = &self.icon {
            let spot = Rect::from_min_size(
                egui::pos2(rect.min.x, rect.center().y - 13.0),
                egui::vec2(26.0, 26.0),
            );
            show_icon(ui, icon, spot);
            rect.min.x += 33.0;
        }
        let mut runs = vec![(self.title.as_str(), bold(17.0), self.color)];
        if !self.base.is_empty() {
            runs.push(("  ", medium(TEXT), self.color));
            runs.push((&self.base, medium(TEXT), self.color.gamma_multiply(0.8)));
        }
        for (tag, color) in &self.tags {
            runs.push(("  ", medium(TEXT), *color));
            runs.push((tag, medium(PROSE), *color));
        }
        let galley = kit::line(ui, &runs, rect.width());
        kit::left(ui.painter(), rect, galley);
    }

    pub(super) fn rows(&self, ui: &mut Ui, wings: &Wings, side: Side, from: usize) {
        for (i, line) in self.lines.iter().enumerate() {
            let Some(blade) = wings.row(ui, side, from + i) else {
                continue;
            };
            blade.paint(ui.painter(), theme::ink(), theme::rim());
            wings.content(ui);
            draw_line(ui, &blade, line, Id::unique("sheet-line").with((from, i)));
        }
        ui.set_opacity(1.0);
    }
}

fn draw_line(ui: &Ui, blade: &Blade, line: &Line, id: Id) {
    let rect = blade.inner();
    let painter = ui.painter();
    match line {
        Line::Text {
            text,
            color,
            note,
            more,
        } => {
            let noted = kit::line(ui, &[(note, medium(13.0), theme::dim())], 120.0);
            let taken = if note.is_empty() {
                0.0
            } else {
                noted.size().x + 8.0
            };
            kit::right(painter, rect, noted);
            let galley = kit::shrink(ui, text, TEXT, rect.width() - taken, *color);
            let cut = galley.elided;
            kit::left(painter, rect, galley);
            if cut || !more.is_empty() {
                let response = ui.interact(blade.rect(), id, Sense::hover());
                let help = match (cut, more.is_empty()) {
                    (true, true) => text.clone(),
                    (true, false) => format!("{text}\n{more}"),
                    _ => more.clone(),
                };
                kit::tip(ui, &response, &help);
            }
        }
        Line::Pairs(pairs) => {
            let mut runs = Vec::new();
            for (i, (name, value)) in pairs.iter().enumerate() {
                if i > 0 {
                    runs.push(("     ", medium(TEXT), theme::dim()));
                }
                runs.push((name.as_str(), medium(TEXT), theme::dim()));
                runs.push(("  ", medium(TEXT), theme::dim()));
                runs.push((value.as_str(), bold(TEXT), PROPERTY));
            }
            kit::left(painter, rect, kit::line(ui, &runs, rect.width()));
        }
        Line::Tags(tags) => {
            let mut runs = Vec::new();
            for (tag, color) in tags {
                runs.push((tag.as_str(), medium(TEXT), *color));
                runs.push(("    ", medium(TEXT), *color));
            }
            kit::left(painter, rect, kit::line(ui, &runs, rect.width()));
        }
    }
}

fn pair_lines(pairs: Vec<(String, String)>) -> Vec<Line> {
    let mut lines: Vec<Vec<(String, String)>> = Vec::new();
    let mut used = 0;
    for (name, value) in pairs {
        let size = name.chars().count() + value.chars().count() + 5;
        match lines.last_mut() {
            Some(row) if used + size <= PAIRS_CHARS => row.push((name, value)),
            _ => {
                lines.push(vec![(name, value)]);
                used = 0;
            }
        }
        used += size;
    }
    lines.into_iter().map(Line::Pairs).collect()
}

fn tag((name, color): (&str, Color32)) -> Tag {
    (name.to_string(), color)
}

pub(super) fn item_sheet(ui: &Ui, item: &Item, icon: Option<&str>, room: f32) -> Sheet {
    let foil = is_foil(item);
    let color = if foil {
        foil_shimmer(ui.input(|i| i.time))
    } else {
        rarity_color(&item.rarity)
    };
    let title = item
        .name
        .as_deref()
        .or(item.base_type.as_deref())
        .unwrap_or("Unknown item");
    let base = item.name.as_ref().and(item.base_type.as_deref());
    let mut tags = Vec::new();
    for (on, name) in [
        (item.corrupted, CORRUPTED_TAG),
        (item.mirrored, MIRRORED_TAG),
        (item.unidentified, UNIDENTIFIED_TAG),
        (item.fractured, FRACTURED_TAG),
        (foil, FOIL_TAG),
    ] {
        if on {
            tags.push(tag(name));
        }
    }
    for flag in item.flags.iter().filter(|f| !f.starts_with("Foil")) {
        let color = if flag == "Sanctified" {
            SANCTIFIED_TAG.1
        } else {
            PLAIN_TAG
        };
        tags.push((flag.clone(), color));
    }

    let mut lines = vec![Line::text(kind_line(item), theme::text())];
    lines.extend(potential_text(item).map(|text| Line::text(text, theme::text())));
    if !tags.is_empty() {
        lines.push(Line::Tags(tags));
    }
    if let Some(needs) = requirements(item) {
        lines.push(Line::text(needs, theme::dim()));
    }
    let properties = item
        .properties
        .iter()
        .map(|p| {
            let value = p.value.replace(" (augmented)", "");
            (p.name.clone(), value)
        })
        .collect();
    lines.extend(pair_lines(properties));
    let sockets = item
        .sockets
        .as_deref()
        .map_or(0, |s| s.chars().filter(|c| *c == 'S').count());
    if sockets > 0 {
        let filled = item.rune_mods.len().min(sockets);
        let filled = format!("{filled} of {sockets} filled");
        lines.push(Line::Pairs(vec![("Sockets".to_string(), filled)]));
    }
    for rune in &item.rune_mods {
        lines.push(Line::Text {
            text: rune.trim_end_matches("(rune)").trim().to_string(),
            color: RUNE,
            note: "socketed".to_string(),
            more: String::new(),
        });
    }
    for paragraph in &item.description {
        let rows = kit::wrap(ui, paragraph, PROSE, room);
        lines.extend(rows.into_iter().map(|row| Line::text(row, PROPERTY)));
    }
    let (implicit, explicit): (Vec<_>, Vec<_>) = item
        .modifiers
        .iter()
        .partition(|m| m.kind == ModKind::Implicit);
    for modifier in implicit.into_iter().chain(explicit) {
        lines.extend(modifier_lines(modifier));
    }
    Sheet {
        icon: icon.map(str::to_string),
        title: title.to_string(),
        base: base.unwrap_or_default().to_string(),
        color,
        tags: Vec::new(),
        lines,
    }
}

fn kind_line(item: &Item) -> String {
    let mut parts = Vec::new();
    if !item.item_class.is_empty() {
        parts.push(item.item_class.clone());
    }
    if let Some(level) = item.item_level {
        parts.push(format!("item level {level}"));
    }
    if let Some(quality) = item.quality {
        parts.push(format!("quality {quality}%"));
    }
    parts.join(", ")
}

fn requirements(item: &Item) -> Option<String> {
    let needs = &item.requirements;
    let mut parts = Vec::new();
    if let Some(level) = needs.level {
        parts.push(format!("level {level}"));
    }
    for (value, name) in [
        (needs.strength, "Str"),
        (needs.dexterity, "Dex"),
        (needs.intelligence, "Int"),
    ] {
        if let Some(value) = value {
            parts.push(format!("{value} {name}"));
        }
    }
    (!parts.is_empty()).then(|| format!("Requires {}", parts.join(", ")))
}

fn modifier_lines(modifier: &Modifier) -> impl Iterator<Item = Line> + '_ {
    let kind = match &modifier.kind {
        ModKind::Implicit => "implicit",
        ModKind::Prefix => "prefix",
        ModKind::Suffix => "suffix",
        ModKind::Unique => "unique",
        ModKind::Other(other) => other.as_str(),
    };
    let tier = modifier.tier.map_or_default(|t| format!(" T{t}"));
    let mut more = modifier.source.map_or_default(source_word).to_string();
    more.push_str(kind);
    if let Some(name) = &modifier.name {
        more.extend([" \u{201c}", name, "\u{201d}"]);
    }
    if let Some(tier) = modifier.tier {
        more.extend([", tier ", &tier.to_string()]);
    }
    let color = source_color(modifier.source);
    modifier
        .stats
        .iter()
        .enumerate()
        .map(move |(i, stat)| Line::Text {
            text: stat.clone(),
            color,
            note: if i == 0 {
                format!("{kind}{tier}")
            } else {
                String::new()
            },
            more: more.clone(),
        })
}

fn source_word(source: ModSource) -> &'static str {
    match source {
        ModSource::Desecrated => "desecrated ",
        ModSource::Fractured => "fractured ",
        ModSource::Crafted => "crafted ",
    }
}

pub(super) fn source_color(source: Option<ModSource>) -> Color32 {
    match source {
        Some(ModSource::Fractured) => FRACTURED,
        Some(ModSource::Crafted) => CRAFTED,
        Some(ModSource::Desecrated) => DESECRATED,
        None => affix(),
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

fn show_icon(ui: &mut Ui, uri: &str, rect: Rect) {
    ui.put(
        rect,
        egui::Image::new(uri)
            .fit_to_exact_size(rect.size())
            .corner_radius(3.0),
    );
    let ctx = ui.ctx();
    icons::track(ctx, uri);
}

fn cat_note(cat: ModCat) -> &'static str {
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

fn cat_color(cat: ModCat) -> Color32 {
    match cat {
        ModCat::Fractured => FRACTURED,
        ModCat::Crafted => CRAFTED,
        ModCat::Enchant => ENCHANT,
        ModCat::Desecrated => DESECRATED,
        ModCat::Rune => RUNE,
        ModCat::Implicit | ModCat::Explicit => affix(),
    }
}

pub(super) struct ItemPreview {
    icon: Option<String>,
    name: Option<String>,
    base: Option<String>,
    /// Trade `frameType` (0 normal, 1 magic, 2 rare, 3 unique, …) → rarity colour.
    frame_type: u64,
    pub(super) states: Vec<Tag>,
    properties: Vec<(String, String)>,
    requirements: String,
    sockets: usize,
    mods: Vec<(ModCat, String)>,
}

impl ItemPreview {
    // Mods matter most in a comparison, so they keep their rows and the rest gives way.
    pub(super) fn sheet(&self, room: usize) -> Sheet {
        let color = frame_color(self.frame_type);
        let mut pairs = self.properties.clone();
        if self.sockets > 0 {
            pairs.push(("Sockets".to_string(), self.sockets.to_string()));
        }
        if !self.requirements.is_empty() {
            pairs.push(("Requires".to_string(), self.requirements.clone()));
        }
        let mut lines = pair_lines(pairs);
        lines.truncate(room.saturating_sub(self.mods.len()));
        lines.extend(self.mods.iter().map(|(cat, text)| Line::Text {
            text: clean_mod_markup(text).replace('\n', " "),
            color: cat_color(*cat),
            note: cat_note(*cat).to_string(),
            more: String::new(),
        }));
        if lines.len() > room {
            let hidden = lines.len() - room + 1;
            lines.truncate(room - 1);
            lines.push(Line::text(format!("and {hidden} more"), theme::dim()));
        }
        let (title, base) = match (&self.name, &self.base) {
            (Some(name), base) => (name.clone(), base.clone().unwrap_or_default()),
            (None, Some(base)) => (base.clone(), String::new()),
            (None, None) => ("Unknown item".to_string(), String::new()),
        };
        Sheet {
            icon: self.icon.clone(),
            title,
            base,
            color,
            tags: self.states.clone(),
            lines,
        }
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
    let flag = |k: &str| {
        item.get(k)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    };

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

    // `identified` is present and `false` on unidentified items; mirrored ones say `duplicated`.
    let unidentified = item.get("identified").and_then(serde_json::Value::as_bool) == Some(false);
    let states = [
        (flag("corrupted"), CORRUPTED_TAG),
        (unidentified, UNIDENTIFIED_TAG),
        (flag("duplicated") || flag("mirrored"), MIRRORED_TAG),
        (flag("sanctified"), SANCTIFIED_TAG),
        (item.get("foilVariation").is_some(), FOIL_TAG),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, name)| tag(name))
    .collect();

    ItemPreview {
        icon: s("icon"),
        name: s("name"),
        base: s("typeLine"),
        frame_type: item
            .get("frameType")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0),
        states,
        properties: json_pairs(item, "properties"),
        requirements,
        sockets,
        mods,
    }
}

#[cfg(test)]
mod tests {
    use super::{item_preview, item_sheet, Line};
    use crate::looks::common::markup::ModCat;

    fn sheet_text(sheet: &super::Sheet) -> String {
        let mut out = vec![sheet.title.clone(), sheet.base.clone()];
        for line in &sheet.lines {
            match line {
                Line::Text { text, note, .. } => out.extend([text.clone(), note.clone()]),
                Line::Pairs(pairs) => {
                    out.extend(pairs.iter().map(|(name, value)| format!("{name} {value}")));
                }
                Line::Tags(tags) => out.extend(tags.iter().map(|(name, _)| name.clone())),
            }
        }
        out.join(" | ")
    }

    #[test]
    fn item_sheet_lists_what_the_item_says() {
        let text = include_str!("../../../../parser/tests/items/rare_gloves_fractured.txt");
        let item = parser::parse_item(text).expect("parse");
        let ctx = egui::Context::default();
        let mut seen = String::new();
        let out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                seen = sheet_text(&item_sheet(ui, &item, None, 300.0));
            });
        });
        out.drop_without_applying_deltas();
        for want in [
            "Horror Touch",
            "Runeforged War Wraps",
            "Gloves, item level 80, quality 20%",
            "Requires level 65, 44 Dex, 44 Int",
            "Evasion Rating 88",
            "Runic Ward 34",
            "Sockets 1 of 1 filled",
            "Destroys all Augment Sockets",
            "15(14-16)% increased Attack Speed | suffix T1",
            "fractured",
            "Hinekora's Lock",
        ] {
            assert!(seen.contains(want), "`{want}` missing from: {seen}");
        }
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

        assert_eq!(p.states.len(), 1);
        assert_eq!(p.states[0].0, "corrupted");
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
