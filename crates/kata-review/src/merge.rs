//! Mail merge: makes one letter, label or entry for each person on a list.

use std::collections::BTreeMap;

use kata_model::field::{NESTED_START, expand};
use kata_model::{
    AddressPart, Block, Document, FieldCode, InlineKind, MergeKind, MergeSettings, Moment, NumFmt,
    RecipientList, Run, UndoStack, plain_number,
};
use kata_primitives::NodeId;

use crate::fields::{compare, put_runs};
use crate::formula::{self, Cells};

/// The usual address, as Word writes it.
pub const ADDRESS_FORMAT: &str = "<<_TITLE0_ >><<_FIRST0_>><< _LAST0_>><< _SUFFIX0_>>\n<<_COMPANY_\n>><<_STREET1_\n>><<_STREET2_\n>><<_CITY_>><<, _STATE_>><< _POSTAL_>><<\n_COUNTRY_>>";

/// What a field asks for while letters are made: `ASK` and `FILLIN`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub prompt: String,
    pub usual: String,
}

#[derive(Debug)]
pub struct Merged {
    pub document: Document,
    /// How many letters, sheets of labels or entries were made
    pub count: usize,
}

/// Fills in the fields of one document after the other.
struct Merge<'a> {
    list: &'a RecipientList,
    how: &'a MergeSettings,
    /// Rows that take part
    rows: Vec<usize>,
    at: usize,
    made: usize,
    matched: BTreeMap<AddressPart, usize>,
    answers: &'a BTreeMap<String, String>,
    variables: BTreeMap<String, String>,
    skip: bool,
}

impl<'a> Merge<'a> {
    fn new(
        list: &'a RecipientList,
        how: &'a MergeSettings,
        rows: Vec<usize>,
        answers: &'a BTreeMap<String, String>,
    ) -> Self {
        Self {
            list,
            how,
            rows,
            at: 0,
            made: 0,
            matched: list.matched(&how.matches),
            answers,
            variables: BTreeMap::new(),
            skip: false,
        }
    }

    fn value(&self, column: usize) -> &str {
        let row = self.rows.get(self.at).and_then(|r| self.list.rows.get(*r));
        row.and_then(|r| r.get(column)).map_or("", String::as_str)
    }

    fn part(&self, part: AddressPart) -> &str {
        self.matched.get(&part).map_or("", |c| self.value(*c))
    }

    /// The code with the results of the fields inside of it.
    fn plain(&mut self, code: &str) -> String {
        if !code.contains(NESTED_START) {
            return code.to_string();
        }
        expand(code, &mut |inner| self.show(inner).unwrap_or_default())
    }

    /// What a field shows. `None`: it has nothing to do with the merge.
    fn show(&mut self, code: &str) -> Option<String> {
        let has_nested = code.contains(NESTED_START);
        let text = self.plain(code);
        let parsed = FieldCode::parse(&text);
        let answer = |merge: &Self, prompt: &str| {
            let given = merge.answers.get(prompt).cloned();
            given.unwrap_or_else(|| parsed.value("d").unwrap_or("").to_string())
        };
        let number = |n: usize| {
            let n = u32::try_from(n).unwrap_or(u32::MAX);
            Some(parsed.number(n, NumFmt::Decimal))
        };
        match parsed.name.as_str() {
            "MERGEFIELD" => {
                let name = parsed.target()?;
                let own = self.list.column(name);
                let mapped = || {
                    let part = AddressPart::of_name(name);
                    part.and_then(|p| self.matched.get(&p).copied())
                };
                let column = if parsed.has("m") {
                    mapped().or(own)
                } else {
                    own.or_else(mapped)
                };
                let value = column.map_or("", |c| self.value(c));
                if value.is_empty() {
                    return Some(String::new());
                }
                let shown = parsed.with_case(formatted(value, &parsed));
                let around = |switch| parsed.value(switch).unwrap_or("");
                Some(format!("{}{shown}{}", around("b"), around("f")))
            }
            "ADDRESSBLOCK" => Some(self.address(&parsed)),
            "GREETINGLINE" => Some(self.greeting(&parsed)),
            "MERGEREC" => number(self.rows.get(self.at).map_or(0, |r| r + 1)),
            "MERGESEQ" => number(self.made + 1),
            "NEXT" => {
                self.at += 1;
                Some(String::new())
            }
            "NEXTIF" => {
                if compare(parsed.args.get(..3)?) {
                    self.at += 1;
                }
                Some(String::new())
            }
            "SKIPIF" => {
                self.skip |= compare(parsed.args.get(..3)?);
                Some(String::new())
            }
            "IF" => {
                let yes = compare(parsed.args.get(..3)?);
                let text = parsed.args.get(if yes { 3 } else { 4 });
                Some(parsed.with_case(text.cloned().unwrap_or_default()))
            }
            "SET" => {
                let mut args = parsed.args.iter().cloned();
                self.variables
                    .insert(args.next()?, args.next().unwrap_or_default());
                Some(String::new())
            }
            "ASK" => {
                let prompt = parsed.args.get(1)?;
                let given = answer(self, prompt);
                self.variables.insert(parsed.args[0].clone(), given);
                Some(String::new())
            }
            "FILLIN" => Some(answer(self, parsed.args.first().map_or("", String::as_str))),
            "REF" => {
                let value = self.variables.get(parsed.target()?)?;
                Some(parsed.with_case(value.clone()))
            }
            "=" if has_nested => {
                let grid = &Vec::new();
                let cells = Cells {
                    grid,
                    row: 0,
                    col: 0,
                };
                formula::evaluate(&text, &cells)
            }
            "QUOTE" if has_nested => Some(parsed.with_case(parsed.args.join(" "))),
            "COMPARE" if has_nested => Some(u8::from(compare(parsed.args.get(..3)?)).to_string()),
            // `{ Name }` alone shows what was asked for.
            _ => {
                let name = text.trim();
                let mut known = self.variables.iter();
                let known = known.find(|(k, _)| k.eq_ignore_ascii_case(name));
                known.map(|(_, v)| v.clone())
            }
        }
    }

    fn address(&self, code: &FieldCode) -> String {
        let country = self.part(AddressPart::Country);
        let own = |c: &str| c.trim().eq_ignore_ascii_case(country.trim());
        let excluded = code.value("e").unwrap_or("");
        let with_country = match code.value("c") {
            Some("0") => false,
            Some("2") => !excluded.split(';').any(own),
            _ => true,
        };
        let format = code.value("f").unwrap_or(ADDRESS_FORMAT);
        Self::filled(format, &|part| {
            if part == AddressPart::Country && !with_country {
                ""
            } else {
                self.part(part)
            }
        })
        .0
    }

    fn greeting(&self, code: &FieldCode) -> String {
        let format = code
            .value("f")
            .unwrap_or("<<_BEFORE_ Dear >><<_TITLE0_ >><<_LAST0_>><<_AFTER_ ,>>");
        let (text, found) = Self::filled(format, &|part| self.part(part));
        if found {
            text
        } else {
            let usual = "Dear Sir or Madam,";
            code.value("e").unwrap_or(usual).to_string()
        }
    }

    /// Fills in a format such as `<<_FIRST0_>><< _LAST0_>>`. What is between the signs only
    /// shows if there is something to fill in. Also says whether there was anything at all.
    fn filled<'b>(format: &str, value: &dyn Fn(AddressPart) -> &'b str) -> (String, bool) {
        let mut out = String::new();
        let mut found = false;
        let mut rest = format;
        while let Some((before, group)) = rest.split_once("<<") {
            out.push_str(before);
            let (group, after) = group.split_once(">>").unwrap_or((group, ""));
            rest = after;
            let mut parts = group.splitn(3, '_');
            let (Some(lead), Some(name), Some(tail)) = (parts.next(), parts.next(), parts.next())
            else {
                out.push_str(group);
                continue;
            };
            if matches!(name, "BEFORE" | "AFTER") {
                out.push_str(tail.strip_prefix(' ').unwrap_or(tail));
                continue;
            }
            let Some(part) = AddressPart::of_code(name) else {
                continue;
            };
            let value = value(part);
            if !value.is_empty() {
                found = true;
                out.push_str(lead);
                out.push_str(value);
                out.push_str(tail);
            }
        }
        out.push_str(rest);
        let lines = out.replace("\r\n", "\n").replace('\r', "\n");
        let lines = lines.split('\n').map(str::trim);
        let lines: Vec<&str> = lines.filter(|l| !l.is_empty()).collect();
        (lines.join("\n"), found)
    }

    /// Fills in one copy. `None` if this entry is to be skipped.
    fn copy(&mut self, template: &Document) -> Option<Document> {
        let mut doc = template.clone();
        self.skip = false;
        let mut empty = Vec::new();
        for id in template.reading_order() {
            let Some(p) = template.paragraph(id) else {
                continue;
            };
            let used_up = self.at >= self.rows.len();
            if used_up && self.how.kind == MergeKind::Labels {
                put_runs(&mut doc, id, p.runs.iter().map(|_| Vec::new()).collect());
                continue;
            }
            let mut changed = false;
            let (mut data, mut other) = (false, false);
            let mut new: Vec<Vec<Run>> = Vec::with_capacity(p.runs.len());
            for run in &p.runs {
                let replaced = match &run.content {
                    InlineKind::Field { code, .. } => {
                        let name = FieldCode::parse(code).name;
                        let is_data = matches!(name.as_str(), "MERGEFIELD" | "ADDRESSBLOCK");
                        data |= is_data;
                        match self.show(code) {
                            Some(text) => {
                                other |= !is_data;
                                Some(text_runs(run, &text))
                            }
                            None if code.contains(NESTED_START) => {
                                other = true;
                                let code = self.plain(code);
                                let mut run = run.clone();
                                if let InlineKind::Field { code: old, .. } = &mut run.content {
                                    *old = code;
                                }
                                Some(vec![run])
                            }
                            None => {
                                other = true;
                                None
                            }
                        }
                    }
                    InlineKind::Text(text) => {
                        other |= !text.trim().is_empty();
                        self.placeholders(text).map(|text| text_runs(run, &text))
                    }
                    InlineKind::SoftBreak | InlineKind::Tab => None,
                    _ => {
                        other = true;
                        None
                    }
                };
                changed |= replaced.is_some();
                new.push(replaced.unwrap_or_else(|| vec![run.clone()]));
            }
            if changed {
                put_runs(&mut doc, id, new);
                let blank = doc
                    .paragraph(id)
                    .is_some_and(|p| p.plain_text().trim().is_empty());
                if data && !other && blank {
                    empty.push(id);
                }
            }
        }
        for id in empty {
            drop_line(&mut doc, id);
        }
        (!self.skip).then_some(doc)
    }

    /// Fills in `{{Name}}` in a text.
    fn placeholders(&self, text: &str) -> Option<String> {
        if !text.contains("{{") {
            return None;
        }
        let mut out = text.to_string();
        for (n, column) in self.list.columns.iter().enumerate() {
            out = out.replace(&format!("{{{{{column}}}}}"), self.value(n));
        }
        (out != text).then_some(out)
    }
}

/// Lines without any data leave no gap.
fn drop_line(doc: &mut Document, id: NodeId) {
    let anchors = |f: &kata_model::FloatingObject| f.anchor_para == id;
    if doc.floats.values().any(anchors) {
        return;
    }
    let this = Block::Paragraph(id);
    let sections = doc.sections.iter_mut().map(|s| &mut s.blocks);
    let cells = doc.tables.values_mut().flat_map(|t| &mut t.rows);
    let cells = cells.flat_map(|r| &mut r.cells).map(|c| &mut c.blocks);
    for blocks in sections.chain(cells) {
        let others = blocks.iter().filter(|b| **b != this);
        let has_text = others.filter(|b| matches!(b, Block::Paragraph(_))).count() > 0;
        if has_text && blocks.contains(&this) {
            blocks.retain(|b| *b != this);
            doc.paragraphs.remove(&id);
            doc.bookmarks
                .retain(|_, m| m.start_para != id && m.end_para != id);
            return;
        }
    }
}

/// Text in place of a field, with its lines.
fn text_runs(run: &Run, text: &str) -> Vec<Run> {
    let mut out = Vec::new();
    let mut push = |content| {
        out.push(Run {
            content,
            ..run.clone()
        });
    };
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            push(InlineKind::SoftBreak);
        }
        if !line.is_empty() {
            push(InlineKind::Text(line.to_string()));
        }
    }
    out
}

/// Numbers after `\#` and dates after `\@`.
fn formatted(value: &str, code: &FieldCode) -> String {
    if let Some(picture) = code.value("@")
        && let Some(day) = Moment::read(value)
    {
        return day.show(picture);
    }
    if let Some(picture) = code.value("#")
        && let Some(number) = plain_number(value)
    {
        let grid = &Vec::new();
        let cells = Cells {
            grid,
            row: 0,
            col: 0,
        };
        let sum = format!("={number} \\# {}", kata_model::field::quoted(picture));
        return formula::evaluate(&sum, &cells).unwrap_or_else(|| value.to_string());
    }
    value.to_string()
}

/// Makes the letters for the entries in `rows`, all in one document.
pub fn merge_document(
    template: &Document,
    list: &RecipientList,
    how: &MergeSettings,
    rows: Vec<usize>,
    answers: &BTreeMap<String, String>,
) -> Option<Merged> {
    let mut template = template_of(template);
    let media = std::mem::take(&mut template.media);
    let mut merge = Merge::new(list, how, rows, answers);
    let mut out: Option<Document> = None;
    let mut count = 0;
    while merge.at < merge.rows.len() {
        let copy = merge.copy(&template);
        merge.at += 1;
        let Some(copy) = copy else { continue };
        merge.made += 1;
        count += 1;
        match &mut out {
            Some(all) => all.append_copy(&copy, how.kind != MergeKind::Directory),
            None => out = Some(copy),
        }
    }
    let mut document = out?;
    document.media = media;
    made(&mut document);
    Some(Merged { document, count })
}

/// Makes a document of its own for each entry, together with the row that it is for.
pub fn merge_apart(
    template: &Document,
    list: &RecipientList,
    how: &MergeSettings,
    rows: Vec<usize>,
    answers: &BTreeMap<String, String>,
) -> Vec<(usize, Document)> {
    let template = template_of(template);
    let mut merge = Merge::new(list, how, rows, answers);
    let mut out = Vec::new();
    while let Some(row) = merge.rows.get(merge.at).copied() {
        let copy = merge.copy(&template);
        merge.at += 1;
        if let Some(mut copy) = copy {
            merge.made += 1;
            made(&mut copy);
            out.push((row, copy));
        }
    }
    out
}

fn template_of(doc: &Document) -> Document {
    let mut template = doc.clone();
    template.undo_stack = UndoStack::default();
    template.settings.merge = None;
    template.merge_preview.clear();
    template.highlight_merge = false;
    // What is made of a signed document is not signed.
    template.remove_signatures();
    template
}

fn made(document: &mut Document) {
    let first = document.first_paragraph_id();
    document.selection = kata_model::Selection::caret(kata_model::DocPos::body(first, 0));
    document.refresh_cell_text();
    document.mark_all_dirty();
}

/// What the fields of a document show for the entry at this place of `rows`.
pub fn preview_merge(
    doc: &Document,
    list: &RecipientList,
    how: &MergeSettings,
    rows: Vec<usize>,
    at: usize,
) -> BTreeMap<(NodeId, usize), String> {
    let answers = BTreeMap::new();
    let mut merge = Merge::new(list, how, rows, &answers);
    (merge.at, merge.made) = (at, at);
    let mut out = BTreeMap::new();
    for id in doc.reading_order() {
        let mut place = 0;
        for run in doc.paragraph(id).into_iter().flat_map(|p| &p.runs) {
            if let InlineKind::Field { code, .. } = &run.content
                && let Some(text) = merge.show(code)
            {
                out.insert((id, place), text);
            }
            place += run.logical_len();
        }
    }
    out
}

fn codes(doc: &Document) -> Vec<String> {
    let mut out = Vec::new();
    for id in doc.reading_order() {
        for run in doc.paragraph(id).into_iter().flat_map(|p| &p.runs) {
            if let InlineKind::Field { code, .. } = &run.content {
                let mut inner = |code: &str| {
                    out.push(code.to_string());
                    String::new()
                };
                let whole = expand(code, &mut inner);
                out.push(whole);
            }
        }
    }
    out
}

/// What has to be asked before the letters are made.
pub fn merge_questions(doc: &Document) -> Vec<Question> {
    let mut out: Vec<Question> = Vec::new();
    for code in codes(doc) {
        let code = FieldCode::parse(&code);
        let prompt = match code.name.as_str() {
            "FILLIN" => code.args.first(),
            "ASK" => code.args.get(1),
            _ => None,
        };
        if let Some(prompt) = prompt
            && !out.iter().any(|q| q.prompt == *prompt)
        {
            out.push(Question {
                prompt: prompt.clone(),
                usual: code.value("d").unwrap_or("").to_string(),
            });
        }
    }
    out
}

/// What would go wrong with a merge, in words.
pub fn check_merge(doc: &Document, list: &RecipientList, how: &MergeSettings) -> Vec<String> {
    let mut out = Vec::new();
    let mut say = |text: String| {
        if !out.contains(&text) {
            out.push(text);
        }
    };
    let rows = list.chosen(how);
    if rows.is_empty() {
        say("Nobody on the list takes part.".into());
    }
    let matched = list.matched(&how.matches);
    let mut fields = 0;
    for text in codes(doc) {
        let code = FieldCode::parse(&text);
        fields += usize::from(kata_model::field::is_merge_field(&text));
        match code.name.as_str() {
            "MERGEFIELD" => {
                let name = code.target().unwrap_or("");
                let known = list.column(name).is_some()
                    || AddressPart::of_name(name).is_some_and(|p| matched.contains_key(&p));
                if name.is_empty() {
                    say("A merge field has no name.".into());
                } else if !known {
                    say(format!(
                        "The field \u{201C}{name}\u{201D} is not in the list of recipients."
                    ));
                }
            }
            "IF" if code.args.len() < 4 => say(format!(
                "The rule \u{201C}{}\u{201D} is not complete.",
                text.trim()
            )),
            "NEXTIF" | "SKIPIF" if code.args.len() < 3 => say(format!(
                "The rule \u{201C}{}\u{201D} is not complete.",
                text.trim()
            )),
            "ADDRESSBLOCK" => {
                use AddressPart as A;
                if !matched.contains_key(&A::Last) && !matched.contains_key(&A::First) {
                    say("The address block finds no column with names. Use Match Fields.".into());
                }
                if !matched.contains_key(&A::Street1) || !matched.contains_key(&A::City) {
                    say(
                        "The address block finds no column with streets or cities. Use Match \
                         Fields."
                            .into(),
                    );
                }
                for row in &rows {
                    let empty = |p| {
                        let at = matched.get(&p);
                        at.is_some_and(|c| list.rows[*row][*c].trim().is_empty())
                    };
                    if empty(A::Street1) || empty(A::City) {
                        say(format!("Entry {} has no complete address.", row + 1));
                    }
                }
            }
            _ => {}
        }
    }
    if fields == 0 {
        say("The document has no merge fields.".into());
    }
    out
}
