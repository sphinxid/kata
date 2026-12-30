//! Dialogs of the File page: what a document contains, its versions and its template.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use kata_io::open_with_notices;
use kata_model::{DocOp, DocProperties, InlineKind, Transaction};
use kata_review::CompareOptions;

use crate::controller::{AppController, PendingConfirmAction};
use crate::file_panel::FilePanelMode;
use crate::form::{Form, Key};
use crate::versions::{self, Version};

use super::{FormData, FormKind};

/// How long a document rests before it is saved by itself.
const REST: Duration = Duration::from_secs(5);
/// Versions that are kept while a document saves itself are this far apart.
const VERSION_PAUSE: Duration = Duration::from_secs(600);

/// Work that was not saved before Kata ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LostWork {
    /// The folder that holds it
    pub folder: PathBuf,
    pub original: Option<PathBuf>,
    pub changed: std::time::SystemTime,
}

/// What to do with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LostRequest {
    Recover(PathBuf),
    Delete(PathBuf),
}

/// What can be removed before a document is given away.
const FINDINGS: [(Key, &str); 7] = [
    ("comments", "Comments"),
    ("changes", "Tracked changes (they are accepted)"),
    ("properties", "Document properties and personal information"),
    ("margins", "Headers and footers"),
    ("hidden", "Hidden text"),
    ("objects", "Hidden objects"),
    ("custom", "Data of other programs"),
];

impl AppController {
    // ------------------------------------------------------------------------------ Inspect

    /// How much there is of each of [`FINDINGS`].
    fn findings(&self) -> [usize; 7] {
        let doc = &self.doc;
        let hidden = |p: &kata_model::Paragraph| {
            let runs = p.runs.iter().filter(|r| self.is_hidden_run(p.id, r));
            runs.count()
        };
        let properties = DocProperties {
            revision: 0,
            created: String::new(),
            modified: String::new(),
            ..doc.settings.properties.clone()
        };
        let texts = [
            &properties.title,
            &properties.subject,
            &properties.author,
            &properties.manager,
            &properties.company,
            &properties.category,
            &properties.keywords,
            &properties.comments,
            &properties.status,
            &properties.last_modified_by,
        ];
        let custom = doc.passthrough.untouched_parts.keys();
        [
            doc.comments.len(),
            doc.changes().len(),
            texts.iter().filter(|t| !t.is_empty()).count(),
            doc.headers.len() + doc.footers.len(),
            doc.paragraphs.values().map(hidden).sum(),
            doc.floats.values().filter(|f| f.hidden).count(),
            custom.filter(|name| is_foreign(name)).count(),
        ]
    }

    fn is_hidden_run(&self, para: kata_primitives::NodeId, run: &kata_model::Run) -> bool {
        // Marks for indexes and the like are hidden on purpose.
        matches!(
            run.content,
            InlineKind::Text(_) | InlineKind::InlineImage { .. }
        ) && self
            .doc
            .resolve_run_props(para, &run.props)
            .is_some_and(|look| look.vanish)
    }

    pub(super) fn inspect_form(&self) -> Form {
        let mut f = Form::new(FormKind::Inspect, "Document Inspector", 460.0);
        f.note("Before you give this document to others, you can remove what they should not see.");
        for ((key, label), count) in FINDINGS.into_iter().zip(self.findings()) {
            let found = match count {
                0 => "none found".to_string(),
                n => format!("{n} found"),
            };
            f.check(key, &format!("{label}: {found}"), 12, Some(false));
            f.enable(key, count > 0);
        }
        f.ok = "Remove Checked";
        f
    }

    pub(super) fn apply_inspect_form(&mut self, f: &Form) -> Result<(), String> {
        let wanted: BTreeSet<Key> = FINDINGS
            .iter()
            .map(|(key, _)| *key)
            .filter(|key| f.is_on(key))
            .collect();
        if wanted.is_empty() {
            return Err("Check what you want to remove".into());
        }
        if self.doc.settings.is_final || self.doc.protection().is_some() {
            return Err("Stop the protection of the document first".into());
        }
        if wanted.contains("changes") {
            self.settle_all_changes(true, false);
        }
        let mut ops = Vec::new();
        if wanted.contains("comments") {
            ops.extend(
                self.doc
                    .comments
                    .keys()
                    .map(|id| DocOp::RemoveComment { id: *id }),
            );
        }
        if wanted.contains("hidden") {
            for p in self.doc.paragraphs.values() {
                let mut end = p.logical_len();
                for run in p.runs.iter().rev() {
                    let start = end - run.logical_len();
                    if self.is_hidden_run(p.id, run) {
                        let para = p.id;
                        ops.push(DocOp::DeleteRange { para, start, end });
                    }
                    end = start;
                }
            }
        }
        if wanted.contains("objects") {
            let hidden = self.doc.floats.values().filter(|f| f.hidden);
            ops.extend(hidden.map(|f| DocOp::RemoveFloat { id: f.id }));
        }
        if wanted.contains("margins") {
            for (section_idx, section) in self.doc.sections.iter().enumerate() {
                let mut props = section.props.clone();
                for is_header in [true, false] {
                    crate::commands::clear_margin_slots(&mut props, is_header);
                }
                ops.push(DocOp::SetSectionProps { section_idx, props });
            }
            ops.extend(
                self.doc
                    .headers
                    .keys()
                    .map(|id| DocOp::RemoveHeader { id: *id }),
            );
            ops.extend(
                self.doc
                    .footers
                    .keys()
                    .map(|id| DocOp::RemoveFooter { id: *id }),
            );
        }
        if wanted.contains("properties") {
            let mut settings = Box::new(self.doc.settings.clone());
            settings.properties = DocProperties::default();
            ops.push(DocOp::SetSettings { settings });
        }
        if !ops.is_empty() {
            self.commit_tx(Transaction::new("Inspect Document", ops).untracked());
        }
        if wanted.contains("custom") {
            // These are only carried along and cannot be brought back by undo.
            self.doc
                .passthrough
                .untouched_parts
                .retain(|name, _| !is_foreign(name));
            self.edited();
        }
        self.say(format!("Removed {} kind(s) of content", wanted.len()));
        Ok(())
    }

    // ------------------------------------------------------------------------------ Versions

    pub(crate) fn data_folder(&self, name: &str) -> Option<PathBuf> {
        Some(self.settings_path.as_ref()?.parent()?.join(name))
    }

    pub(crate) fn versions(&self) -> Vec<Version> {
        match (self.data_folder("versions"), &self.current_file) {
            (Some(root), Some(file)) => versions::list(&root, file),
            _ => Vec::new(),
        }
    }

    /// Called after the document was saved.
    pub(crate) fn keep_version(&mut self, path: &Path) {
        if self.settings.forget_versions {
            return;
        }
        let pause = if self.settings.auto_save {
            VERSION_PAUSE
        } else {
            Duration::ZERO
        };
        if let Some(root) = self.data_folder("versions")
            && let Err(e) = versions::keep(&root, path, pause)
        {
            tracing::warn!("no version kept: {e}");
        }
    }

    pub(super) fn versions_form(&self) -> Form {
        let mut f = Form::new(FormKind::Versions, "Version History", 460.0);
        let names = self.versions().into_iter().map(|v| {
            let size = (v.size as f64 / 1024.0).ceil();
            format!("{}   ({size} KB)", v.time())
        });
        let names: Vec<String> = names.collect();
        let any = !names.is_empty();
        f.list(
            "versions",
            "Saved versions, newest first:",
            12,
            9,
            names,
            any.then_some(0),
        );
        if !any {
            f.note("There are none yet. A copy is kept on this computer each time you save.");
        }
        f.button("open", "Open as Copy", 4);
        f.button("compare", "Compare", 4);
        f.button("forget", "Delete All", 4);
        for key in ["open", "compare", "forget"] {
            f.enable(key, any);
        }
        let on = !self.settings.forget_versions;
        f.check(
            "keep",
            "Keep a version each time a document is saved",
            12,
            Some(on),
        );
        f.ok = "Restore";
        f
    }

    fn chosen_version(&self) -> Option<Version> {
        let n = self.form.as_ref()?.chosen("versions")?;
        self.versions().into_iter().nth(n)
    }

    /// Reads a version, with the password of the open file if it needs one.
    fn read_version(&self, version: &Version) -> Result<kata_model::Document, String> {
        let password = self.file_password.as_deref();
        let opened = open_with_notices(&version.path, password);
        opened
            .map(|o| o.doc)
            .map_err(|e| format!("This version cannot be read: {e}"))
    }

    pub(super) fn press_in_versions(&mut self, key: Key) {
        if key == "forget" {
            let root = self.data_folder("versions");
            let gone = match (root, self.current_file.clone()) {
                (Some(root), Some(file)) => versions::forget(&root, &file),
                _ => Ok(()),
            };
            self.close_form();
            self.say(match gone {
                Ok(()) => "The versions of this document are deleted".to_string(),
                Err(e) => format!("The versions could not be deleted: {e}"),
            });
            return;
        }
        let Some(version) = self.chosen_version() else {
            return;
        };
        let problem = if self.dirty_since_save {
            Some("Save the document first; the version takes its place on the screen".to_string())
        } else {
            match self.read_version(&version) {
                Ok(old) => {
                    let password = self.file_password.clone();
                    if key == "compare" {
                        let options = CompareOptions {
                            date: crate::commands::now(),
                            ..CompareOptions::default()
                        };
                        let author = self.doc.track_author.clone();
                        let result = kata_review::compare_with(&old, &self.doc, &author, &options);
                        self.show_as_new_document(result, "Comparison");
                        self.say(format!("Changes since {}", version.time()));
                    } else {
                        self.show_as_new_document(old, "Older Version");
                        self.say(format!("This is the version of {}", version.time()));
                    }
                    self.file_password = password;
                    None
                }
                Err(e) => Some(e),
            }
        };
        match (problem, &mut self.form) {
            (Some(problem), Some(form)) => form.error = Some(problem),
            _ => self.close_form(),
        }
    }

    pub(super) fn apply_versions_form(&mut self, f: &Form) -> Result<(), String> {
        if f.was_changed("keep") {
            self.settings.forget_versions = !f.is_on("keep");
            self.save_settings();
        }
        let version = f
            .chosen("versions")
            .and_then(|n| self.versions().into_iter().nth(n));
        let Some(version) = version else {
            return Ok(());
        };
        if self.dirty_since_save {
            return Err(
                "Save the document first, so that its text is kept as a version too".into(),
            );
        }
        let old = self.read_version(&version)?;
        let (file, password) = (self.current_file.clone(), self.file_password.clone());
        self.replace_document(old);
        (self.current_file, self.file_password) = (file, password);
        self.dirty_since_save = true;
        self.relayout();
        self.say(format!(
            "Restored the version of {}. Save to keep it.",
            version.time()
        ));
        Ok(())
    }

    /// A choice in this dialog that is no action works at once.
    pub(super) fn versions_changed(&mut self, f: &Form, key: Key) {
        if key == "keep" {
            self.settings.forget_versions = !f.is_on("keep");
            self.save_settings();
        }
    }

    // ------------------------------------------------------------------------------ AutoSave

    pub(crate) fn toggle_auto_save(&mut self) {
        self.settings.auto_save = !self.settings.auto_save;
        self.save_settings();
        self.say(if !self.settings.auto_save {
            "AutoSave is off"
        } else if self.current_file.is_some() {
            "AutoSave is on: changes are saved a few seconds after you make them"
        } else {
            "AutoSave is on. Save this document once to give it a name."
        });
    }

    /// Saves a changed document after a short rest. Called now and then.
    pub(crate) fn auto_save(&mut self) {
        let now = std::time::Instant::now();
        let (edits, since) = self.resting.get_or_insert((self.edits_made, now));
        if *edits != self.edits_made {
            (*edits, *since) = (self.edits_made, now);
            return;
        }
        let rested = since.elapsed() >= REST;
        let busy = self.form.is_some()
            || self.modal_dialog.is_some()
            || self.file_browser.is_some()
            || self.backstage_open;
        if !self.settings.auto_save
            || !self.dirty_since_save
            || !rested
            || busy
            || self.read_only_file
        {
            return;
        }
        let Some(path) = self.current_file.clone() else {
            return;
        };
        // Other formats lose something, so that is for the user to decide.
        if kata_io::can_encrypt(&path) {
            self.save_file_path(&path);
            // One message is enough if it does not work.
            self.resting = Some((self.edits_made, now));
        }
    }

    // ------------------------------------------------------------------------------ Lost work

    pub(super) fn lost_form(&self) -> Form {
        let mut f = Form::new(FormKind::LostWork, "Recover Unsaved Documents", 480.0);
        let names = self.lost_work.iter().map(|w| {
            let time: chrono::DateTime<chrono::Local> = w.changed.into();
            let name = w.original.as_ref().and_then(|p| p.file_name()).map_or_else(
                || "New document".to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            format!("{name}   ({})", time.format("%b %-d, %Y  %H:%M"))
        });
        let names: Vec<String> = names.collect();
        let any = !names.is_empty();
        if any {
            f.note("These documents were open when Kata ended without saving them.");
            f.list("work", "", 12, 6, names, Some(0));
            f.button("delete", "Delete", 3);
            f.ok = "Recover";
        } else {
            f.note(
                "There is no unsaved work. Kata writes down what you type, so that it can be \
                    recovered after a crash or a power failure.",
            );
        }
        f
    }

    pub(super) fn apply_lost_form(&mut self, f: &Form) -> Result<(), String> {
        let Some(work) = f.chosen("work").and_then(|n| self.lost_work.get(n)) else {
            return Ok(());
        };
        if self.dirty_since_save {
            return Err("Save the open document first".into());
        }
        // The part of the program that keeps the work brings it back.
        self.lost_request = Some(LostRequest::Recover(work.folder.clone()));
        Ok(())
    }

    pub(super) fn delete_lost_work(&mut self) {
        let chosen = self.form.as_ref().and_then(|f| f.chosen("work"));
        if let Some(n) = chosen.filter(|n| *n < self.lost_work.len()) {
            let work = self.lost_work.remove(n);
            self.lost_request = Some(LostRequest::Delete(work.folder));
        }
        self.form = Some(self.lost_form());
    }

    // ------------------------------------------------------------------------------ Templates

    /// Files that the user keeps as templates.
    pub(crate) fn own_templates(&self) -> Vec<PathBuf> {
        let Some(folder) = self.data_folder("templates") else {
            return Vec::new();
        };
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        let mut files: Vec<PathBuf> = entries.map(|e| e.path()).collect();
        files.retain(|p| {
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
            matches!(ext, "dotx" | "docx")
        });
        files.sort();
        files
    }

    pub(crate) fn save_as_template(&mut self) {
        let name = self.save_file_name();
        let stem = Path::new(&name).file_stem().and_then(|s| s.to_str());
        let name = format!("{}.dotx", stem.unwrap_or("Template"));
        self.open_builtin_file_browser(FilePanelMode::SaveTemplate, &name);
        if let Some(folder) = self.data_folder("templates")
            && std::fs::create_dir_all(&folder).is_ok()
            && let Some(browser) = &mut self.file_browser
        {
            browser.navigate_to(folder);
        }
    }

    pub(crate) fn write_template(&mut self, path: &Path) -> bool {
        match kata_io::save_document_file(&self.doc, path) {
            Ok(()) => {
                self.say("Saved as a template. It shows under File > New.");
                true
            }
            Err(e) => {
                self.report_problem(format!("Could not save the template: {e}"));
                false
            }
        }
    }

    /// Starts a new document from a file.
    pub(crate) fn new_from_template(&mut self, path: PathBuf) {
        // Asked for by the user, and not by the workspace in a window that is ready for it
        if self.many_windows && !self.is_untouched() {
            let action = PendingConfirmAction::UseTemplate(path);
            self.ask_workspace(crate::workspace::WindowRequest::Start(action));
            return;
        }
        if self.dirty_since_save {
            self.ask_to_save(PendingConfirmAction::UseTemplate(path));
            return;
        }
        match open_with_notices(&path, None) {
            Ok(opened) => {
                self.replace_document(opened.doc);
                (self.current_file, self.suggested_file) = (None, None);
                self.dirty_since_save = false;
                self.scroll_y_px = 0.0;
                self.backstage_open = false;
                self.relayout();
                self.say("Created a new document from the template");
            }
            Err(e) => self.report_problem(format!("Could not open the template: {e}")),
        }
    }

    pub(super) fn template_form(&self) -> Form {
        let mut f = Form::new(FormKind::Template, "Templates", 480.0);
        f.title("Document template");
        f.text("first", "Take the styles from this template:", 9, "");
        f.button("browse", "Attach...", 3);
        f.check(
            "styles",
            "Update the styles of this document",
            12,
            Some(true),
        );
        f.check(
            "page",
            "Take over the page size and margins",
            12,
            Some(false),
        );
        f.title("Your templates");
        let own = self.own_templates();
        let names: Vec<String> = own
            .iter()
            .filter_map(|p| Some(p.file_stem()?.to_string_lossy().into_owned()))
            .collect();
        if names.is_empty() {
            f.note("You have none yet. File > Info > Save as Template keeps this document as one.");
        } else {
            f.list("own", "", 12, 5, names, None);
        }
        f.data = FormData::Files(own);
        f
    }

    pub(super) fn template_changed(f: &mut Form, key: Key) {
        if key == "own"
            && let Some(n) = f.chosen("own")
            && let FormData::Files(files) = &f.data
            && let Some(path) = files.get(n)
        {
            let path = path.to_string_lossy().into_owned();
            f.set_text("first", path);
        }
    }

    pub(super) fn press_in_template(&mut self) {
        self.browse_for = Some("first");
        self.open_builtin_file_browser(FilePanelMode::Compare, "");
    }

    pub(super) fn apply_template(&mut self, f: &Form) -> Result<(), String> {
        let path = f.text_of("first").trim().to_string();
        if path.is_empty() {
            return Err("Choose a template".into());
        }
        let opened = open_with_notices(Path::new(&path), None);
        let other = opened
            .map_err(|e| format!("Could not open {path}: {e}"))?
            .doc;
        if f.is_on("page") {
            let page = crate::settings::PageDefaults::of(&other.sections[0].props);
            let sections = self.doc.sections.iter().enumerate();
            let ops = sections.map(|(section_idx, s)| {
                let mut props = s.props.clone();
                page.apply(&mut props);
                DocOp::SetSectionProps { section_idx, props }
            });
            let ops = ops.collect();
            self.commit_tx(Transaction::new("Page of the Template", ops));
        }
        if f.is_on("styles") {
            self.import_styles(&other);
        }
        Ok(())
    }

    pub(crate) fn reset_default_formats(&mut self) {
        self.settings.font = kata_model::RunProps::default();
        self.settings.paragraph = kata_model::ParagraphProps::default();
        self.settings.page = None;
        self.settings.theme = None;
        self.settings.styles.clear();
        self.save_settings();
        self.say("New documents have the original font, paragraphs, page and styles again");
    }

    // ------------------------------------------------------------------------------ Pictures

    pub(crate) fn ask_for_image_file(&mut self) {
        let name = self.save_file_name();
        let stem = Path::new(&name).file_stem().and_then(|s| s.to_str());
        let name = format!("{}.png", stem.unwrap_or("Document1"));
        self.open_builtin_file_browser(FilePanelMode::ExportImages, &name);
    }

    /// The files that saving there writes: for pictures of several pages, each gets a number.
    pub(crate) fn targets(&self, mode: FilePanelMode, path: &Path) -> Vec<PathBuf> {
        let count = self.print_pages().pages.len();
        if mode != FilePanelMode::ExportImages || count < 2 {
            return vec![path.to_path_buf()];
        }
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let ext = path.extension().unwrap_or_default().to_string_lossy();
        let name = |n| path.with_file_name(format!("{stem}-{n}.{ext}"));
        (1..=count).map(name).collect()
    }

    /// Writes the pages as pictures.
    pub(crate) fn export_images(&mut self, path: &Path) -> bool {
        const DPI: f32 = 200.0;
        let mut renderer = kata_render::CpuPageRenderer::new();
        let pages = &self.print_pages().pages;
        let fonts = self.layout_engine.fonts();
        let mut result = Ok(());
        for (page, target) in pages
            .iter()
            .zip(self.targets(FilePanelMode::ExportImages, path))
        {
            let media = &self.doc.media;
            let image =
                renderer.render_page_with_media_to_rgba(&page.display_list, fonts, media, DPI);
            result = kata_render::save_page_image(&image, &target);
            if result.is_err() {
                break;
            }
        }
        let count = pages.len();
        match result {
            Ok(()) => {
                self.backstage_open = false;
                self.say(format!("Exported {count} page(s) as pictures"));
                true
            }
            Err(e) => {
                self.report_problem(format!("Could not export the pages: {e}"));
                false
            }
        }
    }
}

/// Parts of a file that Kata only carries along for others.
fn is_foreign(name: &str) -> bool {
    name.starts_with("customXml/") || name == "docProps/custom.xml"
}
