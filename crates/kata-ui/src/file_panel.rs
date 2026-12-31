//! The dialog to choose a file: places on the left, folders and files on the right, and the file
//! type in a drop-down list. Only saving has a text field, for the name.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::controller::{Modifiers, UiKey};
use crate::files::{extension, with_format};
use crate::paint::{Choice, Paint};
use crate::text_field::{FieldId, TextField};
use crate::theme::IconKind;
use crate::widgets::{UiRect, WidgetAction};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FilePanelMode {
    OpenDocument,
    SaveDocument,
    ExportPdf,
    InsertPicture,
    LoadMailData,
    /// A list of recipients that was typed in.
    SaveMailData,
    /// Text from another document.
    InsertText,
    Compare,
    ChangePicture,
    /// The picture of a content control.
    ControlPicture,
    /// A picture to fill a shape with.
    ShapeFill,
    /// A picture for an entry of a `SmartArt` graphic.
    DiagramPicture,
    /// The picture of the watermark dialog.
    WatermarkPicture,
    /// A document whose styles are taken over.
    ImportStyles,
    /// A file that becomes part of the document.
    InsertObject,
    /// An embedded file as one of its own.
    SaveObject,
    SaveTemplate,
    /// Colours and fonts for the document.
    LoadTheme,
    /// To sign with
    Certificate,
    SaveTheme,
    /// The pages as pictures.
    ExportImages,
}

/// Extension (`all` for every type in the list) and description.
type FileType = (&'static str, &'static str);

/// Files of every kind, whatever their name ends with.
const ANY: &str = "any";
const ANYTHING: &[FileType] = &[(ANY, "All Files (*.*)")];
const OBJECTS: &[FileType] = &[
    (ANY, "All Files (*.*)"),
    ("xlsx", "Excel Workbook (*.xlsx)"),
    ("docx", "Word Document (*.docx)"),
    ("pptx", "PowerPoint Presentation (*.pptx)"),
    ("pdf", "PDF (*.pdf)"),
];
const DOCUMENTS: &[FileType] = &[
    ("all", "All Documents"),
    ("docx", "Word Document (*.docx)"),
    ("doc", "Word 97-2003 Document (*.doc)"),
    ("dotx", "Word Template (*.dotx)"),
    ("pdf", "PDF (*.pdf)"),
    ("odt", "OpenDocument Text (*.odt)"),
    ("rtf", "Rich Text Format (*.rtf)"),
    ("txt", "Plain Text (*.txt)"),
    ("html", "Web Page (*.html, *.htm)"),
    ("md", "Markdown (*.md)"),
];
const SAVE_TYPES: &[FileType] = &[
    ("docx", "Word Document (*.docx)"),
    ("dotx", "Word Template (*.dotx)"),
    ("odt", "OpenDocument Text (*.odt)"),
    ("rtf", "Rich Text Format (*.rtf)"),
    ("txt", "Plain Text (*.txt)"),
    ("html", "Web Page (*.html)"),
    ("md", "Markdown (*.md)"),
    ("tex", "LaTeX (*.tex)"),
];
const PICTURES: &[FileType] = &[
    ("all", "All Pictures"),
    ("png", "PNG (*.png)"),
    ("jpg", "JPEG (*.jpg, *.jpeg)"),
    ("gif", "GIF (*.gif)"),
    ("bmp", "Bitmap (*.bmp)"),
    ("webp", "WebP (*.webp)"),
];
const DATA: &[FileType] = &[
    ("all", "All Data Files"),
    ("csv", "Comma-Separated Values (*.csv)"),
    ("xlsx", "Excel Workbook (*.xlsx)"),
    ("docx", "Word Document with a Table (*.docx)"),
    ("vcf", "Address Book (*.vcf)"),
    ("json", "JSON (*.json)"),
    ("tsv", "Text with Tabs (*.tsv)"),
];
const LISTS: &[FileType] = &[("csv", "Comma-Separated Values (*.csv)")];
const TEMPLATES: &[FileType] = &[("dotx", "Word Template (*.dotx)")];
const PAGE_IMAGES: &[FileType] = &[("png", "PNG (*.png)"), ("jpg", "JPEG (*.jpg)")];
const THEMES: &[FileType] = &[
    ("all", "Themes and Documents"),
    ("thmx", "Office Theme (*.thmx)"),
    ("docx", "Word Document (*.docx)"),
    ("dotx", "Word Template (*.dotx)"),
    ("pptx", "PowerPoint Presentation (*.pptx)"),
];
const THEME_FILES: &[FileType] = &[("thmx", "Office Theme (*.thmx)")];
const CERTIFICATES: &[FileType] = &[
    ("all", "Certificates with a Key"),
    ("pfx", "Personal Information Exchange (*.pfx)"),
    ("p12", "PKCS #12 (*.p12)"),
    ("pem", "PEM (*.pem)"),
];
const PDF: &[FileType] = &[("pdf", "PDF (*.pdf)")];

impl FilePanelMode {
    /// Whether a new file is written, so that a name is needed.
    pub fn saves(self) -> bool {
        matches!(
            self,
            Self::SaveDocument
                | Self::ExportPdf
                | Self::SaveTemplate
                | Self::SaveTheme
                | Self::ExportImages
                | Self::SaveMailData
                | Self::SaveObject
        )
    }

    fn title(self) -> &'static str {
        match self {
            Self::OpenDocument => "Open",
            Self::SaveDocument => "Save As",
            Self::ExportPdf => "Export to PDF",
            Self::SaveTemplate => "Save as Template",
            Self::Certificate => "Open Certificate File",
            Self::LoadTheme => "Choose Theme or Themed Document",
            Self::SaveTheme => "Save Current Theme",
            Self::ExportImages => "Export Pages as Pictures",
            Self::InsertPicture | Self::ControlPicture | Self::DiagramPicture => "Insert Picture",
            Self::InsertText => "Insert Text from File",
            Self::InsertObject => "Insert Object",
            Self::SaveObject => "Save Object As",
            Self::Compare => "Select a Document",
            Self::ChangePicture => "Change Picture",
            Self::ShapeFill => "Fill with Picture",
            Self::WatermarkPicture => "Select Picture",
            Self::ImportStyles => "Import Styles from a Document",
            Self::LoadMailData => "Select Recipients",
            Self::SaveMailData => "Save Address List",
        }
    }

    fn confirm_label(self) -> &'static str {
        match self {
            Self::OpenDocument
            | Self::LoadMailData
            | Self::ImportStyles
            | Self::Certificate
            | Self::LoadTheme => "Open",
            Self::SaveTheme
            | Self::SaveDocument
            | Self::SaveTemplate
            | Self::SaveMailData
            | Self::SaveObject => "Save",
            Self::ExportPdf | Self::ExportImages => "Export",
            Self::InsertPicture
            | Self::InsertText
            | Self::InsertObject
            | Self::ChangePicture
            | Self::ControlPicture
            | Self::ShapeFill
            | Self::DiagramPicture
            | Self::WatermarkPicture => "Insert",
            Self::Compare => "Select",
        }
    }

    pub fn types(self) -> &'static [FileType] {
        match self {
            Self::OpenDocument | Self::InsertText | Self::Compare | Self::ImportStyles => DOCUMENTS,
            Self::SaveDocument => SAVE_TYPES,
            Self::ExportPdf => PDF,
            Self::SaveTemplate => TEMPLATES,
            Self::LoadTheme => THEMES,
            Self::Certificate => CERTIFICATES,
            Self::SaveTheme => THEME_FILES,
            Self::ExportImages => PAGE_IMAGES,
            Self::InsertPicture
            | Self::ChangePicture
            | Self::ControlPicture
            | Self::ShapeFill
            | Self::DiagramPicture
            | Self::WatermarkPicture => PICTURES,
            Self::InsertObject => OBJECTS,
            Self::SaveObject => ANYTHING,
            Self::LoadMailData => DATA,
            Self::SaveMailData => LISTS,
        }
    }
}

/// Extensions that mean the same type have one name.
fn main_extension(ext: &str) -> &str {
    match ext {
        "htm" => "html",
        "markdown" => "md",
        "text" => "txt",
        "jpeg" => "jpg",
        "latex" => "tex",
        ext => ext,
    }
}

fn kind_name(ext: &str) -> String {
    let main = main_extension(ext);
    let known = [DOCUMENTS, SAVE_TYPES, PICTURES, DATA, THEMES, CERTIFICATES].concat();
    match known.iter().find(|(e, _)| *e == main && *e != "all") {
        Some((_, name)) => name.split(" (").next().unwrap_or(name).to_string(),
        None => format!("{} File", ext.to_uppercase()),
    }
}

#[derive(Clone, Debug)]
pub struct DirEntryItem {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub ext: String,
    pub modified: Option<SystemTime>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SortBy {
    Name,
    Modified,
    Kind,
    Size,
}

/// What the keyboard works on.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BrowserFocus {
    Name,
    Types,
    List,
}

/// The question before an existing file is replaced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplaceQuestion {
    pub path: PathBuf,
    /// Which answer Enter gives. Starts with "no".
    pub yes: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub label: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct FileBrowserState {
    pub mode: FilePanelMode,
    pub current_dir: PathBuf,
    /// The name to save under, or the file to open.
    pub name: TextField,
    /// The chosen file type, see [`FilePanelMode::types`].
    pub selected_ext: String,
    pub entries: Vec<DirEntryItem>,
    pub scroll_offset: usize,
    pub selected_entry: Option<usize>,
    pub error_msg: Option<String>,
    pub question: Option<ReplaceQuestion>,
    pub types_open: bool,
    pub focus: BrowserFocus,
    pub sort: SortBy,
    pub descending: bool,
    /// The name of a folder that is being made.
    pub new_folder: Option<TextField>,
    pub places: Vec<Place>,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    /// The entry of the last click. A second click on it opens it.
    clicked: Option<usize>,
    /// Letters typed to find a file, and when the last one was typed.
    typed: (String, u64),
}

/// What a key in the dialog asks for.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BrowserRequest {
    Cancel,
    Confirm,
    Replace(bool),
}

impl FileBrowserState {
    pub fn open_for(mode: FilePanelMode, initial_dir: PathBuf, initial_name: &str) -> Self {
        let dir = if initial_dir.is_dir() {
            initial_dir
        } else {
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
        };
        let types = mode.types();
        let wanted = extension(Path::new(initial_name)).unwrap_or_default();
        let wanted = main_extension(&wanted);
        let selected_ext = types
            .iter()
            .find(|(e, _)| *e == wanted)
            .unwrap_or(&types[0]);
        let mut state = Self {
            mode,
            current_dir: dir,
            name: TextField::default(),
            selected_ext: selected_ext.0.to_string(),
            entries: Vec::new(),
            scroll_offset: 0,
            selected_entry: None,
            error_msg: None,
            question: None,
            types_open: false,
            focus: BrowserFocus::List,
            sort: SortBy::Name,
            descending: false,
            new_folder: None,
            places: places(),
            back: Vec::new(),
            forward: Vec::new(),
            clicked: None,
            typed: (String::new(), 0),
        };
        if mode.saves() {
            let name = if initial_name.is_empty() {
                "Document1"
            } else {
                initial_name
            };
            state.set_file_name(&state.name_with_type(name));
            state.focus = BrowserFocus::Name;
        }
        state.refresh_entries();
        state
    }

    pub fn file_name(&self) -> &str {
        self.name.text()
    }

    /// Fills in a name and selects the part before the extension.
    pub fn set_file_name(&mut self, name: &str) {
        self.name = TextField::new(name);
        self.name.select_stem();
    }

    /// Adds the chosen type to a name, unless it already ends with one that can be written.
    fn name_with_type(&self, name: &str) -> String {
        let path = Path::new(name);
        let writable = |ext: String| {
            let ext = main_extension(&ext);
            self.mode.types().iter().any(|(e, _)| *e == ext)
        };
        if self.selected_ext == ANY || extension(path).is_some_and(writable) {
            return name.to_string();
        }
        with_format(path, &self.selected_ext).display().to_string()
    }

    pub fn set_format(&mut self, ext: &str) {
        self.selected_ext = ext.to_ascii_lowercase();
        self.types_open = false;
        self.error_msg = None;
        if self.mode.saves() && ext != ANY {
            let name = match self.name.text().trim() {
                "" => "Document1",
                name => name,
            };
            let name = with_format(Path::new(name), ext).display().to_string();
            self.set_file_name(&name);
        }
        self.show_from_start();
    }

    /// An empty name when a file is opened.
    fn forget_name(&mut self) {
        if !self.mode.saves() {
            self.name = TextField::default();
        }
    }

    fn show_from_start(&mut self) {
        self.forget_name();
        self.scroll_offset = 0;
        self.selected_entry = None;
        self.clicked = None;
        self.refresh_entries();
    }

    fn go(&mut self, dir: PathBuf) -> bool {
        // Folders that cannot be read stay closed, with the reason.
        if let Err(e) = std::fs::read_dir(&dir) {
            self.error_msg = Some(format!("Could not open {}: {}", dir.display(), reason(&e)));
            return false;
        }
        self.current_dir = dir;
        self.new_folder = None;
        self.error_msg = None;
        self.typed.0.clear();
        self.show_from_start();
        true
    }

    pub fn navigate_to(&mut self, dir: PathBuf) {
        let from = self.current_dir.clone();
        if dir != from && self.go(dir) {
            self.back.push(from);
            self.forward.clear();
        }
    }

    pub fn navigate_up(&mut self) {
        if let Some(parent) = self.current_dir.parent() {
            let from = self.current_dir.clone();
            self.navigate_to(parent.to_path_buf());
            self.selected_entry = self.entries.iter().position(|e| e.path == from);
        }
    }

    pub fn navigate_back(&mut self) {
        if let Some(dir) = self.back.pop() {
            let from = self.current_dir.clone();
            if self.go(dir) {
                self.forward.push(from);
            }
        }
    }

    pub fn navigate_forward(&mut self) {
        if let Some(dir) = self.forward.pop() {
            let from = self.current_dir.clone();
            if self.go(dir) {
                self.back.push(from);
            }
        }
    }

    pub fn refresh_entries(&mut self) {
        let shown = |ext: &str| {
            let ext = main_extension(ext);
            let types = self.mode.types();
            self.selected_ext == ANY
                || ext == self.selected_ext
                || self.selected_ext == "all" && types.iter().any(|(e, _)| *e == ext)
        };
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(&self.current_dir)
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            // Links count as what they lead to.
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            let ext = extension(&path).unwrap_or_default();
            if meta.is_dir() || shown(&ext) {
                entries.push(DirEntryItem {
                    name,
                    is_dir: meta.is_dir(),
                    size_bytes: meta.len(),
                    ext: if meta.is_dir() { String::new() } else { ext },
                    modified: meta.modified().ok(),
                    path,
                });
            }
        }
        self.entries = entries;
        self.sort_entries();
    }

    fn sort_entries(&mut self) {
        let selected = self.selected_entry.and_then(|n| self.entries.get(n));
        let selected = selected.map(|e| e.path.clone());
        let (sort, descending) = (self.sort, self.descending);
        self.entries.sort_by(|a, b| {
            let name = || natural_order(&a.name, &b.name);
            let order = match sort {
                SortBy::Name => Ordering::Equal,
                SortBy::Modified => a.modified.cmp(&b.modified),
                SortBy::Kind => a.ext.cmp(&b.ext),
                // The size of a folder says nothing about what is in it.
                SortBy::Size if a.is_dir => Ordering::Equal,
                SortBy::Size => a.size_bytes.cmp(&b.size_bytes),
            }
            .then_with(name);
            let order = if descending { order.reverse() } else { order };
            b.is_dir.cmp(&a.is_dir).then(order)
        });
        self.selected_entry =
            selected.and_then(|path| self.entries.iter().position(|e| e.path == path));
        self.clicked = None;
    }

    /// Sorts by a column, or turns the order around if it already is.
    pub fn sort_by(&mut self, sort: SortBy) {
        self.descending = self.sort == sort && !self.descending;
        self.sort = sort;
        self.sort_entries();
    }

    fn select_entry(&mut self, n: usize, rows: usize) {
        let Some(entry) = self.entries.get(n) else {
            return;
        };
        self.selected_entry = Some(n);
        self.error_msg = None;
        if entry.is_dir {
            self.forget_name();
        } else {
            let name = entry.name.clone();
            self.set_file_name(&name);
        }
        let last = (n + 1).saturating_sub(rows);
        self.scroll_offset = self.scroll_offset.clamp(last, n.max(last));
    }

    /// Selects a row. Returns `true` when it was a double click, which opens it.
    pub fn click_entry(&mut self, n: usize, clicks: u8, rows: usize) -> bool {
        if n >= self.entries.len() {
            return false;
        }
        self.focus = BrowserFocus::List;
        self.new_folder = None;
        self.select_entry(n, rows);
        let twice = clicks > 1 && self.clicked == Some(n);
        self.clicked = (!twice).then_some(n);
        twice
    }

    pub fn scroll_by(&mut self, step: i32, rows: usize) {
        let last = self.entries.len().saturating_sub(rows);
        let at = self.scroll_offset.min(last);
        self.scroll_offset = at.saturating_add_signed(step as isize).min(last);
    }

    /// Moves the list so that the scroll bar is at this part of its way, from 0 to 1.
    pub fn scroll_to(&mut self, part: f32, rows: usize) {
        let last = self.entries.len().saturating_sub(rows);
        self.scroll_offset = (part.clamp(0.0, 1.0) * last as f32).round() as usize;
    }

    /// The file to open or to write, or the folder to go to.
    pub fn target(&self) -> Option<PathBuf> {
        let selected = self.selected_entry.and_then(|n| self.entries.get(n));
        if !self.mode.saves() {
            let typed = self.name.text().trim();
            if self.focus != BrowserFocus::Name && selected.is_some() || typed.is_empty() {
                return selected.map(|e| e.path.clone());
            }
            let path = self.current_dir.join(at_home(typed));
            // The end of the name can be left out.
            let stem = |e: &&DirEntryItem| !e.is_dir && e.path.with_extension("") == path;
            let short = self.entries.iter().find(stem).filter(|_| !path.exists());
            return Some(short.map_or(path, |e| e.path.clone()));
        }
        if self.focus == BrowserFocus::List
            && let Some(folder) = selected.filter(|e| e.is_dir)
        {
            return Some(folder.path.clone());
        }
        let typed = self.name.text().trim();
        if typed.is_empty() {
            return None;
        }
        let path = self.current_dir.join(at_home(typed));
        if path.is_dir() {
            return Some(path);
        }
        Some(PathBuf::from(
            self.name_with_type(&path.display().to_string()),
        ))
    }

    pub fn start_new_folder(&mut self) {
        let mut name = TextField::new("New Folder");
        name.select_all();
        self.new_folder = Some(name);
        self.scroll_offset = 0;
        self.error_msg = None;
    }

    /// Makes the folder that was named and goes there.
    pub fn finish_new_folder(&mut self) {
        let Some(name) = self.new_folder.as_ref().map(|f| f.text().trim()) else {
            return;
        };
        if name.is_empty() {
            self.new_folder = None;
            return;
        }
        if name.contains(['/', '\\']) || name == "." || name == ".." {
            self.error_msg = Some("A folder name cannot contain \u{201c}/\u{201d}.".into());
            return;
        }
        let dir = self.current_dir.join(name);
        match std::fs::create_dir(&dir) {
            Ok(()) => {
                self.navigate_to(dir);
                self.focus = BrowserFocus::Name;
            }
            Err(e) => {
                self.error_msg = Some(format!("Could not make the folder: {}", reason(&e)));
            }
        }
    }

    /// The field that typed text goes to.
    pub fn active_field(&mut self) -> Option<(FieldId, &mut TextField)> {
        if self.question.is_some() || self.types_open {
            None
        } else if let Some(name) = &mut self.new_folder {
            Some((FieldId::FolderName, name))
        } else if self.focus == BrowserFocus::Name {
            Some((FieldId::FileName, &mut self.name))
        } else {
            None
        }
    }

    /// Typing goes to the name, or selects the next file that starts with the letters.
    pub fn type_text(&mut self, text: &str, time_ms: u64, rows: usize) {
        self.error_msg = None;
        if let Some((_, field)) = self.active_field() {
            field.insert(text);
            return;
        }
        if self.question.is_some() || self.types_open || self.focus != BrowserFocus::List {
            return;
        }
        if time_ms.saturating_sub(self.typed.1) > 1000 {
            self.typed.0.clear();
        }
        // The start of a path goes to the name.
        if self.typed.0.is_empty() && text.starts_with(['/', '~']) {
            self.focus = BrowserFocus::Name;
            self.name = TextField::new(text);
            return;
        }
        self.typed.0.push_str(&text.to_lowercase());
        self.typed.1 = time_ms;
        let starts = |e: &DirEntryItem| e.name.to_lowercase().starts_with(&self.typed.0);
        if let Some(n) = self.entries.iter().position(starts) {
            self.select_entry(n, rows);
        }
    }

    fn step_type(&mut self, step: isize) {
        let types = self.mode.types();
        let now = types.iter().position(|(e, _)| *e == self.selected_ext);
        let next = now.unwrap_or(0).saturating_add_signed(step);
        if let Some((ext, _)) = types.get(next)
            && Some(next) != now
        {
            let open = self.types_open;
            self.set_format(ext);
            self.types_open = open;
        }
    }

    /// Goes to the next part of the dialog, as Tab does.
    fn next_focus(&mut self, back: bool) {
        let parts = [BrowserFocus::Name, BrowserFocus::Types, BrowserFocus::List];
        let now = parts.iter().position(|p| *p == self.focus).unwrap_or(0);
        let step = if back { parts.len() - 1 } else { 1 };
        self.focus = parts[(now + step) % parts.len()];
        if self.focus == BrowserFocus::Name {
            self.name.select_stem();
        }
    }

    pub fn press(
        &mut self,
        key: UiKey,
        mods: Modifiers,
        time_ms: u64,
        rows: usize,
    ) -> Option<BrowserRequest> {
        if let Some(question) = &mut self.question {
            match key {
                UiKey::Escape | UiKey::Char('n' | 'N') => {
                    return Some(BrowserRequest::Replace(false));
                }
                UiKey::Char('y' | 'Y') => return Some(BrowserRequest::Replace(true)),
                UiKey::Enter => return Some(BrowserRequest::Replace(question.yes)),
                UiKey::Tab | UiKey::Left | UiKey::Right => question.yes = !question.yes,
                _ => {}
            }
            return None;
        }
        if self.types_open {
            match key {
                UiKey::Up => self.step_type(-1),
                UiKey::Down => self.step_type(1),
                UiKey::Escape | UiKey::Enter | UiKey::Space | UiKey::Tab => self.types_open = false,
                _ => {}
            }
            return None;
        }
        if self.new_folder.is_some() {
            match key {
                UiKey::Escape => self.new_folder = None,
                UiKey::Enter => self.finish_new_folder(),
                key => {
                    if let Some(name) = &mut self.new_folder {
                        name.press(key, mods);
                    }
                }
            }
            return None;
        }
        match key {
            UiKey::Escape => return Some(BrowserRequest::Cancel),
            UiKey::Enter => return Some(BrowserRequest::Confirm),
            UiKey::Tab => self.next_focus(mods.shift),
            UiKey::Up if mods.alt => self.navigate_up(),
            UiKey::Left if mods.alt => self.navigate_back(),
            UiKey::Right if mods.alt => self.navigate_forward(),
            UiKey::F(5) => self.refresh_entries(),
            key if self.focus == BrowserFocus::Types => match key {
                UiKey::Space => self.types_open = true,
                UiKey::Up => self.step_type(-1),
                UiKey::Down if mods.alt => self.types_open = true,
                UiKey::Down => self.step_type(1),
                _ => {}
            },
            key if self.focus == BrowserFocus::Name && self.name.press(key, mods) => {
                self.error_msg = None;
            }
            UiKey::Up
            | UiKey::Down
            | UiKey::PageUp
            | UiKey::PageDown
            | UiKey::Home
            | UiKey::End => {
                let last = self.entries.len().saturating_sub(1);
                let n = match (key, self.selected_entry) {
                    (UiKey::Home, _) | (UiKey::Down, None) => 0,
                    (UiKey::End, _) | (UiKey::Up, None) => last,
                    (UiKey::Up, Some(n)) => n.saturating_sub(1),
                    (UiKey::PageUp, n) => n.unwrap_or(0).saturating_sub(rows),
                    (UiKey::PageDown, n) => (n.unwrap_or(0) + rows).min(last),
                    (_, Some(n)) => (n + 1).min(last),
                    (_, None) => 0,
                };
                self.focus = BrowserFocus::List;
                self.select_entry(n, rows);
            }
            UiKey::Backspace => self.navigate_up(),
            UiKey::Space => self.type_text(" ", time_ms, rows),
            UiKey::Char(c) if !mods.primary() && !mods.alt => {
                self.type_text(c.encode_utf8(&mut [0; 4]), time_ms, rows);
            }
            _ => {}
        }
        None
    }
}

/// `a2` comes before `a10`, and capital letters make no difference.
fn natural_order(a: &str, b: &str) -> Ordering {
    let parts = |s: &str| -> Vec<(String, u64)> {
        let mut parts: Vec<(String, u64)> = vec![(String::new(), 0)];
        let mut number = false;
        for c in s.to_lowercase().chars() {
            if let Some(digit) = c.to_digit(10) {
                let last = parts.len() - 1;
                let n = &mut parts[last].1;
                *n = n.saturating_mul(10).saturating_add(digit.into());
                number = true;
            } else {
                if std::mem::take(&mut number) {
                    parts.push((String::new(), 0));
                }
                let last = parts.len() - 1;
                parts[last].0.push(c);
            }
        }
        parts
    };
    parts(a).cmp(&parts(b)).then_with(|| a.cmp(b))
}

/// Why something failed, without the number that the system adds.
pub(crate) fn reason(error: &std::io::Error) -> String {
    let text = error.to_string();
    text.split(" (os error").next().unwrap_or(&text).to_string()
}

pub(crate) fn home_folder() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home)).filter(|p| p.is_dir())
}

/// Reads `~` at the start of a typed path as the home folder.
fn at_home(typed: &str) -> PathBuf {
    match (typed.strip_prefix('~'), home_folder()) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            home.join(rest.trim_start_matches(['/', '\\']))
        }
        _ => PathBuf::from(typed),
    }
}

/// The folder for `Documents` and the like, which can have another name in other languages.
pub(crate) fn user_folder(name: &str) -> Option<PathBuf> {
    let home = home_folder()?;
    let config = std::env::var_os("XDG_CONFIG_HOME").map_or(home.join(".config"), PathBuf::from);
    let list = std::fs::read_to_string(config.join("user-dirs.dirs")).unwrap_or_default();
    named_folder(&list, name, &home)
        .or_else(|| Some(home.join(name)))
        .filter(|dir| dir.is_dir() && *dir != home)
}

fn named_folder(list: &str, name: &str, home: &Path) -> Option<PathBuf> {
    let key = match name {
        "Downloads" => "XDG_DOWNLOAD_DIR=".to_string(),
        name => format!("XDG_{}_DIR=", name.to_uppercase()),
    };
    let value = list.lines().find_map(|l| l.trim().strip_prefix(&key))?;
    let value = value.trim().trim_matches('"');
    Some(match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(value),
    })
}

fn places() -> Vec<Place> {
    let place = |label: &str, path: PathBuf| Place {
        label: label.to_string(),
        path,
    };
    let mut places = Vec::new();
    if let Some(home) = home_folder() {
        places.push(place("Home", home));
    }
    for name in ["Desktop", "Documents", "Downloads", "Pictures"] {
        if let Some(path) = user_folder(name) {
            places.push(place(name, path));
        }
    }
    if cfg!(windows) {
        for letter in 'A'..='Z' {
            let path = PathBuf::from(format!("{letter}:\\"));
            if path.is_dir() {
                places.push(place(&format!("Drive {letter}:"), path));
            }
        }
        return places;
    }
    places.push(place("Computer", PathBuf::from("/")));
    // USB sticks and other drives.
    let user = std::env::var("USER").unwrap_or_default();
    let folders = [
        format!("/media/{user}"),
        format!("/run/media/{user}"),
        "/Volumes".into(),
    ];
    for drive in folders
        .iter()
        .flat_map(std::fs::read_dir)
        .flatten()
        .flatten()
    {
        if places.len() < 12 && drive.path().is_dir() {
            places.push(place(&drive.file_name().to_string_lossy(), drive.path()));
        }
    }
    places
}

fn size_text(bytes: u64) -> String {
    match bytes {
        1_048_576.. => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
        1024.. => format!("{} KB", bytes.div_ceil(1024)),
        _ => format!("{bytes} B"),
    }
}

/// Where the parts of the dialog are.
pub(crate) struct BrowserLayout {
    window: UiRect,
    path: UiRect,
    side: Option<UiRect>,
    list: UiRect,
    header: UiRect,
    /// Rows that fit into the list.
    pub rows: usize,
    /// Boxes of the name and of the type.
    name: UiRect,
    types: UiRect,
    foot: f32,
}

const ROW: f32 = 28.0;
const EDGE: f32 = 16.0;
const LABEL: f32 = 96.0;

impl BrowserLayout {
    pub fn new(vw: f32, vh: f32) -> Self {
        let w = (vw - 40.0).clamp(300.0, 920.0);
        let h = (vh - 40.0).clamp(230.0, 620.0);
        let window = UiRect::new(((vw - w) * 0.5).max(0.0), ((vh - h) * 0.5).max(0.0), w, h);
        let inner = w - 2.0 * EDGE;
        let left = window.x + EDGE;
        let path = UiRect::new(left, window.y + 44.0, inner, 30.0);
        let foot = window.y + h - 46.0;
        let types = UiRect::new(left + LABEL, foot - 40.0, inner - LABEL, 30.0);
        let name = UiRect::new(types.x, types.y - 36.0, types.w, 30.0);
        let top = path.y + 38.0;
        let bottom = name.y - 12.0;
        let side_w = if w >= 560.0 { 160.0 } else { 0.0 };
        let side = (side_w > 0.0).then(|| UiRect::new(left, top, side_w - 10.0, bottom - top));
        let list = UiRect::new(left + side_w, top, inner - side_w, bottom - top);
        let header = UiRect::new(list.x, list.y, list.w, 26.0);
        Self {
            window,
            path,
            side,
            list,
            header,
            rows: ((list.h - header.h - 4.0) / ROW).floor().max(1.0) as usize,
            name,
            types,
            foot,
        }
    }

    /// The columns of the list with their left edges and widths, as far as there is room.
    fn columns(&self) -> Vec<(SortBy, &'static str, f32, f32)> {
        let mut columns = Vec::new();
        let mut right = self.list.x + self.list.w - 16.0;
        for (sort, title, w, least) in [
            (SortBy::Size, "Size", 72.0, 300.0),
            (SortBy::Kind, "Type", 160.0, 600.0),
            (SortBy::Modified, "Date modified", 130.0, 420.0),
        ] {
            if self.list.w >= least {
                right -= w;
                columns.push((sort, title, right, w));
            }
        }
        columns.push((SortBy::Name, "Name", self.list.x, right - self.list.x));
        columns
    }
}

pub(crate) fn draw_file_browser(p: &mut Paint, fb: &FileBrowserState, vw: f32, vh: f32) {
    let pal = p.pal;
    let view = UiRect::new(0.0, 0.0, vw, vh);
    let at = BrowserLayout::new(vw, vh);
    p.dim(view);
    p.window(at.window, fb.mode.title(), WidgetAction::FileBrowserCancel);
    draw_path(p, fb, at.path);
    if let Some(side) = at.side {
        draw_places(p, fb, side);
    }
    draw_list(p, fb, &at);

    let label = |p: &mut Paint, r: UiRect, text: &str| {
        let r = UiRect::new(r.x - LABEL, r.y, LABEL - 8.0, r.h);
        p.write_in(r, false, pal.text, text);
    };
    let editing = fb.question.is_none() && !fb.types_open && fb.new_folder.is_none();
    label(p, at.name, "File name:");
    let focused = editing && fb.focus == BrowserFocus::Name;
    p.field(at.name, FieldId::FileName, &fb.name, focused);
    let saves = fb.mode.saves();
    label(
        p,
        at.types,
        if saves {
            "Save as type:"
        } else {
            "Files of type:"
        },
    );
    let types = fb.mode.types();
    let chosen = types.iter().find(|(e, _)| *e == fb.selected_ext);
    let toggle = WidgetAction::FileBrowserToggleTypes;
    let focused = fb.types_open || editing && fb.focus == BrowserFocus::Types;
    let name = chosen.map_or("", |(_, name)| name);
    if types.len() > 1 {
        p.drop_down(at.types, name, focused, toggle.clone());
    } else {
        p.write_in(at.types, false, pal.text, name);
    }

    let right = at.window.x + at.window.w - EDGE;
    let cancel = UiRect::new(right - 92.0, at.foot, 92.0, 30.0);
    let confirm = UiRect::new(cancel.x - 102.0, at.foot, 92.0, 30.0);
    let ready = fb
        .target()
        .is_some()
        .then_some(WidgetAction::FileBrowserConfirm);
    p.button(confirm, fb.mode.confirm_label(), true, ready);
    p.button(
        cancel,
        "Cancel",
        false,
        Some(WidgetAction::FileBrowserCancel),
    );
    if let Some(error) = &fb.error_msg {
        let left = at.window.x + EDGE;
        let room = confirm.x - left - 12.0;
        let long = p.width(error, crate::paint::TEXT, false) > room;
        p.write_lines(
            (left, at.foot + if long { 10.0 } else { 19.0 }),
            room,
            pal.danger,
            error,
        );
    }

    if fb.types_open {
        let choices = types.iter().map(|(ext, name)| Choice {
            label: (*name).to_string(),
            chosen: *ext == fb.selected_ext,
            action: WidgetAction::FileBrowserSetFormat((*ext).to_string()),
        });
        p.open_list(view, at.types, toggle, choices.collect());
    }
    if let Some(question) = &fb.question {
        draw_question(p, question, view);
    }
}

fn draw_path(p: &mut Paint, fb: &FileBrowserState, r: UiRect) {
    let pal = p.pal;
    let up = fb.current_dir.parent().is_some();
    let buttons = [
        (
            (-1.0, 0.0),
            "Back (Alt+Left)",
            (!fb.back.is_empty()).then_some(WidgetAction::FileBrowserBack),
        ),
        (
            (1.0, 0.0),
            "Forward (Alt+Right)",
            (!fb.forward.is_empty()).then_some(WidgetAction::FileBrowserForward),
        ),
        (
            (0.0, -1.0),
            "Up to the folder above (Alt+Up)",
            up.then_some(WidgetAction::FileBrowserUp),
        ),
    ];
    let mut x = r.x;
    for (direction, tip, action) in buttons {
        let button = UiRect::new(x, r.y, 28.0, r.h);
        let color = p.icon_button(button, tip, action);
        p.arrow((x + 14.0, r.y + 15.0), direction, 7.0, color);
        x += 30.0;
    }
    let mut right = r.x + r.w;
    if fb.mode.saves() {
        right -= 100.0;
        let button = UiRect::new(right, r.y, 100.0, r.h);
        p.button(
            button,
            "New folder",
            false,
            Some(WidgetAction::FileBrowserNewFolder),
        );
        right -= 8.0;
    }
    let bar = UiRect::new(x + 4.0, r.y, right - x - 4.0, r.h);
    p.fill(bar, 4.0, pal.input_bg);
    p.outline(bar, 4.0, 1.0, pal.border);

    // Every folder on the way is a button; the ones that do not fit are left out at the start.
    let home = home_folder();
    let mut parts: Vec<(String, &Path)> = Vec::new();
    for dir in fb.current_dir.ancestors() {
        if home.as_deref() == Some(dir) {
            parts.push(("Home".into(), dir));
            break;
        }
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned());
        parts.push((name.unwrap_or_else(|| "Computer".into()), dir));
    }
    let mut room = bar.w - 12.0;
    let mut shown = Vec::new();
    for (name, dir) in parts {
        let name = p.fitted(&name, 200.0, crate::paint::TEXT, false);
        let w = p.width(&name, crate::paint::TEXT, false) + 14.0;
        if w + 14.0 > room && !shown.is_empty() {
            break;
        }
        room -= w + 14.0;
        shown.push((name, dir, w));
    }
    let mut x = bar.x + 4.0;
    for (n, (name, dir, w)) in shown.iter().rev().enumerate() {
        if n > 0 {
            p.arrow((x + 6.0, r.y + 15.0), (1.0, 0.0), 4.0, pal.text_muted);
            x += 13.0;
        }
        let part = UiRect::new(x, r.y + 3.0, *w, r.h - 6.0);
        let action = WidgetAction::FileBrowserNavigate(dir.to_path_buf());
        p.icon_button(part, "", Some(action));
        let text = UiRect::new(part.x + 7.0, part.y, *w, part.h);
        p.write_in(text, n + 1 == shown.len(), pal.text, name);
        x += w;
    }
}

fn draw_places(p: &mut Paint, fb: &FileBrowserState, r: UiRect) {
    let pal = p.pal;
    let fit = (r.h / 32.0).floor().max(1.0) as usize;
    for (n, place) in fb.places.iter().take(fit).enumerate() {
        let row = UiRect::new(r.x, r.y + 32.0 * n as f32, r.w, 30.0);
        let here = fb.current_dir == place.path;
        if here {
            p.fill(row, 4.0, pal.active_bg);
        }
        let action = WidgetAction::FileBrowserNavigate(place.path.clone());
        p.icon_button(row, "", Some(action));
        let icon = (row.x + 16.0, row.y + 15.0);
        p.icon(IconKind::OpenFolder, icon, 14.0, pal.text_muted);
        let text = UiRect::new(row.x + 32.0, row.y, row.w - 36.0, row.h);
        p.write_in(text, here, pal.text, &place.label);
    }
}

fn draw_list(p: &mut Paint, fb: &FileBrowserState, at: &BrowserLayout) {
    let pal = p.pal;
    let columns = at.columns();
    p.fill(at.list, 4.0, pal.input_bg);
    p.outline(at.list, 4.0, 1.0, pal.border);
    for (sort, title, x, w) in &columns {
        let cell = UiRect::new(*x, at.header.y, *w, at.header.h);
        p.icon_button(cell, "Sort", Some(WidgetAction::FileBrowserSort(*sort)));
        let text = UiRect::new(x + 10.0, cell.y, w - 26.0, cell.h);
        p.write_in(text, false, pal.text_muted, title);
        if fb.sort == *sort {
            let down = if fb.descending { 1.0 } else { -1.0 };
            let x = x + 20.0 + p.width(title, crate::paint::TEXT, false);
            p.arrow((x, cell.y + 13.0), (0.0, down), 4.0, pal.text_muted);
        }
    }
    let line = at.header.y + at.header.h;
    p.line(
        (at.list.x, line),
        (at.list.x + at.list.w, line),
        1.0,
        pal.divider,
    );

    let top = line + 2.0;
    let row_at =
        |n: usize| UiRect::new(at.list.x + 3.0, top + ROW * n as f32, at.list.w - 18.0, ROW);
    let making = usize::from(fb.new_folder.is_some());
    if let Some(name) = &fb.new_folder {
        let row = row_at(0);
        let icon = (row.x + 16.0, row.y + 14.0);
        p.icon(IconKind::OpenFolder, icon, 14.0, pal.accent);
        let field = UiRect::new(row.x + 28.0, row.y + 1.0, (row.w - 32.0).min(260.0), 26.0);
        p.field(field, FieldId::FolderName, name, true);
    }
    if fb.entries.is_empty() && making == 0 {
        let empty = if fb.mode.saves() || fb.selected_ext != "all" {
            "There are no files of this type here."
        } else {
            "There is nothing to open in this folder."
        };
        let row = row_at(0);
        let text = UiRect::new(row.x + 10.0, row.y + 6.0, row.w - 20.0, row.h);
        p.write_in(text, false, pal.text_muted, empty);
    }
    let last = fb.entries.len().saturating_sub(at.rows);
    let from = fb.scroll_offset.min(last);
    let shown = fb.entries.iter().enumerate().skip(from);
    for (row, (n, entry)) in (making..at.rows).zip(shown) {
        let row = row_at(row);
        let selected = fb.selected_entry == Some(n);
        if selected {
            p.fill(row, 3.0, pal.active_bg);
            if fb.focus == BrowserFocus::List {
                p.outline(row, 3.0, 1.0, pal.accent);
            }
        }
        p.icon_button(row, "", Some(WidgetAction::FileBrowserClickEntry(n)));
        let (icon, color) = if entry.is_dir {
            (IconKind::OpenFolder, pal.accent)
        } else {
            (IconKind::NewDoc, pal.text_muted)
        };
        p.icon(icon, (row.x + 16.0, row.y + 14.0), 14.0, color);
        for (sort, _, x, w) in &columns {
            let value = match sort {
                SortBy::Name => entry.name.clone(),
                SortBy::Kind if entry.is_dir => "Folder".into(),
                SortBy::Kind => kind_name(&entry.ext),
                SortBy::Size if entry.is_dir => String::new(),
                SortBy::Size => size_text(entry.size_bytes),
                SortBy::Modified => entry.modified.map_or_else(String::new, |time| {
                    let time = chrono::DateTime::<chrono::Local>::from(time);
                    time.format("%Y-%m-%d %H:%M").to_string()
                }),
            };
            let (indent, color) = match sort {
                SortBy::Name => (32.0, pal.text),
                _ => (10.0, pal.text_muted),
            };
            let cell = UiRect::new(x + indent, row.y, w - indent - 6.0, row.h);
            p.write_in(cell, false, color, &value);
        }
    }
    if last > 0 {
        let track = UiRect::new(
            at.list.x + at.list.w - 13.0,
            top,
            11.0,
            at.list.h - at.header.h - 4.0,
        );
        let thumb = (track.h * at.rows as f32 / fb.entries.len() as f32).max(24.0);
        let y = track.y + (track.h - thumb) * from as f32 / last as f32;
        let color = if p.over(track) {
            pal.text_muted
        } else {
            pal.border
        };
        p.fill(UiRect::new(track.x + 2.0, y, 7.0, thumb), 3.5, color);
        let action = WidgetAction::FileBrowserTrack {
            top: track.y + thumb * 0.5,
            height: track.h - thumb,
        };
        p.hit(track, action, "");
    }
}

fn draw_question(p: &mut Paint, question: &ReplaceQuestion, view: UiRect) {
    let pal = p.pal;
    p.dim(view);
    let (w, h) = (440.0_f32.min(view.w - 20.0), 168.0);
    let r = UiRect::new((view.w - w) * 0.5, (view.h - h) * 0.5, w, h);
    p.window(r, "Replace File?", WidgetAction::FileBrowserReplace(false));
    let name = question.path.file_name().unwrap_or_default();
    let name = p.fitted(&name.to_string_lossy(), w - 170.0, crate::paint::TEXT, true);
    let text = format!("\u{201c}{name}\u{201d} already exists. Do you want to replace it?");
    let y = p.write_lines((r.x + 18.0, r.y + 62.0), w - 36.0, pal.text, &text);
    let warning = "What is in the file now will be lost.";
    p.write_lines((r.x + 18.0, y + 2.0), w - 36.0, pal.text_muted, warning);
    let answers = [("Replace", true), ("Cancel", false)];
    for (n, (label, yes)) in answers.into_iter().enumerate() {
        let x = r.x + w - 18.0 - 102.0 * (2 - n) as f32 + 10.0;
        let button = UiRect::new(x, r.y + h - 46.0, 92.0, 30.0);
        let action = WidgetAction::FileBrowserReplace(yes);
        p.button(button, label, question.yes == yes, Some(action));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_in_names_are_sorted_by_value() {
        let mut names = ["b", "Letter 10", "letter 2", "A", "Letter 1a"];
        names.sort_by(|a, b| natural_order(a, b));
        assert_eq!(names, ["A", "b", "Letter 1a", "letter 2", "Letter 10"]);
    }

    #[test]
    fn folders_can_have_names_in_other_languages() {
        let list =
            "# comment\nXDG_DOCUMENTS_DIR=\"$HOME/Dokumente\"\nXDG_DOWNLOAD_DIR=\"/data/dl\"\n";
        let home = Path::new("/home/x");
        let folder = |name| named_folder(list, name, home);
        assert_eq!(folder("Documents"), Some("/home/x/Dokumente".into()));
        assert_eq!(folder("Downloads"), Some("/data/dl".into()));
        assert_eq!(folder("Pictures"), None);
    }
}
