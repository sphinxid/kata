use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use kata_model::{
    Alignment, AnchorRelH, AnchorRelV, Block, BookmarkSpan, CellBorders, CellVerticalAlign,
    ColorValue, Comment, Document, FloatContent, FloatingObject, FontRef, HyperlinkSpan,
    InlineKind, LineNumberRestart, LineNumbers, LineSpacing, ListRef, NumFmt, Orientation,
    Paragraph, ParagraphProps, RawRelationship, RevisionKind, RevisionMeta, Run, RunProps,
    RunRevision, Section, SectionBreakType, SectionProps, StyleDef, StyleKind, TabAlignment,
    TabLeader, TabStop, TableCell, TableRow, ThemeColorSlot, ThemeFontSlot, ToggleProp,
    UnderlineStyle, UnknownXmlBag, VMerge, VerticalAlign,
};
use kata_primitives::{Color, Emu, HalfPt, Line240, NodeId, Twip};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use zip::ZipArchive;

use crate::OoxmlError;
use crate::drawing::{AnchorAlign, ParsedAnchor, ParsedContent, media_name, parse_drawing};
use crate::stories;
use crate::tables::{
    SideGroup, TableProps, apply_cell_margin, apply_cell_prop, apply_row_prop, parse_border,
    parse_shading, parse_table_styles, set_side,
};

#[derive(Copy, Clone, Debug)]
pub struct SecurityLimits {
    pub max_entries: usize,
    pub max_single_entry_bytes: usize,
    pub max_total_uncompressed_bytes: usize,
    pub max_compression_ratio: u64,
    pub max_xml_depth: usize,
}

impl Default for SecurityLimits {
    fn default() -> Self {
        Self {
            max_entries: 4_096,
            max_single_entry_bytes: 32 * 1024 * 1024,
            max_total_uncompressed_bytes: 128 * 1024 * 1024,
            max_compression_ratio: 200,
            max_xml_depth: 256,
        }
    }
}

pub fn read_docx_bytes(bytes: &[u8]) -> Result<Document, OoxmlError> {
    read_docx_bytes_with_limits(bytes, SecurityLimits::default())
}

pub fn read_docx_bytes_with_limits(
    bytes: &[u8],
    limits: SecurityLimits,
) -> Result<Document, OoxmlError> {
    let cursor = Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor)?;

    if archive.len() > limits.max_entries {
        return Err(OoxmlError::ResourceLimitExceeded(format!(
            "ZIP entry count {} exceeds limit {}",
            archive.len(),
            limits.max_entries
        )));
    }

    let mut parts: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut total_read = 0_usize;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name()?.into_owned();
        let declared_uncompressed = entry.size();
        let compressed = entry.compressed_size().max(1);

        if declared_uncompressed > limits.max_single_entry_bytes as u64 {
            return Err(OoxmlError::ResourceLimitExceeded(format!(
                "entry `{name}` declared size {declared_uncompressed} exceeds limit"
            )));
        }
        if declared_uncompressed > 64 * 1024
            && declared_uncompressed / compressed > limits.max_compression_ratio
        {
            return Err(OoxmlError::ResourceLimitExceeded(format!(
                "entry `{name}` compression ratio exceeds limit ({}x)",
                declared_uncompressed / compressed
            )));
        }

        let mut buf = Vec::new();
        let cap_left = limits
            .max_total_uncompressed_bytes
            .saturating_sub(total_read)
            .min(limits.max_single_entry_bytes);
        let mut limited = (&mut entry).take((cap_left as u64).saturating_add(1));
        limited.read_to_end(&mut buf)?;
        if buf.len() > cap_left {
            return Err(OoxmlError::ResourceLimitExceeded(format!(
                "entry `{name}` actual decompressed size exceeds limit"
            )));
        }
        if buf.len() > 64 * 1024 && (buf.len() as u64) / compressed > limits.max_compression_ratio {
            return Err(OoxmlError::ResourceLimitExceeded(format!(
                "entry `{name}` actual compression ratio exceeds limit"
            )));
        }
        total_read += buf.len();
        parts.insert(name, buf);
    }

    let document_xml = parts
        .get("word/document.xml")
        .ok_or_else(|| OoxmlError::MissingPart("word/document.xml".to_string()))?
        .clone();

    let mut doc = Document::new_empty();
    // Reset cleanly to NodeId(1) before importing XML
    doc.reset_for_import();

    // Parse document relationships first so hyperlinks & media resolve cleanly
    let mut rel_map: BTreeMap<String, RawRelationship> = BTreeMap::new();
    if let Some(rels_bytes) = parts.get("word/_rels/document.xml.rels") {
        let rels = parse_relationships(rels_bytes, limits)?;
        for rel in rels {
            let is_core = rel.rel_type.ends_with("/styles")
                || rel.rel_type.ends_with("/settings")
                || rel.rel_type.ends_with("/theme")
                || rel.rel_type.ends_with("/hyperlink")
                || rel.rel_type.ends_with("/numbering")
                || rel.rel_type.ends_with("/comments")
                || rel.rel_type.ends_with("/commentsExtended")
                || rel.rel_type.ends_with("/header")
                || rel.rel_type.ends_with("/footer")
                || rel.rel_type.ends_with("/footnotes")
                || rel.rel_type.ends_with("/endnotes");
            if !is_core {
                doc.passthrough.extra_document_rels.push(rel.clone());
            }
            rel_map.insert(rel.id.clone(), rel);
        }
    }

    // Parse optional theme, styles, settings, numbering
    let mut odd_even = false;
    if let Some(theme_bytes) = parts.get("word/theme/theme1.xml") {
        parse_theme(theme_bytes, &mut doc, limits)?;
    }
    if let Some(styles_bytes) = parts.get("word/styles.xml") {
        parse_styles(styles_bytes, &mut doc, limits)?;
        parse_table_styles(styles_bytes, &mut doc, limits)?;
    }
    if let Some(settings_bytes) = parts.get("word/settings.xml") {
        odd_even = parse_settings(settings_bytes, &mut doc, limits)?;
    }
    if let Some(num_bytes) = parts.get("word/numbering.xml") {
        crate::parts::parse_numbering(num_bytes, &mut doc, limits)?;
    }
    let story_parts = stories::modeled_parts(&rel_map);

    // Parse Content Types extras & package rels extras
    if let Some(ct_bytes) = parts.get("[Content_Types].xml") {
        capture_extra_content_types(ct_bytes, &story_parts, &mut doc, limits)?;
    }

    // Store media & Tier-3 untouched passthrough parts byte-for-byte (TC-OOX-002!)
    for (name, data) in &parts {
        if let Some(media_name) = name.strip_prefix("word/media/") {
            doc.media.insert(media_name.to_string(), data.clone());
        } else if !is_modeled_part(name) && !story_parts.contains(name) {
            doc.passthrough
                .untouched_parts
                .insert(name.clone(), data.clone());
        }
    }

    // Parse main document body
    parse_document_xml(&document_xml, &rel_map, &mut doc, limits, false)?;
    if doc.settings.page_color == Some(Color::WHITE) {
        doc.settings.page_color = None;
    }
    stories::read_stories(&parts, &rel_map, &mut doc, limits)?;
    for section in &mut doc.sections {
        section.props.different_odd_even = odd_even;
    }

    // Parse comments AFTER document.xml so commentRangeStart/End anchors are already recorded (`TC-REV-004`)
    if let Some(comments_bytes) = parts.get("word/comments.xml") {
        crate::parts::parse_comments(
            comments_bytes,
            parts.get("word/commentsExtended.xml").map(Vec::as_slice),
            &mut doc,
            limits,
        )?;
    }

    // Guarantee INV-12 (>= 1 section, >= 1 paragraph)
    if doc.sections.is_empty() {
        let pid = doc.alloc_node_id();
        doc.paragraphs
            .insert(pid, Paragraph::new(pid, ParagraphProps::default()));
        doc.sections.push(Section {
            props: SectionProps::default(),
            blocks: vec![Block::Paragraph(pid)],
        });
    }
    for idx in 0..doc.sections.len() {
        if doc.sections[idx].blocks.is_empty() {
            let pid = doc.alloc_node_id();
            doc.paragraphs
                .insert(pid, Paragraph::new(pid, ParagraphProps::default()));
            doc.sections[idx].blocks.push(Block::Paragraph(pid));
        }
    }

    let first = doc.first_paragraph_id();
    doc.selection = kata_model::Selection::caret(kata_model::DocPos::body(first, 0));
    doc.mark_all_dirty();
    doc.check_invariants()
        .map_err(|e| OoxmlError::Xml(e.to_string()))?;
    Ok(doc)
}

fn is_modeled_part(name: &str) -> bool {
    matches!(
        name,
        "[Content_Types].xml"
            | "_rels/.rels"
            | "word/document.xml"
            | "word/_rels/document.xml.rels"
            | "word/styles.xml"
            | "word/settings.xml"
            | "word/theme/theme1.xml"
            | "word/numbering.xml"
            | "word/comments.xml"
            | "word/commentsExtended.xml"
    )
}

pub(crate) fn local_name(s: &str) -> String {
    match s.rsplit_once(':') {
        Some((_, local)) => local.to_string(),
        None => s.to_string(),
    }
}

/// Unescaped value of the attribute with the given local name.
pub(crate) fn attr_val(e: &BytesStart<'_>, wanted_local: &str) -> Option<String> {
    for attr in e.attributes().flatten() {
        if local_name(attr.key.as_ref()) == wanted_local {
            let raw = attr.value.into_owned();
            return Some(match quick_xml::escape::unescape(&raw) {
                Ok(text) => text.into_owned(),
                Err(_) => raw,
            });
        }
    }
    None
}

fn parse_toggle_attr(e: &BytesStart<'_>) -> ToggleProp {
    match attr_val(e, "val").as_deref() {
        Some("0" | "false" | "off") => ToggleProp::ForceOff,
        _ => ToggleProp::ToggleOn,
    }
}

pub(crate) fn parse_bool_attr(e: &BytesStart<'_>) -> bool {
    !matches!(attr_val(e, "val").as_deref(), Some("0" | "false" | "off"))
}

pub(crate) fn parse_relationships(
    bytes: &[u8],
    limits: SecurityLimits,
) -> Result<Vec<RawRelationship>, OoxmlError> {
    let mut reader = Reader::from_reader(bytes);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    let mut depth = 0_usize;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                depth += 1;
                if depth > limits.max_xml_depth {
                    return Err(OoxmlError::ResourceLimitExceeded("XML depth limit".into()));
                }
                if local_name(e.name().as_ref()) == "Relationship"
                    && let (Some(id), Some(rel_type), Some(target)) = (
                        attr_val(e, "Id"),
                        attr_val(e, "Type"),
                        attr_val(e, "Target"),
                    )
                {
                    out.push(RawRelationship {
                        id,
                        rel_type,
                        target,
                        target_mode: attr_val(e, "TargetMode"),
                    });
                }
            }
            Ok(Event::Empty(ref e)) => {
                if local_name(e.name().as_ref()) == "Relationship"
                    && let (Some(id), Some(rel_type), Some(target)) = (
                        attr_val(e, "Id"),
                        attr_val(e, "Type"),
                        attr_val(e, "Target"),
                    )
                {
                    out.push(RawRelationship {
                        id,
                        rel_type,
                        target,
                        target_mode: attr_val(e, "TargetMode"),
                    });
                }
            }
            Ok(Event::End(_)) => depth = depth.saturating_sub(1),
            Ok(Event::Eof) => break,
            Err(e) => return Err(OoxmlError::Xml(e.to_string())),
            _ => {}
        }
        buf.clear();
    }
    Ok(out)
}

fn capture_extra_content_types(
    bytes: &[u8],
    story_parts: &[String],
    doc: &mut Document,
    limits: SecurityLimits,
) -> Result<(), OoxmlError> {
    let mut reader = Reader::from_reader(bytes);
    let mut buf = Vec::new();
    let mut depth = 0_usize;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(_)) => {
                depth += 1;
                if depth > limits.max_xml_depth {
                    return Err(OoxmlError::ResourceLimitExceeded("XML depth limit".into()));
                }
            }
            Ok(Event::End(_)) => depth = depth.saturating_sub(1),
            Ok(Event::Empty(ref e)) => {
                // Embedded workbooks, fonts etc. rely on their extension's `Default` entry.
                if local_name(e.name().as_ref()) == "Default"
                    && let Some(ext) = attr_val(e, "Extension")
                    && !matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "rels" | "xml" | "png" | "jpeg" | "jpg" | "bin"
                    )
                {
                    let raw = format!("<{}/>", e.as_ref());
                    doc.passthrough.extra_content_types.push(raw);
                }
                if local_name(e.name().as_ref()) == "Override"
                    && let Some(part) = attr_val(e, "PartName")
                {
                    let trimmed = part.trim_start_matches('/');
                    if !is_modeled_part(trimmed)
                        && !story_parts.iter().any(|p| p == trimmed)
                        && !trimmed.starts_with("word/media/")
                    {
                        let raw = format!("<{}/>", e.as_ref());
                        doc.passthrough.extra_content_types.push(raw);
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(OoxmlError::Xml(e.to_string())),
            _ => {}
        }
        buf.clear();
    }
    Ok(())
}

fn parse_theme(bytes: &[u8], doc: &mut Document, limits: SecurityLimits) -> Result<(), OoxmlError> {
    let mut reader = Reader::from_reader(bytes);
    let mut buf = Vec::new();
    let mut depth = 0_usize;
    let mut current_slot: Option<String> = None;
    let mut in_major_font = false;
    let mut in_minor_font = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                depth += 1;
                if depth > limits.max_xml_depth {
                    return Err(OoxmlError::ResourceLimitExceeded("XML depth limit".into()));
                }
                let name = local_name(e.name().as_ref());
                match name.as_str() {
                    "theme" => {
                        if let Some(n) = attr_val(e, "name") {
                            doc.theme.name = n;
                        }
                    }
                    "dk1" | "lt1" | "dk2" | "lt2" | "accent1" | "accent2" | "accent3"
                    | "accent4" | "accent5" | "accent6" | "hlink" | "folHlink" => {
                        current_slot = Some(name);
                    }
                    "majorFont" => in_major_font = true,
                    "minorFont" => in_minor_font = true,
                    _ => {}
                }
            }
            Ok(Event::Empty(ref e)) => {
                let name = local_name(e.name().as_ref());
                if name == "srgbClr" || name == "sysClr" {
                    let hex = attr_val(e, "lastClr").or_else(|| attr_val(e, "val"));
                    if let (Some(slot), Some(hex_s)) = (current_slot.as_deref(), hex)
                        && let Some(c) = Color::from_hex(&hex_s)
                    {
                        match slot {
                            "dk1" => doc.theme.colors.dark1 = c,
                            "lt1" => doc.theme.colors.light1 = c,
                            "dk2" => doc.theme.colors.dark2 = c,
                            "lt2" => doc.theme.colors.light2 = c,
                            "accent1" => doc.theme.colors.accent1 = c,
                            "accent2" => doc.theme.colors.accent2 = c,
                            "accent3" => doc.theme.colors.accent3 = c,
                            "accent4" => doc.theme.colors.accent4 = c,
                            "accent5" => doc.theme.colors.accent5 = c,
                            "accent6" => doc.theme.colors.accent6 = c,
                            "hlink" => doc.theme.colors.hyperlink = c,
                            "folHlink" => doc.theme.colors.followed_hyperlink = c,
                            _ => {}
                        }
                    }
                } else if name == "latin"
                    && let Some(tf) = attr_val(e, "typeface")
                    && !tf.is_empty()
                {
                    if in_major_font {
                        doc.theme.fonts.major_latin = tf;
                    } else if in_minor_font {
                        doc.theme.fonts.minor_latin = tf;
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                depth = depth.saturating_sub(1);
                let name = local_name(e.name().as_ref());
                match name.as_str() {
                    "dk1" | "lt1" | "dk2" | "lt2" | "accent1" | "accent2" | "accent3"
                    | "accent4" | "accent5" | "accent6" | "hlink" | "folHlink" => {
                        current_slot = None;
                    }
                    "majorFont" => in_major_font = false,
                    "minorFont" => in_minor_font = false,
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(OoxmlError::Xml(e.to_string())),
            _ => {}
        }
        buf.clear();
    }
    Ok(())
}

/// Returns whether odd and even pages have different headers, a setting of the whole document.
fn parse_settings(
    bytes: &[u8],
    doc: &mut Document,
    limits: SecurityLimits,
) -> Result<bool, OoxmlError> {
    let mut reader = Reader::from_reader(bytes);
    let mut buf = Vec::new();
    let mut depth = 0_usize;
    let mut odd_even = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(_)) => {
                depth += 1;
                if depth > limits.max_xml_depth {
                    return Err(OoxmlError::ResourceLimitExceeded("XML depth limit".into()));
                }
            }
            Ok(Event::End(_)) => depth = depth.saturating_sub(1),
            Ok(Event::Empty(ref e)) => {
                let name = local_name(e.name().as_ref());
                match name.as_str() {
                    "defaultTabStop" => {
                        if let Some(v) = attr_val(e, "val").and_then(|s| s.parse::<i32>().ok()) {
                            doc.settings.default_tab_stop = Twip(v.max(20));
                        }
                    }
                    "evenAndOddHeaders" => odd_even = parse_bool_attr(e),
                    // The colour itself is in the main part.
                    "displayBackgroundShape" if parse_bool_attr(e) => {
                        doc.settings.page_color = Some(Color::WHITE);
                    }
                    "trackRevisions" => doc.track_changes = parse_bool_attr(e),
                    "compatSetting" => doc
                        .passthrough
                        .settings_extra_xml
                        .push(format!("<{}/>", e.as_ref())),
                    "doNotExpandShiftReturn" => {
                        doc.settings.compat.do_not_expand_shift_return = parse_bool_attr(e);
                    }
                    "zoom" => {
                        if let Some(v) = attr_val(e, "percent").and_then(|s| s.parse::<u16>().ok())
                        {
                            doc.settings.zoom_percent = v.clamp(10, 500);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(OoxmlError::Xml(e.to_string())),
            _ => {}
        }
        buf.clear();
    }
    Ok(odd_even)
}

fn parse_styles(
    bytes: &[u8],
    doc: &mut Document,
    limits: SecurityLimits,
) -> Result<(), OoxmlError> {
    enum Ctx {
        Root,
        DocDefaults,
        Style(Box<StyleDef>),
    }

    let mut reader = Reader::from_reader(bytes);
    let mut buf = Vec::new();
    let mut depth = 0_usize;

    let mut ctx = Ctx::Root;
    let mut in_ppr = false;
    let mut in_rpr = false;
    let mut in_condition = false;
    let mut in_borders = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                depth += 1;
                if depth > limits.max_xml_depth {
                    return Err(OoxmlError::ResourceLimitExceeded("XML depth limit".into()));
                }
                let name = local_name(e.name().as_ref());
                match name.as_str() {
                    "docDefaults" => ctx = Ctx::DocDefaults,
                    "style" => {
                        let id = attr_val(e, "styleId").unwrap_or_default();
                        let kind = match attr_val(e, "type").as_deref() {
                            Some("character") => StyleKind::Character,
                            Some("table") => StyleKind::Table,
                            _ => StyleKind::Paragraph,
                        };
                        let is_default =
                            matches!(attr_val(e, "default").as_deref(), Some("1" | "true"));
                        ctx = Ctx::Style(Box::new(StyleDef {
                            id: id.clone(),
                            name: id,
                            kind,
                            based_on: None,
                            next: None,
                            linked_style: None,
                            is_default,
                            ppr: ParagraphProps::default(),
                            rpr: RunProps::default(),
                        }));
                    }
                    // Conditional parts of table styles are read by `parse_table_styles`.
                    "tblStylePr" => in_condition = true,
                    "pPr" => in_ppr = !in_condition,
                    "rPr" => in_rpr = !in_condition,
                    "pBdr" => in_borders = true,
                    _ => {
                        if in_ppr {
                            match &mut ctx {
                                Ctx::DocDefaults => {
                                    apply_ppr_element(e, &mut doc.styles.doc_default_ppr);
                                }
                                Ctx::Style(s) => apply_ppr_element(e, &mut s.ppr),
                                Ctx::Root => {}
                            }
                        } else if in_rpr {
                            match &mut ctx {
                                Ctx::DocDefaults => {
                                    apply_rpr_element(e, &mut doc.styles.doc_default_rpr);
                                }
                                Ctx::Style(s) => apply_rpr_element(e, &mut s.rpr),
                                Ctx::Root => {}
                            }
                        }
                    }
                }
            }
            Ok(Event::Empty(ref e)) => {
                let name = local_name(e.name().as_ref());
                if in_condition {
                } else if in_borders {
                    let ppr = match &mut ctx {
                        Ctx::DocDefaults => &mut doc.styles.doc_default_ppr,
                        Ctx::Style(s) => &mut s.ppr,
                        Ctx::Root => &mut ParagraphProps::default(),
                    };
                    let borders = ppr.borders.get_or_insert_default();
                    set_side(borders, &name, parse_border(e));
                } else if in_ppr {
                    match &mut ctx {
                        Ctx::DocDefaults => apply_ppr_element(e, &mut doc.styles.doc_default_ppr),
                        Ctx::Style(s) => apply_ppr_element(e, &mut s.ppr),
                        Ctx::Root => {}
                    }
                } else if in_rpr {
                    match &mut ctx {
                        Ctx::DocDefaults => apply_rpr_element(e, &mut doc.styles.doc_default_rpr),
                        Ctx::Style(s) => apply_rpr_element(e, &mut s.rpr),
                        Ctx::Root => {}
                    }
                } else if let Ctx::Style(s) = &mut ctx {
                    match name.as_str() {
                        "name" => {
                            if let Some(v) = attr_val(e, "val") {
                                s.name = v;
                            }
                        }
                        "basedOn" => s.based_on = attr_val(e, "val"),
                        "next" => s.next = attr_val(e, "val"),
                        "link" => s.linked_style = attr_val(e, "val"),
                        _ => {}
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                depth = depth.saturating_sub(1);
                let name = local_name(e.name().as_ref());
                match name.as_str() {
                    "tblStylePr" => in_condition = false,
                    "pBdr" => in_borders = false,
                    "pPr" => in_ppr = false,
                    "rPr" => in_rpr = false,
                    "docDefaults" => ctx = Ctx::Root,
                    "style" => {
                        if let Ctx::Style(style) = std::mem::replace(&mut ctx, Ctx::Root)
                            && !style.id.is_empty()
                        {
                            doc.styles.styles.insert(style.id.clone(), *style);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(OoxmlError::Xml(e.to_string())),
            _ => {}
        }
        buf.clear();
    }

    // Break any cycle from untrusted external XML (TC-STY-003)
    if doc.styles.has_cycle() {
        for s in doc.styles.styles.values_mut() {
            if s.based_on.as_deref() == Some(s.id.as_str()) {
                s.based_on = None;
            }
        }
        if doc.styles.has_cycle() {
            for s in doc.styles.styles.values_mut() {
                s.based_on = None;
            }
        }
    }

    Ok(())
}

struct TableParseState {
    id: NodeId,
    props: TableProps,
    in_tblpr: bool,
    grid_cols: Vec<Twip>,
    rows: Vec<TableRow>,
    cur_row: Option<TableRow>,
    cur_cell: Option<TableCell>,
    in_tcpr: bool,
}

/// A field (`PAGE`, `MERGEFIELD Name`, `HYPERLINK "..."`) between its begin and end marks.
struct OpenField {
    code: String,
    para: NodeId,
    in_result: bool,
    /// Where the result starts in the paragraph.
    first_run: usize,
    start_offset: usize,
}

impl OpenField {
    fn new(p: &Paragraph, code: String, in_result: bool) -> Self {
        Self {
            code,
            para: p.id,
            in_result,
            first_run: p.runs.len(),
            start_offset: p.logical_len(),
        }
    }

    /// Turns the result runs into one live field. Results that a single field cannot represent
    /// (several paragraphs, mixed formatting, pictures) stay ordinary text.
    fn close(self, p: &mut Paragraph, props: &RunProps, revision: Option<&RunRevision>) {
        if self.para != p.id || self.first_run > p.runs.len() {
            return;
        }
        let keyword = self
            .code
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        if keyword == "HYPERLINK" {
            let end_offset = p.logical_len();
            let mut quoted = self.code.split('"').skip(1).step_by(2);
            let is_anchor = self.code.contains("\\l ");
            if let Some(target) = quoted.next().filter(|_| end_offset > self.start_offset) {
                let id = p.hyperlinks.iter().map(|h| h.id).max().unwrap_or(0) + 1000;
                p.hyperlinks.push(HyperlinkSpan {
                    id,
                    target: if is_anchor && !target.contains("://") {
                        format!("#{target}")
                    } else {
                        target.to_string()
                    },
                    tooltip: None,
                    start_offset: self.start_offset,
                    end_offset,
                });
            }
            return;
        }
        // Form fields carry settings that a plain field would lose, and a table of contents is
        // made of editable paragraphs.
        if keyword.is_empty()
            || keyword.starts_with("FORM")
            || matches!(keyword.as_str(), "TOC" | "INDEX")
        {
            return;
        }
        let result = &p.runs[self.first_run..];
        let first = result.first().map_or(props, |r| &r.props).clone();
        let plain = result
            .iter()
            .all(|r| r.props == first && matches!(r.content, InlineKind::Text(_)));
        if !plain {
            return;
        }
        let cached_result = result.iter().filter_map(|r| r.content.as_text()).collect();
        p.runs.truncate(self.first_run);
        p.runs.push(Run {
            props: first,
            content: InlineKind::Field {
                code: self.code.trim().to_string(),
                cached_result,
            },
            revision: revision.cloned(),
            passthrough: None,
        });
    }
}

fn parse_document_xml(
    bytes: &[u8],
    rel_map: &BTreeMap<String, RawRelationship>,
    doc: &mut Document,
    limits: SecurityLimits,
    in_text_box: bool,
) -> Result<(), OoxmlError> {
    let mut reader = Reader::from_reader(bytes);
    // CRITICAL: do NOT trim text so whitespace inside <w:t xml:space="preserve"> survives (TC-OOX-006)!
    reader.config_mut().trim_text(false);

    let mut buf = Vec::new();
    let mut depth = 0_usize;

    let mut table_stack: Vec<TableParseState> = Vec::new();
    let mut current_blocks: Vec<Block> = Vec::new();
    let mut current_para: Option<Paragraph> = None;
    let mut in_ppr = false;
    let mut in_numpr = false;
    let mut numpr_ilvl: Option<u8> = None;
    let mut numpr_id: Option<u32> = None;
    let mut in_ppr_sectpr = false;
    let mut in_body_sectpr = false;
    let mut pending_sect_props = SectionProps::default();
    let mut para_sect_props: Option<SectionProps> = None;

    let mut current_run: Option<(RunProps, Option<UnknownXmlBag>)> = None;
    let mut active_revision: Option<RunRevision> = None;
    // A tracked change of formatting, with the formatting before it
    let mut format_change: Option<RunRevision> = None;
    let mut in_old_rpr = false;
    let mut in_rpr = false;
    let mut in_t = false;
    let mut text_accum = String::new();

    // Hyperlink state
    let mut active_hyperlink: Option<(u32, String, Option<String>, usize)> = None;
    let mut next_link_id = 1_u32;

    // Open bookmark & comment range starts
    let mut open_bookmarks: BTreeMap<u32, (String, NodeId, usize)> = BTreeMap::new();
    let mut open_comments: BTreeMap<u32, (NodeId, usize)> = BTreeMap::new();

    // Tier-2 unknown XML capture inside `<w:p>`
    let mut capture_unknown_depth: Option<usize> = None;
    let mut capture_unknown_buf = String::new();

    // `true` while the captured subtree is a drawing-like child of a run rather than of `<w:p>`
    let mut capture_is_run_object = false;
    let mut aligned_floats: Vec<AlignedFloat> = Vec::new();

    // Subtree without any content of its own
    let mut skip_depth: Option<usize> = None;
    let mut side_group: Option<SideGroup> = None;
    let mut in_mark_rpr = false;
    let mut fields: Vec<OpenField> = Vec::new();
    let mut in_instr = false;
    let mut after_note_mark = false;

    // OMML math subtree capture inside `<w:p>` (`<m:oMath>` / `<m:oMathPara>`)
    let mut capture_math_depth: Option<usize> = None;
    let mut capture_math_buf = String::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                depth += 1;
                if depth > limits.max_xml_depth {
                    return Err(OoxmlError::ResourceLimitExceeded("XML depth limit".into()));
                }

                // If currently capturing an OMML math subtree, append verbatim
                if capture_math_depth.is_some() {
                    capture_math_buf.push('<');
                    capture_math_buf.push_str(e.as_ref());
                    capture_math_buf.push('>');
                    buf.clear();
                    continue;
                }

                // If currently capturing an unknown XML subtree inside `<w:p>`, serialize verbatim
                if capture_unknown_depth.is_some() {
                    capture_unknown_buf.push('<');
                    capture_unknown_buf.push_str(e.as_ref());
                    capture_unknown_buf.push('>');
                    buf.clear();
                    continue;
                }

                let name = local_name(e.name().as_ref());
                if skip_depth.is_some() {
                    buf.clear();
                    continue;
                }
                if let Some(group) = SideGroup::from_name(&name) {
                    side_group = Some(group);
                    buf.clear();
                    continue;
                }
                match name.as_str() {
                    "rPrChange" if in_rpr && current_run.is_some() => {
                        format_change = Some(RunRevision {
                            kind: RevisionKind::FormatChange,
                            meta: RevisionMeta {
                                id: attr_val(e, "id").and_then(|s| s.parse().ok()).unwrap_or(1),
                                author: attr_val(e, "author").unwrap_or_default(),
                                timestamp: attr_val(e, "date").unwrap_or_default(),
                            },
                            prev_props: Some(Box::default()),
                        });
                        in_old_rpr = true;
                    }
                    // Settings from before a tracked change, and those of content controls
                    "pPrChange" | "rPrChange" | "tblPrChange" | "tblGridChange" | "trPrChange"
                    | "tcPrChange" | "sectPrChange" | "tblPrExChange" | "sdtPr" | "sdtEndPr"
                    | "smartTagPr" | "customXmlPr" => skip_depth = Some(depth),
                    // Wrappers whose text belongs to the paragraph
                    "sdt" | "sdtContent" | "smartTag" | "customXml" | "dir" | "bdo" if !in_ppr => {}
                    "fldSimple" if current_para.is_some() && current_run.is_none() => {
                        if let Some(p) = current_para.as_ref() {
                            let code = attr_val(e, "instr").unwrap_or_default();
                            fields.push(OpenField::new(p, code, true));
                        }
                    }
                    "fldChar" if current_run.is_some() => {
                        if let (Some(p), Some((rpr, _))) =
                            (current_para.as_mut(), current_run.as_ref())
                        {
                            apply_field_char(
                                e,
                                &mut fields,
                                p,
                                rpr,
                                active_revision.as_ref().or(format_change.as_ref()),
                            );
                        }
                        // Settings of a form field
                        skip_depth = Some(depth);
                    }
                    "instrText" | "delInstrText" if current_run.is_some() => in_instr = true,
                    "rPr" if in_ppr => in_mark_rpr = true,
                    "tblPr" if current_para.is_none() && !table_stack.is_empty() => {
                        if let Some(st) = table_stack.last_mut() {
                            st.in_tblpr = true;
                        }
                    }
                    "drawing" | "pict" | "object" | "AlternateContent"
                        if current_para.is_some() && current_run.is_some() && !in_rpr =>
                    {
                        capture_is_run_object = true;
                        capture_unknown_depth = Some(depth);
                        capture_unknown_buf.clear();
                        capture_unknown_buf.push('<');
                        capture_unknown_buf.push_str(e.as_ref());
                        capture_unknown_buf.push('>');
                    }
                    "tbl" if current_para.is_none() => {
                        let tid = doc.alloc_node_id();
                        table_stack.push(TableParseState {
                            id: tid,
                            props: TableProps::default(),
                            in_tblpr: false,
                            grid_cols: Vec::new(),
                            rows: Vec::new(),
                            cur_row: None,
                            cur_cell: None,
                            in_tcpr: false,
                        });
                    }
                    "tr" if current_para.is_none() && !table_stack.is_empty() => {
                        if let Some(st) = table_stack.last_mut() {
                            st.cur_row = Some(TableRow {
                                is_header: false,
                                cant_split: false,
                                height: None,
                                cells: Vec::new(),
                            });
                        }
                    }
                    "tc" if current_para.is_none() && !table_stack.is_empty() => {
                        if let Some(st) = table_stack.last_mut() {
                            st.cur_cell = Some(TableCell {
                                grid_span: 1,
                                v_merge: VMerge::None,
                                width: None,
                                width_pct: None,
                                borders: CellBorders::default(),
                                shading: None,
                                v_align: CellVerticalAlign::Top,
                                margins: kata_model::CellMargins::default(),
                                extra_props: Vec::new(),
                                blocks: Vec::new(),
                            });
                        }
                    }
                    "tcPr" if !table_stack.is_empty() && current_para.is_none() => {
                        if let Some(st) = table_stack.last_mut() {
                            st.in_tcpr = true;
                        }
                    }
                    "p" if current_para.is_none() => {
                        let pid = doc.alloc_node_id();
                        current_para = Some(Paragraph::new(pid, ParagraphProps::default()));
                        para_sect_props = None;
                    }
                    "pPr" if current_para.is_some() && current_run.is_none() => in_ppr = true,
                    "numPr" if in_ppr => {
                        in_numpr = true;
                        numpr_ilvl = None;
                        numpr_id = None;
                    }
                    "ins" | "del" | "moveTo" | "moveFrom"
                        if current_para.is_some() && current_run.is_none() && !in_ppr =>
                    {
                        let rev_id = attr_val(e, "id")
                            .and_then(|s| s.parse::<u32>().ok())
                            .unwrap_or(1);
                        let author = attr_val(e, "author").unwrap_or_default();
                        let date = attr_val(e, "date").unwrap_or_default();
                        let kind = if name == "ins" || name == "moveTo" {
                            RevisionKind::Insert
                        } else {
                            RevisionKind::Delete
                        };
                        active_revision = Some(RunRevision {
                            kind,
                            meta: RevisionMeta {
                                id: rev_id,
                                author,
                                timestamp: date,
                            },
                            prev_props: None,
                        });
                    }
                    "sectPr" if in_ppr => {
                        in_ppr_sectpr = true;
                        para_sect_props = Some(SectionProps::default());
                    }
                    "sectPr" if current_para.is_none() && table_stack.is_empty() => {
                        in_body_sectpr = true;
                        pending_sect_props = SectionProps::default();
                    }
                    "r" if current_para.is_some() && !in_ppr => {
                        current_run = Some((RunProps::default(), None));
                    }
                    "rPr" if current_run.is_some() => in_rpr = true,
                    "t" | "delText" if current_run.is_some() => {
                        in_t = true;
                        text_accum.clear();
                    }
                    "tblGrid" | "trPr" | "body" | "document" if current_para.is_none() => {}
                    "oMath" | "oMathPara" if current_para.is_some() && current_run.is_none() => {
                        capture_math_depth = Some(depth);
                        capture_math_buf.clear();
                        capture_math_buf.push('<');
                        capture_math_buf.push_str(e.as_ref());
                        capture_math_buf.push('>');
                    }
                    "hyperlink" if current_para.is_some() => {
                        let start = current_para.as_ref().map_or(0, Paragraph::logical_len);
                        let target = attr_val(e, "id")
                            .and_then(|rid| rel_map.get(&rid))
                            .map(|r| r.target.clone())
                            .or_else(|| attr_val(e, "anchor").map(|a| format!("#{a}")))
                            .unwrap_or_default();
                        let tooltip = attr_val(e, "tooltip");
                        let lid = next_link_id;
                        next_link_id += 1;
                        active_hyperlink = Some((lid, target, tooltip, start));
                    }
                    _ => {
                        if in_ppr_sectpr {
                            if let Some(sp) = para_sect_props.as_mut() {
                                apply_sectpr_element(e, sp, rel_map);
                            }
                        } else if in_body_sectpr {
                            apply_sectpr_element(e, &mut pending_sect_props, rel_map);
                        } else if in_mark_rpr {
                            if let Some(p) = current_para.as_mut() {
                                apply_rpr_element(e, p.props.rpr_mark.get_or_insert_default());
                            }
                        } else if in_ppr {
                            if let Some(p) = current_para.as_mut() {
                                apply_ppr_element(e, &mut p.props);
                            }
                        } else if in_rpr {
                            let old = format_change.as_mut().filter(|_| in_old_rpr);
                            if let Some(rpr) = old.and_then(|r| r.prev_props.as_mut()) {
                                apply_rpr_element(e, rpr);
                            } else if let Some((rpr, _)) = current_run.as_mut() {
                                apply_rpr_element(e, rpr);
                            }
                        } else if current_para.is_some() && current_run.is_none() {
                            // Tier-2 unknown child element inside `<w:p>` (e.g. `mc:AlternateContent`, `w16cid:*`)!
                            capture_unknown_depth = Some(depth);
                            capture_unknown_buf.clear();
                            capture_unknown_buf.push('<');
                            capture_unknown_buf.push_str(e.as_ref());
                            capture_unknown_buf.push('>');
                        }
                    }
                }
            }
            Ok(Event::Empty(ref e)) => {
                if capture_math_depth.is_some() {
                    capture_math_buf.push('<');
                    capture_math_buf.push_str(e.as_ref());
                    capture_math_buf.push_str("/>");
                    buf.clear();
                    continue;
                }
                if capture_unknown_depth.is_some() {
                    capture_unknown_buf.push('<');
                    capture_unknown_buf.push_str(e.as_ref());
                    capture_unknown_buf.push_str("/>");
                    buf.clear();
                    continue;
                }

                let name = local_name(e.name().as_ref());
                if skip_depth.is_some() {
                    buf.clear();
                    continue;
                }
                if name == "background" {
                    read_page_color(e, doc);
                }
                if let Some(group) = side_group {
                    let borders = match group {
                        SideGroup::PageBorders if in_ppr_sectpr => {
                            para_sect_props.as_mut().map(|sp| &mut sp.page_borders)
                        }
                        SideGroup::PageBorders => Some(&mut pending_sect_props.page_borders),
                        SideGroup::ParagraphBorders => current_para
                            .as_mut()
                            .map(|p| p.props.borders.get_or_insert_default()),
                        SideGroup::CellBorders => table_stack
                            .last_mut()
                            .and_then(|st| st.cur_cell.as_mut())
                            .map(|cell| &mut cell.borders),
                        SideGroup::TableBorders | SideGroup::TableMargins => {
                            if let Some(st) = table_stack.last_mut() {
                                st.props.apply_side(group, e, &name);
                            }
                            None
                        }
                        SideGroup::CellMargins => {
                            if let Some(cell) =
                                table_stack.last_mut().and_then(|st| st.cur_cell.as_mut())
                            {
                                apply_cell_margin(e, cell, &name);
                            }
                            None
                        }
                    };
                    if let Some(borders) = borders {
                        set_side(borders, &name, parse_border(e));
                    }
                    buf.clear();
                    continue;
                }
                if in_numpr {
                    match name.as_str() {
                        "ilvl" => {
                            numpr_ilvl = attr_val(e, "val").and_then(|s| s.parse::<u8>().ok());
                        }
                        "numId" => {
                            numpr_id = attr_val(e, "val").and_then(|s| s.parse::<u32>().ok());
                        }
                        _ => {}
                    }
                } else if in_ppr_sectpr {
                    if let Some(sp) = para_sect_props.as_mut() {
                        apply_sectpr_element(e, sp, rel_map);
                    }
                } else if in_body_sectpr {
                    apply_sectpr_element(e, &mut pending_sect_props, rel_map);
                } else if in_mark_rpr {
                    if let Some(p) = current_para.as_mut() {
                        apply_rpr_element(e, p.props.rpr_mark.get_or_insert_default());
                    }
                } else if in_ppr {
                    if let Some(p) = current_para.as_mut() {
                        apply_ppr_element(e, &mut p.props);
                    }
                } else if in_rpr {
                    let old = format_change.as_mut().filter(|_| in_old_rpr);
                    if let Some(rpr) = old.and_then(|r| r.prev_props.as_mut()) {
                        apply_rpr_element(e, rpr);
                    } else if let Some((rpr, _)) = current_run.as_mut() {
                        apply_rpr_element(e, rpr);
                    }
                } else if current_para.is_none() && !table_stack.is_empty() {
                    if let Some(st) = table_stack.last_mut() {
                        if st.in_tblpr {
                            st.props.apply(e);
                        } else if let Some(cell) = st.cur_cell.as_mut() {
                            if st.in_tcpr {
                                apply_cell_prop(e, cell);
                            }
                        } else if let Some(row) = st.cur_row.as_mut() {
                            apply_row_prop(e, row);
                        } else if name == "gridCol"
                            && let Some(w) = attr_val(e, "w").and_then(|s| s.parse::<i32>().ok())
                        {
                            st.grid_cols.push(Twip(w.max(120)));
                        }
                    }
                } else if let Some((rpr, _)) = current_run.as_ref() {
                    if let Some(p) = current_para.as_mut() {
                        let number = |attr| attr_val(e, attr).and_then(|s| s.parse::<u32>().ok());
                        let mut props = rpr.clone();
                        let content = match name.as_str() {
                            "tab" | "ptab" => Some(InlineKind::Tab),
                            "footnoteReference" => number("id").map(InlineKind::FootnoteRef),
                            "endnoteReference" => number("id").map(InlineKind::EndnoteRef),
                            "br" => Some(match attr_val(e, "type").as_deref() {
                                Some("page") => InlineKind::PageBreak,
                                Some("column") => InlineKind::ColumnBreak,
                                _ => InlineKind::SoftBreak,
                            }),
                            "cr" => Some(InlineKind::SoftBreak),
                            "noBreakHyphen" => Some(InlineKind::Text("\u{2011}".into())),
                            "softHyphen" => Some(InlineKind::Text("\u{ad}".into())),
                            "sym" => {
                                if let Some(font) = attr_val(e, "font") {
                                    props.font = Some(FontRef::Direct(font));
                                }
                                attr_val(e, "char")
                                    .and_then(|h| u32::from_str_radix(&h, 16).ok())
                                    .and_then(char::from_u32)
                                    .map(|c| InlineKind::Text(c.to_string()))
                            }
                            "fldChar" => {
                                apply_field_char(
                                    e,
                                    &mut fields,
                                    p,
                                    rpr,
                                    active_revision.as_ref().or(format_change.as_ref()),
                                );
                                None
                            }
                            // The number at the start of a note; Kata draws its own.
                            "footnoteRef" | "endnoteRef" => {
                                after_note_mark = true;
                                None
                            }
                            // A comment on a position rather than on a range of text
                            "commentReference" => {
                                if let Some(cid) = number("id")
                                    && !doc.comments.contains_key(&cid)
                                {
                                    let at = p.logical_len();
                                    doc.comments
                                        .insert(cid, anchored_comment(cid, (p.id, at), (p.id, at)));
                                }
                                None
                            }
                            _ => None,
                        };
                        if let Some(content) = content {
                            p.runs.push(Run {
                                props,
                                content,
                                revision: active_revision.clone().or_else(|| format_change.clone()),
                                passthrough: None,
                            });
                        }
                    }
                } else if let Some(p) = current_para.as_mut() {
                    match name.as_str() {
                        "commentRangeStart" => {
                            if let Some(cid) = attr_val(e, "id").and_then(|s| s.parse::<u32>().ok())
                            {
                                open_comments.insert(cid, (p.id, p.logical_len()));
                            }
                        }
                        "commentRangeEnd" => {
                            if let Some(cid) = attr_val(e, "id").and_then(|s| s.parse::<u32>().ok())
                                && let Some((sp, so)) = open_comments.remove(&cid)
                            {
                                let end = (p.id, p.logical_len());
                                doc.comments
                                    .insert(cid, anchored_comment(cid, (sp, so), end));
                            }
                        }
                        "fldSimple" => {
                            let code = attr_val(e, "instr").unwrap_or_default();
                            OpenField::new(p, code, true).close(
                                p,
                                &RunProps::default(),
                                active_revision.as_ref().or(format_change.as_ref()),
                            );
                        }
                        "sdt" | "sdtContent" | "sdtPr" | "sdtEndPr" => {}
                        "bookmarkStart" => {
                            if let (Some(id), Some(bname)) = (
                                attr_val(e, "id").and_then(|s| s.parse::<u32>().ok()),
                                attr_val(e, "name"),
                            ) {
                                open_bookmarks.insert(id, (bname, p.id, p.logical_len()));
                            }
                        }
                        "bookmarkEnd" => {
                            if let Some(id) = attr_val(e, "id").and_then(|s| s.parse::<u32>().ok())
                                && let Some((bname, start_para, start_offset)) =
                                    open_bookmarks.remove(&id)
                            {
                                doc.bookmarks.insert(
                                    id,
                                    BookmarkSpan {
                                        id,
                                        name: bname,
                                        start_para,
                                        start_offset,
                                        end_para: p.id,
                                        end_offset: p.logical_len(),
                                    },
                                );
                            }
                        }
                        _ => {
                            // Preserve unknown empty child tag on paragraph (Tier-2 passthrough!)
                            let raw = format!("<{}/>", e.as_ref());
                            p.passthrough
                                .get_or_insert_with(UnknownXmlBag::default)
                                .raw_children
                                .push(raw);
                        }
                    }
                }
            }
            Ok(Event::Text(ref e)) => {
                let s: &str = e.as_ref();
                if capture_math_depth.is_some() {
                    capture_math_buf.push_str(s);
                } else if capture_unknown_depth.is_some() {
                    capture_unknown_buf.push_str(s);
                } else if skip_depth.is_some() {
                } else if in_t {
                    text_accum.push_str(s);
                } else if in_instr && let Some(field) = fields.last_mut() {
                    field.code.push_str(s);
                }
            }
            Ok(Event::GeneralRef(ref e)) => {
                let raw_ref: &str = e.as_ref();
                let decoded = decode_entity(raw_ref);
                if capture_math_depth.is_some() {
                    capture_math_buf.push('&');
                    capture_math_buf.push_str(raw_ref);
                    capture_math_buf.push(';');
                } else if capture_unknown_depth.is_some() {
                    capture_unknown_buf.push('&');
                    capture_unknown_buf.push_str(raw_ref);
                    capture_unknown_buf.push(';');
                } else if in_t {
                    text_accum.push_str(&decoded);
                } else if in_instr && let Some(field) = fields.last_mut() {
                    field.code.push_str(&decoded);
                }
            }
            Ok(Event::End(ref e)) => {
                if let Some(cap_d) = capture_math_depth {
                    capture_math_buf.push_str("</");
                    capture_math_buf.push_str(e.name().as_ref());
                    capture_math_buf.push('>');
                    if depth == cap_d {
                        let (expr, display) = crate::math_xml::parse_omml_xml(&capture_math_buf);
                        if let Some(p) = current_para.as_mut() {
                            p.runs.push(Run::math(expr, display, RunProps::default()));
                        }
                        capture_math_buf.clear();
                        capture_math_depth = None;
                    }
                    depth = depth.saturating_sub(1);
                    buf.clear();
                    continue;
                }
                if let Some(cap_d) = capture_unknown_depth {
                    capture_unknown_buf.push_str("</");
                    capture_unknown_buf.push_str(e.name().as_ref());
                    capture_unknown_buf.push('>');
                    if depth == cap_d {
                        if std::mem::take(&mut capture_is_run_object) {
                            let raw = std::mem::take(&mut capture_unknown_buf);
                            if let (Some(p), Some((rpr, _))) =
                                (current_para.as_mut(), current_run.as_ref())
                            {
                                let source = RunObject {
                                    raw: &raw,
                                    props: rpr,
                                    revision: active_revision.as_ref().or(format_change.as_ref()),
                                };
                                // Word does not nest text boxes; keep any that appear verbatim.
                                let nested = in_text_box && raw.contains("txbxContent");
                                let imported = !nested
                                    && import_run_object(
                                        &source,
                                        p,
                                        rel_map,
                                        doc,
                                        limits,
                                        &mut aligned_floats,
                                    )?;
                                if !imported {
                                    p.passthrough
                                        .get_or_insert_with(UnknownXmlBag::default)
                                        .raw_children
                                        .push(format!("<w:r>{raw}</w:r>"));
                                }
                            }
                        } else if let Some(p) = current_para.as_mut() {
                            p.passthrough
                                .get_or_insert_with(UnknownXmlBag::default)
                                .raw_children
                                .push(std::mem::take(&mut capture_unknown_buf));
                        }
                        capture_unknown_depth = None;
                    }
                    depth = depth.saturating_sub(1);
                    buf.clear();
                    continue;
                }

                let closed_depth = depth;
                depth = depth.saturating_sub(1);
                let name = local_name(e.name().as_ref());
                if skip_depth.is_some() {
                    if skip_depth == Some(closed_depth) {
                        skip_depth = None;
                    }
                    buf.clear();
                    continue;
                }
                if side_group.is_some() && side_group == SideGroup::from_name(&name) {
                    side_group = None;
                    buf.clear();
                    continue;
                }
                match name.as_str() {
                    "instrText" | "delInstrText" => in_instr = false,
                    "fldSimple" => {
                        if let (Some(field), Some(p)) = (fields.pop(), current_para.as_mut()) {
                            field.close(
                                p,
                                &RunProps::default(),
                                active_revision.as_ref().or(format_change.as_ref()),
                            );
                        }
                    }
                    "rPr" if in_mark_rpr => {
                        in_mark_rpr = false;
                        if let Some(p) = current_para.as_mut() {
                            p.props.rpr_mark = p.props.rpr_mark.take().filter(|m| !m.is_empty());
                        }
                    }
                    "tblPr" => {
                        if let Some(st) = table_stack.last_mut() {
                            st.in_tblpr = false;
                        }
                    }
                    "t" | "delText" if in_t => {
                        in_t = false;
                        if std::mem::take(&mut after_note_mark) && text_accum == " " {
                            text_accum.clear();
                        }
                        if !text_accum.is_empty()
                            && let (Some(p), Some((rpr, _))) =
                                (current_para.as_mut(), current_run.as_ref())
                        {
                            p.runs.push(Run {
                                props: rpr.clone(),
                                content: InlineKind::Text(std::mem::take(&mut text_accum)),
                                revision: active_revision.clone().or_else(|| format_change.clone()),
                                passthrough: None,
                            });
                        }
                    }
                    "ins" | "del" | "moveTo" | "moveFrom" => active_revision = None,
                    "numPr" if in_numpr => {
                        in_numpr = false;
                        if let (Some(p), Some(nid)) = (current_para.as_mut(), numpr_id.take()) {
                            p.props.list_ref = Some(ListRef {
                                num_id: nid,
                                ilvl: numpr_ilvl.take().unwrap_or(0),
                            });
                        }
                    }
                    "tcPr" if !table_stack.is_empty() && current_para.is_none() => {
                        if let Some(st) = table_stack.last_mut() {
                            st.in_tcpr = false;
                        }
                    }
                    "tc" if !table_stack.is_empty() && current_para.is_none() => {
                        if let Some(st) = table_stack.last_mut()
                            && let Some(mut cell) = st.cur_cell.take()
                        {
                            if cell.blocks.is_empty() {
                                let pid = doc.alloc_node_id();
                                doc.paragraphs
                                    .insert(pid, Paragraph::new(pid, ParagraphProps::default()));
                                cell.blocks.push(Block::Paragraph(pid));
                            }
                            if let Some(row) = st.cur_row.as_mut() {
                                row.cells.push(cell);
                            }
                        }
                    }
                    "tr" if !table_stack.is_empty() && current_para.is_none() => {
                        if let Some(st) = table_stack.last_mut()
                            && let Some(row) = st.cur_row.take()
                        {
                            st.rows.push(row);
                        }
                    }
                    "tbl" if !table_stack.is_empty() && current_para.is_none() => {
                        if let Some(st) = table_stack.pop() {
                            let tid = st.id;
                            let tbl = st.props.into_table(tid, st.grid_cols, st.rows);
                            doc.tables.insert(tid, tbl);
                            if let Some(parent_tbl) = table_stack.last_mut()
                                && let Some(parent_cell) = parent_tbl.cur_cell.as_mut()
                            {
                                parent_cell.blocks.push(Block::Table(tid));
                            } else {
                                current_blocks.push(Block::Table(tid));
                            }
                        }
                    }
                    "rPr" if in_rpr => in_rpr = false,
                    "rPrChange" => {
                        in_old_rpr = false;
                        in_rpr = current_run.is_some();
                    }
                    "r" if current_run.is_some() => {
                        current_run = None;
                        format_change = None;
                        in_rpr = false;
                        in_t = false;
                        in_instr = false;
                        after_note_mark = false;
                    }
                    "hyperlink" => {
                        if let (Some((lid, target, tooltip, start)), Some(p)) =
                            (active_hyperlink.take(), current_para.as_mut())
                        {
                            let end = p.logical_len();
                            if end > start {
                                p.hyperlinks.push(HyperlinkSpan {
                                    id: lid,
                                    target,
                                    tooltip,
                                    start_offset: start,
                                    end_offset: end,
                                });
                            }
                        }
                    }
                    "sectPr" if in_ppr_sectpr => in_ppr_sectpr = false,
                    "sectPr" if in_body_sectpr => {
                        in_body_sectpr = false;
                        if !current_blocks.is_empty() {
                            doc.sections.push(Section {
                                props: std::mem::take(&mut pending_sect_props),
                                blocks: std::mem::take(&mut current_blocks),
                            });
                        }
                    }
                    "pPr" if in_ppr => in_ppr = false,
                    "p" if current_para.is_some() => {
                        if let Some(mut p) = current_para.take() {
                            p.normalize_runs();
                            let pid = p.id;
                            doc.paragraphs.insert(pid, p);
                            if let Some(st) = table_stack.last_mut()
                                && let Some(cell) = st.cur_cell.as_mut()
                            {
                                cell.blocks.push(Block::Paragraph(pid));
                            } else {
                                current_blocks.push(Block::Paragraph(pid));
                                if let Some(sp) = para_sect_props.take() {
                                    doc.sections.push(Section {
                                        props: sp,
                                        blocks: std::mem::take(&mut current_blocks),
                                    });
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(OoxmlError::Xml(e.to_string())),
            _ => {}
        }
        buf.clear();
    }

    if !current_blocks.is_empty() {
        doc.sections.push(Section {
            props: pending_sect_props,
            blocks: current_blocks,
        });
    }

    for aligned in &aligned_floats {
        aligned.resolve(doc);
    }
    Ok(())
}

fn apply_field_char(
    e: &BytesStart<'_>,
    fields: &mut Vec<OpenField>,
    p: &mut Paragraph,
    props: &RunProps,
    revision: Option<&RunRevision>,
) {
    match attr_val(e, "fldCharType").as_deref() {
        Some("begin") => fields.push(OpenField::new(p, String::new(), false)),
        Some("separate") => {
            if let Some(field) = fields.last_mut() {
                let code = std::mem::take(&mut field.code);
                *field = OpenField::new(p, code, true);
            }
        }
        Some("end") => {
            if let Some(mut field) = fields.pop() {
                if !field.in_result {
                    field = OpenField::new(p, field.code, true);
                }
                field.close(p, props, revision);
            }
        }
        _ => {}
    }
}

/// A comment whose text is filled in from `comments.xml` later.
fn anchored_comment(id: u32, start: (NodeId, usize), end: (NodeId, usize)) -> Comment {
    Comment {
        id,
        parent_id: None,
        author: String::new(),
        timestamp: String::new(),
        text: String::new(),
        resolved: false,
        start_para: start.0,
        start_offset: start.1,
        end_para: end.0,
        end_offset: end.1,
    }
}

/// A drawing-like child of `w:r`, captured verbatim.
struct RunObject<'a> {
    raw: &'a str,
    props: &'a RunProps,
    revision: Option<&'a RunRevision>,
}

/// A float positioned by keyword (`wp:align`). Page geometry is only known once every section has
/// been read, so the offset is filled in at the end.
struct AlignedFloat {
    id: u32,
    align_h: Option<AnchorAlign>,
    align_v: Option<AnchorAlign>,
}

impl AlignedFloat {
    fn resolve(&self, doc: &mut Document) {
        let Some(fl) = doc.floats.get(&self.id) else {
            return;
        };
        let section = doc
            .find_paragraph_location(fl.anchor_para)
            .map_or(0, |loc| loc.0);
        let Some(props) = doc.sections.get(section).map(|s| &s.props) else {
            return;
        };
        let place = |align: AnchorAlign, room: Twip, size: Twip| match align {
            AnchorAlign::Start => Twip::ZERO,
            AnchorAlign::Center => Twip((room.0 - size.0) / 2),
            AnchorAlign::End => room - size,
        };
        let room_h = match fl.rel_h {
            AnchorRelH::Page => props.page_width,
            AnchorRelH::Margin | AnchorRelH::Column => props.content_width(),
        };
        let x = self.align_h.map(|a| place(a, room_h, fl.width));
        let y = match fl.rel_v {
            AnchorRelV::Page => self.align_v.map(|a| place(a, props.page_height, fl.height)),
            AnchorRelV::Margin => self
                .align_v
                .map(|a| place(a, props.content_height(), fl.height)),
            AnchorRelV::Paragraph => self.align_v.map(|_| Twip::ZERO),
        };
        if let Some(fl) = doc.floats.get_mut(&self.id) {
            fl.x_offset = x.unwrap_or(fl.x_offset);
            fl.y_offset = y.unwrap_or(fl.y_offset);
        }
    }
}

/// Converts a captured drawing into a picture or text box. Returns `false` when Kata has no model
/// for it and the caller must preserve the XML instead.
fn import_run_object(
    source: &RunObject<'_>,
    para: &mut Paragraph,
    rel_map: &BTreeMap<String, RawRelationship>,
    doc: &mut Document,
    limits: SecurityLimits,
    aligned: &mut Vec<AlignedFloat>,
) -> Result<bool, OoxmlError> {
    let Some(drawing) = parse_drawing(source.raw) else {
        return Ok(false);
    };
    let (width, height) = (drawing.width, drawing.height);
    let (content, anchor) = match (drawing.content, drawing.anchor) {
        (
            ParsedContent::Picture {
                rid,
                crop,
                shape_xml,
            },
            anchor,
        ) => {
            let media_id = rel_map
                .get(&rid)
                .and_then(|rel| media_name(&rel.target))
                .filter(|name| doc.media.contains_key(*name));
            let Some(media_id) = media_id.map(str::to_string) else {
                return Ok(false);
            };
            let Some(anchor) = anchor else {
                para.runs.push(Run {
                    props: source.props.clone(),
                    content: InlineKind::InlineImage {
                        media_id,
                        width,
                        height,
                        crop,
                        alt: drawing.alt,
                        transform: drawing.transform,
                    },
                    revision: source.revision.cloned(),
                    passthrough: shape_xml.map(|xml| UnknownXmlBag {
                        raw_children: vec![xml],
                        extra_attributes: Vec::new(),
                    }),
                });
                return Ok(true);
            };
            let content = FloatContent::Image {
                media_id,
                crop,
                alt: drawing.alt,
                transform: drawing.transform,
            };
            (content, anchor)
        }
        (
            ParsedContent::TextBox {
                content_xml,
                fill,
                border,
            },
            Some(anchor),
        ) => {
            let content = FloatContent::TextBox {
                blocks: parse_text_box_blocks(&content_xml, rel_map, doc, limits)?,
                rotation_deg: (drawing.transform.degrees().round() as i16) % 360,
                fill,
                border,
            };
            (content, anchor)
        }
        (ParsedContent::TextBox { .. }, None) => return Ok(false),
    };

    let id = doc.floats.keys().next_back().map_or(1, |last| last + 1);
    let ParsedAnchor {
        x_offset,
        y_offset,
        rel_h,
        rel_v,
        align_h,
        align_v,
        wrap_mode,
    } = anchor;
    doc.floats.insert(
        id,
        FloatingObject {
            id,
            anchor_para: para.id,
            x_offset,
            y_offset,
            width: width.to_twip().max(Twip(1)),
            height: height.to_twip().max(Twip(1)),
            wrap_mode,
            rel_h,
            rel_v,
            content,
        },
    );
    if align_h.is_some() || align_v.is_some() {
        aligned.push(AlignedFloat {
            id,
            align_h,
            align_v,
        });
    }
    Ok(true)
}

fn parse_text_box_blocks(
    content_xml: &str,
    rel_map: &BTreeMap<String, RawRelationship>,
    doc: &mut Document,
    limits: SecurityLimits,
) -> Result<Vec<Block>, OoxmlError> {
    let wrapped = format!("<w:body>{content_xml}</w:body>");
    parse_blocks(wrapped.as_bytes(), rel_map, doc, limits, true)
}

/// Parses content that is not part of the body: a text box, header, footer or note.
pub(crate) fn parse_blocks(
    xml: &[u8],
    rel_map: &BTreeMap<String, RawRelationship>,
    doc: &mut Document,
    limits: SecurityLimits,
    in_text_box: bool,
) -> Result<Vec<Block>, OoxmlError> {
    let body = std::mem::take(&mut doc.sections);
    let parsed = parse_document_xml(xml, rel_map, doc, limits, in_text_box);
    let inner = std::mem::replace(&mut doc.sections, body);
    parsed?;
    let mut blocks: Vec<Block> = inner.into_iter().flat_map(|s| s.blocks).collect();
    if blocks.is_empty() {
        let pid = doc.alloc_node_id();
        doc.paragraphs
            .insert(pid, Paragraph::new(pid, ParagraphProps::default()));
        blocks.push(Block::Paragraph(pid));
    }
    Ok(blocks)
}

fn apply_ppr_element(e: &BytesStart<'_>, ppr: &mut ParagraphProps) {
    let name = local_name(e.name().as_ref());
    match name.as_str() {
        "pStyle" => ppr.style_id = attr_val(e, "val"),
        "jc" => {
            ppr.alignment = match attr_val(e, "val").as_deref() {
                Some("center") => Some(Alignment::Center),
                Some("right" | "end") => Some(Alignment::Right),
                Some("both") => Some(Alignment::Justify),
                Some("distribute") => Some(Alignment::Distributed),
                Some("left" | "start") => Some(Alignment::Left),
                _ => ppr.alignment,
            };
        }
        "ind" => {
            if let Some(v) = attr_val(e, "left")
                .or_else(|| attr_val(e, "start"))
                .and_then(|s| s.parse::<i32>().ok())
            {
                ppr.indent_left = Some(Twip(v));
            }
            if let Some(v) = attr_val(e, "right")
                .or_else(|| attr_val(e, "end"))
                .and_then(|s| s.parse::<i32>().ok())
            {
                ppr.indent_right = Some(Twip(v));
            }
            if let Some(v) = attr_val(e, "firstLine").and_then(|s| s.parse::<i32>().ok()) {
                ppr.first_line_indent = Some(Twip(v));
            } else if let Some(v) = attr_val(e, "hanging").and_then(|s| s.parse::<i32>().ok()) {
                ppr.first_line_indent = Some(Twip(-v));
            }
        }
        "spacing" => {
            if let Some(v) = attr_val(e, "before").and_then(|s| s.parse::<i32>().ok()) {
                ppr.space_before = Some(Twip(v));
            }
            if let Some(v) = attr_val(e, "after").and_then(|s| s.parse::<i32>().ok()) {
                ppr.space_after = Some(Twip(v));
            }
            if let Some(line) = attr_val(e, "line").and_then(|s| s.parse::<i32>().ok()) {
                ppr.line_spacing = match attr_val(e, "lineRule").as_deref() {
                    Some("exact") => Some(LineSpacing::Exact(Twip(line))),
                    Some("atLeast") => Some(LineSpacing::AtLeast(Twip(line))),
                    _ => Some(LineSpacing::Auto(Line240(line))),
                };
            }
        }
        "widowControl" => ppr.widow_control = Some(parse_bool_attr(e)),
        "keepLines" => ppr.keep_lines = Some(parse_bool_attr(e)),
        "keepNext" => ppr.keep_next = Some(parse_bool_attr(e)),
        "pageBreakBefore" => ppr.page_break_before = Some(parse_bool_attr(e)),
        "contextualSpacing" => ppr.contextual_spacing = Some(parse_bool_attr(e)),
        "bidi" => ppr.bidi = Some(parse_bool_attr(e)),
        "outlineLvl" => {
            if let Some(v) = attr_val(e, "val").and_then(|s| s.parse::<u8>().ok()) {
                ppr.outline_level = Some(v);
            }
        }
        "tab" => {
            if let Some(pos) = attr_val(e, "pos").and_then(|s| s.parse::<i32>().ok()) {
                let alignment = match attr_val(e, "val").as_deref() {
                    Some("center") => TabAlignment::Center,
                    Some("right" | "end") => TabAlignment::Right,
                    Some("decimal") => TabAlignment::Decimal,
                    Some("bar") => TabAlignment::Bar,
                    Some("clear") => TabAlignment::Clear,
                    _ => TabAlignment::Left,
                };
                let leader = match attr_val(e, "leader").as_deref() {
                    Some("dot") => TabLeader::Dot,
                    Some("hyphen") => TabLeader::Hyphen,
                    Some("underscore") => TabLeader::Underscore,
                    Some("middleDot") => TabLeader::MiddleDot,
                    _ => TabLeader::None,
                };
                ppr.tabs.push(TabStop {
                    position: Twip(pos),
                    alignment,
                    leader,
                });
            }
        }
        "shd" => {
            ppr.shading = parse_shading(e);
        }
        _ => {}
    }
}

fn read_page_color(e: &BytesStart<'_>, doc: &mut Document) {
    let color = attr_val(e, "color").and_then(|hex| Color::from_hex(&hex));
    // Word shows it only when the settings say so.
    if let (Some(shown), Some(color)) = (&mut doc.settings.page_color, color) {
        *shown = color;
    }
}

/// The text that `&name;` stands for.
pub(crate) fn decode_entity(name: &str) -> String {
    let code = |digits: &str, radix| u32::from_str_radix(digits, radix).ok();
    let c = match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => name
            .strip_prefix("#x")
            .map(|hex| code(hex, 16))
            .or_else(|| name.strip_prefix('#').map(|dec| code(dec, 10)))
            .flatten()
            .and_then(char::from_u32),
    };
    c.map(String::from).unwrap_or_default()
}

pub(crate) fn apply_rpr_element(e: &BytesStart<'_>, rpr: &mut RunProps) {
    let name = local_name(e.name().as_ref());
    match name.as_str() {
        "rStyle" => rpr.char_style = attr_val(e, "val"),
        "rFonts" => {
            if let Some(theme) = attr_val(e, "asciiTheme").or_else(|| attr_val(e, "hAnsiTheme")) {
                if theme.starts_with("major") {
                    rpr.font = Some(FontRef::Theme(ThemeFontSlot::MajorAscii));
                } else {
                    rpr.font = Some(FontRef::Theme(ThemeFontSlot::MinorAscii));
                }
            } else if let Some(face) = attr_val(e, "ascii").or_else(|| attr_val(e, "hAnsi")) {
                rpr.font = Some(FontRef::Direct(face));
            }
        }
        "sz" => {
            if let Some(v) = attr_val(e, "val").and_then(|s| s.parse::<u16>().ok()) {
                rpr.size = Some(HalfPt(v));
            }
        }
        "b" => rpr.bold = parse_toggle_attr(e),
        "i" => rpr.italic = parse_toggle_attr(e),
        "strike" => rpr.strike = parse_toggle_attr(e),
        "dstrike" => rpr.double_strike = parse_toggle_attr(e),
        "caps" => rpr.all_caps = parse_toggle_attr(e),
        "spacing" => {
            rpr.spacing = attr_val(e, "val")
                .and_then(|s| s.parse::<i32>().ok())
                .map(|v| Twip(v.clamp(-31_680, 31_680)));
        }
        "smallCaps" => rpr.small_caps = parse_toggle_attr(e),
        "vanish" => rpr.vanish = parse_toggle_attr(e),
        "u" => {
            rpr.underline = Some(match attr_val(e, "val").as_deref() {
                Some("none") => UnderlineStyle::None,
                Some("double") => UnderlineStyle::Double,
                Some("thick") => UnderlineStyle::Thick,
                Some("dotted") => UnderlineStyle::Dotted,
                Some("dash" | "dashed") => UnderlineStyle::Dashed,
                Some("wave") => UnderlineStyle::Wave,
                _ => UnderlineStyle::Single,
            });
            if let Some(c) = attr_val(e, "color").and_then(|h| Color::from_hex(&h)) {
                rpr.underline_color = Some(ColorValue::Rgb(c));
            }
        }
        "color" => {
            if let Some(tc) = attr_val(e, "themeColor") {
                let slot = parse_theme_color_slot(&tc);
                let tint = attr_val(e, "themeTint").and_then(|h| u8::from_str_radix(&h, 16).ok());
                let shade = attr_val(e, "themeShade").and_then(|h| u8::from_str_radix(&h, 16).ok());
                if let Some(s) = slot {
                    rpr.color = Some(ColorValue::Theme {
                        slot: s,
                        tint,
                        shade,
                    });
                }
            } else if let Some(val) = attr_val(e, "val") {
                if val == "auto" {
                    rpr.color = Some(ColorValue::Auto);
                } else if let Some(c) = Color::from_hex(&val) {
                    rpr.color = Some(ColorValue::Rgb(c));
                }
            }
        }
        "highlight" => {
            if let Some(v) = attr_val(e, "val") {
                rpr.highlight = highlight_name_to_color(&v);
            }
        }
        "vertAlign" => {
            rpr.vertical_align = Some(match attr_val(e, "val").as_deref() {
                Some("superscript") => VerticalAlign::Superscript,
                Some("subscript") => VerticalAlign::Subscript,
                _ => VerticalAlign::Baseline,
            });
        }
        "lang" => rpr.lang = attr_val(e, "val"),
        _ => {}
    }
}

fn apply_sectpr_element(
    e: &BytesStart<'_>,
    sp: &mut SectionProps,
    rel_map: &BTreeMap<String, RawRelationship>,
) {
    let name = local_name(e.name().as_ref());
    match name.as_str() {
        "headerReference" | "footerReference" => stories::apply_reference(e, rel_map, sp),
        "pgSz" => {
            if let Some(w) = attr_val(e, "w").and_then(|s| s.parse::<i32>().ok()) {
                sp.page_width = Twip(w.max(720));
            }
            if let Some(h) = attr_val(e, "h").and_then(|s| s.parse::<i32>().ok()) {
                sp.page_height = Twip(h.max(720));
            }
            if attr_val(e, "orient").as_deref() == Some("landscape") {
                sp.orientation = Orientation::Landscape;
            }
        }
        "pgMar" => {
            if let Some(v) = attr_val(e, "top").and_then(|s| s.parse::<i32>().ok()) {
                sp.margin_top = Twip(v.max(0));
            }
            if let Some(v) = attr_val(e, "bottom").and_then(|s| s.parse::<i32>().ok()) {
                sp.margin_bottom = Twip(v.max(0));
            }
            if let Some(v) = attr_val(e, "left").and_then(|s| s.parse::<i32>().ok()) {
                sp.margin_left = Twip(v.max(0));
            }
            if let Some(v) = attr_val(e, "right").and_then(|s| s.parse::<i32>().ok()) {
                sp.margin_right = Twip(v.max(0));
            }
            if let Some(v) = attr_val(e, "gutter").and_then(|s| s.parse::<i32>().ok()) {
                sp.gutter = Twip(v.max(0));
            }
            if let Some(v) = attr_val(e, "header").and_then(|s| s.parse::<i32>().ok()) {
                sp.header_distance = Twip(v.max(0));
            }
            if let Some(v) = attr_val(e, "footer").and_then(|s| s.parse::<i32>().ok()) {
                sp.footer_distance = Twip(v.max(0));
            }
        }
        "type" => {
            sp.break_type = match attr_val(e, "val").as_deref() {
                Some("continuous") => SectionBreakType::Continuous,
                Some("evenPage") => SectionBreakType::EvenPage,
                Some("oddPage") => SectionBreakType::OddPage,
                _ => SectionBreakType::NextPage,
            };
        }
        "pgNumType" => {
            sp.page_number_start = attr_val(e, "start").and_then(|s| s.parse().ok());
            sp.page_number_format = attr_val(e, "fmt")
                .and_then(|name| NumFmt::from_word_name(&name))
                .unwrap_or_default();
        }
        "lnNumType" => {
            let every = attr_val(e, "countBy").and_then(|s| s.parse().ok());
            sp.line_numbers = every.filter(|n| *n > 0).map(|every| LineNumbers {
                every,
                restart: match attr_val(e, "restart").as_deref() {
                    Some("newSection") => LineNumberRestart::Section,
                    Some("continuous") => LineNumberRestart::Continuous,
                    _ => LineNumberRestart::Page,
                },
            });
        }
        "titlePg" => sp.different_first_page = parse_bool_attr(e),
        "cols" => {
            if let Some(n) = attr_val(e, "num").and_then(|s| s.parse::<u16>().ok()) {
                sp.columns = n.max(1);
            }
            if let Some(space) = attr_val(e, "space").and_then(|s| s.parse::<i32>().ok()) {
                sp.column_spacing = Twip(space.max(0));
            }
            sp.column_separator =
                matches!(attr_val(e, "sep").as_deref(), Some("1" | "true" | "on"));
        }
        _ => {}
    }
}

pub(crate) fn parse_theme_color_slot(name: &str) -> Option<ThemeColorSlot> {
    match name {
        "dark1" | "dk1" => Some(ThemeColorSlot::Dark1),
        "light1" | "lt1" => Some(ThemeColorSlot::Light1),
        "dark2" | "dk2" => Some(ThemeColorSlot::Dark2),
        "light2" | "lt2" => Some(ThemeColorSlot::Light2),
        "accent1" => Some(ThemeColorSlot::Accent1),
        "accent2" => Some(ThemeColorSlot::Accent2),
        "accent3" => Some(ThemeColorSlot::Accent3),
        "accent4" => Some(ThemeColorSlot::Accent4),
        "accent5" => Some(ThemeColorSlot::Accent5),
        "accent6" => Some(ThemeColorSlot::Accent6),
        "hyperlink" | "hlink" => Some(ThemeColorSlot::Hyperlink),
        "followedHyperlink" | "folHlink" => Some(ThemeColorSlot::FollowedHyperlink),
        _ => None,
    }
}

fn highlight_name_to_color(name: &str) -> Option<Color> {
    match name {
        "yellow" => Some(Color::rgb(255, 255, 0)),
        "green" => Some(Color::rgb(0, 255, 0)),
        "cyan" => Some(Color::rgb(0, 255, 255)),
        "magenta" => Some(Color::rgb(255, 0, 255)),
        "blue" => Some(Color::rgb(0, 0, 255)),
        "red" => Some(Color::rgb(255, 0, 0)),
        "lightGray" => Some(Color::rgb(192, 192, 192)),
        "darkGray" => Some(Color::rgb(128, 128, 128)),
        _ => None,
    }
}

#[allow(dead_code)]
fn _emu_keep_import(_: Emu) {}
