#![forbid(unsafe_code)]

mod combined;
pub mod display;
pub mod font_catalog;
pub mod fonts;
pub mod geometry;
pub mod graphic;
pub mod hyphenation;
pub mod math;
pub mod objects;
pub mod paginator;
pub mod paragraph;
mod shaping;
pub mod soft;
mod system_fonts;
pub mod table;
mod text_marks;
pub mod tint;
pub mod word_art;

pub use display::{
    DrawCommand, PageDisplayList, Paint, PathOp, PathStroke, PositionedGlyph, SoftKind, SoftShape,
};
pub use font_catalog::{
    CatalogFont, FONT_CATALOG, ScriptTag, catalog_font_by_id, detect_document_scripts,
    download_catalog_font, is_catalog_font_cached, kata_data_dir, kata_font_cache_dir,
    primary_catalog_font_for_script,
};
/// What renderers need, so that they can do without the document model.
pub use kata_model::shape::{ArtisticEffect, PictureSource};
pub use kata_model::{ImageCrop, ObjectTransform};

pub use fonts::{FontDatabase, FontId, FontMetrics, FontMode, FontStyleKey};
pub use math::{LaidOutMathBox, MathLayouter, MathPlace, MathRow};
pub use paginator::{
    LayoutConfig, LayoutEngine, LayoutError, LayoutPage, LayoutSnapshot, PageStartCheckpoint,
    PlacedFloat, PlacedLine, PlacedText,
};
pub use paragraph::{
    ExclusionZone, FieldEvalContext, LaidOutParagraph, LineBox, LineImage, LineSpan,
    ParagraphLayouter,
};
pub use shaping::ShapedGlyph;
pub use table::{LaidOutCell, LaidOutRow, LaidOutTable, PlacedTableSlice, TableLayouter};
pub use tint::{PictureTint, TintColors};
