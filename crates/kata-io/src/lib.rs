#![deny(unsafe_code)]

pub mod clipboard;
pub mod doc_legacy;
pub mod html;
pub mod mail_merge;
pub mod markdown;
pub mod odt;
pub mod pdf;
pub mod pdf_import;
pub mod print;
pub mod rtf;
pub mod txt_tex;

use thiserror::Error;

use kata_ooxml::atomic_write_file;

pub use clipboard::{ClipboardBundle, PasteMode, read_system_clipboard, write_system_clipboard};
pub use doc_legacy::{build_minimal_legacy_doc_bytes, import_legacy_doc_bytes};
pub use html::{export_html, import_html};
pub use mail_merge::{
    MergeRecord, mail_merge_combined, mail_merge_records, parse_csv_records, parse_json_records,
};
pub use markdown::{export_markdown, import_markdown};
pub use odt::{export_odt_bytes, import_odt_bytes};
pub use pdf::{export_pdf_bytes, export_pdf_file};
pub use pdf_import::{PdfImport, import_pdf_bytes, is_pdf};
pub use print::{PrintJobOptions, PrintPaper, Printer, Sides, list_printers, print_pdf};
pub use rtf::{export_rtf, import_rtf};
pub use txt_tex::{export_latex, export_plain_text, import_plain_text};

#[derive(Debug, Error)]
pub enum IoError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("PDF generation error: {0}")]
    Pdf(String),
    #[error("this file is protected with a password")]
    PasswordNeeded,
    #[error("{0}")]
    Print(String),
    #[error("OOXML error: {0}")]
    Ooxml(#[from] kata_ooxml::OoxmlError),
    #[error("format conversion error: {0}")]
    Format(String),
}

fn extension(path: &std::path::Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Text files come in several encodings; anything unknown is read as Windows-1252 text.
fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |bytes: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes.as_chunks().0.iter().map(|b| unit(*b)).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        _ => std::str::from_utf8(bytes).map_or_else(
            |_| bytes.iter().map(|b| windows_1252(*b)).collect(),
            str::to_owned,
        ),
    }
}

fn windows_1252(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž',
        '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}',
        'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9F => HIGH[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}

/// Opens any supported document format (`.docx`, `.dotx`, `.doc`, `.odt`, `.rtf`, `.md`, `.html`,
/// `.txt`, `.pdf`) from disk.
pub fn open_document_file(path: &std::path::Path) -> Result<kata_model::Document, IoError> {
    Ok(open_with_notices(path, None)?.doc)
}

/// Like [`open_document_file`], and tells what could not be carried over. PDFs are recognized by
/// their content, whatever the file is called.
pub fn open_with_notices(
    path: &std::path::Path,
    password: Option<&str>,
) -> Result<PdfImport, IoError> {
    let bytes = std::fs::read(path)?;
    if is_pdf(&bytes) {
        return import_pdf_bytes(&bytes, password);
    }
    let extension = extension(path);
    let doc = match extension.as_str() {
        "pdf" => return Err(IoError::Format("this is not a PDF file".into())),
        "doc" => import_legacy_doc_bytes(&bytes)?,
        "dotx" => kata_ooxml::open_dotx_as_new_document(&bytes)?,
        "odt" => import_odt_bytes(&bytes)?,
        "rtf" => import_rtf(&decode_text(&bytes)),
        "md" | "markdown" => import_markdown(&decode_text(&bytes)),
        "html" | "htm" => import_html(&decode_text(&bytes)),
        "txt" | "text" => import_plain_text(&decode_text(&bytes)),
        _ => kata_ooxml::read_docx_bytes(&bytes)?,
    };
    Ok(PdfImport {
        doc,
        notices: Vec::new(),
        converted: extension == "doc",
    })
}

/// Saves a `Document` to disk in the format implied by `path`'s extension
/// (`.docx`, `.dotx`, `.odt`, `.rtf`, `.md`, `.html`).
pub fn save_document_file(
    doc: &kata_model::Document,
    path: &std::path::Path,
) -> Result<(), IoError> {
    match extension(path).as_str() {
        ext @ ("doc" | "pdf") => {
            // Writing something else under this name would leave a file that nothing opens.
            return Err(IoError::Format(format!(
                "documents cannot be saved as .{ext}"
            )));
        }
        "dotx" => {
            let bytes = kata_ooxml::write_dotx_bytes(doc)?;
            atomic_write_file(path, &bytes)?;
        }
        "odt" => {
            let bytes = export_odt_bytes(doc)?;
            atomic_write_file(path, &bytes)?;
        }
        "rtf" => {
            atomic_write_file(path, export_rtf(doc).as_ref())?;
        }
        "md" | "markdown" => {
            atomic_write_file(path, export_markdown(doc).as_ref())?;
        }
        "html" | "htm" => {
            atomic_write_file(path, export_html(doc).as_ref())?;
        }
        "txt" | "text" => {
            atomic_write_file(path, export_plain_text(doc).as_ref())?;
        }
        "tex" | "latex" => {
            atomic_write_file(path, export_latex(doc).as_ref())?;
        }
        _ => {
            kata_ooxml::write_docx_file(doc, path)?;
        }
    }
    Ok(())
}
