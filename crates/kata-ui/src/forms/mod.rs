//! The dialogs made of fields: what they show and what their OK does.

mod chart;
mod controls;
mod diagram;
mod edit;
mod email;
pub(crate) use email::Sending;
mod embed;
mod envelopes;
mod fields;
mod files;
mod icons;
mod lists;
mod looks;
mod mailings;
mod options;
mod page;
mod proofing;
mod references;
mod review;
mod sheet;
mod sign;
mod sources;
mod styles;
mod table;
mod text;

pub use envelopes::LabelSheet;
pub use files::{LostRequest, LostWork};
pub(crate) use lists::{BULLETS, LIST_DESIGNS, NUMBER_FORMATS};
pub use mailings::{MergeDraft, MergeRule};
pub use options::{Look, OwnGroup, OwnKey, TabSetting};
pub(crate) use options::{all_tabs, entry_named};
pub(crate) use page::PAPERS;
pub(crate) use proofing::ProofState;
pub use sources::SourceDraft;
pub(crate) use text::{draw_line_style, on_off, plain_props};

use kata_layout::{LayoutConfig, LayoutEngine};
use kata_model::{
    BorderStyle, ColorValue, Document, NumLevel, ParagraphProps, RunProps, SectionProps, StyleDef,
    TabStop, TableStyleDef,
};
use kata_primitives::Twip;

use crate::auto_correct::AutoCorrect;
use crate::controller::AppController;
use crate::file_panel::FilePanelMode;
use crate::form::{Form, Input, Key, Sample};
use crate::paint::Paint;
use crate::settings::PageDefaults;
use crate::widgets::UiRect;

/// What the format of a dialog belongs to.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Target {
    #[default]
    Selection,
    /// The style in the dialog below.
    Style,
    /// What the Find dialog below looks for or replaces with.
    Find,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FormKind {
    /// "More Colors"
    Colors(crate::colors::ColorFor),
    Options,
    CustomizeRibbon,
    CustomizeKeyboard,
    Font(Target),
    Paragraph(Target),
    Tabs(Target),
    Borders(Target),
    PageSetup,
    Columns,
    PageBorders,
    Hyphenation,
    Watermark,
    HeaderPosition,
    NewStyle,
    ModifyStyle,
    ManageStyles,
    ApplyStyles,
    StyleInspector,
    DefineBullet,
    DefineNumber,
    DefineList,
    NumberValue,
    PasteSpecial,
    Sort,
    DateTime,
    DropCap,
    AutoCorrect,
    Find,
    SetDefault,
    PhoneticGuide,
    EncloseCharacters,
    InsertTable,
    TableProperties,
    TableBorders,
    SplitCells,
    DeleteCells,
    NewTableStyle,
    ModifyTableStyle,
    Caption,
    NewLabel,
    CrossReference,
    Notes,
    ConvertNotes,
    Contents,
    Figures,
    Index,
    MarkIndex,
    MarkAuthority,
    Authorities,
    Source,
    ManageSources,
    Placeholder,
    EditCitation,
    Field,
    Properties,
    SaveBlock,
    Organizer,
    TrackOptions,
    Compare,
    Combine,
    RestrictEditing,
    AllowedStyles,
    EditingPassword,
    Unprotect,
    EncryptFile,
    Inspect,
    Versions,
    LostWork,
    Template,
    Proofing,
    Thesaurus,
    Envelope,
    EnvelopeOptions,
    Labels,
    LabelOptions,
    PickList,
    NewList,
    ListColumns,
    Recipients,
    SortFilter,
    Duplicates,
    FindRecipient,
    GoToRecipient,
    MatchFields,
    AddressBlock,
    Greeting,
    MergeField,
    MergeRule(MergeRule),
    CheckMerge,
    FinishMerge {
        print: bool,
    },
    Control,
    InsertChart,
    ChartType,
    ChartData,
    ChartOptions,
    InsertDiagram,
    /// The colours of a gradient.
    GradientFill,
    /// Bevel, depth and rotation in space.
    ThreeD,
    Icons,
    DiagramText,
    InsertSheet,
    SheetObject,
    OpenObject,
    /// How to get contacts out of Outlook
    Contacts,
    MergeEmail,
    MailAccount,
    MailReport,
    /// Who is to sign on a line
    Signature,
    Sign,
    Signatures,
    NewCertificate,
}

/// What a dialog works on besides its fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum FormData {
    #[default]
    None,
    Tabs(Vec<TabStop>),
    Style(Box<StyleDef>),
    TableStyle(Box<TableStyleDef>),
    /// A picture of the document, or a new one.
    Picture(String),
    NewPicture(Box<NewPicture>),
    /// Levels of a list and the one that shows.
    Levels(Vec<NumLevel>, usize),
    AutoCorrect(Box<AutoCorrect>),
    /// Formats to find and to replace with.
    Find(Box<(RunProps, RunProps)>),
    Defaults(Box<Defaults>),
    /// Label and number that the dialog for captions shows.
    CaptionStart(String),
    Targets(Vec<crate::commands::RefTarget>),
    Source(Box<SourceDraft>),
    /// Id, name and whether it may be used.
    AllowedStyles(Vec<(String, String, bool)>),
    Files(Vec<std::path::PathBuf>),
    /// Name of the building block that changes.
    Block(String),
    Labels(Box<LabelSheet>),
    Merge(Box<MergeDraft>),
    Control(u32),
    Chart(Box<kata_model::graphic::Chart>),
    Gradient(Box<kata_model::shape::Gradient>),
    Solid(Box<kata_model::shape::Solid>),
    Diagram(Box<kata_model::graphic::Diagram>),
    Object(Box<kata_model::graphic::EmbeddedObject>),
    Signature(Box<kata_model::graphic::SignatureLine>),
    /// The line to sign on, and the files with certificates
    Sign(
        Option<Box<kata_model::graphic::SignatureLine>>,
        Vec<std::path::PathBuf>,
    ),
    Ribbon(Vec<TabSetting>),
    Keys(Vec<OwnKey>),
}

/// Formats that are to become the default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Defaults {
    pub font: Option<RunProps>,
    pub paragraph: Option<ParagraphProps>,
    pub page: Option<PageDefaults>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NewPicture {
    pub bytes: Vec<u8>,
    pub extension: &'static str,
    pub size: (Twip, Twip),
}

pub(crate) const BORDER_STYLES: [(BorderStyle, &str); 5] = [
    (BorderStyle::Single, "Single line"),
    (BorderStyle::Double, "Double line"),
    (BorderStyle::Dashed, "Dashes"),
    (BorderStyle::Dotted, "Dots"),
    (BorderStyle::Thick, "Thick line"),
];

/// Widths of lines in eighths of a point.
pub(crate) const LINE_WIDTHS: [u16; 9] = [2, 4, 6, 8, 12, 18, 24, 36, 48];

pub(crate) fn line_width_names() -> impl Iterator<Item = String> {
    LINE_WIDTHS
        .iter()
        .map(|w| format!("{} pt", f32::from(*w) / 8.0))
}

/// The entry that all items agree on.
pub(crate) fn same<T, V: PartialEq>(items: &[T], get: impl Fn(&T) -> V) -> Option<V> {
    let mut values = items.iter().map(get);
    let first = values.next()?;
    values.all(|v| v == first).then_some(first)
}

pub(crate) fn place<T: PartialEq>(items: impl IntoIterator<Item = T>, wanted: &T) -> Option<usize> {
    items.into_iter().position(|i| i == *wanted)
}

pub(crate) fn twips(v: Twip) -> f64 {
    f64::from(v.0)
}

pub(crate) fn to_twips(v: f64) -> Twip {
    Twip(v.round() as i32)
}

pub(crate) fn plain_color(color: kata_primitives::Color) -> Option<ColorValue> {
    (color != kata_primitives::Color::BLACK).then_some(ColorValue::Rgb(color))
}

impl AppController {
    pub fn open_form(&mut self, kind: FormKind) {
        if matches!(
            kind,
            FormKind::AddressBlock
                | FormKind::Greeting
                | FormKind::MergeField
                | FormKind::MergeRule(_)
        ) {
            // They show the columns of the list if there is one.
            let _ = self.load_recipients();
        }
        let kind = match kind {
            FormKind::Borders(Target::Selection) if self.cell_block().is_some() => {
                FormKind::TableBorders
            }
            kind => kind,
        };
        let form = match kind {
            FormKind::Font(target) => self.font_form(target),
            FormKind::Paragraph(target) => self.paragraph_form(target),
            FormKind::Tabs(target) => self.tabs_form(target),
            FormKind::Borders(target) => self.borders_form(target),
            FormKind::PageSetup => self.page_form(),
            FormKind::Columns => self.columns_form(),
            FormKind::PageBorders => self.page_borders_form(),
            FormKind::Hyphenation => self.hyphenation_form(),
            FormKind::Watermark => self.watermark_form(),
            FormKind::HeaderPosition => self.header_position_form(),
            FormKind::NewStyle => self.new_style_form(),
            FormKind::ModifyStyle => self.modify_style_form(),
            FormKind::ManageStyles => self.manage_styles_form(),
            FormKind::ApplyStyles => self.apply_styles_form(),
            FormKind::StyleInspector => self.inspector_form(),
            FormKind::DefineBullet => self.bullet_form(),
            FormKind::DefineNumber => self.number_form(),
            FormKind::DefineList => self.multilevel_form(),
            FormKind::NumberValue => self.number_value_form(),
            FormKind::PasteSpecial => self.paste_form(),
            FormKind::Sort => self.sort_form(),
            FormKind::DateTime => Self::date_form(),
            FormKind::DropCap => self.drop_cap_form(),
            FormKind::AutoCorrect => self.auto_correct_form(),
            FormKind::Find => self.find_form(),
            FormKind::SetDefault => self.default_form(),
            FormKind::PhoneticGuide => self.reading_form(),
            FormKind::EncloseCharacters => self.enclose_form(),
            FormKind::InsertTable => Self::insert_table_form(),
            FormKind::Caption => self.caption_form(),
            FormKind::NewLabel => Self::new_label_form(),
            FormKind::CrossReference => self.reference_form(),
            FormKind::Notes => self.notes_form(),
            FormKind::ConvertNotes => self.convert_notes_form(),
            FormKind::Contents => self.contents_form(),
            FormKind::Figures => self.figures_form(),
            FormKind::Index => self.index_form(),
            FormKind::MarkIndex => self.index_mark_form(),
            FormKind::MarkAuthority => self.authority_mark_form(),
            FormKind::Authorities => self.authorities_form(),
            FormKind::Source => Self::source_form(SourceDraft {
                cite: true,
                ..SourceDraft::default()
            }),
            FormKind::ManageSources => self.manager_form(),
            FormKind::Placeholder => self.placeholder_form(),
            FormKind::Field => Self::field_form(),
            FormKind::Properties => self.properties_form(),
            FormKind::Organizer => self.organizer_form(),
            FormKind::TrackOptions => self.track_form(),
            FormKind::Compare => self.compare_form(false),
            FormKind::Combine => self.compare_form(true),
            FormKind::RestrictEditing => self.restrict_form(),
            FormKind::Colors(what) => self.colors_form(what),
            FormKind::Options => self.options_form(),
            FormKind::CustomizeRibbon => self.ribbon_form(),
            FormKind::CustomizeKeyboard => self.keyboard_form(),
            FormKind::AllowedStyles => self.styles_allowed_form(),
            FormKind::Inspect => self.inspect_form(),
            FormKind::Versions => self.versions_form(),
            FormKind::LostWork => self.lost_form(),
            FormKind::Template => self.template_form(),
            FormKind::Proofing => self.proofing_form(),
            FormKind::Thesaurus => self.thesaurus_form(),
            FormKind::Envelope => self.envelope_form(),
            FormKind::EnvelopeOptions => self.envelope_options_form(),
            FormKind::Labels => self.labels_form(),
            FormKind::LabelOptions => self.label_options_form(),
            FormKind::PickList => self.pick_list_form(),
            FormKind::NewList => self.list_form(false),
            FormKind::ListColumns => self.list_columns_form(),
            FormKind::SortFilter => self.sort_filter_form(),
            FormKind::Duplicates => self.duplicates_form(),
            FormKind::MergeField => self.merge_field_form(),
            FormKind::MergeRule(rule) => self.rule_form(rule),
            // These need a list, unless the document does not name one yet.
            FormKind::AddressBlock => Self::address_form(),
            FormKind::Greeting => Self::greeting_form(),
            FormKind::Recipients
            | FormKind::MatchFields
            | FormKind::FindRecipient
            | FormKind::GoToRecipient
            | FormKind::CheckMerge
            | FormKind::MergeEmail
            | FormKind::FinishMerge { .. } => {
                if !self.has_recipients() {
                    return;
                }
                match kind {
                    FormKind::Recipients => self.recipients_form(),
                    FormKind::MatchFields => self.match_form(),
                    FormKind::FindRecipient => self.find_recipient_form(),
                    FormKind::GoToRecipient => self.go_to_recipient_form(),
                    FormKind::FinishMerge { print } => self.finish_form(print),
                    FormKind::MergeEmail => self.email_form(),
                    _ => self.check_merge_form(),
                }
            }
            FormKind::EditingPassword | FormKind::Unprotect | FormKind::EncryptFile => {
                self.password_form(kind)
            }
            _ => {
                let form = match kind {
                    FormKind::TableProperties => self.table_properties_form(),
                    FormKind::TableBorders => self.table_borders_form(),
                    FormKind::SplitCells => self.split_cells_form(),
                    FormKind::DeleteCells => self.delete_cells_form(),
                    FormKind::NewTableStyle => self.table_style_form(true),
                    FormKind::ModifyTableStyle => self.table_style_form(false),
                    FormKind::EditCitation => self.citation_form(),
                    FormKind::SaveBlock => self.save_block_form(),
                    FormKind::Control => self.control_form(),
                    FormKind::InsertChart => self.chart_type_form(true),
                    FormKind::ChartType => self.chart_type_form(false),
                    FormKind::ChartData => self.chart_data_form(),
                    FormKind::ChartOptions => self.chart_options_form(),
                    FormKind::InsertDiagram => Some(Self::diagram_form()),
                    FormKind::GradientFill => self.gradient_form(),
                    FormKind::ThreeD => self.solid_form(),
                    FormKind::Icons => Some(Self::icons_form()),
                    FormKind::DiagramText => self.diagram_text_form(),
                    FormKind::InsertSheet => self.sheet_form(true),
                    FormKind::SheetObject => self.sheet_form(false),
                    FormKind::OpenObject => self.open_object_form(),
                    FormKind::Signature => Some(self.signature_form()),
                    FormKind::Contacts => Some(Self::contacts_form()),
                    FormKind::MailAccount => Some(self.account_form()),
                    FormKind::MailReport => Some(self.mail_report_form()),
                    FormKind::Sign => self.sign_form(),
                    FormKind::Signatures => self.signatures_form(),
                    FormKind::NewCertificate => Some(self.new_certificate_form()),
                    _ => None,
                };
                let Some(form) = form else {
                    return;
                };
                form
            }
        };
        self.show_form(form);
        self.refresh_form();
    }

    /// Something in the open dialog changed.
    pub(crate) fn form_changed(&mut self, key: Key) {
        let Some(mut form) = self.form.take() else {
            return;
        };
        form.error = None;
        match form.kind {
            FormKind::Font(_) => self.font_form_changed(&mut form, key),
            FormKind::Paragraph(_) => Self::paragraph_form_changed(&mut form, key),
            FormKind::Tabs(_) => Self::tabs_form_changed(&mut form, key),
            FormKind::Borders(_) => Self::borders_form_changed(&mut form, key),
            // Its "to" names the pages, not text or paragraph.
            FormKind::PageBorders if key != "to" => Self::borders_form_changed(&mut form, key),
            FormKind::PageSetup => Self::page_form_changed(&mut form, key),
            FormKind::Watermark => Self::watermark_form_changed(&mut form, key),
            FormKind::NewStyle | FormKind::ModifyStyle => self.style_form_changed(&mut form, key),
            FormKind::ManageStyles => self.manage_form_changed(&mut form, key),
            FormKind::ApplyStyles => self.apply_styles_changed(&mut form, key),
            FormKind::DefineBullet => Self::bullet_form_changed(&mut form, key),
            FormKind::DefineList => self.multilevel_changed(&mut form, key),
            FormKind::NumberValue => self.number_value_changed(&mut form),
            FormKind::AutoCorrect => Self::auto_correct_changed(&mut form, key),
            FormKind::TableProperties => Self::table_properties_changed(&mut form, key),
            FormKind::TableBorders => Self::table_borders_changed(&mut form, key),
            FormKind::NewTableStyle | FormKind::ModifyTableStyle => {
                self.table_style_changed(&mut form, key);
            }
            FormKind::Caption => self.caption_form_changed(&mut form, key),
            FormKind::CrossReference => self.reference_form_changed(&mut form, key),
            FormKind::Notes => self.notes_form_changed(&mut form, key),
            FormKind::Index => {
                let right = form.is_on("right");
                form.enable("leader", right);
            }
            FormKind::Contents | FormKind::Figures => {
                let pages = form.is_on("pages");
                form.enable("right", pages);
                let right = pages && form.is_on("right");
                form.enable("leader", right);
            }
            FormKind::MarkIndex => Self::index_mark_changed(&mut form),
            FormKind::Source => Self::source_form_changed(&mut form, key),
            FormKind::ManageSources => self.manager_changed(&mut form, key),
            FormKind::Field => Self::field_form_changed(&mut form, key),
            FormKind::Organizer => self.sync_organizer(&mut form, None),
            FormKind::RestrictEditing => Self::restrict_changed(&mut form),
            FormKind::Colors(_) => Self::colors_form_changed(&mut form, key),
            FormKind::CustomizeRibbon => Self::ribbon_form_changed(&mut form, key),
            FormKind::CustomizeKeyboard => Self::keyboard_form_changed(&mut form, key),
            FormKind::Versions => self.versions_changed(&form, key),
            FormKind::Template => Self::template_changed(&mut form, key),
            FormKind::Proofing => self.proofing_changed(&mut form, key),
            FormKind::Thesaurus => self.thesaurus_changed(&mut form, key),
            FormKind::Labels => self.labels_changed(&mut form, key),
            FormKind::LabelOptions => Self::label_options_changed(&mut form, key),
            FormKind::InsertChart | FormKind::ChartType => Self::chart_type_changed(&mut form, key),
            FormKind::ChartOptions => Self::chart_options_changed(&mut form, key),
            FormKind::InsertDiagram => Self::diagram_changed(&mut form, key),
            FormKind::GradientFill => Self::gradient_changed(&mut form, key),
            FormKind::ThreeD => Self::solid_changed(&mut form, key),
            FormKind::Icons => Self::icons_changed(&mut form, key),
            FormKind::InsertSheet | FormKind::SheetObject => {
                self.sheet_form_changed(&mut form, key);
            }
            FormKind::Recipients | FormKind::Duplicates => Self::recipients_changed(&mut form),
            FormKind::MergeField => self.merge_field_changed(&mut form, key),
            FormKind::FinishMerge { .. } => Self::finish_changed(&mut form, key),
            FormKind::MergeEmail => Self::email_changed(&mut form, key),
            FormKind::MailAccount => Self::account_changed(&mut form, key),
            _ => {}
        }
        self.form = Some(form);
        self.refresh_form();
    }

    /// Draws the preview of the open dialog again.
    pub(crate) fn refresh_form(&mut self) {
        let Some(form) = self.form.take() else {
            return;
        };
        let room = form.parts.iter().find_map(|p| match p.input {
            Input::Preview(high) => Some((form.preview_width(p.span), high)),
            _ => None,
        });
        let picture = room.and_then(|room| match form.kind {
            FormKind::Font(target) => self.font_sample(&form, target, room),
            FormKind::Paragraph(target) => self.paragraph_sample(&form, target, room),
            FormKind::NewStyle | FormKind::ModifyStyle => self.style_sample(&form, room),
            FormKind::ManageStyles => self.manage_sample(&form, room),
            FormKind::DefineBullet | FormKind::DefineNumber | FormKind::DefineList => {
                self.list_sample(&form, room)
            }
            FormKind::NewTableStyle | FormKind::ModifyTableStyle => {
                self.table_style_sample(&form, room)
            }
            FormKind::Contents | FormKind::Figures | FormKind::Index | FormKind::Authorities => {
                self.list_form_sample(&form, room)
            }
            FormKind::Organizer => self.organizer_sample(&form, room),
            FormKind::AddressBlock | FormKind::Greeting => self.merge_sample(&form, room),
            FormKind::InsertChart
            | FormKind::ChartType
            | FormKind::ChartData
            | FormKind::ChartOptions => self.chart_sample(&form, room),
            FormKind::InsertDiagram | FormKind::DiagramText => self.diagram_sample(&form, room),
            FormKind::GradientFill | FormKind::ThreeD => self.looks_sample(&form, room),
            FormKind::Icons => self.icon_sample(&form, room),
            FormKind::Signature => Some(self.signature_sample(&form, room)),
            FormKind::Sign => self.sign_sample(&form, room),
            _ => None,
        });
        self.form = Some(Form { picture, ..form });
    }

    pub(crate) fn form_double_click(&mut self, key: Key) {
        let kind = self.form.as_ref().map(|f| f.kind);
        let submits = match kind {
            Some(FormKind::Font(_)) => matches!(key, "fonts" | "sizes"),
            Some(FormKind::ApplyStyles) => key == "styles",
            Some(FormKind::PasteSpecial) => key == "as",
            Some(FormKind::DateTime) => key == "format",
            Some(FormKind::DeleteCells | FormKind::ConvertNotes) => key == "how",
            Some(FormKind::CrossReference) => key == "items",
            Some(FormKind::Field) => key == "names",
            Some(FormKind::Organizer) => key == "blocks",
            Some(FormKind::Proofing) => key == "better",
            Some(FormKind::Thesaurus) => key == "words",
            Some(FormKind::LostWork) => key == "work",
            Some(FormKind::PickList) => key == "lists",
            Some(FormKind::InsertChart | FormKind::ChartType) => key == "type",
            Some(FormKind::InsertDiagram) => key == "layout",
            Some(FormKind::MergeField) => key == "fields",
            _ => false,
        };
        if submits {
            self.submit_form();
        } else if kind == Some(FormKind::AllowedStyles) {
            self.press_form_button("turn");
        } else if kind == Some(FormKind::ManageStyles) && key == "styles" {
            self.press_in_manage_form("modify");
        } else if kind == Some(FormKind::ManageSources) {
            self.press_in_manager("edit");
        }
    }

    pub(crate) fn press_form_button(&mut self, key: Key) {
        let kind = self.form.as_ref().map(|f| f.kind);
        if key == "default" {
            self.open_form(FormKind::SetDefault);
            return;
        }
        match kind {
            Some(FormKind::NewStyle | FormKind::ModifyStyle) => {
                self.press_in_style_form(key);
                return;
            }
            Some(FormKind::ManageStyles) => {
                self.press_in_manage_form(key);
                self.refresh_form();
                return;
            }
            Some(FormKind::StyleInspector) => {
                self.press_in_inspector(key);
                return;
            }
            Some(FormKind::ApplyStyles) => {
                let name = self
                    .form
                    .as_ref()
                    .map(|f| f.text_of("name").trim().to_string());
                let mut all = self.style_list(true).into_iter();
                self.style_target = all
                    .find(|(_, n)| Some(n) == name.as_ref())
                    .map(|(id, _)| id);
                self.open_form(FormKind::ModifyStyle);
                return;
            }
            Some(FormKind::Find) => {
                self.press_in_find(key);
                return;
            }
            Some(FormKind::Compare | FormKind::Combine) => {
                self.press_in_compare(key);
                return;
            }
            Some(FormKind::Options) => {
                self.press_in_options(key);
                return;
            }
            Some(FormKind::RestrictEditing) => {
                self.press_in_restrict(key);
                return;
            }
            Some(FormKind::Versions) => {
                self.press_in_versions(key);
                return;
            }
            Some(FormKind::LostWork) => {
                self.delete_lost_work();
                return;
            }
            Some(FormKind::Template) => {
                self.press_in_template();
                return;
            }
            Some(FormKind::Proofing) => {
                self.press_in_proofing(key);
                return;
            }
            Some(FormKind::Envelope) => {
                self.print_envelope();
                return;
            }
            Some(FormKind::Labels) if key == "print" => {
                self.print_labels();
                return;
            }
            Some(FormKind::Labels) => {
                let form = self.label_options_form();
                self.show_form(form);
                return;
            }
            Some(FormKind::NewList) => {
                self.press_in_list(key);
                return;
            }
            Some(FormKind::ListColumns) => {
                self.press_in_list_columns(key);
                return;
            }
            Some(FormKind::MergeEmail) => {
                self.open_form(FormKind::MailAccount);
                return;
            }
            Some(FormKind::Sign) => {
                self.press_in_sign_form(key);
                return;
            }
            Some(FormKind::Signatures) => {
                self.press_in_signatures(key);
                return;
            }
            Some(FormKind::Recipients) => {
                self.press_in_recipients(key);
                return;
            }
            Some(FormKind::Control) => {
                self.press_in_control_form(key);
                return;
            }
            Some(FormKind::AddressBlock | FormKind::Greeting | FormKind::MergeField) => {
                self.open_form(FormKind::MatchFields);
                return;
            }
            Some(kind) if self.press_in_reference_form(kind, key) => {
                self.refresh_form();
                return;
            }
            _ => {}
        }
        let Some(mut form) = self.form.take() else {
            return;
        };
        match form.kind {
            FormKind::DefineList => self.press_in_multilevel(&mut form),
            FormKind::SortFilter => Self::press_in_sort_filter(&mut form, key),
            FormKind::ChartData => Self::press_in_chart_data(&mut form, key),
            FormKind::DiagramText => Self::press_in_diagram_text(&mut form, key),
            FormKind::GradientFill => self.press_in_gradient(&mut form, key),
            FormKind::InsertSheet | FormKind::SheetObject => Self::press_in_sheet(&mut form, key),
            FormKind::AutoCorrect => Self::press_in_auto_correct(&mut form, key),
            FormKind::CustomizeRibbon => Self::press_in_ribbon(&mut form, key),
            FormKind::CustomizeKeyboard => Self::press_in_keyboard(&mut form, key),
            FormKind::Tabs(_) => Self::press_in_tabs(&mut form, key),
            FormKind::AllowedStyles => Self::press_in_allowed(&mut form, key),
            FormKind::Thesaurus => self.press_in_thesaurus(&mut form),
            FormKind::Watermark => {
                self.form = Some(form);
                self.open_builtin_file_browser(FilePanelMode::WatermarkPicture, "");
                return;
            }
            FormKind::Paragraph(target) if key == "tabs" => {
                self.form = Some(form);
                self.open_form(FormKind::Tabs(target));
                return;
            }
            _ => {}
        }
        self.form = Some(form);
        self.refresh_form();
    }

    /// Does what the dialog is for, or says why that does not work.
    pub(crate) fn apply_form(&mut self, form: &mut Form) -> Result<(), String> {
        match form.kind {
            FormKind::Font(target) => self.apply_font_form(form, target),
            FormKind::Paragraph(target) => {
                self.apply_paragraph_form(form, target);
                Ok(())
            }
            FormKind::Tabs(target) => self.apply_tabs_form(form, target),
            FormKind::Borders(target) => {
                self.apply_borders_form(form, target);
                Ok(())
            }
            FormKind::PageSetup => self.apply_page_form(form),
            FormKind::Columns => self.apply_columns_form(form),
            FormKind::Watermark => self.apply_watermark_form(form),
            FormKind::PageBorders => {
                self.apply_page_borders_form(form);
                Ok(())
            }
            FormKind::Hyphenation => {
                self.apply_hyphenation_form(form);
                Ok(())
            }
            FormKind::HeaderPosition => {
                self.apply_header_position_form(form);
                Ok(())
            }
            FormKind::NewStyle => self.apply_style_form(form, true),
            FormKind::ModifyStyle => self.apply_style_form(form, false),
            FormKind::ApplyStyles => self.apply_styles_ok(form),
            FormKind::DefineBullet | FormKind::DefineNumber => self.apply_single_level(form),
            FormKind::DefineList => self.apply_multilevel(form),
            FormKind::NumberValue => self.apply_number_value(form),
            FormKind::Sort => self.apply_sort_form(form),
            FormKind::DropCap => self.apply_drop_cap_form(form),
            FormKind::PhoneticGuide => self.apply_reading_form(form),
            FormKind::EncloseCharacters => self.apply_enclose_form(form),
            // Everything there works at once.
            FormKind::ManageStyles
            | FormKind::StyleInspector
            | FormKind::Find
            | FormKind::ManageSources
            | FormKind::ListColumns
            | FormKind::Signatures
            | FormKind::MailReport
            | FormKind::CheckMerge => Ok(()),
            FormKind::PasteSpecial => {
                self.apply_paste_form(form);
                Ok(())
            }
            FormKind::DateTime => {
                self.apply_date_form(form);
                Ok(())
            }
            FormKind::AutoCorrect => {
                self.apply_auto_correct(form);
                Ok(())
            }
            FormKind::SetDefault => {
                self.apply_defaults(form);
                Ok(())
            }
            FormKind::InsertTable => {
                self.apply_insert_table(form);
                Ok(())
            }
            FormKind::TableProperties => {
                self.apply_table_properties(form);
                Ok(())
            }
            FormKind::TableBorders => {
                self.apply_table_borders(form);
                Ok(())
            }
            FormKind::SplitCells => self.apply_split_cells(form),
            FormKind::DeleteCells => {
                self.apply_delete_cells(form);
                Ok(())
            }
            FormKind::NewTableStyle => self.apply_table_style_form(form, true),
            FormKind::ModifyTableStyle => self.apply_table_style_form(form, false),
            FormKind::NewLabel => self.apply_new_label(form),
            FormKind::Contacts => {
                let mode = FilePanelMode::LoadMailData;
                self.open_builtin_file_browser(mode, "");
                Ok(())
            }
            FormKind::MergeEmail => self.apply_email(form),
            FormKind::MailAccount => self.apply_account(form),
            FormKind::Sign => self.apply_sign_form(form),
            FormKind::NewCertificate => self.apply_new_certificate(form),
            FormKind::CrossReference => self.apply_reference_form(form),
            FormKind::Contents => self.apply_contents_form(form),
            FormKind::MarkIndex => self.apply_index_mark(form),
            FormKind::MarkAuthority => self.apply_authority_mark(form),
            FormKind::Authorities => self.apply_authorities_form(form),
            FormKind::Source => self.apply_source_form(form),
            FormKind::Placeholder => self.apply_placeholder(form),
            FormKind::Field => self.apply_field_form(form),
            FormKind::SaveBlock => self.apply_block_form(form),
            FormKind::Organizer => self.apply_organizer(form),
            FormKind::TrackOptions => self.apply_track_form(form),
            FormKind::Compare => self.apply_compare(form, false),
            FormKind::Combine => self.apply_compare(form, true),
            FormKind::RestrictEditing => self.apply_restrict_form(form),
            FormKind::Colors(what) => self.apply_colors(form, what),
            FormKind::Options => self.apply_options(form),
            FormKind::CustomizeRibbon => self.apply_ribbon(form),
            FormKind::CustomizeKeyboard => {
                self.apply_keyboard(form);
                Ok(())
            }
            FormKind::Inspect => self.apply_inspect_form(form),
            FormKind::Versions => self.apply_versions_form(form),
            FormKind::LostWork => self.apply_lost_form(form),
            FormKind::Template => self.apply_template(form),
            FormKind::Proofing => self.apply_proofing(form),
            FormKind::Thesaurus => self.apply_thesaurus(form),
            FormKind::EditingPassword | FormKind::Unprotect | FormKind::EncryptFile => {
                self.apply_password_form(form)
            }
            FormKind::AllowedStyles => {
                self.apply_allowed(form);
                Ok(())
            }
            FormKind::Caption => {
                self.apply_caption_form(form);
                Ok(())
            }
            FormKind::Notes => {
                self.apply_notes_form(form);
                Ok(())
            }
            FormKind::ConvertNotes => {
                self.apply_convert_notes(form);
                Ok(())
            }
            FormKind::Figures => {
                self.apply_figures_form(form);
                Ok(())
            }
            FormKind::Index => {
                self.apply_index_form(form);
                Ok(())
            }
            FormKind::EditCitation => {
                self.apply_citation_form(form);
                Ok(())
            }
            FormKind::Properties => {
                self.apply_properties(form);
                Ok(())
            }
            FormKind::Envelope => self.apply_envelope(form),
            FormKind::EnvelopeOptions => self.apply_envelope_options(form),
            FormKind::Control => self.apply_control_form(form),
            FormKind::InsertChart | FormKind::ChartType => {
                self.apply_chart_type(form);
                Ok(())
            }
            FormKind::ChartData => self.apply_chart_data(form),
            FormKind::ChartOptions => self.apply_chart_options(form),
            FormKind::InsertDiagram => {
                self.insert_diagram(form);
                Ok(())
            }
            FormKind::DiagramText => {
                self.apply_diagram_text(form);
                Ok(())
            }
            FormKind::InsertSheet | FormKind::SheetObject => self.apply_sheet_form(form),
            FormKind::OpenObject => self.lend_object(),
            FormKind::GradientFill => {
                self.apply_gradient(form);
                Ok(())
            }
            FormKind::ThreeD => {
                self.apply_solid(form);
                Ok(())
            }
            FormKind::Icons => self.apply_icon(form),
            FormKind::Signature => {
                self.apply_signature(form);
                Ok(())
            }
            FormKind::Labels => self.apply_labels(form),
            FormKind::LabelOptions => self.apply_label_options(form),
            FormKind::NewList => self.apply_list_form(form),
            FormKind::FindRecipient => self.apply_find_recipient(form),
            FormKind::AddressBlock => self.apply_address(form),
            FormKind::MergeField => self.apply_merge_field(form),
            FormKind::MergeRule(rule) => self.apply_rule(form, rule),
            FormKind::FinishMerge { print } => self.apply_finish(form, print),
            FormKind::PickList => {
                self.apply_pick_list(form);
                Ok(())
            }
            FormKind::Recipients => {
                self.apply_recipients(form);
                Ok(())
            }
            FormKind::SortFilter => {
                self.apply_sort_filter(form);
                Ok(())
            }
            FormKind::Duplicates => {
                self.apply_duplicates(form);
                Ok(())
            }
            FormKind::GoToRecipient => {
                let at = form.number_of("at").unwrap_or(1.0).round().max(1.0) as usize;
                self.go_to_recipient(at - 1);
                Ok(())
            }
            FormKind::MatchFields => {
                self.apply_match(form);
                Ok(())
            }
            FormKind::Greeting => {
                self.apply_greeting(form);
                Ok(())
            }
        }
    }

    /// Buttons of the dialogs for references. Says whether the dialog is one of them.
    fn press_in_reference_form(&mut self, kind: FormKind, key: Key) -> bool {
        match (kind, key) {
            (FormKind::Caption, _) => self.press_in_caption(key),
            (FormKind::Notes, _) => self.press_in_notes(key),
            (FormKind::MarkIndex | FormKind::MarkAuthority, "all") => self.press_mark_all(),
            (FormKind::MarkAuthority, _) => self.next_citation_text(),
            (FormKind::Index, _) => {
                self.close_form();
                self.open_form(FormKind::MarkIndex);
            }
            (FormKind::Authorities, _) => {
                self.close_form();
                self.open_form(FormKind::MarkAuthority);
            }
            (FormKind::ManageSources, _) => self.press_in_manager(key),
            (FormKind::EditCitation, _) => self.press_in_citation(key),
            (FormKind::Organizer, _) => self.press_in_organizer(key),
            _ => return false,
        }
        true
    }

    /// Draws previews that are not a piece of a page.
    pub(crate) fn draw_form_picture(&self, p: &mut Paint<'_>, form: &Form, _key: Key, r: UiRect) {
        match form.kind {
            FormKind::Borders(_) => self.draw_border_preview(p, form, r),
            FormKind::PageSetup => self.draw_page_preview(p, form, r),
            FormKind::PageBorders => self.draw_page_border_preview(p, form, r),
            FormKind::TableBorders => self.draw_table_border_preview(p, form, r),
            FormKind::Envelope
            | FormKind::EnvelopeOptions
            | FormKind::Labels
            | FormKind::LabelOptions => Self::draw_mail_piece(p, form, r),
            _ => {}
        }
    }

    /// The style of the dialog below, or of the open one.
    pub(crate) fn style_in_form(&mut self) -> Option<&mut StyleDef> {
        let below = self.forms_below.iter_mut().rev();
        self.form
            .iter_mut()
            .chain(below)
            .find_map(|f| match &mut f.data {
                FormData::Style(style) => Some(style.as_mut()),
                _ => None,
            })
    }

    /// An empty document that looks like the open one.
    pub(crate) fn sample_document(&self) -> Document {
        let mut doc = Document::new_empty();
        doc.styles = self.doc.styles.clone();
        doc.theme = self.doc.theme.clone();
        doc.numbering = self.doc.numbering.clone();
        doc.settings = self.doc.settings.clone();
        doc.settings.page_color = None;
        (doc.settings.protection, doc.settings.is_final) = (None, false);
        doc
    }

    /// Lays a small document out as the picture of a preview. `zoom` is one for true size.
    pub(crate) fn sample(
        &self,
        mut doc: Document,
        (width, height): (f32, f32),
        zoom: f32,
        edit: impl FnOnce(&mut SectionProps),
    ) -> Option<Sample> {
        let twips = |px: f32| Twip((px * 15.0 / zoom) as i32);
        let props = &mut doc.sections.first_mut()?.props;
        *props = SectionProps {
            page_width: twips(width),
            page_height: twips(height),
            margin_top: Twip::ZERO,
            margin_bottom: Twip::ZERO,
            margin_left: Twip(120),
            margin_right: Twip(120),
            header_distance: Twip::ZERO,
            footer_distance: Twip::ZERO,
            ..SectionProps::default()
        };
        edit(props);
        doc.mark_all_dirty();
        let fonts = self.layout_engine.fonts_arc();
        let mut engine = LayoutEngine::new(fonts, LayoutConfig::default());
        let page = engine.layout_full(&doc).ok()?.pages.into_iter().next()?;
        Some(Sample {
            commands: page.display_list.commands.clone(),
            dpi: 96.0 * zoom,
        })
    }
}
