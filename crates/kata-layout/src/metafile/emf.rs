//! Enhanced metafiles (EMF).

use kata_primitives::Color;

use super::bitmap::{self, Mode, Place};
use super::player::{
    Brush, Ends, Face, Object, Pen, Player, SAME, arc, both, color, corners, curves, ellipse,
    polygon, round_rect, sweep,
};
use super::{f32_at, i16_at, i32_at, u16_at, u32_at};
use crate::geometry::Step;

pub(super) fn is_emf(b: &[u8]) -> bool {
    u32_at(b, 0) == Some(1) && b.get(40..44) == Some(b" EMF")
}

/// The frame of the picture in hundredths of a millimeter.
fn frame(b: &[u8]) -> Option<[f64; 4]> {
    let [l, t, r, d] = rect(b, 24)?;
    if r > l && d > t {
        return Some([l, t, r, d]);
    }
    // Some programs only tell what they drew.
    let (sx, sy) = millimeters(b)?;
    let [l, t, r, d] = rect(b, 8)?;
    let out = [l * sx, t * sy, (r + 1.0) * sx, (d + 1.0) * sy].map(|v| v * 100.0);
    (out[2] > out[0] && out[3] > out[1]).then_some(out)
}

/// Millimeters of a unit of the device.
fn millimeters(b: &[u8]) -> Option<(f64, f64)> {
    let side = |at: usize| i32_at(b, at).filter(|v| *v > 0.0);
    Some((side(80)? / side(72)?, side(84)? / side(76)?))
}

pub(super) fn size(b: &[u8]) -> Option<(f64, f64)> {
    let [l, t, r, d] = frame(b)?;
    let points = |hundredths: f64| hundredths / 2540.0 * 72.0;
    Some((points(r - l), points(d - t)))
}

fn rect(b: &[u8], at: usize) -> Option<[f64; 4]> {
    Some([
        i32_at(b, at)?,
        i32_at(b, at + 4)?,
        i32_at(b, at + 8)?,
        i32_at(b, at + 12)?,
    ])
}

fn point(b: &[u8], at: usize) -> Option<(f64, f64)> {
    Some((i32_at(b, at)?, i32_at(b, at + 4)?))
}

/// Kind, place in the file and bytes of each record.
fn records(b: &[u8]) -> impl Iterator<Item = (u32, usize, &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let kind = u32_at(b, at)?;
        let size = u32_at(b, at + 4)? as usize;
        let start = at;
        let end = start.checked_add(size.max(8))?.min(b.len());
        at = end;
        (kind != 14 && size >= 8).then(|| (kind, start, &b[start..end]))
    })
}

/// Where the description of the bitmap in this kind of record is told.
fn bitmap_at(kind: u32) -> Option<usize> {
    match kind {
        76..=78 | 114 | 116 => Some(84),
        80 | 81 => Some(48),
        _ => None,
    }
}

fn place(kind: u32, start: usize, r: &[u8]) -> Option<Place> {
    let at = bitmap_at(kind)?;
    let part = |at: usize| u32_at(r, at).map(|v| v as usize);
    let place = Place {
        head: start + part(at)?,
        head_len: part(at + 4)?,
        bits: start + part(at + 8)?,
        bits_len: part(at + 12)?,
    };
    (place.head_len >= 12).then_some(place)
}

pub(super) fn bitmaps(b: &[u8]) -> impl Iterator<Item = Place> {
    records(b).filter_map(|(kind, start, r)| place(kind, start, r))
}

fn points(r: &[u8], at: usize, count: usize, short: bool) -> Vec<(f64, f64)> {
    let size = if short { 4 } else { 8 };
    let count = count.min(r.len() / size);
    let read = |n: usize| {
        let at = at + n * size;
        if short {
            Some((i16_at(r, at)?, i16_at(r, at + 2)?))
        } else {
            point(r, at)
        }
    };
    (0..count).map_while(read).collect()
}

/// The rectangles of a region.
fn region(r: &[u8], at: usize) -> Vec<[f64; 4]> {
    let count = u32_at(r, at + 8).unwrap_or(0) as usize;
    let first = at + u32_at(r, at).unwrap_or(32) as usize;
    (0..count.min(r.len() / 16))
        .map_while(|n| rect(r, first + n * 16))
        .collect()
}

pub(super) fn play(b: &[u8], p: &mut Player<'_>) {
    let (Some([l, t, r, d]), Some((mx, my))) = (frame(b), millimeters(b)) else {
        return;
    };
    let [x, y, w, h] = p.frame;
    let (sx, sy) = (w / (r - l) * mx * 100.0, h / (d - t) * my * 100.0);
    p.device = [sx, 0.0, 0.0, sy, x - l / (r - l) * w, y - t / (d - t) * h];
    p.millimeters = (mx, my);
    for (kind, start, r) in records(b) {
        // A record that ends too early draws nothing.
        let _ = record(kind, start, r, b, p);
    }
}

fn record(kind: u32, start: usize, r: &[u8], file: &[u8], p: &mut Player<'_>) -> Option<()> {
    let first = u32_at(r, 8);
    match kind {
        2..=6 | 85..=89 => {
            let short = kind >= 85;
            let count = u32_at(r, 24)? as usize;
            let points = points(r, 28, count, short);
            match if short { kind - 83 } else { kind } {
                2 => {
                    let start = points.first()?;
                    let mut steps = vec![Step::Move(start.0, start.1)];
                    steps.extend(curves(&points[1..]));
                    p.draw(&steps, false, true);
                }
                3 => p.draw(&polygon(&points, true), true, true),
                4 => p.draw(&polygon(&points, false), false, true),
                5 => p.draw_on(&curves(&points)),
                _ => {
                    let steps: Vec<Step> = points.iter().map(|q| Step::Line(q.0, q.1)).collect();
                    p.draw_on(&steps);
                }
            }
        }
        7 | 8 | 90 | 91 => {
            let closed = kind == 8 || kind == 91;
            let count = (u32_at(r, 24)? as usize).min(r.len() / 4);
            let mut at = 32 + count * 4;
            let mut steps = Vec::new();
            for n in 0..count {
                let size = u32_at(r, 32 + n * 4)? as usize;
                let all = points(r, at, size, kind >= 90);
                at += all.len() * if kind >= 90 { 4 } else { 8 };
                steps.extend(polygon(&all, closed));
            }
            p.draw(&steps, closed, true);
        }
        9 => (p.state.window[2], p.state.window[3]) = point(r, 8)?,
        10 => (p.state.window[0], p.state.window[1]) = point(r, 8)?,
        11 => (p.state.view[2], p.state.view[3]) = point(r, 8)?,
        12 => (p.state.view[0], p.state.view[1]) = point(r, 8)?,
        15 => {
            let (x, y) = point(r, 8)?;
            p.fill_rect([x, y, x + 1.0, y + 1.0], color(u32_at(r, 16)?));
        }
        17 => p.state.map_mode = first?,
        18 => p.state.opaque = first? == 2,
        19 => p.state.winding = first? == 2,
        22 => p.state.align = first?,
        24 => p.state.text_color = color(first?),
        25 => p.state.back_color = color(first?),
        27 => p.move_to(point(r, 8)?),
        30 => p.clip_rect(rect(r, 8)?, false),
        31 | 32 => {
            let (a, b) = (point(r, 8)?, point(r, 16)?);
            if a.1 != 0.0 && b.1 != 0.0 {
                let extent = if kind == 31 {
                    &mut p.state.view
                } else {
                    &mut p.state.window
                };
                extent[2] *= a.0 / a.1;
                extent[3] *= b.0 / b.1;
            }
        }
        33 => p.save(),
        34 => p.restore(first? as i32),
        35 | 36 => {
            let mut m = SAME;
            for (n, v) in m.iter_mut().enumerate() {
                *v = f32_at(r, 8 + n * 4)?;
            }
            let mode = if kind == 35 { 4 } else { u32_at(r, 32)? };
            p.state.world = match mode {
                1 => SAME,
                2 => both(m, p.state.world),
                3 => both(p.state.world, m),
                _ => m,
            };
        }
        37 => select(p, first?),
        38 => {
            let pen = Pen {
                style: u32_at(r, 12)? & 0xF,
                width: i32_at(r, 16)?.abs(),
                color: color(u32_at(r, 24)?),
            };
            p.objects.insert(first?, Object::Pen(pen));
        }
        39 => {
            let color = color(u32_at(r, 16)?);
            let brush = match u32_at(r, 12)? {
                0 => Brush::Solid(color),
                2 => Brush::Hatch(color),
                _ => Brush::None,
            };
            p.objects.insert(first?, Object::Brush(brush));
        }
        40 => {
            p.objects.remove(&first?);
        }
        41 => {
            let (x, y) = point(r, 8)?;
            let radius = f64::from(u32_at(r, 16)?);
            let angle = |at| f32_at(r, at).map(|v| -v.clamp(-3600.0, 3600.0).to_radians());
            let mut steps = sweep((x, y), (radius, radius), angle(20)?, angle(24)?);
            if let Some(Step::Move(x, y)) = steps.first().copied() {
                steps[0] = Step::Line(x, y);
            }
            p.draw_on(&steps);
        }
        42 => p.draw(&ellipse(rect(r, 8)?), true, true),
        43 => p.draw(&corners(rect(r, 8)?), true, true),
        44 => {
            let (w, h) = point(r, 24)?;
            p.draw(&round_rect(rect(r, 8)?, w, h), true, true);
        }
        45..=47 | 55 => {
            let ends = match kind {
                46 => Ends::Line,
                47 => Ends::Middle,
                _ => Ends::Open,
            };
            let clockwise = p.state.clockwise;
            let (from, to) = (point(r, 24)?, point(r, 32)?);
            let mut steps = arc(rect(r, 8)?, from, to, clockwise, ends);
            if kind == 55 {
                if let Step::Move(x, y) = steps[0] {
                    steps[0] = Step::Line(x, y);
                }
                p.draw_on(&steps);
            } else {
                p.draw(&steps, ends != Ends::Open, true);
            }
        }
        54 => {
            let (x, y) = point(r, 8)?;
            p.draw_on(&[Step::Line(x, y)]);
        }
        56 | 92 => {
            let count = u32_at(r, 24)? as usize;
            let all = points(r, 28, count, kind == 92);
            let types = r.get(28 + all.len() * if kind == 92 { 4 } else { 8 }..)?;
            let mut steps = Vec::new();
            let mut n = 0;
            while let (Some(q), Some(how)) = (all.get(n), types.get(n)) {
                match how & 6 {
                    6 => steps.push(Step::Move(q.0, q.1)),
                    4 => {
                        steps.extend(curves(all.get(n..n + 3)?));
                        n += 2;
                    }
                    _ => steps.push(Step::Line(q.0, q.1)),
                }
                if types.get(n)? & 1 != 0 {
                    steps.push(Step::Close);
                }
                n += 1;
            }
            if matches!(steps.first()?, Step::Move(..)) {
                p.draw(&steps, false, true);
            } else {
                p.draw_on(&steps);
            }
        }
        57 => p.state.clockwise = first? == 2,
        59 => p.begin_path(),
        60 => p.end_path(),
        61 => p.close_figure(),
        62 => p.draw_path(true, false),
        63 => p.draw_path(true, true),
        64 => p.draw_path(false, true),
        67 => p.clip_to_path(first? == 5),
        68 => p.drop_path(),
        71 | 74 => {
            let before = p.state.brush;
            if kind == 71 {
                select(p, u32_at(r, 28)?);
            }
            for part in region(r, if kind == 71 { 32 } else { 28 }) {
                p.draw(&corners(part), true, false);
            }
            p.state.brush = before;
        }
        75 => {
            let mode = u32_at(r, 12)?;
            if mode == 5 {
                p.reset_clip();
            }
            if first? >= 32 && matches!(mode, 1 | 5) {
                p.clip_rects(&region(r, 16));
            }
        }
        76..=78 | 80 | 81 | 114 | 116 => blit(kind, start, r, file, p)?,
        82 => {
            let flag = |at: usize| r.get(at).is_some_and(|b| *b != 0);
            let name = (0..32).map_while(|n| u16_at(r, 40 + n * 2).filter(|c| *c != 0));
            let face = Face {
                height: i32_at(r, 12)?,
                turned: i32_at(r, 20)?,
                bold: i32_at(r, 28)? >= 600.0,
                italic: flag(32),
                underline: flag(33),
                strike: flag(34),
                charset: *r.get(35)?,
                name: String::from_utf16_lossy(&name.collect::<Vec<_>>()),
            };
            p.objects.insert(first?, Object::Font(face));
        }
        83 | 84 => {
            let at = point(r, 36)?;
            let count = u32_at(r, 44)? as usize;
            let options = u32_at(r, 52)?;
            if options & 2 != 0 {
                p.fill_rect(rect(r, 56)?, p.state.back_color);
            }
            let from = u32_at(r, 48)? as usize;
            let text = words(
                r.get(from..)?,
                count,
                kind == 83,
                options,
                p.state.font.charset,
            );
            let from = u32_at(r, 72)? as usize;
            // Pairs tell the way down, too.
            let each = if options & 0x2000 == 0 { 4 } else { 8 };
            let steps: Vec<f64> = (0..count.min(r.len() / each))
                .filter(|_| from >= 76)
                .map_while(|n| i32_at(r, from + n * each))
                .collect();
            if !text.is_empty() {
                p.text(&text, at, &steps);
            }
        }
        93 | 94 => {
            let part = |at: usize| u32_at(r, at).map(|v| v as usize);
            let (head, bits) = (part(16)?, part(24)?);
            let head = r.get(head..head.checked_add(part(20)?)?)?;
            let bits = r.get(bits..bits.checked_add(part(28)?)?)?;
            let brush = average(head, bits).map_or(Brush::None, Brush::Solid);
            p.objects.insert(first?, Object::Brush(brush));
        }
        95 => {
            let style = u32_at(r, 28)?;
            let hollow = u32_at(r, 36)? == 1;
            // The width of a cosmetic pen is a dot of the device.
            let wide = style & 0xF_0000 != 0;
            let pen = Pen {
                style: if hollow { 5 } else { style & 0xF },
                width: if wide { i32_at(r, 32)?.abs() } else { 0.0 },
                color: color(u32_at(r, 40)?),
            };
            p.objects.insert(first?, Object::Pen(pen));
        }
        108 => {
            let at = point(r, 8)?;
            let count = u32_at(r, 16)? as usize;
            let options = u32_at(r, 20)?;
            let from = if options & 0x100 == 0 { 52 } else { 36 };
            let bytes = r.get(from..)?;
            let small = options & 0x200 != 0;
            let text = words(bytes, count, small, options, p.state.font.charset);
            p.text(&text, at, &[]);
        }
        118 => gradient(r, p)?,
        _ => {}
    }
    Some(())
}

/// Text with one or two bytes a letter, or numbers of glyphs.
fn words(b: &[u8], count: usize, one_byte: bool, options: u32, charset: u8) -> String {
    if one_byte {
        let bytes = &b[..count.min(b.len())];
        return super::player::decode(bytes, charset);
    }
    let units = (0..count.min(b.len() / 2)).map_while(|n| u16_at(b, n * 2));
    if options & 0x10 == 0 {
        return String::from_utf16_lossy(&units.collect::<Vec<_>>());
    }
    // In the fonts of Windows the first glyphs are the letters of ASCII in their order.
    let letter = |glyph: u16| match glyph {
        3..=97 => char::from_u32(u32::from(glyph) + 29).unwrap_or(' '),
        _ => ' ',
    };
    units.map(letter).collect()
}

/// One color in place of a pattern.
fn average(head: &[u8], bits: &[u8]) -> Option<Color> {
    let (pixels, ..) = bitmap::pixels(head, bits)?;
    let (all, _) = pixels.as_chunks::<4>();
    let mean = |n: usize| {
        let sum: u64 = all.iter().map(|p| u64::from(p[n])).sum();
        (sum / all.len().max(1) as u64) as u8
    };
    Some(Color::rgb(mean(0), mean(1), mean(2)))
}

pub(super) fn select(p: &mut Player<'_>, id: u32) {
    let Some(stock) = id.checked_sub(0x8000_0000) else {
        p.select_known(id);
        return;
    };
    let gray = |v: u8| Object::Brush(Brush::Solid(Color::rgb(v, v, v)));
    let pen = |style: u32, color: Color| {
        Object::Pen(Pen {
            style,
            width: 0.0,
            color,
        })
    };
    p.select(match stock {
        0 | 18 => gray(0xFF),
        1 => gray(0xC0),
        2 => gray(0x80),
        3 => gray(0x40),
        4 => gray(0),
        5 => Object::Brush(Brush::None),
        6 => pen(0, Color::WHITE),
        7 | 19 => pen(0, Color::BLACK),
        8 => pen(5, Color::BLACK),
        10..=17 => Object::Font(Face::default()),
        _ => Object::Other,
    });
}

/// Draws a bitmap, or only fills its place if it comes without one.
fn blit(kind: u32, start: usize, r: &[u8], file: &[u8], p: &mut Player<'_>) -> Option<()> {
    let (x, y) = point(r, 24)?;
    let from_lines = matches!(kind, 80 | 81);
    let (w, h) = match kind {
        80 => point(r, 40)?,
        81 => point(r, 72)?,
        _ => point(r, 32)?,
    };
    let target = [x, y, x + w, y + h];
    let operation = match kind {
        81 => u32_at(r, 68)?,
        80 | 114 | 116 => 0x00CC_0020,
        _ => u32_at(r, 40)?,
    };
    let Some(place) = place(kind, start, r) else {
        plain_fill(p, operation, target);
        return Some(());
    };
    let mode = if kind == 114 && r.get(43) == Some(&1) {
        Some(Mode::Alpha)
    } else {
        Mode::of(operation)
    };
    let head = file.get(place.head..place.head.checked_add(place.head_len)?)?;
    let (all_w, all_h) = bitmap::dimensions(head)?;
    let (sx, sy) = if from_lines {
        point(r, 32)?
    } else {
        point(r, 44)?
    };
    let (sw, sh) = match kind {
        80 | 81 => point(r, 40)?,
        77 | 114 | 116 => point(r, 100)?,
        _ => (all_w - sx, all_h - sy),
    };
    // The lines of the pixels are counted from the bottom.
    let sy = if from_lines { all_h - sy - sh } else { sy };
    let share = |v: f64, all: f64| (v / all.max(1.0)).clamp(0.0, 1.0);
    let source = [
        share(sx, all_w),
        share(sy, all_h),
        share(sx + sw, all_w),
        share(sy + sh, all_h),
    ];
    p.bitmap(mode, target, source);
    Some(())
}

/// What the operations do that need no bitmap.
pub(super) fn plain_fill(p: &mut Player<'_>, operation: u32, target: [f64; 4]) {
    match operation {
        0x00F0_0021 => p.draw(&corners(target), true, false),
        0x0000_0042 => p.fill_rect(target, Color::BLACK),
        0x00FF_0062 => p.fill_rect(target, Color::WHITE),
        _ => {}
    }
}

fn gradient(r: &[u8], p: &mut Player<'_>) -> Option<()> {
    let count = (u32_at(r, 24)? as usize).min(r.len() / 16);
    let shapes = (u32_at(r, 28)? as usize).min(r.len() / 8);
    let mode = u32_at(r, 32)?;
    let corner = |n: u32| {
        let at = 36 + n as usize * 16;
        let part = |k: usize| u16_at(r, at + 8 + k * 2).map(|v| (v >> 8) as u8);
        Some((point(r, at)?, Color::rgb(part(0)?, part(1)?, part(2)?)))
    };
    let each = if mode == 2 { 12 } else { 8 };
    for n in 0..shapes {
        let at = 36 + count * 16 + n * each;
        let (a, b) = (corner(u32_at(r, at)?)?, corner(u32_at(r, at + 4)?)?);
        if mode == 2 {
            let c = corner(u32_at(r, at + 8)?)?;
            let mix = |f: fn(&Color) -> u8| {
                let sum: u16 = [a.1, b.1, c.1].iter().map(|v| u16::from(f(v))).sum();
                (sum / 3) as u8
            };
            let before = p.state.brush;
            p.state.brush = Brush::Solid(Color::rgb(mix(|c| c.r), mix(|c| c.g), mix(|c| c.b)));
            p.draw(&polygon(&[a.0, b.0, c.0], true), true, false);
            p.state.brush = before;
        } else {
            let rect = [a.0.0, a.0.1, b.0.0, b.0.1];
            p.gradient(rect, (a.1, b.1), mode == 1);
        }
    }
    Some(())
}
