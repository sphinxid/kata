/// Supported UI & screen-reader locales (`en-US` primary + initial community locales).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Locale {
    #[default]
    EnUs,
    IdId,
    FrFr,
    JaJp,
}

impl Locale {
    pub fn bcp47(self) -> &'static str {
        match self {
            Self::EnUs => "en-US",
            Self::IdId => "id-ID",
            Self::FrFr => "fr-FR",
            Self::JaJp => "ja-JP",
        }
    }

    pub fn from_bcp47(code: &str) -> Self {
        match code.trim().to_ascii_lowercase().as_str() {
            "id" | "id-id" => Self::IdId,
            "fr" | "fr-fr" => Self::FrFr,
            "ja" | "ja-jp" => Self::JaJp,
            _ => Self::EnUs,
        }
    }
}

/// Lightweight Fluent-style message catalog for Ribbon UI & `accesskit` screen-reader labels.
pub struct Translator;

impl Translator {
    pub fn t(locale: Locale, key: &'static str) -> &'static str {
        match (locale, key) {
            // English (US) — canonical fallback
            (Locale::EnUs, "app.title") => "Kata Word Processor",
            (Locale::EnUs, "ribbon.home") => "Home Ribbon",
            (Locale::EnUs, "ribbon.bold") => "Bold (Ctrl+B)",
            (Locale::EnUs, "ribbon.italic") => "Italic (Ctrl+I)",
            (Locale::EnUs, "ribbon.underline") => "Underline (Ctrl+U)",
            (Locale::EnUs, "canvas.label") => "Document Canvas",
            (Locale::EnUs, "status.words") => "Words",

            // Indonesian (`id-ID`)
            (Locale::IdId, "app.title") => "Pengolah Kata Kata",
            (Locale::IdId, "ribbon.home") => "Pita Beranda",
            (Locale::IdId, "ribbon.bold") => "Tebal (Ctrl+B)",
            (Locale::IdId, "ribbon.italic") => "Miring (Ctrl+I)",
            (Locale::IdId, "ribbon.underline") => "Garis Bawah (Ctrl+U)",
            (Locale::IdId, "canvas.label") => "Kanvas Dokumen",
            (Locale::IdId, "status.words") => "Kata",

            // French (`fr-FR`)
            (Locale::FrFr, "app.title") => "Traitement de texte Kata",
            (Locale::FrFr, "ribbon.home") => "Ruban Accueil",
            (Locale::FrFr, "ribbon.bold") => "Gras (Ctrl+B)",
            (Locale::FrFr, "ribbon.italic") => "Italique (Ctrl+I)",
            (Locale::FrFr, "ribbon.underline") => "Souligné (Ctrl+U)",
            (Locale::FrFr, "canvas.label") => "Zone de document",
            (Locale::FrFr, "status.words") => "Mots",

            // Japanese (`ja-JP`)
            (Locale::JaJp, "app.title") => "Kata ワードプロセッサ",
            (Locale::JaJp, "ribbon.home") => "ホーム リボン",
            (Locale::JaJp, "ribbon.bold") => "太字 (Ctrl+B)",
            (Locale::JaJp, "ribbon.italic") => "斜体 (Ctrl+I)",
            (Locale::JaJp, "ribbon.underline") => "下線 (Ctrl+U)",
            (Locale::JaJp, "canvas.label") => "ドキュメント キャンバス",
            (Locale::JaJp, "status.words") => "単語数",

            (_, fallback) => fallback,
        }
    }
}
