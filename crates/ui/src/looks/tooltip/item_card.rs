use egui::{pos2, vec2, Align, AreaState, Color32, Id, Order, Rect, Sense, Ui};
use parser::{Item, ModKind, ModSource};

use crate::looks::common::colors::{frame_color, rarity_color};
use crate::looks::common::icons;
use crate::looks::common::markup::{
    clean_mod_markup, flagged_cat, json_pairs, mod_line_text, ModCat,
};
use crate::looks::common::potential::potential_pairs;
use crate::model::{mod_title, plain_line};

use super::kit::{float_plate, surface_rect};
use super::paint::{body, caps, display, fade_line, paragraph, runs};
use super::theme::{affix_blue, bronze, faint, ink, mix, muted};
use super::verdict::item_states;

pub(super) const FRACTURED_TEXT: Color32 = Color32::from_rgb(0xa2, 0x91, 0x62);
pub(super) const CRAFTED_TEXT: Color32 = Color32::from_rgb(0x7c, 0xc8, 0xff);
pub(super) const DESECRATED_TEXT: Color32 = Color32::from_rgb(0xb5, 0xe4, 0x09);
const ENCHANT_TEXT: Color32 = Color32::from_rgb(0xb4, 0xb4, 0xff);
const RUNE_TEXT: Color32 = Color32::from_rgb(0xe6, 0xc2, 0x5a);

pub(super) const CORRUPTED: Color32 = Color32::from_rgb(0xf0, 0x5a, 0x4a);
pub(super) const MIRRORED: Color32 = Color32::from_rgb(0xa9, 0xc0, 0xff);
pub(super) const SANCTIFIED: Color32 = Color32::from_rgb(0xd9, 0xa8, 0xff);
pub(super) const FOIL: Color32 = Color32::from_rgb(0xff, 0xe0, 0x90);

pub(super) fn is_foil(item: &Item) -> bool {
    item.flags.iter().any(|f| f.starts_with("Foil"))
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
        ModCat::Fractured => FRACTURED_TEXT,
        ModCat::Crafted => CRAFTED_TEXT,
        ModCat::Enchant => ENCHANT_TEXT,
        ModCat::Desecrated => DESECRATED_TEXT,
        ModCat::Rune => RUNE_TEXT,
        ModCat::Implicit | ModCat::Explicit => affix_blue(),
    }
}

#[derive(Default)]
pub(super) struct ItemFacts {
    key: String,
    icon: Option<String>,
    name: Option<String>,
    base: Option<String>,
    color: Color32,
    states: Vec<(String, Color32)>,
    properties: Vec<(String, String)>,
    requirements: String,
    sockets: usize,
    prose: Vec<String>,
    mods: Vec<ModLine>,
}

struct ModLine {
    cat: ModCat,
    text: String,
    note: String,
    short_note: String,
}

pub(super) fn json_states(item: &serde_json::Value) -> Vec<(String, Color32)> {
    let flag = |k: &str| {
        item.get(k)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    };
    // The field is present and `false` on unidentified items.
    let unidentified = item.get("identified").and_then(serde_json::Value::as_bool) == Some(false);
    [
        (flag("corrupted"), "corrupted", CORRUPTED),
        (unidentified, "unidentified", CORRUPTED),
        (flag("duplicated") || flag("mirrored"), "mirrored", MIRRORED),
        (flag("sanctified"), "sanctified", SANCTIFIED),
        (item.get("foilVariation").is_some(), "foil", FOIL),
    ]
    .into_iter()
    .filter(|(on, ..)| *on)
    .map(|(_, word, color)| (word.to_string(), color))
    .collect()
}

pub(super) fn listing_facts(key: &str, item: &serde_json::Value) -> ItemFacts {
    let s = |k: &str| {
        item.get(k)
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .filter(|t| !t.is_empty())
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
                    let cat = flagged_cat(entry).unwrap_or(cat);
                    mods.push(ModLine {
                        cat,
                        text: clean_mod_markup(&line),
                        note: cat_word(cat).to_string(),
                        short_note: cat_word(cat).to_string(),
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

    let frame_type = item
        .get("frameType")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    ItemFacts {
        key: key.to_string(),
        icon: s("icon"),
        name: s("name"),
        base: s("typeLine"),
        color: frame_color(frame_type),
        states: json_states(item),
        properties: json_pairs(item, "properties"),
        requirements,
        sockets,
        prose: Vec::new(),
        mods,
    }
}

pub(super) fn item_facts(item: &Item) -> ItemFacts {
    let req = &item.requirements;
    let mut needs = Vec::new();
    for (name, value) in [
        ("Level", req.level),
        ("Str", req.strength),
        ("Dex", req.dexterity),
        ("Int", req.intelligence),
    ] {
        if let Some(v) = value {
            needs.push(format!("{name} {v}"));
        }
    }
    let mut properties = Vec::new();
    if !item.item_class.is_empty() {
        properties.push((item.item_class.clone(), String::new()));
    }
    if let Some(level) = item.item_level {
        properties.push(("Item level".to_string(), level.to_string()));
    }
    if let Some(q) = item.quality {
        properties.push(("Quality".to_string(), format!("{q:+}%")));
    }
    properties.extend(potential_pairs(item));
    for p in &item.properties {
        let value = p.value.trim_end_matches("(augmented)").trim_end();
        properties.push((p.name.clone(), value.to_string()));
    }
    let runes = item.rune_mods.iter().map(|r| ModLine {
        cat: ModCat::Rune,
        text: r.trim_end_matches("(rune)").trim().to_string(),
        note: "socketed".to_string(),
        short_note: String::new(),
    });
    let mods = item.modifiers.iter().flat_map(|m| {
        let cat = match (&m.kind, m.source) {
            (_, Some(ModSource::Fractured)) => ModCat::Fractured,
            (_, Some(ModSource::Crafted)) => ModCat::Crafted,
            (_, Some(ModSource::Desecrated)) => ModCat::Desecrated,
            (ModKind::Implicit, None) => ModCat::Implicit,
            _ => ModCat::Explicit,
        };
        let first = |i: usize, words: String| if i == 0 { words } else { String::new() };
        m.stats.iter().enumerate().map(move |(i, line)| ModLine {
            cat,
            text: line.clone(),
            note: match m.kind {
                ModKind::Unique => String::new(),
                _ => first(i, mod_title(m)),
            },
            short_note: first(i, m.tier.map_or_default(|t| format!("T{t}"))),
        })
    });
    ItemFacts {
        key: "copied-item".to_string(),
        name: item.name.clone(),
        base: item.base_type.clone(),
        color: rarity_color(&item.rarity),
        states: item_states(item),
        properties,
        requirements: needs.join(", "),
        sockets: item
            .sockets
            .as_deref()
            .map_or(0, |s| s.chars().filter(|c| *c == 'S').count()),
        prose: item.description.clone(),
        mods: runes.chain(mods).collect(),
        icon: None,
    }
}

pub(super) fn show_icon(ui: &mut egui::Ui, uri: &str, size: f32) {
    let (slot, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    icons::centered(ui, uri, slot);
}

const GAP: f32 = 6.0;

pub(super) fn show_facts(ctx: &egui::Context, facts: &ItemFacts, anchor: Rect) {
    let bounds = surface_rect(ctx).shrink(9.0);
    let id = Id::unique(("item-facts", &facts.key));
    let size = AreaState::load(ctx, id).and_then(|s| s.size);
    let height = size.map_or(0.0, |s| s.y);
    let above = anchor.top() - GAP - bounds.top();
    let below = bounds.bottom() - anchor.bottom() - GAP;
    let top = if height <= above || above >= below {
        (anchor.top() - GAP - height).max(bounds.top())
    } else {
        (anchor.bottom() + GAP)
            .min(bounds.bottom() - height)
            .max(bounds.top())
    };
    egui::Area::new(id)
        .order(Order::Tooltip)
        .interactable(false)
        .constrain(false)
        .fade_in(false)
        .fixed_pos(pos2(bounds.left(), top).round())
        .show(ctx, |ui| {
            ui.set_width(bounds.width());
            let known = Rect::from_min_size(ui.max_rect().min, vec2(bounds.width(), height));
            if height > 0.0 {
                float_plate(ui.painter(), known);
                let color = facts.color.gamma_multiply(0.55);
                fade_line(ui.painter(), known.x_range(), known.top() + 1.0, color);
            }
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| facts.body(ui));
        });
}

impl ItemFacts {
    fn body(&self, ui: &mut Ui) {
        let top = ui.cursor().min;
        if let Some(icon) = &self.icon {
            let spot = Rect::from_min_size(top, egui::Vec2::splat(46.0));
            let mut spot = ui.new_child(egui::UiBuilder::new().max_rect(spot));
            show_icon(&mut spot, icon, 46.0);
        }
        let side = if self.icon.is_some() { 104.0 } else { 0.0 };
        let mut head = |parts: &[(&str, egui::FontId, Color32)]| {
            centered(ui, |ui, width| runs(ui.painter(), parts, width - side));
        };
        if let Some(name) = &self.name {
            head(&[(name, display(18.0), self.color)]);
        }
        if let Some(base) = &self.base {
            let tone = if self.name.is_some() {
                mix(self.color, faint(), 0.35)
            } else {
                self.color
            };
            head(&[(base, caps(15.0), tone)]);
        }
        if !self.states.is_empty() {
            let mut parts = Vec::new();
            for (word, color) in &self.states {
                if !parts.is_empty() {
                    parts.push(("  \u{b7}  ", caps(14.0), faint()));
                }
                parts.push((word.as_str(), caps(14.0), *color));
            }
            head(&parts);
        }
        if self.icon.is_some() {
            let used = ui.cursor().min.y - top.y;
            ui.add_space((48.0 - used).max(0.0));
        }
        self.numbers(ui);
        if !self.prose.is_empty() {
            rule(ui);
            for line in &self.prose {
                centered(ui, |ui, width| {
                    paragraph(
                        ui.painter(),
                        line,
                        body(14.5),
                        muted(),
                        width,
                        Align::Center,
                    )
                });
            }
        }
        if !self.mods.is_empty() {
            rule(ui);
        }
        for m in &self.mods {
            let color = cat_text_color(m.cat);
            let plain = plain_line(&m.text);
            let choices = [
                (&m.text, &m.note, 15.0),
                (&m.text, &m.short_note, 15.0),
                (&plain, &m.short_note, 15.0),
                (&plain, &m.short_note, 13.5),
            ];
            centered(ui, |ui, width| {
                let set = |(words, note, size): (&String, &String, f32)| {
                    let gap = if note.is_empty() { "" } else { "   " };
                    let parts = [
                        (words.as_str(), body(size), color),
                        (gap, body(size), color),
                        (note.as_str(), caps(13.0), muted()),
                    ];
                    runs(ui.painter(), &parts, width)
                };
                let fits = choices.into_iter().map(set).find(|g| !g.elided);
                fits.unwrap_or_else(|| set((&plain, &String::new(), 13.5)))
            });
        }
    }

    fn numbers(&self, ui: &mut Ui) {
        let sockets = self.sockets.to_string();
        let mut pairs: Vec<(&str, &str)> = self
            .properties
            .iter()
            .map(|(n, v)| (n.as_str(), v.as_str()))
            .collect();
        if self.sockets > 0 {
            pairs.push(("Sockets", &sockets));
        }
        if !self.requirements.is_empty() {
            pairs.push(("Requires", &self.requirements));
        }
        if pairs.is_empty() {
            return;
        }
        rule(ui);
        ui.scope(|ui| {
            let mut job = egui::text::LayoutJob {
                halign: Align::Center,
                ..Default::default()
            };
            job.wrap.max_width = ui.available_width();
            for (i, (name, value)) in pairs.iter().enumerate() {
                let gap = if i == 0 { 0.0 } else { 16.0 };
                let name = name.replace(' ', "\u{a0}");
                let value = value.replace(' ', "\u{a0}");
                let format = |c| egui::TextFormat::simple(body(14.5), c);
                job.append(&name, gap, format(muted()));
                if value.is_empty() {
                    job.append(" ", 0.0, format(muted()));
                } else {
                    job.append(&format!("\u{a0}{value} "), 0.0, format(ink()));
                }
            }
            centered(ui, |ui, _| ui.painter().layout_job(job));
        });
    }
}

fn centered(ui: &mut Ui, layout: impl FnOnce(&Ui, f32) -> std::sync::Arc<egui::Galley>) {
    let width = ui.available_width();
    let g = layout(ui, width);
    let size = vec2(width, g.size().y.ceil() + 1.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let mid = g.rect.center().x;
    let at = pos2(rect.center().x - mid, rect.top());
    ui.painter().galley(at.round(), g, ink());
}

fn rule(ui: &mut Ui) {
    let size = vec2(ui.available_width(), 9.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    fade_line(ui.painter(), rect.x_range(), rect.center().y, bronze());
}

#[cfg(test)]
mod tests {
    use super::{item_facts, listing_facts};
    use crate::looks::common::markup::ModCat;

    /// Headless render: confirms the mod stat text reaches the paint output.
    #[test]
    fn item_facts_render_mod_stats() {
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
        let facts = item_facts(&item);
        let mut texts: Vec<String> = Vec::new();
        for _ in 0..2 {
            let out = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.set_max_width(450.0);
                    egui::Area::new(egui::Id::unique("t")).show(ui.ctx(), |ui| facts.body(ui));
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
        let p = listing_facts("a", &json);

        assert_eq!(p.states[0].0, "corrupted");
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
        let facts = listing_facts("a", &json);
        let cats: Vec<ModCat> = facts.mods.iter().map(|m| m.cat).collect();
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
