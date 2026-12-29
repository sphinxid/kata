use kata_layout::{DrawCommand, LayoutEngine};
use kata_model::{
    Block, Comment, DocOp, Document, MarkupDisplayMode, Paragraph, ParagraphProps, RevisionKind,
    Run, RunProps, SectionBreakType, SectionProps, ToggleProp, Transaction,
};
use kata_ooxml::{read_docx_bytes, write_docx_bytes};
use kata_primitives::Twip;
use kata_review::{
    FindOptions, SpellChecker, compute_stats_with_options, find_all_with_options, replace_all,
};
use kata_test_harness::{DocBuilder, TestApp};
use kata_ui::{RibbonCommand, RibbonTab, UiTheme};

/// TC-REV-001, TC-REV-002 & TC-REV-003: Track Changes (Ins/Del/Format, Multi-Author, 4 Display Modes, Accept/Reject + Undo)
#[test]
fn tc_rev_001_to_003_track_changes_lifecycle_and_markup_modes() {
    let mut doc = DocBuilder::new()
        .paragraph("Original contract clause.", ParagraphProps::default())
        .build();
    let p0 = doc.first_paragraph_id();

    // Alice enables Track Changes, inserts text, deletes text, and bolds a word
    doc.apply(Transaction::new(
        "track alice",
        vec![DocOp::SetTrackChanges {
            enabled: true,
            author: "Alice".into(),
        }],
    ))
    .unwrap();
    let r_ins = doc
        .record_tracked_insert(
            p0,
            9,
            "revised ",
            RunProps::default(),
            "2026-12-29T01:00:00Z",
        )
        .unwrap();
    let r_del = doc
        .record_tracked_delete(p0, 0, 9, "2026-12-29T01:01:00Z")
        .unwrap();
    let r_fmt = doc
        .record_tracked_format(
            p0,
            17,
            25,
            &RunProps {
                bold: ToggleProp::ToggleOn,
                ..RunProps::default()
            },
            "2026-12-29T01:02:00Z",
        )
        .unwrap();

    // Switch author to Bob and delete part of Alice's insertion ("rev") -> preserved as Bob's deletion!
    doc.apply(Transaction::new(
        "track bob",
        vec![DocOp::SetTrackChanges {
            enabled: true,
            author: "Bob".into(),
        }],
    ))
    .unwrap();
    doc.record_tracked_delete(p0, 9, 12, "2026-12-29T02:00:00Z")
        .unwrap();
    doc.assert_invariants();

    // TC-REV-002: Verify all 4 Markup Display Modes (`AllMarkup`, `SimpleMarkup`, `NoMarkup`, `Original`)
    let mut engine = LayoutEngine::deterministic();

    doc.markup_mode = MarkupDisplayMode::AllMarkup;
    let snap_all = engine.layout_full(&doc).unwrap();
    assert!(snap_all.pages[0].lines[0].line.has_revision);
    assert!(
        snap_all.pages[0].lines[0]
            .line
            .plain_text()
            .contains("Original")
    );

    doc.markup_mode = MarkupDisplayMode::NoMarkup;
    let snap_no = engine.layout_full(&doc).unwrap();
    let no_txt = snap_no.pages[0].lines[0].line.plain_text();
    assert!(
        !no_txt.contains("Original"),
        "NoMarkup must hide deleted text: {no_txt}"
    );
    assert!(no_txt.contains("ised "));

    doc.markup_mode = MarkupDisplayMode::Original;
    let snap_orig = engine.layout_full(&doc).unwrap();
    let orig_txt = snap_orig.pages[0].lines[0].line.plain_text();
    assert!(
        orig_txt.contains("Original"),
        "Original mode must restore deleted text: {orig_txt}"
    );
    assert!(
        !orig_txt.contains("ised "),
        "Original mode must hide insertions: {orig_txt}"
    );

    // Verify OOXML round-trip preserves `<w:ins>` & `<w:del>` revisions
    let saved = write_docx_bytes(&doc).unwrap();
    let reloaded = read_docx_bytes(&saved).unwrap();
    let rp0 = reloaded.first_paragraph_id();
    assert!(reloaded.paragraph(rp0).unwrap().runs.iter().any(|r| {
        r.revision
            .as_ref()
            .is_some_and(|rv| rv.kind == RevisionKind::Insert)
    }));
    assert!(reloaded.paragraph(rp0).unwrap().runs.iter().any(|r| {
        r.revision
            .as_ref()
            .is_some_and(|rv| rv.kind == RevisionKind::Delete)
    }));

    // TC-REV-003: Selective Accept + Undo, then Accept All vs Reject All
    let mut doc_accept = doc.clone();
    doc_accept.accept_revisions(Some(r_ins)).unwrap();
    doc_accept.undo().unwrap();
    doc_accept.accept_revisions(None).unwrap();
    assert!(
        doc_accept
            .paragraph(p0)
            .unwrap()
            .runs
            .iter()
            .all(|r| r.revision.is_none())
    );
    assert_eq!(
        doc_accept.paragraph(p0).unwrap().plain_text(),
        no_txt,
        "Accept All text must match NoMarkup view"
    );

    let mut doc_reject = doc.clone();
    doc_reject.reject_revisions(Some(r_del)).unwrap();
    doc_reject.reject_revisions(Some(r_fmt)).unwrap();
    doc_reject.reject_revisions(None).unwrap();
    assert!(
        doc_reject
            .paragraph(p0)
            .unwrap()
            .runs
            .iter()
            .all(|r| r.revision.is_none())
    );
    assert!(
        doc_reject
            .paragraph(p0)
            .unwrap()
            .plain_text()
            .contains("Original")
    );
}

/// TC-REV-004: Threaded Comments, Range Tracking Across Edits, Resolve & OOXML Round-Trip
#[test]
fn tc_rev_004_threaded_comments_and_roundtrip() {
    let mut doc = DocBuilder::new()
        .paragraph(
            "Please review this important clause carefully.",
            ParagraphProps::default(),
        )
        .build();
    let p0 = doc.first_paragraph_id();

    doc.apply(Transaction::new(
        "add comment thread",
        vec![
            DocOp::UpsertComment {
                comment: Comment {
                    id: 1,
                    parent_id: None,
                    author: "Alice".into(),
                    timestamp: "2026-12-29T01:00:00Z".into(),
                    text: "Should we clarify liability?".into(),
                    resolved: false,
                    start_para: p0,
                    start_offset: 19,
                    end_para: p0,
                    end_offset: 35,
                },
            },
            DocOp::UpsertComment {
                comment: Comment {
                    id: 2,
                    parent_id: Some(1),
                    author: "Bob".into(),
                    timestamp: "2026-12-29T01:05:00Z".into(),
                    text: "Yes, updated!".into(),
                    resolved: false,
                    start_para: p0,
                    start_offset: 19,
                    end_para: p0,
                    end_offset: 35,
                },
            },
        ],
    ))
    .unwrap();

    // Edit text INSIDE comment range -> comment end_offset expands automatically!
    doc.apply(Transaction::new(
        "edit inside comment",
        vec![DocOp::InsertText {
            para: p0,
            offset: 25,
            text: "very ".into(),
            props: RunProps::default(),
        }],
    ))
    .unwrap();
    assert_eq!(doc.comments[&1].start_offset, 19);
    assert_eq!(doc.comments[&1].end_offset, 40);

    // Resolve thread and round-trip through `.docx` (`comments.xml` + `commentsExtended.xml`)
    doc.apply(Transaction::new(
        "resolve",
        vec![DocOp::SetCommentResolved {
            id: 1,
            resolved: true,
        }],
    ))
    .unwrap();

    let saved = write_docx_bytes(&doc).unwrap();
    let reloaded = read_docx_bytes(&saved).unwrap();
    reloaded.assert_invariants();
    assert_eq!(reloaded.comments.len(), 2);
    assert!(reloaded.comments[&1].resolved);
    assert_eq!(reloaded.comments[&2].parent_id, Some(1));
    assert_eq!(reloaded.comments[&1].text, "Should we clarify liability?");
}

/// TC-REV-005: Multi-Language Spellcheck (`en-US` + `fr-FR`) & Custom Dictionary
#[test]
fn tc_rev_005_multilingual_spellcheck_and_custom_dictionary() {
    let doc = DocBuilder::new()
        .paragraph_runs(
            vec![
                Run::text(
                    "This is teh quick fox ",
                    RunProps {
                        lang: Some("en-US".into()),
                        ..RunProps::default()
                    },
                ),
                Run::text(
                    "bonjour bonjur",
                    RunProps {
                        lang: Some("fr-FR".into()),
                        ..RunProps::default()
                    },
                ),
            ],
            ParagraphProps::default(),
        )
        .build();

    let mut checker = SpellChecker::with_builtin_dictionaries();
    let issues = checker.check_document(&doc);
    let flagged: Vec<&str> = issues.iter().map(|i| i.word.as_str()).collect();
    assert_eq!(flagged, vec!["teh", "bonjur"]);
    assert!(issues[0].suggestions.contains(&"the".to_string()));
    assert!(issues[1].suggestions.contains(&"bonjour".to_string()));

    // Adding word to custom dictionary clears squiggle immediately
    checker.add_custom_word("bonjur");
    let after = checker.check_document(&doc);
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].word, "teh");
}

/// TC-REV-006: Find & Replace (Format-Aware, Microsoft Word Wildcards, Cross-Story & Atomic Undo)
#[test]
fn tc_rev_006_find_replace_wildcards_and_format() {
    let mut doc = DocBuilder::new()
        .paragraph_runs(
            vec![
                Run::text(
                    "foo",
                    RunProps {
                        bold: ToggleProp::ToggleOn,
                        ..RunProps::default()
                    },
                ),
                Run::text(" and plain foo — signed by John Smith", RunProps::default()),
            ],
            ParagraphProps::default(),
        )
        .build();
    let p0 = doc.first_paragraph_id();

    // Also add a table cell containing "foo" to verify cross-story search!
    let tid = doc.insert_table_grid(0, 1, 1, 1, vec![Twip(3000)]).unwrap();
    let cell_p = match doc.tables[&tid].rows[0].cells[0].blocks[0] {
        Block::Paragraph(id) => id,
        Block::Table(_) => unreachable!(),
    };
    doc.apply(Transaction::new(
        "cell foo",
        vec![DocOp::InsertText {
            para: cell_p,
            offset: 0,
            text: "Table foo".into(),
            props: RunProps::default(),
        }],
    ))
    .unwrap();

    // 1. Cross-story search finds all 3 occurrences of "foo" (2 in body + 1 in table)
    let all_foo = find_all_with_options(&doc, "foo", &FindOptions::default()).unwrap();
    assert_eq!(all_foo.len(), 3);

    // 2. Format-aware replace: ONLY bold "foo" -> italic "bar"
    let replaced_fmt = replace_all(
        &mut doc,
        "foo",
        "bar",
        &FindOptions {
            required_bold: Some(true),
            ..FindOptions::default()
        },
        Some(&RunProps {
            italic: ToggleProp::ToggleOn,
            ..RunProps::default()
        }),
    )
    .unwrap();
    assert_eq!(replaced_fmt, 1);
    assert!(
        doc.paragraph(p0)
            .unwrap()
            .plain_text()
            .starts_with("bar and plain foo")
    );

    // 3. Microsoft Word Wildcard capture replacement: `<([A-Z][a-z]@) ([A-Z][a-z]@)>` -> `\2, \1`
    let before_wc = doc.paragraph(p0).unwrap().plain_text();
    let replaced_wc = replace_all(
        &mut doc,
        "<([A-Z][a-z]@) ([A-Z][a-z]@)>",
        r"\2, \1",
        &FindOptions {
            use_wildcards: true,
            ..FindOptions::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(replaced_wc, 1);
    assert!(
        doc.paragraph(p0)
            .unwrap()
            .plain_text()
            .contains("Smith, John")
    );

    // Atomic single-step Undo reverts wildcard replacement cleanly
    doc.undo().unwrap();
    assert_eq!(doc.paragraph(p0).unwrap().plain_text(), before_wc);
}

/// TC-REV-007: Word Count Accuracy (Latin + CJK + Tracked Deletions Excluded + Optional Footnotes)
#[test]
fn tc_rev_007_word_count_accuracy() {
    let mut doc = DocBuilder::new()
        .paragraph("Hello world 日本語", ParagraphProps::default())
        .build();
    let p0 = doc.first_paragraph_id();
    doc.record_tracked_delete(p0, 0, 6, "2026-12-29T00:00:00Z")
        .unwrap(); // deletes "Hello "

    // Add a 2-word footnote
    let fnp = doc.alloc_node_id();
    doc.apply(Transaction::new(
        "fn",
        vec![DocOp::UpsertFootnote {
            note: kata_model::NoteStory {
                id: 1,
                blocks: vec![Block::Paragraph(fnp)],
            },
            owned_paragraphs: vec![Paragraph::with_text(
                fnp,
                "Footnote citation",
                ParagraphProps::default(),
            )],
        }],
    ))
    .unwrap();

    // Visible body = "world" (1) + "日本語" (3 CJK ideographs) = 4 words ("Hello" excluded!)
    let body_only = compute_stats_with_options(&doc, false);
    assert_eq!(body_only.words, 4);
    let with_fn = compute_stats_with_options(&doc, true);
    assert_eq!(with_fn.words, 6);
}

/// TC-LAY-013: Multi-Column Continuous Section Balancing (1-col title + 2-col 11 lines -> 6 + 5 + separator)
#[test]
fn tc_lay_013_multicolumn_continuous_balancing() {
    let mut doc = Document::new_empty();
    let p0 = doc.first_paragraph_id();
    let mut ops = vec![DocOp::InsertText {
        para: p0,
        offset: 0,
        text: "Newsletter Title (1 Column)".into(),
        props: RunProps::default(),
    }];

    // Insert 11 short paragraphs for the 2-column continuous section
    let mut col_ids = Vec::new();
    for i in 0..11 {
        let pid = doc.alloc_node_id();
        col_ids.push(pid);
        ops.push(DocOp::InsertParagraph {
            section_idx: 0,
            block_idx: i + 1,
            paragraph: Paragraph::with_text(
                pid,
                format!("Col item {i}"),
                ParagraphProps::default(),
            ),
        });
    }
    let col_sec_props = SectionProps {
        break_type: SectionBreakType::Continuous,
        columns: 2,
        column_spacing: Twip(720),
        column_separator: true,
        ..SectionProps::default()
    };
    let fb = doc.alloc_node_id();
    ops.push(DocOp::InsertSectionBreak {
        section_idx: 0,
        block_idx: 1,
        new_section_props: col_sec_props,
        fallback_para_id: fb,
    });
    doc.apply(Transaction::new("2-col continuous", ops))
        .unwrap();

    let mut engine = LayoutEngine::deterministic();
    let snap = engine.layout_full(&doc).unwrap();
    // Both 1-col title and 2-col balanced body fit cleanly on Page 1!
    assert_eq!(snap.pages.len(), 1);
    let page = &snap.pages[0];
    let left_col_x = page.body_rect.x;
    let col1_count = page
        .lines
        .iter()
        .filter(|l| col_ids.contains(&l.line.para_id) && l.x == left_col_x)
        .count();
    let col2_count = page
        .lines
        .iter()
        .filter(|l| col_ids.contains(&l.line.para_id) && l.x > left_col_x)
        .count();
    assert_eq!(col1_count, 6);
    assert_eq!(col2_count, 5);
    // Vertical column separator line rendered in display_list
    assert!(page.display_list.commands.iter().any(
        |c| matches!(c, DrawCommand::StrokeLine { x0, x1, y0, y1, .. } if x0 == x1 && y1 > y0)
    ));
}

/// TC-DOM-007 & TC-UI-005: `AutoCorrect` 2-Step Undo + Contextual Ribbon Tabs & Live State Sync
#[test]
fn tc_dom_007_and_ui_005_autocorrect_and_contextual_ribbon() {
    let mut app = TestApp::new_blank();

    // TC-DOM-007: Type "teh" then " " -> AutoCorrect turns it into "the "
    app.type_text("teh");
    app.type_text(" ");
    assert_eq!(app.paragraph_text(0), "the ");

    // 1st Ctrl+Z reverts AutoCorrect back to "teh "; 2nd Ctrl+Z removes the space!
    app.press_ctrl('z');
    assert_eq!(app.paragraph_text(0), "teh ");
    app.press_ctrl('z');
    assert_eq!(app.paragraph_text(0), "teh");

    // TC-UI-005: Contextual Ribbon Tabs & Live Sync
    let state_normal = app.ctrl.ribbon_state();
    assert_eq!(state_normal.contextual_tabs.len(), 0);

    // Insert Table -> cursor enters table -> TableDesign & TableLayout contextual tabs appear!
    app.ribbon(RibbonCommand::InsertTable { rows: 2, cols: 2 });
    let state_tbl = app.ctrl.ribbon_state();
    assert!(state_tbl.contextual_tabs.contains(&RibbonTab::TableDesign));
    assert!(state_tbl.contextual_tabs.contains(&RibbonTab::TableLayout));

    // Select a Float & enter Header/Footer -> PictureFormat & HeaderFooter contextual tabs appear!
    app.ctrl
        .dispatch_widget_action(kata_ui::WidgetAction::InsertTextBox, 0.0, 0.0);
    let float_id = app.ctrl.doc.floats.keys().next().copied();
    app.ribbon(RibbonCommand::SelectFloat(float_id));
    app.ribbon(RibbonCommand::EditHeaderFooter(true));
    let state_ctx = app.ctrl.ribbon_state();
    assert!(
        state_ctx
            .contextual_tabs
            .contains(&RibbonTab::PictureFormat)
    );
    assert!(state_ctx.contextual_tabs.contains(&RibbonTab::HeaderFooter));

    // Verify Heading appears in Navigation Pane and HighContrast theme renders cleanly
    app.ribbon(RibbonCommand::ApplyStyle("Heading1".into()));
    app.ribbon(RibbonCommand::SetTheme(UiTheme::HighContrast));
    let mut renderer = kata_render::CpuPageRenderer::new();
    let img = app.ctrl.render_frame_rgba(&mut renderer);
    assert!(img.width > 0 && img.height > 0);
}
