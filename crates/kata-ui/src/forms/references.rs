//! Dialogs for captions, cross-references, notes, and the lists made from the text.

use std::fmt::Write as _;

use kata_model::field::quoted;
use kata_model::references::AUTHORITIES;
use kata_model::{
    DocPos, FieldCode, NoteNumbering, NotePlace, NoteRestart, NumFmt, Paragraph, ParagraphProps,
    Run, RunProps, TabAlignment, TabLeader, TabStop,
};
use kata_primitives::Twip;

use super::{FormData, FormKind};
use crate::commands::{Caption, List, RefKind, RefShow};
use crate::controller::AppController;
use crate::form::{Form, Key, Sample, Unit};

/// Names of number formats with what stands behind `\*`.
const CAPTION_FORMATS: [(&str, &str); 5] = [
    ("1, 2, 3, ...", "ARABIC"),
    ("a, b, c, ...", "alphabetic"),
    ("A, B, C, ...", "ALPHABETIC"),
    ("i, ii, iii, ...", "roman"),
    ("I, II, III, ...", "ROMAN"),
];
const SEPARATORS: [(&str, &str); 5] = [
    ("-  (hyphen)", "-"),
    (".  (period)", "."),
    (":  (colon)", ":"),
    ("—  (em-dash)", "—"),
    ("–  (en-dash)", "–"),
];
const LEADERS: [(&str, TabLeader); 4] = [
    ("(none)", TabLeader::None),
    ("......", TabLeader::Dot),
    ("------", TabLeader::Hyphen),
    ("______", TabLeader::Underscore),
];
const NOTE_FORMATS: [(&str, NumFmt); 5] = [
    ("1, 2, 3, ...", NumFmt::Decimal),
    ("a, b, c, ...", NumFmt::LowerLetter),
    ("A, B, C, ...", NumFmt::UpperLetter),
    ("i, ii, iii, ...", NumFmt::LowerRoman),
    ("I, II, III, ...", NumFmt::UpperRoman),
];
const RESTARTS: [(&str, NoteRestart); 3] = [
    ("Continuous", NoteRestart::Continuous),
    ("Restart each section", NoteRestart::Section),
    ("Restart each page", NoteRestart::Page),
];
const REF_KINDS: [(&str, RefKind); 5] = [
    ("Numbered item", RefKind::Numbered),
    ("Heading", RefKind::Heading),
    ("Bookmark", RefKind::Bookmark),
    ("Footnote", RefKind::Footnote),
    ("Endnote", RefKind::Endnote),
];

fn at<T: Copy>(f: &Form, key: Key, from: &[(&str, T)]) -> T {
    from[f.chosen(key).unwrap_or(0).min(from.len() - 1)].1
}

fn names<'a, T>(from: &'a [(&'a str, T)]) -> impl Iterator<Item = String> + 'a {
    from.iter().map(|(name, _)| (*name).to_string())
}

/// Text for an entry of an index: a colon in it does not start a new level.
fn entry_part(text: &str) -> String {
    let text = text.trim().replace('\\', "\\\\").replace('"', "\\\"");
    text.replace(':', "\\:")
}

fn whole(f: &Form, key: Key, least: u32) -> u32 {
    let number = f.number_of(key).unwrap_or(1.0).round();
    (number.max(0.0) as u32).max(least)
}

impl AppController {
    // ---------------------------------------------------------------------------------- captions

    pub(super) fn caption_form(&self) -> Form {
        let labels = self.all_labels();
        let head = self.doc.selection.head.paragraph;
        let on_table = self.find_containing_table(head).is_some();
        let usual = if on_table { "Table" } else { "Figure" };
        let known = self.last_caption.as_ref().filter(|_| !on_table);
        let wanted = known.map_or(usual, |c| c.label.as_str());
        let label = labels.iter().position(|l| l == wanted).unwrap_or(0);
        let mut f = Form::new(FormKind::Caption, "Caption", 440.0);
        f.text("caption", "Caption:", 12, "");
        f.pick("label", "Label:", 6, labels, Some(label));
        let above = usize::from(!on_table);
        f.pick(
            "position",
            "Position:",
            6,
            ["Above selected item", "Below selected item"],
            Some(above),
        );
        f.check("bare", "Exclude label from caption", 12, Some(false));
        f.button("new_label", "New Label...", 6);
        f.button("delete_label", "Delete Label", 6);
        f.title("Numbering");
        let known = self.last_caption.as_ref();
        let format = CAPTION_FORMATS
            .iter()
            .position(|x| known.is_some_and(|c| c.format == x.1));
        f.pick(
            "format",
            "Format:",
            6,
            names(&CAPTION_FORMATS),
            format.or(Some(0)),
        );
        let chapter = known.and_then(|c| c.chapter);
        f.check(
            "chapter",
            "Include chapter number",
            6,
            Some(chapter.is_some()),
        );
        let headings = (1..=9).map(|n| format!("Heading {n}"));
        let level = chapter.map_or(0, |c| usize::from(c.0) - 1);
        f.pick(
            "level",
            "Chapter starts with style:",
            6,
            headings,
            Some(level),
        );
        let sign = chapter.and_then(|c| SEPARATORS.iter().position(|s| s.1 == c.1));
        f.pick(
            "separator",
            "Use separator:",
            6,
            names(&SEPARATORS),
            sign.or(Some(0)),
        );
        self.sync_caption_form(&mut f, None);
        f
    }

    /// The label and number a caption starts with, as the dialog shows it.
    fn caption_start(&self, f: &Form) -> String {
        let c = Self::caption_of(f, String::new());
        let name = c.label.replace(' ', "_");
        let mut number = 1;
        let (here, _) = self.ordered_selection();
        let ids = self.doc.all_editable_paragraph_ids();
        let place = |id| ids.iter().position(|i| *i == id);
        for (para, _, _, code) in self.fields() {
            let code = FieldCode::parse(&code);
            let same = code.name == "SEQ" && code.target() == Some(name.as_str());
            if same && place(para) < place(here.paragraph) {
                number += 1;
            }
        }
        let field = FieldCode::parse(&format!("SEQ x \\* {}", c.format));
        let number = field.number(number, NumFmt::Decimal);
        let chapter = c.chapter.map(|(_, sign)| format!("1{sign}"));
        let label = if c.without_label {
            String::new()
        } else {
            format!("{} ", c.label)
        };
        format!("{label}{}{number}", chapter.unwrap_or_default())
    }

    fn caption_of(f: &Form, text: String) -> Caption {
        Caption {
            label: f.chosen_text("label").unwrap_or("Figure").to_string(),
            text,
            above: f.chosen("position") == Some(0),
            without_label: f.is_on("bare"),
            format: at(f, "format", &CAPTION_FORMATS),
            chapter: f.is_on("chapter").then(|| {
                let level = f.chosen("level").unwrap_or(0) + 1;
                (level as u8, at(f, "separator", &SEPARATORS))
            }),
        }
    }

    /// The text behind the label and number that the dialog showed.
    fn caption_words(f: &Form) -> String {
        let FormData::CaptionStart(start) = &f.data else {
            return f.text_of("caption").to_string();
        };
        let text = f.text_of("caption");
        text.strip_prefix(start.as_str())
            .unwrap_or(text)
            .to_string()
    }

    fn sync_caption_form(&self, f: &mut Form, select: Option<&str>) {
        let words = Self::caption_words(f);
        if let Some(label) = select {
            let labels = self.all_labels();
            let at = labels.iter().position(|l| l == label);
            f.set_options("label", labels, at.or(Some(0)));
        }
        let start = self.caption_start(f);
        f.set_text("caption", format!("{start}{words}"));
        if let Some(field) = f.field("caption") {
            let end = field.text().len();
            field.place_cursor(end, false);
        }
        f.data = FormData::CaptionStart(start);
        let by_chapter = f.is_on("chapter");
        f.enable("level", by_chapter);
        f.enable("separator", by_chapter);
        let own = f.chosen_text("label").map(str::to_string);
        let own = own.is_some_and(|l| self.settings.caption_labels.contains(&l));
        f.enable("delete_label", own);
    }

    pub(super) fn caption_form_changed(&self, f: &mut Form, key: Key) {
        if key != "caption" {
            self.sync_caption_form(f, None);
        }
    }

    /// Shows a label that was just added.
    pub(super) fn sync_labels(&self, f: &mut Form) {
        if let Some(new) = self.settings.caption_labels.last().cloned() {
            self.sync_caption_form(f, Some(&new));
        }
    }

    pub(super) fn press_in_caption(&mut self, key: Key) {
        if key == "new_label" {
            self.open_form(FormKind::NewLabel);
            return;
        }
        let Some(mut form) = self.form.take() else {
            return;
        };
        if let Some(label) = form.chosen_text("label") {
            self.settings.caption_labels.retain(|l| l != label);
            self.save_settings();
        }
        self.sync_caption_form(&mut form, Some("Figure"));
        self.form = Some(form);
    }

    pub(super) fn apply_caption_form(&mut self, f: &Form) {
        let caption = Self::caption_of(f, Self::caption_words(f).trim_end().to_string());
        self.insert_caption(&caption);
        self.last_caption = Some(caption);
    }

    pub(super) fn new_label_form() -> Form {
        let mut f = Form::new(FormKind::NewLabel, "New Label", 320.0);
        f.text("label", "Label:", 12, "");
        f
    }

    pub(super) fn apply_new_label(&mut self, f: &Form) -> Result<(), String> {
        let label = f.text_of("label").trim().to_string();
        let fits = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_');
        if label.is_empty() || !label.chars().all(fits) {
            return Err("Type a name of letters, digits and spaces".into());
        }
        self.settings.caption_labels.retain(|l| *l != label);
        self.settings.caption_labels.push(label);
        self.save_settings();
        Ok(())
    }

    // -------------------------------------------------------------------------- cross-references

    fn ref_kinds(&self) -> Vec<(String, RefKind)> {
        let labels = self.all_labels().into_iter().enumerate();
        let fixed = REF_KINDS
            .iter()
            .map(|(name, kind)| ((*name).to_string(), *kind));
        fixed
            .chain(labels.map(|(n, label)| (label, RefKind::Caption(n))))
            .collect()
    }

    pub(super) fn reference_form(&self) -> Form {
        let mut f = Form::new(FormKind::CrossReference, "Cross-reference", 480.0);
        let kinds = self.ref_kinds();
        // The first kind that the document has something of
        let filled = |k: &(String, RefKind)| !self.ref_targets(k.1).is_empty();
        let order = [1, 0, 2, 3, 4];
        let first = { order }
            .into_iter()
            .chain(5..kinds.len())
            .find(|n| filled(&kinds[*n]));
        let kind = self
            .last_ref_kind
            .filter(|n| kinds.get(*n).is_some_and(filled));
        let kind = kind.or(first).unwrap_or(1);
        f.pick(
            "kind",
            "Reference type:",
            6,
            kinds.into_iter().map(|k| k.0),
            Some(kind),
        );
        f.pick("show", "Insert reference to:", 6, [""], None);
        f.check("link", "Insert as hyperlink", 6, Some(true));
        f.check("side", "Include above/below", 6, Some(false));
        f.list(
            "items",
            "For which item:",
            12,
            10,
            Vec::<String>::new(),
            None,
        );
        f.ok = "Insert";
        self.sync_reference_form(&mut f, true);
        f
    }

    fn ref_kind_in(&self, f: &Form) -> RefKind {
        let kinds = self.ref_kinds();
        kinds[f.chosen("kind").unwrap_or(0).min(kinds.len() - 1)].1
    }

    fn sync_reference_form(&self, f: &mut Form, new_kind: bool) {
        let kind = self.ref_kind_in(f);
        if new_kind {
            let shows = kind.shows().iter().map(|s| s.name().to_string()).collect();
            f.set_options("show", shows, Some(0));
            let targets = self.ref_targets(kind);
            let texts = targets.iter().map(|t| t.text.clone()).collect();
            f.set_options("items", texts, Some(0));
            f.data = FormData::Targets(targets);
        }
        let show = kind.shows()[f.chosen("show").unwrap_or(0).min(kind.shows().len() - 1)];
        let sides = matches!(
            show,
            RefShow::Page
                | RefShow::Number
                | RefShow::NumberAlone
                | RefShow::NumberFull
                | RefShow::NoteNumber
                | RefShow::NoteNumberRaised
        );
        f.enable("side", sides);
    }

    pub(super) fn reference_form_changed(&self, f: &mut Form, key: Key) {
        self.sync_reference_form(f, key == "kind");
    }

    pub(super) fn apply_reference_form(&mut self, f: &Form) -> Result<(), String> {
        let FormData::Targets(targets) = &f.data else {
            return Ok(());
        };
        let target = f.chosen("items").and_then(|n| targets.get(n));
        let target = target.ok_or("The document has nothing of this kind to refer to yet")?;
        let kind = self.ref_kind_in(f);
        let show = kind.shows()[f.chosen("show").unwrap_or(0)];
        let side = f.is_on("side") && f.part("side").is_some_and(|p| p.enabled);
        self.last_ref_kind = f.chosen("kind");
        self.insert_reference(kind, show, target, f.is_on("link"), side);
        Ok(())
    }

    // ------------------------------------------------------------------------------------- notes

    pub(super) fn notes_form(&self) -> Form {
        let section = self.current_section();
        let head = self.doc.selection.head.paragraph;
        let endnotes = self.note_of(head).is_some_and(|(_, endnote)| endnote);
        let mut f = Form::new(FormKind::Notes, "Footnote and Endnote", 460.0);
        f.title("Location");
        f.pick(
            "kind",
            "For:",
            4,
            ["Footnotes", "Endnotes"],
            Some(usize::from(endnotes)),
        );
        f.pick("place", "Where:", 8, [""], None);
        f.title("Format");
        f.pick("format", "Number format:", 6, names(&NOTE_FORMATS), None);
        f.text("mark", "Custom mark (for Insert):", 6, "");
        f.number(
            "start",
            "Start at:",
            6,
            Unit::Count,
            None,
            1.0,
            (1.0, 9999.0),
        );
        f.pick("restart", "Numbering:", 6, names(&RESTARTS), None);
        let own =
            |s: &kata_model::Section| s.props.footnotes.is_some() || s.props.endnotes.is_some();
        let here = self.doc.sections.get(section).is_some_and(own);
        let whole = usize::from(!here);
        f.pick(
            "to",
            "Apply changes to:",
            12,
            ["This section", "Whole document"],
            Some(whole),
        );
        f.button("insert", "Insert", 4);
        f.button("convert", "Convert...", 4);
        f.ok = "Apply";
        self.sync_notes_form(&mut f);
        f
    }

    fn sync_notes_form(&self, f: &mut Form) {
        let endnotes = f.chosen("kind") == Some(1);
        let numbering = self.doc.note_numbering(self.current_section(), endnotes);
        let places = if endnotes {
            ["End of document", "End of section"]
        } else {
            ["Bottom of page", "Below text"]
        };
        let place = usize::from(numbering.place == NotePlace::Closer);
        f.set_options("place", places.map(String::from).to_vec(), Some(place));
        let format = NOTE_FORMATS.iter().position(|x| x.1 == numbering.format);
        f.choose("format", format.unwrap_or(0));
        f.set_number("start", f64::from(numbering.start));
        // Pages cannot hold endnotes of their own.
        let all = if endnotes { 2 } else { 3 };
        let restarts = names(&RESTARTS).take(all).collect();
        let restart = RESTARTS.iter().position(|x| x.1 == numbering.restart);
        f.set_options("restart", restarts, restart);
    }

    pub(super) fn notes_form_changed(&self, f: &mut Form, key: Key) {
        if key == "kind" {
            self.sync_notes_form(f);
        }
    }

    pub(super) fn apply_notes_form(&mut self, f: &Form) {
        let endnotes = f.chosen("kind") == Some(1);
        let numbering = NoteNumbering {
            place: if f.chosen("place") == Some(1) {
                NotePlace::Closer
            } else {
                NotePlace::Usual
            },
            format: at(f, "format", &NOTE_FORMATS),
            start: whole(f, "start", 1),
            restart: at(f, "restart", &RESTARTS),
        };
        let section = self.current_section();
        if self.doc.note_numbering(section, endnotes) != numbering || f.was_changed("to") {
            self.set_note_numbering(endnotes, numbering, f.chosen("to") != Some(0));
        }
    }

    pub(super) fn press_in_notes(&mut self, key: Key) {
        if key == "convert" {
            self.open_form(FormKind::ConvertNotes);
            return;
        }
        let Some(form) = self.form.take() else {
            return;
        };
        self.apply_notes_form(&form);
        let mark = form.text_of("mark").trim().to_string();
        self.insert_marked_note(
            form.chosen("kind") == Some(1),
            Some(mark).filter(|m| !m.is_empty()),
        );
    }

    pub(super) fn convert_notes_form(&self) -> Form {
        let mut f = Form::new(FormKind::ConvertNotes, "Convert Notes", 360.0);
        let (feet, ends) = (
            !self.doc.footnotes.is_empty(),
            !self.doc.endnotes.is_empty(),
        );
        let usual = match (feet, ends) {
            (false, true) => 1,
            _ => 0,
        };
        f.list(
            "how",
            "",
            12,
            3,
            [
                "Convert all footnotes to endnotes",
                "Convert all endnotes to footnotes",
                "Swap footnotes and endnotes",
            ],
            Some(usual),
        );
        f
    }

    pub(super) fn apply_convert_notes(&mut self, f: &Form) {
        let how = f.chosen("how").unwrap_or(0);
        self.convert_notes(how != 1, how != 0);
    }

    // ------------------------------------------------------------------------------------- lists

    /// The list the cursor is in, if it has this name.
    fn field_list_here(&self, name: &str) -> Option<(kata_primitives::NodeId, List)> {
        let head = self.doc.selection.head.paragraph;
        let mut all = crate::commands::groups(&self.doc).into_iter();
        let group = all.find(|g| g.paras.contains(&head))?;
        let same = FieldCode::parse(&group.list.code).name == name;
        same.then(|| (group.paras[0], group.list))
    }

    fn column_width(&self) -> Twip {
        let section = self.doc.sections.get(self.current_section());
        section.map_or(Twip(9026), |s| {
            let columns = i32::from(s.props.columns.max(1));
            let gaps = s.props.column_spacing.0 * (columns - 1);
            Twip((s.props.content_width().0 - gaps) / columns)
        })
    }

    fn page_tabs(&self, leader: TabLeader, columns: u16) -> Vec<TabStop> {
        let columns = i32::from(columns.max(1));
        let width = if columns > 1 {
            let section = &self.doc.sections[self.current_section()].props;
            Twip((section.content_width().0 - 720 * (columns - 1)) / columns)
        } else {
            self.column_width()
        };
        vec![TabStop {
            position: width,
            alignment: TabAlignment::Right,
            leader,
        }]
    }

    /// Fields that contents and tables of figures have in common.
    fn add_page_fields(f: &mut Form, code: Option<&FieldCode>, leader: TabLeader) {
        let has_pages = code.is_none_or(|c| !c.has("n"));
        let right = code.is_none_or(|c| !c.has("p"));
        f.check("pages", "Show page numbers", 6, Some(has_pages));
        f.check("right", "Right align page numbers", 6, Some(right));
        let at = LEADERS.iter().position(|l| l.1 == leader);
        f.pick("leader", "Tab leader:", 6, names(&LEADERS), at);
        f.check(
            "links",
            "Use hyperlinks instead of page numbers on the web",
            12,
            Some(true),
        );
    }

    fn page_switches(f: &Form) -> String {
        let mut out = String::new();
        if !f.is_on("pages") {
            out.push_str(" \\n");
        }
        if !f.is_on("right") {
            out.push_str(" \\p \" \"");
        }
        if f.is_on("links") {
            out.push_str(" \\h \\z");
        }
        out
    }

    fn put_list(&mut self, old: Option<kata_primitives::NodeId>, list: &List, columns: u16) {
        if let Some(old) = old {
            // The new list takes the place of the old one.
            let group = crate::commands::groups(&self.doc)
                .into_iter()
                .find(|g| g.paras[0] == old);
            if let Some(group) = group {
                let last = group.from + group.paras.len();
                self.remove_list(old);
                let blocks = &self.doc.sections[group.section_idx].blocks;
                let next = blocks.get(last - group.paras.len()).or(blocks.last());
                if let Some(kata_model::Block::Paragraph(id)) = next {
                    self.doc.selection = kata_model::Selection::caret(DocPos::body(*id, 0));
                }
            }
        }
        self.insert_list(list, None, columns);
    }

    pub(super) fn contents_form(&self) -> Form {
        let old = self.field_list_here("TOC").map(|(_, l)| l);
        let old = old.filter(|l| !FieldCode::parse(&l.code).has("c"));
        let code = old.as_ref().map(|l| FieldCode::parse(&l.code));
        let leader = old
            .as_ref()
            .and_then(|l| l.tabs.as_ref()?.last().map(|t| t.leader));
        let mut f = Form::new(FormKind::Contents, "Table of Contents", 480.0);
        f.add(
            "sample",
            "Print Preview",
            12,
            crate::form::Input::Preview(150.0),
        );
        Self::add_page_fields(&mut f, code.as_ref(), leader.unwrap_or(TabLeader::Dot));
        f.title("General");
        let levels = code.as_ref().and_then(|c| c.value("o"));
        let levels = levels.and_then(|o| o.rsplit('-').next()?.parse::<f64>().ok());
        f.number(
            "levels",
            "Show levels:",
            4,
            Unit::Count,
            Some(levels.unwrap_or(3.0)),
            1.0,
            (1.0, 9.0),
        );
        let styles = code.as_ref().and_then(|c| c.value("t")).unwrap_or("");
        f.text(
            "styles",
            "Other styles and their level (Quote,2; Title,1):",
            8,
            styles,
        );
        let on = |switch: &str| code.as_ref().is_none_or(|c| c.has(switch));
        f.check("headings", "Heading styles", 4, Some(on("o")));
        f.check("outline", "Outline levels", 4, Some(on("u")));
        let entries = code.as_ref().is_some_and(|c| c.has("f"));
        f.check("entries", "Table entry fields", 4, Some(entries));
        f
    }

    fn contents_code(f: &Form) -> String {
        let levels = whole(f, "levels", 1).min(9);
        let mut code = String::from("TOC");
        if f.is_on("headings") {
            let _ = write!(code, " \\o \"1-{levels}\"");
        }
        if f.is_on("outline") {
            code.push_str(" \\u");
        }
        if f.is_on("entries") {
            code.push_str(" \\f");
        }
        let styles = f.text_of("styles").trim();
        if !styles.is_empty() {
            let parts = styles.split([';', ',']).map(str::trim).collect::<Vec<_>>();
            let _ = write!(code, " \\t {}", quoted(&parts.join(",")));
        }
        code + &Self::page_switches(f)
    }

    pub(super) fn apply_contents_form(&mut self, f: &Form) -> Result<(), String> {
        let styles = f.text_of("styles").trim().to_string();
        if !styles.is_empty() {
            let parts: Vec<&str> = styles.split([';', ',']).map(str::trim).collect();
            for pair in parts.chunks(2) {
                let level = pair.get(1).and_then(|l| l.parse::<u8>().ok());
                let known = self.style_list(true).iter().any(|(id, name)| {
                    name.eq_ignore_ascii_case(pair[0]) || id.eq_ignore_ascii_case(pair[0])
                });
                if !known {
                    return Err(format!("There is no style called \"{}\"", pair[0]));
                }
                if !level.is_some_and(|l| (1..=9).contains(&l)) {
                    return Err(format!(
                        "Give the level of \"{}\", such as {},2",
                        pair[0], pair[0]
                    ));
                }
            }
        } else if !["headings", "outline", "entries"]
            .iter()
            .any(|k| f.is_on(k))
        {
            return Err("Choose what the table of contents is made from".into());
        }
        let old = self
            .field_list_here("TOC")
            .filter(|(_, l)| !FieldCode::parse(&l.code).has("c"));
        let mut list = List::new(Self::contents_code(f));
        list.tabs = Some(self.page_tabs(at(f, "leader", &LEADERS), 1));
        self.put_list(old.map(|o| o.0), &list, 1);
        Ok(())
    }

    pub(super) fn figures_form(&self) -> Form {
        let old = self.field_list_here("TOC").map(|(_, l)| l);
        let code = old.as_ref().map(|l| FieldCode::parse(&l.code));
        let code = code.filter(|c| c.has("c") || c.has("a"));
        let leader = old
            .as_ref()
            .and_then(|l| l.tabs.as_ref()?.last().map(|t| t.leader));
        let mut f = Form::new(FormKind::Figures, "Table of Figures", 480.0);
        f.add(
            "sample",
            "Print Preview",
            12,
            crate::form::Input::Preview(150.0),
        );
        Self::add_page_fields(&mut f, code.as_ref(), leader.unwrap_or(TabLeader::Dot));
        f.title("General");
        let labels = self.all_labels();
        let wanted = code.as_ref().and_then(|c| c.value("c").or(c.value("a")));
        let wanted = wanted.map(str::to_string).or_else(|| {
            let used = labels.iter().enumerate();
            let mut used = used.filter(|(n, _)| !self.ref_targets(RefKind::Caption(*n)).is_empty());
            used.next().map(|(_, l)| l.clone())
        });
        let at = labels
            .iter()
            .position(|l| Some(l) == wanted.as_ref())
            .unwrap_or(0);
        f.pick("label", "Caption label:", 6, labels, Some(at));
        let with_label = code.as_ref().is_none_or(|c| !c.has("a"));
        f.check(
            "with_label",
            "Include label and number",
            6,
            Some(with_label),
        );
        f
    }

    pub(super) fn apply_figures_form(&mut self, f: &Form) {
        let label = f.chosen_text("label").unwrap_or("Figure").replace(' ', "_");
        let switch = if f.is_on("with_label") { "c" } else { "a" };
        let code = format!(
            "TOC{} \\{switch} {}",
            Self::page_switches(f),
            quoted(&label)
        );
        let old = self.field_list_here("TOC").filter(|(_, l)| {
            let code = FieldCode::parse(&l.code);
            code.has("c") || code.has("a")
        });
        let mut list = List::new(code);
        list.tabs = Some(self.page_tabs(at(f, "leader", &LEADERS), 1));
        self.put_list(old.map(|o| o.0), &list, 1);
    }

    pub(super) fn index_form(&self) -> Form {
        let old = self.field_list_here("INDEX").map(|(_, l)| l);
        let code = old.as_ref().map(|l| FieldCode::parse(&l.code));
        let mut f = Form::new(FormKind::Index, "Index", 460.0);
        f.add(
            "sample",
            "Print Preview",
            12,
            crate::form::Input::Preview(150.0),
        );
        let run_in = usize::from(code.as_ref().is_some_and(|c| c.has("r")));
        f.pick("type", "Type:", 6, ["Indented", "Run-in"], Some(run_in));
        let columns = code
            .as_ref()
            .and_then(|c| c.value("c")?.parse::<f64>().ok());
        f.number(
            "columns",
            "Columns:",
            6,
            Unit::Count,
            Some(columns.unwrap_or(2.0)),
            1.0,
            (1.0, 4.0),
        );
        let right = code
            .as_ref()
            .is_some_and(|c| c.value("e").is_some_and(|e| e.contains("\\t")));
        f.check("right", "Right align page numbers", 6, Some(right));
        let leader = old
            .as_ref()
            .and_then(|l| l.tabs.as_ref()?.last().map(|t| t.leader));
        let leader = LEADERS
            .iter()
            .position(|l| Some(l.1) == leader)
            .unwrap_or(1);
        f.pick("leader", "Tab leader:", 6, names(&LEADERS), Some(leader));
        let letters = code.as_ref().is_some_and(|c| c.has("h"));
        f.check(
            "letters",
            "Letter above each group of entries",
            12,
            Some(letters),
        );
        f.button("mark", "Mark Entry...", 5);
        f.enable("leader", right);
        f
    }

    pub(super) fn apply_index_form(&mut self, f: &Form) {
        let old = self.field_list_here("INDEX").map(|o| o.0);
        let columns = whole(f, "columns", 1).min(4) as u16;
        let mut code = String::from("INDEX");
        if f.is_on("letters") {
            code.push_str(" \\h \"A\"");
        }
        let right = f.is_on("right") && f.chosen("type") != Some(1);
        code.push_str(if right { " \\e \"\\t\"" } else { " \\e \", \"" });
        if f.chosen("type") == Some(1) {
            code.push_str(" \\r");
        }
        let _ = write!(code, " \\c \"{columns}\"");
        let mut list = List::new(code);
        // A list that is made anew stays in the columns it has.
        let made = if old.is_some() { 1 } else { columns };
        list.tabs = right.then(|| self.page_tabs(at(f, "leader", &LEADERS), made));
        if old.is_some() && self.doc.sections[self.current_section()].props.columns != columns {
            self.edit_section("Index Columns", |p| p.columns = columns);
        }
        self.put_list(old, &list, made);
    }

    pub(super) fn index_mark_form(&mut self) -> Form {
        let words = self.marked_words();
        let mut f = Form::new(FormKind::MarkIndex, "Mark Index Entry", 460.0);
        f.title("Index");
        f.text("main", "Main entry:", 6, words);
        f.text("sub", "Subentry:", 6, "");
        f.title("Options");
        f.pick(
            "what",
            "Show:",
            5,
            ["Current page", "Page range", "Cross-reference"],
            Some(0),
        );
        f.text("see", "Cross-reference:", 7, "See ");
        let marks = self.doc.named_bookmarks().map(|b| b.name.clone());
        let mut marks: Vec<String> = marks.filter(|n| !n.starts_with('_')).collect();
        marks.sort();
        let first = (!marks.is_empty()).then_some(0);
        f.pick("range", "Bookmark with the pages:", 12, marks, first);
        f.title("Page number format");
        f.check("bold", "Bold", 3, Some(false));
        f.check("italic", "Italic", 3, Some(false));
        f.button("all", "Mark All", 5);
        f.ok = "Mark";
        Self::index_mark_changed(&mut f);
        f
    }

    pub(super) fn index_mark_changed(f: &mut Form) {
        let what = f.chosen("what");
        f.enable("range", what == Some(1));
        f.enable("see", what == Some(2));
        f.enable("bold", what != Some(2));
        f.enable("italic", what != Some(2));
    }

    fn index_code(f: &Form) -> Result<String, String> {
        let (main, sub) = (entry_part(f.text_of("main")), entry_part(f.text_of("sub")));
        if main.is_empty() {
            return Err("Type the main entry".into());
        }
        let entry = if sub.is_empty() {
            main
        } else {
            format!("{main}:{sub}")
        };
        let mut code = format!("XE \"{entry}\"");
        match f.chosen("what") {
            Some(1) => {
                let mark = f.chosen_text("range").ok_or("Bookmark the pages first")?;
                let _ = write!(code, " \\r {mark}");
            }
            Some(2) => {
                let see = f.text_of("see").trim();
                if see.is_empty() {
                    return Err("Type what the entry refers to".into());
                }
                let _ = write!(code, " \\t {}", quoted(see));
                return Ok(code);
            }
            _ => {}
        }
        for (key, switch) in [("bold", " \\b"), ("italic", " \\i")] {
            if f.is_on(key) {
                code.push_str(switch);
            }
        }
        Ok(code)
    }

    pub(super) fn apply_index_mark(&mut self, f: &Form) -> Result<(), String> {
        let code = Self::index_code(f)?;
        self.insert_mark("Mark Index Entry", &code);
        self.say(format!(
            "\"{}\" will be in the index",
            f.text_of("main").trim()
        ));
        Ok(())
    }

    /// "Mark All" in the dialogs for marks.
    pub(super) fn press_mark_all(&mut self) {
        let Some(mut form) = self.form.take() else {
            return;
        };
        let is_index = form.kind == FormKind::MarkIndex;
        let (text, code, label) = if is_index {
            let text = form.text_of("main").trim().to_string();
            (text, Self::index_code(&form), "Mark Index Entries")
        } else {
            let text = form.text_of("text").trim().to_string();
            (text, Self::authority_code(&form), "Mark Citations")
        };
        match code {
            Err(message) => {
                form.error = Some(message);
                self.form = Some(form);
            }
            Ok(code) => {
                let mut count = 0;
                if !is_index {
                    // The long form once, and the short form wherever that is in the text.
                    let short = form.text_of("short").trim().to_string();
                    let long = form.text_of("long").trim().to_string();
                    count += self.mark_all(label, &text, &code);
                    if !short.is_empty() && short != text && !long.contains(&short) {
                        let code = format!("TA \\s {}", quoted(&short));
                        count += self.mark_all(label, &short, &code);
                    }
                } else if !text.is_empty() {
                    count = self.mark_all(label, &text, &code);
                }
                self.close_form();
                self.say(format!("Marked {count} place(s)"));
            }
        }
    }

    pub(super) fn authority_mark_form(&mut self) -> Form {
        let words = self.marked_words();
        let mut f = Form::new(FormKind::MarkAuthority, "Mark Citation", 480.0);
        f.text("text", "Selected text:", 12, words.clone());
        f.pick("category", "Category:", 12, AUTHORITIES, Some(0));
        f.text("short", "Short citation:", 12, words.clone());
        f.text("long", "Long citation:", 12, words);
        f.button("all", "Mark All", 4);
        f.button("next", "Next Citation", 4);
        f.ok = "Mark";
        f
    }

    fn authority_code(f: &Form) -> Result<String, String> {
        let (long, short) = (f.text_of("long").trim(), f.text_of("short").trim());
        if long.is_empty() {
            return Err("Type the long citation: it is what the table shows".into());
        }
        let short = if short.is_empty() { long } else { short };
        let category = f.chosen("category").unwrap_or(0) + 1;
        Ok(format!(
            "TA \\l {} \\s {} \\c {category}",
            quoted(long),
            quoted(short)
        ))
    }

    pub(super) fn apply_authority_mark(&mut self, f: &Form) -> Result<(), String> {
        let code = Self::authority_code(f)?;
        self.insert_mark("Mark Citation", &code);
        self.say("The citation will be in the table of authorities");
        Ok(())
    }

    /// Looks for the next text that could be a citation, such as "Baldwin v. Alberti".
    pub(super) fn next_citation_text(&mut self) {
        let ids = self.doc.all_editable_paragraph_ids();
        let head = self.doc.selection.head;
        let from = ids.iter().position(|id| *id == head.paragraph).unwrap_or(0);
        let signs = [" v. ", " v ", "\u{a7}", "In re ", "Ex parte ", "(19", "(20"];
        let mut found = None;
        for n in 0..=ids.len() {
            let id = ids[(from + n) % ids.len()];
            let Some(p) = self.doc.paragraph(id) else {
                continue;
            };
            let text = p.plain_text();
            let start = if n == 0 { head.byte_offset } else { 0 };
            let rest = text.get(start..).unwrap_or("");
            let first = signs
                .iter()
                .filter_map(|s| Some((rest.find(s)?, s.len())))
                .min();
            if let Some((at, len)) = first {
                found = Some((id, start + at, start + at + len));
                break;
            }
        }
        if let Some((id, start, end)) = found {
            self.doc.selection = kata_model::Selection {
                anchor: DocPos::body(id, start),
                head: DocPos::body(id, end),
            };
            self.ensure_caret_visible();
        } else if let Some(form) = &mut self.form {
            form.error = Some("No text looks like a citation".into());
        }
    }

    pub(super) fn authorities_form(&self) -> Form {
        let old = self.field_list_here("TOA").map(|(_, l)| l);
        let code = old.as_ref().map(|l| FieldCode::parse(&l.code));
        let mut f = Form::new(FormKind::Authorities, "Table of Authorities", 460.0);
        let all = std::iter::once("All").chain(AUTHORITIES);
        let category = code
            .as_ref()
            .and_then(|c| c.value("c")?.parse::<usize>().ok());
        f.list(
            "category",
            "Category:",
            6,
            8,
            all,
            Some(category.unwrap_or(0)),
        );
        f.add(
            "sample",
            "Print Preview",
            6,
            crate::form::Input::Preview(182.0),
        );
        let passim = code.as_ref().is_none_or(|c| c.has("p"));
        f.check("passim", "Use passim", 6, Some(passim));
        let leader = old
            .as_ref()
            .and_then(|l| l.tabs.as_ref()?.last().map(|t| t.leader));
        let leader = LEADERS
            .iter()
            .position(|l| Some(l.1) == leader)
            .unwrap_or(1);
        f.pick("leader", "Tab leader:", 6, names(&LEADERS), Some(leader));
        f.button("mark", "Mark Citation...", 6);
        f
    }

    pub(super) fn apply_authorities_form(&mut self, f: &Form) -> Result<(), String> {
        let chosen = f.chosen("category").unwrap_or(0);
        let used: Vec<usize> = crate::commands::marks(&self.doc, "TA")
            .iter()
            .filter_map(|m| m.code.value("c")?.parse().ok())
            .collect();
        let categories: Vec<usize> = if chosen == 0 {
            (1..=AUTHORITIES.len())
                .filter(|c| used.contains(c))
                .collect()
        } else {
            vec![chosen]
        };
        if categories.is_empty() {
            return Err("Mark citations in the text first".into());
        }
        let tabs = self.page_tabs(at(f, "leader", &LEADERS), 1);
        let passim = if f.is_on("passim") { " \\p" } else { "" };
        let lists: Vec<List> = categories
            .into_iter()
            .map(|c| {
                let mut list = List::new(format!("TOA \\h \\c \"{c}\"{passim}"));
                list.tabs = Some(tabs.clone());
                list
            })
            .collect();
        if let Some((old, _)) = self.field_list_here("TOA").filter(|_| lists.len() == 1) {
            self.put_list(Some(old), &lists[0], 1);
        } else {
            self.insert_lists(&lists, None, 1);
        }
        Ok(())
    }

    // ----------------------------------------------------------------------------------- samples

    /// What the list of a dialog will look like.
    pub(super) fn list_form_sample(&self, f: &Form, room: (f32, f32)) -> Option<Sample> {
        let leader = at(f, "leader", &LEADERS);
        let width = Twip(((room.0 * 15.0 / 0.8) as i32 - 240).max(1000));
        let tab = |leader| TabStop {
            position: width,
            alignment: TabAlignment::Right,
            leader,
        };
        // Style, text, what is between, page
        let mut lines: Vec<(String, String, &str, &str)> = Vec::new();
        match f.kind {
            FormKind::Contents | FormKind::Figures => {
                let gap = if f.is_on("right") { "\t" } else { " " };
                let gap = if f.is_on("pages") { gap } else { "" };
                let pages = ["1", "3", "5", "7", "9", "11", "13", "15", "17"];
                if f.kind == FormKind::Contents {
                    let levels = whole(f, "levels", 1).min(9) as usize;
                    for (n, page) in pages.iter().enumerate().take(levels) {
                        let level = n + 1;
                        lines.push((format!("TOC{level}"), format!("Heading {level}"), gap, page));
                    }
                } else {
                    let label = f.chosen_text("label").unwrap_or("Figure").to_string();
                    for (n, page) in pages.iter().enumerate().take(5) {
                        let text = if f.is_on("with_label") {
                            format!("{label} {}: Text", n + 1)
                        } else {
                            "Text".to_string()
                        };
                        lines.push(("TableofFigures".into(), text, gap, page));
                    }
                }
            }
            FormKind::Index => {
                let gap = if f.is_on("right") { "\t" } else { ", " };
                let letter = f.is_on("letters");
                let heading = |lines: &mut Vec<_>, text: &str| {
                    if letter {
                        lines.push(("IndexHeading".to_string(), text.to_string(), "", ""));
                    }
                };
                heading(&mut lines, "A");
                lines.push(("Index1".into(), "Aristotle".into(), gap, "2"));
                heading(&mut lines, "P");
                if f.chosen("type") == Some(1) {
                    let text = "Planets: Jupiter, 8; Mars, 4".to_string();
                    lines.push(("Index1".into(), text, "", ""));
                } else {
                    lines.push(("Index1".into(), "Planets".into(), gap, "3"));
                    lines.push(("Index2".into(), "Jupiter".into(), gap, "8"));
                    lines.push(("Index2".into(), "Mars".into(), gap, "4"));
                }
            }
            _ => {
                lines.push(("TOAHeading".into(), "Cases".into(), "", ""));
                let pages = if f.is_on("passim") {
                    "passim"
                } else {
                    "1, 2, 4, 6, 9"
                };
                let style = || "TableofAuthorities".to_string();
                lines.push((style(), "Baldwin v. Alberti".into(), "\t", "3"));
                lines.push((style(), "Dravo Corp. v. Metro".into(), "\t", pages));
            }
        }
        let mut doc = self.sample_document();
        for (id, ..) in &lines {
            if !doc.styles.styles.contains_key(id) {
                doc.styles
                    .styles
                    .insert(id.clone(), crate::commands::list_style(id));
            }
        }
        let mut blocks = Vec::new();
        for (style, text, gap, page) in lines {
            let id = doc.alloc_node_id();
            let mut p = Paragraph::new(
                id,
                ParagraphProps {
                    style_id: Some(style),
                    tabs: vec![tab(leader)],
                    ..ParagraphProps::default()
                },
            );
            p.runs.push(Run::text(text, RunProps::default()));
            if gap == "\t" {
                p.runs.push(Run {
                    content: kata_model::InlineKind::Tab,
                    ..Run::text("", RunProps::default())
                });
                p.runs.push(Run::text(page, RunProps::default()));
            } else if !gap.is_empty() {
                p.runs
                    .push(Run::text(format!("{gap}{page}"), RunProps::default()));
            }
            doc.paragraphs.insert(id, p);
            blocks.push(kata_model::Block::Paragraph(id));
        }
        let old = std::mem::replace(&mut doc.sections[0].blocks, blocks);
        for block in old {
            if let kata_model::Block::Paragraph(id) = block {
                doc.paragraphs.remove(&id);
            }
        }
        doc.selection = kata_model::Selection::caret(DocPos::body(doc.first_paragraph_id(), 0));
        self.sample(doc, room, 0.8, |s| s.margin_top = Twip(80))
    }
}
