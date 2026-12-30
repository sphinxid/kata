//! Content controls in a file: `w:sdt`, and the hints of theirs in the glossary part.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use kata_model::{
    Block, BookmarkSpan, Choice, ContentControl, ControlKind, ControlLevel, ControlLook, Document,
    HINT_STYLE, Tick,
};
use kata_primitives::{Color, NodeId};

use crate::drawing::WriteCtx;
use crate::writer::{R_NS, W_NS, xml_escape};
use crate::xml_tree::Node;

pub(crate) const GLOSSARY: &str = "word/glossary/document.xml";

/// Hints that Word has itself.
const USUAL_HINTS: [(&str, &str); 5] = [
    (
        "Click or tap here to enter text.",
        "DefaultPlaceholder_-1854013440",
    ),
    ("Choose an item.", "DefaultPlaceholder_-1854013438"),
    (
        "Click or tap to enter a date.",
        "DefaultPlaceholder_-1854013437",
    ),
    ("Choose a building block.", "DefaultPlaceholder_-1854013436"),
    (
        "Enter any content that you want to repeat, including other content controls. You can \
         also insert this control around table rows in order to repeat parts of a table.",
        "DefaultPlaceholder_-1854013435",
    ),
];

/// A control whose end was not read yet.
pub(crate) struct OpenControl {
    /// `None` for those that Kata has other means for, such as citations.
    pub control: Option<ContentControl>,
    pub id: u32,
    pub start: Option<(NodeId, usize)>,
}

fn choices(node: &Node<'_>) -> Vec<Choice> {
    let items = node.children.iter().filter(|c| c.name == "listItem");
    items
        .map(|item| {
            let mut value = item.attr("value").unwrap_or("");
            // The first entry of Word's lists is the hint. Choosing it empties the control.
            if value == ControlKind::DropDown(Vec::new()).hint() {
                value = "";
            }
            Choice {
                name: item
                    .attr("displayText")
                    .or_else(|| item.attr("value"))
                    .unwrap_or("")
                    .to_string(),
                value: value.to_string(),
            }
        })
        .collect()
}

fn tick(node: Option<&Node<'_>>, usual: char) -> Tick {
    let letter = node.and_then(|n| u32::from_str_radix(n.attr("val")?, 16).ok());
    Tick {
        letter: letter.and_then(char::from_u32).unwrap_or(usual),
        font: node
            .and_then(|n| n.attr("font"))
            .unwrap_or("MS Gothic")
            .to_string(),
    }
}

fn is_on(node: &Node<'_>) -> bool {
    !matches!(node.attr("val"), Some("0" | "false" | "off"))
}

/// Reads the content of `w:sdtPr`. `hints` has the texts of the glossary by their names.
pub(crate) fn read_control(
    inner: &str,
    level: ControlLevel,
    hints: &BTreeMap<String, String>,
) -> Option<ContentControl> {
    let xml = format!("<sdtPr>{inner}</sdtPr>");
    let root = Node::parse(&xml, "sdtPr", &[])?;
    let mut out = ContentControl::new(ControlKind::RichText);
    out.level = level;
    let mut hint = None;
    for node in &root.children {
        let val = || node.attr("val").unwrap_or("").to_string();
        match node.name.as_str() {
            "alias" => out.title = val(),
            "tag" => out.tag = val(),
            "id" => out.number = node.int("val"),
            "lock" => {
                let lock = val();
                out.keep = matches!(lock.as_str(), "sdtLocked" | "sdtContentLocked");
                out.fixed = matches!(lock.as_str(), "contentLocked" | "sdtContentLocked");
            }
            "placeholder" => {
                let name = node.child("docPart").and_then(|p| p.attr("val"));
                hint = name.and_then(|name| {
                    let usual = USUAL_HINTS.iter().find(|h| h.1 == name);
                    let own = hints.get(name).cloned();
                    own.or_else(|| usual.map(|h| h.0.to_string()))
                });
            }
            "temporary" => out.once = is_on(node),
            "showingPlcHdr" => out.is_empty = is_on(node),
            "appearance" => {
                out.look = match node.attr("val") {
                    Some("tags") => ControlLook::Tags,
                    Some("hidden") => ControlLook::Hidden,
                    _ => ControlLook::Box,
                }
            }
            "color" => out.color = node.attr("val").and_then(Color::from_hex),
            "text" => {
                out.kind = ControlKind::Text {
                    lines: node.flag("multiLine"),
                }
            }
            "picture" => out.kind = ControlKind::Picture,
            "checkbox" => {
                out.kind = ControlKind::CheckBox {
                    on: node.child("checked").is_some_and(is_on),
                    yes: tick(node.child("checkedState"), '\u{2612}'),
                    no: tick(node.child("uncheckedState"), '\u{2610}'),
                }
            }
            "comboBox" => out.kind = ControlKind::ComboBox(choices(node)),
            "dropDownList" => out.kind = ControlKind::DropDown(choices(node)),
            "date" => {
                let get = |name: &str| node.child(name).and_then(|n| n.attr("val"));
                out.kind = ControlKind::Date {
                    picture: get("dateFormat").unwrap_or("M/d/yyyy").to_string(),
                    language: get("lid").unwrap_or("en-US").to_string(),
                    value: node.attr("fullDate").unwrap_or("").to_string(),
                };
            }
            "docPartList" => {
                let get = |name: &str| node.child(name).and_then(|n| n.attr("val"));
                out.kind = ControlKind::Blocks {
                    gallery: get("docPartGallery").unwrap_or("").to_string(),
                    category: get("docPartCategory").unwrap_or("").to_string(),
                };
            }
            "repeatingSection" => {
                let title = node.child("sectionTitle").and_then(|n| n.attr("val"));
                out.kind = ControlKind::Repeating {
                    name: title.unwrap_or("").to_string(),
                    fixed_count: node
                        .child("doNotAllowInsertDeleteSection")
                        .is_some_and(is_on),
                };
            }
            "repeatingSectionItem" => out.kind = ControlKind::Item,
            "group" => out.kind = ControlKind::Group,
            // Kata makes these controls from what is in them.
            "citation" | "bibliography" | "docPartObj" | "equation" => return None,
            // The look belongs to the text, which has it anyway. Rich text is the usual kind.
            "rPr" | "richText" => {}
            _ => out.extras.push(node.outer.to_string()),
        }
    }
    out.hint = hint.unwrap_or_else(|| out.kind.hint().to_string());
    Some(out)
}

/// The names that hints have in the glossary.
pub(crate) type HintNames = BTreeMap<String, String>;

/// Texts of the hints in the glossary of a file, by their names.
pub(crate) fn read_hints(glossary: Option<&Vec<u8>>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Some(xml) = glossary.and_then(|b| std::str::from_utf8(b).ok()) else {
        return out;
    };
    let Some(root) = Node::parse(xml, "docParts", &[]) else {
        return out;
    };
    for part in root.children.iter().filter(|c| c.name == "docPart") {
        let Some(props) = part.child("docPartPr") else {
            continue;
        };
        let is_hint = props
            .at(&["types", "type"])
            .is_some_and(|t| t.attr("val") == Some("bbPlcHdr"));
        let name = props.child("name").and_then(|n| n.attr("val"));
        if let (true, Some(name), Some(body)) = (is_hint, name, part.child("docPartBody")) {
            let mut text = String::new();
            words(body, &mut text);
            if !text.is_empty() {
                out.insert(name.to_string(), text);
            }
        }
    }
    out
}

fn words(node: &Node<'_>, out: &mut String) {
    if node.name == "t" {
        let text = quick_xml::escape::unescape(node.inner);
        out.push_str(&text.map_or_else(|_| node.text.clone(), std::borrow::Cow::into_owned));
    }
    for child in &node.children {
        words(child, out);
    }
}

/// The hints of a document with the names that they get, and the glossary if it has to change.
pub(crate) fn glossary(doc: &Document) -> (HintNames, Option<String>) {
    let kept = doc.passthrough.untouched_parts.get(GLOSSARY);
    let mut names: HintNames = read_hints(kept).into_iter().map(|(n, t)| (t, n)).collect();
    let mut parts = String::new();
    let hints: BTreeSet<&str> = doc.controls().map(|(_, c)| c.hint.as_str()).collect();
    for hint in hints.into_iter().filter(|h| !h.is_empty()) {
        if names.contains_key(hint) {
            continue;
        }
        let hash = hint.bytes().fold(0x811c_9dc5_u32, |h, b| {
            (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
        });
        let usual = USUAL_HINTS.iter().find(|h| h.0 == hint);
        let name = usual.map_or_else(|| format!("KataHint{hash:08X}"), |h| h.1.to_string());
        let _ = write!(
            parts,
            concat!(
                r#"<w:docPart><w:docPartPr><w:name w:val="{0}"/><w:category>"#,
                r#"<w:name w:val="General"/><w:gallery w:val="placeholder"/></w:category>"#,
                r#"<w:types><w:type w:val="bbPlcHdr"/></w:types>"#,
                r#"<w:behaviors><w:behavior w:val="content"/></w:behaviors>"#,
                r#"<w:guid w:val="{{{1:08X}-4B41-4154-8A42-{1:08X}0002}}"/></w:docPartPr>"#,
                r#"<w:docPartBody><w:p><w:r><w:rPr><w:rStyle w:val="{2}"/></w:rPr>"#,
                r#"<w:t xml:space="preserve">{3}</w:t></w:r></w:p></w:docPartBody></w:docPart>"#
            ),
            name,
            hash,
            HINT_STYLE,
            xml_escape(hint)
        );
        names.insert(hint.to_string(), name);
    }
    if parts.is_empty() {
        return (names, None);
    }
    let old = kept.and_then(|b| std::str::from_utf8(b).ok());
    let xml = match old.and_then(|xml| xml.rfind("</w:docParts>").map(|at| (xml, at))) {
        Some((xml, at)) => format!("{}{parts}{}", &xml[..at], &xml[at..]),
        None => format!(
            concat!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
                "\n",
                r#"<w:glossaryDocument xmlns:w="{}" xmlns:r="{}"><w:docParts>{}</w:docParts>"#,
                r#"</w:glossaryDocument>"#
            ),
            W_NS, R_NS, parts
        ),
    };
    (names, Some(xml))
}

fn write_start(mark: &BookmarkSpan, names: &HintNames, out: &mut String) {
    let Some(c) = mark.control() else {
        return;
    };
    out.push_str("<w:sdt><w:sdtPr>");
    if !c.title.is_empty() {
        let _ = write!(out, r#"<w:alias w:val="{}"/>"#, xml_escape(&c.title));
    }
    if !c.tag.is_empty() {
        let _ = write!(out, r#"<w:tag w:val="{}"/>"#, xml_escape(&c.tag));
    }
    // Any number will do, but no two may be the same.
    let number = c
        .number
        .unwrap_or_else(|| 700_000_000 + i64::from(mark.id % 1_000_000_000));
    let _ = write!(out, r#"<w:id w:val="{number}"/>"#);
    let lock = match (c.keep, c.fixed) {
        (true, true) => "sdtContentLocked",
        (true, false) => "sdtLocked",
        (false, true) => "contentLocked",
        (false, false) => "",
    };
    if !lock.is_empty() {
        let _ = write!(out, r#"<w:lock w:val="{lock}"/>"#);
    }
    if let Some(name) = names.get(&c.hint) {
        let _ = write!(
            out,
            r#"<w:placeholder><w:docPart w:val="{}"/></w:placeholder>"#,
            xml_escape(name)
        );
    }
    if c.once {
        out.push_str("<w:temporary/>");
    }
    if c.is_empty {
        out.push_str("<w:showingPlcHdr/>");
    }
    for extra in &c.extras {
        out.push_str(extra);
    }
    if let Some(color) = c.color {
        let _ = write!(out, r#"<w15:color w:val="{}"/>"#, color.to_hex_rgb());
    }
    match c.look {
        ControlLook::Box => {}
        ControlLook::Tags => out.push_str(r#"<w15:appearance w15:val="tags"/>"#),
        ControlLook::Hidden => out.push_str(r#"<w15:appearance w15:val="hidden"/>"#),
    }
    write_kind(&c.kind, out);
    out.push_str("</w:sdtPr><w:sdtContent>");
}

fn write_kind(kind: &ControlKind, out: &mut String) {
    let list = |tag: &str, items: &[Choice], out: &mut String| {
        let _ = write!(out, "<w:{tag}>");
        for item in items {
            let _ = write!(
                out,
                r#"<w:listItem w:displayText="{}" w:value="{}"/>"#,
                xml_escape(&item.name),
                xml_escape(&item.value)
            );
        }
        let _ = write!(out, "</w:{tag}>");
    };
    match kind {
        // A control without a kind takes any text.
        ControlKind::RichText => {}
        ControlKind::Text { lines: false } => out.push_str("<w:text/>"),
        ControlKind::Text { lines: true } => out.push_str(r#"<w:text w:multiLine="1"/>"#),
        ControlKind::Picture => out.push_str("<w:picture/>"),
        ControlKind::Blocks { gallery, category } => {
            out.push_str("<w:docPartList>");
            for (tag, value) in [("docPartGallery", gallery), ("docPartCategory", category)] {
                if !value.is_empty() {
                    let _ = write!(out, r#"<w:{tag} w:val="{}"/>"#, xml_escape(value));
                }
            }
            out.push_str("</w:docPartList>");
        }
        ControlKind::CheckBox { on, yes, no } => {
            let _ = write!(
                out,
                r#"<w14:checkbox><w14:checked w14:val="{}"/>"#,
                u8::from(*on)
            );
            for (tag, tick) in [("checkedState", yes), ("uncheckedState", no)] {
                let _ = write!(
                    out,
                    r#"<w14:{tag} w14:val="{:04X}" w14:font="{}"/>"#,
                    u32::from(tick.letter),
                    xml_escape(&tick.font)
                );
            }
            out.push_str("</w14:checkbox>");
        }
        ControlKind::ComboBox(items) => list("comboBox", items, out),
        ControlKind::DropDown(items) => list("dropDownList", items, out),
        ControlKind::Date {
            picture,
            language,
            value,
        } => {
            out.push_str("<w:date");
            if !value.is_empty() {
                let _ = write!(out, r#" w:fullDate="{}""#, xml_escape(value));
            }
            let _ = write!(
                out,
                concat!(
                    r#"><w:dateFormat w:val="{}"/><w:lid w:val="{}"/>"#,
                    r#"<w:storeMappedDataAs w:val="dateTime"/>"#,
                    r#"<w:calendar w:val="gregorian"/></w:date>"#
                ),
                xml_escape(picture),
                xml_escape(language)
            );
        }
        ControlKind::Repeating { name, fixed_count } => {
            out.push_str("<w15:repeatingSection>");
            if !name.is_empty() {
                let _ = write!(out, r#"<w15:sectionTitle w15:val="{}"/>"#, xml_escape(name));
            }
            if *fixed_count {
                out.push_str(r#"<w15:doNotAllowInsertDeleteSection w15:val="1"/>"#);
            }
            out.push_str("</w15:repeatingSection>");
        }
        ControlKind::Item => out.push_str("<w15:repeatingSectionItem/>"),
        ControlKind::Group => out.push_str("<w:group/>"),
    }
}

const END: &str = "</w:sdtContent></w:sdt>";

/// Controls around whole parts of a list, such as the blocks of a text or the rows of a table.
#[derive(Default)]
pub(crate) struct Around {
    /// The first part, the last one, and the control; outer ones come first.
    spans: Vec<(usize, usize, u32)>,
}

impl Around {
    /// Takes the controls that `place` finds a place for. They are not written again further in.
    pub(crate) fn find(
        doc: &Document,
        ctx: &WriteCtx,
        place: impl Fn(&BookmarkSpan, &ContentControl) -> Option<(usize, usize)>,
    ) -> Self {
        let mut spans: Vec<(usize, usize, u32)> = Vec::new();
        for (mark, control) in doc.controls() {
            if ctx.written.borrow().contains(&mark.id) {
                continue;
            }
            if let Some((a, b)) = place(mark, control) {
                spans.push((a, b, mark.id));
            }
        }
        spans.sort_by_key(|(a, b, id)| (*a, std::cmp::Reverse(*b), *id));
        let mut kept: Vec<(usize, usize, u32)> = Vec::new();
        for span in spans {
            // Elements cannot overlap.
            if !kept
                .iter()
                .any(|k| k.0 < span.0 && span.0 <= k.1 && k.1 < span.1)
            {
                ctx.written.borrow_mut().insert(span.2);
                kept.push(span);
            }
        }
        Self { spans: kept }
    }

    pub(crate) fn open(&self, at: usize, doc: &Document, ctx: &WriteCtx, out: &mut String) {
        for (_, _, id) in self.spans.iter().filter(|s| s.0 == at) {
            if let Some(mark) = doc.bookmarks.get(id) {
                write_start(mark, &ctx.hints, out);
            }
        }
    }

    pub(crate) fn close(&self, at: usize, out: &mut String) {
        for _ in self.spans.iter().filter(|s| s.1 == at) {
            out.push_str(END);
        }
    }

    pub(crate) fn blocks(doc: &Document, blocks: &[Block], ctx: &WriteCtx) -> Self {
        Self::find(doc, ctx, |mark, control| {
            let one = mark.start_para == mark.end_para;
            if matches!(control.level, ControlLevel::Rows | ControlLevel::Cells)
                || one && (control.level == ControlLevel::Text || !fills_paragraph(doc, mark))
            {
                return None;
            }
            doc.blocks_marked(blocks, mark)
        })
    }
}

fn fills_paragraph(doc: &Document, mark: &BookmarkSpan) -> bool {
    let len = doc
        .paragraph(mark.start_para)
        .map_or(0, kata_model::Paragraph::logical_len);
    mark.start_offset == 0 && mark.end_offset == len
}

/// Controls inside of one paragraph that start or end at a place: first those that end.
pub(crate) fn write_at(
    doc: &Document,
    ctx: &WriteCtx,
    para: NodeId,
    at: usize,
    ends: bool,
    out: &mut String,
) {
    let mut here: Vec<&BookmarkSpan> = doc
        .controls()
        .map(|(m, _)| m)
        .filter(|m| {
            m.start_para == para
                && m.end_para == para
                && if ends { m.end_offset } else { m.start_offset } == at
        })
        .collect();
    here.retain(|m| ctx.written.borrow().contains(&m.id) == ends && (!ends || ctx.is_inline(m.id)));
    if ends {
        // Those that started last end first.
        here.sort_by_key(|m| {
            std::cmp::Reverse((m.start_offset, std::cmp::Reverse(m.end_offset), m.id))
        });
        for mark in here {
            out.push_str(END);
            ctx.inline.borrow_mut().remove(&mark.id);
        }
    } else {
        here.sort_by_key(|m| (std::cmp::Reverse(m.end_offset), m.id));
        for mark in here {
            write_start(mark, &ctx.hints, out);
            ctx.written.borrow_mut().insert(mark.id);
            if mark.is_blank() {
                out.push_str(END);
            } else {
                ctx.inline.borrow_mut().insert(mark.id);
            }
        }
    }
}

/// Places where controls inside of a paragraph start or end.
pub(crate) fn inline_places(doc: &Document, ctx: &WriteCtx, para: NodeId) -> BTreeSet<usize> {
    let written = ctx.written.borrow();
    doc.controls()
        .filter(|(m, _)| m.start_para == para && m.end_para == para && !written.contains(&m.id))
        .flat_map(|(m, _)| [m.start_offset, m.end_offset])
        .collect()
}
