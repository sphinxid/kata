//! Smaller tools: going back to the last edits, characters by their code, similar formatting,
//! formulas, dates in fields and the accessibility check.

use kata_model::{
    Block, DocOp, DocPos, Document, InlineKind, ResolvedRunProps, Run, Selection, Transaction,
};
use kata_primitives::{Color, NodeId};

use crate::controller::AppController;

/// Word goes through the last three places.
const PLACES: usize = 4;

/// A date the way a Word picture such as `dddd, d MMMM yyyy` asks for.
pub(crate) fn date_text(picture: &str) -> String {
    show_date(chrono::Local::now(), picture)
}

/// The same for a moment written as `2026-12-29T10:00:00Z`.
pub(crate) fn date_text_at(stamp: &str, picture: &str) -> Option<String> {
    let time = chrono::DateTime::parse_from_rfc3339(stamp).ok()?;
    Some(show_date(time.with_timezone(&chrono::Local), picture))
}

fn show_date(now: chrono::DateTime<chrono::Local>, picture: &str) -> String {
    moment(now).show(picture)
}

fn moment(now: chrono::DateTime<chrono::Local>) -> kata_model::Moment {
    use chrono::{Datelike, Timelike};
    kata_model::Moment {
        year: now.year(),
        month: now.month(),
        day: now.day(),
        hour: now.hour(),
        minute: now.minute(),
        second: now.second(),
    }
}

pub(crate) fn this_moment() -> kata_model::Moment {
    moment(chrono::Local::now())
}

/// What accessibility checkers complain about.
pub(crate) struct Issue {
    pub place: DocPos,
    pub text: String,
}

/// How well a color can be read on another one, from 1 to 21, as the web guidelines measure it.
pub(crate) fn contrast(a: Color, b: Color) -> f32 {
    let light = |c: Color| {
        let part = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(c.r) + 0.7152 * part(c.g) + 0.0722 * part(c.b) + 0.05
    };
    let (a, b) = (light(a), light(b));
    a.max(b) / a.min(b)
}

/// Features that Word 2007, 2010 or 2013 brought, and what older versions make of them.
pub(crate) fn compatibility_issues(doc: &Document) -> Vec<(&'static str, String)> {
    let mut found = Vec::new();
    let mut add = |count: usize, title: &'static str, text: &str| {
        if count > 0 {
            found.push((title, format!("{count} \u{d7}: {text}")));
        }
    };
    let runs = || doc.paragraphs.values().flat_map(|p| &p.runs);
    let math = runs().filter(|r| matches!(r.content, InlineKind::Math { .. }));
    add(
        math.count(),
        "Equations",
        "Word 97-2003 shows them as pictures that cannot be changed",
    );
    let glow = runs().filter(|r| r.props.effects.is_some());
    add(
        glow.count(),
        "Text effects",
        "Word 2007 and older leave out glow, reflection and gradients of text",
    );
    let shapes = doc.floats.values();
    let shapes = shapes.filter(|f| matches!(f.content, kata_model::FloatContent::Shape(_)));
    add(
        shapes.count(),
        "Shapes and text boxes",
        "Word 2007 and older show a simpler drawing",
    );
    let done = doc.comments.values().filter(|c| c.resolved);
    add(
        done.count(),
        "Resolved comments",
        "Word 2010 and older show them like all others",
    );
    let answers = doc.comments.values().filter(|c| c.parent_id.is_some());
    add(
        answers.count(),
        "Answers to comments",
        "Word 2010 and older show them as separate comments",
    );
    let sources = runs().filter(|r| {
        let InlineKind::Field { code, .. } = &r.content else {
            return false;
        };
        let name = kata_model::FieldCode::parse(code).name;
        matches!(name.as_str(), "CITATION" | "BIBLIOGRAPHY")
    });
    add(
        sources.count(),
        "Citations and bibliographies",
        "Word 97-2003 turns them into plain text",
    );
    let nested = doc.tables.values().filter(|t| {
        let cells = t.rows.iter().flat_map(|r| &r.cells);
        let mut blocks = cells.flat_map(|c| &c.blocks);
        blocks.any(|b| matches!(b, Block::Table(_)))
    });
    add(
        nested.count(),
        "Tables in tables",
        "Word 97 shows only their text",
    );
    found
}

pub(crate) fn accessibility_issues(doc: &Document) -> Vec<Issue> {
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
        let color = |v: &kata_model::ColorValue| v.resolve(&doc.theme, Color::WHITE);
        let paper = p.props.shading.as_ref().map_or(Color::WHITE, color);
        let mut offset = 0;
        for run in &p.runs {
            let start = offset;
            offset += run.logical_len();
            if !matches!(&run.content, InlineKind::Text(t) if !t.trim().is_empty()) {
                continue;
            }
            let Some(look) = doc.resolve_run_props(para, &run.props) else {
                continue;
            };
            let behind = look.highlight.or(look.shading).unwrap_or(paper);
            let large = look.size.0 >= 36 || (look.size.0 >= 28 && look.bold);
            if contrast(look.color, behind) < if large { 3.0 } else { 4.5 } {
                issues.push(Issue {
                    place: at(para, start),
                    text: "Hard to read: the text and its background have similar colors".into(),
                });
                break;
            }
        }
        for float in doc.floats.values().filter(|f| f.anchor_para == para) {
            if !float.hidden {
                issues.push(Issue {
                    place: at(para, 0),
                    text: "An object placed here is not in line with the text, so screen \
                           readers may miss it"
                        .into(),
                });
            }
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
        let is_joined =
            |c: &kata_model::TableCell| c.grid_span > 1 || c.v_merge != kata_model::VMerge::None;
        let mut cells = table.rows.iter().flat_map(|r| &r.cells);
        if let Some(cell) = cells.find(|c| is_joined(c))
            && let Some(Block::Paragraph(para)) = cell.blocks.first()
        {
            issues.push(Issue {
                place: at(*para, 0),
                text: "This table has merged cells, which are hard to follow for screen readers"
                    .into(),
            });
        }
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

/// Paragraph style and format of a piece of text.
type Look = Option<(Option<String>, ResolvedRunProps)>;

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
    /// Pieces of text, and how each looks.
    fn looks(&self) -> Vec<(NodeId, usize, usize, Look)> {
        let looks = |doc: &Document, para: NodeId, run: &Run| {
            let mut props = doc.resolve_run_props(para, &run.props)?;
            props.lang.clear();
            let style = doc.paragraph(para)?.props.style_id.clone();
            Some((style, props))
        };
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
        places
    }

    /// Selects everything that looks like the text at the cursor.
    pub(super) fn select_all_similar(&mut self) {
        let head = self.doc.selection.head;
        let places = self.looks();
        let here = places.iter().find(|(para, start, end, _)| {
            *para == head.paragraph && (*start..=*end).contains(&head.byte_offset)
        });
        let Some(here) = here else {
            self.say("Put the cursor in some text first");
            return;
        };
        let same = places.iter().filter(|p| p.3 == here.3);
        let ranges: Vec<_> = same.map(|p| (p.0, p.1, p.2)).collect();
        let count = ranges.len();
        self.select_ranges(ranges);
        self.say(format!("Selected {count} place(s)"));
    }

    pub(super) fn select_similar(&mut self) {
        let head = self.doc.selection.head;
        let places = self.looks();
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
                flags: kata_model::FieldFlags::default(),
            },
        );
        self.refresh_fields();
        let shown = self.fields().into_iter().any(|(.., c)| c == code);
        if !shown {
            self.say("The formula could not be added");
        }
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
