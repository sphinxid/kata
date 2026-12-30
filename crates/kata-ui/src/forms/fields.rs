//! Dialogs for fields, the properties of the document, and pieces of text that are used again.

use kata_model::{DocProperties, FieldCode};

use super::FormKind;
use crate::controller::AppController;
use crate::form::{Form, Key};
use crate::settings::BuildingBlock;

type Options = &'static [(&'static str, &'static str)];

/// Category, name, what it shows, code, and what can be added to it.
struct FieldInfo {
    category: &'static str,
    name: &'static str,
    about: &'static str,
    code: &'static str,
    options: Options,
}

const fn info(
    category: &'static str,
    name: &'static str,
    about: &'static str,
    code: &'static str,
    options: Options,
) -> FieldInfo {
    FieldInfo {
        category,
        name,
        about,
        code,
        options,
    }
}

const NUMBERS: Options = &[
    ("1, 2, 3", "\\* Arabic"),
    ("a, b, c", "\\* alphabetic"),
    ("A, B, C", "\\* ALPHABETIC"),
    ("i, ii, iii", "\\* roman"),
    ("I, II, III", "\\* ROMAN"),
    ("1st, 2nd, 3rd", "\\* Ordinal"),
    ("One, Two, Three", "\\* CardText"),
    ("First, Second, Third", "\\* OrdText"),
];
const DATES: Options = &[
    ("29/12/2026", "\\@ \"dd/MM/yyyy\""),
    ("12/29/2026", "\\@ \"M/d/yyyy\""),
    ("2026-12-29", "\\@ \"yyyy-MM-dd\""),
    ("29 December 2026", "\\@ \"d MMMM yyyy\""),
    ("December 29, 2026", "\\@ \"MMMM d, yyyy\""),
    ("Tuesday, 29 December 2026", "\\@ \"dddd, d MMMM yyyy\""),
    ("29-Dec-26", "\\@ \"d-MMM-yy\""),
    ("14:30", "\\@ \"HH:mm\""),
    ("2:30 PM", "\\@ \"h:mm am/pm\""),
    ("29/12/2026 14:30", "\\@ \"dd/MM/yyyy HH:mm\""),
];
const CASES: Options = &[
    ("UPPERCASE", "\\* Upper"),
    ("lowercase", "\\* Lower"),
    ("First capital", "\\* FirstCap"),
    ("Title Case", "\\* Caps"),
];
const REFS: Options = &[
    ("Hyperlink", "\\h"),
    ("Paragraph number", "\\r"),
    ("Paragraph number, no context", "\\n"),
    ("Paragraph number, full context", "\\w"),
    ("Above or below", "\\p"),
    ("UPPERCASE", "\\* Upper"),
];
const FORMULAS: Options = &[
    ("1,234.50", "\\# \"#,##0.00\""),
    ("1234", "\\# \"0\""),
    ("$1,234.50", "\\# \"$#,##0.00\""),
];

const DATE: &str = "Date and Time";
const DOCUMENT: &str = "Document Information";
const FORMULA: &str = "Equations and Formulas";
const INDEX: &str = "Index and Tables";
const LINKS: &str = "Links and References";
const MAIL: &str = "Mail Merge";
const NUMBERING: &str = "Numbering";
const USER: &str = "User Information";
const AUTOMATION: &str = "Document Automation";

const FIELDS: &[FieldInfo] = &[
    info(
        NUMBERING,
        "Page",
        "The number of this page",
        "PAGE",
        NUMBERS,
    ),
    info(
        DOCUMENT,
        "NumPages",
        "How many pages the document has",
        "NUMPAGES",
        NUMBERS,
    ),
    info(
        NUMBERING,
        "Section",
        "The number of this section",
        "SECTION",
        NUMBERS,
    ),
    info(
        NUMBERING,
        "SectionPages",
        "How many pages this section has",
        "SECTIONPAGES",
        NUMBERS,
    ),
    info(
        NUMBERING,
        "Seq",
        "Counts captions and other things by name",
        "SEQ Figure",
        NUMBERS,
    ),
    info(
        NUMBERING,
        "RevNum",
        "How often the document was saved",
        "REVNUM",
        NUMBERS,
    ),
    info(DATE, "Date", "Today's date", "DATE", DATES),
    info(DATE, "Time", "The time now", "TIME", DATES),
    info(
        DATE,
        "CreateDate",
        "When the document was made",
        "CREATEDATE",
        DATES,
    ),
    info(
        DATE,
        "SaveDate",
        "When the document was last saved",
        "SAVEDATE",
        DATES,
    ),
    info(
        DOCUMENT,
        "Author",
        "Who wrote the document",
        "AUTHOR",
        CASES,
    ),
    info(
        DOCUMENT,
        "Title",
        "The title in the properties",
        "TITLE",
        CASES,
    ),
    info(
        DOCUMENT,
        "Subject",
        "The subject in the properties",
        "SUBJECT",
        CASES,
    ),
    info(
        DOCUMENT,
        "Keywords",
        "The keywords in the properties",
        "KEYWORDS",
        CASES,
    ),
    info(
        DOCUMENT,
        "Comments",
        "The comments in the properties",
        "COMMENTS",
        CASES,
    ),
    info(
        DOCUMENT,
        "LastSavedBy",
        "Who saved the document last",
        "LASTSAVEDBY",
        CASES,
    ),
    info(
        DOCUMENT,
        "DocProperty",
        "A property by its name",
        "DOCPROPERTY Company",
        CASES,
    ),
    info(
        DOCUMENT,
        "FileName",
        "The name of the file",
        "FILENAME",
        &[("With the folder", "\\p"), ("UPPERCASE", "\\* Upper")],
    ),
    info(
        DOCUMENT,
        "FileSize",
        "How big the file is",
        "FILESIZE",
        &[("In kilobytes", "\\k"), ("In megabytes", "\\m")],
    ),
    info(
        DOCUMENT,
        "NumWords",
        "How many words there are",
        "NUMWORDS",
        NUMBERS,
    ),
    info(
        DOCUMENT,
        "NumChars",
        "How many letters there are",
        "NUMCHARS",
        NUMBERS,
    ),
    info(USER, "UserName", "Your name", "USERNAME", CASES),
    info(USER, "UserInitials", "Your initials", "USERINITIALS", CASES),
    info(
        FORMULA,
        "= (Formula)",
        "Works out a formula",
        "=SUM(ABOVE)",
        FORMULAS,
    ),
    info(
        FORMULA,
        "Symbol",
        "A character by its number",
        "SYMBOL 169",
        &[],
    ),
    info(LINKS, "Ref", "The text of a bookmark", "REF Name", REFS),
    info(
        LINKS,
        "PageRef",
        "The page of a bookmark",
        "PAGEREF Name",
        &[
            ("Hyperlink", "\\h"),
            ("\"on page 3\" or above and below", "\\p"),
        ],
    ),
    info(
        LINKS,
        "NoteRef",
        "The number of a note in a bookmark",
        "NOTEREF Name",
        &[("Hyperlink", "\\h"), ("Above or below", "\\p")],
    ),
    info(
        LINKS,
        "StyleRef",
        "The nearest text with a style",
        "STYLEREF \"Heading 1\"",
        &[
            ("Last on the page", "\\l"),
            ("Paragraph number", "\\n"),
            ("Paragraph number, full context", "\\w"),
            ("Above or below", "\\p"),
        ],
    ),
    info(
        LINKS,
        "Quote",
        "The text you write here",
        "QUOTE \"Text\"",
        CASES,
    ),
    info(
        LINKS,
        "Citation",
        "Refers to a source by its tag",
        "CITATION Tag",
        &[
            ("Pages", "\\p \"1-2\""),
            ("Without the author", "\\n"),
            ("Without the year", "\\y"),
        ],
    ),
    info(
        INDEX,
        "TOC",
        "Table of contents",
        "TOC \\o \"1-3\" \\h \\z \\u",
        &[("Without page numbers", "\\n")],
    ),
    info(
        INDEX,
        "TC",
        "An entry for the table of contents",
        "TC \"Text\" \\l 1",
        &[],
    ),
    info(
        INDEX,
        "Index",
        "The index",
        "INDEX \\e \", \" \\c \"1\"",
        &[
            ("Letters above the groups", "\\h \"A\""),
            ("In one paragraph", "\\r"),
        ],
    ),
    info(
        INDEX,
        "XE",
        "An entry for the index",
        "XE \"Entry:Subentry\"",
        &[
            ("Bold page number", "\\b"),
            ("Italic page number", "\\i"),
            ("Cross-reference", "\\t \"See \""),
        ],
    ),
    info(
        INDEX,
        "TOA",
        "Table of authorities",
        "TOA \\h \\c \"1\" \\p",
        &[],
    ),
    info(
        INDEX,
        "TA",
        "An entry for the table of authorities",
        "TA \\l \"Long\" \\s \"Short\" \\c 1",
        &[],
    ),
    info(
        INDEX,
        "Bibliography",
        "The sources of the document",
        "BIBLIOGRAPHY",
        &[],
    ),
    info(
        AUTOMATION,
        "If",
        "One of two texts",
        "IF 1 = 1 \"Yes\" \"No\"",
        CASES,
    ),
    info(
        AUTOMATION,
        "Compare",
        "1 if it is true, 0 if not",
        "COMPARE 1 = 1",
        &[],
    ),
    info(
        MAIL,
        "MergeField",
        "A column of the recipients",
        "MERGEFIELD Name",
        CASES,
    ),
];
const CATEGORIES: [&str; 10] = [
    "(All)", DATE, AUTOMATION, DOCUMENT, FORMULA, INDEX, LINKS, MAIL, NUMBERING, USER,
];

fn fields_in(category: usize) -> Vec<&'static FieldInfo> {
    let name = CATEGORIES[category.min(CATEGORIES.len() - 1)];
    let mut out: Vec<&FieldInfo> = FIELDS
        .iter()
        .filter(|f| category == 0 || f.category == name)
        .collect();
    out.sort_by_key(|f| f.name.to_lowercase());
    out
}

/// Lists that are more than one paragraph.
fn is_list(code: &str) -> bool {
    let name = FieldCode::parse(code).name;
    matches!(name.as_str(), "TOC" | "INDEX" | "TOA" | "BIBLIOGRAPHY")
}

/// Fields of the properties dialog.
fn property(p: &mut DocProperties, key: Key) -> Option<&mut String> {
    Some(match key {
        "title" => &mut p.title,
        "subject" => &mut p.subject,
        "author" => &mut p.author,
        "manager" => &mut p.manager,
        "company" => &mut p.company,
        "category" => &mut p.category,
        "keywords" => &mut p.keywords,
        "status" => &mut p.status,
        "comments" => &mut p.comments,
        _ => return None,
    })
}

const PROPERTIES: [(Key, &str, u8); 9] = [
    ("title", "Title:", 12),
    ("subject", "Subject:", 12),
    ("author", "Author:", 6),
    ("manager", "Manager:", 6),
    ("company", "Company:", 6),
    ("category", "Category:", 6),
    ("keywords", "Keywords:", 6),
    ("status", "Status:", 6),
    ("comments", "Comments:", 12),
];
const GALLERIES: [&str; 2] = ["Quick Parts", "AutoText"];

impl AppController {
    // ------------------------------------------------------------------------------------ fields

    pub(super) fn field_form() -> Form {
        let mut f = Form::new(FormKind::Field, "Field", 580.0);
        f.pick("category", "Categories:", 5, CATEGORIES, Some(0));
        f.text("code", "Field codes:", 7, "");
        f.list("names", "Field names:", 5, 11, [""], None);
        f.list(
            "options",
            "Field options (press to add):",
            7,
            11,
            [""],
            None,
        );
        f.add("about", "", 12, crate::form::Input::Note);
        f.check(
            "keep",
            "Preserve formatting during updates",
            12,
            Some(false),
        );
        Self::sync_field_form(&mut f, None);
        f
    }

    fn sync_field_form(f: &mut Form, at: Option<usize>) {
        let known = fields_in(f.chosen("category").unwrap_or(0));
        if at.is_none() {
            let names = known.iter().map(|x| x.name.to_string()).collect();
            f.set_options("names", names, Some(0));
        }
        let Some(info) = known.get(f.chosen("names").unwrap_or(0)) else {
            return;
        };
        let options = info.options.iter().map(|o| o.0.to_string()).collect();
        f.set_options("options", options, None);
        f.set_text("code", info.code);
        if let Some(part) = f.part_mut("about") {
            part.label = format!("Description: {}", info.about);
        }
    }

    pub(super) fn field_form_changed(f: &mut Form, key: Key) {
        match key {
            "category" => Self::sync_field_form(f, None),
            "names" => Self::sync_field_form(f, f.chosen("names")),
            "options" => {
                let known = fields_in(f.chosen("category").unwrap_or(0));
                let info = known.get(f.chosen("names").unwrap_or(0));
                let option = info.and_then(|i| i.options.get(f.chosen("options")?));
                let Some((_, add)) = option else { return };
                let mut code = f.text_of("code").trim().to_string();
                // A second format takes the place of the first one.
                let sign = &add[..2];
                if matches!(sign, "\\*" | "\\@" | "\\#")
                    && let Some(at) = code.find(sign)
                {
                    code.truncate(at);
                } else if code.contains(add) {
                    return;
                }
                f.set_text("code", format!("{} {add}", code.trim_end()));
            }
            _ => {}
        }
    }

    pub(super) fn apply_field_form(&mut self, f: &Form) -> Result<(), String> {
        let code = f.text_of("code").trim();
        let code = code.trim_matches(['{', '}']).trim();
        if code.is_empty() {
            return Err("Choose a field or type its code".into());
        }
        if is_list(code) {
            let list = crate::commands::List::new(code);
            self.insert_list(&list, None, 1);
            return Ok(());
        }
        let keep = f.is_on("keep") && !code.to_ascii_uppercase().contains("MERGEFORMAT");
        let code = if keep {
            format!("{code} \\* MERGEFORMAT")
        } else {
            code.to_string()
        };
        self.insert_field(&code);
        Ok(())
    }

    // -------------------------------------------------------------------------------- properties

    pub(super) fn properties_form(&self) -> Form {
        let mut p = self.doc.settings.properties.clone();
        let mut f = Form::new(FormKind::Properties, "Document Properties", 480.0);
        for (key, label, span) in PROPERTIES {
            let value = property(&mut p, key).cloned().unwrap_or_default();
            f.text(key, label, span, value);
        }
        f
    }

    pub(super) fn apply_properties(&mut self, f: &Form) {
        self.edit_settings("Document Properties", |s| {
            for (key, ..) in PROPERTIES {
                if let Some(value) = property(&mut s.properties, key) {
                    *value = f.text_of(key).trim().to_string();
                }
            }
        });
    }

    /// Puts a property into the text. It changes along with the property.
    pub(crate) fn insert_property(&mut self, n: usize) {
        let shown = self
            .doc
            .settings
            .properties
            .shown()
            .map(|(name, code, v)| (name, code, v.is_empty()));
        let Some((name, code, is_empty)) = shown.get(n).copied() else {
            return;
        };
        if is_empty && name != "Author" {
            self.open_form(FormKind::Properties);
            self.say(format!("Fill in {name} first, then insert it"));
            return;
        }
        self.insert_field(code);
    }

    // --------------------------------------------------------------------------- building blocks

    pub(super) fn save_block_form(&mut self) -> Option<Form> {
        let sel = self.doc.selection;
        if sel.is_collapsed() {
            self.say("Select the text to keep first");
            return None;
        }
        let words = self.marked_words();
        let name: Vec<&str> = words.split_whitespace().take(3).collect();
        Some(Self::block_form(
            "Create New Building Block",
            &BuildingBlock {
                name: name.join(" "),
                category: "General".into(),
                ..BuildingBlock::default()
            },
        ))
    }

    fn block_form(title: &str, block: &BuildingBlock) -> Form {
        let mut f = Form::new(FormKind::SaveBlock, title, 420.0);
        f.text("name", "Name:", 12, &block.name);
        let gallery = GALLERIES
            .iter()
            .position(|g| *g == block.gallery)
            .unwrap_or(0);
        f.pick("gallery", "Gallery:", 6, GALLERIES, Some(gallery));
        f.text("category", "Category:", 6, &block.category);
        f.text("about", "Description:", 12, &block.about);
        f
    }

    pub(super) fn apply_block_form(&mut self, f: &Form) -> Result<(), String> {
        let name = f.text_of("name").trim().to_string();
        if name.is_empty() {
            return Err("Type a name".into());
        }
        let changed = match &f.data {
            super::FormData::Block(old) => Some(old.clone()),
            _ => None,
        };
        let bundle = if let Some(old) = &changed {
            let mut blocks = self.settings.blocks.iter();
            blocks.find(|b| b.name == *old).map(|b| b.content.clone())
        } else {
            kata_io::ClipboardBundle::from_selection(&self.doc, self.doc.selection)
        };
        let content = bundle.ok_or("This cannot be kept")?;
        let gallery = GALLERIES[f.chosen("gallery").unwrap_or(0)].to_string();
        let block = BuildingBlock {
            name: name.clone(),
            gallery,
            category: f.text_of("category").trim().to_string(),
            about: f.text_of("about").trim().to_string(),
            content,
        };
        self.settings
            .blocks
            .retain(|b| b.name != name && Some(&b.name) != changed.as_ref());
        self.settings.blocks.push(block);
        self.settings.blocks.sort_by_key(|b| b.name.to_lowercase());
        self.save_settings();
        self.say(format!(
            "Kept as \"{name}\"; type the name and press F3 to insert it"
        ));
        Ok(())
    }

    pub(super) fn organizer_form(&self) -> Form {
        let mut f = Form::new(FormKind::Organizer, "Building Blocks Organizer", 560.0);
        f.list("blocks", "Building blocks:", 6, 10, [""], None);
        f.add("sample", "Preview", 6, crate::form::Input::Preview(200.0));
        f.add("about", "", 12, crate::form::Input::Note);
        f.button("edit", "Edit Properties...", 4);
        f.button("delete", "Delete", 3);
        f.ok = "Insert";
        self.sync_organizer(&mut f, Some(0));
        f
    }

    pub(super) fn sync_organizer(&self, f: &mut Form, at: Option<usize>) {
        let blocks = &self.settings.blocks;
        let names = blocks
            .iter()
            .map(|b| format!("{} ({})", b.name, b.gallery))
            .collect();
        let at = at
            .or(f.chosen("blocks"))
            .map(|n| n.min(blocks.len().saturating_sub(1)));
        f.set_options("blocks", names, at);
        let block = f.chosen("blocks").and_then(|n| blocks.get(n));
        let about = match block {
            Some(b) if b.about.is_empty() => format!("Category: {}", b.category),
            Some(b) => format!("Category: {}. {}", b.category, b.about),
            None => "Select text and choose \"Save Selection to Quick Part Gallery...\"".into(),
        };
        if let Some(part) = f.part_mut("about") {
            part.label = about;
        }
        f.enable("edit", block.is_some());
        f.enable("delete", block.is_some());
    }

    pub(super) fn press_in_organizer(&mut self, key: Key) {
        let Some(mut form) = self.form.take() else {
            return;
        };
        let Some(at) = form.chosen("blocks") else {
            self.form = Some(form);
            return;
        };
        if key == "delete" && at < self.settings.blocks.len() {
            self.settings.blocks.remove(at);
            self.save_settings();
            self.sync_organizer(&mut form, Some(at));
        }
        self.form = Some(form);
        if key == "edit"
            && let Some(block) = self.settings.blocks.get(at).cloned()
        {
            let mut f = Self::block_form("Modify Building Block", &block);
            f.data = super::FormData::Block(block.name);
            self.show_form(f);
        }
    }

    pub(super) fn organizer_sample(
        &self,
        f: &Form,
        room: (f32, f32),
    ) -> Option<crate::form::Sample> {
        let block = self.settings.blocks.get(f.chosen("blocks")?)?;
        let mut doc = self.sample_document();
        let first = doc.first_paragraph_id();
        let mode = kata_io::PasteMode::KeepSource;
        let ops = block.content.to_paste_ops(&doc, first, 0, mode);
        doc.apply(kata_model::Transaction::new("", ops)).ok()?;
        self.sample(doc, room, 0.7, |s| s.margin_top = kata_primitives::Twip(80))
    }

    pub(crate) fn insert_block(&mut self, n: usize) {
        if let Some(block) = self.settings.blocks.get(n).cloned() {
            self.paste_bundle(&block.content, kata_io::PasteMode::KeepSource);
        }
    }

    pub(super) fn apply_organizer(&mut self, f: &Form) -> Result<(), String> {
        let at = f.chosen("blocks").ok_or("There is nothing to insert yet")?;
        self.insert_block(at);
        Ok(())
    }

    /// F3: puts the building block in place of its name in front of the cursor.
    pub(crate) fn expand_block(&mut self) {
        let head = self.doc.selection.head;
        let text = self
            .doc
            .paragraph(head.paragraph)
            .map(kata_model::Paragraph::plain_text);
        let before = text.as_deref().and_then(|t| t.get(..head.byte_offset));
        let before = before.unwrap_or("").to_string();
        let lower = before.to_lowercase();
        let fits = |name: &str| {
            let name = name.to_lowercase();
            let start = lower.len().checked_sub(name.len())?;
            let whole = lower.ends_with(&name)
                && lower.len() == before.len()
                && !lower[..start].ends_with(char::is_alphanumeric);
            whole.then_some(start)
        };
        // The longest name that fits, or the only one that starts with the last word
        let blocks = self.settings.blocks.iter().enumerate();
        let mut found: Vec<(usize, usize)> = blocks
            .filter_map(|(n, b)| Some((n, fits(&b.name)?)))
            .collect();
        found.sort_by_key(|(_, start)| *start);
        let best = found.first().copied().or_else(|| {
            let start = lower.rfind(char::is_whitespace).map_or(0, |i| i + 1);
            let word = lower.get(start..).filter(|w| w.len() >= 2)?;
            let blocks = self.settings.blocks.iter().enumerate();
            let mut same = blocks.filter(|(_, b)| b.name.to_lowercase().starts_with(word));
            let only = same.next()?;
            (same.next().is_none() && lower.len() == before.len()).then_some((only.0, start))
        });
        let Some((n, start)) = best else {
            self.say("No building block has this name; Quick Parts lists them");
            return;
        };
        let from = kata_model::DocPos::body(head.paragraph, start);
        self.doc.selection = kata_model::Selection {
            anchor: from,
            ..kata_model::Selection::caret(head)
        };
        self.insert_block(n);
    }
}
