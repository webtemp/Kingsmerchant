//! Colours shared across the views: the user-themeable palette ([`Theme`], read via
//! a per-frame thread-local) and fixed in-game colours ([`rarity_color`], [`frame_color`]).

use std::cell::Cell;

use egui::Color32;

use crate::config::ThemeConfig;
use crate::looks::common::colors::{parse_hex, with_opacity};

/// Resolved, render-ready palette with opacity baked into the blade fill and rim.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Theme {
    pub accent_gold: Color32,
    pub affix_blue: Color32,
    pub online_dot: Color32,
    pub header_bg: Color32,
    pub overlay_fill: Color32,
    pub overlay_stroke: Color32,
}

const ACCENT: Color32 = Color32::from_rgb(0xdc, 0xf2, 0xe6);
const AFFIX: Color32 = Color32::from_rgb(0x9a, 0x9a, 0xf5);
const ONLINE: Color32 = Color32::from_rgb(0x4c, 0xd1, 0x37);
const RAISED: Color32 = Color32::from_rgb(0x22, 0x2c, 0x38);
const INK: Color32 = Color32::from_rgb(0x10, 0x15, 0x1c);
const RIM: Color32 = Color32::from_rgb(0x36, 0x42, 0x50);

fn pick(chosen: &str, untouched: &str, ours: Color32) -> Color32 {
    if chosen.trim().eq_ignore_ascii_case(untouched) {
        return ours;
    }
    parse_hex(chosen).unwrap_or(ours)
}

impl Theme {
    // Configs saved by older versions hold the old defaults; those count as not customised.
    pub(crate) fn from_config(cfg: &ThemeConfig) -> Self {
        let old = ThemeConfig::default();
        let opacity = cfg.opacity.clamp(0.0, 1.0);
        Theme {
            accent_gold: pick(&cfg.accent_gold, &old.accent_gold, ACCENT),
            affix_blue: pick(&cfg.affix_blue, &old.affix_blue, AFFIX),
            online_dot: pick(&cfg.online_dot, &old.online_dot, ONLINE),
            header_bg: pick(&cfg.header_bg, &old.header_bg, RAISED),
            overlay_fill: with_opacity(pick(&cfg.overlay_fill, &old.overlay_fill, INK), opacity),
            overlay_stroke: with_opacity(
                pick(&cfg.overlay_stroke, &old.overlay_stroke, RIM),
                opacity,
            ),
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Theme::from_config(&ThemeConfig::default())
    }
}

thread_local! {
    /// The palette the colour helpers read until a surface calls [`set_active`].
    static ACTIVE: Cell<Theme> = Cell::new(Theme::default());
    static LIT: Cell<f32> = const { Cell::new(1.0) };
}

/// Install the active palette for the current frame, before any colour helper is read.
pub(crate) fn set_active(theme: Theme) {
    ACTIVE.with(|t| t.set(theme));
}

pub(super) fn set_lit(lit: f32) {
    LIT.with(|l| l.set(lit));
}

pub(super) fn lit() -> f32 {
    LIT.with(Cell::get)
}

fn active() -> Theme {
    ACTIVE.with(Cell::get)
}

pub(super) const WARN: Color32 = Color32::from_rgb(0xff, 0xc8, 0x4b);
pub(super) const BAD: Color32 = Color32::from_rgb(0xff, 0x7a, 0x70);
pub(super) const DIVINE: Color32 = Color32::from_rgb(0xa9, 0xbc, 0xff);
pub(super) const CHAOS: Color32 = Color32::from_rgb(0xf0, 0xa8, 0x6c);

const LIGHT_TEXT: Color32 = Color32::from_rgb(0xec, 0xf1, 0xf4);
const DARK_TEXT: Color32 = Color32::from_rgb(0x0e, 0x13, 0x19);

fn luminance(c: Color32) -> f32 {
    let [r, g, b, _] = egui::Rgba::from(c.to_opaque()).to_array();
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

pub(super) fn on(background: Color32) -> Color32 {
    if luminance(background) > 0.2 {
        DARK_TEXT
    } else {
        LIGHT_TEXT
    }
}

pub(super) fn accent() -> Color32 {
    active().accent_gold
}

pub(super) fn affix() -> Color32 {
    active().affix_blue
}

pub(super) fn online() -> Color32 {
    active().online_dot
}

pub(super) fn raised() -> Color32 {
    active().header_bg
}

pub(super) fn ink() -> Color32 {
    active().overlay_fill
}

pub(super) fn rim() -> Color32 {
    active().overlay_stroke
}

pub(super) fn text() -> Color32 {
    let ink = active().overlay_fill;
    let [r, g, b, _] = ink.to_srgba_unmultiplied();
    on(Color32::from_rgb(r, g, b))
}

pub(super) fn dim() -> Color32 {
    text().gamma_multiply(0.68)
}

pub(super) fn faint() -> Color32 {
    text().gamma_multiply(0.45)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_config_bakes_opacity_into_fill_alpha() {
        let cfg = ThemeConfig {
            opacity: 0.5,
            ..ThemeConfig::default()
        };
        let theme = Theme::from_config(&cfg);
        assert_eq!(theme.accent_gold.a(), 0xff);
        assert_eq!(theme.overlay_fill.a(), 128);
        assert_eq!(theme.overlay_stroke.a(), 128);
    }

    #[test]
    fn from_config_falls_back_on_bad_hex_and_clamps_opacity() {
        let cfg = ThemeConfig {
            accent_gold: "not-a-colour".to_string(),
            opacity: 5.0,
            ..ThemeConfig::default()
        };
        let theme = Theme::from_config(&cfg);
        assert_eq!(theme.accent_gold, ACCENT);
        assert_eq!(theme.overlay_fill.a(), 0xff);
    }

    #[test]
    fn the_old_defaults_mean_our_palette_and_edits_still_win() {
        let mut cfg = ThemeConfig {
            accent_gold: "#E6C25A".to_string(),
            ..ThemeConfig::default()
        };
        let theme = Theme::from_config(&cfg);
        assert_eq!((theme.accent_gold, theme.overlay_fill), (ACCENT, INK));
        cfg.accent_gold = "#ff8c42".to_string();
        cfg.overlay_fill = "#241a1c".to_string();
        let theme = Theme::from_config(&cfg);
        assert_eq!(theme.accent_gold, Color32::from_rgb(0xff, 0x8c, 0x42));
        assert_eq!(theme.overlay_fill, Color32::from_rgb(0x24, 0x1a, 0x1c));
        assert_eq!(theme.affix_blue, AFFIX);
    }

    #[test]
    fn text_flips_to_dark_on_light_fills() {
        assert_eq!(on(ACCENT), DARK_TEXT);
        assert_eq!(on(Color32::from_rgb(0xff, 0x8c, 0x42)), DARK_TEXT);
        assert_eq!(on(INK), LIGHT_TEXT);
    }
}
