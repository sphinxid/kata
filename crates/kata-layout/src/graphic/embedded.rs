//! Draws embedded files and lines to sign on.

use kata_model::ThemeColorSlot;
use kata_model::graphic::{EmbeddedObject, SignatureLine};
use kata_model::shape::Tone;
use kata_model::workbook::Side;
use kata_primitives::{Color, Twip};

use super::sketch::{Hold, Ink, Sketch, rect_steps};
use crate::geometry::Step;

const GRID: Color = Color::rgb(0xD0, 0xD0, 0xD0);
const EDGE: Color = Color::rgb(0x8A, 0x8A, 0x8A);

fn dark(s: &Sketch<'_>) -> Color {
    s.color(&Tone::theme(ThemeColorSlot::Dark1))
}

pub(super) fn draw(s: &mut Sketch<'_>, object: &EmbeddedObject, frame: [f64; 4]) {
    if object.as_icon || object.cells.is_empty() {
        icon(s, object, frame);
    } else if object.view.places.len() == object.cells.len() && !object.view.widths.is_empty() {
        styled(s, object, frame);
    } else {
        sheet(s, object, frame);
    }
}

fn icon(s: &mut Sketch<'_>, object: &EmbeddedObject, [x, y, w, h]: [f64; 4]) {
    let tint = match object.kind() {
        "Spreadsheet" => Color::rgb(0x1D, 0x6F, 0x42),
        "Document" => Color::rgb(0x2B, 0x57, 0x9A),
        "Presentation" => Color::rgb(0xC4, 0x3E, 0x1C),
        "PDF" => Color::rgb(0xB3, 0x0B, 0x00),
        _ => Color::rgb(0x60, 0x60, 0x60),
    };
    let size = (h * 0.15).clamp(5.0, 11.0);
    let high = (h - size * 1.8).max(h * 0.4);
    let wide = high * 0.78;
    let left = x + (w - wide) / 2.0;
    let fold = high * 0.24;
    let page = [
        Step::Move(left, y + 1.0),
        Step::Line(left + wide - fold, y + 1.0),
        Step::Line(left + wide, y + fold),
        Step::Line(left + wide, y + high),
        Step::Line(left, y + high),
        Step::Close,
    ];
    s.fill(&page, Color::WHITE);
    s.stroke(&page, 0.75, EDGE);
    let corner = [
        Step::Move(left + wide - fold, y + 1.0),
        Step::Line(left + wide - fold, y + fold),
        Step::Line(left + wide, y + fold),
    ];
    s.stroke(&corner, 0.75, EDGE);
    let band = [
        left - wide * 0.12,
        y + high * 0.46,
        wide * 0.94,
        high * 0.34,
    ];
    s.fill(&rect_steps(band), tint);
    let end = object.extension().to_uppercase();
    let end = if end.is_empty() || end.len() > 5 {
        "FILE".to_string()
    } else {
        end
    };
    let ink = Ink {
        size: (high * 0.22).clamp(4.0, 24.0),
        bold: true,
        color: Color::WHITE,
    };
    let middle = (band[0] + band[2] / 2.0, band[1] + band[3] / 2.0);
    s.write(&end, middle, Hold::Middle, ink);
    let name = if object.file_name.is_empty() {
        object.kind()
    } else {
        &object.file_name
    };
    let name = s.fitted(name, w, size, false);
    let ink = Ink {
        size,
        bold: false,
        color: dark(s),
    };
    s.write(&name, (x + w / 2.0, y + h - size * 0.75), Hold::Middle, ink);
}

/// The lines between the columns or rows of a sheet, stretched to the room it has.
fn stops(sizes: &[Twip], start: f64, room: f64) -> Vec<f64> {
    let whole = sizes.iter().map(|t| f64::from(t.0)).sum::<f64>().max(1.0);
    let mut at = 0.0;
    let mut out = vec![start];
    for size in sizes {
        at += f64::from(size.0);
        out.push(start + room * at / whole);
    }
    out
}

/// A sheet as it looks in the program it was made with.
fn styled(s: &mut Sketch<'_>, object: &EmbeddedObject, [x, y, w, h]: [f64; 4]) {
    let view = &object.view;
    let (across, down) = (stops(&view.widths, x, w), stops(&view.heights, y, h));
    let whole = view.heights.iter().map(|t| f64::from(t.0)).sum::<f64>() / 20.0;
    let wide = view.widths.iter().map(|t| f64::from(t.0)).sum::<f64>() / 20.0;
    let factor = (h / whole.max(1.0)).min(w / wide.max(1.0));
    let (rows, columns) = (view.heights.len(), view.widths.len());
    let text = |r: usize, c: usize| {
        let row = object.cells.get(r).and_then(|row| row.get(c));
        row.map_or("", String::as_str)
    };
    let look = |r: usize, c: usize| {
        let place = view.places.get(r).and_then(|row| row.get(c));
        place.and_then(|p| view.looks.get(usize::from(*p)))
    };
    let merged = |r: usize, c: usize| {
        let holds = |m: &&[usize; 4]| (m[0]..=m[1]).contains(&r) && (m[2]..=m[3]).contains(&c);
        view.merged.iter().find(holds).copied()
    };
    s.fill(&rect_steps([x, y, w, h]), Color::WHITE);
    let mut cells = Vec::new();
    for r in 0..rows {
        for c in 0..columns {
            let [top, bottom, left, right] = match merged(r, c) {
                Some(m) if (m[0], m[2]) != (r, c) => continue,
                Some(m) => m,
                None => [r, r, c, c],
            };
            let (bottom, right) = (bottom.min(rows - 1), right.min(columns - 1));
            let frame = [
                across[left],
                down[top],
                across[right + 1] - across[left],
                down[bottom + 1] - down[top],
            ];
            cells.push((r, c, right, frame));
        }
    }
    for (r, c, _, frame) in &cells {
        if let Some(fill) = look(*r, *c).and_then(|l| l.fill) {
            s.fill(&rect_steps(*frame), fill);
        } else if view.lines {
            let [left, top, wide, high] = *frame;
            let (right, bottom) = (left + wide, top + high);
            if right < x + w - 0.1 {
                s.line((right, top), (right, bottom), 0.5, GRID);
            }
            if bottom < y + h - 0.1 {
                s.line((left, bottom), (right, bottom), 0.5, GRID);
            }
        }
    }
    let dark = dark(s);
    for (r, c, last, [left, top, wide, high]) in &cells {
        let (own, Some(look)) = (text(*r, *c), look(*r, *c)) else {
            continue;
        };
        if own.is_empty() {
            continue;
        }
        let face = s.face(&look.font, look.bold, look.italic);
        let size = f64::from(look.size.0) / 2.0 * factor;
        let ink = Ink {
            size,
            bold: look.bold,
            color: look.color.unwrap_or(dark),
        };
        let pad = 2.0 * factor;
        let room = wide - pad * 2.0;
        let is_number = !look.format.is_empty();
        let lines = if is_number && s.width_in(face, own, size) > room + pad {
            // A part of a number would be a wrong number.
            let count = (room / s.width_in(face, "#", size).max(0.1)).max(1.0);
            vec!["#".repeat(count as usize)]
        } else if look.wrap || own.contains('\n') {
            s.wrap(own, room, size, look.bold)
        } else {
            vec![own.to_string()]
        };
        // Long texts go on over empty cells.
        let is_free = |n: usize| text(*r, n).is_empty() && merged(*r, n).is_none();
        let (mut from, mut to) = (left + pad, left + wide - pad);
        if !is_number && !look.wrap && merged(*r, *c).is_none() {
            if look.side != Side::Right {
                let end = (last + 1..columns).take_while(|n| is_free(*n)).last();
                to = end.map_or(to, |n| across[n + 1] - pad);
            }
            if look.side != Side::Left {
                let start = (0..*c).rev().take_while(|n| is_free(*n)).last();
                from = start.map_or(from, |n| across[n] + pad);
            }
        }
        let (up, below) = s.reach(size, look.bold);
        let step = (up + below).max(size * 1.15);
        let first = top + high - pad * 0.5 - below - step * (lines.len() - 1) as f64;
        for (n, line) in lines.iter().enumerate() {
            let baseline = first + step * n as f64;
            if baseline < *top {
                continue;
            }
            let full = s.width_in(face, line, size);
            let mut at = match look.side {
                Side::Right => left + wide - pad - full,
                Side::Center => left + (wide - full) / 2.0,
                _ => left + pad,
            };
            // What has no room is cut off.
            let mut shown = String::new();
            let mut start = None;
            for letter in line.chars() {
                let next = at + s.width_in(face, letter.encode_utf8(&mut [0; 4]), size);
                if at >= from - 0.5 && next <= to + 0.5 {
                    start.get_or_insert(at);
                    shown.push(letter);
                }
                at = next;
            }
            let Some(start) = start else {
                continue;
            };
            s.put_in(face, &shown, (start, baseline), ink);
            let end = start + s.width_in(face, &shown, size);
            let thick = size * 0.06;
            if look.underline {
                let y = baseline + size * 0.12;
                s.line((start, y), (end, y), thick, ink.color);
            }
            if look.strike {
                let y = baseline - size * 0.28;
                s.line((start, y), (end, y), thick, ink.color);
            }
        }
    }
    for r in 0..rows {
        for c in 0..columns {
            let edges = look(r, c).map_or([None; 4], |l| l.edges);
            let inside = merged(r, c);
            let (left, top) = (across[c], down[r]);
            let (right, bottom) = (across[c + 1], down[r + 1]);
            let sides = [
                (
                    edges[0],
                    (left, top),
                    (left, bottom),
                    inside.map(|m| m[2] < c),
                ),
                (
                    edges[1],
                    (left, top),
                    (right, top),
                    inside.map(|m| m[0] < r),
                ),
                (
                    edges[2],
                    (right, top),
                    (right, bottom),
                    inside.map(|m| m[3] > c),
                ),
                (
                    edges[3],
                    (left, bottom),
                    (right, bottom),
                    inside.map(|m| m[1] > r),
                ),
            ];
            for (color, from, to, hidden) in sides {
                if let Some(color) = color.filter(|_| hidden != Some(true)) {
                    s.line(from, to, 0.75 * factor, color);
                }
            }
        }
    }
    if view.lines {
        s.stroke(&rect_steps([x, y, w, h]), 0.75, EDGE);
    }
}

fn sheet(s: &mut Sketch<'_>, object: &EmbeddedObject, [x, y, w, h]: [f64; 4]) {
    let (widths, _) = object.sheet_size();
    let whole: f64 = widths.iter().sum::<f64>().max(1.0);
    let factor = w / whole;
    let row = h / object.cells.len().max(1) as f64;
    let size = (row * 0.68).min(11.0 * factor).clamp(1.0, 60.0);
    s.fill(&rect_steps([x, y, w, h]), Color::WHITE);
    let ink = Ink {
        size,
        bold: false,
        color: dark(s),
    };
    let mut at = x;
    for (col, wide) in widths.iter().enumerate() {
        let wide = wide * factor;
        for (n, cells) in object.cells.iter().enumerate() {
            let Some(text) = cells.get(col).filter(|t| !t.is_empty()) else {
                continue;
            };
            let middle = y + (n as f64 + 0.5) * row;
            let pad = size * 0.25;
            let text = s.fitted(text, wide - pad * 2.0, size, false);
            if kata_model::graphic::chart::number(&cells[col]).is_some() {
                s.write(&text, (at + wide - pad, middle), Hold::End, ink);
            } else {
                s.write(&text, (at + pad, middle), Hold::Start, ink);
            }
        }
        at += wide;
        if col + 1 < widths.len() {
            s.line((at, y), (at, y + h), 0.5, GRID);
        }
    }
    for n in 1..object.cells.len() {
        let y = y + n as f64 * row;
        s.line((x, y), (x + w, y), 0.5, GRID);
    }
    s.stroke(&rect_steps([x, y, w, h]), 0.75, EDGE);
}

pub(super) fn draw_signature(s: &mut Sketch<'_>, line: &SignatureLine, [x, y, w, h]: [f64; 4]) {
    let color = dark(s);
    let ink = |size: f64| Ink {
        size,
        bold: false,
        color,
    };
    let rule = y + h * 0.55;
    let sign = (h * 0.18).clamp(6.0, 30.0);
    s.write(
        "X",
        (x + w * 0.02, rule - sign * 0.7),
        Hold::Start,
        ink(sign),
    );
    if let Some(signed) = &line.signed {
        let small = (h * 0.1).clamp(5.0, 13.0);
        if !signed.is_valid {
            let red = Ink {
                size: small,
                bold: true,
                color: Color::rgb(0xC0, 0x1C, 0x1C),
            };
            s.write(
                "Invalid signature",
                (x + w * 0.02, y + small),
                Hold::Start,
                red,
            );
        }
        if line.show_date
            && let Some(day) = kata_model::Moment::read(&signed.time)
        {
            let day = format!("{}/{}/{}", day.month, day.day, day.year);
            s.write(&day, (x + w * 0.98, y + small), Hold::End, ink(small));
        }
        let left = w * 0.04 + sign;
        let name = s.fitted(&signed.text, w * 0.98 - left, sign, false);
        s.write(&name, (x + left, rule - sign * 0.7), Hold::Start, ink(sign));
    }
    s.line((x, rule), (x + w, rule), 0.75, color);
    let size = (h * 0.11).clamp(5.0, 14.0);
    for (n, text) in [&line.signer, &line.title].into_iter().enumerate() {
        let text = s.fitted(text, w * 0.96, size, false);
        let middle = rule + size * (0.95 + n as f64 * 1.3);
        s.write(&text, (x + w * 0.02, middle), Hold::Start, ink(size));
    }
}
