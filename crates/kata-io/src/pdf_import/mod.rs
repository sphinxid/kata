//! Opens PDF files as editable documents.
//!
//! A PDF only says where each character is printed. Paragraphs, tables, columns, headers and page
//! numbers are worked out from the positions, so the result looks similar but not identical.
mod aligned;
mod build;
mod content;
mod drawings;
mod fit;
mod fonts;
mod functions;
mod images;
mod lines;
mod tables;

use std::panic::{AssertUnwindSafe, catch_unwind};

use kata_model::Document;
use lopdf::{Document as Pdf, LoadOptions, Object};

use crate::IoError;

/// Largest size a single compressed part of a PDF may expand to.
const MAX_STREAM: usize = 256 * 1024 * 1024;
const MAX_PAGES: usize = 5000;

/// A document made from a PDF, and what could not be carried over.
#[derive(Debug)]
pub struct PdfImport {
    pub doc: Document,
    pub notices: Vec<String>,
    /// Turned into a new document instead of being edited in place, because Kata cannot write
    /// this format back.
    pub converted: bool,
}

/// Whether a file is a PDF, whatever it is called.
pub fn is_pdf(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(1024)]
        .windows(5)
        .any(|w| w == b"%PDF-")
}

pub fn import_pdf_bytes(bytes: &[u8], password: Option<&str>) -> Result<PdfImport, IoError> {
    if !is_pdf(bytes) {
        return Err(IoError::Format("this is not a PDF file".into()));
    }
    // PDFs come from anywhere and are often damaged; a mistake in reading one must not take
    // unsaved work in other documents down with it.
    catch_unwind(AssertUnwindSafe(|| import(bytes, password))).unwrap_or_else(|_| {
        Err(IoError::Format(
            "the PDF is damaged and cannot be read".into(),
        ))
    })
}

fn import(bytes: &[u8], password: Option<&str>) -> Result<PdfImport, IoError> {
    let options = LoadOptions {
        password: password.map(str::to_owned),
        ..LoadOptions::default()
    };
    let mut pdf = Pdf::load_mem_with_options(bytes, options).map_err(|e| match e {
        lopdf::Error::InvalidPassword | lopdf::Error::Decryption(_) => IoError::PasswordNeeded,
        e => IoError::Format(format!("cannot read the PDF: {e}")),
    })?;
    if pdf.is_encrypted() {
        pdf.decrypt(password.unwrap_or_default())
            .map_err(|_| IoError::PasswordNeeded)?;
    }
    let pages: Vec<_> = pdf.page_iter().take(MAX_PAGES + 1).collect();
    if pages.is_empty() {
        return Err(IoError::Format("the PDF has no pages".into()));
    }
    let mut interpreter = content::Interpreter::new(&pdf);
    let items: Vec<_> = pages
        .iter()
        .take(MAX_PAGES)
        .filter_map(|id| interpreter.page(*id))
        .collect();
    let mut import = build::build(items, interpreter.pictures)?;
    if pages.len() > MAX_PAGES {
        import
            .notices
            .push(format!("only the first {MAX_PAGES} pages were read"));
    }
    Ok(import)
}

fn number(object: &Object) -> Option<f64> {
    object.as_float_f64().ok()
}
