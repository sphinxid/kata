use kata_layout::{FontDatabase, FontId};
use kata_model::{Alignment, LineSpacing, Orientation, UnderlineStyle, VerticalAlign};
use kata_primitives::{Color, HalfPt, Line240, NodeId, Twip};
use kata_render::UiDrawCmd;

use crate::controller::{AppController, RibbonCommand, RibbonTab, ViewMode};
use crate::dialogs_extra::draw_extra_modal_content;
use crate::object_geometry::ObjectRef;
use crate::popups::{PALETTE_ROWS, PopupList, draw_scroll_mark};
use crate::theme::{IconKind, WordPalette, draw_icon};
use crate::widgets::{
    ActivePopover, BackstageSection, HitTarget, InlineModalKind, TITLE_BAR_H, UiRect, WidgetAction,
    text_width_px,
};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ModalDialogKind {
    Font,
    Paragraph,
    PageSetup,
    WordCount,
    Shortcuts,
    GoTo,
    Tabs,
    BordersAndShading,
    Bookmark,
    Symbol,
    TableProperties,
    ModifyStyle,
    CustomWatermark,
    SaveChanges,
    FilePassword,
    FontManager,
    /// Why something did not work.
    Problem,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpellMenuTarget {
    pub para: NodeId,
    pub start: usize,
    pub end: usize,
    pub word: String,
    pub suggestions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContextMenuState {
    pub x: f32,
    pub y: f32,
    pub spell_target: Option<SpellMenuTarget>,
    pub in_table: bool,
    pub object: Option<ObjectRef>,
}

#[derive(Clone, Debug)]
pub struct PaletteEntry {
    pub title: &'static str,
    pub category: &'static str,
    pub shortcut: &'static str,
    pub action: WidgetAction,
}

/// Complete registry of Word/Wordcraft commands searchable via "Tell Me" (`Alt+Q`).
pub fn all_palette_commands() -> Vec<PaletteEntry> {
    let mut all = button_commands();
    all.extend(crate::commands::COMMANDS.iter().map(|c| PaletteEntry {
        title: c.title.trim_end(),
        category: c.group,
        shortcut: c.shortcut,
        action: WidgetAction::Word(c.command),
    }));
    all
}

/// Commands that also have a button of their own.
fn button_commands() -> Vec<PaletteEntry> {
    vec![
        PaletteEntry {
            title: "Save Document",
            category: "File",
            shortcut: "Ctrl+S",
            action: WidgetAction::FileSave,
        },
        PaletteEntry {
            title: "Save As...",
            category: "File",
            shortcut: "F12",
            action: WidgetAction::FileSaveAsDialog,
        },
        PaletteEntry {
            title: "Open Document...",
            category: "File",
            shortcut: "Ctrl+O",
            action: WidgetAction::FileOpenDialog,
        },
        PaletteEntry {
            title: "New Blank Document",
            category: "File",
            shortcut: "Ctrl+N",
            action: WidgetAction::BackstageNewTemplate(crate::templates::StarterTemplate::Blank),
        },
        PaletteEntry {
            title: "Export to PDF...",
            category: "File",
            shortcut: "",
            action: WidgetAction::FileExportPdfDialog,
        },
        PaletteEntry {
            title: "Font Dialog...",
            category: "Font",
            shortcut: "Ctrl+D",
            action: WidgetAction::OpenModalDialog(ModalDialogKind::Font),
        },
        PaletteEntry {
            title: "Paragraph Dialog...",
            category: "Paragraph",
            shortcut: "",
            action: WidgetAction::OpenModalDialog(ModalDialogKind::Paragraph),
        },
        PaletteEntry {
            title: "Page Setup...",
            category: "Layout",
            shortcut: "",
            action: WidgetAction::OpenModalDialog(ModalDialogKind::PageSetup),
        },
        PaletteEntry {
            title: "Word Count & Statistics",
            category: "Review",
            shortcut: "Ctrl+Shift+G",
            action: WidgetAction::OpenModalDialog(ModalDialogKind::WordCount),
        },
        PaletteEntry {
            title: "Keyboard Shortcuts Reference",
            category: "Help",
            shortcut: "Ctrl+/",
            action: WidgetAction::OpenModalDialog(ModalDialogKind::Shortcuts),
        },
        PaletteEntry {
            title: "Go To Page / Paragraph / Bookmark...",
            category: "Editing",
            shortcut: "Ctrl+G",
            action: WidgetAction::OpenModalDialog(ModalDialogKind::GoTo),
        },
        PaletteEntry {
            title: "Format Painter",
            category: "Clipboard",
            shortcut: "",
            action: WidgetAction::FormatPainterClick,
        },
        PaletteEntry {
            title: "Tabs & Leaders Dialog...",
            category: "Paragraph",
            shortcut: "",
            action: WidgetAction::OpenModalDialog(ModalDialogKind::Tabs),
        },
        PaletteEntry {
            title: "Borders and Shading Dialog...",
            category: "Paragraph",
            shortcut: "",
            action: WidgetAction::OpenModalDialog(ModalDialogKind::BordersAndShading),
        },
        PaletteEntry {
            title: "Insert Bookmark...",
            category: "Insert",
            shortcut: "",
            action: WidgetAction::OpenModalDialog(ModalDialogKind::Bookmark),
        },
        PaletteEntry {
            title: "Insert Symbol (Omega)...",
            category: "Insert",
            shortcut: "",
            action: WidgetAction::OpenModalDialog(ModalDialogKind::Symbol),
        },
        PaletteEntry {
            title: "Modify Document Styles...",
            category: "Styles",
            shortcut: "",
            action: WidgetAction::OpenModalDialog(ModalDialogKind::ModifyStyle),
        },
        PaletteEntry {
            title: "Custom Watermark...",
            category: "Design",
            shortcut: "",
            action: WidgetAction::OpenModalDialog(ModalDialogKind::CustomWatermark),
        },
        PaletteEntry {
            title: "Table Properties...",
            category: "Table",
            shortcut: "",
            action: WidgetAction::OpenModalDialog(ModalDialogKind::TableProperties),
        },
        PaletteEntry {
            title: "Sort Paragraphs (A to Z)",
            category: "Paragraph",
            shortcut: "",
            action: WidgetAction::SortParagraphs { ascending: true },
        },
        PaletteEntry {
            title: "Font Manager — Download Arabic / Chinese / Korean / Office Fonts...",
            category: "Font",
            shortcut: "",
            action: WidgetAction::OpenModalDialog(ModalDialogKind::FontManager),
        },
        PaletteEntry {
            title: "Download Default Global Font Pack (Arabic + CJK + Office)",
            category: "Font",
            shortcut: "",
            action: WidgetAction::FontDownloadDefaultPack,
        },
        PaletteEntry {
            title: "Bold",
            category: "Font",
            shortcut: "Ctrl+B",
            action: WidgetAction::Ribbon(RibbonCommand::ToggleBold),
        },
        PaletteEntry {
            title: "Italic",
            category: "Font",
            shortcut: "Ctrl+I",
            action: WidgetAction::Ribbon(RibbonCommand::ToggleItalic),
        },
        PaletteEntry {
            title: "Underline",
            category: "Font",
            shortcut: "Ctrl+U",
            action: WidgetAction::Ribbon(RibbonCommand::ToggleUnderline),
        },
        PaletteEntry {
            title: "Strikethrough",
            category: "Font",
            shortcut: "",
            action: WidgetAction::ToggleStrikethrough,
        },
        PaletteEntry {
            title: "Subscript",
            category: "Font",
            shortcut: "",
            action: WidgetAction::ToggleSubscript,
        },
        PaletteEntry {
            title: "Superscript",
            category: "Font",
            shortcut: "",
            action: WidgetAction::ToggleSuperscript,
        },
        PaletteEntry {
            title: "All Caps",
            category: "Font",
            shortcut: "",
            action: WidgetAction::ToggleAllCaps,
        },
        PaletteEntry {
            title: "Increase Font Size",
            category: "Font",
            shortcut: "Ctrl+]",
            action: WidgetAction::GrowFont,
        },
        PaletteEntry {
            title: "Decrease Font Size",
            category: "Font",
            shortcut: "Ctrl+[",
            action: WidgetAction::ShrinkFont,
        },
        PaletteEntry {
            title: "Clear Direct Formatting",
            category: "Font",
            shortcut: "Ctrl+Space",
            action: WidgetAction::Ribbon(RibbonCommand::ClearDirectCharFormat),
        },
        PaletteEntry {
            title: "Align Left",
            category: "Paragraph",
            shortcut: "Ctrl+L",
            action: WidgetAction::Ribbon(RibbonCommand::Align(Alignment::Left)),
        },
        PaletteEntry {
            title: "Align Center",
            category: "Paragraph",
            shortcut: "Ctrl+E",
            action: WidgetAction::Ribbon(RibbonCommand::Align(Alignment::Center)),
        },
        PaletteEntry {
            title: "Align Right",
            category: "Paragraph",
            shortcut: "Ctrl+R",
            action: WidgetAction::Ribbon(RibbonCommand::Align(Alignment::Right)),
        },
        PaletteEntry {
            title: "Justify",
            category: "Paragraph",
            shortcut: "Ctrl+J",
            action: WidgetAction::Ribbon(RibbonCommand::Align(Alignment::Justify)),
        },
        PaletteEntry {
            title: "Bulleted List",
            category: "Paragraph",
            shortcut: "Ctrl+Shift+L",
            action: WidgetAction::ToggleList(1),
        },
        PaletteEntry {
            title: "Numbered List",
            category: "Paragraph",
            shortcut: "",
            action: WidgetAction::ToggleList(2),
        },
        PaletteEntry {
            title: "Apply Heading 1 Style",
            category: "Styles",
            shortcut: "Ctrl+Alt+1",
            action: WidgetAction::Ribbon(RibbonCommand::ApplyStyle("Heading1".into())),
        },
        PaletteEntry {
            title: "Apply Heading 2 Style",
            category: "Styles",
            shortcut: "Ctrl+Alt+2",
            action: WidgetAction::Ribbon(RibbonCommand::ApplyStyle("Heading2".into())),
        },
        PaletteEntry {
            title: "Apply Heading 3 Style",
            category: "Styles",
            shortcut: "Ctrl+Alt+3",
            action: WidgetAction::Ribbon(RibbonCommand::ApplyStyle("Heading3".into())),
        },
        PaletteEntry {
            title: "Apply Normal Style",
            category: "Styles",
            shortcut: "Ctrl+Shift+N",
            action: WidgetAction::Ribbon(RibbonCommand::ApplyStyle("Normal".into())),
        },
        PaletteEntry {
            title: "Find in Document",
            category: "Editing",
            shortcut: "Ctrl+F",
            action: WidgetAction::OpenFind {
                with_replace: false,
            },
        },
        PaletteEntry {
            title: "Find and Replace",
            category: "Editing",
            shortcut: "Ctrl+H",
            action: WidgetAction::OpenFind { with_replace: true },
        },
        PaletteEntry {
            title: "Insert Hyperlink...",
            category: "Insert",
            shortcut: "Ctrl+K",
            action: WidgetAction::OpenInlineModal(InlineModalKind::Hyperlink),
        },
        PaletteEntry {
            title: "Insert Table (3x3)",
            category: "Insert",
            shortcut: "",
            action: WidgetAction::InsertTable { rows: 3, cols: 3 },
        },
        PaletteEntry {
            title: "Insert Picture...",
            category: "Insert",
            shortcut: "",
            action: WidgetAction::InsertPictureDialog,
        },
        PaletteEntry {
            title: "Insert Equation (OMML/LaTeX)...",
            category: "Insert",
            shortcut: "",
            action: WidgetAction::OpenInlineModal(InlineModalKind::Equation),
        },
        PaletteEntry {
            title: "Insert Page Break",
            category: "Insert",
            shortcut: "Ctrl+Enter",
            action: WidgetAction::Ribbon(RibbonCommand::InsertPageBreak),
        },
        PaletteEntry {
            title: "Insert Footnote",
            category: "References",
            shortcut: "",
            action: WidgetAction::InsertFootnote,
        },
        PaletteEntry {
            title: "Insert Table of Contents",
            category: "References",
            shortcut: "",
            action: WidgetAction::InsertToc,
        },
        PaletteEntry {
            title: "Update All Dynamic Fields",
            category: "References",
            shortcut: "",
            action: WidgetAction::UpdateAllFields,
        },
        PaletteEntry {
            title: "Toggle Track Changes",
            category: "Review",
            shortcut: "Ctrl+Shift+E",
            action: WidgetAction::Ribbon(RibbonCommand::ToggleTrackChanges),
        },
        PaletteEntry {
            title: "Add New Comment...",
            category: "Review",
            shortcut: "",
            action: WidgetAction::OpenInlineModal(InlineModalKind::NewComment),
        },
        PaletteEntry {
            title: "Accept All Tracked Changes",
            category: "Review",
            shortcut: "",
            action: WidgetAction::Ribbon(RibbonCommand::AcceptAllChanges),
        },
        PaletteEntry {
            title: "Reject All Tracked Changes",
            category: "Review",
            shortcut: "",
            action: WidgetAction::Ribbon(RibbonCommand::RejectAllChanges),
        },
        PaletteEntry {
            title: "Toggle Formatting Marks (Pilcrow)",
            category: "View",
            shortcut: "Ctrl+Shift+8",
            action: WidgetAction::Ribbon(RibbonCommand::ToggleFormattingMarks),
        },
        PaletteEntry {
            title: "Toggle Navigation Pane",
            category: "View",
            shortcut: "",
            action: WidgetAction::ToggleNavigationPane,
        },
        PaletteEntry {
            title: "Toggle Ruler",
            category: "View",
            shortcut: "",
            action: WidgetAction::ToggleRuler,
        },
        PaletteEntry {
            title: "Toggle Focus Mode",
            category: "View",
            shortcut: "",
            action: WidgetAction::SetViewMode(ViewMode::FocusMode),
        },
        PaletteEntry {
            title: "Mail Merge (Switch to Mailings Tab)",
            category: "Mailings",
            shortcut: "",
            action: WidgetAction::SelectTab(RibbonTab::Mailings),
        },
        PaletteEntry {
            title: "Switch Color Theme (Light / Dark / High Contrast)",
            category: "View",
            shortcut: "",
            action: WidgetAction::CycleTheme,
        },
    ]
}

pub fn filtered_palette_commands(query: &str) -> Vec<PaletteEntry> {
    let q = query.trim().to_ascii_lowercase();
    let all = all_palette_commands();
    if q.is_empty() {
        return all;
    }
    all.into_iter()
        .filter(|e| {
            e.title.to_ascii_lowercase().contains(&q)
                || e.category.to_ascii_lowercase().contains(&q)
                || e.shortcut.to_ascii_lowercase().contains(&q)
        })
        .collect()
}

/// Renders the contextual floating Microsoft Word Mini-Toolbar right above a text selection.
#[allow(clippy::too_many_arguments)]
pub fn draw_mini_toolbar(
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<HitTarget>,
    ctrl: &AppController,
    pal: WordPalette,
    f_reg: FontId,
    f_bold: FontId,
    f_italic: FontId,
    vw: f32,
    canvas_top: f32,
    hx: f32,
    hy: f32,
) {
    let w = 342.0_f32;
    let h = 36.0_f32;
    let x = (ctrl.mini_toolbar_pos.0 - w * 0.35).clamp(12.0, (vw - w - 12.0).max(12.0));
    let y = (ctrl.mini_toolbar_pos.1 - h - 10.0).max(canvas_top + 6.0);

    // Card shadow + rounded surface
    cmds.push(UiDrawCmd::FillRoundedRect {
        x: x + 2.0,
        y: y + 3.0,
        w,
        h,
        radius: 6.0,
        color: Color::rgba(0, 0, 0, 38),
    });
    cmds.push(UiDrawCmd::FillRoundedRect {
        x,
        y,
        w,
        h,
        radius: 6.0,
        color: pal.ribbon_card_bg,
    });
    cmds.push(UiDrawCmd::StrokeRoundedRect {
        x,
        y,
        w,
        h,
        radius: 6.0,
        width: 1.0,
        color: pal.border,
    });

    let rpr = ctrl.active_resolved_run_props();
    let mut bx = x + 6.0;
    let by = y + 5.0;
    let bh = 26.0;

    let mut mini_btn = |bw: f32,
                        label: &str,
                        font_id: FontId,
                        active: bool,
                        action: WidgetAction,
                        tip: &'static str| {
        let r = UiRect::new(bx, by, bw, bh);
        if active || r.contains(hx, hy) {
            cmds.push(UiDrawCmd::FillRoundedRect {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
                radius: 4.0,
                color: if active { pal.active_bg } else { pal.hover_bg },
            });
        }
        cmds.push(UiDrawCmd::Text {
            font_id,
            font_size_px: 11.5,
            x: r.x + (bw - (label.len() as f32 * 6.5)).max(4.0) * 0.5,
            baseline_y: r.y + 17.5,
            color: if active { pal.accent } else { pal.text },
            text: label.to_string(),
        });
        hits.push(HitTarget {
            rect: r,
            action,
            tooltip: tip,
        });
        bx += bw + 3.0;
    };

    mini_btn(
        24.0,
        "B",
        f_bold,
        rpr.bold,
        WidgetAction::Ribbon(RibbonCommand::ToggleBold),
        "Bold (Ctrl+B)",
    );
    mini_btn(
        24.0,
        "I",
        f_italic,
        rpr.italic,
        WidgetAction::Ribbon(RibbonCommand::ToggleItalic),
        "Italic (Ctrl+I)",
    );
    mini_btn(
        24.0,
        "U",
        f_reg,
        rpr.underline != UnderlineStyle::None,
        WidgetAction::Ribbon(RibbonCommand::ToggleUnderline),
        "Underline (Ctrl+U)",
    );
    mini_btn(
        24.0,
        "ab",
        f_reg,
        rpr.strike,
        WidgetAction::ToggleStrikethrough,
        "Strikethrough",
    );
    mini_btn(
        26.0,
        "A+",
        f_bold,
        false,
        WidgetAction::GrowFont,
        "Increase Font Size (Ctrl+])",
    );
    mini_btn(
        26.0,
        "A-",
        f_reg,
        false,
        WidgetAction::ShrinkFont,
        "Decrease Font Size (Ctrl+[)",
    );
    mini_btn(
        26.0,
        "Hi",
        f_bold,
        rpr.highlight.is_some(),
        WidgetAction::SetHighlightColor(if rpr.highlight.is_some() {
            None
        } else {
            Some(Color::rgb(0xFF, 0xF1, 0x00))
        }),
        "Toggle Yellow Highlight",
    );
    mini_btn(
        26.0,
        "A",
        f_bold,
        false,
        WidgetAction::TogglePopover(ActivePopover::FontColor),
        "Font Color",
    );
    mini_btn(
        34.0,
        "Link",
        f_reg,
        false,
        WidgetAction::OpenInlineModal(InlineModalKind::Hyperlink),
        "Insert Hyperlink (Ctrl+K)",
    );
    mini_btn(
        28.0,
        "Cmt",
        f_reg,
        false,
        WidgetAction::OpenInlineModal(InlineModalKind::NewComment),
        "New Comment",
    );
    mini_btn(
        34.0,
        "Font",
        f_reg,
        false,
        WidgetAction::OpenModalDialog(ModalDialogKind::Font),
        "Font Dialog (Ctrl+D)",
    );
}

/// Renders the right-click context menu (lazy spellcheck suggestions, clipboard, formatting, table ops).
#[allow(clippy::too_many_arguments)]
pub fn draw_context_menu(
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<HitTarget>,
    menu: &ContextMenuState,
    pal: WordPalette,
    f_reg: FontId,
    f_bold: FontId,
    vw: f32,
    vh: f32,
    hx: f32,
    hy: f32,
) {
    enum Item {
        Action {
            label: String,
            shortcut: &'static str,
            bold: bool,
            action: WidgetAction,
        },
        Sep,
    }

    let mut items: Vec<Item> = Vec::new();
    if let Some(sp) = &menu.spell_target {
        if sp.suggestions.is_empty() {
            items.push(Item::Action {
                label: format!("No suggestions for \"{}\"", sp.word),
                shortcut: "",
                bold: false,
                action: WidgetAction::CloseContextMenu,
            });
        } else {
            for sug in &sp.suggestions {
                items.push(Item::Action {
                    label: sug.clone(),
                    shortcut: "Spell",
                    bold: true,
                    action: WidgetAction::ApplySpellSuggestion {
                        para: sp.para,
                        start: sp.start,
                        end: sp.end,
                        replacement: sug.clone(),
                    },
                });
            }
        }
        items.push(Item::Action {
            label: format!("Add \"{}\" to Dictionary", sp.word),
            shortcut: "",
            bold: false,
            action: WidgetAction::AddWordToDictionary(sp.word.clone()),
        });
        items.push(Item::Sep);
    }

    items.push(Item::Action {
        label: "Cut".into(),
        shortcut: "Ctrl+X",
        bold: false,
        action: WidgetAction::Ribbon(RibbonCommand::Cut),
    });
    items.push(Item::Action {
        label: "Copy".into(),
        shortcut: "Ctrl+C",
        bold: false,
        action: WidgetAction::Ribbon(RibbonCommand::Copy),
    });
    items.push(Item::Action {
        label: "Paste".into(),
        shortcut: "Ctrl+V",
        bold: false,
        action: WidgetAction::Ribbon(RibbonCommand::Paste(kata_io::PasteMode::KeepSource)),
    });
    items.push(Item::Action {
        label: "Paste Plain Text".into(),
        shortcut: "Ctrl+Shift+V",
        bold: false,
        action: WidgetAction::Ribbon(RibbonCommand::Paste(kata_io::PasteMode::KeepTextOnly)),
    });
    items.push(Item::Sep);
    items.push(Item::Action {
        label: "Font...".into(),
        shortcut: "Ctrl+D",
        bold: false,
        action: WidgetAction::OpenModalDialog(ModalDialogKind::Font),
    });
    items.push(Item::Action {
        label: "Paragraph...".into(),
        shortcut: "",
        bold: false,
        action: WidgetAction::OpenModalDialog(ModalDialogKind::Paragraph),
    });
    items.push(Item::Action {
        label: "Hyperlink...".into(),
        shortcut: "Ctrl+K",
        bold: false,
        action: WidgetAction::OpenInlineModal(InlineModalKind::Hyperlink),
    });
    items.push(Item::Action {
        label: "New Comment".into(),
        shortcut: "",
        bold: false,
        action: WidgetAction::OpenInlineModal(InlineModalKind::NewComment),
    });
    if menu.object.is_some() {
        items.push(Item::Sep);
        let entries: [(&str, &'static str, WidgetAction); 8] = [
            ("Rotate Right 90°", "", WidgetAction::ObjectRotateBy(90)),
            ("Rotate Left 90°", "", WidgetAction::ObjectRotateBy(-90)),
            (
                "Flip Horizontal",
                "",
                WidgetAction::ObjectFlip { horizontal: true },
            ),
            (
                "Flip Vertical",
                "",
                WidgetAction::ObjectFlip { horizontal: false },
            ),
            (
                "Width...",
                "",
                WidgetAction::OpenInlineModal(InlineModalKind::ObjectWidth),
            ),
            (
                "Rotation...",
                "",
                WidgetAction::OpenInlineModal(InlineModalKind::ObjectRotation),
            ),
            ("Reset Picture", "", WidgetAction::ObjectReset),
            ("Delete", "Del", WidgetAction::ObjectDelete),
        ];
        for (label, shortcut, action) in entries {
            items.push(Item::Action {
                label: label.into(),
                shortcut,
                bold: false,
                action,
            });
        }
    }
    if menu.in_table {
        items.push(Item::Sep);
        items.push(Item::Action {
            label: "Insert Row Below".into(),
            shortcut: "",
            bold: false,
            action: WidgetAction::TableInsertRowBelow,
        });
        items.push(Item::Action {
            label: "Delete Table Row".into(),
            shortcut: "",
            bold: false,
            action: WidgetAction::TableDeleteRow,
        });
        items.push(Item::Action {
            label: "Merge Row Cells".into(),
            shortcut: "",
            bold: false,
            action: WidgetAction::TableMergeRow,
        });
    }
    items.push(Item::Sep);
    items.push(Item::Action {
        label: "Select All".into(),
        shortcut: "Ctrl+A",
        bold: false,
        action: WidgetAction::Ribbon(RibbonCommand::SelectAll),
    });

    let w = 232.0_f32;
    let total_h: f32 = 12.0
        + items
            .iter()
            .map(|it| match it {
                Item::Sep => 9.0,
                Item::Action { .. } => 26.0,
            })
            .sum::<f32>();
    let x = menu.x.clamp(8.0, (vw - w - 8.0).max(8.0));
    let y = menu.y.clamp(8.0, (vh - total_h - 8.0).max(8.0));

    cmds.push(UiDrawCmd::FillRoundedRect {
        x: x + 3.0,
        y: y + 4.0,
        w,
        h: total_h,
        radius: 6.0,
        color: Color::rgba(0, 0, 0, 44),
    });
    cmds.push(UiDrawCmd::FillRoundedRect {
        x,
        y,
        w,
        h: total_h,
        radius: 6.0,
        color: pal.ribbon_card_bg,
    });
    cmds.push(UiDrawCmd::StrokeRoundedRect {
        x,
        y,
        w,
        h: total_h,
        radius: 6.0,
        width: 1.0,
        color: pal.border,
    });

    let mut cy = y + 6.0;
    for item in items {
        match item {
            Item::Sep => {
                cmds.push(UiDrawCmd::StrokeLine {
                    x0: x + 10.0,
                    y0: cy + 4.5,
                    x1: x + w - 10.0,
                    y1: cy + 4.5,
                    width: 1.0,
                    color: pal.divider,
                });
                cy += 9.0;
            }
            Item::Action {
                label,
                shortcut,
                bold,
                action,
            } => {
                let r = UiRect::new(x + 4.0, cy, w - 8.0, 26.0);
                if r.contains(hx, hy) {
                    cmds.push(UiDrawCmd::FillRoundedRect {
                        x: r.x,
                        y: r.y,
                        w: r.w,
                        h: r.h,
                        radius: 4.0,
                        color: pal.hover_bg,
                    });
                }
                cmds.push(UiDrawCmd::Text {
                    font_id: if bold { f_bold } else { f_reg },
                    font_size_px: 11.5,
                    x: r.x + 10.0,
                    baseline_y: r.y + 17.5,
                    color: if bold { pal.accent } else { pal.text },
                    text: label,
                });
                if !shortcut.is_empty() {
                    cmds.push(UiDrawCmd::Text {
                        font_id: f_reg,
                        font_size_px: 10.0,
                        x: r.x + r.w - (shortcut.len() as f32 * 5.6) - 8.0,
                        baseline_y: r.y + 17.0,
                        color: pal.text_muted,
                        text: shortcut.to_string(),
                    });
                }
                hits.push(HitTarget {
                    rect: r,
                    action,
                    tooltip: "",
                });
                cy += 26.0;
            }
        }
    }
}

/// Renders the Microsoft Word "Tell Me" Command Palette (`Alt+Q`).
#[allow(clippy::too_many_arguments)]
pub fn draw_command_palette(
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<HitTarget>,
    ctrl: &AppController,
    pal: WordPalette,
    f_reg: FontId,
    f_bold: FontId,
    vw: f32,
    hx: f32,
    hy: f32,
) {
    let items = filtered_palette_commands(&ctrl.command_palette_query);
    let w = 480.0_f32.min(vw - 24.0);
    let rows = items.len().clamp(1, PALETTE_ROWS);
    let h = 66.0 + rows as f32 * 32.0 + 10.0;
    let x = (vw - w) * 0.5;
    let y = TITLE_BAR_H + 8.0;

    cmds.push(UiDrawCmd::FillRoundedRect {
        x: x + 3.0,
        y: y + 5.0,
        w,
        h,
        radius: 8.0,
        color: Color::rgba(0, 0, 0, 56),
    });
    cmds.push(UiDrawCmd::FillRoundedRect {
        x,
        y,
        w,
        h,
        radius: 8.0,
        color: pal.ribbon_card_bg,
    });
    cmds.push(UiDrawCmd::StrokeRoundedRect {
        x,
        y,
        w,
        h,
        radius: 8.0,
        width: 1.5,
        color: pal.accent,
    });

    // Search input box
    let ir = UiRect::new(x + 12.0, y + 12.0, w - 24.0, 34.0);
    cmds.push(UiDrawCmd::FillRoundedRect {
        x: ir.x,
        y: ir.y,
        w: ir.w,
        h: ir.h,
        radius: 5.0,
        color: pal.input_bg,
    });
    cmds.push(UiDrawCmd::StrokeRoundedRect {
        x: ir.x,
        y: ir.y,
        w: ir.w,
        h: ir.h,
        radius: 5.0,
        width: 1.2,
        color: pal.accent,
    });
    draw_icon(
        cmds,
        IconKind::Search,
        ir.x + 16.0,
        ir.y + 17.0,
        13.0,
        pal.accent,
        pal.accent,
    );
    let display = if ctrl.command_palette_query.is_empty() {
        "Tell me what you want to do... (type to filter, Enter to run)".to_string()
    } else {
        with_caret(&ctrl.command_palette_query, ctrl)
    };
    cmds.push(UiDrawCmd::Text {
        font_id: f_reg,
        font_size_px: 12.0,
        x: ir.x + 32.0,
        baseline_y: ir.y + 21.5,
        color: if ctrl.command_palette_query.is_empty() {
            pal.text_muted
        } else {
            pal.text
        },
        text: display,
    });

    let mut ry = y + 54.0;
    if items.is_empty() {
        cmds.push(UiDrawCmd::Text {
            font_id: f_reg,
            font_size_px: 11.5,
            x: x + 18.0,
            baseline_y: ry + 20.0,
            color: pal.text_muted,
            text: "No matching commands found.".to_string(),
        });
    } else {
        let start = ctrl.popup_start();
        let list = PopupList {
            total: items.len(),
            shown: PALETTE_ROWS,
        };
        let track = UiRect::new(x, ry, w - 2.0, rows as f32 * 32.0 - 2.0);
        draw_scroll_mark(cmds, track, list, start, pal);
        let shown = items.iter().enumerate().skip(start).take(PALETTE_ROWS);
        for (idx, entry) in shown {
            let r = UiRect::new(x + 8.0, ry, w - 16.0, 30.0);
            let selected = idx == ctrl.command_palette_idx;
            if selected || r.contains(hx, hy) {
                cmds.push(UiDrawCmd::FillRoundedRect {
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                    radius: 4.0,
                    color: if selected {
                        pal.active_bg
                    } else {
                        pal.hover_bg
                    },
                });
            }
            cmds.push(UiDrawCmd::Text {
                font_id: if selected { f_bold } else { f_reg },
                font_size_px: 12.0,
                x: r.x + 12.0,
                baseline_y: r.y + 19.5,
                color: if selected { pal.accent } else { pal.text },
                text: entry.title.to_string(),
            });
            // Category tag
            cmds.push(UiDrawCmd::Text {
                font_id: f_reg,
                font_size_px: 10.0,
                x: r.x + r.w - 150.0,
                baseline_y: r.y + 19.0,
                color: pal.text_muted,
                text: entry.category.to_string(),
            });
            // Shortcut pill
            if !entry.shortcut.is_empty() {
                let sw = (entry.shortcut.len() as f32) * 6.0 + 12.0;
                let sx = r.x + r.w - sw - 8.0;
                cmds.push(UiDrawCmd::FillRoundedRect {
                    x: sx,
                    y: r.y + 5.0,
                    w: sw,
                    h: 20.0,
                    radius: 3.0,
                    color: pal.chrome_bg,
                });
                cmds.push(UiDrawCmd::Text {
                    font_id: f_bold,
                    font_size_px: 10.0,
                    x: sx + 6.0,
                    baseline_y: r.y + 18.5,
                    color: pal.text_muted,
                    text: entry.shortcut.to_string(),
                });
            }
            hits.push(HitTarget {
                rect: r,
                action: WidgetAction::ExecutePaletteCommand(idx),
                tooltip: "",
            });
            ry += 32.0;
        }
    }
}

/// Renders Microsoft Word Alt-key Ribbon Keytip badges (`F`, `H`, `N`, `G`, `P`, `S`, `M`, `R`, `W`, `Q`).
pub fn draw_keytips(
    cmds: &mut Vec<UiDrawCmd>,
    tab_positions: &[(f32, &'static str)],
    f_bold: FontId,
) {
    for &(cx, badge) in tab_positions {
        let bw = 20.0_f32;
        let bh = 17.0_f32;
        let bx = cx - bw * 0.5;
        let by = TITLE_BAR_H + 20.0;
        cmds.push(UiDrawCmd::FillRoundedRect {
            x: bx,
            y: by,
            w: bw,
            h: bh,
            radius: 3.0,
            color: Color::rgb(0x20, 0x1F, 0x1E),
        });
        cmds.push(UiDrawCmd::StrokeRoundedRect {
            x: bx,
            y: by,
            w: bw,
            h: bh,
            radius: 3.0,
            width: 1.0,
            color: Color::WHITE,
        });
        cmds.push(UiDrawCmd::Text {
            font_id: f_bold,
            font_size_px: 10.5,
            x: bx + 6.0,
            baseline_y: by + 12.5,
            color: Color::WHITE,
            text: badge.to_string(),
        });
    }
}

/// Renders interactive modal dialogs: Font (`Ctrl+D`), Paragraph, Page Setup, Word Count (`Ctrl+Shift+G`), Shortcuts (`Ctrl+/`).
#[allow(clippy::too_many_arguments)]
pub fn draw_modal_dialog(
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<HitTarget>,
    ctrl: &AppController,
    kind: ModalDialogKind,
    pal: WordPalette,
    f_reg: FontId,
    f_bold: FontId,
    vw: f32,
    vh: f32,
    hx: f32,
    hy: f32,
) {
    // Translucent backdrop scrim (clicks outside close dialog)
    cmds.push(UiDrawCmd::FillRect {
        x: 0.0,
        y: 0.0,
        w: vw,
        h: vh,
        color: Color::rgba(0, 0, 0, 96),
    });
    hits.push(HitTarget {
        rect: UiRect::new(0.0, 0.0, vw, vh),
        action: WidgetAction::CloseModalDialog,
        tooltip: "",
    });

    let (w, h, title) = match kind {
        ModalDialogKind::Font => (460.0_f32, 404.0_f32, "Font (Ctrl+D)"),
        ModalDialogKind::Paragraph => (470.0, 380.0, "Paragraph"),
        ModalDialogKind::PageSetup => (470.0, 360.0, "Page Setup"),
        ModalDialogKind::WordCount => (360.0, 310.0, "Word Count (Ctrl+Shift+G)"),
        ModalDialogKind::Shortcuts => (560.0, 420.0, "Keyboard Shortcuts (Ctrl+/)"),
        ModalDialogKind::GoTo => (430.0, 360.0, "Go To (Ctrl+G)"),
        ModalDialogKind::Tabs => (440.0, 380.0, "Tabs & Leaders"),
        ModalDialogKind::BordersAndShading => (456.0, 364.0, "Borders and Shading"),
        ModalDialogKind::Bookmark => (440.0, 340.0, "Bookmarks"),
        ModalDialogKind::Symbol => (452.0, 316.0, "Insert Symbol (Ω)"),
        ModalDialogKind::TableProperties => (452.0, 318.0, "Table Properties"),
        ModalDialogKind::ModifyStyle => (456.0, 348.0, "Modify Style"),
        ModalDialogKind::CustomWatermark => (456.0, 326.0, "Custom Watermark"),
        ModalDialogKind::SaveChanges => (410.0, 200.0, "Unsaved Changes"),
        ModalDialogKind::FilePassword => (430.0, 204.0, "Password"),
        ModalDialogKind::Problem => (440.0, 190.0, "Kata"),
        ModalDialogKind::FontManager => (
            580.0,
            448.0,
            "Global Open-Source Font Manager (OFL / Google / Noto)",
        ),
    };
    let x = ((vw - w) * 0.5).max(16.0);
    let y = ((vh - h) * 0.5).max(36.0);

    // Swallow clicks inside modal card
    hits.push(HitTarget {
        rect: UiRect::new(x, y, w, h),
        action: WidgetAction::Noop,
        tooltip: "",
    });

    cmds.push(UiDrawCmd::FillRoundedRect {
        x: x + 4.0,
        y: y + 6.0,
        w,
        h,
        radius: 8.0,
        color: Color::rgba(0, 0, 0, 64),
    });
    cmds.push(UiDrawCmd::FillRoundedRect {
        x,
        y,
        w,
        h,
        radius: 8.0,
        color: pal.ribbon_card_bg,
    });
    cmds.push(UiDrawCmd::StrokeRoundedRect {
        x,
        y,
        w,
        h,
        radius: 8.0,
        width: 1.5,
        color: pal.accent,
    });

    // Header bar
    cmds.push(UiDrawCmd::FillRoundedRect {
        x,
        y,
        w,
        h: 40.0,
        radius: 8.0,
        color: pal.accent,
    });
    cmds.push(UiDrawCmd::FillRect {
        x,
        y: y + 28.0,
        w,
        h: 12.0,
        color: pal.accent,
    });
    cmds.push(UiDrawCmd::Text {
        font_id: f_bold,
        font_size_px: 13.5,
        x: x + 16.0,
        baseline_y: y + 25.0,
        color: Color::WHITE,
        text: title.to_string(),
    });
    let close_r = UiRect::new(x + w - 34.0, y + 8.0, 24.0, 24.0);
    if close_r.contains(hx, hy) {
        cmds.push(UiDrawCmd::FillRoundedRect {
            x: close_r.x,
            y: close_r.y,
            w: close_r.w,
            h: close_r.h,
            radius: 4.0,
            color: Color::rgba(255, 255, 255, 48),
        });
    }
    cmds.push(UiDrawCmd::Text {
        font_id: f_bold,
        font_size_px: 13.0,
        x: close_r.x + 8.0,
        baseline_y: close_r.y + 16.5,
        color: Color::WHITE,
        text: "x".to_string(),
    });
    hits.push(HitTarget {
        rect: close_r,
        action: WidgetAction::CloseModalDialog,
        tooltip: "Close dialog (Esc)",
    });

    let bx = x + 18.0;
    let by = y + 56.0;

    match kind {
        ModalDialogKind::Font => {
            let rpr = ctrl.active_resolved_run_props();
            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 10.0,
                color: pal.text_muted,
                text: "Font Family".to_string(),
            });
            let families = [
                ("Liberation Sans", "Sans"),
                ("Liberation Serif", "Serif"),
                ("Liberation Mono", "Mono"),
                ("Calibri", "Calibri"),
                ("Times New Roman", "Times"),
            ];
            let mut fx = bx;
            for (fam, lbl) in families {
                let r = UiRect::new(fx, by + 18.0, 80.0, 26.0);
                let active = rpr.font_family.eq_ignore_ascii_case(fam);
                draw_pill_btn(
                    cmds,
                    hits,
                    r,
                    lbl,
                    active,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::SetFontFamily(fam.into()),
                );
                fx += 85.0;
            }

            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 66.0,
                color: pal.text_muted,
                text: format!("Size: {} pt", rpr.size.0 / 2),
            });
            let sizes: [u16; 7] = [10, 11, 12, 14, 16, 20, 24];
            let mut sx = bx;
            for pt in sizes {
                let r = UiRect::new(sx, by + 74.0, 56.0, 26.0);
                let active = rpr.size.0 == pt * 2;
                draw_pill_btn(
                    cmds,
                    hits,
                    r,
                    &format!("{pt} pt"),
                    active,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::SetFontSize(HalfPt(pt * 2)),
                );
                sx += 61.0;
            }

            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 122.0,
                color: pal.text_muted,
                text: "Style & Effects".to_string(),
            });
            let effects: [(&str, bool, WidgetAction); 7] = [
                (
                    "Bold",
                    rpr.bold,
                    WidgetAction::Ribbon(RibbonCommand::ToggleBold),
                ),
                (
                    "Italic",
                    rpr.italic,
                    WidgetAction::Ribbon(RibbonCommand::ToggleItalic),
                ),
                (
                    "Underline",
                    rpr.underline != UnderlineStyle::None,
                    WidgetAction::Ribbon(RibbonCommand::ToggleUnderline),
                ),
                ("Strike", rpr.strike, WidgetAction::ToggleStrikethrough),
                (
                    "Sub",
                    rpr.vertical_align == VerticalAlign::Subscript,
                    WidgetAction::ToggleSubscript,
                ),
                (
                    "Sup",
                    rpr.vertical_align == VerticalAlign::Superscript,
                    WidgetAction::ToggleSuperscript,
                ),
                ("ALL CAPS", rpr.all_caps, WidgetAction::ToggleAllCaps),
            ];
            let mut ex = bx;
            let mut ey = by + 130.0;
            for (idx, (lbl, active, action)) in effects.into_iter().enumerate() {
                let bw = if idx == 6 { 84.0 } else { 68.0 };
                if ex + bw > x + w - 16.0 {
                    ex = bx;
                    ey += 32.0;
                }
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(ex, ey, bw, 26.0),
                    lbl,
                    active,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    action,
                );
                ex += bw + 6.0;
            }

            // Color swatches
            let cy = by + 204.0;
            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: cy,
                color: pal.text_muted,
                text: "Font Color".to_string(),
            });
            let swatches: [(Option<Color>, Color); 8] = [
                (None, Color::BLACK),
                (
                    Some(Color::rgb(0x18, 0x5A, 0xBD)),
                    Color::rgb(0x18, 0x5A, 0xBD),
                ),
                (
                    Some(Color::rgb(0xC5, 0x0F, 0x1F)),
                    Color::rgb(0xC5, 0x0F, 0x1F),
                ),
                (
                    Some(Color::rgb(0x10, 0x7C, 0x10)),
                    Color::rgb(0x10, 0x7C, 0x10),
                ),
                (
                    Some(Color::rgb(0xD8, 0x3B, 0x01)),
                    Color::rgb(0xD8, 0x3B, 0x01),
                ),
                (
                    Some(Color::rgb(0x70, 0x30, 0xA0)),
                    Color::rgb(0x70, 0x30, 0xA0),
                ),
                (
                    Some(Color::rgb(0x00, 0x78, 0xD4)),
                    Color::rgb(0x00, 0x78, 0xD4),
                ),
                (
                    Some(Color::rgb(0x59, 0x59, 0x59)),
                    Color::rgb(0x59, 0x59, 0x59),
                ),
            ];
            for (i, (opt, vis)) in swatches.into_iter().enumerate() {
                let r = UiRect::new(bx + (i as f32) * 32.0, cy + 8.0, 24.0, 22.0);
                cmds.push(UiDrawCmd::FillRoundedRect {
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                    radius: 4.0,
                    color: vis,
                });
                cmds.push(UiDrawCmd::StrokeRoundedRect {
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                    radius: 4.0,
                    width: 1.0,
                    color: pal.border,
                });
                hits.push(HitTarget {
                    rect: r,
                    action: WidgetAction::SetTextColor(opt),
                    tooltip: "Set Font Color",
                });
            }

            // Live preview box
            let pr = UiRect::new(bx, y + h - 92.0, w - 36.0, 44.0);
            cmds.push(UiDrawCmd::FillRoundedRect {
                x: pr.x,
                y: pr.y,
                w: pr.w,
                h: pr.h,
                radius: 4.0,
                color: pal.input_bg,
            });
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: pr.x,
                y: pr.y,
                w: pr.w,
                h: pr.h,
                radius: 4.0,
                width: 1.0,
                color: pal.divider,
            });
            let preview_txt = if rpr.all_caps {
                "AABBYZZ — PREVIEW"
            } else {
                "AaBbYyZz — Live Preview"
            };
            cmds.push(UiDrawCmd::Text {
                font_id: if rpr.bold { f_bold } else { f_reg },
                font_size_px: (f32::from(rpr.size.0) * 0.65).clamp(11.0, 22.0),
                x: pr.x + 14.0,
                baseline_y: pr.y + 29.0,
                color: rpr.color,
                text: preview_txt.to_string(),
            });
        }
        ModalDialogKind::Paragraph => {
            let head = ctrl.doc.selection.head.paragraph;
            let rp = ctrl.doc.resolve_paragraph_props(head);
            let align = rp.as_ref().map_or(Alignment::Left, |p| p.alignment);
            let ind_l = rp.as_ref().map_or(Twip::ZERO, |p| p.indent_left);
            let ind_r = rp.as_ref().map_or(Twip::ZERO, |p| p.indent_right);
            let ind_fl = rp.as_ref().map_or(Twip::ZERO, |p| p.first_line_indent);
            let sp_b = rp.as_ref().map_or(Twip::ZERO, |p| p.space_before);
            let sp_a = rp.as_ref().map_or(Twip(160), |p| p.space_after);
            let keep_next = rp.as_ref().is_some_and(|p| p.keep_next);
            let keep_lines = rp.as_ref().is_some_and(|p| p.keep_lines);
            let widow = rp.as_ref().is_none_or(|p| p.widow_control);
            let page_brk = rp.as_ref().is_some_and(|p| p.page_break_before);

            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 10.0,
                color: pal.text_muted,
                text: "Alignment".to_string(),
            });
            for (i, (al, lbl)) in [
                (Alignment::Left, "Left"),
                (Alignment::Center, "Center"),
                (Alignment::Right, "Right"),
                (Alignment::Justify, "Justify"),
            ]
            .into_iter()
            .enumerate()
            {
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + (i as f32) * 106.0, by + 18.0, 98.0, 26.0),
                    lbl,
                    align == al,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::Ribbon(RibbonCommand::Align(al)),
                );
            }

            // Indentation & Spacing Steppers
            let steppers: [(&str, String, WidgetAction, WidgetAction); 5] = [
                (
                    "Left Indent",
                    format!("{:.2}\"", ind_l.0 as f32 / 1440.0),
                    WidgetAction::IndentDelta(Twip(-360)),
                    WidgetAction::IndentDelta(Twip(360)),
                ),
                (
                    "Right Indent",
                    format!("{:.2}\"", ind_r.0 as f32 / 1440.0),
                    WidgetAction::RightIndentDelta(Twip(-360)),
                    WidgetAction::RightIndentDelta(Twip(360)),
                ),
                (
                    "First Line Indent",
                    format!("{:.2}\"", ind_fl.0 as f32 / 1440.0),
                    WidgetAction::FirstLineIndentDelta(Twip(-360)),
                    WidgetAction::FirstLineIndentDelta(Twip(360)),
                ),
                (
                    "Spacing Before",
                    format!("{} pt", sp_b.0 / 20),
                    WidgetAction::SpaceBeforeDelta(Twip(-120)),
                    WidgetAction::SpaceBeforeDelta(Twip(120)),
                ),
                (
                    "Spacing After",
                    format!("{} pt", sp_a.0 / 20),
                    WidgetAction::SpaceAfterDelta(Twip(-120)),
                    WidgetAction::SpaceAfterDelta(Twip(120)),
                ),
            ];
            for (idx, (lbl, val, dec, inc)) in steppers.into_iter().enumerate() {
                let ry = by + 60.0 + (idx as f32) * 32.0;
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 12.0,
                    x: bx,
                    baseline_y: ry + 17.0,
                    color: pal.text,
                    text: lbl.to_string(),
                });
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + 170.0, ry, 30.0, 24.0),
                    "-",
                    false,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    dec,
                );
                cmds.push(UiDrawCmd::Text {
                    font_id: f_bold,
                    font_size_px: 12.0,
                    x: bx + 212.0,
                    baseline_y: ry + 17.0,
                    color: pal.accent,
                    text: val,
                });
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + 286.0, ry, 30.0, 24.0),
                    "+",
                    false,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    inc,
                );
            }

            // Line Spacing presets
            let ly = by + 226.0;
            for (i, (lbl, ls)) in [
                ("1.0x", LineSpacing::Auto(Line240::SINGLE)),
                ("1.15x", LineSpacing::Auto(Line240(276))),
                ("1.5x", LineSpacing::Auto(Line240::ONE_HALF)),
                ("2.0x", LineSpacing::Auto(Line240::DOUBLE)),
            ]
            .into_iter()
            .enumerate()
            {
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + (i as f32) * 106.0, ly, 98.0, 24.0),
                    lbl,
                    false,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::Ribbon(RibbonCommand::LineSpacing(ls)),
                );
            }

            // Pagination switches
            let py = by + 258.0;
            for (i, (lbl, on, act)) in [
                ("Widow/Orphan", widow, WidgetAction::ToggleWidowControl),
                ("Keep Next", keep_next, WidgetAction::ToggleKeepWithNext),
                ("Keep Lines", keep_lines, WidgetAction::ToggleKeepTogether),
                (
                    "Break Before",
                    page_brk,
                    WidgetAction::TogglePageBreakBefore,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + (i as f32) * 108.0, py, 102.0, 24.0),
                    lbl,
                    on,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    act,
                );
            }
        }
        ModalDialogKind::PageSetup => {
            let sec = ctrl.doc.sections.get(ctrl.current_section());
            let mt = sec.map_or(Twip(1440), |s| s.props.margin_top);
            let mb = sec.map_or(Twip(1440), |s| s.props.margin_bottom);
            let ml = sec.map_or(Twip(1440), |s| s.props.margin_left);
            let mr = sec.map_or(Twip(1440), |s| s.props.margin_right);
            let orient = sec.map_or(Orientation::Portrait, |s| s.props.orientation);
            let cols = sec.map_or(1, |s| s.props.columns);

            let sides: [(&str, Twip, u8); 4] = [
                ("Top Margin", mt, 0),
                ("Bottom Margin", mb, 1),
                ("Left Margin", ml, 2),
                ("Right Margin", mr, 3),
            ];
            for (idx, (lbl, val, side)) in sides.into_iter().enumerate() {
                let ry = by + (idx as f32) * 32.0;
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 12.0,
                    x: bx,
                    baseline_y: ry + 17.0,
                    color: pal.text,
                    text: lbl.to_string(),
                });
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + 170.0, ry, 30.0, 24.0),
                    "-",
                    false,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::MarginDelta {
                        side,
                        delta: Twip(-360),
                    },
                );
                cmds.push(UiDrawCmd::Text {
                    font_id: f_bold,
                    font_size_px: 12.0,
                    x: bx + 214.0,
                    baseline_y: ry + 17.0,
                    color: pal.accent,
                    text: format!("{:.2}\"", val.0 as f32 / 1440.0),
                });
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + 286.0, ry, 30.0, 24.0),
                    "+",
                    false,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::MarginDelta {
                        side,
                        delta: Twip(360),
                    },
                );
            }

            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 148.0,
                color: pal.text_muted,
                text: "Orientation & Paper Size".to_string(),
            });
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx, by + 156.0, 120.0, 26.0),
                if orient == Orientation::Portrait {
                    "Portrait (Active)"
                } else {
                    "Switch Portrait"
                },
                orient == Orientation::Portrait,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::ToggleOrientation,
            );
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx + 128.0, by + 156.0, 96.0, 26.0),
                "US Letter",
                false,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::SetPaperSize {
                    width: Twip(12240),
                    height: Twip(15840),
                },
            );
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx + 232.0, by + 156.0, 88.0, 26.0),
                "A4 ISO",
                false,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::SetPaperSize {
                    width: Twip(11906),
                    height: Twip(16838),
                },
            );
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx + 328.0, by + 156.0, 92.0, 26.0),
                "US Legal",
                false,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::SetPaperSize {
                    width: Twip(12240),
                    height: Twip(20160),
                },
            );

            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 206.0,
                color: pal.text_muted,
                text: "Columns".to_string(),
            });
            for c in 1..=3_u8 {
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + f32::from(c - 1) * 116.0, by + 214.0, 108.0, 26.0),
                    &format!("{c} Column(s)"),
                    cols == u16::from(c),
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::SetColumns(c),
                );
            }
        }
        ModalDialogKind::WordCount => {
            let rows = [
                ("Pages", ctrl.layout.pages.len().to_string()),
                ("Words", ctrl.stats.words.to_string()),
                (
                    "Characters (no spaces)",
                    ctrl.stats.chars_no_spaces.to_string(),
                ),
                (
                    "Characters (with spaces)",
                    ctrl.stats.chars_with_spaces.to_string(),
                ),
                ("Paragraphs", ctrl.doc.paragraphs.len().to_string()),
                ("Tables", ctrl.doc.tables.len().to_string()),
                ("Comments", ctrl.doc.comments.len().to_string()),
                ("Footnotes", ctrl.doc.footnotes.len().to_string()),
            ];
            for (i, (k, v)) in rows.into_iter().enumerate() {
                let ry = by + (i as f32) * 24.0;
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 12.0,
                    x: bx,
                    baseline_y: ry + 12.0,
                    color: pal.text,
                    text: k.to_string(),
                });
                cmds.push(UiDrawCmd::Text {
                    font_id: f_bold,
                    font_size_px: 12.0,
                    x: x + w - 90.0,
                    baseline_y: ry + 12.0,
                    color: pal.accent,
                    text: v,
                });
            }
        }
        ModalDialogKind::Shortcuts => {
            let pairs = [
                ("Ctrl+S / F12", "Save / Save As"),
                ("Ctrl+O / Ctrl+N", "Open / New Blank"),
                ("Ctrl+P", "Print"),
                ("Ctrl+Z / Ctrl+Y", "Undo / Redo"),
                ("Ctrl+X / C / V", "Cut / Copy / Paste"),
                ("Ctrl+Shift+V", "Paste Plain Text"),
                ("Ctrl+B / I / U", "Bold / Italic / Underline"),
                ("Ctrl+D", "Open Font Dialog"),
                ("Ctrl+] / Ctrl+[", "Grow / Shrink Font"),
                ("Ctrl+L / E / R / J", "Align Left/Center/Right/Justify"),
                ("Ctrl+1 / 5 / 2", "Line Spacing 1.0 / 1.5 / 2.0"),
                ("Ctrl+Shift+L", "Toggle Bulleted List"),
                ("Ctrl+Alt+1 / 2 / 3", "Apply Heading 1 / 2 / 3"),
                ("Ctrl+Shift+N", "Apply Normal Style"),
                ("Ctrl+F / Ctrl+H", "Find / Find & Replace"),
                ("Ctrl+K", "Insert Hyperlink"),
                ("Ctrl+Shift+E", "Toggle Track Changes"),
                ("Ctrl+Shift+G", "Word Count Statistics"),
                ("Ctrl+Shift+8", "Toggle Formatting Marks"),
                ("Alt+Q / Alt", "Tell Me Palette / Keytips"),
            ];
            for (i, (k, desc)) in pairs.into_iter().enumerate() {
                let col = i / 10;
                let row = i % 10;
                let cx = bx + (col as f32) * 265.0;
                let ry = by + (row as f32) * 30.0;
                cmds.push(UiDrawCmd::Text {
                    font_id: f_bold,
                    font_size_px: 10.5,
                    x: cx,
                    baseline_y: ry + 14.0,
                    color: pal.accent,
                    text: k.to_string(),
                });
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 10.5,
                    x: cx + 108.0,
                    baseline_y: ry + 14.0,
                    color: pal.text,
                    text: desc.to_string(),
                });
            }
        }
        other => {
            draw_extra_modal_content(
                cmds, hits, ctrl, other, pal, f_reg, f_bold, x, y, w, h, hx, hy,
            );
        }
    }

    // Bottom Done / OK button (hidden for dialogs with buttons of their own)
    if !matches!(
        kind,
        ModalDialogKind::SaveChanges | ModalDialogKind::FilePassword | ModalDialogKind::Problem
    ) {
        let ok_r = UiRect::new(x + w - 96.0, y + h - 38.0, 78.0, 28.0);
        cmds.push(UiDrawCmd::FillRoundedRect {
            x: ok_r.x,
            y: ok_r.y,
            w: ok_r.w,
            h: ok_r.h,
            radius: 4.0,
            color: if ok_r.contains(hx, hy) {
                pal.accent_hover
            } else {
                pal.accent
            },
        });
        cmds.push(UiDrawCmd::Text {
            font_id: f_bold,
            font_size_px: 12.0,
            x: ok_r.x + 22.0,
            baseline_y: ok_r.y + 18.5,
            color: Color::WHITE,
            text: "Done".to_string(),
        });
        hits.push(HitTarget {
            rect: ok_r,
            action: WidgetAction::CloseModalDialog,
            tooltip: "Close dialog",
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_pill_btn(
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<HitTarget>,
    r: UiRect,
    label: &str,
    active: bool,
    pal: WordPalette,
    f_reg: FontId,
    f_bold: FontId,
    hx: f32,
    hy: f32,
    action: WidgetAction,
) {
    cmds.push(UiDrawCmd::FillRoundedRect {
        x: r.x,
        y: r.y,
        w: r.w,
        h: r.h,
        radius: 4.0,
        color: if active {
            pal.active_bg
        } else if r.contains(hx, hy) {
            pal.hover_bg
        } else {
            pal.input_bg
        },
    });
    cmds.push(UiDrawCmd::StrokeRoundedRect {
        x: r.x,
        y: r.y,
        w: r.w,
        h: r.h,
        radius: 4.0,
        width: 1.0,
        color: if active { pal.accent } else { pal.border },
    });
    cmds.push(UiDrawCmd::Text {
        font_id: if active { f_bold } else { f_reg },
        font_size_px: 11.0,
        x: r.x + 8.0,
        baseline_y: r.y + r.h * 0.68,
        color: if active { pal.accent } else { pal.text },
        text: label.to_string(),
    });
    hits.push(HitTarget {
        rect: r,
        action,
        tooltip: "",
    });
}

/// Renders a crisp Microsoft Word–style Fluent hover tooltip near the topmost hovered `HitTarget`.
#[allow(clippy::too_many_arguments)]
pub fn draw_hover_tooltip(
    cmds: &mut Vec<UiDrawCmd>,
    hits: &[HitTarget],
    fonts: &FontDatabase,
    pal: WordPalette,
    f_reg: FontId,
    vw: f32,
    vh: f32,
    hx: f32,
    hy: f32,
) {
    if hx < 0.0 || hy < 0.0 {
        return;
    }
    let Some(hit) = hits.iter().rev().find(|h| h.rect.contains(hx, hy)) else {
        return;
    };
    if hit.tooltip.is_empty() {
        return;
    }
    let tw = text_width_px(fonts, f_reg, 11.0, hit.tooltip);
    let box_w = tw + 18.0;
    let box_h = 24.0;
    let bx = (hit.rect.x).clamp(6.0, (vw - box_w - 6.0).max(6.0));
    let mut by = hit.rect.y + hit.rect.h + 6.0;
    if by + box_h > vh - 6.0 {
        by = (hit.rect.y - box_h - 6.0).max(6.0);
    }

    cmds.push(UiDrawCmd::FillRoundedRect {
        x: bx + 2.0,
        y: by + 2.0,
        w: box_w,
        h: box_h,
        radius: 4.0,
        color: Color::rgba(0, 0, 0, 40),
    });
    cmds.push(UiDrawCmd::FillRoundedRect {
        x: bx,
        y: by,
        w: box_w,
        h: box_h,
        radius: 4.0,
        color: Color::rgb(0x20, 0x1F, 0x1E),
    });
    cmds.push(UiDrawCmd::StrokeRoundedRect {
        x: bx,
        y: by,
        w: box_w,
        h: box_h,
        radius: 4.0,
        width: 0.8,
        color: pal.border,
    });
    cmds.push(UiDrawCmd::Text {
        font_id: f_reg,
        font_size_px: 11.0,
        x: bx + 9.0,
        baseline_y: by + 16.0,
        color: Color::WHITE,
        text: hit.tooltip.to_string(),
    });
}

/// Helper to create a clean default Backstage tab shortcut target when needed.
pub fn default_backstage_action() -> WidgetAction {
    WidgetAction::OpenBackstage(BackstageSection::New)
}

/// Text being typed, with a cursor that blinks.
pub(crate) fn with_caret(text: &str, ctrl: &AppController) -> String {
    let caret = if ctrl.caret_visible { "|" } else { "" };
    format!("{text}{caret}")
}
