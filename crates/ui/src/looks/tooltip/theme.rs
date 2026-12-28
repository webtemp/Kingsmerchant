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

impl Theme {
    /// Resolve a config block into render-ready colours, falling back per-field on bad hex.
    pub(crate) fn from_config(cfg: &ThemeConfig) -> Self {
        let d = Theme::default();
        let opacity = cfg.opacity.clamp(0.0, 1.0);
        Theme {
            accent_gold: shown(&cfg.accent_gold).unwrap_or(d.accent_gold),
            affix_blue: shown(&cfg.affix_blue).unwrap_or(d.affix_blue),
            online_dot: shown(&cfg.online_dot).unwrap_or(d.online_dot),
            header_bg: shown(&cfg.header_bg).unwrap_or(d.header_bg),
            overlay_fill: with_opacity(shown(&cfg.overlay_fill).unwrap_or(d.overlay_fill), opacity),
            overlay_stroke: with_opacity(
                shown(&cfg.overlay_stroke).unwrap_or(d.overlay_stroke),
                opacity,
            ),
        }
    }
}

impl Default for Theme {
    /// The built-in palette (matches [`ThemeConfig::default`], fully opaque).
    fn default() -> Self {
        Theme {
            accent_gold: Color32::from_rgb(0xe9, 0xc4, 0x6a),
            affix_blue: Color32::from_rgb(0x8f, 0x8f, 0xf5),
            online_dot: Color32::from_rgb(0x7d, 0xc0, 0x5a),
            header_bg: Color32::from_rgb(0x1f, 0x19, 0x12),
            overlay_fill: Color32::from_rgb(0x12, 0x0f, 0x0c),
            overlay_stroke: Color32::from_rgb(0x8a, 0x6d, 0x42),
        }
    }
}

// Old defaults are stored in every existing config.json; untouched ones follow the new look.
const RETIRED: &[(&str, &str)] = &[
    ("#e6c25a", "#e9c46a"),
    ("#8a8af0", "#8f8ff5"),
    ("#4cd137", "#7dc05a"),
    ("#17171c", "#1f1912"),
    ("#2c2e36", "#120f0c"),
    ("#50525e", "#8a6d42"),
];

pub(crate) fn shown(hex: &str) -> Option<Color32> {
    let current = RETIRED
        .iter()
        .find(|(old, _)| old.eq_ignore_ascii_case(hex))
        .map_or(hex, |(_, new)| *new);
    parse_hex(current)
}

thread_local! {
    /// The palette the accent helpers read until a surface calls [`set_active`].
    static ACTIVE: Cell<Theme> = Cell::new(Theme::default());
}

/// Install the active palette for the current frame, before any accent helper is read.
pub(crate) fn set_active(theme: Theme) {
    ACTIVE.with(|t| t.set(theme));
}

pub(super) fn accent_gold() -> Color32 {
    ACTIVE.with(|t| t.get().accent_gold)
}

pub(super) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let lerp = |x: u8, y: u8| {
        (f32::from(x) + (f32::from(y) - f32::from(x)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()))
}

pub(super) fn ground() -> Color32 {
    ACTIVE.with(|t| t.get().overlay_fill).to_opaque()
}

pub(super) fn bronze() -> Color32 {
    ACTIVE.with(|t| t.get().overlay_stroke).to_opaque()
}

pub(super) fn ink() -> Color32 {
    mix(Color32::from_rgb(0xe4, 0xdf, 0xd5), accent_gold(), 0.16)
}

pub(super) fn muted() -> Color32 {
    mix(ink(), ground(), 0.34)
}

pub(super) fn faint() -> Color32 {
    mix(ink(), ground(), 0.58)
}

pub(super) const WARN: Color32 = Color32::from_rgb(0xf0, 0xa8, 0x3c);
pub(super) const DANGER: Color32 = Color32::from_rgb(0xe8, 0x6a, 0x55);

pub(super) fn install(ctx: &egui::Context, theme: Theme) {
    set_active(theme);
    let id = egui::Id::unique("installed-theme");
    if ctx.data(|d| d.get_temp::<Theme>(id)) == Some(theme) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(id, theme));
    ctx.global_style_mut(style);
    ctx.request_repaint();
}

fn style(style: &mut egui::Style) {
    let (gold, line) = (accent_gold(), bronze());
    let v = &mut style.visuals;
    v.override_text_color = Some(ink());
    v.window_fill = header_bg();
    v.window_stroke = egui::Stroke::new(1.0_f32, line);
    v.panel_fill = ground();
    v.extreme_bg_color = mix(ground(), Color32::BLACK, 0.45);
    v.selection.bg_fill = gold.gamma_multiply(0.35);
    v.selection.stroke = egui::Stroke::new(1.0_f32, gold);
    v.text_cursor.stroke = egui::Stroke::new(1.5_f32, gold);
    v.hyperlink_color = gold;
    for (w, stroke) in [
        (&mut v.widgets.noninteractive, faint()),
        (&mut v.widgets.inactive, line),
        (&mut v.widgets.hovered, gold),
        (&mut v.widgets.active, gold),
        (&mut v.widgets.open, gold),
    ] {
        w.bg_fill = mix(header_bg(), line, 0.35);
        w.weak_bg_fill = header_bg();
        w.bg_stroke = egui::Stroke::new(1.0_f32, stroke.gamma_multiply(0.6));
        w.fg_stroke = egui::Stroke::new(1.0_f32, stroke);
        w.corner_radius = 0.0.into();
        w.expansion = 0.0;
    }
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
    fn untouched_old_defaults_follow_the_new_palette_but_picks_are_kept() {
        let old = ThemeConfig {
            accent_gold: "#e6c25a".to_string(),
            affix_blue: "#8a8af0".to_string(),
            online_dot: "#4cd137".to_string(),
            header_bg: "#17171c".to_string(),
            overlay_fill: "#2c2e36".to_string(),
            overlay_stroke: "#123456".to_string(),
            opacity: 1.0,
        };
        let theme = Theme::from_config(&old);
        assert_eq!(theme.overlay_fill, Theme::default().overlay_fill);
        assert_eq!(theme.accent_gold, Theme::default().accent_gold);
        assert_eq!(theme.overlay_stroke, Color32::from_rgb(0x12, 0x34, 0x56));
    }

    #[test]
    fn default_config_matches_the_built_in_palette() {
        assert_eq!(
            Theme::from_config(&ThemeConfig::default()),
            Theme::default()
        );
    }
}
