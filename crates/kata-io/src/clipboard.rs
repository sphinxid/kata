use std::collections::BTreeMap;
use std::sync::Mutex;

use kata_model::{Block, DocOp, DocPos, Document, InlineKind, Run, RunProps, Selection};
use kata_primitives::NodeId;
use serde::{Deserialize, Serialize};

use crate::html::{export_fragment, import_html};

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

impl PasteMode {
    /// How text that was copied with `props` looks between text with those of `around`.
    pub fn props(self, props: &RunProps, around: &RunProps) -> RunProps {
        let mut out = match self {
            Self::KeepSource => return props.clone(),
            Self::KeepTextOnly => return around.clone(),
            Self::MergeFormatting => around.clone(),
        };
        if props.bold != kata_model::ToggleProp::Inherit {
            out.bold = props.bold;
        }
        if props.italic != kata_model::ToggleProp::Inherit {
            out.italic = props.italic;
        }
        if props.underline.is_some() {
            out.underline = props.underline;
        }
        out
    }
}

/// Multi-format clipboard payload produced by Copy/Cut.
#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardBundle {
    pub internal_runs: Vec<Run>,
    pub html: String,
    pub plain_text: String,
    /// Bytes of the pictures in `internal_runs`, so they can be pasted into another document.
    #[serde(default)]
    pub media: kata_model::Files,
    /// What was copied as a document of its own, with paragraphs, tables, lists and notes.
    #[serde(default)]
    pub blocks: Option<Box<Document>>,
}

fn media_of(doc: &Document, runs: &[Run]) -> kata_model::Files {
    runs.iter()
        .flat_map(media_names)
        .filter_map(|id| Some((id.to_string(), doc.media.shared(id)?.clone())))
        .collect()
}

/// The pictures a run needs.
fn media_names(run: &Run) -> Vec<&str> {
    match &run.content {
        InlineKind::InlineImage {
            media_id, format, ..
        } => std::iter::once(media_id.as_str())
            .chain(format.other_media())
            .collect(),
        _ => Vec::new(),
    }
}

impl ClipboardBundle {
    /// Bundle holding a single picture.
    pub fn from_picture(item: InlineKind, media: kata_model::Files) -> Self {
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
            blocks: None,
        }
    }

    pub fn from_document_paragraph(doc: &Document, para: NodeId) -> Option<Self> {
        let len = doc.paragraph(para)?.logical_len();
        let excerpt = doc.excerpt(DocPos::body(para, 0), DocPos::body(para, len))?;
        Some(Self::from_excerpt(excerpt))
    }

    /// What `excerpt` holds; it is what [`Document::excerpt`] makes.
    pub fn from_excerpt(excerpt: Document) -> Self {
        let mut runs = Vec::new();
        let ids = excerpt.all_editable_paragraph_ids();
        for (n, p) in ids
            .iter()
            .filter_map(|id| excerpt.paragraph(*id))
            .enumerate()
        {
            if n > 0 {
                runs.push(Run::soft_break(RunProps::default()));
            }
            runs.extend(p.runs.iter().cloned());
        }
        Self {
            media: media_of(&excerpt, &runs),
            internal_runs: runs,
            html: export_fragment(&excerpt),
            plain_text: plain_text(&excerpt),
            blocks: Some(Box::new(excerpt)),
        }
    }

    /// Extracts an exact single-paragraph or multi-paragraph selection into a multi-format clipboard bundle.
    pub fn from_selection(doc: &Document, sel: Selection) -> Option<Self> {
        if sel.is_collapsed() {
            return Self::from_document_paragraph(doc, sel.head.paragraph);
        }
        doc.excerpt(sel.anchor, sel.head).map(Self::from_excerpt)
    }

    /// Pieces of text, each in a line of its own.
    pub fn from_ranges(doc: &Document, ranges: &[(NodeId, usize, usize)]) -> Self {
        Self::from_excerpt(doc.excerpt_of(ranges))
    }

    pub fn from_external_html(html: &str) -> Self {
        Self {
            html: html.to_string(),
            ..Self::from_excerpt(import_html(html))
        }
    }

    pub fn from_plain_text(text: &str) -> Self {
        let normalized = text.replace("\r\n", "\n");
        Self {
            internal_runs: vec![Run::text(normalized.clone(), RunProps::default())],
            html: String::new(),
            plain_text: normalized,
            media: kata_model::Files::new(),
            blocks: None,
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
                    let effective_props = mode.props(&run.props, &dest_props);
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
                        InlineKind::InlineImage {
                            media_id, format, ..
                        } if !media_ids.contains_key(media_id) && format.graphic.is_none() => {}
                        _ => {
                            let mut item = run.content.clone();
                            if let InlineKind::InlineImage {
                                media_id, format, ..
                            } = &mut item
                            {
                                // Drawings may come without a picture of them.
                                *media_id = media_ids.get(media_id).cloned().unwrap_or_default();
                                for (old, new) in &media_ids {
                                    format.rename_media(old, new);
                                }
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
        for media_id in self.internal_runs.iter().flat_map(media_names) {
            if ids.contains_key(media_id) {
                continue;
            }
            let Some(bytes) = self.media.get(media_id) else {
                if doc.media.contains_key(media_id) {
                    ids.insert(media_id.to_string(), media_id.to_string());
                }
                continue;
            };
            let mut target = media_id.to_string();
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
            ids.insert(media_id.to_string(), target);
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

/// On Linux what was copied is gone as soon as the last clipboard is closed, so one stays open.
static OPEN: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

fn with_clipboard<T>(
    work: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error>,
) -> Result<T, String> {
    let mut open = OPEN.lock().map_err(|e| e.to_string())?;
    if open.is_none() {
        *open = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
    }
    let clipboard = open.as_mut().ok_or("no clipboard")?;
    work(clipboard).map_err(|e| e.to_string())
}

/// To be called before the program ends, so that other programs can still paste.
pub fn close_system_clipboard() {
    // Dropping hands the contents to the clipboard manager.
    if let Ok(mut open) = OPEN.lock() {
        *open = None;
    }
}

/// Puts text on the clipboard of the system, also with its formatting.
pub fn write_system_clipboard(bundle: &ClipboardBundle) -> Result<(), String> {
    with_clipboard(|open| {
        if bundle.html.is_empty() {
            open.set_text(bundle.plain_text.as_str())
        } else {
            open.set_html(bundle.html.as_str(), Some(bundle.plain_text.as_str()))
        }
    })
}

/// Reads what another program copied: formatted text if there is any, or plain text.
pub fn read_system_clipboard() -> Result<ClipboardBundle, String> {
    let text = with_clipboard(arboard::Clipboard::get_text).unwrap_or_default();
    let html = with_clipboard(|open| open.get().html()).unwrap_or_default();
    if text.is_empty() && html.is_empty() {
        return Err("nothing to paste".into());
    }
    if html.trim().is_empty() {
        return Ok(ClipboardBundle::from_plain_text(&text));
    }
    let mut bundle = ClipboardBundle::from_external_html(&html);
    // Pages that only show a picture have no text; what else there is may be better then.
    if bundle.media.is_empty() {
        if text.trim().is_empty() {
            return Err("only a picture".into());
        }
        if bundle.plain_text.trim().is_empty() {
            return Ok(ClipboardBundle::from_plain_text(&text));
        }
    }
    if !text.is_empty() {
        bundle.plain_text = text.replace("\r\n", "\n");
    }
    Ok(bundle)
}

/// The selected text without its formatting.
pub fn selected_text(doc: &Document, sel: Selection) -> String {
    if sel.is_collapsed() {
        return String::new();
    }
    let excerpt = doc.excerpt(sel.anchor, sel.head);
    excerpt.map(|e| plain_text(&e)).unwrap_or_default()
}

/// Lines, with the cells of a row between tabs.
fn plain_text(doc: &Document) -> String {
    fn text_of(doc: &Document, blocks: &[Block], between: &str) -> String {
        let mut lines = Vec::new();
        for block in blocks {
            match block {
                Block::Paragraph(id) => {
                    let runs = doc.paragraph(*id).map_or(&[][..], |p| &p.runs);
                    let mut line = String::new();
                    for run in runs {
                        match &run.content {
                            InlineKind::Text(text) => line.push_str(text),
                            InlineKind::Field { cached_result, .. } => line.push_str(cached_result),
                            InlineKind::Tab => line.push('\t'),
                            InlineKind::SoftBreak => line.push('\n'),
                            InlineKind::Math { expr, .. } => line.push_str(&expr.to_linear()),
                            _ => {}
                        }
                    }
                    lines.push(line);
                }
                Block::Table(id) => {
                    let rows = doc.tables.get(id).map_or(&[][..], |t| &t.rows);
                    lines.extend(rows.iter().map(|row| {
                        let cells = row.cells.iter();
                        let cells = cells.map(|c| text_of(doc, &c.blocks, " "));
                        cells.collect::<Vec<_>>().join("\t")
                    }));
                }
            }
        }
        lines.join(between)
    }
    let mut blocks: Vec<Block> = doc.sections.iter().flat_map(|s| s.blocks.clone()).collect();
    // The empty paragraph that follows every table is no text.
    if let [.., Block::Table(_), Block::Paragraph(last)] = blocks.as_slice()
        && doc.paragraph(*last).is_none_or(|p| p.runs.is_empty())
    {
        blocks.pop();
    }
    text_of(doc, &blocks, "\n")
}
