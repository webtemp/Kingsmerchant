use std::cell::Cell;

use egui::ecolor::{hsv_from_rgb, rgb_from_hsv};
use egui::Color32;

use crate::config::ThemeConfig;
use crate::looks::common::colors::{parse_hex, with_opacity};

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub(super) const CREAM: Color32 = rgb(0xff, 0xf8, 0xe1);
pub(super) const TEXT: Color32 = rgb(0xe1, 0xe1, 0xe1);
pub(super) const HINT: Color32 = rgb(0x98, 0x98, 0x98);
pub(super) const GREY: Color32 = rgb(0x7f, 0x7e, 0x7e);
pub(super) const VALUE: Color32 = rgb(0xfc, 0xfc, 0xfc);
pub(super) const TAN: Color32 = rgb(0xa9, 0x9d, 0x82);
pub(super) const BUTTON: Color32 = rgb(0x0f, 0x30, 0x4d);
pub(super) const BUTTON_EDGE: Color32 = rgb(0x4a, 0x4d, 0x7c);
pub(super) const AFK: Color32 = rgb(0xc4, 0x5f, 0x00);
pub(super) const OFFLINE: Color32 = rgb(0xd2, 0x56, 0x56);
pub(super) const WARN: Color32 = rgb(0xf0, 0xa8, 0x3c);
pub(super) const DANGER: Color32 = rgb(0xf0, 0x6a, 0x5a);

const DUSK: Color32 = rgb(0x5f, 0x28, 0x32);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Theme {
    pub(super) accent: Color32,
    pub(super) affix: Color32,
    pub(super) online: Color32,
    pub(super) field: Color32,
    pub(super) ground: Color32,
    pub(super) line: Color32,
}

// The stock config colours mean "not customised", so they show this palette instead.
const STOCK: [(&str, Color32); 6] = [
    ("#e6c25a", rgb(0xe9, 0xcd, 0x9e)),
    ("#8a8af0", rgb(0x88, 0x88, 0xff)),
    ("#4cd137", rgb(0x30, 0x96, 0x30)),
    ("#17171c", rgb(0x1e, 0x21, 0x24)),
    ("#2c2e36", rgb(0x00, 0x00, 0x00)),
    ("#50525e", rgb(0x46, 0x52, 0x60)),
];

pub(super) fn shown(hex: &str) -> Option<Color32> {
    let color = parse_hex(hex)?;
    let stock = STOCK.iter().find(|(old, _)| parse_hex(old) == Some(color));
    Some(stock.map_or(color, |(_, shown)| *shown))
}

impl Theme {
    pub(super) fn from_config(cfg: &ThemeConfig) -> Self {
        let d = Theme::default();
        let opacity = cfg.opacity.clamp(0.0, 1.0);
        Theme {
            accent: shown(&cfg.accent_gold).unwrap_or(d.accent),
            affix: shown(&cfg.affix_blue).unwrap_or(d.affix),
            online: shown(&cfg.online_dot).unwrap_or(d.online),
            field: shown(&cfg.header_bg).unwrap_or(d.field),
            ground: with_opacity(shown(&cfg.overlay_fill).unwrap_or(d.ground), opacity),
            line: with_opacity(shown(&cfg.overlay_stroke).unwrap_or(d.line), opacity),
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            accent: STOCK[0].1,
            affix: STOCK[1].1,
            online: STOCK[2].1,
            field: STOCK[3].1,
            ground: STOCK[4].1,
            line: STOCK[5].1,
        }
    }
}

thread_local! {
    static ACTIVE: Cell<Theme> = Cell::new(Theme::default());
}

pub(super) fn active() -> Theme {
    ACTIVE.with(Cell::get)
}

pub(super) fn accent() -> Color32 {
    active().accent
}

pub(super) fn affix() -> Color32 {
    active().affix
}

pub(super) fn online() -> Color32 {
    active().online
}

pub(super) fn field() -> Color32 {
    active().field
}

pub(super) fn line() -> Color32 {
    active().line
}

pub(super) fn ground() -> Color32 {
    active().ground.to_opaque()
}

pub(super) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let lerp = |x: u8, y: u8| {
        (f32::from(x) + (f32::from(y) - f32::from(x)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()))
}

pub(super) fn lighter(color: Color32, t: f32) -> Color32 {
    mix(color, Color32::WHITE, t)
}

// The site's browns are its tab gold, darker and more saturated.
fn brown(deeper: f32, value: f32) -> Color32 {
    let gold = accent();
    let unit = [gold.r(), gold.g(), gold.b()].map(|c| f32::from(c) / 255.0);
    let (hue, depth, _) = hsv_from_rgb(unit);
    let shade = rgb_from_hsv((hue, (depth * deeper).min(0.95), value));
    let [r, g, b] = shade.map(|c| (c * 255.0).round() as u8);
    Color32::from_rgb(r, g, b)
}

pub(super) fn tab() -> Color32 {
    brown(2.9, 0.353)
}

pub(super) fn tab_edge() -> Color32 {
    brown(2.9, 0.541)
}

pub(super) fn box_edge() -> Color32 {
    brown(1.85, 0.384)
}

pub(super) fn row() -> Color32 {
    lighter(ground(), 0.056)
}

pub(super) fn dim() -> Color32 {
    mix(CREAM, ground(), 0.5)
}

pub(super) fn sky() -> Color32 {
    let theme = active();
    if ground() == Theme::default().ground {
        DUSK
    } else {
        mix(ground(), theme.line.to_opaque(), 0.6)
    }
}

pub(super) fn install(ctx: &egui::Context, theme: Theme) {
    ACTIVE.with(|t| t.set(theme));
    let id = egui::Id::unique("installed-theme");
    if ctx.data(|d| d.get_temp::<Theme>(id)) == Some(theme) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(id, theme));
    ctx.global_style_mut(style);
    ctx.request_repaint();
}

fn style(style: &mut egui::Style) {
    let v = &mut style.visuals;
    v.override_text_color = Some(TEXT);
    v.window_fill = field();
    v.window_stroke = egui::Stroke::new(1.0_f32, line());
    v.panel_fill = ground();
    v.extreme_bg_color = mix(field(), Color32::BLACK, 0.4);
    v.selection.bg_fill = BUTTON_EDGE;
    v.selection.stroke = egui::Stroke::new(1.0_f32, VALUE);
    v.text_cursor.stroke = egui::Stroke::new(1.5_f32, VALUE);
    v.hyperlink_color = accent();
    for (w, fill, text) in [
        (&mut v.widgets.noninteractive, field(), TEXT),
        (&mut v.widgets.inactive, lighter(field(), 0.16), TEXT),
        (&mut v.widgets.hovered, lighter(field(), 0.26), VALUE),
        (&mut v.widgets.active, lighter(field(), 0.34), VALUE),
        (&mut v.widgets.open, lighter(field(), 0.12), VALUE),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = egui::Stroke::new(1.0_f32, lighter(field(), 0.18));
        w.fg_stroke = egui::Stroke::new(1.0_f32, text);
        w.corner_radius = 0.0.into();
        w.expansion = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opacity_is_baked_in_and_bad_colours_fall_back() {
        let cfg = ThemeConfig {
            accent_gold: "not-a-colour".to_string(),
            opacity: 0.5,
            ..ThemeConfig::default()
        };
        let theme = Theme::from_config(&cfg);
        assert_eq!(theme.accent, Theme::default().accent);
        assert_eq!(theme.ground.a(), 128);
        assert_eq!(theme.line.a(), 128);
        let solid = Theme::from_config(&ThemeConfig {
            opacity: 5.0,
            ..ThemeConfig::default()
        });
        assert_eq!(solid.ground.a(), 0xff);
    }

    #[test]
    fn stock_colours_show_the_site_and_picks_are_kept() {
        let stock = ThemeConfig::default();
        assert_eq!(Theme::from_config(&stock), Theme::default());
        let picked = Theme::from_config(&ThemeConfig {
            overlay_stroke: "#123456".to_string(),
            ..stock
        });
        assert_eq!(picked.line, Color32::from_rgb(0x12, 0x34, 0x56));
        assert_eq!(picked.ground, Theme::default().ground);
    }

    #[test]
    fn the_browns_follow_the_accent() {
        let near = |a: Color32, b: Color32| {
            let far = |x: u8, y: u8| x.abs_diff(y) > 6;
            !(far(a.r(), b.r()) || far(a.g(), b.g()) || far(a.b(), b.b()))
        };
        assert!(
            near(tab(), Color32::from_rgb(0x5a, 0x38, 0x06)),
            "{:?}",
            tab()
        );
        assert!(
            near(tab_edge(), Color32::from_rgb(0x8a, 0x56, 0x09)),
            "{:?}",
            tab_edge()
        );
        assert!(
            near(box_edge(), Color32::from_rgb(0x62, 0x47, 0x28)),
            "{:?}",
            box_edge()
        );
    }
}
