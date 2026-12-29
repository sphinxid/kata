//! Smaller tools: going back to the last edits, characters by their code, similar formatting,
//! formulas, dates in fields and the accessibility check.

use kata_model::{Block, DocOp, DocPos, Document, InlineKind, Run, Selection, Transaction};
use kata_primitives::NodeId;

use crate::controller::AppController;

/// Word goes through the last three places.
const PLACES: usize = 4;

/// A date the way a Word picture such as `dddd, d MMMM yyyy` asks for.
fn date_text(picture: &str) -> String {
    let now = chrono::Local::now();
    let mut out = String::new();
    let mut rest = picture;
    let has_half = picture.to_lowercase().contains("am/pm");
    while let Some(c) = rest.chars().next() {
        if rest.to_lowercase().starts_with("am/pm") {
            out.push_str(&now.format("%p").to_string());
            rest = &rest["am/pm".len()..];
            continue;
        }
        if c == '\'' {
            let quoted = rest[1..].split('\'').next().unwrap_or("");
            out.push_str(quoted);
            rest = rest.get(quoted.len() + 2..).unwrap_or("");
            continue;
        }
        let len = rest.chars().take_while(|x| *x == c).count();
        let format = match (c, len) {
            ('y' | 'Y', 1 | 2) => "%y",
            ('y' | 'Y', _) => "%Y",
            ('M', 1) => "%-m",
            ('M', 2) => "%m",
            ('M', 3) => "%b",
            ('M', _) => "%B",
            ('d' | 'D', 1) => "%-d",
            ('d' | 'D', 2) => "%d",
            ('d' | 'D', 3) => "%a",
            ('d' | 'D', _) => "%A",
            ('H', 1) if !has_half => "%-H",
            ('H', _) if !has_half => "%H",
            ('h' | 'H', 1) => "%-I",
            ('h' | 'H', _) => "%I",
            ('m', 1) => "%-M",
            ('m', _) => "%M",
            ('s', 1) => "%-S",
            ('s', _) => "%S",
            _ => "",
        };
        let part = &rest[..len * c.len_utf8()];
        if format.is_empty() {
            out.push_str(part);
        } else {
            out.push_str(&now.format(format).to_string());
        }
        rest = &rest[part.len()..];
    }
    out
}

/// What accessibility checkers complain about.
struct Issue {
    place: DocPos,
    text: String,
}

fn accessibility_issues(doc: &Document) -> Vec<Issue> {
    let mut issues = Vec::new();
    let mut last_level = 0;
    let at = |para, offset| DocPos::body(para, offset);
    for para in doc.all_editable_paragraph_ids() {
        let Some(p) = doc.paragraph(para) else {
            continue;
        };
        if let Some(level) = doc
            .heading_level(p)
            .filter(|_| doc.contents_line(p).is_none())
        {
            if level > last_level + 1 {
                let before = match last_level {
                    0 => "the document starts with".to_string(),
                    _ => format!("after a heading of level {last_level} follows"),
                };
                issues.push(Issue {
                    place: at(para, 0),
                    text: format!("Skipped heading level: {before} level {level}"),
                });
            }
            last_level = level;
        }
        let mut offset = 0;
        for run in &p.runs {
            if let InlineKind::InlineImage { alt, .. } = &run.content
                && alt.trim().is_empty()
            {
                issues.push(Issue {
                    place: at(para, offset),
                    text: "This picture has no alternative text".into(),
                });
            }
            offset += run.logical_len();
        }
        for float in doc.floats.values().filter(|f| f.anchor_para == para) {
            if let kata_model::FloatContent::Image { alt, .. } = &float.content
                && alt.trim().is_empty()
            {
                issues.push(Issue {
                    place: at(para, 0),
                    text: "A picture placed here has no alternative text".into(),
                });
            }
        }
    }
    for table in doc.tables.values() {
        let has_header = table.rows.first().is_some_and(|r| r.is_header);
        if !has_header
            && table.rows.len() > 1
            && let Some(Block::Paragraph(para)) = table
                .rows
                .first()
                .and_then(|r| r.cells.first())
                .and_then(|c| c.blocks.first())
        {
            issues.push(Issue {
                place: at(*para, 0),
                text: "This table has no header row (More > Repeat Header Rows)".into(),
            });
        }
    }
    let ids = doc.all_editable_paragraph_ids();
    issues.sort_by_key(|i| {
        let para = ids.iter().position(|id| *id == i.place.paragraph);
        (para, i.place.byte_offset)
    });
    issues
}

impl AppController {
    pub(crate) fn remember_place(&mut self) {
        let here = self.doc.selection.head;
        let is_near = |p: &DocPos| p.paragraph == here.paragraph;
        if self.edit_places.last().is_some_and(is_near) {
            self.edit_places.pop();
        }
        self.edit_places.push(here);
        if self.edit_places.len() > PLACES {
            self.edit_places.remove(0);
        }
    }

    pub(super) fn go_back(&mut self) {
        let here = self.doc.selection.head;
        // At most once around
        for _ in 0..self.edit_places.len() {
            let Some(place) = self.edit_places.pop() else {
                break;
            };
            self.edit_places.insert(0, place);
            let len = self
                .doc
                .paragraph(place.paragraph)
                .map(kata_model::Paragraph::logical_len);
            let Some(len) = len else { continue };
            let place = DocPos {
                byte_offset: self.doc.paragraph(place.paragraph).map_or(0, |p| {
                    p.plain_text()
                        .floor_char_boundary(place.byte_offset.min(len))
                }),
                ..place
            };
            if place.paragraph != here.paragraph || place.byte_offset != here.byte_offset {
                self.go_to(place);
                return;
            }
        }
        self.say("There is no earlier place of an edit");
    }

    /// Turns the character before the cursor into its code, or a code into the character.
    pub(super) fn toggle_unicode(&mut self) {
        let head = self.doc.selection.head;
        let Some(p) = self.doc.paragraph(head.paragraph) else {
            return;
        };
        let text = p.plain_text();
        let before = text.get(..head.byte_offset).unwrap_or("");
        let code: String = {
            let tail: Vec<char> = before
                .chars()
                .rev()
                .take(6)
                .take_while(char::is_ascii_hexdigit)
                .collect();
            tail.into_iter().rev().collect()
        };
        // The longest code that is a character
        let from_code = (2..=code.len()).rev().find_map(|n| {
            let part = &code[code.len() - n..];
            let c = char::from_u32(u32::from_str_radix(part, 16).ok()?)?;
            (!c.is_control()).then(|| (n, c.to_string()))
        });
        let (len, new) = match (from_code, before.chars().next_back()) {
            (Some(found), _) => found,
            (None, Some(c)) if !c.is_control() => (c.len_utf8(), format!("{:04X}", u32::from(c))),
            _ => {
                self.say("Type a code such as 20AC first");
                return;
            }
        };
        let start = head.byte_offset - len;
        // Pictures, fields and so on are one place that shows as some character.
        let mut at = 0;
        let mut props = None;
        for run in &p.runs {
            let end = at + run.logical_len();
            if start < end && head.byte_offset > at {
                if !matches!(run.content, InlineKind::Text(_)) {
                    self.say("Type a code such as 20AC first");
                    return;
                }
                props = Some(run.props.clone());
            }
            at = end;
        }
        let caret = Selection::caret(DocPos {
            byte_offset: start + new.len(),
            ..head
        });
        let para = head.paragraph;
        let ops = vec![
            DocOp::DeleteRange {
                para,
                start,
                end: head.byte_offset,
            },
            DocOp::InsertText {
                para,
                offset: start,
                text: new,
                props: props.unwrap_or_default(),
            },
        ];
        let tx = Transaction::new("Toggle Unicode", ops);
        self.commit_tx(tx.with_selections(self.doc.selection, caret));
    }

    /// Goes to the next text that looks like the text at the cursor and selects it. Kata has one
    /// selection at a time, so it cannot mark all of them at once.
    pub(super) fn select_similar(&mut self) {
        let looks = |doc: &Document, para: NodeId, run: &Run| {
            let mut props = doc.resolve_run_props(para, &run.props)?;
            props.lang.clear();
            let style = doc.paragraph(para)?.props.style_id.clone();
            Some((style, props))
        };
        let head = self.doc.selection.head;
        let mut places: Vec<(NodeId, usize, usize, _)> = Vec::new();
        for para in self.doc.all_editable_paragraph_ids() {
            let Some(p) = self.doc.paragraph(para) else {
                continue;
            };
            let mut at = 0;
            for run in &p.runs {
                let end = at + run.logical_len();
                if matches!(&run.content, InlineKind::Text(t) if !t.trim().is_empty()) {
                    let look = looks(&self.doc, para, run);
                    match places.last_mut() {
                        Some(last) if last.0 == para && last.2 == at && last.3 == look => {
                            last.2 = end;
                        }
                        _ => places.push((para, at, end, look)),
                    }
                }
                at = end;
            }
        }
        let here = places.iter().position(|(para, start, end, _)| {
            *para == head.paragraph && (*start..=*end).contains(&head.byte_offset)
        });
        let Some(here) = here else {
            self.say("Put the cursor in some text first");
            return;
        };
        let count = places.iter().filter(|p| p.3 == places[here].3).count();
        let order = (here + 1..places.len()).chain(0..=here);
        let next = order.into_iter().find(|i| places[*i].3 == places[here].3);
        if let Some((para, start, end, _)) = next.map(|i| places[i].clone()) {
            self.doc.selection = Selection {
                anchor: DocPos::body(para, start),
                head: DocPos::body(para, end),
            };
            self.ensure_caret_visible();
            self.say(format!("{count} places look like this"));
        }
    }

    pub(super) fn check_accessibility(&mut self) {
        let issues = accessibility_issues(&self.doc);
        let places: Vec<DocPos> = issues.iter().map(|i| i.place).collect();
        let none = "No accessibility problems found";
        if let Some(i) = self.go_to_next(&places, false, none) {
            self.say(format!("{} of {}: {}", i + 1, issues.len(), issues[i].text));
        }
    }

    pub(super) fn insert_formula(&mut self, text: &str) {
        let code = format!("={}", text.trim().trim_start_matches('='));
        self.insert_inline(
            "Insert Formula",
            InlineKind::Field {
                code: code.clone(),
                cached_result: "0".into(),
            },
        );
        self.refresh_fields();
        let shown = self.fields().into_iter().any(|(.., c)| c == code);
        if !shown {
            self.say("The formula could not be added");
        }
    }

    /// Fields that need the clock or the name of the file.
    pub(crate) fn update_outside_fields(&self, doc: &mut Document) -> usize {
        let file = self.save_file_name();
        let author = self.doc.track_author.clone();
        let stats = self.stats;
        let mut count = 0;
        for p in doc.paragraphs.values_mut() {
            for run in &mut p.runs {
                let InlineKind::Field {
                    code,
                    cached_result,
                } = &mut run.content
                else {
                    continue;
                };
                let name = code
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_ascii_uppercase();
                let picture = code.split_once("\\@").map(|(_, rest)| {
                    let rest = rest.trim();
                    let quoted = rest.strip_prefix('"').and_then(|r| r.split('"').next());
                    quoted.unwrap_or_else(|| rest.split_whitespace().next().unwrap_or(""))
                });
                let new = match name.as_str() {
                    "DATE" => picture.map_or_else(super::insert::today, date_text),
                    "TIME" => date_text(picture.unwrap_or("HH:mm")),
                    "AUTHOR" | "USERNAME" => author.clone(),
                    "FILENAME" => file.clone(),
                    "NUMWORDS" => stats.words.to_string(),
                    "NUMCHARS" => stats.chars_no_spaces.to_string(),
                    _ => continue,
                };
                count += 1;
                *cached_result = new;
            }
        }
        count
    }

    pub(super) fn cut_to_spike(&mut self) {
        let sel = self.doc.selection;
        let Some(bundle) = kata_io::ClipboardBundle::from_selection(&self.doc, sel) else {
            self.say("Select what to collect first");
            return;
        };
        if sel.is_collapsed() {
            self.say("Select what to collect first");
            return;
        }
        self.spike.push(bundle);
        let before = self.edits_made;
        let (ops, para, offset) = self.delete_selection_ops(sel);
        let tx = Transaction::new("Cut to Spike", ops);
        let caret = Selection::caret(DocPos::body(para, offset));
        self.commit_tx(tx.with_selections(sel, caret));
        if self.edits_made == before {
            self.spike.pop();
        } else {
            self.say(format!(
                "{} pieces collected; Ctrl+Shift+F3 inserts them",
                self.spike.len()
            ));
        }
    }

    pub(super) fn insert_spike(&mut self) {
        if self.spike.is_empty() {
            self.say("Nothing collected yet; Ctrl+F3 cuts the selection into the spike");
            return;
        }
        for bundle in std::mem::take(&mut self.spike) {
            self.paste_bundle(&bundle, kata_io::PasteMode::KeepSource);
        }
    }
}
