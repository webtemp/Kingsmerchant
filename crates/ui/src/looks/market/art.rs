#![allow(clippy::many_single_char_names)]

use std::sync::Arc;

use egui::{pos2, vec2, Color32, ColorImage, Painter, Rect, TextureHandle, TextureOptions, Vec2};

use super::theme::{active, Theme};

pub(super) struct Art {
    key: [Color32; 3],
    pub cloth: TextureHandle,
    pub leaf: TextureHandle,
    pub damask: TextureHandle,
    pub frieze: TextureHandle,
    pub fire: TextureHandle,
    pub bracket: TextureHandle,
    pub cap: TextureHandle,
    pub corner: TextureHandle,
    pub plate_leaf: TextureHandle,
    pub plate_lattice: TextureHandle,
    pub plate_plain: TextureHandle,
    pub plate_mid: TextureHandle,
    pub enamel: TextureHandle,
    pub jet: TextureHandle,
    pub ring: TextureHandle,
    pub orbs: [TextureHandle; 4],
}

type Ramp<'a> = &'a [(f32, [f32; 3])];

const LEAF: Ramp = &[
    (0.0, [22.0, 10.0, 0.0]),
    (0.3, [74.0, 50.0, 14.0]),
    (0.55, [150.0, 120.0, 52.0]),
    (0.78, [213.0, 191.0, 110.0]),
    (1.0, [255.0, 249.0, 182.0]),
];
const GILT: Ramp = &[
    (0.0, [8.0, 4.0, 0.0]),
    (0.35, [58.0, 41.0, 16.0]),
    (0.7, [158.0, 130.0, 72.0]),
    (1.0, [255.0, 236.0, 172.0]),
];
const DAMASK: Ramp = &[
    (0.0, [6.0, 5.0, 2.0]),
    (0.25, [31.0, 25.0, 16.0]),
    (0.4, [49.0, 41.0, 28.0]),
    (0.6, [86.0, 75.0, 54.0]),
    (1.0, [140.0, 126.0, 94.0]),
];
const STONE: Ramp = &[
    (0.0, [5.0, 5.0, 4.0]),
    (0.3, [34.0, 32.0, 28.0]),
    (0.6, [84.0, 80.0, 73.0]),
    (1.0, [156.0, 151.0, 141.0]),
];
const SILVER: Ramp = &[
    (0.0, [9.0, 7.0, 5.0]),
    (0.5, [92.0, 84.0, 71.0]),
    (1.0, [214.0, 204.0, 184.0]),
];
const BONE: Ramp = &[(0.0, [0.0; 3]), (1.0, [255.0; 3])];
const ENAMEL: Ramp = &[
    (0.0, [18.0, 0.0, 0.0]),
    (0.4, [84.0, 6.0, 4.0]),
    (0.75, [168.0, 34.0, 10.0]),
    (1.0, [232.0, 110.0, 44.0]),
];
const JET: Ramp = &[
    (0.0, [4.0, 4.0, 5.0]),
    (0.5, [26.0, 25.0, 26.0]),
    (1.0, [72.0, 68.0, 64.0]),
];
const ORBS: [Ramp; 4] = [
    &[
        (0.0, [20.0, 12.0, 4.0]),
        (0.5, [128.0, 98.0, 48.0]),
        (1.0, [255.0, 232.0, 164.0]),
    ],
    &[
        (0.0, [20.0, 16.0, 12.0]),
        (0.5, [160.0, 140.0, 104.0]),
        (1.0, [255.0, 250.0, 226.0]),
    ],
    &[
        (0.0, [14.0, 8.0, 6.0]),
        (0.5, [112.0, 84.0, 62.0]),
        (1.0, [236.0, 206.0, 170.0]),
    ],
    &[
        (0.0, [12.0, 12.0, 12.0]),
        (0.5, [104.0, 104.0, 100.0]),
        (1.0, [230.0, 230.0, 224.0]),
    ],
];

fn sample(ramp: Ramp, l: f32) -> [f32; 3] {
    let i = ramp
        .iter()
        .position(|(at, _)| *at >= l)
        .unwrap_or(ramp.len() - 1)
        .max(1);
    let ((a, from), (b, to)) = (ramp[i - 1], ramp[i]);
    let t = ((l - a) / (b - a)).clamp(0.0, 1.0);
    std::array::from_fn(|c| from[c] + (to[c] - from[c]) * t)
}

fn graded(ramp: Ramp, gain: [f32; 3], strength: f32) -> [[u8; 3]; 256] {
    std::array::from_fn(|i| {
        let rgb = sample(ramp, i as f32 / 255.0);
        std::array::from_fn(|c| {
            let g = 1.0 + (gain[c] - 1.0) * strength;
            (rgb[c] * g).clamp(0.0, 255.0) as u8
        })
    })
}

fn load(ctx: &egui::Context, name: &str, png: &[u8], lut: &[[u8; 3]; 256]) -> TextureHandle {
    let image = image::load_from_memory(png).map_or_else(
        |_| ColorImage::filled([1, 1], Color32::TRANSPARENT),
        |img| {
            let img = img.to_luma_alpha8();
            let size = [img.width() as usize, img.height() as usize];
            let pixels = img
                .pixels()
                .map(|p| {
                    let [r, g, b] = lut[usize::from(p.0[0])];
                    Color32::from_rgba_unmultiplied(r, g, b, p.0[1])
                })
                .collect();
            ColorImage::new(size, pixels)
        },
    );
    ctx.load_texture(name, image, TextureOptions::LINEAR)
}

fn fire(ctx: &egui::Context, gain: [f32; 3]) -> TextureHandle {
    let png = include_bytes!("assets/art/fire.png");
    let lut: [[u8; 3]; 256] = std::array::from_fn(|i| {
        let l = i as f32 / 255.0;
        let rgb = [
            l.powf(0.8) * 255.0,
            l.powf(1.05) * 222.0,
            l.powf(1.7) * 138.0,
        ];
        std::array::from_fn(|c| (rgb[c] * (1.0 + (gain[c] - 1.0) * 0.8)).clamp(0.0, 255.0) as u8)
    });
    let image = image::load_from_memory(png).map_or_else(
        |_| ColorImage::filled([1, 1], Color32::TRANSPARENT),
        |img| {
            let img = img.to_luma8();
            let size = [img.width() as usize, img.height() as usize];
            let pixels = img
                .pixels()
                .map(|p| {
                    let [r, g, b] = lut[usize::from(p.0[0])];
                    Color32::from_rgba_premultiplied(r, g, b, 0)
                })
                .collect();
            ColorImage::new(size, pixels)
        },
    );
    ctx.load_texture("fire", image, TextureOptions::LINEAR)
}

fn cloth(ctx: &egui::Context, fill: Color32) -> TextureHandle {
    let lut: [[u8; 3]; 256] = std::array::from_fn(|i| {
        let d = (i as f32 / 255.0 - 0.42) * 19.0;
        [fill.r(), fill.g(), fill.b()].map(|c| (f32::from(c) + d).clamp(0.0, 255.0) as u8)
    });
    load(ctx, "cloth", include_bytes!("assets/art/cloth.png"), &lut)
}

macro_rules! art {
    ($ctx:expr, $file:literal, $ramp:expr, $gain:expr, $strength:expr) => {
        load(
            $ctx,
            $file,
            include_bytes!(concat!("assets/art/", $file, ".png")),
            &graded($ramp, $gain, $strength),
        )
    };
}

impl Art {
    fn new(ctx: &egui::Context, theme: &Theme, key: [Color32; 3]) -> Self {
        let g = theme.gain();
        Art {
            key,
            cloth: cloth(ctx, theme.overlay_fill.to_opaque()),
            leaf: art!(ctx, "leaf", LEAF, g, 1.0),
            damask: art!(ctx, "damask", DAMASK, g, 0.5),
            frieze: art!(ctx, "frieze", STONE, g, 0.15),
            fire: fire(ctx, g),
            bracket: art!(ctx, "bracket", GILT, g, 1.0),
            cap: art!(ctx, "cap", SILVER, g, 0.35),
            corner: art!(ctx, "corner", GILT, g, 0.7),
            plate_leaf: art!(ctx, "plate_leaf", BONE, g, 0.0),
            plate_lattice: art!(ctx, "plate_lattice", BONE, g, 0.0),
            plate_plain: art!(ctx, "plate_plain", BONE, g, 0.0),
            plate_mid: art!(ctx, "plate_mid", BONE, g, 0.0),
            enamel: art!(ctx, "disc", ENAMEL, g, 0.0),
            jet: art!(ctx, "disc", JET, g, 0.2),
            ring: art!(ctx, "ring", GILT, g, 0.7),
            orbs: [
                art!(ctx, "orb_exalted", ORBS[0], g, 0.0),
                art!(ctx, "orb_divine", ORBS[1], g, 0.0),
                art!(ctx, "orb_chaos", ORBS[2], g, 0.0),
                art!(ctx, "orb_coin", ORBS[3], g, 0.0),
            ],
        }
    }

    pub(super) fn get(ctx: &egui::Context) -> Arc<Art> {
        let theme = active();
        let key = [
            theme.accent_gold,
            theme.overlay_fill.to_opaque(),
            theme.overlay_stroke.to_opaque(),
        ];
        let id = egui::Id::unique("art");
        if let Some(art) = ctx.data(|d| d.get_temp::<Arc<Art>>(id)) {
            if art.key == key {
                return art;
            }
        }
        let art = Arc::new(Art::new(ctx, &theme, key));
        ctx.data_mut(|d| d.insert_temp(id, Arc::clone(&art)));
        art
    }

    pub(super) fn orb(&self, currency: &str) -> &TextureHandle {
        match currency {
            "exalted" => &self.orbs[0],
            "divine" => &self.orbs[1],
            "chaos" => &self.orbs[2],
            _ => &self.orbs[3],
        }
    }
}

pub(super) const FULL: Rect = Rect {
    min: pos2(0.0, 0.0),
    max: pos2(1.0, 1.0),
};

pub(super) fn blit(p: &Painter, tex: &TextureHandle, rect: Rect, uv: Rect, tint: Color32) {
    p.image(tex.id(), rect, uv, tint);
}

pub(super) fn mirrored(uv: Rect) -> Rect {
    Rect {
        min: pos2(uv.max.x, uv.min.y),
        max: pos2(uv.min.x, uv.max.y),
    }
}

pub(super) fn flipped(uv: Rect) -> Rect {
    Rect {
        min: pos2(uv.min.x, uv.max.y),
        max: pos2(uv.max.x, uv.min.y),
    }
}

pub(super) fn tile(p: &Painter, tex: &TextureHandle, rect: Rect, size: Vec2, tint: Color32) {
    let mut y = rect.top();
    while y < rect.bottom() - 0.01 {
        let h = size.y.min(rect.bottom() - y);
        let mut x = rect.left();
        while x < rect.right() - 0.01 {
            let w = size.x.min(rect.right() - x);
            let uv = Rect::from_min_size(egui::Pos2::ZERO, vec2(w / size.x, h / size.y));
            blit(
                p,
                tex,
                Rect::from_min_size(pos2(x, y), vec2(w, h)),
                uv,
                tint,
            );
            x += w;
        }
        y += h;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_texture_decodes_and_is_rebuilt_only_when_the_theme_changes() {
        let ctx = egui::Context::default();
        super::super::theme::set_active(Theme::default());
        let art = Art::get(&ctx);
        for tex in [
            &art.cloth,
            &art.leaf,
            &art.damask,
            &art.frieze,
            &art.fire,
            &art.bracket,
            &art.cap,
            &art.corner,
            &art.plate_leaf,
            &art.plate_lattice,
            &art.plate_plain,
            &art.plate_mid,
            &art.enamel,
            &art.ring,
            art.orb("exalted"),
            art.orb("divine"),
            art.orb("chaos"),
            art.orb("regal"),
        ] {
            assert!(tex.resolution()[0] > 1, "{} failed to decode", tex.name());
        }
        assert!(Arc::ptr_eq(&art, &Art::get(&ctx)));
        super::super::theme::set_active(Theme {
            accent_gold: Color32::RED,
            ..Theme::default()
        });
        assert!(!Arc::ptr_eq(&art, &Art::get(&ctx)));
        super::super::theme::set_active(Theme::default());
    }

    #[test]
    fn ramps_hit_their_ends() {
        for ramp in [LEAF, GILT, STONE, DAMASK] {
            let lut = graded(ramp, [1.0; 3], 1.0);
            let ends = [ramp[0].1, ramp[ramp.len() - 1].1];
            assert_eq!([lut[0], lut[255]], ends.map(|c| c.map(|v| v as u8)));
        }
    }
}
