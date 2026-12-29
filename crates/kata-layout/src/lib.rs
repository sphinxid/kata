#![forbid(unsafe_code)]

pub mod display;
pub mod font_catalog;
pub mod fonts;
pub mod math;
pub mod paginator;
pub mod paragraph;
mod system_fonts;
pub mod table;

pub use display::{DrawCommand, PageDisplayList, PositionedGlyph};
pub use font_catalog::{
    CatalogFont, FONT_CATALOG, ScriptTag, catalog_font_by_id, detect_document_scripts,
    download_catalog_font, is_catalog_font_cached, kata_data_dir, kata_font_cache_dir,
    primary_catalog_font_for_script,
};
/// Part of [`DrawCommand`], so renderers do not need the document model.
pub use kata_model::{ImageCrop, ObjectTransform};

pub use fonts::{FontDatabase, FontId, FontMetrics, FontMode, FontStyleKey};
pub use math::{LaidOutMathBox, MathLayouter};
pub use paginator::{
    LayoutConfig, LayoutEngine, LayoutError, LayoutPage, LayoutSnapshot, PageStartCheckpoint,
    PlacedFloat, PlacedLine,
};
pub use paragraph::{
    ExclusionZone, FieldEvalContext, LaidOutParagraph, LineBox, LineImage, LineSpan,
    ParagraphLayouter,
};
pub use table::{LaidOutCell, LaidOutRow, LaidOutTable, PlacedTableSlice, TableLayouter};
