//! Opening and saving files, and the questions that come with it.

use std::path::{Path, PathBuf};

use kata_io::{
    IoError, export_pdf_file, open_with_notices, save_document_file, save_with_password,
};

use kata_model::Document;

use crate::controller::{AppController, PendingConfirmAction};
use crate::file_panel::{FileBrowserState, FilePanelMode, ReplaceQuestion, reason, user_folder};
use crate::overlays::ModalDialogKind;
use crate::workspace::WindowRequest;

/// A file that waits for its password.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockedFile {
    pub path: PathBuf,
    /// A password was tried and did not open it.
    pub refused: bool,
}

pub(crate) fn short_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

pub(crate) fn extension(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?;
    Some(ext.to_ascii_lowercase())
}

impl AppController {
    /// Says in the status bar that something worked.
    fn report(&mut self, message: String) {
        self.status_message = Some(message);
    }

    /// Says why something did not work, in the file dialog if it is open and else in a message of
    /// its own.
    pub(crate) fn report_problem(&mut self, message: String) {
        if let Some(browser) = &mut self.file_browser {
            browser.error_msg = Some(message.clone());
        } else {
            self.backstage_open = false;
            self.problem.clone_from(&message);
            self.modal_dialog = Some(ModalDialogKind::Problem);
        }
        self.status_message = Some(message);
    }

    /// The file being edited, or the one a converted document would be saved as.
    pub fn document_path(&self) -> Option<&Path> {
        self.current_file
            .as_deref()
            .or(self.suggested_file.as_deref())
    }

    pub(crate) fn document_folder(&self) -> PathBuf {
        self.document_path()
            .and_then(Path::parent)
            .filter(|dir| dir.is_dir())
            .map(Path::to_path_buf)
            .or_else(|| self.last_folder.clone().filter(|dir| dir.is_dir()))
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."))
    }

    pub(crate) fn save_file_name(&self) -> String {
        self.document_path()
            .and_then(Path::file_name)
            .and_then(|s| s.to_str())
            .unwrap_or("Document1.docx")
            .to_string()
    }

    pub(crate) fn pdf_file_name(&self) -> String {
        let name = self.save_file_name();
        let stem = Path::new(&name).file_stem().and_then(|s| s.to_str());
        format!("{}.pdf", stem.unwrap_or("Document1"))
    }

    /// Files are looked for in the user's documents until another folder is used.
    pub fn use_document_folder(&mut self) {
        let own = self.settings.look.folder.as_ref();
        if own.is_some_and(|f| f.is_dir()) {
            return;
        }
        self.last_folder = user_folder("Documents").or_else(crate::file_panel::home_folder);
    }

    pub fn open_builtin_file_browser(&mut self, mode: FilePanelMode, initial_name: &str) {
        // Pictures and data are often somewhere else than the document.
        let last = self.last_folder.clone().filter(|dir| dir.is_dir());
        let folder = match mode {
            mode if mode.saves() => self.document_folder(),
            _ => last.unwrap_or_else(|| self.document_folder()),
        };
        self.backstage_open = false;
        self.active_popover = None;
        self.context_menu = None;
        self.file_browser = Some(FileBrowserState::open_for(mode, folder, initial_name));
    }

    /// Saves without asking, or asks for a name if the document does not have one yet.
    pub(crate) fn save(&mut self) {
        self.backstage_open = false;
        if let Some(path) = self.current_file.clone().filter(|_| !self.read_only_file) {
            self.save_file_path(&path);
        } else {
            self.save_as();
        }
    }

    pub(crate) fn save_as(&mut self) {
        self.print = None;
        let name = self.save_file_name();
        self.open_builtin_file_browser(FilePanelMode::SaveDocument, &name);
    }

    /// Whether saving there would overwrite a file other than the one being edited.
    pub(crate) fn would_replace(&self, path: &Path) -> bool {
        path.exists() && self.current_file.as_deref() != Some(path)
    }

    /// Saves the document in the format the name asks for.
    pub(crate) fn write_file(&mut self, path: &Path) -> bool {
        if extension(path).as_deref() == Some("pdf") {
            self.export_pdf_path(path)
        } else {
            self.save_file_path(path)
        }
    }

    /// Opens a file, after asking what to do with unsaved changes.
    pub fn request_open(&mut self, path: PathBuf) {
        let start = WindowRequest::Start(PendingConfirmAction::Open(path.clone()));
        if self.ask_workspace(start) {
            return;
        }
        if self.dirty_since_save {
            self.file_browser = None;
            self.ask_to_save(PendingConfirmAction::Open(path));
        } else {
            self.open_file_path(&path);
        }
    }

    pub(crate) fn ask_to_save(&mut self, then: PendingConfirmAction) {
        self.backstage_open = false;
        self.pending_confirm = Some(then);
        self.modal_dialog = Some(ModalDialogKind::SaveChanges);
    }

    pub fn open_file_path(&mut self, path: &Path) -> bool {
        self.open_file(path, None)
    }

    /// Tries the password that was typed for a protected file.
    pub(crate) fn unlock_file(&mut self) {
        let password = std::mem::take(&mut self.dialog_text_input);
        self.modal_dialog = None;
        if let Some(file) = self.locked_file.take() {
            self.open_file(&file.path, Some(&password));
        }
    }

    fn open_file(&mut self, path: &Path, password: Option<&str>) -> bool {
        let opened = match open_with_notices(path, password) {
            Ok(opened) => opened,
            Err(IoError::PasswordNeeded) => {
                self.locked_file = Some(LockedFile {
                    path: path.to_path_buf(),
                    refused: password.is_some(),
                });
                self.dialog_text_input.clear();
                self.file_browser = None;
                self.backstage_open = false;
                self.modal_dialog = Some(ModalDialogKind::FilePassword);
                return false;
            }
            Err(e) => {
                self.report_problem(format!("Could not open {}: {e}", short_name(path)));
                return false;
            }
        };
        self.file_browser = None;
        self.last_folder = path.parent().map(Path::to_path_buf);
        self.replace_document(opened.doc);
        // A file that was opened with a password is saved with it too.
        let has_password = password.is_some() && extension(path).as_deref() != Some("pdf");
        self.file_password = password.filter(|_| has_password).map(str::to_owned);
        self.read_only_file = self.doc.settings.read_only_recommended;
        let mut message = format!("Opened {}", short_name(path));
        if opened.converted {
            self.current_file = None;
            self.suggested_file = Some(with_format(path, "docx"));
            message.push_str(" as a new document");
        } else {
            self.current_file = Some(path.to_path_buf());
            self.suggested_file = None;
        }
        for notice in &opened.notices {
            message.push_str(". Note: ");
            message.push_str(notice);
        }
        self.dirty_since_save = false;
        self.pending_run_props = None;
        self.scroll_y_px = 0.0;
        self.backstage_open = false;
        self.report(message);
        self.relayout();
        self.maybe_auto_download_missing_scripts();
        true
    }

    pub fn save_file_path(&mut self, path: &Path) -> bool {
        let password = self.file_password.clone();
        let saved = match &password {
            Some(password) if kata_io::can_encrypt(path) => {
                save_with_password(&self.doc, path, password)
            }
            // This would leave the text readable for everybody.
            Some(_) => Err(IoError::Format(
                "the document has a password, which only works for .docx files".into(),
            )),
            None => save_document_file(&self.doc, path),
        };
        if let Err(e) = saved {
            self.report_problem(format!("Could not save {}: {e}", short_name(path)));
            return false;
        }
        self.current_file = Some(path.to_path_buf());
        self.suggested_file = None;
        self.dirty_since_save = false;
        self.backstage_open = false;
        self.report(format!("Saved {}", short_name(path)));
        self.keep_version(path);
        true
    }

    pub fn export_pdf_path(&mut self, path: &Path) -> bool {
        // Results of fields and not their codes, whatever the screen shows.
        let plain = crate::mailing::as_printed(&self.doc);
        let plain = plain.and_then(|doc| Some((self.quiet_layout()(&doc)?, doc)));
        let plain = plain.map(|(layout, doc)| (doc, layout));
        let (doc, layout) = plain
            .as_ref()
            .map_or((&self.doc, self.print_pages()), |(d, l)| (d, l));
        let fonts = self.layout_engine.fonts();
        if let Err(e) = export_pdf_file(doc, layout, fonts, path) {
            self.report_problem(format!("Could not export {}: {e}", short_name(path)));
            return false;
        }
        self.backstage_open = false;
        self.report(format!("Exported PDF: {}", short_name(path)));
        true
    }

    /// Reads a document that is used next to the open one.
    fn read_other_document(&mut self, path: &Path) -> Option<Document> {
        match open_with_notices(path, None) {
            Ok(opened) => {
                self.file_browser = None;
                Some(opened.doc)
            }
            Err(e) => {
                if let Some(browser) = &mut self.file_browser {
                    browser.error_msg = Some(format!("Could not open {}: {e}", short_name(path)));
                }
                None
            }
        }
    }

    /// The Open or Save button of the file dialog.
    pub(crate) fn confirm_file_browser(&mut self) {
        let Some(browser) = &mut self.file_browser else {
            return;
        };
        let mode = browser.mode;
        let Some(path) = browser.target() else {
            browser.error_msg = Some(
                if mode.saves() {
                    "Please enter a file name."
                } else {
                    "Please select a file."
                }
                .into(),
            );
            return;
        };
        if path.is_dir() {
            browser.navigate_to(path);
            return;
        }
        if !mode.saves() {
            if path.is_file() {
                self.last_folder = path.parent().map(Path::to_path_buf);
                self.use_chosen_file(mode, path);
            } else {
                browser.refresh_entries();
                browser.error_msg = Some(format!("Could not find {}.", short_name(&path)));
            }
            return;
        }
        if !path.parent().is_some_and(Path::is_dir) {
            browser.error_msg = Some("There is no such folder.".into());
            return;
        }
        // For pages as pictures the answer counts for all of them.
        let targets = self.targets(mode, &path);
        if targets.iter().any(|p| self.would_replace(p)) {
            if let Some(browser) = &mut self.file_browser {
                browser.question = Some(ReplaceQuestion { path, yes: false });
            }
            return;
        }
        self.write_chosen_file(&path);
    }

    /// The answer to whether an existing file may be replaced.
    pub(crate) fn answer_replace(&mut self, yes: bool) {
        let browser = self.file_browser.as_mut();
        let question = browser.and_then(|browser| browser.question.take());
        if let Some(question) = question.filter(|_| yes) {
            self.write_chosen_file(&question.path);
        }
    }

    fn write_chosen_file(&mut self, path: &Path) {
        let written = match self.file_browser.as_ref().map(|b| b.mode) {
            Some(FilePanelMode::SaveTemplate) => self.write_template(path),
            Some(FilePanelMode::SaveMailData) => self.write_new_list(path),
            Some(FilePanelMode::ExportImages) => self.export_images(path),
            Some(FilePanelMode::SaveObject) => self.save_embedded(path),
            Some(FilePanelMode::SaveTheme) => self.write_theme_file(path),
            _ => self.write_file(path),
        };
        if !written {
            return;
        }
        self.file_browser = None;
        self.last_folder = path.parent().map(Path::to_path_buf);
        // A PDF is a copy, it does not keep the changes.
        if self.dirty_since_save {
            self.pending_confirm = None;
        } else if let Some(pending) = self.pending_confirm.take() {
            self.execute_pending_confirm(pending);
        }
    }

    fn use_chosen_file(&mut self, mode: FilePanelMode, path: PathBuf) {
        match mode {
            FilePanelMode::OpenDocument => self.request_open(path),
            FilePanelMode::InsertPicture => match std::fs::read(&path) {
                Ok(bytes) => {
                    self.file_browser = None;
                    let name = path.file_name().and_then(|s| s.to_str());
                    self.insert_picture_bytes(bytes, name.unwrap_or("Picture"));
                }
                Err(e) => self.refuse_file(&path, &e),
            },
            FilePanelMode::ChangePicture => match std::fs::read(&path) {
                Ok(bytes) => {
                    self.file_browser = None;
                    self.change_selected_picture(bytes, &short_name(&path));
                }
                Err(e) => self.refuse_file(&path, &e),
            },
            FilePanelMode::ControlPicture => match std::fs::read(&path) {
                Ok(bytes) => {
                    self.file_browser = None;
                    self.fill_with_picture_file(bytes, &short_name(&path));
                }
                Err(e) => self.refuse_file(&path, &e),
            },
            FilePanelMode::ShapeFill => match std::fs::read(&path) {
                Ok(bytes) => {
                    self.file_browser = None;
                    self.fill_with_picture(bytes, &short_name(&path));
                }
                Err(e) => self.refuse_file(&path, &e),
            },
            FilePanelMode::DiagramPicture => match std::fs::read(&path) {
                Ok(bytes) => {
                    self.file_browser = None;
                    self.use_entry_picture(bytes, &short_name(&path));
                }
                Err(e) => self.refuse_file(&path, &e),
            },
            FilePanelMode::WatermarkPicture => match std::fs::read(&path) {
                Ok(bytes) => {
                    self.file_browser = None;
                    self.use_watermark_picture(bytes, &short_name(&path));
                }
                Err(e) => self.refuse_file(&path, &e),
            },
            FilePanelMode::InsertObject => self.embed_path(&path),
            FilePanelMode::InsertText => {
                if let Some(other) = self.read_other_document(&path) {
                    self.insert_document_text(&other);
                }
            }
            FilePanelMode::ImportStyles => {
                if let Some(other) = self.read_other_document(&path) {
                    self.import_styles(&other);
                }
            }
            FilePanelMode::Compare => {
                self.file_browser = None;
                self.use_browsed_file(&path);
            }
            FilePanelMode::LoadMailData => self.use_recipient_file(&path),
            FilePanelMode::LoadTheme => self.use_theme_file(&path),
            FilePanelMode::Certificate => {
                self.file_browser = None;
                self.use_certificate(path);
            }
            FilePanelMode::SaveDocument
            | FilePanelMode::SaveTheme
            | FilePanelMode::ExportPdf
            | FilePanelMode::SaveTemplate
            | FilePanelMode::SaveMailData
            | FilePanelMode::SaveObject
            | FilePanelMode::ExportImages => {}
        }
    }

    fn refuse_file(&mut self, path: &Path, error: &std::io::Error) {
        self.refuse_file_because(&format!("read {}", short_name(path)), &reason(error));
    }

    pub(crate) fn refuse_file_because(&mut self, what: &str, why: &str) {
        if let Some(browser) = &mut self.file_browser {
            browser.error_msg = Some(format!("Could not {what}: {why}"));
        }
    }
}

/// Whether a name ends with the extension of a document format, unlike `Report v1.2`.
pub(crate) fn has_format(path: &Path) -> bool {
    const FORMATS: [&str; 13] = [
        "docx", "doc", "dotx", "odt", "rtf", "md", "markdown", "html", "htm", "txt", "text", "tex",
        "pdf",
    ];
    extension(path).is_some_and(|ext| FORMATS.contains(&ext.as_str()))
}

/// Gives a file name the extension of a format.
pub(crate) fn with_format(path: &Path, ext: &str) -> PathBuf {
    if has_format(path) {
        return path.with_extension(ext);
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(ext);
    path.with_file_name(name)
}
