use std::collections::BTreeSet;

use kata_primitives::{Color, NodeId};
use serde::{Deserialize, Serialize};

use crate::style::{ParagraphProps, RunProps};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RevisionKind {
    /// `<w:ins>`: inserted run under Track Changes.
    Insert,
    /// `<w:del>`: deleted run under Track Changes.
    Delete,
    /// `<w:rPrChange>`: formatting changed under Track Changes.
    FormatChange,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RevisionMeta {
    pub id: u32,
    pub author: String,
    pub timestamp: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RunRevision {
    pub kind: RevisionKind,
    pub meta: RevisionMeta,
    /// Original run properties before a `FormatChange` revision (used by Reject & `Original` mode).
    pub prev_props: Option<Box<RunProps>>,
    /// The change before this one, such as that somebody else inserted what is now deleted.
    #[serde(default)]
    pub under: Option<Box<RunRevision>>,
}

impl RunRevision {
    pub fn new(kind: RevisionKind, meta: RevisionMeta) -> Self {
        Self {
            kind,
            meta,
            prev_props: None,
            under: None,
        }
    }

    /// This change on top of another one.
    #[must_use]
    pub fn over(mut self, before: Option<&Self>) -> Self {
        self.under = before.cloned().map(Box::new);
        self
    }

    /// This change and those before it.
    pub fn layers(&self) -> impl Iterator<Item = &Self> {
        std::iter::successors(Some(self), |r| r.under.as_deref())
    }
}

/// What changed about a paragraph as a whole while changes were tracked.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ParagraphRevision {
    /// The end of the paragraph is new or deleted: it was split off or joined to the next one.
    pub mark: Option<RunRevision>,
    /// Who changed the format, and the format before that.
    pub before: Option<Box<(RevisionMeta, ParagraphProps)>>,
}

impl ParagraphRevision {
    pub fn is_empty(&self) -> bool {
        self.mark.is_none() && self.before.is_none()
    }

    pub fn is_marked(&self, kind: RevisionKind) -> bool {
        self.mark.as_ref().is_some_and(|r| r.kind == kind)
    }
}

/// Microsoft Word's 4 Display for Review markup modes (`TC-REV-002`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MarkupDisplayMode {
    #[default]
    AllMarkup,
    SimpleMarkup,
    NoMarkup,
    Original,
}

/// How text that somebody changed looks.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChangeLook {
    Nothing,
    ColorOnly,
    Bold,
    Italic,
    Underline,
    DoubleUnderline,
    Strike,
    DoubleStrike,
    Hidden,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChangeColor {
    ByAuthor,
    Fixed(Color),
}

/// Where the bar next to changed lines is.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChangeBar {
    Nowhere,
    Left,
    Right,
    /// Away from the binding
    Outside,
}

/// How changes are shown on the screen. This is no part of the document.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct ChangeView {
    pub inserted: ChangeLook,
    pub inserted_color: ChangeColor,
    pub deleted: ChangeLook,
    pub deleted_color: ChangeColor,
    pub formatted: ChangeLook,
    pub formatted_color: ChangeColor,
    pub bar: ChangeBar,
    /// Inserted and deleted text is marked.
    pub show_text: bool,
    /// Changed formatting is marked.
    pub show_formatting: bool,
    /// Text with comments is marked.
    pub show_comments: bool,
    /// Everyone who changed something, in the order of their colors.
    #[serde(skip)]
    pub people: Vec<String>,
    /// People whose changes are not marked.
    #[serde(skip)]
    pub hidden_people: BTreeSet<String>,
}

impl Default for ChangeView {
    fn default() -> Self {
        Self {
            inserted: ChangeLook::Underline,
            inserted_color: ChangeColor::ByAuthor,
            deleted: ChangeLook::Strike,
            deleted_color: ChangeColor::ByAuthor,
            formatted: ChangeLook::Nothing,
            formatted_color: ChangeColor::ByAuthor,
            bar: ChangeBar::Outside,
            show_text: true,
            show_formatting: true,
            show_comments: true,
            people: Vec::new(),
            hidden_people: BTreeSet::new(),
        }
    }
}

impl ChangeView {
    pub const AUTHOR_COLORS: [Color; 8] = [
        Color::rgb(0xB5, 0x08, 0x2E),
        Color::rgb(0x00, 0x6F, 0xBF),
        Color::rgb(0x10, 0x7C, 0x10),
        Color::rgb(0x7B, 0x2F, 0xA0),
        Color::rgb(0xB8, 0x54, 0x00),
        Color::rgb(0x00, 0x79, 0x8C),
        Color::rgb(0xA6, 0x26, 0x7A),
        Color::rgb(0x7A, 0x4B, 0x2A),
    ];

    pub fn color_of(&self, author: &str) -> Color {
        let place = self.people.iter().position(|p| p == author).unwrap_or(0);
        Self::AUTHOR_COLORS[place % Self::AUTHOR_COLORS.len()]
    }

    /// Whether the kind and the person of a change are among those that are marked.
    pub fn shows(&self, kind: RevisionKind, author: &str) -> bool {
        let marked = match kind {
            RevisionKind::FormatChange => self.show_formatting,
            _ => self.show_text,
        };
        marked && !self.hidden_people.contains(author)
    }

    pub fn look(&self, kind: RevisionKind, author: &str) -> (ChangeLook, Color) {
        let (look, color) = match kind {
            RevisionKind::Insert => (self.inserted, self.inserted_color),
            RevisionKind::Delete => (self.deleted, self.deleted_color),
            RevisionKind::FormatChange => (self.formatted, self.formatted_color),
        };
        let color = match color {
            ChangeColor::ByAuthor => self.color_of(author),
            ChangeColor::Fixed(color) => color,
        };
        (look, color)
    }
}

/// What a view does with a change.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ChangeShown {
    /// With its marks
    Marked,
    /// As if it was accepted
    After,
    /// As if it was never made
    Before,
}

/// Threaded comment anchored to a document range (`comments.xml` + `commentsExtended.xml`, `TC-REV-004`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    pub id: u32,
    pub parent_id: Option<u32>,
    pub author: String,
    pub timestamp: String,
    pub text: String,
    pub resolved: bool,
    pub start_para: NodeId,
    pub start_offset: usize,
    pub end_para: NodeId,
    pub end_offset: usize,
}
