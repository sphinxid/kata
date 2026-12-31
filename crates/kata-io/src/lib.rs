#![deny(unsafe_code)]

pub mod clipboard;
pub mod doc_legacy;
pub mod html;
mod mail;
pub mod markdown;
pub mod odt;
pub mod pdf;
pub mod pdf_import;
pub mod print;
mod print_windows;
mod recipients;
pub mod rtf;
pub mod svg;
pub mod txt_tex;

use thiserror::Error;

use kata_ooxml::atomic_write_file;

pub use clipboard::{
    ClipboardBundle, PasteMode, close_system_clipboard, read_system_clipboard, selected_text,
    write_system_clipboard,
};
pub use doc_legacy::{
    build_minimal_legacy_doc_bytes, import_legacy_doc_bytes, import_legacy_doc_with_password,
};
pub use html::{export_html, import_html, import_html_near};
pub use kata_ooxml::atomic_write_file as write_whole_file;
pub use kata_ooxml::ole::{embed_book, embed_file, embed_sheet};
pub use kata_ooxml::sign;
pub use kata_ooxml::workbook::{read_book, write_book};
pub use kata_ooxml::{
    hash_editing_password, is_editing_password, read_theme_bytes, write_theme_bytes,
};
pub use mail::{
    MailAccount, MailBody, MailSecurity, check_account, mail_addresses, mail_message, send_mail,
};
pub use markdown::{export_markdown, import_markdown, import_markdown_near};
pub use odt::{export_odt_bytes, import_odt_bytes};
pub use pdf::{export_pdf_bytes, export_pdf_file};
pub use pdf_import::{PdfImport, import_pdf_bytes, is_pdf};
pub use print::{
    PRINTS_PICTURES, PrintJobOptions, PrintPaper, PrintedPage, Printer, Sides, arrangement,
    list_printers, print_pages, print_pdf,
};
pub use recipients::{
    NamedList, parse_csv_list, parse_json_list, read_recipient_lists, write_csv_list,
};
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

/// Shows a document with the fonts that its file brings along. Those of the document before go.
pub fn use_embedded_fonts(doc: &kata_model::Document, engine: &mut kata_layout::LayoutEngine) {
    let fonts = kata_ooxml::embedded_fonts(doc);
    if fonts.is_empty() && !engine.fonts().has_document_fonts() {
        return;
    }
    let faces = fonts
        .into_iter()
        .map(|f| (f.family, f.bold, f.italic, f.bytes));
    engine.fonts_mut().set_document_fonts(faces);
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
    let bytes = if kata_ooxml::is_encrypted_package(&bytes) {
        let password = password.ok_or(IoError::PasswordNeeded)?;
        match kata_ooxml::decrypt_ooxml_package(&bytes, password) {
            Err(kata_ooxml::OoxmlError::InvalidPassword) => return Err(IoError::PasswordNeeded),
            other => other?,
        }
    } else {
        bytes
    };
    let doc = match extension.as_str() {
        "pdf" => return Err(IoError::Format("this is not a PDF file".into())),
        "doc" => import_legacy_doc_with_password(&bytes, password)?,
        "dotx" => kata_ooxml::open_dotx_as_new_document(&bytes)?,
        "odt" => import_odt_bytes(&bytes)?,
        "rtf" => import_rtf(&decode_text(&bytes)),
        "md" | "markdown" => import_markdown_near(&decode_text(&bytes), path),
        "html" | "htm" => import_html_near(&decode_text(&bytes), path),
        "txt" | "text" => import_plain_text(&decode_text(&bytes)),
        _ => kata_ooxml::read_docx_bytes(&bytes)?,
    };
    Ok(PdfImport {
        doc,
        notices: Vec::new(),
        converted: extension == "doc",
    })
}

/// Whether a file of this kind can be protected with a password.
pub fn can_encrypt(path: &std::path::Path) -> bool {
    !matches!(
        extension(path).as_str(),
        "doc"
            | "pdf"
            | "odt"
            | "rtf"
            | "md"
            | "markdown"
            | "html"
            | "htm"
            | "txt"
            | "text"
            | "tex"
            | "latex"
    )
}

/// Saves a document so that it only opens with a password.
pub fn save_with_password(
    doc: &kata_model::Document,
    path: &std::path::Path,
    password: &str,
) -> Result<(), IoError> {
    if !can_encrypt(path) {
        return Err(IoError::Format(
            "only .docx and .dotx files can be protected with a password".into(),
        ));
    }
    let bytes = if extension(path) == "dotx" {
        kata_ooxml::write_dotx_bytes(doc)?
    } else {
        kata_ooxml::write_docx_bytes(doc)?
    };
    let bytes = kata_ooxml::encrypt_ooxml_package(&bytes, password)?;
    atomic_write_file(path, &bytes)?;
    Ok(())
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
