//! Colours shared across the views: user-themeable accents ([`Theme`], read via
//! a per-frame thread-local) and fixed in-game colours ([`rarity_color`], [`frame_color`]).

use std::cell::Cell;

use egui::Color32;

use crate::config::ThemeConfig;
use crate::looks::common::colors::{parse_hex, with_opacity};

/// Resolved, render-ready accent palette with opacity baked into the fill/border alpha.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Theme {
    pub accent_gold: Color32,
    pub affix_blue: Color32,
    pub online_dot: Color32,
    pub header_bg: Color32,
    pub overlay_fill: Color32,
    pub overlay_stroke: Color32,
    pub on_accent: Color32,
    pub ground: Color32,
    pub bar: Color32,
    pub well: Color32,
    pub ground_ink: Color32,
    pub ground_dim: Color32,
    pub ground_faint: Color32,
    pub tip: Color32,
    pub on_tip: Color32,
    pub ink: Color32,
    pub dim: Color32,
    pub faint: Color32,
    pub picked: Color32,
    pub on_picked: Color32,
}

pub(super) const WARN: Color32 = Color32::from_rgb(0xff, 0xb3, 0x47);
pub(super) const BAD: Color32 = Color32::from_rgb(0xff, 0x7a, 0x70);
pub(super) const GOOD: Color32 = Color32::from_rgb(0x7f, 0xd9, 0x6b);

const LIGHT_INK: Color32 = Color32::from_rgb(0xf4, 0xf2, 0xec);
const DARK_INK: Color32 = Color32::from_rgb(0x14, 0x13, 0x10);

fn luminance(c: Color32) -> f32 {
    let c = egui::Rgba::from(c.to_opaque());
    0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b()
}

pub(super) fn readable(color: Color32, ground: Color32) -> Color32 {
    if luminance(ground) > 0.2 {
        mix(color, DARK_INK, 0.5)
    } else {
        color
    }
}

fn ink_on(ground: Color32) -> Color32 {
    if luminance(ground) > 0.2 {
        DARK_INK
    } else {
        LIGHT_INK
    }
}

pub(super) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let ch = |a: u8, b: u8| egui::lerp(f32::from(a)..=f32::from(b), t).round() as u8;
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

impl Theme {
    fn resolve(
        [accent_gold, affix_blue, online_dot, header_bg, fill, stroke]: [Color32; 6],
        opacity: f32,
    ) -> Self {
        let ink = ink_on(fill);
        let ground_ink = ink_on(header_bg);
        let tip = mix(header_bg, Color32::BLACK, 0.45);
        Theme {
            accent_gold,
            affix_blue,
            online_dot,
            header_bg,
            overlay_fill: with_opacity(fill, opacity),
            overlay_stroke: with_opacity(stroke, opacity),
            on_accent: ink_on(accent_gold),
            ground: with_opacity(header_bg, opacity),
            bar: with_opacity(mix(header_bg, fill, 0.45), opacity),
            well: mix(header_bg, fill, 0.12),
            ground_ink,
            ground_dim: mix(ground_ink, header_bg, 0.32),
            ground_faint: mix(ground_ink, header_bg, 0.55),
            tip,
            on_tip: ink_on(tip),
            ink,
            dim: mix(ink, fill, 0.32),
            faint: mix(ink, fill, 0.55),
            picked: mix(ink, fill, 0.12),
            on_picked: ink_on(ink),
        }
    }

    /// Resolve a config block into render-ready colours, falling back per-field on bad hex.
    pub(crate) fn from_config(cfg: &ThemeConfig) -> Self {
        let d = DEFAULT_COLORS;
        let pick = |hex: &str, i: usize| parse_hex(hex).unwrap_or(d[i]);
        Theme::resolve(
            [
                pick(&cfg.accent_gold, 0),
                pick(&cfg.affix_blue, 1),
                pick(&cfg.online_dot, 2),
                pick(&cfg.header_bg, 3),
                pick(&cfg.overlay_fill, 4),
                pick(&cfg.overlay_stroke, 5),
            ],
            cfg.opacity.clamp(0.0, 1.0),
        )
    }
}

impl Theme {
    pub(super) fn key(&self, lit: bool) -> Color32 {
        mix(
            self.overlay_fill.to_opaque(),
            self.ink,
            if lit { 0.24 } else { 0.1 },
        )
    }
}

// Matches `ThemeConfig::default`, in field order.
const DEFAULT_COLORS: [Color32; 6] = [
    Color32::from_rgb(0xe6, 0xc2, 0x5a),
    Color32::from_rgb(0x8a, 0x8a, 0xf0),
    Color32::from_rgb(0x4c, 0xd1, 0x37),
    Color32::from_rgb(0x17, 0x17, 0x1c),
    Color32::from_rgb(0x2c, 0x2e, 0x36),
    Color32::from_rgb(0x50, 0x52, 0x5e),
];

impl Default for Theme {
    fn default() -> Self {
        Theme::resolve(DEFAULT_COLORS, 1.0)
    }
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
        assert_eq!(theme.accent_gold, Theme::default().accent_gold);
        assert_eq!(theme.overlay_fill.a(), 0xff);
    }
}
