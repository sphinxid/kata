//! Every button Word has on its ribbon, one by one: it is there, has an icon and a name.

use kata_render::UiDrawCmd;
use kata_ui::commands::WordCommand;
use kata_ui::controller::{AppController, RibbonCommand, RibbonTab, UiEvent, ViewMode};
use kata_ui::gallery::Gallery;
use kata_ui::widgets::{ActivePopover, HitTarget, WidgetAction, build_word_ui_frame};

fn blank() -> AppController {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.use_system_clipboard = false;
    ctrl
}

fn act(ctrl: &mut AppController, action: WidgetAction) {
    ctrl.dispatch_widget_action(action, 300.0, 80.0);
}

/// The buttons of the open tab.
fn buttons(ctrl: &AppController) -> Vec<HitTarget> {
    let hits = build_word_ui_frame(ctrl).hits;
    let ribbon = |h: &HitTarget| h.rect.y > 63.0 && h.rect.y + h.rect.h < 164.0;
    hits.into_iter().filter(ribbon).collect()
}

/// Names of Word's buttons, as its help pages have them. Where Kata's name says more, the
/// beginning is the same.
const WORD: &[(RibbonTab, &[&str])] = &[
    (
        RibbonTab::Home,
        &[
            "Paste",
            "Cut",
            "Copy",
            "Format Painter",
            "Clipboard Pane",
            "Font",
            "Font Size",
            "Increase Font Size",
            "Decrease Font Size",
            "Change Case",
            "Clear All Formatting",
            "Bold",
            "Italic",
            "Underline",
            "Underline: more choices",
            "Strikethrough",
            "Subscript",
            "Superscript",
            "Text Effects",
            "Text Highlight Color",
            "Text Highlight Color: more choices",
            "Font Color",
            "Font Color: more choices",
            "Font dialog",
            "Bullets",
            "Bullets: more choices",
            "Numbering",
            "Numbering: more choices",
            "Multilevel List",
            "Decrease Indent",
            "Increase Indent",
            "Left-to-Right Text Direction",
            "Right-to-Left Text Direction",
            "Sort",
            "Show/Hide Formatting Marks",
            "Align Left",
            "Center",
            "Align Right",
            "Justify",
            "Line and Paragraph Spacing",
            "Text Background Color (Shading)",
            "Text Background Color (Shading): more choices",
            "Borders",
            "Borders: more choices",
            "Paragraph dialog",
            "Normal",
            "Heading 1",
            "All Styles",
            "New Style",
            "Styles Pane",
            "Find",
            "Replace",
            "Select",
            "Editor",
        ],
    ),
    (
        RibbonTab::Insert,
        &[
            "Cover Page",
            "Blank Page",
            "Page Break",
            "Table",
            "Pictures",
            "Shapes",
            "Icons",
            "SmartArt",
            "Chart",
            "Screenshot",
            "Link",
            "Bookmark",
            "Cross-reference",
            "Comment",
            "Header",
            "Footer",
            "Page Number",
            "Text Box",
            "Quick Parts",
            "WordArt",
            "Drop Cap",
            "Signature Line",
            "Date & Time",
            "Object",
            "Equation",
            "Symbol",
        ],
    ),
    (
        RibbonTab::Draw,
        &[
            "Select",
            "Lasso Select",
            "Eraser",
            "Pen",
            "Pencil",
            "Highlighter",
            "Add Pen",
            "Color & Thickness",
            "Ink to Shape",
            "Drawing Canvas",
            "Ink Replay",
        ],
    ),
    (
        RibbonTab::Design,
        &[
            "Themes",
            "Style Sets",
            "Colors",
            "Fonts",
            "Paragraph Spacing",
            "Set as Default",
            "Watermark",
            "Page Color",
            "Page Borders",
        ],
    ),
    (
        RibbonTab::Layout,
        &[
            "Margins",
            "Orientation",
            "Size",
            "Columns",
            "Breaks",
            "Line Numbers",
            "Hyphenation",
            "Page Setup dialog",
            "Indent left",
            "Indent right",
            "Space before",
            "Space after",
            "Position",
            "Wrap Text",
            "Bring Forward",
            "Send Backward",
            "Selection Pane",
            "Align",
            "Group",
            "Rotate",
        ],
    ),
    (
        RibbonTab::References,
        &[
            "Table of Contents",
            "Add Text",
            "Update Table",
            "Insert Footnote",
            "Insert Endnote",
            "Next Footnote",
            "Show Notes",
            "Footnote and Endnote dialog",
            "Insert Citation",
            "Manage Sources",
            "Style",
            "Bibliography",
            "Insert Caption",
            "Insert Table of Figures",
            "Cross-reference",
            "Mark Entry",
            "Insert Index",
            "Update Index",
            "Mark Citation",
            "Insert Table of Authorities",
        ],
    ),
    (
        RibbonTab::Mailings,
        &[
            "Envelopes",
            "Labels",
            "Start Mail Merge",
            "Select Recipients",
            "Edit Recipient List",
            "Highlight Merge Fields",
            "Address Block",
            "Greeting Line",
            "Insert Merge Field",
            "Rules",
            "Match Fields",
            "Update Labels",
            "Preview Results",
            "First Record",
            "Previous Record",
            "Go to Record",
            "Next Record",
            "Last Record",
            "Find Recipient",
            "Check for Errors",
            "Finish & Merge",
        ],
    ),
    (
        RibbonTab::Review,
        &[
            "Spelling & Grammar",
            "Thesaurus",
            "Word Count",
            "Read Aloud",
            "Check Accessibility",
            "Language",
            "New Comment",
            "Delete",
            "Previous Comment",
            "Next Comment",
            "Show Comments",
            "Reply",
            "Resolve",
            "Track Changes",
            "Display for Review",
            "Show Markup",
            "Reviewing Pane",
            "Track Changes Options",
            "Accept",
            "Reject",
            "Previous Change",
            "Next Change",
            "Compare",
            "Protect",
            "Restrict Editing",
            "Hide Ink",
        ],
    ),
    (
        RibbonTab::View,
        &[
            "Read Mode",
            "Print Layout",
            "Web Layout",
            "Outline",
            "Draft",
            "Focus",
            "Immersive Reader",
            "Vertical",
            "Side to Side",
            "Ruler",
            "Gridlines",
            "Navigation Pane",
            "Zoom",
            "100%",
            "One Page",
            "Multiple Pages",
            "Page Width",
            "New Window",
            "Arrange All",
            "Split",
            "View Side by Side",
            "Synchronous Scrolling",
            "Reset Window Position",
            "Switch Windows",
            "Properties",
        ],
    ),
    (
        RibbonTab::Developer,
        &[
            "Rich Text",
            "Plain Text",
            "Picture",
            "Building Block Gallery",
            "Check Box",
            "Combo Box",
            "Drop-Down List",
            "Date Picker",
            "Repeating Section",
            "Design Mode",
            "Properties",
            "Group",
            "Restrict Editing",
            "Document Template",
        ],
    ),
    (
        RibbonTab::TableDesign,
        &[
            "Header Row",
            "Total Row",
            "Banded Rows",
            "First Column",
            "Last Column",
            "Banded Columns",
            "Use this table style",
            "All Styles",
            "Shading",
            "Line Style",
            "Line Weight",
            "Pen Color",
            "Borders",
            "Border Painter",
            "Borders and Shading dialog",
        ],
    ),
    (
        RibbonTab::TableLayout,
        &[
            "Select",
            "View Gridlines",
            "Properties",
            "Draw Table",
            "Eraser",
            "Delete",
            "Insert Above",
            "Insert Below",
            "Insert Left",
            "Insert Right",
            "Merge Cells",
            "Split Cells",
            "Split Table",
            "AutoFit",
            "Row Height",
            "Column Width",
            "Distribute Rows",
            "Distribute Columns",
            "Align Top Left",
            "Align Center",
            "Align Bottom Right",
            "Text Direction",
            "Cell Margins",
            "Sort",
            "Repeat Header Rows",
            "Convert to Text",
            "Formula",
        ],
    ),
    (
        RibbonTab::Equation,
        &[
            "Equation",
            "Unicode",
            "LaTeX",
            "Normal Text",
            "Convert",
            "All Symbols",
            "Fraction",
            "Script",
            "Radical",
            "Integral",
            "Large Operator",
            "Bracket",
            "Function",
            "Accent",
            "Limit and Log",
            "Operator",
            "Matrix",
        ],
    ),
    (
        RibbonTab::HeaderFooter,
        &[
            "Header",
            "Footer",
            "Page Number",
            "Date & Time",
            "Document Info",
            "Quick Parts",
            "Pictures",
            "Go to Header",
            "Go to Footer",
            "Previous Section",
            "Next Section",
            "Link to Previous",
            "Different First Page",
            "Different Odd & Even Pages",
            "Header & Footer Position",
            "Close Header & Footer",
        ],
    ),
    (
        RibbonTab::Outlining,
        &[
            "Promote to Heading 1",
            "Promote",
            "Outline Level",
            "Demote",
            "Demote to Body Text",
            "Move Up",
            "Move Down",
            "Expand",
            "Collapse",
            "Show Level",
            "Show Text Formatting",
            "Show First Line Only",
            "Close Outline View",
        ],
    ),
    (
        RibbonTab::PictureFormat,
        &[
            "Remove Background",
            "Corrections",
            "Color",
            "Artistic Effects",
            "Transparency",
            "Compress Pictures",
            "Change Picture",
            "Reset Picture",
            "Picture Styles",
            "Picture Border",
            "Picture Effects",
            "Alt Text",
            "Position",
            "Wrap Text",
            "Bring Forward",
            "Send Backward",
            "Selection Pane",
            "Align",
            "Group",
            "Rotate",
            "Crop",
            "Height",
            "Width",
        ],
    ),
    (
        RibbonTab::ShapeFormat,
        &[
            "Shapes",
            "Edit Shape",
            "Text Box",
            "Shape Styles",
            "Shape Fill",
            "Shape Outline",
            "Shape Effects",
            "Quick Styles",
            "Text Fill",
            "Text Outline",
            "Text Effects",
            "Text Direction",
            "Align Text",
            "Create Link",
            "Alt Text",
            "Position",
            "Wrap Text",
            "Height",
            "Width",
        ],
    ),
    (
        RibbonTab::ChartDesign,
        &[
            "Quick Layout",
            "Chart Title",
            "Axis Titles",
            "Legend",
            "Data Labels",
            "Axes",
            "Gridlines",
            "Change Colors",
            "Chart Styles",
            "Switch Row/Column",
            "Edit Data",
            "Change Chart Type",
        ],
    ),
    (
        RibbonTab::SmartArtDesign,
        &[
            "Add Shape",
            "Text Pane",
            "Promote",
            "Demote",
            "Move Up",
            "Move Down",
            "Right to Left",
            "Layouts",
            "Change Colors",
            "SmartArt Styles",
            "Reset Graphic",
        ],
    ),
];

/// A document in which a tab shows.
fn with_tab(tab: RibbonTab) -> AppController {
    let mut ctrl = blank();
    match tab {
        RibbonTab::TableDesign | RibbonTab::TableLayout => {
            act(&mut ctrl, WidgetAction::InsertTable { rows: 3, cols: 3 });
        }
        RibbonTab::Equation => ctrl.run_word_command(WordCommand::NewEquation),
        RibbonTab::Outlining => act(&mut ctrl, WidgetAction::SetViewMode(ViewMode::Outline)),
        _ => {}
    }
    act(&mut ctrl, WidgetAction::SelectTab(tab));
    assert_eq!(ctrl.shown_tab(), tab);
    ctrl
}

#[test]
fn every_button_of_word_is_on_its_tab() {
    let mut missing = Vec::new();
    for (tab, names) in WORD {
        let mut ctrl = with_tab(*tab);
        ctrl.handle_event(UiEvent::Resize {
            width: 1920,
            height: 1000,
        });
        let shown = buttons(&ctrl);
        for name in *names {
            let there = shown.iter().any(|h| {
                let rest = h.tooltip.strip_prefix(name);
                rest.is_some_and(|r| r.is_empty() || r.starts_with([':', ' ', '.']))
            });
            if !there {
                missing.push(format!("{tab:?}: {name}"));
            }
        }
    }
    assert!(missing.is_empty(), "missing: {missing:#?}");
}

/// No button without a picture, and none that hides another one.
#[test]
fn buttons_have_icons_and_do_not_overlap() {
    for (tab, _) in WORD {
        for width in [1920, 1366, 1200, 900] {
            let mut ctrl = with_tab(*tab);
            ctrl.handle_event(UiEvent::Resize { width, height: 900 });
            let frame = build_word_ui_frame(&ctrl);
            let icons: Vec<(f32, f32)> = frame
                .front
                .iter()
                .filter_map(|c| match c {
                    UiDrawCmd::Drawing { x, y, dpi, .. } => {
                        let half = dpi / 96.0 * 10.0;
                        Some((x + half, y + half))
                    }
                    _ => None,
                })
                .collect();
            let shown = buttons(&ctrl);
            assert!(!shown.is_empty(), "{tab:?}");
            for (n, a) in shown.iter().enumerate() {
                assert!(!a.tooltip.is_empty(), "{tab:?}: {:?} has no name", a.action);
                for b in &shown[n + 1..] {
                    let apart = a.rect.x + a.rect.w <= b.rect.x + 0.6
                        || b.rect.x + b.rect.w <= a.rect.x + 0.6
                        || a.rect.y + a.rect.h <= b.rect.y + 0.6
                        || b.rect.y + b.rect.h <= a.rect.y + 0.6;
                    let inside = b.tooltip.contains("a tab") || a.action == b.action;
                    let arrow = matches!(b.action, WidgetAction::TurnRibbon(_));
                    assert!(
                        apart || inside || arrow,
                        "{tab:?} {width}: {} and {}",
                        a.tooltip,
                        b.tooltip
                    );
                }
                let opens = matches!(
                    a.action,
                    WidgetAction::TogglePopover(ActivePopover::Gallery(g)) if g != Gallery::PenOptions
                );
                if opens
                    && !a.tooltip.contains("more choices")
                    && a.rect.h < 26.0
                    && a.rect.w < 60.0
                {
                    let with = icons.iter().any(|(x, y)| a.rect.contains(*x, *y));
                    assert!(with, "{tab:?}: {} has no icon", a.tooltip);
                }
            }
        }
    }
}

/// In a usual window nothing needs to be scrolled into view.
#[test]
fn every_tab_fits() {
    for (tab, _) in WORD {
        let mut ctrl = with_tab(*tab);
        ctrl.handle_event(UiEvent::Resize {
            width: 1200,
            height: 800,
        });
        let shown = buttons(&ctrl);
        let turned = shown
            .iter()
            .any(|h| matches!(h.action, WidgetAction::TurnRibbon(_)));
        assert!(!turned, "{tab:?} is wider than the window");
    }
}

/// A menu opens right below its button.
#[test]
fn menus_open_below_their_buttons() {
    let mut ctrl = blank();
    act(&mut ctrl, WidgetAction::SelectTab(RibbonTab::Layout));
    let find = |ctrl: &AppController, name: &str| {
        let shown = buttons(ctrl);
        let found = shown.into_iter().find(|h| h.tooltip.starts_with(name));
        found.unwrap_or_else(|| panic!("no {name}"))
    };
    for name in ["Margins", "Columns", "Breaks", "Hyphenation"] {
        let button = find(&ctrl, name);
        let (x, y) = (button.rect.x + 5.0, button.rect.y + 5.0);
        ctrl.dispatch_widget_action(button.action.clone(), x, y);
        let hits = build_word_ui_frame(&ctrl).hits;
        let menu = hits
            .iter()
            .rfind(|h| h.action == WidgetAction::Noop && h.rect.w > 150.0)
            .expect("a menu");
        assert!((menu.rect.x - button.rect.x).abs() < 1.0, "{name}");
        let gap = menu.rect.y - button.rect.y - button.rect.h;
        assert!((0.0..8.0).contains(&gap), "{name}: {gap}");
        ctrl.dispatch_widget_action(button.action, x, y);
        assert!(ctrl.active_popover.is_none());
    }
}

fn texts(ctrl: &AppController) -> Vec<String> {
    let front = build_word_ui_frame(ctrl).front;
    let texts = front.into_iter().filter_map(|c| match c {
        UiDrawCmd::Text { text, .. } => Some(text),
        _ => None,
    });
    texts.collect()
}

/// The hint of a button would hide the title of the menu it opened.
#[test]
fn no_hint_over_an_open_menu() {
    let mut ctrl = blank();
    let name = "Font Color: more choices";
    let button = buttons(&ctrl).into_iter().find(|h| h.tooltip == name);
    let button = button.expect("the arrow");
    let (x, y) = (button.rect.x + 4.0, button.rect.y + 6.0);
    ctrl.handle_event(UiEvent::PointerMove { x, y });
    assert!(texts(&ctrl).iter().any(|t| t == name), "a hint before");
    ctrl.dispatch_widget_action(button.action, x, y);
    let shown = texts(&ctrl);
    assert!(shown.iter().any(|t| t == "Theme Colors"));
    assert!(!shown.iter().any(|t| t == name), "none over the menu");
}

/// Labels go only where there is no room for them.
#[test]
fn labels_stay_where_there_is_room() {
    let label = |width, name: &str| {
        let mut ctrl = with_tab(RibbonTab::View);
        ctrl.handle_event(UiEvent::Resize { width, height: 900 });
        texts(&ctrl).iter().any(|t| t == name)
    };
    for name in ["Dark Page", "High Contrast", "Split", "Navigation Pane"] {
        assert!(label(1920, name), "{name}");
    }
    assert!(!label(900, "Dark Page"), "a small window has icons only");
}

/// Text in a cell goes up, down, left and right with one button and one undo.
#[test]
fn cells_place_their_text_in_one_step() {
    let mut ctrl = with_tab(RibbonTab::TableLayout);
    let look = |ctrl: &AppController| {
        let table = ctrl.doc.tables.values().next().expect("a table");
        let para = ctrl.doc.selection.head.paragraph;
        let align = ctrl.doc.paragraph(para).expect("text").props.alignment;
        (table.rows[0].cells[0].v_align, align)
    };
    let before = look(&ctrl);
    let button = buttons(&ctrl)
        .into_iter()
        .find(|h| h.tooltip.starts_with("Align Bottom Right"));
    act(&mut ctrl, button.expect("a button").action);
    let after = look(&ctrl);
    assert_eq!(after.0, kata_model::CellVerticalAlign::Bottom);
    assert_eq!(after.1, Some(kata_model::Alignment::Right));
    act(&mut ctrl, WidgetAction::Ribbon(RibbonCommand::Undo));
    assert_eq!(look(&ctrl), before);
}
