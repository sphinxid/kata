//! HTML in both directions, for files and for the clipboard.

mod css;
mod read;
mod tokens;
mod write;

use std::path::Path;

use kata_model::Document;

pub(crate) use read::{Loader, MONO};
pub(crate) use write::{heading_level, place_of, shown};

/// Classes that stand for paragraph styles begin like this.
const OWN_CLASS: &str = "kata-";
/// Reads pictures up to this size.
const LARGEST_PICTURE: u64 = 64 * 1024 * 1024;

/// Reads HTML into a document. Scripts are left out, and nothing is loaded from anywhere
/// (`TC-IO-003`, `TC-FUZZ-003`).
pub fn import_html(html: &str) -> Document {
    read::read(html, &|_| None, false)
}

/// Like [`import_html`], with the pictures that lie next to the page.
pub fn import_html_near(html: &str, page: &Path) -> Document {
    read::read(html, &|name| picture_near(page, name), false)
}

/// HTML made from Markdown, where every table has lines.
pub(crate) fn import_from_markdown(html: &str, load: Loader<'_>) -> Document {
    read::read(html, load, true)
}

/// A picture in the folder of `page` or below it.
pub(crate) fn picture_near(page: &Path, name: &str) -> Option<Vec<u8>> {
    if name.contains(':') || name.starts_with(['/', '\\']) {
        return None;
    }
    let name = name.split(['?', '#']).next()?;
    let mut plain = Vec::new();
    let mut bytes = name.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let digits = [bytes.next()?, bytes.next()?];
            let text = std::str::from_utf8(&digits).ok()?;
            plain.push(u8::from_str_radix(text, 16).ok()?);
        } else {
            plain.push(b);
        }
    }
    let folder = page.parent()?.canonicalize().ok()?;
    let path = folder.join(String::from_utf8(plain).ok()?).canonicalize();
    let path = path.ok().filter(|p| p.starts_with(&folder))?;
    let size = std::fs::metadata(&path).ok()?;
    (size.is_file() && size.len() <= LARGEST_PICTURE)
        .then(|| std::fs::read(&path).ok())
        .flatten()
}

/// Writes a page that holds everything in one file, also the pictures.
pub fn export_html(doc: &Document) -> String {
    write::page(doc)
}

/// Only the text, for the clipboard.
pub(crate) fn export_fragment(doc: &Document) -> String {
    write::fragment(doc)
}
