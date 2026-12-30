//! Captions, cross-references, citations, and marks for indexes and tables of authorities.

use std::collections::BTreeMap;

use kata_model::field::quoted;
use kata_model::{
    Block, BookmarkSpan, DocOp, DocPos, Document, DocumentSettings, FieldCode, InlineKind,
    NoteNumbering, Paragraph, ParagraphProps, Run, RunProps, Selection, Source, Transaction,
};
use kata_primitives::NodeId;
use kata_review::{FieldSource, FindOptions, find_all_with_options, update_fields};

use super::contents::{caption_number_end, caption_text, has_label, text_start};
use super::extra::{date_text, date_text_at};
use super::insert::today;
use crate::controller::AppController;

/// Labels every program knows.
pub(crate) const LABELS: [&str; 3] = ["Figure", "Table", "Equation"];

/// What a new caption looks like.
#[derive(Clone, Debug, PartialEq)]
pub struct Caption {
    pub label: String,
    pub text: String,
    pub above: bool,
    pub without_label: bool,
    /// The name behind `\*`: `ARABIC`, `alphabetic`, `ALPHABETIC`, `roman`, `ROMAN`.
    pub format: &'static str,
    /// Level of the heading whose number comes first, and the sign after it.
    pub chapter: Option<(u8, &'static str)>,
}

/// What a cross-reference can lead to.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RefKind {
    Numbered,
    Heading,
    Bookmark,
    Footnote,
    Endnote,
    /// A caption with one of the labels, by its place in `all_labels`.
    Caption(usize),
}

/// What a cross-reference shows.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RefShow {
    Text,
    Page,
    Number,
    NumberAlone,
    NumberFull,
    NoteNumber,
    NoteNumberRaised,
    AboveBelow,
    WholeCaption,
    LabelAndNumber,
    CaptionText,
}

impl RefShow {
    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Page => "Page number",
            Self::Number => "Number",
            Self::NumberAlone => "Number (no context)",
            Self::NumberFull => "Number (full context)",
            Self::NoteNumber => "Note number",
            Self::NoteNumberRaised => "Note number (formatted)",
            Self::AboveBelow => "Above/below",
            Self::WholeCaption => "Entire caption",
            Self::LabelAndNumber => "Only label and number",
            Self::CaptionText => "Only caption text",
        }
    }
}

impl RefKind {
    pub fn shows(self) -> &'static [RefShow] {
        use RefShow as S;
        match self {
            Self::Numbered => &[
                S::Number,
                S::NumberAlone,
                S::NumberFull,
                S::Text,
                S::Page,
                S::AboveBelow,
            ],
            Self::Heading | Self::Bookmark => &[
                S::Text,
                S::Page,
                S::Number,
                S::NumberAlone,
                S::NumberFull,
                S::AboveBelow,
            ],
            Self::Footnote | Self::Endnote => {
                &[S::NoteNumber, S::Page, S::AboveBelow, S::NoteNumberRaised]
            }
            Self::Caption(_) => &[
                S::WholeCaption,
                S::LabelAndNumber,
                S::CaptionText,
                S::Page,
                S::AboveBelow,
            ],
        }
    }
}

/// Something a cross-reference can lead to.
#[derive(Clone, Debug, PartialEq)]
pub struct RefTarget {
    pub text: String,
    pub place: DocPos,
    /// The bookmark that is already there.
    pub bookmark: Option<String>,
}

impl FieldSource for AppController {
    fn page(&self, place: DocPos) -> Option<(usize, String)> {
        self.page_of(place)
    }

    fn outside(&self, code: &FieldCode, place: DocPos) -> Option<String> {
        let picture = code.value("@");
        let p = &self.doc.settings.properties;
        let day = |stamp: &str| {
            let picture = picture.unwrap_or("dd/MM/yyyy HH:mm:ss");
            if stamp.is_empty() {
                Some("XX/XX/XXXX XX:XX:XX".to_string())
            } else {
                date_text_at(stamp, picture)
            }
        };
        let author = || {
            if p.author.is_empty() {
                self.doc.track_author.clone()
            } else {
                p.author.clone()
            }
        };
        let name = match code.name.as_str() {
            // `INFO Title` and `DOCPROPERTY Title` are the same as `TITLE`.
            "INFO" | "DOCPROPERTY" => code.args.first()?.to_ascii_uppercase(),
            name => name.to_string(),
        };
        let count = |n: usize| {
            let n = u32::try_from(n).unwrap_or(u32::MAX);
            Some(code.number(n, kata_model::NumFmt::Decimal))
        };
        match name.as_str() {
            "DATE" => Some(picture.map_or_else(today, date_text)),
            "TIME" => Some(date_text(picture.unwrap_or("HH:mm"))),
            "CREATEDATE" | "CREATETIME" => day(&p.created),
            "SAVEDATE" | "LASTSAVEDTIME" => day(&p.modified),
            "PRINTDATE" => day(""),
            "AUTHOR" => Some(author()),
            "USERNAME" => Some(self.doc.track_author.clone()),
            "USERINITIALS" => {
                let words = self.doc.track_author.split_whitespace();
                Some(words.filter_map(|w| w.chars().next()).collect())
            }
            "LASTSAVEDBY" => Some(p.last_modified_by.clone()),
            "REVNUM" | "REVISIONNUMBER" => Some(p.revision.max(1).to_string()),
            "TITLE" => Some(p.title.clone()),
            "SUBJECT" => Some(p.subject.clone()),
            "KEYWORDS" => Some(p.keywords.clone()),
            "COMMENTS" => Some(p.comments.clone()),
            "CATEGORY" => Some(p.category.clone()),
            "MANAGER" => Some(p.manager.clone()),
            "COMPANY" => Some(p.company.clone()),
            "CONTENT STATUS" | "STATUS" => Some(p.status.clone()),
            "FILENAME" => {
                let path = self.current_file.as_ref().filter(|_| code.has("p"));
                let path = path.map(|p| p.display().to_string());
                Some(path.unwrap_or_else(|| self.save_file_name()))
            }
            "FILESIZE" => {
                let size = std::fs::metadata(self.current_file.as_ref()?).ok()?.len();
                Some(if code.has("k") {
                    size.div_ceil(1024).to_string()
                } else if code.has("m") {
                    size.div_ceil(1024 * 1024).to_string()
                } else {
                    size.to_string()
                })
            }
            "NUMWORDS" | "WORDS" => count(self.stats.words),
            "NUMCHARS" | "CHARACTERS" => count(self.stats.chars_no_spaces),
            // Headers and footers show these for each page by themselves.
            "NUMPAGES" | "PAGES" => count(self.print_pages().pages.len()),
            "PAGE" if !self.is_margin_text(place.paragraph) => {
                self.page_of(place).map(|(_, label)| label)
            }
            "SECTION" if !self.is_margin_text(place.paragraph) => {
                count(self.block_location(place.paragraph)?.0 + 1)
            }
            "SECTIONPAGES" if !self.is_margin_text(place.paragraph) => {
                let (section, _) = self.block_location(place.paragraph)?;
                let pages = &self.print_pages().pages;
                count(pages.iter().filter(|p| p.section_idx == section).count())
            }
            _ => None,
        }
    }
}

impl AppController {
    /// The pages as they are printed, also while another view is on the screen.
    pub(crate) fn print_pages(&self) -> &kata_layout::LayoutSnapshot {
        self.print_layout.as_ref().unwrap_or(&self.layout)
    }

    /// Recomputes fields as one undoable step and returns how many there are.
    pub(crate) fn refresh_fields(&mut self) -> usize {
        self.refresh_after("Update Fields", &[])
    }

    /// Makes changes and brings the fields up to date in the same step.
    pub(crate) fn refresh_after(&mut self, label: &str, first: &[DocOp]) -> usize {
        let sel = self.doc.selection;
        let mut found = 0;
        let before = self.edits_made;
        let first = first.to_vec();
        self.commit_with_pages(label, |ctrl| {
            let (count, ops) = ctrl.field_ops(&first);
            found = count;
            ops
        });
        if self.edits_made == before {
            self.relayout();
        } else {
            self.keep_selection_valid(sel);
        }
        found
    }

    fn field_ops(&mut self, first: &[DocOp]) -> (usize, Vec<DocOp>) {
        let mut updated = self.doc.clone();
        if !first.is_empty() {
            let tx = Transaction::new("", first.to_vec()).untracked();
            if updated.apply(tx).is_err() {
                return (0, first.to_vec());
            }
        }
        let base = updated.clone();
        // What fields say about the document comes from its new settings.
        let old = std::mem::replace(&mut self.doc.settings, updated.settings.clone());
        let count = update_fields(&mut updated, self);
        self.doc.settings = old;
        let mut ops = first.to_vec();
        for (id, p) in &updated.paragraphs {
            let Some(old) = base.paragraph(*id) else {
                continue;
            };
            if old.runs == p.runs {
                continue;
            }
            ops.push(DocOp::ReplaceRuns {
                para: *id,
                runs: p.runs.clone(),
            });
            for (link, old) in p.hyperlinks.iter().zip(&old.hyperlinks) {
                if link != old {
                    ops.push(DocOp::SetHyperlink {
                        para: *id,
                        id: link.id,
                        start: link.start_offset,
                        end: link.end_offset,
                        target: link.target.clone(),
                        tooltip: link.tooltip.clone(),
                    });
                }
            }
        }
        for (id, mark) in &updated.bookmarks {
            if base.bookmarks.get(id) != Some(mark) {
                ops.push(DocOp::UpsertBookmark {
                    bookmark: mark.clone(),
                });
            }
        }
        let (lists, contents) = self.contents_ops(&updated);
        ops.extend(contents);
        (count + lists, ops)
    }

    // --- Captions ---

    /// The usual labels, those of the user, and others that the document has.
    pub(crate) fn all_labels(&self) -> Vec<String> {
        let mut out: Vec<String> = LABELS.map(String::from).to_vec();
        out.extend(self.settings.caption_labels.iter().cloned());
        let is_caption = |p: &Paragraph| self.doc.has_style(p, "caption");
        for p in self.doc.paragraphs.values().filter(|p| is_caption(p)) {
            for run in &p.runs {
                if let InlineKind::Field { code, .. } = &run.content {
                    let code = FieldCode::parse(code);
                    if let ("SEQ", Some(label)) = (code.name.as_str(), code.target()) {
                        out.push(label.to_string());
                    }
                }
            }
        }
        let mut seen: Vec<String> = Vec::new();
        out.retain(|label| {
            let key = label.to_lowercase();
            let is_new = !seen.contains(&key);
            seen.push(key);
            is_new
        });
        out
    }

    /// The runs of a caption without its text.
    fn caption_number(c: &Caption) -> Vec<Run> {
        let field = |code: String| Run {
            content: InlineKind::Field {
                code,
                cached_result: "1".into(),
                flags: kata_model::FieldFlags::default(),
            },
            ..Run::text("", RunProps::default())
        };
        let text = |t: String| Run::text(t, RunProps::default());
        let mut runs = Vec::new();
        if !c.without_label {
            runs.push(text(format!("{} ", c.label)));
        }
        // Names with spaces become one word, as Word does it.
        let name = c.label.replace(' ', "_");
        let mut code = format!("SEQ {name} \\* {}", c.format);
        if let Some((level, sign)) = c.chapter {
            runs.push(field(format!("STYLEREF {level} \\s")));
            runs.push(text(sign.to_string()));
            code = format!("{code} \\s {level}");
        }
        runs.push(field(code));
        runs
    }

    /// Adds a caption to the selected object or table, or at the cursor.
    pub(crate) fn insert_caption(&mut self, c: &Caption) {
        let head = self.doc.selection.head;
        let on_table =
            self.cell_block().is_some() || self.find_containing_table(head.paragraph).is_some();
        let anchor = self
            .selected_float
            .and_then(|id| self.doc.floats.get(&id))
            .map(|f| f.anchor_para);
        let Some((section_idx, at)) = self.block_location(anchor.unwrap_or(head.paragraph)) else {
            self.say("Captions can be added to the text itself only");
            return;
        };
        let mut runs = Self::caption_number(c);
        if !c.text.is_empty() {
            let starts = c.text.starts_with([':', '.', ' ', '-', '–', '—']);
            let text = if starts {
                c.text.clone()
            } else {
                format!(" {}", c.text)
            };
            runs.push(Run::text(text, RunProps::default()));
        }
        let props = ParagraphProps {
            style_id: Some("Caption".into()),
            // It stays on the page of what it names.
            keep_next: c.above.then_some(true),
            ..ParagraphProps::default()
        };
        let mut ops = self.missing_styles(["Caption"]);
        let id = self.doc.alloc_node_id();
        let len: usize = runs.iter().map(Run::logical_len).sum();
        let is_empty = self
            .doc
            .paragraph(head.paragraph)
            .is_some_and(|p| p.runs.is_empty());
        let has_object = anchor.is_some() || on_table || !self.doc.selection.is_collapsed();
        let mut end = id;
        if is_empty && !has_object {
            ops.push(DocOp::ReplaceRuns {
                para: head.paragraph,
                runs,
            });
            ops.push(DocOp::SetParagraphProps {
                para: head.paragraph,
                props,
            });
            end = head.paragraph;
        } else {
            ops.push(DocOp::InsertParagraph {
                section_idx,
                block_idx: if c.above { at } else { at + 1 },
                paragraph: Paragraph {
                    id,
                    props,
                    runs,
                    hyperlinks: Vec::new(),
                    passthrough: None,
                    revision: kata_model::ParagraphRevision::default(),
                },
            });
        }
        self.selected_float = None;
        self.refresh_after("Insert Caption", &ops);
        let len = self.doc.paragraph(end).map_or(len, Paragraph::logical_len);
        self.go_to(DocPos::body(end, len));
    }

    // --- Cross-references ---

    /// Everything of a kind that a cross-reference can lead to.
    pub(crate) fn ref_targets(&self, kind: RefKind) -> Vec<RefTarget> {
        let doc = &self.doc;
        let target = |text: String, place: DocPos| RefTarget {
            text,
            place,
            bookmark: None,
        };
        let short = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let labels = doc.list_labels();
        let ids = doc.all_editable_paragraph_ids();
        let paragraphs = ids.iter().filter_map(|id| doc.paragraph(*id));
        let paragraphs = paragraphs.filter(|p| doc.contents_line(p).is_none());
        let numbered = |p: &Paragraph| {
            let text = short(&p.visible_text());
            match labels.get(&p.id) {
                Some(l) => format!("{} {text}", l.own),
                None => text,
            }
        };
        let start = |p: &Paragraph| DocPos::body(p.id, text_start(p));
        match kind {
            RefKind::Numbered => paragraphs
                .filter(|p| labels.contains_key(&p.id))
                .map(|p| target(numbered(p), start(p)))
                .collect(),
            RefKind::Heading => paragraphs
                .filter_map(|p| {
                    let level = doc.heading_level(p)?;
                    let text = numbered(p);
                    let indent = "    ".repeat(usize::from(level) - 1);
                    (!text.is_empty()).then(|| target(format!("{indent}{text}"), start(p)))
                })
                .collect(),
            RefKind::Bookmark => {
                let marks = doc.named_bookmarks().filter(|b| !b.name.starts_with('_'));
                let mut out: Vec<RefTarget> = marks
                    .map(|b| RefTarget {
                        text: b.name.clone(),
                        place: DocPos::body(b.start_para, b.start_offset),
                        bookmark: Some(b.name.clone()),
                    })
                    .collect();
                out.sort_by_key(|t| t.text.to_lowercase());
                out
            }
            RefKind::Footnote | RefKind::Endnote => {
                let endnotes = kind == RefKind::Endnote;
                let notes = if endnotes {
                    &doc.endnotes
                } else {
                    &doc.footnotes
                };
                let known: BTreeMap<u32, String> = doc
                    .note_labels(endnotes)
                    .into_iter()
                    .map(|(id, label, _)| (id, label))
                    .collect();
                doc.note_refs(endnotes)
                    .map(|(para, at, id)| {
                        let blocks = notes.get(&id).map_or(&[][..], |n| &n.blocks);
                        let text = blocks.iter().find_map(|b| match b {
                            Block::Paragraph(id) => Some(doc.paragraph(*id)?.visible_text()),
                            Block::Table(_) => None,
                        });
                        let label = known.get(&id).map_or("", String::as_str);
                        let text = short(&text.unwrap_or_default());
                        target(format!("{label} {text}"), DocPos::body(para, at))
                    })
                    .collect()
            }
            RefKind::Caption(label) => {
                let all = self.all_labels();
                let label = all.get(label).map_or("", String::as_str).replace(' ', "_");
                paragraphs
                    .filter(|p| has_label(p, &label))
                    .map(|p| target(short(&p.visible_text()), start(p)))
                    .collect()
            }
        }
    }

    /// What a cross-reference has to mark at its target.
    fn ref_span(&self, kind: RefKind, show: RefShow, place: DocPos) -> Option<(usize, usize)> {
        let p = self.doc.paragraph(place.paragraph)?;
        let len = p.logical_len();
        Some(match (kind, show) {
            (RefKind::Footnote | RefKind::Endnote, _) => (place.byte_offset, place.byte_offset + 1),
            (_, RefShow::LabelAndNumber) => (place.byte_offset, caption_number_end(p)),
            (_, RefShow::CaptionText) => {
                let text = caption_text(p);
                let from = p.plain_text().find(text).filter(|_| !text.is_empty());
                (from.unwrap_or_else(|| caption_number_end(p)), len)
            }
            _ => (place.byte_offset, len),
        })
    }

    pub(crate) fn insert_reference(
        &mut self,
        kind: RefKind,
        show: RefShow,
        target: &RefTarget,
        link: bool,
        with_side: bool,
    ) {
        let mut first = Vec::new();
        let name = target.bookmark.clone().or_else(|| {
            let (start, end) = self.ref_span(kind, show, target.place)?;
            let para = target.place.paragraph;
            let mut marks = self.doc.named_bookmarks();
            let same = |b: &&BookmarkSpan| {
                b.name.starts_with("_Ref")
                    && (b.start_para, b.end_para) == (para, para)
                    && (b.start_offset, b.end_offset) == (start, end)
            };
            if let Some(known) = marks.find(same) {
                return Some(known.name.clone());
            }
            let id = self.doc.bookmarks.keys().next_back().map_or(1, |n| n + 1);
            let taken = |n: &u32| {
                let name = format!("_Ref{n}");
                self.doc.named_bookmarks().any(|b| b.name == name)
            };
            let number = (100_000_000 + id..=u32::MAX).find(|n| !taken(n))?;
            let name = format!("_Ref{number}");
            first.push(DocOp::UpsertBookmark {
                bookmark: BookmarkSpan {
                    editors: None,
                    control: None,
                    id,
                    name: name.clone(),
                    start_para: para,
                    start_offset: start,
                    end_para: para,
                    end_offset: end,
                },
            });
            Some(name)
        });
        let Some(name) = name else {
            return;
        };
        let is_note = matches!(kind, RefKind::Footnote | RefKind::Endnote);
        let mut code = match show {
            RefShow::Page => format!("PAGEREF {name}"),
            RefShow::Number => format!("REF {name} \\r"),
            RefShow::NumberAlone => format!("REF {name} \\n"),
            RefShow::NumberFull => format!("REF {name} \\w"),
            RefShow::NoteNumber => format!("NOTEREF {name}"),
            RefShow::NoteNumberRaised => format!("NOTEREF {name} \\f"),
            RefShow::AboveBelow if is_note => format!("REF {name} \\p"),
            RefShow::AboveBelow => format!("REF {name} \\p"),
            _ => format!("REF {name}"),
        };
        if with_side && !matches!(show, RefShow::AboveBelow) {
            code.push_str(" \\p");
        }
        if link {
            code.push_str(" \\h");
        }
        let props = (show == RefShow::NoteNumberRaised).then(|| RunProps {
            vertical_align: Some(kata_model::VerticalAlign::Superscript),
            ..RunProps::default()
        });
        self.insert_fresh_field("Insert Cross-reference", &code, first, props.as_ref());
    }

    /// Puts a field at the cursor, with its right result, and goes behind it.
    pub(crate) fn insert_fresh_field(
        &mut self,
        label: &str,
        code: &str,
        mut first: Vec<DocOp>,
        look: Option<&RunProps>,
    ) {
        let sel = self.doc.selection;
        let (ops, para, offset) = self.delete_selection_ops(sel);
        first.extend(ops);
        let p = self.doc.paragraph(para);
        let mut props = p.map(|p| p.run_props_at(offset)).unwrap_or_default();
        if let Some(look) = look {
            props.apply_delta(look);
        }
        let name = FieldCode::parse(code).name;
        let is_mark = kata_model::field::MARKS.contains(&name.as_str());
        first.push(DocOp::InsertInline {
            para,
            offset,
            item: InlineKind::Field {
                code: code.trim().to_string(),
                // What stays if the field is not known.
                cached_result: if is_mark {
                    String::new()
                } else if let Some(sign) = crate::mailing::field_sign(code) {
                    sign
                } else {
                    format!("{{{}}}", code.trim())
                },
                flags: kata_model::FieldFlags::default(),
            },
            props,
        });
        self.doc.selection = Selection::caret(DocPos::body(para, offset));
        self.refresh_after(label, &first);
        let end = self
            .fields()
            .into_iter()
            .find(|(p, start, ..)| (*p, *start) == (para, offset));
        // Fields before it can have got another length as well.
        let end = end.map(|(_, _, end, _)| end).or_else(|| {
            let same = |f: &(NodeId, usize, usize, String)| f.0 == para && f.3 == code.trim();
            self.fields()
                .into_iter()
                .filter(same)
                .map(|f| f.2)
                .next_back()
        });
        if let Some(end) = end {
            self.doc.selection = Selection::caret(DocPos::body(para, end));
        }
        self.ensure_caret_visible();
    }

    // --- Settings of the document ---

    pub(crate) fn edit_settings(&mut self, label: &str, edit: impl FnOnce(&mut DocumentSettings)) {
        let mut settings = self.doc.settings.clone();
        edit(&mut settings);
        if settings != self.doc.settings {
            let settings = Box::new(settings);
            self.refresh_after(label, &[DocOp::SetSettings { settings }]);
        }
    }

    // --- Citations ---

    pub(crate) fn insert_citation(&mut self, tag: &str) {
        // Next to another citation, the source is added to that one.
        if let Some((para, start, code)) = self.field_here()
            && FieldCode::parse(&code).name == "CITATION"
        {
            let new = format!("{} \\m {tag}", code.trim());
            self.set_field_code(para, start, &new);
            return;
        }
        let head = self.doc.selection.head;
        let before = self
            .doc
            .paragraph(head.paragraph)
            .and_then(|p| p.plain_text().get(..head.byte_offset)?.chars().next_back());
        if self.doc.selection.is_collapsed() && before.is_some_and(|c| !c.is_whitespace()) {
            self.insert_text(" ");
        }
        self.insert_fresh_field(
            "Insert Citation",
            &format!("CITATION {tag}"),
            Vec::new(),
            None,
        );
    }

    pub(crate) fn set_field_code(&mut self, para: NodeId, start: usize, code: &str) {
        let Some(p) = self.doc.paragraph(para) else {
            return;
        };
        let mut runs = p.runs.clone();
        let mut at = 0;
        for run in &mut runs {
            let here = at;
            at += run.logical_len();
            if let InlineKind::Field { code: old, .. } = &mut run.content
                && here == start
            {
                *old = code.trim().to_string();
            }
        }
        self.refresh_after("Edit Field", &[DocOp::ReplaceRuns { para, runs }]);
    }

    /// Adds a source or puts a changed one in the place of the old one. Citations follow a tag
    /// that was changed.
    pub(crate) fn keep_source(&mut self, source: &Source, old_tag: Option<&str>) {
        let mut settings = self.doc.settings.clone();
        let at = old_tag.and_then(|t| settings.sources.iter().position(|s| s.tag == t));
        match at {
            Some(at) => settings.sources[at] = source.clone(),
            None => settings.sources.push(source.clone()),
        }
        let mut first = vec![DocOp::SetSettings {
            settings: Box::new(settings),
        }];
        if let Some(old) = old_tag.filter(|old| *old != source.tag) {
            first.extend(retagged(&self.doc, old, &source.tag));
        }
        self.settings.keep_source(source.clone());
        self.save_settings();
        self.refresh_after("Edit Source", &first);
    }

    pub(crate) fn insert_bibliography(&mut self, title: Option<&str>) {
        if self.doc.settings.sources.is_empty() {
            self.say("Add a source first: References, Insert Citation");
            return;
        }
        let list = super::List::new("BIBLIOGRAPHY");
        // A style with numbers has them in a column of their own.
        self.insert_list(&list, title, 1);
    }

    // --- The table of contents ---

    /// Makes the selected paragraphs headings of a level, or body text for level 0.
    pub(crate) fn set_contents_level(&mut self, level: u8) {
        if level == 0 {
            self.apply_style("Normal");
        } else {
            self.apply_style(&format!("Heading{level}"));
        }
        self.say("Update the table of contents to see the change there (F9)");
    }

    pub(crate) fn toggle_field_codes(&mut self) {
        self.doc.show_field_codes = !self.doc.show_field_codes;
        self.doc.mark_all_dirty();
        self.relayout();
        self.say(if self.doc.show_field_codes {
            "Fields show their codes; Alt+F9 brings the results back"
        } else {
            "Fields show their results"
        });
    }

    // --- Marks ---

    /// The selected words on one line; the word at the cursor if nothing is selected.
    pub(crate) fn marked_words(&mut self) -> String {
        if self.doc.selection.is_collapsed() {
            return String::new();
        }
        let (start, end) = self.ordered_selection();
        let Some(p) = self.doc.paragraph(start.paragraph) else {
            return String::new();
        };
        let to = if end.paragraph == start.paragraph {
            end.byte_offset
        } else {
            p.logical_len()
        };
        let text = p.plain_text();
        let text = text.get(start.byte_offset..to).unwrap_or("");
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// Start and end of the selection in reading order.
    pub(crate) fn ordered_selection(&self) -> (DocPos, DocPos) {
        let sel = self.doc.selection;
        let ids = self.doc.story_paragraph_ids(sel.head.paragraph);
        let key = |p: DocPos| {
            let i = ids.iter().position(|id| *id == p.paragraph);
            (i, p.byte_offset)
        };
        if key(sel.anchor) <= key(sel.head) {
            (sel.anchor, sel.head)
        } else {
            (sel.head, sel.anchor)
        }
    }

    /// Puts a hidden mark behind the selection and keeps the selection.
    pub(crate) fn insert_mark(&mut self, label: &str, code: &str) {
        let (_, end) = self.ordered_selection();
        let sel = self.doc.selection;
        let op = mark_op(end, code);
        self.commit_tx(Transaction::new(label, vec![op]).with_selections(sel, sel));
    }

    /// Marks the first place of a text in every paragraph, and returns how many there are.
    pub(crate) fn mark_all(&mut self, label: &str, text: &str, code: &str) -> usize {
        let options = FindOptions {
            case_sensitive: true,
            ..FindOptions::default()
        };
        let found = find_all_with_options(&self.doc, text, &options).unwrap_or_default();
        let body = self.doc.all_editable_paragraph_ids();
        let mut done: Vec<NodeId> = Vec::new();
        let mut ops = Vec::new();
        for hit in found {
            let id = hit.paragraph;
            let skip = done.contains(&id) || !body.contains(&id);
            let p = self.doc.paragraph(id).filter(|_| !skip);
            let Some(p) = p.filter(|p| self.doc.contents_line(p).is_none()) else {
                continue;
            };
            done.push(id);
            let marked = p.runs.iter().any(|r| {
                matches!(&r.content,
                InlineKind::Field { code: old, .. } if old.trim() == code)
            });
            if !marked {
                ops.push(mark_op(DocPos::body(id, hit.end), code));
            }
        }
        let count = ops.len();
        if count > 0 {
            let sel = self.doc.selection;
            self.commit_tx(Transaction::new(label, ops).with_selections(sel, sel));
        }
        count
    }

    /// Hides the selected text as an entry for the index behind it.
    pub(super) fn mark_index_entry(&mut self) {
        if self.doc.selection.is_collapsed() {
            self.select_around(super::text::Unit::Word);
        }
        let word = self.marked_words();
        if word.is_empty() {
            self.say("Select the words for the index first");
            return;
        }
        // A colon would start an entry below the entry.
        let code = format!("XE {}", quoted(&word.replace(':', " ")));
        self.insert_mark("Mark Index Entry", &code);
        self.say(format!("\"{word}\" will be in the index"));
    }

    // --- Notes ---

    pub(crate) fn set_note_numbering(
        &mut self,
        endnotes: bool,
        numbering: NoteNumbering,
        whole: bool,
    ) {
        if whole {
            let mut ops = Vec::new();
            for (section_idx, section) in self.doc.sections.iter().enumerate() {
                let mut props = section.props.clone();
                if endnotes {
                    props.endnotes = None;
                } else {
                    props.footnotes = None;
                }
                if props != section.props {
                    ops.push(DocOp::SetSectionProps { section_idx, props });
                }
            }
            let mut settings = Box::new(self.doc.settings.clone());
            if endnotes {
                settings.endnotes = numbering;
            } else {
                settings.footnotes = numbering;
            }
            if *settings != self.doc.settings {
                ops.push(DocOp::SetSettings { settings });
            }
            if !ops.is_empty() {
                self.refresh_after("Note Options", &ops);
            }
            return;
        }
        self.edit_section("Note Options", |p| {
            if endnotes {
                p.endnotes = Some(numbering);
            } else {
                p.footnotes = Some(numbering);
            }
        });
        self.refresh_fields();
    }

    /// Turns all footnotes into endnotes, all endnotes into footnotes, or both at once.
    pub(crate) fn convert_notes(&mut self, feet: bool, ends: bool) {
        let next = |notes: &BTreeMap<u32, kata_model::NoteStory>| {
            notes.keys().next_back().map_or(1, |n| n + 1)
        };
        let mut foot = next(&self.doc.footnotes);
        let mut end = next(&self.doc.endnotes);
        // New ids, so that notes that go both ways do not meet.
        let mut to_end = BTreeMap::new();
        let mut to_foot = BTreeMap::new();
        if feet {
            for id in self.doc.footnotes.keys() {
                to_end.insert(*id, end);
                end += 1;
            }
        }
        if ends {
            for id in self.doc.endnotes.keys() {
                to_foot.insert(*id, foot);
                foot += 1;
            }
        }
        if to_end.is_empty() && to_foot.is_empty() {
            self.say("There are no notes to convert");
            return;
        }
        let mut ops = Vec::new();
        let paragraphs = |doc: &Document, blocks: &[Block]| -> Vec<Paragraph> {
            let ids = blocks.iter().filter_map(|b| match b {
                Block::Paragraph(id) => Some(*id),
                Block::Table(_) => None,
            });
            ids.filter_map(|id| doc.paragraph(id).cloned()).collect()
        };
        for (id, new) in &to_end {
            let mut note = self.doc.footnotes[id].clone();
            note.id = *new;
            let owned_paragraphs = paragraphs(&self.doc, &note.blocks);
            ops.push(DocOp::RemoveFootnote { id: *id });
            ops.push(DocOp::UpsertEndnote {
                note,
                owned_paragraphs,
            });
        }
        for (id, new) in &to_foot {
            let mut note = self.doc.endnotes[id].clone();
            note.id = *new;
            let owned_paragraphs = paragraphs(&self.doc, &note.blocks);
            ops.push(DocOp::RemoveEndnote { id: *id });
            ops.push(DocOp::UpsertFootnote {
                note,
                owned_paragraphs,
            });
        }
        for p in self.doc.paragraphs.values() {
            let mut runs = p.runs.clone();
            for run in &mut runs {
                let new = match run.content {
                    InlineKind::FootnoteRef(id) => {
                        to_end.get(&id).copied().map(InlineKind::EndnoteRef)
                    }
                    InlineKind::EndnoteRef(id) => {
                        to_foot.get(&id).copied().map(InlineKind::FootnoteRef)
                    }
                    _ => None,
                };
                if let Some(new) = new {
                    run.content = new;
                }
            }
            if runs != p.runs {
                ops.push(DocOp::ReplaceRuns { para: p.id, runs });
            }
        }
        let sel = self.doc.selection;
        self.commit_tx(Transaction::new("Convert Notes", ops).untracked());
        self.keep_selection_valid(sel);
        self.refresh_fields();
    }
}

fn mark_op(at: DocPos, code: &str) -> DocOp {
    DocOp::InsertInline {
        para: at.paragraph,
        offset: at.byte_offset,
        item: InlineKind::Field {
            code: code.to_string(),
            cached_result: String::new(),
            flags: kata_model::FieldFlags::default(),
        },
        props: RunProps::default(),
    }
}

/// Citations with another tag for a source.
fn retagged(doc: &Document, old: &str, new: &str) -> Vec<DocOp> {
    let mut ops = Vec::new();
    for p in doc.paragraphs.values() {
        let mut runs = p.runs.clone();
        for run in &mut runs {
            if let InlineKind::Field { code, .. } = &mut run.content
                && FieldCode::parse(code).name == "CITATION"
            {
                let words = code.split(' ').map(|w| if w == old { new } else { w });
                *code = words.collect::<Vec<_>>().join(" ");
            }
        }
        if runs != p.runs {
            ops.push(DocOp::ReplaceRuns { para: p.id, runs });
        }
    }
    ops
}
