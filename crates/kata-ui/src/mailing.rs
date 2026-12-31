//! The Mailings tab: recipients, the fields for them, the preview and the finished letters.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use kata_model::field::{NESTED_END, NESTED_START, quoted};
use kata_model::{Document, FieldCode, MergeKind, MergeSettings, RecipientList};

use crate::commands::WordCommand;
use crate::controller::AppController;
use crate::file_panel::FilePanelMode;
use crate::files::short_name;
use crate::forms::FormKind;

/// Which entry of the list to go to.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Step {
    First,
    Back,
    Next,
    Last,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MailCommand {
    /// `None` makes a normal document of it again.
    Start(Option<MergeKind>),
    UseList,
    EditRecipients,
    Highlight,
    /// Adds a field without any settings.
    Insert(&'static str),
    UpdateLabels,
    Preview,
    Go(Step),
    /// Leaves out the recipient that the preview shows.
    Exclude,
    StopSending,
    /// Opens the pane that leads through a mail merge.
    Steps,
}

/// Recipients as they were read from the file that the document names.
#[derive(Debug, Default)]
pub struct Mail {
    pub list: RecipientList,
    /// Where the list is from, as in the settings of the document
    pub(crate) source: String,
    /// The entry that the preview shows, counted among those that take part
    pub at: usize,
    pub preview: bool,
    /// What was asked for while the letters are made
    pub(crate) answers: BTreeMap<String, String>,
    /// A list that waits for a name of its file, or for a choice of the sheet
    pub(crate) new_list: Option<RecipientList>,
    pub(crate) lists: Vec<kata_io::NamedList>,
    /// Where the pane with the steps is, from 0
    pub step: usize,
    /// Kept only as long as the program runs
    pub(crate) password: String,
    pub(crate) sending: Option<crate::forms::Sending>,
    /// What went wrong with the messages
    pub(crate) report: Vec<String>,
}

/// What a field for mail merge shows before there is a recipient.
pub(crate) fn field_sign(code: &str) -> Option<String> {
    let parsed = FieldCode::parse(code);
    let name = match parsed.name.as_str() {
        "MERGEFIELD" => parsed.target()?,
        "ADDRESSBLOCK" => "AddressBlock",
        "GREETINGLINE" => "GreetingLine",
        "MERGEREC" => "Merge Record #",
        "MERGESEQ" => "Merge Sequence #",
        "NEXT" => "Next Record",
        "NEXTIF" => "Next Record If...",
        "SKIPIF" => "Skip Record If...",
        "FILLIN" => parsed.args.first()?,
        "ASK" | "SET" => return Some(String::new()),
        _ => return None,
    };
    Some(format!("«{name}»"))
}

/// The code of a field within the code of another one.
pub(crate) fn nested_field(name: &str) -> String {
    format!("{NESTED_START}MERGEFIELD {}{NESTED_END}", field_name(name))
}

/// Names with spaces need quotes.
pub(crate) fn field_name(name: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.');
    if !name.is_empty() && name.chars().all(plain) {
        name.to_string()
    } else {
        quoted(name)
    }
}

/// A document without its marks and colours of the screen, for paper.
pub(crate) fn as_printed(doc: &Document) -> Option<Document> {
    if !doc.show_field_codes && !doc.highlight_merge {
        return None;
    }
    let mut doc = doc.clone();
    doc.show_field_codes = false;
    doc.highlight_merge = false;
    Some(doc)
}

impl AppController {
    pub(crate) fn merge_settings(&self) -> MergeSettings {
        self.doc.settings.merge.clone().unwrap_or_default()
    }

    pub(crate) fn edit_merge(&mut self, label: &str, edit: impl FnOnce(&mut MergeSettings)) {
        let mut how = self.merge_settings();
        edit(&mut how);
        self.edit_settings(label, |s| s.merge = Some(how));
        self.show_recipient();
    }

    fn source_path(&self, source: &str) -> PathBuf {
        let path = PathBuf::from(source);
        if path.is_absolute() {
            path
        } else {
            self.document_folder().join(path)
        }
    }

    /// Reads the list of the document unless that was done already. Says why if it fails.
    pub(crate) fn load_recipients(&mut self) -> Result<(), String> {
        let how = self.merge_settings();
        if how.source == self.mail.source && !self.mail.list.columns.is_empty() {
            return Ok(());
        }
        if how.source.is_empty() {
            return Err("There are no recipients yet. Choose Mailings > Select Recipients.".into());
        }
        let path = self.source_path(&how.source);
        let lists = kata_io::read_recipient_lists(&path)
            .map_err(|e| format!("Could not read {}: {e}", short_name(&path)))?;
        let at = lists.iter().position(|l| l.name == how.table).unwrap_or(0);
        let Some(found) = lists.into_iter().nth(at) else {
            return Err(format!("{} has no list in it", short_name(&path)));
        };
        (self.mail.list, self.mail.source) = (found.list, how.source);
        Ok(())
    }

    /// Loads the list or tells the user what is missing.
    pub(crate) fn has_recipients(&mut self) -> bool {
        match self.load_recipients() {
            Ok(()) => true,
            Err(why) => {
                self.report_problem(why);
                false
            }
        }
    }

    /// Entries of the list that take part, in their order.
    pub fn recipients(&self) -> Vec<usize> {
        self.mail.list.chosen(&self.merge_settings())
    }

    /// A file was chosen as the list of recipients.
    pub(crate) fn use_recipient_file(&mut self, path: &Path) {
        match kata_io::read_recipient_lists(path) {
            Ok(mut lists) => {
                self.file_browser = None;
                if lists.len() > 1 {
                    self.mail.lists = lists;
                    self.mail.source = path.to_string_lossy().into_owned();
                    self.open_form(FormKind::PickList);
                } else if let Some(one) = lists.pop() {
                    self.use_recipients(path, one);
                }
            }
            Err(e) => {
                let name = short_name(path);
                self.report_problem(format!("Could not read {name}: {e}"));
            }
        }
    }

    pub(crate) fn use_recipients(&mut self, path: &Path, list: kata_io::NamedList) {
        let source = path.to_string_lossy().into_owned();
        self.mail.source.clone_from(&source);
        self.mail.list = list.list;
        self.mail.at = 0;
        self.edit_merge("Select Recipients", |how| {
            // Choices made for another list do not fit this one.
            if how.source != source || how.table != list.name {
                *how = MergeSettings {
                    kind: how.kind,
                    source,
                    table: list.name,
                    ..MergeSettings::default()
                };
            }
        });
        let count = self.mail.list.rows.len();
        self.say(format!("The list has {count} recipient(s)"));
    }

    /// Computes what the preview shows. Part of each layout.
    pub(crate) fn update_merge_preview(&mut self) {
        let shown = if self.mail.preview {
            let (how, rows) = (self.merge_settings(), self.recipients());
            self.mail.at = self.mail.at.min(rows.len().saturating_sub(1));
            kata_review::preview_merge(&self.doc, &self.mail.list, &how, rows, self.mail.at)
        } else {
            BTreeMap::new()
        };
        if shown != self.doc.merge_preview {
            self.doc.merge_preview = shown;
            self.doc.mark_all_dirty();
        }
    }

    fn show_recipient(&mut self) {
        if self.mail.preview {
            self.relayout();
        }
    }

    /// Shows the entry with this number among those that take part.
    pub(crate) fn go_to_recipient(&mut self, at: usize) {
        if !self.has_recipients() {
            return;
        }
        let rows = self.recipients();
        if rows.is_empty() {
            self.say("Nobody on the list takes part; see Edit Recipient List");
            return;
        }
        self.mail.at = at.min(rows.len() - 1);
        self.mail.preview = true;
        self.relayout();
        self.say(format!("Record {} of {}", self.mail.at + 1, rows.len()));
    }

    pub(crate) fn run_mail_command(&mut self, command: MailCommand) {
        match command {
            MailCommand::Start(None) => {
                self.mail.preview = false;
                self.edit_settings("Normal Document", |s| s.merge = None);
                self.relayout();
                self.say("This is a normal document again");
            }
            MailCommand::Start(Some(MergeKind::Labels)) => self.open_form(FormKind::LabelOptions),
            MailCommand::Start(Some(MergeKind::Envelopes)) => {
                self.open_form(FormKind::EnvelopeOptions);
            }
            MailCommand::Start(Some(kind)) => {
                self.edit_merge("Start Mail Merge", |how| how.kind = kind);
                if kind == MergeKind::Email {
                    // Messages have no pages.
                    self.set_view(crate::controller::ViewMode::WebLayout);
                }
                self.say(match kind {
                    MergeKind::Email => "Each recipient gets a message of their own",
                    MergeKind::Directory => "Each recipient gets an entry in one document",
                    _ => "Each recipient gets a letter of their own",
                });
            }
            MailCommand::UseList => {
                self.open_builtin_file_browser(FilePanelMode::LoadMailData, "");
            }
            MailCommand::EditRecipients => {
                if self.has_recipients() {
                    self.open_form(FormKind::Recipients);
                }
            }
            MailCommand::Highlight => {
                self.doc.highlight_merge = !self.doc.highlight_merge;
                self.doc.mark_all_dirty();
                self.relayout();
            }
            MailCommand::Insert(code) => self.insert_fresh_field("Insert Rule", code, vec![], None),
            MailCommand::UpdateLabels => self.update_labels(),
            MailCommand::Preview if self.mail.preview => {
                self.mail.preview = false;
                self.relayout();
            }
            MailCommand::Preview => self.go_to_recipient(self.mail.at),
            MailCommand::Exclude => self.exclude_recipient(),
            MailCommand::StopSending => self.stop_sending(),
            MailCommand::Steps => {
                self.toggle_side_pane(crate::side_panes::SidePane::MergeSteps);
            }
            MailCommand::Go(step) => {
                let last = self.recipients().len().saturating_sub(1);
                self.go_to_recipient(match step {
                    Step::First => 0,
                    Step::Back => self.mail.at.saturating_sub(1),
                    Step::Next => self.mail.at + 1,
                    Step::Last => last.max(self.mail.at),
                });
            }
        }
    }

    pub(crate) fn insert_merge_field(&mut self, name: &str) {
        let name = name.trim();
        if !name.is_empty() {
            let code = format!("MERGEFIELD {}", field_name(name));
            self.insert_fresh_field("Insert Merge Field", &code, Vec::new(), None);
        }
    }

    /// Makes the letters for some of the entries, counted among those that take part.
    pub(crate) fn merged(
        &mut self,
        which: std::ops::Range<usize>,
    ) -> Result<kata_review::Merged, String> {
        self.load_recipients()?;
        let (how, rows) = (self.merge_settings(), self.recipients());
        let rows = rows.get(which).unwrap_or_default().to_vec();
        if rows.is_empty() {
            return Err("Nobody on the list takes part".into());
        }
        let answers = std::mem::take(&mut self.mail.answers);
        let list = &self.mail.list;
        kata_review::merge_document(&self.doc, list, &how, rows, &answers)
            .ok_or_else(|| "All records are skipped by a rule".into())
    }

    /// Shows a document that was made from the open one, in a window of its own if there can be
    /// one. Otherwise it takes the place of the open document, which has to be saved for that.
    pub(crate) fn show_beside(&mut self, doc: Document, name: &str) -> Result<(), String> {
        if self.may_start_programs {
            return self.hand_over(&doc, name);
        }
        if self.dirty_since_save {
            return Err("Save the open document first; the new one takes its place".into());
        }
        self.show_as_new_document(doc, name);
        Ok(())
    }

    /// Opens a document without a file in another window.
    fn hand_over(&mut self, doc: &Document, name: &str) -> Result<(), String> {
        let failed = |e: &dyn std::fmt::Display| format!("Could not open another window: {e}");
        let folder = self
            .data_folder("handover")
            .ok_or_else(|| failed(&"there is no folder for it"))?;
        crate::versions::private_folder(&folder).map_err(|e| failed(&e))?;
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let folder = folder.join(format!("{}-{nonce}", std::process::id()));
        crate::versions::private_folder(&folder).map_err(|e| failed(&e))?;
        let path = folder.join(format!("{name}.docx"));
        kata_io::save_document_file(doc, &path).map_err(|e| failed(&e))?;
        let program = std::env::current_exe().map_err(|e| failed(&e))?;
        let started = std::process::Command::new(program)
            .arg("--untitled")
            .arg(&path)
            .stdin(std::process::Stdio::null())
            .spawn();
        match started {
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
                Ok(())
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&folder);
                Err(failed(&e))
            }
        }
    }

    /// Opens what another window handed over: a document that has no file yet.
    pub fn open_untitled(&mut self, path: &Path) -> bool {
        let Ok(doc) = kata_io::open_document_file(path) else {
            self.report_problem("Could not read the new document".into());
            return false;
        };
        let name = path.file_stem().map(|n| n.to_string_lossy().into_owned());
        self.show_as_new_document(doc, name.as_deref().unwrap_or("Document1"));
        // Only what was made for this is taken away.
        if let Some(folder) = path.parent()
            && folder.parent().and_then(Path::file_name) == Some("handover".as_ref())
        {
            let _ = std::fs::remove_file(path);
            let _ = std::fs::remove_dir(folder);
        }
        true
    }

    /// The menu entry for a field of the list.
    pub(crate) fn merge_columns(&self) -> Vec<String> {
        self.mail.list.columns.clone()
    }
}

pub(crate) const fn mail(command: MailCommand) -> WordCommand {
    WordCommand::Mail(command)
}
