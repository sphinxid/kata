//! Dialogs for tracked changes, comparing and protecting.

use std::path::Path;

use kata_io::{IoError, open_with_notices};
use kata_model::{
    BookmarkSpan, ChangeBar, ChangeColor, ChangeLook, ColorValue, DocOp, Document, EVERYONE,
    Editing, PasswordHash, Protection, Transaction,
};
use kata_review::CompareOptions;

use crate::controller::AppController;
use crate::file_panel::FilePanelMode;
use crate::form::{Form, Key};

use super::{FormData, FormKind, place};

const LOOKS: [(ChangeLook, &str); 9] = [
    (ChangeLook::Nothing, "(none)"),
    (ChangeLook::ColorOnly, "Color only"),
    (ChangeLook::Bold, "Bold"),
    (ChangeLook::Italic, "Italic"),
    (ChangeLook::Underline, "Underline"),
    (ChangeLook::DoubleUnderline, "Double underline"),
    (ChangeLook::Strike, "Strikethrough"),
    (ChangeLook::DoubleStrike, "Double strikethrough"),
    (ChangeLook::Hidden, "Hidden"),
];
const BARS: [(ChangeBar, &str); 4] = [
    (ChangeBar::Outside, "Outside border"),
    (ChangeBar::Left, "Left border"),
    (ChangeBar::Right, "Right border"),
    (ChangeBar::Nowhere, "(none)"),
];
const KINDS: [(Editing, &str); 4] = [
    (Editing::TrackedChanges, "Tracked changes"),
    (Editing::Comments, "Comments"),
    (Editing::Forms, "Filling in forms"),
    (Editing::Nothing, "No changes (Read only)"),
];
/// What the field for a file says when it means the document on the screen.
const THIS: &str = "This document";

fn color_part(color: ChangeColor) -> Option<ColorValue> {
    match color {
        ChangeColor::ByAuthor => None,
        ChangeColor::Fixed(color) => Some(ColorValue::Rgb(color)),
    }
}

impl AppController {
    // ------------------------------------------------------------------------------ Track Changes

    pub(super) fn track_form(&self) -> Form {
        let v = &self.doc.change_view;
        let mut f = Form::new(FormKind::TrackOptions, "Track Changes Options", 480.0);
        f.title("Show");
        f.check("text", "Insertions and deletions", 6, Some(v.show_text));
        f.check("formats", "Formatting", 3, Some(v.show_formatting));
        f.check("comments", "Comments", 3, Some(v.show_comments));
        f.title("Markup");
        for (key, tint, label, look, color) in [
            (
                "ins",
                "ins_color",
                "Insertions:",
                v.inserted,
                v.inserted_color,
            ),
            ("del", "del_color", "Deletions:", v.deleted, v.deleted_color),
            (
                "fmt",
                "fmt_color",
                "Formatting:",
                v.formatted,
                v.formatted_color,
            ),
        ] {
            f.pick(
                key,
                label,
                6,
                LOOKS.map(|l| l.1),
                place(LOOKS.map(|l| l.0), &look),
            );
            f.color(tint, "Color:", 6, "By author", color_part(color));
        }
        f.pick(
            "bar",
            "Changed lines:",
            6,
            BARS.map(|b| b.1),
            place(BARS.map(|b| b.0), &v.bar),
        );
        f.title("User");
        f.text(
            "name",
            "Name on changes and comments:",
            12,
            self.doc.track_author.clone(),
        );
        f
    }

    pub(super) fn apply_track_form(&mut self, f: &Form) -> Result<(), String> {
        let name = f.text_of("name").trim().to_string();
        if name.is_empty() {
            return Err("Enter the name that changes are marked with".into());
        }
        let look = |key: Key| f.chosen(key).map_or(ChangeLook::Nothing, |n| LOOKS[n].0);
        let color = |key: Key| match f.color_of(key) {
            Some(value) => {
                ChangeColor::Fixed(value.resolve(&self.doc.theme, kata_primitives::Color::BLACK))
            }
            None => ChangeColor::ByAuthor,
        };
        let mut view = self.doc.change_view.clone();
        (view.inserted, view.inserted_color) = (look("ins"), color("ins_color"));
        (view.deleted, view.deleted_color) = (look("del"), color("del_color"));
        (view.formatted, view.formatted_color) = (look("fmt"), color("fmt_color"));
        view.bar = f.chosen("bar").map_or(ChangeBar::Outside, |n| BARS[n].0);
        view.show_text = f.is_on("text");
        view.show_formatting = f.is_on("formats");
        view.show_comments = f.is_on("comments");
        self.settings.change_view = view.clone();
        self.settings.user_name.clone_from(&name);
        self.save_settings();
        self.show_changes_as(view);
        self.doc.track_author = name;
        Ok(())
    }

    // ------------------------------------------------------------------------------ Compare

    pub(super) fn compare_form(&self, combine: bool) -> Form {
        let (kind, title, first, second) = if combine {
            (
                FormKind::Combine,
                "Combine Documents",
                "Original document:",
                "Revised document:",
            )
        } else {
            (
                FormKind::Compare,
                "Compare Documents",
                "Original document (the older one):",
                "Revised document (the newer one):",
            )
        };
        let mut f = Form::new(kind, title, 520.0);
        f.text("first", first, 9, "");
        f.button("browse1", "Browse...", 3);
        if combine {
            f.text("name1", "Label unmarked changes with:", 9, "Original");
        }
        f.text("second", second, 9, THIS);
        f.button("browse2", "Browse...", 3);
        let label = if combine {
            "Label unmarked changes with:"
        } else {
            "Label changes with:"
        };
        f.text("name2", label, 9, self.doc.track_author.clone());
        f.title("What counts as a change");
        f.check("formatting", "Formatting", 6, Some(true));
        f.check("case", "Capital or small letters", 6, Some(true));
        f.check("spaces", "Spaces", 6, Some(true));
        f.pick(
            "level",
            "Show changes at:",
            6,
            ["Word level", "Character level"],
            Some(0),
        );
        f.note("The result opens as a new document. Both files stay as they are.");
        f.focus = Some("first");
        f
    }

    /// The document that a field of the dialog names.
    fn named_document(&self, name: &str) -> Result<Document, String> {
        let name = name.trim();
        if name == THIS {
            return Ok(self.doc.clone());
        }
        if name.is_empty() {
            return Err("Choose both documents".into());
        }
        let opened = open_with_notices(Path::new(name), None);
        opened.map(|o| o.doc).map_err(|e| match e {
            IoError::PasswordNeeded => format!("{name} needs a password. Open it, then compare."),
            e => format!("Could not open {name}: {e}"),
        })
    }

    pub(super) fn apply_compare(&mut self, f: &Form, combine: bool) -> Result<(), String> {
        if self.dirty_since_save && !self.may_start_programs {
            return Err("Save the open document first; the result takes its place".into());
        }
        let (first, second) = (f.text_of("first"), f.text_of("second"));
        if first.trim() == second.trim() && !first.trim().is_empty() {
            return Err("These are the same document".into());
        }
        let one = self.named_document(first)?;
        let two = self.named_document(second)?;
        let options = CompareOptions {
            formatting: f.is_on("formatting"),
            case: f.is_on("case"),
            spaces: f.is_on("spaces"),
            letters: f.chosen("level") == Some(1),
            date: crate::commands::now(),
        };
        let name = |key: Key| match f.text_of(key).trim() {
            "" => "Author".to_string(),
            name => name.to_string(),
        };
        let mut result = if combine {
            let (a, b) = (name("name1"), name("name2"));
            kata_review::combine_documents((&one, &a), (&two, &b), &options)
        } else {
            kata_review::compare_with(&one, &two, &name("name2"), &options)
        };
        result.protect(None);
        result.mark_final(false);
        let count = result.changes().len();
        self.show_beside(result, if combine { "Combined" } else { "Comparison" })?;
        self.say(match count {
            0 => "The documents are the same".to_string(),
            n => format!("{n} change(s) are marked in this new document"),
        });
        Ok(())
    }

    /// Opens a document that does not have a file yet.
    pub(crate) fn show_as_new_document(&mut self, doc: Document, name: &str) {
        let folder = self.document_folder();
        self.replace_document(doc);
        self.current_file = None;
        self.suggested_file = Some(folder.join(format!("{name}.docx")));
        self.dirty_since_save = true;
        self.scroll_y_px = 0.0;
        self.relayout();
    }

    pub(super) fn press_in_compare(&mut self, key: Key) {
        self.browse_for = Some(if key == "browse1" { "first" } else { "second" });
        self.open_builtin_file_browser(FilePanelMode::Compare, "");
    }

    /// A file was chosen for a field of the open dialog.
    pub(crate) fn use_browsed_file(&mut self, path: &Path) {
        if let (Some(key), Some(form)) = (self.browse_for.take(), &mut self.form) {
            form.set_text(key, path.to_string_lossy());
            form.error = None;
        }
    }

    // ------------------------------------------------------------------------------ Protection

    /// The part of the text that is selected, if everybody may change it.
    fn selection_is_open(&self) -> bool {
        let sel = self.doc.selection;
        let one = sel.anchor.paragraph == sel.head.paragraph;
        let (a, b) = (sel.anchor.byte_offset, sel.head.byte_offset);
        if one {
            self.doc
                .is_open(sel.head.paragraph, a.min(b), a.max(b), false)
        } else {
            [sel.anchor, sel.head].iter().all(|p| {
                self.doc
                    .is_open(p.paragraph, p.byte_offset, p.byte_offset, false)
            })
        }
    }

    pub(super) fn restrict_form(&self) -> Form {
        let mut f = Form::new(FormKind::RestrictEditing, "Restrict Editing", 470.0);
        let now = self.doc.settings.protection.clone().unwrap_or_default();
        if now.enforced {
            f.title("This document is protected against unwanted changes");
            f.note(match now.editing {
                Editing::Anything => "You may change everything, but only with the allowed styles.",
                Editing::TrackedChanges => {
                    "You may change this document, but all changes are tracked."
                }
                Editing::Comments => "You may only add comments to this document.",
                Editing::Forms => "You may only fill in forms in this document.",
                Editing::Nothing => "You may only view this document.",
            });
            if !self.doc.open_parts().is_empty() {
                f.note("Some parts may be changed by everybody. They have a yellow background.");
                f.button("next", "Find Next Part I Can Change", 12);
            }
            f.ok = "Stop Protection";
            return f;
        }
        f.title("1. Formatting restrictions");
        let label = "Limit formatting to a selection of styles";
        f.check("styles", label, 12, Some(now.styles_only));
        f.button("allowed", "Allowed Styles...", 5);
        f.title("2. Editing restrictions");
        let label = "Allow only this type of editing in the document:";
        f.check("limit", label, 12, Some(now.editing != Editing::Anything));
        let kind = place(KINDS.map(|k| k.0), &now.editing).unwrap_or(3);
        f.pick("kind", "", 8, KINDS.map(|k| k.1), Some(kind));
        if !self.doc.selection.is_collapsed() {
            let label = "Exception: everyone may freely change the selected text";
            f.check("open", label, 12, Some(self.selection_is_open()));
        } else if self.doc.open_parts().is_empty() {
            f.note("To leave out a part of the document, select it before you open this dialog.");
        }
        if !self.doc.open_parts().is_empty() {
            f.button("close_all", "Remove All Exceptions", 6);
        }
        f.title("3. Start enforcement");
        f.note("You can choose a password that is needed to stop the protection again.");
        f.ok = "Start Protection...";
        Self::restrict_changed(&mut f);
        f
    }

    pub(super) fn restrict_changed(f: &mut Form) {
        let limit = f.is_on("limit");
        f.enable("kind", limit);
        // Tracked changes are possible everywhere already.
        let parts = limit && f.chosen("kind") != Some(0);
        f.enable("open", parts);
        let styles = f.is_on("styles");
        f.enable("allowed", styles);
    }

    pub(super) fn press_in_restrict(&mut self, key: Key) {
        match key {
            "next" => {
                self.close_form();
                self.go_to_open_part();
            }
            "allowed" => self.open_form(FormKind::AllowedStyles),
            "close_all" => {
                let parts = self.doc.open_parts();
                let ops = parts.iter().map(|b| DocOp::RemoveBookmark { id: b.id });
                let ops = ops.collect();
                self.commit_tx(Transaction::new("Remove Exceptions", ops));
                self.close_form();
                self.open_form(FormKind::RestrictEditing);
            }
            _ => {}
        }
    }

    pub(super) fn apply_restrict_form(&mut self, f: &Form) -> Result<(), String> {
        if self.doc.protection().is_some() {
            self.close_form();
            self.stop_protection();
            return Ok(());
        }
        let editing = match f.chosen("kind") {
            Some(n) if f.is_on("limit") => KINDS[n].0,
            _ => Editing::Anything,
        };
        let styles_only = f.is_on("styles");
        if editing == Editing::Anything && !styles_only {
            return Err("Choose what to restrict first".into());
        }
        let is_open = self.selection_is_open();
        if f.was_changed("open") && f.is_on("open") != is_open {
            self.open_selection(!is_open);
        }
        self.pending_protection = Some(Protection {
            editing,
            styles_only,
            enforced: true,
            password: None,
        });
        // The dialog for the password takes the place of this one.
        self.form = None;
        self.open_form(FormKind::EditingPassword);
        Ok(())
    }

    /// Lets everybody change the selected text, or not any more.
    fn open_selection(&mut self, open: bool) {
        let sel = self.doc.selection;
        let ids = self.doc.all_editable_paragraph_ids();
        let key = |p: kata_model::DocPos| {
            let place = ids.iter().position(|id| *id == p.paragraph);
            (place, p.byte_offset)
        };
        let (mut from, mut to) = (sel.anchor, sel.head);
        if key(from) > key(to) {
            std::mem::swap(&mut from, &mut to);
        }
        let ops = if open {
            let id = self.doc.bookmarks.keys().next_back().map_or(1, |id| id + 1);
            vec![DocOp::UpsertBookmark {
                bookmark: BookmarkSpan {
                    id,
                    name: String::new(),
                    start_para: from.paragraph,
                    start_offset: from.byte_offset,
                    end_para: to.paragraph,
                    end_offset: to.byte_offset,
                    editors: Some(EVERYONE.into()),
                    control: None,
                },
            }]
        } else {
            let (lo, hi) = (key(from), key(to));
            let parts = self.doc.open_parts().into_iter();
            let at = |para, offset| key(kata_model::DocPos::body(para, offset));
            parts
                .filter(|b| {
                    at(b.start_para, b.start_offset) <= hi && at(b.end_para, b.end_offset) >= lo
                })
                .map(|b| DocOp::RemoveBookmark { id: b.id })
                .collect()
        };
        self.commit_tx(Transaction::new("Editing Exceptions", ops));
    }

    pub(super) fn styles_allowed_form(&self) -> Form {
        let mut f = Form::new(FormKind::AllowedStyles, "Allowed Styles", 420.0);
        let all = self.style_list(true).into_iter();
        let styles: Vec<(String, String, bool)> = all
            .map(|(id, name)| {
                let locked = self.doc.styles.styles[&id].locked;
                (id, name, !locked)
            })
            .collect();
        f.list(
            "styles",
            "Styles that may be used:",
            12,
            12,
            Self::allowed_names(&styles),
            Some(0),
        );
        f.button("turn", "Allow or Forbid", 4);
        f.button("all", "All", 4);
        f.button("none", "None", 4);
        f.data = FormData::AllowedStyles(styles);
        f
    }

    fn allowed_names(styles: &[(String, String, bool)]) -> Vec<String> {
        let name = |(_, name, on): &(String, String, bool)| {
            format!("{} {name}", if *on { "\u{2611}" } else { "\u{2610}" })
        };
        styles.iter().map(name).collect()
    }

    pub(super) fn press_in_allowed(f: &mut Form, key: Key) {
        let at = f.chosen("styles");
        let FormData::AllowedStyles(styles) = &mut f.data else {
            return;
        };
        match key {
            "turn" => {
                if let Some(style) = at.and_then(|n| styles.get_mut(n)) {
                    style.2 = !style.2;
                }
            }
            // Text without any other style is always possible.
            _ => styles
                .iter_mut()
                .for_each(|s| s.2 = key == "all" || s.0 == "Normal"),
        }
        let names = Self::allowed_names(styles);
        f.set_options("styles", names, at);
    }

    pub(super) fn apply_allowed(&mut self, f: &Form) {
        let FormData::AllowedStyles(styles) = &f.data else {
            return;
        };
        let mut ops = Vec::new();
        for (id, _, allowed) in styles {
            if let Some(style) = self
                .doc
                .styles
                .styles
                .get(id)
                .filter(|s| s.locked == *allowed)
            {
                let mut style = Box::new(style.clone());
                style.locked = !allowed;
                ops.push(DocOp::UpsertStyle { style });
            }
        }
        if !ops.is_empty() {
            self.commit_tx(Transaction::new("Allowed Styles", ops));
        }
    }

    // ------------------------------------------------------------------------------ Passwords

    pub(super) fn password_form(&self, kind: FormKind) -> Form {
        let (title, note) = match kind {
            FormKind::EditingPassword => (
                "Start Protection",
                "Without a password everybody can stop the protection.",
            ),
            FormKind::Unprotect => ("Stop Protection", ""),
            _ => (
                "Encrypt Document",
                "Nobody can open the file without the password. If you lose it, the text is lost.",
            ),
        };
        let mut f = Form::new(kind, title, 430.0);
        match kind {
            FormKind::Unprotect => f.secret("password", "Password:", 12),
            FormKind::EditingPassword => {
                f.secret("password", "New password (optional):", 12);
                f.secret("again", "Enter it again:", 12);
            }
            _ => {
                f.secret("password", "Password:", 12);
                f.secret("again", "Enter it again:", 12);
                if self.file_password.is_some() {
                    f.note("Leave both empty to remove the password.");
                }
            }
        }
        if !note.is_empty() {
            f.note(note);
        }
        f
    }

    pub(super) fn apply_password_form(&mut self, f: &Form) -> Result<(), String> {
        let password = f.text_of("password").to_string();
        if f.kind == FormKind::Unprotect {
            return self.unlock_editing(&password);
        }
        if password != f.text_of("again") {
            return Err("The two passwords are not the same".into());
        }
        if f.kind == FormKind::EditingPassword {
            let Some(mut protection) = self.pending_protection.take() else {
                return Ok(());
            };
            if !password.is_empty() {
                protection.password = Some(new_hash(&password)?);
            }
            self.doc.protect(Some(protection));
            self.edited();
            self.say("The document is protected now. Save it to keep the protection.");
            return Ok(());
        }
        let had_one = self.file_password.is_some();
        if password.is_empty() && !had_one {
            return Err("Enter a password".into());
        }
        self.say(if password.is_empty() {
            "The password is removed when you save the document"
        } else {
            "The document is encrypted with this password when you save it"
        });
        self.file_password = Some(password).filter(|p| !p.is_empty());
        self.dirty_since_save = true;
        Ok(())
    }

    /// Ends the protection, after asking for the password if there is one.
    pub(crate) fn stop_protection(&mut self) {
        let Some(protection) = self.doc.protection() else {
            self.say("The document is not protected");
            return;
        };
        if protection.password.is_some() {
            self.open_form(FormKind::Unprotect);
        } else if let Err(why) = self.unlock_editing("") {
            self.say(why);
        }
    }

    fn unlock_editing(&mut self, password: &str) -> Result<(), String> {
        let Some(protection) = self.doc.protection().cloned() else {
            return Ok(());
        };
        if let Some(known) = &protection.password
            && !kata_io::is_editing_password(known, password)
        {
            return Err("The password is wrong".into());
        }
        // The choices stay for the next time.
        self.doc.protect(Some(Protection {
            enforced: false,
            password: None,
            ..protection
        }));
        self.edited();
        self.say("The document can be changed again");
        Ok(())
    }

    /// Goes to the next part of a protected document that may be changed.
    pub(crate) fn go_to_open_part(&mut self) {
        let parts: Vec<BookmarkSpan> = self.doc.open_parts().into_iter().cloned().collect();
        let place = |b: &BookmarkSpan| kata_model::DocPos::body(b.end_para, b.end_offset);
        let places: Vec<_> = parts.iter().map(place).collect();
        let none = "There is no part that you may change";
        if let Some(n) = self.go_to_next(&places, false, none) {
            let start = kata_model::DocPos::body(parts[n].start_para, parts[n].start_offset);
            self.doc.selection.anchor = start;
        }
    }

    pub(crate) fn toggle_final(&mut self) {
        if !self.doc.signatures().is_empty() {
            self.open_form(FormKind::Signatures);
            return;
        }
        let on = !self.doc.settings.is_final;
        if on && self.doc.protection().is_some() {
            self.say("Stop the protection of the document first");
            return;
        }
        self.doc.mark_final(on);
        self.edited();
        self.say(if on {
            "Marked as final: the document cannot be changed until this is taken back"
        } else {
            "The document can be changed again"
        });
    }

    pub(crate) fn toggle_read_only_advice(&mut self) {
        let on = !self.doc.settings.read_only_recommended;
        self.edit_settings("Always Open Read-Only", |s| s.read_only_recommended = on);
        if self.doc.settings.read_only_recommended == on {
            self.say(if on {
                "Kata and Word will offer to open this document for reading only"
            } else {
                "The document opens for editing"
            });
        }
    }
}

fn new_hash(password: &str) -> Result<PasswordHash, String> {
    kata_io::hash_editing_password(password).map_err(|e| e.to_string())
}
