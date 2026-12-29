//! Text that lives in parts of its own: headers, footers, footnotes, endnotes and the watermark,
//! which Word stores as a shape inside the header.
use std::collections::BTreeMap;
use std::fmt::Write as _;

use kata_model::{
    Block, Document, HeaderFooterStory, NoteStory, RawRelationship, SectionProps, Watermark,
};
use kata_primitives::Color;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::OoxmlError;
use crate::capture::root_children;
use crate::drawing::{DRAWING_NAMESPACES, WriteCtx};
use crate::math_xml::M_NS;
use crate::reader::{SecurityLimits, attr_val, local_name, parse_blocks, parse_relationships};
use crate::writer::{R_NS, W_NS, write_blocks, xml_escape};

type Parts = BTreeMap<String, Vec<u8>>;
type Rels = BTreeMap<String, RawRelationship>;

const REL_BASE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Header,
    Footer,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Header => "header",
            Self::Footer => "footer",
        }
    }
}

/// Header and footer relationships with the story id each one gets.
fn story_rels(rels: &Rels) -> impl Iterator<Item = (u32, Kind, &RawRelationship)> {
    rels.values()
        .filter_map(|rel| {
            let kind = match rel.rel_type.rsplit('/').next() {
                Some("header") => Kind::Header,
                Some("footer") => Kind::Footer,
                _ => return None,
            };
            Some((kind, rel))
        })
        .zip(1..)
        .map(|((kind, rel), id)| (id, kind, rel))
}

pub(crate) fn part_path(target: &str) -> String {
    target
        .strip_prefix('/')
        .map_or_else(|| format!("word/{target}"), str::to_string)
}

pub(crate) fn rels_path(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

/// Paths of every part this module reads, so they are not also copied verbatim.
pub(crate) fn modeled_parts(rels: &Rels) -> Vec<String> {
    story_rels(rels)
        .map(|(_, _, rel)| part_path(&rel.target))
        .chain([
            "word/footnotes.xml".to_string(),
            "word/endnotes.xml".to_string(),
        ])
        .flat_map(|part| [rels_path(&part), part])
        .collect()
}

/// Resolves `w:headerReference` / `w:footerReference`.
pub(crate) fn apply_reference(e: &BytesStart<'_>, rels: &Rels, sp: &mut SectionProps) {
    let Some(rid) = attr_val(e, "id") else { return };
    let Some((id, kind, _)) = story_rels(rels).find(|(_, _, rel)| rel.id == rid) else {
        return;
    };
    let slot = match (kind, attr_val(e, "type").as_deref()) {
        (Kind::Header, Some("first")) => &mut sp.header_first,
        (Kind::Header, Some("even")) => &mut sp.header_even,
        (Kind::Header, _) => &mut sp.header_default,
        (Kind::Footer, Some("first")) => &mut sp.footer_first,
        (Kind::Footer, Some("even")) => &mut sp.footer_even,
        (Kind::Footer, _) => &mut sp.footer_default,
    };
    *slot = Some(id);
}

// ------------------------------------------------------------------------------------- reading

/// Relationships of a story part. Those that may be named by preserved XML are remembered.
fn read_rels(
    parts: &Parts,
    part: &str,
    key: String,
    doc: &mut Document,
    limits: SecurityLimits,
) -> Result<Rels, OoxmlError> {
    let Some(bytes) = parts.get(&rels_path(part)) else {
        return Ok(Rels::new());
    };
    let rels = parse_relationships(bytes, limits)?;
    let keep: Vec<RawRelationship> = rels
        .iter()
        .filter(|r| !r.rel_type.ends_with("/hyperlink"))
        .cloned()
        .collect();
    if !keep.is_empty() {
        doc.passthrough.story_rels.insert(key, keep);
    }
    Ok(rels.into_iter().map(|r| (r.id.clone(), r)).collect())
}

/// Reads all stories. Runs after the body, whose sections refer to them.
pub(crate) fn read_stories(
    parts: &Parts,
    rels: &Rels,
    doc: &mut Document,
    limits: SecurityLimits,
) -> Result<(), OoxmlError> {
    let mut watermarks: BTreeMap<u32, Watermark> = BTreeMap::new();
    for (id, kind, rel) in story_rels(rels) {
        let part = part_path(&rel.target);
        let Some(bytes) = parts.get(&part) else {
            continue;
        };
        let own_rels = read_rels(parts, &part, format!("{}{id}", kind.name()), doc, limits)?;
        let blocks = parse_blocks(bytes, &own_rels, doc, limits, false)?;
        if kind == Kind::Header
            && let Some(mark) = blocks.iter().find_map(|b| find_watermark(doc, b))
        {
            watermarks.insert(id, mark);
        }
        let story = HeaderFooterStory { id, blocks };
        match kind {
            Kind::Header => doc.headers.insert(id, story),
            Kind::Footer => doc.footers.insert(id, story),
        };
    }

    for idx in 0..doc.sections.len() {
        // A section without a header of its own shows the one of the section before it.
        if let Some(prev) = idx.checked_sub(1).map(|i| doc.sections[i].props.clone()) {
            let sp = &mut doc.sections[idx].props;
            for (own, inherited) in [
                (&mut sp.header_default, prev.header_default),
                (&mut sp.header_first, prev.header_first),
                (&mut sp.header_even, prev.header_even),
                (&mut sp.footer_default, prev.footer_default),
                (&mut sp.footer_first, prev.footer_first),
                (&mut sp.footer_even, prev.footer_even),
            ] {
                *own = own.or(inherited);
            }
        }
        let sp = &mut doc.sections[idx].props;
        sp.watermark = sp
            .header_default
            .and_then(|id| watermarks.get(&id))
            .cloned();
        if sp.watermark.is_some() {
            // The writer adds the shape again, so it must not stay in the headers as well.
            let headers = [sp.header_default, sp.header_first, sp.header_even];
            for id in headers.into_iter().flatten() {
                remove_watermark(doc, id);
            }
        }
    }

    for (part, name, endnotes) in [
        ("word/footnotes.xml", "footnote", false),
        ("word/endnotes.xml", "endnote", true),
    ] {
        let Some(bytes) = parts.get(part) else {
            continue;
        };
        let own_rels = read_rels(parts, part, format!("{name}s"), doc, limits)?;
        for note in root_children(bytes, &[name], limits)? {
            // Separator lines are notes with a special type.
            let regular = note.kind.as_deref().is_none_or(|k| k == "normal");
            let Some(id) = note.id.and_then(|s| s.parse::<u32>().ok()) else {
                continue;
            };
            if !regular {
                continue;
            }
            let blocks = parse_blocks(note.xml.as_bytes(), &own_rels, doc, limits, false)?;
            let story = NoteStory { id, blocks };
            if endnotes {
                doc.endnotes.insert(id, story);
            } else {
                doc.footnotes.insert(id, story);
            }
        }
    }
    Ok(())
}

const WATERMARK_ID: &str = "PowerPlusWaterMarkObject";

fn find_watermark(doc: &Document, block: &Block) -> Option<Watermark> {
    let Block::Paragraph(id) = block else {
        return None;
    };
    let bag = doc.paragraph(*id)?.passthrough.as_ref()?;
    bag.raw_children.iter().find_map(|xml| parse_watermark(xml))
}

fn remove_watermark(doc: &mut Document, header: u32) {
    let blocks = doc
        .headers
        .get(&header)
        .map_or_else(Vec::new, |s| s.blocks.clone());
    for block in blocks {
        if let Block::Paragraph(id) = block
            && let Some(p) = doc.paragraphs.get_mut(&id)
            && let Some(bag) = p.passthrough.as_mut()
        {
            bag.raw_children
                .retain(|xml| parse_watermark(xml).is_none());
            if bag.is_empty() {
                p.passthrough = None;
            }
        }
    }
}

/// Reads one `name:value` pair of a VML style attribute.
fn css<'a>(style: &'a str, name: &str) -> Option<&'a str> {
    style.split(';').find_map(|pair| {
        let (key, value) = pair.split_once(':')?;
        (key.trim() == name).then(|| value.trim().trim_matches(['"', '\'']))
    })
}

fn parse_watermark(xml: &str) -> Option<Watermark> {
    if !xml.contains(WATERMARK_ID) {
        return None;
    }
    let mut reader = Reader::from_reader(xml.as_bytes());
    let mut buf = Vec::new();
    let mut color = Color::rgb(0xC0, 0xC0, 0xC0);
    let mut diagonal = false;
    let mut found = None;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e) | Event::Empty(ref e)) => {
                match local_name(e.name().as_ref()).as_str() {
                    "shape" => {
                        let style = attr_val(e, "style").unwrap_or_default();
                        diagonal = css(&style, "rotation").is_some_and(|r| r != "0");
                        color = attr_val(e, "fillcolor")
                            .and_then(|c| Color::from_hex(c.split(' ').next().unwrap_or("")))
                            .unwrap_or(color);
                    }
                    "textpath" => {
                        if let Some(text) = attr_val(e, "string") {
                            let style = attr_val(e, "style").unwrap_or_default();
                            found = Some(Watermark {
                                text,
                                color,
                                font_family: css(&style, "font-family")
                                    .unwrap_or("Calibri")
                                    .to_string(),
                                diagonal,
                            });
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => return found,
            _ => {}
        }
        buf.clear();
    }
}

// ------------------------------------------------------------------------------------- writing

/// A finished part below `word/`.
pub(crate) struct StoryPart {
    /// `header1.xml`
    pub name: String,
    /// `header`, also the last segment of the relationship type and content type.
    pub kind: &'static str,
    pub rid: String,
    pub xml: String,
    pub rels: Option<String>,
}

#[derive(Default)]
pub(crate) struct Stories {
    pub parts: Vec<StoryPart>,
    /// `w:headerReference` / `w:footerReference` elements of each section.
    pub section_refs: Vec<String>,
}

/// What a header or footer part contains.
#[derive(PartialEq)]
struct Content<'a> {
    kind: Kind,
    story: Option<u32>,
    watermark: Option<&'a Watermark>,
}

impl Stories {
    pub fn build(doc: &Document, ctx: &WriteCtx, mut alloc_rid: impl FnMut() -> String) -> Self {
        let mut out = Self::default();
        let mut written: Vec<(Content<'_>, String)> = Vec::new();
        // Slots that some earlier section has filled and later ones would inherit.
        let mut filled = [false; 6];
        for section in &doc.sections {
            let sp = &section.props;
            let slots = [
                (Kind::Header, "default", sp.header_default, true),
                (
                    Kind::Header,
                    "first",
                    sp.header_first,
                    sp.different_first_page,
                ),
                (Kind::Header, "even", sp.header_even, sp.different_odd_even),
                (Kind::Footer, "default", sp.footer_default, true),
                (
                    Kind::Footer,
                    "first",
                    sp.footer_first,
                    sp.different_first_page,
                ),
                (Kind::Footer, "even", sp.footer_even, sp.different_odd_even),
            ];
            let mut refs = String::new();
            for (slot, (kind, name, story, shown)) in slots.into_iter().enumerate() {
                let stories = match kind {
                    Kind::Header => &doc.headers,
                    Kind::Footer => &doc.footers,
                };
                // An even page without a header of its own shows the default one in Kata.
                let story = story
                    .filter(|id| stories.contains_key(id))
                    .or(match (kind, name) {
                        (Kind::Header, "even") if shown => sp.header_default,
                        (Kind::Footer, "even") if shown => sp.footer_default,
                        _ => None,
                    })
                    .filter(|id| stories.contains_key(id));
                let watermark = sp
                    .watermark
                    .as_ref()
                    .filter(|w| kind == Kind::Header && shown && !w.text.is_empty());
                if story.is_none() && watermark.is_none() && !filled[slot] {
                    continue;
                }
                filled[slot] = true;
                let content = Content {
                    kind,
                    story,
                    watermark,
                };
                let known = written.iter().find(|(c, _)| *c == content);
                let rid = if let Some((_, rid)) = known {
                    rid.clone()
                } else {
                    let rid = alloc_rid();
                    let blocks = story.map_or(&[][..], |id| stories[&id].blocks.as_slice());
                    if let Some(mark) = watermark {
                        ctx.set_paragraph_lead(watermark_xml(mark, out.parts.len()));
                    }
                    let mut body = String::new();
                    write_blocks(doc, blocks, ctx, &mut body);
                    let key = story.map(|id| format!("{}{id}", kind.name()));
                    let part = finish_part(
                        doc,
                        ctx,
                        kind.name(),
                        free_name(doc, kind.name(), out.parts.len() + 1),
                        rid.clone(),
                        match kind {
                            Kind::Header => "hdr",
                            Kind::Footer => "ftr",
                        },
                        &body,
                        key.as_deref(),
                    );
                    out.parts.push(part);
                    written.push((content, rid.clone()));
                    rid
                };
                let _ = write!(
                    refs,
                    r#"<w:{}Reference w:type="{name}" r:id="{rid}"/>"#,
                    kind.name()
                );
            }
            out.section_refs.push(refs);
        }

        for (kind, tag, notes) in [
            ("footnotes", "footnote", &doc.footnotes),
            ("endnotes", "endnote", &doc.endnotes),
        ] {
            if notes.is_empty() {
                continue;
            }
            let [line, continued] = separator_ids(notes);
            let mut body = format!(
                concat!(
                    r#"<w:{0} w:type="separator" w:id="{1}"><w:p><w:r><w:separator/></w:r></w:p></w:{0}>"#,
                    r#"<w:{0} w:type="continuationSeparator" w:id="{2}"><w:p><w:r>"#,
                    r#"<w:continuationSeparator/></w:r></w:p></w:{0}>"#
                ),
                tag, line, continued
            );
            for note in notes.values() {
                let _ = write!(body, r#"<w:{tag} w:id="{}">"#, note.id);
                ctx.set_paragraph_lead(format!(
                    concat!(
                        r#"<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr>"#,
                        r#"<w:{}Ref/><w:t xml:space="preserve"> </w:t></w:r>"#
                    ),
                    tag
                ));
                write_blocks(doc, &note.blocks, ctx, &mut body);
                let _ = write!(body, "</w:{tag}>");
            }
            let rid = alloc_rid();
            let name = format!("{kind}.xml");
            out.parts.push(finish_part(
                doc,
                ctx,
                kind,
                name,
                rid,
                kind,
                &body,
                Some(kind),
            ));
        }
        out
    }
}

/// Ids of the separator entries, which must not collide with a real note.
pub(crate) fn separator_ids(notes: &BTreeMap<u32, NoteStory>) -> [i32; 2] {
    [-1, if notes.contains_key(&0) { -2 } else { 0 }]
}

/// First unused `header{n}.xml`; a file may contain parts nothing refers to.
fn free_name(doc: &Document, kind: &str, from: usize) -> String {
    let mut n = from;
    loop {
        let name = format!("{kind}{n}.xml");
        let path = format!("word/{name}");
        if !doc.passthrough.untouched_parts.contains_key(&path) {
            return name;
        }
        n += 1000;
    }
}

#[allow(clippy::too_many_arguments)]
fn finish_part(
    doc: &Document,
    ctx: &WriteCtx,
    kind: &'static str,
    name: String,
    rid: String,
    root: &str,
    body: &str,
    rels_key: Option<&str>,
) -> StoryPart {
    let mut rels = String::new();
    let mut add = |id: &str, rel_type: &str, target: &str, external: bool| {
        if body.contains(&format!("\"{id}\"")) {
            let _ = writeln!(
                rels,
                r#"  <Relationship Id="{}" Type="{}" Target="{}"{}/>"#,
                xml_escape(id),
                xml_escape(rel_type),
                xml_escape(target),
                if external {
                    r#" TargetMode="External""#
                } else {
                    ""
                }
            );
        }
    };
    for rel in rels_key
        .and_then(|key| doc.passthrough.story_rels.get(key))
        .into_iter()
        .flatten()
    {
        let external = rel.target_mode.as_deref() == Some("External");
        add(&rel.id, &rel.rel_type, &rel.target, external);
    }
    for (id, target) in &ctx.media.new_rels {
        add(id, &format!("{REL_BASE}/image"), target, false);
    }
    for ((para, link), id) in &ctx.link_rids {
        let link = doc
            .paragraph(*para)
            .and_then(|p| p.hyperlinks.iter().find(|h| h.id == *link));
        if let Some(link) = link {
            add(id, &format!("{REL_BASE}/hyperlink"), &link.target, true);
        }
    }
    StoryPart {
        name,
        kind,
        rid,
        xml: format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:{root} xmlns:w="{W_NS}" xmlns:r="{R_NS}" xmlns:m="{M_NS}"{DRAWING_NAMESPACES}>{body}</w:{root}>
"#
        ),
        rels: (!rels.is_empty()).then(|| {
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
{rels}</Relationships>
"#
            )
        }),
    }
}

/// The `WordArt` shape Word itself inserts for a text watermark, sized like Kata draws it.
fn watermark_xml(mark: &Watermark, index: usize) -> String {
    let width = 29 * mark.text.chars().count().max(1);
    let rotation = if mark.diagonal { "rotation:315;" } else { "" };
    let n = index + 1;
    format!(
        concat!(
            r##"<w:r><w:rPr><w:noProof/></w:rPr><w:pict>"##,
            r##"<v:shapetype id="_x0000_t136" coordsize="21600,21600" o:spt="136" adj="10800" "##,
            r##"path="m@7,l@8,m@5,21600l@6,21600e"><v:formulas><v:f eqn="sum #0 0 10800"/>"##,
            r##"<v:f eqn="prod #0 2 1"/><v:f eqn="sum 21600 0 @1"/><v:f eqn="sum 0 0 @2"/>"##,
            r##"<v:f eqn="sum 21600 0 @3"/><v:f eqn="if @0 @3 0"/><v:f eqn="if @0 21600 @1"/>"##,
            r##"<v:f eqn="if @0 0 @2"/><v:f eqn="if @0 @4 21600"/><v:f eqn="mid @5 @6"/>"##,
            r##"<v:f eqn="mid @8 @5"/><v:f eqn="mid @7 @8"/><v:f eqn="mid @6 @7"/>"##,
            r##"<v:f eqn="sum @6 0 @5"/></v:formulas><v:path textpathok="t" "##,
            r##"o:connecttype="custom" o:connectlocs="@9,0;@10,10800;@11,21600;@12,10800" "##,
            r##"o:connectangles="270,180,90,0"/><v:textpath on="t" fitshape="t"/>"##,
            r##"<v:handles><v:h position="#0,bottomRight" xrange="6629,14971"/></v:handles>"##,
            r##"<o:lock v:ext="edit" text="t" shapetype="t"/></v:shapetype>"##,
            r##"<v:shape id="{id}{n}" o:spid="_x0000_s{spid}" type="#_x0000_t136" "##,
            r##"style="position:absolute;margin-left:0;margin-top:0;width:{width}pt;"##,
            r##"height:48pt;{rotation}z-index:-251658752;"##,
            r##"mso-position-horizontal:center;mso-position-horizontal-relative:page;"##,
            r##"mso-position-vertical:center;mso-position-vertical-relative:page" "##,
            r##"o:allowincell="f" fillcolor="#{color}" stroked="f">"##,
            r##"<v:textpath style="font-family:&quot;{font}&quot;;font-size:1pt" "##,
            r##"string="{text}"/></v:shape></w:pict></w:r>"##
        ),
        id = WATERMARK_ID,
        n = n,
        spid = 2048 + n,
        width = width,
        rotation = rotation,
        color = mark.color.to_hex_rgb(),
        font = xml_escape(&mark.font_family),
        text = xml_escape(&mark.text),
    )
}
