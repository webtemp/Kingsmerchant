//! Colours shared across the views: user-themeable accents ([`Theme`], read via
//! a per-frame thread-local) and fixed in-game colours ([`rarity_color`], [`frame_color`]).

use std::cell::Cell;

use egui::Color32;

use crate::config::ThemeConfig;
use crate::looks::common::colors::{parse_hex, with_opacity};

/// Resolved, render-ready accent palette with opacity baked into the fill/border alpha.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Theme {
    pub accent_gold: Color32,
    pub affix_blue: Color32,
    pub online_dot: Color32,
    pub header_bg: Color32,
    pub overlay_fill: Color32,
    pub overlay_stroke: Color32,
}

// The stock config colours mean "not customised", so they show this palette instead.
const STOCK: [(&str, Color32); 6] = [
    ("#e6c25a", Color32::from_rgb(0xe3, 0xc9, 0x7c)),
    ("#8a8af0", Color32::from_rgb(0x8c, 0x8c, 0xff)),
    ("#4cd137", Color32::from_rgb(0x86, 0xc2, 0x55)),
    ("#17171c", Color32::from_rgb(0x08, 0x08, 0x09)),
    ("#2c2e36", Color32::from_rgb(0x07, 0x09, 0x0a)),
    ("#50525e", Color32::from_rgb(0x4c, 0x45, 0x37)),
];

// The other presets' backgrounds, as dark as this window needs them.
const PRESET_SHADES: [(&str, Color32); 6] = [
    ("#1b1f27", Color32::from_rgb(0x0a, 0x0c, 0x10)),
    ("#232831", Color32::from_rgb(0x0d, 0x11, 0x16)),
    ("#1a1315", Color32::from_rgb(0x0b, 0x07, 0x07)),
    ("#241a1c", Color32::from_rgb(0x10, 0x09, 0x09)),
    ("#15121f", Color32::from_rgb(0x09, 0x07, 0x0f)),
    ("#1d192b", Color32::from_rgb(0x0c, 0x0a, 0x14)),
];

pub(super) fn effective(hex: &str) -> Option<Color32> {
    let color = parse_hex(hex)?;
    let stock = STOCK
        .iter()
        .chain(&PRESET_SHADES)
        .find(|(old, _)| parse_hex(old) == Some(color));
    Some(stock.map_or(color, |(_, shown)| *shown))
}

impl Theme {
    /// Resolve a config block into render-ready colours, falling back per-field on bad hex.
    pub(crate) fn from_config(cfg: &ThemeConfig) -> Self {
        let d = Theme::default();
        let opacity = cfg.opacity.clamp(0.0, 1.0);
        Theme {
            accent_gold: effective(&cfg.accent_gold).unwrap_or(d.accent_gold),
            affix_blue: effective(&cfg.affix_blue).unwrap_or(d.affix_blue),
            online_dot: effective(&cfg.online_dot).unwrap_or(d.online_dot),
            header_bg: effective(&cfg.header_bg).unwrap_or(d.header_bg),
            overlay_fill: with_opacity(
                effective(&cfg.overlay_fill).unwrap_or(d.overlay_fill),
                opacity,
            ),
            overlay_stroke: with_opacity(
                effective(&cfg.overlay_stroke).unwrap_or(d.overlay_stroke),
                opacity,
            ),
        }
    }

    pub(super) fn gain(&self) -> [f32; 3] {
        let stock = STOCK[0].1;
        let of = |have: u8, base: u8| f32::from(have) / f32::from(base);
        [
            of(self.accent_gold.r(), stock.r()),
            of(self.accent_gold.g(), stock.g()),
            of(self.accent_gold.b(), stock.b()),
        ]
    }
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            accent_gold: STOCK[0].1,
            affix_blue: STOCK[1].1,
            online_dot: STOCK[2].1,
            header_bg: STOCK[3].1,
            overlay_fill: STOCK[4].1,
            overlay_stroke: STOCK[5].1,
        }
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

pub(super) fn accent_gold() -> Color32 {
    ACTIVE.with(|t| t.get().accent_gold)
}

pub(super) fn affix_blue() -> Color32 {
    ACTIVE.with(|t| t.get().affix_blue)
}

pub(super) fn online_dot() -> Color32 {
    ACTIVE.with(|t| t.get().online_dot)
}

pub(super) fn header_bg() -> Color32 {
    ACTIVE.with(|t| t.get().header_bg)
}

pub(super) fn overlay_fill() -> Color32 {
    ACTIVE.with(|t| t.get().overlay_fill)
}

pub(super) fn overlay_stroke() -> Color32 {
    ACTIVE.with(|t| t.get().overlay_stroke)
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
    fn stock_colours_show_the_built_in_palette_and_custom_ones_pass_through() {
        let stock = Theme::from_config(&ThemeConfig::default());
        assert_eq!(stock.accent_gold, Theme::default().accent_gold);
        assert_eq!(stock.affix_blue, Theme::default().affix_blue);
        assert_eq!(stock.header_bg, Theme::default().header_bg);
        assert_eq!(effective("#E6C25A"), Some(Theme::default().accent_gold));
        assert_eq!(effective("#e6c25b"), parse_hex("#e6c25b"));
        assert_eq!(effective("#c9a6ff"), parse_hex("#c9a6ff"));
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
