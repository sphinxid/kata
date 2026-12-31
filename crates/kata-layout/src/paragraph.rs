use std::sync::Arc;

use kata_model::{
    Alignment, AsianRules, ChangeLook, ChangeShown, CompatFlags, Document, ImageCrop, InlineKind,
    LetterPlace, LineSpacing, MathAlign, NumAlign, NumFmt, NumFollow, ObjectTransform, Paragraph,
    PictureFormat, ResolvedParagraphProps, ResolvedRunProps, TabAlignment, TabLeader, TabStop,
    UnderlineStyle, VerticalAlign, format_number,
};
use kata_primitives::{Color, HalfPt, NodeId, RectTwip, Twip};
use serde::{Deserialize, Serialize};
use unicode_bidi::BidiInfo;
use unicode_linebreak::linebreaks;

use crate::display::{PathOp, PositionedGlyph};
use crate::fonts::{FontDatabase, FontId, LoadedFont};
use crate::math::{LaidOutMathBox, MathLayouter, MathPlace};
use crate::objects::{EMU_PER_TWIP, to_op};
use crate::shaping::{self, Cluster, Piece, ShapedGlyph, Way, is_attached, is_complex, way};
use crate::symbols;

/// Horizontal exclusion rectangle on a page (relative to body content origin) produced by floating objects.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ExclusionZone {
    pub rect: RectTwip,
    /// When `true` (`WrapMode::TopAndBottom`), lines skip the entire vertical band instead of narrowing.
    pub top_and_bottom_only: bool,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct FieldEvalContext {
    pub page_number: u32,
    pub total_pages: u32,
    pub format: NumFmt,
}

/// The number or bullet in front of a list item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListMarker {
    pub text: String,
    pub x: Twip,
    pub font_id: FontId,
    pub props: ResolvedRunProps,
    pub glyphs: Vec<PositionedGlyph>,
}

impl ListMarker {
    fn width(&self) -> Twip {
        self.glyphs
            .last()
            .map_or(Twip::ZERO, |g| g.x_offset + g.advance)
    }

    fn new(text: &str, x: Twip, props: ResolvedRunProps, fonts: &FontDatabase) -> Self {
        // Word writes bullets as codes of its symbol fonts.
        let missing = fonts.lacks_signs(&props.font_family);
        let text: String = text
            .chars()
            .map(|c| match c {
                c if missing => symbols::in_unicode(&props.font_family, c).unwrap_or(c),
                '\u{F0B7}' => '•',
                '\u{F0A7}' => '▪',
                '\u{F0D8}' => '➢',
                '\u{F0FC}' => '✓',
                '\u{F076}' => '❖',
                '\u{F0A8}' | '\u{F06F}' => '□',
                c => c,
            })
            .collect();
        let (bold, italic) = (props.bold, props.italic);
        let own = fonts.resolve_font(&props.font_family, bold, italic);
        // One font for all of it: the first that a character needs instead of its own.
        let font_id = text
            .chars()
            .map(|c| {
                fonts
                    .measure_char_with_fallback(own, bold, italic, props.size, c)
                    .0
            })
            .find(|id| *id != own)
            .unwrap_or(own);
        let mut x_offset = Twip::ZERO;
        let glyphs = text
            .char_indices()
            .map(|(i, c)| {
                let (glyph_id, advance) = fonts.measure_char(font_id, props.size, c);
                let glyph = PositionedGlyph {
                    glyph_id,
                    x_offset,
                    y_offset: Twip::ZERO,
                    advance,
                    byte_start: i,
                    byte_end: i + c.len_utf8(),
                };
                x_offset += advance;
                glyph
            })
            .collect();
        Self {
            text,
            x,
            font_id,
            props,
            glyphs,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineImage {
    pub media_id: String,
    /// Left edge of the space reserved on the line, i.e. of the *rotated* bounds.
    pub x: Twip,
    /// Unrotated size.
    pub width: Twip,
    pub height: Twip,
    pub crop: ImageCrop,
    #[serde(default)]
    pub transform: ObjectTransform,
    #[serde(default)]
    pub format: Box<PictureFormat>,
    pub byte_start: usize,
}

impl LineImage {
    pub fn bounds(&self) -> (Twip, Twip) {
        self.transform.bounds(self.width, self.height)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineSpan {
    pub font_id: FontId,
    pub props: ResolvedRunProps,
    pub x: Twip,
    pub width: Twip,
    pub text: String,
    pub glyphs: Vec<PositionedGlyph>,
    /// What is drawn instead of `glyphs` if letters depend on their neighbours. `glyphs` then only
    /// tell the room of the characters.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shaped: Vec<ShapedGlyph>,
    pub byte_start: usize,
    pub byte_end: usize,
    pub is_tab_leader: Option<TabLeader>,
    pub is_rtl: bool,
    /// Outlines of the glyphs from the start of the baseline, for text with effects.
    #[serde(default)]
    pub outline: Vec<PathOp>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineMathBox {
    pub x: Twip,
    pub display: bool,
    pub byte_start: usize,
    pub math: LaidOutMathBox,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineBox {
    pub para_id: NodeId,
    pub line_index: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    pub x_start: Twip,
    pub width: Twip,
    pub content_width: Twip,
    /// Where the text has to end, whatever its alignment.
    #[serde(default)]
    pub right_edge: Twip,
    pub height: Twip,
    pub baseline: Twip,
    /// Part of `height` that is skipped as an object is there.
    #[serde(default)]
    pub gap_above: Twip,
    /// Parts of `height` that keep the text away from the border above and below the paragraph.
    #[serde(default)]
    pub space_above: Twip,
    #[serde(default)]
    pub space_below: Twip,
    pub clip_vertically: bool,
    pub ended_with_soft_break: bool,
    pub ended_with_page_break: bool,
    /// The page break is only one to the next column.
    #[serde(default)]
    pub ended_with_column_break: bool,
    pub is_last_line: bool,
    pub has_revision: bool,
    pub footnote_refs: Vec<u32>,
    pub images: Vec<LineImage>,
    pub math_boxes: Vec<LineMathBox>,
    pub list_marker: Option<ListMarker>,
    pub spans: Vec<LineSpan>,
}

impl LineBox {
    /// Turns text without a colour of its own white where what lies behind it is dark.
    pub(crate) fn stand_out(&mut self, behind: Option<Color>) {
        let marker = self.list_marker.iter_mut().map(|m| &mut m.props);
        for props in self.spans.iter_mut().map(|s| &mut s.props).chain(marker) {
            if let Some(color) = props.shading.or(behind) {
                props.stand_out(color);
            }
        }
    }

    pub fn plain_text(&self) -> String {
        let mut s = String::new();
        for sp in &self.spans {
            if sp.is_tab_leader.is_none() {
                s.push_str(&sp.text);
            }
        }
        s
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaidOutParagraph {
    pub para_id: NodeId,
    pub available_width: Twip,
    pub resolved_ppr: ResolvedParagraphProps,
    pub lines: Vec<Arc<LineBox>>,
}

/// Marks the end of a column in [`Atom::ch`].
const COLUMN_BREAK: char = '\x0e';

#[derive(Clone)]
struct Atom {
    byte_start: usize,
    byte_end: usize,
    ch: char,
    glyph_id: u32,
    advance: Twip,
    inline_height: Twip,
    font_id: FontId,
    props: ResolvedRunProps,
    is_tab: bool,
    is_soft_break: bool,
    is_page_break: bool,
    is_space: bool,
    is_soft_hyphen: bool,
    can_break_after: bool,
    has_revision: bool,
    footnote_ref: Option<u32>,
    image: Option<LineImage>,
    /// `Some` with its alignment for equations in lines of their own.
    math: Option<(LaidOutMathBox, Option<MathAlign>)>,
    /// Glyphs for this character and the ones after it that are `joined`.
    cluster: Option<Arc<Cluster>>,
    /// Shown together with the character before.
    joined: bool,
}

pub struct ParagraphLayouter;

impl ParagraphLayouter {
    pub fn layout_paragraph(
        doc: &Document,
        para: &Paragraph,
        fonts: &FontDatabase,
        available_width: Twip,
        default_tab_stop: Twip,
    ) -> LaidOutParagraph {
        Self::layout_paragraph_full(
            doc,
            para,
            fonts,
            available_width,
            default_tab_stop,
            None,
            &[],
            Twip::ZERO,
            FieldEvalContext::default(),
        )
    }

    /// Lays out a paragraph of a footnote or endnote. The first one starts with the number.
    pub fn layout_note_paragraph(
        doc: &Document,
        para: &Paragraph,
        fonts: &FontDatabase,
        available_width: Twip,
        label: Option<&str>,
    ) -> LaidOutParagraph {
        let tabs = doc.settings.default_tab_stop;
        let Some(label) = label else {
            return Self::layout_paragraph(doc, para, fonts, available_width, tabs);
        };
        let room = Twip(100 + 80 * label.chars().count() as i32);
        let mut laid = Self::layout_paragraph_full(
            doc,
            para,
            fonts,
            available_width,
            tabs,
            Some((label.to_string(), room, room)),
            &[],
            Twip::ZERO,
            FieldEvalContext::default(),
        );
        if let Some(marker) = laid
            .lines
            .first_mut()
            .and_then(|l| Arc::make_mut(l).list_marker.as_mut())
        {
            let mut props = marker.props.clone();
            props.vertical_align = VerticalAlign::Superscript;
            let shift = script_shift(&props);
            props.size = script_size(&props);
            *marker = ListMarker::new(label, marker.x, props, fonts);
            for glyph in &mut marker.glyphs {
                glyph.y_offset = shift;
            }
        }
        laid
    }

    #[allow(clippy::too_many_arguments)]
    pub fn layout_paragraph_full(
        doc: &Document,
        para: &Paragraph,
        fonts: &FontDatabase,
        available_width: Twip,
        default_tab_stop: Twip,
        list_marker: Option<(String, Twip, Twip)>,
        exclusions: &[ExclusionZone],
        start_y_rel: Twip,
        field_ctx: FieldEvalContext,
    ) -> LaidOutParagraph {
        let mut laid = Self::layout_lines(
            doc,
            para,
            fonts,
            available_width,
            default_tab_stop,
            list_marker,
            exclusions,
            start_y_rel,
            field_ctx,
        );
        let behind = laid.resolved_ppr.shading;
        for line in &mut laid.lines {
            Arc::make_mut(line).stand_out(behind);
        }
        laid
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_lines(
        doc: &Document,
        para: &Paragraph,
        fonts: &FontDatabase,
        available_width: Twip,
        default_tab_stop: Twip,
        list_marker: Option<(String, Twip, Twip)>,
        exclusions: &[ExclusionZone],
        start_y_rel: Twip,
        field_ctx: FieldEvalContext,
    ) -> LaidOutParagraph {
        let mut resolved_ppr = doc.resolve_paragraph_props(para.id).unwrap_or_default();
        let compat = doc.settings.compat;

        // Apply list level indents when paragraph carries a list marker (`TC-STY-006`)
        let mut text_start = None;
        let marker_info = list_marker.map(|(marker_text, lvl_indent, lvl_hanging)| {
            if para.props.indent_left.is_none() {
                resolved_ppr.indent_left = lvl_indent;
            }
            if para.props.first_line_indent.is_none() {
                resolved_ppr.first_line_indent = -lvl_hanging;
            }
            // Bullets and numbers look like the text they belong to.
            let own = para.runs.first().map(|r| r.props.clone());
            let mut own = kata_model::RunProps {
                underline: None,
                highlight: None,
                ..own.unwrap_or_default()
            };
            // The mark at the end of the paragraph and the list itself have their say.
            if let Some(mark) = &para.props.rpr_mark {
                own.apply_delta(mark);
            }
            let level = resolved_ppr
                .list_ref
                .and_then(|l| doc.numbering.get_level(l));
            if let Some(level) = level {
                own.apply_delta(&level.props);
            }
            let props = doc.resolve_run_props(para.id, &own).unwrap_or_else(|| {
                doc.styles
                    .resolve_run_props(&para.props, &own, doc.cell_text(para.id), &doc.theme)
            });
            let x = (resolved_ppr.indent_left + resolved_ppr.first_line_indent).max_zero();
            let mut marker = ListMarker::new(&marker_text, x, props, fonts);
            if let Some(level) = level {
                let wide = marker.width();
                marker.x = match level.align {
                    NumAlign::Left => x,
                    NumAlign::Center => (x - Twip(wide.0 / 2)).max_zero(),
                    NumAlign::Right => (x - wide).max_zero(),
                };
                let end = marker.x + wide;
                let start = match level.follow {
                    NumFollow::Tab if end <= resolved_ppr.indent_left => None,
                    // A number that is too long for its place moves the text to the next stop.
                    NumFollow::Tab => {
                        let (stop, _) =
                            resolve_next_tab_stop(end, &resolved_ppr.tabs, default_tab_stop);
                        Some(stop)
                    }
                    NumFollow::Space => {
                        let size = marker.props.size;
                        Some(end + fonts.measure_char(marker.font_id, size, ' ').1)
                    }
                    NumFollow::Nothing => Some(end),
                };
                text_start = start;
            }
            marker
        });

        if resolved_ppr.first_line_indent < Twip::ZERO {
            // With a hanging indent, a tab after the number goes to where the text starts.
            let position = resolved_ppr.indent_left;
            if position > Twip::ZERO && !resolved_ppr.tabs.iter().any(|t| t.position == position) {
                resolved_ppr.tabs.push(TabStop {
                    position,
                    alignment: TabAlignment::Left,
                    leader: TabLeader::None,
                });
            }
        }
        resolved_ppr.tabs.sort_by_key(|t| t.position);

        let room = available_width - resolved_ppr.indent_left - resolved_ppr.indent_right;
        let room = room.max(Twip(720));
        let mut atoms = build_atoms(doc, para, fonts, room, field_ctx);
        let asian = resolved_ppr.asian;
        let has_asian = arrange_asian(&mut atoms, asian);
        let hyphens = doc.settings.hyphenation;
        let divides = hyphens.automatic && !resolved_ppr.no_hyphenation;
        // Lines in a row that end with a hyphen.
        let mut hyphenated = 0_u16;
        let left_indent = resolved_ppr.indent_left;
        let right_indent = resolved_ppr.indent_right;
        let first_line_delta = resolved_ppr.first_line_indent;

        if atoms.is_empty() {
            let base_rpr = doc
                .resolve_run_props(para.id, &kata_model::RunProps::default())
                .unwrap_or_else(|| {
                    doc.styles.resolve_run_props(
                        &para.props,
                        &kata_model::RunProps::default(),
                        None,
                        &doc.theme,
                    )
                });
            let font_id = fonts.resolve_font(&base_rpr.font_family, base_rpr.bold, base_rpr.italic);
            let (asc, _desc, natural_h) = fonts.line_metrics_twips(font_id, base_rpr.size);
            let (height, baseline, clip) =
                compute_line_height(resolved_ppr.line_spacing, natural_h, asc);
            let line_x = (left_indent + first_line_delta).max_zero();
            let line_w = (available_width - line_x - right_indent).max(Twip(20));
            let (gap, line_x, line_w) =
                constrain_line_by_exclusions(line_x, line_w, start_y_rel, height, exclusions);
            let mut lines = vec![LineBox {
                para_id: para.id,
                line_index: 0,
                byte_start: 0,
                byte_end: 0,
                x_start: line_x,
                width: line_w,
                content_width: Twip::ZERO,
                right_edge: line_x + line_w,
                height,
                baseline,
                gap_above: Twip::ZERO,
                space_above: Twip::ZERO,
                space_below: Twip::ZERO,
                clip_vertically: clip,
                ended_with_soft_break: false,
                ended_with_page_break: false,
                ended_with_column_break: false,
                is_last_line: true,
                has_revision: false,
                footnote_refs: Vec::new(),
                images: Vec::new(),
                math_boxes: Vec::new(),
                list_marker: marker_info,
                spans: Vec::new(),
            }];
            skip_gap(&mut lines[0], gap);
            add_border_space(&mut lines, &resolved_ppr);
            return LaidOutParagraph {
                para_id: para.id,
                available_width,
                resolved_ppr,
                lines: lines.into_iter().map(Arc::new).collect(),
            };
        }

        let mut lines: Vec<LineBox> = Vec::new();
        let mut idx = 0_usize;
        let mut cur_y_rel = start_y_rel;

        while idx < atoms.len() {
            let line_index = lines.len();
            let base_line_x = if line_index == 0 {
                if marker_info.is_some() {
                    text_start.unwrap_or(left_indent).max_zero()
                } else {
                    (left_indent + first_line_delta).max_zero()
                }
            } else {
                left_indent.max_zero()
            };
            let base_max_w = (available_width - base_line_x - right_indent).max(Twip(20));

            // Apply floating object exclusion zones at `cur_y_rel` (`TC-OBJ-002`)
            let first = &atoms[idx];
            let natural = fonts.line_metrics_twips(first.font_id, first.props.size).2;
            let (gap, line_x, max_line_w) = constrain_line_by_exclusions(
                base_line_x,
                base_max_w,
                cur_y_rel,
                natural.max(first.inline_height),
                exclusions,
            );

            let line_start_idx = idx;
            let narrow = has_asian && asian.is_narrow_at_start(atoms[idx].ch);
            if narrow {
                atoms[idx].advance = Twip(atoms[idx].advance.0 / 2);
            }
            let mut hanging = Twip::ZERO;
            let mut cur_x = Twip::ZERO;
            let mut last_break_end: Option<usize> = None;
            let mut aligned: Option<AlignedText> = None;
            let mut ended_soft_break = false;
            let mut ended_page_break = false;
            let mut width_at_break = Twip::ZERO;
            let mut divided = false;

            while idx < atoms.len() {
                let atom = &atoms[idx];
                if atom.is_page_break {
                    ended_page_break = true;
                    idx += 1;
                    break;
                }
                if atom.is_soft_break {
                    ended_soft_break = true;
                    idx += 1;
                    break;
                }

                let (next_x, limit) = if atom.is_tab {
                    let abs_x = line_x + cur_x;
                    let (stop, tab) =
                        resolve_next_tab_stop(abs_x, &resolved_ppr.tabs, default_tab_stop);
                    let mut stop = stop - line_x;
                    // A stop beyond the margin takes the text to the margin.
                    if tab.is_some_and(|t| t.alignment == TabAlignment::Left) && cur_x < max_line_w
                    {
                        stop = stop.min(max_line_w);
                    }
                    let kind = tab.map_or(TabAlignment::Left, |t| t.alignment);
                    let shares_room = matches!(
                        kind,
                        TabAlignment::Right | TabAlignment::Center | TabAlignment::Decimal
                    );
                    aligned = shares_room.then_some(AlignedText {
                        kind,
                        from: cur_x,
                        stop,
                        before: Twip::ZERO,
                        after: Twip::ZERO,
                    });
                    let limit = if shares_room {
                        max_line_w.max(stop)
                    } else {
                        max_line_w
                    };
                    (stop.max(cur_x + Twip(20)), limit)
                } else if let Some(text) = &mut aligned {
                    text.add(atom);
                    // A tab stop may lie beyond the margin.
                    (text.end(), max_line_w.max(text.stop))
                } else {
                    (cur_x + atom.advance, max_line_w)
                };

                // The room to the next character does not count at the end of a line.
                let room = asian_room(&atoms, idx, asian).filter(|_| has_asian);
                let fits = next_x - room.unwrap_or_default() <= limit;
                if !fits
                    && has_asian
                    && asian.may_hang(atom.ch)
                    && aligned.is_none()
                    && next_x - atom.advance <= limit
                {
                    hanging = atom.advance;
                    idx += 1;
                    ended_soft_break = atoms.get(idx).is_some_and(|a| a.is_soft_break);
                    idx += usize::from(ended_soft_break);
                    break;
                }
                if !atom.is_space && !fits && idx > line_start_idx {
                    let from = last_break_end.unwrap_or(line_start_idx);
                    let free = limit - width_at_break;
                    let may = hyphens.limit == 0 || hyphenated < hyphens.limit;
                    let point = (divides && may && aligned.is_none() && free > hyphens.zone)
                        .then(|| division_point(&atoms, from, free, hyphens.capitals, fonts))
                        .flatten();
                    if let Some(point) = point {
                        atoms.insert(point, hyphen_atom(&atoms[point - 1], fonts));
                        idx = point + 1;
                        divided = true;
                    } else if atoms[idx].is_tab {
                        // The tab itself starts the next line.
                    } else if let Some(brk) = last_break_end {
                        idx = brk;
                    } else {
                        // Letters that are shown together stay together.
                        while idx > line_start_idx && atoms[idx].joined {
                            idx -= 1;
                        }
                    }
                    break;
                }

                cur_x = next_x;
                idx += 1;

                if atom.can_break_after || atom.is_soft_hyphen {
                    last_break_end = Some(idx);
                    width_at_break = cur_x;
                }
            }
            hyphenated = if divided { hyphenated + 1 } else { 0 };

            if idx == line_start_idx {
                idx += 1;
                while atoms.get(idx).is_some_and(|a| a.joined) {
                    idx += 1;
                }
            }

            let is_last_line = idx >= atoms.len() && !ended_soft_break && !ended_page_break;
            let mut own = Vec::new();
            let slice = if has_asian {
                own.extend_from_slice(&atoms[line_start_idx..idx]);
                if let (Some(last), Some(room)) =
                    (own.last_mut(), asian_room(&atoms, idx - 1, asian))
                {
                    last.advance -= room;
                }
                own.as_slice()
            } else {
                &atoms[line_start_idx..idx]
            };
            let mut line_box = finalize_line(
                para.id,
                line_index,
                slice,
                line_x,
                max_line_w + hanging,
                &resolved_ppr,
                default_tab_stop,
                compat,
                fonts,
                ended_soft_break,
                ended_page_break,
                is_last_line,
            );
            line_box.width -= hanging;
            line_box.right_edge -= hanging;
            if narrow && let Some(span) = line_box.spans.first_mut() {
                // The bracket is in the right half of its glyph.
                if let Some(glyph) = span.glyphs.first_mut() {
                    glyph.x_offset -= glyph.advance;
                }
            }
            if line_index == 0 {
                line_box.list_marker.clone_from(&marker_info);
            }
            skip_gap(&mut line_box, gap);
            cur_y_rel += line_box.height;
            lines.push(line_box);

            // The end of a paragraph stays on the page of a page break before it, as in Word.
            let goes_on = ended_soft_break
                || (ended_page_break && atoms.last().is_some_and(|a| a.ch == COLUMN_BREAK));
            if idx == atoms.len() && goes_on {
                let last_atom = &atoms[atoms.len() - 1];
                let (asc, _desc, nat_h) =
                    fonts.line_metrics_twips(last_atom.font_id, last_atom.props.size);
                let (height, baseline, clip) =
                    compute_line_height(resolved_ppr.line_spacing, nat_h, asc);
                let next_x = left_indent.max_zero();
                let next_w = (available_width - next_x - right_indent).max(Twip(20));
                lines.push(LineBox {
                    para_id: para.id,
                    line_index: lines.len(),
                    byte_start: last_atom.byte_end,
                    byte_end: last_atom.byte_end,
                    x_start: next_x,
                    width: next_w,
                    content_width: Twip::ZERO,
                    right_edge: next_x + next_w,
                    height,
                    baseline,
                    gap_above: Twip::ZERO,
                    space_above: Twip::ZERO,
                    space_below: Twip::ZERO,
                    clip_vertically: clip,
                    ended_with_soft_break: false,
                    ended_with_page_break: false,
                    ended_with_column_break: false,
                    is_last_line: true,
                    has_revision: false,
                    footnote_refs: Vec::new(),
                    images: Vec::new(),
                    math_boxes: Vec::new(),
                    list_marker: None,
                    spans: Vec::new(),
                });
            }
        }

        add_border_space(&mut lines, &resolved_ppr);
        if para.revision.before.is_some() {
            for l in &mut lines {
                l.has_revision = true;
            }
        }
        if let Some(line) = lines.last_mut() {
            line.has_revision |= para.revision.mark.is_some();
        }
        LaidOutParagraph {
            para_id: para.id,
            available_width,
            resolved_ppr,
            lines: lines.into_iter().map(Arc::new).collect(),
        }
    }
}

/// Makes room between the text and the lines above and below the paragraph.
/// Room between ideographs and other letters, in parts of the size of the text.
const ROOM_SHARE: i32 = 4;

fn asian_room(atoms: &[Atom], n: usize, rules: AsianRules) -> Option<Twip> {
    let (atom, next) = (&atoms[n], atoms.get(n + 1)?);
    let is_text = |a: &Atom| a.image.is_none() && a.math.is_none() && a.footnote_ref.is_none();
    let has = is_text(atom) && is_text(next) && rules.has_room(atom.ch, next.ch);
    has.then(|| Twip(atom.props.size.to_twip().0 / ROOM_SHARE))
}

/// Says where lines with Chinese, Japanese and Korean text may break. Returns whether there is
/// anything that follows these rules.
fn arrange_asian(atoms: &mut [Atom], rules: AsianRules) -> bool {
    if rules.whole_words && !atoms.iter().any(|a| !a.ch.is_ascii() && a.ch >= '\u{1100}') {
        return false;
    }
    for n in 0..atoms.len().saturating_sub(1) {
        let next = &atoms[n + 1];
        let plain = |a: &Atom| {
            a.image.is_none() && a.math.is_none() && !a.is_soft_break && !a.is_page_break
        };
        if plain(&atoms[n]) && plain(next) && !next.is_tab && !atoms[n].is_tab {
            let may = rules.may_break(atoms[n].ch, next.ch);
            if let Some(may) = may {
                atoms[n].can_break_after = may && !next.joined;
            }
        }
        if let Some(room) = asian_room(atoms, n, rules) {
            atoms[n].advance += room;
        }
    }
    true
}

/// Whether a line gets longer after a character that is not a space.
fn spreads(slice: &[Atom], n: usize) -> bool {
    let wide = kata_model::is_wide(slice[n].ch);
    let next = slice
        .get(n + 1)
        .filter(|next| !next.joined && !next.is_space);
    wide && next.is_some() || next.is_some_and(|next| kata_model::is_wide(next.ch))
}

fn add_border_space(lines: &mut [LineBox], props: &ResolvedParagraphProps) {
    let Some(borders) = &props.borders else {
        return;
    };
    let space = |border: &Option<kata_model::BorderSpec>| {
        border
            .as_ref()
            .filter(|b| b.style != kata_model::BorderStyle::None)
            .map_or(0, |b| b.space_pt.min(31))
    };
    let (above, below) = (space(&borders.top), space(&borders.bottom));
    // Word puts one frame around neighbouring paragraphs with the same frame. The small distances
    // usual there would add up here, where each paragraph has its own.
    if borders.top.is_some() && borders.bottom.is_some() && above.max(below) <= 4 {
        return;
    }
    if let Some(first) = lines.first_mut() {
        first.space_above = Twip::from_pt(i32::from(above));
        first.height += first.space_above;
        first.baseline += first.space_above;
    }
    if let Some(last) = lines.last_mut() {
        last.space_below = Twip::from_pt(i32::from(below));
        last.height += last.space_below;
    }
}

/// Moves the text of a line down, below an object.
fn skip_gap(line: &mut LineBox, gap: Twip) {
    line.gap_above = gap;
    line.height += gap;
    line.baseline += gap;
}

/// Where a line fits next to or below the objects text goes around (`TC-OBJ-002`): how far down it
/// has to move, where it starts and how wide it is.
fn constrain_line_by_exclusions(
    base_x: Twip,
    base_w: Twip,
    y: Twip,
    height: Twip,
    exclusions: &[ExclusionZone],
) -> (Twip, Twip, Twip) {
    /// Less room than this next to an object is left empty.
    const NARROWEST: Twip = Twip(720);
    let base_right = base_x + base_w;
    let mut top = y;
    // Every round goes below one of them.
    for _ in 0..=exclusions.len() {
        let mut left = base_x;
        let mut right = base_right;
        let mut below: Option<Twip> = None;
        for ex in exclusions {
            let beside = ex.rect.right() <= left || ex.rect.x >= right;
            if beside || top >= ex.rect.bottom() || top + height <= ex.rect.y {
                continue;
            }
            let end = ex.rect.bottom();
            below = Some(below.map_or(end, |b| b.min(end)));
            if ex.top_and_bottom_only {
                right = left;
                continue;
            }
            // The wider side takes the text.
            let left_space = (ex.rect.x - left).max_zero();
            let right_space = (right - ex.rect.right()).max_zero();
            if right_space >= left_space {
                left = ex.rect.right().max(left);
            } else {
                right = ex.rect.x.min(right);
            }
        }
        match below {
            Some(below) if right - left < NARROWEST.min(base_w) => top = below,
            _ => return (top - y, left, right - left),
        }
    }
    (top - y, base_x, base_w)
}

/// Where the word that starts at `from` can be divided so that its first part and a hyphen fit
/// into `room`.
fn division_point(
    atoms: &[Atom],
    from: usize,
    room: Twip,
    capitals: bool,
    fonts: &FontDatabase,
) -> Option<usize> {
    let is_letter = |a: &Atom| a.ch.is_alphabetic() || matches!(a.ch, '\'' | '\u{2019}');
    let start = from + atoms[from..].iter().position(|a| a.ch.is_alphabetic())?;
    if atoms[from..start].iter().any(|a| a.is_space || a.is_tab) {
        return None;
    }
    let count = atoms[start..].iter().take_while(|a| is_letter(a)).count();
    let word: String = atoms[start..start + count].iter().map(|a| a.ch).collect();
    if !capitals && !word.chars().any(char::is_lowercase) {
        return None;
    }
    let first = &atoms[start];
    let hyphen = fonts.measure_char(first.font_id, first.props.size, '-').1;
    let points = crate::hyphenation::divide(&word, &first.props.lang);
    points.into_iter().rev().find_map(|at| {
        let letters = word[..at].chars().count();
        let point = start + letters;
        let wide = atoms[from..point]
            .iter()
            .fold(hyphen, |sum, a| sum + a.advance);
        // Emoji and the like are more than one letter.
        let joined = atoms
            .get(point)
            .is_some_and(|a| a.joined || a.byte_start == a.byte_end);
        (wide <= room && !joined).then_some(point)
    })
}

/// The hyphen at the end of a line that divides a word.
fn hyphen_atom(before: &Atom, fonts: &FontDatabase) -> Atom {
    let advance = fonts.measure_char(before.font_id, before.props.size, '-').1;
    Atom {
        byte_start: before.byte_end,
        byte_end: before.byte_end,
        ch: '-',
        glyph_id: 0,
        advance,
        is_soft_hyphen: true,
        can_break_after: true,
        cluster: None,
        joined: false,
        ..before.clone()
    }
}

fn build_atoms(
    doc: &Document,
    para: &Paragraph,
    fonts: &FontDatabase,
    room: Twip,
    field_ctx: FieldEvalContext,
) -> Vec<Atom> {
    let full_text = para.plain_text();
    let mut break_offsets = std::collections::BTreeSet::new();
    for (pos, _) in linebreaks(&full_text) {
        break_offsets.insert(pos);
    }
    break_offsets.extend(shaping::unspaced_word_breaks(&full_text));

    let mut atoms = Vec::new();
    let mut byte_cursor = 0_usize;
    // Whether the letters before are Arabic
    let mut after_arabic = false;

    for run in &para.runs {
        let run_len = run.logical_len();

        // Filter & style Track Changes runs strictly per Word's 4 Markup Display Modes (`TC-REV-002`)
        let mut has_rev = false;
        let mut effective_rpr = run.props.clone();
        let mut change_look = None;
        if let Some(rev) = &run.revision {
            has_rev = true;
            if doc.hides(rev) {
                byte_cursor += run_len;
                continue;
            }
            match doc.change_shown(rev) {
                ChangeShown::Marked => {
                    change_look = Some(doc.change_view.look(rev.kind, &rev.meta.author));
                }
                ChangeShown::After => {}
                ChangeShown::Before => {
                    if let Some(orig) = rev.layers().filter_map(|r| r.prev_props.as_ref()).last() {
                        effective_rpr = (**orig).clone();
                    }
                }
            }
        }

        let mut resolved = doc
            .resolve_run_props(para.id, &effective_rpr)
            .unwrap_or_else(|| {
                doc.styles.resolve_run_props(
                    &para.props,
                    &effective_rpr,
                    doc.cell_text(para.id),
                    &doc.theme,
                )
            });
        if let Some((look, color)) = change_look {
            show_change(&mut resolved, look, color);
        }

        let font_id = fonts.resolve_font(&resolved.font_family, resolved.bold, resolved.italic);
        let effective_size = script_size(&resolved);

        // Small letters turn into smaller capitals.
        let small_capital = (resolved.small_caps && !resolved.all_caps).then(|| {
            let mut props = resolved.clone();
            props.size = kata_primitives::HalfPt((resolved.size.0 * 4 / 5).max(2));
            props
        });

        match &run.content {
            InlineKind::Text(s) => {
                let chars_vec: Vec<(usize, char)> = s.char_indices().collect();
                let signs = fonts.lacks_signs(&resolved.font_family);
                for (pos_i, &(local_idx, ch)) in chars_vec.iter().enumerate() {
                    let b_start = byte_cursor + local_idx;
                    let b_end = b_start + ch.len_utf8();
                    let is_shy = ch == '\u{00AD}';
                    let small = small_capital.as_ref().filter(|_| ch.is_lowercase());
                    let size = small.map_or(effective_size, script_size);
                    let sign = signs.then(|| symbols::in_unicode(&resolved.font_family, ch));
                    let display_ch = if let Some(sign) = sign.flatten() {
                        sign
                    } else if is_shy {
                        '-'
                    } else if resolved.all_caps || small.is_some() {
                        ch.to_uppercase().next().unwrap_or(ch)
                    } else {
                        if ch.is_alphabetic() {
                            after_arabic = is_arabic(ch);
                        }
                        doc.numerals.show(ch, after_arabic)
                    };
                    let font_id = script_font(fonts, &resolved, ch).unwrap_or(font_id);
                    let measure = |ch: char| {
                        let (bold, italic) = (resolved.bold, resolved.italic);
                        fonts.measure_char_with_fallback(font_id, bold, italic, size, ch)
                    };
                    let before = atoms.last().filter(|_| pos_i > 0 && is_attached(ch));
                    let (chosen_font_id, glyph_id, advance) = if resolved.vanish || is_shy {
                        (font_id, 0, Twip::ZERO)
                    } else if let Some((id, glyph)) = before.and_then(|b| accent(b, ch, fonts)) {
                        // Accents come from the font of the letter that they are on.
                        (id, glyph, Twip::ZERO)
                    } else {
                        let own = measure(display_ch);
                        let joins = fonts.get(own.0).is_some_and(LoadedFont::joins_arabic);
                        // Fonts without rules for joining may have the joined letters.
                        shape_arabic_at(&chars_vec, pos_i)
                            .filter(|_| own.1 == 0 || !joins)
                            .map(measure)
                            .filter(|joined| joined.1 != 0)
                            .unwrap_or(own)
                    };
                    let advance = if resolved.vanish || is_shy {
                        advance
                    } else {
                        let wide = Twip((advance.0 * i32::from(resolved.scale) + 50) / 100);
                        (wide + resolved.spacing).max(Twip(1))
                    };
                    atoms.push(Atom {
                        byte_start: b_start,
                        byte_end: b_end,
                        ch: display_ch,
                        glyph_id,
                        advance,
                        inline_height: Twip::ZERO,
                        font_id: chosen_font_id,
                        props: small.unwrap_or(&resolved).clone(),
                        is_tab: false,
                        is_soft_break: false,
                        is_page_break: false,
                        is_space: ch == ' ',
                        is_soft_hyphen: is_shy,
                        cluster: None,
                        joined: false,
                        can_break_after: break_offsets.contains(&b_end) || is_shy,
                        has_revision: has_rev,
                        footnote_ref: None,
                        image: None,
                        math: None,
                    });
                }
                byte_cursor += s.len();
            }
            InlineKind::Tab => {
                atoms.push(Atom {
                    byte_start: byte_cursor,
                    byte_end: byte_cursor + 1,
                    ch: '\t',
                    glyph_id: 0,
                    advance: Twip::ZERO,
                    inline_height: Twip::ZERO,
                    font_id,
                    props: resolved,
                    is_tab: true,
                    is_soft_break: false,
                    is_page_break: false,
                    is_space: false,
                    is_soft_hyphen: false,
                    cluster: None,
                    joined: false,
                    can_break_after: true,
                    has_revision: has_rev,
                    footnote_ref: None,
                    image: None,
                    math: None,
                });
                byte_cursor += 1;
            }
            InlineKind::SoftBreak => {
                atoms.push(Atom {
                    byte_start: byte_cursor,
                    byte_end: byte_cursor + 1,
                    ch: '\n',
                    glyph_id: 0,
                    advance: Twip::ZERO,
                    inline_height: Twip::ZERO,
                    font_id,
                    props: resolved,
                    is_tab: false,
                    is_soft_break: true,
                    is_page_break: false,
                    is_space: false,
                    is_soft_hyphen: false,
                    cluster: None,
                    joined: false,
                    can_break_after: true,
                    has_revision: has_rev,
                    footnote_ref: None,
                    image: None,
                    math: None,
                });
                byte_cursor += 1;
            }
            InlineKind::PageBreak | InlineKind::ColumnBreak => {
                atoms.push(Atom {
                    byte_start: byte_cursor,
                    byte_end: byte_cursor + 1,
                    ch: if matches!(run.content, InlineKind::ColumnBreak) {
                        COLUMN_BREAK
                    } else {
                        '\x0c'
                    },
                    glyph_id: 0,
                    advance: Twip::ZERO,
                    inline_height: Twip::ZERO,
                    font_id,
                    props: resolved,
                    is_tab: false,
                    is_soft_break: false,
                    is_page_break: true,
                    is_space: false,
                    is_soft_hyphen: false,
                    cluster: None,
                    joined: false,
                    can_break_after: true,
                    has_revision: has_rev,
                    footnote_ref: None,
                    image: None,
                    math: None,
                });
                byte_cursor += 1;
            }
            InlineKind::Field {
                code,
                cached_result,
                flags,
            } => {
                let with_code = doc.show_field_codes || flags.show_code;
                if let Some(combined) = kata_model::combined::Combined::parse(code)
                    && !with_code
                {
                    let mbox = crate::combined::layout(&combined, fonts, font_id, &resolved);
                    atoms.push(Atom {
                        byte_start: byte_cursor,
                        byte_end: byte_cursor + run_len,
                        ch: '\u{FFFC}',
                        glyph_id: 0,
                        advance: mbox.width,
                        inline_height: mbox.total_height(),
                        font_id,
                        props: resolved,
                        is_tab: false,
                        is_soft_break: false,
                        is_page_break: false,
                        is_space: false,
                        is_soft_hyphen: false,
                        cluster: None,
                        joined: false,
                        can_break_after: false,
                        has_revision: has_rev,
                        footnote_ref: None,
                        image: None,
                        math: Some((mbox, None)),
                    });
                    byte_cursor += run_len;
                    continue;
                }
                let mut resolved = resolved;
                if doc.highlight_merge && kata_model::field::is_merge_field(code) {
                    resolved.highlight = Some(kata_primitives::Color::rgb(0xD0, 0xD0, 0xD0));
                }
                let evaluated = if with_code {
                    format!("{{ {} }}", kata_model::field::shown_code(code))
                } else if let Some(shown) = doc.merge_preview.get(&(para.id, byte_cursor)) {
                    shown.clone()
                } else {
                    match cached_result {
                        kept if flags.locked && !kept.is_empty() => kept.clone(),
                        _ => evaluate_field(code, cached_result, field_ctx),
                    }
                };
                // Marks for an index or a list show nothing.
                let is_mark = !with_code
                    && matches!(
                        code.split_whitespace().next(),
                        Some("XE" | "TC" | "TA" | "RD")
                    );
                for (local_idx, ch) in evaluated.char_indices() {
                    let ch = doc.numerals.show(ch, after_arabic);
                    let b_start = byte_cursor + local_idx.min(run_len.saturating_sub(1));
                    let b_end = (b_start + ch.len_utf8()).min(byte_cursor + run_len);
                    let (chosen_fid, glyph_id, advance) = fonts.measure_char_with_fallback(
                        font_id,
                        resolved.bold,
                        resolved.italic,
                        effective_size,
                        ch,
                    );
                    // An address has several lines.
                    let (is_break, is_tab) = (ch == '\n', ch == '\t');
                    let nothing = is_mark || is_break || is_tab;
                    atoms.push(Atom {
                        byte_start: b_start,
                        byte_end: b_end,
                        ch,
                        glyph_id: if is_break || is_tab { 0 } else { glyph_id },
                        advance: if nothing { Twip::ZERO } else { advance },
                        inline_height: Twip::ZERO,
                        font_id: chosen_fid,
                        props: resolved.clone(),
                        is_tab,
                        is_soft_break: is_break,
                        is_page_break: false,
                        is_space: ch == ' ',
                        is_soft_hyphen: false,
                        cluster: None,
                        joined: false,
                        can_break_after: ch == ' ' || is_break || is_tab,
                        has_revision: has_rev,
                        footnote_ref: None,
                        image: None,
                        math: None,
                    });
                }
                byte_cursor += run_len;
            }
            InlineKind::InlineImage {
                media_id,
                width,
                height,
                crop,
                transform,
                format,
                ..
            } => {
                let w_tw = width.to_twip().max(Twip(20));
                let h_tw = height.to_twip().max(Twip(20));
                let (bounds_w, bounds_h) = transform.bounds(w_tw, h_tw);
                atoms.push(Atom {
                    byte_start: byte_cursor,
                    byte_end: byte_cursor + 1,
                    ch: '\u{FFFC}',
                    glyph_id: 0,
                    advance: bounds_w,
                    inline_height: bounds_h,
                    font_id,
                    props: resolved,
                    is_tab: false,
                    is_soft_break: false,
                    is_page_break: false,
                    is_space: false,
                    is_soft_hyphen: false,
                    cluster: None,
                    joined: false,
                    can_break_after: true,
                    has_revision: has_rev,
                    footnote_ref: None,
                    image: Some(LineImage {
                        media_id: media_id.clone(),
                        x: Twip::ZERO,
                        width: w_tw,
                        height: h_tw,
                        crop: *crop,
                        transform: *transform,
                        format: format.clone(),
                        byte_start: byte_cursor,
                    }),
                    math: None,
                });
                byte_cursor += 1;
            }
            InlineKind::FootnoteRef(fn_id) | InlineKind::EndnoteRef(fn_id) => {
                let is_fn = matches!(run.content, InlineKind::FootnoteRef(_));
                let label = doc.note_label(*fn_id, !is_fn);
                let mut sup_props = resolved;
                sup_props.vertical_align = VerticalAlign::Superscript;
                let sup_sz = kata_primitives::HalfPt(
                    ((u32::from(sup_props.size.0) * 65) / 100).max(2) as u16,
                );
                for (i, ch) in label.chars().enumerate() {
                    let (gid, adv) = fonts.measure_char(font_id, sup_sz, ch);
                    atoms.push(Atom {
                        byte_start: byte_cursor,
                        byte_end: byte_cursor + 1,
                        ch,
                        glyph_id: gid,
                        advance: adv,
                        inline_height: Twip::ZERO,
                        font_id,
                        props: sup_props.clone(),
                        is_tab: false,
                        is_soft_break: false,
                        is_page_break: false,
                        is_space: false,
                        is_soft_hyphen: false,
                        cluster: None,
                        joined: false,
                        can_break_after: false,
                        has_revision: has_rev,
                        footnote_ref: if is_fn && i == 0 { Some(*fn_id) } else { None },
                        image: None,
                        math: None,
                    });
                }
                byte_cursor += 1;
            }
            InlineKind::Math {
                expr,
                display,
                align,
            } => {
                let place = MathPlace {
                    display: *display,
                    room: Some(room),
                };
                let mbox = MathLayouter::layout(expr, fonts, font_id, &resolved, place);
                let w = mbox.width;
                let h = mbox.total_height();
                atoms.push(Atom {
                    byte_start: byte_cursor,
                    byte_end: byte_cursor + 1,
                    ch: '\u{FFFC}',
                    glyph_id: 0,
                    advance: w,
                    inline_height: h,
                    font_id,
                    props: resolved,
                    is_tab: false,
                    is_soft_break: false,
                    is_page_break: false,
                    is_space: false,
                    is_soft_hyphen: false,
                    cluster: None,
                    joined: false,
                    can_break_after: true,
                    has_revision: has_rev,
                    footnote_ref: None,
                    image: None,
                    math: Some((mbox, display.then_some(*align))),
                });
                byte_cursor += 1;
            }
        }
    }

    shape_letters(&mut atoms, fonts);
    atoms
}

/// How far each character is above the baseline if they are lined up in another way.
fn letter_places(
    slice: &[Atom],
    place: LetterPlace,
    above: Twip,
    height: Twip,
    fonts: &FontDatabase,
) -> Vec<Twip> {
    if place == LetterPlace::Baseline {
        return Vec::new();
    }
    let raise = |atom: &Atom| {
        if atom.image.is_some() || atom.math.is_some() {
            return Twip::ZERO;
        }
        let (own_above, _, own) = fonts.line_metrics_twips(atom.font_id, atom.props.size);
        let to_top = above - own_above;
        let free = height - own;
        match place {
            LetterPlace::Top => to_top,
            LetterPlace::Center => to_top - Twip(free.0 / 2),
            LetterPlace::Bottom => to_top - free,
            LetterPlace::Baseline => Twip::ZERO,
        }
    };
    slice.iter().map(raise).collect()
}

/// Replaces the glyphs of letters that depend on their neighbours.
fn shape_letters(atoms: &mut [Atom], fonts: &FontDatabase) {
    let is_text = |a: &Atom| {
        let special = a.is_tab
            || a.is_soft_break
            || a.is_page_break
            || a.is_soft_hyphen
            || a.image.is_some()
            || a.math.is_some()
            || a.footnote_ref.is_some();
        !special && !a.props.vanish && !a.ch.is_whitespace() && !a.ch.is_control()
    };
    let mut start = 0;
    while start < atoms.len() {
        let first = &atoms[start];
        if !is_text(first) {
            start += 1;
            continue;
        }
        let mut direction = way(first.ch);
        let mut script = shaping::script(first.ch);
        let mut complex = is_complex(first.ch);
        let mut end = start + 1;
        while let Some(next) = atoms.get(end).filter(|a| is_text(a)) {
            let attached = is_attached(next.ch);
            if next.font_id != first.font_id
                || (next.props != first.props && !attached)
                || next.props.size != first.props.size
                || next.has_revision != first.has_revision
            {
                break;
            }
            match way(next.ch) {
                Way::Same => {}
                way if direction == Way::Same || direction == way => direction = way,
                _ => break,
            }
            match (script, shaping::script(next.ch)) {
                (Some(own), Some(other)) if own != other => break,
                (own, other) => script = own.or(other),
            }
            complex |= is_complex(next.ch);
            end += 1;
        }
        let piece = &mut atoms[start..end];
        start = end;
        let size = script_size(&piece[0].props);
        if !complex && !piece[0].props.typography.is_active(size) {
            continue;
        }
        let arabic = piece.iter().any(|a| arabic_forms(a.ch).is_some());
        let knows = |id| fonts.get(id).is_some_and(LoadedFont::joins_arabic);
        if arabic && !knows(piece[0].font_id) {
            // The letters were already chosen by their place in the word.
            continue;
        }
        shape_piece(piece, size, direction == Way::Right, fonts);
    }
}

fn shape_piece(atoms: &mut [Atom], size: HalfPt, right_to_left: bool, fonts: &FontDatabase) {
    let text: Vec<char> = atoms.iter().map(|a| a.ch).collect();
    let props = &atoms[0].props;
    let (scale, spacing) = (props.scale, props.spacing);
    let clusters = shaping::shape(
        fonts,
        &Piece {
            font: atoms[0].font_id,
            size,
            scale,
            text: &text,
            right_to_left,
            typography: &props.typography,
            spaced: spacing != Twip::ZERO,
            language: &props.lang,
        },
    );
    for cluster in clusters.unwrap_or_default() {
        let own = &mut atoms[cluster.start..cluster.start + cluster.len];
        // The caret can stand between the letters of a ligature.
        let letters = shaping::letter_starts(&text[cluster.start..cluster.start + cluster.len]);
        let count = letters.len().max(1) as i32;
        let can_break = own.last().is_some_and(|a| a.can_break_after);
        for (n, atom) in own.iter_mut().enumerate() {
            atom.joined = n > 0;
            atom.can_break_after = can_break && n + 1 == cluster.len;
            atom.advance = Twip::ZERO;
        }
        let mut given = 0;
        for (n, at) in (1..).zip(&letters) {
            let until = cluster.width.0 * n / count;
            own[*at].advance = Twip(until - given);
            given = until;
        }
        let last = letters.last().copied().unwrap_or(0);
        own[last].advance = (own[last].advance + spacing).max_zero();
        own[0].cluster = Some(Arc::new(cluster));
    }
}

/// The glyph of an accent or a joiner in the font of the character before it. The glyph is 0 if the
/// font only has the letter together with the accent.
fn accent(before: &Atom, ch: char, fonts: &FontDatabase) -> Option<(FontId, u32)> {
    let id = before.font_id;
    let (glyph, _) = fonts.measure_char(id, before.props.size, ch);
    let together = || {
        let whole = shaping::composes(before.ch, ch)?;
        Some(fonts.measure_char(id, before.props.size, whole).0).filter(|g| *g != 0)
    };
    (glyph != 0 || shaping::is_joiner(ch) || together().is_some()).then_some((id, glyph))
}

/// The font for characters that have one of their own beside the font of Latin text.
fn is_arabic(c: char) -> bool {
    matches!(u32::from(c), 0x0600..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF)
}

fn script_font(fonts: &FontDatabase, props: &ResolvedRunProps, ch: char) -> Option<FontId> {
    let name = match u32::from(ch) {
        0x0590..=0x0FFF | 0x1780..=0x17FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF => {
            &props.complex_font
        }
        0x1100..=0x11FF
        | 0x2E80..=0x9FFF
        | 0xAC00..=0xD7FF
        | 0xF900..=0xFAFF
        | 0xFF00..=0xFFEF
        | 0x20000..=0x3FFFF => &props.asian_font,
        _ => return None,
    };
    (!name.is_empty() && *name != props.font_family)
        .then(|| fonts.resolve_font(name, props.bold, props.italic))
}

/// Size of the letters themselves; raised and lowered ones are smaller.
pub(crate) fn script_size(props: &ResolvedRunProps) -> kata_primitives::HalfPt {
    match props.vertical_align {
        VerticalAlign::Baseline => props.size,
        VerticalAlign::Superscript | VerticalAlign::Subscript => {
            kata_primitives::HalfPt(((u32::from(props.size.0) * 65) / 100).max(2) as u16)
        }
    }
}

fn script_shift(props: &ResolvedRunProps) -> Twip {
    match props.vertical_align {
        VerticalAlign::Baseline => -props.raise,
        VerticalAlign::Superscript => Twip(-(props.size.to_twip().0 * 35 / 100)) - props.raise,
        VerticalAlign::Subscript => Twip(props.size.to_twip().0 * 20 / 100) - props.raise,
    }
}

fn evaluate_field(code: &str, cached: &str, ctx: FieldEvalContext) -> String {
    let mut words = code.split_whitespace();
    let name = words.next().unwrap_or("").to_ascii_uppercase();
    // `\* roman` and the like; upper and lower case matter.
    let requested = std::iter::from_fn(|| words.find(|w| *w == "\\*").and_then(|_| words.next()))
        .find_map(|format| match format {
            "Arabic" => Some(NumFmt::Decimal),
            "roman" => Some(NumFmt::LowerRoman),
            "ROMAN" | "Roman" => Some(NumFmt::UpperRoman),
            "alphabetic" => Some(NumFmt::LowerLetter),
            "ALPHABETIC" | "Alphabetic" => Some(NumFmt::UpperLetter),
            _ => None,
        });
    match name.as_str() {
        "PAGE" if ctx.page_number > 0 => {
            format_number(ctx.page_number, requested.unwrap_or(ctx.format))
        }
        "NUMPAGES" if ctx.total_pages > 0 => {
            format_number(ctx.total_pages, requested.unwrap_or_default())
        }
        _ => {
            if cached.is_empty() {
                " ".to_string()
            } else {
                cached.to_string()
            }
        }
    }
}

/// Text behind a tab stop that it is not left-aligned to: it grows into the room before the stop.
struct AlignedText {
    kind: TabAlignment,
    from: Twip,
    stop: Twip,
    /// Width up to the decimal point, or of all of the text, and width from there on.
    before: Twip,
    after: Twip,
}

impl AlignedText {
    fn add(&mut self, atom: &Atom) {
        let past_point = self.after > Twip::ZERO || atom.ch == '.';
        if self.kind == TabAlignment::Decimal && past_point {
            self.after += atom.advance;
        } else {
            self.before += atom.advance;
        }
    }

    fn end(&self) -> Twip {
        let width = self.before + self.after;
        let end = match self.kind {
            TabAlignment::Center => self.stop + Twip(width.0 / 2),
            _ => self.stop + self.after,
        };
        end.max(self.from + width)
    }
}

fn resolve_next_tab_stop(
    abs_x: Twip,
    tabs: &[TabStop],
    default_tab_stop: Twip,
) -> (Twip, Option<TabStop>) {
    for tab in tabs {
        if tab.alignment == TabAlignment::Bar || tab.alignment == TabAlignment::Clear {
            continue;
        }
        if tab.position.0 > abs_x.0 {
            return (tab.position, Some(*tab));
        }
    }
    let step = default_tab_stop.0.max(20);
    let next = ((abs_x.0 / step) + 1) * step;
    (Twip(next), None)
}

type PositionedAtom = (usize, Twip, Twip, bool, Option<(Twip, Twip, TabLeader)>);

/// Outlines of the glyphs of a span in EMU, from the start of its baseline.
pub(crate) fn glyph_outlines(fonts: &FontDatabase, span: &LineSpan) -> Vec<PathOp> {
    let size = f64::from(script_size(&span.props).to_twip().0) * EMU_PER_TWIP;
    let wide = f64::from(span.props.scale) / 100.0;
    let mut out = Vec::new();
    let plain = span.glyphs.iter().filter(|_| span.shaped.is_empty());
    let glyphs = plain.map(|g| (g.glyph_id, g.x_offset, g.y_offset)).chain(
        span.shaped
            .iter()
            .map(|g| (g.glyph_id, g.x_offset, g.y_offset)),
    );
    for (glyph_id, x, y) in glyphs {
        let x = f64::from(x.0) * EMU_PER_TWIP;
        let y = f64::from(y.0) * EMU_PER_TWIP;
        let steps = fonts.glyph_outline(span.font_id, glyph_id, size);
        out.extend(
            steps
                .iter()
                .map(|s| to_op(s.map(|a, b| (a * wide + x, b + y)))),
        );
    }
    out
}

/// The glyphs of characters that do not depend on their neighbours, for a span where others do.
fn plain_shaped(glyphs: &[PositionedGlyph], text: &str) -> Vec<ShapedGlyph> {
    let pairs = glyphs.iter().zip(text.chars());
    pairs
        .map(|(g, c)| ShapedGlyph {
            glyph_id: g.glyph_id,
            x_offset: g.x_offset,
            y_offset: g.y_offset,
            text: c.to_string(),
        })
        .collect()
}

fn push_shaped(out: &mut Vec<ShapedGlyph>, glyphs: &[ShapedGlyph], (x, y): (Twip, Twip)) {
    out.extend(glyphs.iter().map(|g| ShapedGlyph {
        x_offset: g.x_offset + x,
        y_offset: g.y_offset + y,
        ..g.clone()
    }));
}

#[allow(clippy::too_many_arguments)]
fn finalize_line(
    para_id: NodeId,
    line_index: usize,
    slice: &[Atom],
    line_x: Twip,
    max_line_w: Twip,
    resolved_ppr: &ResolvedParagraphProps,
    default_tab_stop: Twip,
    compat: CompatFlags,
    fonts: &FontDatabase,
    ended_with_soft_break: bool,
    ended_with_page_break: bool,
    is_last_line: bool,
) -> LineBox {
    let byte_start = slice.first().map_or(0, |a| a.byte_start);
    let byte_end = slice.last().map_or(0, |a| a.byte_end);

    let mut visible_end = slice.len();
    while visible_end > 0
        && (slice[visible_end - 1].is_soft_break || slice[visible_end - 1].is_page_break)
    {
        visible_end -= 1;
    }
    let mut trimmed_end = visible_end;
    while trimmed_end > 0 && slice[trimmed_end - 1].is_space {
        trimmed_end -= 1;
    }

    let mut max_asc = Twip(160);
    let mut max_nat = Twip(220);
    let mut has_revision = false;
    let mut footnote_refs = Vec::new();
    for atom in slice {
        if atom.has_revision {
            has_revision = true;
        }
        if let Some(fn_id) = atom.footnote_ref {
            footnote_refs.push(fn_id);
        }
        let (asc, _desc, nat) = fonts.line_metrics_twips(atom.font_id, atom.props.size);
        // Raised and lowered text needs more room.
        let raise = atom.props.raise;
        max_asc = max_asc.max(asc + raise);
        max_nat = max_nat.max(nat + Twip(raise.0.abs()));
        // Inline image or math box expands line ascent/descent naturally (`TC-OBJ-001`, `TC-OBJ-005`)
        if let Some((mbox, _)) = &atom.math {
            if mbox.ascent > max_asc {
                max_asc = mbox.ascent;
            }
            if mbox.total_height() > max_nat {
                max_nat = mbox.total_height();
            }
        } else if atom.inline_height > max_nat {
            max_nat = atom.inline_height;
            max_asc = atom.inline_height;
        }
    }
    let (height, baseline, clip_vertically) =
        compute_line_height(resolved_ppr.line_spacing, max_nat, max_asc);

    let raises = letter_places(slice, resolved_ppr.asian.place, max_asc, max_nat, fonts);
    let last_tab = slice[..visible_end].iter().rposition(|a| a.is_tab);
    let has_tabs = last_tab.is_some();
    let mut ordered_indices: Vec<(usize, bool)> = (0..visible_end).map(|i| (i, false)).collect();
    if !has_tabs && visible_end > 0 {
        let line_str: String = slice[..visible_end].iter().map(|a| a.ch).collect();
        let base_level = if resolved_ppr.bidi {
            Some(unicode_bidi::Level::rtl())
        } else {
            Some(unicode_bidi::Level::ltr())
        };
        let bidi = BidiInfo::new(&line_str, base_level);
        if let Some(para_info) = bidi.paragraphs.first() {
            let (levels, visual_runs) = bidi.visual_runs(para_info, para_info.range.clone());
            let mut byte_to_atom = Vec::with_capacity(visible_end);
            let mut b = 0;
            for (i, a) in slice[..visible_end].iter().enumerate() {
                byte_to_atom.push((b, i));
                b += a.ch.len_utf8();
            }
            let mut reordered = Vec::with_capacity(visible_end);
            for range in visual_runs {
                let is_rtl = levels
                    .get(range.start)
                    .is_some_and(unicode_bidi::Level::is_rtl);
                let mut run_atoms: Vec<usize> = byte_to_atom
                    .iter()
                    .filter(|(bo, _)| *bo >= range.start && *bo < range.end)
                    .map(|(_, ai)| *ai)
                    .collect();
                if is_rtl {
                    run_atoms.reverse();
                }
                for ai in run_atoms {
                    reordered.push((ai, is_rtl));
                }
            }
            if reordered.len() == visible_end {
                ordered_indices = reordered;
            }
        }
    }

    let mut positions: Vec<PositionedAtom> = Vec::with_capacity(ordered_indices.len());
    let mut cursor_x = Twip::ZERO;

    let mut pos_idx = 0;
    while pos_idx < ordered_indices.len() {
        let (atom_idx, is_rtl) = ordered_indices[pos_idx];
        let atom = &slice[atom_idx];
        if atom.is_tab {
            let abs_x = line_x + cursor_x;
            let (stop_abs, maybe_tab) =
                resolve_next_tab_stop(abs_x, &resolved_ppr.tabs, default_tab_stop);
            let mut stop_rel = (stop_abs - line_x).max(cursor_x);
            if maybe_tab.is_some_and(|t| t.alignment == TabAlignment::Left) && cursor_x < max_line_w
            {
                stop_rel = stop_rel.min(max_line_w);
            }

            let seg_start = pos_idx + 1;
            let mut seg_end = seg_start;
            while seg_end < ordered_indices.len() && !slice[ordered_indices[seg_end].0].is_tab {
                seg_end += 1;
            }
            let seg_width: Twip = ordered_indices[seg_start..seg_end]
                .iter()
                .map(|(ai, _)| slice[*ai].advance)
                .fold(Twip::ZERO, |acc, w| acc + w);

            let target_seg_x = match maybe_tab.map(|t| t.alignment) {
                Some(TabAlignment::Center) => (stop_rel - Twip(seg_width.0 / 2)).max(cursor_x),
                Some(TabAlignment::Right) => (stop_rel - seg_width).max(cursor_x),
                Some(TabAlignment::Decimal) => {
                    let mut pre_dot = Twip::ZERO;
                    for (ai, _) in &ordered_indices[seg_start..seg_end] {
                        if slice[*ai].ch == '.' {
                            break;
                        }
                        pre_dot += slice[*ai].advance;
                    }
                    (stop_rel - pre_dot).max(cursor_x)
                }
                _ => stop_rel,
            };

            let leader = maybe_tab
                .map(|t| t.leader)
                .filter(|l| *l != TabLeader::None)
                .map(|l| (cursor_x, target_seg_x, l));
            let tab_adv = (target_seg_x - cursor_x).max(Twip::ZERO);
            positions.push((atom_idx, cursor_x, tab_adv, is_rtl, leader));
            cursor_x = target_seg_x;
            pos_idx += 1;
        } else {
            // Render visible hyphen for soft hyphen only when it sits at the end of a wrapped line!
            let adv =
                if atom.is_soft_hyphen && pos_idx + 1 == ordered_indices.len() && !is_last_line {
                    fonts.measure_char(atom.font_id, atom.props.size, '-').1
                } else {
                    atom.advance
                };
            positions.push((atom_idx, cursor_x, adv, is_rtl, None));
            cursor_x += adv;
            pos_idx += 1;
        }
    }

    let content_width = if trimmed_end == 0 {
        Twip::ZERO
    } else {
        positions
            .iter()
            .filter(|(ai, _, _, _, _)| *ai < trimmed_end)
            .map(|(_, x, adv, _, _)| *x + *adv)
            .max()
            .unwrap_or(Twip::ZERO)
    };

    let residual = (max_line_w - content_width).max_zero();
    let should_justify = match resolved_ppr.alignment {
        Alignment::Justify => {
            if is_last_line || ended_with_page_break {
                false
            } else if ended_with_soft_break {
                !compat.do_not_expand_shift_return
            } else {
                true
            }
        }
        Alignment::Distributed => !has_tabs && trimmed_end > 1,
        _ => false,
    };

    let mut line_offset_x = Twip::ZERO;
    if should_justify && residual.0 > 0 {
        let space_positions: Vec<usize> = positions
            .iter()
            .enumerate()
            .filter(|(_, (ai, _, _, _, _))| {
                *ai < trimmed_end
                    && (slice[*ai].is_space || (*ai + 1 < trimmed_end && spreads(slice, *ai)))
            })
            // What stands before a tab keeps its place.
            .filter(|(_, (ai, _, _, _, _))| last_tab.is_none_or(|tab| *ai > tab))
            .map(|(pi, _)| pi)
            .collect();
        if !space_positions.is_empty() {
            let count = space_positions.len() as i32;
            let base_extra = residual.0 / count;
            let mut rem = residual.0 % count;
            let mut shift = Twip::ZERO;
            let mut sp_cursor = 0;
            for (pi, (_, x, adv, _, _)) in positions.iter_mut().enumerate() {
                *x += shift;
                if sp_cursor < space_positions.len() && space_positions[sp_cursor] == pi {
                    let bonus = base_extra + i32::from(rem > 0);
                    if rem > 0 {
                        rem -= 1;
                    }
                    *adv += Twip(bonus);
                    shift += Twip(bonus);
                    sp_cursor += 1;
                }
            }
        }
    } else {
        let equation = slice.iter().find_map(|a| a.math.as_ref().and_then(|m| m.1));
        if let Some(align) = equation {
            line_offset_x = match align {
                MathAlign::Left => Twip::ZERO,
                MathAlign::Right => residual,
                MathAlign::Center | MathAlign::CenterGroup => Twip(residual.0 / 2),
            };
        } else {
            match resolved_ppr.alignment {
                Alignment::Center => line_offset_x = Twip(residual.0 / 2),
                Alignment::Right => line_offset_x = residual,
                _ => {}
            }
        }
    }

    let mut spans: Vec<LineSpan> = Vec::new();
    let mut images: Vec<LineImage> = Vec::new();
    let mut math_boxes: Vec<LineMathBox> = Vec::new();
    // Whether the letters of the last span depend on their neighbours
    let mut depends = false;
    let total_positions = positions.len();
    for (p_idx, (atom_idx, rel_x, adv, is_rtl, leader)) in positions.into_iter().enumerate() {
        let moved = raises
            .get(atom_idx)
            .filter(|raise| raise.0 != 0)
            .map(|raise| {
                let mut atom = slice[atom_idx].clone();
                atom.props.raise += *raise;
                atom
            });
        let atom = moved.as_ref().unwrap_or(&slice[atom_idx]);
        let x = line_x + line_offset_x + rel_x;

        if let Some(image) = &atom.image {
            images.push(LineImage { x, ..image.clone() });
            continue;
        }
        if let Some((mbox, display)) = &atom.math {
            math_boxes.push(LineMathBox {
                x,
                display: display.is_some(),
                byte_start: atom.byte_start,
                math: mbox.clone(),
            });
            continue;
        }

        if atom.is_soft_hyphen && (p_idx + 1 != total_positions || is_last_line) {
            continue;
        }

        if let Some((l_start, l_end, l_kind)) = leader
            && l_end > l_start
        {
            let leader_ch = match l_kind {
                TabLeader::Dot | TabLeader::MiddleDot => '.',
                TabLeader::Hyphen => '-',
                TabLeader::Underscore => '_',
                TabLeader::None => ' ',
            };
            let (lgid, ladv) = fonts.measure_char(atom.font_id, atom.props.size, leader_ch);
            let step = ladv.0.max(20);
            let mut lx = line_x + line_offset_x + l_start;
            let end_abs = line_x + line_offset_x + l_end;
            let mut lglyphs = Vec::new();
            let mut ltext = String::new();
            while lx + Twip(step) <= end_abs {
                lglyphs.push(PositionedGlyph {
                    glyph_id: lgid,
                    x_offset: lx - (line_x + line_offset_x + l_start),
                    y_offset: Twip::ZERO,
                    advance: Twip(step),
                    byte_start: atom.byte_start,
                    byte_end: atom.byte_end,
                });
                ltext.push(leader_ch);
                lx += Twip(step);
            }
            if !lglyphs.is_empty() {
                spans.push(LineSpan {
                    font_id: atom.font_id,
                    props: atom.props.clone(),
                    x: line_x + line_offset_x + l_start,
                    width: l_end - l_start,
                    text: ltext,
                    glyphs: lglyphs,
                    shaped: Vec::new(),
                    byte_start: atom.byte_start,
                    byte_end: atom.byte_end,
                    is_tab_leader: Some(l_kind),
                    is_rtl: false,
                    outline: Vec::new(),
                });
            }
        }

        let y_shift = script_shift(&atom.props);

        let turned = mirrored(atom.ch).filter(|_| is_rtl);
        let gid = if let Some(turned) = turned {
            fonts.measure_char(atom.font_id, atom.props.size, turned).0
        } else if atom.is_soft_hyphen {
            fonts.measure_char(atom.font_id, atom.props.size, '-').0
        } else if atom.glyph_id == 0 && (atom.ch.is_control() || atom.props.vanish) {
            // Tabs and line breaks take up room but must not show as a missing character.
            fonts.measure_char(atom.font_id, atom.props.size, ' ').0
        } else {
            atom.glyph_id
        };

        let glyph = PositionedGlyph {
            glyph_id: gid,
            x_offset: Twip::ZERO,
            y_offset: y_shift,
            advance: adv,
            byte_start: atom.byte_start,
            byte_end: atom.byte_end,
        };

        let can_merge = spans.last().is_some_and(|last| {
            last.is_tab_leader.is_none()
                && !atom.is_tab
                && last.font_id == atom.font_id
                && last.props == atom.props
                && last.is_rtl == is_rtl
                && last.x + last.width == x
        });

        // Glyphs of right-to-left text begin at the last character of their cluster.
        let cluster = atom.cluster.as_ref().filter(|_| turned.is_none());
        let shift = cluster.filter(|_| is_rtl);
        let shift = shift.map_or(Twip::ZERO, |c| adv - c.width);
        let shaped = cluster.map(|c| (c.glyphs.as_slice(), shift));
        let is_shaped = shaped.is_some() || atom.joined;

        if can_merge {
            let last = spans.last_mut().unwrap();
            if is_shaped && !depends {
                last.shaped = plain_shaped(&last.glyphs, &last.text);
                depends = true;
            }
            if is_shaped {
                let (glyphs, shift) = shaped.unwrap_or_default();
                push_shaped(&mut last.shaped, glyphs, (last.width + shift, y_shift));
            } else if depends {
                last.shaped.push(ShapedGlyph {
                    glyph_id: gid,
                    x_offset: last.width,
                    y_offset: y_shift,
                    text: atom.ch.to_string(),
                });
            }
            let mut g = glyph;
            g.x_offset = last.width;
            last.width += adv;
            last.text.push(atom.ch);
            last.glyphs.push(g);
            last.byte_start = last.byte_start.min(atom.byte_start);
            last.byte_end = last.byte_end.max(atom.byte_end);
        } else {
            depends = is_shaped;
            let mut own = Vec::new();
            if let Some((glyphs, shift)) = shaped {
                push_shaped(&mut own, glyphs, (shift, y_shift));
            }
            spans.push(LineSpan {
                font_id: atom.font_id,
                props: atom.props.clone(),
                x,
                width: adv,
                text: atom.ch.to_string(),
                glyphs: vec![glyph],
                shaped: own,
                byte_start: atom.byte_start,
                byte_end: atom.byte_end,
                is_tab_leader: None,
                is_rtl,
                outline: Vec::new(),
            });
        }
    }

    for span in spans.iter_mut().filter(|s| s.props.needs_outlines()) {
        span.outline = glyph_outlines(fonts, span);
    }

    LineBox {
        para_id,
        line_index,
        byte_start,
        byte_end,
        x_start: line_x + line_offset_x,
        width: max_line_w,
        content_width: if should_justify {
            max_line_w
        } else {
            content_width
        },
        right_edge: line_x + max_line_w,
        height,
        baseline,
        gap_above: Twip::ZERO,
        space_above: Twip::ZERO,
        space_below: Twip::ZERO,
        clip_vertically,
        ended_with_soft_break,
        ended_with_page_break,
        ended_with_column_break: ended_with_page_break
            && slice
                .iter()
                .any(|a| a.is_page_break && a.ch == COLUMN_BREAK),
        is_last_line,
        has_revision,
        footnote_refs,
        images,
        math_boxes,
        list_marker: None,
        spans,
    }
}

pub fn compute_line_height(
    spacing: LineSpacing,
    natural_height: Twip,
    ascent: Twip,
) -> (Twip, Twip, bool) {
    let nat = natural_height.0.max(20);
    let asc = ascent.0.max(10);
    match spacing {
        LineSpacing::Auto(line240) => {
            let scaled = ((i64::from(nat) * i64::from(line240.0.max(60)) + 120) / 240) as i32;
            let height = scaled.max(20);
            (Twip(height), Twip(asc.min(height)), false)
        }
        LineSpacing::AtLeast(min_h) => {
            let height = nat.max(min_h.0.max(20));
            let extra_top = (height - nat).max(0);
            (Twip(height), Twip((asc + extra_top).min(height)), false)
        }
        LineSpacing::Exact(exact_h) => {
            let height = exact_h.0.max(20);
            let baseline = (height * 80 / 100).min(height);
            (Twip(height), Twip(baseline), true)
        }
    }
}

/// Brackets open towards the text that they are around.
fn mirrored(c: char) -> Option<char> {
    const PAIRS: [(char, char); 7] = [
        ('(', ')'),
        ('[', ']'),
        ('{', '}'),
        ('<', '>'),
        ('«', '»'),
        ('‹', '›'),
        ('≤', '≥'),
    ];
    PAIRS.iter().find_map(|(a, b)| match c {
        c if c == *a => Some(*b),
        c if c == *b => Some(*a),
        _ => None,
    })
}

pub fn underline_enabled(style: UnderlineStyle) -> bool {
    style != UnderlineStyle::None
}

/// Maps nominal Arabic letters (`U+0621..=U+064A`) to their Unicode Presentation Forms-B
/// (`U+FE80..=U+FEFC`) contextual glyph (`Isolated`, `Final`, `Initial`, `Medial`) so Arabic
/// words join seamlessly right-to-left even without an external C `HarfBuzz` dependency.
fn shape_arabic_at(chars: &[(usize, char)], idx: usize) -> Option<char> {
    let ch = chars.get(idx)?.1;
    let forms = arabic_forms(ch)?;
    let prev_joins_left = idx > 0
        && chars[..idx]
            .iter()
            .rev()
            .find(|(_, c)| !is_arabic_transparent(*c))
            .is_some_and(|(_, c)| arabic_joins_next(*c));
    let next_joins_right = chars[idx + 1..]
        .iter()
        .find(|(_, c)| !is_arabic_transparent(*c))
        .is_some_and(|(_, c)| arabic_forms(*c).is_some());

    let shaped = match (prev_joins_left, next_joins_right) {
        (true, true) => forms.medial.or(forms.final_form).unwrap_or(forms.isolated),
        (true, false) => forms.final_form.unwrap_or(forms.isolated),
        (false, true) => forms.initial.unwrap_or(forms.isolated),
        (false, false) => forms.isolated,
    };
    Some(shaped)
}

fn is_arabic_transparent(c: char) -> bool {
    matches!(c as u32, 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06ED)
}

fn arabic_joins_next(c: char) -> bool {
    arabic_forms(c).is_some_and(|f| f.initial.is_some())
}

struct ArabicForms {
    isolated: char,
    final_form: Option<char>,
    initial: Option<char>,
    medial: Option<char>,
}

/// Unicode Arabic Presentation Forms-B table.
fn arabic_forms(c: char) -> Option<ArabicForms> {
    let (isolated, final_form, initial, medial) = match c {
        '\u{0621}' => ('\u{FE80}', None, None, None),
        '\u{0622}' => ('\u{FE81}', Some('\u{FE82}'), None, None),
        '\u{0623}' => ('\u{FE83}', Some('\u{FE84}'), None, None),
        '\u{0624}' => ('\u{FE85}', Some('\u{FE86}'), None, None),
        '\u{0625}' => ('\u{FE87}', Some('\u{FE88}'), None, None),
        '\u{0626}' => (
            '\u{FE89}',
            Some('\u{FE8A}'),
            Some('\u{FE8B}'),
            Some('\u{FE8C}'),
        ),
        '\u{0627}' => ('\u{FE8D}', Some('\u{FE8E}'), None, None),
        '\u{0628}' => (
            '\u{FE8F}',
            Some('\u{FE90}'),
            Some('\u{FE91}'),
            Some('\u{FE92}'),
        ),
        '\u{0629}' => ('\u{FE93}', Some('\u{FE94}'), None, None),
        '\u{062A}' => (
            '\u{FE95}',
            Some('\u{FE96}'),
            Some('\u{FE97}'),
            Some('\u{FE98}'),
        ),
        '\u{062B}' => (
            '\u{FE99}',
            Some('\u{FE9A}'),
            Some('\u{FE9B}'),
            Some('\u{FE9C}'),
        ),
        '\u{062C}' => (
            '\u{FE9D}',
            Some('\u{FE9E}'),
            Some('\u{FE9F}'),
            Some('\u{FEA0}'),
        ),
        '\u{062D}' => (
            '\u{FEA1}',
            Some('\u{FEA2}'),
            Some('\u{FEA3}'),
            Some('\u{FEA4}'),
        ),
        '\u{062E}' => (
            '\u{FEA5}',
            Some('\u{FEA6}'),
            Some('\u{FEA7}'),
            Some('\u{FEA8}'),
        ),
        '\u{062F}' => ('\u{FEA9}', Some('\u{FEAA}'), None, None),
        '\u{0630}' => ('\u{FEAB}', Some('\u{FEAC}'), None, None),
        '\u{0631}' => ('\u{FEAD}', Some('\u{FEAE}'), None, None),
        '\u{0632}' => ('\u{FEAF}', Some('\u{FEB0}'), None, None),
        '\u{0633}' => (
            '\u{FEB1}',
            Some('\u{FEB2}'),
            Some('\u{FEB3}'),
            Some('\u{FEB4}'),
        ),
        '\u{0634}' => (
            '\u{FEB5}',
            Some('\u{FEB6}'),
            Some('\u{FEB7}'),
            Some('\u{FEB8}'),
        ),
        '\u{0635}' => (
            '\u{FEB9}',
            Some('\u{FEBA}'),
            Some('\u{FEBB}'),
            Some('\u{FEBC}'),
        ),
        '\u{0636}' => (
            '\u{FEBD}',
            Some('\u{FEBE}'),
            Some('\u{FEBF}'),
            Some('\u{FEC0}'),
        ),
        '\u{0637}' => (
            '\u{FEC1}',
            Some('\u{FEC2}'),
            Some('\u{FEC3}'),
            Some('\u{FEC4}'),
        ),
        '\u{0638}' => (
            '\u{FEC5}',
            Some('\u{FEC6}'),
            Some('\u{FEC7}'),
            Some('\u{FEC8}'),
        ),
        '\u{0639}' => (
            '\u{FEC9}',
            Some('\u{FECA}'),
            Some('\u{FECB}'),
            Some('\u{FECC}'),
        ),
        '\u{063A}' => (
            '\u{FECD}',
            Some('\u{FECE}'),
            Some('\u{FECF}'),
            Some('\u{FED0}'),
        ),
        '\u{0640}' => (
            '\u{0640}',
            Some('\u{0640}'),
            Some('\u{0640}'),
            Some('\u{0640}'),
        ),
        '\u{0641}' => (
            '\u{FED1}',
            Some('\u{FED2}'),
            Some('\u{FED3}'),
            Some('\u{FED4}'),
        ),
        '\u{0642}' => (
            '\u{FED5}',
            Some('\u{FED6}'),
            Some('\u{FED7}'),
            Some('\u{FED8}'),
        ),
        '\u{0643}' => (
            '\u{FED9}',
            Some('\u{FEDA}'),
            Some('\u{FEDB}'),
            Some('\u{FEDC}'),
        ),
        '\u{0644}' => (
            '\u{FEDD}',
            Some('\u{FEDE}'),
            Some('\u{FEDF}'),
            Some('\u{FEE0}'),
        ),
        '\u{0645}' => (
            '\u{FEE1}',
            Some('\u{FEE2}'),
            Some('\u{FEE3}'),
            Some('\u{FEE4}'),
        ),
        '\u{0646}' => (
            '\u{FEE5}',
            Some('\u{FEE6}'),
            Some('\u{FEE7}'),
            Some('\u{FEE8}'),
        ),
        '\u{0647}' => (
            '\u{FEE9}',
            Some('\u{FEEA}'),
            Some('\u{FEEB}'),
            Some('\u{FEEC}'),
        ),
        '\u{0648}' => ('\u{FEED}', Some('\u{FEEE}'), None, None),
        '\u{0649}' => ('\u{FEEF}', Some('\u{FEF0}'), None, None),
        '\u{064A}' => (
            '\u{FEF1}',
            Some('\u{FEF2}'),
            Some('\u{FEF3}'),
            Some('\u{FEF4}'),
        ),
        _ => return None,
    };
    Some(ArabicForms {
        isolated,
        final_form,
        initial,
        medial,
    })
}

/// Makes text look like something that was changed.
fn show_change(props: &mut ResolvedRunProps, look: ChangeLook, color: Color) {
    if look == ChangeLook::Nothing {
        return;
    }
    props.color = color;
    props.auto_color = false;
    props.underline_color = color;
    match look {
        ChangeLook::Bold => props.bold = true,
        ChangeLook::Italic => props.italic = true,
        ChangeLook::Underline => props.underline = UnderlineStyle::Single,
        ChangeLook::DoubleUnderline => props.underline = UnderlineStyle::Double,
        ChangeLook::Strike => props.strike = true,
        ChangeLook::DoubleStrike => props.double_strike = true,
        ChangeLook::Nothing | ChangeLook::ColorOnly | ChangeLook::Hidden => {}
    }
}
