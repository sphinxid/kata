//! Changes to pixels that cannot be left to drawing: artistic effects, sharpness, saturation,
//! warmth, removing the background and making pictures smaller.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{ImageFormat, RgbaImage};
use kata_layout::{ArtisticEffect, PictureSource};

use crate::picture::PictureError;

/// Three colours and opacity, from `0.0` to `1.0`.
pub(crate) type Pixel = [f32; 4];

pub(crate) struct Canvas {
    pub w: usize,
    pub h: usize,
    pub pixels: Vec<Pixel>,
}

fn light(p: Pixel) -> f32 {
    p[0] * 0.299 + p[1] * 0.587 + p[2] * 0.114
}

fn mix(a: Pixel, b: Pixel, t: f32) -> Pixel {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// The same noise for the same place, so that a picture never flickers.
fn noise(x: usize, y: usize) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    n = (n ^ (n >> 15)).wrapping_mul(0x2C1B_3C6D);
    n ^= n >> 13;
    (n & 0xFFFF) as f32 / 65_535.0
}

impl Canvas {
    pub fn new(image: &RgbaImage) -> Self {
        let pixels = image.pixels();
        Self {
            w: image.width() as usize,
            h: image.height() as usize,
            pixels: pixels.map(|p| p.0.map(|v| f32::from(v) / 255.0)).collect(),
        }
    }

    pub fn image(&self) -> RgbaImage {
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let bytes = self.pixels.iter().flat_map(|p| p.map(byte)).collect();
        RgbaImage::from_raw(self.w as u32, self.h as u32, bytes).unwrap_or_default()
    }

    /// The pixel there, or the nearest one at the edge.
    pub fn at(&self, x: isize, y: isize) -> Pixel {
        let x = x.clamp(0, self.w as isize - 1) as usize;
        let y = y.clamp(0, self.h as isize - 1) as usize;
        self.pixels[y * self.w + x]
    }

    fn map(&self, change: impl Fn(usize, usize, Pixel) -> Pixel) -> Self {
        let place = |(i, p): (usize, &Pixel)| {
            let new = change(i % self.w, i / self.w, *p);
            // The outline of the picture stays as it is.
            [new[0], new[1], new[2], p[3]]
        };
        Self {
            pixels: self.pixels.iter().enumerate().map(place).collect(),
            ..*self
        }
    }

    /// Three box blurs, which look like a round one. The time does not depend on the radius.
    pub fn blurred(&self, radius: usize) -> Self {
        let mut out = Self {
            pixels: self.pixels.clone(),
            ..*self
        };
        if radius == 0 {
            return out;
        }
        for _ in 0..3 {
            out.pixels = blur_rows(&out.pixels, self.w, radius);
            out.pixels = turned(&out.pixels, self.w, self.h);
            out.pixels = blur_rows(&out.pixels, self.h, radius);
            out.pixels = turned(&out.pixels, self.h, self.w);
        }
        out
    }

    /// How fast the brightness changes at every pixel.
    fn edges(&self) -> Vec<f32> {
        let grey: Vec<f32> = self.pixels.iter().map(|p| light(*p)).collect();
        let at = |x: isize, y: isize| {
            let x = x.clamp(0, self.w as isize - 1) as usize;
            let y = y.clamp(0, self.h as isize - 1) as usize;
            grey[y * self.w + x]
        };
        let mut out = Vec::with_capacity(grey.len());
        for y in 0..self.h as isize {
            for x in 0..self.w as isize {
                let dx = at(x + 1, y - 1) + 2.0 * at(x + 1, y) + at(x + 1, y + 1)
                    - at(x - 1, y - 1)
                    - 2.0 * at(x - 1, y)
                    - at(x - 1, y + 1);
                let dy = at(x - 1, y + 1) + 2.0 * at(x, y + 1) + at(x + 1, y + 1)
                    - at(x - 1, y - 1)
                    - 2.0 * at(x, y - 1)
                    - at(x + 1, y - 1);
                out.push(dx.hypot(dy));
            }
        }
        out
    }

    /// Areas of one colour, as if painted: every pixel takes the mean of the calmest of the four
    /// squares around it.
    fn painted(&self, r: isize) -> Self {
        self.map(|x, y, _| {
            let (x, y) = (x as isize, y as isize);
            let mut best = (f32::MAX, [0.0; 4]);
            for (sx, sy) in [(-r, -r), (0, -r), (-r, 0), (0, 0)] {
                let (mut sum, mut squares) = ([0.0_f32; 4], 0.0);
                for dy in 0..=r {
                    for dx in 0..=r {
                        let p = self.at(x + sx + dx, y + sy + dy);
                        sum = std::array::from_fn(|i| sum[i] + p[i]);
                        squares += light(p) * light(p);
                    }
                }
                let count = ((r + 1) * (r + 1)) as f32;
                let mean = sum.map(|v| v / count);
                let spread = squares / count - light(mean) * light(mean);
                if spread < best.0 {
                    best = (spread, mean);
                }
            }
            best.1
        })
    }
}

fn blur_rows(pixels: &[Pixel], w: usize, radius: usize) -> Vec<Pixel> {
    let mut out = Vec::with_capacity(pixels.len());
    let count = (2 * radius + 1) as f32;
    for row in pixels.chunks(w) {
        let at = |i: isize| row[i.clamp(0, w as isize - 1) as usize];
        let r = radius as isize;
        let mut sum = [0.0_f32; 4];
        for i in -r..=r {
            let p = at(i);
            sum = std::array::from_fn(|c| sum[c] + p[c]);
        }
        for x in 0..w as isize {
            out.push(sum.map(|v| v / count));
            let (new, old) = (at(x + r + 1), at(x - r));
            sum = std::array::from_fn(|c| sum[c] + new[c] - old[c]);
        }
    }
    out
}

fn turned(pixels: &[Pixel], w: usize, h: usize) -> Vec<Pixel> {
    let mut out = Vec::with_capacity(pixels.len());
    for x in 0..w {
        out.extend((0..h).map(|y| pixels[y * w + x]));
    }
    out
}

fn artistic(c: &Canvas, effect: ArtisticEffect) -> Canvas {
    use ArtisticEffect as E;
    // Effects look the same whatever the resolution is.
    let unit = (c.w.min(c.h) as f32 / 300.0).max(1.0);
    let grey = |v: f32| [v, v, v, 1.0];
    match effect {
        E::PencilSketch | E::Photocopy => {
            // Dividing by a soft copy keeps only what is darker than its surroundings.
            let soft = c.blurred((unit * 4.0) as usize);
            let hard = effect == E::Photocopy;
            c.map(|x, y, p| {
                let v = (light(p) / light(soft.pixels[y * c.w + x]).max(0.01)).min(1.0);
                if hard {
                    let dark = if light(p) < 0.25 { 0.35 } else { 1.0 };
                    return grey(((v - 0.8) * 5.0).clamp(0.0, 1.0) * dark);
                }
                let paper = 0.96 + noise(x, y) * 0.04;
                grey(v.powi(3) * paper)
            })
        }
        E::LineDrawing | E::Chalkboard | E::GlowEdges => {
            let smooth = c.blurred(unit as usize);
            let edges = smooth.edges();
            c.map(|x, y, p| {
                let edge = (edges[y * c.w + x] * 1.6).min(1.0);
                match effect {
                    E::LineDrawing => grey(1.0 - edge),
                    E::Chalkboard => {
                        let chalk = edge * (0.6 + noise(x, y) * 0.4);
                        mix([0.13, 0.2, 0.17, 1.0], [0.95, 0.95, 0.9, 1.0], chalk)
                    }
                    _ => {
                        let top = p[0].max(p[1]).max(p[2]).max(0.05);
                        p.map(|v| (v / top * edge * 1.3).min(1.0))
                    }
                }
            })
        }
        E::PaintStrokes => c.painted((unit * 2.5).clamp(3.0, 7.0) as isize),
        E::Watercolor => {
            let painted = c.painted((unit * 2.0).clamp(2.0, 6.0) as isize);
            painted.map(|x, y, p| {
                let paper = 0.9 + noise(x / 2, y / 2) * 0.1;
                p.map(|v| (0.12 + v * 0.95) * paper)
            })
        }
        E::Blur => c.blurred((unit * 3.0) as usize),
        E::LightScreen => {
            let period = (unit * 4.0).max(3.0);
            c.map(|x, y, p| {
                let wave = |v: usize| (v as f32 / period * std::f32::consts::TAU).cos();
                let dot = 0.85 + 0.2 * wave(x) * wave(y);
                p.map(|v| v * dot + 0.05)
            })
        }
        E::Mosaic => {
            let size = (unit * 5.0).max(3.0);
            c.map(|x, y, _| {
                let (cx, cy) = ((x as f32 / size).floor(), (y as f32 / size).floor());
                let middle = |v: f32| ((v + 0.5) * size) as isize;
                let p = c.at(middle(cx), middle(cy));
                let (dx, dy) = (x as f32 / size - cx - 0.5, y as f32 / size - cy - 0.5);
                let shine = 1.12 - (dx * 0.4 + dy * 0.4) - dx.hypot(dy) * 0.5;
                p.map(|v| v * shine)
            })
        }
        E::FilmGrain => c.map(|x, y, p| p.map(|v| v + (noise(x, y) - 0.5) * 0.22)),
        E::Glass => {
            let reach = unit * 5.0;
            c.map(|x, y, _| {
                let cell = (unit * 2.0).max(1.0) as usize;
                let shift = |s: usize| ((noise(x / cell + s, y / cell) - 0.5) * reach) as isize;
                c.at(x as isize + shift(0), y as isize + shift(9_999))
            })
        }
        E::Cutout => {
            let soft = c.blurred((unit * 2.0) as usize);
            soft.map(|_, _, p| p.map(|v| (v * 4.0).round() / 4.0))
        }
        E::Marker
        | E::PencilGrayscale
        | E::PaintBrush
        | E::GlowDiffused
        | E::Cement
        | E::Texturizer
        | E::CrisscrossEtching
        | E::PastelsSmooth
        | E::PlasticWrap => surfaces(c, effect, unit),
    }
}

/// Noise without sharp corners, for spots of about `size` pixels.
fn clouds(x: f32, y: f32, size: f32) -> f32 {
    let (x, y) = (x / size, y / size);
    let (left, top) = (x.floor(), y.floor());
    let soft = |t: f32| t * t * (3.0 - 2.0 * t);
    let (tx, ty) = (soft(x - left), soft(y - top));
    // Places left of the picture count as well.
    let at = |dx: f32, dy: f32| {
        let place = |v: f32| (v as i32).wrapping_add(4_096) as usize;
        noise(place(left + dx), place(top + dy))
    };
    let (upper, lower) = (
        at(0.0, 0.0) + (at(1.0, 0.0) - at(0.0, 0.0)) * tx,
        at(0.0, 1.0) + (at(1.0, 1.0) - at(0.0, 1.0)) * tx,
    );
    upper + (lower - upper) * ty
}

/// Fine lines of a pen in one direction, from 0 to 1. `long` is how long a line is.
fn strokes(x: usize, y: usize, slope: f32, wide: f32, long: f32) -> f32 {
    let (x, y) = (x as f32, y as f32);
    let (along, across) = (x + y * slope, y - x * slope);
    // Much finer across than along
    clouds(along / long * wide, across, wide)
}

/// Effects like a material or a tool on paper.
fn surfaces(c: &Canvas, effect: ArtisticEffect, unit: f32) -> Canvas {
    use ArtisticEffect as E;
    let grey = |v: f32| [v, v, v, 1.0];
    match effect {
        E::Marker => {
            // Felt tips have few colours and leave the paper white where it is light.
            let soft = c.painted((unit * 2.0).clamp(2.0, 5.0) as isize);
            soft.map(|x, y, p| {
                let line = strokes(x, y, -0.6, unit * 2.2, 14.0);
                let ink = p.map(|v| (v * 1.15 - 0.05).clamp(0.0, 1.0));
                let bare = ((light(p) - 0.45) * 1.6 + (line - 0.5) * 1.4).clamp(0.0, 0.85);
                mix(ink.map(|v| v * 0.95), [0.98, 0.98, 0.97, 1.0], bare)
            })
        }
        E::PencilGrayscale => {
            let edges = c.blurred(unit as usize).edges();
            c.map(|x, y, p| {
                let line = strokes(x, y, -0.8, unit * 1.2, 16.0);
                let dark = 1.0 - light(p);
                let shade = (dark * 0.9 + (line - 0.5) * 0.55 * (dark + 0.25)).clamp(0.0, 0.9);
                let edge = (edges[y * c.w + x] * 0.7).min(0.6);
                grey((0.97 - shade).min(0.97 - edge).max(0.06))
            })
        }
        E::PaintBrush => {
            let painted = c.painted((unit * 4.0).clamp(4.0, 9.0) as isize);
            // The hairs of the brush follow the shapes in the picture.
            let soft = painted.blurred((unit * 2.0) as usize);
            painted.map(|x, y, p| {
                let (ix, iy) = (x as isize, y as isize);
                let step = unit as isize + 1;
                let dx = light(soft.at(ix + step, iy)) - light(soft.at(ix - step, iy));
                let dy = light(soft.at(ix, iy + step)) - light(soft.at(ix, iy - step));
                let slope = if dx.hypot(dy) < 0.02 {
                    0.3
                } else {
                    (-dx / if dy.abs() < 0.01 { 0.01 } else { dy }).clamp(-2.0, 2.0)
                };
                let slope = (slope * 2.0).round() / 2.0;
                let hair = strokes(x, y, slope, unit * 1.3, 12.0) - 0.5;
                p.map(|v| v * (1.0 + hair * 0.35))
            })
        }
        E::GlowDiffused => {
            let soft = c.blurred((unit * 5.0) as usize);
            c.map(|x, y, p| {
                let s = soft.pixels[y * c.w + x];
                let grain = (noise(x, y) - 0.5) * 0.06;
                // Both lights together, as if two slides were shown at once
                std::array::from_fn(|i| 1.0 - (1.0 - p[i] * 0.85) * (1.0 - s[i] * 0.6) + grain)
            })
        }
        E::Cement => {
            let soft = c.painted((unit * 1.5).clamp(2.0, 4.0) as isize);
            let height = |x: usize, y: usize| {
                let (x, y) = (x as f32, y as f32);
                clouds(x, y, unit * 2.0) + clouds(x, y, unit * 6.0) * 0.8
            };
            soft.map(|x, y, p| {
                let slope = height(x + 1, y + 1) - height(x, y);
                let dull = mix(p, grey(light(p)), 0.35);
                let pit = if height(x, y) < 0.45 { 0.82 } else { 1.0 };
                dull.map(|v| (v * 0.85 + 0.08) * (1.0 + slope * 0.9 / unit.sqrt()) * pit)
            })
        }
        E::Texturizer => {
            let period = (unit * 2.4).max(3.0);
            c.map(|x, y, p| {
                let turn = |v: usize| v as f32 / period * std::f32::consts::PI;
                let (a, b) = (turn(x).sin(), turn(y).sin());
                // Threads go over and under each other.
                let over = (x as f32 / period) as i32 + (y as f32 / period) as i32;
                let thread = if over % 2 == 0 { a.abs() } else { b.abs() };
                p.map(|v| v * (0.8 + thread * 0.3) + 0.01)
            })
        }
        E::CrisscrossEtching => {
            let lines = [1.0, -1.0, 0.35, -0.35];
            c.map(|x, y, p| {
                let dark = 1.0 - light(p);
                let mut ink: f32 = 0.0;
                for (n, slope) in lines.into_iter().enumerate() {
                    // More directions of lines the darker it is
                    let level = 0.12 + n as f32 * 0.2;
                    if dark > level {
                        let line = strokes(x, y, slope, unit * 1.1, 20.0);
                        let share = ((dark - level) * 0.7).min(0.3);
                        ink = ink.max(((line + share - 0.72) * 5.0).clamp(0.0, 1.0));
                    }
                }
                let paper = p.map(|v| v * 0.45 + 0.55);
                mix(paper, p.map(|v| v * 0.4), ink * 0.85)
            })
        }
        E::PastelsSmooth => {
            let painted = c.painted((unit * 3.0).clamp(3.0, 7.0) as isize);
            painted.map(|x, y, p| {
                let chalk = strokes(x, y, -1.0, unit * 1.4, 8.0) - 0.5;
                let v = light(p);
                std::array::from_fn(|i| (v + (p[i] - v) * 1.25) * 0.88 + 0.1 + chalk * 0.12)
            })
        }
        _ => {
            // Plastic Wrap: folds shine where the light comes from the upper left.
            let soft = c.blurred((unit * 2.5) as usize);
            let far = (unit * 1.5).max(1.0) as isize;
            c.map(|x, y, p| {
                let (x, y) = (x as isize, y as isize);
                let fold = light(soft.at(x + far, y + far)) - light(soft.at(x - far, y - far));
                // Long folds that run down from the left
                let wave = |far: f32| {
                    let (x, y) = (x as f32 + far, y as f32 + far);
                    clouds(x + y * 0.8, (y - x * 0.7) * 0.25, unit * 16.0)
                };
                let bent = (wave(unit * 1.5) - wave(-unit * 1.5)) * 2.2;
                let shine = (fold * 3.0 + bent.powi(3) * 2.5 + bent * 0.25).clamp(-0.35, 0.8);
                p.map(|v| v * 0.92 + shine.max(0.0) * (1.0 - v) + shine.min(0.0) * v)
            })
        }
    }
}

/// Sees colours in the light of a lamp of this temperature; 6500 changes nothing.
fn warmth(kelvin: u16) -> [f32; 3] {
    let white = |kelvin: f32| {
        let t = kelvin / 100.0;
        let red = if t <= 66.0 {
            255.0
        } else {
            329.7 * (t - 60.0).powf(-0.1332)
        };
        let green = if t <= 66.0 {
            99.47 * t.ln() - 161.12
        } else {
            288.12 * (t - 60.0).powf(-0.0755)
        };
        let blue = if t >= 66.0 {
            255.0
        } else if t <= 19.0 {
            0.0
        } else {
            138.52 * (t - 10.0).ln() - 305.04
        };
        [red, green, blue].map(|v: f32| v.clamp(1.0, 255.0))
    };
    let (day, lamp) = (white(6500.0), white(f32::from(kelvin.clamp(1500, 12_000))));
    // A warmer setting makes the picture warmer.
    std::array::from_fn(|i| lamp[i] / day[i])
}

fn png(image: &RgbaImage) -> Result<Vec<u8>, PictureError> {
    let mut out = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .map_err(|e| PictureError::Damaged(e.to_string()))?;
    Ok(out)
}

/// Makes the picture that `source` describes from the original. The result is a PNG.
pub fn apply_effects(original: &[u8], source: &PictureSource) -> Result<Vec<u8>, PictureError> {
    let image = image::load_from_memory(original);
    let image = image.map_err(|e| PictureError::Damaged(e.to_string()))?;
    let mut c = Canvas::new(&image.to_rgba8());
    if c.pixels.is_empty() {
        return Err(PictureError::Unsupported);
    }
    if source.no_background {
        crate::background::remove(&mut c, &source.marks);
    }
    if source.saturation != 1000 || source.warmth != 6500 {
        let saturation = f32::from(source.saturation) / 1000.0;
        let tint = warmth(source.warmth);
        c = c.map(|_, _, p| {
            let grey = light(p);
            std::array::from_fn(|i| {
                let v = grey + (p[i] - grey) * saturation;
                if i < 3 { v * tint[i] } else { p[3] }
            })
        });
    }
    if source.sharpness != 0 {
        let amount = f32::from(source.sharpness) / 1000.0;
        let soft = c.blurred((c.w.min(c.h) / 400).max(1));
        // Going away from the soft copy sharpens.
        let amount = if amount > 0.0 { amount * 2.0 } else { amount };
        c = c.map(|x, y, p| mix(p, soft.pixels[y * soft.w + x], -amount));
    }
    if let Some(effect) = source.effect {
        c = artistic(&c, effect);
    }
    png(&c.image())
}

/// Makes a picture smaller for showing it with `width` by `height` pixels, without the parts cut
/// off at the left, top, right and bottom (thousandths). `None` if it would not get smaller.
pub fn compressed(
    original: &[u8],
    crop: [u16; 4],
    (width, height): (u32, u32),
) -> Option<(Vec<u8>, &'static str)> {
    let image = image::load_from_memory(original).ok()?;
    let (w, h) = (image.width(), image.height());
    let part = |side: u32, cut: u16| (f64::from(side) * f64::from(cut) / 1000.0).round() as u32;
    let (left, top) = (part(w, crop[0]), part(h, crop[1]));
    let kept_w = w.checked_sub(left + part(w, crop[2])).filter(|v| *v > 0)?;
    let kept_h = h.checked_sub(top + part(h, crop[3])).filter(|v| *v > 0)?;
    let mut image = image.crop_imm(left, top, kept_w, kept_h);
    if width < kept_w && height < kept_h {
        image = image.resize_exact(width.max(1), height.max(1), FilterType::CatmullRom);
    }
    let rgba = image.to_rgba8();
    let opaque = rgba.pixels().all(|p| p.0[3] == 255);
    let mut best = (png(&rgba).ok()?, "png");
    if opaque {
        let mut jpeg = Vec::new();
        let encoder = JpegEncoder::new_with_quality(&mut jpeg, 85);
        let encoded = image.to_rgb8().write_with_encoder(encoder);
        if encoded.is_ok() && jpeg.len() * 10 < best.0.len() * 9 {
            best = (jpeg, "jpeg");
        }
    }
    let cropped = crop != [0; 4];
    (cropped || best.0.len() < original.len()).then_some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A red disc on a white wall.
    fn disc() -> Vec<u8> {
        let image = RgbaImage::from_fn(80, 60, |x, y| {
            let far = (f64::from(x) - 40.0).hypot(f64::from(y) - 30.0);
            image::Rgba(if far < 18.0 {
                [200, 30, 30, 255]
            } else {
                [250, 250, 248, 255]
            })
        });
        png(&image).unwrap()
    }

    fn changed(edit: impl Fn(&mut PictureSource)) -> RgbaImage {
        let mut source = PictureSource::new("a.png".into());
        edit(&mut source);
        let out = apply_effects(&disc(), &source).unwrap();
        image::load_from_memory(&out).unwrap().to_rgba8()
    }

    #[test]
    fn effects_have_one_number_each() {
        let mut numbers = ArtisticEffect::ALL.map(|(e, _)| e as usize).to_vec();
        numbers.sort_unstable();
        assert_eq!(numbers, (0..22).collect::<Vec<_>>());
        assert_eq!(ArtisticEffect::GlowEdges as usize, 12, "as in older files");
    }

    #[test]
    fn the_background_goes_and_the_subject_stays() {
        let out = changed(|s| s.no_background = true);
        assert_eq!(out.get_pixel(3, 3).0[3], 0);
        assert_eq!(out.get_pixel(40, 30).0, [200, 30, 30, 255]);
    }

    #[test]
    fn colours_follow_saturation_and_warmth() {
        let grey = changed(|s| s.saturation = 0).get_pixel(40, 30).0;
        assert_eq!((grey[0], grey[1]), (grey[1], grey[2]));
        let warm = changed(|s| s.warmth = 3000).get_pixel(3, 3).0;
        let cold = changed(|s| s.warmth = 11_000).get_pixel(3, 3).0;
        assert!(warm[2] < warm[0] && cold[0] < cold[2], "{warm:?} {cold:?}");
        assert_eq!(changed(|_| {}).get_pixel(40, 30).0, [200, 30, 30, 255]);
    }

    #[test]
    fn every_effect_changes_the_picture_and_keeps_its_size() {
        let photo = RgbaImage::from_fn(80, 60, |x, y| {
            let wave = ((x * y) as f32 / 40.0).sin() * 60.0;
            let v = |base: u32| (base as f32 + wave).clamp(0.0, 255.0) as u8;
            image::Rgba([v(x * 3), v(y * 4), v(120), 255])
        });
        let changed = |effect| {
            let source = PictureSource {
                effect,
                ..PictureSource::new("a.png".into())
            };
            let out = apply_effects(&png(&photo).unwrap(), &source).unwrap();
            image::load_from_memory(&out).unwrap().to_rgba8()
        };
        let plain = changed(None);
        for (effect, name) in ArtisticEffect::ALL {
            let out = changed(Some(effect));
            assert_eq!(out.dimensions(), (80, 60), "{name}");
            assert!(out != plain, "{name} changes nothing");
        }
    }

    #[test]
    fn compressing_cuts_and_shrinks() {
        let (small, _) = compressed(&disc(), [250, 0, 250, 0], (20, 30)).unwrap();
        let small = image::load_from_memory(&small).unwrap();
        assert_eq!((small.width(), small.height()), (20, 30));
        // Nothing to gain
        assert!(compressed(&disc(), [0; 4], (80, 60)).is_none_or(|(b, _)| b.len() < disc().len()));
    }
}
