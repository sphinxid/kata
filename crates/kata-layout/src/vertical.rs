//! Pages with vertical text.
//!
//! The text is laid out as on a page that lies on its side, and then this page is turned. Headers,
//! footers and objects stand upright, and so do Chinese, Japanese and Korean characters.

use std::borrow::Cow;

use kata_model::{ObjectTransform, PageTextDirection as D, SectionProps, is_wide};
use kata_primitives::{PointTwip, RectTwip, Twip};

use crate::display::{DrawCommand, PositionedGlyph};
use crate::objects::PlacedText;
use crate::table::PlacedTableSlice;

/// How far the text of a page is turned, and how its page lies before that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sheet {
    text: PlacedText,
    /// Asian characters stand.
    upright: bool,
}

/// The settings of a section for its text: those of the page on its side.
pub(crate) fn flow(section: &SectionProps) -> Cow<'_, SectionProps> {
    let (left, right) = (section.margin_left + section.gutter, section.margin_right);
    let (top, bottom) = (section.margin_top, section.margin_bottom);
    // Top, right, bottom and left of the text
    let [t, r, b, l] = match section.text_direction {
        D::Horizontal | D::AsianTurned => return Cow::Borrowed(section),
        D::Vertical | D::Turned => [right, bottom, left, top],
        D::Upwards => [left, top, right, bottom],
    };
    Cow::Owned(SectionProps {
        page_width: section.page_height,
        page_height: section.page_width,
        margin_top: t,
        margin_right: r,
        margin_bottom: b,
        margin_left: l,
        gutter: Twip::ZERO,
        // Lines are placed by it from edge to edge.
        right_to_left: false,
        ..section.clone()
    })
}

impl Sheet {
    pub(crate) fn of(section: &SectionProps) -> Option<Self> {
        let degrees = match section.text_direction {
            D::Horizontal | D::AsianTurned => return None,
            D::Vertical | D::Turned => 90,
            D::Upwards => 270,
        };
        let (w, h) = (section.page_width, section.page_height);
        let aside = Twip((w.0 - h.0) / 2);
        let turn = degrees * ObjectTransform::UNITS_PER_DEGREE;
        let text = PlacedText {
            float_id: 0,
            frame: RectTwip::new(aside, -aside, h, w),
            transform: ObjectTransform::default().with_rotation(i64::from(turn)),
            lines: Vec::new(),
        };
        let upright = section.text_direction == D::Vertical;
        Some(Self { text, upright })
    }

    pub(crate) fn to_page(&self, rect: RectTwip) -> RectTwip {
        self.text.to_page(rect)
    }

    /// A part of the page as the text sees it.
    pub(crate) fn off_page(&self, rect: RectTwip) -> RectTwip {
        let from = self.text.off_page(PointTwip {
            x: rect.x,
            y: rect.y,
        });
        let to = self.text.off_page(PointTwip {
            x: rect.right(),
            y: rect.bottom(),
        });
        let (x, y) = (from.x.min(to.x), from.y.min(to.y));
        RectTwip::new(x, y, from.x.max(to.x) - x, from.y.max(to.y) - y)
    }

    /// The text of the page with these lines.
    pub(crate) fn text(&self, lines: Vec<crate::PlacedLine>) -> PlacedText {
        PlacedText {
            lines,
            ..self.text.clone()
        }
    }

    /// Text that is turned itself within the text of the page.
    pub(crate) fn turn_inner(&self, inner: PlacedText) -> PlacedText {
        let (frame, transform) = self.text.turned(inner.frame, inner.transform);
        let (dx, dy) = (frame.x - inner.frame.x, frame.y - inner.frame.y);
        let lines = inner.lines.into_iter().map(|l| crate::PlacedLine {
            x: l.x + dx,
            y: l.y + dy,
            ..l
        });
        PlacedText {
            float_id: inner.float_id,
            frame,
            transform,
            lines: lines.collect(),
        }
    }

    /// Where a table is on the page. Its rows and columns cannot be dragged there.
    pub(crate) fn turn_table(&self, mut slice: PlacedTableSlice) -> PlacedTableSlice {
        let rect = self.to_page(RectTwip::new(slice.x, slice.y, slice.width, slice.height));
        (slice.x, slice.y) = (rect.x, rect.y);
        (slice.width, slice.height) = (rect.width, rect.height);
        for cell in &mut slice.cells {
            cell.rect = self.to_page(cell.rect);
        }
        for edge in &mut slice.bare {
            for (x, y) in [&mut edge.from, &mut edge.to] {
                let at = self.to_page(RectTwip::new(*x, *y, Twip::ZERO, Twip::ZERO));
                (*x, *y) = (at.x, at.y);
            }
        }
        slice.col_widths.clear();
        slice.row_heights.clear();
        slice
    }

    /// Turns what is drawn from `from` on.
    pub(crate) fn turn_drawing(&self, commands: &mut Vec<DrawCommand>, from: usize) {
        let drawn = commands.split_off(from);
        if drawn.is_empty() {
            return;
        }
        commands.push(DrawCommand::PushTransform {
            frame: self.text.frame,
            transform: self.text.transform,
        });
        if self.upright {
            for command in drawn {
                stand_up(command, self.text.transform, commands);
            }
        } else {
            commands.extend(drawn);
        }
        commands.push(DrawCommand::PopTransform);
    }
}

/// Turns the Asian characters of horizontal text that is drawn from `from` on.
pub(crate) fn turn_asian(section: &SectionProps, commands: &mut Vec<DrawCommand>, from: usize) {
    if section.text_direction == D::AsianTurned {
        let right = i64::from(90 * ObjectTransform::UNITS_PER_DEGREE);
        let turned = ObjectTransform::default().with_rotation(right);
        for command in commands.split_off(from) {
            stand_up(command, turned, commands);
        }
    }
}

/// Characters that lie with the line: brackets, dashes and long vowels.
const LYING: &str =
    "〈〉《》「」『』【】〔〕〖〗〘〙〜〝〞〟゠ー（）［］｛｝｟｠｢｣：；＝～－｜…‥―—";
/// Signs in the lower left corner of their room, which are in the upper right one here.
const CORNER: &str = "、。，．";

/// Draws the wide characters of a run so that they stand upright.
fn stand_up(command: DrawCommand, turned: ObjectTransform, out: &mut Vec<DrawCommand>) {
    let DrawCommand::DrawGlyphRun {
        font_id,
        font_size,
        origin_x,
        baseline_y,
        color,
        text,
        scale,
        glyphs,
        shaped,
    } = command
    else {
        out.push(command);
        return;
    };
    let run = |text: String, glyphs: Vec<PositionedGlyph>, x: Twip, y: Twip, shaped| {
        DrawCommand::DrawGlyphRun {
            font_id,
            font_size,
            origin_x: x,
            baseline_y: y,
            color,
            text,
            scale,
            glyphs,
            shaped,
        }
    };
    let chars: Vec<char> = text.chars().collect();
    let stands = |c: char| is_wide(c) && !LYING.contains(c);
    if chars.len() != glyphs.len() || !chars.iter().any(|c| stands(*c) || is_hangul(*c)) {
        out.push(run(text, glyphs, origin_x, baseline_y, shaped));
        return;
    }
    let back = ObjectTransform::default().with_rotation(-i64::from(turned.rotation));
    let size = font_size.to_twip();
    let mut rest: (String, Vec<PositionedGlyph>) = Default::default();
    for (c, glyph) in chars.into_iter().zip(glyphs) {
        if !stands(c) && !is_hangul(c) {
            rest.0.push(c);
            rest.1.push(glyph);
            continue;
        }
        if !rest.1.is_empty() {
            let (text, glyphs) = std::mem::take(&mut rest);
            out.push(run(text, glyphs, origin_x, baseline_y, Vec::new()));
        }
        // The room of the character is a square around the middle of the line.
        let x = origin_x + glyph.x_offset;
        let above = Twip(size.0 * 88 / 100);
        let frame = RectTwip::new(
            x + Twip((glyph.advance.0 - size.0) / 2),
            baseline_y + glyph.y_offset - above,
            size,
            size,
        );
        let corner = if CORNER.contains(c) {
            Twip(size.0 * 6 / 10)
        } else {
            Twip::ZERO
        };
        out.push(DrawCommand::PushTransform {
            frame,
            transform: back,
        });
        let upright = PositionedGlyph {
            x_offset: Twip::ZERO,
            y_offset: Twip::ZERO,
            ..glyph
        };
        out.push(run(
            c.to_string(),
            vec![upright],
            frame.x + corner,
            frame.y + above - corner,
            Vec::new(),
        ));
        out.push(DrawCommand::PopTransform);
    }
    if !rest.1.is_empty() {
        out.push(run(rest.0, rest.1, origin_x, baseline_y, Vec::new()));
    }
}

fn is_hangul(c: char) -> bool {
    matches!(c, '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' | '\u{AC00}'..='\u{D7A3}')
}
