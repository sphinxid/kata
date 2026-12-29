use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use kata_model::{
    Alignment, CompatFlags, Document, ImageCrop, InlineKind, LineSpacing, MarkupDisplayMode,
    NumFmt, ObjectTransform, Paragraph, ResolvedParagraphProps, ResolvedRunProps, RevisionKind,
    TabAlignment, TabLeader, TabStop, UnderlineStyle, VerticalAlign, format_number,
};
use kata_primitives::{Color, NodeId, RectTwip, Twip};
use serde::{Deserialize, Serialize};
use unicode_bidi::BidiInfo;
use unicode_linebreak::linebreaks;

use crate::display::PositionedGlyph;
use crate::fonts::{FontDatabase, FontId};
use crate::math::{LaidOutMathBox, MathLayouter};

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
    fn new(text: &str, x: Twip, props: ResolvedRunProps, fonts: &FontDatabase) -> Self {
        // Word writes bullets as codes of its symbol fonts.
        let text: String = text
            .chars()
            .map(|c| match c {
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
    pub byte_start: usize,
    pub byte_end: usize,
    pub is_tab_leader: Option<TabLeader>,
    pub is_rtl: bool,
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
    pub content_hash: u64,
    pub available_width: Twip,
    pub resolved_ppr: ResolvedParagraphProps,
    pub lines: Vec<LineBox>,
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
    math: Option<(LaidOutMathBox, bool)>,
}

pub struct ParagraphLayouter;

impl ParagraphLayouter {
    pub fn compute_hash(
        doc: &Document,
        para: &Paragraph,
        available_width: Twip,
        default_tab_stop: Twip,
    ) -> u64 {
        let mut h = DefaultHasher::new();
        para.id.hash(&mut h);
        para.props.hash(&mut h);
        doc.markup_mode.hash(&mut h);
        for run in &para.runs {
            run.props.hash(&mut h);
            run.content.hash(&mut h);
            run.revision.hash(&mut h);
            match run.content {
                InlineKind::FootnoteRef(id) => doc.note_label(id, false).hash(&mut h),
                InlineKind::EndnoteRef(id) => doc.note_label(id, true).hash(&mut h),
                _ => {}
            }
        }
        available_width.hash(&mut h);
        default_tab_stop.hash(&mut h);
        doc.settings.compat.hash(&mut h);
        if let Some(rp) = doc.resolve_paragraph_props(para.id) {
            rp.hash(&mut h);
        }
        for run in &para.runs {
            if let Some(rr) = doc.resolve_run_props(para.id, &run.props) {
                rr.hash(&mut h);
            }
        }
        h.finish()
    }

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
        if let Some(marker) = laid.lines.first_mut().and_then(|l| l.list_marker.as_mut()) {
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
        let content_hash = Self::compute_hash(doc, para, available_width, default_tab_stop);
        let mut resolved_ppr = doc.resolve_paragraph_props(para.id).unwrap_or_default();
        let compat = doc.settings.compat;

        // Apply list level indents when paragraph carries a list marker (`TC-STY-006`)
        let marker_info = list_marker.map(|(marker_text, lvl_indent, lvl_hanging)| {
            if para.props.indent_left.is_none() {
                resolved_ppr.indent_left = lvl_indent;
            }
            if para.props.first_line_indent.is_none() {
                resolved_ppr.first_line_indent = -lvl_hanging;
            }
            // Bullets and numbers look like the text they belong to.
            let own = para.runs.first().map(|r| r.props.clone());
            let own = kata_model::RunProps {
                underline: None,
                highlight: None,
                ..own.unwrap_or_default()
            };
            let props = doc.resolve_run_props(para.id, &own).unwrap_or_else(|| {
                doc.styles
                    .resolve_run_props(&para.props, &own, None, &doc.theme)
            });
            let x = (resolved_ppr.indent_left + resolved_ppr.first_line_indent).max_zero();
            ListMarker::new(&marker_text, x, props, fonts)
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

        let atoms = build_atoms(doc, para, fonts, field_ctx);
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
            add_border_space(&mut lines, &resolved_ppr);
            return LaidOutParagraph {
                para_id: para.id,
                content_hash,
                available_width,
                resolved_ppr,
                lines,
            };
        }

        let mut lines: Vec<LineBox> = Vec::new();
        let mut idx = 0_usize;
        let mut cur_y_rel = start_y_rel;

        while idx < atoms.len() {
            let line_index = lines.len();
            let base_line_x = if line_index == 0 {
                if marker_info.is_some() {
                    left_indent.max_zero()
                } else {
                    (left_indent + first_line_delta).max_zero()
                }
            } else {
                left_indent.max_zero()
            };
            let base_max_w = (available_width - base_line_x - right_indent).max(Twip(20));

            // Apply floating object exclusion zones at `cur_y_rel` (`TC-OBJ-002`)
            let (line_x, max_line_w) = constrain_line_by_exclusions(
                base_line_x,
                base_max_w,
                cur_y_rel,
                Twip(240),
                exclusions,
            );

            let line_start_idx = idx;
            let mut cur_x = Twip::ZERO;
            let mut last_break_end: Option<usize> = None;
            let mut aligned: Option<AlignedText> = None;
            let mut ended_soft_break = false;
            let mut ended_page_break = false;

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
                    let stop = stop - line_x;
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
                    (stop.max(cur_x + Twip(20)), max_line_w)
                } else if let Some(text) = &mut aligned {
                    text.add(atom);
                    // A tab stop may lie beyond the margin.
                    (text.end(), max_line_w.max(text.stop))
                } else {
                    (cur_x + atom.advance, max_line_w)
                };

                if !atom.is_space && next_x > limit && idx > line_start_idx {
                    if let Some(brk) = last_break_end {
                        idx = brk;
                    }
                    break;
                }

                cur_x = next_x;
                idx += 1;

                if atom.can_break_after || atom.is_soft_hyphen {
                    last_break_end = Some(idx);
                }
            }

            if idx == line_start_idx {
                idx += 1;
            }

            let is_last_line = idx >= atoms.len() && !ended_soft_break && !ended_page_break;
            let slice = &atoms[line_start_idx..idx];
            let mut line_box = finalize_line(
                para.id,
                line_index,
                slice,
                line_x,
                max_line_w,
                &resolved_ppr,
                default_tab_stop,
                compat,
                fonts,
                ended_soft_break,
                ended_page_break,
                is_last_line,
            );
            if line_index == 0 {
                line_box.list_marker.clone_from(&marker_info);
            }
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
        LaidOutParagraph {
            para_id: para.id,
            content_hash,
            available_width,
            resolved_ppr,
            lines,
        }
    }
}

/// Makes room between the text and the lines above and below the paragraph.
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

/// Computes available `(line_x, line_width)` after subtracting intersecting `Square`/`Tight` floats (`TC-OBJ-002`).
fn constrain_line_by_exclusions(
    base_x: Twip,
    base_w: Twip,
    y: Twip,
    est_h: Twip,
    exclusions: &[ExclusionZone],
) -> (Twip, Twip) {
    let mut left = base_x;
    let mut right = base_x + base_w;

    for ex in exclusions {
        if ex.top_and_bottom_only {
            continue;
        }
        let overlaps_y = y < ex.rect.bottom() && (y + est_h) > ex.rect.y;
        if !overlaps_y {
            continue;
        }
        let ex_l = ex.rect.x;
        let ex_r = ex.rect.right();
        if ex_r <= left || ex_l >= right {
            continue;
        }
        // Choose whichever side (left of float or right of float) gives the wider flow segment
        let left_space = (ex_l - left).max_zero();
        let right_space = (right - ex_r).max_zero();
        if right_space >= left_space && right_space >= Twip(360) {
            left = ex_r.max(left);
        } else if left_space >= Twip(360) {
            right = ex_l.min(right);
        }
    }
    (left, (right - left).max(Twip(120)))
}

fn build_atoms(
    doc: &Document,
    para: &Paragraph,
    fonts: &FontDatabase,
    field_ctx: FieldEvalContext,
) -> Vec<Atom> {
    let full_text = para.plain_text();
    let mut break_offsets = std::collections::BTreeSet::new();
    for (pos, _) in linebreaks(&full_text) {
        break_offsets.insert(pos);
    }

    let mut atoms = Vec::new();
    let mut byte_cursor = 0_usize;
    let mode = doc.markup_mode;

    for run in &para.runs {
        let run_len = run.logical_len();

        // Filter & style Track Changes runs strictly per Word's 4 Markup Display Modes (`TC-REV-002`)
        let mut has_rev = false;
        let mut effective_rpr = run.props.clone();
        let mut force_rev_color: Option<Color> = None;
        let mut force_rev_underline = false;
        let mut force_rev_strike = false;

        if let Some(rev) = &run.revision {
            has_rev = true;
            match (mode, rev.kind) {
                (
                    MarkupDisplayMode::NoMarkup | MarkupDisplayMode::SimpleMarkup,
                    RevisionKind::Delete,
                )
                | (MarkupDisplayMode::Original, RevisionKind::Insert) => {
                    byte_cursor += run_len;
                    continue;
                }
                (MarkupDisplayMode::Original, RevisionKind::FormatChange) => {
                    if let Some(orig) = &rev.prev_props {
                        effective_rpr = (**orig).clone();
                    }
                }
                (MarkupDisplayMode::AllMarkup, RevisionKind::Insert) => {
                    force_rev_color = Some(Color::rgb(0xB5, 0x08, 0x2E));
                    force_rev_underline = true;
                }
                (MarkupDisplayMode::AllMarkup, RevisionKind::Delete) => {
                    force_rev_color = Some(Color::rgb(0xB5, 0x08, 0x2E));
                    force_rev_strike = true;
                }
                _ => {}
            }
        }

        let mut resolved = doc
            .resolve_run_props(para.id, &effective_rpr)
            .unwrap_or_else(|| {
                doc.styles
                    .resolve_run_props(&para.props, &effective_rpr, None, &doc.theme)
            });
        if let Some(rc) = force_rev_color {
            resolved.color = rc;
            resolved.underline_color = rc;
        }
        if force_rev_underline {
            resolved.underline = UnderlineStyle::Single;
        }
        if force_rev_strike {
            resolved.strike = true;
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
                for (pos_i, &(local_idx, ch)) in chars_vec.iter().enumerate() {
                    let b_start = byte_cursor + local_idx;
                    let b_end = b_start + ch.len_utf8();
                    let is_shy = ch == '\u{00AD}';
                    let small = small_capital.as_ref().filter(|_| ch.is_lowercase());
                    let size = small.map_or(effective_size, script_size);
                    let display_ch = if is_shy {
                        '-'
                    } else if resolved.all_caps || small.is_some() {
                        ch.to_uppercase().next().unwrap_or(ch)
                    } else {
                        ch
                    };
                    let (chosen_font_id, glyph_id, advance) = if resolved.vanish || is_shy {
                        (font_id, 0, Twip::ZERO)
                    } else if let Some(shaped_ar) = shape_arabic_at(&chars_vec, pos_i) {
                        let (fid_s, gid_s, adv_s) = fonts.measure_char_with_fallback(
                            font_id,
                            resolved.bold,
                            resolved.italic,
                            size,
                            shaped_ar,
                        );
                        if gid_s != 0 {
                            (fid_s, gid_s, adv_s)
                        } else {
                            fonts.measure_char_with_fallback(
                                font_id,
                                resolved.bold,
                                resolved.italic,
                                size,
                                display_ch,
                            )
                        }
                    } else {
                        fonts.measure_char_with_fallback(
                            font_id,
                            resolved.bold,
                            resolved.italic,
                            size,
                            display_ch,
                        )
                    };
                    let advance = if resolved.vanish || is_shy {
                        advance
                    } else {
                        (advance + resolved.spacing).max(Twip(1))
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
            } => {
                let evaluated = evaluate_field(code, cached_result, field_ctx);
                // Marks for an index or a list show nothing.
                let is_mark = matches!(
                    code.split_whitespace().next(),
                    Some("XE" | "TC" | "TA" | "RD")
                );
                for (local_idx, ch) in evaluated.char_indices() {
                    let b_start = byte_cursor + local_idx.min(run_len.saturating_sub(1));
                    let b_end = (b_start + ch.len_utf8()).min(byte_cursor + run_len);
                    let (chosen_fid, glyph_id, advance) = fonts.measure_char_with_fallback(
                        font_id,
                        resolved.bold,
                        resolved.italic,
                        effective_size,
                        ch,
                    );
                    atoms.push(Atom {
                        byte_start: b_start,
                        byte_end: b_end,
                        ch,
                        glyph_id,
                        advance: if is_mark { Twip::ZERO } else { advance },
                        inline_height: Twip::ZERO,
                        font_id: chosen_fid,
                        props: resolved.clone(),
                        is_tab: false,
                        is_soft_break: false,
                        is_page_break: false,
                        is_space: ch == ' ',
                        is_soft_hyphen: false,
                        can_break_after: ch == ' ',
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
                        can_break_after: false,
                        has_revision: has_rev,
                        footnote_ref: if is_fn && i == 0 { Some(*fn_id) } else { None },
                        image: None,
                        math: None,
                    });
                }
                byte_cursor += 1;
            }
            InlineKind::Math { expr, display } => {
                let mbox = MathLayouter::layout(expr, fonts, font_id, &resolved);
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
                    can_break_after: true,
                    has_revision: has_rev,
                    footnote_ref: None,
                    image: None,
                    math: Some((mbox, *display)),
                });
                byte_cursor += 1;
            }
        }
    }

    atoms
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
        VerticalAlign::Baseline => Twip::ZERO,
        VerticalAlign::Superscript => Twip(-(props.size.to_twip().0 * 35 / 100)),
        VerticalAlign::Subscript => Twip(props.size.to_twip().0 * 20 / 100),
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
        if asc > max_asc {
            max_asc = asc;
        }
        if nat > max_nat {
            max_nat = nat;
        }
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

    let has_tabs = slice[..visible_end].iter().any(|a| a.is_tab);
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
            let stop_rel = (stop_abs - line_x).max(cursor_x);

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
            if is_last_line || ended_with_page_break || has_tabs {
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
            .filter(|(_, (ai, _, _, _, _))| *ai < trimmed_end && slice[*ai].is_space)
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
        let has_display_math = slice.iter().any(|a| matches!(a.math, Some((_, true))));
        if has_display_math {
            line_offset_x = Twip(residual.0 / 2);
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
    let total_positions = positions.len();
    for (p_idx, (atom_idx, rel_x, adv, is_rtl, leader)) in positions.into_iter().enumerate() {
        let atom = &slice[atom_idx];
        let x = line_x + line_offset_x + rel_x;

        if let Some(image) = &atom.image {
            images.push(LineImage { x, ..image.clone() });
            continue;
        }
        if let Some((mbox, display)) = &atom.math {
            math_boxes.push(LineMathBox {
                x,
                display: *display,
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
                    byte_start: atom.byte_start,
                    byte_end: atom.byte_end,
                    is_tab_leader: Some(l_kind),
                    is_rtl: false,
                });
            }
        }

        let y_shift = script_shift(&atom.props);

        let gid = if atom.is_soft_hyphen {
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

        if can_merge {
            let last = spans.last_mut().unwrap();
            let mut g = glyph;
            g.x_offset = last.width;
            last.width += adv;
            last.text.push(atom.ch);
            last.glyphs.push(g);
            last.byte_start = last.byte_start.min(atom.byte_start);
            last.byte_end = last.byte_end.max(atom.byte_end);
        } else {
            spans.push(LineSpan {
                font_id: atom.font_id,
                props: atom.props.clone(),
                x,
                width: adv,
                text: atom.ch.to_string(),
                glyphs: vec![glyph],
                byte_start: atom.byte_start,
                byte_end: atom.byte_end,
                is_tab_leader: None,
                is_rtl,
            });
        }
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
