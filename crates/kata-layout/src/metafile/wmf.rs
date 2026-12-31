//! The older metafiles (WMF). All numbers are short, and in most calls they are in reverse order.

use super::bitmap::{self, Mode, Place};
use super::emf::plain_fill;
use super::player::{
    Brush, Ends, Face, Object, Pen, Player, arc, color, corners, decode, ellipse, polygon,
    round_rect,
};
use super::{i16_at, u16_at, u32_at};
use crate::geometry::Step;

const KEY: u32 = 0x9AC6_CDD7;

pub(super) fn is_wmf(b: &[u8]) -> bool {
    u32_at(b, 0) == Some(KEY)
        || matches!(u16_at(b, 0), Some(1 | 2))
            && u16_at(b, 2) == Some(9)
            && matches!(u16_at(b, 4), Some(0x100 | 0x300))
}

/// Left, top, right and bottom, and units of an inch.
fn frame(b: &[u8]) -> Option<([f64; 4], f64)> {
    if u32_at(b, 0)? != KEY {
        return None;
    }
    let sides = [6, 8, 10, 12].map(|at| i16_at(b, at).unwrap_or(0.0));
    let inch = f64::from(u16_at(b, 14)?.max(1));
    let has_room = |a: f64, b: f64| (a - b).abs() >= 1.0;
    (has_room(sides[2], sides[0]) && has_room(sides[3], sides[1])).then_some((sides, inch))
}

pub(super) fn size(b: &[u8]) -> Option<(f64, f64)> {
    let ([l, t, r, d], inch) = frame(b)?;
    let points = |v: f64| v.abs() / inch * 72.0;
    Some((points(r - l), points(d - t)))
}

/// Kind, place in the file and the numbers of each record.
fn records(b: &[u8]) -> impl Iterator<Item = (u16, usize, &[u8])> {
    let head = if u32_at(b, 0) == Some(KEY) { 22 } else { 0 };
    let mut at = head + usize::from(u16_at(b, head + 2).unwrap_or(9)) * 2;
    std::iter::from_fn(move || {
        let size = (u32_at(b, at)? as usize).checked_mul(2)?;
        let kind = u16_at(b, at + 4)?;
        let start = at + 6;
        let end = at.checked_add(size.max(6))?.min(b.len());
        at = end;
        (kind != 0 && size >= 6).then(|| (kind, start, b.get(start..end).unwrap_or(&[])))
    })
}

/// Where the bitmap of such a record starts.
fn bitmap_at(kind: u16) -> Option<usize> {
    match kind {
        0x0940 => Some(16),
        0x0B41 => Some(20),
        0x0D33 => Some(18),
        0x0F43 => Some(22),
        _ => None,
    }
}

fn place(kind: u16, start: usize, r: &[u8]) -> Option<Place> {
    let at = bitmap_at(kind)?;
    let head = r.get(at..)?;
    let size = u32_at(head, 0)?;
    if size != 12 && !(40..=200).contains(&size) {
        return None;
    }
    let len = bitmap::head_len(head, false)?;
    Some(Place {
        head: start + at,
        head_len: len,
        bits: start + at + len,
        bits_len: head.len().checked_sub(len)?,
    })
}

pub(super) fn bitmaps(b: &[u8]) -> impl Iterator<Item = Place> {
    records(b).filter_map(|(kind, start, r)| place(kind, start, r))
}

/// The number `n` of a record.
fn number(r: &[u8], n: usize) -> Option<f64> {
    i16_at(r, n * 2)
}

/// Bottom, right, top and left from number `n`.
fn rect(r: &[u8], n: usize) -> Option<[f64; 4]> {
    let v = |k: usize| number(r, n + k);
    Some([v(3)?, v(2)?, v(1)?, v(0)?])
}

fn point(r: &[u8], n: usize) -> Option<(f64, f64)> {
    Some((number(r, n + 1)?, number(r, n)?))
}

fn points(r: &[u8], at: usize, count: usize) -> Vec<(f64, f64)> {
    let read = |n: usize| Some((i16_at(r, at + n * 4)?, i16_at(r, at + n * 4 + 2)?));
    (0..count.min(r.len() / 4)).map_while(read).collect()
}

pub(super) fn play(b: &[u8], p: &mut Player<'_>) {
    let [x, y, w, h] = p.frame;
    p.device = [w, 0.0, 0.0, h, x, y];
    p.state.map_mode = 8;
    let sides = frame(b).map_or([0.0, 0.0, 1000.0, 1000.0], |f| f.0);
    p.state.window = [sides[0], sides[1], sides[2] - sides[0], sides[3] - sides[1]];
    for (kind, start, r) in records(b) {
        // A record that ends too early draws nothing.
        let _ = record(kind, start, r, b, p);
    }
}

fn add(p: &mut Player<'_>, object: Object) {
    // Each new object gets the first free number.
    let free = (0..0x1_0000).find(|id| !p.objects.contains_key(id));
    if let Some(id) = free {
        p.objects.insert(id, object);
    }
}

fn record(kind: u16, start: usize, r: &[u8], file: &[u8], p: &mut Player<'_>) -> Option<()> {
    let first = u16_at(r, 0).map(u32::from);
    match kind {
        0x001E => p.save(),
        0x0127 => p.restore(number(r, 0)? as i32),
        0x0102 => p.state.opaque = first? == 2,
        0x0106 => p.state.winding = first? == 2,
        0x012E => p.state.align = first?,
        0x0201 => p.state.back_color = color(u32_at(r, 0)?),
        0x0209 => p.state.text_color = color(u32_at(r, 0)?),
        0x020B => (p.state.window[0], p.state.window[1]) = point(r, 0)?,
        0x020C => {
            let (w, h) = point(r, 0)?;
            if w != 0.0 && h != 0.0 {
                (p.state.window[2], p.state.window[3]) = (w, h);
            }
        }
        0x020F => {
            let (x, y) = point(r, 0)?;
            p.state.window[0] += x;
            p.state.window[1] += y;
        }
        0x0410 => {
            let v = |n| number(r, n).filter(|v| *v != 0.0);
            let (h, w) = (v(1)? / v(0)?, v(3)? / v(2)?);
            p.state.window[2] *= w;
            p.state.window[3] *= h;
        }
        0x0416 => p.clip_rect(rect(r, 0)?, false),
        0x012C => p.reset_clip(),
        0x012D => p.select_known(first?),
        0x01F0 => {
            p.objects.remove(&first?);
        }
        0x02FA => {
            let pen = Pen {
                style: first? & 0xF,
                width: number(r, 1)?.abs(),
                color: color(u32_at(r, 6)?),
            };
            add(p, Object::Pen(pen));
        }
        0x02FC => {
            let color = color(u32_at(r, 2)?);
            let brush = match first? {
                0 => Brush::Solid(color),
                2 => Brush::Hatch(color),
                _ => Brush::None,
            };
            add(p, Object::Brush(brush));
        }
        0x02FB => {
            let flag = |at: usize| r.get(at).is_some_and(|b| *b != 0);
            let name = r.get(18..)?;
            let end = name.iter().position(|b| *b == 0).unwrap_or(name.len());
            let charset = *r.get(13)?;
            let face = Face {
                height: number(r, 0)?,
                turned: number(r, 2)?,
                bold: number(r, 4)? >= 600.0,
                italic: flag(10),
                underline: flag(11),
                strike: flag(12),
                charset,
                // The name of a font with signs is in letters.
                name: decode(&name[..end], if charset == 2 { 0 } else { charset }),
            };
            add(p, Object::Font(face));
        }
        0x0142 | 0x01F9 | 0x00F7 | 0x06FF => {
            let mix = kata_primitives::Color::rgb(0xC0, 0xC0, 0xC0);
            add(
                p,
                if matches!(kind, 0x0142 | 0x01F9) {
                    Object::Brush(Brush::Solid(mix))
                } else {
                    Object::Other
                },
            );
        }
        0x0214 => p.move_to(point(r, 0)?),
        0x0213 => {
            let (x, y) = point(r, 0)?;
            p.draw_on(&[Step::Line(x, y)]);
        }
        0x0324 | 0x0325 => {
            let closed = kind == 0x0324;
            let steps = polygon(&points(r, 2, first? as usize), closed);
            p.draw(&steps, closed, true);
        }
        0x0538 => {
            let count = first? as usize;
            let mut at = 2 + count * 2;
            let mut steps = Vec::new();
            for n in 0..count {
                let size = usize::from(u16_at(r, 2 + n * 2)?);
                steps.extend(polygon(&points(r, at, size), true));
                at += size * 4;
            }
            p.draw(&steps, true, true);
        }
        0x0418 => p.draw(&ellipse(rect(r, 0)?), true, true),
        0x041B => p.draw(&corners(rect(r, 0)?), true, true),
        0x061C => {
            let (w, h) = point(r, 0)?;
            p.draw(&round_rect(rect(r, 2)?, w, h), true, true);
        }
        0x0817 | 0x081A | 0x0830 => {
            let ends = match kind {
                0x081A => Ends::Middle,
                0x0830 => Ends::Line,
                _ => Ends::Open,
            };
            let steps = arc(rect(r, 4)?, point(r, 2)?, point(r, 0)?, false, ends);
            p.draw(&steps, ends != Ends::Open, true);
        }
        0x041F => {
            let (x, y) = point(r, 2)?;
            p.fill_rect([x, y, x + 1.0, y + 1.0], color(u32_at(r, 0)?));
        }
        0x061D => {
            let (w, h) = point(r, 2)?;
            let (x, y) = point(r, 4)?;
            plain_fill(p, u32_at(r, 0)?, [x, y, x + w, y + h]);
        }
        0x0521 => {
            let count = first? as usize;
            let text = decode(r.get(2..2 + count)?, p.state.font.charset);
            let after = 1 + count.div_ceil(2);
            p.text(&text, point(r, after)?, &[]);
        }
        0x0A32 => {
            let at = point(r, 0)?;
            let count = usize::from(u16_at(r, 4)?);
            let options = u16_at(r, 6)?;
            let mut from = 8;
            if options & 6 != 0 {
                let side = |n: usize| i16_at(r, 8 + n * 2);
                let area = [side(0)?, side(1)?, side(2)?, side(3)?];
                if options & 2 != 0 {
                    p.fill_rect(area, p.state.back_color);
                }
                from = 16;
            }
            let text = decode(r.get(from..from + count)?, p.state.font.charset);
            let after = from + count.next_multiple_of(2);
            let steps: Vec<f64> = (0..count).map_while(|n| i16_at(r, after + n * 2)).collect();
            // Distances are for bytes, which can be fewer letters.
            let steps = if text.chars().count() == count {
                steps
            } else {
                Vec::new()
            };
            if !text.is_empty() {
                p.text(&text, at, &steps);
            }
        }
        0x0940 | 0x0B41 | 0x0D33 | 0x0F43 => blit(kind, start, r, file, p)?,
        _ => {}
    }
    Some(())
}

fn blit(kind: u16, start: usize, r: &[u8], file: &[u8], p: &mut Player<'_>) -> Option<()> {
    let operation = if kind == 0x0D33 {
        0x00CC_0020
    } else {
        u32_at(r, 0)?
    };
    let Some(place) = place(kind, start, r) else {
        // An unused number stands in front of the size.
        let n = if kind == 0x0940 { 5 } else { 7 };
        let ((w, h), (x, y)) = (point(r, n)?, point(r, n + 2)?);
        plain_fill(p, operation, [x, y, x + w, y + h]);
        return Some(());
    };
    // Where the part of the bitmap, its place and its sizes are
    let (part, from, size) = match kind {
        0x0940 => (None, 2, 4),
        0x0B41 => (Some(2), 4, 6),
        0x0D33 => (Some(5), 3, 5),
        _ => (Some(3), 5, 7),
    };
    let ((w, h), (x, y)) = (point(r, size)?, point(r, size + 2)?);
    let head = file.get(place.head..place.head.checked_add(place.head_len)?)?;
    let (all_w, all_h) = bitmap::dimensions(head)?;
    let (sx, sy) = point(r, from)?;
    let (sw, sh) = match part {
        Some(n) => point(r, n)?,
        None => (all_w - sx, all_h - sy),
    };
    let sy = if matches!(kind, 0x0D33 | 0x0F43) {
        all_h - sy - sh
    } else {
        sy
    };
    let share = |v: f64, all: f64| (v / all.max(1.0)).clamp(0.0, 1.0);
    let source = [
        share(sx, all_w),
        share(sy, all_h),
        share(sx + sw, all_w),
        share(sy + sh, all_h),
    ];
    p.bitmap(Mode::of(operation), [x, y, x + w, y + h], source);
    Some(())
}
