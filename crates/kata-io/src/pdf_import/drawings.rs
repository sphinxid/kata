//! Turns what is drawn on a page, such as diagrams, charts and ornaments, into vector pictures.
//!
//! The pictures are enhanced metafiles (EMF), which stay sharp in any size and which other programs
//! can show, too.
use std::rc::Rc;

use kata_primitives::Color;

use super::content::{Char, PageItems, PlacedImage, Rect};
use super::fonts::Face;
use super::images::Picture;
use super::tables::FoundTable;

/// More steps than this in a page are not brought in.
const MAX_STEPS: usize = 400_000;
/// More pictures than this in a page become one.
const MAX_FIGURES: usize = 200;
/// Units of a picture in a point.
const FINE: f64 = 100.0;

#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) enum Step {
    Move((f64, f64)),
    Line((f64, f64)),
    Curve([(f64, f64); 3]),
    Close,
}

impl Step {
    fn points(&self) -> &[(f64, f64)] {
        match self {
            Self::Move(p) | Self::Line(p) => std::slice::from_ref(p),
            Self::Curve(all) => all,
            Self::Close => &[],
        }
    }
}

/// An outline that limits what is painted, and whether overlapping parts cut holes.
pub(super) type Outline = Rc<(Vec<Step>, bool)>;

/// Something painted, in the order of the page.
#[derive(Clone, Debug)]
pub(super) struct Painted {
    pub steps: Vec<Step>,
    pub bounds: Rect,
    pub fill: Option<Color>,
    pub even_odd: bool,
    pub stroke: Option<(Color, f64)>,
    pub clip: Option<Rect>,
    pub outlines: Vec<Outline>,
    /// More than boxes and lines, which can also belong to a table or to text.
    pub is_drawing: bool,
    pub order: usize,
}

struct Figure {
    bounds: Rect,
    /// Painted things that it consists of, besides what it has room for.
    parts: Vec<usize>,
}

fn grown(r: &Rect, by: f64) -> Rect {
    Rect {
        x0: r.x0 - by,
        y0: r.y0 - by,
        x1: r.x1 + by,
        y1: r.y1 + by,
    }
}

fn union(a: &Rect, b: &Rect) -> Rect {
    Rect {
        x0: a.x0.min(b.x0),
        y0: a.y0.min(b.y0),
        x1: a.x1.max(b.x1),
        y1: a.y1.max(b.y1),
    }
}

fn is_inside(a: &Rect, b: &Rect) -> bool {
    a.x0 >= b.x0 && a.y0 >= b.y0 && a.x1 <= b.x1 && a.y1 <= b.y1
}

fn middle(c: &Char) -> (f64, f64) {
    (f64::midpoint(c.x0, c.x1), c.y - c.size * 0.3)
}

/// Joins what touches.
fn figures(seeds: impl Iterator<Item = (usize, Rect)>) -> Vec<Figure> {
    let mut all: Vec<Figure> = Vec::new();
    for (n, bounds) in seeds {
        let mut one = Figure {
            bounds,
            parts: vec![n],
        };
        loop {
            let near = grown(&one.bounds, 4.0);
            let touching = all.iter().position(|f| near.common(&f.bounds).is_some());
            let Some(other) = touching else { break };
            let other = all.swap_remove(other);
            one.bounds = union(&one.bounds, &other.bounds);
            one.parts.extend(other.parts);
        }
        all.push(one);
        if all.len() > MAX_FIGURES {
            let mut parts = Vec::new();
            let mut bounds = bounds;
            for figure in all.drain(..) {
                bounds = union(&bounds, &figure.bounds);
                parts.extend(figure.parts);
            }
            all.push(Figure { bounds, parts });
        }
    }
    all
}

/// Whether the text in a figure is written over it, rather than being its labels.
fn is_prose(chars: &[&Char], bounds: &Rect) -> bool {
    let mut rows: Vec<(i64, f64, f64, usize)> = Vec::new();
    for c in chars {
        let y = c.y.round() as i64;
        match rows.iter_mut().find(|r| (r.0 - y).abs() <= 1) {
            Some(row) => {
                (row.1, row.2) = (row.1.min(c.x0), row.2.max(c.x1));
                row.3 += 1;
            }
            None => rows.push((y, c.x0, c.x1, 1)),
        }
    }
    // Full lines, and not only words here and there
    let full = |r: &&(i64, f64, f64, usize)| {
        let wide = r.2 - r.1;
        r.3 > 30 && wide > 150.0 && wide > 0.5 * bounds.width() && r.3 as f64 > wide / 9.0
    };
    rows.iter().filter(full).count() >= 2 || chars.len() > 1500
}

/// Takes the drawings out of a page that are more than boxes and lines.
pub(super) fn take_drawings(page: &mut PageItems, pictures: &mut Vec<Picture>) {
    let steps: usize = page.painted.iter().map(|p| p.steps.len()).sum();
    if steps > MAX_STEPS {
        page.drawings += 1;
        page.painted.clear();
        return;
    }
    let whole = Rect {
        x0: 0.0,
        y0: 0.0,
        x1: page.width,
        y1: page.height,
    };
    let seeds = page.painted.iter().enumerate().filter_map(|(n, p)| {
        let shows = p.stroke.is_some() || p.fill.is_some_and(|c| c != Color::WHITE);
        let bounds = p.bounds.common(&whole).filter(|_| p.is_drawing && shows)?;
        Some((n, bounds))
    });
    for mut figure in figures(seeds) {
        // Axes, frames and bars that touch it belong to it.
        loop {
            let near = grown(&figure.bounds, 1.0);
            let (w, h) = (near.width() * 2.0, near.height() * 2.0);
            let more = page.painted.iter().filter(|p| {
                !p.is_drawing
                    && p.bounds.width() <= w
                    && p.bounds.height() <= h
                    && near.common(&p.bounds).is_some()
            });
            let bounds = more.fold(figure.bounds, |all, p| union(&all, &p.bounds));
            if bounds == figure.bounds {
                break;
            }
            figure.bounds = bounds.common(&whole).unwrap_or(bounds);
            if is_inside(&whole, &grown(&figure.bounds, 1.0)) {
                break;
            }
        }
        let area = grown(&figure.bounds, 1.0);
        let inside = |c: &Char| {
            let (x, y) = middle(c);
            area.contains(x, y)
        };
        let labels: Vec<&Char> = page.chars.iter().filter(|c| inside(c)).collect();
        let turned = page.images.iter().any(|i| {
            i.degrees.abs() > 0.5 && area.common(&i.bounds).is_some_and(|r| r.width() > 1.0)
        });
        let written_over = !labels.is_empty()
            && (figure.parts.len() < 3 || turned || is_prose(&labels, &area))
            || page.hidden_text;
        if written_over {
            // Only the drawing itself, behind the text.
            let is_part = |p: &Painted| p.is_drawing;
            let kept = |n: usize, p: &Painted| is_part(p) && figure.parts.contains(&n);
            let parts: Vec<Painted> = (page.painted.iter().enumerate())
                .filter(|(n, p)| kept(*n, p))
                .map(|(_, p)| p.clone())
                .collect();
            add(page, pictures, figure.bounds, &parts, &[], &[], true);
            continue;
        }
        let (parts, rest) = std::mem::take(&mut page.painted)
            .into_iter()
            .partition(|p: &Painted| is_inside(&p.bounds, &area));
        page.painted = rest;
        let parts: Vec<Painted> = parts;
        let (labels, rest) = std::mem::take(&mut page.chars)
            .into_iter()
            .partition(|c| inside(c));
        page.chars = rest;
        let labels: Vec<Char> = labels;
        let (images, rest) = std::mem::take(&mut page.images)
            .into_iter()
            .partition(|i: &PlacedImage| is_inside(&i.bounds, &area));
        page.images = rest;
        let images: Vec<PlacedImage> = images;
        page.fills.retain(|(r, _)| !is_inside(r, &area));
        let level = |at: f64, from: f64, to: f64| Rect {
            x0: from,
            y0: at,
            x1: to,
            y1: at,
        };
        page.horizontal
            .retain(|r| !is_inside(&level(r.at, r.from, r.to), &area));
        page.vertical.retain(|r| {
            let r = Rect {
                x0: r.at,
                y0: r.from,
                x1: r.at,
                y1: r.to,
            };
            !is_inside(&r, &area)
        });
        let bounds = figure.bounds;
        add(page, pictures, bounds, &parts, &labels, &images, false);
    }
}

/// Puts colored areas and upright lines that belong to no table and no text behind the text.
pub(super) fn take_leftovers(
    page: &mut PageItems,
    tables: &[FoundTable],
    pictures: &mut Vec<Picture>,
) {
    let whole = Rect {
        x0: 0.0,
        y0: 0.0,
        x1: page.width,
        y1: page.height,
    };
    let in_table = |r: &Rect| {
        let (x, y) = (f64::midpoint(r.x0, r.x1), f64::midpoint(r.y0, r.y1));
        tables.iter().any(|t| grown(&t.bounds, 3.0).contains(x, y))
    };
    let has_text = |r: &Rect| {
        page.chars.iter().any(|c| {
            let (x, y) = middle(c);
            r.contains(x, y)
        })
    };
    let is_left = |p: &Painted| {
        let r = &p.bounds;
        if p.is_drawing || in_table(r) || is_inside(&whole, &grown(r, 3.0)) {
            return false;
        }
        let is_area = p.fill.is_some_and(|c| c != Color::WHITE)
            && r.width() > 3.05
            && r.height() > 3.05
            && !has_text(r);
        let thin = r.width() <= 3.05 && r.height() > 8.0;
        let is_line = thin && (p.fill.is_some_and(|c| c != Color::WHITE) || p.stroke.is_some());
        let is_frame = p.stroke.is_some() && r.width() > 8.0 && r.height() > 8.0;
        is_area || is_line || is_frame
    };
    let seeds = page.painted.iter().enumerate();
    let seeds = seeds.filter(|(_, p)| is_left(p)).map(|(n, p)| {
        let bounds = p.bounds.common(&whole).unwrap_or(p.bounds);
        (n, bounds)
    });
    for figure in figures(seeds) {
        let near = grown(&figure.bounds, 1.0);
        // Level lines that end at it, as those of a frame
        let level = |p: &Painted| {
            p.bounds.height() <= 3.05 && is_inside(&p.bounds, &near) && !in_table(&p.bounds)
        };
        let has_more = figure.parts.len() > 1 || figure.bounds.width() > 8.0;
        let parts: Vec<Painted> = (page.painted.iter().enumerate())
            .filter(|(n, p)| figure.parts.contains(n) || has_more && !p.is_drawing && level(p))
            .map(|(_, p)| p.clone())
            .collect();
        if has_more {
            page.horizontal
                .retain(|r| !(near.contains(r.from, r.at) && near.contains(r.to, r.at)));
        }
        add(page, pictures, figure.bounds, &parts, &[], &[], true);
    }
    page.painted.clear();
}

/// Text that does not run from left to right.
pub(super) fn take_turned_text(page: &mut PageItems, pictures: &mut Vec<Picture>) {
    for (angle, chars) in std::mem::take(&mut page.turned) {
        let (sin, cos) = f64::from(angle).to_radians().sin_cos();
        let mut chars = chars;
        chars.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x0.total_cmp(&b.x0)));
        let corners: Vec<(f64, f64)> = chars
            .iter()
            .flat_map(|c| {
                let (top, foot) = (c.y - c.size, c.y + c.size * 0.3);
                [(c.x0, top), (c.x1, top), (c.x0, foot), (c.x1, foot)]
            })
            .map(|(x, y)| (x * cos - y * sin, x * sin + y * cos))
            .collect();
        let bounds = Rect::around(&corners);
        if chars.len() > 20_000 || !(bounds.x0 + bounds.x1 + bounds.y0 + bounds.y1).is_finite() {
            continue;
        }
        let mut file = File::new(bounds);
        file.words(&chars, angle);
        let picture = file.finish();
        place(page, pictures, bounds, picture, true, &chars);
    }
}

fn add(
    page: &mut PageItems,
    pictures: &mut Vec<Picture>,
    bounds: Rect,
    parts: &[Painted],
    labels: &[Char],
    images: &[PlacedImage],
    behind: bool,
) {
    let widest = parts.iter().filter_map(|p| Some(p.stroke?.1));
    let room = (widest.fold(0.0, f64::max) / 2.0).clamp(0.5, 20.0);
    let bounds = grown(&bounds, room);
    let mut file = File::new(bounds);
    let mut images = images.iter().peekable();
    for part in parts {
        while let Some(image) = images.next_if(|i| i.order < part.order) {
            file.image(image, pictures);
        }
        file.path(part);
    }
    for image in images {
        file.image(image, pictures);
    }
    file.words(labels, 0);
    let picture = file.finish();
    place(page, pictures, bounds, picture, behind, labels);
}

fn place(
    page: &mut PageItems,
    pictures: &mut Vec<Picture>,
    bounds: Rect,
    picture: Vec<u8>,
    behind: bool,
    labels: &[Char],
) {
    let mut alt = String::new();
    let mut last: Option<&Char> = None;
    for c in labels {
        let apart = |p: &Char| (p.y - c.y).abs() > 0.5 * c.size || c.x0 - p.x1 > 0.15 * c.size;
        if last.is_some_and(apart) && !alt.ends_with(' ') {
            alt.push(' ');
        }
        alt.push_str(&c.text);
        last = Some(c);
    }
    pictures.push(Picture {
        bytes: picture,
        extension: "emf",
    });
    page.images.push(PlacedImage {
        picture: pictures.len() - 1,
        bounds,
        width: bounds.width(),
        height: bounds.height(),
        degrees: 0.0,
        flipped: false,
        crop: [0.0; 4],
        behind,
        alt: Rc::from(alt.trim()),
        order: 0,
    });
}

/// Writes a metafile.
struct File {
    bytes: Vec<u8>,
    records: u32,
    bounds: Rect,
    pen: Option<(Color, i32)>,
    brush: Option<Color>,
    font: Option<(Rc<Face>, i32, i32)>,
}

const PEN: u32 = 1;
const BRUSH: u32 = 2;
const FONT: u32 = 3;

fn paint(c: Color) -> u32 {
    u32::from_le_bytes([c.r, c.g, c.b, 0])
}

impl File {
    fn new(bounds: Rect) -> Self {
        let mut file = Self {
            bytes: vec![0; 88],
            records: 1,
            bounds,
            pen: None,
            brush: None,
            font: None,
        };
        // Sizes in the parts of a point, on a device with a hundred dots a millimeter
        file.numbers(17, &[8]);
        let (w, h) = (bounds.width(), bounds.height());
        file.numbers(9, &[(w * FINE) as i32, (h * FINE) as i32]);
        let (w, h) = file.dots();
        file.numbers(11, &[w, h]);
        file.numbers(18, &[1]);
        file.numbers(22, &[24]);
        file
    }

    /// Width and height in hundredths of a millimeter.
    fn dots(&self) -> (i32, i32) {
        let dots = |points: f64| (points / 72.0 * 2540.0).round().max(1.0) as i32;
        (dots(self.bounds.width()), dots(self.bounds.height()))
    }

    fn numbers(&mut self, kind: u32, all: &[i32]) {
        let bytes: Vec<u8> = all.iter().flat_map(|n| n.to_le_bytes()).collect();
        self.record(kind, &bytes);
    }

    fn record(&mut self, kind: u32, rest: &[u8]) {
        let len = rest.len().next_multiple_of(4);
        self.bytes.extend(kind.to_le_bytes());
        self.bytes.extend((len as u32 + 8).to_le_bytes());
        self.bytes.extend(rest);
        self.bytes.resize(self.bytes.len() + len - rest.len(), 0);
        self.records += 1;
    }

    fn point(&self, (x, y): (f64, f64)) -> [i32; 2] {
        let near = |v: f64| (v * FINE).round().clamp(-1e8, 1e8) as i32;
        [near(x - self.bounds.x0), near(y - self.bounds.y0)]
    }

    fn outline(&mut self, steps: &[Step]) {
        self.record(59, &[]);
        let mut rest = steps;
        while let Some(step) = rest.first() {
            // Steps of the same kind share a record.
            let alike = |s: &&Step| std::mem::discriminant(*s) == std::mem::discriminant(step);
            let count = rest.iter().take_while(alike).take(5000).count();
            let (now, later) = rest.split_at(count);
            rest = later;
            match step {
                Step::Move(_) => {
                    if let Some(Step::Move(p)) = now.last() {
                        let p = self.point(*p);
                        self.numbers(27, &p);
                    }
                }
                Step::Close => self.record(61, &[]),
                Step::Line(_) | Step::Curve(_) => {
                    let points = now.iter().flat_map(Step::points);
                    let points: Vec<i32> = points.flat_map(|p| self.point(*p)).collect();
                    let mut all = vec![0, 0, -1, -1, (points.len() / 2) as i32];
                    all.extend(points);
                    let is_line = matches!(step, Step::Line(_));
                    self.numbers(if is_line { 6 } else { 5 }, &all);
                }
            }
        }
        self.record(60, &[]);
    }

    fn select(&mut self, kind: u32, stock: u32, record: u32, about: &[u8]) {
        self.numbers(37, &[(0x8000_0000 | stock).cast_signed()]);
        self.numbers(40, &[kind as i32]);
        let mut all = kind.to_le_bytes().to_vec();
        all.extend(about);
        self.record(record, &all);
        self.numbers(37, &[kind as i32]);
    }

    fn use_pen(&mut self, color: Color, width: f64) {
        let width = ((width * FINE).round() as i32).max(1);
        if self.pen != Some((color, width)) {
            self.pen = Some((color, width));
            let mut about = [0_u32, width as u32, 0, paint(color)]
                .map(u32::to_le_bytes)
                .concat();
            about.truncate(16);
            self.select(PEN, 8, 38, &about);
        }
    }

    fn use_brush(&mut self, color: Color) {
        if self.brush != Some(color) {
            self.brush = Some(color);
            let about = [0_u32, paint(color), 0].map(u32::to_le_bytes).concat();
            self.select(BRUSH, 5, 39, &about);
        }
    }

    fn path(&mut self, part: &Painted) {
        let limits = part.clip.is_some() || !part.outlines.is_empty();
        if limits {
            self.record(33, &[]);
        }
        if let Some(clip) = part.clip {
            let half = part.stroke.map_or(0.0, |s| s.1 / 2.0);
            let clip = grown(&clip, half);
            let (a, b) = (
                self.point((clip.x0, clip.y0)),
                self.point((clip.x1, clip.y1)),
            );
            self.numbers(30, &[a, b].concat());
        }
        for outline in &part.outlines {
            self.numbers(19, &[if outline.1 { 1 } else { 2 }]);
            self.outline(&outline.0);
            self.numbers(67, &[1]);
        }
        if let Some(color) = part.fill {
            self.use_brush(color);
        }
        if let Some((color, width)) = part.stroke {
            self.use_pen(color, width);
        }
        self.numbers(19, &[if part.even_odd { 1 } else { 2 }]);
        self.outline(&part.steps);
        let kind = match (part.fill, part.stroke) {
            (Some(_), Some(_)) => 63,
            (Some(_), None) => 62,
            _ => 64,
        };
        self.numbers(kind, &[0, 0, -1, -1]);
        if limits {
            self.numbers(34, &[-1]);
            // The pen and the brush are those of before.
            (self.pen, self.brush) = (None, None);
        }
    }

    /// Puts a picture made of dots in its place.
    fn image(&mut self, image: &PlacedImage, pictures: &[Picture]) {
        const MOST: u32 = 4_000_000;
        let Some(picture) = pictures.get(image.picture) else {
            return;
        };
        let Ok(dots) = image::load_from_memory(&picture.bytes) else {
            return;
        };
        let mut dots = dots;
        if dots.width().saturating_mul(dots.height()) > MOST {
            dots = dots.thumbnail(2000, 2000);
        }
        let part = |share: f64, all: u32| (share * f64::from(all)).round() as u32;
        let [l, t, r, b] = image.crop;
        let (w, h) = (dots.width(), dots.height());
        let (x, y) = (part(l, w), part(t, h));
        let (w, h) = (
            w.saturating_sub(x + part(r, w)),
            h.saturating_sub(y + part(b, h)),
        );
        let dots = dots.crop_imm(x, y, w.max(1), h.max(1));
        let dots = if image.flipped { dots.flipv() } else { dots };
        let dots = dots.to_rgba8();
        let (w, h) = dots.dimensions();
        let row = (w as usize * 3).next_multiple_of(4);
        let mut bits = Vec::with_capacity(row * h as usize);
        for y in (0..h).rev() {
            for x in 0..w {
                let [r, g, b, a] = dots.get_pixel(x, y).0;
                let on_white = |v: u8| {
                    let (v, a) = (u32::from(v), u32::from(a));
                    ((v * a + 255 * (255 - a)) / 255) as u8
                };
                bits.extend([b, g, r].map(on_white));
            }
            bits.resize(bits.len().next_multiple_of(4), 0);
        }
        let from = self.point((image.bounds.x0, image.bounds.y0));
        let to = self.point((image.bounds.x1, image.bounds.y1));
        let (w, h) = (w as i32, h as i32);
        let head = [
            [0, 0, -1, -1, from[0], from[1], 0, 0, w, h, 80, 40].as_slice(),
            &[
                120,
                bits.len() as i32,
                0,
                0x00CC_0020,
                to[0] - from[0],
                to[1] - from[1],
            ],
            &[40, w, h, 1 | 24 << 16, 0, bits.len() as i32, 0, 0, 0, 0],
        ]
        .concat();
        let mut all: Vec<u8> = head.iter().flat_map(|n| n.to_le_bytes()).collect();
        all.extend(bits);
        self.record(81, &all);
    }

    fn use_font(&mut self, face: &Rc<Face>, size: f64, angle: i32) {
        let height = -((size * FINE).round() as i32).max(1);
        let wanted = (Rc::clone(face), height, angle);
        if self.font.as_ref() == Some(&wanted) {
            return;
        }
        self.font = Some(wanted);
        let turned = -angle * 10;
        let weight = if face.bold { 700 } else { 400 };
        let mut about: Vec<u8> = [height, 0, turned, turned, weight]
            .iter()
            .flat_map(|n| n.to_le_bytes())
            .collect();
        about.extend([u8::from(face.italic), 0, 0, 1, 0, 0, 0, 0]);
        let mut name: Vec<u16> = face.family.encode_utf16().take(31).collect();
        name.resize(32, 0);
        about.extend(name.iter().flat_map(|n| n.to_le_bytes()));
        // Full name, style, script and the fields after them
        about.resize(4 * 5 + 8 + 64 + 128 + 64 + 64 + 72, 0);
        self.select(FONT, 13, 82, &about);
    }

    fn words(&mut self, chars: &[Char], angle: i32) {
        let (sin, cos) = f64::from(angle).to_radians().sin_cos();
        let mut rest = chars;
        while let Some(first) = rest.first() {
            let goes_on = |pair: &[Char]| {
                let (a, b) = (&pair[0], &pair[1]);
                (a.y - b.y).abs() < 0.05
                    && (a.size - b.size).abs() < 0.05
                    && a.face == b.face
                    && a.color == b.color
                    && (-0.3..0.6).contains(&((b.x0 - a.x1) / a.size))
            };
            let count = 1 + rest.windows(2).take(500).take_while(|p| goes_on(p)).count();
            let (now, later) = rest.split_at(count);
            rest = later;
            let mut text: Vec<u16> = Vec::new();
            let mut steps: Vec<i32> = Vec::new();
            for (n, c) in now.iter().enumerate() {
                let next = now.get(n + 1).map_or(c.x1, |next| next.x0);
                let letters: Vec<char> = c.text.chars().collect();
                let step = ((next - c.x0) * FINE / letters.len().max(1) as f64).round() as i32;
                for letter in letters {
                    let mut units = [0; 2];
                    for (i, unit) in letter.encode_utf16(&mut units).iter().enumerate() {
                        text.push(*unit);
                        steps.push(if i == 0 { step } else { 0 });
                    }
                }
            }
            if String::from_utf16_lossy(&text).trim().is_empty() {
                continue;
            }
            self.use_font(&first.face, first.size, angle);
            self.numbers(24, &[paint(first.color).cast_signed()]);
            let (x, y) = (first.x0, first.y);
            let at = self.point((x * cos - y * sin, x * sin + y * cos));
            let words = (text.len() * 2).next_multiple_of(4);
            let head = [
                0,
                0,
                -1,
                -1,
                2,
                0,
                0,
                at[0],
                at[1],
                text.len() as i32,
                76,
                0,
                0,
                0,
                0,
                0,
                76 + words as i32,
            ];
            let mut all: Vec<u8> = head.iter().flat_map(|n| n.to_le_bytes()).collect();
            all.extend(text.iter().flat_map(|n| n.to_le_bytes()));
            all.resize(17 * 4 + words, 0);
            all.extend(steps.iter().flat_map(|n| n.to_le_bytes()));
            self.record(84, &all);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        self.numbers(14, &[0, 16, 20]);
        let (w, h) = self.dots();
        let head = [
            1,
            88,
            0,
            0,
            w,
            h,
            0,
            0,
            w,
            h,
            0x464D_4520,
            0x1_0000,
            self.bytes.len() as i32,
            self.records.cast_signed(),
            4,
            0,
            0,
            0,
            // A device of the size of a sheet
            21_000,
            29_700,
            210,
            297,
        ];
        let head: Vec<u8> = head.iter().flat_map(|n: &i32| n.to_le_bytes()).collect();
        self.bytes[..88].copy_from_slice(&head);
        self.bytes
    }
}
