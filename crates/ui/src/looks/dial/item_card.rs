use std::sync::Arc;

use egui::{pos2, vec2, Align2, Color32, Galley, Rect, Ui};
use parser::{Item, ModKind, ModSource, Modifier};

use super::figures::fmt_count;
use super::filters::{CRAFTED, DESECRATED, FRACTURED};
use super::kit::{block, bold, fit, line, put, regular};
use super::listings::{ListingState, Offer};
use super::theme::{affix_blue, ink, BAD};
use super::Plan;
use crate::looks::common::colors::{frame_color, rarity_color};
use crate::looks::common::icons;
use crate::looks::common::markup::{
    clean_mod_markup, flagged_cat, json_pairs, mod_line_text, ModCat,
};
use crate::looks::common::potential::potential_text;

const PROPERTY: Color32 = Color32::from_rgb(0x8f, 0xb8, 0xd6);
const ENCHANT_TEXT: Color32 = Color32::from_rgb(0xb4, 0xb4, 0xff);
const RUNE_TEXT: Color32 = Color32::from_rgb(0xe6, 0xc2, 0x5a);

type Tag = (String, Color32);

struct Head<'a> {
    icon: Option<&'a str>,
    title: &'a str,
    base: Option<&'a str>,
    color: Color32,
    tags: Vec<Tag>,
}

fn paint_head(ui: &mut Ui, plan: &Plan, head: Head<'_>) {
    let ink = ink();
    let zone = plan.left_head();
    let mut x = zone.left();
    if let Some(uri) = head.icon {
        let slot = Rect::from_min_size(pos2(x - 3.0, zone.top()), vec2(36.0, zone.height()));
        show_icon(ui, uri, slot);
        x = slot.right() + 7.0;
    }
    let width = zone.right() - x;
    let p = ui.painter();
    let single = head.base.is_none() && head.tags.is_empty();
    let title_y = if single {
        zone.center().y
    } else {
        zone.top() + 9.0
    };
    let title = fit(ui, head.title, bold(17.0), head.color, width);
    put(p, Align2::LEFT_CENTER, pos2(x, title_y), title);
    let y = zone.top() + 27.0;
    if let Some(base) = head.base {
        let words = fit(ui, base, regular(13.0), ink.dim, zone.right() - x);
        x = put(p, Align2::LEFT_CENTER, pos2(x, y), words).right() + 9.0;
    }
    for (word, color) in head.tags {
        if x + 20.0 > zone.right() {
            break;
        }
        let words = fit(ui, word, regular(13.0), color, zone.right() - x);
        x = put(p, Align2::LEFT_CENTER, pos2(x, y), words).right() + 9.0;
    }
}

struct SheetLine {
    text: String,
    color: Color32,
    aside: String,
    gap: bool,
}

impl SheetLine {
    fn new(text: impl Into<String>, color: Color32) -> Self {
        SheetLine {
            text: text.into(),
            color,
            aside: String::new(),
            gap: false,
        }
    }

    fn aside(mut self, aside: impl Into<String>) -> Self {
        self.aside = aside.into();
        self
    }
}

fn push_group(sheet: &mut Vec<SheetLine>, group: Vec<SheetLine>) {
    let first = sheet.len();
    sheet.extend(group);
    if first > 0 {
        if let Some(l) = sheet.get_mut(first) {
            l.gap = true;
        }
    }
}

struct Laid {
    y: f32,
    text: Arc<Galley>,
    aside: Arc<Galley>,
}

fn lay(ui: &Ui, plan: &Plan, sheet: &[SheetLine], size: f32) -> (Vec<Laid>, f32) {
    let ink = ink();
    let lead = size * 0.42;
    let (mut y, mut out) = (0.0, Vec::with_capacity(sheet.len()));
    for l in sheet {
        if l.gap {
            y += lead;
        }
        let aside = line(ui, l.aside.clone(), regular(12.0), ink.dim);
        let at = plan.rows_top + y.min(plan.row_h * 9.0);
        let right = plan.left_reach(at).min(plan.left_reach(at + 28.0));
        let room = right - plan.left_edge - aside.size().x - 10.0;
        let text = block(ui, l.text.clone(), regular(size), l.color, (room, 3));
        let h = text.size().y + lead;
        out.push(Laid { y, text, aside });
        y += h;
    }
    (out, y)
}

fn paint_sheet(ui: &Ui, plan: &Plan, laid: Vec<Laid>, scroll: f32) {
    let area = plan.left_rows();
    let p = ui.painter().with_clip_rect(area);
    for l in laid {
        let y = area.top() + l.y - scroll;
        if y < area.top() - 60.0 || y > area.bottom() {
            continue;
        }
        let right = plan.left_reach(y + 8.0);
        put(&p, Align2::LEFT_TOP, pos2(plan.left_edge, y), l.text);
        put(&p, Align2::RIGHT_TOP, pos2(right, y + 1.0), l.aside);
    }
}

pub(super) fn item_head(ui: &mut Ui, plan: &Plan, item: &Item, icon: Option<&str>) {
    let color = if is_foil(item) {
        foil_shimmer(ui.input(|i| i.time))
    } else {
        rarity_color(&item.rarity)
    };
    let title = item
        .name
        .as_deref()
        .or(item.base_type.as_deref())
        .unwrap_or("Unknown item");
    let base = item.name.is_some().then_some(item.base_type.as_deref());
    paint_head(
        ui,
        plan,
        Head {
            icon,
            title,
            base: base.flatten(),
            color,
            tags: item_tags(item),
        },
    );
}

fn item_tags(item: &Item) -> Vec<Tag> {
    let mut tags = Vec::new();
    if item.corrupted {
        tags.push(("corrupted".to_string(), BAD));
    }
    if item.mirrored {
        tags.push(("mirrored".to_string(), ListingState::Mirrored.color()));
    }
    if item.fractured {
        tags.push(("fractured".to_string(), FRACTURED));
    }
    if item.unidentified {
        let color = ListingState::Unidentified.color();
        tags.push(("unidentified".to_string(), color));
    }
    for flag in &item.flags {
        let color = if flag.starts_with("Foil") {
            RUNE_TEXT
        } else {
            ink().mark
        };
        tags.push((flag.clone(), color));
    }
    tags
}

pub(super) fn item_page(ui: &Ui, plan: &Plan, item: &Item) {
    let sheet = item_sheet(item);
    let (laid, height) = lay(ui, plan, &sheet, 13.5);
    let scroll = plan.scroll_px(ui, "item", height);
    paint_sheet(ui, plan, laid, scroll);
}

fn item_sheet(item: &Item) -> Vec<SheetLine> {
    let ink = ink();
    let mut sheet = Vec::new();
    let mut meta: Vec<String> = Vec::new();
    if !item.item_class.is_empty() {
        meta.push(item.item_class.clone());
    }
    if let Some(ilvl) = item.item_level {
        meta.push(format!("item level {ilvl}"));
    }
    if let Some(q) = item.quality {
        meta.push(format!("quality {q}%"));
    }
    let mut about = vec![SheetLine::new(meta.join(", "), ink.dim)];
    about.extend(potential_text(item).map(|text| SheetLine::new(text, ink.mark)));
    push_group(&mut sheet, about);
    let req = &item.requirements;
    let needs: Vec<String> = [
        ("level", req.level),
        ("Str", req.strength),
        ("Dex", req.dexterity),
        ("Int", req.intelligence),
    ]
    .into_iter()
    .filter_map(|(name, v)| Some((name, v?)))
    .map(|(name, v)| match name {
        "level" => format!("level {v}"),
        _ => format!("{v} {name}"),
    })
    .collect();
    if !needs.is_empty() {
        let text = format!("Requires {}", needs.join(", "));
        sheet.push(SheetLine::new(text, ink.dim));
    }
    let prose = item.description.iter();
    push_group(
        &mut sheet,
        prose.map(|l| SheetLine::new(l, PROPERTY)).collect(),
    );
    let mut stats: Vec<SheetLine> = item
        .properties
        .iter()
        .map(|p| {
            SheetLine::new(
                format!("{}: {}", p.name, p.value.replace(" (augmented)", "")),
                PROPERTY,
            )
        })
        .collect();
    let sockets = item
        .sockets
        .as_deref()
        .map_or(0, |s| s.chars().filter(|c| *c == 'S').count());
    if sockets > 0 {
        let filled = item.rune_mods.len().min(sockets);
        stats.push(SheetLine::new(
            format!("Sockets: {filled} of {sockets} filled"),
            PROPERTY,
        ));
    }
    push_group(&mut sheet, stats);
    let runes = item.rune_mods.iter().map(|r| {
        let text = r.trim_end_matches("(rune)").trim();
        SheetLine::new(text, RUNE_TEXT).aside("socketed")
    });
    push_group(&mut sheet, runes.collect());
    for implicit in [true, false] {
        let mods = item
            .modifiers
            .iter()
            .filter(|m| (m.kind == ModKind::Implicit) == implicit);
        push_group(&mut sheet, mods.flat_map(mod_lines).collect());
    }
    sheet
}

fn mod_lines(m: &Modifier) -> Vec<SheetLine> {
    let color = match m.source {
        Some(ModSource::Fractured) => FRACTURED,
        Some(ModSource::Crafted) => CRAFTED,
        Some(ModSource::Desecrated) => DESECRATED,
        None => affix_blue(),
    };
    let slot = match &m.kind {
        ModKind::Implicit => "implicit",
        ModKind::Prefix => "prefix",
        ModKind::Suffix => "suffix",
        ModKind::Unique => "unique",
        ModKind::Other(s) => s.as_str(),
    };
    let slot = match m.tier {
        Some(tier) => format!("{slot} T{tier}"),
        None => slot.to_string(),
    };
    m.stats
        .iter()
        .enumerate()
        .map(|(i, stat)| {
            let aside = if i == 0 { slot.clone() } else { String::new() };
            SheetLine::new(stat, color).aside(aside)
        })
        .collect()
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

pub(super) fn listing_page(ui: &mut Ui, plan: &Plan, item: &ItemPreview, offer: &Offer) {
    let ink = ink();
    let (title, base) = match (&item.name, &item.base) {
        (Some(name), base) => (name.as_str(), base.as_deref()),
        (None, Some(base)) => (base.as_str(), None),
        (None, None) => ("Unknown item", None),
    };
    let mut tags: Vec<Tag> = offer
        .states
        .iter()
        .map(|s| (s.label().to_string(), s.color()))
        .collect();
    if item.foil {
        tags.push(("foil".to_string(), RUNE_TEXT));
    }
    paint_head(
        ui,
        plan,
        Head {
            icon: item.icon.as_deref(),
            title,
            base,
            color: frame_color(item.frame_type),
            tags,
        },
    );
    let mut sheet = Vec::new();
    let mut facts: Vec<String> = item
        .properties
        .iter()
        .map(|(name, value)| format!("{name}: {value}"))
        .collect();
    if item.sockets > 0 {
        facts.push(format!("Sockets: {}", item.sockets));
    }
    let mut stats = Vec::new();
    if !facts.is_empty() {
        stats.push(SheetLine::new(facts.join(", "), PROPERTY));
    }
    if !item.requirements.is_empty() {
        let text = format!("Requires {}", item.requirements);
        stats.push(SheetLine::new(text, ink.dim));
    }
    push_group(&mut sheet, stats);
    for lead in [true, false] {
        let mods = item
            .mods
            .iter()
            .filter(|(cat, _)| matches!(cat, ModCat::Implicit | ModCat::Enchant) == lead)
            .map(|(cat, text)| {
                SheetLine::new(clean_mod_markup(text), cat_text_color(*cat)).aside(cat_word(*cat))
            });
        push_group(&mut sheet, mods.collect());
    }
    let room = plan.left_rows().height();
    let laid = [13.5, 12.5, 11.5, 10.5]
        .into_iter()
        .map(|size| lay(ui, plan, &sheet, size))
        .find(|(_, height)| *height <= room)
        .unwrap_or_else(|| lay(ui, plan, &sheet, 10.0));
    paint_sheet(ui, plan, laid.0, 0.0);
    let price = offer
        .price
        .as_ref()
        .map_or(String::new(), |(amount, unit)| {
            format!("{} {unit}, ", fmt_count(*amount))
        });
    let when = match offer.note.as_str() {
        "" => String::new(),
        "now" => ", listed just now".to_string(),
        age => format!(", listed {age} ago"),
    };
    let foot = pos2(plan.left_edge, plan.foot_y);
    let room = plan.left_reach(plan.foot_y) - plan.left_edge;
    let words = fit(
        ui,
        format!("{price}{}{when}", offer.seller),
        regular(13.0),
        ink.dim,
        room,
    );
    put(ui.painter(), Align2::LEFT_CENTER, foot, words);
}

fn show_icon(ui: &mut Ui, uri: &str, slot: Rect) {
    ui.put(
        slot,
        egui::Image::new(uri)
            .fit_to_exact_size(slot.size())
            .show_loading_spinner(false),
    );
    let ctx = ui.ctx();
    icons::track(ctx, uri);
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

fn cat_text_color(cat: ModCat) -> Color32 {
    match cat {
        ModCat::Fractured => FRACTURED,
        ModCat::Crafted => CRAFTED,
        ModCat::Enchant => ENCHANT_TEXT,
        ModCat::Desecrated => DESECRATED,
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
        foil: item.get("foilVariation").is_some(),
        properties,
        requirements,
        sockets,
        mods,
    }
}

#[cfg(test)]
mod tests {
    use super::{item_preview, item_sheet};
    use crate::looks::common::markup::ModCat;

    #[test]
    fn item_page_lists_every_mod() {
        let text = "Item Class: Gloves\nRarity: Rare\nSoul Caress\nWar Wraps\n--------\n\
            Evasion Rating: 94\nEnergy Shield: 29\n--------\n\
            Requires: Level 65, 44 Dex, 44 Int\n--------\nItem Level: 82\n--------\n\
            { Prefix Modifier \"Incinerating\" (Tier: 3) }\nAdds 15 to 29 Fire damage to Attacks\n\
            { Prefix Modifier \"Virile\" (Tier: 2) }\n+109 to maximum Life\n\
            { Suffix Modifier \"of the Maelstrom\" (Tier: 3) }\n+33% to Lightning Resistance";
        let item = parser::parse_item(text).expect("parse");
        let sheet = item_sheet(&item);
        let has = |text: &str, aside: &str| {
            assert!(
                sheet.iter().any(|l| l.text == text && l.aside == aside),
                "missing {text}"
            );
        };
        has("Gloves, item level 82", "");
        has("Requires level 65, 44 Dex, 44 Int", "");
        has("Evasion Rating: 94", "");
        has("+109 to maximum Life", "prefix T2");
        has("+33% to Lightning Resistance", "suffix T3");
    }

    #[test]
    fn preview_extracts_properties_requirements_sockets_and_categorised_mods() {
        // Mirrors the live trade2 shape: object-form mods and `[link|display]` markup.
        let json = serde_json::json!({
            "typeLine": "Corsair Coat",
            "frameType": 2,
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
