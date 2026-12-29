//! Groups characters into words and words into rows, and finds columns of text.
use std::rc::Rc;

use kata_primitives::Color;

use super::content::{Char, PlacedImage, Rule};
use super::fonts::Face;
use super::tables::FoundTable;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Look {
    pub face: Rc<Face>,
    pub size: f64,
    pub color: Color,
    pub underline: bool,
    pub strike: bool,
    pub background: Option<Color>,
    pub link: Option<Rc<str>>,
    /// 1 above the line, -1 below it.
    pub script: i8,
    /// Extra distance between letters, in twentieths of a point.
    pub spacing: i32,
}

#[derive(Clone, Debug)]
pub(super) struct Word {
    pub x0: f64,
    pub x1: f64,
    pub pieces: Vec<(String, Look)>,
}

impl Word {
    pub fn text(&self) -> String {
        self.pieces.iter().map(|(t, _)| t.as_str()).collect()
    }
}

#[derive(Clone, Debug)]
pub(super) struct Row {
    pub y: f64,
    pub size: f64,
    pub words: Vec<Word>,
    pub right_to_left: bool,
}

impl Row {
    pub fn x0(&self) -> f64 {
        self.words.first().map_or(0.0, |w| w.x0)
    }

    pub fn x1(&self) -> f64 {
        self.words.last().map_or(0.0, |w| w.x1)
    }

    pub fn top(&self) -> f64 {
        self.y - self.size * 0.8
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.size * 0.2
    }

    pub fn text(&self) -> String {
        let words: Vec<String> = self.words.iter().map(Word::text).collect();
        words.join(" ")
    }
}

fn is_rtl(c: char) -> bool {
    matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
}

pub(super) fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x2_0000..=0x3_FFFF)
}

/// Baseline, size, and the characters with -1 for lowered and 1 for raised
type Merged = (f64, f64, Vec<(Char, i8)>);

pub(super) fn rows(mut chars: Vec<Char>) -> Vec<Row> {
    chars.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x0.total_cmp(&b.x0)));
    // Characters on the same baseline.
    let mut lines: Vec<(f64, f64, Vec<Char>)> = Vec::new();
    for c in chars {
        match lines.last_mut() {
            Some((y, size, line)) if c.y - *y < 0.15 * size.min(c.size) => {
                *size = size.max(c.size);
                line.push(c);
            }
            _ => lines.push((c.y, c.size, vec![c])),
        }
    }
    // Raised and lowered small text belongs to the line it touches.
    let mut merged: Vec<Merged> = Vec::new();
    let small = |a: f64, b: f64| a < 0.85 * b;
    let touches = |a: &[Char], b: &[(Char, i8)], reach: f64| {
        a.iter().filter(|c| !c.text.trim().is_empty()).any(|c| {
            b.iter()
                .any(|(o, _)| c.x0 < o.x1 + reach && c.x1 > o.x0 - reach)
        })
    };
    for (y, size, line) in lines {
        if let Some((py, psize, previous)) = merged.last_mut() {
            let distance = y - *py;
            if small(size, *psize)
                && distance < 0.35 * *psize
                && touches(&line, previous, 0.4 * *psize)
            {
                previous.extend(line.into_iter().map(|c| (c, -1)));
                continue;
            }
            if small(*psize, size) && distance < 0.6 * size && touches(&line, previous, 0.4 * size)
            {
                for (_, script) in previous.iter_mut() {
                    *script = 1;
                }
                previous.extend(line.into_iter().map(|c| (c, 0)));
                (*py, *psize) = (y, size);
                continue;
            }
        }
        merged.push((y, size, line.into_iter().map(|c| (c, 0)).collect()));
    }
    merged
        .into_iter()
        .filter_map(|(y, size, chars)| row(y, size, chars))
        .collect()
}

fn row(y: f64, size: f64, mut chars: Vec<(Char, i8)>) -> Option<Row> {
    chars.sort_by(|a, b| a.0.x0.total_cmp(&b.0.x0));
    let mut words: Vec<Word> = Vec::new();
    let mut space = true;
    let mut last: Option<(Rc<str>, f64)> = None;
    let spacing = letter_spacing(&chars);
    for ((c, script), spacing) in chars.into_iter().zip(spacing) {
        if c.text.trim().is_empty() {
            space = true;
            continue;
        }
        // Some programs print text twice to make it look bold.
        if let Some((text, x)) = &last
            && *text == c.text
            && (c.x0 - x).abs() < 0.12 * c.size
        {
            continue;
        }
        last = Some((Rc::clone(&c.text), c.x0));
        let look = Look {
            face: c.face,
            size: if script == 0 { c.size } else { size },
            color: c.color,
            underline: c.underline,
            strike: c.strike,
            background: c.background,
            link: c.link,
            script,
            spacing,
        };
        let gap = words.last().map_or(f64::INFINITY, |w| c.x0 - w.x1);
        let wide = if c.text.chars().next().is_some_and(is_cjk) {
            0.6
        } else {
            0.17 + (f64::from(spacing) / 20.0 / size).max(0.0)
        };
        match words.last_mut() {
            Some(word) if !(space && gap > 0.02 * size) && gap < wide * size => {
                word.x1 = word.x1.max(c.x1);
                match word.pieces.last_mut() {
                    Some((text, known)) if *known == look => text.push_str(&c.text),
                    _ => word.pieces.push((c.text.to_string(), look)),
                }
            }
            _ => words.push(Word {
                x0: c.x0,
                x1: c.x1,
                pieces: vec![(c.text.to_string(), look)],
            }),
        }
        space = c.text.ends_with(' ');
    }
    if words.is_empty() {
        return None;
    }
    let text: String = words.iter().map(Word::text).collect();
    let rtl = text.chars().filter(|c| is_rtl(*c)).count();
    let right_to_left = rtl * 2 > text.chars().filter(|c| c.is_alphabetic()).count();
    if right_to_left {
        // Stored from left to right as seen; bring it back into reading order.
        for word in &mut words {
            if word.text().chars().any(is_rtl) {
                word.pieces.reverse();
                for (text, _) in &mut word.pieces {
                    *text = text.chars().rev().collect();
                }
            }
        }
    }
    Some(Row {
        y,
        size,
        words,
        right_to_left,
    })
}

/// Finds letters that are set wider or closer than usual, by the same distance everywhere.
fn letter_spacing(chars: &[(Char, i8)]) -> Vec<i32> {
    let mut out = vec![0; chars.len()];
    let blank = |c: &Char| c.text.trim().is_empty();
    let mut start = 0;
    while start < chars.len() {
        let first = &chars[start].0;
        let same = |(c, script): &&(Char, i8)| {
            blank(c)
                || *script == chars[start].1
                    && c.face == first.face
                    && c.color == first.color
                    && (c.size - first.size).abs() < 0.1
        };
        let count = chars[start..].iter().take_while(same).count().max(1);
        let part = &chars[start..start + count];
        let mut gaps: Vec<f64> = part
            .windows(2)
            .filter(|w| !blank(&w[0].0) && !blank(&w[1].0))
            .filter(|w| {
                !w[0]
                    .0
                    .text
                    .chars()
                    .chain(w[1].0.text.chars())
                    .any(|c| is_rtl(c) || is_cjk(c))
            })
            .map(|w| w[1].0.x0 - w[0].0.x1)
            // What is further apart belongs to another word.
            .filter(|gap| *gap < 0.5 * first.size && *gap > -0.3 * first.size)
            .collect();
        gaps.sort_by(f64::total_cmp);
        if let Some(usual) = gaps.get(gaps.len() / 2).copied()
            && gaps.len() >= 2
            && usual.abs() >= 0.2_f64.max(0.012 * first.size)
        {
            let near = |gap: &&f64| (**gap - usual).abs() < 0.025 * first.size;
            let even = gaps.iter().filter(near).count();
            // Without spaces in the file, single letters may as well be words.
            let letters = part
                .iter()
                .filter(|(c, _)| c.text.chars().any(char::is_alphabetic));
            let sure = usual < 0.15 * first.size
                || gaps.len() >= 5 && letters.count() * 10 >= part.len() * 7;
            if even * 5 >= gaps.len() * 4 && sure {
                out[start..start + count].fill((usual * 20.0).round() as i32);
            }
        }
        start += count;
    }
    out
}

#[derive(Clone)]
pub(super) enum Element {
    Row(Row),
    Table(FoundTable),
    Image(PlacedImage),
    Rule(Rule),
}

impl Element {
    pub fn top(&self) -> f64 {
        match self {
            Self::Row(r) => r.top(),
            Self::Table(t) => t.bounds.y0,
            Self::Image(i) => i.bounds.y0,
            Self::Rule(r) => r.at,
        }
    }

    pub fn bottom(&self) -> f64 {
        match self {
            Self::Row(r) => r.bottom(),
            Self::Table(t) => t.bounds.y1,
            Self::Image(i) => i.bounds.y1,
            Self::Rule(r) => r.at,
        }
    }

    fn extents(&self) -> Vec<(f64, f64)> {
        match self {
            Self::Row(r) => r.words.iter().map(|w| (w.x0, w.x1)).collect(),
            Self::Table(t) => vec![(t.bounds.x0, t.bounds.x1)],
            Self::Image(i) => vec![(i.bounds.x0, i.bounds.x1)],
            Self::Rule(r) => vec![(r.from, r.to)],
        }
    }
}

/// Consecutive elements that share a column layout.
pub(super) struct Band {
    /// Left and right edge of each column and what is in it.
    pub columns: Vec<(f64, f64, Vec<Element>)>,
}

/// Splits a page into parts with one or several columns.
pub(super) fn bands(elements: Vec<Element>) -> Vec<Band> {
    let left = elements
        .iter()
        .flat_map(Element::extents)
        .map(|e| e.0)
        .fold(f64::INFINITY, f64::min);
    let right = elements
        .iter()
        .flat_map(Element::extents)
        .map(|e| e.1)
        .fold(f64::NEG_INFINITY, f64::max);
    let mut out: Vec<Band> = Vec::new();
    let mut rest = elements;
    let mut plain = Vec::new();
    while !rest.is_empty() {
        if let Some((count, edges)) = columns_at_start(&rest, left, right) {
            if !plain.is_empty() {
                out.push(Band {
                    columns: vec![(left, right, std::mem::take(&mut plain))],
                });
            }
            let tail = rest.split_off(count);
            out.push(split(std::mem::replace(&mut rest, tail), &edges));
        } else {
            plain.push(rest.remove(0));
        }
    }
    if !plain.is_empty() {
        out.push(Band {
            columns: vec![(left, right, plain)],
        });
    }
    // Bands with the same columns are one: the text goes down each column to the end.
    let mut merged: Vec<Band> = Vec::new();
    for band in out {
        let same = merged.last().is_some_and(|last| {
            last.columns.len() == band.columns.len()
                && last
                    .columns
                    .iter()
                    .zip(&band.columns)
                    .all(|(a, b)| (a.0 - b.0).abs() < 20.0)
        });
        match merged.last_mut().filter(|_| same) {
            Some(last) => {
                for (known, more) in last.columns.iter_mut().zip(band.columns) {
                    known.0 = known.0.min(more.0);
                    known.1 = known.1.max(more.1);
                    known.2.extend(more.2);
                }
            }
            None => merged.push(band),
        }
    }
    end_paragraphs_above_columns(&mut merged);
    merged
}

fn columns_at_start(
    elements: &[Element],
    left: f64,
    right: f64,
) -> Option<(usize, Vec<(f64, f64)>)> {
    const GUTTER: f64 = 7.0;
    let mut free = vec![(left, right)];
    let mut best = None;
    for (i, element) in elements.iter().enumerate().take(400) {
        let gutter = if let Element::Row(r) = element {
            GUTTER.max(r.size * 0.8)
        } else {
            GUTTER
        };
        for (a, b) in element.extents() {
            free = free
                .into_iter()
                .flat_map(|(x0, x1)| {
                    if b <= x0 || a >= x1 {
                        vec![(x0, x1)]
                    } else {
                        vec![(x0, a), (b, x1)]
                    }
                })
                .filter(|(x0, x1)| x1 - x0 >= gutter)
                .collect();
        }
        if free.is_empty() {
            break;
        }
        if i >= 4 {
            // Of all ways to divide the page, the one with the clearest gutters.
            let gutter = |edges: &[(f64, f64)]| {
                edges
                    .windows(2)
                    .map(|w| w[1].0 - w[0].1)
                    .fold(f64::INFINITY, f64::min)
            };
            let found = (2..=4)
                .filter_map(|n| even_gaps(&free, n, left, right))
                .chain([free.clone()])
                .map(|gaps| edges(&elements[..=i], &gaps, left, right))
                .filter(|edges| is_prose(&elements[..=i], edges))
                .max_by(|a, b| gutter(a).total_cmp(&gutter(b)));
            if let Some(found) = found {
                best = Some((i + 1, found));
            }
        }
    }
    best
}

/// The gaps that divide the page into `count` columns of the same width. Text inside columns can
/// be aligned as well, as in a glossary, which leaves more gaps than there are columns.
fn even_gaps(free: &[(f64, f64)], count: usize, left: f64, right: f64) -> Option<Vec<(f64, f64)>> {
    let width = (right - left) / count as f64;
    (1..count)
        .map(|n| {
            let ideal = left + width * n as f64;
            let distance = |gap: &(f64, f64)| (gap.1 - ideal).abs().min((gap.0 - ideal).abs());
            free.iter()
                .copied()
                .filter(|gap| gap.0 > left && gap.1 < right)
                .min_by(|a, b| distance(a).total_cmp(&distance(b)))
                .filter(|gap| distance(gap) < width * 0.12)
        })
        .collect()
}

fn edges(elements: &[Element], free: &[(f64, f64)], left: f64, right: f64) -> Vec<(f64, f64)> {
    let mut edges = Vec::new();
    let mut start = left;
    for (a, b) in free {
        if *a > start {
            edges.push((start, *a));
        }
        start = *b;
    }
    if start < right {
        edges.push((start, right));
    }
    // The gutter ends where the text begins.
    for (x0, x1) in &mut edges {
        let inside = elements
            .iter()
            .flat_map(Element::extents)
            .filter(|(a, b)| f64::midpoint(*a, *b) > *x0 && f64::midpoint(*a, *b) < *x1);
        let (a, b) = inside.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), e| {
            (a.min(e.0), b.max(e.1))
        });
        if a < b {
            (*x0, *x1) = (a, b);
        }
    }
    edges
}

/// Tells columns of running text from the columns of a table.
fn is_prose(elements: &[Element], columns: &[(f64, f64)]) -> bool {
    if !(2..=4).contains(&columns.len()) {
        return false;
    }
    let widest = columns.iter().map(|(a, b)| b - a).fold(0.0, f64::max);
    // The cells of a table row stand on one line, columns of text go their own ways.
    let within = |row: &Row, column: &(f64, f64)| {
        row.words
            .iter()
            .any(|w| w.x0 >= column.0 - 0.5 && w.x1 <= column.1 + 0.5)
    };
    let mut rows = 0;
    let mut shared = 0;
    let mut lines = vec![0; columns.len()];
    for element in elements {
        if let Element::Row(row) = element {
            let mut used = 0;
            for (n, column) in lines.iter_mut().zip(columns) {
                if within(row, column) {
                    *n += 1;
                    used += 1;
                }
            }
            rows += 1;
            shared += usize::from(used > 1);
        }
    }
    let independent = shared * 2 < rows
        && lines.iter().all(|n| *n >= 8)
        && columns.iter().all(|(a, b)| b - a > widest * 0.7);
    independent
        || columns.iter().all(|(a, b)| {
            let width = b - a;
            let mut lines = 0;
            let mut words = 0;
            let mut filled = 0.0;
            for element in elements {
                let Element::Row(row) = element else {
                    continue;
                };
                let inside: Vec<_> = row
                    .words
                    .iter()
                    .filter(|w| w.x0 >= a - 0.5 && w.x1 <= b + 0.5)
                    .collect();
                if let (Some(first), Some(last)) = (inside.first(), inside.last()) {
                    lines += 1;
                    words += inside.len();
                    filled += (last.x1 - first.x0) / width;
                }
            }
            lines >= 5
                && width > widest * 0.5
                && words >= lines * 3
                && filled >= 0.6 * f64::from(lines as u32)
        })
}

fn split(elements: Vec<Element>, edges: &[(f64, f64)]) -> Band {
    let mut columns: Vec<(f64, f64, Vec<Element>)> =
        edges.iter().map(|(a, b)| (*a, *b, Vec::new())).collect();
    for element in elements {
        let nearest = |x: f64| {
            let distance = |(a, b): &(f64, f64)| (a - x).max(x - b).max(0.0);
            (0..edges.len())
                .min_by(|i, j| distance(&edges[*i]).total_cmp(&distance(&edges[*j])))
                .unwrap_or(0)
        };
        if let Element::Row(row) = element {
            let mut parts: Vec<Vec<Word>> = vec![Vec::new(); edges.len()];
            for word in row.words {
                parts[nearest(f64::midpoint(word.x0, word.x1))].push(word);
            }
            for (i, words) in parts.into_iter().enumerate().filter(|(_, w)| !w.is_empty()) {
                let size = words
                    .iter()
                    .flat_map(|w| &w.pieces)
                    .map(|(_, look)| look.size)
                    .fold(0.0, f64::max);
                columns[i].2.push(Element::Row(Row {
                    y: row.y,
                    size,
                    words,
                    right_to_left: row.right_to_left,
                }));
            }
        } else {
            let e = element.extents()[0];
            columns[nearest(f64::midpoint(e.0, e.1))].2.push(element);
        }
    }
    Band { columns }
}

/// The short last line of a paragraph over the whole width also fits into the first column. It
/// belongs to the paragraph if the other columns start further down.
fn end_paragraphs_above_columns(bands: &mut [Band]) {
    for i in 1..bands.len() {
        let (before, after) = bands.split_at_mut(i);
        let ([above], [first, others @ ..]) = (
            before[i - 1].columns.as_mut_slice(),
            after[0].columns.as_mut_slice(),
        ) else {
            continue;
        };
        let starts = others.iter().filter_map(|c| c.2.first());
        let start = starts.map(Element::top).fold(f64::INFINITY, f64::min);
        while let (Some(Element::Row(last)), Some(Element::Row(next))) =
            (above.2.last(), first.2.first())
            && first.2.len() > 1
            && next.bottom() < start
            && next.y - last.y < 1.6 * last.size
            && (next.size - last.size).abs() < 0.5
        {
            above.2.push(first.2.remove(0));
        }
    }
}
