//! Draws a diagram by the description its layout has in `layouts.txt`.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use super::arrange::{
    Branch, Frame, LARGEST, Maker, UPWARDS, centered, emu, fit, inside, lent, owned, polygon,
    text_width,
};
use super::diagram::DiagramNode;
use super::layouts::{Between, Len, Part, Recipe, What};
use crate::shape::{
    ArrowHead, CustomGeometry, CustomPath, Fill, Geometry, Line, LineEnd, PathStep, Tone,
};
use crate::style::ThemeColorSlot;

/// The place of an entry.
struct Cell<'a> {
    frame: Frame,
    branch: &'a Branch,
    n: usize,
    count: usize,
    /// How far it is to the next one.
    step: f64,
    /// Where it is on a ring or a slice of it: from, to, both in radians.
    arc: (f64, f64),
    /// The hole in the circle of a slice, as a share of its radius.
    hole: f64,
    /// Drawn the other way around, across and down.
    turned: [bool; 2],
}

impl Cell<'_> {
    /// A frame in it, turned with the cell.
    fn place(&self, lens: &[Len; 4]) -> Frame {
        let [x, y, w, h] = self.frame;
        let len = |n: usize| lens[n].of(if n.is_multiple_of(2) { w } else { h }, (w, h), self.step);
        let (mut left, mut top) = (len(0), len(1));
        let (wide, high) = (len(2).max(0.0), len(3).max(0.0));
        if self.turned[0] {
            left = w - left - wide;
        }
        if self.turned[1] {
            top = h - top - high;
        }
        [x + left, y + top, wide, high]
    }
}

/// A shape drawn with a function instead of a preset.
struct Drawn {
    geometry: Geometry,
    room: Option<Frame>,
}

const SQUARE: [&str; 6] = ["ellipse", "donut", "pie", "pieGrow", "chordGrow", "gear"];

fn degrees(angle: f64) -> i64 {
    (angle.to_degrees() * 60_000.0).round() as i64
}

fn turned(angle: f64) -> i64 {
    degrees(angle).rem_euclid(21_600_000)
}

/// A preset with its adjustments after a colon.
fn preset(shape: &str) -> Geometry {
    let (name, rest) = shape.split_once(':').unwrap_or((shape, ""));
    let adjust = rest.split(',').filter_map(|a| {
        let (name, value) = a.split_once('=')?;
        Some((name.to_string(), value.parse().ok()?))
    });
    Geometry::Preset {
        name: name.into(),
        adjust: adjust.collect(),
    }
}

fn adjusted(name: &str, values: &[(&str, i64)]) -> Geometry {
    Geometry::Preset {
        name: name.into(),
        adjust: values.iter().map(|(n, v)| ((*n).into(), *v)).collect(),
    }
}

/// An outline of curves. Every step has the points of a line (one) or a curve (three).
fn curved(
    start: (f64, f64),
    steps: &[&[(f64, f64)]],
    (w, h): (f64, f64),
    filled: bool,
) -> Geometry {
    let at = |p: (f64, f64)| [emu(p.0 * w).to_string(), emu(p.1 * h).to_string()];
    let mut out = vec![PathStep::Move(at(start))];
    for step in steps {
        out.push(match **step {
            [a, b, c] => {
                let ([a, b], [c, d], [e, f]) = (at(a), at(b), at(c));
                PathStep::Cubic([a, b, c, d, e, f])
            }
            [p, ..] => PathStep::Line(at(p)),
            [] => PathStep::Close,
        });
    }
    if filled {
        out.push(PathStep::Close);
    }
    custom(out, (w, h), filled)
}

fn custom(steps: Vec<PathStep>, (w, h): (f64, f64), filled: bool) -> Geometry {
    Geometry::Custom(Box::new(CustomGeometry {
        paths: vec![CustomPath {
            width: emu(w),
            height: emu(h),
            filled,
            stroked: true,
            steps,
        }],
        ..CustomGeometry::default()
    }))
}

fn gear((w, h): (f64, f64)) -> Geometry {
    const TEETH: usize = 9;
    let mut points = Vec::new();
    for tooth in 0..TEETH {
        for (part, reach) in [(0.0, 0.39), (0.12, 0.5), (0.38, 0.5), (0.5, 0.39)] {
            let angle = (tooth as f64 + part) / TEETH as f64 * TAU;
            let (sin, cos) = angle.sin_cos();
            points.push(((0.5 + reach * cos) * w, (0.5 + reach * sin) * h));
        }
    }
    polygon(&points, (w, h))
}

/// Circles here and there.
fn dots((w, h): (f64, f64)) -> Geometry {
    const SPOTS: [(f64, f64, f64); 9] = [
        (0.42, 0.45, 0.17),
        (0.72, 0.6, 0.13),
        (0.2, 0.62, 0.11),
        (0.66, 0.27, 0.1),
        (0.38, 0.14, 0.07),
        (0.14, 0.3, 0.08),
        (0.48, 0.82, 0.1),
        (0.88, 0.35, 0.06),
        (0.8, 0.88, 0.06),
    ];
    let side = w.min(h);
    let mut steps = Vec::new();
    for (x, y, r) in SPOTS {
        let (x, y, r) = (x * w, y * h, r * side);
        steps.push(PathStep::Move([emu(x + r).to_string(), emu(y).to_string()]));
        let r = emu(r).to_string();
        steps.push(PathStep::Arc([r.clone(), r, "0".into(), "21600000".into()]));
        steps.push(PathStep::Close);
    }
    custom(steps, (w, h), true)
}

/// An arrow that points this way, drawn into a frame that is not turned.
fn arrow_to(angle: f64, w: f64, h: f64) -> Drawn {
    let side = w.min(h);
    let (sin, cos) = angle.sin_cos();
    let outline = [
        (0.5, 0.0),
        (0.08, 0.5),
        (0.08, 0.26),
        (-0.5, 0.26),
        (-0.5, -0.26),
        (0.08, -0.26),
        (0.08, -0.5),
    ];
    // A turned square needs more room.
    let most = 1.0 / (sin.abs() + cos.abs()).max(1.0);
    let points: Vec<(f64, f64)> = outline
        .iter()
        .map(|(a, b)| (a * side * most, b * side * most))
        .map(|(a, b)| (w / 2.0 + a * cos - b * sin, h / 2.0 + a * sin + b * cos))
        .collect();
    let middle = (
        w / 2.0 - cos * side * most * 0.08,
        h / 2.0 - sin * side * most * 0.08,
    );
    let (long, short) = (side * most * 0.72, side * most * 0.5);
    let across = cos.abs() >= sin.abs();
    let (a, b) = if across { (long, short) } else { (short, long) };
    Drawn {
        geometry: polygon(&points, (w, h)),
        room: Some(centered(middle, a, b)),
    }
}

/// Where the text of a shape goes, as the shares left free at each side.
fn free_sides(shape: &str, w: f64, h: f64) -> [f64; 4] {
    let name = shape.split(':').next().unwrap_or(shape);
    let side = w.min(h);
    match name {
        "ellipse" | "donut" => [0.146_45; 4],
        "hexagon" => [0.13, 0.1, 0.13, 0.1],
        "triangle" => [0.25, 0.5, 0.25, 0.0],
        "chevron" => [side * 0.5 / w, 0.0, side * 0.5 / w, 0.0],
        "homePlate" => [0.0, 0.0, side * 0.3 / w, 0.0],
        "downChevron" => [0.0, 0.32, 0.0, 0.32],
        "rightArrow" => [0.0, 0.2, side * 0.25 / w, 0.2],
        "gear" => [0.22; 4],
        "upArrow" => [0.15, side * 0.3 / h, 0.15, 0.0],
        "downArrow" => [0.15, 0.0, 0.15, side * 0.3 / h],
        _ => [0.0; 4],
    }
}

fn shrunk([x, y, w, h]: Frame, [l, t, r, b]: [f64; 4]) -> Frame {
    [x + w * l, y + h * t, w * (1.0 - l - r), h * (1.0 - t - b)]
}

/// Puts a square into a frame, at its left, in its middle or at its right.
fn squared([x, y, w, h]: Frame, across: f64) -> Frame {
    let side = w.min(h);
    [x + (w - side) * across, y + (h - side) / 2.0, side, side]
}

impl DiagramNode {
    /// The picture of the entry, cut so that it is not distorted in a frame of this shape.
    fn picture_fill(&self, w: f64, h: f64) -> Option<Fill> {
        let picture = self.picture.as_ref()?;
        let mut crop = [0_i32; 4];
        let [across, down] = picture.size.map(f64::from);
        if across > 0.0 && down > 0.0 && w > 0.0 && h > 0.0 {
            let (own, wanted) = (across / down, w / h);
            let off = |share: f64| ((1.0 - share) / 2.0 * 100_000.0).round() as i32;
            if own > wanted {
                (crop[0], crop[2]) = (off(wanted / own), off(wanted / own));
            } else {
                (crop[1], crop[3]) = (off(own / wanted), off(own / wanted));
            }
        }
        Some(Fill::Picture {
            media_id: picture.media_id.clone(),
            opacity: 1_000,
            crop,
        })
    }
}

impl Maker<'_> {
    pub(super) fn follow(&mut self, recipe: &Recipe, roots: &[Branch], most: usize) {
        let title = &roots[0];
        let mut shown: Vec<&Branch> = if recipe.of_first {
            title.below.iter().chain(&roots[1..]).collect()
        } else {
            roots.iter().collect()
        };
        shown.truncate(most);
        let whole = Cell {
            frame: [0.0, 0.0, self.w, self.h],
            branch: title,
            n: 0,
            count: shown.len().max(1),
            step: 0.0,
            arc: (0.0, 0.0),
            hole: 0.0,
            turned: [false; 2],
        };
        let one = |maker: &mut Self, parts: &[Part]| {
            for part in parts {
                let size = maker.size_in(part, &whole);
                maker.part(part, &whole, size);
            }
        };
        one(self, &recipe.behind);
        let [x, y, w, h] = recipe.area.unwrap_or([0.0, 0.0, 1.0, 1.0]);
        let mut area = [x * self.w, y * self.h, w * self.w, h * self.h];
        if recipe.cells.has("square") {
            area = squared(area, 0.5);
        }
        one(self, &recipe.titles);
        let (cells, center) = Self::cells(recipe, &shown, area);
        self.betweens(recipe, &cells, center);
        if let Some((part, size)) = &recipe.center {
            let side = cells.first().map_or(area[2].min(area[3]), |c| c.frame[2]) * size;
            let side = side.min(area[2]).min(area[3]);
            let middle = Cell {
                frame: centered(center.0, side, side),
                count: cells.len() + 1,
                ..whole
            };
            let size = self.size_in(part, &middle);
            self.part(part, &middle, size);
        }
        self.cell_parts(&recipe.parts, &cells);
        one(self, &recipe.over);
    }

    /// Draws all cells, with the same size of text for the same part of each.
    fn cell_parts(&mut self, parts: &[Part], cells: &[Cell<'_>]) {
        let mut sizes: Vec<f64> = Vec::new();
        let mut heading = LARGEST;
        for part in parts {
            let here = cells.iter().filter(|c| shows(part, c));
            let size = here.map(|c| self.size_in(part, c)).fold(LARGEST, f64::min);
            if matches!(part.what, What::Head | What::Whole) {
                heading = heading.min(size);
            }
            sizes.push(size);
        }
        for (part, size) in parts.iter().zip(&mut sizes) {
            // Lists are not larger than what they are about.
            if matches!(part.what, What::Below | What::Each) {
                *size = size.min(heading.max(12.0)).min(32.0);
            }
        }
        for cell in cells {
            for (part, size) in parts.iter().zip(&sizes) {
                if shows(part, cell) {
                    self.part(part, cell, *size);
                }
            }
        }
    }

    pub(super) fn tree_box(
        &mut self,
        parts: &[Part],
        boxes: &[(Frame, &Branch, usize)],
        count: usize,
    ) {
        let cells: Vec<Cell<'_>> = boxes
            .iter()
            .map(|(frame, branch, level)| Cell {
                frame: *frame,
                branch,
                n: *level,
                count,
                step: 0.0,
                arc: (0.0, 0.0),
                hole: 0.0,
                turned: [false; 2],
            })
            .collect();
        self.cell_parts(parts, &cells);
    }

    // ------------------------------------------------------------------------------ one part

    fn part_frame(part: &Part, cell: &Cell<'_>) -> Frame {
        let frame = cell.place(&part.at);
        let side = |across: f64| if cell.turned[0] { 1.0 - across } else { across };
        let name = part.shape.split(':').next().unwrap_or("");
        if part.has("free") {
            frame
        } else if part.has("al") {
            squared(frame, side(0.0))
        } else if part.has("ar") {
            squared(frame, side(1.0))
        } else if part.has("sq") || SQUARE.contains(&name) || name == "wedge" {
            squared(frame, 0.5)
        } else if name == "hexagon" {
            // A regular one is wider than it is high.
            let w = frame[2].min(frame[3] / 0.866);
            centered(
                (frame[0] + frame[2] / 2.0, frame[1] + frame[3] / 2.0),
                w,
                w * 0.866,
            )
        } else {
            frame
        }
    }

    fn shape_of<'p>(part: &'p Part, cell: &Cell<'_>) -> &'p str {
        let own = if cell.n + 1 == cell.count {
            part.value("last")
        } else if cell.n == 0 {
            part.value("first")
        } else {
            None
        };
        own.unwrap_or(part.shape)
    }

    /// Where the text of a part goes, before it is turned.
    fn part_room(part: &Part, cell: &Cell<'_>, frame: Frame) -> Frame {
        let [x, y, w, h] = Self::free_room(part, cell, frame);
        if part.has("up") {
            return centered((x + w / 2.0, y + h / 2.0), h, w);
        }
        [x, y, w, h]
    }

    fn free_room(part: &Part, cell: &Cell<'_>, frame: Frame) -> Frame {
        let shape = Self::shape_of(part, cell);
        if let Some(room) = &part.room {
            let [x, y, w, h] = cell.place(room);
            return [x, y, w.max(1.0), h.max(1.0)];
        }
        let [_, _, w, h] = frame;
        match shape {
            "wedge" => Self::wedge(cell, frame).1,
            "arrowIn" => {
                let made = arrow_to(cell.arc.0 + PI, w, h).room;
                made.map_or(frame, |r| [frame[0] + r[0], frame[1] + r[1], r[2], r[3]])
            }
            "arrowOut" => {
                let made = arrow_to(cell.arc.0, w, h).room;
                made.map_or(frame, |r| [frame[0] + r[0], frame[1] + r[1], r[2], r[3]])
            }
            _ => shrunk(frame, free_sides(shape, w.max(1e-3), h.max(1e-3))),
        }
    }

    fn part_texts(&self, what: What, branch: &Branch) -> Vec<(String, u8)> {
        let node = branch.node;
        let end = self.diagram.end_of(node);
        let level = self.diagram.nodes.get(node).map_or(0, |n| n.level);
        owned(&match what {
            What::Head => self.texts_from(node, node + 1, level),
            What::Whole => self.texts_from(node, end, level),
            What::Below => self.texts_from(node + 1, end, level),
            What::Each | What::Picture | What::Nothing => Vec::new(),
        })
    }

    /// The largest text that fits into a part.
    fn size_in(&self, part: &Part, cell: &Cell<'_>) -> f64 {
        let frame = Self::part_frame(part, cell);
        if part.what == What::Each {
            let rooms = Self::each_frames(part, frame, cell.branch.below.len());
            let below = cell.branch.below.iter().zip(rooms);
            let sizes = below.map(|(branch, mut frame)| {
                if SQUARE.contains(&part.shape) {
                    frame = squared(frame, 0.5);
                }
                let lead = Self::mark_room(part, frame);
                let sides = free_sides(part.shape, frame[2].max(1e-3), frame[3].max(1e-3));
                let [_, _, w, h] = shrunk(frame, sides);
                let texts = self.part_texts(What::Whole, branch);
                fit(&lent(&texts), w - lead, h, LARGEST)
            });
            return sizes.fold(LARGEST, f64::min);
        }
        let texts = self.part_texts(part.what, cell.branch);
        if texts.is_empty() {
            return LARGEST;
        }
        let [_, _, w, h] = Self::part_room(part, cell, frame);
        fit(&lent(&texts), w, h, LARGEST)
    }

    /// Fill, outline and colour of text by the letter of a look.
    fn paint(&self, look: char, n: usize, count: usize) -> (Fill, Option<Line>, Tone) {
        let dark = Tone::theme(ThemeColorSlot::Dark1);
        let light = Tone::theme(ThemeColorSlot::Light1);
        match look {
            'n' => self.look.node(n, count),
            's' | 'p' => self.look.soft(n, count),
            'o' => {
                let line = Line::new(self.look.tone(n, count), 1.0);
                (Fill::Solid(light), Some(line), dark)
            }
            'w' => (Fill::None, None, self.look.node(n, count).2),
            'a' => (self.look.arrow(n, count), None, dark),
            'v' => {
                let tone = self.look.tone(n, count);
                let see = Tone {
                    opacity: tone.opacity / 2,
                    ..tone
                };
                (Fill::Solid(see), Some(Line::new(light, 1.0)), dark)
            }
            // Lets something of a picture behind it be seen
            'c' => {
                let pale = Tone {
                    opacity: 700,
                    ..light
                };
                (Fill::Solid(pale), None, dark)
            }
            'l' => {
                let line = Line::new(self.look.tone(n, count), 1.0);
                (Fill::None, Some(line), dark)
            }
            _ => (Fill::None, None, dark),
        }
    }

    fn drawn(name: &str, cell: &Cell<'_>, w: f64, h: f64) -> Option<Drawn> {
        let share = (cell.n + 1) as f64 / cell.count.max(1) as f64;
        let size = (w, h);
        let geometry = match name {
            "gear" => gear(size),
            "dots" => dots(size),
            "downChevron" => {
                let bend = (h * 0.32).min(w * 0.5);
                polygon(
                    &[
                        (0.0, 0.0),
                        (w / 2.0, bend),
                        (w, 0.0),
                        (w, h - bend),
                        (w / 2.0, h),
                        (0.0, h - bend),
                    ],
                    size,
                )
            }
            "sideTrapezoid" => polygon(&[(0.0, 0.0), (w, h * 0.1), (w, h * 0.9), (0.0, h)], size),
            "funnel" => curved(
                (0.0, 0.14),
                &[
                    &[(0.0, -0.045), (1.0, -0.045), (1.0, 0.14)],
                    &[(0.62, 0.95)],
                    &[(0.6, 1.015), (0.4, 1.015), (0.38, 0.95)],
                ],
                size,
                true,
            ),
            "swoosh" => curved(
                (0.0, 1.0),
                &[
                    &[(0.18, 0.62), (0.45, 0.32), (0.8, 0.2)],
                    &[(0.78, 0.06)],
                    &[(1.0, 0.2)],
                    &[(0.86, 0.42)],
                    &[(0.84, 0.3)],
                    &[(0.5, 0.4), (0.2, 0.66), (0.0, 1.0)],
                ],
                size,
                true,
            ),
            "swooshDown" => curved(
                (0.0, 0.0),
                &[
                    &[(0.3, 0.06), (0.62, 0.3), (0.82, 0.72)],
                    &[(0.92, 0.66)],
                    &[(0.9, 1.0)],
                    &[(0.64, 0.84)],
                    &[(0.74, 0.77)],
                    &[(0.56, 0.4), (0.3, 0.16), (0.0, 0.0)],
                ],
                size,
                true,
            ),
            "bow" => curved(
                (0.0, 0.0),
                &[&[(1.33, 0.25), (1.33, 0.75), (0.0, 1.0)]],
                size,
                false,
            ),
            "pieGrow" if share < 0.999 => adjusted(
                "pie",
                &[
                    ("adj1", 16_200_000),
                    ("adj2", turned(share * TAU - FRAC_PI_2)),
                ],
            ),
            "chordGrow" if share < 0.999 => {
                let half = (1.0 - 2.0 * share).acos();
                let ends = [turned(FRAC_PI_2 - half), turned(FRAC_PI_2 + half)];
                adjusted("chord", &[("adj1", ends[0]), ("adj2", ends[1])])
            }
            "pieGrow" | "chordGrow" => Geometry::preset("ellipse"),
            "arrowIn" => return Some(arrow_to(cell.arc.0 + PI, w, h)),
            "arrowOut" => return Some(arrow_to(cell.arc.0, w, h)),
            _ => return None,
        };
        Some(Drawn {
            geometry,
            room: None,
        })
    }

    /// Draws a part of a cell.
    fn part(&mut self, part: &Part, cell: &Cell<'_>, size: f64) {
        let mut frame = Self::part_frame(part, cell);
        let (n, count) = (cell.n, cell.count);
        if part.what == What::Each {
            self.each(part, cell, frame, size);
            return;
        }
        let texts = self.part_texts(part.what, cell.branch);
        if part.look == 'g' && texts.is_empty() {
            return;
        }
        let shape = Self::shape_of(part, cell);
        let (mut fill, mut line, tone) = self.paint(part.look, n, count);
        if part.what == What::Picture {
            let node = &self.diagram.nodes[cell.branch.node];
            if let Some(picture) = node.picture_fill(frame[2], frame[3]) {
                fill = picture;
                line = None;
            }
        }
        if part.has("hug") && texts.len() == 1 {
            let wide = (text_width(&texts[0].0) + 1.4) * size;
            frame = centered(
                (frame[0] + frame[2] / 2.0, frame[1] + frame[3] / 2.0),
                wide.min(frame[2]),
                frame[3],
            );
        }
        let room = if part.has("hug") {
            frame
        } else {
            Self::part_room(part, cell, frame)
        };
        if shape == "wedge" {
            let (geometry, _, frame) = Self::wedge(cell, frame);
            self.add(frame, geometry, fill, line);
        } else if shape == "rim" {
            let (from, to) = cell.arc;
            let gap = 0.06_f64.min((to - from) * 0.1);
            let geometry = adjusted(
                "circularArrow",
                &[
                    ("adj1", 3_600),
                    ("adj2", 240_000),
                    ("adj3", turned(to - gap)),
                    ("adj4", turned(from + gap)),
                    ("adj5", 3_600),
                ],
            );
            self.add(squared(frame, 0.5), geometry, fill, line);
        } else {
            let drawn = Self::drawn(shape, cell, frame[2], frame[3]);
            let geometry = drawn.map_or_else(|| preset(shape), |d| d.geometry);
            if part.has("x8") {
                let step = self.w.min(cell.frame[2]) / 8.0;
                for k in 0..8 {
                    let place = [frame[0] + step * f64::from(k), frame[1], frame[2], frame[3]];
                    self.add(place, geometry.clone(), fill.clone(), line.clone());
                }
                return;
            }
            self.add(frame, geometry, fill, line);
        }
        let flips = [
            part.has("fliph") != cell.turned[0],
            part.has("flipv") != cell.turned[1],
        ];
        let turn = part.value("turn").and_then(|v| v.parse::<f64>().ok());
        let turn = turn.unwrap_or(0.0).to_radians();
        let node = cell.branch.node;
        self.last(|s| {
            s.flip = flips;
            s.turn = turned(turn) as i32;
            s.node = Some(node);
        });
        if !texts.is_empty() {
            let node = node + usize::from(part.what == What::Below);
            self.write(node, &lent(&texts), size, &tone);
            let top = part.has("top") && (texts.len() > 1 || part.what == What::Below);
            self.last(|s| {
                s.from_top = top || (part.has("top") && part.look == 'g');
                if part.has("up") {
                    s.text_turn = UPWARDS;
                }
                s.room = Some(room.map(emu)).filter(|r| *r != s.frame);
            });
        }
    }

    // ---------------------------------------------------------------------- entries below each

    fn mark_room(part: &Part, frame: Frame) -> f64 {
        if part.has("square") || part.has("dot") {
            (frame[2] * 0.12).min(frame[3] * 0.6)
        } else {
            0.0
        }
    }

    fn each_frames(part: &Part, [x, y, w, h]: Frame, count: usize) -> Vec<Frame> {
        let n = count.max(1) as f64;
        let gap = if part.has("tight") {
            -0.08
        } else if part.has("arrows") {
            0.4
        } else if part.look == 'g' || part.has("across") {
            0.0
        } else {
            0.14
        };
        let whole = n + gap * (n - 1.0);
        let place = |i: usize| {
            let i = i as f64;
            if part.has("across") {
                let own = w / whole;
                [x + i * own * (1.0 + gap), y, own, h]
            } else {
                // A few entries do not become columns.
                let own = (h / whole).min(w * 0.8);
                [x, y + i * own * (1.0 + gap), w, own]
            }
        };
        (0..count).map(place).collect()
    }

    fn each(&mut self, part: &Part, cell: &Cell<'_>, frame: Frame, size: f64) {
        let below = &cell.branch.below;
        let frames = Self::each_frames(part, frame, below.len());
        let (n, count) = (cell.n, cell.count);
        for (i, (branch, mut own)) in below.iter().zip(frames).enumerate() {
            if part.has("hang") {
                let x = cell.frame[0] + cell.frame[2] * 0.1;
                let middle = own[1] + own[3] / 2.0;
                let top = cell.frame[1] + cell.frame[3] * 0.3;
                self.join(&[(x, top), (x, middle), (own[0], middle)], n, count);
            }
            if part.has("arrows") && i > 0 {
                let gap = own[3] * 0.4;
                let middle = (own[0] + own[2] / 2.0, own[1] - gap / 2.0);
                self.arrow_between((n, count), middle, (gap * 0.8, gap), 90.0);
            }
            if part.has("lines") && i > 0 {
                self.join(&[(own[0], own[1]), (own[0] + own[2], own[1])], n, count);
            }
            let lead = Self::mark_room(part, own);
            if lead > 0.0 {
                let name = if part.has("dot") { "ellipse" } else { "rect" };
                let (fill, line, _) = self.look.node(n, count);
                let middle = (own[0] + lead / 2.0, own[1] + own[3] / 2.0);
                self.preset(centered(middle, lead * 0.6, lead * 0.6), name, fill, line);
                own[0] += lead;
                own[2] -= lead;
            }
            if SQUARE.contains(&part.shape) {
                own = squared(own, 0.5);
            }
            let (fill, line, tone) = self.paint(part.look, n, count);
            self.add(own, preset(part.shape), fill, line);
            let texts = self.part_texts(What::Whole, branch);
            self.write(branch.node, &lent(&texts), size, &tone);
            let sides = free_sides(part.shape, own[2].max(1e-3), own[3].max(1e-3));
            let room = shrunk(own, sides);
            let top = texts.len() > 1 || lead > 0.0 && part.look == 'g';
            self.last(|s| {
                s.from_top = top;
                s.room = Some(room.map(emu)).filter(|r| *r != s.frame);
            });
        }
    }

    // ---------------------------------------------------------------------------- the cells

    /// The frames of all cells, with the middle and radius of a ring.
    fn cells<'b>(
        recipe: &Recipe,
        shown: &[&'b Branch],
        area: Frame,
    ) -> (Vec<Cell<'b>>, ((f64, f64), f64)) {
        let count = shown.len();
        let mut ring = ((area[0] + area[2] / 2.0, area[1] + area[3] / 2.0), 0.0);
        if count == 0 {
            return (Vec::new(), ring);
        }
        let mut step = 0.0;
        let mut arcs = vec![(0.0, 0.0); count];
        let frames = match recipe.cells.kind {
            "grid" => Self::grid(recipe, count, area),
            "row" | "col" => {
                let (frames, own) = Self::line_up(recipe, count, area);
                step = own;
                frames
            }
            "ring" => {
                let (frames, angles, middle) = Self::ring(recipe, count, area);
                arcs = angles.into_iter().map(|a| (a, a)).collect();
                ring = middle;
                frames
            }
            "wedge" => {
                let (frames, own) = Self::wedges(recipe, count, area);
                arcs = own;
                frames
            }
            "stairs" => Self::stairs(recipe, count, area),
            "fixed" => {
                let last = recipe.places.len().saturating_sub(1);
                let place = |i: usize| {
                    let at = if recipe.cells.has("tail") && i + 1 == count {
                        last
                    } else {
                        i.min(last)
                    };
                    let [x, y, w, h] = recipe.places[at];
                    [
                        area[0] + x * area[2],
                        area[1] + y * area[3],
                        w * area[2],
                        h * area[3],
                    ]
                };
                (0..count).map(place).collect()
            }
            kind => {
                let (frames, own) = Self::nested(kind, count, area, recipe.cells.get("y"));
                step = own;
                frames
            }
        };
        let alternate = |name| recipe.cells.has(name);
        let (across, down) = (alternate("alt=h"), alternate("alt=v"));
        let hole = recipe.cells.get("inner");
        let cells = frames.into_iter().zip(shown).zip(arcs).enumerate();
        let cells = cells.map(|(n, ((frame, branch), arc))| Cell {
            frame,
            branch,
            n,
            count,
            step,
            arc,
            hole,
            turned: [across && n % 2 == 1, down && n % 2 == 1],
        });
        (cells.collect(), ring)
    }

    fn grid(recipe: &Recipe, n: usize, [x, y, w, h]: Frame) -> Vec<Frame> {
        let cells = &recipe.cells;
        let (high, gap) = (cells.value("a").unwrap_or(0.6), cells.get("g"));
        let side = |cols: usize| {
            let (rows, cols) = (n.div_ceil(cols) as f64, cols as f64);
            (w / (cols + gap * (cols - 1.0))).min(h / (high * rows + gap * (rows - 1.0)))
        };
        let cols = (1..=n)
            .max_by(|a, b| side(*a).total_cmp(&side(*b)).then(b.cmp(a)))
            .unwrap_or(1);
        let rows = n.div_ceil(cols);
        let own = side(cols);
        let (tall, gap) = (own * high, own * gap);
        let line = |count: usize, size: f64| count as f64 * size + (count as f64 - 1.0) * gap;
        let (bend, down) = (cells.has("bend"), cells.has("down"));
        let plain = recipe.between.is_none();
        let top = y + (h - line(rows, tall)) / 2.0;
        let left = x + (w - line(cols, own)) / 2.0;
        let place = |i: usize| {
            let (row, col) = if down {
                let (col, row) = (i / rows, i % rows);
                (
                    if bend && col % 2 == 1 {
                        rows - 1 - row
                    } else {
                        row
                    },
                    col,
                )
            } else {
                let (row, col) = (i / cols, i % cols);
                (
                    row,
                    if bend && row % 2 == 1 {
                        cols - 1 - col
                    } else {
                        col
                    },
                )
            };
            // The last row of a list is in the middle.
            let here = if plain {
                (n - row * cols).min(cols)
            } else {
                cols
            };
            let shift = (line(cols, own) - line(here, own)) / 2.0;
            [
                left + shift + col as f64 * (own + gap),
                top + row as f64 * (tall + gap),
                own,
                tall,
            ]
        };
        (0..n).map(place).collect()
    }

    /// Cells in one row or column, and how far one is from the next.
    fn line_up(recipe: &Recipe, n: usize, [x, y, w, h]: Frame) -> (Vec<Frame>, f64) {
        let cells = &recipe.cells;
        let gap = cells.get("g");
        let count = n as f64;
        let whole = count + gap * (count - 1.0);
        let along = |i: usize| i as f64 / (count - 1.0).max(1.0);
        let most = cells.value("most").or(recipe.flat.then_some(0.3));
        let most = most.unwrap_or(f64::MAX);
        if cells.kind == "row" {
            let zig = cells.get("zig");
            let mut own = w / whole;
            let mut high = h.min(own * most);
            if let Some(a) = cells.value("a") {
                own = own.min(h / (a * (1.0 + zig)));
                high = own * a;
            }
            let step = own * (1.0 + gap);
            let left = x + (w - own * whole) / 2.0;
            let top = y + (h - high * (1.0 + zig)) / 2.0;
            let place = |i: usize| {
                let part = if let Some(shrink) = cells.value("shrink") {
                    1.0 - shrink * along(i)
                } else if let Some(start) = cells.value("grow") {
                    start + (1.0 - start) * along(i)
                } else {
                    1.0
                };
                let lower = if i % 2 == 1 { zig * high } else { 0.0 };
                let tall = high * part;
                [left + i as f64 * step, top + high - tall + lower, own, tall]
            };
            return ((0..n).map(place).collect(), step);
        }
        let curve = cells.get("curve") * w;
        let own = (h / whole).min((w - curve) * most);
        let step = own * (1.0 + gap);
        let top = y + (h - own * whole) / 2.0;
        let place = |i: usize| {
            // The middle is the furthest to the right.
            let bulge = if n == 1 {
                1.0
            } else {
                1.0 - (2.0 * along(i) - 1.0).powi(2)
            };
            let off = curve * bulge;
            [x + off, top + i as f64 * step, w - off, own]
        };
        ((0..n).map(place).collect(), step)
    }

    /// Cells on a circle, with their angles and the circle.
    #[allow(clippy::type_complexity)]
    fn ring(
        recipe: &Recipe,
        n: usize,
        [x, y, w, h]: Frame,
    ) -> (Vec<Frame>, Vec<f64>, ((f64, f64), f64)) {
        let cells = &recipe.cells;
        let (gap, high) = (cells.get("g"), cells.value("a").unwrap_or(1.0));
        let slots = cells.value("slots").unwrap_or(n as f64).max(n as f64);
        let step = TAU / slots;
        let center = recipe.center.as_ref().map_or(0.0, |c| c.1);
        let arrows = recipe.parts.iter().any(|p| p.shape.starts_with("arrow"));
        let start = if arrows && n == 2 { PI } else { -FRAC_PI_2 };
        // All sizes are seen from a cell that is one wide.
        let beside = (1..n.max(1)).map(|i| {
            // Two neighbours are beside or above each other, or both.
            let (a, b) = (start + (i as f64 - 1.0) * step, start + i as f64 * step);
            let across = (1.0 + gap * 0.6) / (a.cos() - b.cos()).abs().max(1e-6);
            let down = (high + gap * 0.6) / (a.sin() - b.sin()).abs().max(1e-6);
            let apart = (high + gap) / (2.0 * (step / 2.0).sin());
            across.min(down).max(apart)
        });
        let beside = beside.fold(0.0, f64::max);
        let clear = if recipe.center.is_some() {
            center / 2.0 + 0.5 + gap * 0.6
        } else {
            0.0
        };
        let reach = cells.value("reach").unwrap_or(beside.max(clear));
        let angles: Vec<f64> = (0..n).map(|i| start + i as f64 * step).collect();
        let arcs = recipe.between.as_ref();
        let arcs = arcs.is_some_and(|b| b.shape.starts_with("arc"));
        let edge = |pick: fn(f64) -> f64, half: f64| {
            let least = if arcs { reach * 1.16 } else { 0.0 }.max(center / 2.0);
            let ends = angles.iter().map(|a| pick(*a) * reach);
            ends.fold((-least, least), |(a, b), v| {
                (a.min(v - half), b.max(v + half))
            })
        };
        let (xs, ys) = (edge(f64::cos, 0.5), edge(f64::sin, high / 2.0));
        let own = (w / (xs.1 - xs.0)).min(h / (ys.1 - ys.0));
        let middle = (
            x + w / 2.0 - f64::midpoint(xs.0, xs.1) * own,
            y + h / 2.0 - f64::midpoint(ys.0, ys.1) * own,
        );
        let radius = reach * own;
        let place = |a: &f64| {
            let at = (middle.0 + radius * a.cos(), middle.1 + radius * a.sin());
            centered(at, own, own * high)
        };
        (angles.iter().map(place).collect(), angles, (middle, radius))
    }

    /// Slices of a circle. Every cell has the whole circle as its frame.
    fn wedges(recipe: &Recipe, n: usize, area: Frame) -> (Vec<Frame>, Vec<(f64, f64)>) {
        let round = recipe.cells.get("round").to_radians();
        let whole = round > PI + 0.1;
        let [x, y, w, h] = area;
        let (from, frame) = if whole {
            (-FRAC_PI_2, squared(area, 0.5))
        } else {
            // Only the upper half of the circle is seen.
            let r = (w / 2.0).min(h);
            let frame = [x + w / 2.0 - r, y + (h - r) / 2.0, r * 2.0, r * 2.0];
            (PI, frame)
        };
        let step = round / n as f64;
        let pull = recipe.cells.get("pull");
        let place = |i: usize| {
            let arc = (from + i as f64 * step, from + (i + 1) as f64 * step);
            let mut own = inside(frame, pull);
            if i == 0 && n > 1 {
                let (sin, cos) = f64::midpoint(arc.0, arc.1).sin_cos();
                own[0] += cos * own[2] * pull * 0.8;
                own[1] += sin * own[3] * pull * 0.8;
            }
            (own, arc)
        };
        (0..n).map(place).unzip()
    }

    /// A slice of the circle in a square, where its text goes, and its frame.
    fn wedge(cell: &Cell<'_>, [x, y, w, _]: Frame) -> (Geometry, Frame, Frame) {
        let r = w / 2.0;
        let hole = r * cell.hole;
        let middle = (x + r, y + r);
        let (from, to) = cell.arc;
        let steps = (((to - from) / 0.06).ceil() as usize).max(2);
        let at = |r: f64, angle: f64| (middle.0 + r * angle.cos(), middle.1 + r * angle.sin());
        let along = |i: usize| from + (to - from) * i as f64 / steps as f64;
        let mut points: Vec<(f64, f64)> = (0..=steps).map(|i| at(r, along(i))).collect();
        if hole > 0.0 {
            points.extend((0..=steps).rev().map(|i| at(hole, along(i))));
        } else if cell.count > 1 {
            points.push(middle);
        }
        let edge = |pick: fn(&(f64, f64)) -> f64| {
            let all = points.iter().map(pick);
            all.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)))
        };
        let (xs, ys) = (edge(|p| p.0), edge(|p| p.1));
        let frame = [xs.0, ys.0, xs.1 - xs.0, ys.1 - ys.0];
        let own: Vec<(f64, f64)> = points.iter().map(|p| (p.0 - xs.0, p.1 - ys.0)).collect();
        let half = ((to - from) / 2.0).min(1.0);
        let (far, wide, deep) = if hole > 0.0 {
            let far = f64::midpoint(r, hole);
            (far, (2.0 * far * half.sin()).min(r * 0.8), (r - hole) * 0.8)
        } else if cell.count == 1 {
            (0.0, r * 1.3, r)
        } else {
            let far = r * 0.62;
            (far, (2.0 * far * half.sin()).min(r * 0.8), r * 0.5)
        };
        let room = centered(at(far, f64::midpoint(from, to)), wide, deep);
        (polygon(&own, (frame[2], frame[3])), room, frame)
    }

    fn stairs(recipe: &Recipe, n: usize, [x, y, w, h]: Frame) -> Vec<Frame> {
        let cells = &recipe.cells;
        let up = cells.has("up");
        let count = n as f64;
        // The shares are for three steps.
        let share = |name: &str| (cells.get(name) * 3.0 / count.max(3.0)).min(1.0);
        let (own, high, down) = if let Some(gap) = cells.value("pack") {
            let high = h / (count + gap * (count - 1.0));
            (w * cells.get("w"), high.min(h * 0.45), high * (1.0 + gap))
        } else {
            let high = h * share("h");
            (w * share("w"), high, (h - high) / (count - 1.0).max(1.0))
        };
        let across = (w - own) / (count - 1.0).max(1.0);
        let place = |i: usize| {
            let row = if up { n - 1 - i } else { i };
            [x + i as f64 * across, y + row as f64 * down, own, high]
        };
        (0..n).map(place).collect()
    }

    /// Cells that are partly in or over each other.
    fn nested(kind: &str, n: usize, [x, y, w, h]: Frame, lower: f64) -> (Vec<Frame>, f64) {
        let count = n as f64;
        let place = |i: usize| {
            let i = i as f64;
            match kind {
                "shift" => {
                    let (across, down) = (w / count, h * lower.min(0.5 / count));
                    let left = i * across;
                    [x + left, y + i * down, w - left, h - (count - 1.0) * down]
                }
                "cover" => {
                    let side = h.min(w * 0.7);
                    let down = i * side / count;
                    let top = y + (h - side) / 2.0;
                    [x + down / 2.0, top + down, w - down / 2.0, side - down]
                }
                "bowls" => {
                    let side = w.min(h);
                    let own = side * (1.0 - i * 0.8 / count);
                    [
                        x + (w - own) / 2.0,
                        y + f64::midpoint(h, side) - own,
                        own,
                        own,
                    ]
                }
                // One in the other
                _ => {
                    let (left, top) = (i * w * 0.66 / count, i * h * 0.75 / count);
                    let edge = i * w.min(h) * 0.12 / count;
                    [x + left, y + top, w - left - edge, h - top - edge]
                }
            }
        };
        let step = match kind {
            "shift" => w / count,
            "cover" => h.min(w * 0.7) / count,
            "bowls" => w.min(h) * 0.8 / count,
            _ => 0.0,
        };
        ((0..n).map(place).collect(), step)
    }

    // ------------------------------------------------------------------------- between cells

    fn betweens(&mut self, recipe: &Recipe, cells: &[Cell<'_>], ring: ((f64, f64), f64)) {
        let count = cells.len();
        if let (Some(kind), Some((_, size))) = (recipe.spokes, &recipe.center) {
            for cell in cells {
                self.spoke(kind, cell, ring, *size);
            }
        }
        let Some(between) = &recipe.between else {
            return;
        };
        if between.shape.starts_with("arc") {
            if count > 1 {
                self.arcs(between, cells, ring);
            }
            return;
        }
        let round = recipe.cells.kind == "ring" && count > 2;
        for i in 0..count {
            let next = if i + 1 < count {
                i + 1
            } else if round {
                0
            } else {
                break;
            };
            self.connect(
                between,
                &cells[i],
                &cells[next],
                recipe.cells.kind == "ring",
            );
        }
    }

    fn connect(&mut self, between: &Between, a: &Cell<'_>, b: &Cell<'_>, free: bool) {
        let at = (a.n, a.count);
        let middle = |f: Frame| (f[0] + f[2] / 2.0, f[1] + f[3] / 2.0);
        let (from, to) = (middle(a.frame), middle(b.frame));
        let [_, _, w, h] = a.frame;
        let lower = between.lower * h;
        let same_row = (from.1 - to.1).abs() < h * 0.2;
        let across = (to.0 - from.0).abs() - w;
        let down = (to.1 - from.1).abs() - h;
        if between.shape == "thin" {
            let ends = LineEnd {
                head: ArrowHead::Triangle,
                ..LineEnd::default()
            };
            let points = if same_row {
                let side = if to.0 > from.0 { w / 2.0 } else { -w / 2.0 };
                vec![(from.0 + side, from.1), (to.0 - side, to.1)]
            } else {
                let bend = (from.1 + h / 2.0 + to.1 - h / 2.0) / 2.0;
                vec![
                    (from.0, from.1 + h / 2.0),
                    (from.0, bend),
                    (to.0, bend),
                    (to.0, to.1 - h / 2.0),
                ]
            };
            self.join(&points, at.0, at.1);
            self.last(|s| {
                if let Some(line) = &mut s.line {
                    line.end = ends;
                }
            });
            // The outline of a line has a direction.
            let (start, end) = (points[points.len() - 2], points[points.len() - 1]);
            self.last(|s| {
                s.flip = [end.0 < start.0 - 1e-6, end.1 < start.1 - 1e-6];
            });
            return;
        }
        let angle = (to.1 - from.1).atan2(to.0 - from.0);
        let gap = if free {
            let far = (to.0 - from.0).hypot(to.1 - from.1);
            let own = |angle: f64| {
                let (sin, cos) = angle.sin_cos();
                (w / 2.0 / cos.abs().max(1e-6)).min(h / 2.0 / sin.abs().max(1e-6))
            };
            far - own(angle) * 2.0
        } else if same_row {
            across
        } else {
            down
        };
        if gap <= 0.5 {
            return;
        }
        let size = [between.size[0] * w, between.size[1] * w];
        let long = size[0].min(gap * 0.85);
        let thick = size[1] * (long / size[0].max(1e-6)).max(0.6);
        let place = (
            f64::midpoint(from.0, to.0),
            f64::midpoint(from.1, to.1) + if same_row { lower } else { 0.0 },
        );
        let fill = self.look.arrow(at.0, at.1);
        self.preset(centered(place, long, thick), between.shape, fill, None);
        self.last(|s| s.turn = turned(angle) as i32);
    }

    /// Curved arrows, lines or bands on the circle the cells stand on.
    fn arcs(&mut self, between: &Between, cells: &[Cell<'_>], (middle, radius): ((f64, f64), f64)) {
        let count = cells.len();
        let [_, _, w, h] = cells[0].frame;
        let thick = between.size[0] * w;
        // How far a cell reaches along the circle
        let half = |angle: f64| {
            let (sin, cos) = angle.sin_cos();
            let along = (w / 2.0 / sin.abs().max(1e-6)).min(h / 2.0 / cos.abs().max(1e-6));
            (along * 1.12 / radius).min(TAU / count as f64 * 0.42)
        };
        let ring = |outer: f64| centered(middle, outer * 2.0, outer * 2.0);
        if between.shape == "arcWhole" {
            let own = thick / 2.0 / radius;
            let edge = own / (2.0 * (1.0 + own)) * 2.0;
            let outer = radius / (1.0 - edge);
            let end = cells[0].arc.0 - half(cells[0].arc.0) * 0.6;
            let part = (edge / 2.0 * 100_000.0) as i64;
            let geometry = adjusted(
                "circularArrow",
                &[
                    ("adj1", part),
                    ("adj2", 500_000),
                    ("adj3", turned(end - 0.1)),
                    ("adj4", turned(cells[0].arc.0)),
                    ("adj5", part),
                ],
            );
            let fill = self.look.arrow(0, 1);
            self.add(ring(outer), geometry, fill, None);
            return;
        }
        for i in 0..count {
            let at = (i, count);
            let own = cells[i].arc.0;
            let mut next = cells[(i + 1) % count].arc.0;
            if next <= own {
                next += TAU;
            }
            let band = between.shape == "arcBand";
            let (from, to) = if band {
                (own, next)
            } else {
                (own + half(own), next - half(next))
            };
            match between.shape {
                "arcBand" => {
                    let outer = radius + thick / 2.0;
                    let geometry = adjusted(
                        "blockArc",
                        &[
                            ("adj1", turned(from)),
                            ("adj2", turned(to)),
                            ("adj3", (thick / (outer * 2.0) * 100_000.0) as i64),
                        ],
                    );
                    let fill = self.look.arrow(i, count);
                    self.add(ring(outer), geometry, fill, None);
                }
                "arcArrow" => {
                    let share = (thick / radius / 2.0).min(0.12);
                    let outer = radius / (1.0 - 2.0 * share);
                    let part = (share * 100_000.0) as i64;
                    let head = (to - from) * 0.25;
                    let geometry = adjusted(
                        "circularArrow",
                        &[
                            ("adj1", part),
                            ("adj2", degrees(head)),
                            ("adj3", turned(to - head)),
                            ("adj4", turned(from)),
                            ("adj5", part),
                        ],
                    );
                    let fill = self.look.node(i, count).0;
                    self.add(ring(outer), geometry, fill, None);
                }
                name => {
                    let mut line = Line::new(self.look.tone(at.0, at.1), 1.5);
                    if name == "arcThin" {
                        line.end.head = ArrowHead::Triangle;
                    }
                    let ends = [("adj1", turned(from)), ("adj2", turned(to))];
                    self.add(ring(radius), adjusted("arc", &ends), Fill::None, Some(line));
                }
            }
        }
    }

    /// From the middle of a ring to one of its cells.
    fn spoke(
        &mut self,
        kind: &str,
        cell: &Cell<'_>,
        (middle, radius): ((f64, f64), f64),
        center: f64,
    ) {
        let angle = cell.arc.0;
        let (sin, cos) = angle.sin_cos();
        let [_, _, w, h] = cell.frame;
        if kind == "line" {
            let to = (middle.0 + radius * cos, middle.1 + radius * sin);
            self.join(&[middle, to], cell.n, cell.count);
            return;
        }
        let own = (w / 2.0 / cos.abs().max(1e-6)).min(h / 2.0 / sin.abs().max(1e-6));
        let (from, to) = (center * w / 2.0, radius - own.min(w.max(h) / 2.0));
        let long = (to - from) * 0.8;
        if long <= 0.5 {
            return;
        }
        let far = f64::midpoint(from, to);
        let place = (middle.0 + far * cos, middle.1 + far * sin);
        let turn = if kind == "in" { angle + PI } else { angle };
        let fill = self.look.arrow(cell.n, cell.count);
        let frame = centered(place, long, (w * 0.34).min(long * 1.6));
        self.preset(frame, "rightArrow", fill, None);
        self.last(|s| s.turn = turned(turn) as i32);
    }
}

/// Some parts are only in some cells.
fn shows(part: &Part, cell: &Cell<'_>) -> bool {
    let last = cell.n + 1 == cell.count;
    !(part.has("notlast") && last
        || part.has("last") && !last
        || part.has("first") && cell.n != 0
        || part.has("second") && cell.n != 1)
}
