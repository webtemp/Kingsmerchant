//! Colours shared across the views: the user-themeable palette ([`Theme`], read via
//! a per-frame thread-local) and fixed in-game colours ([`rarity_color`], [`frame_color`]).

use std::cell::Cell;

use egui::Color32;

use crate::config::ThemeConfig;
use crate::looks::common::colors::{parse_hex, with_opacity};

const INK: Color32 = Color32::from_rgb(0x1a, 0x1d, 0x1c);
const CHALK: Color32 = Color32::from_rgb(0xf1, 0xf3, 0xec);

// Accent, mod text, online dot, card, popup, border.
const LEDGER: [Color32; 6] = [
    Color32::from_rgb(0x4b, 0x1f, 0xa4),
    Color32::from_rgb(0x30, 0x34, 0x9c),
    Color32::from_rgb(0x1c, 0x8a, 0x3a),
    Color32::from_rgb(0xf8, 0xfa, 0xf4),
    Color32::from_rgb(0xca, 0xde, 0xcd),
    Color32::from_rgb(0x15, 0x52, 0x45),
];

const COPIES: [Color32; 3] = [
    Color32::from_rgb(0xf0, 0xcb, 0xc9),
    Color32::from_rgb(0xee, 0xdf, 0xa0),
    Color32::from_rgb(0xc3, 0xd6, 0xe8),
];

/// Resolved, render-ready palette with opacity baked into the paper's alpha.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Theme {
    pub price: Color32,
    pub mods: Color32,
    pub online: Color32,
    pub field: Color32,
    pub form: Color32,
    pub bar: Color32,
    pub sheets: [Color32; 4],
    pub ink: Color32,
    pub soft: Color32,
    pub field_ink: Color32,
    pub field_soft: Color32,
    pub pen: Color32,
    pub red: Color32,
    pub light: bool,
}

impl Theme {
    /// Resolve a config block into render-ready colours, falling back per-field on bad hex.
    pub(crate) fn from_config(cfg: &ThemeConfig) -> Self {
        let [price, mods, online, field, paper, edge] = shown_colors(cfg);
        let ledger = paper == LEDGER[4];
        let ink = ink_on(paper);
        let field_ink = ink_on(field);
        let copy = |c: Color32| if ledger { c } else { mix(paper, c, 0.16) };
        let opacity = cfg.opacity.clamp(0.0, 1.0);
        let sheets = [paper, copy(COPIES[0]), copy(COPIES[1]), copy(COPIES[2])];
        let on_every = |c, ratio| sheets.iter().fold(c, |c, s| legible(c, *s, ratio));
        let form = on_every(edge, 5.0);
        Theme {
            price: legible(price, field, 4.0),
            mods: on_every(mods, 4.5),
            online,
            field,
            form,
            bar: edge,
            sheets: sheets.map(|c| with_opacity(c, opacity)),
            ink,
            soft: mix(ink, paper, 0.3),
            field_ink,
            field_soft: mix(field_ink, field, 0.36),
            pen: legible(Color32::from_rgb(0x1f, 0x4f, 0xd8), field, 4.5),
            red: legible(Color32::from_rgb(0xb0, 0x24, 0x1c), paper, 4.0),
            light: luminance(paper) > 0.2,
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Theme::from_config(&ThemeConfig::default())
    }
}

// The original default colours count as "not customised".
pub(super) fn shown_colors(cfg: &ThemeConfig) -> [Color32; 6] {
    let plain = ThemeConfig::default();
    let pick = |set: &str, default: &str, own: Color32| {
        parse_hex(set)
            .filter(|c| Some(*c) != parse_hex(default))
            .unwrap_or(own)
    };
    [
        pick(&cfg.accent_gold, &plain.accent_gold, LEDGER[0]),
        pick(&cfg.affix_blue, &plain.affix_blue, LEDGER[1]),
        pick(&cfg.online_dot, &plain.online_dot, LEDGER[2]),
        pick(&cfg.header_bg, &plain.header_bg, LEDGER[3]),
        pick(&cfg.overlay_fill, &plain.overlay_fill, LEDGER[4]),
        pick(&cfg.overlay_stroke, &plain.overlay_stroke, LEDGER[5]),
    ]
}

fn luminance(c: Color32) -> f32 {
    let c = egui::Rgba::from(c.to_opaque());
    0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b()
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub(super) fn ink_on(ground: Color32) -> Color32 {
    if contrast(INK, ground) >= contrast(CHALK, ground) {
        INK
    } else {
        CHALK
    }
}

pub(super) fn legible(color: Color32, ground: Color32, ratio: f32) -> Color32 {
    let ink = ink_on(ground);
    (0..=10_u8)
        .map(|step| mix(color, ink, f32::from(step) / 10.0))
        .find(|c| contrast(*c, ground) >= ratio)
        .unwrap_or(ink)
}

pub(super) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let (a, b) = (a.to_opaque(), b.to_opaque());
    let ch = |a: u8, b: u8| egui::lerp(f32::from(a)..=f32::from(b), t).round() as u8;
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

thread_local! {
    /// The palette the accent helpers read until a surface calls [`set_active`].
    static ACTIVE: Cell<Theme> = Cell::new(Theme::default());
}

/// Install the active palette for the current frame, before any accent helper is read.
pub(crate) fn set_active(theme: Theme) {
    ACTIVE.with(|t| t.set(theme));
}

pub(super) fn active() -> Theme {
    ACTIVE.with(Cell::get)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looks::common::colors::presets;

    #[test]
    fn from_config_bakes_opacity_into_fill_alpha() {
        let cfg = ThemeConfig {
            opacity: 0.5,
            ..ThemeConfig::default()
        };
        let theme = Theme::from_config(&cfg);
        assert_eq!(theme.price.a(), 0xff);
        assert!(theme.sheets.iter().all(|s| s.a() == 128));
    }

    #[test]
    fn from_config_falls_back_on_bad_hex_and_clamps_opacity() {
        let cfg = ThemeConfig {
            accent_gold: "not-a-colour".to_string(),
            opacity: 5.0,
            ..ThemeConfig::default()
        };
        let theme = Theme::from_config(&cfg);
        assert_eq!(theme.price, Theme::default().price);
        assert_eq!(theme.sheets[0].a(), 0xff);
    }

    #[test]
    fn original_defaults_mean_the_ledger_palette_and_edits_still_win() {
        let saved = r##"{"accent_gold":"#e6c25a","overlay_fill":"#2c2e36","opacity":0.95}"##;
        let cfg: ThemeConfig = serde_json::from_str(saved).unwrap();
        assert_eq!(shown_colors(&cfg), LEDGER);
        let cfg = ThemeConfig {
            accent_gold: "#123456".to_string(),
            ..cfg
        };
        let shown = shown_colors(&cfg);
        assert_eq!(shown[0], Color32::from_rgb(0x12, 0x34, 0x56));
        assert_eq!(shown[1..], LEDGER[1..]);
    }

    #[test]
    fn every_preset_stays_readable() {
        for preset in presets("Default") {
            let t = Theme::from_config(&preset.theme);
            for sheet in t.sheets {
                assert!(contrast(t.ink, sheet) >= 7.0, "{} ink", preset.name);
                assert!(contrast(t.soft, sheet) >= 4.5, "{} soft", preset.name);
                assert!(contrast(t.mods, sheet) >= 4.0, "{} mods", preset.name);
                assert!(contrast(t.form, sheet) >= 4.5, "{} form", preset.name);
            }
            assert!(contrast(t.price, t.field) >= 4.0, "{} price", preset.name);
        }
    }
}
