//! The item's nameplate and tooltip, and the per-listing hover card:
//! one renders a parsed [`parser::Item`], the other the trade API's raw JSON.

use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense};
use parser::{Item, ModKind, ModSource, Rarity};

use super::kit::{
    caps, centered, centered_past, dim, elided, hairline, nameplate, plain, put_galley, tip,
    well_at, write, Metal, ASH, BAD, CREAM, TAN, VALUE,
};
use super::origin::{mod_rank, mod_title, without_roll_ranges};
use super::theme::affix_blue;
use crate::looks::common::colors::{frame_color, rarity_color};
use crate::looks::common::dropdown;
use crate::looks::common::icons;
use crate::looks::common::markup::{
    clean_mod_markup, flagged_cat, json_pairs, mod_line_text, ModCat,
};
use crate::looks::common::potential::at_quality;

const FRACTURED_TEXT: Color32 = Color32::from_rgb(0xa2, 0x91, 0x62);
const CRAFTED_TEXT: Color32 = Color32::from_rgb(0x7c, 0xc8, 0xff);
const ENCHANT_TEXT: Color32 = Color32::from_rgb(0xb4, 0xb4, 0xff);
const DESECRATED_TEXT: Color32 = Color32::from_rgb(0xb5, 0xe4, 0x09);
const RUNE_TEXT: Color32 = Color32::from_rgb(0xd2, 0xb4, 0x6a);
pub(super) const MIRRORED_TEXT: Color32 = Color32::from_rgb(0x9f, 0xb0, 0xf4);
pub(super) const SANCTIFIED_TEXT: Color32 = Color32::from_rgb(0xc9, 0x9c, 0xe8);
const PREFIX_TAG: Color32 = Color32::from_rgb(0x9f, 0xb4, 0xd6);
const SUFFIX_TAG: Color32 = Color32::from_rgb(0xd8, 0xb2, 0xbe);

pub(super) const PLATE_H: f32 = 54.0;
const TOOLTIP_MAX_H: f32 = 330.0;

fn metal(frame: u64) -> Metal {
    match frame {
        1 => Metal::Plain(Color32::from_rgb(0x9a, 0xa2, 0xe6)),
        2 => Metal::Leaf(Color32::from_rgb(0xe4, 0xd0, 0x7a)),
        3 => Metal::Lattice(Color32::from_rgb(0xe0, 0x8c, 0x60)),
        4 => Metal::Plain(Color32::from_rgb(0x64, 0xc4, 0xba)),
        5 => Metal::Plain(Color32::from_rgb(0xd0, 0xbc, 0x90)),
        _ => Metal::Plain(Color32::from_rgb(0xbe, 0xba, 0xae)),
    }
}

fn frame_of(rarity: &Rarity) -> u64 {
    match rarity {
        Rarity::Magic => 1,
        Rarity::Rare => 2,
        Rarity::Unique => 3,
        Rarity::Gem => 4,
        Rarity::Currency => 5,
        Rarity::Normal | Rarity::Other(_) => 0,
    }
}

pub(super) fn rank_color(rank: &str) -> Color32 {
    if rank.starts_with('P') {
        PREFIX_TAG
    } else {
        SUFFIX_TAG
    }
}

fn titled(
    ui: &mut egui::Ui,
    frame: u64,
    color: Color32,
    name: Option<&str>,
    base: Option<&str>,
    icon: Option<&str>,
) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), PLATE_H), Sense::hover());
    let slot = Rect::from_min_size(row.min, egui::Vec2::splat(PLATE_H));
    let plate = row.with_min_x(slot.right() + 4.0);
    let p = ui.painter();
    nameplate(p, plate, metal(frame));
    let room = plate.width() - 104.0;
    let c = plate.center();
    match (name, base) {
        (Some(name), Some(base)) => {
            let g = elided(p, name, caps(18.5), color, room);
            put_galley(p, c - vec2(0.0, 10.0), Align2::CENTER_CENTER, g);
            let g = elided(p, base, caps(16.5), color, room);
            put_galley(p, c + vec2(0.0, 11.5), Align2::CENTER_CENTER, g);
        }
        (one, other) => {
            let text = one.or(other).unwrap_or("Unknown item");
            let g = elided(p, text, caps(19.0), color, room);
            put_galley(p, c + vec2(0.0, 0.5), Align2::CENTER_CENTER, g);
        }
    }
    well_at(p, slot, false);
    if let Some(url) = icon {
        icons::centered(ui, url, slot.shrink(4.0));
    }
}

pub(super) fn header(ui: &mut egui::Ui, item: &Item, icon_url: Option<&str>) {
    let color = if is_foil(item) {
        foil_shimmer(ui.input(|i| i.time))
    } else {
        rarity_color(&item.rarity)
    };
    titled(
        ui,
        frame_of(&item.rarity),
        color,
        item.name.as_deref(),
        item.base_type.as_deref(),
        icon_url,
    );
    ui.add_space(4.0);
    facts(ui, item);
    ui.add_space(1.0);
}

fn facts(ui: &mut egui::Ui, item: &Item) {
    let mut line: Vec<(String, Color32)> = Vec::new();
    let gap = |line: &mut Vec<(String, Color32)>| {
        if !line.is_empty() {
            line.push(("     ".to_string(), ASH));
        }
    };
    if let Some(level) = item.item_level {
        line.push(("Item Level: ".to_string(), ASH));
        line.push((level.to_string(), VALUE));
    }
    if let Some(q) = item.quality {
        gap(&mut line);
        line.push(("Quality: ".to_string(), ASH));
        line.push((format!("+{q}%"), affix_blue()));
    }
    for (text, color) in states(item) {
        gap(&mut line);
        line.push((text, color));
    }
    fact_line(ui, &line);
    let mut line: Vec<(String, Color32)> = Vec::new();
    if let Some(potential) = item.potential() {
        for (name, value) in &potential.values {
            gap(&mut line);
            line.push((format!("{name}: "), ASH));
            line.push((format!("{value:.0}"), VALUE));
        }
        if let Some(at) = at_quality(&potential) {
            line.push((format!("  {at}"), ASH));
        }
    }
    fact_line(ui, &line);
}

fn fact_line(ui: &mut egui::Ui, line: &[(String, Color32)]) {
    if line.is_empty() {
        return;
    }
    let f = caps(14.5);
    let parts: Vec<(&str, FontId, Color32)> = line
        .iter()
        .map(|(t, c)| (t.as_str(), f.clone(), *c))
        .collect();
    centered_past(ui, PLATE_H + 4.0, &parts, 3.0);
}

fn states(item: &Item) -> Vec<(String, Color32)> {
    let mut out = Vec::new();
    for (on, text, color) in [
        (item.corrupted, "Corrupted", BAD),
        (item.mirrored, "Mirrored", MIRRORED_TEXT),
        (item.fractured, "Fractured", FRACTURED_TEXT),
        (item.unidentified, "Unidentified", BAD),
    ] {
        if on {
            out.push((text.to_string(), color));
        }
    }
    for flag in &item.flags {
        let color = if flag.starts_with("Foil") {
            RUNE_TEXT
        } else if flag.starts_with("Sanctified") {
            SANCTIFIED_TEXT
        } else {
            TAN
        };
        out.push((flag.clone(), color));
    }
    out
}

fn requirements(item: &Item) -> Option<String> {
    let req = &item.requirements;
    let parts: Vec<String> = [
        req.level.map(|l| format!("Level {l}")),
        req.strength.map(|s| format!("{s} Str")),
        req.dexterity.map(|d| format!("{d} Dex")),
        req.intelligence.map(|i| format!("{i} Int")),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

struct Sections {
    any: bool,
    line: Color32,
}

impl Sections {
    fn start(&mut self, ui: &mut egui::Ui) {
        if self.any {
            hairline(ui, self.line, 230.0);
        }
        self.any = true;
    }
}

pub(super) fn tooltip(ui: &mut egui::Ui, item: &Item) {
    egui::ScrollArea::vertical()
        .scroll_source(dropdown::NO_DRAG)
        .id_salt("item-tooltip")
        .max_height(TOOLTIP_MAX_H)
        .auto_shrink([false, true])
        .show(ui, |ui| tooltip_lines(ui, item));
}

fn tooltip_lines(ui: &mut egui::Ui, item: &Item) {
    let f = || caps(15.0);
    let mut sections = Sections {
        any: false,
        line: dim(rarity_color(&item.rarity), 0.55),
    };
    let count = item
        .sockets
        .as_deref()
        .map_or(0, |s| s.chars().filter(|c| *c == 'S').count());

    if !item.item_class.is_empty() || !item.properties.is_empty() || count > 0 {
        sections.start(ui);
        if !item.item_class.is_empty() {
            centered(ui, &[(&item.item_class, f(), ASH)], 2.0);
        }
        for p in &item.properties {
            let label = format!("{}: ", p.name);
            centered(ui, &[(&label, f(), ASH), (&p.value, f(), VALUE)], 2.0);
        }
        if count > 0 {
            let filled = item.rune_mods.len().min(count);
            let text = format!("{filled} of {count} filled");
            centered(ui, &[("Sockets: ", f(), ASH), (&text, f(), VALUE)], 2.0);
        }
    }
    if let Some(req) = requirements(item) {
        sections.start(ui);
        centered(ui, &[("Requires: ", f(), ASH), (&req, f(), VALUE)], 2.0);
    }
    if !item.description.is_empty() {
        sections.start(ui);
        for line in &item.description {
            super::kit::prose(ui, line, affix_blue(), 14.5, egui::Align::Center);
        }
    }
    if !item.rune_mods.is_empty() {
        sections.start(ui);
        for r in &item.rune_mods {
            let text = r.trim_end_matches("(rune)").trim();
            centered(ui, &[(text, f(), RUNE_TEXT)], 2.0);
        }
    }
    for implicit in [true, false] {
        let mut mods = item
            .modifiers
            .iter()
            .filter(|m| (m.kind == ModKind::Implicit) == implicit)
            .peekable();
        if mods.peek().is_none() {
            continue;
        }
        sections.start(ui);
        for m in mods {
            let rank = mod_rank(m).unwrap_or_default();
            for stat in &m.stats {
                let text = without_roll_ranges(stat);
                let resp = centered(ui, &[(&text, f(), source_color(m.source))], 3.0);
                write(
                    ui.painter(),
                    pos2(resp.rect.left() + 12.0, resp.rect.center().y),
                    Align2::LEFT_CENTER,
                    &rank,
                    caps(13.5),
                    rank_color(&rank),
                );
                tip(&resp, &format!("{}\n{stat}", mod_title(m)));
            }
        }
    }
}

pub(super) fn source_color(source: Option<ModSource>) -> Color32 {
    match source {
        Some(ModSource::Fractured) => FRACTURED_TEXT,
        Some(ModSource::Crafted) => CRAFTED_TEXT,
        Some(ModSource::Desecrated) => DESECRATED_TEXT,
        None => affix_blue(),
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

// ---- hover preview (trade listing JSON) ------------------------------------

fn cat_is_implicit(cat: ModCat) -> bool {
    matches!(cat, ModCat::Implicit | ModCat::Enchant | ModCat::Rune)
}

fn cat_text_color(cat: ModCat) -> Color32 {
    match cat {
        ModCat::Fractured => FRACTURED_TEXT,
        ModCat::Crafted => CRAFTED_TEXT,
        ModCat::Enchant => ENCHANT_TEXT,
        ModCat::Desecrated => DESECRATED_TEXT,
        ModCat::Rune => RUNE_TEXT,
        ModCat::Implicit | ModCat::Explicit => affix_blue(),
    }
}

/// The bits of a listing's item shown in the hover preview.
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
    mods: Vec<PreviewMod>,
}

struct PreviewMod {
    cat: ModCat,
    text: String,
    rank: Option<String>,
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
                    mods.push(PreviewMod {
                        cat: flagged_cat(entry).unwrap_or(cat),
                        text: clean_mod_markup(&line),
                        rank: mod_tier(entry),
                    });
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

fn mod_tier(entry: &serde_json::Value) -> Option<String> {
    let mods = entry.get("mods")?.as_array()?;
    let [only] = &mods[..] else {
        return None;
    };
    let tier = only.get("tier")?.as_str()?;
    tier.starts_with(['P', 'S']).then(|| tier.to_string())
}

const PREVIEW_W: f32 = 372.0;

/// Clearance above the cursor; must stay positive so the tooltip never covers the
/// row and flips its `contains_pointer()`, which would flicker the preview.
const PREVIEW_CURSOR_GAP: f32 = 12.0;

/// Show the item preview centred on and floating above the cursor.
pub(super) fn show_item_preview_at_cursor(ctx: &egui::Context, item: &ItemPreview) {
    let Some(pos) = ctx.pointer_latest_pos() else {
        return;
    };
    egui::Area::new(egui::Id::unique("item-preview"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .constrain(true)
        .fixed_pos(pos - egui::vec2(0.0, PREVIEW_CURSOR_GAP))
        .pivot(egui::Align2::CENTER_BOTTOM)
        .show(ctx, |ui| {
            ui.set_width(PREVIEW_W);
            render_item_preview(ui, item);
        });
}

fn render_item_preview(ui: &mut egui::Ui, item: &ItemPreview) {
    let color = frame_color(item.frame_type);
    let back = ui.painter().add(egui::Shape::Noop);
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    titled(
        ui,
        item.frame_type,
        color,
        item.name.as_deref(),
        item.base.as_deref(),
        item.icon.as_deref(),
    );
    ui.add_space(5.0);
    let f = || caps(14.5);
    let mut sections = Sections {
        any: false,
        line: dim(color, 0.55),
    };
    if !item.properties.is_empty() || item.sockets > 0 || !item.requirements.is_empty() {
        sections.start(ui);
        for (name, value) in &item.properties {
            let label = format!("{name}: ");
            centered(ui, &[(&label, f(), ASH), (value, f(), VALUE)], 1.0);
        }
        if item.sockets > 0 {
            let n = item.sockets.to_string();
            centered(ui, &[("Sockets: ", f(), ASH), (&n, f(), VALUE)], 1.0);
        }
        if !item.requirements.is_empty() {
            centered(
                ui,
                &[("Requires: ", f(), ASH), (&item.requirements, f(), VALUE)],
                1.0,
            );
        }
    }
    let implicits = item.mods.iter().filter(|m| cat_is_implicit(m.cat)).count();
    for part in [&item.mods[..implicits], &item.mods[implicits..]] {
        if part.is_empty() {
            continue;
        }
        sections.start(ui);
        for m in part {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 21.0), Sense::hover());
            let p = ui.painter();
            let g = elided(p, &m.text, f(), cat_text_color(m.cat), r.width() - 64.0);
            put_galley(p, r.center(), Align2::CENTER_CENTER, g);
            if let Some(rank) = &m.rank {
                write(
                    p,
                    pos2(r.left() + 9.0, r.center().y),
                    Align2::LEFT_CENTER,
                    rank,
                    caps(13.0),
                    rank_color(rank),
                );
            }
        }
    }
    for (on, text, color) in [
        (item.corrupted, "Corrupted", BAD),
        (item.foil, "Foil", CREAM),
    ] {
        if on {
            sections.start(ui);
            centered(ui, &[(text, plain(14.5), color)], 1.0);
        }
    }
    ui.add_space(7.0);
    let r = ui.min_rect();
    ui.painter().set(
        back,
        egui::Shape::Vec(vec![
            egui::Shape::rect_filled(r.expand(3.0), 0.0, Color32::from_black_alpha(120)),
            egui::Shape::rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(3, 3, 4, 248)),
        ]),
    );
}

#[cfg(test)]
mod tests {
    use super::{item_preview, tooltip};
    use crate::looks::common::markup::ModCat;

    /// Headless render: confirms the mod stat text reaches the paint output.
    #[test]
    fn tooltip_renders_mod_stats() {
        let text = "Item Class: Gloves\nRarity: Rare\nSoul Caress\nWar Wraps\n--------\n\
            Evasion Rating: 94\nEnergy Shield: 29\n--------\n\
            Requires: Level 65, 44 Dex, 44 Int\n--------\nItem Level: 82\n--------\n\
            { Prefix Modifier \"Incinerating\" (Tier: 3) }\nAdds 15 to 29 Fire damage to Attacks\n\
            { Prefix Modifier \"Virile\" (Tier: 2) }\n+109 to maximum Life\n\
            { Suffix Modifier \"of the Maelstrom\" (Tier: 3) }\n+33% to Lightning Resistance";
        let item = parser::parse_item(text).expect("parse");
        assert_eq!(item.modifiers.len(), 3, "parser sanity");

        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::kit::fonts());
        let mut texts: Vec<String> = Vec::new();
        for _ in 0..2 {
            let out = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.set_max_width(450.0);
                    egui::Area::new(egui::Id::unique("t")).show(ui.ctx(), |ui| tooltip(ui, &item));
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
            "mod stat text missing from paint output — tooltip renders no stats"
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

        assert!(p.corrupted);
        assert_eq!(p.sockets, 2);
        assert_eq!(p.base.as_deref(), Some("Corsair Coat"));
        assert_eq!(
            p.properties,
            vec![("Evasion Rating".to_string(), "1099".to_string())]
        );
        assert_eq!(p.requirements, "Level 80, Dex 121");
        assert_eq!(p.mods.len(), 4, "object-format mods must be extracted");
        assert_eq!(p.mods[0].cat, ModCat::Implicit);
        assert_eq!(p.mods[1].cat, ModCat::Explicit);
        assert!(p.mods[1].text.contains("Accuracy"));
        assert_eq!(p.mods[3].cat, ModCat::Desecrated);
        assert!(p.mods[3].text.contains("Dexterity"));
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
        let cats: Vec<ModCat> = item_preview(&json).mods.iter().map(|m| m.cat).collect();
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
