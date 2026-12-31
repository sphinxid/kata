//! Pictures and shapes on a page: where they are, the text in them and how they are drawn.

use std::sync::Arc;

use kata_model::shape::{
    ArrowHead, Dash, Effects, Fill, Gradient, GradientKind, Line, LineEnd, Shape, TextAnchor,
    TextTurn, Tone, WHOLE,
};
use kata_model::{
    Block, ChangeShown, Document, FloatContent, FloatingObject, ImageCrop, ListCounterEvaluator,
    ObjectTransform, PictureFormat, RevisionKind, RunRevision, Theme,
};
use kata_primitives::{Color, PointTwip, RectTwip, Twip};
use serde::{Deserialize, Serialize};

use crate::display::{DrawCommand, Paint, PathOp, PathStroke, SoftKind, SoftShape};
use crate::fonts::FontDatabase;
use crate::geometry::{Outline, OutlinePath, Shade, Step, outline};
use crate::margins::PageFields;
use crate::metafile::{is_metafile, metafile_commands};
use crate::paginator::{PlacedFloat, PlacedLine, emit_placed_line_commands};
use crate::paragraph::{FieldEvalContext, LineBox, LineSpan, ParagraphLayouter};
use crate::solid::Thing;
use crate::table::{LaidOutTable, TableLayouter};
use crate::tint::PictureTint;
use crate::word_art;

pub(crate) const EMU_PER_TWIP: f64 = 635.0;
const SHADE: Color = Color::rgb(0xDD, 0xE2, 0xEA);

/// The text of a shape on a page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedText {
    pub float_id: u32,
    /// Room for the text before it is turned about its middle by `transform`.
    pub frame: RectTwip,
    pub transform: ObjectTransform,
    pub lines: Vec<PlacedLine>,
}

fn turn(pt: PointTwip, frame: RectTwip, degrees: f64) -> PointTwip {
    let cx = f64::from(frame.x.0) + f64::from(frame.width.0) / 2.0;
    let cy = f64::from(frame.y.0) + f64::from(frame.height.0) / 2.0;
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (dx, dy) = (f64::from(pt.x.0) - cx, f64::from(pt.y.0) - cy);
    PointTwip {
        x: Twip((cx + dx * cos - dy * sin).round() as i32),
        y: Twip((cy + dx * sin + dy * cos).round() as i32),
    }
}

impl PlacedText {
    /// Where a point of the page is among the lines before they are turned.
    pub fn off_page(&self, pt: PointTwip) -> PointTwip {
        turn(pt, self.frame, -self.transform.degrees())
    }

    pub fn point_on_page(&self, pt: PointTwip) -> PointTwip {
        turn(pt, self.frame, self.transform.degrees())
    }

    /// The part of the page covered by a part of the text.
    pub fn to_page(&self, rect: RectTwip) -> RectTwip {
        if self.transform.rotation == 0 {
            return rect;
        }
        let middle = PointTwip {
            x: rect.x + Twip(rect.width.0 / 2),
            y: rect.y + Twip(rect.height.0 / 2),
        };
        let middle = turn(middle, self.frame, self.transform.degrees());
        let (w, h) = self.transform.bounds(rect.width, rect.height);
        RectTwip::new(middle.x - Twip(w.0 / 2), middle.y - Twip(h.0 / 2), w, h)
    }

    /// Frame and turn on the page of an object among the lines, whose frame does not turn.
    pub fn turned(&self, frame: RectTwip, own: ObjectTransform) -> (RectTwip, ObjectTransform) {
        let half = |v: Twip| Twip(v.0 / 2);
        let middle = PointTwip {
            x: frame.x + half(frame.width),
            y: frame.y + half(frame.height),
        };
        let middle = turn(middle, self.frame, self.transform.degrees());
        let (x, y) = (middle.x - half(frame.width), middle.y - half(frame.height));
        let by = i64::from(own.rotation) + i64::from(self.transform.rotation);
        let frame = RectTwip::new(x, y, frame.width, frame.height);
        (frame, own.with_rotation(by))
    }

    pub fn contains(&self, pt: PointTwip) -> bool {
        self.frame.contains(self.off_page(pt))
    }
}

/// Lines and tables of a shape, from the top of its text.
#[derive(Clone, Default)]
pub(crate) struct LaidText {
    lines: Vec<(Twip, Arc<LineBox>)>,
    tables: Vec<(Twip, Arc<LaidOutTable>)>,
    height: Twip,
}

/// An object on a page with everything needed to draw it.
pub(crate) struct ObjectOnPage {
    pub placed: PlacedFloat,
    pub text: Option<PlacedText>,
    tables: Vec<(Twip, Twip, Arc<LaidOutTable>)>,
    /// Anchored in the header or footer.
    pub in_margin: bool,
}

fn emu(v: Twip) -> f64 {
    f64::from(v.0) * EMU_PER_TWIP
}

fn twip(v: f64) -> Twip {
    Twip((v / EMU_PER_TWIP).round() as i32)
}

pub(crate) fn to_op(step: Step) -> PathOp {
    let i = |v: f64| v.round().clamp(-2e9, 2e9) as i32;
    match step {
        Step::Move(x, y) => PathOp::Move([i(x), i(y)]),
        Step::Line(x, y) => PathOp::Line([i(x), i(y)]),
        Step::Cubic(v) => PathOp::Cubic(v.map(i)),
        Step::Close => PathOp::Close,
    }
}

pub(crate) fn to_ops(steps: &[Step]) -> Vec<PathOp> {
    steps.iter().map(|s| to_op(*s)).collect()
}

/// The outline of a shape shown in this frame, from the corner of the frame, in EMU.
pub fn shape_outline(shape: &Shape, frame: RectTwip) -> Outline {
    outline(&shape.geometry, emu(frame.width), emu(frame.height))
}

/// The text area in a shape of this size, from its corner, before text is turned.
fn text_area(shape: &Shape, w: Twip, h: Twip) -> [f64; 4] {
    let [l, t, r, b] = outline(&shape.geometry, emu(w), emu(h)).text;
    let [il, it, ir, ib] = shape.text.insets.map(|v| v.0 as f64);
    let (l, t, r, b) = (l + il, t + it, r - ir, b - ib);
    // Insets that leave no room are given up.
    let least = 60.0 * EMU_PER_TWIP;
    [l, t, r.max(l + least), b.max(t + EMU_PER_TWIP)]
}

/// Width of the lines and room for them, which change places when text is turned on its side.
fn text_room(shape: &Shape, w: Twip, h: Twip) -> (Twip, Twip) {
    let [l, t, r, b] = text_area(shape, w, h);
    let (across, down) = (twip(r - l), twip(b - t));
    match shape.text.turn {
        TextTurn::None => (across, down),
        TextTurn::Right | TextTurn::Left => (down.max(Twip(60)), across),
    }
}

fn lay_out(
    doc: &Document,
    fonts: &FontDatabase,
    blocks: &[Block],
    width: Twip,
    ctx: FieldEvalContext,
) -> LaidText {
    let mut out = LaidText::default();
    let mut lists = ListCounterEvaluator::new();
    let mut after = Twip::ZERO;
    for (n, block) in blocks.iter().enumerate() {
        match block {
            Block::Paragraph(id) => {
                let Some(p) = doc.paragraph(*id) else {
                    continue;
                };
                let list = doc.resolve_paragraph_props(*id).and_then(|p| p.list_ref);
                let marker = list.and_then(|l| lists.next_marker(&doc.numbering, l));
                let laid = ParagraphLayouter::layout_paragraph_full(
                    doc,
                    p,
                    fonts,
                    width,
                    doc.settings.default_tab_stop,
                    marker,
                    &[],
                    Twip::ZERO,
                    ctx,
                );
                if n > 0 {
                    out.height += after.max(laid.resolved_ppr.space_before);
                }
                after = laid.resolved_ppr.space_after;
                for line in laid.lines {
                    let height = line.height;
                    out.lines.push((out.height, line));
                    out.height += height;
                }
            }
            Block::Table(id) => {
                let Some(table) = doc.tables.get(id) else {
                    continue;
                };
                out.height += std::mem::take(&mut after);
                let laid = TableLayouter::layout_table_with_lists(
                    doc,
                    table,
                    fonts,
                    width,
                    0,
                    &mut lists,
                    PageFields { ctx, texts: None },
                );
                let top = out.height;
                for row in &laid.rows {
                    out.height += row.height;
                }
                out.tables.push((top, Arc::new(laid)));
            }
        }
    }
    out
}

/// The text shown in a shape of this size. In a chain of text boxes each shows what the ones
/// before it have no room for.
fn text_of(
    doc: &Document,
    fonts: &FontDatabase,
    fl: &FloatingObject,
    shape: &Shape,
    ctx: FieldEvalContext,
) -> LaidText {
    let before = |id: u32| {
        let mut all = doc.floats.values();
        all.find(|f| f.shape().is_some_and(|s| s.next == Some(id)))
    };
    let mut chain = vec![(fl, shape)];
    while let Some(previous) = before(chain[0].0.id)
        && let Some(shape) = previous.shape()
        && chain.len() <= doc.floats.len()
    {
        chain.insert(0, (previous, shape));
    }
    let (first, first_shape) = chain[0];
    let (width, _) = text_room(first_shape, first.width, first.height);
    let mut rest = lay_out(doc, fonts, &first_shape.blocks, width, ctx);
    if chain.len() == 1 && shape.next.is_none() {
        return rest;
    }
    for (n, (fl, shape)) in chain.iter().enumerate() {
        let (_, room) = text_room(shape, fl.width, fl.height);
        let last = n + 1 == chain.len();
        if last && shape.next.is_none() {
            break;
        }
        // At least one line, or the text would never go on.
        let mut fits = 0;
        while let Some((top, line)) = rest.lines.get(fits)
            && (fits == 0 || *top + line.height <= room)
        {
            fits += 1;
        }
        let shown = rest.lines.drain(..fits).collect::<Vec<_>>();
        let split = rest.lines.first().map_or(rest.height, |(top, _)| *top);
        let (tables, later): (Vec<_>, Vec<_>) =
            rest.tables.into_iter().partition(|(top, _)| *top < split);
        let up = |top: Twip| (top - split).max_zero();
        rest.tables = later.into_iter().map(|(top, t)| (up(top), t)).collect();
        for (top, _) in &mut rest.lines {
            *top = up(*top);
        }
        rest.height = up(rest.height);
        if last {
            return LaidText {
                lines: shown,
                tables,
                height: split,
            };
        }
    }
    rest
}

/// Size of an object; a shape that grows with its text is as high as that needs.
pub(crate) fn shown_size(
    doc: &Document,
    fonts: &FontDatabase,
    fl: &FloatingObject,
    ctx: FieldEvalContext,
) -> (Twip, Twip) {
    let own = (fl.width, fl.height);
    let Some(shape) = fl.shape() else {
        return own;
    };
    let turned = shape.text.turn != TextTurn::None;
    if !shape.text.grows || shape.blocks.is_empty() || turned || shape.text.warp.is_some() {
        return own;
    }
    let text = text_of(doc, fonts, fl, shape, ctx);
    let [_, t, _, b] = text_area(shape, fl.width, fl.height);
    let around = emu(fl.height) - (b - t);
    (fl.width, twip(emu(text.height) + around).max(Twip(20)))
}

/// Puts the text of an object that is shown in `rect` on the page.
pub(crate) fn place_object(
    doc: &Document,
    fonts: &FontDatabase,
    fl: &FloatingObject,
    placed: PlacedFloat,
    ctx: FieldEvalContext,
) -> ObjectOnPage {
    let rect = placed.rect;
    let mut out = ObjectOnPage {
        placed,
        text: None,
        tables: Vec::new(),
        in_margin: false,
    };
    let Some(shape) = fl.shape() else {
        return out;
    };
    let linked = doc.floats.values().filter_map(FloatingObject::shape);
    let linked = linked.into_iter().any(|s| s.next == Some(fl.id));
    if shape.blocks.is_empty() && !linked {
        return out;
    }
    let text = text_of(doc, fonts, fl, shape, ctx);
    let (width, room) = text_room(shape, rect.width, rect.height);
    let area = text_area(shape, rect.width, rect.height);
    // The middle of the text goes where the shape puts it; its lines turn about that point.
    let own = shape.transform;
    let [a, b, c, d, e, f] =
        own.matrix(emu(rect.x), emu(rect.y), emu(rect.width), emu(rect.height));
    let (mx, my) = (
        f64::midpoint(area[0], area[2]),
        f64::midpoint(area[1], area[3]),
    );
    let (mx, my) = (a * mx + c * my + e, b * mx + d * my + f);
    let mut degrees = own.degrees();
    if own.flip_v {
        degrees += 180.0;
    }
    degrees += match shape.text.turn {
        TextTurn::None => 0.0,
        TextTurn::Right => 90.0,
        TextTurn::Left => 270.0,
    };
    let frame = RectTwip::new(
        twip(mx) - Twip(width.0 / 2),
        twip(my) - Twip(room.0 / 2),
        width,
        room,
    );
    let free = (room - text.height).max_zero();
    let top = frame.y
        + match shape.text.anchor {
            TextAnchor::Top => Twip::ZERO,
            TextAnchor::Middle => Twip(free.0 / 2),
            TextAnchor::Bottom => free,
        };
    let mut lines: Vec<PlacedLine> = Vec::new();
    for (y, line) in text.lines {
        let y = top + y;
        lines.push(PlacedLine {
            x: frame.x,
            y,
            line,
        });
    }
    for (y, table) in text.tables {
        let (x, y) = (frame.x + table.indent, top + y);
        let rows: Vec<usize> = (0..table.rows.len()).collect();
        let mut inside = Vec::new();
        TableLayouter::collect_rows_placed_lines(&table, &rows, x, y, &mut inside, &mut Vec::new());
        lines.extend(
            inside
                .into_iter()
                .map(|(x, y, line)| PlacedLine { x, y, line }),
        );
        out.tables.push((x, y, table));
    }
    out.text = Some(PlacedText {
        float_id: fl.id,
        frame,
        transform: ObjectTransform::default().with_degrees(degrees),
        lines,
    });
    out
}

// ------------------------------------------------------------------------------------------ drawing

pub(crate) fn emit_object(
    doc: &Document,
    fonts: &FontDatabase,
    object: &ObjectOnPage,
    out: &mut Vec<DrawCommand>,
) {
    let Some(fl) = doc.floats.get(&object.placed.float_id) else {
        return;
    };
    if doc.hide_ink && fl.graphic().is_some_and(|g| g.ink().is_some()) {
        return;
    }
    let rect = object.placed.rect;
    match &fl.content {
        FloatContent::Image {
            media_id,
            crop,
            transform,
            format,
            ..
        } => emit_picture(
            (&doc.theme, fonts, &doc.media),
            media_id,
            rect,
            *crop,
            *transform,
            format,
            out,
        ),
        FloatContent::Shape(shape) => {
            let mut text = Vec::new();
            if let Some(placed) = &object.text {
                emit_text(doc, fonts, shape, placed, &object.tables, &mut text);
            }
            emit_shape_with(doc, shape, rect, text, out);
        }
    }
    mark_change(doc, fl.revision.as_ref(), rect, out);
}

/// A colored frame around an object that somebody added, crossed out if it was deleted.
pub(crate) fn mark_change(
    doc: &Document,
    change: Option<&RunRevision>,
    rect: RectTwip,
    out: &mut Vec<DrawCommand>,
) {
    let Some(change) = change.filter(|r| doc.change_shown(r) == ChangeShown::Marked) else {
        return;
    };
    let color = doc.change_view.look(change.kind, &change.meta.author).1;
    let (x0, y0) = (rect.x, rect.y);
    let (x1, y1) = (rect.x + rect.width, rect.y + rect.height);
    let mut lines = vec![
        (x0, y0, x1, y0),
        (x1, y0, x1, y1),
        (x1, y1, x0, y1),
        (x0, y1, x0, y0),
    ];
    if change.kind == RevisionKind::Delete {
        lines.extend([(x0, y0, x1, y1), (x0, y1, x1, y0)]);
    }
    out.extend(
        lines
            .into_iter()
            .map(|(x0, y0, x1, y1)| DrawCommand::StrokeLine {
                x0,
                y0,
                x1,
                y1,
                width: Twip(20),
                dashed: false,
                dotted: false,
                color,
            }),
    );
}

fn emit_text(
    doc: &Document,
    fonts: &FontDatabase,
    shape: &Shape,
    text: &PlacedText,
    tables: &[(Twip, Twip, Arc<LaidOutTable>)],
    out: &mut Vec<DrawCommand>,
) {
    let frame = text.frame;
    if text.transform.rotation != 0 {
        out.push(DrawCommand::PushTransform {
            frame,
            transform: text.transform,
        });
    }
    if let Some(warp) = &shape.text.warp {
        word_art::emit(doc, fonts, warp, text, out);
    } else {
        // Letters may reach a little out of their lines, and wide lines out of the shape.
        let insets = shape.text.insets.map(|v| v.to_twip().max(Twip(40)));
        let [l, t, r, b] = insets;
        out.push(DrawCommand::PushClip(RectTwip::new(
            frame.x - l.max(r),
            frame.y - t.max(b),
            frame.width + l.max(r) + l.max(r),
            frame.height + t.max(b) + t.max(b),
        )));
        let in_table = |line: &PlacedLine| {
            tables.iter().any(|(_, y, table)| {
                let height = table.rows.iter().fold(Twip::ZERO, |h, r| h + r.height);
                line.y >= *y && line.y < *y + height
            })
        };
        for line in text.lines.iter().filter(|l| !in_table(l)) {
            emit_placed_line_commands(doc, fonts, frame, line, out);
        }
        for (x, y, table) in tables {
            let rows: Vec<usize> = (0..table.rows.len()).collect();
            TableLayouter::emit_rows_display_commands(doc, fonts, frame, table, &rows, *x, *y, out);
        }
        out.push(DrawCommand::PopClip);
    }
    if text.transform.rotation != 0 {
        out.push(DrawCommand::PopTransform);
    }
}

pub(crate) fn tone_color(tone: &Tone, theme: &Theme) -> Color {
    tone.resolve(theme)
}

fn see_through(color: Color, opacity: f64) -> Color {
    Color {
        a: (f64::from(color.a) * opacity).round().clamp(0.0, 255.0) as u8,
        ..color
    }
}

/// How a fill is painted in a frame given by its corner and size in EMU.
pub(crate) fn paint_of(fill: &Fill, theme: &Theme, frame: [f64; 4], shade: Shade) -> Option<Paint> {
    let [x, y, w, h] = frame;
    let i = |v: f64| v.round().clamp(-2e9, 2e9) as i32;
    Some(match fill {
        Fill::None => return None,
        Fill::Solid(tone) | Fill::Other { shown: tone, .. } => {
            Paint::Solid(shade.apply(tone_color(tone, theme)))
        }
        Fill::Gradient(Gradient { stops, kind }) => {
            let color = |s: &kata_model::shape::GradientStop| {
                (s.at.min(WHOLE), shade.apply(tone_color(&s.tone, theme)))
            };
            let stops: Vec<_> = stops.iter().map(color).collect();
            if let [(_, only)] = stops[..] {
                return Some(Paint::Solid(only));
            }
            let (cx, cy) = (x + w / 2.0, y + h / 2.0);
            match kind {
                GradientKind::Linear { angle } => {
                    let (sin, cos) = (f64::from(*angle) / 60_000.0).to_radians().sin_cos();
                    let reach = f64::midpoint((w * cos).abs(), (h * sin).abs());
                    let (dx, dy) = (cos * reach, sin * reach);
                    Paint::Linear {
                        from: [i(cx - dx), i(cy - dy)],
                        to: [i(cx + dx), i(cy + dy)],
                        stops,
                    }
                }
                GradientKind::Radial => Paint::Radial {
                    center: [i(cx), i(cy)],
                    radius: i(w.hypot(h) / 2.0).max(1),
                    stops,
                },
            }
        }
        Fill::Picture {
            media_id,
            opacity,
            crop,
        } => Paint::Picture {
            media_id: media_id.clone(),
            frame: {
                // The whole picture, of which the shape shows a part
                let [l, t, r, b] = crop.map(|v| f64::from(v) / 100_000.0);
                let (own_w, own_h) = (w / (1.0 - l - r).max(0.01), h / (1.0 - t - b).max(0.01));
                let (x, y) = (x - l * own_w, y - t * own_h);
                RectTwip::new(twip(x), twip(y), twip(own_w), twip(own_h))
            },
            tint: PictureTint {
                transparency: WHOLE - (*opacity).min(WHOLE),
                ..PictureTint::default()
            },
        },
    })
}

pub(crate) fn stroke_of(line: &Line) -> PathStroke {
    let width = line.width.0.clamp(1, 20_000_000) as i32;
    // Dashes of thin lines would not be seen.
    let unit = f64::from(width).max(9_525.0);
    PathStroke {
        width,
        dash: line
            .dash
            .pattern()
            .iter()
            .map(|part| (f64::from(*part) * unit).round() as i32)
            .collect(),
        round: line.dash == Dash::RoundDot,
    }
}

/// Draws a line, with arrow heads if it has ends.
pub(crate) fn emit_line(path: &[Step], line: &Line, theme: &Theme, out: &mut Vec<DrawCommand>) {
    let color = tone_color(&line.tone, theme);
    let mut path = path.to_vec();
    let mut heads = Vec::new();
    let open = !path.contains(&Step::Close);
    if open && path.len() > 1 {
        for (at_end, end) in [(false, line.start), (true, line.end)] {
            if end.head != ArrowHead::None {
                heads.extend(arrow_head(&mut path, at_end, end, line));
            }
        }
    }
    out.push(DrawCommand::DrawPath {
        path: to_ops(&path),
        paint: Paint::Solid(color),
        stroke: Some(stroke_of(line)),
    });
    for (head, filled) in heads {
        out.push(DrawCommand::DrawPath {
            path: to_ops(&head),
            paint: Paint::Solid(color),
            stroke: (!filled).then(|| PathStroke {
                width: stroke_of(line).width,
                ..PathStroke::default()
            }),
        });
    }
}

fn point(step: Step) -> (f64, f64) {
    match step {
        Step::Move(x, y) | Step::Line(x, y) | Step::Cubic([.., x, y]) => (x, y),
        Step::Close => (0.0, 0.0),
    }
}

/// The head at an end of a path, which is made shorter where the head covers it.
fn arrow_head(
    path: &mut [Step],
    at_end: bool,
    end: LineEnd,
    line: &Line,
) -> Option<(Vec<Step>, bool)> {
    let last = path.len() - 1;
    let tip = point(path[if at_end { last } else { 0 }]);
    // The point the line comes from decides which way the head looks.
    let mut toward: Vec<(f64, f64)> = Vec::new();
    for step in path.iter() {
        if let Step::Cubic([a, b, c, d, ..]) = step {
            toward.extend([(*a, *b), (*c, *d)]);
        }
        toward.push(point(*step));
    }
    if at_end {
        toward.reverse();
    }
    let far = |p: &&(f64, f64)| (p.0 - tip.0).hypot(p.1 - tip.1) > 1.0;
    let from = toward.iter().find(far)?;
    let distance = (tip.0 - from.0).hypot(tip.1 - from.1);
    let (ux, uy) = ((tip.0 - from.0) / distance, (tip.1 - from.1) / distance);
    let width = (line.width.0 as f64).max(19_050.0);
    let size = |n: u8| width * [2.0, 3.0, 5.0][usize::from(n.min(2))];
    let (long, half) = (size(end.length), size(end.width) / 2.0);
    // A point given by its distance behind the tip and from the line.
    let at = |back: f64, side: f64| (tip.0 - ux * back - uy * side, tip.1 - uy * back + ux * side);
    let polygon = |points: &[(f64, f64)]| {
        let mut steps: Vec<Step> = Vec::new();
        for (n, (back, side)) in points.iter().enumerate() {
            let (x, y) = at(*back, *side);
            steps.push(if n == 0 {
                Step::Move(x, y)
            } else {
                Step::Line(x, y)
            });
        }
        steps.push(Step::Close);
        steps
    };
    let (head, filled, covered) = match end.head {
        ArrowHead::None => return None,
        ArrowHead::Triangle => (
            polygon(&[(0.0, 0.0), (long, half), (long, -half)]),
            true,
            long * 0.9,
        ),
        ArrowHead::Stealth => {
            let points = [(0.0, 0.0), (long, half), (long * 0.65, 0.0), (long, -half)];
            (polygon(&points), true, long * 0.6)
        }
        ArrowHead::Diamond => {
            let points = [
                (-long / 2.0, 0.0),
                (0.0, half),
                (long / 2.0, 0.0),
                (0.0, -half),
            ];
            (polygon(&points), true, 0.0)
        }
        ArrowHead::Oval => {
            let circle = Outline::ellipse(long, half * 2.0);
            let place = |x: f64, y: f64| at(x - long / 2.0, y - half);
            (circle.iter().map(|s| s.map(place)).collect(), true, 0.0)
        }
        ArrowHead::Open => {
            let mut steps = polygon(&[(long, half), (0.0, 0.0), (long, -half)]);
            steps.pop();
            (steps, false, 0.0)
        }
    };
    // Never shorter than nothing.
    let covered = covered.min(distance * 0.9);
    let shorter = |x: f64, y: f64| (x - ux * covered, y - uy * covered);
    let step = &mut path[if at_end { last } else { 0 }];
    *step = match *step {
        Step::Cubic([a, b, c, d, x, y]) => {
            let (x, y) = shorter(x, y);
            Step::Cubic([a, b, c, d, x, y])
        }
        other => other.map(shorter),
    };
    Some((head, filled))
}

/// Shadow and glow of a path, drawn before it.
pub(crate) fn emit_effects_behind(
    path: &[PathOp],
    line: i32,
    effects: &Effects,
    theme: &Theme,
    opacity: f64,
    out: &mut Vec<DrawCommand>,
) {
    if let Some(shadow) = effects.shadow.as_ref().filter(|s| !s.inner) {
        let (sin, cos) = (f64::from(shadow.angle) / 60_000.0).to_radians().sin_cos();
        let distance = shadow.distance.0 as f64;
        let (dx, dy) = (distance * cos, distance * sin);
        let steps = crate::soft::to_steps(path);
        let points = steps
            .iter()
            .filter(|s| **s != Step::Close)
            .map(|s| point(*s));
        let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for (x, y) in points {
            lo = (lo.0.min(x), lo.1.min(y));
            hi = (hi.0.max(x), hi.1.max(y));
        }
        let (cx, cy) = (f64::midpoint(lo.0, hi.0), f64::midpoint(lo.1, hi.1));
        let scale = f64::from(shadow.scale) / 1000.0;
        let place = |x: f64, y: f64| (cx + (x - cx) * scale + dx, cy + (y - cy) * scale + dy);
        let moved: Vec<PathOp> = steps.iter().map(|s| to_op(s.map(place))).collect();
        let color = see_through(tone_color(&shadow.tone, theme), opacity);
        if shadow.blur.0 > 0 {
            out.push(DrawCommand::DrawSoft(SoftShape {
                path: moved,
                line,
                kind: SoftKind::Shadow,
                blur: shadow.blur.0 as i32,
                color,
            }));
        } else {
            out.push(DrawCommand::DrawPath {
                path: moved,
                paint: Paint::Solid(color),
                stroke: (line > 0).then(|| PathStroke {
                    width: line,
                    ..PathStroke::default()
                }),
            });
        }
    }
    if let Some(glow) = effects.glow.as_ref().filter(|g| g.radius.0 > 0) {
        out.push(DrawCommand::DrawSoft(SoftShape {
            path: path.to_vec(),
            line,
            kind: SoftKind::Glow,
            blur: glow.radius.0 as i32,
            color: see_through(tone_color(&glow.tone, theme), opacity),
        }));
    }
}

fn emit_inner_shadow(
    path: &[PathOp],
    effects: &Effects,
    theme: &Theme,
    out: &mut Vec<DrawCommand>,
) {
    let Some(shadow) = effects.shadow.as_ref().filter(|s| s.inner) else {
        return;
    };
    let (sin, cos) = (f64::from(shadow.angle) / 60_000.0).to_radians().sin_cos();
    let distance = shadow.distance.0 as f64;
    let moved = crate::soft::to_steps(path);
    // It falls from the edge that faces the light.
    let moved = moved
        .iter()
        .map(|s| s.map(|x, y| (x + distance * cos, y + distance * sin)));
    out.push(DrawCommand::PushClipPath(path.to_vec()));
    out.push(DrawCommand::DrawSoft(SoftShape {
        path: moved.map(to_op).collect(),
        line: 0,
        kind: SoftKind::Inner,
        blur: shadow.blur.0.max(1) as i32,
        color: tone_color(&shadow.tone, theme),
    }));
    out.push(DrawCommand::PopClip);
}

/// The paths of an outline that are filled, or all of them if none is.
fn silhouette(outline: &Outline, filled: bool) -> Vec<Step> {
    let paths = outline.paths.iter();
    let paths = paths.filter(|p| !filled || p.shade != Shade::None);
    paths.flat_map(|p| p.steps.iter().copied()).collect()
}

/// Reflection, shadow and glow of a shape.
fn emit_behind(
    shape: &Shape,
    silhouette: &[PathOp],
    stroke: i32,
    filled: bool,
    theme: &Theme,
    out: &mut Vec<DrawCommand>,
) {
    let effects = &shape.effects;
    if let Some(reflection) = &effects.reflection {
        let opacity = f64::from(reflection.opacity) / 1000.0;
        let main = shape
            .fill
            .main_tone()
            .or(shape.line.as_ref().map(|l| &l.tone));
        let color = main.map_or(SHADE, |t| tone_color(t, theme));
        let steps = crate::soft::to_steps(silhouette);
        let (mut left, mut top, mut bottom) = (f64::MAX, f64::MAX, f64::MIN);
        for (x, y) in steps
            .iter()
            .filter(|s| **s != Step::Close)
            .map(|s| point(*s))
        {
            left = left.min(x);
            top = top.min(y);
            bottom = bottom.max(y);
        }
        if bottom >= top {
            let distance = reflection.distance.0 as f64;
            let mirrored = steps
                .iter()
                .map(|s| s.map(|x, y| (x, 2.0 * bottom - y + distance)));
            let reach = (bottom - top) * f64::from(reflection.size) / 1000.0;
            let i = |v: f64| v.round().clamp(-2e9, 2e9) as i32;
            out.push(DrawCommand::DrawPath {
                path: mirrored.map(to_op).collect(),
                paint: Paint::Linear {
                    from: [i(left), i(bottom + distance)],
                    to: [i(left), i(bottom + distance + reach.max(1.0))],
                    stops: vec![
                        (0, see_through(color, opacity)),
                        (WHOLE, see_through(color, 0.0)),
                    ],
                },
                stroke: (!filled).then(|| PathStroke {
                    width: stroke,
                    ..PathStroke::default()
                }),
            });
        }
    }
    emit_effects_behind(silhouette, stroke, effects, theme, 1.0, out);
}

pub(crate) fn emit_shape(
    doc: &Document,
    shape: &Shape,
    rect: RectTwip,
    out: &mut Vec<DrawCommand>,
) {
    emit_shape_with(doc, shape, rect, Vec::new(), out);
}

/// Draws a shape with its text, which is turned in space as well.
fn emit_shape_with(
    doc: &Document,
    shape: &Shape,
    rect: RectTwip,
    text: Vec<DrawCommand>,
    out: &mut Vec<DrawCommand>,
) {
    if shape.effects.solid.as_ref().is_none_or(|s| s.is_flat()) {
        emit_flat_shape(doc, shape, rect, out);
        out.extend(text);
        return;
    }
    let theme = &doc.theme;
    let frame = [emu(rect.x), emu(rect.y), emu(rect.width), emu(rect.height)];
    let [x, y, w, h] = frame;
    let filled = !shape.fill.is_none() && !shape.geometry.is_line();
    let [a, b, c, d, e, f] = shape.transform.matrix(x, y, w, h);
    let around: Vec<Step> = silhouette(&shape_outline(shape, rect), filled)
        .iter()
        .map(|s| s.map(|px, py| (a * px + c * py + e, b * px + d * py + f)))
        .collect();
    let main = shape.fill.main_tone();
    let thing = Thing {
        frame,
        outline: &around,
        filled,
        tone: main.map_or(SHADE, |t| tone_color(t, theme)),
        effects: &shape.effects,
        theme,
    };
    let Some((space, seen)) = thing.seen() else {
        return;
    };
    let line = shape.line.as_ref().filter(|_| !filled);
    let stroke = line.map_or(0, |l| stroke_of(l).width);
    emit_behind(shape, &to_ops(&seen), stroke, filled, theme, out);
    // What belongs to the front moves with it.
    let front = Shape {
        effects: Effects {
            shadow: shape.effects.shadow.clone().filter(|s| s.inner),
            soft_edge: shape.effects.soft_edge,
            ..Effects::default()
        },
        ..shape.clone()
    };
    let mut flat = Vec::new();
    emit_flat_shape(doc, &front, rect, &mut flat);
    flat.extend(text);
    thing.emit(&space, &flat, out);
}

fn emit_flat_shape(doc: &Document, shape: &Shape, rect: RectTwip, out: &mut Vec<DrawCommand>) {
    let theme = &doc.theme;
    let frame = [emu(rect.x), emu(rect.y), emu(rect.width), emu(rect.height)];
    let [x, y, w, h] = frame;
    let outline = shape_outline(shape, rect);
    let filled = !shape.fill.is_none() && !shape.geometry.is_line();
    let line = shape.line.as_ref();
    if !filled && line.is_none() {
        return;
    }
    if line.is_none()
        && shape.geometry.is_rect()
        && shape.effects.is_none()
        && shape.transform.is_identity()
        && let Some(Paint::Solid(color)) = paint_of(&shape.fill, theme, frame, Shade::Same)
    {
        out.push(DrawCommand::FillRect { rect, color });
        return;
    }
    // The silhouette on the page; shadows fall the same way however the shape is turned.
    let [a, b, c, d, e, f] = shape.transform.matrix(x, y, w, h);
    let turned = |px: f64, py: f64| (a * px + c * py + e, b * px + d * py + f);
    let silhouette: Vec<PathOp> = silhouette(&outline, filled)
        .iter()
        .map(|s| to_op(s.map(turned)))
        .collect();
    let stroke = line.filter(|_| !filled).map_or(0, |l| stroke_of(l).width);
    let effects = &shape.effects;
    emit_behind(shape, &silhouette, stroke, filled, theme, out);

    let soft = effects.soft_edge.filter(|r| r.0 > 0 && filled);
    if let (Some(radius), Some(tone)) = (soft, shape.fill.main_tone()) {
        out.push(DrawCommand::DrawSoft(SoftShape {
            path: silhouette,
            line: 0,
            kind: SoftKind::Edge,
            blur: radius.0 as i32,
            color: tone_color(tone, theme),
        }));
        return;
    }
    let turns = !shape.transform.is_identity();
    if turns {
        out.push(DrawCommand::PushTransform {
            frame: rect,
            transform: shape.transform,
        });
    }
    for OutlinePath {
        steps,
        shade,
        stroked,
    } in &outline.paths
    {
        let steps: Vec<Step> = steps
            .iter()
            .map(|s| s.map(|px, py| (px + x, py + y)))
            .collect();
        if filled
            && *shade != Shade::None
            && let Some(paint) = paint_of(&shape.fill, theme, frame, *shade)
        {
            out.push(DrawCommand::DrawPath {
                path: to_ops(&steps),
                paint,
                stroke: None,
            });
        }
        if let Some(line) = line.filter(|_| *stroked) {
            emit_line(&steps, line, theme, out);
        }
    }
    if turns {
        out.push(DrawCommand::PopTransform);
    }
    if filled {
        emit_inner_shadow(&silhouette, effects, theme, out);
    }
}

pub(crate) fn emit_picture(
    (theme, fonts, media): (&Theme, &FontDatabase, &kata_primitives::Files),
    media_id: &str,
    rect: RectTwip,
    crop: ImageCrop,
    transform: ObjectTransform,
    format: &PictureFormat,
    out: &mut Vec<DrawCommand>,
) {
    if let Some(graphic) = format.graphic.as_ref().filter(|g| !g.shows_picture()) {
        let turns = !transform.is_identity();
        if turns {
            out.push(DrawCommand::PushTransform {
                frame: rect,
                transform,
            });
        }
        out.extend(crate::graphic::graphic_commands(
            graphic, theme, fonts, rect,
        ));
        if turns {
            out.push(DrawCommand::PopTransform);
        }
        return;
    }
    let [x, y, w, h] = [emu(rect.x), emu(rect.y), emu(rect.width), emu(rect.height)];
    let tint = PictureTint::new(format, theme, (w, h));
    let drawing = media.get(media_id).filter(|b| is_metafile(b));
    let image = |dest, transform, tint| {
        if let Some(bytes) = drawing {
            return metafile_commands(bytes, media_id, fonts, dest, crop, transform);
        }
        vec![DrawCommand::DrawImage {
            media_id: media_id.to_string(),
            dest,
            crop,
            transform,
            tint,
        }]
    };
    let effects = &format.effects;
    if effects.solid.as_ref().is_some_and(|s| !s.is_flat()) {
        emit_picture_in_space(
            (theme, fonts, media),
            media_id,
            rect,
            crop,
            transform,
            format,
            out,
        );
        return;
    }
    let plain_shape = format.geometry.is_rect();
    let shape = outline(&format.geometry, w, h);
    let [a, b, c, d, e, f] = transform.matrix(x, y, w, h);
    let silhouette: Vec<PathOp> = silhouette(&shape, true)
        .iter()
        .map(|s| to_op(s.map(|px, py| (a * px + c * py + e, b * px + d * py + f))))
        .collect();
    if let Some(reflection) = &effects.reflection {
        // Mirrored about the bottom edge, which turns the other way with the picture.
        let bounds = transform.bounding_rect(rect);
        let down = bounds.bottom() + bounds.bottom() - rect.y - rect.height;
        let dest = RectTwip::new(
            rect.x,
            down + reflection.distance.to_twip(),
            rect.width,
            rect.height,
        );
        let mirror = ObjectTransform {
            flip_v: !transform.flip_v,
            ..transform
        }
        .with_rotation(-i64::from(transform.rotation));
        let tint = PictureTint {
            fade: Some((reflection.opacity, reflection.size)),
            ..tint
        };
        // A reflection fades, which a drawing cannot.
        if drawing.is_none() {
            out.extend(image(dest, mirror, tint));
        }
    }
    emit_effects_behind(&silhouette, 0, effects, theme, 1.0, out);
    if plain_shape && format.line.is_none() {
        out.extend(image(rect, transform, tint));
    } else {
        let turns = !transform.is_identity();
        if turns {
            out.push(DrawCommand::PushTransform {
                frame: rect,
                transform,
            });
        }
        let on_page = |p: &OutlinePath| -> Vec<Step> {
            p.steps
                .iter()
                .map(|s| s.map(|px, py| (px + x, py + y)))
                .collect()
        };
        if !plain_shape {
            let clip = shape.paths.iter().filter(|p| p.shade != Shade::None);
            let clip: Vec<Step> = clip.flat_map(on_page).collect();
            out.push(DrawCommand::PushClipPath(to_ops(&clip)));
        }
        out.extend(image(rect, ObjectTransform::default(), tint));
        if !plain_shape {
            out.push(DrawCommand::PopClip);
        }
        if let Some(line) = &format.line {
            for path in shape.paths.iter().filter(|p| p.stroked) {
                emit_line(&on_page(path), line, theme, out);
            }
        }
        if turns {
            out.push(DrawCommand::PopTransform);
        }
    }
    emit_inner_shadow(&silhouette, effects, theme, out);
}

fn emit_picture_in_space(
    scene: (&Theme, &FontDatabase, &kata_primitives::Files),
    media_id: &str,
    rect: RectTwip,
    crop: ImageCrop,
    transform: ObjectTransform,
    format: &PictureFormat,
    out: &mut Vec<DrawCommand>,
) {
    let theme = scene.0;
    let frame = [emu(rect.x), emu(rect.y), emu(rect.width), emu(rect.height)];
    let [x, y, w, h] = frame;
    let [a, b, c, d, e, f] = transform.matrix(x, y, w, h);
    let around: Vec<Step> = silhouette(&outline(&format.geometry, w, h), true)
        .iter()
        .map(|s| s.map(|px, py| (a * px + c * py + e, b * px + d * py + f)))
        .collect();
    let thing = Thing {
        frame,
        outline: &around,
        filled: true,
        tone: SHADE,
        effects: &format.effects,
        theme,
    };
    let Some((space, seen)) = thing.seen() else {
        return;
    };
    emit_effects_behind(&to_ops(&seen), 0, &format.effects, theme, 1.0, out);
    let front = PictureFormat {
        effects: Effects {
            shadow: format.effects.shadow.clone().filter(|s| s.inner),
            soft_edge: format.effects.soft_edge,
            ..Effects::default()
        },
        ..format.clone()
    };
    let mut flat = Vec::new();
    emit_picture(scene, media_id, rect, crop, transform, &front, &mut flat);
    thing.emit(&space, &flat, out);
}

/// What a shape without text looks like in this place.
pub fn shape_commands(doc: &Document, shape: &Shape, rect: RectTwip) -> Vec<DrawCommand> {
    let mut out = Vec::new();
    emit_shape(doc, shape, rect, &mut out);
    out
}

/// What a picture looks like in this place.
pub fn picture_commands(
    theme: (&Theme, &FontDatabase),
    media: &kata_primitives::Files,
    media_id: &str,
    rect: RectTwip,
    crop: ImageCrop,
    format: &PictureFormat,
) -> Vec<DrawCommand> {
    let mut out = Vec::new();
    let transform = ObjectTransform::default();
    let (theme, fonts) = theme;
    let scene = (theme, fonts, media);
    emit_picture(scene, media_id, rect, crop, transform, format, &mut out);
    out
}

/// Draws a span that has effects of its own. Returns whether its letters are drawn as well.
pub(crate) fn emit_span_effects(
    theme: &Theme,
    span: &LineSpan,
    origin: (Twip, Twip),
    height: Twip,
    out: &mut Vec<DrawCommand>,
) -> bool {
    let Some(effects) = &span.props.effects else {
        if crate::text_marks::draw_relief(&span.props, &span.outline, origin, out) {
            return true;
        }
        return false;
    };
    let (dx, dy) = (emu(origin.0), emu(origin.1));
    let steps = crate::soft::to_steps(&span.outline);
    let path: Vec<Step> = steps
        .iter()
        .map(|s| s.map(|x, y| (x + dx, y + dy)))
        .collect();
    let frame = [dx, dy - emu(height) * 0.75, emu(span.width), emu(height)];
    emit_art(theme, &path, effects, span.props.color, (frame, dy), out)
}

/// Draws outlines of letters with a fill, a line and effects. `placed` is the frame of the fill
/// and the baseline. Returns whether anything was filled.
pub(crate) fn emit_art(
    theme: &Theme,
    path: &[Step],
    art: &kata_model::TextEffects,
    color: Color,
    (frame, baseline): ([f64; 4], f64),
    out: &mut Vec<DrawCommand>,
) -> bool {
    if path.is_empty() {
        return false;
    }
    let ops = to_ops(path);
    if let Some(reflection) = &art.effects.reflection {
        let main = art.fill.as_ref().and_then(Fill::main_tone);
        let main = main.map_or(color, |t| tone_color(t, theme));
        let distance = reflection.distance.0 as f64;
        let mirrored = path
            .iter()
            .map(|s| s.map(|x, y| (x, 2.0 * baseline - y + distance)));
        let reach = frame[3] * 0.75 * f64::from(reflection.size) / 1000.0;
        let i = |v: f64| v.round().clamp(-2e9, 2e9) as i32;
        let opacity = f64::from(reflection.opacity) / 1000.0;
        out.push(DrawCommand::DrawPath {
            path: mirrored.map(to_op).collect(),
            paint: Paint::Linear {
                from: [i(frame[0]), i(baseline + distance)],
                to: [i(frame[0]), i(baseline + distance + reach.max(1.0))],
                stops: vec![
                    (0, see_through(main, opacity)),
                    (WHOLE, see_through(main, 0.0)),
                ],
            },
            stroke: None,
        });
    }
    emit_effects_behind(&ops, 0, &art.effects, theme, 1.0, out);
    let fill = art.fill.as_ref();
    let paint = fill.map_or(Some(Paint::Solid(color)), |fill| {
        paint_of(fill, theme, frame, Shade::Same)
    });
    if let Some(paint) = paint {
        out.push(DrawCommand::DrawPath {
            path: ops.clone(),
            paint,
            stroke: None,
        });
    }
    if let Some(line) = &art.line {
        out.push(DrawCommand::DrawPath {
            path: ops,
            paint: Paint::Solid(tone_color(&line.tone, theme)),
            stroke: Some(stroke_of(line)),
        });
    }
    true
}
