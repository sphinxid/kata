//! Files of other programs in a document, and lines to sign on.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use kata_primitives::Twip;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::workbook::SheetView;

/// Bytes that are copied and compared without being gone through each time.
#[derive(Clone, Debug, Default)]
pub struct Blob {
    bytes: Arc<Vec<u8>>,
    hash: u64,
}

impl Blob {
    pub fn new(bytes: Vec<u8>) -> Self {
        let mut hasher = DefaultHasher::new();
        bytes.hash(&mut hasher);
        Self {
            bytes: Arc::new(bytes),
            hash: hasher.finish(),
        }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl PartialEq for Blob {
    fn eq(&self, other: &Self) -> bool {
        self.hash == other.hash
            && (Arc::ptr_eq(&self.bytes, &other.bytes) || self.bytes == other.bytes)
    }
}

impl Eq for Blob {}

impl Hash for Blob {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.hash.hash(state);
    }
}

impl Serialize for Blob {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        self.bytes.as_slice().serialize(to)
    }
}

impl<'de> Deserialize<'de> for Blob {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        Vec::<u8>::deserialize(from).map(Self::new)
    }
}

/// A file of another program (`OLE` object).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EmbeddedObject {
    /// The program it belongs to, such as `Excel.Sheet.12`.
    pub program: String,
    /// The name it has when it is saved as a file of its own.
    pub file_name: String,
    /// The file itself, without the container it is saved in.
    pub data: Blob,
    /// Shown as a symbol with its name instead of what is in it.
    pub as_icon: bool,
    /// What shows of the chosen sheet of a workbook.
    #[serde(default)]
    pub cells: Vec<Vec<String>>,
    /// How those look
    #[serde(default)]
    pub view: SheetView,
    /// The picture that came with it can be shown.
    #[serde(default)]
    pub has_picture: bool,
    /// The part it was read from, which is kept if nothing changed.
    pub origin: Option<String>,
}

impl EmbeddedObject {
    pub fn extension(&self) -> String {
        let end = self.file_name.rsplit_once('.').map_or("", |p| p.1);
        end.to_ascii_lowercase()
    }

    /// Whether it is a workbook that Kata can read.
    pub fn is_sheet(&self) -> bool {
        matches!(self.extension().as_str(), "xlsx" | "xlsm") && !self.cells.is_empty()
    }

    /// What kind of thing it is, in words.
    pub fn kind(&self) -> &'static str {
        match self.extension().as_str() {
            "xlsx" | "xlsm" | "xls" | "xlsb" | "ods" => "Spreadsheet",
            "docx" | "docm" | "doc" | "odt" | "rtf" => "Document",
            "pptx" | "pptm" | "ppt" | "odp" => "Presentation",
            "pdf" => "PDF",
            _ => "File",
        }
    }

    /// Width of the columns and number of rows that are shown, in points.
    pub fn sheet_size(&self) -> (Vec<f64>, f64) {
        if self.view.places.len() == self.cells.len() && !self.view.widths.is_empty() {
            let points = |t: &Twip| f64::from(t.0) / 20.0;
            let high = self.view.heights.iter().map(points).sum();
            return (self.view.widths.iter().map(points).collect(), high);
        }
        let wide = self.cells.iter().map(Vec::len).max().unwrap_or(0);
        let letters = |col: usize| {
            let cells = self.cells.iter().filter_map(|row| row.get(col));
            cells.map(|c| c.chars().count()).max().unwrap_or(0)
        };
        let widths = (0..wide).map(|col| (letters(col) as f64 * 5.6 + 8.0).clamp(48.0, 220.0));
        (widths.collect(), self.cells.len() as f64 * 15.0)
    }

    /// The size it has when it is put into a document, in points.
    pub fn natural_size(&self) -> (f64, f64) {
        if self.as_icon || self.cells.is_empty() {
            return (96.0, 66.0);
        }
        let (widths, high) = self.sheet_size();
        (widths.iter().sum::<f64>().max(48.0), high.max(15.0))
    }
}

/// A place to sign, with who is meant to do that.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SignatureLine {
    pub signer: String,
    pub title: String,
    pub email: String,
    pub instructions: String,
    pub allow_comments: bool,
    pub show_date: bool,
    /// Tells lines apart, as `{…}`.
    pub id: String,
    /// Who signed on it. This belongs to the file and not to the text.
    #[serde(skip)]
    pub signed: Option<SignedLine>,
}

/// What a line shows after somebody signed on it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SignedLine {
    pub text: String,
    /// As `2026-12-31T10:00:00Z`
    pub time: String,
    pub is_valid: bool,
}

impl Default for SignatureLine {
    fn default() -> Self {
        Self {
            signer: String::new(),
            title: String::new(),
            email: String::new(),
            instructions: SIGNING_NOTE.to_string(),
            allow_comments: false,
            show_date: true,
            id: String::new(),
            signed: None,
        }
    }
}

/// What signers are told unless there is something else to say.
pub const SIGNING_NOTE: &str =
    "Before signing this document, verify that the content you are signing is correct.";
