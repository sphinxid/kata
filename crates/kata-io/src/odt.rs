use std::fmt::Write as _;
use std::io::{Cursor, Read, Write};

use kata_model::{
    Block, DocOp, Document, InlineKind, Paragraph, ParagraphProps, Run, RunProps, ToggleProp,
    Transaction,
};
use quick_xml::Reader;
use quick_xml::events::Event;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::IoError;

const ODT_MIME: &str = "application/vnd.oasis.opendocument.text";

/// Exports a Kata `Document` into a valid `OpenDocument` Text (`.odt`) ZIP package.
pub fn export_odt_bytes(doc: &Document) -> Result<Vec<u8>, IoError> {
    let mut cursor = Cursor::new(Vec::new());
    let mut zip = ZipWriter::new(&mut cursor);

    // ODF 1.3 requires `mimetype` to be the first entry, stored uncompressed
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("mimetype", stored)
        .map_err(|e| IoError::Format(e.to_string()))?;
    zip.write_all(ODT_MIME.as_bytes())?;

    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let manifest = r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3">
  <manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.text"/>
  <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
</manifest:manifest>
"#;
    zip.start_file("META-INF/manifest.xml", deflated)
        .map_err(|e| IoError::Format(e.to_string()))?;
    zip.write_all(manifest.as_bytes())?;

    let content_xml = serialize_odt_content(doc);
    zip.start_file("content.xml", deflated)
        .map_err(|e| IoError::Format(e.to_string()))?;
    zip.write_all(content_xml.as_bytes())?;

    zip.finish().map_err(|e| IoError::Format(e.to_string()))?;
    Ok(cursor.into_inner())
}

fn serialize_odt_content(doc: &Document) -> String {
    let mut out = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
  xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
  xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
  xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
  xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0"
  office:version="1.3">
  <office:automatic-styles>
    <style:style style:name="T_B" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style>
    <style:style style:name="T_I" style:family="text"><style:text-properties fo:font-style="italic"/></style:style>
    <style:style style:name="T_BI" style:family="text"><style:text-properties fo:font-weight="bold" fo:font-style="italic"/></style:style>
  </office:automatic-styles>
  <office:body>
    <office:text>
"#,
    );

    for sec in &doc.sections {
        for blk in &sec.blocks {
            match blk {
                Block::Paragraph(pid) => {
                    if let Some(p) = doc.paragraph(*pid) {
                        write_odt_para(doc, p, &mut out);
                    }
                }
                Block::Table(tid) => {
                    if let Some(tbl) = doc.tables.get(tid) {
                        out.push_str("      <table:table>\n");
                        for row in &tbl.rows {
                            out.push_str("        <table:table-row>\n");
                            for cell in &row.cells {
                                out.push_str("          <table:table-cell>");
                                for cblk in &cell.blocks {
                                    if let Block::Paragraph(cpid) = cblk
                                        && let Some(cp) = doc.paragraph(*cpid)
                                    {
                                        write_odt_para(doc, cp, &mut out);
                                    }
                                }
                                out.push_str("</table:table-cell>\n");
                            }
                            out.push_str("        </table:table-row>\n");
                        }
                        out.push_str("      </table:table>\n");
                    }
                }
            }
        }
    }

    out.push_str("    </office:text>\n  </office:body>\n</office:document-content>\n");
    out
}

fn write_odt_para(doc: &Document, p: &Paragraph, out: &mut String) {
    let heading_level = match p.props.style_id.as_deref() {
        Some("Heading1") => Some(1),
        Some("Heading2") => Some(2),
        Some("Heading3") => Some(3),
        Some("Heading4") => Some(4),
        Some("Heading5") => Some(5),
        Some("Heading6") => Some(6),
        _ => None,
    };

    if let Some(lvl) = heading_level {
        let _ = write!(out, r#"      <text:h text:outline-level="{lvl}">"#);
    } else {
        out.push_str("      <text:p>");
    }

    for run in &p.runs {
        let rpr = doc.resolve_run_props(p.id, &run.props);
        let bold = rpr.as_ref().is_some_and(|r| r.bold);
        let italic = rpr.as_ref().is_some_and(|r| r.italic);
        let style_name = match (bold, italic) {
            (true, true) => Some("T_BI"),
            (true, false) => Some("T_B"),
            (false, true) => Some("T_I"),
            (false, false) => None,
        };
        if let Some(sn) = style_name {
            let _ = write!(out, r#"<text:span text:style-name="{sn}">"#);
        }
        match &run.content {
            InlineKind::Text(s) => out.push_str(&escape_xml(s)),
            InlineKind::Tab => out.push_str("<text:tab/>"),
            InlineKind::SoftBreak => out.push_str("<text:line-break/>"),
            InlineKind::Field { cached_result, .. } => out.push_str(&escape_xml(cached_result)),
            InlineKind::Math { expr, .. } => out.push_str(&escape_xml(&expr.to_linear())),
            InlineKind::PageBreak
            | InlineKind::ColumnBreak
            | InlineKind::InlineImage { .. }
            | InlineKind::FootnoteRef(_)
            | InlineKind::EndnoteRef(_) => {}
        }
        if style_name.is_some() {
            out.push_str("</text:span>");
        }
    }

    if heading_level.is_some() {
        out.push_str("</text:h>\n");
    } else {
        out.push_str("</text:p>\n");
    }
}

/// Imports an `OpenDocument` Text (`.odt`) ZIP package into a Kata `Document`.
pub fn import_odt_bytes(bytes: &[u8]) -> Result<Document, IoError> {
    let cursor = Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor).map_err(|e| IoError::Format(e.to_string()))?;
    let mut content_xml = String::new();
    {
        let mut entry = archive
            .by_name("content.xml")
            .map_err(|e| IoError::Format(format!("missing content.xml: {e}")))?;
        if entry.size() > 64 * 1024 * 1024 {
            return Err(IoError::Format("content.xml exceeds 64 MB limit".into()));
        }
        entry.read_to_string(&mut content_xml)?;
    }

    let mut doc = Document::new_empty();
    let mut parsed_paras: Vec<(ParagraphProps, Vec<Run>)> = Vec::new();
    let mut reader = Reader::from_str(&content_xml);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();

    let mut in_para = false;
    let mut cur_ppr = ParagraphProps::default();
    let mut cur_runs: Vec<Run> = Vec::new();
    let mut span_bold = false;
    let mut span_italic = false;

    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let name = local(e.name().as_ref());
                match name.as_str() {
                    "p" | "h" => {
                        in_para = true;
                        cur_ppr = ParagraphProps::default();
                        cur_runs.clear();
                        if name == "h" {
                            let lvl = attr(e, "outline-level")
                                .and_then(|s| s.parse::<u8>().ok())
                                .unwrap_or(1)
                                .clamp(1, 6);
                            cur_ppr.style_id = Some(format!("Heading{lvl}"));
                        }
                    }
                    "span" if in_para => {
                        if let Some(sn) = attr(e, "style-name") {
                            span_bold = sn == "T_B" || sn == "T_BI";
                            span_italic = sn == "T_I" || sn == "T_BI";
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(ref e)) if in_para => {
                let name = local(e.name().as_ref());
                if name == "tab" {
                    cur_runs.push(Run::tab(RunProps::default()));
                } else if name == "line-break" {
                    cur_runs.push(Run::soft_break(RunProps::default()));
                } else if name == "s" {
                    let count = attr(e, "c")
                        .and_then(|s| s.parse::<usize>().ok())
                        .unwrap_or(1)
                        .min(64);
                    cur_runs.push(Run::text(" ".repeat(count), RunProps::default()));
                }
            }
            Ok(Event::Text(ref e)) if in_para => {
                let txt = e.as_ref();
                if !txt.is_empty() {
                    let rpr = RunProps {
                        bold: if span_bold {
                            ToggleProp::ToggleOn
                        } else {
                            ToggleProp::Inherit
                        },
                        italic: if span_italic {
                            ToggleProp::ToggleOn
                        } else {
                            ToggleProp::Inherit
                        },
                        ..RunProps::default()
                    };
                    cur_runs.push(Run::text(txt, rpr));
                }
            }
            Ok(Event::GeneralRef(ref e)) if in_para => {
                let decoded = match e.as_ref() {
                    "amp" => "&",
                    "lt" => "<",
                    "gt" => ">",
                    "quot" => "\"",
                    "apos" => "'",
                    _ => "",
                };
                if !decoded.is_empty() {
                    cur_runs.push(Run::text(decoded, RunProps::default()));
                }
            }
            Ok(Event::End(ref e)) => {
                let name = local(e.name().as_ref());
                if name == "span" {
                    span_bold = false;
                    span_italic = false;
                } else if (name == "p" || name == "h") && in_para {
                    in_para = false;
                    parsed_paras
                        .push((std::mem::take(&mut cur_ppr), std::mem::take(&mut cur_runs)));
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(IoError::Format(format!("ODT XML error: {e}"))),
            _ => {}
        }
    }

    let mut ops = Vec::new();
    for (idx, (ppr, runs)) in parsed_paras.into_iter().enumerate() {
        let pid = if idx == 0 {
            let id = doc.first_paragraph_id();
            ops.push(DocOp::SetParagraphProps {
                para: id,
                props: ppr,
            });
            id
        } else {
            let id = doc.alloc_node_id();
            ops.push(DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: idx,
                paragraph: Paragraph::new(id, ppr),
            });
            id
        };
        if !runs.is_empty() {
            ops.push(DocOp::ReplaceRuns { para: pid, runs });
        }
    }
    if !ops.is_empty() {
        let _ = doc.apply(Transaction::new("Import ODT", ops));
    }
    Ok(doc)
}

fn local(raw: &str) -> String {
    raw.rsplit(':').next().unwrap_or(raw).to_string()
}

fn attr(e: &quick_xml::events::BytesStart<'_>, key: &str) -> Option<String> {
    for a in e.attributes().flatten() {
        if local(a.key.as_ref()) == key {
            return Some(a.value.into_owned());
        }
    }
    None
}

fn escape_xml(s: &str) -> String {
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
