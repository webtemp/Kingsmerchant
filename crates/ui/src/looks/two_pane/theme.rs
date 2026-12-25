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
}

impl Theme {
    /// Resolve a config block into render-ready colours, falling back per-field on bad hex.
    pub(crate) fn from_config(cfg: &ThemeConfig) -> Self {
        let d = Theme::default();
        let opacity = cfg.opacity.clamp(0.0, 1.0);
        Theme {
            accent_gold: parse_hex(&cfg.accent_gold).unwrap_or(d.accent_gold),
            affix_blue: parse_hex(&cfg.affix_blue).unwrap_or(d.affix_blue),
            online_dot: parse_hex(&cfg.online_dot).unwrap_or(d.online_dot),
            header_bg: parse_hex(&cfg.header_bg).unwrap_or(d.header_bg),
            overlay_fill: with_opacity(
                parse_hex(&cfg.overlay_fill).unwrap_or(d.overlay_fill),
                opacity,
            ),
            overlay_stroke: with_opacity(
                parse_hex(&cfg.overlay_stroke).unwrap_or(d.overlay_stroke),
                opacity,
            ),
        }
    }
}

impl Default for Theme {
    /// The built-in palette (matches [`ThemeConfig::default`], fully opaque).
    fn default() -> Self {
        Theme {
            accent_gold: Color32::from_rgb(0xe6, 0xc2, 0x5a),
            affix_blue: Color32::from_rgb(0x8a, 0x8a, 0xf0),
            online_dot: Color32::from_rgb(0x4c, 0xd1, 0x37),
            header_bg: Color32::from_rgb(0x17, 0x17, 0x1c),
            overlay_fill: Color32::from_rgb(0x2c, 0x2e, 0x36),
            overlay_stroke: Color32::from_rgb(0x50, 0x52, 0x5e),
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

pub(super) const WARN: Color32 = Color32::from_rgb(0xff, 0xc8, 0x4b);
pub(super) const BAD: Color32 = Color32::from_rgb(0xff, 0x86, 0x7c);

fn overlay_fill() -> Color32 {
    ACTIVE.with(|t| t.get().overlay_fill)
}

pub(super) fn stage_fill() -> Color32 {
    let bg = header_bg();
    Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), overlay_fill().a())
}

pub(super) fn mix(from: Color32, to: Color32, t: f32) -> Color32 {
    let lerp = |a: u8, b: u8| egui::lerp(f32::from(a)..=f32::from(b), t).round() as u8;
    Color32::from_rgb(
        lerp(from.r(), to.r()),
        lerp(from.g(), to.g()),
        lerp(from.b(), to.b()),
    )
}

pub(super) fn fade(c: Color32, alpha: f32) -> Color32 {
    c.gamma_multiply(alpha)
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Tone {
    pub(super) bg: Color32,
    pub(super) ink: Color32,
    pub(super) ink2: Color32,
    pub(super) ink3: Color32,
    pub(super) line: Color32,
    pub(super) well: Color32,
    pub(super) wash: Color32,
    pub(super) raised: Color32,
}

impl Tone {
    pub(super) fn on(bg: Color32) -> Tone {
        let [r, g, b, _] = bg.to_srgba_unmultiplied();
        let bg = Color32::from_rgb(r, g, b);
        let light = egui::Rgba::from(bg).intensity() > 0.3;
        let (far, near) = if light {
            (Color32::BLACK, Color32::WHITE)
        } else {
            (Color32::WHITE, Color32::BLACK)
        };
        Tone {
            bg,
            ink: mix(bg, far, 0.95),
            ink2: mix(bg, far, 0.74),
            ink3: mix(bg, far, 0.56),
            line: mix(bg, far, 0.12),
            well: mix(bg, near, 0.36),
            wash: mix(bg, far, 0.075),
            raised: mix(bg, far, 0.05),
        }
    }

    pub(super) fn stage() -> Tone {
        Tone::on(header_bg())
    }

    pub(super) fn panel() -> Tone {
        Tone::on(overlay_fill())
    }

    pub(super) fn of(ui: &egui::Ui) -> Tone {
        let v = ui.visuals();
        Tone {
            bg: v.panel_fill,
            ink: v.widgets.active.fg_stroke.color,
            ink2: v.widgets.noninteractive.fg_stroke.color,
            ink3: v.widgets.open.fg_stroke.color,
            line: v.widgets.noninteractive.bg_stroke.color,
            well: v.extreme_bg_color,
            wash: v.faint_bg_color,
            raised: v.window_fill,
        }
    }

    pub(super) fn install(self, ui: &mut egui::Ui) {
        let v = ui.visuals_mut();
        v.panel_fill = self.bg;
        v.widgets.active.fg_stroke.color = self.ink;
        v.widgets.hovered.fg_stroke.color = self.ink;
        v.widgets.inactive.fg_stroke.color = self.ink;
        v.widgets.noninteractive.fg_stroke.color = self.ink2;
        v.widgets.open.fg_stroke.color = self.ink3;
        v.widgets.noninteractive.bg_stroke.color = self.line;
        v.extreme_bg_color = self.well;
        v.faint_bg_color = self.wash;
        v.window_fill = self.raised;
        v.selection.bg_fill = fade(accent_gold(), 0.35);
        v.selection.stroke.color = self.ink;
        v.text_cursor.stroke.color = accent_gold();
    }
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
        assert_eq!(theme.accent_gold.a(), 0xff);
        assert_eq!(theme.overlay_fill.a(), 128);
        assert_eq!(theme.overlay_stroke.a(), 128);
    }

    #[test]
    fn small_text_stays_readable_on_every_preset() {
        let luminance = |c: Color32| egui::Rgba::from(c).intensity();
        for preset in presets("Default") {
            let theme = Theme::from_config(&preset.theme);
            for bg in [theme.header_bg, theme.overlay_fill] {
                let tone = Tone::on(bg);
                let contrast = (luminance(tone.ink3) + 0.05) / (luminance(tone.bg) + 0.05);
                assert!(contrast > 4.5, "{}: {contrast}", preset.name);
            }
        }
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
