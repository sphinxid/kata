use std::fmt::Write as _;

use kata_model::{
    Block, DocOp, Document, InlineKind, Paragraph, ParagraphProps, Run, RunProps, ToggleProp,
    Transaction,
};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

/// Imports CommonMark/GFM Markdown into a clean Kata `Document` mapped to standard Word styles (`TC-IO-004`).
pub fn import_markdown(md: &str) -> Document {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    let parser = Parser::new_ext(md, opts);

    let mut doc = Document::new_empty();
    let mut ops = Vec::new();
    let mut para_count = 0_usize;

    let mut current_props = ParagraphProps::default();
    let mut current_runs: Vec<Run> = Vec::new();
    let mut current_links: Vec<(usize, usize, String)> = Vec::new();
    let mut bold_depth = 0_usize;
    let mut italic_depth = 0_usize;
    let mut strike_depth = 0_usize;
    let mut active_link: Option<(usize, String)> = None;
    let mut in_block = false;

    let flush_para = |doc: &mut Document,
                      ops: &mut Vec<DocOp>,
                      para_count: &mut usize,
                      props: &mut ParagraphProps,
                      runs: &mut Vec<Run>,
                      links: &mut Vec<(usize, usize, String)>| {
        let taken_props = std::mem::take(props);
        let taken_runs = std::mem::take(runs);
        let taken_links = std::mem::take(links);

        let target_id = if *para_count == 0 {
            let p0 = doc.first_paragraph_id();
            ops.push(DocOp::SetParagraphProps {
                para: p0,
                props: taken_props,
            });
            ops.push(DocOp::ReplaceRuns {
                para: p0,
                runs: taken_runs,
            });
            p0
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
            pid
        };

        for (idx, (start, end, target)) in taken_links.into_iter().enumerate() {
            if end > start {
                ops.push(DocOp::SetHyperlink {
                    para: target_id,
                    id: (idx as u32) + 1,
                    start,
                    end,
                    target,
                    tooltip: None,
                });
            }
        }
        *para_count += 1;
    };

    for event in parser {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                in_block = true;
                current_props = ParagraphProps {
                    style_id: Some(match level {
                        HeadingLevel::H1 => "Heading1".to_string(),
                        HeadingLevel::H2 => "Heading2".to_string(),
                        _ => "Heading3".to_string(),
                    }),
                    ..ParagraphProps::default()
                };
            }
            Event::End(TagEnd::Heading(_) | TagEnd::Paragraph) => {
                flush_para(
                    &mut doc,
                    &mut ops,
                    &mut para_count,
                    &mut current_props,
                    &mut current_runs,
                    &mut current_links,
                );
                in_block = false;
            }
            Event::Start(Tag::Paragraph) => {
                in_block = true;
                current_props = ParagraphProps::default();
            }
            Event::Start(Tag::Strong) => bold_depth += 1,
            Event::End(TagEnd::Strong) => bold_depth = bold_depth.saturating_sub(1),
            Event::Start(Tag::Emphasis) => italic_depth += 1,
            Event::End(TagEnd::Emphasis) => italic_depth = italic_depth.saturating_sub(1),
            Event::Start(Tag::Strikethrough) => strike_depth += 1,
            Event::End(TagEnd::Strikethrough) => strike_depth = strike_depth.saturating_sub(1),
            Event::Start(Tag::Link { dest_url, .. }) => {
                let start: usize = current_runs.iter().map(Run::logical_len).sum();
                active_link = Some((start, dest_url.to_string()));
            }
            Event::End(TagEnd::Link) => {
                if let Some((start, target)) = active_link.take() {
                    let end: usize = current_runs.iter().map(Run::logical_len).sum();
                    current_links.push((start, end, target));
                }
            }
            Event::Text(text) => {
                if !in_block {
                    in_block = true;
                }
                let mut rpr = RunProps::default();
                if bold_depth > 0 {
                    rpr.bold = ToggleProp::ToggleOn;
                }
                if italic_depth > 0 {
                    rpr.italic = ToggleProp::ToggleOn;
                }
                if strike_depth > 0 {
                    rpr.strike = ToggleProp::ToggleOn;
                }
                if active_link.is_some() {
                    rpr.char_style = Some("Hyperlink".to_string());
                }
                current_runs.push(Run::text(text.as_ref(), rpr));
            }
            Event::Code(code) => {
                let rpr = RunProps {
                    font: Some(kata_model::FontRef::Direct("Liberation Mono".to_string())),
                    ..RunProps::default()
                };
                current_runs.push(Run::text(code.as_ref(), rpr));
            }
            Event::SoftBreak => {
                current_runs.push(Run::text(" ", RunProps::default()));
            }
            Event::HardBreak => {
                current_runs.push(Run::soft_break(RunProps::default()));
            }
            _ => {}
        }
    }

    if !current_runs.is_empty() {
        flush_para(
            &mut doc,
            &mut ops,
            &mut para_count,
            &mut current_props,
            &mut current_runs,
            &mut current_links,
        );
    }

    if !ops.is_empty() {
        let _ = doc.apply(Transaction::new("import markdown", ops));
    }
    doc
}

/// Exports a Kata `Document` to clean GFM Markdown (`TC-IO-004`).
pub fn export_markdown(doc: &Document) -> String {
    let mut out = String::new();
    for sec in &doc.sections {
        for blk in &sec.blocks {
            if let Block::Paragraph(pid) = blk
                && let Some(p) = doc.paragraph(*pid)
            {
                if !out.is_empty() {
                    out.push_str("\n\n");
                }
                match p.props.style_id.as_deref() {
                    Some("Heading1" | "Title") => out.push_str("# "),
                    Some("Heading2") => out.push_str("## "),
                    Some("Heading3") => out.push_str("### "),
                    _ => {}
                }
                for run in &p.runs {
                    match &run.content {
                        InlineKind::Text(s) => {
                            let is_bold = run.props.bold == ToggleProp::ToggleOn;
                            let is_italic = run.props.italic == ToggleProp::ToggleOn;
                            let is_strike = run.props.strike == ToggleProp::ToggleOn;
                            if is_bold {
                                out.push_str("**");
                            }
                            if is_italic {
                                out.push('*');
                            }
                            if is_strike {
                                out.push_str("~~");
                            }
                            out.push_str(s);
                            if is_strike {
                                out.push_str("~~");
                            }
                            if is_italic {
                                out.push('*');
                            }
                            if is_bold {
                                out.push_str("**");
                            }
                        }
                        InlineKind::SoftBreak => out.push_str("  \n"),
                        InlineKind::Tab => out.push('\t'),
                        InlineKind::PageBreak | InlineKind::ColumnBreak => out.push_str("\n---\n"),
                        InlineKind::Field { cached_result, .. } => out.push_str(cached_result),
                        InlineKind::InlineImage { alt, .. } => {
                            out.push_str("![");
                            out.push_str(alt);
                            out.push_str("]()");
                        }
                        InlineKind::FootnoteRef(id) | InlineKind::EndnoteRef(id) => {
                            let _ = write!(out, "[^{id}]");
                        }
                        InlineKind::Math { expr, display } => {
                            if *display {
                                out.push_str("$$");
                                out.push_str(&expr.to_linear());
                                out.push_str("$$");
                            } else {
                                out.push('$');
                                out.push_str(&expr.to_linear());
                                out.push('$');
                            }
                        }
                    }
                }
            }
        }
    }
    out
}
