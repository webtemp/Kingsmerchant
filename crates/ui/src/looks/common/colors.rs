use egui::Color32;
use parser::Rarity;

use crate::config::ThemeConfig;

/// Parse `#rrggbb` / `rrggbb` into an opaque colour; `None` for anything else.
pub(crate) fn parse_hex(s: &str) -> Option<Color32> {
    let h = s.strip_prefix('#').unwrap_or(s);
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some(Color32::from_rgb(byte(0)?, byte(2)?, byte(4)?))
}

/// Format a colour back to `#rrggbb` (alpha dropped) for persisting to config.
pub(crate) fn to_hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// Apply an `0.0..=1.0` opacity to a colour's alpha.
pub(crate) fn with_opacity(c: Color32, opacity: f32) -> Color32 {
    let a = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// A built-in theme applied with one click in Settings; the first is the default.
pub(crate) struct Preset {
    pub name: &'static str,
    pub theme: ThemeConfig,
}

/// The shipped presets, in display order.
pub(crate) fn presets(default_name: &'static str) -> Vec<Preset> {
    vec![
        Preset {
            name: default_name,
            theme: ThemeConfig::default(),
        },
        Preset {
            name: "Minimal Slate",
            theme: ThemeConfig {
                accent_gold: "#d7dde5".to_string(),
                affix_blue: "#8fb0c9".to_string(),
                online_dot: "#7bc97b".to_string(),
                header_bg: "#1b1f27".to_string(),
                overlay_fill: "#232831".to_string(),
                overlay_stroke: "#3a414e".to_string(),
                opacity: 0.92,
            },
        },
        Preset {
            name: "Crimson Ember",
            theme: ThemeConfig {
                accent_gold: "#ff8c42".to_string(),
                affix_blue: "#e8a0a0".to_string(),
                online_dot: "#6bcb7b".to_string(),
                header_bg: "#1a1315".to_string(),
                overlay_fill: "#241a1c".to_string(),
                overlay_stroke: "#6e3b3f".to_string(),
                opacity: 0.96,
            },
        },
        Preset {
            name: "Arcane Violet",
            theme: ThemeConfig {
                accent_gold: "#c9a6ff".to_string(),
                affix_blue: "#9db4ff".to_string(),
                online_dot: "#74d6a8".to_string(),
                header_bg: "#15121f".to_string(),
                overlay_fill: "#1d192b".to_string(),
                overlay_stroke: "#4d4080".to_string(),
                opacity: 0.94,
            },
        },
    ]
}

/// A parsed item's rarity → its in-game text colour.
pub(crate) fn rarity_color(rarity: &Rarity) -> Color32 {
    match rarity {
        Rarity::Normal => Color32::from_rgb(0xc8, 0xc8, 0xc8),
        Rarity::Magic => Color32::from_rgb(0x88, 0x88, 0xff),
        Rarity::Rare => Color32::from_rgb(0xff, 0xff, 0x77),
        Rarity::Unique => Color32::from_rgb(0xaf, 0x60, 0x25),
        Rarity::Gem => Color32::from_rgb(0x1b, 0xa2, 0x9b),
        Rarity::Currency => Color32::from_rgb(0xaa, 0x99, 0x77),
        Rarity::Other(_) => Color32::WHITE,
    }
}

/// Trade `frameType` → its in-game rarity colour (mirrors [`rarity_color`]).
pub(crate) fn frame_color(frame_type: u64) -> Color32 {
    match frame_type {
        1 => Color32::from_rgb(0x88, 0x88, 0xff), // magic
        2 => Color32::from_rgb(0xff, 0xff, 0x77), // rare
        3 => Color32::from_rgb(0xaf, 0x60, 0x25), // unique
        4 => Color32::from_rgb(0x1b, 0xa2, 0x9b), // gem
        5 => Color32::from_rgb(0xaa, 0x99, 0x77), // currency
        _ => Color32::from_rgb(0xc8, 0xc8, 0xc8), // normal / other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hex_accepts_with_and_without_hash() {
        let want = Color32::from_rgb(0xe6, 0xc2, 0x5a);
        assert_eq!(parse_hex("#e6c25a"), Some(want));
        assert_eq!(parse_hex("E6C25A"), Some(want));
    }

    #[test]
    fn parse_hex_rejects_malformed() {
        assert_eq!(parse_hex(""), None);
        assert_eq!(parse_hex("#fff"), None);
        assert_eq!(parse_hex("#gggggg"), None);
        assert_eq!(parse_hex("#e6c25a00"), None);
    }

    #[test]
    fn parse_hex_rejects_non_ascii_and_signs_without_panicking() {
        assert_eq!(parse_hex("#ab€d"), None);
        assert_eq!(parse_hex("a€bcd"), None);
        assert_eq!(parse_hex("#+f+f+f"), None);
    }

    #[test]
    fn to_hex_round_trips() {
        let c = Color32::from_rgb(0x12, 0xab, 0xff);
        assert_eq!(parse_hex(&to_hex(c)), Some(c));
    }
}
