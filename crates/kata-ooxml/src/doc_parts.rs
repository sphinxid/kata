//! Parts of a file around the text: the sources of citations and the properties of the document.
//! They stay as they are in the file until something in them changes.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use kata_model::references::ROLES;
use kata_model::{CitationStyle, DocProperties, Document, Names, Person, Source};

use crate::writer::xml_escape;
use crate::xml_tree::Node;

const B_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/bibliography";
const RELS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const CORE: &str = "docProps/core.xml";
const APP: &str = "docProps/app.xml";
const SETTINGS_RELS: &str = "word/_rels/settings.xml.rels";
const CUSTOM: &str = "docProps/custom.xml";
/// The property that says that the author is done.
const FINAL: &str = "_MarkAsFinal";

type Parts = BTreeMap<String, Vec<u8>>;

fn text_of<'a>(parts: &'a Parts, name: &str) -> Option<&'a str> {
    std::str::from_utf8(parts.get(name)?).ok()
}

/// The part with the sources, if there is one.
fn sources_part(parts: &Parts) -> Option<(&String, &str)> {
    let mut items = parts.iter().filter(|(name, _)| {
        let name = name.strip_prefix("customXml/item");
        name.is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()))
    });
    items.find_map(|(name, bytes)| {
        let text = std::str::from_utf8(bytes).ok()?;
        let has_root = text.contains("Sources") && text.contains(B_NS);
        has_root.then_some((name, text))
    })
}

fn content(node: &Node<'_>) -> String {
    let text = quick_xml::escape::unescape(node.inner);
    text.map_or_else(|_| node.text.clone(), std::borrow::Cow::into_owned)
}

fn names(role: &Node<'_>) -> Option<Names> {
    if let Some(group) = role.child("Corporate") {
        return Some(Names::Group(content(group)));
    }
    let list = role.child("NameList")?;
    let person = |p: &Node<'_>| {
        let part = |name: &str| p.child(name).map(content).unwrap_or_default();
        Person {
            last: part("Last"),
            first: part("First"),
            middle: part("Middle"),
        }
    };
    let people = list.children.iter().filter(|c| c.name == "Person");
    Some(Names::Persons(people.map(person).collect()))
}

fn read_sources(xml: &str) -> Option<(Vec<Source>, Option<CitationStyle>)> {
    let root = Node::parse(xml, "Sources", &[])?;
    let file = root.attr("SelectedStyle").unwrap_or("");
    let style = CitationStyle::from_file(file, root.attr("StyleName").unwrap_or(""));
    let mut out = Vec::new();
    for node in root.children.iter().filter(|c| c.name == "Source") {
        let mut source = Source::default();
        for child in &node.children {
            match child.name.as_str() {
                "Tag" => source.tag = content(child),
                "SourceType" => source.kind = content(child),
                "Guid" => source.guid = content(child),
                // Roles are in an element that has the name of one of them.
                "Author" => {
                    for role in &child.children {
                        if let Some(names) = names(role) {
                            source.people.insert(role.name.clone(), names);
                        }
                    }
                }
                "RefOrder" => {}
                _ if child.children.is_empty() => {
                    let value = content(child);
                    if !value.is_empty() {
                        source.fields.insert(child.name.clone(), value);
                    }
                }
                _ => {}
            }
        }
        if !source.tag.is_empty() {
            out.push(source);
        }
    }
    Some((out, style))
}

/// A style that Kata does not have shows as the usual one but stays in the file.
fn write_sources(doc: &Document, old: Option<&str>) -> String {
    let settings = &doc.settings;
    let all = CitationStyle::ALL;
    let known = all.iter().find(|s| s.0 == settings.citation_style);
    let (name, file) = known.map_or(("APA", ""), |s| (s.2, s.3));
    let old_root = old.and_then(|xml| Node::parse(xml, "Sources", &["Source"]));
    let kept = old_root.as_ref().and_then(|root| {
        let (file, name) = (root.attr("SelectedStyle")?, root.attr("StyleName")?);
        let same = CitationStyle::from_file(file, name).unwrap_or_default();
        (same == settings.citation_style).then_some((name, file))
    });
    let (name, file) = kept.unwrap_or((name, file));
    let mut s = format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>"#,
            "\n",
            r#"<b:Sources SelectedStyle="{}" StyleName="{}" xmlns:b="{}" xmlns="{}">"#
        ),
        xml_escape(file),
        xml_escape(name),
        B_NS,
        B_NS
    );
    for source in &settings.sources {
        let _ = write!(s, "<b:Source><b:Tag>{}</b:Tag>", xml_escape(&source.tag));
        let _ = write!(
            s,
            "<b:SourceType>{}</b:SourceType>",
            xml_escape(if source.kind.is_empty() {
                "Misc"
            } else {
                &source.kind
            })
        );
        if !source.guid.is_empty() {
            let _ = write!(s, "<b:Guid>{}</b:Guid>", xml_escape(&source.guid));
        }
        if !source.people.is_empty() {
            s.push_str("<b:Author>");
            for role in ROLES {
                let Some(names) = source.people.get(role) else {
                    continue;
                };
                let _ = write!(s, "<b:{role}>");
                match names {
                    Names::Group(name) => {
                        let _ = write!(s, "<b:Corporate>{}</b:Corporate>", xml_escape(name));
                    }
                    Names::Persons(people) => {
                        s.push_str("<b:NameList>");
                        for person in people {
                            s.push_str("<b:Person>");
                            let parts = [
                                ("Last", &person.last),
                                ("First", &person.first),
                                ("Middle", &person.middle),
                            ];
                            for (name, value) in parts.iter().filter(|(_, v)| !v.is_empty()) {
                                let _ = write!(s, "<b:{name}>{}</b:{name}>", xml_escape(value));
                            }
                            s.push_str("</b:Person>");
                        }
                        s.push_str("</b:NameList>");
                    }
                }
                let _ = write!(s, "</b:{role}>");
            }
            s.push_str("</b:Author>");
        }
        let is_name = |n: &str| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric());
        for (name, value) in source.fields.iter().filter(|(n, _)| is_name(n)) {
            let _ = write!(s, "<b:{name}>{}</b:{name}>", xml_escape(value));
        }
        s.push_str("</b:Source>");
    }
    s.push_str("</b:Sources>");
    s
}

fn read_properties(parts: &Parts) -> DocProperties {
    let mut out = DocProperties::default();
    let core = text_of(parts, CORE).and_then(|xml| Node::parse(xml, "coreProperties", &[]));
    if let Some(core) = core {
        let get = |name: &str| core.child(name).map(content).unwrap_or_default();
        out.title = get("title");
        out.subject = get("subject");
        out.author = get("creator");
        out.keywords = get("keywords");
        out.comments = get("description");
        out.category = get("category");
        out.status = get("contentStatus");
        out.last_modified_by = get("lastModifiedBy");
        out.created = get("created");
        out.modified = get("modified");
        out.revision = get("revision").parse().unwrap_or(0);
    }
    let app = text_of(parts, APP).and_then(|xml| Node::parse(xml, "Properties", &[]));
    if let Some(app) = app {
        let get = |name: &str| app.child(name).map(content).unwrap_or_default();
        out.manager = get("Manager");
        out.company = get("Company");
    }
    out
}

fn write_core(p: &DocProperties) -> String {
    let mut s = String::from(concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        "\n",
        r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" "#,
        r#"xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" "#,
        r#"xmlns:dcmitype="http://purl.org/dc/dcmitype/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">"#
    ));
    let revision = if p.revision > 0 {
        p.revision.to_string()
    } else {
        String::new()
    };
    let texts = [
        ("dc:title", &p.title),
        ("dc:subject", &p.subject),
        ("dc:creator", &p.author),
        ("cp:keywords", &p.keywords),
        ("dc:description", &p.comments),
        ("cp:lastModifiedBy", &p.last_modified_by),
        ("cp:revision", &revision),
    ];
    for (name, value) in texts.iter().filter(|(_, v)| !v.is_empty()) {
        let _ = write!(s, "<{name}>{}</{name}>", xml_escape(value));
    }
    for (name, value) in [("created", &p.created), ("modified", &p.modified)] {
        if !value.is_empty() {
            let _ = write!(
                s,
                r#"<dcterms:{name} xsi:type="dcterms:W3CDTF">{}</dcterms:{name}>"#,
                xml_escape(value)
            );
        }
    }
    let ends = [
        ("cp:category", &p.category),
        ("cp:contentStatus", &p.status),
    ];
    for (name, value) in ends.iter().filter(|(_, v)| !v.is_empty()) {
        let _ = write!(s, "<{name}>{}</{name}>", xml_escape(value));
    }
    s.push_str("</cp:coreProperties>");
    s
}

fn write_app(p: &DocProperties, old: Option<&str>) -> String {
    let own = [("Manager", &p.manager), ("Company", &p.company)];
    let mut fresh = String::new();
    for (name, value) in own.iter().filter(|(_, v)| !v.is_empty()) {
        let _ = write!(fresh, "<{name}>{}</{name}>", xml_escape(value));
    }
    let old =
        old.and_then(|xml| Node::parse(xml, "Properties", &["TitlesOfParts", "HeadingPairs"]));
    let mut kept = String::new();
    for child in old.iter().flat_map(|root| &root.children) {
        if !own.iter().any(|(name, _)| child.name == *name) {
            kept.push_str(child.outer);
        }
    }
    if kept.is_empty() {
        kept.push_str("<Application>Kata</Application>");
    }
    format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            "\n",
            r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties" "#,
            r#"xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes">{}{}</Properties>"#
        ),
        kept, fresh
    )
}

fn read_final(parts: &Parts) -> bool {
    let custom = text_of(parts, CUSTOM).and_then(|xml| Node::parse(xml, "Properties", &[]));
    let mut all = custom.iter().flat_map(|root| &root.children);
    all.any(|p| {
        p.attr("name") == Some(FINAL)
            && p.child("bool")
                .is_some_and(|v| matches!(&*content(v), "true" | "1"))
    })
}

/// The properties that users add themselves, with or without the mark.
fn write_custom(is_final: bool, old: Option<&str>) -> String {
    let old = old.and_then(|xml| Node::parse(xml, "Properties", &[]));
    let mut kept = String::new();
    // The first number that may be used is 2.
    let mut next = 2;
    for child in old.iter().flat_map(|root| &root.children) {
        if child.attr("name") != Some(FINAL) {
            kept.push_str(child.outer);
            next = next.max(child.int("pid").unwrap_or(1) + 1);
        }
    }
    if is_final {
        let _ = write!(
            kept,
            concat!(
                r#"<property fmtid="{{D5CDD505-2E9C-101B-9397-08002B2CF9AE}}" pid="{}" "#,
                r#"name="{}"><vt:bool>true</vt:bool></property>"#
            ),
            next, FINAL
        );
    }
    format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            "\n",
            r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/custom-properties" "#,
            r#"xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes">{}</Properties>"#
        ),
        kept
    )
}

pub(crate) fn read(parts: &Parts, doc: &mut Document) {
    if let Some(settings) = text_of(parts, "word/settings.xml") {
        let rels = text_of(parts, SETTINGS_RELS);
        let rels = rels.and_then(|xml| Node::parse(xml, "Relationships", &[]));
        let mut rels = rels.iter().flat_map(|root| &root.children);
        let source = rels.find(|n| {
            n.attr("Type")
                .is_some_and(|t| t.ends_with("/mailMergeSource"))
        });
        let source = source.and_then(|n| n.attr("Target"));
        doc.settings.merge = crate::merge_xml::read(settings, source);
    }
    doc.settings.is_final = read_final(parts);
    doc.settings.properties = read_properties(parts);
    if let Some((sources, style)) = sources_part(parts).and_then(|(_, xml)| read_sources(xml)) {
        doc.settings.sources = sources;
        doc.settings.citation_style = style.unwrap_or_default();
    }
}

/// What the file needs besides the parts that were kept.
#[derive(Default)]
pub(crate) struct Extra {
    /// Parts by their name, also instead of kept ones.
    pub parts: Parts,
    pub content_types: String,
    pub package_rels: String,
    pub document_rels: Vec<(&'static str, String)>,
}

impl Extra {
    fn package(&mut self, id: &str, kind: &str, part: &str, mime: &str) {
        let _ = writeln!(
            self.package_rels,
            r#"  <Relationship Id="{id}" Type="{kind}" Target="{part}"/>"#
        );
        let _ = writeln!(
            self.content_types,
            r#"  <Override PartName="/{part}" ContentType="{mime}"/>"#
        );
    }

    pub(crate) fn of(doc: &Document) -> Self {
        let kept = &doc.passthrough.untouched_parts;
        let mut out = Self::default();
        let p = &doc.settings.properties;
        let old = read_properties(kept);
        if old != *p {
            if !kept.contains_key(CORE) {
                out.package(
                    "rIdCoreProperties",
                    "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties",
                    CORE,
                    "application/vnd.openxmlformats-package.core-properties+xml",
                );
            }
            out.parts.insert(CORE.into(), write_core(p).into_bytes());
            if (&old.manager, &old.company) != (&p.manager, &p.company) {
                if !kept.contains_key(APP) {
                    out.package(
                        "rIdAppProperties",
                        &format!("{RELS}/extended-properties"),
                        APP,
                        "application/vnd.openxmlformats-officedocument.extended-properties+xml",
                    );
                }
                let app = write_app(p, text_of(kept, APP));
                out.parts.insert(APP.into(), app.into_bytes());
            }
        }
        let is_final = doc.settings.is_final;
        if is_final != read_final(kept) {
            if !kept.contains_key(CUSTOM) {
                out.package(
                    "rIdCustomProperties",
                    &format!("{RELS}/custom-properties"),
                    CUSTOM,
                    "application/vnd.openxmlformats-officedocument.custom-properties+xml",
                );
            }
            let custom = write_custom(is_final, text_of(kept, CUSTOM));
            out.parts.insert(CUSTOM.into(), custom.into_bytes());
        }
        let known = sources_part(kept);
        let before = known.and_then(|(_, xml)| read_sources(xml));
        let (sources, style) = before.unwrap_or_default();
        let same = sources == doc.settings.sources
            && style.unwrap_or_default() == doc.settings.citation_style;
        if !same {
            let xml = write_sources(doc, known.map(|(_, xml)| xml));
            if let Some((name, _)) = known {
                out.parts.insert(name.clone(), xml.into_bytes());
            } else {
                let free = |n: &u32| !kept.contains_key(&format!("customXml/item{n}.xml"));
                let n = (1..=u32::MAX).find(free).unwrap_or(1);
                out.add_sources(n, xml, doc);
            }
        }
        out.add_glossary(doc);
        out.add_merge_source(doc);
        out
    }

    /// The hints of content controls.
    fn add_glossary(&mut self, doc: &Document) {
        use crate::control_xml::GLOSSARY;
        let (_, Some(xml)) = crate::control_xml::glossary(doc) else {
            return;
        };
        self.parts.insert(GLOSSARY.into(), xml.into_bytes());
        if doc.passthrough.untouched_parts.contains_key(GLOSSARY) {
            return;
        }
        let kind =
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/glossaryDocument";
        self.document_rels
            .push((kind, "glossary/document.xml".into()));
        let mime = "application/vnd.openxmlformats-officedocument.wordprocessingml";
        for (part, kind) in [("document", "document.glossary"), ("styles", "styles")] {
            let _ = writeln!(
                self.content_types,
                r#"  <Override PartName="/word/glossary/{part}.xml" ContentType="{mime}.{kind}+xml"/>"#
            );
        }
        let styles = crate::writer::serialize_styles_xml(doc);
        self.parts
            .insert("word/glossary/styles.xml".into(), styles.into_bytes());
        let rels = format!(
            concat!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
                "\n",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
                r#"<Relationship Id="rId1" Type="{}/styles" Target="styles.xml"/></Relationships>"#
            ),
            RELS
        );
        self.parts.insert(
            "word/glossary/_rels/document.xml.rels".into(),
            rels.into_bytes(),
        );
    }

    /// Says where the list of recipients is.
    fn add_merge_source(&mut self, doc: &Document) {
        let kept = text_of(&doc.passthrough.untouched_parts, SETTINGS_RELS);
        let source = doc.settings.merge.as_ref().map(|m| m.source.as_str());
        let source = source.filter(|s| !s.is_empty());
        let old = kept.and_then(|xml| Node::parse(xml, "Relationships", &[]));
        let old = old.iter().flat_map(|root| &root.children);
        let is_source = |n: &&Node<'_>| {
            n.attr("Type")
                .is_some_and(|t| t.ends_with("/mailMergeSource"))
        };
        let had_source = old.clone().any(|n| is_source(&n));
        if source.is_none() && !had_source {
            return;
        }
        let mut rels = String::from(concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            "\n",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#
        ));
        for node in old.filter(|n| !is_source(n)) {
            rels.push_str(node.outer);
        }
        if let Some(source) = source {
            let _ = write!(
                rels,
                r#"<Relationship Id="{}" Type="{RELS}/mailMergeSource" Target="{}" TargetMode="External"/>"#,
                crate::merge_xml::SOURCE_ID,
                xml_escape(&crate::merge_xml::file_address(source))
            );
        }
        rels.push_str("</Relationships>");
        self.parts.insert(SETTINGS_RELS.into(), rels.into_bytes());
    }

    fn add_sources(&mut self, n: u32, xml: String, doc: &Document) {
        // Any id will do as long as it stays the same for the same document.
        let hash = doc.settings.sources.iter().fold(0x811c_9dc5_u32, |h, s| {
            s.tag
                .bytes()
                .fold(h, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193))
        });
        let props = format!(
            concat!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>"#,
                "\n",
                r#"<ds:datastoreItem ds:itemID="{{{0:08X}-4B41-4154-8A41-{0:08X}0001}}" "#,
                r#"xmlns:ds="http://schemas.openxmlformats.org/officeDocument/2006/customXml">"#,
                r#"<ds:schemaRefs><ds:schemaRef ds:uri="{1}"/></ds:schemaRefs></ds:datastoreItem>"#
            ),
            hash, B_NS
        );
        let rels = format!(
            concat!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
                "\n",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
                r#"<Relationship Id="rId1" Type="{}/customXmlProps" Target="itemProps{}.xml"/></Relationships>"#
            ),
            RELS, n
        );
        let mut put = |name: String, text: String| self.parts.insert(name, text.into_bytes());
        put(format!("customXml/item{n}.xml"), xml);
        put(format!("customXml/itemProps{n}.xml"), props);
        put(format!("customXml/_rels/item{n}.xml.rels"), rels);
        let _ = writeln!(
            self.content_types,
            concat!(
                r#"  <Override PartName="/customXml/itemProps{}.xml" "#,
                r#"ContentType="application/vnd.openxmlformats-officedocument.customXmlProperties+xml"/>"#
            ),
            n
        );
        let target = format!("../customXml/item{n}.xml");
        let kind = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml";
        self.document_rels.push((kind, target));
    }
}
