//! Puts the entries of a diagram into shapes, one function for each layout.

use kata_primitives::Emu;

use super::diagram::{Diagram, DiagramShape, DiagramText, EMPTY_ENTRY, Look};
use super::layouts::Part;
use crate::shape::{CustomGeometry, CustomPath, Fill, Geometry, Line, PathStep, Tone};
use crate::style::Theme;

/// Left, top, width and height in points.
pub(super) type Frame = [f64; 4];

pub(super) const LARGEST: f64 = 65.0;
/// Text from the bottom to the top
pub(super) const UPWARDS: i32 = 16_200_000;
const SMALLEST: f64 = 5.0;
/// Height of a line of text, seen from its size.
const LINE: f64 = 1.1;
/// Size of text below a heading, seen from that of the heading.
const BELOW: f64 = 0.78;

/// About how wide a text is at size one. The real font is not known here, so this is generous.
pub(super) fn text_width(text: &str) -> f64 {
    let wide = |c: char| match c {
        'i' | 'j' | 'l' | 'I' | '.' | ',' | ':' | ';' | '\'' | '|' | '!' => 0.27,
        ' ' | 'f' | 'r' | 't' | '(' | ')' | '[' | ']' | '-' | '/' => 0.34,
        'm' | 'w' | 'M' | 'W' | '@' | '%' => 0.9,
        c if c.is_ascii_uppercase() => 0.68,
        c if (c as u32) >= 0x2E80 => 1.0,
        _ => 0.56,
    };
    text.chars().map(wide).sum()
}

/// Lines a text takes, or `None` if a word is wider than the room.
fn lines(text: &str, room: f64) -> Option<usize> {
    let mut count = 1;
    let mut at = 0.0;
    for word in text.split_whitespace() {
        let wide = text_width(word);
        if wide > room {
            return None;
        }
        if at > 0.0 && at + 0.34 + wide > room {
            count += 1;
            at = wide;
        } else {
            at += wide + if at > 0.0 { 0.34 } else { 0.0 };
        }
    }
    Some(count)
}

/// How high lines of text are at this size of the first.
fn height(texts: &[(&str, u8)], room: f64, size: f64) -> Option<f64> {
    let mut sum = 0.0;
    for (text, bullet) in texts {
        let own = if *bullet > 0 { size * BELOW } else { size };
        let inside = room / own - 0.9 * f64::from(*bullet);
        sum += lines(text, inside)? as f64 * own * LINE;
    }
    Some(sum)
}

/// The largest size at which the texts fit.
pub(super) fn fit(texts: &[(&str, u8)], w: f64, h: f64, most: f64) -> f64 {
    let mut size = most.min(LARGEST).floor();
    while size > SMALLEST {
        let pad = size * 0.3;
        if height(texts, w - pad, size).is_some_and(|need| need <= h - pad) {
            return size;
        }
        size -= if size > 20.0 { 1.0 } else { 0.5 };
    }
    SMALLEST
}

/// An entry with those below it.
pub(super) struct Branch {
    pub node: usize,
    pub below: Vec<Branch>,
}

fn branches(diagram: &Diagram, from: usize, to: usize) -> Vec<Branch> {
    let mut out = Vec::new();
    let mut at = from;
    while at < to {
        let end = diagram.end_of(at).min(to);
        out.push(Branch {
            node: at,
            below: branches(diagram, at + 1, end),
        });
        at = end.max(at + 1);
    }
    out
}

pub(super) struct Maker<'a> {
    pub diagram: &'a Diagram,
    pub look: Look<'a>,
    pub w: f64,
    pub h: f64,
    out: Vec<DiagramShape>,
}

pub(super) fn emu(v: f64) -> i64 {
    (v * Emu::PER_PT as f64).round() as i64
}

pub(super) fn centered((x, y): (f64, f64), w: f64, h: f64) -> Frame {
    [x - w / 2.0, y - h / 2.0, w, h]
}

pub(super) fn inside([x, y, w, h]: Frame, part: f64) -> Frame {
    let (dx, dy) = (w * part, h * part);
    [x + dx, y + dy, w - dx * 2.0, h - dy * 2.0]
}

/// The upright rectangle around a shape, which may be turned: left, top, right, bottom.
fn around(shape: &DiagramShape) -> [f64; 4] {
    let [x, y, w, h] = shape.frame.map(|v| v as f64);
    let turn = (f64::from(shape.turn) / 60_000.0).to_radians();
    let (sin, cos) = (turn.sin().abs(), turn.cos().abs());
    let half = [
        f64::midpoint(w * cos, h * sin),
        f64::midpoint(w * sin, h * cos),
    ];
    let middle = [x + w / 2.0, y + h / 2.0];
    [
        middle[0] - half[0],
        middle[1] - half[1],
        middle[0] + half[0],
        middle[1] + half[1],
    ]
}

/// Makes a drawing smaller and moves it if some of it would stick out of the frame.
fn keep_inside(shapes: &mut [DiagramShape], size: [i64; 2]) {
    let size = size.map(|v| v as f64);
    // The frame itself belongs to it, so that a drawing inside stays where it is.
    let mut all = [0.0, 0.0, size[0], size[1]];
    for shape in &*shapes {
        let own = around(shape);
        all = [
            all[0].min(own[0]),
            all[1].min(own[1]),
            all[2].max(own[2]),
            all[3].max(own[3]),
        ];
    }
    let factor = [0, 1].map(|n| size[n] / (all[n + 2] - all[n]).max(1.0));
    let factor = factor[0].min(factor[1]);
    if factor > 0.995 {
        return;
    }
    for shape in shapes {
        for frame in std::iter::once(&mut shape.frame).chain(&mut shape.room) {
            for n in 0..2 {
                frame[n] = ((frame[n] as f64 - all[n]) * factor).round() as i64;
                frame[n + 2] = (frame[n + 2] as f64 * factor).round() as i64;
            }
        }
        for line in &mut shape.text {
            line.size = (f64::from(line.size) * factor).round() as u32;
        }
    }
}

pub(super) fn arrange(diagram: &Diagram, theme: &Theme, size: [i64; 2]) -> Vec<DiagramShape> {
    let [w, h] = size.map(|v| (v as f64 / Emu::PER_PT as f64).max(1.0));
    let mut maker = Maker {
        diagram,
        look: Look::new(diagram, theme),
        w,
        h,
        out: Vec::new(),
    };
    let mut roots = branches(diagram, 0, diagram.nodes.len());
    let info = diagram.layout.info();
    if roots.is_empty() {
        return Vec::new();
    }
    let recipe = &info.recipe;
    let Some((name, words)) = recipe.own.split_first() else {
        maker.follow(recipe, &roots, info.most);
        if diagram.reversed {
            maker.mirror();
        }
        keep_inside(&mut maker.out, size);
        return maker.out;
    };
    roots.truncate(info.most);
    match *name {
        "bullet_list" => maker.bullet_list(&roots),
        "column_list" => maker.column_list(&roots),
        "process" => maker.process(&roots),
        "down_process" => maker.down_process(&roots),
        "arrow_process" => maker.arrow_process(&roots),
        "chevrons" => maker.chevrons(&roots),
        "equation" => maker.equation(&roots),
        "equation2" => maker.down_equation(&roots),
        "cycle" => maker.cycle(&roots),
        "radial" => maker.radial(&roots),
        "org_chart" => maker.tree(&roots, &TreeKind::new(&["hangs"]), &[]),
        "hierarchy" => maker.tree(&roots, &TreeKind::new(&[]), &[]),
        "side_hierarchy" => maker.tree(&roots, &TreeKind::new(&["side"]), &[]),
        "tree" => maker.tree(&roots, &TreeKind::new(words), &recipe.boxes),
        "table" => maker.table(&roots, false),
        "architecture" => maker.table(&roots, true),
        "venn" => maker.venn(&roots),
        "target" => maker.target(&roots),
        "balance" => maker.balance(&roots),
        "matrix" => maker.matrix(&roots),
        "cycle_matrix" => maker.cycle_matrix(&roots),
        "pyramid" => maker.pyramid(&roots, false),
        "inverted_pyramid" => maker.pyramid(&roots, true),
        "triangles" => maker.triangles(&roots),
        _ => maker.block_list(&roots),
    }
    if diagram.reversed {
        maker.mirror();
    }
    keep_inside(&mut maker.out, size);
    maker.out
}

impl Maker<'_> {
    /// The text of an entry, and of all below it with bullets.
    fn texts(&self, branch: &Branch, whole: bool) -> Vec<(&str, u8)> {
        let end = if whole {
            self.diagram.end_of(branch.node)
        } else {
            branch.node + 1
        };
        self.span(branch.node, end)
    }

    fn below(&self, branch: &Branch) -> Vec<(&str, u8)> {
        self.span(branch.node + 1, self.diagram.end_of(branch.node))
            .into_iter()
            .collect()
    }

    /// Entries with bullets as deep as they are below the outermost ones.
    fn span(&self, from: usize, to: usize) -> Vec<(&str, u8)> {
        self.texts_from(from, to, 0)
    }

    /// Entries with bullets as deep as they are below this level.
    pub(super) fn texts_from(&self, from: usize, to: usize, level: u8) -> Vec<(&str, u8)> {
        let nodes = self.diagram.nodes.get(from..to).unwrap_or(&[]);
        let empty = |t: &'_ String| t.trim().is_empty();
        nodes
            .iter()
            .map(|n| {
                let shown = if empty(&n.text) { EMPTY_ENTRY } else { &n.text };
                (shown, n.level.saturating_sub(level))
            })
            .collect()
    }

    /// The text of an entry of a tree, where those below have their own shapes.
    fn own_texts(&self, branch: &Branch, whole: bool) -> Vec<(&str, u8)> {
        let node = branch.node;
        let level = self.diagram.nodes.get(node).map_or(0, |n| n.level);
        let end = if whole {
            self.diagram.end_of(node)
        } else {
            node + 1
        };
        self.texts_from(node, end, level)
    }

    /// One size that suits all of these texts in rooms of the same size.
    fn common(&self, all: &[Branch], whole: bool, w: f64, h: f64) -> f64 {
        let sizes = all
            .iter()
            .map(|b| fit(&self.texts(b, whole), w, h, LARGEST));
        sizes.fold(LARGEST, f64::min)
    }

    pub(super) fn add(&mut self, frame: Frame, geometry: Geometry, fill: Fill, line: Option<Line>) {
        self.out.push(DiagramShape {
            node: None,
            frame: frame.map(emu),
            turn: 0,
            flip: [false; 2],
            geometry,
            fill,
            line,
            text: Vec::new(),
            room: None,
            from_top: false,
            text_turn: 0,
        });
    }

    pub(super) fn preset(&mut self, frame: Frame, name: &str, fill: Fill, line: Option<Line>) {
        self.add(frame, Geometry::preset(name), fill, line);
    }

    /// Writes into the last shape.
    pub(super) fn write(&mut self, node: usize, texts: &[(&str, u8)], size: f64, tone: &Tone) {
        let text = texts.iter().map(|(text, bullet)| DiagramText {
            text: (*text).to_string(),
            bullet: *bullet,
            size: ((if *bullet > 0 { size * BELOW } else { size }) * 100.0) as u32,
            bold: false,
            tone: tone.clone(),
        });
        let text: Vec<DiagramText> = text.collect();
        if let Some(shape) = self.out.last_mut() {
            shape.node = Some(node);
            shape.text = text;
        }
    }

    pub(super) fn last(&mut self, change: impl FnOnce(&mut DiagramShape)) {
        if let Some(shape) = self.out.last_mut() {
            change(shape);
        }
    }

    /// A main shape with its text.
    pub(super) fn node(
        &mut self,
        at: (usize, usize),
        frame: Frame,
        shape: &str,
        text: (&[(&str, u8)], f64),
        node: usize,
    ) {
        let (fill, line, tone) = self.look.node(at.0, at.1);
        self.preset(frame, shape, fill, line);
        self.write(node, text.0, text.1, &tone);
        if shape == "ellipse" {
            // The largest rectangle in it
            self.last(|s| s.room = Some(inside(frame, 0.146_45).map(emu)));
        }
    }

    fn mirror(&mut self) {
        let whole = emu(self.w);
        for shape in &mut self.out {
            for frame in std::iter::once(&mut shape.frame).chain(&mut shape.room) {
                frame[0] = whole - frame[0] - frame[2];
            }
            shape.flip[0] = !shape.flip[0];
            shape.turn = (21_600_000 - shape.turn) % 21_600_000;
        }
    }

    // ----------------------------------------------------------------------------------- lists

    fn block_list(&mut self, all: &[Branch]) {
        let n = all.len();
        let side = |cols: usize| {
            let rows = n.div_ceil(cols) as f64;
            let cols = cols as f64;
            (self.w / (cols + 0.1 * (cols - 1.0))).min(self.h / (0.6 * rows + 0.1 * (rows - 1.0)))
        };
        let cols = (1..=n)
            .max_by(|a, b| side(*a).total_cmp(&side(*b)))
            .unwrap_or(1);
        let (w, rows) = (side(cols), n.div_ceil(cols));
        let (h, gap) = (w * 0.6, w * 0.1);
        let top = (self.h - rows as f64 * h - (rows - 1) as f64 * gap) / 2.0;
        let size = self.common(all, true, w, h);
        for (i, branch) in all.iter().enumerate() {
            let (row, col) = (i / cols, i % cols);
            let here = (n - row * cols).min(cols) as f64;
            let left = (self.w - here * w - (here - 1.0) * gap) / 2.0;
            let frame = [
                left + col as f64 * (w + gap),
                top + row as f64 * (h + gap),
                w,
                h,
            ];
            let texts = owned(&self.texts(branch, true));
            self.node((i, n), frame, "rect", (&lent(&texts), size), branch.node);
            let many = texts.len() > 1;
            self.last(|s| s.from_top = many);
        }
    }

    fn bullet_list(&mut self, all: &[Branch]) {
        let n = all.len();
        let mut size = LARGEST;
        let plan = |maker: &Self, size: f64| -> Option<Vec<(f64, f64)>> {
            let mut out = Vec::new();
            for branch in all {
                let head = height(&maker.texts(branch, false), maker.w - size * 1.4, size)?;
                let below = maker.below(branch);
                let body = if below.is_empty() {
                    size * 0.25
                } else {
                    height(&below, maker.w - size * 1.6, size)? + size * 0.4
                };
                out.push((head + size * 0.75, body));
            }
            let sum: f64 = out.iter().map(|(a, b)| a + b).sum();
            (sum <= maker.h).then_some(out)
        };
        let parts = loop {
            if let Some(parts) = plan(self, size) {
                break parts;
            }
            size -= 0.5;
            if size <= SMALLEST {
                let each = self.h / n as f64;
                break vec![(each * 0.55, each * 0.45); n];
            }
        };
        let used: f64 = parts.iter().map(|(a, b)| a + b).sum();
        let mut y = (self.h - used) / 2.0;
        for (i, (branch, (head, body))) in all.iter().zip(parts).enumerate() {
            let texts = owned(&self.texts(branch, false));
            let frame = [0.0, y, self.w, head];
            self.node(
                (i, n),
                frame,
                "roundRect",
                (&lent(&texts), size),
                branch.node,
            );
            let pad = head * 0.05 + size * 0.2;
            let room = [pad, y, self.w - pad * 2.0, head].map(emu);
            self.last(|s| s.room = Some(room));
            // The heading starts at the left.
            self.last(|s| s.from_top = false);
            y += head;
            let below = owned(&self.below(branch));
            if !below.is_empty() {
                let frame = [size * 0.3, y, self.w - size * 0.3, body];
                self.preset(frame, "rect", Fill::None, None);
                let dark = Tone::theme(crate::style::ThemeColorSlot::Dark1);
                self.write(branch.node + 1, &lent(&below), size, &dark);
                self.last(|s| s.from_top = true);
            }
            y += body;
        }
    }

    fn column_list(&mut self, all: &[Branch]) {
        let n = all.len();
        let w = self.w / (n as f64 + 0.14 * (n as f64 - 1.0));
        let head = (w * 0.4).min(self.h * 0.25);
        let size = self.common(all, false, w, head);
        let most = self.h - head;
        let bodies: Vec<_> = all.iter().map(|b| owned(&self.below(b))).collect();
        let small = bodies
            .iter()
            .filter(|b| !b.is_empty())
            .map(|b| fit(&lent(b), w, most, size.min(28.0)))
            .fold(size.min(28.0), f64::min);
        let need = bodies
            .iter()
            .filter_map(|b| height(&lent(b), w - small * 0.4, small))
            .fold(0.0, f64::max);
        let body = (need + small).clamp((w * 0.45).min(most), most);
        let top = (self.h - head - body) / 2.0;
        for (i, branch) in all.iter().enumerate() {
            let x = i as f64 * w * 1.14;
            let texts = owned(&self.texts(branch, false));
            let frame = [x, top, w, head];
            self.node((i, n), frame, "rect", (&lent(&texts), size), branch.node);
            let (fill, line, tone) = self.look.soft(i, n);
            self.preset([x, top + head, w, body], "rect", fill, line);
            if !bodies[i].is_empty() {
                self.write(branch.node + 1, &lent(&bodies[i]), small, &tone);
                self.last(|s| s.from_top = true);
            }
        }
    }

    // --------------------------------------------------------------------------------- process

    pub(super) fn arrow_between(
        &mut self,
        at: (usize, usize),
        middle: (f64, f64),
        size: (f64, f64),
        turn: f64,
    ) {
        let fill = self.look.arrow(at.0, at.1);
        self.preset(centered(middle, size.0, size.1), "rightArrow", fill, None);
        self.last(|s| s.turn = (turn * 60_000.0).rem_euclid(21_600_000.0) as i32);
    }

    fn process(&mut self, all: &[Branch]) {
        let n = all.len();
        let w = self.w / (n as f64 + 0.4 * (n as f64 - 1.0));
        let mut h = (w * 0.6).min(self.h);
        // Long lists below the headings need more room.
        let deep = all.iter().any(|b| !b.below.is_empty());
        if deep {
            h = (w * 1.2).min(self.h);
        }
        let size = self.common(all, true, w * 0.94, h * 0.94);
        for (i, branch) in all.iter().enumerate() {
            let x = i as f64 * w * 1.4;
            let frame = [x, (self.h - h) / 2.0, w, h];
            if i > 0 {
                let middle = (x - w * 0.2, self.h / 2.0);
                self.arrow_between((i - 1, n - 1), middle, (w * 0.212, w * 0.248), 0.0);
            }
            let texts = owned(&self.texts(branch, true));
            let node = branch.node;
            self.small_round((i, n), frame, &texts, size, node);
        }
    }

    fn small_round(
        &mut self,
        at: (usize, usize),
        frame: Frame,
        texts: &[(String, u8)],
        size: f64,
        node: usize,
    ) {
        self.node(at, frame, "roundRect", (&lent(texts), size), node);
        let many = texts.len() > 1;
        self.last(|s| {
            s.geometry = Geometry::Preset {
                name: "roundRect".into(),
                adjust: vec![("adj".into(), 10_000)],
            };
            s.from_top = many;
        });
    }

    fn down_process(&mut self, all: &[Branch]) {
        let n = all.len();
        let h = self.h / (n as f64 + 0.5 * (n as f64 - 1.0));
        let w = (h * 3.2).min(self.w);
        let size = self.common(all, true, w * 0.94, h * 0.94);
        for (i, branch) in all.iter().enumerate() {
            let y = i as f64 * h * 1.5;
            if i > 0 {
                let middle = (self.w / 2.0, y - h * 0.25);
                self.arrow_between((i - 1, n - 1), middle, (h * 0.375, h * 0.45), 90.0);
            }
            let frame = [(self.w - w) / 2.0, y, w, h];
            let texts = owned(&self.texts(branch, true));
            self.small_round((i, n), frame, &texts, size, branch.node);
        }
    }

    fn arrow_process(&mut self, all: &[Branch]) {
        let n = all.len();
        let fill = self.look.soft(0, 1).0;
        self.preset(
            [self.w * 0.075, 0.0, self.w * 0.85, self.h],
            "rightArrow",
            fill,
            None,
        );
        let w = (self.w / (n as f64 + 0.05 * (n as f64 - 1.0))).min(self.w * 0.3);
        let h = self.h * 0.4;
        let gap = ((self.w - w * n as f64) / (n as f64 + 1.0)).min(w * 0.12);
        let left = (self.w - w * n as f64 - gap * (n as f64 - 1.0)) / 2.0;
        let size = self.common(all, true, w * 0.92, h * 0.92);
        for (i, branch) in all.iter().enumerate() {
            let frame = [left + i as f64 * (w + gap), self.h * 0.3, w, h];
            let texts = owned(&self.texts(branch, true));
            let many = texts.len() > 1;
            self.node(
                (i, n),
                frame,
                "roundRect",
                (&lent(&texts), size),
                branch.node,
            );
            self.last(|s| s.from_top = many);
        }
    }

    fn chevrons(&mut self, all: &[Branch]) {
        let n = all.len();
        let w = self.w / (n as f64 - 0.1 * (n as f64 - 1.0));
        let h = (w * 0.4).min(self.h);
        let deep = all.iter().any(|b| !b.below.is_empty());
        let body = if deep { (self.h - h).min(w * 0.8) } else { 0.0 };
        let top = (self.h - h - body) / 2.0;
        let size = self.common(all, false, w - h * 1.1, h);
        let bodies: Vec<_> = all.iter().map(|b| owned(&self.below(b))).collect();
        let small = bodies
            .iter()
            .filter(|b| !b.is_empty())
            .map(|b| fit(&lent(b), w * 0.8, body, size.min(28.0)))
            .fold(size.min(28.0), f64::min);
        for (i, branch) in all.iter().enumerate() {
            let x = i as f64 * w * 0.9;
            let texts = owned(&self.texts(branch, false));
            let frame = [x, top, w, h];
            self.node((i, n), frame, "chevron", (&lent(&texts), size), branch.node);
            let room = [x + h / 2.0, top, w - h, h].map(emu);
            self.last(|s| s.room = Some(room));
            if !bodies[i].is_empty() {
                self.preset([x, top + h, w * 0.8, body], "rect", Fill::None, None);
                let dark = Tone::theme(crate::style::ThemeColorSlot::Dark1);
                self.write(branch.node + 1, &lent(&bodies[i]), small, &dark);
                self.last(|s| s.from_top = true);
            }
        }
    }

    fn equation(&mut self, all: &[Branch]) {
        let n = all.len();
        let between = 0.742;
        let d = (self.w / (n as f64 + between * (n as f64 - 1.0))).min(self.h);
        let left = (self.w - d * (n as f64 + between * (n as f64 - 1.0))) / 2.0;
        let size = self.common(all, true, d * 0.707, d * 0.707);
        for (i, branch) in all.iter().enumerate() {
            let x = left + i as f64 * d * (1.0 + between);
            if i > 0 {
                let sign = if i + 1 == n { "mathEqual" } else { "mathPlus" };
                let fill = self.look.arrow(i - 1, n - 1);
                let middle = (x - d * between / 2.0, self.h / 2.0);
                self.preset(centered(middle, d * 0.58, d * 0.58), sign, fill, None);
            }
            let frame = [x, (self.h - d) / 2.0, d, d];
            let texts = owned(&self.texts(branch, true));
            self.node((i, n), frame, "ellipse", (&lent(&texts), size), branch.node);
        }
    }

    // ----------------------------------------------------------------------------------- cycle

    fn cycle(&mut self, all: &[Branch]) {
        let n = all.len();
        let side = self.w.min(self.h);
        let step = std::f64::consts::TAU / n as f64;
        // Middles are 1.45 circles from each other.
        let reach = if n > 1 {
            1.45 / (step / 2.0).sin()
        } else {
            0.0
        };
        let d = side / (reach + 1.0);
        let r = d * reach / 2.0;
        let place = |i: f64| {
            let angle = i * step - std::f64::consts::FRAC_PI_2;
            (
                self.w / 2.0 + r * angle.cos(),
                self.h / 2.0 + r * angle.sin(),
            )
        };
        let places: Vec<(f64, f64)> = (0..n).map(|i| place(i as f64)).collect();
        let size = self.common(all, true, d * 0.707, d * 0.707);
        for (i, branch) in all.iter().enumerate() {
            let texts = owned(&self.texts(branch, true));
            let frame = centered(places[i], d, d);
            self.node((i, n), frame, "ellipse", (&lent(&texts), size), branch.node);
        }
        for i in 0..n {
            if n < 2 {
                break;
            }
            let (a, b) = (places[i], places[(i + 1) % n]);
            let turn = (b.1 - a.1).atan2(b.0 - a.0);
            let mut middle = (f64::midpoint(a.0, b.0), f64::midpoint(a.1, b.1));
            if n == 2 {
                // There and back beside each other
                let aside = d * 0.25;
                middle = (
                    middle.0 - turn.sin() * -aside,
                    middle.1 + turn.cos() * -aside,
                );
            }
            self.arrow_between((i, n), middle, (d * 0.27, d * 0.34), turn.to_degrees());
        }
    }

    fn radial(&mut self, all: &[Branch]) {
        let center = &all[0];
        let outer: Vec<&Branch> = center.below.iter().chain(&all[1..]).collect();
        let n = outer.len();
        let side = self.w.min(self.h);
        let step = std::f64::consts::TAU / n.max(1) as f64;
        let apart = if n > 2 {
            (1.12 / (2.0 * (step / 2.0).sin())).max(1.3)
        } else {
            1.3
        };
        let d = if n == 0 {
            side
        } else {
            side / (2.0 * apart + 1.0)
        };
        let (r, middle) = (d * apart, (self.w / 2.0, self.h / 2.0));
        let sizes = outer.iter().map(|b| self.own_texts(b, true));
        let sizes = sizes.chain([self.own_texts(center, false)]);
        let size = sizes
            .map(|t| fit(&t, d * 0.707, d * 0.707, LARGEST))
            .fold(LARGEST, f64::min);
        let place = |i: usize| {
            let angle = i as f64 * step - std::f64::consts::FRAC_PI_2;
            (middle.0 + r * angle.cos(), middle.1 + r * angle.sin())
        };
        for i in 0..n {
            self.join(&[middle, place(i)], i, n);
        }
        let texts = owned(&self.own_texts(center, false));
        let frame = centered(middle, d, d);
        self.node(
            (0, n + 1),
            frame,
            "ellipse",
            (&lent(&texts), size),
            center.node,
        );
        for (i, branch) in outer.iter().enumerate() {
            let texts = owned(&self.own_texts(branch, true));
            let frame = centered(place(i), d, d);
            let at = (i + 1, n + 1);
            self.node(at, frame, "ellipse", (&lent(&texts), size), branch.node);
        }
    }

    // ------------------------------------------------------------------------------- hierarchy

    /// A line through these points, one shape for each part: every program draws those.
    pub(super) fn join(&mut self, points: &[(f64, f64)], n: usize, count: usize) {
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let frame = [
                a.0.min(b.0),
                a.1.min(b.1),
                (b.0 - a.0).abs(),
                (b.1 - a.1).abs(),
            ];
            let line = Line::new(self.look.tone(n, count), 1.0);
            self.preset(frame, "line", Fill::None, Some(line));
            // The usual one goes from the top left to the bottom right.
            let rises = (b.0 - a.0) * (b.1 - a.1) < 0.0;
            self.last(|s| s.flip[1] = rises);
        }
    }

    fn tree(&mut self, all: &[Branch], kind: &TreeKind, parts: &[Part]) {
        // Entries beside the tree are the names of its levels.
        let (all, labels) = if kind.labels {
            all.split_at(1)
        } else {
            (all, &[][..])
        };
        let mut boxes: Vec<TreeBox<'_>> = Vec::new();
        let mut edge = 0.0;
        let mut deep: f64 = 0.0;
        for branch in all {
            let (w, h) = self.place_branch(branch, (edge, 0.0), 0, kind, &mut boxes);
            edge += w + kind.gap;
            deep = deep.max(h);
        }
        edge -= kind.gap;
        // Across is down for a tree that grows to the right.
        let (wide, high) = if kind.side {
            (deep, edge)
        } else {
            (edge, deep)
        };
        // Room for the names of the levels, at the left or above.
        let aside = if labels.is_empty() { 0.0 } else { 0.22 };
        let (left, top) = if kind.side {
            (0.0, self.h * aside * 0.6)
        } else {
            (self.w * aside, 0.0)
        };
        let (whole_w, whole_h) = (self.w - left, self.h - top);
        let unit = (whole_w / wide).min(whole_h / high);
        let (dx, dy) = (
            left + (whole_w - wide * unit) / 2.0,
            top + (whole_h - high * unit) / 2.0,
        );
        let spot = |(x, y): (f64, f64)| {
            let (x, y) = if kind.side { (y, x) } else { (x, y) };
            (dx + x * unit, dy + y * unit)
        };
        let (w, h) = if kind.side {
            (kind.high, 1.0)
        } else {
            (1.0, kind.high)
        };
        let (w, h) = (w * unit, h * unit);
        let count = boxes.iter().map(|b| b.level).max().unwrap_or(0) + 1;
        let rows: Vec<Frame> = (0..labels.len().min(count))
            .map(|level| {
                let at = level as f64 * (kind.high + kind.level) - kind.level * 0.2;
                let size = (kind.high + kind.level * 0.4) * unit;
                let (x, y) = spot((0.0, at.max(0.0)));
                let size = size.min(if kind.side { self.w - x } else { self.h - y });
                if kind.side {
                    [x, 0.0, size, self.h]
                } else {
                    [0.0, y, self.w, size]
                }
            })
            .collect();
        self.level_names(labels, &rows, kind.side, if kind.side { top } else { left });
        for item in &boxes {
            if !item.line.is_empty() {
                let points: Vec<(f64, f64)> = item.line.iter().map(|p| spot(*p)).collect();
                self.join(&points, 0, 1);
            }
        }
        if !parts.is_empty() && !kind.tall {
            let frames = boxes.iter().map(|item| {
                let (x, y) = spot(item.at);
                ([x, y, w, h], item.branch, item.level)
            });
            let frames: Vec<_> = frames.collect();
            self.tree_box(parts, &frames, count);
            return;
        }
        let size = boxes
            .iter()
            .map(|b| fit(&self.own_texts(b.branch, false), w, h, LARGEST))
            .fold(LARGEST, f64::min);
        for item in &boxes {
            let (x, y) = spot(item.at);
            let node = item.branch.node;
            let texts = owned(&self.own_texts(item.branch, false));
            let shape = if kind.hangs { "rect" } else { "roundRect" };
            let texts = lent(&texts);
            let mut frame = [x, y, w, h];
            let mut size = size;
            let upright = kind.tall && item.level == 0;
            if upright {
                // A long box at the side, with its text from the bottom to the top.
                let long = (high * unit).min(self.h).min(unit * 5.0);
                let middle = (x + w - h / 2.0, y + h / 2.0);
                frame = centered(middle, long, h);
                size = fit(&texts, long, h, LARGEST);
            }
            let at = (item.level, count);
            self.node(at, frame, shape, (&texts, size), node);
            if upright {
                self.last(|s| {
                    s.turn = UPWARDS;
                    s.text_turn = UPWARDS;
                });
            }
            if !kind.hangs {
                self.last(|s| {
                    s.geometry = Geometry::Preset {
                        name: "roundRect".into(),
                        adjust: vec![("adj".into(), if kind.tall { 0 } else { 10_000 })],
                    };
                });
            }
        }
    }

    /// Bands behind the levels of a tree, with their names.
    fn level_names(&mut self, labels: &[Branch], rows: &[Frame], side: bool, room: f64) {
        let names: Vec<Frame> = rows
            .iter()
            .map(|[x, y, w, h]| {
                if side {
                    [*x, *y, *w, room]
                } else {
                    [*x, *y, room, *h]
                }
            })
            .collect();
        let sizes = labels.iter().zip(&names);
        let sizes = sizes.map(|(b, f)| fit(&self.texts(b, true), f[2] * 0.94, f[3], 40.0));
        let size = sizes.fold(LARGEST, f64::min);
        for ((label, row), name) in labels.iter().zip(rows).zip(&names) {
            let (fill, line, tone) = self.look.soft(0, 1);
            self.preset(*row, "roundRect", fill, line);
            let texts = owned(&self.texts(label, true));
            self.write(label.node, &lent(&texts), size, &tone);
            let (name, small) = (*name, vec![("adj".to_string(), 10_000)]);
            self.last(|s| {
                s.geometry = Geometry::Preset {
                    name: "roundRect".into(),
                    adjust: small,
                };
                s.room = Some(name.map(emu));
            });
        }
    }

    /// Puts an entry above those below it. Gives how much room they took, with a box as one.
    fn place_branch<'b>(
        &self,
        branch: &'b Branch,
        (left, top): (f64, f64),
        level: usize,
        kind: &TreeKind,
        out: &mut Vec<TreeBox<'b>>,
    ) -> (f64, f64) {
        let own = out.len();
        out.push(TreeBox {
            branch,
            level,
            at: (left, top),
            line: Vec::new(),
        });
        let helper = |b: &&Branch| kind.hangs && self.diagram.nodes[b.node].assistant;
        let helpers: Vec<&Branch> = branch.below.iter().filter(helper).collect();
        let others: Vec<&Branch> = branch.below.iter().filter(|b| !helper(b)).collect();
        let below = top + kind.high;
        if helpers.is_empty() && others.is_empty() {
            return (1.0, kind.high);
        }
        let hang = kind.hangs
            && level > 0
            && helpers.is_empty()
            && others.iter().all(|b| b.below.is_empty());
        if hang {
            let mut y = below;
            for child in &others {
                y += kind.level;
                let place = out.len();
                self.place_branch(child, (left + 0.25, y), level + 1, kind, out);
                let (x, middle) = (left + 0.1, y + kind.high / 2.0);
                out[place].line = vec![(x, below), (x, middle), (left + 0.25, middle)];
                y += kind.high;
            }
            return (1.25, y - top);
        }
        // Assistants stand in pairs beside the line down.
        let rows = helpers.len().div_ceil(2);
        let mut next = below + kind.level + rows as f64 * (kind.high + kind.level);
        let mut x = left;
        let mut deep = next - kind.level;
        let mut middles = Vec::new();
        for child in &others {
            let place = out.len();
            let (w, h) = self.place_branch(child, (x, next), level + 1, kind, out);
            middles.push((place, out[place].at.0 + 0.5));
            x += w + kind.gap;
            deep = deep.max(next + h);
        }
        let mut wide = (x - kind.gap - left).max(1.0);
        let mut center = match (middles.first(), middles.last()) {
            (Some(a), Some(b)) => f64::midpoint(a.1, b.1),
            _ => left + 0.5,
        };
        if rows > 0 {
            // Room for them on both sides
            let sides = if helpers.len() > 1 { 1.0 } else { 0.0 };
            let need = 1.0 + kind.gap / 2.0;
            let shift = (left + need - center).max(0.0);
            if shift > 0.0 {
                for item in &mut out[own + 1..] {
                    item.at.0 += shift;
                    item.line.iter_mut().for_each(|p| p.0 += shift);
                }
                for middle in &mut middles {
                    middle.1 += shift;
                }
                center += shift;
                wide += shift;
            }
            wide = wide
                .max(center - left + need * sides)
                .max(center - left + 0.5);
        }
        out[own].at.0 = center - 0.5;
        for (n, child) in helpers.iter().enumerate() {
            let y = below + kind.level + (n / 2) as f64 * (kind.high + kind.level);
            let on_left = n % 2 == 0;
            let half = kind.gap / 2.0;
            let x = if on_left {
                center - half - 1.0
            } else {
                center + half
            };
            let middle = y + kind.high / 2.0;
            let edge = if on_left { x + 1.0 } else { x };
            out.push(TreeBox {
                branch: child,
                level: level + 1,
                at: (x, y),
                line: vec![(center, below), (center, middle), (edge, middle)],
            });
        }
        if others.is_empty() {
            next -= kind.level;
        }
        let bend = next - kind.level / 2.0;
        for (place, middle) in middles {
            out[place].line = if (middle - center).abs() < 1e-6 {
                vec![(center, below), (center, next)]
            } else {
                vec![
                    (center, below),
                    (center, bend),
                    (middle, bend),
                    (middle, next),
                ]
            };
        }
        (wide, deep - top)
    }

    // ---------------------------------------------------------------------------- relationship

    fn venn(&mut self, all: &[Branch]) {
        let n = all.len();
        let step = std::f64::consts::TAU / n as f64;
        let reach = match n {
            1 => 0.0,
            2 | 3 => 0.36,
            _ => 0.36 + 0.04 * (n as f64 - 3.0),
        };
        let start = if n == 2 {
            std::f64::consts::PI
        } else {
            -std::f64::consts::FRAC_PI_2
        };
        let points: Vec<(f64, f64)> = (0..n)
            .map(|i| start + i as f64 * step)
            .map(|a| (reach * a.cos(), reach * a.sin()))
            .collect();
        let edge = |pick: fn(&(f64, f64)) -> f64| {
            let all = points.iter().map(pick);
            all.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)))
        };
        let (xs, ys) = (edge(|p| p.0), edge(|p| p.1));
        let d = (self.w / (xs.1 - xs.0 + 1.0)).min(self.h / (ys.1 - ys.0 + 1.0));
        let middle = (
            self.w / 2.0 - f64::midpoint(xs.0, xs.1) * d,
            self.h / 2.0 - f64::midpoint(ys.0, ys.1) * d,
        );
        let out = if n > 1 { 0.45 } else { 0.0 };
        let (w, h) = if n > 1 {
            (d * 0.52, d * 0.4)
        } else {
            (d * 0.7, d * 0.7)
        };
        let size = self.common(all, true, w, h);
        for (i, branch) in all.iter().enumerate() {
            let (x, y) = (middle.0 + points[i].0 * d, middle.1 + points[i].1 * d);
            let tone = self.look.tone(i, n);
            let see = Tone {
                opacity: tone.opacity / 2,
                ..tone
            };
            let line = Line::new(Tone::theme(crate::style::ThemeColorSlot::Light1), 1.0);
            self.preset(
                centered((x, y), d, d),
                "ellipse",
                Fill::Solid(see),
                Some(line),
            );
            let dark = Tone::theme(crate::style::ThemeColorSlot::Dark1);
            let texts = owned(&self.texts(branch, true));
            self.write(branch.node, &lent(&texts), size, &dark);
            // Where only this circle is
            let away = (x + points[i].0 * d * out, y + points[i].1 * d * out);
            self.last(|s| s.room = Some(centered(away, w, h).map(emu)));
        }
    }

    fn target(&mut self, all: &[Branch]) {
        let n = all.len();
        let d = (self.w * 0.58).min(self.h * 0.92);
        let middle = (d / 2.0, self.h - d / 2.0);
        for i in (0..n).rev() {
            let own = d * (i as f64 + 0.6) / (n as f64 - 0.4);
            let (fill, line, _) = self.look.node(i, n);
            self.preset(centered(middle, own, own), "ellipse", fill, line);
            self.last(|s| s.node = Some(all[i].node));
        }
        let row = (self.h - d / 2.0) / n as f64;
        let (x, w) = (d * 1.06, self.w - d * 1.06);
        let size = self.common(all, true, w, row).min(40.0);
        for (i, branch) in all.iter().enumerate() {
            let y = i as f64 * row;
            let own = d * (i as f64 + 0.6) / (n as f64 - 0.4);
            let from = (x - d * 0.02, y + row / 2.0);
            let turn = (n - i) as f64 / (n as f64 + 0.6) * -0.35 - 0.1;
            let edge = own / 2.0 * 0.8;
            let to = (middle.0 + edge * turn.cos(), middle.1 + edge * turn.sin());
            self.join(&[from, (from.0 - d * 0.06, from.1), to], 0, 1);
            self.preset([x, y, w, row], "rect", Fill::None, None);
            let dark = Tone::theme(crate::style::ThemeColorSlot::Dark1);
            let texts = owned(&self.texts(branch, true));
            self.write(branch.node, &lent(&texts), size, &dark);
        }
    }

    // ----------------------------------------------------------------------- matrix and pyramid

    fn matrix(&mut self, all: &[Branch]) {
        let side = self.w.min(self.h);
        let (x, y) = ((self.w - side) / 2.0, (self.h - side) / 2.0);
        let (fill, line, _) = self.look.soft(0, 1);
        self.preset([x, y, side, side], "diamond", fill, line);
        let (own, start, step) = (side * 0.39, side * 0.095, side * 0.42);
        let size = self.common(all, true, own * 0.92, own * 0.92);
        for (i, branch) in all.iter().enumerate() {
            let place = |k: usize| start + k as f64 * step;
            let frame = [x + place(i % 2), y + place(i / 2), own, own];
            let texts = owned(&self.texts(branch, true));
            let many = texts.len() > 1;
            let at = (i, all.len());
            self.node(at, frame, "roundRect", (&lent(&texts), size), branch.node);
            self.last(|s| s.from_top = many);
        }
    }

    /// Entries in a table: each as wide as all below it.
    fn table(&mut self, all: &[Branch], from_bottom: bool) {
        fn leaves(branch: &Branch) -> usize {
            branch.below.iter().map(leaves).sum::<usize>().max(1)
        }
        fn depth(branch: &Branch) -> usize {
            1 + branch.below.iter().map(depth).max().unwrap_or(0)
        }
        let columns: usize = all.iter().map(leaves).sum();
        let rows = all.iter().map(depth).max().unwrap_or(1);
        let gap = 0.08;
        let w = self.w / (columns as f64 + gap * (columns as f64 - 1.0));
        let h = self.h / (rows as f64 + gap * (rows as f64 - 1.0));
        let mut found: Vec<(&Branch, usize, usize, usize)> = Vec::new();
        let mut open: Vec<(&Branch, usize, usize)> = Vec::new();
        let mut at = 0;
        for branch in all {
            open.push((branch, 0, at));
            at += leaves(branch);
        }
        while let Some((branch, row, column)) = open.pop() {
            found.push((branch, row, column, leaves(branch)));
            let mut at = column;
            for child in &branch.below {
                open.push((child, row + 1, at));
                at += leaves(child);
            }
        }
        found.sort_by_key(|f| f.0.node);
        let mut sizes = vec![LARGEST; rows];
        let wide = |count: usize| w * (count as f64 + gap * (count as f64 - 1.0));
        for (branch, row, _, count) in &found {
            let size = fit(&self.own_texts(branch, false), wide(*count), h, LARGEST);
            sizes[*row] = sizes[*row].min(size);
        }
        for (branch, row, column, count) in found {
            let place = if from_bottom { rows - 1 - row } else { row };
            let frame = [
                column as f64 * w * (1.0 + gap),
                place as f64 * h * (1.0 + gap),
                wide(count),
                h,
            ];
            let texts = owned(&self.own_texts(branch, false));
            self.small_round((row, rows), frame, &texts, sizes[row], branch.node);
        }
    }

    /// The last entry is what the others make.
    fn down_equation(&mut self, all: &[Branch]) {
        let Some((sum, parts)) = all.split_last() else {
            return;
        };
        let n = parts.len();
        let count = all.len();
        let large = (self.w * 0.42).min(self.h);
        let left = if n == 0 {
            (self.w - large) / 2.0
        } else {
            self.w - large
        };
        let whole = n as f64 + 0.7 * (n as f64 - 1.0);
        let d = (self.h / whole.max(1.0)).min(self.w * 0.36);
        let size = parts.iter().map(|b| self.texts(b, true));
        let size = size
            .map(|t| fit(&t, d * 0.707, d * 0.707, LARGEST))
            .fold(LARGEST, f64::min);
        let x = (left - d - large * 0.4).max(0.0) / 2.0;
        let top = (self.h - d * whole) / 2.0;
        for (i, branch) in parts.iter().enumerate() {
            let y = top + i as f64 * d * 1.7;
            if i > 0 {
                let fill = self.look.arrow(i - 1, count);
                let middle = (x + d / 2.0, y - d * 0.35);
                self.preset(centered(middle, d * 0.5, d * 0.5), "mathPlus", fill, None);
            }
            let texts = owned(&self.texts(branch, true));
            let at = (i, count);
            self.node(
                at,
                [x, y, d, d],
                "ellipse",
                (&lent(&texts), size),
                branch.node,
            );
        }
        if n > 0 {
            let middle = (f64::midpoint(x + d, left), self.h / 2.0);
            let long = ((left - x - d) * 0.6).max(1.0);
            self.arrow_between((n - 1, count), middle, (long, long * 1.1), 0.0);
        }
        let texts = owned(&self.texts(sum, true));
        let size = fit(&lent(&texts), large * 0.707, large * 0.707, LARGEST);
        let frame = [left, (self.h - large) / 2.0, large, large];
        self.node(
            (n, count),
            frame,
            "ellipse",
            (&lent(&texts), size),
            sum.node,
        );
    }

    /// Two sides on a beam, lower where there is more.
    fn balance(&mut self, all: &[Branch]) {
        const MOST: usize = 4;
        let (w, h) = (self.w.min(self.h * 1.3), self.h);
        let left = (self.w - w) / 2.0;
        let (side, row) = (w * 0.36, h * 0.15);
        let beam = h * 0.83;
        let heavy = |n: usize| all.get(n).map_or(0, |b| b.below.len().min(MOST));
        let tilt = match heavy(1).cmp(&heavy(0)) {
            std::cmp::Ordering::Less => -1.0,
            std::cmp::Ordering::Equal => 0.0,
            std::cmp::Ordering::Greater => 1.0,
        };
        let arrow = self.look.arrow(0, 1);
        let base = centered((left + w / 2.0, h * 0.925), h * 0.15, h * 0.15);
        self.preset(base, "triangle", arrow.clone(), None);
        let frame = centered((left + w / 2.0, beam), w * 0.9, h * 0.035);
        self.preset(frame, "rect", arrow, None);
        self.last(|s| {
            s.turn = if tilt < 0.0 {
                21_360_000
            } else {
                (tilt * 240_000.0) as i32
            }
        });
        let below = all.iter().flat_map(|b| b.below.iter().take(MOST));
        let small = below.map(|b| fit(&self.own_texts(b, true), side, row * 0.9, LARGEST));
        let small = small.fold(LARGEST, f64::min);
        let size = self.common(all, false, side, row);
        for (n, branch) in all.iter().enumerate() {
            let x = left + if n == 0 { w * 0.09 } else { w * 0.55 };
            let sink = if n == 0 { -tilt } else { tilt } * h * 0.025;
            let texts = owned(&self.texts(branch, false));
            let at = (n, all.len());
            let head = [x, 0.0, side, row];
            self.node(at, head, "roundRect", (&lent(&texts), size), branch.node);
            for (i, child) in branch.below.iter().take(MOST).enumerate() {
                let y = beam - h * 0.02 + sink - (i + 1) as f64 * row;
                let texts = owned(&self.own_texts(child, true));
                let frame = [x, y, side, row * 0.93];
                self.small_round(at, frame, &texts, small, child.node);
            }
        }
    }

    /// Four quarters of a circle, with lists in the corners.
    fn cycle_matrix(&mut self, all: &[Branch]) {
        let count = all.len();
        let middle = (self.w / 2.0, self.h / 2.0);
        let r = self.h.min(self.w) * 0.36;
        let (w, h) = (self.w * 0.4, self.h * 0.32);
        let bodies: Vec<_> = all.iter().map(|b| owned(&self.below(b))).collect();
        let free = w - r * 0.45;
        let small = bodies.iter().filter(|b| !b.is_empty());
        let small = small.map(|b| fit(&lent(b), free, h, 28.0));
        let small = small.fold(28.0, f64::min);
        let sides = [(false, false), (true, false), (true, true), (false, true)];
        for (i, (branch, (right, low))) in all.iter().zip(sides).enumerate() {
            if bodies[i].is_empty() {
                continue;
            }
            let x = if right { self.w - w } else { 0.0 };
            let y = if low { self.h - h } else { 0.0 };
            let (_, line, _) = self.look.node(i, count);
            let tone = self.look.tone(i, count);
            let line = line.map(|l| Line { tone, ..l });
            let light = Tone::theme(crate::style::ThemeColorSlot::Light1);
            self.preset([x, y, w, h], "roundRect", Fill::Solid(light), line);
            let dark = Tone::theme(crate::style::ThemeColorSlot::Dark1);
            self.write(branch.node + 1, &lent(&bodies[i]), small, &dark);
            let room = [if right { x + w - free } else { x }, y, free, h];
            self.last(|s| {
                s.from_top = true;
                s.room = Some(room.map(emu));
            });
        }
        let size = self.common(all, false, r * 0.66, r * 0.5);
        for (i, (branch, (right, low))) in all.iter().zip(sides).enumerate() {
            let gap = r * 0.02;
            let corner = |far: bool, at: f64| if far { at + gap } else { at - gap };
            let center = (corner(right, middle.0), corner(low, middle.1));
            let start = [10_800_000, 16_200_000, 0, 5_400_000][i];
            let (fill, line, tone) = self.look.node(i, count);
            let geometry = Geometry::Preset {
                name: "pie".into(),
                adjust: vec![
                    ("adj1".into(), start),
                    ("adj2".into(), (start + 5_400_000) % 21_600_000),
                ],
            };
            self.add(centered(center, r * 2.0, r * 2.0), geometry, fill, line);
            let texts = owned(&self.texts(branch, false));
            self.write(branch.node, &lent(&texts), size, &tone);
            let out = |far: bool, at: f64| if far { at + r * 0.42 } else { at - r * 0.42 };
            let place = (out(right, center.0), out(low, center.1));
            let room = centered(place, r * 0.66, r * 0.5);
            self.last(|s| s.room = Some(room.map(emu)));
        }
    }

    /// A triangle of triangles.
    fn triangles(&mut self, all: &[Branch]) {
        let count = all.len();
        let rows = (1..=count).find(|r| r * r >= count).unwrap_or(1);
        // Rows that are not needed for the entries are not there.
        let side = (self.w / rows as f64).min(self.h / rows as f64 * 1.155);
        let high = side / 1.155;
        let (left, top) = (
            (self.w - side * rows as f64) / 2.0,
            (self.h - high * rows as f64) / 2.0,
        );
        let size = self.common(all, true, side * 0.5, high * 0.45);
        let mut places = Vec::new();
        for row in 0..rows {
            let start = left + (rows - 1 - row) as f64 * side / 2.0;
            for k in 0..=row * 2 {
                let x = start + k as f64 * side / 2.0;
                places.push(([x, top + row as f64 * high, side, high], k % 2 == 1));
            }
        }
        for (i, (branch, (frame, over))) in all.iter().zip(places).enumerate() {
            let texts = owned(&self.texts(branch, true));
            let [x, y, w, h] = frame;
            let at = (i, count);
            self.node(at, frame, "triangle", (&lent(&texts), size), branch.node);
            let low = if over { y + h * 0.05 } else { y + h * 0.48 };
            let room = [x + w * 0.24, low, w * 0.52, h * 0.47];
            self.last(|s| {
                s.flip[1] = over;
                s.room = Some(room.map(emu));
            });
        }
    }

    fn pyramid(&mut self, all: &[Branch], down: bool) {
        let n = all.len();
        let deep = all.iter().any(|b| !b.below.is_empty());
        let whole = if deep { self.w * 0.65 } else { self.w };
        let row = self.h / n as f64;
        let slope = whole / 2.0 / self.h;
        let sizes = all.iter().enumerate().map(|(i, b)| {
            let place = if down { n - 1 - i } else { i };
            let wide = whole * (place as f64 + 0.5) / n as f64;
            let high = if place == 0 { row / 2.0 } else { row };
            fit(&self.texts(b, false), wide, high, LARGEST)
        });
        let size = sizes.fold(LARGEST, f64::min);
        let bodies: Vec<_> = all.iter().map(|b| owned(&self.below(b))).collect();
        let small = bodies
            .iter()
            .filter(|b| !b.is_empty())
            .map(|b| fit(&lent(b), self.w * 0.35, row, size.min(24.0)))
            .fold(size.min(24.0), f64::min);
        for (i, branch) in all.iter().enumerate() {
            let place = if down { n - 1 - i } else { i };
            let wide = whole * (place as f64 + 1.0) / n as f64;
            let y = i as f64 * row;
            let frame = [(whole - wide) / 2.0, y, wide, row];
            if deep {
                let start = whole / 2.0;
                let (fill, line, tone) = self.look.soft(i, n);
                let body = [start, y + row * 0.05, self.w - start, row * 0.9];
                if !bodies[i].is_empty() {
                    self.preset(body, "rect", fill, line);
                    self.write(branch.node + 1, &lent(&bodies[i]), small, &tone);
                    let room = [whole, body[1], self.w - whole, body[3]].map(emu);
                    self.last(|s| {
                        s.room = Some(room);
                        s.from_top = true;
                    });
                }
            }
            let texts = owned(&self.texts(branch, false));
            let shape = if place == 0 { "triangle" } else { "trapezoid" };
            self.node((i, n), frame, shape, (&lent(&texts), size), branch.node);
            let inset = slope * row;
            let room = if place == 0 {
                // Where the tip is widest
                let top = if down { y } else { y + row / 2.0 };
                [(whole - wide / 2.0) / 2.0, top, wide / 2.0, row / 2.0]
            } else {
                let text = wide - inset;
                [(whole - text) / 2.0, y, text, row]
            };
            self.last(|s| {
                if down {
                    // Turning a shape around would turn its text as well.
                    let end = wide - inset.min(wide / 2.0);
                    s.geometry = polygon(
                        &[(0.0, 0.0), (wide, 0.0), (end, row), (wide - end, row)],
                        (wide, row),
                    );
                } else if place > 0 {
                    let adjust = (inset / wide.min(row) * 100_000.0).round() as i64;
                    s.geometry = Geometry::Preset {
                        name: "trapezoid".into(),
                        adjust: vec![("adj".into(), adjust)],
                    };
                }
                s.room = Some(room.map(emu));
            });
        }
    }
}

/// An outline with straight sides for a frame of this size.
pub(super) fn polygon(points: &[(f64, f64)], (w, h): (f64, f64)) -> Geometry {
    let step = |p: &(f64, f64)| [emu(p.0).to_string(), emu(p.1).to_string()];
    let steps = points.iter().enumerate().map(|(i, p)| match i {
        0 => PathStep::Move(step(p)),
        _ => PathStep::Line(step(p)),
    });
    Geometry::Custom(Box::new(CustomGeometry {
        paths: vec![CustomPath {
            width: emu(w),
            height: emu(h),
            filled: true,
            stroked: true,
            steps: steps.chain([PathStep::Close]).collect(),
        }],
        ..CustomGeometry::default()
    }))
}

struct TreeKind {
    /// Height of a box that is one wide.
    high: f64,
    gap: f64,
    level: f64,
    /// The last level hangs below its boss.
    hangs: bool,
    /// Grows to the right.
    side: bool,
    /// The outermost entry is a long box at the side.
    tall: bool,
    /// Entries after the first are the names of the levels.
    labels: bool,
}

impl TreeKind {
    fn new(words: &[&str]) -> Self {
        let has = |word| words.contains(&word);
        let (hangs, side, tall) = (has("hangs"), has("side"), has("tall"));
        let (high, gap, level) = if hangs {
            (0.5, 0.21, 0.21)
        } else if tall {
            (4.0, 0.25, 0.9)
        } else if side {
            (2.0, 0.15, 0.8)
        } else {
            (0.635, 0.2, 0.29)
        };
        Self {
            high,
            gap,
            level,
            hangs,
            side,
            tall,
            labels: has("labels"),
        }
    }
}

struct TreeBox<'a> {
    branch: &'a Branch,
    level: usize,
    at: (f64, f64),
    /// From the box above.
    line: Vec<(f64, f64)>,
}

pub(super) fn owned(texts: &[(&str, u8)]) -> Vec<(String, u8)> {
    texts.iter().map(|(t, b)| ((*t).to_string(), *b)).collect()
}

pub(super) fn lent(texts: &[(String, u8)]) -> Vec<(&str, u8)> {
    texts.iter().map(|(t, b)| (t.as_str(), *b)).collect()
}
