//! The themes that Kata brings along, and themes in files of their own.

use std::path::Path;

use kata_model::{DocOp, FontRef, Theme, ThemeFontScheme, ThemeFontSlot, Transaction};

use crate::controller::AppController;
use crate::design::{HEADINGS, colors_from};

pub(crate) struct ReadyTheme {
    pub name: &'static str,
    /// Dark, light, six accents, link and visited link
    pub colors: &'static str,
    pub headings: &'static str,
    pub text: &'static str,
}

const fn ready(
    name: &'static str,
    colors: &'static str,
    headings: &'static str,
    text: &'static str,
) -> ReadyTheme {
    ReadyTheme {
        name,
        colors,
        headings,
        text,
    }
}

const SANS: &str = "Liberation Sans";
const SERIF: &str = "Liberation Serif";

#[rustfmt::skip]
pub(crate) const THEMES: [ReadyTheme; 32] = [
    ready("Office Blue", "1F3250 E9EEF5 185ABD D9622B 2F8F5B E0A526 7A4FB5 1E9BB8 185ABD 7A4FB5", SANS, SANS),
    ready("Classic Serif", "2B3440 ECEAE4 2F5496 A23B3B 5C7F3A B8862D 6B4A86 3E8490 2F5496 6B4A86", SERIF, SERIF),
    ready("Modern Slate", "243B53 EDF1F5 334E68 C7643F 5A8F7B D2A24C 7D6B99 4C8DAE 2B6CB0 7D6B99", SANS, SERIF),
    ready("Warm Editorial", "42302A F6EEE6 8C3B2B D98A3D 6E7F45 C2A14D 7B5572 3F7C85 A0442F 7B5572", SERIF, SANS),
    ready("Office 2013 - 2022", "44546A E7E6E6 4472C4 ED7D31 A5A5A5 FFC000 5B9BD5 70AD47 0563C1 954F72", "Calibri Light", "Calibri"),
    ready("Office 2007 - 2010", "1F497D EEECE1 4F81BD C0504D 9BBB59 8064A2 4BACC6 F79646 0000FF 800080", "Cambria", "Calibri"),
    ready("Harbor", "12344D E4EFF5 1F6F8B F28F3B 99C1B9 C8553D 588B8B 2D3047 1F6F8B 588B8B", "Trebuchet MS", "Trebuchet MS"),
    ready("Meadow", "24402B EEF4E6 4B8B3B A7C957 F2B134 6A994E BC4749 386641 2F7D32 7A5C99", "Trebuchet MS", "Verdana"),
    ready("Orchard", "3B2A20 F8F0E3 C1440E 7BA05B E9B44C 9B2915 50A2A7 8F6F4E B23A0E 6B5B95", "Georgia", "Georgia"),
    ready("Midnight", "101B33 E3E8F2 3D5AFE 00B8D4 FF6D00 AA00FF 00C853 FFD600 3D5AFE AA00FF", "Arial", "Arial"),
    ready("Sandstone", "4A3B2A F4ECDF B08D57 8C6A4F D9B382 6F7F6B A65E3A 5E7C88 8C5A2B 6F5B7E", "Georgia", "Verdana"),
    ready("Lagoon", "0B3C49 E0F4F4 119DA4 13505B FF9F1C 2EC4B6 E71D36 6C91BF 0C7489 7D5BA6", "Calibri", "Calibri"),
    ready("Berry", "3C1642 F6E9F3 8E2A63 D1495B EDAE49 5C4B99 30638E 86BBD8 A8326E 5C4B99", "Trebuchet MS", "Arial"),
    ready("Granite", "2B2D2F ECECEC 5C6770 8D99A6 B0A084 7C8F73 A3685B 4F6D7A 37618E 74577F", "Arial", "Times New Roman"),
    ready("Sunrise", "4A2545 FFF1E1 F25C54 F7B267 F4845F 6D597A B56576 355070 D1495B 6D597A", "Verdana", "Verdana"),
    ready("Fjord", "1D2D44 E9F0F6 3E5C76 748CAB A3B18A E07A5F 81B29A 3D405B 2F6690 6D597A", "Cambria", "Calibri"),
    ready("Pine", "1B2E24 E8EFE9 2D6A4F 95D5B2 B7791F 52796F 9C6644 40916C 1B7F5C 7F5F87", "Cambria", "Cambria"),
    ready("Copper", "33251E F5EBE4 B5651D 7A4B29 D9A066 4E7D6E 8A3324 6E7C91 A0522D 7B5B7D", "Garamond", "Garamond"),
    ready("Signal", "1A1A1A F2F2F2 E4002B 1A1A1A FFB000 007A87 7F7F7F 5B2C83 C00024 5B2C83", "Arial Black", "Arial"),
    ready("Orchid", "33284A F1ECF8 7B5EA7 C060A1 F2A65A 4FA3A5 5D7BC4 9BC53D 6A4C93 A0527A", "Calibri Light", "Calibri"),
    ready("Citrus", "3A3A1E FAF8E1 7CB518 FB6107 F3DE2C 5C8001 FBB02D 2E86AB 4F7A0B 8E5572", "Century Gothic", "Century Gothic"),
    ready("Denim", "1B2A41 EAEFF7 324A5F 5C80BC CB904D 7FB7BE A44A3F 9FA4C4 2C5AA0 6F5E8C", "Tahoma", "Tahoma"),
    ready("Clay", "3E2C29 F3E7E1 A5553F D39C7F 7D8F69 5B6C8F C99846 8B6F74 9A4632 6E5A86", "Palatino Linotype", "Palatino Linotype"),
    ready("Aurora", "14213D E6F7F1 06D6A0 118AB2 EF476F FFD166 8338EC 3A86FF 0B8F8C 8338EC", "Segoe UI", "Segoe UI"),
    ready("Ledger", "1F2A24 EEF2EC 3B6B4F 8A9A5B B58B3C 536878 8B4B3B 6A7F92 2F6E4C 6B567D", "Book Antiqua", "Book Antiqua"),
    ready("Paper", "3A3A3A F7F5EF 6B705C A5A58D CB997E B7B7A4 7F6A5D 889696 4F6D5B 7C6578", "Georgia", "Calibri"),
    ready("Studio", "202030 F3F0F7 39304A F6511D FFB400 00A6ED 7FB800 0D2C54 0077B6 6C3E8E", "Franklin Gothic Medium", "Franklin Gothic Book"),
    ready("Violet Dusk", "2B1E3E EFEAF6 5F4B8B E69A8D 42A5B3 B490CA F2C14E 6C7A9C 5846A0 9C4F86", "Constantia", "Constantia"),
    ready("Glacier", "22384D EBF6FB 5DA9E9 003F91 6D326D 8AC6D0 F4A259 7B8CDE 1B6CA8 6D326D", "Corbel", "Corbel"),
    ready("Harvest", "40280F FBF1DE CC7722 8F9E3A 9E2A2B E0B040 54736B 7A4E2D B35F14 705A85", "Candara", "Candara"),
    ready("Monochrome", "1C1C1C F4F4F4 404040 6E6E6E 9A9A9A 2A2A2A 858585 BDBDBD 2A2A2A 6E6E6E", "Arial", "Arial"),
    ready("High Contrast", "000000 FFFFFF 0033A0 B00020 006B3C 7A4A00 5B0E91 005F73 0033A0 5B0E91", "Verdana", "Verdana"),
];

impl ReadyTheme {
    pub(crate) fn theme(&self) -> Theme {
        Theme {
            name: self.name.into(),
            colors: colors_from(self.colors),
            fonts: ThemeFontScheme {
                major_latin: self.headings.into(),
                minor_latin: self.text.into(),
            },
        }
    }
}

impl AppController {
    pub(crate) fn use_ready_theme(&mut self, name: &str) {
        if let Some(ready) = THEMES.iter().find(|t| t.name == name) {
            self.use_theme(ready.theme());
        }
    }

    /// Gives the document the colours and fonts of a theme in one step.
    fn use_theme(&mut self, theme: Theme) {
        let mut ops = Vec::new();
        // Text without a font of its own follows the theme only if the styles say so.
        for id in ["Normal", "Title"].into_iter().chain(HEADINGS) {
            let Some(style) = self.doc.styles.styles.get(id) else {
                continue;
            };
            let slot = if id == "Normal" {
                ThemeFontSlot::MinorAscii
            } else {
                ThemeFontSlot::MajorAscii
            };
            let mut style = style.clone();
            let font = Some(FontRef::Theme(slot));
            if style.rpr.font != font {
                style.rpr.font = font;
                ops.push(DocOp::UpsertStyle {
                    style: Box::new(style),
                });
            }
        }
        let name = theme.name.clone();
        if theme != self.doc.theme {
            ops.push(DocOp::SetTheme { theme });
        }
        if !ops.is_empty() {
            self.commit_tx(Transaction::new("Theme", ops));
        }
        self.say(format!("Theme: {name}"));
    }

    /// Takes the theme out of a theme file or a document.
    pub(crate) fn use_theme_file(&mut self, path: &Path) {
        // Theme files can bring large pictures along.
        const MOST: u64 = 256 * 1024 * 1024;
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or_default();
        let bytes = if size > MOST {
            Err("the file is too large".to_string())
        } else {
            std::fs::read(path).map_err(|e| e.to_string())
        };
        let theme =
            bytes.and_then(|bytes| kata_io::read_theme_bytes(&bytes).map_err(|e| e.to_string()));
        match theme {
            Ok(mut theme) => {
                self.file_browser = None;
                if theme.name.is_empty() {
                    let name = path.file_stem().map(|s| s.to_string_lossy());
                    theme.name = name.unwrap_or_default().into_owned();
                }
                self.use_theme(theme);
            }
            Err(e) => {
                let what = format!("read a theme from {}", crate::files::short_name(path));
                self.refuse_file_because(&what, &e);
            }
        }
    }

    pub(crate) fn write_theme_file(&mut self, path: &Path) -> bool {
        let mut theme = self.doc.theme.clone();
        if let Some(name) = path.file_stem() {
            theme.name = name.to_string_lossy().into_owned();
        }
        let bytes = kata_io::write_theme_bytes(&theme).map_err(|e| e.to_string());
        let written = bytes
            .and_then(|bytes| kata_io::write_whole_file(path, &bytes).map_err(|e| e.to_string()));
        match written {
            Ok(()) => {
                self.say(format!("Saved the theme {}", theme.name));
                true
            }
            Err(e) => {
                let what = format!("save {}", crate::files::short_name(path));
                self.refuse_file_because(&what, &e);
                false
            }
        }
    }
}
