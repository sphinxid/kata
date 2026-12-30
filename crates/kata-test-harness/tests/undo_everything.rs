//! Every change to the document must be one undo step, must reach the recovery journal, and must
//! leave the document editable.
use kata_model::{Block, DocOp, DocPos, Document, Selection};
use kata_primitives::{Color, NodeId};
use kata_ui::{
    AppController, FormAction, FormKind, Modifiers, RibbonCommand, UiEvent, UiKey, WidgetAction,
    WordCommand as C,
};

fn ctrl_key(ctrl: &mut AppController, key: char) {
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Char(key),
        mods: Modifiers {
            ctrl: true,
            shift: false,
            alt: false,
            meta: false,
        },
        timestamp_ms: 1,
    });
}

fn type_text(ctrl: &mut AppController, text: &str) {
    ctrl.handle_event(UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 1,
    });
}

/// Document content without bookkeeping such as revision numbers and history.
fn content(doc: &Document) -> impl PartialEq + std::fmt::Debug + use<> {
    let tables: Vec<_> = doc
        .sections
        .iter()
        .flat_map(|s| &s.blocks)
        .filter_map(|b| match b {
            Block::Table(id) => doc.tables.get(id).cloned(),
            Block::Paragraph(_) => None,
        })
        .collect();
    (
        doc.sections.clone(),
        doc.paragraphs.clone(),
        tables,
        doc.floats.clone(),
        doc.footnotes.clone(),
        doc.bookmarks.clone(),
        doc.media.clone(),
    )
}

fn table_doc() -> (AppController, NodeId) {
    let mut ctrl = AppController::new_blank_deterministic();
    type_text(&mut ctrl, "intro");
    ctrl.handle_event(UiEvent::RibbonAction(RibbonCommand::InsertTable {
        rows: 3,
        cols: 3,
    }));
    let id = *ctrl.doc.tables.keys().next().unwrap();
    caret_in(&mut ctrl, id, 1, 1);
    type_text(&mut ctrl, "cell");
    (ctrl, id)
}

fn caret_in(ctrl: &mut AppController, table: NodeId, row: usize, cell: usize) {
    let Block::Paragraph(p) = ctrl.doc.tables[&table].rows[row].cells[cell].blocks[0] else {
        panic!("paragraph expected");
    };
    ctrl.doc.selection = Selection::caret(DocPos::body(p, 0));
}

/// Runs `edit`, then checks undo, redo, recovery and that typing still works.
fn check(name: &str, ctrl: &mut AppController, edit: impl FnOnce(&mut AppController)) {
    // What a recovery starts from: the document as it was, plus the journal.
    let mut recovered = ctrl.doc.clone();
    let _ = ctrl.drain_wal_records();
    let before = content(&ctrl.doc);
    let steps = ctrl.doc.undo_stack.undo.len();

    edit(ctrl);
    let after = content(&ctrl.doc);
    assert_ne!(before, after, "{name}: nothing happened");
    ctrl.doc
        .check_invariants()
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(
        ctrl.doc.undo_stack.undo.len(),
        steps + 1,
        "{name}: one undo step"
    );

    ctrl_key(ctrl, 'z');
    assert_eq!(content(&ctrl.doc), before, "{name}: undo");
    ctrl_key(ctrl, 'y');
    assert_eq!(content(&ctrl.doc), after, "{name}: redo");

    let para = ctrl.doc.first_paragraph_id();
    ctrl.doc.selection = Selection::caret(DocPos::body(para, 0));
    type_text(ctrl, "typed ");
    let text = ctrl.doc.paragraph(para).unwrap().plain_text();
    assert!(text.starts_with("typed "), "{name}: typing is dead");

    for (ops, selection) in ctrl.drain_wal_records() {
        let json = serde_json::to_vec(&ops).unwrap();
        let ops: Vec<DocOp> = serde_json::from_slice(&json).unwrap();
        recovered
            .replay_transaction_ops(&ops, selection)
            .unwrap_or_else(|e| panic!("{name}: recovery: {e}"));
    }
    assert_eq!(content(&recovered), content(&ctrl.doc), "{name}: recovery");
}

fn act(action: WidgetAction) -> impl FnOnce(&mut AppController) {
    move |ctrl| ctrl.dispatch_widget_action(action, 0.0, 0.0)
}

#[test]
fn table_edits() {
    for (name, action) in [
        ("row below", WidgetAction::TableInsertRowBelow),
        ("row above", WidgetAction::TableInsertRowAbove),
        ("delete row", WidgetAction::TableDeleteRow),
        ("delete column", WidgetAction::TableDeleteCol),
        ("column left", WidgetAction::TableInsertColLeft),
        ("column right", WidgetAction::TableInsertColRight),
        (
            "shade",
            WidgetAction::TableShadeCell(Some(Color::rgb(1, 2, 3))),
        ),
        ("style", WidgetAction::Word(C::TableStyle(30))),
        ("header row", WidgetAction::TableToggleHeaderRow),
        ("banded rows", WidgetAction::TableToggleBandedRows),
        (
            "cell align",
            WidgetAction::TableSetCellVAlign(kata_model::CellVerticalAlign::Center),
        ),
        (
            "autofit",
            WidgetAction::Word(C::AutoFit(kata_model::TableAutoFit::Contents)),
        ),
        ("turned text", WidgetAction::Word(C::TurnCellText)),
        (
            "all borders",
            WidgetAction::Word(C::CellLines(kata_ui::CellLines::All)),
        ),
        (
            "cells left",
            WidgetAction::Word(C::DeleteCells(kata_ui::DeleteCells::ShiftLeft)),
        ),
        (
            "cells up",
            WidgetAction::Word(C::DeleteCells(kata_ui::DeleteCells::ShiftUp)),
        ),
        ("quick table inside", WidgetAction::Word(C::QuickTable(1))),
    ] {
        let (mut ctrl, table) = table_doc();
        caret_in(&mut ctrl, table, 1, 1);
        check(name, &mut ctrl, act(action));
    }
}

#[test]
fn merged_cells_split_and_columns_follow_the_grid() {
    let (mut ctrl, table) = table_doc();
    caret_in(&mut ctrl, table, 1, 0);
    act(WidgetAction::Word(C::SelectRow))(&mut ctrl);
    act(WidgetAction::Word(C::MergeCells))(&mut ctrl);
    caret_in(&mut ctrl, table, 1, 0);
    check("split", &mut ctrl, |ctrl| {
        act(WidgetAction::OpenForm(FormKind::SplitCells))(ctrl);
        act(WidgetAction::Form(Box::new(FormAction::Ok)))(ctrl);
    });

    // A new column in the middle widens a merged cell instead of cutting through it.
    let (mut ctrl, table) = table_doc();
    caret_in(&mut ctrl, table, 1, 0);
    act(WidgetAction::Word(C::SelectRow))(&mut ctrl);
    act(WidgetAction::Word(C::MergeCells))(&mut ctrl);
    caret_in(&mut ctrl, table, 0, 1);
    check(
        "column through merge",
        &mut ctrl,
        act(WidgetAction::TableInsertColRight),
    );
    let t = &ctrl.doc.tables[&table];
    assert_eq!(t.grid_cols.len(), 4);
    for row in &t.rows {
        let covered: u16 = row.cells.iter().map(|c| c.grid_span).sum();
        assert_eq!(covered, 4);
    }
    assert_eq!(t.rows[1].cells.len(), 1);
}

#[test]
fn dragging_table_borders() {
    use kata_ui::controller::DragMode;
    let modes: [fn(NodeId) -> DragMode; 3] = [
        |table_id| DragMode::TableResizeCol {
            table_id,
            col_idx: 0,
            last_x: 100.0,
        },
        |table_id| DragMode::TableResizeRow {
            table_id,
            row_idx: 1,
            last_y: 100.0,
        },
        |table_id| DragMode::TableResizeCorner {
            table_id,
            last_x: 100.0,
            last_y: 100.0,
        },
    ];
    for mode in modes {
        let (mut ctrl, table) = table_doc();
        check("drag", &mut ctrl, |ctrl| {
            ctrl.drag_mode = mode(table);
            for step in 1..=5 {
                let at = 100.0 + 10.0 * step as f32;
                ctrl.handle_event(UiEvent::PointerMove { x: at, y: at });
            }
            ctrl.handle_event(UiEvent::PointerUp { x: 150.0, y: 150.0 });
        });

        // Escape puts everything back.
        let before = content(&ctrl.doc);
        let steps = ctrl.doc.undo_stack.undo.len();
        ctrl.drag_mode = mode(table);
        ctrl.handle_event(UiEvent::PointerMove { x: 180.0, y: 180.0 });
        ctrl.handle_event(UiEvent::KeyDown {
            key: UiKey::Escape,
            mods: Modifiers::default(),
            timestamp_ms: 1,
        });
        ctrl.handle_event(UiEvent::PointerUp { x: 180.0, y: 180.0 });
        assert_eq!(content(&ctrl.doc), before);
        assert_eq!(ctrl.doc.undo_stack.undo.len(), steps);
    }
}

#[test]
fn headers_notes_sorting_and_fields() {
    for (name, action) in [
        (
            "header",
            WidgetAction::InsertHeaderFooter { is_header: true },
        ),
        (
            "footer",
            WidgetAction::InsertHeaderFooter { is_header: false },
        ),
        ("footnote", WidgetAction::InsertFootnote),
        ("sort", WidgetAction::SortParagraphs { ascending: true }),
    ] {
        let mut ctrl = AppController::new_blank_deterministic();
        for word in ["pear", "apple", "zebra", "mango"] {
            type_text(&mut ctrl, word);
            ctrl.handle_event(UiEvent::KeyDown {
                key: UiKey::Enter,
                mods: Modifiers::default(),
                timestamp_ms: 1,
            });
        }
        check(name, &mut ctrl, act(action));
    }
}

#[test]
fn inserting_a_header_twice_keeps_the_first() {
    let mut ctrl = AppController::new_blank_deterministic();
    act(WidgetAction::InsertHeaderFooter { is_header: true })(&mut ctrl);
    let before = content(&ctrl.doc);
    act(WidgetAction::InsertHeaderFooter { is_header: true })(&mut ctrl);
    assert_eq!(content(&ctrl.doc), before);
    assert!(ctrl.editing_header_footer);
}

#[test]
fn undone_edits_do_not_come_back_after_recovery() {
    let mut ctrl = AppController::new_blank_deterministic();
    let mut recovered = ctrl.doc.clone();
    let _ = ctrl.drain_wal_records();
    type_text(&mut ctrl, "keep");
    ctrl.handle_event(UiEvent::RibbonAction(RibbonCommand::InsertTable {
        rows: 1,
        cols: 1,
    }));
    ctrl_key(&mut ctrl, 'z');
    for (ops, selection) in ctrl.drain_wal_records() {
        recovered.replay_transaction_ops(&ops, selection).unwrap();
    }
    assert_eq!(content(&recovered), content(&ctrl.doc));
}

// ------------------------------------------------------------------------------ crash recovery

mod crash {
    use super::*;
    use kata_app::{RecoverySession, attach_recovery, find_abandoned};
    use kata_ui::SessionKeeper;

    fn picture() -> Vec<u8> {
        let mut out = Vec::new();
        image::RgbImage::new(40, 20)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    fn work(ctrl: &mut AppController, session: &mut RecoverySession) {
        type_text(ctrl, "First ");
        session.sync(ctrl);
        assert!(ctrl.insert_picture_bytes(picture(), "p"));
        session.sync(ctrl);
        ctrl.handle_event(UiEvent::RibbonAction(RibbonCommand::InsertTable {
            rows: 2,
            cols: 2,
        }));
        session.sync(ctrl);
        ctrl_key(ctrl, 'z');
        type_text(ctrl, "last");
        session.sync(ctrl);
    }

    #[test]
    fn unsaved_work_comes_back_once_and_survives_a_second_crash() {
        let root = tempfile::tempdir().unwrap();
        let mut ctrl = AppController::new_blank_deterministic();
        let mut session = attach_recovery(&mut ctrl, root.path()).unwrap();
        work(&mut ctrl, &mut session);
        assert!(find_abandoned(root.path()).is_empty(), "still running");
        drop(session); // crash: nothing is cleaned up

        for _ in 0..2 {
            let mut next = AppController::new_blank_deterministic();
            let session = attach_recovery(&mut next, root.path()).unwrap();
            assert_eq!(content(&next.doc), content(&ctrl.doc));
            assert_eq!(next.doc.media, ctrl.doc.media);
            assert!(next.dirty_since_save);
            assert!(next.status_message.as_ref().unwrap().contains("Recovered"));
            drop(session);
        }

        let mut next = AppController::new_blank_deterministic();
        let mut session = attach_recovery(&mut next, root.path()).unwrap();
        next.save_file_path(&root.path().join("saved.docx"));
        session.sync(&mut next);
        session.finish();
        assert!(
            find_abandoned(root.path()).is_empty(),
            "saved work is not offered again"
        );
    }

    #[test]
    fn only_the_matching_file_is_replaced_by_recovered_work() {
        let root = tempfile::tempdir().unwrap();
        let recovery = root.path().join("recovery");
        let (mine, other) = (
            root.path().join("mine.docx"),
            root.path().join("other.docx"),
        );
        let mut ctrl = AppController::new_blank_deterministic();
        ctrl.save_file_path(&other);
        ctrl.save_file_path(&mine);
        let mut session = attach_recovery(&mut ctrl, &recovery).unwrap();
        work(&mut ctrl, &mut session);
        drop(session);

        let open = |path: &std::path::Path| {
            let mut next = AppController::new_blank_deterministic();
            next.open_file_path(path);
            let session = attach_recovery(&mut next, &recovery);
            (next, session)
        };
        let (unrelated, session) = open(&other);
        assert!(!unrelated.dirty_since_save);
        assert!(
            unrelated
                .status_message
                .as_ref()
                .unwrap()
                .contains("waiting")
        );
        drop(session);
        let (recovered, _session) = open(&mine);
        assert_eq!(content(&recovered.doc), content(&ctrl.doc));
        assert_eq!(recovered.current_file.as_deref(), Some(mine.as_path()));
    }

    #[test]
    fn other_lost_work_can_be_chosen_from_the_list() {
        let root = tempfile::tempdir().unwrap();
        for text in ["older", "newer"] {
            let mut ctrl = AppController::new_blank_deterministic();
            let mut session = RecoverySession::start(root.path()).unwrap();
            type_text(&mut ctrl, text);
            session.sync(&mut ctrl);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let mut next = AppController::new_blank_deterministic();
        let mut session = attach_recovery(&mut next, root.path()).unwrap();
        let text = |c: &AppController| {
            let first = c.doc.first_paragraph_id();
            c.doc.paragraph(first).unwrap().plain_text()
        };
        assert_eq!(text(&next), "newer");
        assert_eq!(next.lost_work.len(), 1);
        next.dirty_since_save = false;
        session.sync(&mut next);
        next.lost_request = Some(kata_ui::LostRequest::Recover(
            next.lost_work[0].folder.clone(),
        ));
        session.sync(&mut next);
        assert_eq!(text(&next), "older");
        assert!(next.dirty_since_save && next.lost_work.is_empty());
        next.dirty_since_save = false;
        session.sync(&mut next);
        assert!(find_abandoned(root.path()).is_empty());
    }

    #[test]
    fn damaged_recovery_data_does_not_block_the_app() {
        let root = tempfile::tempdir().unwrap();
        let bad = root.path().join("123-456");
        std::fs::create_dir(&bad).unwrap();
        std::fs::write(bad.join("snapshot.json"), b"{ not json").unwrap();
        std::fs::write(bad.join("lock"), b"").unwrap();
        let mut ctrl = AppController::new_blank_deterministic();
        assert!(attach_recovery(&mut ctrl, root.path()).is_some());
        assert!(!ctrl.dirty_since_save);
        assert!(
            root.path().join("123-456.damaged").exists(),
            "kept for inspection"
        );
        assert!(find_abandoned(root.path()).is_empty());
    }

    #[test]
    fn only_old_empty_sessions_are_cleaned_up() {
        let root = tempfile::tempdir().unwrap();
        let hour_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        for (name, file, old) in [
            ("1-1", "lock", true),
            ("2-2", "lock", false),
            ("3-3", "somebody-elses.txt", true),
        ] {
            let dir = root.path().join(name);
            std::fs::create_dir(&dir).unwrap();
            let file = std::fs::File::create(dir.join(file)).unwrap();
            if old {
                file.set_modified(hour_ago).unwrap();
            }
        }
        assert!(find_abandoned(root.path()).is_empty());
        let left = |name: &str| root.path().join(name).exists();
        assert!(!left("1-1"));
        assert!(left("2-2"), "may be starting right now");
        assert!(left("3-3"), "not a session folder");
    }

    #[cfg(unix)]
    #[test]
    fn saving_keeps_links_and_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let (real, link) = (root.path().join("real.docx"), root.path().join("link.docx"));
        std::fs::write(&real, b"old").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o640)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let mut ctrl = AppController::new_blank_deterministic();
        type_text(&mut ctrl, "new");
        ctrl.save_file_path(&link);
        assert!(link.symlink_metadata().unwrap().is_symlink());
        assert_eq!(real.metadata().unwrap().permissions().mode() & 0o777, 0o640);
        assert!(kata_ooxml::read_docx_file(&real).is_ok());
    }
}
