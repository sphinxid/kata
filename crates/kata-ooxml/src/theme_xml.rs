//! Themes as files of their own (`.thmx`), as Word and `PowerPoint` keep them.

use std::io::{Cursor, Read as _, Write as _};

use kata_model::{Document, Theme};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use crate::OoxmlError;
use crate::reader::{SecurityLimits, parse_theme};
use crate::writer::serialize_theme_xml;

const MOST: u64 = 16 * 1024 * 1024;

/// Reads the theme of a theme file, or that of a document, a presentation or a workbook.
pub fn read_theme_bytes(bytes: &[u8]) -> Result<Theme, OoxmlError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    let mut names: Vec<String> = archive
        .file_names()
        .filter_map(Result::ok)
        .filter(|n| {
            let part = n.trim_start_matches('/').to_lowercase();
            part.contains("theme/theme")
                && part.to_ascii_lowercase().ends_with(".xml")
                && !part.contains("_rels")
        })
        .map(String::from)
        .collect();
    // Variants lie deeper than the theme itself.
    names.sort_by_key(|n| (n.matches('/').count(), n.clone()));
    let Some(name) = names.first() else {
        return Err(OoxmlError::Xml("there is no theme in the file".into()));
    };
    let mut xml = Vec::new();
    archive
        .by_name(name)?
        .take(MOST + 1)
        .read_to_end(&mut xml)?;
    if xml.len() as u64 > MOST {
        return Err(OoxmlError::ResourceLimitExceeded("theme size".into()));
    }
    let mut doc = Document::default();
    parse_theme(&xml, &mut doc, SecurityLimits::default())?;
    Ok(doc.theme)
}

pub fn write_theme_bytes(theme: &Theme) -> Result<Vec<u8>, OoxmlError> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let relation = |kind: &str, target: &str| {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}" Target="{target}"/></Relationships>"#
        )
    };
    let types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/theme/theme/themeManager.xml" ContentType="application/vnd.openxmlformats-officedocument.themeManager+xml"/><Override PartName="/theme/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/></Types>"#;
    let manager = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:themeManager xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"/>"#;
    for (name, text) in [
        ("[Content_Types].xml", types.to_string()),
        (
            "_rels/.rels",
            relation("officeDocument", "theme/theme/themeManager.xml"),
        ),
        ("theme/theme/themeManager.xml", manager.to_string()),
        (
            "theme/theme/_rels/themeManager.xml.rels",
            relation("theme", "theme1.xml"),
        ),
        ("theme/theme/theme1.xml", serialize_theme_xml(theme)),
    ] {
        zip.start_file(name, SimpleFileOptions::default())?;
        zip.write_all(text.as_bytes())?;
    }
    Ok(zip.finish()?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_file_is_read_as_written() {
        let mut theme = Theme {
            name: "Mine & yours".into(),
            ..Theme::default()
        };
        theme.fonts.major_latin = "Georgia".into();
        theme.colors.accent3 = kata_primitives::Color::rgb(1, 2, 3);
        let bytes = write_theme_bytes(&theme).unwrap();
        assert_eq!(read_theme_bytes(&bytes).unwrap(), theme);

        let mut doc = Document::default();
        doc.theme = theme.clone();
        let bytes = crate::write_docx_bytes(&doc).unwrap();
        assert_eq!(read_theme_bytes(&bytes).unwrap(), theme);
        assert!(read_theme_bytes(b"no theme").is_err());
    }
}
