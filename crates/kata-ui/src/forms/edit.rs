//! Paste Special, sorting, dates, drop caps, `AutoCorrect`, finding formats and default formats.

use std::cmp::Ordering;

use kata_model::combined::{Combined, ENCLOSURES, Reading, ReadingAlign};
use kata_model::{
    Alignment, DocOp, DocPos, DropCap, InlineKind, LineSpacing, Paragraph, ParagraphProps,
    RunProps, Selection, ToggleProp, Transaction,
};
use kata_primitives::{HalfPt, NodeId, Twip};
use kata_review::{FindOptions, find_all_with_options, replace_all};

use super::styles::{describe_paragraph, describe_run};
use super::text::plain_props;
use super::{FormData, FormKind, Target, to_twips, twips};
use crate::commands::WordCommand;
use crate::controller::AppController;
use crate::form::{Form, Key, Unit};
use crate::settings::PageDefaults;

const PASTE_WAYS: [(&str, WordCommand); 3] = [
    (
        "Formatted text (keeps the look it had)",
        WordCommand::PasteSource,
    ),
    (
        "Formatted text (takes the look of this place)",
        WordCommand::PasteMerge,
    ),
    ("Unformatted text", WordCommand::PasteTextOnly),
];
/// Word's date and time formats for English.
const DATES: [&str; 17] = [
    "M/d/yyyy",
    "dddd, MMMM d, yyyy",
    "MMMM d, yyyy",
    "M/d/yy",
    "yyyy-MM-dd",
    "d-MMM-yy",
    "M.d.yyyy",
    "MMM. d, yy",
    "d MMMM yyyy",
    "dddd, d MMMM yyyy",
    "dd/MM/yyyy",
    "MMMM yy",
    "MMM-yy",
    "M/d/yyyy h:mm am/pm",
    "h:mm am/pm",
    "h:mm:ss am/pm",
    "HH:mm",
];
const SORT_TYPES: [&str; 3] = ["Text", "Number", "Date"];
const SEPARATORS: [(&str, char); 3] = [("Tabs", '\t'), ("Commas", ','), ("Semicolons", ';')];
const KEYS: [[Key; 3]; 3] = [
    ["by1", "type1", "order1"],
    ["by2", "type2", "order2"],
    ["by3", "type3", "order3"],
];

/// One of the "sort by" lines.
#[derive(Copy, Clone, Debug)]
pub(crate) struct SortKey {
    pub column: usize,
    pub kind: usize,
    pub descending: bool,
}

fn number_in(text: &str) -> Option<f64> {
    let plain: String = text
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '.' | '-'))
        .collect();
    plain.parse().ok()
}

pub(crate) fn date_in(text: &str) -> Option<chrono::NaiveDate> {
    let text = text.trim();
    [
        "%Y-%m-%d",
        "%m/%d/%Y",
        "%d/%m/%Y",
        "%m/%d/%y",
        "%d.%m.%Y",
        "%d-%m-%Y",
        "%d %B %Y",
        "%d %b %Y",
        "%B %d, %Y",
        "%b %d, %Y",
        "%d-%b-%y",
        "%d-%b-%Y",
    ]
    .iter()
    .find_map(|format| chrono::NaiveDate::parse_from_str(text, format).ok())
}

/// Entries without a value of the wanted kind come first, as in Word.
pub(crate) fn compare_as(a: &str, b: &str, kind: usize, case: bool) -> Ordering {
    match kind {
        1 => match (number_in(a), number_in(b)) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            (x, y) => x.is_some().cmp(&y.is_some()),
        },
        2 => date_in(a).cmp(&date_in(b)),
        _ => {
            let small = a.to_lowercase().cmp(&b.to_lowercase());
            if case {
                small.then_with(|| b.cmp(a))
            } else {
                small
            }
        }
    }
}

impl SortKey {
    fn compare(self, a: &str, b: &str, case: bool) -> Ordering {
        let order = compare_as(a, b, self.kind, case);
        if self.descending {
            order.reverse()
        } else {
            order
        }
    }
}

impl AppController {
    // ------------------------------------------------------------------------------------- paste

    pub(crate) fn paste_form(&self) -> Form {
        let mut f = Form::new(FormKind::PasteSpecial, "Paste Special", 420.0);
        let names: Vec<&str> = if self.clipboard_has_picture() {
            vec!["Picture"]
        } else {
            PASTE_WAYS.iter().map(|(name, _)| *name).collect()
        };
        f.list("as", "Paste as:", 12, 4, names, Some(0));
        f.note("The first keeps fonts and colors, the second only bold, italic and the like, and the third nothing but the words.");
        f
    }

    pub(super) fn apply_paste_form(&mut self, f: &Form) {
        let at = f.chosen("as").unwrap_or(0);
        self.run_word_command(PASTE_WAYS[at].1);
    }

    // -------------------------------------------------------------------------------------- sort

    pub(crate) fn sort_form(&self) -> Form {
        let table = self.find_containing_table(self.doc.selection.head.paragraph);
        let title = if table.is_some() { "Sort" } else { "Sort Text" };
        let mut f = Form::new(FormKind::Sort, title, 480.0);
        let columns: Vec<String> = if let Some((id, ..)) = table {
            let count = self.doc.tables[&id].grid_cols.len().max(1);
            (1..=count).map(|n| format!("Column {n}")).collect()
        } else {
            let whole = std::iter::once("Paragraphs".to_string());
            whole.chain((1..=9).map(|n| format!("Field {n}"))).collect()
        };
        for (n, [by, kind, order]) in KEYS.into_iter().enumerate() {
            let mut names = columns.clone();
            if n > 0 {
                names.insert(0, "(none)".into());
            }
            let at = match (n, table) {
                (0, Some((_, _, cell))) => cell.min(names.len() - 1),
                _ => 0,
            };
            f.pick(
                by,
                if n == 0 { "Sort by:" } else { "Then by:" },
                5,
                names,
                Some(at),
            );
            f.pick(kind, "Type:", 3, SORT_TYPES, Some(0));
            f.pick(order, "Order:", 4, ["Ascending", "Descending"], Some(0));
        }
        let headers = table.is_some_and(|(id, ..)| {
            let table = &self.doc.tables[&id];
            table.first_row || table.rows.first().is_some_and(|r| r.is_header)
        });
        f.check("headers", "The first line is a header", 6, Some(headers));
        f.check("case", "Case sensitive", 6, Some(false));
        if table.is_none() {
            let names = SEPARATORS.map(|(name, _)| name);
            f.pick("split", "Fields are separated by:", 6, names, Some(0));
        }
        f
    }

    pub(super) fn apply_sort_form(&mut self, f: &Form) -> Result<(), String> {
        let table = self.find_containing_table(self.doc.selection.head.paragraph);
        let keys: Vec<SortKey> = KEYS
            .into_iter()
            .enumerate()
            .filter_map(|(n, [by, kind, order])| {
                let at = f.chosen(by)?;
                Some(SortKey {
                    column: if n == 0 { at } else { at.checked_sub(1)? },
                    kind: f.chosen(kind)?,
                    descending: f.chosen(order) == Some(1),
                })
            })
            .collect();
        let case = f.is_on("case");
        let headers = usize::from(f.is_on("headers"));
        if table.is_some() {
            return self.sort_table_by(headers, |a, b| {
                let part = |cells: &[String], at: usize| cells.get(at).cloned().unwrap_or_default();
                keys.iter().fold(Ordering::Equal, |order, key| {
                    let (a, b) = (part(a, key.column), part(b, key.column));
                    order.then_with(|| key.compare(&a, &b, case))
                })
            });
        }
        let split = SEPARATORS[f.chosen("split").unwrap_or(0)].1;
        // Column 0 is the whole paragraph.
        let part = |text: &str, at: usize| match at.checked_sub(1) {
            Some(n) => text
                .split(split)
                .nth(n)
                .unwrap_or_default()
                .trim()
                .to_string(),
            None => text.to_string(),
        };
        self.sort_paragraphs_by(headers, |a, b| {
            keys.iter().fold(Ordering::Equal, |order, key| {
                let (a, b) = (part(a, key.column), part(b, key.column));
                order.then_with(|| key.compare(&a, &b, case))
            })
        })
    }

    // -------------------------------------------------------------------------------------- date

    pub(crate) fn date_form() -> Form {
        let mut f = Form::new(FormKind::DateTime, "Date and Time", 400.0);
        let shown = DATES.map(crate::commands::date_text);
        f.list("format", "Available formats:", 12, 10, shown, Some(0));
        f.check("field", "Update automatically", 12, Some(false));
        f
    }

    pub(super) fn apply_date_form(&mut self, f: &Form) {
        let picture = DATES[f.chosen("format").unwrap_or(0)];
        if f.is_on("field") {
            let name = if picture.starts_with(['h', 'H']) {
                "TIME"
            } else {
                "DATE"
            };
            self.insert_field(&format!("{name} \\@ \"{picture}\""));
        } else {
            self.insert_text_at_selection(&crate::commands::date_text(picture), 0, false);
        }
    }

    // ---------------------------------------------------------------------------------- drop cap

    /// The paragraph with the big letter and the one that flows around it.
    fn drop_cap_here(&self) -> Option<(NodeId, NodeId, DropCap)> {
        let here = self.doc.selection.head.paragraph;
        let ids = self.doc.story_paragraph_ids(here);
        let at = ids.iter().position(|id| *id == here)?;
        let cap = |at: usize| self.doc.paragraph(ids[at])?.props.drop_cap;
        let first = [Some(at), at.checked_sub(1)];
        let first = first.into_iter().flatten().find(|at| cap(*at).is_some())?;
        Some((ids[first], *ids.get(first + 1)?, cap(first)?))
    }

    pub(crate) fn drop_cap_form(&self) -> Form {
        let mut f = Form::new(FormKind::DropCap, "Drop Cap", 380.0);
        let own = self.drop_cap_here();
        let cap = own.map(|(.., cap)| cap);
        let at = cap.map_or(1, |c| if c.in_margin { 2 } else { 1 });
        f.pick(
            "place",
            "Position:",
            6,
            ["None", "Dropped", "In margin"],
            Some(at),
        );
        let props = match own {
            Some((id, ..)) => self
                .doc
                .paragraph(id)
                .and_then(|p| self.doc.resolve_run_props(id, &p.run_props_at(0))),
            None => Some(self.active_resolved_run_props()),
        };
        let font = props.map(|p| p.font_family).unwrap_or_default();
        let fonts = self.font_menu();
        let known = fonts.iter().position(|n| n.eq_ignore_ascii_case(&font));
        let fonts: Vec<String> = match known {
            Some(_) => fonts,
            None => std::iter::once(font).chain(fonts).collect(),
        };
        f.pick("font", "Font:", 6, fonts, Some(known.unwrap_or(0)));
        let lines = Some(cap.map_or(3.0, |c| f64::from(c.lines)));
        f.number(
            "lines",
            "Lines to drop:",
            6,
            Unit::Count,
            lines,
            1.0,
            (1.0, 10.0),
        );
        let far = Some(cap.map_or(0.0, |c| twips(c.distance)));
        f.number(
            "far",
            "Distance from text:",
            6,
            Unit::Inches,
            far,
            72.0,
            (0.0, 4_320.0),
        );
        f
    }

    pub(super) fn apply_drop_cap_form(&mut self, f: &Form) -> Result<(), String> {
        let place = f.chosen("place").unwrap_or(0);
        let font = f.chosen_text("font").unwrap_or_default().to_string();
        let cap = DropCap {
            lines: f.number_of("lines").unwrap_or(3.0) as u8,
            in_margin: place == 2,
            distance: to_twips(f.number_of("far").unwrap_or(0.0)),
        };
        self.set_drop_cap((place > 0).then_some(cap), &font)
    }

    pub(crate) fn set_drop_cap(&mut self, cap: Option<DropCap>, font: &str) -> Result<(), String> {
        let mut ops = Vec::new();
        let (first, rest, whole) = if let Some((first, rest, _)) = self.drop_cap_here() {
            (first, rest, false)
        } else {
            if cap.is_none() {
                return Ok(());
            }
            let here = self.doc.selection.head.paragraph;
            if self.doc.find_paragraph_location(here).is_none() {
                return Err("A drop cap needs a paragraph outside tables and notes".into());
            }
            (here, self.doc.alloc_node_id(), true)
        };
        let Some(p) = self.doc.paragraph(first).cloned() else {
            return Ok(());
        };
        if whole {
            // An opening quote goes along with the letter.
            let text = p.plain_text();
            let quote = text.starts_with(['"', '“', '‘', '\'', '«']);
            let len = p.next_grapheme_boundary(0);
            let len = if quote {
                p.next_grapheme_boundary(len)
            } else {
                len
            };
            if text.trim().is_empty() || len >= text.len() {
                return Err("The paragraph needs more text for a drop cap".into());
            }
            ops.push(DocOp::SplitParagraph {
                para: first,
                offset: len,
                new_id: rest,
                apply_next_style: false,
            });
        }
        let len = if whole {
            let end = p.next_grapheme_boundary(0);
            let quote = p.plain_text().starts_with(['"', '“', '‘', '\'', '«']);
            if quote {
                p.next_grapheme_boundary(end)
            } else {
                end
            }
        } else {
            p.logical_len()
        };
        let sel = self.doc.selection;
        let Some(cap) = cap else {
            let props = self.doc.paragraph(rest).map(|p| p.props.clone());
            ops.push(DocOp::ClearDirectRunFormat {
                para: first,
                start: 0,
                end: len,
            });
            ops.push(DocOp::SetParagraphProps {
                para: first,
                props: props.unwrap_or_default(),
            });
            ops.push(DocOp::MergeParagraphWithNext { para: first });
            let after = Selection::caret(DocPos::body(first, 0));
            let tx = Transaction::new("Remove Drop Cap", ops).untracked();
            self.commit_tx(tx.with_selections(sel, after));
            return Ok(());
        };
        let body = if whole { first } else { rest };
        let (size, raise, high) = self.drop_cap_size(body, font, cap.lines);
        let mut props = ParagraphProps {
            style_id: p.props.style_id.clone(),
            drop_cap: Some(cap),
            ..ParagraphProps::default()
        };
        props.line_spacing = Some(LineSpacing::Exact(high));
        props.space_after = Some(Twip::ZERO);
        props.space_before = Some(Twip::ZERO);
        props.first_line_indent = Some(Twip::ZERO);
        props.keep_next = Some(true);
        props.alignment = Some(Alignment::Left);
        ops.push(DocOp::SetParagraphProps { para: first, props });
        ops.push(DocOp::FormatRange {
            para: first,
            start: 0,
            end: len,
            delta: RunProps {
                font: Some(kata_model::FontRef::Direct(font.to_string())),
                size: Some(size),
                raise: Some(raise),
                ..RunProps::default()
            },
        });
        let after = Selection::caret(DocPos::body(rest, 0));
        let tx = Transaction::new("Drop Cap", ops).untracked();
        self.commit_tx(tx.with_selections(sel, if whole { after } else { sel }));
        Ok(())
    }

    /// Size and height with which a letter is as high as some lines and stands on the last.
    fn drop_cap_size(&self, body: NodeId, font: &str, lines: u8) -> (HalfPt, Twip, Twip) {
        let fonts = self.fonts();
        let run = self.doc.paragraph(body).map(|p| p.run_props_at(0));
        let run = run.and_then(|r| self.doc.resolve_run_props(body, &r));
        let run = run.unwrap_or_else(|| self.active_resolved_run_props());
        let shown = self.layout.pages.iter().flat_map(|p| p.own_lines());
        let line = shown.map(|l| &l.line).find(|l| l.para_id == body);
        let text_font = fonts.resolve_font(&run.font_family, run.bold, run.italic);
        let (ascent, _, high) = fonts.line_metrics_twips(text_font, run.size);
        let step = line.map_or(high, |l| l.height);
        let ascent = line.map_or(ascent, |l| l.baseline);
        // The part of the size that a capital letter takes.
        let capital = |name: &str| {
            let id = fonts.resolve_font(name, false, false);
            let (glyph, _) = fonts.measure_char(id, HalfPt(2000), 'H');
            let top = fonts
                .glyph_outline(id, glyph, 1000.0)
                .iter()
                .fold(0.0_f64, |top, s| {
                    let high = std::cell::Cell::new(top);
                    let _ = s.map(|x, y| {
                        high.set(high.get().max(-y));
                        (x, y)
                    });
                    high.get()
                });
            if top > 100.0 { top / 1000.0 } else { 0.7 }
        };
        let count = f64::from(lines.max(1));
        let step = f64::from(step.0);
        let wanted =
            (count - 1.0) * step + capital(&run.font_family) * f64::from(run.size.to_twip().0);
        let size = wanted / capital(font);
        let size = HalfPt((size / 10.0).round().clamp(2.0, 3276.0) as u16);
        let high = count * step;
        // Lines of an exact height have their baseline at four fifths.
        let raise = 0.8 * high - ((count - 1.0) * step + f64::from(ascent.0));
        // Files keep it in half points.
        (
            size,
            to_twips((raise / 10.0).round() * 10.0),
            to_twips(high),
        )
    }

    // ------------------------------------------------- readings above words, enclosed characters

    /// The selected piece of one paragraph with its text, or the combined characters there.
    fn combined_here(&self) -> Option<(NodeId, usize, usize, String, Option<Combined>)> {
        let sel = self.doc.selection;
        let para = sel.head.paragraph;
        let p = self.doc.paragraph(para)?;
        if sel.anchor.paragraph != para {
            return None;
        }
        let (a, b) = (sel.anchor.byte_offset, sel.head.byte_offset);
        let (a, b) = (a.min(b), a.max(b));
        let mut at = 0;
        for run in &p.runs {
            let end = at + run.logical_len();
            if let InlineKind::Field { code, .. } = &run.content
                && let Some(combined) = Combined::parse(code)
                && a >= at
                && b <= end
                && (a, b) != (end, end)
            {
                let text = combined.text().to_string();
                return Some((para, at, end, text, Some(combined)));
            }
            at = end;
        }
        let text = p.plain_text().get(a..b)?.to_string();
        Some((para, a, b, text, None))
    }

    pub(crate) fn reading_form(&self) -> Form {
        let mut f = Form::new(FormKind::PhoneticGuide, "Phonetic Guide", 420.0);
        let here = self.combined_here();
        let (base, own) = match &here {
            Some((.., text, own)) => (text.clone(), own.clone()),
            None => (String::new(), None),
        };
        let own = match own {
            Some(Combined::Reading(r)) => Some(r),
            _ => None,
        };
        let size = self.active_resolved_run_props().size.0;
        f.text("base", "Base text:", 6, base);
        f.text(
            "ruby",
            "Reading above it:",
            6,
            own.as_ref().map_or("", |r| &r.text),
        );
        let names = ReadingAlign::ALL.map(|a| a.3);
        let align = own.as_ref().map_or(ReadingAlign::default(), |r| r.align);
        let align = ReadingAlign::ALL.iter().position(|a| a.0 == align);
        f.pick("align", "Alignment:", 6, names, align);
        let small = own.as_ref().map_or(size / 2, |r| r.size);
        let points = |half: u16| Some(f64::from(half) * 10.0);
        let limits = (40.0, 1_440.0);
        f.number(
            "size",
            "Size:",
            3,
            Unit::Points,
            points(small),
            20.0,
            limits,
        );
        let up = own
            .as_ref()
            .map_or(size, |r| r.raise.saturating_sub(size * 19 / 20));
        let up = if own.is_some() { points(up) } else { Some(0.0) };
        f.number("up", "Offset:", 3, Unit::Points, up, 20.0, (0.0, 1_440.0));
        f.note("Leave the reading empty to take it away.");
        f.focus_on("ruby");
        f
    }

    pub(super) fn apply_reading_form(&mut self, f: &Form) -> Result<(), String> {
        let half = |key: Key| (f.number_of(key).unwrap_or(0.0) / 10.0).round() as u16;
        let base = f.text_of("base").to_string();
        let text = f.text_of("ruby").trim().to_string();
        let at = f.chosen("align").unwrap_or(0);
        let size = self.active_resolved_run_props().size.0;
        let combined = (!text.is_empty()).then(|| {
            Combined::Reading(Reading {
                base: base.clone(),
                text,
                size: half("size"),
                raise: size * 19 / 20 + half("up"),
                align: ReadingAlign::ALL[at].0,
            })
        });
        self.put_combined("Phonetic Guide", base, combined)
    }

    pub(crate) fn enclose_form(&self) -> Form {
        let mut f = Form::new(FormKind::EncloseCharacters, "Enclose Characters", 380.0);
        let here = self.combined_here();
        let (text, shape) = match here {
            Some((.., text, Some(Combined::Enclosed { shape, .. }))) => (text, Some(shape)),
            Some((.., text, _)) => (text, None),
            None => (String::new(), None),
        };
        f.text("text", "Text (up to three characters):", 12, text);
        let names = ["None", "Circle", "Square", "Triangle", "Diamond"];
        let at = shape.and_then(|s| ENCLOSURES.iter().position(|e| *e == s));
        f.pick(
            "shape",
            "Enclosure:",
            6,
            names,
            Some(at.map_or(1, |n| n + 1)),
        );
        f.pick(
            "way",
            "Style:",
            6,
            ["Shrink text", "Enlarge symbol"],
            Some(0),
        );
        f.focus_on("text");
        f
    }

    pub(super) fn apply_enclose_form(&mut self, f: &Form) -> Result<(), String> {
        let text = f.text_of("text").trim().to_string();
        let shape = f.chosen("shape").and_then(|n| n.checked_sub(1));
        if shape.is_some() && text.chars().count() > 3 {
            return Err("Only up to three characters can be enclosed".into());
        }
        let enclosed = shape.map(|n| Combined::Enclosed {
            shape: ENCLOSURES[n],
            text: text.clone(),
        });
        let larger = f.chosen("way") == Some(1) && enclosed.is_some();
        self.put_combined("Enclose Characters", text, enclosed)?;
        if larger {
            let size = self.active_resolved_run_props().size.0;
            let size = Some(HalfPt(size.saturating_mul(3) / 2));
            self.edit_ranges("Enlarge Symbol", |(para, start, end)| DocOp::FormatRange {
                para,
                start,
                end,
                delta: RunProps {
                    size,
                    ..RunProps::default()
                },
            });
        }
        Ok(())
    }

    fn put_combined(
        &mut self,
        label: &str,
        text: String,
        combined: Option<Combined>,
    ) -> Result<(), String> {
        if text.trim().is_empty() {
            return Err("Type or select some text first".into());
        }
        let Some((para, start, end, ..)) = self.combined_here() else {
            return Err("Select text within one paragraph".into());
        };
        let Some(p) = self.doc.paragraph(para) else {
            return Ok(());
        };
        let props = p.run_props_at(if end > start { start + 1 } else { start });
        let mut ops = Vec::new();
        if end > start {
            ops.push(DocOp::DeleteRange { para, start, end });
        }
        let length = text.len();
        ops.push(match combined {
            Some(combined) => DocOp::InsertInline {
                para,
                offset: start,
                item: InlineKind::Field {
                    code: combined.code(),
                    cached_result: text,
                    flags: kata_model::FieldFlags::default(),
                },
                props,
            },
            None => DocOp::InsertText {
                para,
                offset: start,
                text,
                props,
            },
        });
        let after = Selection {
            anchor: DocPos::body(para, start),
            head: DocPos::body(para, start + length),
        };
        let tx = Transaction::new(label, ops);
        self.commit_tx(tx.with_selections(self.doc.selection, after));
        Ok(())
    }

    // ------------------------------------------------------------------------------- AutoCorrect

    pub(crate) fn auto_correct_form(&self) -> Form {
        let rules = &self.settings.auto_correct;
        let mut f = Form::new(FormKind::AutoCorrect, "AutoCorrect", 480.0);
        f.tab("AutoCorrect");
        for (key, label, on) in [
            ("two", "Correct TWo INitial CApitals", rules.two_capitals),
            (
                "sentences",
                "Capitalize first letter of sentences",
                rules.sentences,
            ),
            ("days", "Capitalize names of days", rules.days),
            ("replace", "Replace text as you type", rules.replace),
        ] {
            f.check(key, label, 12, Some(on));
        }
        f.text("from", "Replace:", 4, "");
        f.text("with", "With:", 4, "");
        f.button("add", "Add", 2);
        f.button("delete", "Delete", 2);
        f.list("entries", "", 12, 8, Vec::<String>::new(), None);
        f.tab("AutoFormat As You Type");
        f.title("Replace as you type");
        for (key, label, on) in [
            (
                "quotes",
                "\"Straight quotes\" with “smart quotes”",
                rules.quotes,
            ),
            (
                "ordinals",
                "Ordinals (1st) with superscript",
                rules.ordinals,
            ),
            (
                "fractions",
                "Fractions (1/2) with fraction character (½)",
                rules.fractions,
            ),
            ("dashes", "Hyphens (--) with dash (—)", rules.dashes),
            (
                "links",
                "Internet and mail addresses with links",
                rules.links,
            ),
        ] {
            f.check(key, label, 12, Some(on));
        }
        f.title("Apply as you type");
        f.check(
            "lists",
            "Bulleted and numbered lists",
            12,
            Some(rules.lists),
        );
        f.check(
            "borders",
            "Border lines (--- and Enter)",
            12,
            Some(rules.borders),
        );
        f.tab("Exceptions");
        let words: Vec<&str> = rules
            .capital_exceptions
            .iter()
            .map(String::as_str)
            .collect();
        f.text(
            "keep",
            "Words that keep two capitals at the start:",
            12,
            words.join(", "),
        );
        f.data = FormData::AutoCorrect(Box::new(rules.clone()));
        f.tab = 0;
        Self::list_entries(&mut f, "");
        f
    }

    fn list_entries(f: &mut Form, typed: &str) {
        let FormData::AutoCorrect(rules) = &f.data else {
            return;
        };
        let entries = rules.entries();
        let at = entries.keys().position(|from| from.starts_with(typed));
        let names = entries
            .iter()
            .map(|(from, to)| format!("{from}   \u{2192}   {to}"));
        f.set_options("entries", names.collect(), at.filter(|_| !typed.is_empty()));
    }

    pub(super) fn auto_correct_changed(f: &mut Form, key: Key) {
        match key {
            "from" => {
                let typed = f.text_of(key).to_string();
                Self::list_entries(f, &typed);
            }
            "entries" => {
                let FormData::AutoCorrect(rules) = &f.data else {
                    return;
                };
                let entry = f
                    .chosen(key)
                    .and_then(|at| rules.entries().into_iter().nth(at));
                if let Some((from, to)) = entry {
                    f.set_text("from", from);
                    f.set_text("with", to);
                }
            }
            _ => {}
        }
    }

    pub(super) fn press_in_auto_correct(f: &mut Form, key: Key) {
        let from = f.text_of("from").trim().to_string();
        let to = f.text_of("with").to_string();
        if from.is_empty() || (key == "add" && to.is_empty()) {
            f.error = Some("Type what to replace and what with".into());
            return;
        }
        let FormData::AutoCorrect(rules) = &mut f.data else {
            return;
        };
        if key == "add" {
            rules.add(&from, &to);
        } else {
            rules.remove(&from);
            f.set_text("from", "");
            f.set_text("with", "");
        }
        Self::list_entries(f, if key == "add" { &from } else { "" });
    }

    pub(super) fn apply_auto_correct(&mut self, f: &Form) {
        let FormData::AutoCorrect(rules) = &f.data else {
            return;
        };
        let mut rules = (**rules).clone();
        for (key, slot) in [
            ("two", &mut rules.two_capitals),
            ("sentences", &mut rules.sentences),
            ("days", &mut rules.days),
            ("replace", &mut rules.replace),
            ("quotes", &mut rules.quotes),
            ("ordinals", &mut rules.ordinals),
            ("fractions", &mut rules.fractions),
            ("dashes", &mut rules.dashes),
            ("links", &mut rules.links),
            ("lists", &mut rules.lists),
            ("borders", &mut rules.borders),
        ] {
            *slot = f.is_on(key);
        }
        let words = f.text_of("keep").split([',', ' ', ';']);
        let words = words.map(str::trim).filter(|w| !w.is_empty());
        rules.capital_exceptions = words.map(String::from).collect();
        // Words that were typed but not added count too.
        let (from, to) = (f.text_of("from").trim(), f.text_of("with"));
        if f.was_changed("with") && !from.is_empty() && !to.is_empty() {
            rules.add(from, to);
        }
        self.settings.auto_correct = rules;
        self.save_settings();
    }

    /// Keeps the settings for the next start.
    pub(crate) fn save_settings(&mut self) {
        self.settings_saved += 1;
        if let Some(path) = self.settings_path.clone()
            && let Err(e) = self.settings.save(&path)
        {
            self.say(format!("Could not save the settings: {e}"));
        }
    }

    // ------------------------------------------------------------------------------------- find

    pub(crate) fn find_form(&self) -> Form {
        let mut f = Form::new(FormKind::Find, "Find and Replace", 540.0);
        f.text("find", "Find what:", 12, self.find_query.clone());
        f.note("Format: any");
        f.text("with", "Replace with:", 12, self.replace_query.clone());
        f.note("Format: as it was");
        f.check("case", "Match case", 4, Some(self.find_match_case));
        f.check("word", "Find whole words only", 4, Some(false));
        f.check("wild", "Use wildcards", 4, Some(self.find_wildcards));
        f.title("Format");
        let styles = std::iter::once("(any style)".to_string());
        let styles = styles.chain(self.style_list(true).into_iter().map(|(_, n)| n));
        f.pick("style", "Style to find:", 6, styles, Some(0));
        f.pick(
            "side",
            "The buttons below set the format of:",
            6,
            ["Find what", "Replace with"],
            Some(0),
        );
        f.button("format", "Font...", 3);
        f.button("no_format", "No Formatting", 3);
        f.button("next", "Find Next", 3);
        f.button("all", "Select All", 3);
        f.button("one", "Replace", 3);
        f.button("every", "Replace All", 3);
        f.ok = "Close";
        f.data = FormData::Find(Box::default());
        f.focus_on("find");
        f
    }

    fn find_options(&self, f: &Form) -> FindOptions {
        let FormData::Find(formats) = &f.data else {
            return FindOptions::default();
        };
        let style = f.chosen("style").and_then(|n| n.checked_sub(1));
        let style = style.and_then(|n| self.style_list(true).into_iter().nth(n));
        FindOptions {
            case_sensitive: f.is_on("case"),
            whole_word: f.is_on("word"),
            use_wildcards: f.is_on("wild"),
            format: (formats.0 != RunProps::default()).then(|| formats.0.clone()),
            style: style.map(|(id, _)| id),
            ..FindOptions::default()
        }
    }

    pub(super) fn press_in_find(&mut self, key: Key) {
        let Some(mut form) = self.form.take() else {
            return;
        };
        let replacing = form.chosen("side") == Some(1);
        match key {
            "format" => {
                self.form = Some(form);
                self.open_form(FormKind::Font(Target::Find));
                return;
            }
            "no_format" => {
                if let FormData::Find(formats) = &mut form.data {
                    let slot = if replacing {
                        &mut formats.1
                    } else {
                        &mut formats.0
                    };
                    *slot = RunProps::default();
                }
            }
            _ => {
                if let Err(why) = self.search_with(&form, key) {
                    form.error = Some(why);
                } else {
                    form.error = self.status_message.take();
                }
            }
        }
        Self::show_find_formats(&mut form);
        self.form = Some(form);
    }

    pub(super) fn show_find_formats(f: &mut Form) {
        let FormData::Find(formats) = &f.data else {
            return;
        };
        let name = |p: &RunProps, none: &str| {
            let text = describe_run(p);
            format!(
                "Format: {}",
                if text.is_empty() { none.into() } else { text }
            )
        };
        let texts = [name(&formats.0, "any"), name(&formats.1, "as it was")];
        let notes = f.parts.iter_mut();
        let notes = notes.filter(|p| matches!(p.input, crate::form::Input::Note));
        for (part, text) in notes.zip(texts) {
            part.label = text;
        }
    }

    /// The formats a Font dialog in "Find" changes.
    pub(crate) fn find_format(&mut self) -> Option<&mut RunProps> {
        let form = self.forms_below.last_mut()?;
        let replacing = form.chosen("side") == Some(1);
        let FormData::Find(formats) = &mut form.data else {
            return None;
        };
        Some(if replacing {
            &mut formats.1
        } else {
            &mut formats.0
        })
    }

    fn search_with(&mut self, f: &Form, key: Key) -> Result<(), String> {
        let query = f.text_of("find").to_string();
        let with = f.text_of("with").to_string();
        let options = self.find_options(f);
        let FormData::Find(formats) = &f.data else {
            return Ok(());
        };
        let new_format = (formats.1 != RunProps::default()).then(|| formats.1.clone());
        if query.is_empty() && options.format.is_none() && options.style.is_none() {
            return Err("Type what to find, or choose a format".into());
        }
        self.find_query.clone_from(&query);
        self.replace_query.clone_from(&with);
        (self.find_match_case, self.find_wildcards) =
            (options.case_sensitive, options.use_wildcards);
        // An empty "Replace with" and a format changes only the look.
        let keep_text = with.is_empty() && new_format.is_some();
        let with = if keep_text { None } else { Some(with) };
        if key == "every" {
            let count = replace_all(
                &mut self.doc,
                &query,
                with.as_deref(),
                &options,
                new_format.as_ref(),
            );
            let count = count.map_err(|_| "This pattern cannot be used".to_string())?;
            if count > 0 {
                self.edited();
            }
            self.say(format!("Replaced {count} time(s)"));
            return Ok(());
        }
        let found = find_all_with_options(&self.doc, &query, &options);
        let mut found = found.map_err(|_| "This pattern cannot be used".to_string())?;
        let order = self.doc.all_editable_paragraph_ids();
        let place = |id: NodeId| order.iter().position(|o| *o == id).unwrap_or(usize::MAX);
        found.sort_by_key(|m| (place(m.paragraph), m.start));
        if found.is_empty() {
            return Err("Nothing was found".into());
        }
        let ranges: Vec<_> = found
            .iter()
            .map(|m| (m.paragraph, m.start, m.end))
            .collect();
        if key == "all" {
            let count = ranges.len();
            self.select_ranges(ranges);
            self.say(format!("Selected {count} place(s)"));
            return Ok(());
        }
        let sel = self.doc.selection;
        let start = |s: Selection| {
            let (a, b) = (s.anchor.byte_offset, s.head.byte_offset);
            if s.anchor.paragraph == s.head.paragraph {
                a.min(b)
            } else {
                b
            }
        };
        let selected = |r: &(NodeId, usize, usize)| {
            r.0 == sel.head.paragraph
                && sel.anchor.paragraph == sel.head.paragraph
                && r.1 == start(sel)
                && r.2 == sel.anchor.byte_offset.max(sel.head.byte_offset)
        };
        if key == "one"
            && let Some(&(para, from, to)) = ranges.iter().find(|r| selected(r))
        {
            let length = self.doc.paragraph(para).map_or(0, Paragraph::logical_len);
            let options = FindOptions {
                only: Some((para, from)),
                ..options
            };
            let done = replace_all(
                &mut self.doc,
                &query,
                with.as_deref(),
                &options,
                new_format.as_ref(),
            );
            done.map_err(|_| "This pattern cannot be used".to_string())?;
            self.edited();
            // Goes on after the new text, not in it.
            let left = self.doc.paragraph(para).map_or(0, Paragraph::logical_len);
            let end = (left + to).saturating_sub(length).max(from);
            self.doc.selection = Selection::caret(DocPos::body(para, end));
            let mut again = f.clone();
            again.data = f.data.clone();
            return self.search_with(&again, "next").or(Ok(()));
        }
        let here = (place(sel.head.paragraph), sel.head.byte_offset);
        let collapsed = sel.is_collapsed();
        let next = ranges.iter().find(|r| {
            let at = (place(r.0), r.1);
            if collapsed {
                at >= here
            } else {
                at >= here && !selected(r)
            }
        });
        let at = next.or(ranges.first()).copied();
        if let Some((para, from, to)) = at {
            self.doc.selection = Selection {
                anchor: DocPos::body(para, from),
                head: DocPos::body(para, to),
            };
            self.ensure_caret_visible();
            let n = ranges
                .iter()
                .position(|r| *r == (para, from, to))
                .unwrap_or(0);
            self.say(format!("{} of {}", n + 1, ranges.len()));
        }
        Ok(())
    }

    // --------------------------------------------------------------------------- default formats

    /// Asks where the formats of the dialog below are to be the default.
    pub(super) fn default_form(&mut self) -> Form {
        let mut defaults = super::Defaults::default();
        let below = self.form.clone();
        let mut f = Form::new(FormKind::SetDefault, "Set As Default", 420.0);
        if let Some(below) = below {
            let what = match below.kind {
                FormKind::Font(_) => {
                    let base = self.run_props_of(Target::Selection).into_iter().next();
                    let mut font = base.as_ref().map(plain_props).unwrap_or_default();
                    match Self::font_delta(&below) {
                        Ok(delta) => font.apply_delta(&delta),
                        Err(why) => f.error = Some(why),
                    }
                    // A mark on a single place is no default.
                    (font.highlight, font.shading, font.border) = (None, None, None);
                    for prop in [&mut font.bold, &mut font.italic, &mut font.vanish] {
                        if *prop == ToggleProp::ForceOff {
                            *prop = ToggleProp::Inherit;
                        }
                    }
                    let text = describe_run(&RunProps {
                        font: font.font.clone(),
                        size: font.size,
                        bold: font.bold,
                        italic: font.italic,
                        color: font.color.clone(),
                        ..RunProps::default()
                    });
                    defaults.font = Some(font);
                    text
                }
                FormKind::Paragraph(_) => {
                    let props = self.paragraph_defaults(&below);
                    let text = describe_paragraph(&props);
                    defaults.paragraph = Some(props);
                    text
                }
                _ => {
                    let props = self.page_of_form(&below);
                    defaults.page = Some(PageDefaults::of(&props));
                    "Paper size, orientation and margins".into()
                }
            };
            f.note(what);
        }
        let to = ["This document only", "This and all new documents"];
        f.pick("to", "Use this format by default in:", 12, to, Some(0));
        f.data = FormData::Defaults(Box::new(defaults));
        f
    }

    pub(super) fn apply_defaults(&mut self, f: &Form) {
        let FormData::Defaults(defaults) = &f.data else {
            return;
        };
        let defaults = (**defaults).clone();
        let mut ops = Vec::new();
        if let Some(mut style) = self.doc.styles.styles.get("Normal").cloned() {
            if let Some(font) = &defaults.font {
                style.rpr.apply_delta(font);
            }
            if let Some(paragraph) = &defaults.paragraph {
                style.ppr.apply_delta(paragraph);
            }
            if self.doc.styles.styles.get("Normal") != Some(&style) {
                ops.push(DocOp::UpsertStyle {
                    style: Box::new(style),
                });
            }
        }
        if let Some(page) = &defaults.page {
            for (section_idx, section) in self.doc.sections.iter().enumerate() {
                let mut props = section.props.clone();
                page.apply(&mut props);
                if props != section.props {
                    ops.push(DocOp::SetSectionProps { section_idx, props });
                }
            }
        }
        if !ops.is_empty() {
            self.commit_tx(Transaction::new("Set As Default", ops));
        }
        if f.chosen("to") == Some(1) {
            if let Some(font) = &defaults.font {
                self.settings.font.apply_delta(font);
            }
            if let Some(paragraph) = &defaults.paragraph {
                self.settings.paragraph.apply_delta(paragraph);
            }
            if defaults.page.is_some() {
                self.settings.page = defaults.page;
            }
            self.save_settings();
        }
        self.say("The default format is set");
    }

    /// The text of the paragraphs that sorting works on, for checks before.
    pub(crate) fn sort_range(&self) -> Option<(usize, Vec<usize>)> {
        let selected = self.selected_paragraphs();
        let first = self.doc.find_paragraph_location(*selected.first()?)?;
        let section = first.0;
        let blocks = &self.doc.sections[section].blocks;
        let is_text = |n: &usize| matches!(blocks[*n], kata_model::Block::Paragraph(_));
        if selected.len() > 1 {
            let last = self.doc.find_paragraph_location(*selected.last()?)?;
            let end = if last.0 == section {
                last.1
            } else {
                blocks.len() - 1
            };
            return Some((section, (first.1..=end).filter(is_text).collect()));
        }
        Some((section, (0..blocks.len()).filter(is_text).collect()))
    }

    pub(crate) fn text_of_paragraph(&self, id: NodeId) -> String {
        self.doc
            .paragraph(id)
            .map(Paragraph::plain_text)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_dates_sort_by_value() {
        assert_eq!(compare_as("9 kg", "10 kg", 1, false), Ordering::Less);
        assert_eq!(compare_as("no number", "-3", 1, false), Ordering::Less);
        assert_eq!(
            compare_as("2 May 2024", "3 April 2025", 2, false),
            Ordering::Less
        );
        assert_eq!(
            compare_as("12/31/2023", "2024-01-01", 2, false),
            Ordering::Less
        );
        assert_eq!(compare_as("apple", "Banana", 0, false), Ordering::Less);
        assert_eq!(compare_as("apple", "Apple", 0, true), Ordering::Less);
    }
}
