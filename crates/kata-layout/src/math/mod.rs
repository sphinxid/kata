//! Equations in two dimensions: fractions, roots, limits, matrices and brackets that grow.

mod shapes;

use kata_model::math::{Letters, plain_letter, shaped_letter};
use kata_model::{FracKind, MathExpr, MathLook, MathNode, ResolvedRunProps};
use kata_primitives::{Color, HalfPt, Twip};
use serde::{Deserialize, Serialize};

use crate::display::{DrawCommand, PathOp, PositionedGlyph};
use crate::fonts::{FontDatabase, FontId};
use crate::geometry::Step;
use shapes::{accent, bracket, over_brace};

/// An equation with its commands around the start of its baseline.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaidOutMathBox {
    pub width: Twip,
    pub ascent: Twip,
    pub descent: Twip,
    /// Drawing commands relative to `(origin_x = 0, baseline_y = 0)`.
    pub commands: Vec<DrawCommand>,
    /// Where a cursor can be, the whole equation first.
    #[serde(default)]
    pub rows: Vec<MathRow>,
}

/// A row of an equation, or one line of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MathRow {
    /// See `MathCursor`.
    pub path: Vec<(usize, usize)>,
    /// The first place of the row that is in this line.
    pub start: usize,
    /// Every place of a cursor from there on.
    pub places: Vec<Twip>,
    pub baseline: Twip,
    pub ascent: Twip,
    pub descent: Twip,
    /// Nothing has been typed here yet.
    pub empty: bool,
}

impl LaidOutMathBox {
    pub fn total_height(&self) -> Twip {
        self.ascent + self.descent
    }

    /// The place of a cursor: x, top and bottom from the start of the baseline.
    pub fn cursor_at(&self, path: &[(usize, usize)], at: usize) -> Option<(Twip, Twip, Twip)> {
        let mut rows = self.rows.iter().filter(|r| r.path == path);
        let row = rows.rfind(|r| r.start <= at)?;
        let x = row.places.get(at - row.start).or(row.places.last())?;
        Some((*x, row.baseline - row.ascent, row.baseline + row.descent))
    }

    /// The place for a cursor at a point: in the innermost structure that is there.
    pub fn place_near(&self, x: Twip, y: Twip) -> Option<(&[(usize, usize)], usize)> {
        let outside = |v: Twip, from: Twip, to: Twip| (from.0 - v.0).max(v.0 - to.0).max(0);
        let distance = |r: &&MathRow| {
            let from = r.places.first().copied().unwrap_or_default();
            let to = r.places.last().copied().unwrap_or_default();
            outside(x, from, to) + outside(y, r.baseline - r.ascent, r.baseline + r.descent) * 2
        };
        let lines = self.rows.iter().filter(|r| r.path.is_empty());
        let mut row = lines.min_by_key(distance)?;
        // Of several structures that are there, each is inside the one before.
        while let Some(unit) = row.places.windows(2).position(|p| p[0] < x && x < p[1]) {
            let deep = row.path.len();
            let inside = self.rows.iter().filter(|r| {
                r.path.len() == deep + 1
                    && r.path.starts_with(&row.path)
                    && r.path[deep].0 == row.start + unit
            });
            let Some(next) = inside.min_by_key(distance) else {
                break;
            };
            row = next;
        }
        let near = row.places.iter().enumerate();
        let near = near.min_by_key(|(_, p)| (p.0 - x.0).abs())?;
        Some((&row.path, row.start + near.0))
    }
}

/// How an equation is put on the page.
#[derive(Copy, Clone, Debug, Default)]
pub struct MathPlace {
    /// In a line of its own, with more room.
    pub display: bool,
    /// How wide it can be until it goes on in the next line.
    pub room: Option<Twip>,
}

pub struct MathLayouter;

impl MathLayouter {
    pub fn layout(
        expr: &MathExpr,
        fonts: &FontDatabase,
        font_id: FontId,
        props: &ResolvedRunProps,
        place: MathPlace,
    ) -> LaidOutMathBox {
        let set = Setter {
            fonts,
            words: font_id,
            color: props.color,
            bold: props.bold,
        };
        let size = props.size;
        let style = Style {
            size,
            whole: size,
            display: place.display,
        };
        let em = size.to_twip().0;
        let mut out = if expr.is_empty() {
            set.invitation(style)
        } else {
            set.root(expr, style, place.room.map(|r| r.0))
        };
        // A single line is as high as one of text.
        let face = set.face(false, false);
        let (ascent, descent, _) = fonts.line_metrics_twips(face, size);
        out.ascent = out.ascent.max(ascent.0.min(em));
        out.descent = out.descent.max(descent.0.min(em / 3));
        let rows = out.rows.into_iter().map(|r| MathRow {
            path: r.path,
            start: r.start,
            places: r.places.into_iter().map(Twip).collect(),
            baseline: Twip(r.y),
            ascent: Twip(r.ascent),
            descent: Twip(r.descent),
            empty: r.empty,
        });
        LaidOutMathBox {
            width: Twip(out.width.max(40)),
            ascent: Twip(out.ascent),
            descent: Twip(out.descent),
            commands: out.commands,
            rows: rows.collect(),
        }
    }
}

/// What stands in an equation without anything in it. It is not printed.
pub const INVITATION: &str = "Type equation here.";

#[derive(Copy, Clone)]
struct Style {
    size: HalfPt,
    /// Size of the equation; exponents are smaller.
    whole: HalfPt,
    display: bool,
}

impl Style {
    fn em(self) -> i32 {
        self.size.to_twip().0.max(40)
    }

    fn of(self, part: i32) -> i32 {
        self.em() * part / 100
    }

    fn script(self) -> Self {
        let least = (u32::from(self.whole.0) * 54 / 100).max(4);
        let small = (u32::from(self.size.0) * 73 / 100).max(least);
        Self {
            size: HalfPt(small as u16),
            whole: self.whole,
            display: false,
        }
    }

    fn inline(self) -> Self {
        Self {
            display: false,
            ..self
        }
    }

    fn is_script(self) -> bool {
        self.size.0 < self.whole.0
    }

    /// Height of the middle of signs and fraction bars.
    fn axis(self) -> i32 {
        self.of(25)
    }

    fn rule(self) -> i32 {
        self.of(5).max(8)
    }
}

struct Row {
    path: Vec<(usize, usize)>,
    start: usize,
    places: Vec<i32>,
    y: i32,
    ascent: i32,
    descent: i32,
    empty: bool,
}

/// Something with its baseline at `0`.
#[derive(Default)]
struct Piece {
    width: i32,
    ascent: i32,
    descent: i32,
    commands: Vec<DrawCommand>,
    rows: Vec<Row>,
}

impl Piece {
    fn put(&mut self, other: Self, x: i32, y: i32) {
        translate_commands(&other.commands, Twip(x), Twip(y), &mut self.commands);
        self.rows.extend(other.rows.into_iter().map(|mut r| {
            r.y += y;
            for p in &mut r.places {
                *p += x;
            }
            r
        }));
        self.width = self.width.max(x + other.width);
        self.ascent = self.ascent.max(other.ascent - y);
        self.descent = self.descent.max(other.descent + y);
    }

    /// As the part `slot` of a structure. The place of that is added in its row.
    fn slot(mut self, slot: usize) -> Self {
        for r in &mut self.rows {
            r.path.insert(0, (0, slot));
        }
        self
    }
}

/// What a sign is for the space around it.
#[derive(Copy, Clone, PartialEq, Eq)]
enum Class {
    Letter,
    /// Sums, functions
    Operator,
    /// `+`
    Binary,
    /// `=`
    Relation,
    Open,
    Close,
    /// `,`
    Punctuation,
    /// `&`, which only says where lines are aligned
    Mark,
}

fn class(c: char) -> Class {
    match c {
        '+'
        | '-'
        | '−'
        | '±'
        | '∓'
        | '×'
        | '÷'
        | '·'
        | '⋅'
        | '∙'
        | '∗'
        | '*'
        | '∘'
        | '∪'
        | '∩'
        | '⊎'
        | '⊓'
        | '⊔'
        | '∧'
        | '∨'
        | '∖'
        | '⋆'
        | '⋄'
        | '†'
        | '‡'
        | '⊕'..='⊝'
        | '⊞'..='⊡' => Class::Binary,
        '='
        | '<'
        | '>'
        | '≠'
        | '≤'
        | '≥'
        | '≪'
        | '≫'
        | '∝'
        | '∈'..='∍'
        | '∼'..='≿'
        | '⊀'..='⊋'
        | '⊏'..='⊒'
        | '⊢'..='⊧'
        | '∣'..='∦'
        | '←'..='⇿'
        | '⟵'..='⟿'
        | '⋈'
        | '⋍'
        | '⋐'
        | '⋑'
        | '⋖'..='⋭'
        | '∴'
        | '∵' => Class::Relation,
        '(' | '[' | '{' | '⟨' | '⌈' | '⌊' => Class::Open,
        ')' | ']' | '}' | '⟩' | '⌉' | '⌋' | '!' => Class::Close,
        ',' | ';' => Class::Punctuation,
        '&' => Class::Mark,
        _ => Class::Letter,
    }
}

/// A part of a row with the space before it.
type Unit = (Piece, i32, Class);

/// How far a letter goes up and down, in hundredths.
fn extent(c: char) -> (i32, i32) {
    let down = "gjpqyQ,;()[]{}|/βγζημξρςφϕχψϱ∫".contains(c);
    let up = match c {
        '-' | '−' | '=' | '+' | '~' | '.' | ',' | ';' | '·' | '⋅' | '⋯' => 50,
        'a'
        | 'c'
        | 'e'
        | 'g'
        | 'm'..='s'
        | 'u'..='z'
        | 'α'
        | 'γ'
        | 'ε'
        | 'η'
        | 'ι'
        | 'κ'
        | 'μ'..='ο'
        | 'π'
        | 'ρ'
        | 'ς'..='υ'
        | 'χ'
        | 'ω' => 47,
        _ => 70,
    };
    (up, if down { 22 } else { 1 })
}

/// The box of a part without anything in it.
fn empty(style: Style) -> Piece {
    Piece {
        width: style.of(50),
        ascent: style.of(68),
        descent: style.of(6),
        commands: Vec::new(),
        rows: vec![Row {
            path: Vec::new(),
            start: 0,
            places: vec![0],
            y: 0,
            ascent: style.of(72),
            descent: style.of(20),
            empty: true,
        }],
    }
}

fn join(units: Vec<Unit>, start: usize, style: Style) -> Piece {
    let mut out = Piece::default();
    let mut row = Row {
        path: Vec::new(),
        start,
        places: Vec::with_capacity(units.len() + 1),
        y: 0,
        ascent: style.of(72),
        descent: style.of(20),
        empty: false,
    };
    let mut x = 0;
    for (n, (piece, space, _)) in units.into_iter().enumerate() {
        let space = if n == 0 { 0 } else { space };
        row.places.push(x + space / 2);
        x += space;
        let wide = piece.width;
        out.put(piece, x, 0);
        x += wide;
    }
    row.places.push(x);
    out.width = x;
    // First, as it is around the others.
    out.rows.insert(0, row);
    out
}

fn scripts(base: Piece, sub: Option<Piece>, sup: Option<Piece>, tall: bool, style: Style) -> Piece {
    let mut up = style.of(if style.display { 42 } else { 38 });
    let mut down = style.of(17);
    if tall {
        up = up.max(base.ascent - style.of(32));
        down = down.max(base.descent + style.of(2));
    }
    if let Some(sup) = &sup {
        up = up.max(sup.descent + style.of(18));
    }
    if let (Some(sub), Some(sup)) = (&sub, &sup) {
        // Not into each other
        let between = (up - sup.descent) - (sub.ascent - down);
        down += (style.of(12) - between).max(0);
    }
    let x = base.width + style.of(4);
    let mut out = base;
    if let Some(sub) = sub {
        out.put(sub, x, down);
    }
    if let Some(sup) = sup {
        // The base leans to the right.
        out.put(sup, x + style.of(3), -up);
    }
    out.width += style.of(4);
    out
}

/// Rows under each other, with the middle at the height of a minus sign.
fn stack(
    rows: Vec<Vec<Piece>>,
    x: impl Fn(usize, usize, &Piece) -> i32,
    gap: i32,
    style: Style,
) -> Piece {
    let heights: Vec<(i32, i32)> = rows
        .iter()
        .map(|r| {
            let up = r.iter().map(|p| p.ascent).max().unwrap_or(0);
            let down = r.iter().map(|p| p.descent).max().unwrap_or(0);
            (up.max(style.of(70)), down.max(style.of(20)))
        })
        .collect();
    let total: i32 = heights.iter().map(|(a, b)| a + b).sum();
    let total = total + gap * (rows.len() as i32 - 1).max(0);
    let mut y = -style.axis() - total / 2;
    let mut out = Piece::default();
    for (r, (row, (up, down))) in rows.into_iter().zip(heights).enumerate() {
        for (n, cell) in row.into_iter().enumerate() {
            let x = x(r, n, &cell);
            out.put(cell, x, y + up);
        }
        y += up + down + gap;
    }
    out.ascent = out.ascent.max(style.axis() + total / 2);
    out.descent = out.descent.max(total / 2 - style.axis());
    out
}

struct Setter<'a> {
    fonts: &'a FontDatabase,
    /// The font for words.
    words: FontId,
    color: Color,
    bold: bool,
}

impl Setter<'_> {
    fn face(&self, bold: bool, italic: bool) -> FontId {
        // Without the font of Word, the letters of Times go well with its signs.
        let family = if self.fonts.has_family("Cambria Math") && !italic {
            "Cambria Math"
        } else if self.fonts.has_family("Cambria Math") {
            "Cambria"
        } else {
            "Liberation Serif"
        };
        self.fonts.resolve_font(family, bold || self.bold, italic)
    }

    /// Font, glyph and width of a letter.
    fn glyph(&self, c: char, look: Option<MathLook>, size: HalfPt) -> (FontId, char, u32, i32) {
        let (c, look) = match plain_letter(c) {
            Some((plain, own)) if look.is_none() => (plain, Some(own)),
            _ => (c, look),
        };
        let measure = |font, bold, italic, c| {
            let (font, glyph, wide) = self
                .fonts
                .measure_char_with_fallback(font, bold, italic, size, c);
            (font, c, glyph, wide.0)
        };
        if let Some(look) = look {
            if look.normal {
                return measure(self.words, look.bold, false, c);
            }
            if look.letters != Letters::Roman {
                if let Some(shaped) = shaped_letter(c, look) {
                    let found = measure(self.face(look.bold, false), look.bold, false, shaped);
                    if found.2 != 0 {
                        return found;
                    }
                }
                let family = match look.letters {
                    Letters::Sans => "Liberation Sans",
                    Letters::Mono => "Liberation Mono",
                    _ => "Liberation Serif",
                };
                let font = self.fonts.resolve_font(family, look.bold, false);
                return measure(font, look.bold, false, c);
            }
        }
        let c = match c {
            '-' => '−',
            '*' => '∗',
            '\'' => '′',
            c => c,
        };
        let upright = look.is_some_and(|l| l.upright);
        let bold = look.is_some_and(|l| l.bold);
        let italic = !upright && c.is_alphabetic() && !('\u{2100}'..'\u{2150}').contains(&c);
        measure(self.face(bold, italic), bold, italic, c)
    }

    fn text(&self, text: &str, look: Option<MathLook>, style: Style) -> Piece {
        let mut out = Piece::default();
        let mut run: Option<(FontId, String, Vec<PositionedGlyph>, i32)> = None;
        for c in text.chars() {
            let (font, c, glyph, wide) = self.glyph(c, look, style.size);
            if run.as_ref().is_none_or(|r| r.0 != font) {
                out.commands
                    .extend(run.take().map(|r| self.glyphs(r, style)));
                run = Some((font, String::new(), Vec::new(), out.width));
            }
            if let Some((_, text, glyphs, start)) = &mut run {
                glyphs.push(PositionedGlyph {
                    glyph_id: glyph,
                    x_offset: Twip(out.width - *start),
                    y_offset: Twip::ZERO,
                    advance: Twip(wide),
                    byte_start: text.len(),
                    byte_end: text.len() + c.len_utf8(),
                });
                text.push(c);
            }
            out.width += wide;
            let (up, down) = extent(c);
            out.ascent = out.ascent.max(style.of(up));
            out.descent = out.descent.max(style.of(down));
        }
        out.commands.extend(run.map(|r| self.glyphs(r, style)));
        out
    }

    fn glyphs(
        &self,
        (font_id, text, glyphs, x): (FontId, String, Vec<PositionedGlyph>, i32),
        style: Style,
    ) -> DrawCommand {
        DrawCommand::DrawGlyphRun {
            scale: 100,
            font_id,
            font_size: style.size,
            color: self.color,
            origin_x: Twip(x),
            baseline_y: Twip::ZERO,
            text,
            glyphs,
            shaped: Vec::new(),
        }
    }

    fn line(&self, from: (i32, i32), to: (i32, i32), width: i32) -> DrawCommand {
        DrawCommand::StrokeLine {
            x0: Twip(from.0),
            y0: Twip(from.1),
            x1: Twip(to.0),
            y1: Twip(to.1),
            width: Twip(width),
            color: self.color,
            dashed: false,
            dotted: false,
        }
    }

    /// Room for words that say what to do here.
    fn invitation(&self, style: Style) -> Piece {
        let words = self.text(INVITATION, Some(MathLook::NORMAL), style);
        let mut out = empty(style);
        out.width = words.width;
        out
    }

    /// The parts of a row one by one, with the space in front of each and its class.
    fn units(&self, expr: &MathExpr, style: Style) -> Vec<Unit> {
        let mut out: Vec<Unit> = Vec::new();
        let mut before: Option<Class> = None;
        let mut add = |piece: Piece, mut now: Class, words: bool| {
            if now == Class::Mark {
                out.push((piece, 0, now));
                return;
            }
            let open = matches!(
                before,
                None | Some(Class::Binary | Class::Relation | Class::Open | Class::Punctuation)
            );
            if now == Class::Binary && open {
                now = Class::Letter;
            }
            let gap = |class: Class| match class {
                Class::Relation => 28,
                Class::Binary => 22,
                _ => 0,
            };
            let mut space = gap(now).max(before.map_or(0, gap));
            if before == Some(Class::Relation) && now == Class::Relation || before.is_none() {
                space = 0;
            }
            if before == Some(Class::Punctuation) {
                space = space.max(17);
            }
            let operator = before == Some(Class::Operator) || now == Class::Operator;
            let beside = |c: Option<Class>| {
                matches!(c, Some(Class::Letter | Class::Close | Class::Operator))
            };
            if operator && beside(before) && now != Class::Close {
                space = space.max(17);
            }
            if style.is_script() {
                space /= 4;
            }
            if words {
                space = 0;
            }
            out.push((piece, style.of(space), now));
            before = Some(now);
        };
        let mut unit = 0;
        for node in &expr.nodes {
            match node {
                MathNode::Run(text) => {
                    for c in text.chars() {
                        let piece = self.text(c.encode_utf8(&mut [0; 4]), None, style);
                        add(piece, class(c), false);
                        unit += 1;
                    }
                }
                MathNode::Styled { text, look } => {
                    for c in text.chars() {
                        let piece = self.text(c.encode_utf8(&mut [0; 4]), Some(*look), style);
                        add(piece, Class::Letter, look.normal);
                        unit += 1;
                    }
                }
                node => {
                    let mut piece = self.structure(node, style);
                    for r in &mut piece.rows {
                        if let Some(first) = r.path.first_mut() {
                            first.0 = unit;
                        }
                    }
                    let class = match node {
                        MathNode::Nary { .. } | MathNode::Func { .. } => Class::Operator,
                        MathNode::Delim { .. } => Class::Close,
                        _ => Class::Letter,
                    };
                    let class = match node {
                        MathNode::Limit { base, .. } | MathNode::Script { base, .. } => {
                            single_class(base).unwrap_or(class)
                        }
                        _ => class,
                    };
                    add(piece, class, false);
                    unit += 1;
                }
            }
        }
        out
    }

    fn row(&self, expr: &MathExpr, style: Style) -> Piece {
        if expr.is_empty() {
            return empty(style);
        }
        join(self.units(expr, style), 0, style)
    }

    /// The whole equation, in several lines if it is too long for one.
    fn root(&self, expr: &MathExpr, style: Style, room: Option<i32>) -> Piece {
        if let [MathNode::Numbered { body, number }] = expr.nodes.as_slice() {
            return self.numbered(body, number, style, room);
        }
        let units = self.units(expr, style);
        let total: i32 = units.iter().map(|(p, space, _)| p.width + space).sum();
        let Some(room) = room.filter(|r| total > *r) else {
            return join(units, 0, style);
        };
        let mut lines: Vec<(usize, Vec<Unit>)> = vec![(0, Vec::new())];
        let indent = style.of(200).min(room / 8);
        let mut x = 0;
        for (n, unit) in units.into_iter().enumerate() {
            let wide = unit.0.width + unit.1;
            let own = lines.last_mut().map(|l| &mut l.1);
            if let Some(line) = own
                && x + wide > room
                && let Some(at) = line
                    .iter()
                    .rposition(|u| matches!(u.2, Class::Binary | Class::Relation))
                    .filter(|at| *at > 0)
            {
                // The sign goes to the next line, as in Word.
                let rest = line.split_off(at);
                x = indent + rest.iter().map(|u| u.0.width + u.1).sum::<i32>();
                lines.push((n - rest.len(), rest));
            }
            x += wide;
            if let Some(line) = lines.last_mut() {
                line.1.push(unit);
            }
        }
        let mut out = Piece::default();
        let mut y = 0;
        for (n, (start, line)) in lines.into_iter().enumerate() {
            let piece = join(line, start, style);
            if n > 0 {
                y += piece.ascent + style.of(30);
            }
            let below = piece.descent;
            out.put(piece, if n > 0 { indent } else { 0 }, y);
            y += below;
        }
        out
    }

    fn numbered(
        &self,
        body: &MathExpr,
        number: &MathExpr,
        style: Style,
        room: Option<i32>,
    ) -> Piece {
        let number = self.row(number, style).slot(1);
        let apart = style.of(200);
        let left = room.map(|r| (r - number.width - apart).max(r / 2));
        let mut body = if body.is_empty() {
            empty(style)
        } else {
            self.root(body, style, left)
        };
        body = body.slot(0);
        let wide = room.unwrap_or(0).max(body.width + apart + number.width);
        let mut out = Piece {
            width: wide,
            ..Piece::default()
        };
        // Centered in the line if the number leaves room for that.
        let x = ((wide - body.width) / 2).min(wide - number.width - apart / 2 - body.width);
        let at = wide - number.width;
        out.put(body, x.max(0), 0);
        out.put(number, at, 0);
        let row = Row {
            path: Vec::new(),
            start: 0,
            places: vec![0, wide],
            y: 0,
            ascent: style.of(72),
            descent: style.of(20),
            empty: false,
        };
        out.rows.insert(0, row);
        out
    }

    fn structure(&self, node: &MathNode, style: Style) -> Piece {
        match node {
            MathNode::Run(text) => self.text(text, None, style),
            MathNode::Styled { text, look } => self.text(text, Some(*look), style),
            MathNode::Frac { num, den, kind } => self.fraction(num, den, *kind, style),
            MathNode::Radical { degree, body } => self.radical(degree.as_ref(), body, style),
            MathNode::Script { base, sub, sup } => {
                let inner = self.row(base, style).slot(0);
                let tall = !matches!(
                    base.nodes.as_slice(),
                    [MathNode::Run(_) | MathNode::Styled { .. }]
                );
                let script = style.script();
                let sub = sub.as_ref().map(|s| self.row(s, script).slot(1));
                let next = 1 + usize::from(sub.is_some());
                let sup = sup.as_ref().map(|s| self.row(s, script).slot(next));
                scripts(inner, sub, sup, tall, style)
            }
            MathNode::Prescript { sub, sup, body } => {
                let script = style.script();
                let sub = self.row(sub, script).slot(0);
                let sup = self.row(sup, script).slot(1);
                let wide = sub.width.max(sup.width);
                let mut out = Piece::default();
                let (a, b) = (wide - sub.width, wide - sup.width);
                out.put(sub, a, style.of(20));
                out.put(sup, b, -style.of(40));
                out.put(self.row(body, style).slot(2), wide + style.of(4), 0);
                out
            }
            MathNode::Nary {
                op,
                lower,
                upper,
                body,
                around,
            } => self.nary(op, lower.as_ref(), upper.as_ref(), body, *around, style),
            MathNode::Matrix { rows } => self.matrix(rows, style),
            MathNode::Lines(lines) => self.lines(lines, style),
            MathNode::Delim {
                open,
                close,
                separator,
                parts,
            } => self.fenced(open, close, separator, parts, style),
            MathNode::Func { name, arg } => {
                let mut out = self.row(name, style).slot(0);
                let fenced = matches!(arg.nodes.first(), Some(MathNode::Delim { .. }));
                let x = out.width + if fenced { 0 } else { style.of(17) };
                out.put(self.row(arg, style).slot(1), x, 0);
                out
            }
            MathNode::Accent { mark, body } => {
                let body = self.row(body, style).slot(0);
                let (wide, up) = (body.width, body.ascent);
                let mark = accent(mark, wide, style, self.color, |c| {
                    self.text(c, Some(MathLook::UPRIGHT), style)
                });
                let mut out = body;
                // Letters lean to the right.
                let x = (wide - mark.width) / 2 + style.of(5);
                out.put(mark, x, -(up + style.of(5)));
                out.width = wide;
                out
            }
            MathNode::Bar { over, body } => {
                let mut out = self.row(body, style).slot(0);
                let rule = style.rule();
                let gap = style.of(10);
                let y = if *over {
                    -(out.ascent + gap)
                } else {
                    out.descent + gap
                };
                out.commands.push(self.line((0, y), (out.width, y), rule));
                if *over {
                    out.ascent += gap + rule;
                } else {
                    out.descent += gap + rule;
                }
                out
            }
            MathNode::Brace { mark, over, body } => {
                let mut out = self.row(body, style).slot(0);
                let wide = out.width;
                let mark = over_brace(mark, wide, style, self.color, |c| {
                    self.text(c, Some(MathLook::UPRIGHT), style)
                });
                let gap = style.of(6);
                let y = if *over {
                    -(out.ascent + gap + mark.descent)
                } else {
                    out.descent + gap + mark.ascent
                };
                let x = (wide - mark.width) / 2;
                out.put(mark, x.max(0), y);
                out
            }
            MathNode::Limit { base, limit, over } => {
                let base = self.row(base, style).slot(0);
                let limit = self.row(limit, style.script()).slot(1);
                let wide = base.width.max(limit.width);
                let gap = style.of(10);
                let y = if *over {
                    -(base.ascent + gap + limit.descent)
                } else {
                    base.descent + gap + limit.ascent
                };
                let mut out = Piece::default();
                let (a, b) = ((wide - base.width) / 2, (wide - limit.width) / 2);
                out.put(base, a, 0);
                out.put(limit, b, y);
                out
            }
            MathNode::Boxed(body) => {
                let pad = style.of(20);
                let mut out = Piece::default();
                out.put(self.row(body, style).slot(0), pad, 0);
                let (w, top, low) = (out.width + pad, -(out.ascent + pad), out.descent + pad);
                let rule = style.rule();
                for (a, b) in [
                    ((0, top), (w, top)),
                    ((0, low), (w, low)),
                    ((0, top), (0, low)),
                    ((w, top), (w, low)),
                ] {
                    out.commands.push(self.line(a, b, rule));
                }
                out.width = w;
                out.ascent = -top + rule;
                out.descent = low + rule;
                out
            }
            MathNode::Numbered { body, number } => self.numbered(body, number, style, None),
        }
    }

    fn fraction(&self, num: &MathExpr, den: &MathExpr, kind: FracKind, style: Style) -> Piece {
        let small = if style.display {
            style.inline()
        } else {
            style.script()
        };
        let part = |e: &MathExpr, slot| self.row(e, small).slot(slot);
        let rule = style.rule();
        let mut out = Piece::default();
        match kind {
            FracKind::Bar | FracKind::NoBar => {
                let (num, den) = (part(num, 0), part(den, 1));
                let gap = style.of(if style.display { 18 } else { 13 });
                let pad = style.of(8);
                let wide = num.width.max(den.width) + pad * 2;
                let bar = -style.axis();
                let up = bar - rule / 2 - gap - num.descent;
                let down = bar + rule / 2 + gap + den.ascent;
                let (a, b) = ((wide - num.width) / 2, (wide - den.width) / 2);
                out.put(num, a, up);
                out.put(den, b, down);
                if kind == FracKind::Bar {
                    out.commands
                        .push(self.line((pad / 2, bar), (wide - pad / 2, bar), rule));
                }
                out.width = wide + pad / 2;
            }
            FracKind::Linear => {
                out = self.row(num, style).slot(0);
                let slash = self.text("/", None, style);
                let x = out.width;
                let wide = slash.width;
                out.put(slash, x, 0);
                out.put(self.row(den, style).slot(1), x + wide, 0);
            }
            FracKind::Skewed => {
                let small = style.script();
                let num = self.row(num, small).slot(0);
                let den = self.row(den, small).slot(1);
                let (up, down) = (style.of(35), style.of(15));
                let x = num.width + style.of(8);
                let (top, low) = (-(up + num.ascent), down + den.descent);
                out.put(num, 0, -up);
                out.put(den, x + style.of(22), down);
                let lean = style.of(20);
                let from = (x + style.of(2) + lean, top.min(-style.of(60)));
                let to = (x + style.of(2) - lean / 3, low.max(style.of(20)));
                out.commands.push(self.line(from, to, rule));
            }
        }
        out
    }

    fn radical(&self, degree: Option<&MathExpr>, body: &MathExpr, style: Style) -> Piece {
        let slot = usize::from(degree.is_some());
        let body = self.row(body, style).slot(slot);
        let rule = style.rule();
        let gap = style.of(12);
        let top = -(body.ascent.max(style.of(68)) + gap);
        let low = body.descent.max(style.of(5));
        let tall = low - top;
        let hook = (style.of(48) + tall / 14).min(style.of(75));
        let mut out = Piece::default();
        let mut x = 0;
        if let Some(degree) = degree {
            let degree = self.row(degree, style.script().script()).slot(0);
            // On the left arm of the sign
            let y = low - tall * 45 / 100 - degree.descent - style.of(4);
            x = (degree.width - hook * 45 / 100).max(0);
            out.put(degree, 0, y);
        }
        let start = low - tall * 42 / 100;
        let at = |part: i32| x + hook * part / 100;
        let points = [
            (at(0), start + style.of(6)),
            (at(18), start),
            (at(48), low),
            (at(100), top),
        ];
        out.commands.push(self.line(points[0], points[1], rule));
        out.commands.push(self.line(points[1], points[2], rule * 2));
        out.commands.push(self.line(points[2], points[3], rule));
        let wide = body.width;
        out.put(body, x + hook + style.of(5), 0);
        let end = x + hook + style.of(10) + wide;
        out.commands.push(self.line(points[3], (end, top), rule));
        out.width = end + style.of(4);
        out.ascent = out.ascent.max(-top + rule);
        out.descent = out.descent.max(low);
        out
    }

    fn nary(
        &self,
        op: &str,
        lower: Option<&MathExpr>,
        upper: Option<&MathExpr>,
        body: &MathExpr,
        around: bool,
        style: Style,
    ) -> Piece {
        let around = around && style.display;
        let integral = op.chars().any(|c| ('∫'..='∳').contains(&c));
        let part = match (style.display, integral) {
            (true, true) => 175,
            (true, false) => 150,
            (false, true) => 125,
            (false, false) => 110,
        };
        let big = Style {
            size: HalfPt((u32::from(style.size.0) * part / 100).min(3000) as u16),
            ..style
        };
        let mut sign = self.text(op, Some(MathLook::UPRIGHT), big);
        // In the middle of the line, wherever the font has it
        let usual = [0, sign.width, -sign.ascent, sign.descent];
        let [_, right, top, low] = self.bounds(&sign).unwrap_or(usual);
        if integral {
            // Some fonts leave much room at the side.
            sign.width = sign.width.min(right + style.of(4));
        }
        let shift = -style.axis() - i32::midpoint(top, low);
        let mut moved = Piece::default();
        sign.ascent = -top;
        sign.descent = low;
        moved.put(sign, 0, shift);
        let sign = moved;

        let script = style.script();
        let lower = lower.map(|l| self.row(l, script).slot(0));
        let slot = usize::from(lower.is_some());
        let upper = upper.map(|u| self.row(u, script).slot(slot));
        let slot = slot + usize::from(upper.is_some());
        let mut out = Piece::default();
        if around {
            let wide = [Some(&sign), lower.as_ref(), upper.as_ref()];
            let wide = wide
                .into_iter()
                .flatten()
                .map(|p| p.width)
                .max()
                .unwrap_or(0);
            let gap = style.of(10);
            let (up, down) = (sign.ascent, sign.descent);
            let x = (wide - sign.width) / 2;
            out.put(sign, x, 0);
            if let Some(upper) = upper {
                let (x, y) = ((wide - upper.width) / 2, -(up + gap + upper.descent));
                out.put(upper, x, y);
            }
            if let Some(lower) = lower {
                let (x, y) = ((wide - lower.width) / 2, down + gap + lower.ascent);
                out.put(lower, x, y);
            }
        } else {
            let x = sign.width + style.of(3);
            let (up, down) = (sign.ascent, sign.descent);
            out = sign;
            // An integral leans to the right.
            let lean = if integral { style.of(12) } else { 0 };
            if let Some(upper) = upper {
                let y = -(up - upper.ascent.min(style.of(35)));
                out.put(upper, x + lean / 2, y);
            }
            if let Some(lower) = lower {
                out.put(lower, x - lean, down - style.of(2));
            }
        }
        let x = out.width + style.of(12);
        out.put(self.row(body, style).slot(slot), x, 0);
        out
    }

    /// Left, right, top and bottom of what the letters really cover.
    fn bounds(&self, piece: &Piece) -> Option<[i32; 4]> {
        let mut found: Option<[f64; 4]> = None;
        for command in &piece.commands {
            let DrawCommand::DrawGlyphRun {
                font_id,
                font_size,
                glyphs,
                origin_x,
                ..
            } = command
            else {
                continue;
            };
            let size = f64::from(font_size.to_twip().0);
            for g in glyphs {
                for step in self.fonts.glyph_outline(*font_id, g.glyph_id, size) {
                    let (Step::Move(x, y) | Step::Line(x, y) | Step::Cubic([.., x, y])) = step
                    else {
                        continue;
                    };
                    let x = x + f64::from(origin_x.0 + g.x_offset.0);
                    let [left, right, top, low] = found.unwrap_or([x, x, y, y]);
                    found = Some([left.min(x), right.max(x), top.min(y), low.max(y)]);
                }
            }
        }
        found.map(|f| f.map(|v| v as i32))
    }

    fn matrix(&self, rows: &[Vec<MathExpr>], style: Style) -> Piece {
        let mut slot = 0;
        let style_in = style.inline();
        let cells: Vec<Vec<Piece>> = rows
            .iter()
            .map(|r| {
                let row = r.iter().map(|c| {
                    slot += 1;
                    self.row(c, style_in).slot(slot - 1)
                });
                row.collect()
            })
            .collect();
        let count = cells.iter().map(Vec::len).max().unwrap_or(0);
        let wide = |c: usize| {
            let widths = cells.iter().filter_map(|r| r.get(c)).map(|p| p.width);
            widths.max().unwrap_or(0)
        };
        let widths: Vec<i32> = (0..count).map(wide).collect();
        let gap = style.of(85);
        stack(
            cells,
            |row, n, cell| {
                let _ = row;
                let before: i32 = widths[..n].iter().map(|w| w + gap).sum();
                before + (widths[n] - cell.width) / 2
            },
            style.of(28),
            style,
        )
    }

    /// Lines that are aligned at the first, third and so on `&` in them.
    fn lines(&self, lines: &[MathExpr], style: Style) -> Piece {
        let mark = |n: &MathNode| matches!(n, MathNode::Run(t) if t.contains('&'));
        if !lines.iter().flat_map(|l| &l.nodes).any(mark) {
            let rows = lines.iter().enumerate();
            let rows = rows.map(|(n, l)| vec![self.row(l, style).slot(n)]);
            return stack(rows.collect(), |_, _, _| 0, style.of(28), style);
        }
        // The pieces of each line up to its marks
        let mut parts: Vec<Vec<Vec<Unit>>> = Vec::new();
        for line in lines {
            let marks = marks_of(line);
            let mut own = vec![Vec::new()];
            for (n, mut unit) in self.units(line, style).into_iter().enumerate() {
                if marks.contains(&n) {
                    own.push(Vec::new());
                    // It is only a place, and what follows is spaced as if it was not there.
                    unit.0 = Piece::default();
                    unit.1 = 0;
                }
                if let Some(part) = own.last_mut() {
                    part.push(unit);
                }
            }
            parts.push(own);
        }
        let count = parts.iter().map(Vec::len).max().unwrap_or(0);
        let long = |part: &[(Piece, i32, Class)]| part.iter().map(|u| u.0.width + u.1).sum::<i32>();
        let mut starts = vec![0; count + 1];
        for n in 0..count {
            let widest = parts.iter().filter_map(|p| p.get(n)).map(|p| long(p)).max();
            let apart = if n % 2 == 1 { style.of(100) } else { 0 };
            starts[n + 1] = starts[n] + widest.unwrap_or(0) + apart;
        }
        let rows = parts.into_iter().enumerate().map(|(n, line)| {
            // One row for the cursor, although it has gaps
            let mut units: Vec<Unit> = Vec::new();
            let mut x = 0;
            for (k, part) in line.into_iter().enumerate() {
                // To the right up to a mark, to the left after it
                let from = if k % 2 == 0 {
                    starts[k + 1] - long(&part) - if k % 2 == 1 { style.of(100) } else { 0 }
                } else {
                    starts[k]
                };
                let mut gap = from - x;
                x = from + long(&part);
                for mut unit in part {
                    unit.1 += std::mem::take(&mut gap);
                    units.push(unit);
                }
            }
            let first = units.first().map_or(0, |u| u.1);
            let mut piece = Piece::default();
            piece.put(join(units, 0, style), first, 0);
            vec![piece.slot(n)]
        });
        stack(rows.collect(), |_, _, _| 0, style.of(28), style)
    }

    fn fenced(
        &self,
        open: &str,
        close: &str,
        separator: &str,
        parts: &[MathExpr],
        style: Style,
    ) -> Piece {
        let parts: Vec<Piece> = parts
            .iter()
            .enumerate()
            .map(|(n, p)| self.row(p, style).slot(n))
            .collect();
        let axis = style.axis();
        let up = parts.iter().map(|p| p.ascent - axis).max().unwrap_or(0);
        let down = parts.iter().map(|p| p.descent + axis).max().unwrap_or(0);
        let half = up.max(down);
        let sign = |c: &str| {
            bracket(c, half, style, self.color, |c| {
                self.text(c, Some(MathLook::UPRIGHT), style)
            })
        };
        let mut out = Piece::default();
        let mut x = 0;
        let last = parts.len().saturating_sub(1);
        if !open.is_empty() {
            let sign = sign(open);
            x = sign.width;
            out.put(sign, 0, 0);
        }
        for (n, part) in parts.into_iter().enumerate() {
            let wide = part.width;
            out.put(part, x, 0);
            x += wide;
            if n < last {
                let sign = sign(separator);
                let gap = style.of(10);
                let wide = sign.width;
                out.put(sign, x + gap, 0);
                x += wide + gap * 2;
            }
        }
        if !close.is_empty() {
            out.put(sign(close), x, 0);
        }
        out
    }
}

/// The class of a sign that something is added to.
fn single_class(base: &MathExpr) -> Option<Class> {
    match base.nodes.as_slice() {
        [MathNode::Run(t)] => {
            let mut letters = t.chars();
            let c = letters.next()?;
            letters.next().is_none().then(|| class(c))
        }
        _ => None,
    }
}

fn marks_of(line: &MathExpr) -> Vec<usize> {
    let mut out = Vec::new();
    let mut unit = 0;
    for node in &line.nodes {
        match node {
            MathNode::Run(t) => {
                for c in t.chars() {
                    if c == '&' {
                        out.push(unit);
                    }
                    unit += 1;
                }
            }
            MathNode::Styled { text, .. } => unit += text.chars().count(),
            _ => unit += 1,
        }
    }
    out
}

pub fn translate_commands(src: &[DrawCommand], dx: Twip, dy: Twip, dst: &mut Vec<DrawCommand>) {
    for cmd in src {
        match cmd {
            DrawCommand::DrawGlyphRun {
                font_id,
                font_size,
                color,
                origin_x,
                baseline_y,
                text,
                glyphs,
                shaped,
                scale,
            } => dst.push(DrawCommand::DrawGlyphRun {
                scale: *scale,
                font_id: *font_id,
                font_size: *font_size,
                color: *color,
                origin_x: *origin_x + dx,
                baseline_y: *baseline_y + dy,
                text: text.clone(),
                glyphs: glyphs.clone(),
                shaped: shaped.clone(),
            }),
            DrawCommand::StrokeLine {
                x0,
                y0,
                x1,
                y1,
                width,
                color,
                dashed,
                dotted,
            } => dst.push(DrawCommand::StrokeLine {
                x0: *x0 + dx,
                y0: *y0 + dy,
                x1: *x1 + dx,
                y1: *y1 + dy,
                width: *width,
                color: *color,
                dashed: *dashed,
                dotted: *dotted,
            }),
            DrawCommand::FillRect { rect, color } => dst.push(DrawCommand::FillRect {
                rect: kata_primitives::RectTwip::new(
                    rect.x + dx,
                    rect.y + dy,
                    rect.width,
                    rect.height,
                ),
                color: *color,
            }),
            DrawCommand::DrawPath {
                path,
                paint,
                stroke,
            } => {
                let at = |p: [i32; 2]| [p[0] + dx.0 * 635, p[1] + dy.0 * 635];
                let moved = path.iter().map(|op| match *op {
                    PathOp::Move(p) => PathOp::Move(at(p)),
                    PathOp::Line(p) => PathOp::Line(at(p)),
                    PathOp::Cubic([a, b, c, d, e, f]) => {
                        let ([a, b], [c, d], [e, f]) = (at([a, b]), at([c, d]), at([e, f]));
                        PathOp::Cubic([a, b, c, d, e, f])
                    }
                    PathOp::Close => PathOp::Close,
                });
                dst.push(DrawCommand::DrawPath {
                    path: moved.collect(),
                    paint: paint.clone(),
                    stroke: stroke.clone(),
                });
            }
            other => dst.push(other.clone()),
        }
    }
}
