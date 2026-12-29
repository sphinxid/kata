//! Fonts installed on this computer, found by name and loaded when first used.
use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::fonts::LoadedFont;

pub(crate) struct SystemFace {
    pub path: PathBuf,
    /// Position inside a font collection (`.ttc`).
    pub index: u32,
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    pub font: OnceLock<Option<LoadedFont>>,
}

#[derive(Default)]
pub(crate) struct SystemFonts {
    pub faces: Vec<SystemFace>,
    by_style: HashMap<(String, bool, bool), usize>,
}

impl SystemFonts {
    /// Reads the names, but not the contents, of all installed fonts.
    pub fn scan() -> Self {
        let mut roots: Vec<PathBuf> = [
            "/usr/share/fonts",
            "/usr/local/share/fonts",
            "/System/Library/Fonts",
            "/Library/Fonts",
            r"C:\Windows\Fonts",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        if let Ok(home) = std::env::var("HOME") {
            for folder in [".local/share/fonts", ".fonts", "Library/Fonts"] {
                roots.push(Path::new(&home).join(folder));
            }
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            roots.push(Path::new(&local).join(r"Microsoft\Windows\Fonts"));
        }
        let mut files = Vec::new();
        let mut stack: Vec<(PathBuf, usize)> = roots.into_iter().map(|r| (r, 0)).collect();
        while let Some((dir, depth)) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if depth < 6 {
                        stack.push((path, depth + 1));
                    }
                } else if path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                    matches!(
                        e.to_ascii_lowercase().as_str(),
                        "ttf" | "otf" | "ttc" | "otc"
                    )
                }) {
                    files.push(path);
                }
            }
        }
        files.sort();
        let mut fonts = Self::default();
        for path in files {
            for face in read_names(&path).unwrap_or_default() {
                fonts.add(&path, face);
            }
        }
        fonts
    }

    fn add(&mut self, path: &Path, names: FaceNames) {
        let place = self.faces.len();
        let key = |family: &str| (family.to_lowercase(), names.bold, names.italic);
        self.by_style.entry(key(&names.family)).or_insert(place);
        for other in &names.also {
            self.by_style.entry(key(other)).or_insert(place);
        }
        self.faces.push(SystemFace {
            path: path.to_path_buf(),
            index: names.index,
            family: names.family,
            bold: names.bold,
            italic: names.italic,
            font: OnceLock::new(),
        });
    }

    /// `family` in lower case.
    pub fn find(&self, family: &str, bold: bool, italic: bool) -> Option<usize> {
        self.by_style
            .get(&(family.to_string(), bold, italic))
            .copied()
    }

    pub fn families(&self) -> BTreeSet<&str> {
        self.faces
            .iter()
            .map(|f| f.family.as_str())
            // Fonts whose name starts with a dot are for the system itself.
            .filter(|f| !f.starts_with('.'))
            .collect()
    }
}

struct FaceNames {
    index: u32,
    family: String,
    /// The same family in other languages, and the full family of a light or medium weight.
    also: Vec<String>,
    bold: bool,
    italic: bool,
}

fn read_names(path: &Path) -> Option<Vec<FaceNames>> {
    let mut file = File::open(path).ok()?;
    let start = read_at(&mut file, 0, 12)?;
    let mut offsets = vec![0_u64];
    if start.starts_with(b"ttcf") {
        let count = be32(&start, 8)?.min(256) as usize;
        let list = read_at(&mut file, 12, count * 4)?;
        offsets = (0..count)
            .filter_map(|i| be32(&list, i * 4).map(u64::from))
            .collect();
    }
    let faces = offsets
        .iter()
        .enumerate()
        .filter_map(|(i, offset)| face_names(&mut file, *offset, i as u32))
        .collect();
    Some(faces)
}

fn face_names(file: &mut File, offset: u64, index: u32) -> Option<FaceNames> {
    let count = usize::from(be16(&read_at(file, offset, 6)?, 4)?);
    let tables = read_at(file, offset + 12, count * 16)?;
    let table = |tag: &[u8]| {
        let record = tables.as_chunks::<16>().0.iter().find(|r| &r[..4] == tag)?;
        Some((u64::from(be32(record, 8)?), be32(record, 12)? as usize))
    };
    // Fonts that contain only bitmaps cannot be drawn.
    table(b"glyf")
        .or_else(|| table(b"CFF "))
        .or_else(|| table(b"CFF2"))?;
    let (at, length) = table(b"name")?;
    let data = read_at(file, at, length.min(1 << 20))?;
    let strings = usize::from(be16(&data, 4)?);
    let mut family = None;
    let mut style = String::new();
    let mut also = Vec::new();
    for i in 0..usize::from(be16(&data, 2)?) {
        let record = data.get(6 + i * 12..18 + i * 12)?;
        let field = |n: usize| be16(record, n * 2).unwrap_or(0);
        let (platform, language, name) = (field(0), field(2), field(3));
        if !matches!(name, 1 | 2 | 16) || !matches!(platform, 0 | 3) {
            continue;
        }
        let from = strings + usize::from(field(5));
        let Some(raw) = data.get(from..from + usize::from(field(4))) else {
            continue;
        };
        let units: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_be_bytes(*b))
            .collect();
        let text = String::from_utf16_lossy(&units).trim().to_string();
        let english = platform == 0 || language == 0x0409;
        match name {
            _ if text.is_empty() => {}
            1 if english => family = Some(text),
            2 if english => style = text.to_lowercase(),
            1 | 16 => also.push(text),
            _ => {}
        }
    }
    let family = family.or_else(|| also.first().cloned())?;
    also.retain(|f| *f != family);
    // "Name Light" is a family of its own, but its members must not pass for the plain weight.
    let plain = matches!(
        style.as_str(),
        "" | "regular" | "normal" | "roman" | "book" | "bold" | "italic" | "oblique"
    ) || style.contains("bold");
    if !plain || also.iter().any(|f| family.starts_with(f.as_str())) {
        also.clear();
    }
    Some(FaceNames {
        index,
        family,
        also,
        bold: style.contains("bold"),
        italic: style.contains("italic") || style.contains("oblique"),
    })
}

fn read_at(file: &mut File, offset: u64, length: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut data = vec![0; length];
    file.read_exact(&mut data).ok()?;
    Some(data)
}

fn be16(data: &[u8], at: usize) -> Option<u16> {
    let bytes = data.get(at..at + 2)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn be32(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at + 4)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}
