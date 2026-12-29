use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as FmtWrite;
use std::io::{Cursor, Write};

use kata_model::{
    Alignment, Block, ColorValue, ContentsLine, Document, FloatContent, FontRef, InlineKind,
    LineNumberRestart, LineSpacing, NumFmt, Orientation, Paragraph, ParagraphProps, RevisionKind,
    Run, RunProps, SectionBreakType, SectionProps, StyleKind, TabAlignment, TabLeader, Table,
    Theme, ThemeColorSlot, ThemeFontSlot, ToggleProp, UnderlineStyle, VerticalAlign,
};
use kata_primitives::Color;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::OoxmlError;
use crate::drawing::{
    DRAWING_NAMESPACES, MediaParts, Picture, WriteCtx, content_type_for_extension, write_float,
    write_inline_picture,
};
use crate::math_xml::{M_NS, write_omml};
use crate::stories::{Stories, separator_ids};
use crate::tables::{
    write_cell_props, write_page_borders, write_paragraph_borders, write_shading,
    write_table_props, write_table_styles,
};

pub(crate) const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
pub(crate) const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// Serializes `Document` into a valid ECMA-376 `.docx` ZIP archive, preserving all Tier-2
/// unknown XML children and Tier-3 untouched OPC parts byte-for-byte.
pub fn write_docx_bytes(doc: &Document) -> Result<Vec<u8>, OoxmlError> {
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
    let has_numbering = doc.paragraphs.values().any(|p| p.props.list_ref.is_some());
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
    let ctx = WriteCtx::new(link_rids, media);
    let story_media = MediaParts::assign(doc, false, || alloc_rid(&mut used_rids));
    let stories = Stories::build(doc, &ctx.for_stories(story_media), || {
        alloc_rid(&mut used_rids)
    });
    let document_xml = serialize_document_xml(doc, &ctx, &stories);
    let styles_xml = serialize_styles_xml(doc);
    let settings_xml = serialize_settings_xml(doc);
    let theme_xml = serialize_theme_xml(doc);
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
    let story_types: Vec<String> = stories
        .parts
        .iter()
        .map(|part| format!("{R_NS}/{}", part.kind))
        .collect();
    for (part, rel_type) in stories.parts.iter().zip(&story_types) {
        extra_rels.push((part.rid.clone(), rel_type, &part.name));
    }
    let doc_rels_xml = serialize_document_rels(
        doc,
        &rid_styles,
        &rid_settings,
        &rid_theme,
        &hyperlink_rels,
        &ctx.media.new_rels,
        &extra_rels,
    );
    let pkg_rels_xml = serialize_package_rels(doc);
    let content_types_xml = serialize_content_types(
        doc,
        &ctx.media,
        has_numbering,
        !doc.comments.is_empty(),
        &stories,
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
        for (part_path, part_bytes) in &doc.passthrough.untouched_parts {
            zip.start_file(part_path, opts)?;
            zip.write_all(part_bytes)?;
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
    for extra in extras {
        let _ = writeln!(s, "  {extra}");
    }
    s.push_str("</Types>\n");
    s
}

fn serialize_package_rels(doc: &Document) -> String {
    let mut s = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
"#,
    );
    for extra in &doc.passthrough.extra_package_rels {
        let _ = writeln!(s, "  {extra}");
    }
    s.push_str("</Relationships>\n");
    s
}

fn serialize_document_rels(
    doc: &Document,
    rid_styles: &str,
    rid_settings: &str,
    rid_theme: &str,
    hyperlink_rels: &[(String, String)],
    image_rels: &[(String, String)],
    extra_modeled_rels: &[(String, &str, &str)],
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
    for rel in &doc.passthrough.extra_document_rels {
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

    let sec_count = doc.sections.len();
    for (sec_idx, sec) in doc.sections.iter().enumerate() {
        let refs = stories.section_refs.get(sec_idx).map_or("", String::as_str);
        let mut sect_pr = String::new();
        write_sect_pr(&sec.props, refs, &doc.theme, &mut sect_pr);
        let is_last_section = sec_idx + 1 == sec_count;
        let blk_count = sec.blocks.len();
        for (blk_idx, blk) in sec.blocks.iter().enumerate() {
            let is_last_block = blk_idx + 1 == blk_count;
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
                }
                Block::Table(tid) => {
                    if let Some(tbl) = doc.tables.get(tid) {
                        write_table(doc, tbl, ctx, &mut s);
                    }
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
    let goes_on = |i: usize| line(i).is_some_and(|l| l.same_list(here));
    let is_first = !at.checked_sub(1).is_some_and(goes_on);
    let code = is_first.then(|| match here {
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
    let has_ppr = p.props != ParagraphProps::default() || embedded_sect.is_some();
    if has_ppr {
        out.push_str("<w:pPr>");
        write_ppr_inner(&p.props, &doc.theme, out);
        if let Some(mark) = p.props.rpr_mark.as_ref().filter(|m| !m.is_empty()) {
            out.push_str("<w:rPr>");
            write_rpr_inner(mark, &doc.theme, out);
            out.push_str("</w:rPr>");
        }
        out.push_str(embedded_sect.unwrap_or(""));
        out.push_str("</w:pPr>");
    }
    if let Some(lead) = ctx.take_paragraph_lead() {
        out.push_str(&lead);
    }

    for fl in doc.floats.values().filter(|fl| fl.anchor_para == p.id) {
        let write_content = |out: &mut String| {
            if let FloatContent::TextBox { blocks, .. } = &fl.content {
                write_blocks(doc, blocks, ctx, out);
            }
        };
        write_float(ctx, doc, fl, write_content, out);
    }

    // Emit bookmark starts/ends anchored at offset 0 or within runs
    let mut bm_starts: BTreeMap<usize, Vec<(u32, &str)>> = BTreeMap::new();
    let mut bm_ends: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
    for bm in doc.bookmarks.values() {
        if bm.start_para == p.id {
            bm_starts
                .entry(bm.start_offset)
                .or_default()
                .push((bm.id, bm.name.as_str()));
        }
        if bm.end_para == p.id {
            bm_ends.entry(bm.end_offset).or_default().push(bm.id);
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

    // Links, bookmarks and comments can only start and end between runs.
    let boundaries: BTreeSet<usize> = p
        .hyperlinks
        .iter()
        .flat_map(|h| [h.start_offset, h.end_offset])
        .chain(bm_starts.keys().copied())
        .chain(bm_ends.keys().copied())
        .chain(cm_starts.keys().copied())
        .chain(cm_ends.keys().copied())
        .collect();

    for run in &split_runs(&p.runs, &boundaries) {
        emit_bookmark_markers(cursor, &mut bm_starts, &mut bm_ends, out);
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
            && let Some(link) = p.hyperlinks.iter().find(|h| h.start_offset == cursor)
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

        write_run(ctx, run, &doc.theme, out);
        cursor += run.logical_len();
    }

    if active_link.is_some() {
        out.push_str("</w:hyperlink>");
    }
    emit_bookmark_markers(cursor, &mut bm_starts, &mut bm_ends, out);

    // Emit any remaining bookmarks anchored at or beyond cursor
    for (_, starts) in bm_starts {
        for (id, name) in starts {
            let _ = write!(
                out,
                r#"<w:bookmarkStart w:id="{id}" w:name="{}"/>"#,
                xml_escape(name)
            );
        }
    }
    for (_, ends) in bm_ends {
        for id in ends {
            let _ = write!(out, r#"<w:bookmarkEnd w:id="{id}"/>"#);
        }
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
    for blk in blocks {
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

fn emit_bookmark_markers(
    offset: usize,
    starts: &mut BTreeMap<usize, Vec<(u32, &str)>>,
    ends: &mut BTreeMap<usize, Vec<u32>>,
    out: &mut String,
) {
    if let Some(list) = ends.remove(&offset) {
        for id in list {
            let _ = write!(out, r#"<w:bookmarkEnd w:id="{id}"/>"#);
        }
    }
    if let Some(list) = starts.remove(&offset) {
        for (id, name) in list {
            let _ = write!(
                out,
                r#"<w:bookmarkStart w:id="{id}" w:name="{}"/>"#,
                xml_escape(name)
            );
        }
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
    for row in &tbl.rows {
        out.push_str("<w:tr>");
        if row.is_header || row.cant_split || row.height.is_some() {
            out.push_str("<w:trPr>");
            if row.cant_split {
                out.push_str("<w:cantSplit/>");
            }
            if let Some(h) = row.height {
                let _ = write!(out, r#"<w:trHeight w:val="{}" w:hRule="atLeast"/>"#, h.0);
            }
            if row.is_header {
                out.push_str("<w:tblHeader/>");
            }
            out.push_str("</w:trPr>");
        }
        let mut col = 0_usize;
        for cell in &row.cells {
            let next = col + usize::from(cell.grid_span.max(1));
            let columns = tbl.grid_cols.get(col..next).unwrap_or(&[]);
            col = next;
            out.push_str("<w:tc>");
            write_cell_props(cell, columns, &doc.theme, out);
            write_blocks(doc, &cell.blocks, ctx, out);
            out.push_str("</w:tc>");
        }
        out.push_str("</w:tr>");
    }
    out.push_str("</w:tbl>\n");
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

fn write_run(ctx: &WriteCtx, run: &Run, theme: &Theme, out: &mut String) {
    if let InlineKind::Math { expr, display } = &run.content {
        write_omml(expr, *display, out);
        return;
    }
    let mut wrapped_tag: Option<&str> = None;
    let is_del = run
        .revision
        .as_ref()
        .is_some_and(|r| r.kind == RevisionKind::Delete);
    if let Some(rev) = &run.revision {
        match rev.kind {
            RevisionKind::Insert => {
                let _ = write!(out, "<w:ins {}>", revision_attrs(&rev.meta));
                wrapped_tag = Some("</w:ins>");
            }
            RevisionKind::Delete => {
                let _ = write!(out, "<w:del {}>", revision_attrs(&rev.meta));
                wrapped_tag = Some("</w:del>");
            }
            RevisionKind::FormatChange => {}
        }
    }
    let mut open = String::from("<w:r>");
    let old_format = run
        .revision
        .as_ref()
        .filter(|r| r.kind == RevisionKind::FormatChange);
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
        } => {
            let (code_tag, text_tag) = if is_del {
                ("w:delInstrText", "w:delText")
            } else {
                ("w:instrText", "w:t")
            };
            let _ = write!(
                out,
                concat!(
                    r#"<w:fldChar w:fldCharType="begin"/></w:r>{0}"#,
                    r#"<{1} xml:space="preserve"> {2} </{1}></w:r>{0}"#,
                    r#"<w:fldChar w:fldCharType="separate"/></w:r>{0}"#,
                    r#"<{3} xml:space="preserve">{4}</{3}></w:r>{0}"#,
                    r#"<w:fldChar w:fldCharType="end"/>"#
                ),
                open,
                code_tag,
                xml_escape(code.trim()),
                text_tag,
                xml_escape(cached_result)
            );
        }
        InlineKind::FootnoteRef(id) => {
            let _ = write!(out, r#"<w:footnoteReference w:id="{id}"/>"#);
        }
        InlineKind::EndnoteRef(id) => {
            let _ = write!(out, r#"<w:endnoteReference w:id="{id}"/>"#);
        }
        InlineKind::InlineImage {
            media_id,
            width,
            height,
            crop,
            alt,
            transform,
        } => {
            let picture = Picture {
                media_id,
                crop: *crop,
                alt,
                transform: *transform,
                shape_xml: run
                    .passthrough
                    .as_ref()
                    .and_then(|bag| bag.raw_children.first())
                    .map(String::as_str),
            };
            write_inline_picture(ctx, picture, *width, *height, out);
        }
        InlineKind::Math { .. } => {}
    }
    out.push_str("</w:r>");
    if let Some(close) = wrapped_tag {
        out.push_str(close);
    }
}

fn write_ppr_inner(ppr: &ParagraphProps, theme: &Theme, out: &mut String) {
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
    if let Some(bidi) = ppr.bidi {
        write_bool_tag("w:bidi", bidi, out);
    }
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
    if let Some(lvl) = ppr.outline_level {
        let _ = write!(out, r#"<w:outlineLvl w:val="{lvl}"/>"#);
    }
}

pub(crate) fn write_rpr_inner(rpr: &RunProps, theme: &Theme, out: &mut String) {
    if let Some(cs) = &rpr.char_style {
        let _ = write!(out, r#"<w:rStyle w:val="{}"/>"#, xml_escape(cs));
    }
    if let Some(font) = &rpr.font {
        match font {
            FontRef::Direct(f) => {
                let esc = xml_escape(f);
                let _ = write!(out, r#"<w:rFonts w:ascii="{esc}" w:hAnsi="{esc}"/>"#);
            }
            FontRef::Theme(ThemeFontSlot::MajorAscii) => {
                out.push_str(r#"<w:rFonts w:asciiTheme="majorHAnsi" w:hAnsiTheme="majorHAnsi"/>"#);
            }
            FontRef::Theme(ThemeFontSlot::MinorAscii) => {
                out.push_str(r#"<w:rFonts w:asciiTheme="minorHAnsi" w:hAnsiTheme="minorHAnsi"/>"#);
            }
        }
    }
    write_toggle_tag("w:b", rpr.bold, out);
    write_toggle_tag("w:i", rpr.italic, out);
    write_toggle_tag("w:caps", rpr.all_caps, out);
    write_toggle_tag("w:smallCaps", rpr.small_caps, out);
    write_toggle_tag("w:strike", rpr.strike, out);
    write_toggle_tag("w:dstrike", rpr.double_strike, out);
    write_toggle_tag("w:vanish", rpr.vanish, out);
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
    if let Some(sz) = rpr.size {
        let _ = write!(out, r#"<w:sz w:val="{}"/><w:szCs w:val="{}"/>"#, sz.0, sz.0);
    }
    if let Some(hl) = rpr.highlight {
        let name = color_to_highlight_name(hl);
        let _ = write!(out, r#"<w:highlight w:val="{name}"/>"#);
    }
    if let Some(u) = rpr.underline {
        let v = match u {
            UnderlineStyle::None => "none",
            UnderlineStyle::Single => "single",
            UnderlineStyle::Double => "double",
            UnderlineStyle::Thick => "thick",
            UnderlineStyle::Dotted => "dotted",
            UnderlineStyle::Dashed => "dash",
            UnderlineStyle::Wave => "wave",
        };
        let _ = write!(out, r#"<w:u w:val="{v}""#);
        if let Some(color) = &rpr.underline_color {
            let hex = color.resolve(theme, Color::BLACK).to_hex_rgb();
            let _ = write!(out, r#" w:color="{hex}""#);
        }
        out.push_str("/>");
    }
    if let Some(va) = rpr.vertical_align {
        let v = match va {
            VerticalAlign::Baseline => "baseline",
            VerticalAlign::Superscript => "superscript",
            VerticalAlign::Subscript => "subscript",
        };
        let _ = write!(out, r#"<w:vertAlign w:val="{v}"/>"#);
    }
    if let Some(lang) = &rpr.lang {
        let _ = write!(out, r#"<w:lang w:val="{}"/>"#, xml_escape(lang));
    }
}

fn write_sect_pr(sp: &SectionProps, refs: &str, theme: &Theme, out: &mut String) {
    out.push_str("<w:sectPr>");
    out.push_str(refs);
    let bt = match sp.break_type {
        SectionBreakType::NextPage => "nextPage",
        SectionBreakType::Continuous => "continuous",
        SectionBreakType::EvenPage => "evenPage",
        SectionBreakType::OddPage => "oddPage",
    };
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
    write_page_borders(&sp.page_borders, theme, out);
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
    if sp.different_first_page {
        out.push_str("<w:titlePg/>");
    }
    out.push_str("</w:sectPr>\n");
}

fn serialize_styles_xml(doc: &Document) -> String {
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

fn serialize_settings_xml(doc: &Document) -> String {
    let mut s = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="{W_NS}">
  <w:zoom w:percent="{}"/>
"#,
        doc.settings.zoom_percent
    );
    if doc.settings.page_color.is_some() {
        s.push_str("  <w:displayBackgroundShape/>\n");
    }
    if doc.track_changes {
        s.push_str("  <w:trackRevisions/>\n");
    }
    let _ = writeln!(
        s,
        r#"  <w:defaultTabStop w:val="{}"/>"#,
        doc.settings.default_tab_stop.0
    );
    if doc.sections.iter().any(|sec| sec.props.different_odd_even) {
        s.push_str("  <w:evenAndOddHeaders/>\n");
    }
    for (tag, notes) in [("footnote", &doc.footnotes), ("endnote", &doc.endnotes)] {
        if !notes.is_empty() {
            let _ = write!(s, "  <w:{tag}Pr>");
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
    for extra in extras.iter().filter(|x| !is_compat(x)) {
        let _ = writeln!(s, "  {extra}");
    }
    s.push_str("</w:settings>\n");
    s
}

fn serialize_theme_xml(doc: &Document) -> String {
    let c = &doc.theme.colors;
    let f = &doc.theme.fonts;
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
      <a:majorFont><a:latin typeface="{}"/></a:majorFont>
      <a:minorFont><a:latin typeface="{}"/></a:minorFont>
    </a:fontScheme>
  </a:themeElements>
</a:theme>
"#,
        xml_escape(&doc.theme.name),
        xml_escape(&doc.theme.name),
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

fn color_to_highlight_name(c: Color) -> &'static str {
    if c.r > 200 && c.g > 200 && c.b < 100 {
        "yellow"
    } else if c.g > 200 && c.r < 100 && c.b < 100 {
        "green"
    } else if c.g > 200 && c.b > 200 {
        "cyan"
    } else if c.r > 200 && c.b > 200 {
        "magenta"
    } else if c.r > 200 {
        "red"
    } else if c.b > 200 {
        "blue"
    } else {
        "lightGray"
    }
}
