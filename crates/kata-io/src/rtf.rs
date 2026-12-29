use std::fmt::Write as _;

use kata_model::{
    Block, DocOp, Document, InlineKind, Paragraph, ParagraphProps, Run, RunProps, ToggleProp,
    Transaction, UnderlineStyle,
};

const MAX_RTF_DEPTH: usize = 64;
const MAX_RTF_CHARS: usize = 2_000_000;

#[derive(Clone, Default)]
struct RtfState {
    bold: bool,
    italic: bool,
    underline: bool,
    skip_destination: bool,
    uc_skip: usize,
}

impl RtfState {
    fn to_run_props(&self) -> RunProps {
        RunProps {
            bold: if self.bold {
                ToggleProp::ToggleOn
            } else {
                ToggleProp::Inherit
            },
            italic: if self.italic {
                ToggleProp::ToggleOn
            } else {
                ToggleProp::Inherit
            },
            underline: if self.underline {
                Some(UnderlineStyle::Single)
            } else {
                None
            },
            ..RunProps::default()
        }
    }
}

/// Imports an RTF document safely into a Kata `Document` (fuzz-hardened for `TC-FUZZ-003`).
pub fn import_rtf(input: &str) -> Document {
    let mut doc = Document::new_empty();
    let mut paragraphs_runs: Vec<Vec<Run>> = vec![Vec::new()];

    let mut stack: Vec<RtfState> = vec![RtfState {
        uc_skip: 1,
        ..RtfState::default()
    }];
    let bytes = input.as_bytes();
    let mut i = 0_usize;
    let mut emitted_chars = 0_usize;
    let mut pending_skip_fallback = 0_usize;

    let push_char = |runs: &mut Vec<Run>, ch: char, st: &RtfState| {
        if st.skip_destination {
            return;
        }
        let props = st.to_run_props();
        if let Some(last) = runs.last_mut()
            && last.props == props
            && let InlineKind::Text(s) = &mut last.content
        {
            s.push(ch);
            return;
        }
        runs.push(Run::text(ch.to_string(), props));
    };

    while i < bytes.len() && emitted_chars < MAX_RTF_CHARS {
        let b = bytes[i];
        match b {
            b'{' => {
                if stack.len() < MAX_RTF_DEPTH {
                    let top = stack.last().cloned().unwrap_or_default();
                    stack.push(top);
                }
                i += 1;
            }
            b'}' => {
                if stack.len() > 1 {
                    stack.pop();
                }
                i += 1;
            }
            b'\r' | b'\n' => {
                i += 1;
            }
            b'\\' => {
                i += 1;
                if i >= bytes.len() {
                    break;
                }
                let next = bytes[i];
                if next == b'*' {
                    if let Some(st) = stack.last_mut() {
                        st.skip_destination = true;
                    }
                    i += 1;
                } else if matches!(next, b'\\' | b'{' | b'}') {
                    if let Some(st) = stack.last()
                        && let Some(runs) = paragraphs_runs.last_mut()
                    {
                        push_char(runs, char::from(next), st);
                        emitted_chars += 1;
                    }
                    i += 1;
                } else if next == b'~' {
                    if let Some(st) = stack.last()
                        && let Some(runs) = paragraphs_runs.last_mut()
                    {
                        push_char(runs, '\u{00A0}', st);
                        emitted_chars += 1;
                    }
                    i += 1;
                } else if next == b'\'' {
                    // Hex escape \'hh
                    i += 1;
                    if i + 1 < bytes.len() {
                        if let Ok(hex_str) = std::str::from_utf8(&bytes[i..i + 2])
                            && let Ok(val) = u8::from_str_radix(hex_str, 16)
                        {
                            if pending_skip_fallback > 0 {
                                pending_skip_fallback -= 1;
                            } else if let Some(st) = stack.last()
                                && let Some(runs) = paragraphs_runs.last_mut()
                            {
                                push_char(runs, char::from(val), st);
                                emitted_chars += 1;
                            }
                        }
                        i += 2;
                    }
                } else if next.is_ascii_alphabetic() {
                    let word_start = i;
                    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    let word = std::str::from_utf8(&bytes[word_start..i]).unwrap_or("");
                    let mut sign = 1_i32;
                    if i < bytes.len() && bytes[i] == b'-' {
                        sign = -1;
                        i += 1;
                    }
                    let num_start = i;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                    let param: Option<i32> = if i > num_start {
                        std::str::from_utf8(&bytes[num_start..i])
                            .ok()
                            .and_then(|s| s.parse::<i32>().ok())
                            .map(|v| v.saturating_mul(sign))
                    } else {
                        None
                    };
                    if i < bytes.len() && bytes[i] == b' ' {
                        i += 1;
                    }
                    if let Some(st) = stack.last_mut() {
                        match word {
                            "fonttbl" | "colortbl" | "stylesheet" | "info" | "pict" | "header"
                            | "footer" | "listtable" | "listoverridetable" => {
                                st.skip_destination = true;
                            }
                            "b" => st.bold = param != Some(0),
                            "i" => st.italic = param != Some(0),
                            "ul" => st.underline = param != Some(0),
                            "ulnone" => st.underline = false,
                            "plain" => {
                                st.bold = false;
                                st.italic = false;
                                st.underline = false;
                            }
                            "uc" => {
                                st.uc_skip = param.unwrap_or(1).clamp(0, 8) as usize;
                            }
                            "par" if !st.skip_destination => {
                                paragraphs_runs.push(Vec::new());
                            }
                            "tab" if !st.skip_destination => {
                                if let Some(runs) = paragraphs_runs.last_mut() {
                                    runs.push(Run::tab(st.to_run_props()));
                                }
                            }
                            "line" if !st.skip_destination => {
                                if let Some(runs) = paragraphs_runs.last_mut() {
                                    runs.push(Run::soft_break(st.to_run_props()));
                                }
                            }
                            "u" if !st.skip_destination => {
                                if let Some(code) = param {
                                    let u16_val = if code < 0 {
                                        (code + 65536) as u32
                                    } else {
                                        code as u32
                                    };
                                    if let Some(ch) = char::from_u32(u16_val)
                                        && let Some(runs) = paragraphs_runs.last_mut()
                                    {
                                        push_char(runs, ch, st);
                                        emitted_chars += 1;
                                    }
                                    pending_skip_fallback = st.uc_skip;
                                }
                            }
                            _ => {}
                        }
                    }
                } else {
                    i += 1;
                }
            }
            _ => {
                let ch = if b < 0x80 {
                    i += 1;
                    char::from(b)
                } else {
                    let rest = &input[i..];
                    if let Some(c) = rest.chars().next() {
                        i += c.len_utf8();
                        c
                    } else {
                        i += 1;
                        '\u{FFFD}'
                    }
                };
                if pending_skip_fallback > 0 {
                    pending_skip_fallback -= 1;
                } else if let Some(st) = stack.last()
                    && let Some(runs) = paragraphs_runs.last_mut()
                {
                    push_char(runs, ch, st);
                    emitted_chars += 1;
                }
            }
        }
    }

    // Drop trailing empty paragraph produced by a terminal `\par`
    if paragraphs_runs.len() > 1 && paragraphs_runs.last().is_some_and(Vec::is_empty) {
        paragraphs_runs.pop();
    }

    let mut ops = Vec::new();
    for (idx, runs) in paragraphs_runs.into_iter().enumerate() {
        let pid = if idx == 0 {
            doc.first_paragraph_id()
        } else {
            let id = doc.alloc_node_id();
            ops.push(DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: idx,
                paragraph: Paragraph::new(id, ParagraphProps::default()),
            });
            id
        };
        if !runs.is_empty() {
            ops.push(DocOp::ReplaceRuns { para: pid, runs });
        }
    }
    if !ops.is_empty() {
        let _ = doc.apply(Transaction::new("Import RTF", ops));
    }
    doc
}

/// Exports a Kata `Document` to standard RTF 1.9 (`{\rtf1\ansi...}`).
pub fn export_rtf(doc: &Document) -> String {
    let mut out = String::from("{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0 Liberation Serif;}}\n");
    for sec in &doc.sections {
        for blk in &sec.blocks {
            if let Block::Paragraph(pid) = blk
                && let Some(p) = doc.paragraph(*pid)
            {
                for run in &p.runs {
                    let rpr = doc.resolve_run_props(*pid, &run.props);
                    let bold = rpr.as_ref().is_some_and(|r| r.bold);
                    let italic = rpr.as_ref().is_some_and(|r| r.italic);
                    let underline = rpr
                        .as_ref()
                        .is_some_and(|r| r.underline != UnderlineStyle::None);
                    let has_fmt = bold || italic || underline;
                    if has_fmt {
                        out.push('{');
                        if bold {
                            out.push_str("\\b");
                        }
                        if italic {
                            out.push_str("\\i");
                        }
                        if underline {
                            out.push_str("\\ul");
                        }
                        out.push(' ');
                    }
                    match &run.content {
                        InlineKind::Text(s) => write_rtf_escaped(s, &mut out),
                        InlineKind::Tab => out.push_str("\\tab "),
                        InlineKind::SoftBreak => out.push_str("\\line "),
                        InlineKind::PageBreak | InlineKind::ColumnBreak => out.push_str("\\page "),
                        InlineKind::Field { cached_result, .. } => {
                            write_rtf_escaped(cached_result, &mut out);
                        }
                        InlineKind::Math { expr, .. } => {
                            write_rtf_escaped(&expr.to_linear(), &mut out);
                        }
                        InlineKind::InlineImage { .. }
                        | InlineKind::FootnoteRef(_)
                        | InlineKind::EndnoteRef(_) => {}
                    }
                    if has_fmt {
                        out.push('}');
                    }
                }
                out.push_str("\\par\n");
            }
        }
    }
    out.push('}');
    out
}

fn write_rtf_escaped(s: &str, out: &mut String) {
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            c if c.is_ascii() => out.push(c),
            c => {
                let code = c as u32;
                if code <= 0xFFFF {
                    let signed = if code > 32767 {
                        (code as i32) - 65536
                    } else {
                        code as i32
                    };
                    let _ = write!(out, "\\u{signed}?");
                }
            }
        }
    }
}
