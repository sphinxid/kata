use std::fmt::Write as _;

use kata_model::{
    Block, DocOp, Document, InlineKind, Paragraph, ParagraphProps, Run, RunProps, ToggleProp,
    Transaction, UnderlineStyle,
};

/// Safely imports sanitized HTML (stripping `<script>`, `<style>`, and unsafe attributes)
/// into a Kata `Document` (`TC-IO-003`, `TC-FUZZ-003`).
pub fn import_html(html: &str) -> Document {
    let mut doc = Document::new_empty();
    let mut ops = Vec::new();
    let mut para_count = 0_usize;

    let mut cur_props = ParagraphProps::default();
    let mut cur_runs: Vec<Run> = Vec::new();
    let mut bold = 0_usize;
    let mut italic = 0_usize;
    let mut underline = 0_usize;
    let mut skip_depth = 0_usize;

    let flush = |doc: &mut Document,
                 ops: &mut Vec<DocOp>,
                 para_count: &mut usize,
                 props: &mut ParagraphProps,
                 runs: &mut Vec<Run>| {
        if runs.is_empty() && *para_count > 0 {
            return;
        }
        let taken_props = std::mem::take(props);
        let taken_runs = std::mem::take(runs);
        if *para_count == 0 {
            let p0 = doc.first_paragraph_id();
            ops.push(DocOp::SetParagraphProps {
                para: p0,
                props: taken_props,
            });
            ops.push(DocOp::ReplaceRuns {
                para: p0,
                runs: taken_runs,
            });
        } else {
            let pid = doc.alloc_node_id();
            ops.push(DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: *para_count,
                paragraph: Paragraph {
                    id: pid,
                    props: taken_props,
                    runs: taken_runs,
                    hyperlinks: Vec::new(),
                    passthrough: None,
                },
            });
        }
        *para_count += 1;
    };

    // Lightweight, panic-free streaming tokenizer safe against arbitrary fuzzed HTML (`TC-FUZZ-003`)
    let bytes = html.as_bytes();
    let mut i = 0_usize;
    let mut text_buf = String::new();

    while i < bytes.len() {
        if bytes[i] == b'<' {
            if !text_buf.is_empty() && skip_depth == 0 {
                let decoded = decode_html_entities(&text_buf);
                if !decoded.is_empty() {
                    let rpr = make_rpr(bold > 0, italic > 0, underline > 0);
                    cur_runs.push(Run::text(decoded, rpr));
                }
            }
            text_buf.clear();

            // Scan until closing '>'
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() && bytes[end] != b'>' {
                end += 1;
            }
            let tag_raw = &html[start..end.min(html.len())];
            i = if end < bytes.len() {
                end + 1
            } else {
                bytes.len()
            };

            let trimmed = tag_raw.trim();
            if trimmed.starts_with('!') || trimmed.starts_with('?') {
                continue;
            }
            let is_close = trimmed.starts_with('/');
            let name_part = trimmed.trim_start_matches('/').trim_end_matches('/');
            let tag_name = name_part
                .split(|c: char| c.is_whitespace() || c == '/')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();

            match tag_name.as_str() {
                "script" | "style" | "head" => {
                    if is_close {
                        skip_depth = skip_depth.saturating_sub(1);
                    } else {
                        skip_depth = skip_depth.saturating_add(1);
                    }
                }
                _ if skip_depth > 0 => {}
                "b" | "strong" => {
                    if is_close {
                        bold = bold.saturating_sub(1);
                    } else {
                        bold += 1;
                    }
                }
                "i" | "em" => {
                    if is_close {
                        italic = italic.saturating_sub(1);
                    } else {
                        italic += 1;
                    }
                }
                "u" => {
                    if is_close {
                        underline = underline.saturating_sub(1);
                    } else {
                        underline += 1;
                    }
                }
                "br" => cur_runs.push(Run::soft_break(make_rpr(
                    bold > 0,
                    italic > 0,
                    underline > 0,
                ))),
                "h1" | "h2" | "h3" | "p" | "div" | "li" => {
                    if is_close {
                        flush(
                            &mut doc,
                            &mut ops,
                            &mut para_count,
                            &mut cur_props,
                            &mut cur_runs,
                        );
                    } else {
                        if !cur_runs.is_empty() {
                            flush(
                                &mut doc,
                                &mut ops,
                                &mut para_count,
                                &mut cur_props,
                                &mut cur_runs,
                            );
                        }
                        cur_props.style_id = match tag_name.as_str() {
                            "h1" => Some("Heading1".to_string()),
                            "h2" => Some("Heading2".to_string()),
                            "h3" => Some("Heading3".to_string()),
                            _ => None,
                        };
                    }
                }
                _ => {}
            }
        } else {
            let ch = html[i..].chars().next().unwrap();
            text_buf.push(ch);
            i += ch.len_utf8();
        }
    }

    if !text_buf.is_empty() && skip_depth == 0 {
        let decoded = decode_html_entities(&text_buf);
        if !decoded.is_empty() {
            cur_runs.push(Run::text(
                decoded,
                make_rpr(bold > 0, italic > 0, underline > 0),
            ));
        }
    }
    if !cur_runs.is_empty() {
        flush(
            &mut doc,
            &mut ops,
            &mut para_count,
            &mut cur_props,
            &mut cur_runs,
        );
    }

    if !ops.is_empty() {
        let _ = doc.apply(Transaction::new("import html", ops));
    }
    doc
}

/// Exports a Kata `Document` to clean semantic HTML.
pub fn export_html(doc: &Document) -> String {
    let mut out = String::from("<!DOCTYPE html>\n<html><body>\n");
    for sec in &doc.sections {
        for blk in &sec.blocks {
            if let Block::Paragraph(pid) = blk
                && let Some(p) = doc.paragraph(*pid)
            {
                let tag = match p.props.style_id.as_deref() {
                    Some("Heading1" | "Title") => "h1",
                    Some("Heading2") => "h2",
                    Some("Heading3") => "h3",
                    _ => "p",
                };
                out.push('<');
                out.push_str(tag);
                out.push('>');
                for run in &p.runs {
                    let rpr = doc.resolve_run_props(*pid, &run.props);
                    let bold = rpr.as_ref().is_some_and(|r| r.bold);
                    let italic = rpr.as_ref().is_some_and(|r| r.italic);
                    let underline = rpr
                        .as_ref()
                        .is_some_and(|r| r.underline != UnderlineStyle::None);
                    match &run.content {
                        InlineKind::Text(s) => {
                            if bold {
                                out.push_str("<strong>");
                            }
                            if italic {
                                out.push_str("<em>");
                            }
                            if underline {
                                out.push_str("<u>");
                            }
                            out.push_str(&escape_html(s));
                            if underline {
                                out.push_str("</u>");
                            }
                            if italic {
                                out.push_str("</em>");
                            }
                            if bold {
                                out.push_str("</strong>");
                            }
                        }
                        InlineKind::SoftBreak => out.push_str("<br/>"),
                        InlineKind::Tab => out.push_str("&#9;"),
                        InlineKind::PageBreak | InlineKind::ColumnBreak => {
                            out.push_str("<hr/>");
                        }
                        InlineKind::Field { cached_result, .. } => {
                            out.push_str(&escape_html(cached_result));
                        }
                        InlineKind::InlineImage { .. } => {}
                        InlineKind::FootnoteRef(id) | InlineKind::EndnoteRef(id) => {
                            let _ = write!(out, "<sup>[{id}]</sup>");
                        }
                        InlineKind::Math { expr, .. } => {
                            out.push_str("<span class=\"math\">");
                            out.push_str(&escape_html(&expr.to_linear()));
                            out.push_str("</span>");
                        }
                    }
                }
                out.push_str("</");
                out.push_str(tag);
                out.push_str(">\n");
            }
        }
    }
    out.push_str("</body></html>\n");
    out
}

fn make_rpr(bold: bool, italic: bool, underline: bool) -> RunProps {
    RunProps {
        bold: if bold {
            ToggleProp::ToggleOn
        } else {
            ToggleProp::Inherit
        },
        italic: if italic {
            ToggleProp::ToggleOn
        } else {
            ToggleProp::Inherit
        },
        underline: if underline {
            Some(UnderlineStyle::Single)
        } else {
            None
        },
        ..RunProps::default()
    }
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}
