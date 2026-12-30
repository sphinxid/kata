//! Content controls: parts of a document to fill in, such as a text field, a list or a date.
//!
//! A control is a marked range like a bookmark, see [`BookmarkSpan::control`], so it moves with
//! the text. What is filled in is ordinary text. While nothing is filled in, a hint stands there.

use kata_primitives::{Color, NodeId};
use serde::{Deserialize, Serialize};

use crate::{
    Block, BookmarkSpan, DocOp, DocPos, Document, InlineKind, ModelError, Paragraph, RunProps,
    Table, Transaction,
};

/// One entry of a list to choose from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Choice {
    /// What is shown and filled in.
    pub name: String,
    pub value: String,
}

/// A character of a font.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Tick {
    pub letter: char,
    pub font: String,
}

impl Tick {
    pub fn new(letter: char) -> Self {
        Self {
            letter,
            font: "MS Gothic".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ControlKind {
    /// Text with formats, pictures and tables.
    RichText,
    /// Text that looks the same all over.
    Text {
        lines: bool,
    },
    Picture,
    /// Something from the collection of building blocks.
    Blocks {
        gallery: String,
        category: String,
    },
    CheckBox {
        on: bool,
        yes: Tick,
        no: Tick,
    },
    /// A list, or anything else.
    ComboBox(Vec<Choice>),
    DropDown(Vec<Choice>),
    Date {
        /// How it is shown, as in `d MMMM yyyy`.
        picture: String,
        language: String,
        /// `2026-12-29T00:00:00Z`
        value: String,
    },
    /// A part that can be there several times. Each of them is an [`ControlKind::Item`].
    Repeating {
        name: String,
        fixed_count: bool,
    },
    Item,
    /// Only the controls inside can be changed.
    Group,
}

impl ControlKind {
    pub fn check_box() -> Self {
        Self::CheckBox {
            on: false,
            yes: Tick::new('\u{2612}'),
            no: Tick::new('\u{2610}'),
        }
    }

    pub fn date() -> Self {
        Self::Date {
            picture: "M/d/yyyy".into(),
            language: "en-US".into(),
            value: String::new(),
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::RichText => "Rich Text",
            Self::Text { .. } => "Plain Text",
            Self::Picture => "Picture",
            Self::Blocks { .. } => "Building Block Gallery",
            Self::CheckBox { .. } => "Check Box",
            Self::ComboBox(_) => "Combo Box",
            Self::DropDown(_) => "Drop-Down List",
            Self::Date { .. } => "Date Picker",
            Self::Repeating { .. } => "Repeating Section",
            Self::Item => "Section",
            Self::Group => "Group",
        }
    }

    /// What Word shows while nothing is filled in.
    pub fn hint(&self) -> &'static str {
        match self {
            Self::DropDown(_) | Self::ComboBox(_) => "Choose an item.",
            Self::Blocks { .. } => "Choose a building block.",
            Self::Date { .. } => "Click or tap to enter a date.",
            Self::Repeating { .. } | Self::Item => {
                "Enter any content that you want to repeat, including other content controls. \
                 You can also insert this control around table rows in order to repeat parts of \
                 a table."
            }
            Self::Picture => "Click to add a picture",
            _ => "Click or tap here to enter text.",
        }
    }

    /// Whether text can be typed into it.
    pub fn takes_text(&self) -> bool {
        !matches!(
            self,
            Self::DropDown(_) | Self::CheckBox { .. } | Self::Picture
        )
    }

    /// Whether it can hold paragraphs, tables and other controls.
    pub fn takes_blocks(&self) -> bool {
        matches!(
            self,
            Self::RichText
                | Self::Blocks { .. }
                | Self::Repeating { .. }
                | Self::Item
                | Self::Group
        )
    }
}

/// How the edge of a control is shown while the cursor is in it.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ControlLook {
    #[default]
    Box,
    /// Marks at the start and the end, always.
    Tags,
    Hidden,
}

/// What a control is around, from the inside to the outside.
#[derive(
    Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum ControlLevel {
    /// Part of a paragraph.
    #[default]
    Text,
    /// Whole paragraphs and tables.
    Blocks,
    Cells,
    Rows,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ContentControl {
    pub kind: ControlKind,
    pub level: ControlLevel,
    pub title: String,
    pub tag: String,
    /// What stands there while nothing is filled in.
    pub hint: String,
    /// The text in it is only the hint.
    pub is_empty: bool,
    /// The control cannot be deleted.
    pub keep: bool,
    /// What is in it cannot be changed.
    pub fixed: bool,
    /// The control goes away with the first change.
    pub once: bool,
    pub look: ControlLook,
    pub color: Option<Color>,
    /// The number of the control in the file.
    pub number: Option<i64>,
    /// Properties that are kept for other programs, as elements.
    pub extras: Vec<String>,
}

impl ContentControl {
    pub fn new(kind: ControlKind) -> Self {
        Self {
            hint: kind.hint().into(),
            is_empty: false,
            level: ControlLevel::Text,
            title: String::new(),
            tag: String::new(),
            keep: false,
            fixed: false,
            once: false,
            look: ControlLook::Box,
            color: None,
            number: None,
            extras: Vec::new(),
            kind,
        }
    }

    /// What is written at its edge.
    pub fn caption(&self) -> &str {
        if self.title.is_empty() {
            self.kind.name()
        } else {
            &self.title
        }
    }
}

/// The style of hints.
pub const HINT_STYLE: &str = "PlaceholderText";

/// The picture in a picture control that is still empty, and its size.
pub const PICTURE_HINT: &str = "picture-hint.png";
const PICTURE_HINT_SIZE: kata_primitives::Emu = kata_primitives::Emu(1_524_000);

/// Where text goes that is put in at the edge of a control.
#[derive(Copy, Clone, Default)]
pub(crate) struct Side {
    /// Into none of them
    pub beside: bool,
    /// Into this one, and those around it
    pub within: Option<u32>,
    pub filling: bool,
}

/// What a change touches: a paragraph and a range in it, and whether its end belongs to it.
struct Touched {
    para: NodeId,
    start: usize,
    end: usize,
    whole: bool,
}

/// Places in a hint where something was to be put in. It went to the start of the control instead.
#[derive(Default)]
pub(crate) struct Cleared {
    /// Paragraph, start of the control, and how far behind it the place was
    at: Vec<(NodeId, usize, usize)>,
}

impl Cleared {
    /// Where a place of the unchanged transaction is.
    pub(crate) fn moved(&self, mut place: DocPos) -> DocPos {
        for (para, start, by) in &self.at {
            if place.paragraph == *para && place.byte_offset > *start {
                place.byte_offset = place.byte_offset.saturating_sub(*by).max(*start);
            }
        }
        place
    }
}

impl BookmarkSpan {
    pub fn control(&self) -> Option<&ContentControl> {
        self.control.as_deref()
    }

    fn level(&self) -> ControlLevel {
        self.control().map(|c| c.level).unwrap_or_default()
    }

    pub fn is_blank(&self) -> bool {
        self.start_para == self.end_para && self.start_offset == self.end_offset
    }

    pub fn start(&self) -> DocPos {
        DocPos::body(self.start_para, self.start_offset)
    }

    pub fn end(&self) -> DocPos {
        DocPos::body(self.end_para, self.end_offset)
    }
}

impl Document {
    pub fn controls(&self) -> impl Iterator<Item = (&BookmarkSpan, &ContentControl)> {
        let marks = self.bookmarks.values();
        marks.filter_map(|b| b.control.as_deref().map(|c| (b, c)))
    }

    pub fn control(&self, id: u32) -> Option<&ContentControl> {
        self.bookmarks.get(&id)?.control()
    }

    pub fn next_mark_id(&self) -> u32 {
        self.bookmarks.keys().next_back().map_or(1, |id| id + 1)
    }

    /// The paragraphs of a mark, from the first to the last one, in the order of the text.
    pub fn marked_paragraphs(&self, mark: &BookmarkSpan) -> Vec<NodeId> {
        if mark.start_para == mark.end_para {
            return vec![mark.start_para];
        }
        let ids = self.story_paragraph_ids(mark.start_para);
        let place = |id| ids.iter().position(|p| *p == id);
        match (place(mark.start_para), place(mark.end_para)) {
            (Some(a), Some(b)) if a <= b => ids[a..=b].to_vec(),
            _ => Vec::new(),
        }
    }

    /// Whether a mark reaches around a range. The edges belong to it.
    pub fn mark_holds(&self, mark: &BookmarkSpan, para: NodeId, start: usize, end: usize) -> bool {
        if para == mark.start_para && start < mark.start_offset
            || para == mark.end_para && end > mark.end_offset
        {
            return false;
        }
        if mark.start_para == mark.end_para {
            return para == mark.start_para;
        }
        para == mark.start_para
            || para == mark.end_para
            || self.marked_paragraphs(mark).contains(&para)
    }

    /// Controls around a place, the innermost first.
    pub fn controls_at(&self, place: DocPos) -> Vec<u32> {
        let (para, at) = (place.paragraph, place.byte_offset);
        let mut found: Vec<(usize, usize, ControlLevel, u32)> = Vec::new();
        for (mark, _) in self.controls() {
            if self.mark_holds(mark, para, at, at) {
                let paragraphs = self.marked_paragraphs(mark).len();
                let len = if paragraphs == 1 {
                    mark.end_offset - mark.start_offset
                } else {
                    usize::MAX
                };
                found.push((paragraphs, len, mark.level(), mark.id));
            }
        }
        // Of two around the same text the later one is inside.
        found.sort_by_key(|(paragraphs, len, level, id)| {
            (*paragraphs, *len, *level, std::cmp::Reverse(*id))
        });
        found.into_iter().map(|(.., id)| id).collect()
    }

    /// Controls that lie inside of another one.
    pub fn controls_in(&self, outer: u32) -> Vec<u32> {
        let Some(around) = self.bookmarks.get(&outer) else {
            return Vec::new();
        };
        let paragraphs = self.marked_paragraphs(around);
        let inside = |m: &BookmarkSpan| {
            m.id != outer
                && paragraphs.contains(&m.start_para)
                && paragraphs.contains(&m.end_para)
                && (m.start_para != around.start_para || m.start_offset >= around.start_offset)
                && (m.end_para != around.end_para || m.end_offset <= around.end_offset)
                // Of two around the same text the later one is inside.
                && ((m.start(), m.end()) != (around.start(), around.end())
                    || (std::cmp::Reverse(m.level()), m.id)
                        > (std::cmp::Reverse(around.level()), outer))
        };
        let mut found: Vec<(usize, usize, std::cmp::Reverse<ControlLevel>, u32)> = self
            .controls()
            .filter(|(m, _)| inside(m))
            .map(|(m, _)| {
                let at = paragraphs.iter().position(|p| *p == m.start_para);
                let level = std::cmp::Reverse(m.level());
                (at.unwrap_or(0), m.start_offset, level, m.id)
            })
            .collect();
        found.sort_unstable();
        found.into_iter().map(|(.., id)| id).collect()
    }

    /// Changes that put other text into a control, all of it in its first paragraph.
    pub fn fill_control(&self, id: u32, text: &str, control: ContentControl) -> Vec<DocOp> {
        let Some(mark) = self.bookmarks.get(&id) else {
            return Vec::new();
        };
        if mark.start_para != mark.end_para {
            return Vec::new();
        }
        let (para, start) = (mark.start_para, mark.start_offset);
        let mut props = self
            .paragraph(para)
            .map(|p| p.run_props_at(start + usize::from(!mark.is_blank())))
            .unwrap_or_default();
        if props.char_style.as_deref() == Some(HINT_STYLE) {
            props.char_style = None;
        }
        if let ControlKind::CheckBox { on, yes, no } = &control.kind {
            let tick = if *on { yes } else { no };
            props.font = Some(crate::FontRef::Direct(tick.font.clone()));
        }
        let mut ops = vec![DocOp::UpsertBookmark {
            bookmark: BookmarkSpan {
                control: Some(Box::new(ContentControl {
                    is_empty: false,
                    // Not before the text is there
                    once: false,
                    ..control.clone()
                })),
                ..mark.clone()
            },
        }];
        if !mark.is_blank() {
            ops.push(DocOp::DeleteRange {
                para,
                start,
                end: mark.end_offset,
            });
        }
        let mut at = start;
        for (n, line) in text.split('\n').enumerate() {
            if n > 0 {
                ops.push(DocOp::InsertInline {
                    para,
                    offset: at,
                    item: InlineKind::SoftBreak,
                    props: props.clone(),
                });
                at += 1;
            }
            if !line.is_empty() {
                ops.push(DocOp::InsertText {
                    para,
                    offset: at,
                    text: line.to_string(),
                    props: props.clone(),
                });
                at += line.len();
            }
        }
        if control.once {
            ops.push(DocOp::RemoveBookmark { id });
        } else {
            ops.push(DocOp::UpsertBookmark {
                bookmark: BookmarkSpan {
                    end_offset: at,
                    control: Some(Box::new(ContentControl {
                        is_empty: false,
                        ..control
                    })),
                    ..mark.clone()
                },
            });
        }
        ops
    }

    fn touched(&self, op: &DocOp) -> Vec<Touched> {
        let len = |id: &NodeId| self.paragraph(*id).map_or(0, Paragraph::logical_len);
        let whole = |id: NodeId| Touched {
            para: id,
            start: 0,
            end: len(&id),
            whole: true,
        };
        let of_block = |section: usize, block: usize| {
            let block = self.sections.get(section).and_then(|s| s.blocks.get(block));
            let mut ids = Vec::new();
            self.collect_paragraphs(block.map_or(&[], std::slice::from_ref), &mut ids);
            ids.into_iter().map(whole).collect()
        };
        match op {
            DocOp::InsertText { para, offset, .. }
            | DocOp::InsertInline { para, offset, .. }
            | DocOp::SplitParagraph { para, offset, .. } => vec![Touched {
                para: *para,
                start: *offset,
                end: *offset,
                whole: false,
            }],
            DocOp::DeleteRange { para, start, end }
            | DocOp::FormatRange {
                para, start, end, ..
            }
            | DocOp::ClearDirectRunFormat { para, start, end }
            | DocOp::MarkRevision {
                para, start, end, ..
            }
            | DocOp::SetHyperlink {
                para, start, end, ..
            } => vec![Touched {
                para: *para,
                start: *start,
                end: *end,
                whole: false,
            }],
            DocOp::ReplaceRuns { para, .. } | DocOp::SetParagraphProps { para, .. } => {
                vec![whole(*para)]
            }
            DocOp::MergeParagraphWithNext { para } => vec![Touched {
                para: *para,
                start: len(para),
                end: len(para),
                whole: true,
            }],
            DocOp::DeleteParagraph {
                section_idx,
                block_idx,
            }
            | DocOp::DeleteTable {
                section_idx,
                block_idx,
            } => of_block(*section_idx, *block_idx),
            DocOp::ReplaceTable {
                remove_paragraphs, ..
            } => remove_paragraphs.iter().copied().map(whole).collect(),
            _ => Vec::new(),
        }
    }

    /// Refuses changes inside of controls whose content cannot be changed.
    pub(crate) fn check_controls(&self, op: &DocOp, filling: bool) -> Result<(), ModelError> {
        if self.controls().next().is_none() {
            return Ok(());
        }
        let refuse = |why: &str| Err(ModelError::Protected(why.into()));
        for t in self.touched(op) {
            for (mark, control) in self.controls() {
                let (para, start, end) = (t.para, t.start, t.end);
                let holds = self.mark_holds(mark, para, start, end);
                let at_edge = start == end
                    && !mark.is_blank()
                    && ((para, start) == (mark.start_para, mark.start_offset)
                        || (para, start) == (mark.end_para, mark.end_offset));
                let types = matches!(op, DocOp::InsertText { .. } | DocOp::InsertInline { .. });
                if !control.kind.takes_text() && !filling && types && holds && !at_edge {
                    return refuse("choose from what this control offers");
                }
                if control.fixed {
                    let all = para == mark.start_para
                        && para == mark.end_para
                        && start <= mark.start_offset
                        && end >= mark.end_offset
                        && !control.keep
                        && matches!(op, DocOp::DeleteRange { .. });
                    // Part of it, or an end of it
                    let overlaps = holds && !at_edge
                        || para == mark.start_para
                            && start < mark.start_offset
                            && end > mark.start_offset
                        || para == mark.end_para
                            && start < mark.end_offset
                            && end > mark.end_offset;
                    if overlaps && !all {
                        return refuse("the text in this control is locked");
                    }
                }
                if control.kind == ControlKind::Group && holds && !filling {
                    let inner = self.controls_in(mark.id);
                    let free = inner.iter().filter_map(|id| self.bookmarks.get(id));
                    let mut free =
                        free.filter(|m| !t.whole && self.mark_holds(m, para, start, end));
                    if free.next().is_none() {
                        return refuse("only the controls in this group can be filled in");
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether a change fills in a control, as is allowed in a protected form.
    pub(crate) fn fills_form(&self, op: &DocOp) -> bool {
        let fillable = |t: &Touched| {
            self.controls().any(|(mark, control)| {
                !control.fixed
                    && !matches!(control.kind, ControlKind::Group)
                    && self.mark_holds(mark, t.para, t.start, t.end)
                    && (!t.whole || mark.start_para != mark.end_para)
            })
        };
        match op {
            DocOp::UpsertBookmark { bookmark } => {
                let (Some(new), Some(old)) = (bookmark.control(), self.control(bookmark.id)) else {
                    return false;
                };
                // Only what is filled in may differ.
                let mut plain = new.clone();
                plain.is_empty = old.is_empty;
                plain.once = old.once;
                match (&mut plain.kind, &old.kind) {
                    (
                        ControlKind::CheckBox { on, .. },
                        ControlKind::CheckBox { on: before, .. },
                    ) => *on = *before,
                    (ControlKind::Date { value, .. }, ControlKind::Date { value: before, .. }) => {
                        value.clone_from(before);
                    }
                    _ => {}
                }
                plain == *old && !old.fixed
            }
            DocOp::RemoveBookmark { id } => self.control(*id).is_some_and(|c| c.once),
            DocOp::AddMedia { .. } => true,
            _ => {
                let touched = self.touched(op);
                !touched.is_empty() && touched.iter().all(fillable)
            }
        }
    }

    /// The control with only a hint in it that a change types into.
    fn hint_under(&self, op: &DocOp, beside: &[BookmarkSpan], side: Side) -> Option<&BookmarkSpan> {
        let (para, at) = match op {
            DocOp::InsertText { para, offset, .. }
            | DocOp::InsertInline { para, offset, .. }
            | DocOp::SplitParagraph { para, offset, .. } => (*para, *offset),
            _ => return None,
        };
        let around = |m: &BookmarkSpan| {
            let at_edge = (para, at) == (m.start_para, m.start_offset)
                || (para, at) == (m.end_para, m.end_offset);
            // A paragraph that ends beside a control does not go through it.
            let splits = matches!(op, DocOp::SplitParagraph { .. }) && side.within != Some(m.id);
            self.mark_holds(m, para, at, at)
                && !(at_edge && (side.beside || splits))
                && beside.iter().all(|b| b.id != m.id)
        };
        let hints = self.controls().filter(|(m, c)| c.is_empty && around(m));
        let mut hints = hints.map(|(m, _)| m);
        let first = hints.next()?;
        let wanted = |m: &&BookmarkSpan| Some(m.id) == side.within;
        Some(
            hints
                .find(wanted)
                .filter(|_| !wanted(&first))
                .unwrap_or(first),
        )
    }

    /// Takes the hint out of a control before something is typed into it.
    pub(crate) fn clear_hint(
        &self,
        op: DocOp,
        beside: &[BookmarkSpan],
        side: Side,
        cleared: &mut Cleared,
    ) -> Vec<DocOp> {
        let Some(mark) = self.hint_under(&op, beside, side) else {
            return vec![op];
        };
        let (para, start, end) = (mark.start_para, mark.start_offset, mark.end_offset);
        if mark.start_para != mark.end_para {
            return vec![op];
        }
        let mut control = mark.control.clone();
        if let Some(control) = &mut control {
            control.is_empty = false;
        }
        let marked = BookmarkSpan {
            control,
            ..mark.clone()
        };
        let mut op = op;
        if let DocOp::InsertText { offset, props, .. } | DocOp::InsertInline { offset, props, .. } =
            &mut op
        {
            cleared.at.push((para, start, *offset - start));
            *offset = start;
            if props.char_style.as_deref() == Some(HINT_STYLE) {
                props.char_style = None;
            }
        }
        if let DocOp::SplitParagraph { offset, .. } = &mut op {
            *offset = start;
        }
        let mut ops = Vec::new();
        if start < end {
            ops.push(DocOp::DeleteRange { para, start, end });
        }
        // Deleting everything can take the mark along, so it is put there again.
        ops.push(DocOp::UpsertBookmark {
            bookmark: BookmarkSpan {
                end_offset: start,
                ..marked
            },
        });
        ops.push(op);
        ops
    }

    /// The controls that are not around the one that text goes into.
    pub(crate) fn apart(&self, side: Side) -> Vec<u32> {
        let Some(within) = side.within.filter(|w| self.control(*w).is_some()) else {
            return Vec::new();
        };
        let ids = self.controls().map(|(m, _)| m.id);
        ids.filter(|id| *id != within && !self.controls_in(*id).contains(&within))
            .collect()
    }

    /// Controls that start or end where something is put in, and that it does not belong to.
    pub(crate) fn controls_beside(
        &self,
        op: &DocOp,
        side: Side,
        apart: &[u32],
    ) -> Vec<BookmarkSpan> {
        let (DocOp::InsertText { para, offset, .. } | DocOp::InsertInline { para, offset, .. }) =
            op
        else {
            return Vec::new();
        };
        let place = (*para, *offset);
        let closed = |c: &ContentControl| c.fixed || !c.kind.takes_text();
        self.controls()
            .filter(|(m, c)| {
                !m.is_blank()
                    && ((m.start_para, m.start_offset) == place
                        || (m.end_para, m.end_offset) == place)
                    && (side.beside || apart.contains(&m.id) || (closed(c) && !side.filling))
            })
            .map(|(m, _)| m.clone())
            .collect()
    }

    /// Beside the controls of a form nothing can be typed.
    pub(crate) fn check_beside(
        &self,
        op: &DocOp,
        edges: &[BookmarkSpan],
    ) -> Result<(), ModelError> {
        if edges.is_empty() || self.editing() != crate::Editing::Forms || self.in_open_part(op) {
            return Ok(());
        }
        let why = "only forms may be filled in in this document";
        Err(ModelError::Protected(why.into()))
    }

    /// Keeps text that is typed right beside a control out of it.
    pub(crate) fn beside(&self, op: &DocOp, before: &[BookmarkSpan]) -> Vec<DocOp> {
        let (para, at, len) = match op {
            DocOp::InsertText {
                para, offset, text, ..
            } => (*para, *offset, text.len()),
            DocOp::InsertInline {
                para, offset, item, ..
            } => (*para, *offset, item.logical_len()),
            _ => return Vec::new(),
        };
        let mut ops = Vec::new();
        for old in before {
            if old.control.is_none() || old.is_blank() {
                continue;
            }
            let Some(now) = self.bookmarks.get(&old.id) else {
                continue;
            };
            let mut mark = now.clone();
            if (old.end_para, old.end_offset) == (para, at) {
                (mark.end_para, mark.end_offset) = (para, at);
            }
            if (old.start_para, old.start_offset) == (para, at) {
                mark.start_offset = at + len;
            }
            if mark != *now {
                ops.push(DocOp::UpsertBookmark { bookmark: mark });
            }
        }
        ops
    }

    /// Puts what stands in an empty control into one that became empty. One of them at a time,
    /// because that moves the others.
    pub(crate) fn next_hint(&self, before: &Self, side: Side) -> Vec<DocOp> {
        let blank = self.controls().filter(|(mark, control)| {
            let has_hint = !control.hint.is_empty()
                || matches!(
                    control.kind,
                    ControlKind::Picture | ControlKind::CheckBox { .. }
                );
            mark.is_blank() && has_hint && self.paragraphs.contains_key(&mark.start_para)
        });
        // The later one of two at the same place is inside, and the outer one gets it that way.
        let Some((mark, control)) = blank.last() else {
            return Vec::new();
        };
        let (para, offset) = (mark.start_para, mark.start_offset);
        let mut empty = control.clone();
        empty.is_empty = true;
        let mut ops = Vec::new();
        let around = self.paragraph(para).map(|p| p.run_props_at(offset));
        let len = match &mut empty.kind {
            ControlKind::CheckBox { on, no, .. } => {
                *on = false;
                empty.is_empty = false;
                ops.push(DocOp::InsertText {
                    para,
                    offset,
                    text: no.letter.to_string(),
                    props: RunProps {
                        font: Some(crate::FontRef::Direct(no.font.clone())),
                        ..around.unwrap_or_default()
                    },
                });
                no.letter.len_utf8()
            }
            ControlKind::Picture => {
                if !self.media.contains_key(PICTURE_HINT) {
                    ops.push(DocOp::AddMedia {
                        media_id: PICTURE_HINT.into(),
                        bytes: include_bytes!("../assets/picture_hint.png").to_vec(),
                    });
                }
                ops.push(DocOp::InsertInline {
                    para,
                    offset,
                    item: InlineKind::InlineImage {
                        media_id: PICTURE_HINT.into(),
                        width: PICTURE_HINT_SIZE,
                        height: PICTURE_HINT_SIZE,
                        crop: crate::ImageCrop::default(),
                        alt: control.kind.hint().into(),
                        transform: crate::ObjectTransform::default(),
                        format: Box::default(),
                    },
                    props: RunProps::default(),
                });
                1
            }
            kind => {
                if let ControlKind::Date { value, .. } = kind {
                    value.clear();
                }
                if !self.styles.styles.contains_key(HINT_STYLE) {
                    ops.push(DocOp::UpsertStyle {
                        style: Box::new(crate::StyleDef::hints()),
                    });
                }
                ops.push(DocOp::InsertText {
                    para,
                    offset,
                    text: control.hint.clone(),
                    props: RunProps {
                        char_style: Some(HINT_STYLE.into()),
                        ..RunProps::default()
                    },
                });
                control.hint.len()
            }
        };
        ops.push(DocOp::UpsertBookmark {
            bookmark: BookmarkSpan {
                end_offset: offset + len,
                control: Some(Box::new(empty)),
                ..mark.clone()
            },
        });
        // Controls right beside it do not take it in.
        let earlier = |id: u32| before.bookmarks.get(&id);
        for (other, _) in self.controls().filter(|(m, _)| m.id != mark.id) {
            let ends = (other.end_para, other.end_offset) == (para, offset);
            let starts = (other.start_para, other.start_offset) == (para, offset);
            let around = if earlier(mark.id).is_some() && earlier(other.id).is_some() {
                before.controls_in(other.id).contains(&mark.id)
            } else if earlier(other.id).is_none() {
                self.controls_in(other.id).contains(&mark.id)
            } else {
                // A new one goes where text would go.
                match side.within {
                    _ if side.beside => false,
                    Some(w) => w == other.id || before.controls_in(other.id).contains(&w),
                    None => self.controls_in(other.id).contains(&mark.id),
                }
            };
            if around || !(ends || starts) {
                continue;
            }
            let behind = match (earlier(other.id), earlier(mark.id)) {
                (Some(o), Some(m)) if o.start_para == m.start_para => {
                    o.start_offset >= m.end_offset
                }
                _ => false,
            };
            let mut other = other.clone();
            if starts && (!ends || behind) {
                other.start_offset += len;
                if other.end_para == para {
                    other.end_offset += len;
                }
            }
            ops.push(DocOp::UpsertBookmark { bookmark: other });
        }
        ops
    }

    /// The day of a date control follows what is typed into it.
    pub(crate) fn typed_dates(&self, before: &Self) -> Vec<DocOp> {
        let mut ops = Vec::new();
        for (mark, control) in self.controls() {
            let ControlKind::Date { value, picture, .. } = &control.kind else {
                continue;
            };
            let Some(old) = before.bookmarks.get(&mark.id) else {
                continue;
            };
            if control.is_empty || mark.start_para != mark.end_para {
                continue;
            }
            let text = |doc: &Self, m: &BookmarkSpan| {
                let p = doc.paragraph(m.start_para)?;
                let text = p.plain_text();
                text.get(m.start_offset..m.end_offset).map(String::from)
            };
            let now = text(self, mark);
            if now == text(before, old) {
                continue;
            }
            let shown = crate::Moment::read(value).map(|day| day.show(picture));
            if shown.is_some() && shown == now {
                continue;
            }
            let day = now.and_then(|t| crate::Moment::read(&t));
            let day = day.map(crate::Moment::stamp).unwrap_or_default();
            if day == *value {
                continue;
            }
            let mut control = control.clone();
            if let ControlKind::Date { value, .. } = &mut control.kind {
                *value = day;
            }
            ops.push(DocOp::UpsertBookmark {
                bookmark: BookmarkSpan {
                    control: Some(Box::new(control)),
                    ..mark.clone()
                },
            });
        }
        ops
    }

    /// Controls that go away with the first change, and were changed.
    pub(crate) fn used_up(&self, before: &Self) -> Vec<DocOp> {
        let text = |doc: &Self, mark: &BookmarkSpan| {
            let ids = doc.marked_paragraphs(mark);
            ids.iter()
                .filter_map(|id| doc.paragraph(*id).map(Paragraph::plain_text))
                .collect::<Vec<_>>()
        };
        let once = self.controls().filter(|(_, c)| c.once && !c.is_empty);
        once.filter(|(mark, _)| {
            let old = before.bookmarks.get(&mark.id);
            old.is_some_and(|old| {
                old.control().is_some_and(|c| c.is_empty) || text(before, old) != text(self, mark)
            })
        })
        .map(|(mark, _)| DocOp::RemoveBookmark { id: mark.id })
        .collect()
    }

    /// A control that has to stay but is gone.
    pub(crate) fn lost_control(&self, before: &Self, ops: &[DocOp]) -> Option<String> {
        let given_up = |id: u32| {
            ops.iter()
                .any(|op| matches!(op, DocOp::RemoveBookmark { id: gone } if *gone == id))
        };
        let mut kept = before.controls().filter(|(_, c)| c.keep);
        let lost = kept.find(|(m, _)| !self.bookmarks.contains_key(&m.id) && !given_up(m.id));
        lost.map(|(_, c)| c.caption().to_string())
    }

    /// What to put a control around so that it holds everything from one paragraph to another one:
    /// the first and the last paragraph, and whether that are whole blocks or rows of a table.
    pub fn whole_parts(&self, a: NodeId, b: NodeId) -> Option<(NodeId, NodeId, ControlLevel)> {
        use crate::Holder;
        let up = |para: NodeId| {
            let first = Block::Paragraph(para);
            let mut path = vec![(self.holder_of(first)?, first)];
            while let Some(((Holder::Cell { table, .. }, _), _)) = path.last() {
                let table = Block::Table(*table);
                path.push((self.holder_of(table)?, table));
            }
            Some(path)
        };
        let (from, to) = (up(a)?, up(b)?);
        for (x, x_block) in &from {
            for (y, y_block) in &to {
                if x.0 == y.0 {
                    let (first, last) = if x.1 <= y.1 {
                        (*x_block, *y_block)
                    } else {
                        (*y_block, *x_block)
                    };
                    let first = self.edges(&[first])?.0;
                    return Some((first, self.edges(&[last])?.1, ControlLevel::Blocks));
                }
                if let (
                    Holder::Cell { table: t, row, .. },
                    Holder::Cell {
                        table: other,
                        row: last,
                        ..
                    },
                ) = (x.0, y.0)
                    && t == other
                {
                    return self.whole_rows(t, row.min(last), row.max(last));
                }
            }
        }
        None
    }

    /// As [`Self::whole_parts`] for some rows of a table.
    pub fn whole_rows(
        &self,
        table: NodeId,
        first: usize,
        last: usize,
    ) -> Option<(NodeId, NodeId, ControlLevel)> {
        let rows = &self.tables.get(&table)?.rows;
        let first = self.edges(&rows.get(first)?.cells.first()?.blocks)?.0;
        let last = self.edges(&rows.get(last)?.cells.last()?.blocks)?.1;
        Some((first, last, ControlLevel::Rows))
    }

    /// The first and the last paragraph of some blocks.
    pub fn edges(&self, blocks: &[Block]) -> Option<(NodeId, NodeId)> {
        let mut ids = Vec::new();
        self.collect_paragraphs(blocks, &mut ids);
        Some((*ids.first()?, *ids.last()?))
    }

    /// Which of the blocks a control is around, if it is around whole blocks.
    pub fn blocks_marked(&self, blocks: &[Block], mark: &BookmarkSpan) -> Option<(usize, usize)> {
        let edges: Vec<_> = blocks
            .iter()
            .map(|b| self.edges(std::slice::from_ref(b)))
            .collect();
        let first = edges
            .iter()
            .position(|e| e.is_some_and(|e| e.0 == mark.start_para))?;
        let last = edges
            .iter()
            .rposition(|e| e.is_some_and(|e| e.1 == mark.end_para))?;
        (first <= last).then_some((first, last))
    }

    /// Which rows of a table a control is around.
    pub fn rows_marked(&self, table: &Table, mark: &BookmarkSpan) -> Option<(usize, usize)> {
        let edges = |row: &crate::TableRow| {
            let first = self.edges(&row.cells.first()?.blocks)?.0;
            Some((first, self.edges(&row.cells.last()?.blocks)?.1))
        };
        let first = table
            .rows
            .iter()
            .position(|r| edges(r).is_some_and(|e| e.0 == mark.start_para))?;
        let last = table
            .rows
            .iter()
            .rposition(|r| edges(r).is_some_and(|e| e.1 == mark.end_para))?;
        (first <= last).then_some((first, last))
    }
}

impl Transaction {
    /// For what a control puts into itself, such as an entry of its list.
    pub fn filling(mut self) -> Self {
        self.filling = true;
        self
    }

    /// Text at a place where controls meet goes into this one.
    pub fn within(mut self, control: Option<u32>) -> Self {
        self.within = control;
        self
    }

    /// Text goes beside a control that starts or ends at its place, not into it.
    pub fn beside_controls(mut self, beside: bool) -> Self {
        self.beside = beside;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A document with the text, and controls around parts of it.
    fn with(text: &str, parts: &[(usize, usize, ControlKind)]) -> Document {
        let mut doc = Document::new_empty();
        let para = doc.first_paragraph_id();
        let mut ops = vec![DocOp::InsertText {
            para,
            offset: 0,
            text: text.into(),
            props: RunProps::default(),
        }];
        for (id, (start, end, kind)) in parts.iter().enumerate() {
            ops.push(DocOp::UpsertBookmark {
                bookmark: BookmarkSpan {
                    id: id as u32 + 1,
                    name: String::new(),
                    start_para: para,
                    start_offset: *start,
                    end_para: para,
                    end_offset: *end,
                    editors: None,
                    control: Some(Box::new(ContentControl::new(kind.clone()))),
                },
            });
        }
        doc.apply(Transaction::new("", ops)).unwrap();
        doc
    }

    fn part(doc: &Document, id: u32) -> String {
        let m = &doc.bookmarks[&id];
        let text = doc.paragraph(m.start_para).unwrap().plain_text();
        text[m.start_offset..m.end_offset].to_string()
    }

    fn write(doc: &mut Document, offset: usize, text: &str, within: Option<u32>, beside: bool) {
        let para = doc.first_paragraph_id();
        let op = DocOp::InsertText {
            para,
            offset,
            text: text.into(),
            props: RunProps::default(),
        };
        let tx = Transaction::new("", vec![op]);
        doc.apply(tx.within(within).beside_controls(beside))
            .unwrap();
    }

    fn cut(doc: &mut Document, start: usize, end: usize) {
        let para = doc.first_paragraph_id();
        let op = DocOp::DeleteRange { para, start, end };
        doc.apply(Transaction::new("", vec![op])).unwrap();
    }

    const PLAIN: ControlKind = ControlKind::Text { lines: false };

    #[test]
    fn text_goes_into_one_of_two_that_touch() {
        for (within, a, b) in [(Some(1), "abX", "cd"), (Some(2), "ab", "Xcd")] {
            let mut doc = with("abcd", &[(0, 2, PLAIN), (2, 4, PLAIN)]);
            write(&mut doc, 2, "X", within, false);
            assert_eq!((part(&doc, 1).as_str(), part(&doc, 2).as_str()), (a, b));
            doc.undo().unwrap();
            assert_eq!((part(&doc, 1), part(&doc, 2)), ("ab".into(), "cd".into()));
        }
        let mut doc = with("abcd", &[(0, 2, PLAIN), (2, 4, PLAIN)]);
        write(&mut doc, 2, "X", None, true);
        assert_eq!((part(&doc, 1), part(&doc, 2)), ("ab".into(), "cd".into()));
    }

    #[test]
    fn hints_come_back_one_by_one() {
        let kinds = [
            (0, 2, PLAIN),
            (2, 4, ControlKind::date()),
            (4, 6, ControlKind::check_box()),
            (6, 8, ControlKind::Picture),
        ];
        let mut doc = with("aabbccdd", &kinds);
        for (id, hint) in [
            (2, "Click or tap to enter a date."),
            (1, "Click or tap here to enter text."),
            (3, "\u{2610}"),
            (4, "\u{FFFC}"),
        ] {
            let m = doc.bookmarks[&id].clone();
            cut(&mut doc, m.start_offset, m.end_offset);
            let m = &doc.bookmarks[&id];
            if id != 4 {
                assert_eq!(part(&doc, id), hint);
            }
            assert_eq!(m.control().unwrap().is_empty, id != 3);
            for other in 1..id {
                let before = &doc.bookmarks[&other];
                assert!(before.end_offset <= doc.bookmarks[&(other + 1)].start_offset);
            }
        }
        // Into the second of two empty ones that touch
        let at = doc.bookmarks[&2].start_offset;
        write(&mut doc, at, "1/2/2026", Some(2), false);
        assert_eq!(part(&doc, 1), "Click or tap here to enter text.");
        assert_eq!(part(&doc, 2), "1/2/2026");
        let ControlKind::Date { value, .. } = &doc.control(2).unwrap().kind else {
            panic!("not a date");
        };
        assert_eq!(value, "2026-01-02T00:00:00Z");
        let at = doc.bookmarks[&2].end_offset;
        write(&mut doc, at, "x", Some(2), false);
        let ControlKind::Date { value, .. } = &doc.control(2).unwrap().kind else {
            panic!("not a date");
        };
        assert_eq!(value, "");
        while doc.undo().unwrap() {}
        assert_eq!(doc.bookmarks.len(), 0);
        while doc.redo().unwrap() {}
        assert_eq!(part(&doc, 2), "1/2/2026x");
    }

    #[test]
    fn inside_and_outside() {
        let mut doc = with("abcd", &[(0, 4, ControlKind::RichText), (2, 4, PLAIN)]);
        write(&mut doc, 4, "X", Some(2), false);
        assert_eq!(
            (part(&doc, 1), part(&doc, 2)),
            ("abcdX".into(), "cdX".into())
        );
        write(&mut doc, 5, "Y", Some(1), false);
        assert_eq!(
            (part(&doc, 1), part(&doc, 2)),
            ("abcdXY".into(), "cdX".into())
        );
        cut(&mut doc, 0, 6);
        assert!(doc.bookmarks.contains_key(&1) && !doc.bookmarks.contains_key(&2));
        assert_eq!(part(&doc, 1), "Click or tap here to enter text.");
    }
}
