//! Fonts installed on this computer, found by name and loaded when first used.
use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

use skrifa::raw::tables::cmap::Cmap;
use skrifa::raw::{FontData, FontRead};

use crate::font_catalog::ScriptTag;
use crate::fonts::LoadedFont;

pub(crate) struct SystemFace {
    pub path: PathBuf,
    /// Position inside a font collection (`.ttc`).
    pub index: u32,
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    /// Size of the file in bytes.
    pub size: u64,
    pub font: OnceLock<Option<LoadedFont>>,
    /// First and last of each run of characters the font has.
    characters: OnceLock<Vec<(u32, u32)>>,
}

impl SystemFace {
    fn has(&self, c: char) -> bool {
        let runs = self
            .characters
            .get_or_init(|| read_characters(&self.path, self.index).unwrap_or_default());
        let after = runs.partition_point(|(first, _)| *first <= c as u32);
        after > 0 && c as u32 <= runs[after - 1].1
    }
}

#[derive(Default)]
pub(crate) struct SystemFonts {
    pub faces: Vec<SystemFace>,
    by_style: HashMap<(String, bool, bool), usize>,
    /// Fonts found for characters that the font of the text lacks.
    stand_ins: RwLock<HashMap<(char, bool, bool), Option<usize>>>,
}

impl SystemFonts {
    /// Reads the names, but not the contents, of all installed fonts.
    pub fn scan() -> Self {
        Self::scan_folders(font_folders(&|name| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        }))
    }

    pub(crate) fn scan_folders(roots: Vec<PathBuf>) -> Self {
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
            size: std::fs::metadata(path).map_or(0, |m| m.len()),
            font: OnceLock::new(),
            characters: OnceLock::new(),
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

    /// The installed font to draw `c` with when the font of the text does not have it: first the
    /// usual ones of Windows, macOS and Linux for the script, then any other.
    pub fn stand_in(&self, c: char, bold: bool, italic: bool) -> Option<usize> {
        // In the private areas each font has something else.
        if matches!(c as u32, 0xE000..=0xF8FF | 0xF0000..) {
            return None;
        }
        let key = (c, bold, italic);
        if let Ok(known) = self.stand_ins.read()
            && let Some(found) = known.get(&key)
        {
            return *found;
        }
        let styles = [(bold, italic), (bold, false), (false, false)];
        let usual = usual_families(ScriptTag::for_char(c))
            .iter()
            .find_map(|family| {
                styles
                    .iter()
                    .filter_map(|(b, i)| self.find(family, *b, *i))
                    .find(|place| self.faces[*place].has(c))
            });
        let any = || {
            let rank = |face: &SystemFace| {
                let last_resort = face.family.to_lowercase().contains("unifont");
                let style = styles
                    .iter()
                    .position(|s| *s == (face.bold, face.italic))
                    .unwrap_or(styles.len());
                (last_resort, style)
            };
            let faces = self.faces.iter().enumerate();
            faces
                .filter(|(_, face)| !face.family.starts_with('.') && face.has(c))
                .min_by_key(|(_, face)| rank(face))
                .map(|(place, _)| place)
        };
        let found = usual.or_else(any);
        if let Ok(mut known) = self.stand_ins.write() {
            known.insert(key, found);
        }
        found
    }
}

/// The folders fonts are installed in. `var` reads an environment variable.
fn font_folders(var: &dyn Fn(&str) -> Option<PathBuf>) -> Vec<PathBuf> {
    let mut folders = Vec::new();
    // Windows, with the fonts of the user and those Office downloads
    let windows = var("WINDIR")
        .or_else(|| var("SystemRoot"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    folders.push(windows.join("Fonts"));
    if let Some(local) = var("LOCALAPPDATA") {
        let microsoft = local.join("Microsoft");
        folders.push(microsoft.join("Windows").join("Fonts"));
        folders.push(microsoft.join("FontCache").join("4").join("CloudFonts"));
    }
    // macOS, with the fonts it downloads and those inside the Office programs
    folders.extend(
        [
            "/System/Library/Fonts",
            "/Library/Fonts",
            "/Network/Library/Fonts",
        ]
        .map(PathBuf::from),
    );
    let downloaded = std::fs::read_dir("/System/Library/AssetsV2").into_iter();
    folders.extend(
        downloaded
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                name.starts_with("com_apple_MobileAsset_Font")
            }),
    );
    for program in ["Word", "Excel", "PowerPoint", "Outlook"] {
        let inside = format!("/Applications/Microsoft {program}.app/Contents/Resources/DFonts");
        folders.push(PathBuf::from(inside));
    }
    // Linux, also from inside a Flatpak and on NixOS
    if let Some(data) = var("XDG_DATA_HOME") {
        folders.push(data.join("fonts"));
    }
    if let Some(home) = var("HOME") {
        for folder in [".local/share/fonts", ".fonts", "Library/Fonts"] {
            folders.push(home.join(folder));
        }
    }
    if let Some(dirs) = var("XDG_DATA_DIRS") {
        folders.extend(std::env::split_paths(&dirs).map(|d| d.join("fonts")));
    }
    folders.extend(
        [
            "/usr/share/fonts",
            "/usr/local/share/fonts",
            "/run/host/fonts",
            "/run/host/user-fonts",
            "/run/current-system/sw/share/X11/fonts",
        ]
        .map(PathBuf::from),
    );
    let mut seen = BTreeSet::new();
    folders.retain(|f| seen.insert(f.clone()));
    folders
}

/// Fonts that come with Windows, macOS and Linux systems for a script, the best first.
fn usual_families(script: ScriptTag) -> &'static [&'static str] {
    match script {
        ScriptTag::Latin => &[
            "segoe ui",
            "arial",
            "helvetica neue",
            "dejavu sans",
            "freesans",
        ],
        ScriptTag::Arabic => &["segoe ui", "arial", "tahoma", "geeza pro", "dejavu sans"],
        ScriptTag::Hebrew => &[
            "segoe ui",
            "arial",
            "arial hebrew",
            "lucida grande",
            "dejavu sans",
        ],
        ScriptTag::CjkSc => &[
            "microsoft yahei",
            "pingfang sc",
            "hiragino sans gb",
            "heiti sc",
            "simsun",
            "noto sans cjk sc",
            "source han sans sc",
            "wenquanyi micro hei",
            "wenquanyi zen hei",
            "droid sans fallback",
        ],
        ScriptTag::CjkTc => &[
            "microsoft jhenghei",
            "pingfang tc",
            "heiti tc",
            "noto sans cjk tc",
            "source han sans tc",
        ],
        ScriptTag::Japanese => &[
            "yu gothic",
            "meiryo",
            "ms gothic",
            "hiragino sans",
            "hiragino kaku gothic pron",
            "noto sans cjk jp",
            "ipapgothic",
            "ipagothic",
        ],
        ScriptTag::Korean => &[
            "malgun gothic",
            "apple sd gothic neo",
            "applegothic",
            "noto sans cjk kr",
            "nanumgothic",
            "undotum",
        ],
        ScriptTag::Devanagari => &[
            "nirmala ui",
            "mangal",
            "kohinoor devanagari",
            "devanagari sangam mn",
            "lohit devanagari",
        ],
        ScriptTag::Thai => &["leelawadee ui", "tahoma", "thonburi", "loma", "garuda"],
        ScriptTag::Bengali => &["nirmala ui", "vrinda", "kohinoor bangla", "lohit bengali"],
        ScriptTag::Tamil => &["nirmala ui", "latha", "tamil sangam mn", "lohit tamil"],
        ScriptTag::Symbols => &["segoe ui symbol", "apple symbols", "dejavu sans", "symbola"],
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

/// Which characters a font has, without reading its outlines.
fn read_characters(path: &Path, index: u32) -> Option<Vec<(u32, u32)>> {
    let mut file = File::open(path).ok()?;
    let mut offset = 0;
    if read_at(&mut file, 0, 4)? == b"ttcf" {
        let at = 12 + u64::from(index) * 4;
        offset = u64::from(be32(&read_at(&mut file, at, 4)?, 0)?);
    }
    let (at, length) = table(&table_list(&mut file, offset)?, b"cmap")?;
    let data = read_at(&mut file, at, length.min(1 << 24))?;
    let (.., characters) = Cmap::read(FontData::new(&data)).ok()?.best_subtable()?;
    let mut all: Vec<u32> = characters
        .iter()
        .filter(|(_, glyph)| glyph.to_u32() != 0)
        .map(|(c, _)| c)
        .collect();
    all.sort_unstable();
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for c in all {
        match runs.last_mut() {
            Some((_, last)) if c <= last.saturating_add(1) => *last = c,
            _ => runs.push((c, c)),
        }
    }
    Some(runs)
}

fn table_list(file: &mut File, offset: u64) -> Option<Vec<u8>> {
    let count = usize::from(be16(&read_at(file, offset, 6)?, 4)?);
    read_at(file, offset + 12, count * 16)
}

/// Where a table starts in the file, and its length.
fn table(list: &[u8], tag: &[u8]) -> Option<(u64, usize)> {
    let record = list.as_chunks::<16>().0.iter().find(|r| &r[..4] == tag)?;
    Some((u64::from(be32(record, 8)?), be32(record, 12)? as usize))
}

fn face_names(file: &mut File, offset: u64, index: u32) -> Option<FaceNames> {
    let tables = table_list(file, offset)?;
    let table = |tag: &[u8]| table(&tables, tag);
    // Fonts that contain only bitmaps cannot be drawn.
    table(b"glyf")
        .or_else(|| table(b"CFF "))
        .or_else(|| table(b"CFF2"))?;
    let (at, length) = table(b"name")?;
    let data = read_at(file, at, length.min(1 << 20))?;
    names_in(&data, index)
}

/// Reads the `name` table of a font.
fn names_in(data: &[u8], index: u32) -> Option<FaceNames> {
    let strings = usize::from(be16(data, 4)?);
    let mut family = None;
    // Some fonts of macOS have their names only in the old way of the Mac.
    let mut mac_family = None;
    let mut mac_style = String::new();
    let mut style = String::new();
    let mut also = Vec::new();
    for i in 0..usize::from(be16(data, 2)?) {
        let record = data.get(6 + i * 12..18 + i * 12)?;
        let field = |n: usize| be16(record, n * 2).unwrap_or(0);
        let (platform, language, name) = (field(0), field(2), field(3));
        if !matches!(name, 1 | 2 | 16) || !matches!(platform, 0 | 1 | 3) {
            continue;
        }
        let from = strings + usize::from(field(5));
        let Some(raw) = data.get(from..from + usize::from(field(4))) else {
            continue;
        };
        if platform == 1 {
            // Encoding and language 0: Roman letters, English.
            if (field(1), language) == (0, 0) && raw.is_ascii() {
                let text = String::from_utf8_lossy(raw).trim().to_string();
                match name {
                    1 if !text.is_empty() => mac_family = Some(text),
                    2 => mac_style = text.to_lowercase(),
                    _ => {}
                }
            }
            continue;
        }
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
    if family.is_none() && also.is_empty() {
        style = mac_style;
    }
    let family = family.or_else(|| also.first().cloned()).or(mac_family)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folders_of_each_system_are_searched() {
        let set = |pairs: &'static [(&str, &str)]| {
            font_folders(&move |name| {
                let found = pairs.iter().find(|(n, _)| *n == name);
                found.map(|(_, value)| PathBuf::from(value))
            })
        };
        let has = |folders: &[PathBuf], parts: &[&str]| {
            let wanted: PathBuf = parts.iter().collect();
            assert!(folders.contains(&wanted), "{wanted:?} in {folders:?}");
        };
        let windows = set(&[("WINDIR", "D:/Win"), ("LOCALAPPDATA", "D:/me/Local")]);
        has(&windows, &["D:/Win", "Fonts"]);
        has(&windows, &["D:/me/Local", "Microsoft", "Windows", "Fonts"]);
        let cloud = ["Microsoft", "FontCache", "4", "CloudFonts"];
        has(&windows, &[&["D:/me/Local"][..], &cloud].concat());

        let mac = set(&[("HOME", "/Users/me")]);
        has(&mac, &["/System/Library/Fonts"]);
        has(&mac, &["/Library/Fonts"]);
        has(&mac, &["/Users/me", "Library/Fonts"]);
        has(
            &mac,
            &["/Applications/Microsoft Word.app/Contents/Resources/DFonts"],
        );

        let linux = set(&[("HOME", "/home/me"), ("XDG_DATA_HOME", "/data/me")]);
        has(&linux, &["/usr/share/fonts"]);
        has(&linux, &["/usr/local/share/fonts"]);
        has(&linux, &["/home/me", ".local/share/fonts"]);
        has(&linux, &["/home/me", ".fonts"]);
        has(&linux, &["/data/me", "fonts"]);
    }

    #[test]
    fn fonts_with_only_mac_names_are_found() {
        // Two names, of platform 1: the family and the style.
        let text = b"Old FaceBold Italic";
        let mut data = Vec::new();
        for n in [0_u16, 2, 30, 1, 0, 0, 1, 8, 0, 1, 0, 0, 2, 11, 8] {
            data.extend(n.to_be_bytes());
        }
        data.extend(text);
        let names = names_in(&data, 0).unwrap();
        assert_eq!(names.family, "Old Face");
        assert!(names.bold && names.italic);
    }

    /// The fonts of Kata in a folder take the place of installed ones.
    #[test]
    fn installed_fonts_are_found_by_name_and_by_character() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts");
        let fonts = SystemFonts::scan_folders(vec![folder.clone(), folder.join("none")]);
        let all: Vec<_> = fonts.families().into_iter().collect();
        assert_eq!(
            all,
            ["Liberation Mono", "Liberation Sans", "Liberation Serif"]
        );
        let place = fonts.find("liberation serif", true, false).unwrap();
        assert!(fonts.faces[place].bold && fonts.faces[place].size > 100_000);
        assert!(fonts.faces[place].has('Ж') && !fonts.faces[place].has('中'));
        // Hebrew is in these fonts, Chinese is not, and private characters have no stand-in.
        let bold = fonts.stand_in('א', true, false).unwrap();
        assert!(fonts.faces[bold].bold && fonts.faces[bold].has('א'));
        assert_eq!(fonts.stand_in('中', false, false), None);
        assert_eq!(fonts.stand_in('\u{F0A7}', false, false), None);
    }

    /// On Windows and macOS these fonts are always there.
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    #[test]
    fn the_fonts_of_this_system_are_found() {
        let fonts = crate::FontDatabase::system_with_fallback();
        let names = fonts.loaded_families();
        let own = if cfg!(windows) {
            "Segoe UI"
        } else {
            "Helvetica"
        };
        for name in ["Arial", own] {
            assert!(names.iter().any(|n| n == name), "{name} in {names:?}");
            let font = fonts.get(fonts.resolve_font(name, false, false)).unwrap();
            assert_eq!(font.family, name);
        }
    }
}
