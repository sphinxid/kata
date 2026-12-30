//! What screen readers are told. The library that passes it on to the systems checks here that it
//! fits together, and answers as it would answer a screen reader.
use std::collections::{BTreeSet, HashSet};

use accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId as Id, Role, TextPosition, TextSelection,
    Toggled, TreeId, TreeUpdate,
};
use accesskit_consumer::Tree;
use kata_model::{DocPos, Selection};
use kata_ui::form::FormAction;
use kata_ui::gallery::Gallery;
use kata_ui::widgets::{HitTarget, build_word_ui_frame};
use kata_ui::{
    ActivePopover, AppController, BackstageSection, COMMANDS, FormKind, ModalDialogKind, Modifiers,
    RibbonCommand, RibbonTab, UiEvent, UiKey, ViewMode, WidgetAction, WordCommand,
};

fn blank() -> AppController {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.use_system_clipboard = false;
    ctrl.handle_event(UiEvent::Resize {
        width: 1400,
        height: 900,
    });
    ctrl
}

fn with_text(lines: &[&str]) -> AppController {
    let mut ctrl = blank();
    for (n, line) in lines.iter().enumerate() {
        if n > 0 {
            press(&mut ctrl, UiKey::Enter, false);
        }
        type_text(&mut ctrl, line);
    }
    ctrl
}

fn type_text(ctrl: &mut AppController, text: &str) {
    ctrl.handle_event(UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 1,
    });
}

fn press(ctrl: &mut AppController, key: UiKey, control: bool) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods: Modifiers {
            ctrl: control,
            ..Modifiers::default()
        },
        timestamp_ms: 1,
    });
}

fn act(ctrl: &mut AppController, action: WidgetAction) {
    ctrl.dispatch_widget_action(action, 0.0, 0.0);
}

fn form(ctrl: &mut AppController, kind: FormKind) {
    act(ctrl, WidgetAction::OpenForm(kind));
    assert!(ctrl.form.is_some(), "{kind:?}");
}

/// Checks that everything belongs together and has a name. The names that are missing are returned.
fn check(name: &str, ctrl: &AppController) -> Vec<String> {
    let update = ctrl.build_accesskit_tree();
    let ids: HashSet<Id> = update.nodes.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids.len(), update.nodes.len(), "{name}: twice the same id");
    let mut held = HashSet::from([Id(1)]);
    for (_, node) in &update.nodes {
        for child in node.children() {
            assert!(ids.contains(child), "{name}: a part is missing");
            assert!(held.insert(*child), "{name}: a part is in two places");
        }
    }
    assert_eq!(held, ids, "{name}: parts that belong to nothing");
    assert!(ids.contains(&update.focus), "{name}: the focus is nowhere");
    let mut wrong = Vec::new();
    for (_, node) in &update.nodes {
        let named = match node.role() {
            Role::TextRun
            | Role::Paragraph
            | Role::ListItem
            | Role::Heading
            | Role::Table
            | Role::Row
            | Role::Cell => true,
            Role::Label | Role::Status => node.value().is_some(),
            _ => node.label().is_some_and(|l| !l.trim().is_empty()),
        };
        if !named {
            let hits = build_word_ui_frame(ctrl).hits.into_iter();
            let same = |h: &HitTarget| {
                node.bounds().is_some_and(|b| {
                    (b.x0 - f64::from(h.rect.x)).abs() + (b.y0 - f64::from(h.rect.y)).abs() < 0.1
                })
            };
            let action = hits.rev().find(same).map(|h| h.action);
            wrong.push(format!("{name}: {:?} {action:?}", node.role()));
        }
    }
    // Panics if something does not fit together.
    let _ = Tree::new(update, true);
    wrong
}

fn find<'a>(update: &'a TreeUpdate, role: Role, label: &str) -> &'a (Id, Node) {
    let fits = |(_, n): &&(Id, Node)| n.role() == role && n.label() == Some(label);
    update.nodes.iter().find(fits).unwrap_or_else(|| {
        let same = update.nodes.iter().filter(|(_, n)| n.role() == role);
        let names: Vec<_> = same.map(|(_, n)| n.label()).collect();
        panic!("no {role:?} {label}, only {names:?}")
    })
}

fn ask(ctrl: &mut AppController, action: Action, target: Id, data: Option<ActionData>) -> bool {
    ctrl.do_accesskit_action(&ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: target,
        data,
    })
}

fn click(ctrl: &mut AppController, role: Role, label: &str) {
    let id = find(&ctrl.build_accesskit_tree(), role, label).0;
    assert!(ask(ctrl, Action::Click, id, None), "{label}");
}

#[test]
fn everything_that_can_be_opened_has_names() {
    let wrong = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for commands in COMMANDS.chunks(COMMANDS.len().div_ceil(4)) {
            let wrong = &wrong;
            scope.spawn(move || {
                for info in commands {
                    let mut ctrl = with_text(&["Alpha beta gamma", "second"]);
                    ctrl.run_word_command(info.command);
                    let tabs = ctrl.form.as_ref().map_or(1, |f| f.tabs.len().max(1));
                    for tab in 0..tabs {
                        if tabs > 1 {
                            let tab = FormAction::Tab(tab);
                            act(&mut ctrl, WidgetAction::Form(Box::new(tab)));
                        }
                        let found = check(info.title, &ctrl);
                        wrong.lock().unwrap().extend(found);
                        // Each list of the dialog, one after the other
                        let frame = build_word_ui_frame(&ctrl);
                        let lists = frame.hits.into_iter().filter(|h| {
                            matches!(&h.action, WidgetAction::Form(a)
                                if matches!(**a, FormAction::Open(_)))
                        });
                        for list in lists {
                            act(&mut ctrl, list.action.clone());
                            let name = format!("{} {:?}", info.title, list.action);
                            wrong.lock().unwrap().extend(check(&name, &ctrl));
                            act(&mut ctrl, list.action);
                        }
                    }
                }
            });
        }
    });
    let mut wrong = wrong.into_inner().unwrap();
    let tabs = [
        RibbonTab::Home,
        RibbonTab::Insert,
        RibbonTab::Draw,
        RibbonTab::Design,
        RibbonTab::Layout,
        RibbonTab::References,
        RibbonTab::Mailings,
        RibbonTab::Review,
        RibbonTab::View,
        RibbonTab::Developer,
        RibbonTab::TableDesign,
        RibbonTab::TableLayout,
        RibbonTab::Equation,
        RibbonTab::Outlining,
    ];
    for tab in tabs {
        let mut ctrl = blank();
        match tab {
            RibbonTab::TableDesign | RibbonTab::TableLayout => {
                act(&mut ctrl, WidgetAction::InsertTable { rows: 2, cols: 2 });
            }
            RibbonTab::Equation => ctrl.run_word_command(WordCommand::NewEquation),
            RibbonTab::Outlining => act(&mut ctrl, WidgetAction::SetViewMode(ViewMode::Outline)),
            _ => {}
        }
        act(&mut ctrl, WidgetAction::SelectTab(tab));
        wrong.extend(check(&format!("{tab:?}"), &ctrl));
        act(
            &mut ctrl,
            WidgetAction::TogglePopover(ActivePopover::More(tab)),
        );
        wrong.extend(check(&format!("More of {tab:?}"), &ctrl));
    }
    for dialog in [
        ModalDialogKind::WordCount,
        ModalDialogKind::Shortcuts,
        ModalDialogKind::GoTo,
        ModalDialogKind::Bookmark,
        ModalDialogKind::Symbol,
        ModalDialogKind::SaveChanges,
        ModalDialogKind::FilePassword,
        ModalDialogKind::FontManager,
        ModalDialogKind::Problem,
    ] {
        let mut ctrl = with_text(&["text"]);
        act(&mut ctrl, WidgetAction::OpenModalDialog(dialog));
        wrong.extend(check(&format!("{dialog:?}"), &ctrl));
    }
    for action in [
        WidgetAction::OpenBackstage(BackstageSection::New),
        WidgetAction::OpenBackstage(BackstageSection::Info),
        WidgetAction::OpenBackstage(BackstageSection::Print),
        WidgetAction::FileOpenDialog,
        WidgetAction::FileSaveAsDialog,
        WidgetAction::OpenFind { with_replace: true },
        WidgetAction::OpenCommandPalette,
        WidgetAction::TogglePopover(ActivePopover::FontFamily),
        WidgetAction::TogglePopover(ActivePopover::FontSize),
        WidgetAction::TogglePopover(ActivePopover::TableGrid),
        WidgetAction::TogglePopover(ActivePopover::Gallery(Gallery::TextEffects)),
        WidgetAction::TogglePopover(ActivePopover::Gallery(Gallery::FontColor)),
        WidgetAction::SetViewMode(ViewMode::Read),
        WidgetAction::SetViewMode(ViewMode::Draft),
    ] {
        let mut ctrl = with_text(&["text"]);
        act(&mut ctrl, action.clone());
        wrong.extend(check(&format!("{action:?}"), &ctrl));
    }
    let mut ctrl = with_text(&["text"]);
    ctrl.handle_event(UiEvent::ContextMenu { x: 500.0, y: 330.0 });
    wrong.extend(check("the menu of the right button", &ctrl));
    let names: BTreeSet<_> = wrong.iter().collect();
    assert!(
        wrong.is_empty(),
        "{} without a name: {names:#?}",
        names.len()
    );
}

#[test]
fn text_and_caret_are_read_as_in_the_document() {
    let mut ctrl = with_text(&["Title of it", "One twö three", "last"]);
    let ids = ctrl.doc.ordered_paragraph_ids();
    ctrl.doc.selection = Selection::caret(DocPos::body(ids[0], 0));
    act(
        &mut ctrl,
        WidgetAction::Ribbon(RibbonCommand::ApplyStyle("Heading1".into())),
    );
    // "twö" is selected; its last letter takes two bytes.
    ctrl.doc.selection = Selection {
        anchor: DocPos::body(ids[1], 4),
        head: DocPos::body(ids[1], 8),
    };
    let update = ctrl.build_accesskit_tree();
    let heading = find(&update, Role::Heading, "Title of it");
    assert_eq!(heading.1.level(), Some(1));
    assert_eq!(update.focus, Id(2), "typing goes to the document");
    let runs: Vec<_> = update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::TextRun)
        .collect();
    for (_, run) in &runs {
        let bytes: usize = run
            .character_lengths()
            .iter()
            .map(|l| usize::from(*l))
            .sum();
        assert_eq!(bytes, run.value().unwrap().len());
        assert_eq!(
            run.character_lengths().len(),
            run.character_positions().unwrap().len()
        );
    }
    let second = &runs[1].1;
    assert_eq!(second.word_starts(), [4, 8]);
    let at = second.character_positions().unwrap();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "{at:?}");

    let tree = Tree::new(update, true);
    let focus = tree.state().focus().unwrap();
    assert!(focus.supports_text_ranges());
    assert_eq!(
        focus.document_range().text(),
        "Title of it\nOne twö three\nlast\n"
    );
    assert_eq!(focus.text_selection().unwrap().text(), "twö");
}

#[test]
fn an_aid_moves_the_caret_types_and_presses_buttons() {
    let mut ctrl = with_text(&["One two three"]);
    let update = ctrl.build_accesskit_tree();
    let run = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::TextRun)
        .unwrap();
    let place = |character_index| TextPosition {
        node: run.0,
        character_index,
    };
    let selection = ActionData::SetTextSelection(TextSelection {
        anchor: place(4),
        focus: place(7),
    });
    assert!(ask(
        &mut ctrl,
        Action::SetTextSelection,
        Id(2),
        Some(selection)
    ));
    let chosen = ctrl.doc.selection;
    assert_eq!((chosen.anchor.byte_offset, chosen.head.byte_offset), (4, 7));

    let bold = |ctrl: &AppController| {
        let update = ctrl.build_accesskit_tree();
        let node = find(&update, Role::Button, "Bold").1.clone();
        assert_eq!(node.keyboard_shortcut(), Some("Ctrl+B"));
        node.toggled()
    };
    assert_eq!(bold(&ctrl), Some(Toggled::False));
    click(&mut ctrl, Role::Button, "Bold");
    assert_eq!(bold(&ctrl), Some(Toggled::True));

    let text = Some(ActionData::Value("2".into()));
    assert!(ask(&mut ctrl, Action::ReplaceSelectedText, Id(2), text));
    let first = ctrl.doc.first_paragraph_id();
    assert_eq!(
        ctrl.doc.paragraph(first).unwrap().plain_text(),
        "One 2 three"
    );

    click(&mut ctrl, Role::Tab, "Insert");
    assert_eq!(ctrl.shown_tab(), RibbonTab::Insert);
    let update = ctrl.build_accesskit_tree();
    assert_eq!(
        find(&update, Role::Tab, "Insert").1.is_selected(),
        Some(true)
    );
    // Nothing happens to what is not there anymore.
    assert!(!ask(&mut ctrl, Action::Click, Id(77), None));
}

#[test]
fn a_dialog_is_read_and_filled_in() {
    let mut ctrl = with_text(&["text"]);
    form(
        &mut ctrl,
        FormKind::Paragraph(kata_ui::forms::Target::Selection),
    );
    let update = ctrl.build_accesskit_tree();
    let dialog = find(&update, Role::Dialog, "Paragraph");
    assert!(dialog.1.is_modal());
    let focus = update.nodes.iter().find(|(id, _)| *id == update.focus);
    assert_ne!(focus.unwrap().1.role(), Role::Window);
    let before = find(&update, Role::SpinButton, "Before").clone();
    assert!(before.1.value().is_some());
    let twelve = Some(ActionData::Value("12 pt".into()));
    assert!(ask(&mut ctrl, Action::SetValue, before.0, twelve));
    let update = ctrl.build_accesskit_tree();
    assert_eq!(update.focus, before.0, "the field has the keyboard");
    let field = find(&update, Role::SpinButton, "Before");
    assert_eq!(field.1.value(), Some("12 pt"));
    assert!(ask(&mut ctrl, Action::Increment, before.0, None));
    click(&mut ctrl, Role::DefaultButton, "OK");
    assert!(ctrl.form.is_none());
    let first = ctrl.doc.first_paragraph_id();
    let props = ctrl.doc.resolve_paragraph_props(first).unwrap();
    assert_eq!(props.space_before.0, 18 * 20);
}

#[test]
fn menus_and_tables_are_told() {
    let mut ctrl = blank();
    act(&mut ctrl, WidgetAction::InsertTable { rows: 2, cols: 3 });
    type_text(&mut ctrl, "pear");
    let update = ctrl.build_accesskit_tree();
    let table = update.nodes.iter().find(|(_, n)| n.role() == Role::Table);
    let table = &table.unwrap().1;
    assert_eq!(
        (table.row_count(), table.column_count()),
        (Some(2), Some(3))
    );
    let cells = update.nodes.iter().filter(|(_, n)| n.role() == Role::Cell);
    assert_eq!(cells.count(), 6);

    act(&mut ctrl, WidgetAction::SelectTab(RibbonTab::Home));
    click(&mut ctrl, Role::Button, "Underline: more choices");
    let update = ctrl.build_accesskit_tree();
    assert!(update.nodes.iter().any(|(_, n)| n.role() == Role::Menu));
    click(&mut ctrl, Role::MenuItem, "Wave");
}
