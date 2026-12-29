#![forbid(unsafe_code)]

mod contents;
pub mod document;
pub mod math;
pub mod node;
pub mod numbering;
pub mod ops;
pub mod review;
pub mod style;
pub mod table_style;
mod track;

pub use contents::ContentsLine;
pub use document::{Document, ModelError};
pub use math::{MathExpr, MathNode};
pub use node::{
    AnchorRelH, AnchorRelV, Block, BookmarkSpan, CellMargins, CompatFlags, DocPos,
    DocumentSettings, FloatContent, FloatingObject, HeaderFooterStory, HyperlinkSpan, ImageCrop,
    InlineKind, LineNumberRestart, LineNumbers, NoteStory, ObjectTransform, OoxmlPassthroughStore,
    Orientation, Paragraph, RawRelationship, RawTableStyle, Run, Section, SectionBreakType,
    SectionProps, Selection, Table, TableCell, TableRow, UnknownXmlBag, VMerge, Watermark,
    WrapMode,
};
pub use numbering::{
    AbstractNum, ListCounterEvaluator, ListRef, NumFmt, NumInstance, NumLevel, NumberingRegistry,
    format_number,
};
pub use ops::{AppliedTransaction, CoalesceKey, DocOp, Transaction, UndoStack};
pub use review::{Comment, MarkupDisplayMode, RevisionKind, RevisionMeta, RunRevision};
pub use style::{
    Alignment, BorderSpec, BorderStyle, ColorValue, FontRef, LineSpacing, ParagraphProps,
    ResolvedParagraphProps, ResolvedRunProps, RunProps, StyleDef, StyleKind, StyleRegistry,
    TabAlignment, TabLeader, TabStop, Theme, ThemeColorScheme, ThemeColorSlot, ThemeFontScheme,
    ThemeFontSlot, ToggleProp, UnderlineStyle, VerticalAlign,
};
pub use table_style::{
    CellBorders, CellVerticalAlign, ResolvedCellStyle, TableAutoFit, TableCondKind, TableCondStyle,
    TableStyleDef, TableStyleFlags, resolve_border_conflict,
};
