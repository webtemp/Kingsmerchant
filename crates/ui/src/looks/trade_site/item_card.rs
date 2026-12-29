use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{pos2, vec2, Align, Color32, Galley, Id, LayerId, Order, Painter, Pos2, Rect, Ui, Vec2};
use parser::{Item, ModKind, ModSource, Rarity};
use serde_json::Value;

use super::kit::surface_rect;
use super::paint::{
    bordered, caps, fitted, heavy, nameplate, put, separator, text, Frame, FINE, WORDS,
};
use super::theme::{affix, ground, mix, GREY, HINT, VALUE};
use crate::looks::common::colors::{frame_color, rarity_color};
use crate::looks::common::icons;
use crate::looks::common::markup::{
    clean_mod_markup, flagged_cat, json_pairs, mod_line_text, mod_rank, mod_tier, ModCat,
};
use crate::looks::common::potential::potential_pairs;
use crate::model::plain_line;

const FRACTURED: Color32 = Color32::from_rgb(0xa2, 0x91, 0x62);
const CRAFTED: Color32 = Color32::from_rgb(0x7c, 0xc8, 0xff);
const DESECRATED: Color32 = Color32::from_rgb(0xb5, 0xe4, 0x09);
const ENCHANT: Color32 = Color32::from_rgb(0xb4, 0xb4, 0xff);
const RUNE: Color32 = Color32::from_rgb(0xd2, 0xb4, 0x6a);
const PREFIX: Color32 = Color32::from_rgb(0x79, 0xaf, 0xf0);
const SUFFIX: Color32 = Color32::from_rgb(0xec, 0xbc, 0xbc);
const CORRUPTED: Color32 = Color32::from_rgb(0xe0, 0x2c, 0x2c);
const MIRRORED: Color32 = Color32::from_rgb(0xa9, 0xc0, 0xff);
const SANCTIFIED: Color32 = Color32::from_rgb(0xd9, 0xa8, 0xff);
const FOIL: Color32 = Color32::from_rgb(0xff, 0xe0, 0x90);

pub(super) const CARD: f32 = 516.0;
const RULE: f32 = 9.0;
const PITCH: f32 = 17.0;

pub(super) struct Line {
    tag: Option<(String, Color32)>,
    parts: Vec<(String, Color32)>,
}

impl Line {
    pub(super) fn plain(words: impl Into<String>, color: Color32) -> Self {
        Line {
            tag: None,
            parts: vec![(words.into(), color)],
        }
    }

    fn pair(name: &str, value: &str, color: Color32) -> Self {
        Line {
            tag: None,
            parts: vec![(format!("{name}: "), GREY), (value.to_string(), color)],
        }
    }

    fn tagged(self, rank: Option<String>) -> Self {
        let tag = rank.map(|rank| {
            let color = rank_color(&rank);
            (rank, color)
        });
        Line { tag, ..self }
    }
}

pub(super) fn rank_color(rank: &str) -> Color32 {
    if rank.starts_with('P') {
        PREFIX
    } else {
        SUFFIX
    }
}

#[derive(Default)]
pub(super) struct Facts {
    pub(super) names: Vec<String>,
    pub(super) color: Color32,
    pub(super) icon: Option<String>,
    pub(super) verified: bool,
    pub(super) sockets: usize,
    cells: Vec2,
    frame: Frame,
    sections: Vec<Vec<Line>>,
    foot: Vec<(String, String)>,
}

enum Row {
    Words(Arc<Galley>, Option<(String, Color32)>),
    Rule,
}

pub(super) struct Card {
    rows: Vec<(f32, Row)>,
    plate: f32,
    foot: Option<Arc<Galley>>,
    pub(super) size: egui::Vec2,
}

fn cat_color(cat: ModCat) -> Color32 {
    match cat {
        ModCat::Fractured => FRACTURED,
        ModCat::Crafted => CRAFTED,
        ModCat::Desecrated => DESECRATED,
        ModCat::Enchant => ENCHANT,
        ModCat::Rune => RUNE,
        ModCat::Implicit | ModCat::Explicit => affix(),
    }
}

pub(super) fn source_mark(source: ModSource) -> (&'static str, Color32) {
    match source {
        ModSource::Fractured => ("fractured", FRACTURED),
        ModSource::Crafted => ("crafted", CRAFTED),
        ModSource::Desecrated => ("desecrated", DESECRATED),
    }
}

fn frame_of(frame_type: u64) -> Frame {
    match frame_type {
        1 => Frame::Magic,
        2 => Frame::Rare,
        3 => Frame::Unique,
        4 => Frame::Gem,
        5 => Frame::Currency,
        _ => Frame::Normal,
    }
}

fn rarity_frame(rarity: &Rarity) -> Frame {
    match rarity {
        Rarity::Magic => Frame::Magic,
        Rarity::Rare => Frame::Rare,
        Rarity::Unique => Frame::Unique,
        Rarity::Gem => Frame::Gem,
        Rarity::Currency => Frame::Currency,
        Rarity::Normal | Rarity::Other(_) => Frame::Normal,
    }
}

pub(super) fn listing_states(item: &Value) -> Vec<(&'static str, Color32)> {
    let flag = |k: &str| item.get(k).and_then(Value::as_bool);
    let on = |k: &str| flag(k) == Some(true);
    [
        (flag("identified") == Some(false), "Unidentified", CORRUPTED),
        (on("corrupted"), "Corrupted", CORRUPTED),
        (on("duplicated") || on("mirrored"), "Mirrored", MIRRORED),
        (on("sanctified"), "Sanctified", SANCTIFIED),
        (item.get("foilVariation").is_some(), "Foil", FOIL),
    ]
    .into_iter()
    .filter(|(on, ..)| *on)
    .map(|(_, word, color)| (word, color))
    .collect()
}

fn property_lines(item: &Value) -> Vec<Line> {
    let list = item.get("properties").and_then(Value::as_array);
    let line = |p: &Value| {
        let name = clean_mod_markup(p.get("name")?.as_str()?);
        let values: Vec<(String, Color32)> = p
            .get("values")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| {
                let raised = v.get(1).and_then(Value::as_u64) == Some(1);
                let color = if raised { affix() } else { VALUE };
                Some((clean_mod_markup(v.get(0)?.as_str()?), color))
            })
            .collect();
        if values.is_empty() {
            return Some(Line::plain(name, GREY));
        }
        let mut parts = Vec::new();
        if name.contains("{0}") {
            let mut rest = name.as_str();
            for (i, value) in values.into_iter().enumerate() {
                let Some((before, after)) = rest.split_once(&format!("{{{i}}}")) else {
                    break;
                };
                parts.push((before.to_string(), GREY));
                parts.push(value);
                rest = after;
            }
            parts.push((rest.to_string(), GREY));
        } else {
            parts.push((format!("{name}: "), GREY));
            for (i, (value, color)) in values.into_iter().enumerate() {
                let gap = if i > 0 { ", " } else { "" };
                parts.push((format!("{gap}{value}"), color));
            }
        }
        Some(Line { tag: None, parts })
    };
    list.into_iter().flatten().filter_map(line).collect()
}

fn needs_line(needs: &[(String, String)]) -> Option<Line> {
    if needs.is_empty() {
        return None;
    }
    let mut parts = vec![("Requires ".to_string(), GREY)];
    for (i, (name, value)) in needs.iter().enumerate() {
        if i > 0 {
            parts.push((", ".to_string(), GREY));
        }
        if name == "Level" {
            parts.push(("Level ".to_string(), GREY));
            parts.push((value.clone(), VALUE));
        } else {
            parts.push((value.clone(), VALUE));
            parts.push((format!(" {name}"), GREY));
        }
    }
    Some(Line { tag: None, parts })
}

pub(super) fn listing_facts(item: &Value) -> Facts {
    let s = |k: &str| {
        let words = item.get(k).and_then(Value::as_str);
        words.filter(|t| !t.is_empty()).map(clean_mod_markup)
    };
    let mods = |keys: &[(&str, ModCat)]| -> Vec<Line> {
        let mut lines = Vec::new();
        for (key, cat) in keys {
            let list = item.get(key).and_then(Value::as_array);
            for entry in list.into_iter().flatten() {
                let Some(line) = mod_line_text(entry) else {
                    continue;
                };
                let color = cat_color(flagged_cat(entry).unwrap_or(*cat));
                let line = Line::plain(clean_mod_markup(&line), color);
                lines.push(line.tagged(mod_tier(entry)));
            }
        }
        lines
    };
    let mut basics = Vec::new();
    if let Some(level) = item.get("ilvl").and_then(Value::as_u64).filter(|l| *l > 0) {
        basics.push(Line::pair("Item Level", &level.to_string(), VALUE));
    }
    basics.extend(needs_line(&json_pairs(item, "requirements")));
    let grants = json_pairs(item, "grantedSkills")
        .iter()
        .map(|(name, skill)| Line::pair(name, skill, affix()))
        .collect();
    let states = listing_states(item).into_iter();
    let extended = |key: &str| item.get("extended")?.get(key)?.as_f64();
    let foot = [
        ("dps", "DPS"),
        ("pdps", "Physical DPS"),
        ("edps", "Elemental DPS"),
        ("ar", "Armour"),
        ("ev", "Evasion Rating"),
        ("es", "Energy Shield"),
    ]
    .into_iter()
    .filter_map(|(key, name)| Some((name.to_string(), format!("{:.0}", extended(key)?))))
    .collect();
    let frame_type = item.get("frameType").and_then(Value::as_u64).unwrap_or(0);
    let cells = |key: &str| item.get(key).and_then(Value::as_f64).unwrap_or(1.0) as f32;
    Facts {
        names: [s("name"), s("typeLine")].into_iter().flatten().collect(),
        color: frame_color(frame_type),
        frame: frame_of(frame_type),
        icon: s("icon"),
        verified: item.get("verified").and_then(Value::as_bool) == Some(true),
        sockets: item
            .get("sockets")
            .and_then(Value::as_array)
            .map_or(0, Vec::len),
        cells: vec2(cells("w"), cells("h")),
        sections: vec![
            property_lines(item),
            basics,
            grants,
            mods(&[("enchantMods", ModCat::Enchant), ("runeMods", ModCat::Rune)]),
            mods(&[("implicitMods", ModCat::Implicit)]),
            mods(&[
                ("fracturedMods", ModCat::Fractured),
                ("explicitMods", ModCat::Explicit),
                ("craftedMods", ModCat::Crafted),
                ("desecratedMods", ModCat::Desecrated),
            ]),
            states
                .map(|(word, color)| Line::plain(word, color))
                .collect(),
        ],
        foot,
    }
}

fn item_states(item: &Item) -> Vec<(String, Color32)> {
    let mut out = Vec::new();
    let twice = item.flags.iter().any(|f| f == "Twice Corrupted");
    let fractured = Some(ModSource::Fractured);
    for (on, word, color) in [
        (item.unidentified, "Unidentified", CORRUPTED),
        (item.corrupted && twice, "Twice Corrupted", CORRUPTED),
        (item.corrupted && !twice, "Corrupted", CORRUPTED),
        (item.mirrored, "Mirrored", MIRRORED),
        (
            item.fractured || item.modifiers.iter().any(|m| m.source == fractured),
            "Fractured Item",
            FRACTURED,
        ),
    ] {
        if on {
            out.push((word.to_string(), color));
        }
    }
    for flag in item.flags.iter().filter(|f| *f != "Twice Corrupted") {
        let color = match flag.as_str() {
            "Sanctified" => SANCTIFIED,
            f if f.starts_with("Foil") => FOIL,
            _ => HINT,
        };
        out.push((flag.clone(), color));
    }
    out
}

fn item_basics(item: &Item) -> Vec<Line> {
    let mut lines = Vec::new();
    if let Some(level) = item.item_level {
        lines.push(Line::pair("Item Level", &level.to_string(), VALUE));
    }
    let req = &item.requirements;
    let needs: Vec<(String, String)> = [
        ("Level", req.level),
        ("Str", req.strength),
        ("Dex", req.dexterity),
        ("Int", req.intelligence),
    ]
    .into_iter()
    .filter_map(|(name, value)| Some((name.to_string(), value?.to_string())))
    .collect();
    lines.extend(needs_line(&needs));
    lines
}

pub(super) fn item_facts(item: &Item) -> Facts {
    let names = [item.name.clone(), item.base_type.clone()];
    let mut names: Vec<String> = names.into_iter().flatten().collect();
    if names.is_empty() {
        names.push("Unknown item".to_string());
    }
    let mut properties = Vec::new();
    if !item.item_class.is_empty() {
        properties.push(Line::plain(item.item_class.clone(), GREY));
    }
    if let Some(q) = item.quality {
        properties.push(Line::pair("Quality", &format!("{q:+}%"), affix()));
    }
    for p in &item.properties {
        let plain = p.value.trim_end_matches("(augmented)").trim_end();
        let color = if plain == p.value { VALUE } else { affix() };
        properties.push(Line::pair(&p.name, plain, color));
    }
    let runes = item.rune_mods.iter().map(|r| {
        let words = r.trim_end_matches("(rune)").trim();
        Line::plain(words, RUNE)
    });
    let mut implicits = Vec::new();
    let mut explicits = Vec::new();
    for m in &item.modifiers {
        let color = m.source.map_or(affix(), |source| source_mark(source).1);
        for (i, line) in m.stats.iter().enumerate() {
            let rank = if i == 0 { mod_rank(m) } else { None };
            let line = Line::plain(plain_line(line), color).tagged(rank);
            if m.kind == ModKind::Implicit {
                implicits.push(line);
            } else {
                explicits.push(line);
            }
        }
    }
    let prose = item
        .description
        .iter()
        .map(|l| Line::plain(l.clone(), HINT));
    let states = item_states(item).into_iter();
    Facts {
        names,
        color: rarity_color(&item.rarity),
        frame: rarity_frame(&item.rarity),
        sections: vec![
            properties,
            item_basics(item),
            prose.collect(),
            runes.collect(),
            implicits,
            explicits,
            states
                .map(|(word, color)| Line::plain(word, color))
                .collect(),
        ],
        foot: potential_pairs(item)
            .into_iter()
            .filter(|(_, value)| value.split(' ').next() != Some("0"))
            .collect(),
        ..Facts::default()
    }
}

impl Facts {
    pub(super) fn with_note(mut self, note: String) -> Self {
        let tan = super::theme::TAN;
        self.sections.push(vec![Line::plain(note, tan)]);
        self
    }

    pub(super) fn card(&self, painter: &Painter, width: f32) -> Card {
        let plate = if self.names.len() > 1 { 49.0 } else { 34.0 };
        let mut y = plate + 5.0;
        let mut rows = Vec::new();
        for section in self.sections.iter().filter(|s| !s.is_empty()) {
            if !rows.is_empty() {
                rows.push((y, Row::Rule));
                y += RULE;
            }
            for line in section {
                let mut job = LayoutJob {
                    halign: Align::Center,
                    ..Default::default()
                };
                job.wrap.max_width = width - 76.0;
                for (words, color) in &line.parts {
                    let format = TextFormat {
                        line_height: Some(PITCH),
                        ..TextFormat::simple(caps(WORDS), *color)
                    };
                    job.append(words, 0.0, format);
                }
                let galley = painter.layout_job(job);
                let height = galley.size().y.round();
                rows.push((y, Row::Words(galley, line.tag.clone())));
                y += height;
            }
        }
        let foot = (!self.foot.is_empty()).then(|| {
            let mut parts = Vec::new();
            for (name, value) in &self.foot {
                let gap = if parts.is_empty() { "" } else { "   " };
                parts.push((format!("{gap}{name}: "), GREY));
                parts.push((value.clone(), super::theme::TEXT));
            }
            let parts: Vec<_> = parts
                .iter()
                .map(|(words, color)| (words.as_str(), caps(FINE), *color))
                .collect();
            y += 20.0;
            super::paint::runs(painter, &parts, width - 16.0)
        });
        Card {
            rows,
            plate,
            foot,
            size: vec2(width, (y + 6.0).round()),
        }
    }

    pub(super) fn paint(&self, painter: &Painter, min: Pos2, card: &Card) {
        let rect = Rect::from_min_size(min, card.size);
        let bed = mix(ground(), Color32::from_rgb(0x10, 0x08, 0x08), 0.4);
        painter.rect_filled(rect, 0.0, bed.gamma_multiply(0.86));
        let plate = rect.with_max_y(rect.top() + card.plate);
        nameplate(painter, plate, self.frame);
        let mid = rect.center().x;
        let bases: &[f32] = if self.names.len() > 1 {
            &[19.0, 40.0]
        } else {
            &[22.0]
        };
        for (name, base) in self.names.iter().zip(bases) {
            let room = rect.width() - 84.0;
            let words = fitted(painter, name, caps, 16.0, 11.0, self.color, room);
            put(painter, pos2(mid, rect.top() + base), Align::Center, words);
        }
        for (y, row) in &card.rows {
            let y = rect.top() + y;
            match row {
                Row::Rule => separator(painter, pos2(mid, y + RULE / 2.0), 66.0),
                Row::Words(galley, tag) => {
                    painter.galley(pos2(mid, y).round(), Arc::clone(galley), VALUE);
                    if let Some((words, color)) = tag {
                        let line = galley.rows.first().map_or(17.0, |r| r.rect().height());
                        let words = super::paint::galley(painter, words, caps(WORDS), *color, 40.0);
                        let at = pos2(rect.left() + 7.0, y + (line - words.size().y) / 2.0);
                        painter.galley(at.round(), words, *color);
                    }
                }
            }
        }
        if let Some(foot) = &card.foot {
            let at = pos2(rect.right() - 8.0, rect.bottom() - 9.0);
            put(painter, at, Align::Max, Arc::clone(foot));
        }
    }

    pub(super) fn picture(&self, ui: &Ui, rect: Rect) {
        let tag = self.verified.then_some("Verified");
        let below = if tag.is_some() { 26.0 } else { 0.0 };
        let below = below + if self.sockets > 0 { 24.0 } else { 0.0 };
        let cells = self.cells.max(Vec2::splat(1.0));
        let room = vec2(rect.width(), (rect.height() - below - 8.0).min(190.0));
        let cell = (room / cells).min_elem().min(100.0);
        let size = if self.icon.is_some() {
            cells * cell
        } else {
            Vec2::ZERO
        };
        let top = rect.center().y - f32::midpoint(size.y, below);
        let spot = Rect::from_min_size(pos2(rect.center().x - size.x / 2.0, top), size);
        if let Some(icon) = &self.icon {
            icons::centered(ui, icon, spot);
        }
        let mut y = spot.bottom() + 6.0;
        if let Some(tag) = tag {
            let plate = Rect::from_center_size(pos2(rect.center().x, y + 10.0), vec2(104.0, 20.0));
            let edge = Color32::from_rgb(0x33, 0x33, 0x35);
            bordered(ui.painter(), plate, Color32::from_rgb(3, 3, 3), edge);
            let grey = Color32::from_rgb(0xa6, 0xa6, 0xa8);
            let at = pos2(plate.center().x, plate.center().y + 4.0);
            text(ui.painter(), at, Align::Center, tag, heavy(11.5), grey);
            y = plate.bottom() + 6.0;
        }
        let step = 23.0;
        let first = rect.center().x - step * (self.sockets.saturating_sub(1)) as f32 / 2.0;
        for i in 0..self.sockets {
            let at = pos2(first + step * i as f32, y + 9.0);
            let rim = egui::Stroke::new(2.0_f32, Color32::from_rgb(0x8c, 0x74, 0x4a));
            ui.painter()
                .circle(at, 8.0, Color32::from_rgb(8, 8, 10), rim);
        }
    }
}

pub(super) fn float_card(ctx: &egui::Context, facts: &Facts, anchor: Rect, left: f32) {
    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("float-card")));
    let bounds = surface_rect(ctx).shrink(4.0);
    let card = facts.card(&painter, CARD.min(bounds.width()));
    let below = bounds.bottom() - anchor.bottom() - 6.0;
    let above = anchor.top() - bounds.top() - 6.0;
    let top = if card.size.y <= below || below >= above {
        (anchor.bottom() + 6.0).min(bounds.bottom() - card.size.y)
    } else {
        anchor.top() - 6.0 - card.size.y
    };
    let left = left.min(bounds.right() - card.size.x).max(bounds.left());
    let min = pos2(left, top.max(bounds.top())).round();
    let rect = Rect::from_min_size(min, card.size);
    let shade = Color32::from_black_alpha(130);
    painter.rect_filled(rect.expand(5.0), 4.0, shade);
    painter.rect_filled(rect, 0.0, ground());
    facts.paint(&painter, min, &card);
    let edge = egui::Stroke::new(1.0_f32, super::theme::line().to_opaque());
    painter.rect_stroke(rect.shrink(0.5), 0.0, edge, egui::StrokeKind::Middle);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &Line) -> String {
        line.parts.iter().map(|(words, _)| words.as_str()).collect()
    }

    fn all(facts: &Facts) -> Vec<String> {
        facts.sections.iter().flatten().map(words).collect()
    }

    fn painted(facts: &Facts) -> String {
        let ctx = egui::Context::default();
        (super::super::DESIGN.style)(&ctx);
        let mut texts = Vec::new();
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ctx| {
                let painter = ctx.layer_painter(LayerId::background());
                let card = facts.card(&painter, CARD);
                facts.paint(&painter, Pos2::ZERO, &card);
            });
            out.textures_delta.clear();
            texts = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                    _ => None,
                })
                .collect();
        }
        texts.join(" | ")
    }

    #[test]
    fn the_copied_item_paints_its_mods_with_their_tiers() {
        let text = "Item Class: Gloves\nRarity: Rare\nSoul Caress\nWar Wraps\n--------\n\
            Evasion Rating: 94 (augmented)\n--------\n\
            Requires: Level 65, 44 Dex, 44 Int\n--------\nItem Level: 82\n--------\n\
            { Prefix Modifier \"Virile\" (Tier: 2) }\n+109(100-119) to maximum Life\n\
            { Suffix Modifier \"of the Maelstrom\" (Tier: 3) }\n+33% to Lightning Resistance";
        let item = parser::parse_item(text).expect("parse");
        let shown = painted(&item_facts(&item));
        for want in [
            "Soul Caress",
            "War Wraps",
            "Evasion Rating: 94",
            "Requires Level 65, 44 Dex, 44 Int",
            "P2",
            "+109 to maximum Life",
            "S3",
            "+33% to Lightning Resistance",
        ] {
            assert!(shown.contains(want), "{want} is missing from: {shown}");
        }
    }

    #[test]
    fn a_listing_reads_like_the_site_shows_it() {
        let json = serde_json::json!({
            "name": "",
            "typeLine": "Corsair Coat",
            "frameType": 2,
            "ilvl": 81,
            "corrupted": true,
            "verified": true,
            "properties": [
                {"name": "Body Armour", "values": []},
                {"name": "[Evasion|Evasion Rating]", "values": [["1099", 1]]},
                {"name": "Lasts {0} Seconds", "values": [["4", 0]], "displayMode": 3}
            ],
            "requirements": [
                {"name": "Level", "values": [["80", 0]]},
                {"name": "[Dexterity|Dex]", "values": [["121", 0]]}
            ],
            "sockets": [{"group": 0}, {"group": 1}],
            "implicitMods": [{"description": "5% increased Movement Speed"}],
            "explicitMods": [
                {"description": "+101 to [Accuracy|Accuracy] Rating", "mods": [{"tier": "P5"}]},
                "+132 to maximum Life"
            ],
            "desecratedMods": [{"description": "+32 to [Dexterity|Dexterity]"}],
            "extended": {"ev": 1234.6}
        });
        let facts = listing_facts(&json);
        assert_eq!(facts.names, ["Corsair Coat"]);
        assert_eq!((facts.sockets, facts.verified), (2, true));
        assert_eq!(facts.foot, [("Evasion Rating".into(), "1235".into())]);
        assert_eq!(
            all(&facts),
            [
                "Body Armour",
                "Evasion Rating: 1099",
                "Lasts 4 Seconds",
                "Item Level: 81",
                "Requires Level 80, 121 Dex",
                "5% increased Movement Speed",
                "+101 to Accuracy Rating",
                "+132 to maximum Life",
                "+32 to Dexterity",
                "Corrupted",
            ]
        );
        let tags: Vec<_> = facts
            .sections
            .iter()
            .flatten()
            .filter_map(|l| l.tag.as_ref())
            .collect();
        assert_eq!(tags, [&("P5".to_string(), PREFIX)]);
    }

    #[test]
    fn flagged_mods_take_their_own_colours() {
        let json = serde_json::json!({
            "explicitMods": [
                {"description": "a", "flags": {"fractured": true, "forgemarked": true}},
                {"description": "b", "flags": {"desecrated": true}},
                {"description": "c", "flags": {"crafted": true}},
                {"description": "d", "flags": {"forgemarked": true}},
                {"description": "e"}
            ]
        });
        let facts = listing_facts(&json);
        let colors: Vec<_> = facts
            .sections
            .iter()
            .flatten()
            .map(|l| l.parts[0].1)
            .collect();
        assert_eq!(colors, [FRACTURED, DESECRATED, CRAFTED, affix(), affix()]);
    }
}
