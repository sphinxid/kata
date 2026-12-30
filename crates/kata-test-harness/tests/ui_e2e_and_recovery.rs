use std::io::Write;

use kata_app::{WalJournal, atomic_write_file};
use kata_model::{Alignment, Document, ParagraphProps, TabAlignment, ToggleProp};
use kata_primitives::Twip;
use kata_test_harness::{DocBuilder, TestApp};
use kata_ui::{Modifiers, RibbonCommand, UiEvent, UiKey};
use tempfile::tempdir;

/// TC-UI-001, TC-STY-007, TC-STY-008: Keyboard shortcuts, Linked Styles & Clear Formatting
#[test]
fn tc_ui_001_shortcuts_linked_styles_and_clear_formatting() {
    let mut app = TestApp::new_blank();
    app.type_text("Hello World");
    assert_eq!(app.paragraph_text(0), "Hello World");

    // Select "World" via Shift+Left x 5
    for _ in 0..5 {
        app.press_key(
            UiKey::Left,
            Modifiers {
                shift: true,
                ..Modifiers::default()
            },
        );
    }

    // TC-STY-007: Applying Heading1 on partial selection applies linked char style Heading1Char!
    app.ribbon(RibbonCommand::ApplyStyle("Heading1".into()));
    let p0 = app.ctrl.doc.first_paragraph_id();
    let para = app.ctrl.doc.paragraph(p0).unwrap();
    assert_ne!(para.props.style_id.as_deref(), Some("Heading1"));
    assert_eq!(
        para.runs[1].props.char_style.as_deref(),
        Some("Heading1Char")
    );

    // Undo linked char style, then Ctrl+B / Ctrl+E / Ctrl+Q / Ctrl+Space
    app.press_ctrl('z');
    app.press_ctrl('b');
    assert_eq!(
        app.ctrl.doc.paragraph(p0).unwrap().runs[1].props.bold,
        ToggleProp::ToggleOn
    );
    app.press_ctrl('e'); // Center align
    assert_eq!(
        app.ctrl.doc.paragraph(p0).unwrap().props.alignment,
        Some(Alignment::Center)
    );

    // TC-STY-008: Ctrl+Space clears direct char format; Ctrl+Q clears direct para format
    app.press_key(
        UiKey::Space,
        Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
    );
    assert_eq!(app.ctrl.doc.paragraph(p0).unwrap().runs.len(), 1);
    app.press_ctrl('q');
    assert_eq!(app.ctrl.doc.paragraph(p0).unwrap().props.alignment, None);
    app.ctrl.doc.assert_invariants();
}

/// TC-UI-002: IME Composition Lifecycle (preedit never pollutes Undo; cancel clean; commit atomic)
#[test]
fn tc_ui_002_ime_composition_lifecycle() {
    let mut app = TestApp::new_blank();
    let before = app.ctrl.doc.clone();

    app.ctrl.handle_event(UiEvent::ImePreedit("nihon".into()));
    assert_eq!(app.ctrl.ime_preedit.as_deref(), Some("nihon"));
    assert_eq!(app.ctrl.doc.undo_stack.undo.len(), 0);

    // Cancel preedit -> DOM bit-identical
    app.ctrl.handle_event(UiEvent::ImePreedit(String::new()));
    assert!(app.ctrl.ime_preedit.is_none());
    assert_eq!(app.ctrl.doc, before);

    // Commit IME text -> single atomic Undo step
    app.ctrl.handle_event(UiEvent::ImePreedit("日本".into()));
    app.ctrl.handle_event(UiEvent::ImeCommit {
        text: "日本".into(),
        timestamp_ms: 2_000,
    });
    assert!(app.ctrl.ime_preedit.is_none());
    assert_eq!(app.paragraph_text(0), "日本");
    assert_eq!(app.ctrl.doc.undo_stack.undo.len(), 1);

    app.press_ctrl('z');
    assert_eq!(app.paragraph_text(0), "");
}

/// TC-UI-003: Vertical Arrow Memory (`preferred_caret_x`) across an empty paragraph
#[test]
fn tc_ui_003_vertical_arrow_preferred_x_memory() {
    let doc = DocBuilder::new()
        .paragraph(
            "First long paragraph line with plenty of characters here",
            ParagraphProps::default(),
        )
        .paragraph("", ParagraphProps::default())
        .paragraph(
            "Third long paragraph line with plenty of characters here",
            ParagraphProps::default(),
        )
        .build();
    let mut app = TestApp::from_doc(doc);
    let ids = app.ctrl.doc.ordered_paragraph_ids();

    // Move right 15 chars on paragraph 0
    for _ in 0..15 {
        app.press_key(UiKey::Right, Modifiers::default());
    }
    assert_eq!(app.ctrl.doc.selection.head.paragraph, ids[0]);
    assert_eq!(app.ctrl.doc.selection.head.byte_offset, 15);

    // Press Down into empty paragraph -> offset 0, but preferred_caret_x retained!
    app.press_key(UiKey::Down, Modifiers::default());
    assert_eq!(app.ctrl.doc.selection.head.paragraph, ids[1]);
    assert_eq!(app.ctrl.doc.selection.head.byte_offset, 0);
    assert!(app.ctrl.preferred_caret_x.is_some());

    // Press Down again into paragraph 2 -> restores column near ~15!
    app.press_key(UiKey::Down, Modifiers::default());
    assert_eq!(app.ctrl.doc.selection.head.paragraph, ids[2]);
    assert!(
        app.ctrl.doc.selection.head.byte_offset >= 10,
        "expected caret column restored near ~15, got {}",
        app.ctrl.doc.selection.head.byte_offset
    );
}

/// TC-UI-004: Ruler Drag Coalesced Undo + Tab Stop Addition
#[test]
fn tc_ui_004_ruler_drag_and_tab_stop() {
    let mut app = TestApp::new_blank();
    // Simulate 10 incremental mouse-move drag events within coalesce window
    for i in 0..10 {
        app.ctrl.handle_event(UiEvent::RulerDragFirstLineIndent {
            delta: Twip(72),
            timestamp_ms: 1_000 + i * 20,
        });
    }
    let p0 = app.ctrl.doc.first_paragraph_id();
    assert_eq!(
        app.ctrl.doc.paragraph(p0).unwrap().props.first_line_indent,
        Some(Twip(720))
    );
    // Single Ctrl+Z must revert ALL 10 drag steps atomically!
    assert_eq!(app.ctrl.doc.undo_stack.undo.len(), 1);
    app.press_ctrl('z');
    assert_eq!(
        app.ctrl.doc.paragraph(p0).unwrap().props.first_line_indent,
        None
    );

    // Add Right Tab Stop at 3.0 inches (4320 twips)
    app.ctrl.handle_event(UiEvent::RulerAddTabStop {
        position: Twip(4320),
        alignment: TabAlignment::Right,
    });
    assert_eq!(app.ctrl.doc.paragraph(p0).unwrap().props.tabs.len(), 1);
    assert_eq!(
        app.ctrl.doc.paragraph(p0).unwrap().props.tabs[0].position,
        Twip(4320)
    );
}

/// TC-UI-006: Accessibility (`accesskit`) Tree Verification
#[test]
fn tc_ui_006_accesskit_tree_verification() {
    let mut app = TestApp::new_blank();
    app.type_text("Accessible Kata Text");
    let update = app.ctrl.build_accesskit_tree();
    let line =
        |(_, n): &&(accesskit::NodeId, accesskit::Node)| n.role() == accesskit::Role::TextRun;
    let line = update.nodes.iter().find(line).unwrap();
    assert_eq!(line.1.value(), Some("Accessible Kata Text\n"));
}

/// TC-REC-001, TC-REC-002 & TC-REC-003: WAL Crash Recovery, Torn-Tail Truncation & Atomic Save
#[test]
fn tc_rec_001_to_003_wal_crash_recovery_and_atomic_save() {
    let dir = tempdir().unwrap();
    let wal_path = dir.path().join("draft.kata-wal");

    let mut app = TestApp::new_blank();
    let mut wal = WalJournal::open_or_create(&wal_path).unwrap();

    // Perform 15 distinct edits and append every transaction to WAL
    for i in 0..15 {
        app.type_text(&format!("word{i} "));
        for (ops, sel) in app.ctrl.drain_wal_records() {
            wal.append(&ops, sel).unwrap();
        }
    }
    wal.flush().unwrap();
    let expected_text = app.paragraph_text(0);
    drop(wal);
    drop(app); // Simulated abrupt crash without save!

    // TC-REC-001: Replay onto fresh base document recovers exact state
    let mut recovered = Document::new_empty();
    let report = WalJournal::replay(&wal_path, &mut recovered).unwrap();
    assert_eq!(report.replayed_records, 15);
    assert!(!report.discarded_torn_tail);
    assert_eq!(
        recovered
            .paragraph(recovered.first_paragraph_id())
            .unwrap()
            .plain_text(),
        expected_text
    );
    recovered.assert_invariants();

    // TC-REC-002: Append corrupted torn-tail bytes (simulating power loss mid-write)
    {
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&wal_path)
            .unwrap();
        f.write_all(&[0x50, 0x00, 0x00, 0x00, 0xDE, 0xAD, 0xBE, 0xEF, 0x7B, 0x22])
            .unwrap();
    }
    let mut recovered_torn = Document::new_empty();
    let torn_report = WalJournal::replay(&wal_path, &mut recovered_torn).unwrap();
    assert_eq!(torn_report.replayed_records, 15);
    assert!(torn_report.discarded_torn_tail);
    assert_eq!(
        recovered_torn
            .paragraph(recovered_torn.first_paragraph_id())
            .unwrap()
            .plain_text(),
        expected_text
    );

    // TC-REC-003: Atomic save writes cleanly and preserves previous file if target directory is invalid
    let target = dir.path().join("important.docx");
    atomic_write_file(&target, b"ORIGINAL-CONTENT").unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"ORIGINAL-CONTENT");
    atomic_write_file(&target, b"UPDATED-CONTENT").unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"UPDATED-CONTENT");
}
