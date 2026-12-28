//! The item's own details, and the inspector that shows a hovered listing in their place.

use std::collections::HashMap;
use std::sync::Arc;

use std::fmt::Write as _;

use egui::{pos2, vec2, Color32, Galley, Pos2, Rect, Ui};
use parser::{Item, ModKind, ModSource, Modifier};

use super::kit::{
    self, centred_y, hairline, line, medium, number_job, para, regular, right_aligned, semibold,
};
use super::theme::{affix_blue, mix, Tone};
use crate::looks::common::colors::{frame_color, rarity_color};
use crate::looks::common::icons;
use crate::looks::common::markup::{
    clean_mod_markup, flagged_cat, json_pairs, mod_line_text, ModCat,
};
use crate::looks::common::potential::potential_pairs;

// ---- palette ---------------------------------------------------------------

const PROP_COLOR: Color32 = Color32::from_rgb(0x8f, 0xb8, 0xd6);
const FRACTURED_TEXT: Color32 = Color32::from_rgb(0xa2, 0x91, 0x62);
const CRAFTED_TEXT: Color32 = Color32::from_rgb(0x7c, 0xc8, 0xff);
const ENCHANT_TEXT: Color32 = Color32::from_rgb(0xb4, 0xb4, 0xff);
const DESECRATED_TEXT: Color32 = Color32::from_rgb(0xb5, 0xe4, 0x09);
const RUNE_TEXT: Color32 = Color32::from_rgb(0xe6, 0xc2, 0x5a);

/// A small coloured tag: `(label, background, foreground)`.
type Pill = (&'static str, Color32, Color32);

const IMPLICIT_PILL: Pill = ("implicit", rgb(0x3a, 0x3a, 0x44), rgb(0xd6, 0xd6, 0xde));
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

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

// ---- parsed item ------------------------------------------------------------

pub(super) const IDENTITY_H: f32 = 44.0;

pub(super) fn identity(ui: &mut Ui, at: Pos2, width: f32, item: &Item, icon_url: Option<&str>) {
    let tone = Tone::of(ui);
    let color = rarity_color(&item.rarity);
    let mut left = at.x;
    if let Some(url) = icon_url {
        show_icon(ui, url, Rect::from_min_size(at, vec2(40.0, 40.0)));
        left += 50.0;
    }
    let room = at.x + width - left;
    let title = item
        .name
        .as_deref()
        .or(item.base_type.as_deref())
        .unwrap_or("Unknown item");
    let title_color = if is_foil(item) {
        foil_shimmer(ui.input(|i| i.time))
    } else {
        color
    };
    let title = line(ui, title, semibold(17.0), title_color, room);
    centred_y(ui.painter(), left, at.y + 11.0, title);
    let base = match (&item.name, &item.base_type) {
        (Some(_), Some(base)) => base.as_str(),
        _ => item.item_class.as_str(),
    };
    let tags: Vec<_> = state_tags(item)
        .into_iter()
        .map(|(label, bg, fg)| (line(ui, label, medium(11.0), fg, 130.0), bg))
        .collect();
    let y = at.y + 32.0;
    let base = line(ui, base, regular(13.0), tone.ink2, room);
    let mut x = centred_y(ui.painter(), left, y, base);
    for (label, bg) in tags {
        if x + label.size().x + 20.0 > left + room {
            break;
        }
        x = kit::tag(ui.painter(), x + 7.0, y, label, bg);
    }
}

fn state_tags(item: &Item) -> Vec<(String, Color32, Color32)> {
    let mut tags = Vec::new();
    for (on, pill) in [
        (item.corrupted, CORRUPTED_PILL),
        (item.mirrored, MIRRORED_PILL),
        (item.fractured, FRACTURED_STATE_PILL),
        (item.unidentified, UNID_PILL),
    ] {
        if on {
            tags.push((pill.0.to_string(), pill.1, pill.2));
        }
    }
    for flag in &item.flags {
        if flag == "Sanctified" {
            tags.push((
                "sanctified".to_string(),
                Color32::from_rgb(0x52, 0x2e, 0x6e),
                Color32::from_rgb(0xe6, 0xcf, 0xff),
            ));
        } else if flag.starts_with("Foil") {
            tags.push((FOIL_PILL.0.to_string(), FOIL_PILL.1, FOIL_PILL.2));
        } else {
            tags.push((flag.to_lowercase(), FLAG_BG, FLAG_FG));
        }
    }
    tags
}

pub(super) fn item_details(ui: &mut Ui, item: &Item) {
    let tone = Tone::of(ui);
    let width = ui.available_width();
    let tags = state_tags(item);
    if !tags.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (label, bg, fg) in tags {
                let label = line(ui, label, medium(11.0), fg, width - 20.0);
                let size = vec2(label.size().x + 12.0, 17.0);
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                kit::tag(ui.painter(), rect.left(), rect.center().y, label, bg);
            }
        });
        ui.add_space(8.0);
    }

    let mut facts: Vec<(String, String)> = Vec::new();
    if !item.item_class.is_empty() {
        facts.push(("Class".to_string(), item.item_class.clone()));
    }
    if let Some(ilvl) = item.item_level {
        facts.push(("Item level".to_string(), ilvl.to_string()));
    }
    if let Some(q) = item.quality {
        facts.push(("Quality".to_string(), format!("+{q}%")));
    }
    facts.extend(potential_pairs(item));
    let needs = requirements(item);
    if !needs.is_empty() {
        facts.push(("Requires".to_string(), needs));
    }
    for p in &item.properties {
        facts.push((p.name.clone(), p.value.replace(" (augmented)", "")));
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
    for (name, value) in &facts {
        let value = para(ui, value, medium(13.0), tone.ink, width - 130.0);
        let (rect, _) = ui.allocate_exact_size(
            vec2(width, value.size().y.max(17.0) + 4.0),
            egui::Sense::hover(),
        );
        let y = rect.top() + 10.0;
        let name = line(ui, name, regular(13.0), tone.ink3, 122.0);
        centred_y(ui.painter(), rect.left(), y, name);
        ui.painter()
            .galley(pos2(rect.left() + 130.0, rect.top() + 2.0), value, tone.ink);
    }

    if !item.rune_mods.is_empty() {
        ui.add_space(6.0);
    }
    for r in &item.rune_mods {
        let text = r.trim_end_matches("(rune)").trim();
        detail_line(ui, text, "Socketed", RUNE_TEXT);
    }
    let implicits = || {
        item.modifiers
            .iter()
            .filter(|m| m.kind == ModKind::Implicit)
    };
    let explicits = || {
        item.modifiers
            .iter()
            .filter(|m| m.kind != ModKind::Implicit)
    };
    for group in [implicits().collect::<Vec<_>>(), explicits().collect()] {
        if group.is_empty() {
            continue;
        }
        gap(ui);
        for m in group {
            for (i, stat) in m.stats.iter().enumerate() {
                let origin = if i == 0 { mod_header(m) } else { String::new() };
                detail_line(ui, stat, &origin, source_text_color(m.source));
            }
        }
    }
    if !item.description.is_empty() {
        gap(ui);
        for text in &item.description {
            detail_line(ui, text, "", PROP_COLOR);
        }
    }
}

fn gap(ui: &mut Ui) {
    ui.add_space(7.0);
    let rect = ui.available_rect_before_wrap();
    hairline(ui, rect.x_range().into(), rect.top());
    ui.add_space(8.0);
}

fn detail_line(ui: &mut Ui, text: &str, origin: &str, color: Color32) {
    let tone = Tone::of(ui);
    let width = ui.available_width();
    let mut job = number_job(text, &regular(13.0), &semibold(13.0), color);
    job.wrap.max_width = width;
    let body = ui.fonts_mut(|f| f.layout_job(job));
    let below = if origin.is_empty() { 0.0 } else { 15.0 };
    let size = vec2(width, body.size().y + below + 6.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let body_h = body.size().y;
    ui.painter().galley(rect.min, body, color);
    if !origin.is_empty() {
        let origin = line(ui, origin, regular(11.5), tone.ink3, width);
        ui.painter()
            .galley(rect.min + vec2(0.0, body_h), origin, tone.ink3);
    }
}

fn requirements(item: &Item) -> String {
    let req = &item.requirements;
    [
        req.level.map(|l| format!("Level {l}")),
        req.strength.map(|s| format!("{s} Str")),
        req.dexterity.map(|d| format!("{d} Dex")),
        req.intelligence.map(|i| format!("{i} Int")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ")
}

pub(super) fn mod_header(m: &Modifier) -> String {
    let kind = match &m.kind {
        ModKind::Implicit => "Implicit",
        ModKind::Prefix => "Prefix",
        ModKind::Suffix => "Suffix",
        ModKind::Unique => "Unique",
        ModKind::Other(s) => s.as_str(),
    };
    let mut head = match m.source {
        Some(source) => format!("{} {}", source_word(source), kind.to_lowercase()),
        None => kind.to_string(),
    };
    if let Some(name) = &m.name {
        head.push_str(", ");
        head.push_str(name);
    }
    if let Some(tier) = m.tier {
        let _ = write!(head, ", tier {tier}");
    }
    head
}

fn source_word(source: ModSource) -> &'static str {
    match source {
        ModSource::Desecrated => "Desecrated",
        ModSource::Fractured => "Fractured",
        ModSource::Crafted => "Crafted",
    }
}

pub(super) fn source_text_color(source: Option<ModSource>) -> Color32 {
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

// ---- shared widgets --------------------------------------------------------

fn show_icon(ui: &mut Ui, uri: &str, rect: Rect) {
    kit::place(
        ui,
        rect,
        egui::Image::new(uri)
            .fit_to_exact_size(rect.size())
            .show_loading_spinner(false),
    );
    let ctx = ui.ctx();
    icons::track(ctx, uri);
}

// ---- hover preview (trade listing JSON) ------------------------------------

fn cat_pill(cat: ModCat) -> Option<Pill> {
    match cat {
        ModCat::Implicit => Some(IMPLICIT_PILL),
        ModCat::Enchant => Some(ENCHANT_PILL),
        ModCat::Rune => Some(SOCKETED_PILL),
        ModCat::Fractured => Some(FRACTURED_PILL),
        ModCat::Crafted => Some(CRAFTED_PILL),
        ModCat::Desecrated => Some(DESECRATED_PILL),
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
    item_level: Option<u64>,
    properties: Vec<(String, String)>,
    requirements: String,
    sockets: usize,
    mods: Vec<(ModCat, String, Option<String>)>,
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
                    mods.push((flagged_cat(entry).unwrap_or(cat), line, stat_key(entry)));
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
        item_level: item.get("ilvl").and_then(serde_json::Value::as_u64),
        properties,
        requirements,
        sockets,
        mods,
    }
}

fn stat_key(entry: &serde_json::Value) -> Option<String> {
    let hash = entry.get("hash")?.as_str()?;
    hash.rsplit('.').next().map(str::to_string)
}

pub(super) struct Inspected<'a> {
    pub(super) price: &'a str,
    pub(super) currency: &'a str,
    pub(super) seller: &'a str,
    pub(super) listed: &'a str,
    pub(super) yours: &'a HashMap<String, String>,
}

pub(super) fn inspector(ui: &mut Ui, rect: Rect, item: &ItemPreview, about: &Inspected) {
    const PAD: f32 = 20.0;
    let tone = Tone::of(ui);
    let color = frame_color(item.frame_type);
    let inner = rect.shrink2(vec2(PAD, 14.0));
    let mut left = inner.left();
    if let Some(url) = &item.icon {
        show_icon(ui, url, Rect::from_min_size(inner.min, vec2(44.0, 44.0)));
        left += 54.0;
    }
    let price = line(ui, about.price, semibold(20.0), tone.ink, 160.0);
    let unit = line(ui, about.currency, regular(12.5), tone.ink3, 190.0);
    let price_w = price.size().x.max(unit.size().x);
    let painter = ui.painter().clone();
    right_aligned(&painter, inner.right(), inner.top() + 11.0, price);
    right_aligned(&painter, inner.right(), inner.top() + 32.0, unit);
    let room = inner.right() - price_w - 14.0 - left;
    let (title, base) = match (&item.name, &item.base) {
        (Some(name), base) => (name.as_str(), base.as_deref().unwrap_or("")),
        (None, Some(base)) => (base.as_str(), ""),
        (None, None) => ("Unknown item", ""),
    };
    let title = line(ui, title, semibold(17.0), color, room);
    centred_y(&painter, left, inner.top() + 11.0, title);
    let base = line(ui, base, regular(13.0), tone.ink2, room);
    let mut x = centred_y(&painter, left, inner.top() + 32.0, base);
    for (on, (label, bg, fg)) in [(item.corrupted, CORRUPTED_PILL), (item.foil, FOIL_PILL)] {
        if on {
            let label = line(ui, label, medium(11.0), fg, 90.0);
            if x + label.size().x + 20.0 < left + room {
                x = kit::tag(&painter, x + 7.0, inner.top() + 32.0, label, bg);
            }
        }
    }

    let mut y = inner.top() + 58.0;
    hairline(ui, inner.x_range().into(), y);
    y += 12.0;
    let mut facts: Vec<(&str, String)> = Vec::new();
    if let Some(level) = item.item_level {
        facts.push(("Item level", level.to_string()));
    }
    facts.extend(item.properties.iter().map(|(n, v)| (n.as_str(), v.clone())));
    if item.sockets > 0 {
        facts.push(("Sockets", item.sockets.to_string()));
    }
    let half = (inner.width() - 20.0) / 2.0;
    for (i, (name, value)) in facts.iter().enumerate() {
        let left = inner.left() + (i % 2) as f32 * (half + 20.0);
        let value = line(ui, value, medium(13.0), tone.ink, half * 0.6);
        let name = line(
            ui,
            *name,
            regular(13.0),
            tone.ink3,
            half - value.size().x - 8.0,
        );
        centred_y(&painter, left, y + 9.0, name);
        right_aligned(&painter, left + half, y + 9.0, value);
        if i % 2 == 1 || i + 1 == facts.len() {
            y += 20.0;
        }
    }
    if !item.requirements.is_empty() {
        let text = format!("Requires {}", item.requirements);
        let text = line(ui, text, regular(12.0), tone.ink3, inner.width());
        centred_y(&painter, inner.left(), y + 9.0, text);
        y += 20.0;
    }
    y += 6.0;
    hairline(ui, inner.x_range().into(), y);
    y += 10.0;

    let floor = inner.bottom() - 30.0;
    let lines: Vec<ModLine> = item
        .mods
        .iter()
        .map(|entry| ModLine::new(ui, entry, about.yours, inner.width()))
        .collect();
    let needed: f32 = lines.iter().map(|l| l.body.size().y).sum();
    let spare = (floor - y - needed) / lines.len().max(1) as f32;
    let gap = spare.clamp(1.0, 7.0);
    let mut hidden = 0;
    for l in lines {
        let height = l.body.size().y;
        if hidden > 0 || y + height > floor {
            hidden += 1;
            continue;
        }
        let first = y + 8.5;
        painter.galley(pos2(inner.left(), y), l.body, tone.ink);
        if let Some((label, bg)) = l.pill {
            let left = inner.right() - label.size().x - 12.0;
            kit::tag(&painter, left, first, label, bg);
        }
        if let Some(yours) = l.yours {
            right_aligned(&painter, inner.right() - l.pill_w, first, yours);
        }
        y += height + gap;
    }

    let y = inner.bottom() - 8.0;
    hairline(ui, inner.x_range().into(), y - 16.0);
    let mut right = inner.right();
    if hidden > 0 {
        let more = line(ui, format!("{hidden} more"), medium(12.0), tone.ink2, 100.0);
        right = right_aligned(&painter, right, y, more) - 10.0;
    }
    let listed = match about.listed {
        "" => about.seller.to_string(),
        "now" => format!("{}, listed just now", about.seller),
        age => format!("{}, listed {age} ago", about.seller),
    };
    let listed = line(ui, listed, regular(12.0), tone.ink3, right - inner.left());
    centred_y(&painter, inner.left(), y, listed);
}

struct ModLine {
    body: Arc<Galley>,
    pill: Option<(Arc<Galley>, Color32)>,
    pill_w: f32,
    yours: Option<Arc<Galley>>,
}

impl ModLine {
    fn new(
        ui: &Ui,
        (cat, text, stat): &(ModCat, String, Option<String>),
        yours: &HashMap<String, String>,
        width: f32,
    ) -> ModLine {
        let tone = Tone::of(ui);
        let pill =
            cat_pill(*cat).map(|(label, bg, fg)| (line(ui, label, medium(11.0), fg, 90.0), bg));
        let pill_w = pill.as_ref().map_or(0.0, |(l, _)| l.size().x + 18.0);
        let yours = stat
            .as_ref()
            .filter(|_| !matches!(cat, ModCat::Implicit | ModCat::Enchant | ModCat::Rune))
            .and_then(|s| yours.get(s))
            .map(|v| {
                let ink = mix(tone.ink3, tone.ink, 0.35);
                line(ui, format!("yours {v}"), medium(12.0), ink, 90.0)
            });
        let taken = pill_w + yours.as_ref().map_or(0.0, |g| g.size().x + 10.0);
        let color = cat_text_color(*cat);
        let mut job = number_job(
            &clean_mod_markup(text),
            &regular(13.0),
            &semibold(13.0),
            color,
        );
        job.wrap.max_width = (width - taken).max(80.0);
        job.wrap.max_rows = 2;
        ModLine {
            body: ui.fonts_mut(|f| f.layout_job(job)),
            pill,
            pill_w,
            yours,
        }
    }
}

pub(super) fn stat_text(template: &str, values: &[f64]) -> String {
    let template = template.strip_suffix(" (Local)").unwrap_or(template);
    if values.is_empty() {
        return template.strip_prefix("# ").unwrap_or(template).to_string();
    }
    let flipped = values.len() == 1 && values[0] < 0.0 && template.contains("increased");
    let template = if flipped {
        template.replacen("increased", "reduced", 1)
    } else {
        template.to_string()
    };
    let mut out = String::with_capacity(template.len() + 8);
    let mut values = values.iter();
    let mut rest = template.as_str();
    while let Some(at) = rest.find('#') {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        let after = &tail[1..];
        match values.next() {
            Some(v) => {
                let v = if flipped { v.abs() } else { *v };
                let gain = after.trim_start_matches('%').strip_prefix(" to ");
                if v > 0.0 && gain.is_some_and(|g| !g.starts_with('#')) {
                    out.push('+');
                }
                out.push_str(&crate::model::fmt_amount(v));
            }
            None => out.push('#'),
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::{item_details, item_preview, stat_text};
    use crate::looks::common::markup::ModCat;

    /// Headless render: confirms the mod stat text reaches the paint output.
    #[test]
    fn item_details_render_mod_stats() {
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
                        .show(ui.ctx(), |ui| item_details(ui, &item));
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
    fn stat_text_reads_like_the_item() {
        let cases: [(&str, &[f64], &str); 8] = [
            (
                "Adds # to # Cold damage to Attacks",
                &[22.0, 36.0],
                "Adds 22 to 36 Cold damage to Attacks",
            ),
            ("#% to Fire Resistance", &[23.0], "+23% to Fire Resistance"),
            (
                "Minions have #% to all Elemental Resistances",
                &[15.0],
                "Minions have +15% to all Elemental Resistances",
            ),
            (
                "# to Evasion Rating (Local)",
                &[221.0],
                "+221 to Evasion Rating",
            ),
            (
                "#% increased Projectile Range",
                &[-50.0],
                "50% reduced Projectile Range",
            ),
            ("# to Strength", &[-10.0], "-10 to Strength"),
            ("# Empty Prefix Modifiers", &[], "Empty Prefix Modifiers"),
            ("Has # Charm Slots per #", &[3.0], "Has 3 Charm Slots per #"),
        ];
        for (template, values, want) in cases {
            assert_eq!(stat_text(template, values), want);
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
                {"description": "+101 to [Accuracy|Accuracy] Rating", "hash": "stat.explicit.stat_803737631"},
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
        assert_eq!(p.mods[1].2.as_deref(), Some("stat_803737631"));
        assert_eq!(p.mods[2].2, None);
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
