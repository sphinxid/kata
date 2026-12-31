//! Finds the background of a picture: everything like the colours at the edges that can be reached
//! from there, corrected by the lines that the user draws.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

use image::RgbaImage;
use image::imageops::{FilterType, resize};
use kata_layout::BackgroundMark;

use crate::picture::PictureError;
use crate::picture_effects::{Canvas, Pixel};

/// Large pictures are looked at in this size.
const LARGEST: u32 = 900;
/// How far a line reaches. Going through the whole width of one colour costs `ACROSS`.
const REACH: u32 = 1_000;
const ACROSS: f32 = 2_500.0;
/// What a complete change of colour costs
const CHANGE: f32 = 9_000.0;

/// What is background, for a picture of `w` by `h` pixels.
struct Mask {
    w: usize,
    h: usize,
    gone: Vec<bool>,
}

fn difference(a: Pixel, b: Pixel) -> f32 {
    let d = |i: usize| (a[i] - b[i]) * (a[i] - b[i]);
    (d(0) + d(1) + d(2)).sqrt()
}

fn neighbours(i: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % w, i / w);
    let left = (x > 0).then(|| i - 1);
    let right = (x + 1 < w).then_some(i + 1);
    let up = (y > 0).then(|| i - w);
    let down = (y + 1 < h).then_some(i + w);
    [left, right, up, down].into_iter().flatten()
}

fn from_the_edges(smooth: &Canvas) -> Vec<bool> {
    let (w, h) = (smooth.w, smooth.h);
    // The few colours that make up most of the edge
    let edge = (0..w)
        .flat_map(|x| [x, (h - 1) * w + x])
        .chain((0..h).flat_map(|y| [y * w, y * w + w - 1]));
    let mut colors: Vec<(Pixel, usize)> = Vec::new();
    let mut length = 0;
    for i in edge.clone() {
        let p = smooth.pixels[i];
        length += 1;
        if let Some((_, count)) = colors.iter_mut().find(|(c, _)| difference(*c, p) < 0.12) {
            *count += 1;
        } else if colors.len() < 64 {
            colors.push((p, 1));
        }
    }
    colors.retain(|(_, count)| *count * 12 > length);
    let like = |p: Pixel, reach: f32| colors.iter().any(|(c, _)| difference(*c, p) < reach);

    let mut gone = vec![false; w * h];
    let mut queue: VecDeque<usize> = VecDeque::new();
    for i in edge {
        if !gone[i] && like(smooth.pixels[i], 0.16) {
            gone[i] = true;
            queue.push_back(i);
        }
    }
    while let Some(i) = queue.pop_front() {
        let here = smooth.pixels[i];
        for n in neighbours(i, w, h) {
            let p = smooth.pixels[n];
            // Slow changes such as a sky are followed, but not far from the first colour.
            if !gone[n] && (like(p, 0.16) || (difference(here, p) < 0.02 && like(p, 0.35))) {
                gone[n] = true;
                queue.push_back(n);
            }
        }
    }
    gone
}

/// The pixels under a line.
fn under(mark: &BackgroundMark, w: usize, h: usize) -> Vec<usize> {
    let place = |[x, y]: [u16; 2]| {
        let at = |v: u16, len: usize| f32::from(v.min(10_000)) / 10_000.0 * (len - 1) as f32;
        (at(x, w), at(y, h))
    };
    let wide = (w.max(h) as f32 / 250.0).max(1.0);
    let mut out = Vec::new();
    let mut dot = |x: f32, y: f32| {
        let range = |v: f32, len: usize| {
            let from = (v - wide).ceil().max(0.0) as usize;
            from..=((v + wide).floor().max(0.0) as usize).min(len - 1)
        };
        for py in range(y, h) {
            for px in range(x, w) {
                if (px as f32 - x).hypot(py as f32 - y) <= wide {
                    out.push(py * w + px);
                }
            }
        }
    };
    let mut points = mark.points.iter().map(|p| place(*p));
    let Some(mut last) = points.next() else {
        return out;
    };
    dot(last.0, last.1);
    for next in points {
        let (dx, dy) = (next.0 - last.0, next.1 - last.1);
        let steps = (dx.hypot(dy) / wide).ceil().max(1.0);
        for n in 1..=steps as usize {
            let t = n as f32 / steps;
            dot(last.0 + dx * t, last.1 + dy * t);
        }
        last = next;
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Every pixel near a line gets what the nearest line says. Edges in the picture are far to go.
fn correct(c: &Canvas, marks: &[BackgroundMark], gone: &mut [bool]) {
    let (w, h) = (c.w, c.h);
    // Under lines, the last one counts.
    let mut fixed: Vec<Option<bool>> = vec![None; w * h];
    for mark in marks {
        for i in under(mark, w, h) {
            fixed[i] = Some(!mark.keep);
        }
    }
    let mut cost = vec![u32::MAX; w * h];
    let mut heap = BinaryHeap::new();
    for (i, own) in fixed.iter().enumerate() {
        if let Some(own) = own {
            cost[i] = 0;
            gone[i] = *own;
            heap.push(Reverse((0_u32, i)));
        }
    }
    let step = ACROSS / w.max(h) as f32;
    while let Some(Reverse((far, i))) = heap.pop() {
        if far > cost[i] {
            continue;
        }
        for n in neighbours(i, w, h) {
            let change = difference(c.pixels[i], c.pixels[n]);
            // Noise is no edge.
            let next = far + (step + (change - 0.03).max(0.0) * CHANGE).ceil() as u32;
            if next < cost[n] && next <= REACH {
                cost[n] = next;
                gone[n] = gone[i];
                heap.push(Reverse((next, n)));
            }
        }
    }
}

fn find(c: &Canvas, marks: &[BackgroundMark]) -> Mask {
    let smooth = c.blurred(1);
    let mut gone = from_the_edges(&smooth);
    if !marks.is_empty() {
        // Soft edges would leave a rim that belongs to no line.
        correct(c, marks, &mut gone);
    }
    drop_rims(c.w, c.h, marks, &mut gone);
    Mask {
        w: c.w,
        h: c.h,
        gone,
    }
}

/// Mixed colours between two parts of the background are like neither of them. What is left of
/// them is no wider than two pixels.
fn drop_rims(w: usize, h: usize, marks: &[BackgroundMark], gone: &mut [bool]) {
    if w < 50 || h < 50 {
        return;
    }
    let mut wide = vec![false; w * h];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            let block = [i - w, i, i + w].map(|m| [m - 1, m, m + 1]);
            if block.iter().flatten().all(|n| !gone[*n]) {
                for n in block.into_iter().flatten() {
                    wide[n] = true;
                }
            }
        }
    }
    for i in marks.iter().filter(|m| m.keep).flat_map(|m| under(m, w, h)) {
        wide[i] = true;
    }
    for (gone, wide) in gone.iter_mut().zip(wide) {
        *gone |= !wide;
    }
}

fn smaller(image: &RgbaImage) -> Option<Canvas> {
    let longest = image.width().max(image.height());
    (longest > LARGEST).then(|| {
        let side = |v: u32| (v * LARGEST / longest).max(1);
        let (w, h) = (side(image.width()), side(image.height()));
        Canvas::new(&resize(image, w, h, FilterType::Triangle))
    })
}

/// Makes the background see-through.
pub(crate) fn remove(c: &mut Canvas, marks: &[BackgroundMark]) {
    let small = smaller(&c.image());
    let mask = find(small.as_ref().unwrap_or(c), marks);
    // Soft edges look better than a staircase.
    let soft = Canvas {
        w: mask.w,
        h: mask.h,
        pixels: mask
            .gone
            .iter()
            .map(|g| [if *g { 0.0 } else { 1.0 }; 4])
            .collect(),
    }
    .blurred(1);
    let (w, h) = (c.w, c.h);
    let scale = [mask.w as f32 / w as f32, mask.h as f32 / h as f32];
    for (i, p) in c.pixels.iter_mut().enumerate() {
        let kept = if small.is_none() {
            if mask.gone[i] {
                p[3] = 0.0;
                continue;
            }
            soft.pixels[i][0]
        } else {
            // Between the four nearest pixels of the smaller picture
            let at = |v: usize, scale: f32| ((v as f32 + 0.5) * scale - 0.5).max(0.0);
            let (x, y) = (at(i % w, scale[0]), at(i / w, scale[1]));
            let (tx, ty) = (x.fract(), y.fract());
            let v = |dx: isize, dy: isize| soft.at(x as isize + dx, y as isize + dy)[0];
            let upper = v(0, 0) + (v(1, 0) - v(0, 0)) * tx;
            let lower = v(0, 1) + (v(1, 1) - v(0, 1)) * tx;
            upper + (lower - upper) * ty
        };
        p[3] *= ((kept - 0.4) / 0.6).clamp(0.0, 1.0);
    }
}

/// Where the background is, as pieces of rows: the row, its start and its end. There are `rows`
/// rows, and starts and ends are in ten-thousandths of the width.
pub fn background_rows(
    original: &[u8],
    marks: &[BackgroundMark],
    rows: usize,
) -> Result<Vec<(usize, u16, u16)>, PictureError> {
    let image = image::load_from_memory(original);
    let image = image.map_err(|e| PictureError::Damaged(e.to_string()))?;
    let image = image.to_rgba8();
    if image.width() == 0 || image.height() == 0 {
        return Err(PictureError::Unsupported);
    }
    let mask = find(
        &smaller(&image).unwrap_or_else(|| Canvas::new(&image)),
        marks,
    );
    let mut out = Vec::new();
    let share = |x: usize| (x * 10_000 / mask.w) as u16;
    for row in 0..rows {
        let y = (row * 2 + 1) * mask.h / (rows * 2);
        let line = &mask.gone[y * mask.w..(y + 1) * mask.w];
        let mut start = None;
        for x in 0..=mask.w {
            let gone = line.get(x).copied().unwrap_or(false);
            match (gone, start) {
                (true, None) => start = Some(x),
                (false, Some(from)) => {
                    out.push((row, share(from), share(x)));
                    start = None;
                }
                _ => {}
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A white shirt with a red tie in front of a white wall, with a grey box at the side.
    fn portrait(side: u32) -> Canvas {
        let s = side as f32 / 100.0;
        Canvas::new(&RgbaImage::from_fn(side, side, |x, y| {
            let (x, y) = (x as f32 / s, y as f32 / s);
            let inside = |l: f32, t: f32, r: f32, b: f32| x >= l && x < r && y >= t && y < b;
            image::Rgba(if inside(45.0, 40.0, 55.0, 80.0) {
                [190, 20, 20, 255]
            } else if inside(30.0, 30.0, 32.0, 90.0)
                || inside(68.0, 30.0, 70.0, 90.0)
                || inside(30.0, 88.0, 70.0, 90.0)
            {
                // The outline of the shirt is open at the top.
                [120, 120, 130, 255]
            } else if inside(80.0, 40.0, 92.0, 60.0) {
                [90, 90, 90, 255]
            } else {
                [250, 250, 250, 255]
            })
        }))
    }

    fn opacity(c: &Canvas, x: usize, y: usize) -> f32 {
        let side = c.w;
        c.pixels[(y * side / 100) * side + x * side / 100][3]
    }

    #[test]
    fn lines_correct_what_was_found() {
        for side in [100, 1_000] {
            let mut plain = portrait(side);
            remove(&mut plain, &[]);
            assert!(opacity(&plain, 38, 60) < 0.01, "the shirt is like the wall");
            assert!(opacity(&plain, 50, 60) > 0.99, "the tie is not");
            assert!(opacity(&plain, 86, 50) > 0.99, "nor is the box");

            let line = |keep, points: &[[u16; 2]]| BackgroundMark {
                keep,
                points: points.to_vec(),
            };
            let marks = [
                line(true, &[[3_800, 4_500], [3_800, 8_000]]),
                line(true, &[[6_200, 4_500], [6_200, 8_000]]),
                line(false, &[[8_600, 4_500], [8_600, 5_500]]),
            ];
            let mut better = portrait(side);
            remove(&mut better, &marks);
            assert!(opacity(&better, 36, 60) > 0.99, "the shirt is back");
            assert!(opacity(&better, 86, 50) < 0.01, "the box is gone");
            assert!(opacity(&better, 10, 60) < 0.01, "the wall stays away");
        }
    }

    #[test]
    fn odd_lines_and_sizes_do_no_harm() {
        for (w, h) in [(1, 1), (1, 40), (40, 1), (2_000, 3)] {
            let mut c = Canvas::new(&RgbaImage::from_pixel(w, h, image::Rgba([9, 9, 9, 255])));
            let marks = [
                BackgroundMark {
                    keep: true,
                    points: vec![[u16::MAX, 0], [0, u16::MAX]],
                },
                BackgroundMark {
                    keep: false,
                    points: Vec::new(),
                },
            ];
            remove(&mut c, &marks);
            assert_eq!(c.pixels.len(), (w * h) as usize);
        }
    }

    #[test]
    fn rows_say_where_the_background_is() {
        let bytes = {
            let mut out = std::io::Cursor::new(Vec::new());
            let image = portrait(100).image();
            image.write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        let rows = background_rows(&bytes, &[], 10).unwrap();
        let sixth: Vec<_> = rows.iter().filter(|r| r.0 == 5).collect();
        assert_eq!(sixth.first().map(|r| r.1), Some(0));
        assert!(
            sixth.iter().all(|r| !(r.1 < 5_000 && r.2 > 5_000)),
            "{sixth:?}"
        );
        assert!(background_rows(b"no picture", &[], 10).is_err());
    }
}
