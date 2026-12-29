use std::collections::BTreeMap;

use kata_model::{DocOp, Document, InlineKind, Paragraph, Run, RunProps, Selection, Transaction};
use kata_primitives::NodeId;
use serde::{Deserialize, Serialize};

use crate::html::{export_html, import_html};

/// Microsoft Word's three core Paste modes (`TC-IO-003`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PasteMode {
    /// Preserve exact source run & paragraph formatting.
    KeepSource,
    /// Adopt destination run properties while keeping bold/italic emphasis.
    MergeFormatting,
    /// Strip all formatting and insert plain text only.
    KeepTextOnly,
}

/// Multi-format clipboard payload produced by Copy/Cut.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardBundle {
    pub internal_runs: Vec<Run>,
    pub html: String,
    pub plain_text: String,
    /// Bytes of the pictures in `internal_runs`, so they can be pasted into another document.
    #[serde(default)]
    pub media: BTreeMap<String, Vec<u8>>,
}

fn media_of(doc: &Document, runs: &[Run]) -> BTreeMap<String, Vec<u8>> {
    runs.iter()
        .filter_map(|run| match &run.content {
            InlineKind::InlineImage { media_id, .. } => doc.media.get_key_value(media_id),
            _ => None,
        })
        .map(|(id, bytes)| (id.clone(), bytes.clone()))
        .collect()
}

impl ClipboardBundle {
    /// Bundle holding a single picture.
    pub fn from_picture(item: InlineKind, media: BTreeMap<String, Vec<u8>>) -> Self {
        Self {
            internal_runs: vec![Run {
                props: RunProps::default(),
                content: item,
                revision: None,
                passthrough: None,
            }],
            html: String::new(),
            plain_text: String::new(),
            media,
        }
    }

    pub fn from_document_paragraph(doc: &Document, para: NodeId) -> Option<Self> {
        let p = doc.paragraph(para)?;
        let media = media_of(doc, &p.runs);
        let mut mini = Document::new_empty();
        mini.media.clone_from(&media);
        let p0 = mini.first_paragraph_id();
        let _ = mini.apply(Transaction::new(
            "copy",
            vec![
                DocOp::SetParagraphProps {
                    para: p0,
                    props: p.props.clone(),
                },
                DocOp::ReplaceRuns {
                    para: p0,
                    runs: p.runs.clone(),
                },
            ],
        ));
        Some(Self {
            internal_runs: p.runs.clone(),
            html: export_html(&mini),
            plain_text: p.plain_text(),
            media,
        })
    }

    /// Extracts an exact single-paragraph or multi-paragraph selection into a multi-format clipboard bundle.
    pub fn from_selection(doc: &Document, sel: Selection) -> Option<Self> {
        if sel.is_collapsed() {
            return Self::from_document_paragraph(doc, sel.head.paragraph);
        }
        let ids = doc.all_editable_paragraph_ids();
        let ia = ids.iter().position(|&id| id == sel.anchor.paragraph)?;
        let ih = ids.iter().position(|&id| id == sel.head.paragraph)?;
        let (s_idx, s_off, e_idx, e_off) =
            if ia < ih || (ia == ih && sel.anchor.byte_offset <= sel.head.byte_offset) {
                (ia, sel.anchor.byte_offset, ih, sel.head.byte_offset)
            } else {
                (ih, sel.head.byte_offset, ia, sel.anchor.byte_offset)
            };

        let mut runs = Vec::new();
        let mut plain = String::new();
        for (k, &pid) in ids[s_idx..=e_idx].iter().enumerate() {
            let abs = s_idx + k;
            let Some(p) = doc.paragraph(pid) else {
                continue;
            };
            if k > 0 {
                plain.push('\n');
                runs.push(Run::soft_break(RunProps::default()));
            }
            let plen = p.logical_len();
            let lo = if abs == s_idx { s_off.min(plen) } else { 0 };
            let hi = if abs == e_idx { e_off.min(plen) } else { plen };
            let sliced = slice_paragraph_runs(p, lo, hi);
            for r in &sliced {
                match &r.content {
                    InlineKind::Text(s) => plain.push_str(s),
                    InlineKind::Tab => plain.push('\t'),
                    InlineKind::SoftBreak => plain.push('\n'),
                    _ => {}
                }
            }
            runs.extend(sliced);
        }

        let html = format!("<p>{}</p>", plain.replace('\n', "<br/>"));
        Some(Self {
            media: media_of(doc, &runs),
            internal_runs: runs,
            html,
            plain_text: plain,
        })
    }

    pub fn from_external_html(html: &str) -> Self {
        let imported = import_html(html);
        let mut runs = Vec::new();
        let mut plain = String::new();
        for (idx, pid) in imported.ordered_paragraph_ids().into_iter().enumerate() {
            if let Some(p) = imported.paragraph(pid) {
                if idx > 0 {
                    plain.push('\n');
                    runs.push(Run::soft_break(RunProps::default()));
                }
                plain.push_str(&p.plain_text());
                runs.extend(p.runs.clone());
            }
        }
        Self {
            internal_runs: runs,
            html: html.to_string(),
            plain_text: plain,
            media: BTreeMap::new(),
        }
    }

    pub fn from_plain_text(text: &str) -> Self {
        let normalized = text.replace("\r\n", "\n");
        Self {
            internal_runs: vec![Run::text(normalized.clone(), RunProps::default())],
            html: format!("<p>{normalized}</p>"),
            plain_text: normalized,
            media: BTreeMap::new(),
        }
    }

    /// Generates atomic `DocOp`s to paste this bundle at `(para, offset)` using `mode`.
    pub fn to_paste_ops(
        &self,
        doc: &Document,
        para: NodeId,
        offset: usize,
        mode: PasteMode,
    ) -> Vec<DocOp> {
        let dest_props = doc
            .paragraph(para)
            .map(|p| p.run_props_at(offset))
            .unwrap_or_default();

        match mode {
            PasteMode::KeepTextOnly => {
                if self.plain_text.is_empty() {
                    Vec::new()
                } else {
                    vec![DocOp::InsertText {
                        para,
                        offset,
                        text: self.plain_text.clone(),
                        props: dest_props,
                    }]
                }
            }
            PasteMode::KeepSource | PasteMode::MergeFormatting => {
                let mut ops = Vec::new();
                let mut cur_offset = offset;
                let media_ids = self.media_ops(doc, &mut ops);
                for run in &self.internal_runs {
                    let effective_props = match mode {
                        PasteMode::KeepSource => run.props.clone(),
                        PasteMode::MergeFormatting => {
                            let mut merged = dest_props.clone();
                            if run.props.bold != kata_model::ToggleProp::Inherit {
                                merged.bold = run.props.bold;
                            }
                            if run.props.italic != kata_model::ToggleProp::Inherit {
                                merged.italic = run.props.italic;
                            }
                            if run.props.underline.is_some() {
                                merged.underline = run.props.underline;
                            }
                            merged
                        }
                        PasteMode::KeepTextOnly => dest_props.clone(),
                    };
                    match &run.content {
                        InlineKind::Text(s) if !s.is_empty() => {
                            ops.push(DocOp::InsertText {
                                para,
                                offset: cur_offset,
                                text: s.clone(),
                                props: effective_props,
                            });
                            cur_offset += s.len();
                        }
                        // Empty text has nothing to insert, and a second reference to the same
                        // note would share its text and number.
                        InlineKind::Text(_)
                        | InlineKind::FootnoteRef(_)
                        | InlineKind::EndnoteRef(_) => {}
                        InlineKind::InlineImage { media_id, .. }
                            if !media_ids.contains_key(media_id) => {}
                        _ => {
                            let mut item = run.content.clone();
                            if let InlineKind::InlineImage { media_id, .. } = &mut item {
                                media_id.clone_from(&media_ids[media_id]);
                            }
                            cur_offset += item.logical_len();
                            ops.push(DocOp::InsertInline {
                                para,
                                offset: cur_offset - item.logical_len(),
                                item,
                                props: effective_props,
                            });
                        }
                    }
                }
                ops
            }
        }
    }
}

impl ClipboardBundle {
    /// Adds pictures `doc` does not have yet and maps each copied media id to the id to use.
    /// A different picture that already has the name forces a new one.
    fn media_ops(&self, doc: &Document, ops: &mut Vec<DocOp>) -> BTreeMap<String, String> {
        let mut ids = BTreeMap::new();
        for run in &self.internal_runs {
            let InlineKind::InlineImage { media_id, .. } = &run.content else {
                continue;
            };
            if ids.contains_key(media_id) {
                continue;
            }
            let Some(bytes) = self.media.get(media_id) else {
                if doc.media.contains_key(media_id) {
                    ids.insert(media_id.clone(), media_id.clone());
                }
                continue;
            };
            let mut target = media_id.clone();
            let mut n = 2;
            while doc.media.get(&target).is_some_and(|have| have != bytes) {
                target = format!("copy{n}_{media_id}");
                n += 1;
            }
            if !doc.media.contains_key(&target) {
                ops.push(DocOp::AddMedia {
                    media_id: target.clone(),
                    bytes: bytes.clone(),
                });
            }
            ids.insert(media_id.clone(), target);
        }
        ids
    }

    /// Logical length added by operations from [`Self::to_paste_ops`].
    pub fn pasted_len(ops: &[DocOp]) -> usize {
        ops.iter()
            .map(|op| match op {
                DocOp::InsertText { text, .. } => text.len(),
                DocOp::InsertInline { item, .. } => item.logical_len(),
                _ => 0,
            })
            .sum()
    }
}

/// Reads a picture (screenshot, copied photo) from the OS clipboard as PNG bytes.
pub fn read_system_clipboard_picture() -> Option<Vec<u8>> {
    let copied = arboard::Clipboard::new().ok()?.get_image().ok()?;
    let (w, h) = (
        u32::try_from(copied.width).ok()?,
        u32::try_from(copied.height).ok()?,
    );
    let pixels = image::RgbaImage::from_raw(w, h, copied.bytes.into_owned())?;
    let mut png = Vec::new();
    pixels
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(png)
}

/// Writes plain text to the OS system clipboard (best-effort; headless CI skips OS daemon).
pub fn write_system_clipboard(bundle: &ClipboardBundle) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    cb.set_text(bundle.plain_text.clone())
        .map_err(|e| e.to_string())
}

/// Reads plain text from the OS system clipboard.
pub fn read_system_clipboard() -> Result<ClipboardBundle, String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    let txt = cb.get_text().map_err(|e| e.to_string())?;
    Ok(ClipboardBundle::from_plain_text(&txt))
}

fn slice_paragraph_runs(p: &Paragraph, lo: usize, hi: usize) -> Vec<Run> {
    if lo >= hi {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut cur = 0_usize;
    for run in &p.runs {
        let rlen = run.logical_len();
        let r_end = cur + rlen;
        if r_end <= lo || cur >= hi {
            cur = r_end;
            continue;
        }
        match &run.content {
            InlineKind::Text(s) => {
                let s_lo = lo.saturating_sub(cur).min(s.len());
                let s_hi = hi.saturating_sub(cur).min(s.len());
                let s_lo = floor_char_boundary(s, s_lo);
                let s_hi = ceil_char_boundary(s, s_hi);
                if s_lo < s_hi {
                    out.push(Run::text(s[s_lo..s_hi].to_string(), run.props.clone()));
                }
            }
            _ => out.push(run.clone()),
        }
        cur = r_end;
    }
    out
}

fn floor_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn ceil_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}
