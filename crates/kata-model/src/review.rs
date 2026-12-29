use kata_primitives::NodeId;
use serde::{Deserialize, Serialize};

use crate::style::RunProps;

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
