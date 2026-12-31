#![forbid(unsafe_code)]

mod capture;
mod chart_ex_xml;
mod chart_xml;
pub mod compound;
mod control_xml;
mod diagram_xml;
mod doc_parts;
mod drawing;
mod embedded_fonts;
mod encrypt;
mod graphic_parts;
mod ink_xml;
pub mod math_xml;
mod merge_xml;
pub mod ole;
pub mod parts;
pub mod reader;
mod shape_xml;
pub mod sheet;
pub mod sign;
mod stories;
mod style_names;
mod tables;
pub mod template;
mod theme_xml;
pub mod workbook;
pub mod writer;
mod xml_tree;

use std::fs::File;
use std::io::Write;
use std::path::Path;

use kata_model::Document;
use thiserror::Error;

pub use embedded_fonts::{EmbeddedFont, embedded_fonts};
pub use encrypt::{
    decrypt_ooxml_package, encrypt_ooxml_package, hash_editing_password, is_editing_password,
    is_encrypted_package,
};
pub use reader::{SecurityLimits, read_docx_bytes, read_docx_bytes_with_limits};
pub use template::{is_dotx_package, open_dotx_as_new_document, write_dotx_bytes};
pub use theme_xml::{read_theme_bytes, write_theme_bytes};
pub use writer::write_docx_bytes;

#[derive(Debug, Error)]
pub enum OoxmlError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("ZIP archive error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("XML parse error: {0}")]
    Xml(String),
    #[error("missing required OOXML part: `{0}`")]
    MissingPart(String),
    #[error("security resource limit exceeded: {0}")]
    ResourceLimitExceeded(String),
    #[error("invalid font obfuscation GUID: `{0}`")]
    InvalidFontKey(String),
    #[error("the password is wrong")]
    InvalidPassword,
    #[error("{0}")]
    Compound(String),
}

pub fn read_docx_file(path: &Path) -> Result<Document, OoxmlError> {
    let bytes = std::fs::read(path)?;
    read_docx_bytes(&bytes)
}

pub fn write_docx_file(doc: &Document, path: &Path) -> Result<(), OoxmlError> {
    let bytes = write_docx_bytes(doc)?;
    atomic_write_file(path, &bytes)?;
    Ok(())
}

/// Atomically writes `data` to `target` via sibling temp file + `fsync` + `rename` (`TC-REC-003`).
/// If temp file creation or write fails, `target` remains completely untouched.
pub fn atomic_write_file(target: &Path, data: &[u8]) -> Result<(), std::io::Error> {
    // Write through a symbolic link instead of replacing the link itself.
    let resolved = target.canonicalize();
    let target = resolved.as_deref().unwrap_or(target);
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let fname = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("document");
    let tmp_path = parent.join(format!(".{fname}.kata.tmp"));

    let write_res = (|| -> Result<(), std::io::Error> {
        let mut f = File::create(&tmp_path)?;
        f.write_all(data)?;
        if let Ok(existing) = std::fs::metadata(target) {
            f.set_permissions(existing.permissions())?;
        }
        f.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    std::fs::rename(&tmp_path, target).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp_path);
    })
}

/// De-obfuscates an ECMA-376 `.odttf` embedded font using its `fontKey` GUID (Part 2 §14.2.1, `TC-OOX-007`).
/// XORs the first 32 bytes with the 16-byte reversed GUID key repeated twice.
pub fn deobfuscate_odttf(data: &[u8], font_key_guid: &str) -> Result<Vec<u8>, OoxmlError> {
    let clean: String = font_key_guid
        .chars()
        .filter(char::is_ascii_hexdigit)
        .collect();
    if clean.len() != 32 {
        return Err(OoxmlError::InvalidFontKey(font_key_guid.to_string()));
    }
    let mut key = [0_u8; 16];
    for i in 0..16 {
        key[15 - i] = u8::from_str_radix(&clean[i * 2..i * 2 + 2], 16)
            .map_err(|_| OoxmlError::InvalidFontKey(font_key_guid.to_string()))?;
    }
    let mut out = data.to_vec();
    let limit = out.len().min(32);
    for (i, byte) in out[..limit].iter_mut().enumerate() {
        *byte ^= key[i % 16];
    }
    Ok(out)
}
