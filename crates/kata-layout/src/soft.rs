//! Masks of shapes with soft edges. Screen and PDF show the same picture of them.

use crate::display::{PathOp, SoftKind, SoftShape};
use crate::geometry::{Step, flatten};

pub fn to_steps(path: &[PathOp]) -> Vec<Step> {
    let p = |v: [i32; 2]| (f64::from(v[0]), f64::from(v[1]));
    path.iter()
        .map(|op| match *op {
            PathOp::Move(at) => Step::Move(p(at).0, p(at).1),
            PathOp::Line(at) => Step::Line(p(at).0, p(at).1),
            PathOp::Cubic(v) => Step::Cubic(v.map(f64::from)),
            PathOp::Close => Step::Close,
        })
        .collect()
}

/// How much of the colour is in each pixel, row by row.
pub struct SoftMask {
    /// Left, top, width and height on the page, in EMU.
    pub frame: [f64; 4],
    pub width: u32,
    pub height: u32,
    pub alpha: Vec<u8>,
}

impl SoftMask {
    /// RGBA pixels in the colour of the shape.
    pub fn pixels(&self, shape: &SoftShape) -> Vec<u8> {
        let c = shape.color;
        let one = |a: &u8| [c.r, c.g, c.b, (u16::from(*a) * u16::from(c.a) / 255) as u8];
        self.alpha.iter().flat_map(one).collect()
    }
}

/// `None` for a shape without any size.
pub fn soft_mask(shape: &SoftShape) -> Option<SoftMask> {
    const MOST_PIXELS: f64 = 480.0;
    let blur = f64::from(shape.blur.max(0));
    let steps = to_steps(&shape.path);
    let rough = flatten(&steps, 20_000.0);
    let mut bounds = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for (x, y) in rough.iter().flatten() {
        bounds = [
            bounds[0].min(*x),
            bounds[1].min(*y),
            bounds[2].max(*x),
            bounds[3].max(*y),
        ];
    }
    if bounds[0] > bounds[2] {
        return None;
    }
    let half = f64::from(shape.line) / 2.0;
    let (w, h) = (bounds[2] - bounds[0], bounds[3] - bounds[1]);
    let pixel = (blur / 6.0)
        .max((w.max(h) + 2.0 * blur) / MOST_PIXELS)
        .max(100.0);
    let pad = blur + half + 2.0 * pixel;
    let (left, top) = (bounds[0] - pad, bounds[1] - pad);
    let width = ((w + 2.0 * pad) / pixel).ceil() as usize;
    let height = ((h + 2.0 * pad) / pixel).ceil() as usize;

    let mut lines = flatten(&steps, pixel / 2.0);
    for (x, y) in lines.iter_mut().flatten() {
        *x = (*x - left) / pixel;
        *y = (*y - top) / pixel;
    }
    let polygons = if shape.line > 0 {
        outline_of_line(&lines, (half / pixel).max(0.35))
    } else {
        lines
    };
    let mut mask = fill(&polygons, width, height);
    let radius = (blur / pixel / 3.0).round() as usize;
    for _ in 0..3 {
        mask = blur_rows(&mask, width, radius);
        mask = blur_columns(&mask, width, radius);
    }
    let alpha = mask.iter().map(|m| {
        let shown = match shape.kind {
            SoftKind::Shadow => *m,
            SoftKind::Glow => m * 2.0,
            SoftKind::Inner => 1.0 - m,
            SoftKind::Edge => m * 2.0 - 1.0,
        };
        (shown.clamp(0.0, 1.0) * 255.0).round() as u8
    });
    Some(SoftMask {
        frame: [left, top, width as f64 * pixel, height as f64 * pixel],
        width: width as u32,
        height: height as u32,
        alpha: alpha.collect(),
    })
}

/// Pieces that together cover a line of this half width, all turning the same way.
fn outline_of_line(lines: &[Vec<(f64, f64)>], half: f64) -> Vec<Vec<(f64, f64)>> {
    let mut out = Vec::new();
    for line in lines {
        for pair in line.windows(2) {
            let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
            let length = (x1 - x0).hypot(y1 - y0);
            if length < 1e-9 {
                continue;
            }
            let (nx, ny) = ((y1 - y0) / length * half, (x0 - x1) / length * half);
            out.push(vec![
                (x0 + nx, y0 + ny),
                (x1 + nx, y1 + ny),
                (x1 - nx, y1 - ny),
                (x0 - nx, y0 - ny),
                (x0 + nx, y0 + ny),
            ]);
        }
        for (x, y) in line {
            let corner = |n: u32| {
                let (sin, cos) = (f64::from(n) * std::f64::consts::FRAC_PI_4).sin_cos();
                (x + half * cos, y + half * sin)
            };
            out.push((0..=8).map(corner).collect());
        }
    }
    out
}

/// Coverage of polygons, with everything they go around filled.
fn fill(polygons: &[Vec<(f64, f64)>], width: usize, height: usize) -> Vec<f32> {
    const ROWS: usize = 4;
    let mut crossings: Vec<Vec<(f64, i32)>> = vec![Vec::new(); height * ROWS];
    for polygon in polygons {
        let closing = polygon.last().copied().zip(polygon.first().copied());
        let sides = polygon.windows(2).map(|p| (p[0], p[1])).chain(closing);
        for ((x0, y0), (x1, y1)) in sides {
            let (top, bottom) = (y0.min(y1), y0.max(y1));
            let row = |y: f64| (y * ROWS as f64 - 0.5).ceil().max(0.0) as usize;
            for n in row(top)..row(bottom).min(crossings.len()) {
                let y = (n as f64 + 0.5) / ROWS as f64;
                let x = x0 + (x1 - x0) * (y - y0) / (y1 - y0);
                crossings[n].push((x, if y1 > y0 { 1 } else { -1 }));
            }
        }
    }
    let mut mask = vec![0.0_f32; width * height];
    for (n, row) in crossings.iter_mut().enumerate() {
        row.sort_by(|a, b| a.0.total_cmp(&b.0));
        let line = &mut mask[n / ROWS * width..(n / ROWS + 1) * width];
        let mut winding = 0;
        for pair in 0..row.len().saturating_sub(1) {
            winding += row[pair].1;
            if winding == 0 {
                continue;
            }
            let from = row[pair].0.clamp(0.0, width as f64);
            let to = row[pair + 1].0.clamp(0.0, width as f64);
            for (x, px) in line.iter_mut().enumerate().skip(from as usize) {
                let covered = to.min(x as f64 + 1.0) - from.max(x as f64);
                if covered <= 0.0 {
                    break;
                }
                *px += covered as f32 / ROWS as f32;
            }
        }
    }
    mask
}

fn blur_line(
    line: impl Iterator<Item = f32> + Clone,
    radius: usize,
    mut put: impl FnMut(usize, f32),
) {
    let count = (2 * radius + 1) as f32;
    let padding = std::iter::repeat_n(0.0, radius);
    let ahead = line.clone().skip(radius).chain(padding);
    let behind = std::iter::repeat_n(0.0, radius + 1).chain(line.clone());
    let mut sum: f32 = line.take(radius).sum();
    for (n, (coming, going)) in ahead.zip(behind).enumerate() {
        sum += coming - going;
        put(n, sum / count);
    }
}

fn blur_rows(mask: &[f32], width: usize, radius: usize) -> Vec<f32> {
    let mut out = vec![0.0; mask.len()];
    for (from, to) in mask.chunks(width).zip(out.chunks_mut(width)) {
        blur_line(from.iter().copied(), radius, |n, v| to[n] = v);
    }
    out
}

fn blur_columns(mask: &[f32], width: usize, radius: usize) -> Vec<f32> {
    let mut out = vec![0.0; mask.len()];
    for x in 0..width {
        let column = mask.iter().skip(x).step_by(width).copied();
        blur_line(column, radius, |n, v| out[n * width + x] = v);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use kata_primitives::Color;

    fn square(kind: SoftKind, line: i32) -> SoftMask {
        let path = vec![
            PathOp::Move([0, 0]),
            PathOp::Line([600_000, 0]),
            PathOp::Line([600_000, 600_000]),
            PathOp::Line([0, 600_000]),
            PathOp::Close,
        ];
        let shape = SoftShape {
            path,
            line,
            kind,
            blur: 120_000,
            color: Color::BLACK,
        };
        soft_mask(&shape).unwrap()
    }

    fn at(mask: &SoftMask, x: f64, y: f64) -> f64 {
        let col = (x - mask.frame[0]) / mask.frame[2] * f64::from(mask.width);
        let row = (y - mask.frame[1]) / mask.frame[3] * f64::from(mask.height);
        f64::from(mask.alpha[row as usize * mask.width as usize + col as usize]) / 255.0
    }

    #[test]
    fn edges_fade_the_right_way() {
        let middle = 300_000.0;
        let shadow = square(SoftKind::Shadow, 0);
        assert!(at(&shadow, middle, middle) > 0.98);
        assert!((at(&shadow, 0.0, middle) - 0.5).abs() < 0.12);
        assert!(at(&shadow, -130_000.0, middle) < 0.02);
        let glow = square(SoftKind::Glow, 0);
        assert!(at(&glow, 10_000.0, middle) > 0.9);
        assert!(at(&glow, -130_000.0, middle) < 0.05);
        let edge = square(SoftKind::Edge, 0);
        assert!(at(&edge, 0.0, middle) < 0.2 && at(&edge, 200_000.0, middle) > 0.98);
        let inner = square(SoftKind::Inner, 0);
        assert!(at(&inner, middle, middle) < 0.02 && at(&inner, 5_000.0, middle) > 0.3);
        let line = square(SoftKind::Shadow, 200_000);
        assert!(at(&line, 0.0, middle) > 0.6 && at(&line, middle, middle) < 0.02);
    }
}
