use kata_model::{
    Block, DocPos, Document, MarkupDisplayMode, Paragraph, ParagraphProps, RevisionKind,
    RevisionMeta, Run, RunProps, RunRevision, Section, Selection,
};

/// Compares `original` and `revised` documents structurally (paragraph-by-paragraph with word-level
/// LCS diff) and produces a merged Track Changes `Document`.
///
/// Guarantees:
/// - `Accept All` on the result matches `revised` plain text.
/// - `Reject All` on the result matches `original` plain text.
pub fn compare_documents(original: &Document, revised: &Document, author: &str) -> Document {
    let mut out = Document::new_empty();
    out.styles = revised.styles.clone();
    out.theme = revised.theme.clone();
    out.settings = revised.settings.clone();
    out.markup_mode = MarkupDisplayMode::AllMarkup;
    out.sections.clear();
    out.paragraphs.clear();

    let orig_paras = collect_body_paragraphs(original);
    let rev_paras = collect_body_paragraphs(revised);

    let max_len = orig_paras.len().max(rev_paras.len());
    let mut sec_blocks = Vec::new();
    let mut rev_id = 1_u32;

    for idx in 0..max_len {
        let pid = out.alloc_node_id();
        let props = rev_paras
            .get(idx)
            .or_else(|| orig_paras.get(idx))
            .map_or_else(ParagraphProps::default, |p| p.props.clone());

        let mut runs = Vec::new();
        match (orig_paras.get(idx), rev_paras.get(idx)) {
            (Some(op), Some(rp)) => {
                let old_tokens = tokenize_with_ws(&op.plain_text());
                let new_tokens = tokenize_with_ws(&rp.plain_text());
                let ops = lcs_diff(&old_tokens, &new_tokens);
                for op_item in ops {
                    match op_item {
                        DiffOp::Equal(s) => {
                            if !s.is_empty() {
                                runs.push(Run::text(s, RunProps::default()));
                            }
                        }
                        DiffOp::Delete(s) => {
                            if !s.is_empty() {
                                let mut r = Run::text(s, RunProps::default());
                                r.revision = Some(RunRevision {
                                    kind: RevisionKind::Delete,
                                    meta: RevisionMeta {
                                        id: rev_id,
                                        author: author.to_string(),
                                        timestamp: "2026-01-01T00:00:00Z".to_string(),
                                    },
                                    prev_props: None,
                                });
                                rev_id += 1;
                                runs.push(r);
                            }
                        }
                        DiffOp::Insert(s) => {
                            if !s.is_empty() {
                                let mut r = Run::text(s, RunProps::default());
                                r.revision = Some(RunRevision {
                                    kind: RevisionKind::Insert,
                                    meta: RevisionMeta {
                                        id: rev_id,
                                        author: author.to_string(),
                                        timestamp: "2026-01-01T00:00:00Z".to_string(),
                                    },
                                    prev_props: None,
                                });
                                rev_id += 1;
                                runs.push(r);
                            }
                        }
                    }
                }
            }
            (Some(op), None) => {
                let txt = op.plain_text();
                if !txt.is_empty() {
                    let mut r = Run::text(txt, RunProps::default());
                    r.revision = Some(RunRevision {
                        kind: RevisionKind::Delete,
                        meta: RevisionMeta {
                            id: rev_id,
                            author: author.to_string(),
                            timestamp: "2026-01-01T00:00:00Z".to_string(),
                        },
                        prev_props: None,
                    });
                    rev_id += 1;
                    runs.push(r);
                }
            }
            (None, Some(rp)) => {
                let txt = rp.plain_text();
                if !txt.is_empty() {
                    let mut r = Run::text(txt, RunProps::default());
                    r.revision = Some(RunRevision {
                        kind: RevisionKind::Insert,
                        meta: RevisionMeta {
                            id: rev_id,
                            author: author.to_string(),
                            timestamp: "2026-01-01T00:00:00Z".to_string(),
                        },
                        prev_props: None,
                    });
                    rev_id += 1;
                    runs.push(r);
                }
            }
            (None, None) => {}
        }

        out.paragraphs.insert(
            pid,
            Paragraph {
                id: pid,
                props,
                runs,
                hyperlinks: Vec::new(),
                passthrough: None,
            },
        );
        sec_blocks.push(Block::Paragraph(pid));
    }

    if sec_blocks.is_empty() {
        let pid = out.alloc_node_id();
        out.paragraphs
            .insert(pid, Paragraph::new(pid, ParagraphProps::default()));
        sec_blocks.push(Block::Paragraph(pid));
    }

    let sec_props = revised
        .sections
        .first()
        .map(|s| s.props.clone())
        .unwrap_or_default();
    out.sections.push(Section {
        props: sec_props,
        blocks: sec_blocks,
    });
    let first_pid = out.first_paragraph_id();
    out.selection = Selection::caret(DocPos::body(first_pid, 0));
    out.next_revision_id = rev_id;
    out
}

fn collect_body_paragraphs(doc: &Document) -> Vec<&Paragraph> {
    let mut out = Vec::new();
    for sec in &doc.sections {
        for blk in &sec.blocks {
            if let Block::Paragraph(pid) = blk
                && let Some(p) = doc.paragraph(*pid)
            {
                out.push(p);
            }
        }
    }
    out
}

/// Splits text into alternating word and whitespace tokens so exact spaces survive reconstruction.
fn tokenize_with_ws(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_ws: Option<bool> = None;
    for ch in text.chars() {
        let ws = ch.is_whitespace();
        if in_ws.is_some_and(|prev| prev != ws) {
            tokens.push(std::mem::take(&mut cur));
        }
        cur.push(ch);
        in_ws = Some(ws);
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

enum DiffOp {
    Equal(String),
    Delete(String),
    Insert(String),
}

fn lcs_diff(a: &[String], b: &[String]) -> Vec<DiffOp> {
    let n = a.len();
    let m = b.len();
    let mut dp = vec![vec![0_usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            if a[i] == b[j] {
                dp[i][j] = dp[i + 1][j + 1] + 1;
            } else {
                dp[i][j] = dp[i + 1][j].max(dp[i][j + 1]);
            }
        }
    }

    let mut raw: Vec<DiffOp> = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            push_merged(&mut raw, DiffOp::Equal(a[i].clone()));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            push_merged(&mut raw, DiffOp::Delete(a[i].clone()));
            i += 1;
        } else {
            push_merged(&mut raw, DiffOp::Insert(b[j].clone()));
            j += 1;
        }
    }
    while i < n {
        push_merged(&mut raw, DiffOp::Delete(a[i].clone()));
        i += 1;
    }
    while j < m {
        push_merged(&mut raw, DiffOp::Insert(b[j].clone()));
        j += 1;
    }
    raw
}

fn push_merged(out: &mut Vec<DiffOp>, item: DiffOp) {
    match (out.last_mut(), item) {
        (Some(DiffOp::Equal(prev)), DiffOp::Equal(s))
        | (Some(DiffOp::Delete(prev)), DiffOp::Delete(s))
        | (Some(DiffOp::Insert(prev)), DiffOp::Insert(s)) => prev.push_str(&s),
        (_, other) => out.push(other),
    }
}
