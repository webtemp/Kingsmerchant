use std::collections::HashMap;

use egui::epaint::{ImageDelta, Primitive, Vertex};
use egui::{Color32, ImageData, TextureId, TexturesDelta};

struct Texture {
    size: [usize; 2],
    pixels: Vec<Color32>,
    nearest: bool,
}

#[derive(Default)]
pub(crate) struct Painter {
    textures: HashMap<TextureId, Texture>,
}

impl Painter {
    pub(crate) fn update_textures(&mut self, delta: &TexturesDelta) {
        for (id, image) in &delta.set {
            self.set(*id, image);
        }
        for id in &delta.free {
            self.textures.remove(id);
        }
    }

    fn set(&mut self, id: TextureId, delta: &ImageDelta) {
        let pixels: Vec<Color32> = match &delta.image {
            ImageData::Color(image) => image.pixels.clone(),
            ImageData::Font(image) => image.srgba_pixels(None).collect(),
        };
        let size = delta.image.size();
        let Some([x, y]) = delta.pos else {
            let nearest = delta.options.magnification == egui::TextureFilter::Nearest;
            let texture = Texture {
                size,
                pixels,
                nearest,
            };
            self.textures.insert(id, texture);
            return;
        };
        if let Some(texture) = self.textures.get_mut(&id) {
            for row in 0..size[1] {
                let to = (y + row) * texture.size[0] + x;
                let from = row * size[0];
                texture.pixels[to..to + size[0]].copy_from_slice(&pixels[from..from + size[0]]);
            }
        }
    }

    pub(crate) fn paint(
        &self,
        primitives: &[egui::ClippedPrimitive],
        width: u32,
        height: u32,
        backdrop: Backdrop,
    ) -> image::RgbaImage {
        let (w, h) = (width as usize, height as usize);
        let mut canvas = vec![[0.0_f32; 4]; w * h];
        for p in primitives {
            let Primitive::Mesh(mesh) = &p.primitive else {
                continue;
            };
            let Some(texture) = self.textures.get(&mesh.texture_id) else {
                continue;
            };
            let clip = [
                (p.clip_rect.min.x.round().max(0.0)) as usize,
                (p.clip_rect.min.y.round().max(0.0)) as usize,
                (p.clip_rect.max.x.round().max(0.0) as usize).min(w),
                (p.clip_rect.max.y.round().max(0.0) as usize).min(h),
            ];
            for tri in mesh.indices.chunks_exact(3) {
                let v = [tri[0], tri[1], tri[2]].map(|i| mesh.vertices[i as usize]);
                triangle(&mut canvas, w, clip, v, texture);
            }
        }
        let mut out = image::RgbaImage::new(width, height);
        for (i, p) in out.pixels_mut().enumerate() {
            let c = canvas[i];
            p.0 = if backdrop == Backdrop::Bare {
                Color32::from_rgba_premultiplied(byte(c[0]), byte(c[1]), byte(c[2]), byte(c[3]))
                    .to_srgba_unmultiplied()
            } else {
                let back = backdrop.color(i % w, i / w);
                let mix = |k: usize| byte(c[k] + back[k] * (1.0 - c[3]));
                [mix(0), mix(1), mix(2), 255]
            };
        }
        out
    }
}

fn byte(v: f32) -> u8 {
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Backdrop {
    Bare,
    Game,
    Dark,
    Light,
    Noise,
}

impl Backdrop {
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "bare" => Backdrop::Bare,
            "game" => Backdrop::Game,
            "dark" => Backdrop::Dark,
            "light" => Backdrop::Light,
            "noise" => Backdrop::Noise,
            _ => return None,
        })
    }

    fn color(self, x: usize, y: usize) -> [f32; 3] {
        let (fx, fy) = (x as f32, y as f32);
        let wave = ((fx * 0.031).sin() + (fy * 0.023).cos() + ((fx + fy) * 0.013).sin()) / 6.0;
        let n = wave + 0.5;
        match self {
            Backdrop::Bare | Backdrop::Game => [0.10 + 0.22 * n, 0.09 + 0.17 * n, 0.07 + 0.12 * n],
            Backdrop::Dark => [0.015 + 0.03 * n, 0.015 + 0.03 * n, 0.02 + 0.035 * n],
            Backdrop::Light => [0.80 + 0.18 * n, 0.82 + 0.16 * n, 0.84 + 0.14 * n],
            Backdrop::Noise => {
                let coarse = speckle(x / 9, y / 7);
                let fine = speckle(x / 2 + 1000, y / 2);
                let v = 0.62 * coarse + 0.38 * fine;
                let warm = speckle(x / 23, y / 19);
                [v, v * (0.55 + 0.4 * warm), v * (0.25 + 0.75 * (1.0 - warm))]
            }
        }
    }
}

fn speckle(x: usize, y: usize) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca6b);
    h ^= h >> 15;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 13;
    (h & 0xffff) as f32 / 65535.0
}

fn sample(t: &Texture, u: f32, v: f32) -> [f32; 4] {
    let (w, h) = (t.size[0] as i32, t.size[1] as i32);
    let at = |x: i32, y: i32| {
        let c = t.pixels[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize];
        c.to_array().map(|b| f32::from(b) / 255.0)
    };
    let (x, y) = (u * w as f32, v * h as f32);
    if t.nearest {
        return at(x.floor() as i32, y.floor() as i32);
    }
    let (x, y) = (x - 0.5, y - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (x0, y0) = (x0 as i32, y0 as i32);
    let (a, b, c, d) = (
        at(x0, y0),
        at(x0 + 1, y0),
        at(x0, y0 + 1),
        at(x0 + 1, y0 + 1),
    );
    std::array::from_fn(|k| {
        (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy
    })
}

fn triangle(canvas: &mut [[f32; 4]], w: usize, clip: [usize; 4], v: [Vertex; 3], t: &Texture) {
    let edge = |a: egui::Pos2, b: egui::Pos2, x: f32, y: f32| {
        let [ax, ay, bx, by, x, y] = [a.x, a.y, b.x, b.y, x, y].map(f64::from);
        (bx - ax) * (y - ay) - (by - ay) * (x - ax)
    };
    let area = edge(v[0].pos, v[1].pos, v[2].pos.x, v[2].pos.y);
    if area == 0.0 || !area.is_finite() {
        return;
    }
    let v = if area < 0.0 { [v[0], v[2], v[1]] } else { v };
    let area = area.abs();
    let covers = |a: egui::Pos2, b: egui::Pos2, e: f64| {
        e > 0.0 || (e == 0.0 && (b.y < a.y || (b.y == a.y && b.x > a.x)))
    };
    let (xs, ys) = (v.map(|p| p.pos.x), v.map(|p| p.pos.y));
    let min = |a: [f32; 3]| a.into_iter().fold(f32::INFINITY, f32::min).floor().max(0.0) as usize;
    let max = |a: [f32; 3]| a.into_iter().fold(0.0, f32::max).ceil() as usize;
    for y in min(ys).max(clip[1])..max(ys).min(clip[3]) {
        for x in min(xs).max(clip[0])..max(xs).min(clip[2]) {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let e = [
                edge(v[1].pos, v[2].pos, px, py),
                edge(v[2].pos, v[0].pos, px, py),
                edge(v[0].pos, v[1].pos, px, py),
            ];
            if !(covers(v[1].pos, v[2].pos, e[0])
                && covers(v[2].pos, v[0].pos, e[1])
                && covers(v[0].pos, v[1].pos, e[2]))
            {
                continue;
            }
            let k = e.map(|e| (e / area) as f32);
            let mix = |f: fn(&Vertex) -> f32| f(&v[0]) * k[0] + f(&v[1]) * k[1] + f(&v[2]) * k[2];
            let tex = sample(t, mix(|p| p.uv.x), mix(|p| p.uv.y));
            let color = [
                mix(|p| f32::from(p.color.r())),
                mix(|p| f32::from(p.color.g())),
                mix(|p| f32::from(p.color.b())),
                mix(|p| f32::from(p.color.a())),
            ];
            let src: [f32; 4] = std::array::from_fn(|i| tex[i] * color[i] / 255.0);
            let dst = &mut canvas[y * w + x];
            for i in 0..4 {
                dst[i] = src[i] + dst[i] * (1.0 - src[3]);
            }
        }
    }
}
