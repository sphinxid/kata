//! Fonts that a file brings along, so that it looks the same on every computer.

use kata_model::Document;

use crate::reader::parse_relationships;
use crate::stories::rels_path;
use crate::xml_tree::Node;
use crate::{SecurityLimits, deobfuscate_odttf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmbeddedFont {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    pub bytes: Vec<u8>,
}

/// The fonts in a file. What cannot be read is left out: the text is then shown in another font.
pub fn embedded_fonts(doc: &Document) -> Vec<EmbeddedFont> {
    const STYLES: [(&str, bool, bool); 4] = [
        ("embedRegular", false, false),
        ("embedBold", true, false),
        ("embedItalic", false, true),
        ("embedBoldItalic", true, true),
    ];
    let parts = &doc.passthrough.untouched_parts;
    let text = |name: &str| std::str::from_utf8(parts.get(name)?).ok();
    let Some(table) = parts.keys().find(|name| name.ends_with("/fontTable.xml")) else {
        return Vec::new();
    };
    let folder = table.rsplit_once('/').map_or("", |(folder, _)| folder);
    let (Some(fonts), Some(rels)) = (
        text(table).and_then(|xml| Node::parse(xml, "fonts", &[])),
        parts
            .get(&rels_path(table))
            .and_then(|xml| parse_relationships(xml, SecurityLimits::default()).ok()),
    ) else {
        return Vec::new();
    };
    let read = |font: &Node<'_>, name: &str| {
        let node = font.child(name)?;
        let id = node.attr("id")?;
        let target = &rels.iter().find(|r| r.id == id)?.target;
        let part = target
            .strip_prefix('/')
            .map_or_else(|| format!("{folder}/{target}"), str::to_string);
        let bytes = parts.get(&part)?;
        match node.attr("fontKey").filter(|key| !key.is_empty()) {
            Some(key) => deobfuscate_odttf(bytes, key).ok(),
            None => Some(bytes.clone()),
        }
    };
    let mut out = Vec::new();
    for font in fonts.children.iter().filter(|n| n.name == "font") {
        let Some(family) = font.attr("name") else {
            continue;
        };
        for (name, bold, italic) in STYLES {
            if let Some(bytes) = read(font, name) {
                out.push(EmbeddedFont {
                    family: family.to_string(),
                    bold,
                    italic,
                    bytes,
                });
            }
        }
    }
    out
}
