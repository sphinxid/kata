use std::io::{Cursor, Read, Write};

use kata_model::Document;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::{OoxmlError, read_docx_bytes, write_docx_bytes};

const DOCX_MAIN_CT: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
const DOTX_MAIN_CT: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml";

/// Serializes `doc` as a Word Template (`.dotx`), switching the OPC main document content type
/// to `wordprocessingml.template.main+xml`.
pub fn write_dotx_bytes(doc: &Document) -> Result<Vec<u8>, OoxmlError> {
    let docx_bytes = write_docx_bytes(doc)?;
    let mut src = ZipArchive::new(Cursor::new(docx_bytes))?;
    let mut out_cur = Cursor::new(Vec::new());
    let mut dst = ZipWriter::new(&mut out_cur);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    for i in 0..src.len() {
        let mut entry = src.by_index(i)?;
        let name = entry.name()?.into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data)?;
        if name == "[Content_Types].xml" {
            let xml = String::from_utf8_lossy(&data).replace(DOCX_MAIN_CT, DOTX_MAIN_CT);
            data = xml.into_bytes();
        }
        dst.start_file(name, opts)?;
        dst.write_all(&data)?;
    }
    dst.finish()?;
    Ok(out_cur.into_inner())
}

/// Opens a `.dotx` Word template and instantiates a clean detached `Document` (fresh undo stack).
pub fn open_dotx_as_new_document(dotx_bytes: &[u8]) -> Result<Document, OoxmlError> {
    let mut doc = read_docx_bytes(dotx_bytes)?;
    doc.undo_stack = kata_model::UndoStack::default();
    Ok(doc)
}

/// Checks whether a `.docx`/`.dotx` archive declares the Word Template content type.
pub fn is_dotx_package(bytes: &[u8]) -> bool {
    let Ok(mut src) = ZipArchive::new(Cursor::new(bytes)) else {
        return false;
    };
    let Ok(mut ct) = src.by_name("[Content_Types].xml") else {
        return false;
    };
    let mut xml = String::new();
    if ct.read_to_string(&mut xml).is_err() {
        return false;
    }
    xml.contains(DOTX_MAIN_CT)
}
