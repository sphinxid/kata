use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as FmtWrite;
use std::io::{Cursor, Write};

use kata_model::typography::{STYLISTIC_SETS, setting_value};
use kata_model::{
    Alignment, Block, BookmarkSpan, ColorValue, ContentsLine, ControlLevel, Document, EVERYONE,
    Editing, EmphasisMark, FieldCode, FloatingObject, FontRef, InlineKind, LineNumberRestart,
    LineSpacing, NoteNumbering, NoteRestart, NumFmt, Orientation, PageTextDirection,
    PageVerticalAlign, Paragraph, ParagraphProps, Protection, RevisionKind, Run, RunProps,
    SectionBreakType, SectionProps, StyleKind, TabAlignment, TabLeader, Table, Theme,
    ThemeColorSlot, ThemeFontSlot, ToggleProp, VerticalAlign,
};
use kata_primitives::{Color, HalfPt};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::OoxmlError;
use crate::control_xml::{Around, inline_places, write_at};
use crate::drawing::{
    DRAWING_NAMESPACES, MediaParts, Picture, WriteCtx, content_type_for_extension, write_floats,
    write_inline_picture,
};
use crate::graphic_parts::GraphicParts;
use crate::math_xml::{M_NS, write_omml};
use crate::shape_xml::write_text_effects;
use crate::stories::{Stories, separator_ids};
use crate::tables::{
    write_cell_props, write_page_borders, write_paragraph_borders, write_row_props, write_shading,
    write_table_props, write_table_styles,
};

pub(crate) const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
pub(crate) const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// Serializes `Document` into a valid ECMA-376 `.docx` ZIP archive, preserving all Tier-2
/// unknown XML children and Tier-3 untouched OPC parts byte-for-byte.
pub fn write_docx_bytes(doc: &Document) -> Result<Vec<u8>, OoxmlError> {
    // A signed document is the file that was signed, byte for byte.
    if let Some(signed) = doc.signed_file() {
        return Ok(signed.to_vec());
    }
    let mut cursor = Cursor::new(Vec::new());
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    // Reserve existing passthrough rIds so newly generated hyperlink/core rIds never collide
    let mut used_rids: BTreeSet<String> = doc
        .passthrough
        .extra_document_rels
        .iter()
        .chain(doc.passthrough.story_rels.values().flatten())
        .map(|r| r.id.clone())
        .collect();
    let mut next_rid_num = 1_u32;
    let mut alloc_rid = |used: &mut BTreeSet<String>| -> String {
        loop {
            let candidate = format!("rId{next_rid_num}");
            next_rid_num += 1;
            if used.insert(candidate.clone()) {
                return candidate;
            }
        }
    };

    let rid_styles = alloc_rid(&mut used_rids);
    let rid_settings = alloc_rid(&mut used_rids);
    let rid_theme = alloc_rid(&mut used_rids);
    let in_text = doc.paragraphs.values().any(|p| p.props.list_ref.is_some());
    let mut styles = doc.styles.styles.values();
    let has_numbering = in_text || styles.any(|s| s.ppr.list_ref.is_some());
    let rid_numbering = has_numbering.then(|| alloc_rid(&mut used_rids));
    let rid_comments = (!doc.comments.is_empty()).then(|| alloc_rid(&mut used_rids));
    let rid_comments_ext = (!doc.comments.is_empty()).then(|| alloc_rid(&mut used_rids));

    // Assign rIds for external hyperlinks
    let mut link_rids: BTreeMap<(kata_primitives::NodeId, u32), String> = BTreeMap::new();
    let mut hyperlink_rels: Vec<(String, String)> = Vec::new();
    for p in doc.paragraphs.values() {
        for link in &p.hyperlinks {
            if !link.target.starts_with('#') {
                let rid = alloc_rid(&mut used_rids);
                link_rids.insert((p.id, link.id), rid.clone());
                hyperlink_rels.push((rid, link.target.clone()));
            }
        }
    }

    let media = MediaParts::assign(doc, true, || alloc_rid(&mut used_rids));
    let graphics = GraphicParts::new(doc, used_rids.clone(), media.part_names.clone());
    let mut ctx = WriteCtx::new(link_rids, media, graphics);
    ctx.hints = crate::control_xml::glossary(doc).0;
    let story_media = MediaParts::assign(doc, false, || alloc_rid(&mut used_rids));
    let stories = Stories::build(doc, &ctx.for_stories(story_media), || {
        alloc_rid(&mut used_rids)
    });
    ctx.graphics
        .start_part(&doc.passthrough.extra_document_rels);
    let document_xml = serialize_document_xml(doc, &ctx, &stories);
    let story_xml: String = stories.parts.iter().map(|p| p.xml.as_str()).collect();
    let unused = crate::graphic_parts::unused(doc, &document_xml, &story_xml);
    let around = crate::doc_parts::Extra::of(doc);
    let styles_xml = serialize_styles_xml(doc);
    let settings_xml = serialize_settings_xml(doc);
    let theme_xml = serialize_theme_xml(&doc.theme);
    let mut extra_rels: Vec<(String, &str, &str)> = Vec::new();
    if let Some(ref rid) = rid_numbering {
        extra_rels.push((
            rid.clone(),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering",
            "numbering.xml",
        ));
    }
    if let Some(ref rid) = rid_comments {
        extra_rels.push((
            rid.clone(),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments",
            "comments.xml",
        ));
    }
    if let Some(ref rid) = rid_comments_ext {
        extra_rels.push((
            rid.clone(),
            "http://schemas.microsoft.com/office/2011/relationships/commentsExtended",
            "commentsExtended.xml",
        ));
    }
    for (kind, target) in &around.document_rels {
        extra_rels.push((alloc_rid(&mut used_rids), kind, target));
    }
    let story_types: Vec<String> = stories
        .parts
        .iter()
        .map(|part| format!("{R_NS}/{}", part.kind))
        .collect();
    for (part, rel_type) in stories.parts.iter().zip(&story_types) {
        extra_rels.push((part.rid.clone(), rel_type, &part.name));
    }
    let own_rels = ctx.graphics.rels.take();
    for (rid, kind, target) in &own_rels {
        extra_rels.push((rid.clone(), kind, target));
    }
    let doc_rels_xml = serialize_document_rels(
        doc,
        &rid_styles,
        &rid_settings,
        &rid_theme,
        &hyperlink_rels,
        &ctx.media.new_rels,
        &extra_rels,
        &unused.rels,
    );
    let pkg_rels_xml = serialize_package_rels(doc, &around.package_rels);
    let content_types_xml = serialize_content_types(
        doc,
        &ctx.media,
        has_numbering,
        !doc.comments.is_empty(),
        &stories,
        &format!("{}{}", around.content_types, ctx.graphics.content_types()),
        &unused.parts,
    );

    {
        let mut zip = ZipWriter::new(&mut cursor);

        zip.start_file("[Content_Types].xml", opts)?;
        zip.write_all(content_types_xml.as_bytes())?;

        zip.start_file("_rels/.rels", opts)?;
        zip.write_all(pkg_rels_xml.as_bytes())?;

        zip.start_file("word/document.xml", opts)?;
        zip.write_all(document_xml.as_bytes())?;

        zip.start_file("word/_rels/document.xml.rels", opts)?;
        zip.write_all(doc_rels_xml.as_bytes())?;

        zip.start_file("word/styles.xml", opts)?;
        zip.write_all(styles_xml.as_bytes())?;

        zip.start_file("word/settings.xml", opts)?;
        zip.write_all(settings_xml.as_bytes())?;

        zip.start_file("word/theme/theme1.xml", opts)?;
        zip.write_all(theme_xml.as_bytes())?;

        if has_numbering {
            zip.start_file("word/numbering.xml", opts)?;
            zip.write_all(crate::parts::serialize_numbering_xml(doc).as_bytes())?;
        }
        if !doc.comments.is_empty() {
            zip.start_file("word/comments.xml", opts)?;
            zip.write_all(crate::parts::serialize_comments_xml(doc).as_bytes())?;
            zip.start_file("word/commentsExtended.xml", opts)?;
            zip.write_all(crate::parts::serialize_comments_extended_xml(doc).as_bytes())?;
        }
        for part in &stories.parts {
            zip.start_file(format!("word/{}", part.name), opts)?;
            zip.write_all(part.xml.as_bytes())?;
            if let Some(rels) = &part.rels {
                zip.start_file(format!("word/_rels/{}.rels", part.name), opts)?;
                zip.write_all(rels.as_bytes())?;
            }
        }

        for (media_name, media_bytes) in &doc.media {
            let part = ctx.media.part_names.get(media_name).unwrap_or(media_name);
            zip.start_file(format!("word/media/{part}"), opts)?;
            zip.write_all(media_bytes)?;
        }

        // Tier-3 Passthrough: copy untouched OPC parts verbatim byte-for-byte!
        let kept = doc.passthrough.untouched_parts.iter();
        let kept = kept
            .filter(|(name, _)| !around.parts.contains_key(*name) && !unused.parts.contains(*name));
        for (part_path, part_bytes) in kept.chain(&around.parts) {
            zip.start_file(part_path, opts)?;
            zip.write_all(part_bytes)?;
        }

        for (part_path, part_bytes) in ctx.graphics.take_parts() {
            zip.start_file(part_path, opts)?;
            zip.write_all(&part_bytes)?;
        }

        zip.finish()?;
    }

    Ok(cursor.into_inner())
}

pub(crate) fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn serialize_content_types(
    doc: &Document,
    media: &MediaParts,
    has_numbering: bool,
    has_comments: bool,
    stories: &Stories,
    around: &str,
    unused: &BTreeSet<String>,
) -> String {
    let mut s = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
  <Default Extension="jpeg" ContentType="image/jpeg"/>
  <Default Extension="jpg" ContentType="image/jpeg"/>
  <Default Extension="bin" ContentType="application/vnd.ms-office.vbaProject"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
  <Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/>
  <Override PartName="/word/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
"#,
    );
    if has_numbering {
        s.push_str(
            r#"  <Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/>
"#,
        );
    }
    if has_comments {
        s.push_str(
            r#"  <Override PartName="/word/comments.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"/>
  <Override PartName="/word/commentsExtended.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.commentsExtended+xml"/>
"#,
        );
    }
    for part in &stories.parts {
        let _ = writeln!(
            s,
            r#"  <Override PartName="/word/{}" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{}+xml"/>"#,
            part.name, part.kind
        );
    }
    let extras = &doc.passthrough.extra_content_types;
    for ext in media.extensions() {
        // A second `Default` for the same extension makes the package invalid.
        let builtin = matches!(
            ext.as_str(),
            "rels" | "xml" | "png" | "jpeg" | "jpg" | "bin"
        );
        let attr = format!("extension=\"{ext}\"");
        if !builtin
            && !extras
                .iter()
                .any(|x| x.to_ascii_lowercase().contains(&attr))
        {
            let _ = writeln!(
                s,
                r#"  <Default Extension="{ext}" ContentType="{}"/>"#,
                content_type_for_extension(&ext)
            );
        }
    }
    let gone = |extra: &&String| {
        let mut parts = unused.iter();
        parts.any(|part| extra.contains(&format!("\"/{part}\"")))
    };
    for extra in extras.iter().filter(|e| !gone(e)) {
        let _ = writeln!(s, "  {extra}");
    }
    s.push_str(around);
    s.push_str("</Types>\n");
    s
}

fn serialize_package_rels(doc: &Document, around: &str) -> String {
    let mut s = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
"#,
    );
    for extra in &doc.passthrough.extra_package_rels {
        let _ = writeln!(s, "  {extra}");
    }
    s.push_str(around);
    s.push_str("</Relationships>\n");
    s
}

#[allow(clippy::too_many_arguments)]
fn serialize_document_rels(
    doc: &Document,
    rid_styles: &str,
    rid_settings: &str,
    rid_theme: &str,
    hyperlink_rels: &[(String, String)],
    image_rels: &[(String, String)],
    extra_modeled_rels: &[(String, &str, &str)],
    unused: &BTreeSet<String>,
) -> String {
    let mut s = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
"#,
    );
    let _ = writeln!(
        s,
        r#"  <Relationship Id="{rid_styles}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#
    );
    let _ = writeln!(
        s,
        r#"  <Relationship Id="{rid_settings}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/>"#
    );
    let _ = writeln!(
        s,
        r#"  <Relationship Id="{rid_theme}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/>"#
    );
    for (rid, rtype, target) in extra_modeled_rels {
        let _ = writeln!(
            s,
            r#"  <Relationship Id="{rid}" Type="{rtype}" Target="{target}"/>"#
        );
    }
    for (rid, target) in image_rels {
        let _ = writeln!(
            s,
            r#"  <Relationship Id="{rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="{}"/>"#,
            xml_escape(target)
        );
    }
    for (rid, target) in hyperlink_rels {
        let _ = writeln!(
            s,
            r#"  <Relationship Id="{rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="{}" TargetMode="External"/>"#,
            xml_escape(target)
        );
    }
    let kept = doc.passthrough.extra_document_rels.iter();
    for rel in kept.filter(|r| !unused.contains(&r.id)) {
        if let Some(mode) = &rel.target_mode {
            let _ = writeln!(
                s,
                r#"  <Relationship Id="{}" Type="{}" Target="{}" TargetMode="{}"/>"#,
                xml_escape(&rel.id),
                xml_escape(&rel.rel_type),
                xml_escape(&rel.target),
                xml_escape(mode)
            );
        } else {
            let _ = writeln!(
                s,
                r#"  <Relationship Id="{}" Type="{}" Target="{}"/>"#,
                xml_escape(&rel.id),
                xml_escape(&rel.rel_type),
                xml_escape(&rel.target)
            );
        }
    }
    s.push_str("</Relationships>\n");
    s
}

fn serialize_document_xml(doc: &Document, ctx: &WriteCtx, stories: &Stories) -> String {
    let mut s = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="{W_NS}" xmlns:r="{R_NS}" xmlns:m="{M_NS}"{DRAWING_NAMESPACES}>
"#
    );
    if let Some(color) = doc.settings.page_color {
        let _ = writeln!(s, r#"<w:background w:color="{}"/>"#, color.to_hex_rgb());
    }
    s.push_str("<w:body>\n");

    let all: Vec<Block> = doc.sections.iter().flat_map(|s| s.blocks.clone()).collect();
    let around = Around::blocks(doc, &all, ctx);
    let mut place = 0;
    let sec_count = doc.sections.len();
    for (sec_idx, sec) in doc.sections.iter().enumerate() {
        let refs = stories.section_refs.get(sec_idx).map_or("", String::as_str);
        let mut sect_pr = String::new();
        write_sect_pr(&sec.props, refs, doc, &mut sect_pr);
        let is_last_section = sec_idx + 1 == sec_count;
        let blk_count = sec.blocks.len();
        for (blk_idx, blk) in sec.blocks.iter().enumerate() {
            let is_last_block = blk_idx + 1 == blk_count;
            around.open(place, doc, ctx, &mut s);
            match blk {
                Block::Paragraph(pid) => {
                    if let Some(p) = doc.paragraphs.get(pid) {
                        let embedded_sect =
                            (!is_last_section && is_last_block).then_some(sect_pr.as_str());
                        let (start, end) = contents_field(doc, &sec.blocks, blk_idx);
                        if let Some(code) = start {
                            let lead = ctx.take_paragraph_lead().unwrap_or_default();
                            ctx.set_paragraph_lead(format!(
                                r#"{lead}<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> {} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
                                xml_escape(&code)
                            ));
                        }
                        write_paragraph(doc, p, embedded_sect, ctx, &mut s);
                        if end && s.trim_end().ends_with("</w:p>") {
                            s.truncate(s.trim_end().len() - "</w:p>".len());
                            s.push_str("<w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>\n");
                        }
                    }
                    around.close(place, &mut s);
                }
                Block::Table(tid) => {
                    if let Some(tbl) = doc.tables.get(tid) {
                        write_table(doc, tbl, ctx, &mut s);
                    }
                    around.close(place, &mut s);
                    // The section break belongs to a paragraph, and the body ends with one.
                    if is_last_block {
                        s.push_str("<w:p>");
                        if !is_last_section {
                            let _ = write!(s, "<w:pPr>{sect_pr}</w:pPr>");
                        }
                        s.push_str("</w:p>\n");
                    }
                }
            }
            place += 1;
        }
        if is_last_section {
            s.push_str(&sect_pr);
        }
    }

    s.push_str("</w:body>\n</w:document>\n");
    s
}

/// Word updates a table of contents or an index if its paragraphs are the result of a field.
/// Returns the code if the block starts such a list, and whether the block ends it.
fn contents_field(doc: &Document, blocks: &[Block], at: usize) -> (Option<String>, bool) {
    let paragraph = |i: usize| match blocks.get(i) {
        Some(Block::Paragraph(id)) => doc.paragraphs.get(id),
        _ => None,
    };
    let line = |i: usize| {
        let line = paragraph(i).and_then(|p| doc.contents_line(p));
        line.filter(|l| *l != ContentsLine::Title)
    };
    let Some(here) = line(at) else {
        return (None, false);
    };
    let own = |i: usize| paragraph(i).and_then(|p| p.props.list_code.as_deref());
    let goes_on = |i: usize| line(i).is_some_and(|l| l.same_list(here)) && own(i).is_none();
    let is_first = own(at).is_some()
        || !at
            .checked_sub(1)
            .and_then(line)
            .is_some_and(|l| l.same_list(here));
    let code = is_first.then(|| match here {
        _ if own(at).is_some() => own(at).unwrap_or_default().to_string(),
        ContentsLine::Authority => r#"TOA \h \c "1" \p"#.to_string(),
        ContentsLine::Source => "BIBLIOGRAPHY".to_string(),
        ContentsLine::Index => r#"INDEX \e ", " \c "1""#.to_string(),
        ContentsLine::Caption => {
            let text = paragraph(at).map(Paragraph::visible_text);
            let label = text.as_deref().and_then(|t| t.split_whitespace().next());
            let label = label.unwrap_or("Figure").replace('"', "");
            format!(r#"TOC \h \z \c "{label}""#)
        }
        _ => {
            let lines = (at..).map_while(line);
            let levels = lines.map(|l| match l {
                ContentsLine::Heading(level) => level,
                _ => 1,
            });
            let levels = levels.max().unwrap_or(1).max(3);
            format!(r#"TOC \o "1-{levels}" \h \z \u"#)
        }
    });
    (code, !goes_on(at + 1))
}

fn write_paragraph(
    doc: &Document,
    p: &Paragraph,
    embedded_sect: Option<&str>,
    ctx: &WriteCtx,
    out: &mut String,
) {
    out.push_str("<w:p>");
    let has_ppr =
        p.props != ParagraphProps::default() || embedded_sect.is_some() || !p.revision.is_empty();
    if has_ppr {
        out.push_str("<w:pPr>");
        write_ppr_inner(&p.props, &doc.theme, out);
        let mark = p.props.rpr_mark.as_ref().filter(|m| !m.is_empty());
        if mark.is_some() || p.revision.mark.is_some() {
            out.push_str("<w:rPr>");
            out.push_str(&p.revision.mark.as_ref().map_or(String::new(), mark_xml));
            if let Some(mark) = mark {
                write_rpr_inner(mark, &doc.theme, out);
            }
            out.push_str("</w:rPr>");
        }
        out.push_str(embedded_sect.unwrap_or(""));
        if let Some(before) = &p.revision.before {
            let _ = write!(out, "<w:pPrChange {}><w:pPr>", revision_attrs(&before.0));
            write_ppr_inner(&before.1, &doc.theme, out);
            out.push_str("</w:pPr></w:pPrChange>");
        }
        out.push_str("</w:pPr>");
    }
    if let Some(lead) = ctx.take_paragraph_lead() {
        out.push_str(&lead);
    }

    let write_text = |fl: &FloatingObject, out: &mut String| {
        write_blocks(doc, fl.blocks(), ctx, out);
    };
    write_floats(ctx, doc, p.id, &write_text, out);

    // Emit bookmark starts/ends anchored at offset 0 or within runs
    let mut bm_starts: BTreeMap<usize, Vec<&BookmarkSpan>> = BTreeMap::new();
    let mut bm_ends: BTreeMap<usize, Vec<&BookmarkSpan>> = BTreeMap::new();
    for bm in doc.bookmarks.values().filter(|b| b.control.is_none()) {
        if bm.start_para == p.id {
            bm_starts.entry(bm.start_offset).or_default().push(bm);
        }
        if bm.end_para == p.id {
            bm_ends.entry(bm.end_offset).or_default().push(bm);
        }
    }

    // Emit comment range starts/ends for comments anchored in this paragraph (`TC-REV-004`)
    let mut cm_starts: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
    let mut cm_ends: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
    for c in doc.comments.values() {
        if c.start_para == p.id {
            cm_starts.entry(c.start_offset).or_default().push(c.id);
        }
        if c.end_para == p.id {
            cm_ends.entry(c.end_offset).or_default().push(c.id);
        }
    }

    let mut cursor = 0_usize;
    let mut active_link: Option<u32> = None;

    let controls = inline_places(doc, ctx, p.id);
    // Links, bookmarks and comments can only start and end between runs.
    let boundaries: BTreeSet<usize> = p
        .hyperlinks
        .iter()
        .flat_map(|h| [h.start_offset, h.end_offset])
        .chain(bm_starts.keys().copied())
        .chain(bm_ends.keys().copied())
        .chain(cm_starts.keys().copied())
        .chain(cm_ends.keys().copied())
        .chain(controls.iter().copied())
        .collect();

    for run in &split_runs(&p.runs, &boundaries) {
        // Elements cannot overlap, so a link ends before a control does and goes on after it.
        if controls.contains(&cursor) && active_link.take().is_some() {
            out.push_str("</w:hyperlink>");
        }
        emit_bookmark_markers(cursor, &mut bm_starts, &mut bm_ends, out);
        write_at(doc, ctx, p.id, cursor, true, out);
        write_at(doc, ctx, p.id, cursor, false, out);
        if let Some(ids) = cm_ends.remove(&cursor) {
            for cid in ids {
                write_comment_end(cid, out);
            }
        }
        if let Some(ids) = cm_starts.remove(&cursor) {
            for cid in ids {
                let _ = write!(out, r#"<w:commentRangeStart w:id="{cid}"/>"#);
            }
        }

        // Close hyperlink if we passed its end_offset
        if let Some(lid) = active_link
            && let Some(link) = p.hyperlinks.iter().find(|h| h.id == lid)
            && cursor >= link.end_offset
        {
            out.push_str("</w:hyperlink>");
            active_link = None;
        }
        // Open hyperlink if starting here
        if active_link.is_none()
            && let Some(link) = p
                .hyperlinks
                .iter()
                .find(|h| (h.start_offset..h.end_offset).contains(&cursor))
        {
            if let Some(anchor) = link.target.strip_prefix('#') {
                let _ = write!(out, r#"<w:hyperlink w:anchor="{}""#, xml_escape(anchor));
            } else if let Some(rid) = ctx.link_rids.get(&(p.id, link.id)) {
                let _ = write!(out, r#"<w:hyperlink r:id="{rid}""#);
            } else {
                out.push_str("<w:hyperlink");
            }
            if let Some(tt) = &link.tooltip {
                let _ = write!(out, r#" w:tooltip="{}""#, xml_escape(tt));
            }
            out.push('>');
            active_link = Some(link.id);
        }

        // Word knows citations by the control around them.
        let is_citation = matches!(&run.content, InlineKind::Field { code, .. }
            if FieldCode::parse(code).name == "CITATION");
        if is_citation {
            out.push_str("<w:sdt><w:sdtPr><w:citation/></w:sdtPr><w:sdtContent>");
        }
        write_run(doc, ctx, run, out);
        if is_citation {
            out.push_str("</w:sdtContent></w:sdt>");
        }
        cursor += run.logical_len();
    }

    if active_link.is_some() {
        out.push_str("</w:hyperlink>");
    }
    write_at(doc, ctx, p.id, cursor, true, out);
    write_at(doc, ctx, p.id, cursor, false, out);
    emit_bookmark_markers(cursor, &mut bm_starts, &mut bm_ends, out);

    // Emit any remaining bookmarks anchored at or beyond cursor
    for mark in bm_starts.into_values().flatten() {
        write_mark_start(mark, out);
    }
    for mark in bm_ends.into_values().flatten() {
        write_mark_end(mark, out);
    }
    for (_, ids) in cm_starts {
        for cid in ids {
            let _ = write!(out, r#"<w:commentRangeStart w:id="{cid}"/>"#);
        }
    }
    for (_, ids) in cm_ends {
        for cid in ids {
            write_comment_end(cid, out);
        }
    }

    // Tier-2 Passthrough: re-emit preserved unknown XML children verbatim!
    if let Some(bag) = &p.passthrough {
        for raw in &bag.raw_children {
            out.push_str(raw);
        }
    }

    out.push_str("</w:p>\n");
}

/// Content of a cell, text box, header, footer or note.
pub(crate) fn write_blocks(doc: &Document, blocks: &[Block], ctx: &WriteCtx, out: &mut String) {
    let mut ends_with_paragraph = false;
    let around = Around::blocks(doc, blocks, ctx);
    for (n, blk) in blocks.iter().enumerate() {
        around.open(n, doc, ctx, out);
        match blk {
            Block::Paragraph(pid) => {
                if let Some(p) = doc.paragraphs.get(pid) {
                    write_paragraph(doc, p, None, ctx, out);
                    ends_with_paragraph = true;
                }
            }
            Block::Table(tid) => {
                if let Some(tbl) = doc.tables.get(tid) {
                    write_table(doc, tbl, ctx, out);
                    ends_with_paragraph = false;
                }
            }
        }
        around.close(n, out);
    }
    // Word rejects such content unless it ends with a paragraph.
    if !ends_with_paragraph {
        let lead = ctx.take_paragraph_lead().unwrap_or_default();
        let _ = write!(out, "<w:p>{lead}</w:p>");
    }
}

/// Splits text runs at the given offsets of the paragraph.
fn split_runs<'a>(runs: &'a [Run], boundaries: &BTreeSet<usize>) -> Vec<Cow<'a, Run>> {
    let mut out = Vec::with_capacity(runs.len());
    let mut start = 0_usize;
    for run in runs {
        let end = start + run.logical_len();
        let InlineKind::Text(text) = &run.content else {
            out.push(Cow::Borrowed(run));
            start = end;
            continue;
        };
        let cuts: Vec<usize> = boundaries
            .iter()
            .filter(|b| **b > start && **b < end)
            .map(|b| b - start)
            .filter(|at| text.is_char_boundary(*at))
            .collect();
        if cuts.is_empty() {
            out.push(Cow::Borrowed(run));
        } else {
            let mut from = 0;
            for to in cuts.into_iter().chain([text.len()]) {
                let mut piece = run.clone();
                piece.content = InlineKind::Text(text[from..to].to_string());
                out.push(Cow::Owned(piece));
                from = to;
            }
        }
        start = end;
    }
    out
}

/// The reference mark after the range is what makes Word show the comment.
fn write_comment_end(id: u32, out: &mut String) {
    let _ = write!(
        out,
        r#"<w:commentRangeEnd w:id="{id}"/><w:r><w:commentReference w:id="{id}"/></w:r>"#
    );
}

fn write_mark_start(mark: &BookmarkSpan, out: &mut String) {
    let id = mark.id;
    let _ = match mark.editors.as_deref() {
        None => write!(
            out,
            r#"<w:bookmarkStart w:id="{id}" w:name="{}"/>"#,
            xml_escape(&mark.name)
        ),
        Some(
            group @ (EVERYONE | "administrators" | "contributors" | "editors" | "owners"
            | "current"),
        ) => {
            write!(out, r#"<w:permStart w:id="{id}" w:edGrp="{group}"/>"#)
        }
        Some(person) => write!(
            out,
            r#"<w:permStart w:id="{id}" w:ed="{}"/>"#,
            xml_escape(person)
        ),
    };
}

fn write_mark_end(mark: &BookmarkSpan, out: &mut String) {
    let tag = if mark.editors.is_some() {
        "permEnd"
    } else {
        "bookmarkEnd"
    };
    let _ = write!(out, r#"<w:{tag} w:id="{}"/>"#, mark.id);
}

fn emit_bookmark_markers(
    offset: usize,
    starts: &mut BTreeMap<usize, Vec<&BookmarkSpan>>,
    ends: &mut BTreeMap<usize, Vec<&BookmarkSpan>>,
    out: &mut String,
) {
    // Something empty starts and ends here.
    let empty = |m: &BookmarkSpan| (m.start_para, m.start_offset) == (m.end_para, m.end_offset);
    let ending = ends.remove(&offset).unwrap_or_default();
    for mark in ending.iter().filter(|m| !empty(m)) {
        write_mark_end(mark, out);
    }
    for mark in starts.remove(&offset).unwrap_or_default() {
        write_mark_start(mark, out);
    }
    for mark in ending.iter().filter(|m| empty(m)) {
        write_mark_end(mark, out);
    }
}

fn write_table(doc: &Document, tbl: &Table, ctx: &WriteCtx, out: &mut String) {
    out.push_str("<w:tbl>");
    write_table_props(tbl, &doc.theme, out);
    out.push_str("<w:tblGrid>");
    for col in &tbl.grid_cols {
        let _ = write!(out, r#"<w:gridCol w:w="{}"/>"#, col.0);
    }
    out.push_str("</w:tblGrid>");
    let rows = Around::find(doc, ctx, |mark, control| {
        let fits = control.level == ControlLevel::Rows;
        fits.then(|| doc.rows_marked(tbl, mark)).flatten()
    });
    for (n, row) in tbl.rows.iter().enumerate() {
        rows.open(n, doc, ctx, out);
        out.push_str("<w:tr>");
        write_row_props(row, out);
        let mut col = 0_usize;
        for cell in &row.cells {
            let next = col + usize::from(cell.grid_span.max(1));
            let columns = tbl.grid_cols.get(col..next).unwrap_or(&[]);
            col = next;
            if cell.spacer {
                continue;
            }
            let around = Around::find(doc, ctx, |mark, control| {
                let edges = doc.edges(&cell.blocks);
                (control.level == ControlLevel::Cells
                    && edges == Some((mark.start_para, mark.end_para)))
                .then_some((0, 0))
            });
            around.open(0, doc, ctx, out);
            out.push_str("<w:tc>");
            write_cell_props(cell, columns, &doc.theme, out);
            write_blocks(doc, &cell.blocks, ctx, out);
            out.push_str("</w:tc>");
            around.close(0, out);
        }
        out.push_str("</w:tr>");
        rows.close(n, out);
    }
    out.push_str("</w:tbl>\n");
}

/// The element that says that the end of a paragraph or a row was added or deleted.
pub(crate) fn mark_xml(revision: &kata_model::RunRevision) -> String {
    let mut out = String::new();
    for r in outermost_first(revision) {
        let _ = write!(out, "<w:{} {}/>", change_tag(r), revision_attrs(&r.meta));
    }
    out
}

/// Insertions and deletions, the earliest first.
fn outermost_first(revision: &kata_model::RunRevision) -> Vec<&kata_model::RunRevision> {
    let mut all: Vec<_> = revision.layers().collect();
    all.retain(|r| r.kind != RevisionKind::FormatChange);
    all.reverse();
    all
}

/// The tags around text or objects that somebody inserted or deleted.
pub(crate) fn change_tags(revision: Option<&kata_model::RunRevision>) -> (String, String) {
    let (mut open, mut close) = (String::new(), String::new());
    for r in revision.map(outermost_first).unwrap_or_default() {
        let tag = change_tag(r);
        let _ = write!(open, "<w:{tag} {}>", revision_attrs(&r.meta));
        close.insert_str(0, &format!("</w:{tag}>"));
    }
    (open, close)
}
fn change_tag(revision: &kata_model::RunRevision) -> &'static str {
    if revision.kind == RevisionKind::Delete {
        "del"
    } else {
        "ins"
    }
}

fn revision_attrs(meta: &kata_model::RevisionMeta) -> String {
    let mut out = format!(
        r#"w:id="{}" w:author="{}""#,
        meta.id,
        xml_escape(&meta.author)
    );
    // An empty date would make the file invalid.
    if !meta.timestamp.is_empty() {
        let _ = write!(out, r#" w:date="{}""#, xml_escape(&meta.timestamp));
    }
    out
}

/// The code of a field with those inside of it, up to the start of the next run.
fn field_code(code: &str, tag: &str, open: &str) -> String {
    use kata_model::field::{Piece, pieces};
    let mut out = String::new();
    for (n, piece) in pieces(code.trim()).into_iter().enumerate() {
        let _ = match piece {
            Piece::Text(text) => write!(
                out,
                r#"<{tag} xml:space="preserve">{}{} </{tag}></w:r>{open}"#,
                if n == 0 { " " } else { "" },
                xml_escape(text)
            ),
            Piece::Start => write!(out, r#"<w:fldChar w:fldCharType="begin"/></w:r>{open}"#),
            Piece::End => write!(out, r#"<w:fldChar w:fldCharType="end"/></w:r>{open}"#),
        };
    }
    out
}

/// What a field shows, which can have several lines.
fn field_result(text: &str, tag: &str) -> String {
    let mut out = String::new();
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            out.push_str("<w:br/>");
        }
        for (n, part) in line.split('\t').enumerate() {
            if n > 0 {
                out.push_str("<w:tab/>");
            }
            if !part.is_empty() || text.is_empty() {
                let _ = write!(
                    out,
                    r#"<{tag} xml:space="preserve">{}</{tag}>"#,
                    xml_escape(part)
                );
            }
        }
    }
    out
}

/// Writes a word with its reading or an enclosed character, inside a run that `open` began.
fn write_combined(code: &str, run: &Run, open: &str, deleted: bool, out: &mut String) -> bool {
    use kata_model::combined::{Combined, ReadingAlign};
    let Some(combined) = Combined::parse(code) else {
        return false;
    };
    let size = run.props.size.unwrap_or(HalfPt::DEFAULT_BODY);
    // The inner runs look like the outer one, but have a size of their own.
    let sized = |size: u16, raise: i32| {
        let props = open.strip_prefix("<w:r>").unwrap_or("");
        let inner = props
            .strip_prefix("<w:rPr>")
            .and_then(|p| p.strip_suffix("</w:rPr>"));
        let mut inner = inner.unwrap_or("").to_string();
        for tag in ["<w:sz ", "<w:szCs ", "<w:position "] {
            if let Some(at) = inner.find(tag) {
                let end = inner[at..].find("/>").map_or(at, |e| at + e + 2);
                inner.replace_range(at..end, "");
            }
        }
        let raise = if raise == 0 {
            String::new()
        } else {
            format!(r#"<w:position w:val="{raise}"/>"#)
        };
        // These come before the other settings that follow the size.
        let after = [
            "<w:highlight",
            "<w:u ",
            "<w:effect",
            "<w:bdr",
            "<w:shd",
            "<w:fitText",
            "<w:vertAlign",
            "<w:rtl",
            "<w:cs/",
            "<w:em ",
            "<w:lang",
            "<w:eastAsianLayout",
            "<w:specVanish",
            "<w:oMath",
            "<w14:",
        ];
        let at = after.iter().filter_map(|t| inner.find(t)).min();
        let sizes = format!(r#"{raise}<w:sz w:val="{size}"/><w:szCs w:val="{size}"/>"#);
        inner.insert_str(at.unwrap_or(inner.len()), &sizes);
        format!("<w:r><w:rPr>{inner}</w:rPr>")
    };
    match combined {
        Combined::Reading(r) => {
            let align = ReadingAlign::ALL.iter().find(|a| a.0 == r.align);
            let _ = write!(
                out,
                concat!(
                    r#"<w:ruby><w:rubyPr><w:rubyAlign w:val="{}"/><w:hps w:val="{}"/>"#,
                    r#"<w:hpsRaise w:val="{}"/><w:hpsBaseText w:val="{}"/><w:lid w:val="{}"/>"#,
                    r#"</w:rubyPr><w:rt>{}<w:t xml:space="preserve">{}</w:t></w:r></w:rt>"#,
                    r#"<w:rubyBase>{}<w:t xml:space="preserve">{}</w:t></w:r></w:rubyBase>"#,
                    r#"</w:ruby>"#
                ),
                align.map_or("distributeSpace", |a| a.1),
                r.size,
                r.raise,
                size.0,
                xml_escape(run.props.lang.as_deref().unwrap_or("ja-JP")),
                sized(r.size, 0),
                xml_escape(&r.text),
                sized(size.0, 0),
                xml_escape(&r.base)
            );
        }
        // Word puts the shape in the size of the text and the character smaller inside it.
        Combined::Enclosed { .. } => {
            let code = combined.code();
            let (before, after) = code.split_once(',').unwrap_or((&code, ")"));
            let tag = if deleted {
                "w:delInstrText"
            } else {
                "w:instrText"
            };
            let inside = after.strip_suffix(')').unwrap_or(after);
            let small = (size.0 * 62 / 100).max(2);
            let _ = write!(
                out,
                concat!(
                    r#"<w:fldChar w:fldCharType="begin"/></w:r>"#,
                    r#"{open}<{tag} xml:space="preserve"> {before},</{tag}></w:r>"#,
                    r#"{inner}<{tag} xml:space="preserve">{inside}</{tag}></w:r>"#,
                    r#"{open}<{tag} xml:space="preserve">) </{tag}></w:r>"#,
                    r#"{open}<w:fldChar w:fldCharType="end"/>"#
                ),
                open = open,
                tag = tag,
                before = xml_escape(before),
                inner = sized(small, i32::from(size.0) * 15 / 100),
                inside = xml_escape(inside),
            );
        }
    }
    true
}

fn write_run(doc: &Document, ctx: &WriteCtx, run: &Run, out: &mut String) {
    let theme = &doc.theme;
    let is_del = run.is_marked(RevisionKind::Delete);
    let (before, after) = change_tags(run.revision.as_ref());
    out.push_str(&before);
    if let InlineKind::Math {
        expr,
        display,
        align,
    } = &run.content
    {
        write_omml(expr, *display, *align, &run.props, theme, out);
        out.push_str(&after);
        return;
    }
    let mut open = String::from("<w:r>");
    let old_format = run
        .revision
        .as_ref()
        .and_then(|r| r.layers().find(|r| r.kind == RevisionKind::FormatChange));
    if !run.props.is_empty() || old_format.is_some() {
        open.push_str("<w:rPr>");
        write_rpr_inner(&run.props, theme, &mut open);
        if let Some(rev) = old_format {
            let _ = write!(open, "<w:rPrChange {}><w:rPr>", revision_attrs(&rev.meta));
            if let Some(before) = &rev.prev_props {
                write_rpr_inner(before, theme, &mut open);
            }
            open.push_str("</w:rPr></w:rPrChange>");
        }
        open.push_str("</w:rPr>");
    }
    out.push_str(&open);
    match &run.content {
        InlineKind::Text(text) => {
            let tag = if is_del { "w:delText" } else { "w:t" };
            let needs_preserve = text.starts_with(' ')
                || text.ends_with(' ')
                || text.contains("  ")
                || text.contains('\t');
            if needs_preserve {
                let _ = write!(
                    out,
                    r#"<{tag} xml:space="preserve">{}</{tag}>"#,
                    xml_escape(text)
                );
            } else {
                let _ = write!(out, "<{tag}>{}</{tag}>", xml_escape(text));
            }
        }
        InlineKind::Tab => out.push_str("<w:tab/>"),
        InlineKind::SoftBreak => out.push_str("<w:br/>"),
        InlineKind::PageBreak => out.push_str(r#"<w:br w:type="page"/>"#),
        InlineKind::ColumnBreak => out.push_str(r#"<w:br w:type="column"/>"#),
        InlineKind::Field {
            code,
            cached_result,
            ..
        } if write_combined(code, run, &open, is_del, out) => {
            let _ = cached_result;
        }
        InlineKind::Field { code, .. } if is_mark(code) => {
            let tag = if is_del {
                "w:delInstrText"
            } else {
                "w:instrText"
            };
            let _ = write!(
                out,
                concat!(
                    r#"<w:fldChar w:fldCharType="begin"/></w:r>{0}"#,
                    r#"{1}<w:fldChar w:fldCharType="end"/>"#
                ),
                open,
                field_code(code, tag, &open),
            );
        }
        InlineKind::Field {
            code,
            cached_result,
            flags,
        } => {
            let (code_tag, text_tag) = if is_del {
                ("w:delInstrText", "w:delText")
            } else {
                ("w:instrText", "w:t")
            };
            let _ = write!(
                out,
                concat!(
                    r#"<w:fldChar w:fldCharType="begin"{3}/></w:r>{0}"#,
                    r#"{1}<w:fldChar w:fldCharType="separate"/></w:r>{0}"#,
                    r#"{2}</w:r>{0}<w:fldChar w:fldCharType="end"/>"#
                ),
                open,
                field_code(code, code_tag, &open),
                field_result(cached_result, text_tag),
                if flags.locked {
                    r#" w:fldLock="1""#
                } else {
                    ""
                },
            );
        }
        InlineKind::FootnoteRef(id) => {
            let mark = doc.footnotes.get(id).and_then(|n| n.mark.as_deref());
            write_note_reference("footnote", *id, mark, out);
        }
        InlineKind::EndnoteRef(id) => {
            let mark = doc.endnotes.get(id).and_then(|n| n.mark.as_deref());
            write_note_reference("endnote", *id, mark, out);
        }
        InlineKind::InlineImage {
            media_id,
            width,
            height,
            crop,
            alt,
            transform,
            format,
        } => {
            let picture = Picture {
                media_id,
                crop: *crop,
                alt,
                transform: *transform,
                format,
            };
            write_inline_picture(ctx, doc, picture, *width, *height, out);
        }
        InlineKind::Math { .. } => {}
    }
    out.push_str("</w:r>");
    out.push_str(&after);
}

pub(crate) fn write_ppr_inner(ppr: &ParagraphProps, theme: &Theme, out: &mut String) {
    let kept = |names: &[&str], out: &mut String| {
        for name in names {
            write_kept(&ppr.extras, name, out);
        }
    };
    if let Some(style) = &ppr.style_id {
        let _ = write!(out, r#"<w:pStyle w:val="{}"/>"#, xml_escape(style));
    }
    if let Some(kb) = ppr.keep_next {
        write_bool_tag("w:keepNext", kb, out);
    }
    if let Some(kl) = ppr.keep_lines {
        write_bool_tag("w:keepLines", kl, out);
    }
    if let Some(pbb) = ppr.page_break_before {
        write_bool_tag("w:pageBreakBefore", pbb, out);
    }
    if let Some(cap) = ppr.drop_cap {
        let kind = if cap.in_margin { "margin" } else { "drop" };
        let side = if cap.in_margin { "page" } else { "text" };
        let _ = write!(
            out,
            r#"<w:framePr w:dropCap="{kind}" w:lines="{}" w:hSpace="{}" w:wrap="around" w:vAnchor="text" w:hAnchor="{side}"/>"#,
            cap.lines, cap.distance.0
        );
    }
    kept(&["framePr"], out);
    if let Some(wc) = ppr.widow_control {
        write_bool_tag("w:widowControl", wc, out);
    }
    if let Some(lr) = ppr.list_ref {
        let _ = write!(
            out,
            r#"<w:numPr><w:ilvl w:val="{}"/><w:numId w:val="{}"/></w:numPr>"#,
            lr.ilvl, lr.num_id
        );
    }
    if let Some(off) = ppr.no_line_numbers {
        write_bool_tag("w:suppressLineNumbers", off, out);
    }
    if let Some(borders) = &ppr.borders {
        write_paragraph_borders(borders, theme, out);
    }
    if let Some(color) = &ppr.shading {
        write_shading(color, theme, out);
    }
    if !ppr.tabs.is_empty() {
        out.push_str("<w:tabs>");
        for tab in &ppr.tabs {
            let val = match tab.alignment {
                TabAlignment::Left => "left",
                TabAlignment::Center => "center",
                TabAlignment::Right => "right",
                TabAlignment::Decimal => "decimal",
                TabAlignment::Bar => "bar",
                TabAlignment::Clear => "clear",
            };
            let _ = write!(out, r#"<w:tab w:val="{val}" w:pos="{}""#, tab.position.0);
            if tab.leader != TabLeader::None {
                let l = match tab.leader {
                    TabLeader::Dot => "dot",
                    TabLeader::Hyphen => "hyphen",
                    TabLeader::Underscore => "underscore",
                    TabLeader::MiddleDot => "middleDot",
                    TabLeader::None => "none",
                };
                let _ = write!(out, r#" w:leader="{l}""#);
            }
            out.push_str("/>");
        }
        out.push_str("</w:tabs>");
    }
    if let Some(off) = ppr.no_hyphenation {
        write_bool_tag("w:suppressAutoHyphens", off, out);
    }
    let asian = [
        "kinsoku",
        "wordWrap",
        "overflowPunct",
        "topLinePunct",
        "autoSpaceDE",
    ];
    kept(&asian, out);
    kept(&["autoSpaceDN"], out);
    if let Some(bidi) = ppr.bidi {
        write_bool_tag("w:bidi", bidi, out);
    }
    kept(&["adjustRightInd", "snapToGrid"], out);
    if ppr.space_before.is_some() || ppr.space_after.is_some() || ppr.line_spacing.is_some() {
        out.push_str("<w:spacing");
        if let Some(b) = ppr.space_before {
            let _ = write!(out, r#" w:before="{}""#, b.0);
        }
        if let Some(a) = ppr.space_after {
            let _ = write!(out, r#" w:after="{}""#, a.0);
        }
        if let Some(ls) = ppr.line_spacing {
            match ls {
                LineSpacing::Auto(l) => {
                    let _ = write!(out, r#" w:line="{}" w:lineRule="auto""#, l.0);
                }
                LineSpacing::AtLeast(t) => {
                    let _ = write!(out, r#" w:line="{}" w:lineRule="atLeast""#, t.0);
                }
                LineSpacing::Exact(t) => {
                    let _ = write!(out, r#" w:line="{}" w:lineRule="exact""#, t.0);
                }
            }
        }
        out.push_str("/>");
    }
    if ppr.indent_left.is_some() || ppr.indent_right.is_some() || ppr.first_line_indent.is_some() {
        out.push_str("<w:ind");
        if let Some(l) = ppr.indent_left {
            let _ = write!(out, r#" w:left="{}""#, l.0);
        }
        if let Some(r) = ppr.indent_right {
            let _ = write!(out, r#" w:right="{}""#, r.0);
        }
        if let Some(fl) = ppr.first_line_indent {
            if fl.0 >= 0 {
                let _ = write!(out, r#" w:firstLine="{}""#, fl.0);
            } else {
                let _ = write!(out, r#" w:hanging="{}""#, -fl.0);
            }
        }
        out.push_str("/>");
    }
    if let Some(cs) = ppr.contextual_spacing {
        write_bool_tag("w:contextualSpacing", cs, out);
    }
    kept(&["mirrorIndents", "suppressOverlap"], out);
    if let Some(al) = ppr.alignment {
        let v = match al {
            Alignment::Left => "left",
            Alignment::Center => "center",
            Alignment::Right => "right",
            Alignment::Justify => "both",
            Alignment::Distributed => "distribute",
        };
        let _ = write!(out, r#"<w:jc w:val="{v}"/>"#);
    }
    kept(&["textDirection", "textAlignment", "textboxTightWrap"], out);
    if let Some(lvl) = ppr.outline_level {
        let _ = write!(out, r#"<w:outlineLvl w:val="{lvl}"/>"#);
    }
}

pub(crate) fn write_rpr_inner(rpr: &RunProps, theme: &Theme, out: &mut String) {
    if let Some(cs) = &rpr.char_style {
        let _ = write!(out, r#"<w:rStyle w:val="{}"/>"#, xml_escape(cs));
    }
    let kept = |names: &[&str], out: &mut String| {
        for name in names {
            write_kept(&rpr.extras, name, out);
        }
    };
    let mut fonts = String::new();
    for (font, faces, themes, script) in [
        (
            &rpr.font,
            ["ascii", "hAnsi"].as_slice(),
            ["asciiTheme", "hAnsiTheme"].as_slice(),
            "HAnsi",
        ),
        (
            &rpr.asian_font,
            &["eastAsia"],
            &["eastAsiaTheme"],
            "EastAsia",
        ),
        (&rpr.complex_font, &["cs"], &["cstheme"], "Bidi"),
    ] {
        match font {
            None => {}
            // The same as the other text.
            Some(FontRef::Direct(name)) if name.is_empty() => {}
            Some(FontRef::Direct(name)) => {
                for face in faces {
                    let _ = write!(fonts, r#" w:{face}="{}""#, xml_escape(name));
                }
            }
            Some(FontRef::Theme(slot)) => {
                let kind = match slot {
                    ThemeFontSlot::MajorAscii => "major",
                    ThemeFontSlot::MinorAscii => "minor",
                };
                for theme in themes {
                    let _ = write!(fonts, r#" w:{theme}="{kind}{script}""#);
                }
            }
        }
    }
    if !fonts.is_empty() {
        let _ = write!(out, "<w:rFonts{fonts}/>");
    }
    write_toggle_tag("w:b", rpr.bold, out);
    write_toggle_tag("w:i", rpr.italic, out);
    write_toggle_tag("w:caps", rpr.all_caps, out);
    write_toggle_tag("w:smallCaps", rpr.small_caps, out);
    write_toggle_tag("w:strike", rpr.strike, out);
    write_toggle_tag("w:dstrike", rpr.double_strike, out);
    write_toggle_tag("w:outline", rpr.outline, out);
    write_toggle_tag("w:shadow", rpr.shadow, out);
    write_toggle_tag("w:emboss", rpr.emboss, out);
    write_toggle_tag("w:imprint", rpr.engrave, out);
    kept(&["noProof"], out);
    kept(&["snapToGrid"], out);
    write_toggle_tag("w:vanish", rpr.vanish, out);
    kept(&["webHidden"], out);
    if let Some(c) = &rpr.color {
        match c {
            ColorValue::Auto => out.push_str(r#"<w:color w:val="auto"/>"#),
            ColorValue::Rgb(rgb) => {
                let _ = write!(out, r#"<w:color w:val="{}"/>"#, rgb.to_hex_rgb());
            }
            ColorValue::Theme { slot, tint, shade } => {
                let name = theme_color_slot_name(*slot);
                let hex = c.resolve(theme, Color::BLACK).to_hex_rgb();
                let _ = write!(out, r#"<w:color w:val="{hex}" w:themeColor="{name}""#);
                if let Some(t) = tint {
                    let _ = write!(out, r#" w:themeTint="{t:02X}""#);
                }
                if let Some(sh) = shade {
                    let _ = write!(out, r#" w:themeShade="{sh:02X}""#);
                }
                out.push_str("/>");
            }
        }
    }
    if let Some(spacing) = rpr.spacing {
        let _ = write!(out, r#"<w:spacing w:val="{}"/>"#, spacing.0);
    }
    if let Some(scale) = rpr.scale {
        let _ = write!(out, r#"<w:w w:val="{scale}"/>"#);
    }
    kept(&["kern"], out);
    if let Some(raise) = rpr.raise {
        let _ = write!(out, r#"<w:position w:val="{}"/>"#, raise.0 / 10);
    }
    if let Some(sz) = rpr.size {
        let _ = write!(out, r#"<w:sz w:val="{}"/><w:szCs w:val="{}"/>"#, sz.0, sz.0);
    }
    if let Some(hl) = rpr.highlight {
        let name = if hl.a == 0 {
            "none"
        } else {
            color_to_highlight_name(hl)
        };
        let _ = write!(out, r#"<w:highlight w:val="{name}"/>"#);
    }
    if let Some(u) = rpr.underline {
        let v = u.word_name();
        let _ = write!(out, r#"<w:u w:val="{v}""#);
        if let Some(color) = &rpr.underline_color {
            let hex = color.resolve(theme, Color::BLACK).to_hex_rgb();
            let _ = write!(out, r#" w:color="{hex}""#);
        }
        out.push_str("/>");
    }
    kept(&["effect"], out);
    if let Some(border) = &rpr.border {
        crate::tables::write_border("bdr", border, theme, out);
    }
    if let Some(shading) = &rpr.shading {
        crate::tables::write_shading(shading, theme, out);
    }
    kept(&["fitText"], out);
    if let Some(va) = rpr.vertical_align {
        let v = match va {
            VerticalAlign::Baseline => "baseline",
            VerticalAlign::Superscript => "superscript",
            VerticalAlign::Subscript => "subscript",
        };
        let _ = write!(out, r#"<w:vertAlign w:val="{v}"/>"#);
    }
    kept(&["rtl"], out);
    kept(&["cs"], out);
    if let Some(mark) = rpr.emphasis {
        let name = EmphasisMark::ALL.iter().find(|(m, ..)| *m == mark);
        let _ = write!(out, r#"<w:em w:val="{}"/>"#, name.map_or("none", |n| n.1));
    }
    if let Some(lang) = &rpr.lang {
        let _ = write!(out, r#"<w:lang w:val="{}"/>"#, xml_escape(lang));
    }
    for name in ["eastAsianLayout", "specVanish", "oMath"] {
        kept(&[name], out);
    }
    if let Some(effects) = rpr.effects.as_ref().filter(|e| !e.is_none()) {
        write_text_effects(effects, theme, out);
    }
    kept(&["ligatures", "numForm", "numSpacing"], out);
    if let Some(sets) = rpr.extras.get(STYLISTIC_SETS) {
        out.push_str("<w14:stylisticSets>");
        for set in setting_value(sets).unwrap_or("").split_whitespace() {
            let _ = write!(out, r#"<w14:styleSet w14:id="{}"/>"#, xml_escape(set));
        }
        out.push_str("</w14:stylisticSets>");
    }
    kept(&["cntxtAlts"], out);
}

/// Whether a field only marks something, such as an entry for the index.
fn is_mark(code: &str) -> bool {
    kata_model::field::MARKS.contains(&FieldCode::parse(code).name.as_str())
}

fn write_note_reference(tag: &str, id: u32, mark: Option<&str>, out: &mut String) {
    let _ = match mark {
        Some(mark) => write!(
            out,
            r#"<w:{tag}Reference w:customMarkFollows="1" w:id="{id}"/><w:t>{}</w:t>"#,
            xml_escape(mark)
        ),
        None => write!(out, r#"<w:{tag}Reference w:id="{id}"/>"#),
    };
}

fn write_note_numbering(n: NoteNumbering, usual: NoteNumbering, out: &mut String) {
    if n.place != usual.place {
        let is_footnote = usual.format == NumFmt::Decimal;
        let place = if is_footnote {
            "beneathText"
        } else {
            "sectEnd"
        };
        let _ = write!(out, r#"<w:pos w:val="{place}"/>"#);
    }
    if n.format != usual.format {
        let _ = write!(out, r#"<w:numFmt w:val="{}"/>"#, n.format.word_name());
    }
    if n.start != usual.start {
        let _ = write!(out, r#"<w:numStart w:val="{}"/>"#, n.start);
    }
    let restart = match n.restart {
        NoteRestart::Continuous => return,
        NoteRestart::Section => "eachSect",
        NoteRestart::Page => "eachPage",
    };
    let _ = write!(out, r#"<w:numRestart w:val="{restart}"/>"#);
}

fn write_sect_pr(sp: &SectionProps, refs: &str, doc: &Document, out: &mut String) {
    let theme = &doc.theme;
    // Other programs look for the numbering of notes in the sections only.
    let whole =
        |all: NoteNumbering, endnotes| Some(all).filter(|n| *n != NoteNumbering::usual(endnotes));
    out.push_str("<w:sectPr>");
    out.push_str(refs);
    let bt = match sp.break_type {
        SectionBreakType::NextPage => "nextPage",
        SectionBreakType::Continuous => "continuous",
        SectionBreakType::EvenPage => "evenPage",
        SectionBreakType::OddPage => "oddPage",
    };
    for (tag, own, endnotes) in [
        (
            "footnotePr",
            sp.footnotes.or(whole(doc.settings.footnotes, false)),
            false,
        ),
        (
            "endnotePr",
            sp.endnotes.or(whole(doc.settings.endnotes, true)),
            true,
        ),
    ] {
        if let Some(own) = own {
            let _ = write!(out, "<w:{tag}>");
            write_note_numbering(own, NoteNumbering::usual(endnotes), out);
            let _ = write!(out, "</w:{tag}>");
        }
    }
    let _ = write!(out, r#"<w:type w:val="{bt}"/>"#);
    if sp.orientation == Orientation::Landscape {
        let _ = write!(
            out,
            r#"<w:pgSz w:w="{}" w:h="{}" w:orient="landscape"/>"#,
            sp.page_width.0, sp.page_height.0
        );
    } else {
        let _ = write!(
            out,
            r#"<w:pgSz w:w="{}" w:h="{}"/>"#,
            sp.page_width.0, sp.page_height.0
        );
    }
    let _ = write!(
        out,
        r#"<w:pgMar w:top="{}" w:right="{}" w:bottom="{}" w:left="{}" w:header="{}" w:footer="{}" w:gutter="{}"/>"#,
        sp.margin_top.0,
        sp.margin_right.0,
        sp.margin_bottom.0,
        sp.margin_left.0,
        sp.header_distance.0,
        sp.footer_distance.0,
        sp.gutter.0
    );
    write_page_borders(sp, theme, out);
    if let Some(numbers) = sp.line_numbers {
        let restart = match numbers.restart {
            LineNumberRestart::Page => "newPage",
            LineNumberRestart::Section => "newSection",
            LineNumberRestart::Continuous => "continuous",
        };
        let _ = write!(
            out,
            r#"<w:lnNumType w:countBy="{}" w:restart="{restart}"/>"#,
            numbers.every
        );
    }
    if sp.page_number_start.is_some() || sp.page_number_format != NumFmt::Decimal {
        out.push_str("<w:pgNumType");
        if sp.page_number_format != NumFmt::Decimal {
            let _ = write!(out, r#" w:fmt="{}""#, sp.page_number_format.word_name());
        }
        if let Some(start) = sp.page_number_start {
            let _ = write!(out, r#" w:start="{start}""#);
        }
        out.push_str("/>");
    }
    if sp.columns > 1 || sp.column_separator {
        let _ = write!(
            out,
            r#"<w:cols w:num="{}"{} w:space="{}"/>"#,
            sp.columns,
            if sp.column_separator {
                r#" w:sep="1""#
            } else {
                ""
            },
            sp.column_spacing.0
        );
    }
    let align = match sp.vertical_align {
        PageVerticalAlign::Top => "",
        PageVerticalAlign::Center => "center",
        PageVerticalAlign::Justified => "both",
        PageVerticalAlign::Bottom => "bottom",
    };
    if !align.is_empty() {
        let _ = write!(out, r#"<w:vAlign w:val="{align}"/>"#);
    }
    if sp.different_first_page {
        out.push_str("<w:titlePg/>");
    }
    match sp.text_direction {
        PageTextDirection::Horizontal => {}
        PageTextDirection::Vertical => out.push_str(r#"<w:textDirection w:val="tbRl"/>"#),
        PageTextDirection::Upwards => out.push_str(r#"<w:textDirection w:val="btLr"/>"#),
        PageTextDirection::Turned => out.push_str(r#"<w:textDirection w:val="tbRlV"/>"#),
        PageTextDirection::AsianTurned => out.push_str(r#"<w:textDirection w:val="lrTbV"/>"#),
    }
    if sp.right_to_left {
        out.push_str("<w:bidi/>");
    }
    if let Some(grid) = sp.grid {
        let kind = if grid.characters {
            "linesAndChars"
        } else {
            "lines"
        };
        let _ = write!(
            out,
            r#"<w:docGrid w:type="{kind}" w:linePitch="{}" w:charSpace="{}"/>"#,
            grid.line_pitch.0, grid.char_space
        );
    }
    out.push_str("</w:sectPr>\n");
}

pub(crate) fn serialize_styles_xml(doc: &Document) -> String {
    let mut s = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="{W_NS}" xmlns:r="{R_NS}"{DRAWING_NAMESPACES}>
<w:docDefaults>
  <w:rPrDefault><w:rPr>"#
    );
    write_rpr_inner(&doc.styles.doc_default_rpr, &doc.theme, &mut s);
    s.push_str("</w:rPr></w:rPrDefault>\n  <w:pPrDefault><w:pPr>");
    write_ppr_inner(&doc.styles.doc_default_ppr, &doc.theme, &mut s);
    s.push_str("</w:pPr></w:pPrDefault>\n</w:docDefaults>\n");

    for style in doc.styles.styles.values() {
        if doc.table_styles.contains_key(&style.id) {
            continue;
        }
        let kind = match style.kind {
            StyleKind::Paragraph => "paragraph",
            StyleKind::Character => "character",
            StyleKind::Table => "table",
        };
        let def_attr = if style.is_default {
            r#" w:default="1""#
        } else {
            ""
        };
        let _ = write!(
            s,
            r#"<w:style w:type="{kind}"{def_attr} w:styleId="{}">"#,
            xml_escape(&style.id)
        );
        let _ = write!(s, r#"<w:name w:val="{}"/>"#, xml_escape(&style.name));
        if let Some(bo) = &style.based_on {
            let _ = write!(s, r#"<w:basedOn w:val="{}"/>"#, xml_escape(bo));
        }
        if let Some(nx) = &style.next {
            let _ = write!(s, r#"<w:next w:val="{}"/>"#, xml_escape(nx));
        }
        if let Some(lk) = &style.linked_style {
            let _ = write!(s, r#"<w:link w:val="{}"/>"#, xml_escape(lk));
        }
        if style.automatic {
            s.push_str("<w:autoRedefine/>");
        }
        if let Some(priority) = style.priority {
            let _ = write!(s, r#"<w:uiPriority w:val="{priority}"/>"#);
        }
        for (on, tag) in [
            (style.hidden, "<w:semiHidden/>"),
            (style.show_when_used, "<w:unhideWhenUsed/>"),
            (style.quick, "<w:qFormat/>"),
            (style.locked, "<w:locked/>"),
        ] {
            if on {
                s.push_str(tag);
            }
        }
        if style.ppr != ParagraphProps::default() {
            s.push_str("<w:pPr>");
            write_ppr_inner(&style.ppr, &doc.theme, &mut s);
            s.push_str("</w:pPr>");
        }
        if !style.rpr.is_empty() {
            s.push_str("<w:rPr>");
            write_rpr_inner(&style.rpr, &doc.theme, &mut s);
            s.push_str("</w:rPr>");
        }
        s.push_str("</w:style>\n");
    }

    write_table_styles(doc, &mut s);
    s.push_str("</w:styles>\n");
    s
}

fn write_protection(p: &Protection, out: &mut String) {
    let edit = match p.editing {
        Editing::Anything => "",
        Editing::Nothing => r#" w:edit="readOnly""#,
        Editing::Comments => r#" w:edit="comments""#,
        Editing::TrackedChanges => r#" w:edit="trackedChanges""#,
        Editing::Forms => r#" w:edit="forms""#,
    };
    let _ = write!(out, "  <w:documentProtection{edit}");
    if p.styles_only {
        out.push_str(r#" w:formatting="1""#);
    }
    let _ = write!(out, r#" w:enforcement="{}""#, u8::from(p.enforced));
    if let Some(password) = &p.password {
        let sid = match password.algorithm.as_str() {
            "SHA-256" => 12,
            "SHA-384" => 13,
            "SHA-512" => 14,
            _ => 4,
        };
        let _ = write!(
            out,
            concat!(
                r#" w:cryptProviderType="rsaAES" w:cryptAlgorithmClass="hash" "#,
                r#"w:cryptAlgorithmType="typeAny" w:cryptAlgorithmSid="{}" "#,
                r#"w:cryptSpinCount="{}" w:hash="{}" w:salt="{}""#
            ),
            sid,
            password.spins,
            xml_escape(&password.hash),
            xml_escape(&password.salt)
        );
    }
    out.push_str("/>\n");
}

fn serialize_settings_xml(doc: &Document) -> String {
    let mut s = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="{W_NS}" xmlns:r="{R_NS}">
{}  <w:zoom w:percent="{}"/>
"#,
        if doc.settings.read_only_recommended {
            "  <w:writeProtection w:recommended=\"1\"/>\n"
        } else {
            ""
        },
        doc.settings.zoom_percent
    );
    if doc.settings.page_color.is_some() {
        s.push_str("  <w:displayBackgroundShape/>\n");
    }
    if let Some(merge) = &doc.settings.merge {
        crate::merge_xml::write(merge, &mut s);
    }
    if doc.track_changes {
        s.push_str("  <w:trackRevisions/>\n");
    }
    if let Some(protection) = &doc.settings.protection {
        write_protection(protection, &mut s);
    }
    let _ = writeln!(
        s,
        r#"  <w:defaultTabStop w:val="{}"/>"#,
        doc.settings.default_tab_stop.0
    );
    let hyphens = doc.settings.hyphenation;
    if hyphens != kata_model::Hyphenation::default() {
        if hyphens.automatic {
            s.push_str("  <w:autoHyphenation/>\n");
        }
        if hyphens.limit > 0 {
            let limit = hyphens.limit;
            let _ = writeln!(s, r#"  <w:consecutiveHyphenLimit w:val="{limit}"/>"#);
        }
        let _ = writeln!(s, r#"  <w:hyphenationZone w:val="{}"/>"#, hyphens.zone.0);
        if !hyphens.capitals {
            s.push_str("  <w:doNotHyphenateCaps/>\n");
        }
    }
    if doc.sections.iter().any(|sec| sec.props.different_odd_even) {
        s.push_str("  <w:evenAndOddHeaders/>\n");
    }
    for (tag, notes) in [("footnote", &doc.footnotes), ("endnote", &doc.endnotes)] {
        let numbering = match tag {
            "footnote" => doc.settings.footnotes,
            _ => doc.settings.endnotes,
        };
        let usual = NoteNumbering::usual(tag == "endnote");
        if !notes.is_empty() || numbering != usual {
            let _ = write!(s, "  <w:{tag}Pr>");
            write_note_numbering(numbering, usual, &mut s);
            for id in separator_ids(notes) {
                let _ = write!(s, r#"<w:{tag} w:id="{id}"/>"#);
            }
            let _ = writeln!(s, "</w:{tag}Pr>");
        }
    }
    s.push_str("  <w:compat>\n");
    if doc.settings.compat.do_not_expand_shift_return {
        s.push_str("    <w:doNotExpandShiftReturn/>\n");
    }
    // Without a mode Word opens the file in compatibility mode with features turned off.
    let is_compat = |xml: &&String| xml.starts_with("<w:compatSetting ");
    let extras = &doc.passthrough.settings_extra_xml;
    if !extras
        .iter()
        .any(|x| is_compat(&x) && x.contains("compatibilityMode"))
    {
        s.push_str(concat!(
            r#"    <w:compatSetting w:name="compatibilityMode" "#,
            r#"w:uri="http://schemas.microsoft.com/office/word" w:val="15"/>"#,
            "\n"
        ));
    }
    for extra in extras.iter().filter(is_compat) {
        let _ = writeln!(s, "    {extra}");
    }
    s.push_str("  </w:compat>\n");
    if let Some(merge) = &doc.settings.merge {
        crate::merge_xml::write_left_out(merge, &mut s);
    }
    for extra in extras.iter().filter(|x| !is_compat(x)) {
        let _ = writeln!(s, "  {extra}");
    }
    s.push_str("</w:settings>\n");
    s
}

pub(crate) fn serialize_theme_xml(theme: &Theme) -> String {
    let c = &theme.colors;
    let f = &theme.fonts;
    let flat = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#;
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="{A_NS}" name="{}">
  <a:themeElements>
    <a:clrScheme name="{}">
      <a:dk1><a:srgbClr val="{}"/></a:dk1>
      <a:lt1><a:srgbClr val="{}"/></a:lt1>
      <a:dk2><a:srgbClr val="{}"/></a:dk2>
      <a:lt2><a:srgbClr val="{}"/></a:lt2>
      <a:accent1><a:srgbClr val="{}"/></a:accent1>
      <a:accent2><a:srgbClr val="{}"/></a:accent2>
      <a:accent3><a:srgbClr val="{}"/></a:accent3>
      <a:accent4><a:srgbClr val="{}"/></a:accent4>
      <a:accent5><a:srgbClr val="{}"/></a:accent5>
      <a:accent6><a:srgbClr val="{}"/></a:accent6>
      <a:hlink><a:srgbClr val="{}"/></a:hlink>
      <a:folHlink><a:srgbClr val="{}"/></a:folHlink>
    </a:clrScheme>
    <a:fontScheme name="Office">
      <a:majorFont><a:latin typeface="{}"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont>
      <a:minorFont><a:latin typeface="{}"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont>
    </a:fontScheme>
    <a:fmtScheme name="Office">
      <a:fillStyleLst>{flat}{flat}{flat}</a:fillStyleLst>
      <a:lnStyleLst><a:ln w="6350">{flat}</a:ln><a:ln w="12700">{flat}</a:ln><a:ln w="19050">{flat}</a:ln></a:lnStyleLst>
      <a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst>
      <a:bgFillStyleLst>{flat}{flat}{flat}</a:bgFillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>
"#,
        xml_escape(&theme.name),
        xml_escape(&theme.name),
        c.dark1.to_hex_rgb(),
        c.light1.to_hex_rgb(),
        c.dark2.to_hex_rgb(),
        c.light2.to_hex_rgb(),
        c.accent1.to_hex_rgb(),
        c.accent2.to_hex_rgb(),
        c.accent3.to_hex_rgb(),
        c.accent4.to_hex_rgb(),
        c.accent5.to_hex_rgb(),
        c.accent6.to_hex_rgb(),
        c.hyperlink.to_hex_rgb(),
        c.followed_hyperlink.to_hex_rgb(),
        xml_escape(&f.major_latin),
        xml_escape(&f.minor_latin),
    )
}

fn write_toggle_tag(tag: &str, prop: ToggleProp, out: &mut String) {
    match prop {
        ToggleProp::Inherit => {}
        ToggleProp::ToggleOn => {
            let _ = write!(out, "<{tag}/>");
        }
        ToggleProp::ForceOff => {
            let _ = write!(out, r#"<{tag} w:val="0"/>"#);
        }
    }
}

fn write_bool_tag(tag: &str, val: bool, out: &mut String) {
    if val {
        let _ = write!(out, "<{tag}/>");
    } else {
        let _ = write!(out, r#"<{tag} w:val="0"/>"#);
    }
}

pub(crate) fn theme_color_slot_name(slot: ThemeColorSlot) -> &'static str {
    match slot {
        ThemeColorSlot::Dark1 => "dark1",
        ThemeColorSlot::Light1 => "light1",
        ThemeColorSlot::Dark2 => "dark2",
        ThemeColorSlot::Light2 => "light2",
        ThemeColorSlot::Accent1 => "accent1",
        ThemeColorSlot::Accent2 => "accent2",
        ThemeColorSlot::Accent3 => "accent3",
        ThemeColorSlot::Accent4 => "accent4",
        ThemeColorSlot::Accent5 => "accent5",
        ThemeColorSlot::Accent6 => "accent6",
        ThemeColorSlot::Hyperlink => "hyperlink",
        ThemeColorSlot::FollowedHyperlink => "followedHyperlink",
    }
}

/// The colours a highlighter has in a file.
pub(crate) const HIGHLIGHTS: [(&str, [u8; 3]); 16] = [
    ("yellow", [255, 255, 0]),
    ("green", [0, 255, 0]),
    ("cyan", [0, 255, 255]),
    ("magenta", [255, 0, 255]),
    ("blue", [0, 0, 255]),
    ("red", [255, 0, 0]),
    ("darkBlue", [0, 0, 128]),
    ("darkCyan", [0, 128, 128]),
    ("darkGreen", [0, 128, 0]),
    ("darkMagenta", [128, 0, 128]),
    ("darkRed", [128, 0, 0]),
    ("darkYellow", [128, 128, 0]),
    ("darkGray", [128, 128, 128]),
    ("lightGray", [192, 192, 192]),
    ("black", [0, 0, 0]),
    ("white", [255, 255, 255]),
];

/// Settings of a paragraph that are kept as they are in the file. Kata uses few of them.
pub(crate) const KEPT_PARAGRAPH_SETTINGS: [&str; 14] = [
    "framePr",
    "kinsoku",
    "wordWrap",
    "overflowPunct",
    "topLinePunct",
    "autoSpaceDE",
    "autoSpaceDN",
    "adjustRightInd",
    "snapToGrid",
    "mirrorIndents",
    "suppressOverlap",
    "textDirection",
    "textAlignment",
    "textboxTightWrap",
];

fn write_kept(extras: &std::collections::BTreeMap<String, String>, name: &str, out: &mut String) {
    for (full, attributes) in extras {
        if full.rsplit_once(':').map_or(full.as_str(), |(_, n)| n) == name {
            let room = if attributes.is_empty() { "" } else { " " };
            let _ = write!(out, "<{full}{room}{attributes}/>");
        }
    }
}

/// Settings of a run that are kept as they are in the file.
pub(crate) const KEPT_RUN_SETTINGS: [&str; 15] = [
    "noProof",
    "snapToGrid",
    "webHidden",
    "kern",
    "effect",
    "fitText",
    "rtl",
    "cs",
    "eastAsianLayout",
    "specVanish",
    "oMath",
    "ligatures",
    "numForm",
    "numSpacing",
    "cntxtAlts",
];

/// The name of the nearest colour.
fn color_to_highlight_name(c: Color) -> &'static str {
    let far = |[r, g, b]: [u8; 3]| {
        let part = |a: u8, b: u8| (i32::from(a) - i32::from(b)).pow(2);
        part(r, c.r) + part(g, c.g) + part(b, c.b)
    };
    let nearest = HIGHLIGHTS.iter().min_by_key(|(_, rgb)| far(*rgb));
    nearest.map_or("yellow", |(name, _)| name)
}
