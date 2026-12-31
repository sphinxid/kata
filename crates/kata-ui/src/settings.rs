//! What Kata remembers for the user between documents: the format of new ones and `AutoCorrect`.

use std::path::{Path, PathBuf};

use kata_model::{Document, Orientation, ParagraphProps, RunProps, SectionProps, StyleDef, Theme};
use kata_primitives::Twip;
use serde::{Deserialize, Serialize};

use crate::auto_correct::AutoCorrect;

/// The page of new documents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageDefaults {
    size: (Twip, Twip),
    landscape: bool,
    /// Top, bottom, left, right, gutter, header and footer.
    margins: [Twip; 7],
}

impl PageDefaults {
    pub fn of(props: &SectionProps) -> Self {
        Self {
            size: (props.page_width, props.page_height),
            landscape: props.orientation == Orientation::Landscape,
            margins: [
                props.margin_top,
                props.margin_bottom,
                props.margin_left,
                props.margin_right,
                props.gutter,
                props.header_distance,
                props.footer_distance,
            ],
        }
    }

    pub(crate) fn apply(&self, props: &mut SectionProps) {
        (props.page_width, props.page_height) = self.size;
        props.orientation = if self.landscape {
            Orientation::Landscape
        } else {
            Orientation::Portrait
        };
        [
            props.margin_top,
            props.margin_bottom,
            props.margin_left,
            props.margin_right,
            props.gutter,
            props.header_distance,
            props.footer_distance,
        ] = self.margins;
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserSettings {
    /// Changes to the style Normal of new documents.
    pub font: RunProps,
    pub paragraph: ParagraphProps,
    pub page: Option<PageDefaults>,
    /// Styles that new documents have besides the built-in ones.
    pub styles: Vec<StyleDef>,
    pub theme: Option<Theme>,
    pub auto_correct: AutoCorrect,
    /// Labels of captions besides Figure, Table and Equation.
    pub caption_labels: Vec<String>,
    /// Sources that can be cited in any document.
    pub sources: Vec<kata_model::Source>,
    /// Quick Parts and `AutoText`.
    pub blocks: Vec<BuildingBlock>,
    /// How tracked changes look.
    pub change_view: kata_model::ChangeView,
    /// Name on changes and comments; empty for the usual one.
    pub user_name: String,
    /// The return address on envelopes
    pub address: String,
    /// The envelope and the sheet of labels that were used last
    pub envelope: usize,
    pub labels: String,
    /// Saves a changed document by itself.
    pub auto_save: bool,
    /// Does not keep a copy each time a document is saved.
    pub forget_versions: bool,
    /// The dialog for spelling leaves grammar out.
    pub skip_grammar: bool,
    /// Words that the user added to the dictionary.
    pub own_words: Vec<String>,
    /// Pens of the Draw tab. None are the usual ones.
    pub pens: Vec<kata_model::graphic::InkPen>,
    pub reading: crate::reading::ReadingOptions,
    pub colors: crate::colors::ColorMemory,
    pub look: crate::forms::Look,
    /// Tabs of the ribbon in their order; empty for the usual ones.
    pub ribbon: Vec<crate::forms::TabSetting>,
    pub keys: Vec<crate::forms::OwnKey>,
    /// For sending messages. The password is never kept.
    pub mail_account: kata_io::MailAccount,
    /// Files with certificates to sign with, the last used first.
    pub certificates: Vec<PathBuf>,
    /// The digits that numbers are shown with.
    pub numerals: kata_model::Numerals,
}

/// Text that the user keeps to insert it again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BuildingBlock {
    pub name: String,
    pub gallery: String,
    pub category: String,
    pub about: String,
    pub content: kata_io::ClipboardBundle,
}

impl UserSettings {
    pub fn default_path() -> Option<PathBuf> {
        kata_layout::kata_data_dir().map(|dir| dir.join("settings.json"))
    }

    /// Settings that cannot be read count as not there.
    pub fn load(path: &Path) -> Self {
        let text = std::fs::read_to_string(path).ok();
        text.and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let text = serde_json::to_string_pretty(self)?;
        // Written next to it first, so that a full disk does not cost the old settings.
        let new = path.with_extension("json.new");
        std::fs::write(&new, text)?;
        std::fs::rename(&new, path)
    }

    pub(crate) fn keep_style(&mut self, style: StyleDef) {
        self.styles.retain(|s| s.id != style.id);
        self.styles.push(style);
    }

    pub(crate) fn keep_source(&mut self, source: kata_model::Source) {
        if source.is_placeholder() {
            return;
        }
        match self.sources.iter_mut().find(|s| s.tag == source.tag) {
            Some(old) => *old = source,
            None => self.sources.push(source),
        }
    }

    /// Gives a new document the user's formats.
    pub fn apply_to(&self, doc: &mut Document) {
        if let Some(theme) = &self.theme {
            doc.theme = theme.clone();
        }
        for style in &self.styles {
            doc.styles.styles.insert(style.id.clone(), style.clone());
        }
        if let Some(normal) = doc.styles.styles.get_mut("Normal") {
            normal.rpr.apply_delta(&self.font);
            normal.ppr.apply_delta(&self.paragraph);
        }
        if let Some(page) = &self.page {
            for section in &mut doc.sections {
                page.apply(&mut section.props);
            }
        }
        doc.mark_all_dirty();
    }
}
