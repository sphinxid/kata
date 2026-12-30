#![deny(unsafe_code)]

pub mod recovery;
pub mod wal;

use std::path::Path;

use kata_io::export_pdf_file;
use kata_layout::LayoutEngine;
use kata_ooxml::{read_docx_file, write_docx_bytes};
use thiserror::Error;

pub use recovery::{
    RecoverySession, attach_recovery, default_recovery_dir, find_abandoned, keepers,
};
pub use wal::{WalError, WalJournal, WalRecord, WalReplayReport, atomic_write_file};

#[derive(Debug, Error)]
pub enum AppError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("OOXML error: {0}")]
    Ooxml(#[from] kata_ooxml::OoxmlError),
    #[error("Layout error: {0}")]
    Layout(#[from] kata_layout::LayoutError),
    #[error("{0}")]
    Export(#[from] kata_io::IoError),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Round-trip validation mismatch: {0}")]
    ValidationMismatch(String),
}

/// Headless CLI handler: `kata convert input.pdf --output out.docx`. Formats follow from the file
/// names. Returns what could not be carried over.
pub fn run_convert(
    input: &Path,
    output: &Path,
    password: Option<&str>,
) -> Result<Vec<String>, AppError> {
    let opened = kata_io::open_with_notices(input, password)?;
    if output
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
    {
        let mut engine = LayoutEngine::system_with_fallback();
        kata_io::use_embedded_fonts(&opened.doc, &mut engine);
        let layout = engine.layout_full(&opened.doc)?;
        export_pdf_file(&opened.doc, &layout, engine.fonts(), output)?;
    } else {
        kata_io::save_document_file(&opened.doc, output)?;
    }
    Ok(opened.notices)
}

/// Headless CLI handler: `kata export input.docx --output out.pdf`.
pub fn run_export_pdf(input: &Path, output: &Path) -> Result<(), AppError> {
    let doc = kata_io::open_document_file(input)?;
    let mut engine = LayoutEngine::deterministic();
    kata_io::use_embedded_fonts(&doc, &mut engine);
    let layout = engine.layout_full(&doc)?;
    export_pdf_file(&doc, &layout, engine.fonts(), output)?;
    Ok(())
}

/// Headless CLI handler: `kata inspect-layout input.docx`.
pub fn run_inspect_layout(input: &Path) -> Result<String, AppError> {
    let doc = read_docx_file(input)?;
    let mut engine = LayoutEngine::deterministic();
    kata_io::use_embedded_fonts(&doc, &mut engine);
    let layout = engine.layout_full(&doc)?;
    Ok(serde_json::to_string_pretty(&layout)?)
}

/// Headless CLI handler: `kata validate input.docx [--roundtrip-check]`.
pub fn run_validate_docx(input: &Path, roundtrip_check: bool) -> Result<(), AppError> {
    let doc = read_docx_file(input)?;
    doc.check_invariants()
        .map_err(|e| AppError::ValidationMismatch(e.to_string()))?;

    if roundtrip_check {
        let mut engine = LayoutEngine::deterministic();
        let layout_before = engine.layout_full(&doc)?;
        let saved_bytes = write_docx_bytes(&doc)?;
        let reloaded = kata_ooxml::read_docx_bytes(&saved_bytes)?;
        let layout_after = engine.layout_full(&reloaded)?;

        if layout_before.pages.len() != layout_after.pages.len() {
            return Err(AppError::ValidationMismatch(format!(
                "page count changed across round-trip: {} -> {}",
                layout_before.pages.len(),
                layout_after.pages.len()
            )));
        }
        for (p_before, p_after) in layout_before.pages.iter().zip(layout_after.pages.iter()) {
            if p_before.display_list != p_after.display_list {
                return Err(AppError::ValidationMismatch(format!(
                    "page {} display_list diverged across .docx round-trip",
                    p_before.page_index
                )));
            }
        }
    }
    Ok(())
}
