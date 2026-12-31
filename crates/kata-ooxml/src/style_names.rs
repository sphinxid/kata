//! The ids of the styles that every document has. They depend on the language of the program that
//! wrote the file (`Standard`, `berschrift1`), while their names do not. Kata knows them by the ids
//! of the English Word.

use std::collections::BTreeMap;

use kata_model::Files;

use crate::xml_tree::Node;

/// Styles that Kata looks for, with their ids.
const OWN: [(&str, &str); 32] = [
    ("normal", "Normal"),
    ("title", "Title"),
    ("subtitle", "Subtitle"),
    ("quote", "Quote"),
    ("intense quote", "IntenseQuote"),
    ("strong", "Strong"),
    ("emphasis", "Emphasis"),
    ("intense emphasis", "IntenseEmphasis"),
    ("subtle emphasis", "SubtleEmphasis"),
    ("intense reference", "IntenseReference"),
    ("subtle reference", "SubtleReference"),
    ("book title", "BookTitle"),
    ("no spacing", "NoSpacing"),
    ("list paragraph", "ListParagraph"),
    ("caption", "Caption"),
    ("header", "Header"),
    ("footer", "Footer"),
    ("hyperlink", "Hyperlink"),
    ("followedhyperlink", "FollowedHyperlink"),
    ("footnote text", "FootnoteText"),
    ("footnote reference", "FootnoteReference"),
    ("endnote text", "EndnoteText"),
    ("endnote reference", "EndnoteReference"),
    ("annotation text", "CommentText"),
    ("annotation reference", "CommentReference"),
    ("annotation subject", "CommentSubject"),
    ("table of figures", "TableofFigures"),
    ("toc heading", "TOCHeading"),
    ("default paragraph font", "DefaultParagraphFont"),
    ("normal table", "TableNormal"),
    ("table grid", "TableGrid"),
    ("plain text", "PlainText"),
];

fn own_id(name: &str) -> Option<String> {
    let name = name.to_lowercase();
    for (start, id) in [("heading ", "Heading"), ("toc ", "TOC")] {
        if let Some(level) = name.strip_prefix(start)
            && matches!(level.as_bytes(), [b'1'..=b'9'])
        {
            return Some(format!("{id}{level}"));
        }
    }
    let found = OWN.iter().find(|(n, _)| *n == name)?;
    Some(found.1.to_string())
}

/// Which ids to change, from the old to the new ones.
fn changes(styles: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Some(styles) = Node::parse(styles, "styles", &[]) else {
        return out;
    };
    let all = || styles.children.iter().filter(|n| n.name == "style");
    let mut taken: Vec<&str> = all().filter_map(|s| s.attr("styleId")).collect();
    let mut change = |old: &str, new: String| {
        if old != new && !old.is_empty() && !taken.contains(&new.as_str()) {
            taken.retain(|id| *id != old);
            out.insert(old.to_string(), new);
        }
    };
    for style in all() {
        let name = style.children.iter().find(|n| n.name == "name");
        let name = name.and_then(|n| n.attr("val")).unwrap_or("");
        if let (Some(old), Some(new)) = (style.attr("styleId"), own_id(name)) {
            change(old, new);
        }
    }
    // Some programs also translate the names.
    let usual = all().find(|s| {
        s.attr("type") == Some("paragraph") && matches!(s.attr("default"), Some("1" | "true"))
    });
    if let Some(old) = usual.and_then(|s| s.attr("styleId"))
        && !out.contains_key(old)
        && !out.values().any(|new| new == "Normal")
        && !all().any(|s| s.attr("styleId") == Some("Normal"))
    {
        out.insert(old.to_string(), "Normal".into());
    }
    out
}

/// `xml` with other ids in everything that names a style.
fn with_ids(xml: &str, ids: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find('<') {
        let tag = &rest[start..];
        let Some(end) = tag.find('>') else {
            break;
        };
        let tag = &tag[..end];
        out.push_str(&rest[..start]);
        rest = &rest[start + end..];
        let name = tag[1..].split([' ', '/']).next().unwrap_or("");
        let key = match name.rsplit(':').next().unwrap_or("") {
            "pStyle" | "rStyle" | "tblStyle" | "basedOn" | "next" | "link" | "numStyleLink"
            | "styleLink" | "clickAndTypeStyle" => "val=\"",
            "style" => "styleId=\"",
            _ => "",
        };
        let value = Some(key).filter(|k| !k.is_empty()).and_then(|key| {
            let from = tag.find(key)? + key.len();
            let to = from + tag[from..].find('"')?;
            Some((from, to, ids.get(&tag[from..to])?))
        });
        if let Some((from, to, new)) = value {
            out.push_str(&tag[..from]);
            out.push_str(new);
            out.push_str(&tag[to..]);
        } else {
            out.push_str(tag);
        }
    }
    out.push_str(rest);
    out
}

/// Changes the ids in all parts of a document to the ones Kata uses.
pub(crate) fn use_own_ids(parts: &mut Files) {
    let styles = parts.get("word/styles.xml").map(Vec::as_slice);
    let Some(styles) = styles.and_then(|b| std::str::from_utf8(b).ok()) else {
        return;
    };
    let ids = changes(styles);
    if ids.is_empty() {
        return;
    }
    let names: Vec<String> = parts
        .keys()
        .filter(|n| n.starts_with("word/"))
        .filter(|n| n.rsplit_once('.').is_some_and(|(_, end)| end == "xml"))
        .filter(|n| !n.starts_with("word/glossary/"))
        .cloned()
        .collect();
    for name in names {
        let text = parts.get(&name).and_then(|b| std::str::from_utf8(b).ok());
        if let Some(new) = text.map(|t| with_ids(t, &ids)) {
            parts.insert(name, new.into_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_of_other_languages_get_the_usual_ids() {
        let styles = r#"<w:styles xmlns:w="w"><w:style w:type="paragraph" w:default="1" w:styleId="Standard"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="berschrift1"><w:name w:val="heading 1"/><w:basedOn w:val="Standard"/></w:style><w:style w:type="paragraph" w:styleId="Eigene"><w:name w:val="Eigene"/><w:basedOn w:val="berschrift1"/></w:style></w:styles>"#;
        let ids = changes(styles);
        assert_eq!(ids.len(), 2);
        let new = with_ids(styles, &ids);
        assert!(new.contains(r#"w:styleId="Heading1""#) && new.contains(r#"w:styleId="Normal""#));
        assert!(new.contains(r#"<w:basedOn w:val="Heading1"/>"#));
        assert!(new.contains(r#"w:styleId="Eigene""#));
        let text = r#"<w:p><w:pPr><w:pStyle w:val="berschrift1"/></w:pPr><w:t>berschrift1 &gt;</w:t></w:p>"#;
        let expected = text.replace("w:val=\"berschrift1\"", "w:val=\"Heading1\"");
        assert_eq!(with_ids(text, &ids), expected);
        assert!(changes(&new).is_empty());
    }
}
