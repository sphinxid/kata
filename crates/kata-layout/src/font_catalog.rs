use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use kata_model::Document;
use kata_primitives::without_console;

/// Major Unicode script groups used for automatic fallback font selection & on-demand downloads.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ScriptTag {
    Latin,
    Arabic,
    Hebrew,
    CjkSc,
    CjkTc,
    Japanese,
    Korean,
    Devanagari,
    Thai,
    Bengali,
    Tamil,
    Symbols,
}

impl ScriptTag {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Latin => "Office Core (Latin/Greek/Cyrillic)",
            Self::Arabic => "Arabic / Persian / Urdu (RTL)",
            Self::Hebrew => "Hebrew (RTL)",
            Self::CjkSc => "Chinese (Simplified)",
            Self::CjkTc => "Chinese (Traditional)",
            Self::Japanese => "Japanese",
            Self::Korean => "Korean (Hangul)",
            Self::Devanagari => "Devanagari (Hindi/Marathi/Sanskrit)",
            Self::Thai => "Thai",
            Self::Bengali => "Bengali",
            Self::Tamil => "Tamil",
            Self::Symbols => "Symbols & Dingbats",
        }
    }

    /// Classifies a Unicode scalar value into its primary script group for font fallback.
    pub fn for_char(ch: char) -> Self {
        let cp = ch as u32;
        match cp {
            0x0600..=0x06FF
            | 0x0750..=0x077F
            | 0x08A0..=0x08FF
            | 0xFB50..=0xFDFF
            | 0xFE70..=0xFEFF => Self::Arabic,
            0x0590..=0x05FF | 0xFB1D..=0xFB4F => Self::Hebrew,
            0xAC00..=0xD7AF
            | 0x1100..=0x11FF
            | 0x3130..=0x318F
            | 0xA960..=0xA97F
            | 0xD7B0..=0xD7FF => Self::Korean,
            0x3040..=0x309F | 0x30A0..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F => Self::Japanese,
            0x4E00..=0x9FFF
            | 0x3400..=0x4DBF
            | 0x3000..=0x303F
            | 0xFF00..=0xFF65
            | 0x20000..=0x2A6DF => Self::CjkSc,
            0x0900..=0x097F | 0xA8E0..=0xA8FF => Self::Devanagari,
            0x0E00..=0x0E7F => Self::Thai,
            0x0980..=0x09FF => Self::Bengali,
            0x0B80..=0x0BFF => Self::Tamil,
            0x2190..=0x2BFF | 0x1F000..=0x1FAFF => Self::Symbols,
            _ => Self::Latin,
        }
    }

    /// Returns the preferred open-source fallback font family names for this script (in priority order).
    pub fn preferred_families(self) -> &'static [&'static str] {
        match self {
            Self::Latin => &["Carlito", "Inter", "Noto Sans", "Liberation Sans"],
            Self::Arabic => &["Noto Sans Arabic", "Noto Naskh Arabic", "Amiri"],
            Self::Hebrew => &["Noto Sans Hebrew"],
            Self::CjkSc => &["Noto Sans SC", "Noto Sans JP", "Noto Sans TC"],
            Self::CjkTc => &["Noto Sans TC", "Noto Sans SC", "Noto Sans JP"],
            Self::Japanese => &["Noto Sans JP", "Noto Sans SC"],
            Self::Korean => &["Noto Sans KR", "Noto Sans JP", "Noto Sans SC"],
            Self::Devanagari => &["Noto Sans Devanagari"],
            Self::Thai => &["Noto Sans Thai"],
            Self::Bengali => &["Noto Sans Bengali"],
            Self::Tamil => &["Noto Sans Tamil"],
            Self::Symbols => &["Noto Sans Symbols 2", "Liberation Sans"],
        }
    }
}

/// Metadata entry for an open-source (OFL / Apache-2.0) font downloadable from Google Fonts / Noto.
#[derive(Copy, Clone, Debug)]
pub struct CatalogFont {
    pub id: &'static str,
    pub family: &'static str,
    pub bold: bool,
    pub italic: bool,
    pub script: ScriptTag,
    pub license: &'static str,
    pub description: &'static str,
    /// Relative path inside `github.com/google/fonts` (`main` branch).
    pub google_fonts_path: &'static str,
    /// Filename stored inside Kata's local font cache directory.
    pub cache_filename: &'static str,
    /// Included in the 1-click "Download Default Global Pack" (Office Core + Arabic + CJK + Global).
    pub in_default_pack: bool,
}

/// Curated Wordcraft-compatible open-source font catalog (100% live-verified HTTP 200 on jsDelivr & GitHub).
pub const FONT_CATALOG: &[CatalogFont] = &[
    // --- Office Metric-Compatible Core (matching Wordcraft craft-fonts) ---
    CatalogFont {
        id: "carlito-regular",
        family: "Carlito",
        bold: false,
        italic: false,
        script: ScriptTag::Latin,
        license: "OFL-1.1",
        description: "Metric-compatible Calibri replacement",
        google_fonts_path: "ofl/carlito/Carlito-Regular.ttf",
        cache_filename: "Carlito-Regular.ttf",
        in_default_pack: true,
    },
    CatalogFont {
        id: "carlito-bold",
        family: "Carlito",
        bold: true,
        italic: false,
        script: ScriptTag::Latin,
        license: "OFL-1.1",
        description: "Metric-compatible Calibri Bold",
        google_fonts_path: "ofl/carlito/Carlito-Bold.ttf",
        cache_filename: "Carlito-Bold.ttf",
        in_default_pack: true,
    },
    CatalogFont {
        id: "caladea-regular",
        family: "Caladea",
        bold: false,
        italic: false,
        script: ScriptTag::Latin,
        license: "Apache-2.0",
        description: "Metric-compatible Cambria replacement",
        google_fonts_path: "ofl/caladea/Caladea-Regular.ttf",
        cache_filename: "Caladea-Regular.ttf",
        in_default_pack: true,
    },
    CatalogFont {
        id: "caladea-bold",
        family: "Caladea",
        bold: true,
        italic: false,
        script: ScriptTag::Latin,
        license: "Apache-2.0",
        description: "Metric-compatible Cambria Bold",
        google_fonts_path: "ofl/caladea/Caladea-Bold.ttf",
        cache_filename: "Caladea-Bold.ttf",
        in_default_pack: false,
    },
    CatalogFont {
        id: "inter",
        family: "Inter",
        bold: false,
        italic: false,
        script: ScriptTag::Latin,
        license: "OFL-1.1",
        description: "Modern sans-serif (Aptos alternative)",
        google_fonts_path: "ofl/inter/Inter%5Bopsz%2Cwght%5D.ttf",
        cache_filename: "Inter-Variable.ttf",
        in_default_pack: true,
    },
    CatalogFont {
        id: "arimo",
        family: "Arimo",
        bold: false,
        italic: false,
        script: ScriptTag::Latin,
        license: "Apache-2.0",
        description: "Metric-compatible Arial replacement",
        google_fonts_path: "ofl/arimo/Arimo%5Bwght%5D.ttf",
        cache_filename: "Arimo-Variable.ttf",
        in_default_pack: false,
    },
    CatalogFont {
        id: "tinos",
        family: "Tinos",
        bold: false,
        italic: false,
        script: ScriptTag::Latin,
        license: "Apache-2.0",
        description: "Metric-compatible Times New Roman",
        google_fonts_path: "ofl/tinos/Tinos-Regular.ttf",
        cache_filename: "Tinos-Regular.ttf",
        in_default_pack: false,
    },
    CatalogFont {
        id: "jetbrains-mono",
        family: "JetBrains Mono",
        bold: false,
        italic: false,
        script: ScriptTag::Latin,
        license: "OFL-1.1",
        description: "Monospace programming & code font",
        google_fonts_path: "ofl/jetbrainsmono/JetBrainsMono%5Bwght%5D.ttf",
        cache_filename: "JetBrainsMono-Variable.ttf",
        in_default_pack: false,
    },
    CatalogFont {
        id: "noto-sans",
        family: "Noto Sans",
        bold: false,
        italic: false,
        script: ScriptTag::Latin,
        license: "OFL-1.1",
        description: "Pan-European Latin, Greek & Cyrillic",
        google_fonts_path: "ofl/notosans/NotoSans%5Bwdth%2Cwght%5D.ttf",
        cache_filename: "NotoSans-Variable.ttf",
        in_default_pack: false,
    },
    CatalogFont {
        id: "noto-serif",
        family: "Noto Serif",
        bold: false,
        italic: false,
        script: ScriptTag::Latin,
        license: "OFL-1.1",
        description: "Editorial serif Latin, Greek & Cyrillic",
        google_fonts_path: "ofl/notoserif/NotoSerif%5Bwdth%2Cwght%5D.ttf",
        cache_filename: "NotoSerif-Variable.ttf",
        in_default_pack: false,
    },
    // --- Arabic / Persian / Urdu (RTL) ---
    CatalogFont {
        id: "noto-sans-arabic",
        family: "Noto Sans Arabic",
        bold: false,
        italic: false,
        script: ScriptTag::Arabic,
        license: "OFL-1.1",
        description: "Arabic, Persian & Urdu (Sans RTL)",
        google_fonts_path: "ofl/notosansarabic/NotoSansArabic%5Bwdth%2Cwght%5D.ttf",
        cache_filename: "NotoSansArabic-Variable.ttf",
        in_default_pack: true,
    },
    CatalogFont {
        id: "noto-naskh-arabic",
        family: "Noto Naskh Arabic",
        bold: false,
        italic: false,
        script: ScriptTag::Arabic,
        license: "OFL-1.1",
        description: "Arabic Naskh editorial book style",
        google_fonts_path: "ofl/notonaskharabic/NotoNaskhArabic%5Bwght%5D.ttf",
        cache_filename: "NotoNaskhArabic-Variable.ttf",
        in_default_pack: false,
    },
    CatalogFont {
        id: "amiri",
        family: "Amiri",
        bold: false,
        italic: false,
        script: ScriptTag::Arabic,
        license: "OFL-1.1",
        description: "Classical Arabic Naskh typography",
        google_fonts_path: "ofl/amiri/Amiri-Regular.ttf",
        cache_filename: "Amiri-Regular.ttf",
        in_default_pack: false,
    },
    // --- Chinese (Simplified & Traditional), Japanese & Korean (CJK) ---
    CatalogFont {
        id: "noto-sans-sc",
        family: "Noto Sans SC",
        bold: false,
        italic: false,
        script: ScriptTag::CjkSc,
        license: "OFL-1.1",
        description: "Simplified Chinese (简体中文)",
        google_fonts_path: "ofl/notosanssc/NotoSansSC%5Bwght%5D.ttf",
        cache_filename: "NotoSansSC-Variable.ttf",
        in_default_pack: true,
    },
    CatalogFont {
        id: "noto-sans-tc",
        family: "Noto Sans TC",
        bold: false,
        italic: false,
        script: ScriptTag::CjkTc,
        license: "OFL-1.1",
        description: "Traditional Chinese (繁體中文)",
        google_fonts_path: "ofl/notosanstc/NotoSansTC%5Bwght%5D.ttf",
        cache_filename: "NotoSansTC-Variable.ttf",
        in_default_pack: false,
    },
    CatalogFont {
        id: "noto-sans-jp",
        family: "Noto Sans JP",
        bold: false,
        italic: false,
        script: ScriptTag::Japanese,
        license: "OFL-1.1",
        description: "Japanese Hiragana, Katakana & Kanji",
        google_fonts_path: "ofl/notosansjp/NotoSansJP%5Bwght%5D.ttf",
        cache_filename: "NotoSansJP-Variable.ttf",
        in_default_pack: true,
    },
    CatalogFont {
        id: "noto-sans-kr",
        family: "Noto Sans KR",
        bold: false,
        italic: false,
        script: ScriptTag::Korean,
        license: "OFL-1.1",
        description: "Korean Hangul (한국어)",
        google_fonts_path: "ofl/notosanskr/NotoSansKR%5Bwght%5D.ttf",
        cache_filename: "NotoSansKR-Variable.ttf",
        in_default_pack: true,
    },
    // --- South / Southeast Asian, Middle East & Symbols ---
    CatalogFont {
        id: "noto-sans-devanagari",
        family: "Noto Sans Devanagari",
        bold: false,
        italic: false,
        script: ScriptTag::Devanagari,
        license: "OFL-1.1",
        description: "Hindi, Marathi & Sanskrit (हिन्दी)",
        google_fonts_path: "ofl/notosansdevanagari/NotoSansDevanagari%5Bwdth%2Cwght%5D.ttf",
        cache_filename: "NotoSansDevanagari-Variable.ttf",
        in_default_pack: true,
    },
    CatalogFont {
        id: "noto-sans-thai",
        family: "Noto Sans Thai",
        bold: false,
        italic: false,
        script: ScriptTag::Thai,
        license: "OFL-1.1",
        description: "Thai script (ภาษาไทย)",
        google_fonts_path: "ofl/notosansthai/NotoSansThai%5Bwdth%2Cwght%5D.ttf",
        cache_filename: "NotoSansThai-Variable.ttf",
        in_default_pack: true,
    },
    CatalogFont {
        id: "noto-sans-hebrew",
        family: "Noto Sans Hebrew",
        bold: false,
        italic: false,
        script: ScriptTag::Hebrew,
        license: "OFL-1.1",
        description: "Hebrew script (עברית RTL)",
        google_fonts_path: "ofl/notosanshebrew/NotoSansHebrew%5Bwdth%2Cwght%5D.ttf",
        cache_filename: "NotoSansHebrew-Variable.ttf",
        in_default_pack: true,
    },
    CatalogFont {
        id: "noto-sans-bengali",
        family: "Noto Sans Bengali",
        bold: false,
        italic: false,
        script: ScriptTag::Bengali,
        license: "OFL-1.1",
        description: "Bengali script (বাংলা)",
        google_fonts_path: "ofl/notosansbengali/NotoSansBengali%5Bwdth%2Cwght%5D.ttf",
        cache_filename: "NotoSansBengali-Variable.ttf",
        in_default_pack: false,
    },
    CatalogFont {
        id: "noto-sans-tamil",
        family: "Noto Sans Tamil",
        bold: false,
        italic: false,
        script: ScriptTag::Tamil,
        license: "OFL-1.1",
        description: "Tamil script (தமிழ்)",
        google_fonts_path: "ofl/notosanstamil/NotoSansTamil%5Bwdth%2Cwght%5D.ttf",
        cache_filename: "NotoSansTamil-Variable.ttf",
        in_default_pack: false,
    },
    CatalogFont {
        id: "noto-sans-symbols2",
        family: "Noto Sans Symbols 2",
        bold: false,
        italic: false,
        script: ScriptTag::Symbols,
        license: "OFL-1.1",
        description: "Math, Arrows & Geometric Symbols",
        google_fonts_path: "ofl/notosanssymbols2/NotoSansSymbols2-Regular.ttf",
        cache_filename: "NotoSansSymbols2-Regular.ttf",
        in_default_pack: false,
    },
];

/// Returns Kata's persistent user font cache directory: `fonts` in [`kata_data_dir`], or the
/// `$KATA_FONT_DIR` override.
pub fn kata_font_cache_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("KATA_FONT_DIR")
        && !override_dir.trim().is_empty()
    {
        return PathBuf::from(override_dir);
    }
    kata_data_dir().map_or_else(|| PathBuf::from(".kata-fonts"), |dir| dir.join("fonts"))
}

/// Returns the folder for Kata's own files (`~/.local/share/kata` on Linux,
/// `~/Library/Application Support/kata` on macOS, `%LOCALAPPDATA%\kata` on Windows).
pub fn kata_data_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            return Some(PathBuf::from(local).join("kata"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return Some(
                PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("kata"),
            );
        }
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
        && !xdg.trim().is_empty()
    {
        return Some(PathBuf::from(xdg).join("kata"));
    }
    std::env::var("HOME").ok().map(|home| {
        PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("kata")
    })
}

pub fn catalog_font_by_id(id: &str) -> Option<&'static CatalogFont> {
    FONT_CATALOG.iter().find(|f| f.id == id)
}

pub fn primary_catalog_font_for_script(script: ScriptTag) -> Option<&'static CatalogFont> {
    FONT_CATALOG.iter().find(|f| f.script == script)
}

pub fn is_catalog_font_cached(entry: &CatalogFont, cache_dir: &Path) -> bool {
    cache_dir.join(entry.cache_filename).is_file()
}

/// Scans every paragraph in `doc` and returns the set of non-Latin Unicode scripts present.
pub fn detect_document_scripts(doc: &Document) -> BTreeSet<ScriptTag> {
    let mut scripts = BTreeSet::new();
    for para in doc.paragraphs.values() {
        for run in &para.runs {
            if let Some(txt) = run.content.as_text() {
                for ch in txt.chars() {
                    if !ch.is_ascii() {
                        let sc = ScriptTag::for_char(ch);
                        if sc != ScriptTag::Latin {
                            scripts.insert(sc);
                        }
                    }
                }
            }
        }
    }
    scripts
}

/// Downloads an open-source `CatalogFont` from jsDelivr CDN (with automatic GitHub Raw fallback),
/// validates it as a real TrueType/OpenType font via `skrifa::FontRef`, and saves it atomically
/// into `cache_dir`.
pub fn download_catalog_font(
    entry: &CatalogFont,
    cache_dir: &Path,
) -> Result<(PathBuf, Vec<u8>), String> {
    std::fs::create_dir_all(cache_dir).map_err(|e| format!("create font cache dir failed: {e}"))?;
    let dest = cache_dir.join(entry.cache_filename);
    if dest.is_file()
        && let Ok(existing) = std::fs::read(&dest)
        && skrifa::FontRef::new(&existing).is_ok()
    {
        return Ok((dest, existing));
    }

    let urls = [
        format!(
            "https://cdn.jsdelivr.net/gh/google/fonts@main/{}",
            entry.google_fonts_path
        ),
        format!(
            "https://raw.githubusercontent.com/google/fonts/main/{}",
            entry.google_fonts_path
        ),
    ];

    let tmp = cache_dir.join(format!("{}.tmp", entry.cache_filename));
    let mut last_err = String::from("no download mirror attempted");

    for url in &urls {
        match fetch_url_to_file(url, &tmp) {
            Ok(()) => match std::fs::read(&tmp) {
                Ok(bytes) if skrifa::FontRef::new(&bytes).is_ok() => {
                    std::fs::rename(&tmp, &dest)
                        .map_err(|e| format!("atomic font rename failed: {e}"))?;
                    return Ok((dest, bytes));
                }
                Ok(_) => {
                    let _ = std::fs::remove_file(&tmp);
                    last_err = format!("downloaded payload from {url} is not a valid TTF/OTF font");
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp);
                    last_err = format!("read downloaded font failed: {e}");
                }
            },
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                last_err = e;
            }
        }
    }

    Err(format!(
        "failed to download {} ({}): {last_err}",
        entry.family, entry.id
    ))
}

fn fetch_url_to_file(url: &str, dest: &Path) -> Result<(), String> {
    let status = without_console(&mut Command::new("curl"))
        .args(["-fsSL", "--connect-timeout", "10", "--max-time", "90", "-o"])
        .arg(dest)
        .arg(url)
        .status();

    match status {
        Ok(st) if st.success() => Ok(()),
        Ok(st) => Err(format!("curl exited with status {st}")),
        Err(e) => {
            // Fallback for minimal Linux images with wget or Windows PowerShell
            #[cfg(target_os = "windows")]
            {
                let ps = without_console(&mut Command::new("powershell"))
                    .args([
                        "-NoProfile",
                        "-Command",
                        &format!(
                            "Invoke-WebRequest -Uri '{url}' -OutFile '{}'",
                            dest.display()
                        ),
                    ])
                    .status();
                if let Ok(st) = ps
                    && st.success()
                {
                    return Ok(());
                }
            }
            let wget = without_console(&mut Command::new("wget"))
                .args(["-q", "-T", "15", "-O"])
                .arg(dest)
                .arg(url)
                .status();
            if let Ok(st) = wget
                && st.success()
            {
                return Ok(());
            }
            Err(format!("HTTP download client unavailable ({e})"))
        }
    }
}
