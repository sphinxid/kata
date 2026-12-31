use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use kata_primitives::{HalfPt, Twip};
use serde::{Deserialize, Serialize};
use skrifa::MetadataProvider;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::TableProvider;

use crate::font_catalog::{
    CatalogFont, FONT_CATALOG, ScriptTag, download_catalog_font, kata_font_cache_dir,
};
use crate::geometry::Step;
use crate::system_fonts::SystemFonts;

/// Font ids from here on are positions in the list of installed fonts.
const INSTALLED_BASE: u32 = 1 << 24;
/// Font ids from here on belong to fonts that came with a document. They are never used again for
/// another font, because what is drawn is remembered by them.
const DOCUMENT_BASE: u32 = 1 << 28;
static NEXT_DOCUMENT_FONT: AtomicU32 = AtomicU32::new(DOCUMENT_BASE);

#[derive(
    Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct FontId(pub u32);

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FontMode {
    /// Loads ONLY pinned bundled fonts in `assets/fonts/` for 0-twip cross-platform determinism.
    DeterministicOnly,
    /// Uses bundled fonts plus the fonts installed on this computer.
    SystemWithFallback,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FontStyleKey {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FontMetrics {
    pub units_per_em: u16,
    pub ascent: i16,
    pub descent: i16,
    pub line_gap: i16,
}

#[derive(Clone)]
pub struct LoadedFont {
    pub id: FontId,
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    pub bytes: Arc<Vec<u8>>,
    /// Position of the font if `bytes` is a collection.
    pub index: u32,
    pub metrics: FontMetrics,
    /// Precomputed `(glyph_id, unscaled_advance_units)` for ASCII `0..128` for O(1) measurement.
    ascii_metrics: Arc<[(u32, f32); 128]>,
    /// Lazy cache for non-ASCII `(glyph_id, unscaled_advance_units)` so `skrifa::FontRef` is never re-parsed per char.
    non_ascii_cache: Arc<RwLock<HashMap<char, (u32, f32)>>>,
    shaping: Arc<OnceLock<Option<harfrust::Font>>>,
    joins_arabic: Arc<OnceLock<bool>>,
}

impl LoadedFont {
    fn new(
        id: FontId,
        family: &str,
        (bold, italic): (bool, bool),
        bytes: Vec<u8>,
        index: u32,
    ) -> Option<Self> {
        let font_ref = skrifa::FontRef::from_index(&bytes, index).ok()?;
        let metrics = font_ref.metrics(Size::unscaled(), LocationRef::default());
        let upem = metrics.units_per_em.max(1);
        let charmap = font_ref.charmap();
        let glyph_metrics = font_ref.glyph_metrics(Size::unscaled(), LocationRef::default());
        let mut ascii = [(0_u32, f32::from(upem) * 0.5); 128];
        for (code, slot) in ascii.iter_mut().enumerate() {
            let ch = char::from(code as u8);
            let gid = charmap.map(ch).unwrap_or_default();
            let adv = glyph_metrics
                .advance_width(gid)
                .unwrap_or(f32::from(upem) * 0.5);
            *slot = (gid.to_u32(), adv);
        }
        Some(Self {
            id,
            family: family.to_string(),
            bold,
            italic,
            bytes: Arc::new(bytes),
            index,
            metrics: FontMetrics {
                units_per_em: metrics.units_per_em,
                ascent: metrics.ascent.round() as i16,
                descent: metrics.descent.round() as i16,
                line_gap: metrics.leading.round() as i16,
            },
            ascii_metrics: Arc::new(ascii),
            non_ascii_cache: Arc::new(RwLock::new(HashMap::new())),
            shaping: Arc::default(),
            joins_arabic: Arc::default(),
        })
    }

    /// The font as it is needed for shaping. It is only read for text that needs it.
    pub(crate) fn for_shaping(&self) -> Option<&harfrust::Font> {
        self.shaping
            .get_or_init(|| {
                let bytes: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::clone(&self.bytes) as _;
                harfrust::Font::new(bytes, self.index)
            })
            .as_ref()
    }

    /// Whether the font itself knows how the letters of Arabic join.
    pub(crate) fn joins_arabic(&self) -> bool {
        *self
            .joins_arabic
            .get_or_init(|| crate::shaping::joins_arabic(&self.bytes, self.index))
    }
}

/// Deterministic pure-Rust font database backed by `skrifa`.
#[derive(Clone)]
pub struct FontDatabase {
    mode: FontMode,
    fonts: Vec<LoadedFont>,
    lookup: BTreeMap<FontStyleKey, FontId>,
    /// Fonts that the shown document brings along.
    document: Vec<LoadedFont>,
}

impl FontDatabase {
    pub fn new(mode: FontMode) -> Self {
        let mut db = Self {
            mode,
            fonts: Vec::new(),
            lookup: BTreeMap::new(),
            document: Vec::new(),
        };
        db.load_bundled_fonts();
        if mode == FontMode::SystemWithFallback {
            db.load_cached_kata_fonts();
            db.load_os_system_fallback_fonts();
        }
        db
    }

    pub fn deterministic() -> Self {
        Self::new(FontMode::DeterministicOnly)
    }

    /// Loads bundled Liberation fonts, all previously downloaded Kata open-source fonts from
    /// `~/.local/share/kata/fonts`, and OS-installed multilingual fallback fonts (Arabic/CJK/etc.).
    pub fn system_with_fallback() -> Self {
        Self::new(FontMode::SystemWithFallback)
    }

    pub fn has_document_fonts(&self) -> bool {
        !self.document.is_empty()
    }

    /// Takes the fonts of a document instead of those of the one before: family, bold, italic and
    /// the font itself. Damaged ones are left out.
    pub fn set_document_fonts(
        &mut self,
        fonts: impl IntoIterator<Item = (String, bool, bool, Vec<u8>)>,
    ) {
        self.document = fonts
            .into_iter()
            .filter_map(|(family, bold, italic, bytes)| {
                let id = FontId(NEXT_DOCUMENT_FONT.fetch_add(1, Ordering::Relaxed));
                LoadedFont::new(id, &family, (bold, italic), bytes, 0)
            })
            .collect();
    }

    /// The font of the document for a family, in the closest style that it has.
    fn document_font(&self, family: &str, bold: bool, italic: bool) -> Option<FontId> {
        self.document
            .iter()
            .filter(|f| f.family.to_lowercase() == family)
            .min_by_key(|f| (f.bold != bold, f.italic != italic))
            .map(|f| f.id)
    }

    pub fn mode(&self) -> FontMode {
        self.mode
    }

    /// Loads all fonts present in Kata's persistent cache directory (`kata_font_cache_dir()`).
    pub fn load_cached_kata_fonts(&mut self) {
        let dir = kata_font_cache_dir();
        if !dir.is_dir() {
            return;
        }
        for entry in FONT_CATALOG {
            let p = dir.join(entry.cache_filename);
            if p.is_file() {
                let _ = self.register_font_file(entry.family, entry.bold, entry.italic, &p);
            }
        }
        // Also load any extra user-dropped TTF/OTF fonts in the cache directory
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for ent in rd.flatten() {
                let p = ent.path();
                if !p.is_file() {
                    continue;
                }
                let ext = p
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if ext != "ttf" && ext != "otf" {
                    continue;
                }
                let fname = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if FONT_CATALOG.iter().any(|c| c.cache_filename == fname) {
                    continue;
                }
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    let bold = stem.to_ascii_lowercase().contains("bold");
                    let italic = stem.to_ascii_lowercase().contains("italic");
                    let fam = stem.split('-').next().unwrap_or(stem).replace('_', " ");
                    let _ = self.register_font_file(&fam, bold, italic, &p);
                }
            }
        }
    }

    /// Loads the installed fonts that stand in for scripts and Office fonts nothing else covers,
    /// so offline desktops work out of the box.
    fn load_os_system_fallback_fonts(&mut self) {
        const STAND_INS: &[(&str, &[&str])] = &[
            ("Noto Sans Arabic", &["noto sans arabic"]),
            ("Noto Naskh Arabic", &["noto naskh arabic"]),
            ("Amiri", &["amiri"]),
            ("Noto Sans SC", &["noto sans sc", "noto sans cjk sc"]),
            ("Noto Sans TC", &["noto sans tc", "noto sans cjk tc"]),
            ("Noto Sans JP", &["noto sans jp", "noto sans cjk jp"]),
            ("Noto Sans KR", &["noto sans kr", "noto sans cjk kr"]),
            ("Noto Sans Devanagari", &["noto sans devanagari"]),
            ("Noto Sans Thai", &["noto sans thai"]),
            ("Noto Sans Hebrew", &["noto sans hebrew"]),
            ("Noto Sans Bengali", &["noto sans bengali"]),
            ("Noto Sans Tamil", &["noto sans tamil"]),
            ("DejaVu Sans", &["dejavu sans"]),
        ];
        let Some(system) = self.system_fonts().cloned() else {
            return;
        };
        for (family, names) in STAND_INS {
            if self.has_family(family) {
                continue;
            }
            let face = names
                .iter()
                .find_map(|name| system.find(name, false, false))
                .map(|i| &system.faces[i]);
            if let Some(face) = face
                && let Ok(bytes) = std::fs::read(&face.path)
            {
                let _ = self.register_face(family, false, false, bytes, face.index);
            }
        }
    }

    fn system_fonts(&self) -> Option<&Arc<SystemFonts>> {
        // The list of installed fonts is the same for every document.
        static INSTALLED: OnceLock<Arc<SystemFonts>> = OnceLock::new();
        (self.mode == FontMode::SystemWithFallback)
            .then(|| INSTALLED.get_or_init(|| Arc::new(SystemFonts::scan())))
    }

    /// The installed font of exactly this family and style.
    fn installed(&self, family: &str, bold: bool, italic: bool) -> Option<FontId> {
        let place = self.system_fonts()?.find(family, bold, italic)?;
        let id = FontId(INSTALLED_BASE + place as u32);
        self.get(id).map(|_| id)
    }

    /// Downloads & registers a `CatalogFont` into this `FontDatabase` and persistent cache.
    pub fn install_catalog_font(&mut self, entry: &CatalogFont) -> Result<FontId, String> {
        let dir = kata_font_cache_dir();
        let (_path, bytes) = download_catalog_font(entry, &dir)?;
        self.register_font_bytes(entry.family, entry.bold, entry.italic, bytes)
            .ok_or_else(|| format!("failed to register font {}", entry.family))
    }

    pub fn has_family(&self, family: &str) -> bool {
        let key = family.trim().to_ascii_lowercase();
        self.lookup.keys().any(|k| k.family == key)
    }

    /// Names of all fonts that can be used: Kata's own, downloaded and installed ones.
    pub fn loaded_families(&self) -> Vec<String> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for f in self.fonts.iter().chain(&self.document) {
            if seen.insert(f.family.to_ascii_lowercase()) {
                out.push(f.family.clone());
            }
        }
        for family in self
            .system_fonts()
            .map(|s| s.families())
            .unwrap_or_default()
        {
            if seen.insert(family.to_ascii_lowercase()) {
                out.push(family.to_string());
            }
        }
        out
    }

    /// Checks whether any currently loaded font contains a real glyph for `script`.
    pub fn has_script_coverage(&self, script: ScriptTag) -> bool {
        let probe = match script {
            ScriptTag::Latin => 'A',
            ScriptTag::Arabic => 'م',
            ScriptTag::Hebrew => 'א',
            ScriptTag::CjkSc | ScriptTag::CjkTc => '中',
            ScriptTag::Japanese => 'あ',
            ScriptTag::Korean => '한',
            ScriptTag::Devanagari => 'अ',
            ScriptTag::Thai => 'ก',
            ScriptTag::Bengali => 'অ',
            ScriptTag::Tamil => 'அ',
            ScriptTag::Symbols => '★',
        };
        self.fonts
            .iter()
            .any(|f| Self::glyph_id_in_font(f, probe) != 0)
            || self.installed_with(probe, false, false).is_some()
    }

    /// An installed font that has `ch`.
    fn installed_with(&self, ch: char, bold: bool, italic: bool) -> Option<FontId> {
        let place = self.system_fonts()?.stand_in(ch, bold, italic)?;
        let id = FontId(INSTALLED_BASE + place as u32);
        self.get(id).map(|_| id)
    }

    /// Whether the font has symbols in the place of letters.
    fn is_symbol_font(font: &LoadedFont) -> bool {
        const SYMBOLS: u8 = 5;
        let name = font.family.to_lowercase();
        let known = ["symbol", "dingbat", "wingding", "webding", "d050000l"];
        known.iter().any(|n| name.contains(n))
            || skrifa::FontRef::from_index(font.bytes.as_slice(), font.index)
                .and_then(|f| f.os2())
                .is_ok_and(|os2| {
                    os2.panose_10().first() == Some(&SYMBOLS)
                        || os2.ul_code_page_range_1().unwrap_or(0) >> 31 == 1
                })
    }

    /// The font to show the name of `family` in: its own, if that has the letters of the name.
    /// Large fonts, mostly Chinese or Japanese ones, are not loaded only for that.
    pub fn font_for_name(&self, family: &str) -> Option<FontId> {
        const LARGE: u64 = 4 << 20;
        let name = family.to_lowercase();
        if !self.has_family(&name) {
            let system = self.system_fonts()?;
            let place = system.find(&name, false, false)?;
            if system.faces[place].size > LARGE {
                return None;
            }
        }
        let id = self.resolve_font(family, false, false);
        let font = self.get(id)?;
        let letters = |c: char| c == ' ' || Self::glyph_id_in_font(font, c) != 0;
        (!Self::is_symbol_font(font) && family.chars().all(letters)).then_some(id)
    }

    fn load_bundled_fonts(&mut self) {
        const BUNDLED: &[(&str, bool, bool, &[u8])] = &[
            (
                "Liberation Sans",
                false,
                false,
                include_bytes!("../../../assets/fonts/LiberationSans-Regular.ttf"),
            ),
            (
                "Liberation Sans",
                true,
                false,
                include_bytes!("../../../assets/fonts/LiberationSans-Bold.ttf"),
            ),
            (
                "Liberation Sans",
                false,
                true,
                include_bytes!("../../../assets/fonts/LiberationSans-Italic.ttf"),
            ),
            (
                "Liberation Sans",
                true,
                true,
                include_bytes!("../../../assets/fonts/LiberationSans-BoldItalic.ttf"),
            ),
            (
                "Liberation Serif",
                false,
                false,
                include_bytes!("../../../assets/fonts/LiberationSerif-Regular.ttf"),
            ),
            (
                "Liberation Serif",
                true,
                false,
                include_bytes!("../../../assets/fonts/LiberationSerif-Bold.ttf"),
            ),
            (
                "Liberation Serif",
                false,
                true,
                include_bytes!("../../../assets/fonts/LiberationSerif-Italic.ttf"),
            ),
            (
                "Liberation Serif",
                true,
                true,
                include_bytes!("../../../assets/fonts/LiberationSerif-BoldItalic.ttf"),
            ),
            (
                "Liberation Mono",
                false,
                false,
                include_bytes!("../../../assets/fonts/LiberationMono-Regular.ttf"),
            ),
            (
                "Liberation Mono",
                true,
                false,
                include_bytes!("../../../assets/fonts/LiberationMono-Bold.ttf"),
            ),
            (
                "Liberation Mono",
                false,
                true,
                include_bytes!("../../../assets/fonts/LiberationMono-Italic.ttf"),
            ),
            (
                "Liberation Mono",
                true,
                true,
                include_bytes!("../../../assets/fonts/LiberationMono-BoldItalic.ttf"),
            ),
        ];

        for &(family, bold, italic, bytes) in BUNDLED {
            let _ = self.register_font_bytes(family, bold, italic, bytes.to_vec());
        }
    }

    pub fn register_font_file(
        &mut self,
        family: &str,
        bold: bool,
        italic: bool,
        path: &Path,
    ) -> Result<FontId, std::io::Error> {
        let bytes = std::fs::read(path)?;
        self.register_font_bytes(family, bold, italic, bytes)
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid font"))
    }

    pub fn register_font_bytes(
        &mut self,
        family: &str,
        bold: bool,
        italic: bool,
        bytes: Vec<u8>,
    ) -> Option<FontId> {
        self.register_face(family, bold, italic, bytes, 0)
    }

    fn register_face(
        &mut self,
        family: &str,
        bold: bool,
        italic: bool,
        bytes: Vec<u8>,
        index: u32,
    ) -> Option<FontId> {
        let id = FontId(self.fonts.len() as u32);
        let loaded = LoadedFont::new(id, family, (bold, italic), bytes, index)?;
        self.fonts.push(loaded);
        self.lookup.insert(
            FontStyleKey {
                family: family.to_ascii_lowercase(),
                bold,
                italic,
            },
            id,
        );
        Some(id)
    }

    /// The bundled font that looks most like `family`.
    pub fn canonical_family(family: &str) -> &'static str {
        const SERIF: &[&str] = &[
            "cambria",
            "caladea",
            "times",
            "tinos",
            "georgia",
            "garamond",
            "palatino",
            "bookman",
            "schoolbook",
            "baskerville",
            "didot",
            "bodoni",
            "minion",
            "roman",
            "antiqua",
            "charter",
            "constantia",
            "century",
            "songti",
            "mincho",
            "simsun",
        ];
        const MONO: &[&str] = &[
            "courier",
            "consolas",
            "mono",
            "menlo",
            "monaco",
            "typewriter",
        ];
        let name = family.to_ascii_lowercase();
        let any = |words: &[&str]| words.iter().any(|w| name.contains(w));
        if any(MONO) {
            "liberation mono"
        } else if any(SERIF) && !name.contains("gothic")
            || name.contains("serif") && !name.contains("sans")
        {
            "liberation serif"
        } else {
            "liberation sans"
        }
    }

    /// Whether the text needs the signs of Unicode, because the symbol font `family` is missing.
    pub(crate) fn lacks_signs(&self, family: &str) -> bool {
        crate::symbols::has_signs(family) && {
            let name = family.trim().to_lowercase();
            !self.has_family(&name)
                && self.installed(&name, false, false).is_none()
                && self.document_font(&name, false, false).is_none()
        }
    }

    pub fn resolve_font(&self, family: &str, bold: bool, italic: bool) -> FontId {
        let name = family.trim().to_lowercase();
        let known = |bold, italic| {
            let key = FontStyleKey {
                family: name.clone(),
                bold,
                italic,
            };
            self.lookup.get(&key).copied()
        };
        if let Some(id) = known(bold, italic) {
            return id;
        }
        let find = |name: &str| {
            let key = |bold, italic| FontStyleKey {
                family: name.to_string(),
                bold,
                italic,
            };
            // The exact style first, then the closest one (variable fonts have only one).
            [
                (bold, italic),
                (bold, false),
                (false, italic),
                (false, false),
            ]
            .into_iter()
            .find_map(|(b, i)| {
                self.lookup
                    .get(&key(b, i))
                    .copied()
                    .or_else(|| self.installed(name, b, i))
            })
        };
        // Fonts made to take exactly the same room as those of Office.
        let alias = match name.as_str() {
            "calibri" => Some("carlito"),
            "cambria" => Some("caladea"),
            "aptos" | "segoe ui" => Some("inter"),
            "arial" | "helvetica" => Some("arimo"),
            "times new roman" | "times" => Some("tinos"),
            "courier new" | "courier" => Some("cousine"),
            _ => None,
        };
        // An installed font is complete, while a document often has only the letters it uses.
        find(&name)
            .or_else(|| self.document_font(&name, bold, italic))
            .or_else(|| find(alias?))
            .or_else(|| find(Self::canonical_family(&name)))
            .unwrap_or(FontId(0))
    }

    pub fn get(&self, id: FontId) -> Option<&LoadedFont> {
        if id.0 >= DOCUMENT_BASE {
            return self.document.iter().find(|f| f.id == id);
        }
        let Some(place) = id.0.checked_sub(INSTALLED_BASE) else {
            return self.fonts.get(id.0 as usize);
        };
        let face = self.system_fonts()?.faces.get(place as usize)?;
        face.font
            .get_or_init(|| {
                let bytes = std::fs::read(&face.path).ok()?;
                let style = (face.bold, face.italic);
                LoadedFont::new(id, &face.family, style, bytes, face.index)
            })
            .as_ref()
    }

    pub fn font_bytes(&self, id: FontId) -> Option<Arc<Vec<u8>>> {
        self.get(id).map(|f| Arc::clone(&f.bytes))
    }

    /// Position of the font in [`Self::font_bytes`], which can be a collection.
    pub fn font_index(&self, id: FontId) -> u32 {
        self.get(id).map_or(0, |f| f.index)
    }

    /// The outline of a glyph with its origin at `(0, 0)`, in the unit `size` is given in.
    pub fn glyph_outline(&self, id: FontId, glyph: u32, size: f64) -> Vec<Step> {
        struct Pen(Vec<Step>, (f64, f64));
        impl OutlinePen for Pen {
            fn move_to(&mut self, x: f32, y: f32) {
                self.1 = (f64::from(x), -f64::from(y));
                self.0.push(Step::Move(self.1.0, self.1.1));
            }
            fn line_to(&mut self, x: f32, y: f32) {
                self.1 = (f64::from(x), -f64::from(y));
                self.0.push(Step::Line(self.1.0, self.1.1));
            }
            fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
                let (cx, cy) = (f64::from(cx), -f64::from(cy));
                let to = (f64::from(x), -f64::from(y));
                let near = |from: f64, control: f64| from + (control - from) * 2.0 / 3.0;
                self.0.push(Step::Cubic([
                    near(self.1.0, cx),
                    near(self.1.1, cy),
                    near(to.0, cx),
                    near(to.1, cy),
                    to.0,
                    to.1,
                ]));
                self.1 = to;
            }
            fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
                self.1 = (f64::from(x), -f64::from(y));
                let [ax, ay, bx, by] = [ax, -ay, bx, -by].map(f64::from);
                self.0
                    .push(Step::Cubic([ax, ay, bx, by, self.1.0, self.1.1]));
            }
            fn close(&mut self) {
                self.0.push(Step::Close);
            }
        }
        let mut pen = Pen(Vec::new(), (0.0, 0.0));
        if let Some(loaded) = self.get(id)
            && let Ok(font) = skrifa::FontRef::from_index(loaded.bytes.as_slice(), loaded.index)
            && let Some(outline) = font.outline_glyphs().get(skrifa::GlyphId::new(glyph))
        {
            let how = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
            if outline.draw(how, &mut pen).is_err() {
                return Vec::new();
            }
            let scale = size / f64::from(loaded.metrics.units_per_em.max(1));
            for step in &mut pen.0 {
                *step = step.map(|x, y| (x * scale, y * scale));
            }
        }
        pen.0
    }

    fn glyph_id_in_font(loaded: &LoadedFont, ch: char) -> u32 {
        if (ch as u32) < 128 {
            return loaded.ascii_metrics[ch as usize].0;
        }
        if let Ok(guard) = loaded.non_ascii_cache.read()
            && let Some(&(gid, _)) = guard.get(&ch)
        {
            return gid;
        }
        let upem = i64::from(loaded.metrics.units_per_em.max(1));
        let computed = if let Ok(font_ref) =
            skrifa::FontRef::from_index(loaded.bytes.as_slice(), loaded.index)
        {
            let gid = font_ref.charmap().map(ch).unwrap_or_default();
            let adv = font_ref
                .glyph_metrics(Size::unscaled(), LocationRef::default())
                .advance_width(gid)
                .unwrap_or((upem as f32) * 0.5);
            (gid.to_u32(), adv)
        } else {
            (0, (upem as f32) * 0.55)
        };
        if let Ok(mut guard) = loaded.non_ascii_cache.write() {
            guard.insert(ch, computed);
        }
        computed.0
    }

    /// Measures `ch` in `primary`, and if `primary` lacks a glyph (`gid == 0`) for a non-ASCII
    /// character (Arabic, Chinese, Japanese, Korean, Devanagari, Thai, Hebrew, etc.),
    /// automatically selects a script-matched fallback font!
    pub fn measure_char_with_fallback(
        &self,
        primary: FontId,
        bold: bool,
        italic: bool,
        size: HalfPt,
        ch: char,
    ) -> (FontId, u32, Twip) {
        let (gid, adv) = self.measure_char(primary, size, ch);
        if gid != 0 || ch.is_whitespace() || ch.is_control() {
            return (primary, gid, adv);
        }
        if ch.is_ascii() {
            // Only the font of a document can be without a Latin letter that others have.
            if primary.0 < DOCUMENT_BASE {
                return (primary, gid, adv);
            }
            let family = self.get(primary).map_or("", |f| f.family.as_str());
            let other = self.resolve_font(Self::canonical_family(family), bold, italic);
            let (gid, adv) = self.measure_char(other, size, ch);
            return (other, gid, adv);
        }
        // 1. Check script-preferred loaded families first (fast & script-accurate for SC/TC/JP/KR/Arabic)
        let script = ScriptTag::for_char(ch);
        for &fam in script.preferred_families() {
            let low = fam.to_ascii_lowercase();
            let candidate_id = self
                .lookup
                .get(&FontStyleKey {
                    family: low.clone(),
                    bold,
                    italic,
                })
                .or_else(|| {
                    self.lookup.get(&FontStyleKey {
                        family: low,
                        bold: false,
                        italic: false,
                    })
                })
                .copied();
            if let Some(cid) = candidate_id
                && cid != primary
            {
                let (fgid, fadv) = self.measure_char(cid, size, ch);
                if fgid != 0 {
                    return (cid, fgid, fadv);
                }
            }
        }
        // 2. Scan any remaining loaded font that covers `ch`
        for loaded in &self.fonts {
            if loaded.id == primary {
                continue;
            }
            if Self::glyph_id_in_font(loaded, ch) != 0 {
                let (fgid, fadv) = self.measure_char(loaded.id, size, ch);
                return (loaded.id, fgid, fadv);
            }
        }
        // 3. Any font installed on this computer
        if let Some(id) = self.installed_with(ch, bold, italic) {
            let (fgid, fadv) = self.measure_char(id, size, ch);
            if fgid != 0 {
                return (id, fgid, fadv);
            }
        }
        (primary, gid, adv)
    }

    /// Computes `(glyph_id, advance_twips)` for a character using precomputed/cached `skrifa` font metrics.
    pub fn measure_char(&self, font_id: FontId, size: HalfPt, ch: char) -> (u32, Twip) {
        let size_twips = size.to_twip().0;
        let Some(loaded) = self.get(font_id) else {
            return (0, Twip((size_twips * 55) / 100));
        };
        let upem = i64::from(loaded.metrics.units_per_em.max(1));
        let (gid, adv_units) = if (ch as u32) < 128 {
            loaded.ascii_metrics[ch as usize]
        } else if let Ok(guard) = loaded.non_ascii_cache.read()
            && let Some(&cached) = guard.get(&ch)
        {
            cached
        } else {
            let computed = if let Ok(font_ref) =
                skrifa::FontRef::from_index(loaded.bytes.as_slice(), loaded.index)
            {
                let gid = font_ref.charmap().map(ch).unwrap_or_default();
                let adv = font_ref
                    .glyph_metrics(Size::unscaled(), LocationRef::default())
                    .advance_width(gid)
                    .unwrap_or((upem as f32) * 0.5);
                (gid.to_u32(), adv)
            } else {
                (0, (upem as f32) * 0.55)
            };
            if let Ok(mut guard) = loaded.non_ascii_cache.write() {
                guard.insert(ch, computed);
            }
            computed
        };
        let twips = ((f64::from(adv_units) * f64::from(size_twips)) / (upem as f64)).round() as i32;
        (gid, Twip(twips.max(0)))
    }

    /// Computes exact `(ascent_twips, descent_twips, natural_line_height_twips)` for `font_id` & `size`.
    pub fn line_metrics_twips(&self, font_id: FontId, size: HalfPt) -> (Twip, Twip, Twip) {
        let size_twips = i64::from(size.to_twip().0.max(20));
        let Some(loaded) = self.get(font_id) else {
            let asc = Twip((size_twips * 80 / 100) as i32);
            let desc = Twip((size_twips * 20 / 100) as i32);
            return (asc, desc, Twip((size_twips * 115 / 100) as i32));
        };
        let upem = i64::from(loaded.metrics.units_per_em.max(1));
        let asc = ((i64::from(loaded.metrics.ascent.max(1)) * size_twips + upem / 2) / upem) as i32;
        let desc =
            ((i64::from(loaded.metrics.descent.abs()) * size_twips + upem / 2) / upem) as i32;
        let gap =
            ((i64::from(loaded.metrics.line_gap.max(0)) * size_twips + upem / 2) / upem) as i32;
        let natural = (asc + desc + gap).max(size_twips as i32);
        (Twip(asc), Twip(desc), Twip(natural))
    }
}
