//! The parts of a package behind charts and the like. Those that were not changed are kept byte
//! for byte, those nothing refers to any more are left out.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::rc::Rc;

use kata_model::graphic::{Chart, Diagram, EmbeddedObject, Ink};
use kata_model::{Document, Graphic, RawRelationship, Theme};

use crate::stories::rels_path;
use crate::{chart_ex_xml, chart_xml, diagram_xml, ink_xml, ole};

const RELS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const RELS_START: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
    "\n",
    r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#
);
const CHART_TYPE: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
const CHART_EX_TYPE: &str = "application/vnd.ms-office.chartex+xml";
const CHART_EX: &str = "http://schemas.microsoft.com/office/2014/relationships/chartEx";
const CHART_COLORS_TYPE: &str = "application/vnd.ms-office.chartcolorstyle+xml";
const CHART_COLORS: &str = "http://schemas.microsoft.com/office/2011/relationships/chartColorStyle";
const XLSX_TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

const INK_TYPE: &str = "application/inkml+xml";

const DIAGRAM_DRAWING: &str =
    "http://schemas.microsoft.com/office/2007/relationships/diagramDrawing";

/// Relationships whose parts belong to one object of the text.
const OF_OBJECTS: [&str; 10] = [
    "/chart",
    "/chartEx",
    "/diagramData",
    "/diagramLayout",
    "/diagramQuickStyle",
    "/diagramColors",
    "/diagramDrawing",
    "/oleObject",
    "/package",
    "/ink",
];

fn is_ink(rel: &RawRelationship) -> bool {
    let kind = rel.rel_type.ends_with("/customXml") || rel.rel_type.ends_with("/ink");
    kind && resolve("word", &rel.target).starts_with("word/ink/")
}

#[derive(Default)]
struct Written {
    /// Path, content type and bytes.
    parts: Vec<(String, &'static str, Vec<u8>)>,
    taken: BTreeSet<String>,
    next_rid: u32,
}

/// Collects the parts that are written anew, and their relationships.
#[derive(Clone, Default)]
pub(crate) struct GraphicParts {
    written: Rc<RefCell<Written>>,
    used_rids: Rc<BTreeSet<String>>,
    /// `(rId, type, target)` of what was written into this part of the text.
    pub rels: Rc<RefCell<Vec<(String, String, String)>>>,
    /// The relationships that the part had when it was read.
    home: Rc<RefCell<Vec<RawRelationship>>>,
    reused: Rc<RefCell<BTreeSet<String>>>,
    /// The files of the pictures by their names in the document.
    media: Rc<BTreeMap<String, String>>,
}

impl GraphicParts {
    pub fn new(
        doc: &Document,
        used_rids: BTreeSet<String>,
        media: BTreeMap<String, String>,
    ) -> Self {
        let taken = doc.passthrough.untouched_parts.keys().cloned().collect();
        Self {
            written: Rc::new(RefCell::new(Written {
                taken,
                ..Written::default()
            })),
            used_rids: Rc::new(used_rids),
            media: Rc::new(media),
            ..Self::default()
        }
    }

    /// The same, for another part of the text.
    pub fn for_part(&self) -> Self {
        Self {
            written: self.written.clone(),
            used_rids: self.used_rids.clone(),
            media: self.media.clone(),
            ..Self::default()
        }
    }

    pub fn start_part(&self, rels: &[RawRelationship]) {
        self.home.replace(rels.to_vec());
        self.reused.borrow_mut().clear();
        self.rels.borrow_mut().clear();
    }

    /// First unused name such as `word/charts/chart3.xml`.
    fn name(&self, start: &str, end: &str) -> String {
        let mut written = self.written.borrow_mut();
        let name = (1..=u32::MAX)
            .map(|n| format!("{start}{n}{end}"))
            .find(|name| !written.taken.contains(name))
            .unwrap_or_default();
        written.taken.insert(name.clone());
        name
    }

    fn add(&self, path: &str, content_type: &'static str, bytes: Vec<u8>) {
        let part = (path.to_string(), content_type, bytes);
        self.written.borrow_mut().parts.push(part);
    }

    fn refer(&self, kind: &str, path: &str) -> String {
        let mut written = self.written.borrow_mut();
        let rid = loop {
            written.next_rid += 1;
            let rid = format!("rIdObject{}", written.next_rid);
            if !self.used_rids.contains(&rid) {
                break rid;
            }
        };
        let target = path.strip_prefix("word/").unwrap_or(path).to_string();
        let mut rels = self.rels.borrow_mut();
        // Newer kinds are given in full.
        let kind = if kind.starts_with("http") {
            kind.to_string()
        } else {
            format!("{RELS}/{kind}")
        };
        rels.push((rid.clone(), kind, target));
        rid
    }

    /// The relationships of the parts a graphic was read from, if they still say the same.
    fn origin(&self, doc: &Document, graphic: &Graphic, size: [i64; 2]) -> Option<String> {
        let rids = match graphic {
            Graphic::Chart(chart) => chart.origin.as_ref()?,
            Graphic::Diagram(diagram) => diagram.origin.as_ref()?,
            Graphic::Object(object) => {
                let rid = object.origin.as_ref()?;
                let home = self.home.borrow();
                let of = |rid: &str| home.iter().find(|r| r.id == rid);
                let read = read_file(doc, &object.program, rid, object.as_icon, &of)?;
                // Several objects may lead to one file.
                return (read.data == object.data && read.file_name == object.file_name)
                    .then(|| rid.clone());
            }
            Graphic::Signature(_) => return None,
            Graphic::Ink(ink) => ink.origin.as_ref()?,
        };
        let home = self.home.borrow();
        let mut read = read_graphic(doc, rids, &|rid| home.iter().find(|r| r.id == rid))?;
        if let (Graphic::Diagram(read), Graphic::Diagram(diagram)) = (&mut read, graphic) {
            // Places on a page are kept less exactly than those in a file.
            let near = |own: &[i64; 2]| (0..2).all(|n| (own[n] - size[n]).abs() <= 1_270);
            let own = diagram.drawn.as_ref().map(|d| d.size).filter(near);
            read.settle(&doc.theme, own.unwrap_or(size));
        }
        // Two charts cannot share a part.
        (read == *graphic && self.reused.borrow_mut().insert(rids.clone())).then(|| rids.clone())
    }

    /// Writes the parts of a graphic, if need be, and gives their relationships. `size` is that
    /// of its frame in EMU.
    pub fn write(&self, doc: &Document, graphic: &Graphic, size: [i64; 2]) -> String {
        if let Some(rids) = self.origin(doc, graphic, size) {
            return rids;
        }
        match graphic {
            Graphic::Chart(chart) => {
                let newer = chart.kind.kind.is_new();
                let (start, content, xml) = if newer {
                    let xml = chart_ex_xml::write(chart, &doc.theme);
                    ("word/charts/chartEx", CHART_EX_TYPE, xml)
                } else {
                    let xml = chart_xml::write(chart, &doc.theme);
                    ("word/charts/chart", CHART_TYPE, xml)
                };
                let path = self.name(start, ".xml");
                self.add(&path, content, xml.into());
                let mut more = String::new();
                if newer {
                    let colors = self.name("word/charts/colors", ".xml");
                    let xml = chart_ex_xml::write_colors(chart);
                    self.add(&colors, CHART_COLORS_TYPE, xml.into());
                    let name = colors.rsplit('/').next().unwrap_or_default();
                    more = format!(
                        r#"<Relationship Id="rId2" Type="{CHART_COLORS}" Target="{name}"/>"#
                    );
                }
                let book = self.name("word/embeddings/Microsoft_Excel_Worksheet", ".xlsx");
                let sheet = crate::sheet::write_workbook(&chart_xml::workbook(chart));
                self.add(&book, XLSX_TYPE, sheet.unwrap_or_default());
                let target = book.strip_prefix("word/").unwrap_or(&book);
                let rels = format!(
                    r#"{RELS_START}<Relationship Id="rId1" Type="{RELS}/package" Target="../{target}"/>{more}</Relationships>"#
                );
                self.add(&rels_path(&path), "", rels.into());
                self.refer(if newer { CHART_EX } else { "chart" }, &path)
            }
            Graphic::Diagram(diagram) => self.write_diagram(doc, diagram, size),
            Graphic::Object(object) => {
                let (start, end, kind, bytes) = ole::part_of(object);
                let path = self.name(&format!("word/embeddings/{start}"), &format!(".{end}"));
                self.add(&path, kind, bytes);
                let relation = if end == "bin" { "oleObject" } else { "package" };
                self.refer(relation, &path)
            }
            Graphic::Signature(_) => String::new(),
            Graphic::Ink(ink) => {
                let path = self.name("word/ink/ink", ".xml");
                self.add(&path, INK_TYPE, ink_xml::write(ink).into_bytes());
                self.refer("customXml", &path)
            }
        }
    }

    fn write_diagram(&self, doc: &Document, diagram: &Diagram, size: [i64; 2]) -> String {
        // The pictures one part shows; their numbers are those of their relationships.
        let pictures: RefCell<Vec<String>> = RefCell::default();
        let rid = |media_id: &str| {
            let file = self.media.get(media_id)?;
            let mut pictures = pictures.borrow_mut();
            let known = pictures.iter().position(|p| p == file);
            let n = known.unwrap_or_else(|| {
                pictures.push(file.clone());
                pictures.len() - 1
            });
            Some(format!("rId{}", n + 1))
        };
        let part = |name: &str, kind: &str, content: &'static str, xml: String| {
            let path = self.name(&format!("word/diagrams/{name}"), ".xml");
            self.add(&path, content, xml.into());
            let shown = pictures.take();
            if !shown.is_empty() {
                let mut rels = RELS_START.to_string();
                for (n, file) in shown.iter().enumerate() {
                    let _ = write!(
                        rels,
                        r#"<Relationship Id="rId{}" Type="{RELS}/image" Target="../media/{}"/>"#,
                        n + 1,
                        crate::writer::xml_escape(file)
                    );
                }
                self.add(&rels_path(&path), "", (rels + "</Relationships>").into());
            }
            self.refer(kind, &path)
        };
        let drawing = part(
            "drawing",
            DIAGRAM_DRAWING,
            "application/vnd.ms-office.drawingml.diagramDrawing+xml",
            diagram_xml::write_drawing(diagram, &doc.theme, size, &rid),
        );
        [
            part(
                "data",
                "diagramData",
                "application/vnd.openxmlformats-officedocument.drawingml.diagramData+xml",
                diagram_xml::write_data(diagram, &drawing, &rid),
            ),
            part(
                "layout",
                "diagramLayout",
                "application/vnd.openxmlformats-officedocument.drawingml.diagramLayout+xml",
                diagram_xml::write_layout(diagram),
            ),
            part(
                "quickStyle",
                "diagramQuickStyle",
                "application/vnd.openxmlformats-officedocument.drawingml.diagramStyle+xml",
                diagram_xml::write_style(diagram),
            ),
            part(
                "colors",
                "diagramColors",
                "application/vnd.openxmlformats-officedocument.drawingml.diagramColors+xml",
                diagram_xml::write_colors(diagram, &doc.theme),
            ),
        ]
        .join(" ")
    }

    pub fn content_types(&self) -> String {
        let mut out = String::new();
        for (path, kind, _) in &self.written.borrow().parts {
            if !kind.is_empty() {
                let _ = writeln!(
                    out,
                    r#"  <Override PartName="/{path}" ContentType="{kind}"/>"#
                );
            }
        }
        out
    }

    pub fn take_parts(&self) -> Vec<(String, Vec<u8>)> {
        let mut written = self.written.borrow_mut();
        let parts = std::mem::take(&mut written.parts);
        parts.into_iter().map(|(path, _, b)| (path, b)).collect()
    }
}

/// The path of a part that a relationship of a part in this folder names.
fn resolve(folder: &str, target: &str) -> String {
    if let Some(whole) = target.strip_prefix('/') {
        return whole.to_string();
    }
    let mut path: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
    for step in target.split('/') {
        match step {
            ".." => {
                path.pop();
            }
            "." | "" => {}
            other => path.push(other),
        }
    }
    path.join("/")
}

/// Finds a relationship of the part an object is in.
pub(crate) type RelOf<'a> = &'a dyn Fn(&str) -> Option<&'a RawRelationship>;

/// The pictures a part of this path refers to, by their relationships.
fn media_of_part(doc: &Document, path: &str) -> BTreeMap<String, String> {
    let Some(rels) = doc.passthrough.untouched_parts.get(&rels_path(path)) else {
        return BTreeMap::new();
    };
    let folder = path.rsplit_once('/').map_or("", |p| p.0);
    let limits = crate::reader::SecurityLimits::default();
    let found = crate::reader::parse_relationships(rels, limits).unwrap_or_default();
    let name = |rel: RawRelationship| {
        let whole = resolve(folder, &rel.target);
        let name = whole.strip_prefix("word/media/")?;
        let there = rel.target_mode.is_none() && doc.media.contains_key(name);
        there.then(|| (rel.id, name.to_string()))
    };
    found.into_iter().filter_map(name).collect()
}

/// The part with the colours of a chart.
fn colors_of_chart<'a>(doc: &'a Document, path: &str) -> Option<&'a str> {
    let parts = &doc.passthrough.untouched_parts;
    let limits = crate::reader::SecurityLimits::default();
    let rels = crate::reader::parse_relationships(parts.get(&rels_path(path))?, limits).ok()?;
    let mut rels = rels.into_iter();
    let rel = rels.find(|r| r.rel_type.ends_with("/chartColorStyle"))?;
    let folder = path.rsplit_once('/').map_or("", |p| p.0);
    std::str::from_utf8(parts.get(&resolve(folder, &rel.target))?).ok()
}

/// What relationships of the text lead to, if Kata can draw it: one for a chart, four with
/// spaces between them for a diagram.
pub(crate) fn read_graphic(doc: &Document, rids: &str, rels: RelOf<'_>) -> Option<Graphic> {
    let parts = &doc.passthrough.untouched_parts;
    let part = |rid: &str, kind: &str| {
        let rel = rels(rid)?;
        if !rel.rel_type.ends_with(kind) || rel.target_mode.is_some() {
            return None;
        }
        std::str::from_utf8(parts.get(&resolve("word", &rel.target))?).ok()
    };
    let theme: &Theme = &doc.theme;
    let origin = Some(rids.to_string());
    let rids: Vec<&str> = rids.split(' ').collect();
    match rids[..] {
        // Ink has the kind of relationship that data of any sort has.
        [rid] if rels(rid).is_some_and(is_ink) => {
            let ink = ink_xml::read(part(rid, "")?)?;
            Some(Graphic::Ink(Ink { origin, ..ink }))
        }
        [rid] => {
            let chart = if let Some(xml) = part(rid, "/chartEx") {
                let path = resolve("word", &rels(rid)?.target);
                chart_ex_xml::read(xml, colors_of_chart(doc, &path), theme)?
            } else {
                chart_xml::read(part(rid, "/chart")?, theme)?
            };
            Some(Graphic::Chart(Chart { origin, ..chart }))
        }
        [data, layout, style, colors] => {
            let path = |rid: &str| rels(rid).map(|r| resolve("word", &r.target));
            let media = |rid: Option<&str>| {
                let path = rid.and_then(path);
                path.map(|p| media_of_part(doc, &p)).unwrap_or_default()
            };
            let own_media = media(Some(data));
            let data = part(data, "/diagramData")?;
            let drawn = diagram_xml::drawing_rid(data);
            let drawn_media = media(drawn);
            let parts = diagram_xml::Parts {
                media: &|rid| own_media.get(rid).cloned(),
                drawn_media: &|rid| drawn_media.get(rid).cloned(),
                size: &|id| {
                    doc.media
                        .get(id)
                        .and_then(|b| kata_model::graphic::pixels(b))
                },
                data,
                layout: part(layout, "/diagramLayout")?,
                style: part(style, "/diagramQuickStyle")?,
                colors: part(colors, "/diagramColors")?,
                drawing: drawn.and_then(|r| part(r, "/diagramDrawing")),
            };
            let diagram = diagram_xml::read(&parts, theme)?;
            Some(Graphic::Diagram(Diagram { origin, ..diagram }))
        }
        _ => None,
    }
}

/// Reads the file an embedded object leads to.
pub(crate) fn read_file(
    doc: &Document,
    program: &str,
    rid: &str,
    as_icon: bool,
    rels: RelOf<'_>,
) -> Option<EmbeddedObject> {
    let rel = rels(rid)?;
    let known = rel.rel_type.ends_with("/package") || rel.rel_type.ends_with("/oleObject");
    if rel.target_mode.is_some() || !known {
        return None;
    }
    let path = resolve("word", &rel.target);
    let bytes = doc.passthrough.untouched_parts.get(&path)?;
    let object = ole::read_file(program, &path, bytes, as_icon);
    Some(EmbeddedObject {
        origin: Some(rid.to_string()),
        ..object
    })
}

/// Relationships and parts of objects that are gone.
#[derive(Default)]
pub(crate) struct Unused {
    pub rels: BTreeSet<String>,
    pub parts: BTreeSet<String>,
}

fn reach(doc: &Document, start: &[String]) -> BTreeSet<String> {
    let parts = &doc.passthrough.untouched_parts;
    let mut seen = BTreeSet::new();
    let mut open = start.to_vec();
    while let Some(path) = open.pop() {
        if !parts.contains_key(&path) || !seen.insert(path.clone()) {
            continue;
        }
        let rels = rels_path(&path);
        let Some(bytes) = parts.get(&rels) else {
            continue;
        };
        let folder = path.rsplit_once('/').map_or("", |p| p.0);
        let limits = crate::reader::SecurityLimits::default();
        let found = crate::reader::parse_relationships(bytes, limits).unwrap_or_default();
        let inside = found.iter().filter(|r| r.target_mode.is_none());
        open.extend(inside.map(|r| resolve(folder, &r.target)));
        seen.insert(rels);
    }
    seen
}

/// Finds what only deleted or rewritten objects refer to. `texts` are the written parts of the
/// text: the document first, then stories with the relationships they were given.
pub(crate) fn unused(doc: &Document, document: &str, stories: &str) -> Unused {
    let of_object = |r: &&RawRelationship| {
        is_ink(r) || OF_OBJECTS.iter().any(|kind| r.rel_type.ends_with(kind))
    };
    let named = |xml: &str, id: &str| xml.contains(&format!("\"{id}\""));
    let target = |r: &RawRelationship| resolve("word", &r.target);
    let rels = &doc.passthrough.extra_document_rels;
    let own = &doc.passthrough.extra_document_rels;
    let diagrams = named_diagrams(doc, own.iter(), document);
    let in_stories = named_diagrams(doc, doc.passthrough.story_rels.values().flatten(), stories);
    let loose = &doc.passthrough.loose_rels;
    let gone = |r: &&RawRelationship| {
        // The drawings of diagrams are never named in the text.
        let was_used = !loose.contains(&r.id) || r.rel_type.ends_with("/diagramDrawing");
        was_used && of_object(r) && !named(document, &r.id) && !diagrams.contains(&r.id)
    };
    let mut dropped: Vec<String> = rels.iter().filter(gone).map(target).collect();
    let mut kept: Vec<String> = rels.iter().filter(|r| !gone(r)).map(target).collect();
    let mut own: BTreeMap<&str, bool> = BTreeMap::new();
    for rel in doc.passthrough.story_rels.values().flatten() {
        let used = !of_object(&rel) || named(stories, &rel.id) || in_stories.contains(&rel.id);
        *own.entry(&rel.target).or_default() |= used;
    }
    for (path, used) in own {
        let list = if used { &mut kept } else { &mut dropped };
        list.push(resolve("word", path));
    }
    let kept = reach(doc, &kept);
    let parts = reach(doc, &dropped);
    Unused {
        rels: rels.iter().filter(gone).map(|r| r.id.clone()).collect(),
        parts: parts.difference(&kept).cloned().collect(),
    }
}

/// The drawing of a diagram is named in its data, not in the text.
fn named_diagrams<'a>(
    doc: &Document,
    rels: impl Iterator<Item = &'a RawRelationship>,
    text: &str,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for rel in rels {
        if !rel.rel_type.ends_with("/diagramData") || !text.contains(&format!("\"{}\"", rel.id)) {
            continue;
        }
        let data = doc
            .passthrough
            .untouched_parts
            .get(&resolve("word", &rel.target));
        let xml = data.and_then(|b| std::str::from_utf8(b).ok()).unwrap_or("");
        let named = xml.split("relId=\"").skip(1);
        out.extend(named.filter_map(|rest| rest.split('"').next().map(str::to_string)));
    }
    out
}
