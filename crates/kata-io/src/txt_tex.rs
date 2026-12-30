use std::fmt::Write as _;

use kata_model::{
    DocOp, Document, InlineKind, Paragraph, ParagraphProps, Run, RunProps, Selection, Transaction,
};

/// Imports a plain-text (`.txt`) file into a multi-paragraph `Document`.
pub fn import_plain_text(text: &str) -> Document {
    let mut doc = Document::new_empty();
    let normalized = text.replace("\r\n", "\n");
    let mut lines = normalized.split('\n');
    let first_pid = doc.first_paragraph_id();
    let mut ops = Vec::new();
    if let Some(first) = lines.next()
        && !first.is_empty()
    {
        ops.push(DocOp::ReplaceRuns {
            para: first_pid,
            runs: vec![Run::text(first.to_string(), RunProps::default())],
        });
    }
    for (block_idx, line) in (1_usize..).zip(lines) {
        let pid = doc.alloc_node_id();
        let para = if line.is_empty() {
            Paragraph::new(pid, ParagraphProps::default())
        } else {
            Paragraph::with_text(pid, line, ParagraphProps::default())
        };
        ops.push(DocOp::InsertParagraph {
            section_idx: 0,
            block_idx,
            paragraph: para,
        });
    }
    if !ops.is_empty() {
        let _ = doc.apply(Transaction::new("Import Plain Text", ops));
    }
    doc.selection = Selection::caret(kata_model::DocPos::body(first_pid, 0));
    doc
}

/// Exports a `Document` as UTF-8 plain text (`.txt`).
pub fn export_plain_text(doc: &Document) -> String {
    let mut out = String::new();
    for (idx, pid) in doc.ordered_paragraph_ids().into_iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        if let Some(p) = doc.paragraph(pid) {
            out.push_str(&p.plain_text());
        }
    }
    out
}

/// Exports a `Document` to clean LaTeX (`.tex`) matching Wordcraft/Pandoc conventions
/// (sections from Heading styles, bold/italic/underline, lists, inline/display math).
pub fn export_latex(doc: &Document) -> String {
    let mut out = String::new();
    out.push_str("\\documentclass[11pt]{article}\n");
    out.push_str("\\usepackage[utf8]{inputenc}\n");
    out.push_str("\\usepackage{amsmath,amssymb}\n");
    out.push_str("\\usepackage[normalem]{ulem}\n");
    out.push_str("\\begin{document}\n\n");

    let mut in_itemize = false;
    let mut in_enumerate = false;

    for pid in doc.ordered_paragraph_ids() {
        let Some(p) = doc.paragraph(pid) else {
            continue;
        };
        let list_num = p.props.list_ref.map(|lr| lr.num_id);
        match list_num {
            Some(1) => {
                if in_enumerate {
                    out.push_str("\\end{enumerate}\n\n");
                    in_enumerate = false;
                }
                if !in_itemize {
                    out.push_str("\\begin{itemize}\n");
                    in_itemize = true;
                }
            }
            Some(_) => {
                if in_itemize {
                    out.push_str("\\end{itemize}\n\n");
                    in_itemize = false;
                }
                if !in_enumerate {
                    out.push_str("\\begin{enumerate}\n");
                    in_enumerate = true;
                }
            }
            None => {
                if in_itemize {
                    out.push_str("\\end{itemize}\n\n");
                    in_itemize = false;
                }
                if in_enumerate {
                    out.push_str("\\end{enumerate}\n\n");
                    in_enumerate = false;
                }
            }
        }

        let mut body = String::new();
        for run in &p.runs {
            let resolved = doc.resolve_run_props(pid, &run.props);
            let bold = resolved.as_ref().is_some_and(|r| r.bold);
            let italic = resolved.as_ref().is_some_and(|r| r.italic);
            let underline = resolved
                .as_ref()
                .is_some_and(|r| r.underline != kata_model::UnderlineStyle::None);

            match &run.content {
                InlineKind::Text(s) => {
                    let mut frag = escape_latex(s);
                    if underline {
                        frag = format!("\\uline{{{frag}}}");
                    }
                    if italic {
                        frag = format!("\\textit{{{frag}}}");
                    }
                    if bold {
                        frag = format!("\\textbf{{{frag}}}");
                    }
                    body.push_str(&frag);
                }
                InlineKind::SoftBreak => body.push_str("\\\\\n"),
                InlineKind::PageBreak => body.push_str("\\newpage\n"),
                InlineKind::Tab => body.push_str("\\quad "),
                InlineKind::Math { expr, display, .. } => {
                    let linear = expr.to_linear();
                    if *display {
                        let _ = write!(body, "\n\\[{linear}\\]\n");
                    } else {
                        let _ = write!(body, "${linear}$");
                    }
                }
                InlineKind::Field { cached_result, .. } => {
                    body.push_str(&escape_latex(cached_result));
                }
                _ => {}
            }
        }

        if list_num.is_some() {
            let _ = writeln!(out, "  \\item {body}");
        } else {
            let style = p.props.style_id.as_deref().unwrap_or("Normal");
            match style {
                "Title" => {
                    let _ = write!(out, "\\section*{{{body}}}\n\n");
                }
                "Heading1" => {
                    let _ = write!(out, "\\section{{{body}}}\n\n");
                }
                "Heading2" => {
                    let _ = write!(out, "\\subsection{{{body}}}\n\n");
                }
                "Heading3" => {
                    let _ = write!(out, "\\subsubsection{{{body}}}\n\n");
                }
                _ => {
                    if !body.is_empty() {
                        out.push_str(&body);
                        out.push_str("\n\n");
                    }
                }
            }
        }
    }

    if in_itemize {
        out.push_str("\\end{itemize}\n\n");
    }
    if in_enumerate {
        out.push_str("\\end{enumerate}\n\n");
    }
    out.push_str("\\end{document}\n");
    out
}

fn escape_latex(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\textbackslash{}"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '$' => out.push_str("\\$"),
            '&' => out.push_str("\\&"),
            '#' => out.push_str("\\#"),
            '%' => out.push_str("\\%"),
            '_' => out.push_str("\\_"),
            '^' => out.push_str("\\textasciicircum{}"),
            '~' => out.push_str("\\textasciitilde{}"),
            _ => out.push(ch),
        }
    }
    out
}
