//! The in-game-style item tooltip card and the per-listing hover-preview card:
//! one renders a parsed [`parser::Item`], the other the trade API's raw JSON.

use std::collections::HashSet;
use std::fmt::Write as _;

use egui::{Color32, RichText};
use parser::{Item, ModKind, ModSource, Modifier};

use super::theme::{affix_blue, frame_color, header_bg, rarity_color};

// ---- palette ---------------------------------------------------------------

const PROP_COLOR: Color32 = Color32::from_rgb(0x8f, 0xb8, 0xd6);
const META_COLOR: Color32 = Color32::from_rgb(0xa6, 0xa8, 0xb4);
const FRACTURED_TEXT: Color32 = Color32::from_rgb(0xa2, 0x91, 0x62);
const CRAFTED_TEXT: Color32 = Color32::from_rgb(0x7c, 0xc8, 0xff);
const ENCHANT_TEXT: Color32 = Color32::from_rgb(0xb4, 0xb4, 0xff);
const DESECRATED_TEXT: Color32 = Color32::from_rgb(0xb5, 0xe4, 0x09);
const RUNE_TEXT: Color32 = Color32::from_rgb(0xe6, 0xc2, 0x5a);

/// A small coloured pill: `(label, background, foreground)`.
type Pill = (&'static str, Color32, Color32);

const IMPLICIT_PILL: Pill = ("implicit", rgb(0x2e, 0x7d, 0x32), rgb(0xe6, 0xff, 0xe6));
const DESECRATED_PILL: Pill = ("desecrated", rgb(0x36, 0x4a, 0x08), rgb(0xe2, 0xf7, 0x9a));
const FRACTURED_PILL: Pill = ("fractured", rgb(0x5a, 0x4a, 0x22), rgb(0xe8, 0xd8, 0xa0));
const CRAFTED_PILL: Pill = ("crafted", rgb(0x24, 0x3a, 0x6e), rgb(0xcf, 0xe0, 0xff));
const ENCHANT_PILL: Pill = ("enchant", rgb(0x3a, 0x2e, 0x6e), rgb(0xd8, 0xcf, 0xff));
// POE2 tags every socket-granted line `(rune)` regardless of what's socketed.
const SOCKETED_PILL: Pill = ("socketed", rgb(0x6e, 0x4a, 0x22), rgb(0xff, 0xd9, 0xa0));

const CORRUPTED_PILL: Pill = ("corrupted", rgb(0x6e, 0x1f, 0x1f), rgb(0xff, 0xb3, 0xb3));
const MIRRORED_PILL: Pill = ("mirrored", rgb(0x24, 0x3a, 0x6e), rgb(0xc9, 0xd6, 0xff));
const FRACTURED_STATE_PILL: Pill = ("fractured", rgb(0x5a, 0x4a, 0x22), rgb(0xe8, 0xd8, 0xa0));
const UNID_PILL: Pill = ("unidentified", rgb(0x3a, 0x3a, 0x44), rgb(0xd6, 0xd6, 0xde));
const FOIL_PILL: Pill = ("foil", rgb(0x5a, 0x44, 0x10), rgb(0xff, 0xe0, 0x90));
const FLAG_BG: Color32 = rgb(0x3a, 0x3a, 0x44);
const FLAG_FG: Color32 = rgb(0xd6, 0xd6, 0xde);

const CORRUPT_ACCENT: Color32 = rgb(0xa8, 0x32, 0x32);
const MIRROR_ACCENT: Color32 = rgb(0x6a, 0x7a, 0xdf);
const FRACTURED_ACCENT: Color32 = rgb(0xa2, 0x91, 0x62);
const DESECRATED_ACCENT: Color32 = rgb(0xc9, 0x7b, 0xdd);
const FOIL_ACCENT: Color32 = rgb(0xe6, 0xc2, 0x5a);

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

// ---- central card (parsed item) --------------------------------------------

/// Render a parsed item as an in-game-style tooltip card.
pub(super) fn item_card(ui: &mut egui::Ui, item: &Item, icon_url: Option<&str>) {
    let color = rarity_color(&item.rarity);
    framed(
        ui,
        color,
        item_frame_accent(item),
        egui::Margin::symmetric(12.0, 10.0),
        |ui| {
            ui.set_width(ui.available_width());

            // A foil unique gets a per-frame shimmering title; others a flat colour.
            let foil = is_foil(item);
            let title_color = if foil {
                foil_shimmer(ui.input(|i| i.time))
            } else {
                color
            };
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    let title = item
                        .name
                        .as_deref()
                        .or(item.base_type.as_deref())
                        .unwrap_or("Unknown item");
                    ui.label(RichText::new(title).color(title_color).size(18.0).strong());
                    if item.name.is_some() {
                        if let Some(base) = &item.base_type {
                            ui.label(RichText::new(base).color(color).weak());
                        }
                    }
                });
                if let Some(url) = icon_url {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        show_icon(ui, url, 44.0);
                    });
                }
            });

            meta_line(ui, item);
            description_block(ui, item);
            state_badges(ui, item);
            properties_block(ui, item);
            sockets_block(ui, item);

            let implicits = item
                .modifiers
                .iter()
                .filter(|m| m.kind == ModKind::Implicit);
            let explicits = item
                .modifiers
                .iter()
                .filter(|m| m.kind != ModKind::Implicit);
            if item.modifiers.iter().any(|m| m.kind == ModKind::Implicit) {
                thin_separator(ui);
                for m in implicits {
                    render_mod(ui, m);
                }
            }
            if item.modifiers.iter().any(|m| m.kind != ModKind::Implicit) {
                thin_separator(ui);
                for m in explicits {
                    render_mod(ui, m);
                }
            }
        },
    );
}

/// Corrupted / mirrored / fractured / unidentified flags as coloured pills.
fn state_badges(ui: &mut egui::Ui, item: &Item) {
    let has_state = item.corrupted
        || item.mirrored
        || item.fractured
        || item.unidentified
        || !item.flags.is_empty();
    if !has_state {
        return;
    }
    ui.add_space(3.0);
    ui.horizontal_wrapped(|ui| {
        if item.corrupted {
            badge(ui, CORRUPTED_PILL);
        }
        if item.mirrored {
            badge(ui, MIRRORED_PILL);
        }
        if item.fractured {
            badge(ui, FRACTURED_STATE_PILL);
        }
        if item.unidentified {
            badge(ui, UNID_PILL);
        }
        for flag in &item.flags {
            // The foil marker gets its own gold pill, not the generic flag pill.
            if flag.starts_with("Foil") {
                badge(ui, FOIL_PILL);
            } else {
                pill(ui, flag, FLAG_BG, FLAG_FG);
            }
        }
    });
}

/// Category · iLvl · quality · requirements, on one dotted line.
fn meta_line(ui: &mut egui::Ui, item: &Item) {
    let mut meta: Vec<String> = Vec::new();
    if !item.item_class.is_empty() {
        meta.push(item.item_class.clone());
    }
    if let Some(ilvl) = item.item_level {
        meta.push(format!("iLvl {ilvl}"));
    }
    if let Some(q) = item.quality {
        meta.push(format!("Q +{q}%"));
    }
    let req = &item.requirements;
    let mut parts = Vec::new();
    if let Some(l) = req.level {
        parts.push(format!("Lvl {l}"));
    }
    if let Some(s) = req.strength {
        parts.push(format!("{s} Str"));
    }
    if let Some(d) = req.dexterity {
        parts.push(format!("{d} Dex"));
    }
    if let Some(i) = req.intelligence {
        parts.push(format!("{i} Int"));
    }
    if !parts.is_empty() {
        meta.push(format!("Req {}", parts.join(" / ")));
    }
    if !meta.is_empty() {
        ui.add_space(2.0);
        ui.label(RichText::new(meta.join(" · ")).color(META_COLOR).small());
    }
}

/// Currency / stackable effect + usage prose (e.g. "Desecrates a Rare Jewel").
fn description_block(ui: &mut egui::Ui, item: &Item) {
    if item.description.is_empty() {
        return;
    }
    thin_separator(ui);
    for line in &item.description {
        ui.label(RichText::new(line).color(PROP_COLOR));
    }
}

/// Defence / offence properties (armour, evasion, ES, spirit, weapon stats).
fn properties_block(ui: &mut egui::Ui, item: &Item) {
    if item.properties.is_empty() {
        return;
    }
    thin_separator(ui);
    for p in &item.properties {
        ui.label(RichText::new(format!("{}: {}", p.name, p.value)).color(PROP_COLOR));
    }
}

/// Sockets and any stats granted by what's socketed into them.
fn sockets_block(ui: &mut egui::Ui, item: &Item) {
    let count = item
        .sockets
        .as_deref()
        .map_or(0, |s| s.chars().filter(|c| *c == 'S').count());
    if count == 0 && item.rune_mods.is_empty() {
        return;
    }
    thin_separator(ui);
    if count > 0 {
        let filled = item.rune_mods.len().min(count);
        ui.label(RichText::new(format!("Sockets: {filled}/{count} filled")).color(PROP_COLOR));
    }
    for r in &item.rune_mods {
        let text = r.trim_end_matches("(rune)").trim();
        ui.horizontal(|ui| {
            badge(ui, SOCKETED_PILL);
            ui.label(RichText::new(text).color(RUNE_TEXT));
        });
    }
}

/// Longest mod-stat line rendered inline; longer lines are ellipsised to one line.
const MOD_STAT_MAX_CHARS: usize = 64;

/// Tighter cap for the narrow hover-preview card so each mod stays one line.
const PREVIEW_MOD_MAX_CHARS: usize = 48;

fn render_mod(ui: &mut egui::Ui, m: &Modifier) {
    let color = source_text_color(m.source);
    let meta = mod_header(m);
    let pill = m.source.map(source_pill);
    for (i, stat) in m.stats.iter().enumerate() {
        let shown = ellipsize(stat, MOD_STAT_MAX_CHARS);
        ui.horizontal(|ui| {
            let label = ui.label(RichText::new(&shown).color(color));
            if shown.len() != stat.len() {
                label.on_hover_text(stat);
            }
            // Slot/name/tier right-aligned on the first line so values keep a clean column.
            if i == 0 {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(&meta).color(META_COLOR).small());
                    if let Some(p) = pill {
                        badge(ui, p);
                    }
                });
            }
        });
    }
}

/// Shorten an over-long mod stat to ~`max` chars at a word boundary with an ellipsis.
fn ellipsize(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let head: String = s.chars().take(max).collect();
    let trimmed = match head.rsplit_once(' ') {
        Some((before, _)) => before.trim_end(),
        None => head.trim_end(),
    };
    format!("{trimmed}…")
}

/// The slot / name / tier shown to the right of a mod's stats.
fn mod_header(m: &Modifier) -> String {
    let kind = match &m.kind {
        ModKind::Implicit => "Implicit",
        ModKind::Prefix => "Prefix",
        ModKind::Suffix => "Suffix",
        ModKind::Unique => "Unique",
        ModKind::Other(s) => s.as_str(),
    };
    let mut head = kind.to_string();
    if let Some(name) = &m.name {
        head.push_str(" · ");
        head.push_str(name);
    }
    if let Some(tier) = m.tier {
        let _ = write!(head, " (T{tier})");
    }
    head
}

fn source_pill(source: ModSource) -> Pill {
    match source {
        ModSource::Desecrated => DESECRATED_PILL,
        ModSource::Fractured => FRACTURED_PILL,
        ModSource::Crafted => CRAFTED_PILL,
    }
}

fn source_text_color(source: Option<ModSource>) -> Color32 {
    match source {
        Some(ModSource::Fractured) => FRACTURED_TEXT,
        Some(ModSource::Crafted) => CRAFTED_TEXT,
        Some(ModSource::Desecrated) => DESECRATED_TEXT,
        None => affix_blue(),
    }
}

/// The strongest "special state" → an accent colour for the outer frame glow.
fn item_frame_accent(item: &Item) -> Option<Color32> {
    let has = |s: ModSource| item.modifiers.iter().any(|m| m.source == Some(s));
    if item.corrupted {
        Some(CORRUPT_ACCENT)
    } else if item.mirrored {
        Some(MIRROR_ACCENT)
    } else if item.fractured || has(ModSource::Fractured) {
        Some(FRACTURED_ACCENT)
    } else if has(ModSource::Desecrated) {
        Some(DESECRATED_ACCENT)
    } else if is_foil(item) {
        Some(FOIL_ACCENT)
    } else {
        None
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

// ---- shared widgets --------------------------------------------------------

/// A rounded card: rarity border plus an optional outer accent-stroke glow.
fn framed(
    ui: &mut egui::Ui,
    border: Color32,
    accent: Option<Color32>,
    margin: egui::Margin,
    body: impl FnOnce(&mut egui::Ui),
) {
    let inner = egui::Frame::none()
        .fill(header_bg())
        .stroke(egui::Stroke::new(1.5_f32, border))
        .rounding(6.0)
        .inner_margin(margin);
    if let Some(a) = accent {
        egui::Frame::none()
            .fill(header_bg())
            .stroke(egui::Stroke::new(1.0_f32, a))
            .rounding(9.0)
            .inner_margin(egui::Margin::same(3.0))
            .show(ui, |ui| {
                inner.show(ui, body);
            });
    } else {
        inner.show(ui, body);
    }
}

#[derive(Clone, Default)]
struct IconRegistry {
    seen: HashSet<String>,
    failed: HashSet<String>,
}

impl IconRegistry {
    fn note(&mut self, uri: &str, failed: bool) {
        if !self.seen.contains(uri) {
            self.seen.insert(uri.to_string());
        }
        if failed && !self.failed.contains(uri) {
            self.failed.insert(uri.to_string());
        }
    }

    fn take_stale(&mut self, keep: &[&str]) -> Vec<String> {
        let failed = std::mem::take(&mut self.failed);
        let mut stale = Vec::new();
        self.seen.retain(|uri| {
            let keeping = !failed.contains(uri) && keep.contains(&uri.as_str());
            if !keeping {
                stale.push(uri.clone());
            }
            keeping
        });
        stale
    }
}

fn show_icon(ui: &mut egui::Ui, uri: &str, size: f32) {
    ui.add(
        egui::Image::new(uri)
            .fit_to_exact_size(egui::vec2(size, size))
            .rounding(4.0),
    );
    let ctx = ui.ctx();
    let failed = ctx
        .try_load_image(uri, egui::load::SizeHint::default())
        .is_err();
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<IconRegistry>(egui::Id::NULL)
            .note(uri, failed);
    });
}

/// Drop every icon the UI has shown except `keep`, plus any that failed to load, so they refetch.
pub(crate) fn retain_icons(ctx: &egui::Context, keep: &[&str]) {
    let stale = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<IconRegistry>(egui::Id::NULL)
            .take_stale(keep)
    });
    for uri in &stale {
        ctx.forget_image(uri);
    }
}

fn badge(ui: &mut egui::Ui, (label, bg, fg): Pill) {
    pill(ui, label, bg, fg);
}

pub(super) fn pill(ui: &mut egui::Ui, label: &str, bg: Color32, fg: Color32) {
    egui::Frame::none()
        .fill(bg)
        .rounding(7.0)
        .inner_margin(egui::Margin::symmetric(5.0, 1.0))
        .show(ui, |ui| {
            ui.label(RichText::new(label).color(fg).small());
        });
}

fn thin_separator(ui: &mut egui::Ui) {
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(2.0);
}

// ---- hover preview (trade listing JSON) ------------------------------------

/// Where a previewed mod line came from — drives its pill and text colour.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ModCat {
    Implicit,
    Enchant,
    Rune,
    Fractured,
    Explicit,
    Crafted,
    Desecrated,
}

impl ModCat {
    fn pill(self) -> Option<Pill> {
        match self {
            ModCat::Implicit => Some(IMPLICIT_PILL),
            ModCat::Enchant => Some(ENCHANT_PILL),
            ModCat::Rune => Some(SOCKETED_PILL),
            ModCat::Fractured => Some(FRACTURED_PILL),
            ModCat::Crafted => Some(CRAFTED_PILL),
            ModCat::Desecrated => Some(DESECRATED_PILL),
            ModCat::Explicit => None,
        }
    }

    fn text_color(self) -> Color32 {
        match self {
            ModCat::Fractured => FRACTURED_TEXT,
            ModCat::Crafted => CRAFTED_TEXT,
            ModCat::Enchant => ENCHANT_TEXT,
            ModCat::Desecrated => DESECRATED_TEXT,
            ModCat::Rune => RUNE_TEXT,
            ModCat::Implicit | ModCat::Explicit => affix_blue(),
        }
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

// trade2 keeps fractured/crafted/desecrated mods in `explicitMods`, marked only by `flags`.
fn flagged_cat(entry: &serde_json::Value) -> Option<ModCat> {
    let flags = entry.get("flags")?;
    [
        ("fractured", ModCat::Fractured),
        ("desecrated", ModCat::Desecrated),
        ("crafted", ModCat::Crafted),
    ]
    .into_iter()
    .find(|(key, _)| flags.get(key).and_then(serde_json::Value::as_bool) == Some(true))
    .map(|(_, cat)| cat)
}

/// Extract one mod line from a `*Mods` entry, accepting both object and string forms.
fn mod_line_text(v: &serde_json::Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        return Some(s.to_string());
    }
    v.get("description")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

/// Flatten a trade `properties`/`requirements` array into cleaned `(name, value)`
/// pairs, dropping entries with no value.
fn json_pairs(item: &serde_json::Value, key: &str) -> Vec<(String, String)> {
    let Some(arr) = item.get(key).and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|p| {
            let name = clean_mod_markup(p.get("name")?.as_str()?);
            let value = p
                .get("values")?
                .as_array()?
                .first()?
                .as_array()?
                .first()?
                .as_str()?;
            (!value.is_empty()).then(|| (name, clean_mod_markup(value)))
        })
        .collect()
}

/// Clearance above the cursor; must stay positive so the tooltip never covers the
/// row and flips its `contains_pointer()`, which would flicker the preview.
const PREVIEW_CURSOR_GAP: f32 = 12.0;

/// Show the item preview centred on and floating above the cursor.
pub(super) fn show_item_preview_at_cursor(ctx: &egui::Context, item: &ItemPreview) {
    let Some(pos) = ctx.pointer_latest_pos() else {
        return;
    };
    egui::Area::new(egui::Id::new("item-preview"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .constrain(true)
        .fixed_pos(pos - egui::vec2(0.0, PREVIEW_CURSOR_GAP))
        .pivot(egui::Align2::CENTER_BOTTOM)
        .show(ctx, |ui| {
            render_item_preview(ui, item);
        });
}

/// The in-game-style listing card (rarity border, defences, sockets, badged mods).
fn render_item_preview(ui: &mut egui::Ui, item: &ItemPreview) {
    let color = frame_color(item.frame_type);
    let accent = if item.corrupted {
        Some(CORRUPT_ACCENT)
    } else if item.foil {
        Some(FOIL_ACCENT)
    } else {
        None
    };
    framed(
        ui,
        color,
        accent,
        egui::Margin::symmetric(10.0, 8.0),
        |ui| {
            ui.set_max_width(320.0);
            ui.horizontal(|ui| {
                if let Some(icon) = &item.icon {
                    // Fit (not stretch) into a ≤48px box, preserving aspect ratio.
                    show_icon(ui, icon, 48.0);
                    ui.add_space(6.0);
                }
                ui.vertical(|ui| {
                    if let Some(name) = &item.name {
                        ui.label(RichText::new(name).color(color).strong().size(15.0));
                    }
                    if let Some(base) = &item.base {
                        ui.label(RichText::new(base).color(color).weak());
                    }
                });
            });

            if item.corrupted || item.foil {
                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| {
                    if item.corrupted {
                        badge(ui, CORRUPTED_PILL);
                    }
                    if item.foil {
                        badge(ui, FOIL_PILL);
                    }
                });
            }

            if !item.properties.is_empty() {
                thin_separator(ui);
                for (name, value) in &item.properties {
                    ui.label(RichText::new(format!("{name}: {value}")).color(PROP_COLOR));
                }
            }
            if !item.requirements.is_empty() {
                ui.label(
                    RichText::new(format!("Requires {}", item.requirements))
                        .weak()
                        .small(),
                );
            }
            if item.sockets > 0 {
                ui.label(RichText::new(format!("Sockets: {}", item.sockets)).color(PROP_COLOR));
            }

            if !item.mods.is_empty() {
                thin_separator(ui);
                for (cat, text) in &item.mods {
                    // One ellipsised line per mod: a tall preview gets shoved over
                    // the cursor by `constrain`, flickering the row's hover.
                    let clean = ellipsize(&clean_mod_markup(text), PREVIEW_MOD_MAX_CHARS);
                    let color = cat.text_color();
                    if let Some(p) = cat.pill() {
                        ui.horizontal(|ui| {
                            badge(ui, p);
                            ui.label(RichText::new(clean).color(color));
                        });
                    } else {
                        ui.label(RichText::new(clean).color(color));
                    }
                }
            }
        },
    );
}

/// Strip POE2 fetch-text markup: `[link|display]` → `display`, `[text]` → `text`.
fn clean_mod_markup(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        if let Some(close) = after.find(']') {
            let inner = &after[..close];
            out.push_str(inner.rsplit('|').next().unwrap_or(inner));
            rest = &after[close + 1..];
        } else {
            out.push_str(&rest[open..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::{
        clean_mod_markup, ellipsize, item_card, item_preview, retain_icons, show_icon,
        IconRegistry, ModCat,
    };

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
        let mut texts: Vec<String> = Vec::new();
        for _ in 0..2 {
            let out = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_max_width(450.0);
                    egui::Area::new("t".into()).show(ui.ctx(), |ui| item_card(ui, &item, None));
                });
            });
            texts.clear();
            for cs in &out.shapes {
                if let egui::epaint::Shape::Text(t) = &cs.shape {
                    texts.push(t.galley.text().to_string());
                }
            }
        }
        let joined = texts.join(" | ");
        assert!(
            joined.contains("Lightning Resistance"),
            "mod stat text missing from paint output — card renders no stats"
        );
    }

    #[test]
    fn ellipsize_shortens_only_long_text_on_word_boundary() {
        let short = "+12% to all Elemental Resistances";
        assert_eq!(ellipsize(short, 64), short);
        let long = "Cold Damage from Hits Contributes to Flammability and Ignite \
                    Magnitudes instead of Chill Magnitude or Freeze Buildup";
        let out = ellipsize(long, 64);
        assert!(out.ends_with('…'));
        assert!(!out.contains("  "));
        assert!(out.chars().count() < long.chars().count());
        assert!(long.starts_with(out.trim_end_matches('…').trim_end()));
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

    #[test]
    fn strips_fetch_text_markup() {
        assert_eq!(
            clean_mod_markup("+162 to [Evasion] Rating"),
            "+162 to Evasion Rating"
        );
        assert_eq!(
            clean_mod_markup("36% increased [Evasion|Evasion] Rating"),
            "36% increased Evasion Rating"
        );
        assert_eq!(
            clean_mod_markup("+33% to [Resistances|Fire Resistance]"),
            "+33% to Fire Resistance"
        );
        assert_eq!(clean_mod_markup("no markup here"), "no markup here");
        assert_eq!(clean_mod_markup("oops [unclosed"), "oops [unclosed");
    }

    #[test]
    fn icon_registry_keeps_reused_icons_and_drops_the_rest() {
        let mut reg = IconRegistry::default();
        for uri in ["a.png", "b.png", "c.png"] {
            reg.note(uri, false);
        }
        reg.note("b.png", false);
        let mut stale = reg.take_stale(&["b.png", "d.png"]);
        stale.sort();
        assert_eq!(stale, ["a.png", "c.png"]);
        assert_eq!(reg.take_stale(&["b.png"]).len(), 0);
    }

    #[test]
    fn icon_registry_drops_failed_icons_even_when_reused() {
        let mut reg = IconRegistry::default();
        reg.note("ok.png", false);
        reg.note("bad.png", true);
        assert_eq!(reg.take_stale(&["ok.png", "bad.png"]), ["bad.png"]);
        assert_eq!(reg.take_stale(&["ok.png", "bad.png"]).len(), 0);
    }

    #[test]
    fn rendered_icons_are_tracked_and_failures_flagged() {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        let mut corrupt_png = b"\x89PNG\r\n\x1a\n".to_vec();
        corrupt_png.extend_from_slice(b"not really a png");
        ctx.include_bytes("bytes://corrupt.png", corrupt_png);
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    show_icon(ui, "bytes://corrupt.png", 44.0);
                });
            });
        }
        let reg = ctx.data(|d| d.get_temp::<IconRegistry>(egui::Id::NULL));
        let reg = reg.expect("registry created by rendering an icon");
        assert!(reg.seen.contains("bytes://corrupt.png"));
        assert!(reg.failed.contains("bytes://corrupt.png"));

        retain_icons(&ctx, &["bytes://corrupt.png"]);
        let reg = ctx
            .data(|d| d.get_temp::<IconRegistry>(egui::Id::NULL))
            .expect("registry persists");
        assert!(reg.seen.is_empty() && reg.failed.is_empty());
    }
}
