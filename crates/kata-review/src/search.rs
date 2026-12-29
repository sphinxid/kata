use kata_model::{DocOp, Document, RunProps, Transaction};
use kata_primitives::NodeId;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::ReviewError;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchMatch {
    pub paragraph: NodeId,
    pub start: usize,
    pub end: usize,
    pub matched_text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FindOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub use_wildcards: bool,
    pub use_regex: bool,
    pub required_bold: Option<bool>,
    pub required_italic: Option<bool>,
}

/// Translates Microsoft Word wildcard syntax (`<`, `>`, `@`, `?`, `*`, `(...)`, `[...]`, `{n,m}`)
/// into standard Rust regex syntax (`TC-REV-006`).
pub fn word_wildcard_to_regex(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len() * 2);
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0_usize;
    let mut in_bracket = false;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '\\' && i + 1 < chars.len() {
            out.push('\\');
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if in_bracket {
            if ch == ']' {
                in_bracket = false;
            }
            out.push(ch);
            i += 1;
            continue;
        }
        match ch {
            '[' => {
                in_bracket = true;
                out.push('[');
            }
            '<' | '>' => out.push_str(r"\b"),
            '@' => out.push('+'),
            '?' => out.push('.'),
            '*' => out.push_str(".*?"),
            '.' | '+' | '^' | '$' | '|' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
        i += 1;
    }
    out
}

/// Converts Word replacement backreferences (`\1`, `\2`, ...) to Rust regex replacement (`$1`, `$2`).
fn convert_word_replacement(rep: &str) -> String {
    let mut out = String::with_capacity(rep.len());
    let chars: Vec<char> = rep.chars().collect();
    let mut i = 0_usize;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
            out.push('$');
            out.push(chars[i + 1]);
            i += 2;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn compile_search_regex(query: &str, opts: &FindOptions) -> Result<Regex, ReviewError> {
    let mut core = if opts.use_wildcards {
        word_wildcard_to_regex(query)
    } else if opts.use_regex {
        query.to_string()
    } else {
        regex::escape(query)
    };
    if opts.whole_word && !opts.use_wildcards {
        core = format!(r"\b{core}\b");
    }
    let pattern = if opts.case_sensitive || opts.use_wildcards {
        core
    } else {
        format!("(?i){core}")
    };
    Ok(Regex::new(&pattern)?)
}

/// Searches across ALL paragraphs in the document (body, tables, headers, footers, footnotes — `TC-REV-006`).
pub fn find_all_with_options(
    doc: &Document,
    query: &str,
    opts: &FindOptions,
) -> Result<Vec<SearchMatch>, ReviewError> {
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let re = compile_search_regex(query, opts)?;
    let mut matches = Vec::new();

    for (&pid, p) in &doc.paragraphs {
        let text = p.plain_text();
        for m in re.find_iter(&text) {
            if !matches_format_filter(doc, pid, m.start(), opts) {
                continue;
            }
            matches.push(SearchMatch {
                paragraph: pid,
                start: m.start(),
                end: m.end(),
                matched_text: m.as_str().to_string(),
            });
        }
    }
    Ok(matches)
}

fn matches_format_filter(doc: &Document, pid: NodeId, offset: usize, opts: &FindOptions) -> bool {
    if opts.required_bold.is_none() && opts.required_italic.is_none() {
        return true;
    }
    let Some(p) = doc.paragraph(pid) else {
        return false;
    };
    let rpr = p.run_props_at(offset);
    let Some(resolved) = doc.resolve_run_props(pid, &rpr) else {
        return false;
    };
    if let Some(req_b) = opts.required_bold
        && resolved.bold != req_b
    {
        return false;
    }
    if let Some(req_i) = opts.required_italic
        && resolved.italic != req_i
    {
        return false;
    }
    true
}

/// Performs an atomic single-transaction Replace All across all stories with format & wildcard capture support (`TC-REV-006`).
pub fn replace_all(
    doc: &mut Document,
    query: &str,
    replacement: &str,
    opts: &FindOptions,
    replace_format_delta: Option<&RunProps>,
) -> Result<usize, ReviewError> {
    if query.is_empty() {
        return Ok(0);
    }
    let re = compile_search_regex(query, opts)?;
    let rep_template = if opts.use_wildcards {
        convert_word_replacement(replacement)
    } else {
        replacement.to_string()
    };

    let mut ops: Vec<DocOp> = Vec::new();
    let mut total_replaced = 0_usize;

    let para_ids: Vec<NodeId> = doc.paragraphs.keys().copied().collect();
    for pid in para_ids {
        let Some(p) = doc.paragraph(pid) else {
            continue;
        };
        let text = p.plain_text();
        let mut per_para: Vec<(usize, usize, String, RunProps)> = Vec::new();

        for caps in re.captures_iter(&text) {
            let m = caps.get(0).unwrap();
            if !matches_format_filter(doc, pid, m.start(), opts) {
                continue;
            }
            let replaced = if opts.use_wildcards || opts.use_regex {
                let mut buf = String::new();
                caps.expand(&rep_template, &mut buf);
                buf
            } else {
                replacement.to_string()
            };
            let mut new_props = p.run_props_at(m.start());
            if let Some(delta) = replace_format_delta {
                new_props.apply_delta(delta);
            }
            per_para.push((m.start(), m.end(), replaced, new_props));
        }

        // Emit ops in reverse offset order per paragraph so earlier byte offsets stay valid!
        for (start, end, rep_str, props) in per_para.into_iter().rev() {
            ops.push(DocOp::DeleteRange {
                para: pid,
                start,
                end,
            });
            if !rep_str.is_empty() {
                ops.push(DocOp::InsertText {
                    para: pid,
                    offset: start,
                    text: rep_str,
                    props,
                });
            }
            total_replaced += 1;
        }
    }

    if !ops.is_empty() {
        doc.apply(Transaction::new("Replace All", ops))
            .map_err(|e| ReviewError::Model(e.to_string()))?;
    }
    Ok(total_replaced)
}
