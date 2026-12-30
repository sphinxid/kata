//! Dialogs for sources and citations.

use std::fmt::Write as _;

use kata_model::references::{KINDS, ROLES, SourceKind};
use kata_model::{CitationStyle, FieldCode, Names, Source};
use kata_review::citations;

use super::{FormData, FormKind};
use crate::controller::AppController;
use crate::form::{Form, Key};

/// A source that is being written, and the tag it had.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SourceDraft {
    pub source: Source,
    pub old_tag: Option<String>,
    /// Goes into the text when it is done.
    pub cite: bool,
    /// Only the list of all documents gets it.
    pub master: bool,
}

/// `BookAuthor` as people write it.
fn field_name(key: &str) -> String {
    match key {
        "URL" | "DOI" => return key.to_string(),
        "InternetSiteTitle" => return "Name of Web Site".into(),
        "CountryRegion" => return "Country/Region".into(),
        "ProducerName" => return "Producer".into(),
        _ => {}
    }
    let mut out = String::new();
    for c in key.chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

fn kind_of(name: &str) -> (usize, &'static SourceKind) {
    let at = KINDS.iter().position(|k| k.name == name).unwrap_or(0);
    (at, &KINDS[at])
}

fn one_text(pieces: Vec<citations::Piece>) -> String {
    pieces.into_iter().map(|(text, _)| text).collect()
}

impl AppController {
    // --------------------------------------------------------------------------------- one source

    pub(crate) fn open_source_form(&mut self, draft: SourceDraft) {
        let form = Self::source_form(draft);
        self.show_form(form);
    }

    pub(super) fn source_form(mut draft: SourceDraft) -> Form {
        let title = if draft.old_tag.is_some() {
            "Edit Source"
        } else {
            "Create Source"
        };
        if draft.source.kind.is_empty() {
            draft.source.kind = KINDS[0].name.into();
        }
        let (at, kind) = kind_of(&draft.source.kind);
        let source = &draft.source;
        let mut f = Form::new(FormKind::Source, title, 540.0);
        f.pick(
            "kind",
            "Type of source:",
            12,
            KINDS.iter().map(|k| k.title),
            Some(at),
        );
        let mut add = |key: Key| {
            if ROLES.contains(&key) {
                let names = source.people.get(key);
                let group = matches!(names, Some(Names::Group(_)));
                let text = names.map(Names::text).unwrap_or_default();
                let label = format!("{} (Last, First; Last, First):", field_name(key));
                f.text(key, &label, if key == "Author" { 9 } else { 12 }, text);
                if key == "Author" {
                    f.check("corporate", "Corporate", 3, Some(group));
                }
            } else {
                let wide = matches!(
                    key,
                    "Title"
                        | "BookTitle"
                        | "InternetSiteTitle"
                        | "URL"
                        | "JournalName"
                        | "PeriodicalTitle"
                        | "ConferenceName"
                        | "PublicationTitle"
                );
                let span = if wide { 12 } else { 6 };
                f.text(
                    key,
                    &format!("{}:", field_name(key)),
                    span,
                    source.field(key),
                );
            }
        };
        for key in kind.fields {
            add(key);
        }
        f.text("tag", "Tag name:", 6, &source.tag);
        f.data = FormData::Source(Box::new(draft));
        f
    }

    /// Takes over what was typed, also for fields that another type of source does not show.
    fn read_source(f: &Form) -> SourceDraft {
        let FormData::Source(draft) = &f.data else {
            return SourceDraft::default();
        };
        let mut draft = draft.as_ref().clone();
        let source = &mut draft.source;
        for key in kind_of(&source.kind).1.fields {
            let text = f.text_of(key).trim().to_string();
            if ROLES.contains(key) {
                let names = if *key == "Author" && f.is_on("corporate") {
                    Some(Names::Group(text)).filter(|n| !n.text().is_empty())
                } else {
                    Names::parse(&text)
                };
                match names {
                    Some(names) => source.people.insert((*key).to_string(), names),
                    None => source.people.remove(*key),
                };
            } else if text.is_empty() {
                source.fields.remove(*key);
            } else {
                source.fields.insert((*key).to_string(), text);
            }
        }
        let tag = f.text_of("tag").trim();
        source.tag = tag.replace([' ', '\\', '"'], "");
        draft
    }

    pub(super) fn source_form_changed(f: &mut Form, key: Key) {
        if key != "kind" {
            return;
        }
        let mut draft = Self::read_source(f);
        draft.source.kind = KINDS[f.chosen("kind").unwrap_or(0)].name.into();
        let new = Self::source_form(draft);
        (f.parts, f.data) = (new.parts, new.data);
        f.focus_on("kind");
    }

    pub(super) fn apply_source_form(&mut self, f: &Form) -> Result<(), String> {
        let mut draft = Self::read_source(f);
        if draft.source.is_placeholder() {
            return Err("Fill in at least the title".into());
        }
        let old = draft.old_tag.clone();
        let known = if draft.master {
            &self.settings.sources
        } else {
            &self.doc.settings.sources
        };
        let mut others: Vec<Source> = known.clone();
        others.retain(|s| Some(&s.tag) != old.as_ref());
        if draft.source.tag.is_empty() {
            draft.source.tag = draft.source.new_tag(&others);
        } else if others.iter().any(|s| s.tag == draft.source.tag) {
            return Err(format!(
                "Another source already has the tag {}",
                draft.source.tag
            ));
        }
        if draft.master {
            if let Some(old) = &old {
                self.settings.sources.retain(|s| s.tag != *old);
            }
            self.settings.keep_source(draft.source);
            self.save_settings();
            return Ok(());
        }
        let tag = draft.source.tag.clone();
        self.keep_source(&draft.source, old.as_deref());
        if draft.cite {
            self.insert_citation(&tag);
        }
        Ok(())
    }

    // ------------------------------------------------------------------------------ all sources

    pub(super) fn manager_form(&self) -> Form {
        let mut f = Form::new(FormKind::ManageSources, "Source Manager", 640.0);
        f.text("find", "Search:", 6, "");
        f.pick(
            "sort",
            "Sort by:",
            6,
            ["Author", "Tag", "Title", "Year"],
            Some(0),
        );
        f.list("master", "Master list (all documents):", 6, 8, [""], None);
        f.list("current", "Current list (this document):", 6, 8, [""], None);
        f.button("to_current", "Copy to Current \u{2192}", 3);
        f.button("delete_master", "Delete", 3);
        f.button("to_master", "\u{2190} Copy to Master", 3);
        f.button("delete_current", "Delete", 3);
        f.button("new", "New...", 3);
        f.button("edit", "Edit...", 3);
        f.note("Preview");
        f.add("cited", "", 12, crate::form::Input::Note);
        f.add("listed", "", 12, crate::form::Input::Note);
        f.ok = "Close";
        self.sync_manager(&mut f);
        f
    }

    fn manager_lists(&self, f: &Form) -> [Vec<Source>; 2] {
        let find = f.text_of("find").to_lowercase();
        let sort = f.chosen("sort").unwrap_or(0);
        [&self.settings.sources, &self.doc.settings.sources].map(|all| {
            let mut out: Vec<Source> = all
                .iter()
                .filter(|s| {
                    let text = format!("{} {}", s.tag, s.summary()).to_lowercase();
                    text.contains(&find)
                })
                .cloned()
                .collect();
            out.sort_by_cached_key(|s| match sort {
                1 => s.tag.to_lowercase(),
                2 => s.field("Title").to_lowercase(),
                3 => s.field("Year").to_string(),
                _ => s.first_name().to_lowercase(),
            });
            out
        })
    }

    pub(super) fn sync_manager(&self, f: &mut Form) {
        let [master, current] = self.manager_lists(f);
        let cited = citations::cited_tags(&self.doc);
        let names = |all: &[Source], mark: bool| -> Vec<String> {
            all.iter()
                .map(|s| {
                    let sign = if !mark {
                        ""
                    } else if s.is_placeholder() {
                        "? "
                    } else if cited.contains(&s.tag) {
                        "\u{2713} "
                    } else {
                        ""
                    };
                    let text = if s.is_placeholder() {
                        s.tag.clone()
                    } else {
                        s.summary()
                    };
                    format!("{sign}{text}")
                })
                .collect()
        };
        let (at_master, at_current) = (f.chosen("master"), f.chosen("current"));
        let keep = |at: Option<usize>, len: usize| at.map(|n| n.min(len.saturating_sub(1)));
        f.set_options(
            "master",
            names(&master, false),
            keep(at_master, master.len()),
        );
        let usual = at_master.is_none() && !current.is_empty();
        let at = keep(at_current, current.len()).or(usual.then_some(0));
        f.set_options("current", names(&current, true), at);
        let shown = f.chosen("current").and_then(|n| current.get(n));
        let shown = shown.or_else(|| master.get(f.chosen("master")?));
        let (mut cite, mut list) = (String::new(), String::new());
        if let Some(source) = shown.filter(|s| !s.is_placeholder()) {
            let style = self.doc.settings.citation_style;
            let mut doc = self.sample_document();
            doc.settings.sources = vec![source.clone()];
            let code = FieldCode::parse(&format!("CITATION {}", source.tag));
            let text = citations::citation(&doc, &code, std::slice::from_ref(&source.tag));
            cite = format!("Citation ({}):  {text}", style.name());
            list = format!("Entry:  {}", one_text(citations::entry(source, style)));
        }
        for (key, text) in [("cited", cite), ("listed", list)] {
            if let Some(part) = f.part_mut(key) {
                part.label = text;
            }
        }
        let (master, current) = (f.chosen("master").is_some(), f.chosen("current").is_some());
        f.enable("to_current", master);
        f.enable("delete_master", master);
        f.enable("to_master", current);
        f.enable("delete_current", current);
        f.enable("edit", master || current);
    }

    pub(super) fn manager_changed(&self, f: &mut Form, key: Key) {
        // Only one of the lists has the source that is meant.
        let other = match key {
            "master" => "current",
            "current" => "master",
            _ => "",
        };
        if let Some(part) = f.part_mut(other)
            && let crate::form::Input::List { chosen, .. } = &mut part.input
        {
            *chosen = None;
        }
        self.sync_manager(f);
    }

    pub(super) fn press_in_manager(&mut self, key: Key) {
        let Some(mut form) = self.form.take() else {
            return;
        };
        let [master, current] = self.manager_lists(&form);
        let of_master = form.chosen("master").and_then(|n| master.get(n)).cloned();
        let of_current = form.chosen("current").and_then(|n| current.get(n)).cloned();
        let cited = citations::cited_tags(&self.doc);
        match (key, of_master, of_current) {
            ("to_current", Some(source), _) => {
                if self
                    .doc
                    .settings
                    .sources
                    .iter()
                    .any(|s| s.tag == source.tag)
                {
                    form.error = Some("The document already has a source with this tag".into());
                } else {
                    self.edit_settings("Add Source", |s| s.sources.push(source));
                }
            }
            ("to_master", _, Some(source)) => {
                self.settings.keep_source(source);
                self.save_settings();
            }
            ("delete_master", Some(source), _) => {
                self.settings.sources.retain(|s| *s != source);
                self.save_settings();
            }
            ("delete_current", _, Some(source)) => {
                if cited.contains(&source.tag) {
                    form.error =
                        Some("The text cites this source; take the citation out first".into());
                } else {
                    self.edit_settings("Delete Source", |s| {
                        s.sources.retain(|x| x.tag != source.tag);
                    });
                }
            }
            ("new", ..) => {
                self.form = Some(form);
                self.open_source_form(SourceDraft::default());
                return;
            }
            ("edit", master, current) => {
                self.form = Some(form);
                if let Some(source) = current.clone().or(master) {
                    self.open_source_form(SourceDraft {
                        old_tag: Some(source.tag.clone()),
                        source,
                        cite: false,
                        master: current.is_none(),
                    });
                }
                return;
            }
            _ => {}
        }
        self.sync_manager(&mut form);
        self.form = Some(form);
    }

    // -------------------------------------------------------------------------------- citations

    pub(super) fn placeholder_form(&self) -> Form {
        let mut f = Form::new(FormKind::Placeholder, "Placeholder Name", 380.0);
        let taken = &self.doc.settings.sources;
        let free = |n: &u32| !taken.iter().any(|s| s.tag == format!("Placeholder{n}"));
        let n = (1..=u32::MAX).find(free).unwrap_or(1);
        f.text(
            "name",
            "A name for the source that you will fill in later:",
            12,
            format!("Placeholder{n}"),
        );
        f
    }

    pub(super) fn apply_placeholder(&mut self, f: &Form) -> Result<(), String> {
        let tag = f.text_of("name").trim().to_string();
        if tag.is_empty() || !tag.chars().all(|c| c.is_alphanumeric() || c == '_') {
            return Err("Use letters and digits only".into());
        }
        if !self.doc.settings.sources.iter().any(|s| s.tag == tag) {
            let source = Source {
                tag: tag.clone(),
                kind: "Misc".into(),
                ..Source::default()
            };
            self.keep_source(&source, None);
        }
        self.insert_citation(&tag);
        Ok(())
    }

    /// The citation at the cursor: where it is and its code.
    pub(crate) fn citation_here(&self) -> Option<(kata_primitives::NodeId, usize, FieldCode)> {
        let (para, start, code) = self.field_here()?;
        let code = FieldCode::parse(&code);
        (code.name == "CITATION").then_some((para, start, code))
    }

    pub(super) fn citation_form(&mut self) -> Option<Form> {
        let Some((_, _, code)) = self.citation_here() else {
            self.say("Put the cursor in a citation first");
            return None;
        };
        let mut f = Form::new(FormKind::EditCitation, "Edit Citation", 380.0);
        f.title("Add");
        f.text("pages", "Pages:", 12, code.value("p").unwrap_or(""));
        f.title("Suppress");
        f.check("author", "Author", 4, Some(code.has("n")));
        f.check("year", "Year", 4, Some(code.has("y")));
        f.check("title", "Title", 4, Some(code.has("t")));
        f.button("source", "Edit Source...", 6);
        f.button("static", "Convert to Text", 6);
        Some(f)
    }

    pub(super) fn apply_citation_form(&mut self, f: &Form) {
        let Some((para, start, code)) = self.citation_here() else {
            return;
        };
        let Some(tag) = code.args.first() else {
            return;
        };
        let mut new = format!("CITATION {tag}");
        let pages = f.text_of("pages").trim();
        if !pages.is_empty() {
            let _ = write!(new, " \\p {}", kata_model::field::quoted(pages));
        }
        for (key, switch) in [("author", " \\n"), ("year", " \\y"), ("title", " \\t")] {
            if f.is_on(key) {
                new.push_str(switch);
            }
        }
        // Other sources in the same brackets and settings without a field stay.
        let mut later = false;
        for (name, value) in &code.switches {
            later |= name == "m";
            if later || !matches!(name.as_str(), "p" | "n" | "y" | "t") {
                let _ = write!(new, " \\{name}");
                if let Some(value) = value {
                    let plain = value.chars().all(char::is_alphanumeric);
                    let value = if plain {
                        value.clone()
                    } else {
                        kata_model::field::quoted(value)
                    };
                    let _ = write!(new, " {value}");
                }
            }
        }
        self.set_field_code(para, start, &new);
    }

    pub(super) fn press_in_citation(&mut self, key: Key) {
        let code = self.citation_here().map(|c| c.2);
        self.close_form();
        if key == "static" {
            self.unlink_fields();
            return;
        }
        let tag = code.and_then(|c| c.args.first().cloned());
        self.edit_source(tag.as_deref().unwrap_or(""));
    }

    pub(crate) fn edit_source(&mut self, tag: &str) {
        let source = self
            .doc
            .settings
            .sources
            .iter()
            .find(|s| s.tag == tag)
            .cloned();
        if let Some(source) = source {
            self.open_source_form(SourceDraft {
                old_tag: Some(tag.to_string()),
                source,
                ..SourceDraft::default()
            });
        } else {
            self.say("The document has no source for this citation");
        }
    }

    pub(crate) fn set_citation_style(&mut self, style: CitationStyle) {
        self.edit_settings("Citation Style", |s| s.citation_style = style);
        self.say(format!(
            "Citations and bibliography follow {}",
            style.name()
        ));
    }
}
