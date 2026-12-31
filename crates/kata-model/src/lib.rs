#![forbid(unsafe_code)]

mod append;
mod asian;
pub mod combined;
mod contents;
mod control;
pub mod document;
mod excerpt;
pub mod field;
pub mod graphic;
pub mod math;
mod merge;
pub mod moment;
pub mod node;
pub mod numbering;
pub mod ops;
mod protect;
pub mod references;
pub mod review;
pub mod shape;
pub mod style;
pub mod table_design;
pub mod table_grid;
pub mod table_style;
mod track;
pub mod typography;
pub mod workbook;
pub use asian::{AsianRules, LetterPlace, is_wide};
pub use track::{Change, ChangePart};

pub use contents::ContentsLine;
pub use control::{
    Choice, ContentControl, ControlKind, ControlLevel, ControlLook, HINT_STYLE, PICTURE_HINT, Tick,
};
pub use document::{Document, Holder, ModelError};
pub use field::FieldCode;
pub use graphic::Graphic;
pub use kata_primitives::{Files, SharedMap};
pub use math::{
    FracKind, LinearFormat, MathAlign, MathChange, MathCursor, MathEditor, MathExpr, MathLook,
    MathNode, MathStep,
};
pub use merge::{
    AddressPart, Comparison, FilterRule, MergeKind, MergeSettings, RecipientList, SortKey,
    compare_values, plain_number,
};
pub use moment::{Moment, days_in_month};
pub use node::FieldFlags;
pub use node::{
    AnchorRelH, AnchorRelV, Block, BookmarkSpan, BorderPages, CellDirection, CellMargins,
    CompatFlags, DocGrid, DocPos, DocumentSettings, FloatContent, FloatingObject,
    HeaderFooterStory, HyperlinkSpan, Hyphenation, ImageCrop, InlineKind, LineNumberRestart,
    LineNumbers, NoteStory, ObjectTransform, OoxmlPassthroughStore, Orientation, PageTextDirection,
    PageVerticalAlign, Paragraph, RawRelationship, RawTableStyle, Run, Section, SectionBreakType,
    SectionProps, Selection, Table, TableAlign, TableCell, TableRow, UnknownXmlBag, VMerge,
    Watermark, WrapMode,
};
pub use numbering::Numerals;
pub use numbering::{
    AbstractNum, ListCounterEvaluator, ListRef, NumAlign, NumFmt, NumFollow, NumInstance, NumLevel,
    NumberingRegistry, format_number, number_words,
};
pub use ops::{AppliedTransaction, CoalesceKey, DocOp, Transaction, UndoStack};
pub use protect::{DocSignature, EVERYONE, Editing, PasswordHash, Protection, SignatureState};
pub use references::{
    CitationStyle, DocProperties, Names, NoteNumbering, NotePlace, NoteRestart, Person, Source,
};
pub use review::{
    ChangeBar, ChangeColor, ChangeLook, ChangeShown, ChangeView, Comment, MarkupDisplayMode,
    ParagraphRevision, RevisionKind, RevisionMeta, RunRevision,
};
pub use shape::{Fill, Geometry, Line, PictureFormat, Shape, TextEffects, Tone};
pub use style::{
    Alignment, BorderSpec, BorderStyle, CellText, ColorValue, DropCap, EmphasisMark, FontRef,
    LineSpacing, ParagraphProps, ResolvedBorder, ResolvedParagraphProps, ResolvedRunProps,
    RunProps, StyleDef, StyleKind, StyleRegistry, TabAlignment, TabLeader, TabStop, Theme,
    ThemeColorScheme, ThemeColorSlot, ThemeFontScheme, ThemeFontSlot, ToggleProp, UnderlineStyle,
    VerticalAlign,
};
pub use table_grid::{CellBlock, CellSide};
pub use table_style::{
    CellBorders, CellVerticalAlign, ResolvedCellStyle, TableAutoFit, TableCondKind, TableCondStyle,
    TableStyleDef, TableStyleFlags, resolve_border_conflict,
};
