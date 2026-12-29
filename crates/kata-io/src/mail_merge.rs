use std::collections::BTreeMap;

use kata_model::{Block, Document, InlineKind, Section, SectionBreakType};

use crate::IoError;

/// Single data record (column name -> value) for Mail Merge.
pub type MergeRecord = BTreeMap<String, String>;

/// Parses a RFC-4180 CSV string (first line = headers) into `Vec<MergeRecord>`.
pub fn parse_csv_records(csv: &str) -> Vec<MergeRecord> {
    let mut lines = csv.lines().filter(|l| !l.trim().is_empty());
    let Some(header_line) = lines.next() else {
        return Vec::new();
    };
    let headers = split_csv_row(header_line);
    let mut records = Vec::new();
    for line in lines {
        let cols = split_csv_row(line);
        let mut rec = MergeRecord::new();
        for (i, h) in headers.iter().enumerate() {
            rec.insert(
                h.trim().to_string(),
                cols.get(i).cloned().unwrap_or_default(),
            );
        }
        records.push(rec);
    }
    records
}

fn split_csv_row(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if in_quotes {
            if ch == '"' {
                if chars.get(i + 1) == Some(&'"') {
                    cur.push('"');
                    i += 2;
                    continue;
                }
                in_quotes = false;
            } else {
                cur.push(ch);
            }
        } else if ch == '"' {
            in_quotes = true;
        } else if ch == ',' {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
        i += 1;
    }
    out.push(cur);
    out
}

/// Parses a JSON array of flat objects (`[{"Name": "Alice", "Amount": "$100"}, ...]`) into `Vec<MergeRecord>`.
pub fn parse_json_records(json: &str) -> Result<Vec<MergeRecord>, IoError> {
    let val: serde_json::Value =
        serde_json::from_str(json).map_err(|e| IoError::Format(format!("invalid JSON: {e}")))?;
    let Some(arr) = val.as_array() else {
        return Err(IoError::Format(
            "mail merge JSON must be an array of objects".into(),
        ));
    };
    let mut records = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            return Err(IoError::Format(
                "mail merge record must be a JSON object".into(),
            ));
        };
        let mut rec = MergeRecord::new();
        for (k, v) in obj {
            let s = match v {
                serde_json::Value::String(st) => st.clone(),
                serde_json::Value::Null => String::new(),
                other => other.to_string(),
            };
            rec.insert(k.clone(), s);
        }
        records.push(rec);
    }
    Ok(records)
}

/// Produces one merged `Document` per data record by replacing `MERGEFIELD <name>` fields
/// and `{{name}}` placeholders across all paragraphs (body, tables, headers, footers).
pub fn mail_merge_records(template: &Document, records: &[MergeRecord]) -> Vec<Document> {
    records
        .iter()
        .map(|rec| apply_merge_record(template, rec))
        .collect()
}

/// Combines all merged records into a single multi-section `Document` (each record starts on a new page).
pub fn mail_merge_combined(template: &Document, records: &[MergeRecord]) -> Document {
    if records.is_empty() {
        return template.clone();
    }
    let merged_docs = mail_merge_records(template, records);
    let mut combined = merged_docs[0].clone();
    for extra in merged_docs.into_iter().skip(1) {
        let mut id_map = BTreeMap::new();
        for (old_pid, p) in &extra.paragraphs {
            let new_pid = combined.alloc_node_id();
            let mut np = p.clone();
            np.id = new_pid;
            combined.paragraphs.insert(new_pid, np);
            id_map.insert(*old_pid, new_pid);
        }
        for (old_tid, t) in &extra.tables {
            let new_tid = combined.alloc_node_id();
            id_map.insert(*old_tid, new_tid);
            let mut nt = t.clone();
            nt.id = new_tid;
            combined.tables.insert(new_tid, nt);
        }
        // Remap block references inside copied tables
        for new_tid in extra.tables.keys().filter_map(|k| id_map.get(k).copied()) {
            if let Some(tbl) = combined.tables.get_mut(&new_tid) {
                for row in &mut tbl.rows {
                    for cell in &mut row.cells {
                        for blk in &mut cell.blocks {
                            match blk {
                                Block::Paragraph(id) | Block::Table(id) => {
                                    if let Some(mapped) = id_map.get(id) {
                                        *id = *mapped;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        for (si, sec) in extra.sections.iter().enumerate() {
            let mut props = sec.props.clone();
            if si == 0 {
                props.break_type = SectionBreakType::NextPage;
            }
            let blocks = sec
                .blocks
                .iter()
                .map(|blk| match blk {
                    Block::Paragraph(id) => {
                        Block::Paragraph(id_map.get(id).copied().unwrap_or(*id))
                    }
                    Block::Table(id) => Block::Table(id_map.get(id).copied().unwrap_or(*id)),
                })
                .collect();
            combined.sections.push(Section { props, blocks });
        }
    }
    combined
}

fn apply_merge_record(template: &Document, record: &MergeRecord) -> Document {
    let mut doc = template.clone();
    for para in doc.paragraphs.values_mut() {
        for run in &mut para.runs {
            match &mut run.content {
                InlineKind::Field {
                    code,
                    cached_result,
                } => {
                    let trimmed = code.trim();
                    if trimmed.len() >= 11 && trimmed[..11].eq_ignore_ascii_case("MERGEFIELD ") {
                        let key = trimmed[11..]
                            .split_whitespace()
                            .next()
                            .unwrap_or("")
                            .trim_matches('"');
                        if let Some(val) = record.get(key) {
                            cached_result.clone_from(val);
                        }
                    }
                }
                InlineKind::Text(s) => {
                    for (k, v) in record {
                        let needle = format!("{{{{{k}}}}}");
                        if s.contains(&needle) {
                            *s = s.replace(&needle, v);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    doc
}
