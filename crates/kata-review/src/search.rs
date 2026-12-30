use kata_model::{DocOp, Document, RunProps, ToggleProp, Transaction};
use kata_primitives::{Color, NodeId};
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
    /// Text must have all formats set here.
    pub format: Option<RunProps>,
    /// Text must be in a paragraph of this style or have it as character style.
    pub style: Option<String>,
    /// Only the match that begins here.
    pub only: Option<(NodeId, usize)>,
}

impl FindOptions {
    fn asks_for_format(&self) -> bool {
        self.format.is_some() || self.style.is_some()
    }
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
        return Ok(formatted_places(doc, opts));
    }
    let re = compile_search_regex(query, opts)?;
    let mut matches = Vec::new();

    for (&pid, p) in &doc.paragraphs {
        let text = p.plain_text();
        for m in re.find_iter(&text) {
            if m.is_empty() || !fits(doc, pid, m.start(), m.end(), opts) {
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

/// Whether the whole text has the wanted format, not only its start.
fn fits(doc: &Document, pid: NodeId, start: usize, end: usize, opts: &FindOptions) -> bool {
    if opts.only.is_some_and(|only| only != (pid, start)) {
        return false;
    }
    if !matches_format_filter(doc, pid, start, opts) {
        return false;
    }
    if !opts.asks_for_format() {
        return true;
    }
    let Some(p) = doc.paragraph(pid) else {
        return false;
    };
    let mut at = 0;
    p.runs.iter().all(|run| {
        let from = at;
        at += run.logical_len();
        at <= start || from >= end || run_fits(doc, p, &run.props, opts)
    })
}

fn run_fits(doc: &Document, p: &kata_model::Paragraph, run: &RunProps, opts: &FindOptions) -> bool {
    if let Some(style) = &opts.style {
        let own = p.props.style_id.as_deref().unwrap_or("Normal");
        if own != style && run.char_style.as_ref() != Some(style) {
            return false;
        }
    }
    let Some(want) = &opts.format else {
        return true;
    };
    let Some(has) = doc.resolve_run_props(p.id, run) else {
        return false;
    };
    let switch = |want: ToggleProp, has: bool| match want {
        ToggleProp::Inherit => true,
        ToggleProp::ToggleOn => has,
        ToggleProp::ForceOff => !has,
    };
    let color = |want: &Option<kata_model::ColorValue>, has: Color| {
        want.as_ref()
            .is_none_or(|c| c.resolve(&doc.theme, Color::BLACK) == has)
    };
    want.font
        .as_ref()
        .is_none_or(|f| f.resolve(&doc.theme).eq_ignore_ascii_case(&has.font_family))
        && want.size.is_none_or(|s| s == has.size)
        && want.underline.is_none_or(|u| u == has.underline)
        && want.vertical_align.is_none_or(|v| v == has.vertical_align)
        && want.spacing.is_none_or(|v| v == has.spacing)
        && want.scale.is_none_or(|v| v == has.scale)
        && want.raise.is_none_or(|v| v == has.raise)
        && want.emphasis.is_none_or(|v| v == has.emphasis)
        && want.highlight.is_none_or(|h| Some(h) == has.highlight)
        && color(&want.color, has.color)
        && color(&want.underline_color, has.underline_color)
        && [
            (want.bold, has.bold),
            (want.italic, has.italic),
            (want.strike, has.strike),
            (want.double_strike, has.double_strike),
            (want.small_caps, has.small_caps),
            (want.all_caps, has.all_caps),
            (want.vanish, has.vanish),
            (want.emboss, has.emboss),
            (want.engrave, has.engrave),
            (want.outline, has.outline),
            (want.shadow, has.shadow),
        ]
        .into_iter()
        .all(|(want, has)| switch(want, has))
}

/// All text that has the wanted format, neighbouring runs taken together.
fn formatted_places(doc: &Document, opts: &FindOptions) -> Vec<SearchMatch> {
    let mut found: Vec<SearchMatch> = Vec::new();
    if !opts.asks_for_format() {
        return found;
    }
    for (&paragraph, p) in &doc.paragraphs {
        let text = p.plain_text();
        let mut start = 0;
        for run in &p.runs {
            let end = start + run.logical_len();
            let is_text = matches!(run.content, kata_model::InlineKind::Text(_));
            if is_text && end > start && run_fits(doc, p, &run.props, opts) {
                match found.last_mut() {
                    Some(last) if last.paragraph == paragraph && last.end == start => {
                        last.end = end;
                    }
                    _ => found.push(SearchMatch {
                        paragraph,
                        start,
                        end,
                        matched_text: String::new(),
                    }),
                }
            }
            start = end;
        }
        for place in found.iter_mut().filter(|m| m.paragraph == paragraph) {
            place.matched_text = text.get(place.start..place.end).unwrap_or("").to_string();
        }
    }
    found.retain(|m| opts.only.is_none_or(|only| only == (m.paragraph, m.start)));
    found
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

/// Changes only the look of what was found, or replaces text that was found by its look alone.
fn format_all(
    doc: &mut Document,
    query: &str,
    replacement: Option<&str>,
    opts: &FindOptions,
    delta: Option<&RunProps>,
) -> Result<usize, ReviewError> {
    let found = find_all_with_options(doc, query, opts)?;
    let mut ops = Vec::new();
    for m in found.iter().rev() {
        let (para, start, end) = (m.paragraph, m.start, m.end);
        if let Some(text) = replacement {
            let props = doc.paragraph(para).map(|p| p.run_props_at(end));
            let mut props = props.unwrap_or_default();
            if let Some(delta) = delta {
                props.apply_delta(delta);
            }
            ops.push(DocOp::DeleteRange { para, start, end });
            if !text.is_empty() {
                ops.push(DocOp::InsertText {
                    para,
                    offset: start,
                    text: text.to_string(),
                    props,
                });
            }
        } else if let Some(delta) = delta {
            ops.push(DocOp::FormatRange {
                para,
                start,
                end,
                delta: delta.clone(),
            });
        }
    }
    if !ops.is_empty() {
        doc.apply(Transaction::new("Replace All", ops))
            .map_err(|e| ReviewError::Model(e.to_string()))?;
    }
    Ok(found.len())
}

/// Performs an atomic single-transaction Replace All across all stories with format & wildcard capture support (`TC-REV-006`).
pub fn replace_all(
    doc: &mut Document,
    query: &str,
    replacement: Option<&str>,
    opts: &FindOptions,
    replace_format_delta: Option<&RunProps>,
) -> Result<usize, ReviewError> {
    let Some(replacement) = replacement.filter(|_| !query.is_empty()) else {
        return format_all(doc, query, replacement, opts, replace_format_delta);
    };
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
            if m.is_empty() || !fits(doc, pid, m.start(), m.end(), opts) {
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
