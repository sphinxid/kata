use std::collections::BTreeMap;

use kata_primitives::{CaretAffinity, Color, Emu, NodeId, Pct50, RectTwip, StoryId, Twip};
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

use crate::math::MathExpr;
use crate::numbering::NumFmt;
use crate::review::RunRevision;
use crate::style::{BorderSpec, ColorValue, ParagraphProps, RunProps};
use crate::table_style::{
    CellBorders, CellVerticalAlign, TableAutoFit, TableStyleDef, TableStyleFlags,
};

/// Tier-2 node-level unknown XML preservation bag for lossless OOXML round-trip.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnknownXmlBag {
    /// Raw XML child elements preserved verbatim in original sibling order.
    pub raw_children: Vec<String>,
    /// Unrecognized XML attributes `(qualified_name, value)`.
    pub extra_attributes: Vec<(String, String)>,
}

impl UnknownXmlBag {
    pub fn is_empty(&self) -> bool {
        self.raw_children.is_empty() && self.extra_attributes.is_empty()
    }
}

/// Tier-3 package-level untouched OPC parts store for lossless `.docx` round-trip.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OoxmlPassthroughStore {
    /// Untouched ZIP entries (`path -> exact raw bytes`), e.g. `word/diagrams/*`, `word/charts/*`,
    /// `customXml/*`, `word/vbaProject.bin`.
    pub untouched_parts: BTreeMap<String, Vec<u8>>,
    /// Extra `[Content_Types].xml` `<Override>` / `<Default>` raw XML elements.
    pub extra_content_types: Vec<String>,
    /// Extra package-level `_rels/.rels` relationship raw elements.
    pub extra_package_rels: Vec<String>,
    /// Extra `word/_rels/document.xml.rels` relationships preserved with stable `rId`.
    pub extra_document_rels: Vec<RawRelationship>,
    /// Preserved raw XML inside `word/settings.xml` not directly modeled.
    pub settings_extra_xml: Vec<String>,
    /// Relationships of header, footer and note parts, by story (`header1`, `footnotes`).
    #[serde(default)]
    pub story_rels: BTreeMap<String, Vec<RawRelationship>>,
    /// Table styles as read from the file.
    #[serde(default)]
    pub table_styles: BTreeMap<String, RawTableStyle>,
}

/// Source of a table style together with what Kata understood of it. The source is written back
/// for as long as the style is unchanged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawTableStyle {
    pub xml: String,
    pub parsed: TableStyleDef,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawRelationship {
    pub id: String,
    pub rel_type: String,
    pub target: String,
    pub target_mode: Option<String>,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SectionBreakType {
    #[default]
    NextPage,
    Continuous,
    EvenPage,
    OddPage,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Orientation {
    #[default]
    Portrait,
    Landscape,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Watermark {
    pub text: String,
    pub color: Color,
    pub font_family: String,
    pub diagonal: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SectionProps {
    pub page_width: Twip,
    pub page_height: Twip,
    pub orientation: Orientation,
    pub margin_top: Twip,
    pub margin_bottom: Twip,
    pub margin_left: Twip,
    pub margin_right: Twip,
    pub gutter: Twip,
    pub header_distance: Twip,
    pub footer_distance: Twip,
    pub break_type: SectionBreakType,
    pub different_first_page: bool,
    pub different_odd_even: bool,
    pub columns: u16,
    pub column_spacing: Twip,
    pub column_separator: bool,
    pub header_default: Option<u32>,
    pub header_first: Option<u32>,
    pub header_even: Option<u32>,
    pub footer_default: Option<u32>,
    pub footer_first: Option<u32>,
    pub footer_even: Option<u32>,
    pub watermark: Option<Watermark>,
    pub page_borders: CellBorders,
    /// Number of the first page. `None` counts on from the section before.
    #[serde(default)]
    pub page_number_start: Option<u32>,
    #[serde(default)]
    pub page_number_format: NumFmt,
    #[serde(default)]
    pub line_numbers: Option<LineNumbers>,
}

/// Numbers in the margin next to the lines of the text.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LineNumbers {
    /// Shows every n-th number.
    pub every: u16,
    pub restart: LineNumberRestart,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LineNumberRestart {
    #[default]
    Page,
    Section,
    Continuous,
}

impl Default for SectionProps {
    fn default() -> Self {
        Self {
            page_width: Twip::LETTER_WIDTH,
            page_height: Twip::LETTER_HEIGHT,
            orientation: Orientation::Portrait,
            margin_top: Twip::DEFAULT_MARGIN,
            margin_bottom: Twip::DEFAULT_MARGIN,
            margin_left: Twip::DEFAULT_MARGIN,
            margin_right: Twip::DEFAULT_MARGIN,
            gutter: Twip::ZERO,
            header_distance: Twip::DEFAULT_HEADER_FOOTER_DIST,
            footer_distance: Twip::DEFAULT_HEADER_FOOTER_DIST,
            break_type: SectionBreakType::NextPage,
            different_first_page: false,
            different_odd_even: false,
            columns: 1,
            column_spacing: Twip(720),
            column_separator: false,
            header_default: None,
            header_first: None,
            header_even: None,
            footer_default: None,
            footer_first: None,
            footer_even: None,
            watermark: None,
            page_borders: CellBorders::default(),
            page_number_start: None,
            page_number_format: NumFmt::Decimal,
            line_numbers: None,
        }
    }
}

impl SectionProps {
    pub fn content_width(&self) -> Twip {
        (self.page_width - self.margin_left - self.margin_right - self.gutter).max_zero()
    }

    pub fn content_height(&self) -> Twip {
        (self.page_height - self.margin_top - self.margin_bottom).max_zero()
    }
}

/// Normalized crop insets in permille (`0..=999`, e.g. `200` = 20% cropped from that edge).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ImageCrop {
    pub left_permille: u16,
    pub top_permille: u16,
    pub right_permille: u16,
    pub bottom_permille: u16,
}

/// Rotation and mirroring of a picture about its own centre (`a:xfrm`).
///
/// Width and height stored next to a transform are always those of the *unrotated* picture, as in
/// `DrawingML`; use [`ObjectTransform::bounds`] for the space the rotated picture occupies.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ObjectTransform {
    /// Clockwise rotation in 60000ths of a degree, normalized to `0..FULL_TURN`.
    pub rotation: i32,
    pub flip_h: bool,
    pub flip_v: bool,
}

impl ObjectTransform {
    pub const UNITS_PER_DEGREE: i32 = 60_000;
    pub const FULL_TURN: i32 = 360 * Self::UNITS_PER_DEGREE;

    #[must_use]
    pub fn with_rotation(self, units: i64) -> Self {
        Self {
            rotation: units.rem_euclid(i64::from(Self::FULL_TURN)) as i32,
            ..self
        }
    }

    /// Non-finite input leaves the rotation unchanged.
    #[must_use]
    pub fn with_degrees(self, degrees: f64) -> Self {
        if !degrees.is_finite() {
            return self;
        }
        let units = degrees.rem_euclid(360.0) * f64::from(Self::UNITS_PER_DEGREE);
        self.with_rotation(units.round() as i64)
    }

    pub fn degrees(self) -> f64 {
        f64::from(self.rotation) / f64::from(Self::UNITS_PER_DEGREE)
    }

    pub fn is_identity(self) -> bool {
        self == Self::default()
    }

    /// Axis-aligned rectangle covered by `frame` once rotated about its centre.
    pub fn bounding_rect(self, frame: RectTwip) -> RectTwip {
        let (w, h) = self.bounds(frame.width, frame.height);
        RectTwip::new(
            Twip(frame.x.0 + (frame.width.0 - w.0) / 2),
            Twip(frame.y.0 + (frame.height.0 - h.0) / 2),
            w,
            h,
        )
    }

    /// Affine `[a, b, c, d, e, f]` (`x' = ax + cy + e`, `y' = bx + dy + f`) mapping a picture's own
    /// `0..width` x `0..height` space to the page, given its unrotated top-left corner.
    pub fn matrix(self, x: f64, y: f64, width: f64, height: f64) -> [f64; 6] {
        let (sin, cos) = self.degrees().to_radians().sin_cos();
        let fx = if self.flip_h { -1.0 } else { 1.0 };
        let fy = if self.flip_v { -1.0 } else { 1.0 };
        let (a, b, c, d) = (cos * fx, sin * fx, -sin * fy, cos * fy);
        let (hw, hh) = (width * 0.5, height * 0.5);
        [
            a,
            b,
            c,
            d,
            x + hw - (a * hw + c * hh),
            y + hh - (b * hw + d * hh),
        ]
    }

    /// Axis-aligned size covered by a `width` x `height` picture once rotated.
    pub fn bounds(self, width: Twip, height: Twip) -> (Twip, Twip) {
        const QUARTER: i32 = 90 * ObjectTransform::UNITS_PER_DEGREE;
        // Quarter turns stay exact so repeated 90-degree rotation never drifts by a twip.
        if self.rotation % QUARTER == 0 {
            return if (self.rotation / QUARTER) % 2 == 0 {
                (width, height)
            } else {
                (height, width)
            };
        }
        let (sin, cos) = self.degrees().to_radians().sin_cos();
        let (w, h) = (f64::from(width.0), f64::from(height.0));
        (
            Twip((w * cos.abs() + h * sin.abs()).round() as i32),
            Twip((w * sin.abs() + h * cos.abs()).round() as i32),
        )
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WrapMode {
    #[default]
    Square,
    Tight,
    TopAndBottom,
    BehindText,
    InFrontOfText,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AnchorRelH {
    Page,
    #[default]
    Margin,
    Column,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AnchorRelV {
    Page,
    Margin,
    #[default]
    Paragraph,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FloatContent {
    Image {
        media_id: String,
        crop: ImageCrop,
        alt: String,
        #[serde(default)]
        transform: ObjectTransform,
    },
    TextBox {
        blocks: Vec<Block>,
        rotation_deg: i16,
        fill: Option<ColorValue>,
        border: Option<BorderSpec>,
    },
}

/// Anchored floating image or `DrawingML` text box (`wp:anchor`, `TC-OBJ-002`..`004`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FloatingObject {
    pub id: u32,
    pub anchor_para: NodeId,
    pub x_offset: Twip,
    pub y_offset: Twip,
    pub width: Twip,
    pub height: Twip,
    pub wrap_mode: WrapMode,
    pub rel_h: AnchorRelH,
    pub rel_v: AnchorRelV,
    pub content: FloatContent,
}

impl FloatingObject {
    pub fn transform(&self) -> ObjectTransform {
        match &self.content {
            FloatContent::Image { transform, .. } => *transform,
            FloatContent::TextBox { rotation_deg, .. } => {
                ObjectTransform::default().with_degrees(f64::from(*rotation_deg))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeaderFooterStory {
    pub id: u32,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteStory {
    pub id: u32,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InlineKind {
    Text(String),
    /// Soft line break (`Shift+Enter`, `<w:br/>`).
    SoftBreak,
    /// Explicit page break (`Ctrl+Enter`, `<w:br w:type="page"/>`).
    PageBreak,
    /// Explicit column break (`<w:br w:type="column"/>`).
    ColumnBreak,
    /// Tab character (`<w:tab/>`).
    Tab,
    /// Evaluated field (`PAGE`, `NUMPAGES`, `DATE`, etc.).
    Field {
        code: String,
        cached_result: String,
    },
    /// Inline image (`wp:inline`).
    InlineImage {
        media_id: String,
        width: Emu,
        height: Emu,
        crop: ImageCrop,
        alt: String,
        #[serde(default)]
        transform: ObjectTransform,
    },
    /// Footnote reference marker (`<w:footnoteReference w:id="..."/>`).
    FootnoteRef(u32),
    /// Endnote reference marker (`<w:endnoteReference w:id="..."/>`).
    EndnoteRef(u32),
    /// Office Math equation (`<m:oMath>` or centered `<m:oMathPara>`, `TC-OBJ-005`).
    Math {
        expr: MathExpr,
        display: bool,
    },
}

impl InlineKind {
    /// Logical byte length contributed to paragraph logical offset space.
    /// Text contributes `s.len()`; non-text atomic inline items contribute `1` logical byte
    /// (`\n`, `\x0c`, `\t`, or `\u{FFFC}` object replacement length in UTF-8 = 1 logical slot).
    pub fn logical_len(&self) -> usize {
        match self {
            Self::Text(s) => s.len(),
            Self::SoftBreak
            | Self::PageBreak
            | Self::ColumnBreak
            | Self::Tab
            | Self::InlineImage { .. }
            | Self::FootnoteRef(_)
            | Self::EndnoteRef(_)
            | Self::Math { .. } => 1,
            Self::Field { cached_result, .. } => cached_result.len().max(1),
        }
    }

    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s.as_str()),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub props: RunProps,
    pub content: InlineKind,
    pub revision: Option<RunRevision>,
    pub passthrough: Option<UnknownXmlBag>,
}

impl Run {
    pub fn text(text: impl Into<String>, props: RunProps) -> Self {
        Self {
            props,
            content: InlineKind::Text(text.into()),
            revision: None,
            passthrough: None,
        }
    }

    pub fn soft_break(props: RunProps) -> Self {
        Self {
            props,
            content: InlineKind::SoftBreak,
            revision: None,
            passthrough: None,
        }
    }

    pub fn page_break(props: RunProps) -> Self {
        Self {
            props,
            content: InlineKind::PageBreak,
            revision: None,
            passthrough: None,
        }
    }

    pub fn tab(props: RunProps) -> Self {
        Self {
            props,
            content: InlineKind::Tab,
            revision: None,
            passthrough: None,
        }
    }

    pub fn footnote_ref(id: u32, props: RunProps) -> Self {
        Self {
            props,
            content: InlineKind::FootnoteRef(id),
            revision: None,
            passthrough: None,
        }
    }

    pub fn math(expr: MathExpr, display: bool, props: RunProps) -> Self {
        Self {
            props,
            content: InlineKind::Math { expr, display },
            revision: None,
            passthrough: None,
        }
    }

    pub fn logical_len(&self) -> usize {
        self.content.logical_len()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HyperlinkSpan {
    pub id: u32,
    pub target: String,
    pub tooltip: Option<String>,
    pub start_offset: usize,
    pub end_offset: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookmarkSpan {
    pub id: u32,
    pub name: String,
    pub start_para: NodeId,
    pub start_offset: usize,
    pub end_para: NodeId,
    pub end_offset: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Paragraph {
    pub id: NodeId,
    pub props: ParagraphProps,
    pub runs: Vec<Run>,
    pub hyperlinks: Vec<HyperlinkSpan>,
    pub passthrough: Option<UnknownXmlBag>,
}

impl Paragraph {
    pub fn new(id: NodeId, props: ParagraphProps) -> Self {
        Self {
            id,
            props,
            runs: Vec::new(),
            hyperlinks: Vec::new(),
            passthrough: None,
        }
    }

    pub fn with_text(id: NodeId, text: impl Into<String>, props: ParagraphProps) -> Self {
        let s = text.into();
        let runs = if s.is_empty() {
            Vec::new()
        } else {
            vec![Run::text(s, RunProps::default())]
        };
        Self {
            id,
            props,
            runs,
            hyperlinks: Vec::new(),
            passthrough: None,
        }
    }

    /// Concatenated logical plain text of the paragraph (`\t` for tab, `\n` for soft break).
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for run in &self.runs {
            match &run.content {
                InlineKind::Text(s) => out.push_str(s),
                InlineKind::SoftBreak => out.push('\n'),
                InlineKind::PageBreak | InlineKind::ColumnBreak => out.push('\x0c'),
                InlineKind::Tab => out.push('\t'),
                InlineKind::Field { cached_result, .. } => {
                    if cached_result.is_empty() {
                        out.push(' ');
                    } else {
                        out.push_str(cached_result);
                    }
                }
                InlineKind::InlineImage { .. }
                | InlineKind::FootnoteRef(_)
                | InlineKind::EndnoteRef(_)
                | InlineKind::Math { .. } => out.push(' '),
            }
        }
        out
    }

    pub fn logical_len(&self) -> usize {
        self.runs.iter().map(Run::logical_len).sum()
    }

    /// Checks whether `offset` lies on a valid UTF-8 and Unicode extended grapheme boundary.
    pub fn is_valid_grapheme_boundary(&self, offset: usize) -> bool {
        let text = self.plain_text();
        if offset > text.len() {
            return false;
        }
        if offset == 0 || offset == text.len() {
            return true;
        }
        if !text.is_char_boundary(offset) {
            return false;
        }
        text.grapheme_indices(true).any(|(idx, _)| idx == offset)
    }

    /// Returns the previous grapheme cluster boundary strictly before `offset` (or 0).
    pub fn prev_grapheme_boundary(&self, offset: usize) -> usize {
        let text = self.plain_text();
        let clamped = offset.min(text.len());
        let mut prev = 0;
        for (idx, _) in text.grapheme_indices(true) {
            if idx >= clamped {
                break;
            }
            prev = idx;
        }
        prev
    }

    /// Returns the next grapheme cluster boundary strictly after `offset` (or `len`).
    pub fn next_grapheme_boundary(&self, offset: usize) -> usize {
        let text = self.plain_text();
        let clamped = offset.min(text.len());
        for (idx, g) in text.grapheme_indices(true) {
            let end = idx + g.len();
            if end > clamped {
                return end;
            }
        }
        text.len()
    }

    /// Coalesces adjacent text runs with identical `RunProps` and no passthrough metadata,
    /// and removes empty text runs (`INV-05`).
    pub fn normalize_runs(&mut self) {
        let mut out: Vec<Run> = Vec::with_capacity(self.runs.len());
        for run in self.runs.drain(..) {
            if let InlineKind::Text(ref s) = run.content
                && s.is_empty()
                && run.passthrough.is_none()
            {
                continue;
            }
            if let Some(last) = out.last_mut()
                && last.props == run.props
                && last.revision == run.revision
                && last.passthrough.is_none()
                && run.passthrough.is_none()
                && let (InlineKind::Text(prev_s), InlineKind::Text(cur_s)) =
                    (&mut last.content, &run.content)
            {
                prev_s.push_str(cur_s);
                continue;
            }
            out.push(run);
        }
        self.runs = out;
    }

    /// Returns the `RunProps` effective at `offset` (used when inserting new text).
    pub fn run_props_at(&self, offset: usize) -> RunProps {
        let mut cursor = 0;
        for run in &self.runs {
            let len = run.logical_len();
            if offset <= cursor + len {
                return run.props.clone();
            }
            cursor += len;
        }
        self.runs
            .last()
            .map(|r| r.props.clone())
            .unwrap_or_default()
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VMerge {
    #[default]
    None,
    Restart,
    Continue,
}

/// Room between the sides of a cell and its contents. `None` keeps what applies otherwise.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CellMargins {
    pub top: Option<Twip>,
    pub left: Option<Twip>,
    pub bottom: Option<Twip>,
    pub right: Option<Twip>,
}

impl CellMargins {
    /// What Word uses when a table does not say anything: 0.075 inch at the sides.
    pub const WORD: Self = Self::new(Twip(0), Twip(108));

    pub const fn new(above_and_below: Twip, sides: Twip) -> Self {
        Self {
            top: Some(above_and_below),
            left: Some(sides),
            bottom: Some(above_and_below),
            right: Some(sides),
        }
    }

    /// These margins, with those of `other` where nothing is set.
    #[must_use]
    pub fn or(self, other: Self) -> Self {
        Self {
            top: self.top.or(other.top),
            left: self.left.or(other.left),
            bottom: self.bottom.or(other.bottom),
            right: self.right.or(other.right),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableCell {
    pub grid_span: u16,
    pub v_merge: VMerge,
    pub width: Option<Twip>,
    pub width_pct: Option<Pct50>,
    pub borders: CellBorders,
    pub shading: Option<ColorValue>,
    pub v_align: CellVerticalAlign,
    /// Overrides the margins of the table.
    #[serde(default)]
    pub margins: CellMargins,
    /// Properties Kata has no setting for, as raw XML.
    #[serde(default)]
    pub extra_props: Vec<String>,
    pub blocks: Vec<Block>,
}

impl TableCell {
    pub fn simple(para_id: NodeId) -> Self {
        Self {
            grid_span: 1,
            v_merge: VMerge::None,
            width: None,
            width_pct: None,
            borders: CellBorders::default(),
            shading: None,
            v_align: CellVerticalAlign::Top,
            margins: CellMargins::default(),
            extra_props: Vec::new(),
            blocks: vec![Block::Paragraph(para_id)],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableRow {
    pub is_header: bool,
    pub cant_split: bool,
    pub height: Option<Twip>,
    pub cells: Vec<TableCell>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Table {
    pub id: NodeId,
    pub style_id: Option<String>,
    pub auto_fit: TableAutoFit,
    pub width_pct: Option<Pct50>,
    /// Distance from the left margin; see [`Table::edge_indent`].
    #[serde(default)]
    pub indent: Option<Twip>,
    /// Borders of every cell.
    pub borders: CellBorders,
    /// Overrides `borders` along the outline of the table.
    #[serde(default)]
    pub outer_borders: CellBorders,
    #[serde(default)]
    pub cell_margins: CellMargins,
    pub first_row: bool,
    pub last_row: bool,
    pub first_col: bool,
    pub last_col: bool,
    pub band_rows: bool,
    pub band_cols: bool,
    pub grid_cols: Vec<Twip>,
    pub rows: Vec<TableRow>,
    pub passthrough: Option<UnknownXmlBag>,
}

impl Table {
    /// Where the left edge of the table is, from the left margin. Before Word 2013 the indent
    /// was measured to the text in the first cell; files keep the mode they were made in.
    pub fn edge_indent(&self, doc: &crate::Document) -> Twip {
        let Some(indent) = self.indent else {
            return Twip::ZERO;
        };
        let old = doc.passthrough.settings_extra_xml.iter().any(|xml| {
            xml.contains("compatibilityMode")
                && ["11", "12", "14"]
                    .iter()
                    .any(|mode| xml.contains(&format!("w:val=\"{mode}\"")))
        });
        if old {
            let margin = self.cell_margins.or(CellMargins::WORD).left;
            indent - margin.unwrap_or_default()
        } else {
            indent
        }
    }

    pub fn style_flags(&self) -> TableStyleFlags {
        TableStyleFlags {
            first_row: self.first_row,
            last_row: self.last_row,
            first_col: self.first_col,
            last_col: self.last_col,
            band_rows: self.band_rows,
            band_cols: self.band_cols,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Block {
    Paragraph(NodeId),
    Table(NodeId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Section {
    pub props: SectionProps,
    pub blocks: Vec<Block>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CompatFlags {
    /// When `false` (classic Word default), justified lines ending with `Shift+Enter` expand.
    /// When `true` (Word 2013+ compat), `Shift+Enter` lines do NOT stretch across the page.
    pub do_not_expand_shift_return: bool,
    pub use_single_border_for_contiguous_cells: bool,
}

impl Default for CompatFlags {
    fn default() -> Self {
        Self {
            do_not_expand_shift_return: true,
            use_single_border_for_contiguous_cells: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentSettings {
    pub default_tab_stop: Twip,
    pub compat: CompatFlags,
    pub zoom_percent: u16,
    /// Colour of the paper, on screen and in exported files.
    #[serde(default)]
    pub page_color: Option<Color>,
}

impl Default for DocumentSettings {
    fn default() -> Self {
        Self {
            default_tab_stop: Twip::DEFAULT_TAB_STOP,
            compat: CompatFlags::default(),
            zoom_percent: 100,
            page_color: None,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DocPos {
    pub story: StoryId,
    pub paragraph: NodeId,
    pub byte_offset: usize,
    pub affinity: CaretAffinity,
}

impl DocPos {
    pub const fn body(paragraph: NodeId, byte_offset: usize) -> Self {
        Self {
            story: StoryId::Body,
            paragraph,
            byte_offset,
            affinity: CaretAffinity::Downstream,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Selection {
    pub anchor: DocPos,
    pub head: DocPos,
}

impl Selection {
    pub const fn caret(pos: DocPos) -> Self {
        Self {
            anchor: pos,
            head: pos,
        }
    }

    pub fn is_collapsed(&self) -> bool {
        self.anchor.story == self.head.story
            && self.anchor.paragraph == self.head.paragraph
            && self.anchor.byte_offset == self.head.byte_offset
    }
}
