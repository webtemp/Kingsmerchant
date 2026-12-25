//! Colours shared across the views: user-themeable accents ([`Theme`], read via
//! a per-frame thread-local) and fixed in-game colours ([`rarity_color`], [`frame_color`]).

use std::cell::Cell;

use egui::Color32;

use crate::config::ThemeConfig;
use crate::looks::common::colors::{parse_hex, with_opacity};

use super::kit::{luma, mix};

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

impl Theme {
    /// Resolve a config block into render-ready colours, falling back per-field on bad hex.
    pub(crate) fn from_config(cfg: &ThemeConfig) -> Self {
        let d = Theme::default();
        let old = ThemeConfig::default();
        let opacity = cfg.opacity.clamp(0.0, 1.0);
        let pick = |set: &str, untouched: &str, own: Color32| {
            if set.eq_ignore_ascii_case(untouched) {
                own
            } else {
                parse_hex(set).unwrap_or(own)
            }
        };
        let fill = pick(&cfg.overlay_fill, &old.overlay_fill, d.overlay_fill);
        let frame = pick(&cfg.overlay_stroke, &old.overlay_stroke, d.overlay_stroke);
        Theme {
            accent_gold: pick(&cfg.accent_gold, &old.accent_gold, d.accent_gold),
            affix_blue: pick(&cfg.affix_blue, &old.affix_blue, d.affix_blue),
            online_dot: pick(&cfg.online_dot, &old.online_dot, d.online_dot),
            header_bg: pick(&cfg.header_bg, &old.header_bg, d.header_bg),
            overlay_fill: with_opacity(fill, opacity),
            overlay_stroke: with_opacity(frame, opacity),
        }
    }
}

impl Default for Theme {
    // Shown wherever the config still holds the original [`ThemeConfig::default`] value.
    fn default() -> Self {
        Theme {
            accent_gold: Color32::from_rgb(0xff, 0x7d, 0x3b),
            affix_blue: Color32::from_rgb(0x8a, 0x8a, 0xf0),
            online_dot: Color32::from_rgb(0x6f, 0xd3, 0x6a),
            header_bg: Color32::from_rgb(0x0e, 0x11, 0x12),
            overlay_fill: Color32::from_rgb(0x16, 0x1a, 0x1b),
            overlay_stroke: Color32::from_rgb(0x3c, 0x7f, 0x78),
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

pub(super) fn affix_blue() -> Color32 {
    ACTIVE.with(|t| t.get().affix_blue)
}

pub(super) const WARN: Color32 = Color32::from_rgb(0xff, 0xc4, 0x4d);
pub(super) const BAD: Color32 = Color32::from_rgb(0xff, 0x7b, 0x6e);

#[derive(Clone, Copy)]
pub(super) struct Ink {
    pub face: Color32,
    pub dial: Color32,
    pub enamel: Color32,
    pub mark: Color32,
    pub dim: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub guess: Color32,
    pub online: Color32,
}

pub(super) fn ink() -> Ink {
    let t = ACTIVE.with(Cell::get);
    let face = opaque(t.overlay_fill);
    // The dial and the panel share their markings, so they have to be dark or light together.
    let dial = if (luma(t.header_bg) > 0.5) == (luma(face) > 0.5) {
        t.header_bg
    } else {
        face
    };
    let mark = if luma(face) > 0.5 {
        Color32::from_rgb(0x1b, 0x1d, 0x1e)
    } else {
        Color32::from_rgb(0xf4, 0xed, 0xdc)
    };
    Ink {
        face,
        dial,
        enamel: opaque(t.overlay_stroke),
        mark,
        dim: mix(face, mark, 0.64),
        faint: mix(face, mark, 0.24),
        accent: t.accent_gold,
        guess: Color32::from_rgb(0xf2, 0xd1, 0x5c),
        online: t.online_dot,
    }
}

pub(super) fn opaque(c: Color32) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    Color32::from_rgb(r, g, b)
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

    #[test]
    fn original_defaults_count_as_untouched_field_by_field() {
        let cfg = ThemeConfig {
            accent_gold: "#112233".to_string(),
            overlay_fill: "#2C2E36".to_string(),
            ..ThemeConfig::default()
        };
        let (theme, own) = (Theme::from_config(&cfg), Theme::default());
        assert_eq!(theme.accent_gold, Color32::from_rgb(0x11, 0x22, 0x33));
        assert_eq!(theme.overlay_fill, own.overlay_fill);
        assert_eq!(theme.overlay_stroke, own.overlay_stroke);
    }
}
