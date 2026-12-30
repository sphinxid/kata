use std::path::Path;

use kata_render::{CpuPageRenderer, save_rgba_png};
use kata_ui::gallery::Gallery;
use kata_ui::widgets::{
    ActivePopover, BackstageSection, InlineModalKind, WidgetAction, build_word_ui_frame,
};
use kata_ui::{
    AppController, FormAction, FormKind, ModalDialogKind, Modifiers, RibbonTab, StarterTemplate,
    Target, UiEvent, UiKey, UiTheme, WordCommand, build_template_document,
};
use tempfile::tempdir;

#[track_caller]
fn click_action(ctrl: &mut AppController, predicate: impl Fn(&WidgetAction) -> bool) {
    let frame = build_word_ui_frame(ctrl);
    let hit = frame
        .hits
        .iter()
        .rev()
        .find(|h| predicate(&h.action))
        .expect("expected clickable UI widget in current frame");
    let cx = hit.rect.x + hit.rect.w * 0.5;
    let cy = hit.rect.y + hit.rect.h * 0.5;
    ctrl.handle_event(UiEvent::PointerDown {
        x: cx,
        y: cy,
        clicks: 1,
        mods: Modifiers::default(),
    });
    ctrl.handle_event(UiEvent::PointerUp { x: cx, y: cy });
}

/// Verifies that EVERY major Microsoft Word UI interaction works via real pointer clicks,
/// mouse drags, dropdown popovers, caret formatting, table clicking, Find & Replace, and file I/O.
#[test]
fn word_ui_full_interactive_clicks_drags_and_screenshots() {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.handle_event(UiEvent::Resize {
        width: 1280,
        height: 820,
    });

    // 1. Click File button -> Backstage opens -> click Executive Report template!
    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::OpenBackstage(BackstageSection::New))
    });
    assert!(ctrl.backstage_open);

    // Optional screenshot export when `KATA_DUMP_UI_SCREENSHOTS` is set
    let dump_dir = std::env::var("KATA_DUMP_UI_SCREENSHOTS").ok();
    let mut renderer = CpuPageRenderer::new();
    if let Some(dir) = &dump_dir {
        let img = ctrl.render_frame_rgba(&mut renderer);
        save_rgba_png(&img, &Path::new(dir).join("word_ui_backstage.png")).unwrap();
    }

    click_action(&mut ctrl, |a| {
        matches!(
            a,
            WidgetAction::BackstageNewTemplate(StarterTemplate::BusinessReport)
        )
    });
    assert!(!ctrl.backstage_open);
    assert_eq!(ctrl.doc.tables.len(), 1);
    assert!(ctrl.stats.words >= 20);

    // 2. Click View tab -> toggle Navigation Pane -> switch back to Home tab
    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::SelectTab(RibbonTab::View))
    });
    assert_eq!(ctrl.active_tab, RibbonTab::View);
    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::ToggleNavigationPane)
    });
    assert!(ctrl.show_navigation_pane);
    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::SelectTab(RibbonTab::Home))
    });
    assert_eq!(ctrl.active_tab, RibbonTab::Home);

    // 3. Click Bold at collapsed caret -> type text -> verify pending Bold applied!
    let p_summary = ctrl.doc.ordered_paragraph_ids()[3];
    ctrl.doc.selection = kata_model::Selection::caret(kata_model::DocPos::body(p_summary, 0));
    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::Ribbon(kata_ui::RibbonCommand::ToggleBold))
    });
    assert!(ctrl.ribbon_state().is_bold);
    ctrl.handle_event(UiEvent::TextInput {
        text: "KEY UPDATE: ".into(),
        timestamp_ms: 100,
    });
    let para_after = ctrl.doc.paragraph(p_summary).unwrap();
    assert!(para_after.plain_text().starts_with("KEY UPDATE: "));
    assert_eq!(
        para_after.runs[0].props.bold,
        kata_model::ToggleProp::ToggleOn
    );

    // 4. Select a range via mouse drag on the page canvas & dump Home screenshot!
    let (_, c0) = ctrl
        .layout
        .caret_rect(kata_model::DocPos::body(p_summary, 0))
        .unwrap();
    let (_, c1) = ctrl
        .layout
        .caret_rect(kata_model::DocPos::body(p_summary, 10))
        .unwrap();
    let frame = build_word_ui_frame(&ctrl);
    let dpi = ctrl.effective_dpi();
    let page_y0 = frame.canvas_rect.y + AppController::PAGE_GAP_PX - ctrl.scroll_y_px;
    let x0 = frame.page_left_px + c0.x.to_px_f32(dpi) + 1.0;
    let x1 = frame.page_left_px + c1.x.to_px_f32(dpi);
    let y_mid = page_y0 + (c0.y + kata_primitives::Twip(c0.height.0 / 2)).to_px_f32(dpi);

    ctrl.handle_event(UiEvent::PointerDown {
        x: x0,
        y: y_mid,
        clicks: 1,
        mods: Modifiers::default(),
    });
    ctrl.handle_event(UiEvent::PointerMove { x: x1, y: y_mid });
    ctrl.handle_event(UiEvent::PointerUp { x: x1, y: y_mid });
    assert!(
        !ctrl.doc.selection.is_collapsed(),
        "mouse drag must create non-empty text selection"
    );

    if let Some(dir) = &dump_dir {
        let img = ctrl.render_frame_rgba(&mut renderer);
        save_rgba_png(&img, &Path::new(dir).join("word_ui_home.png")).unwrap();
    }

    // 5. Click Insert tab -> Table -> hover & click 3x4 in Table Grid Picker!
    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::SelectTab(RibbonTab::Insert))
    });
    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::TogglePopover(ActivePopover::TableGrid))
    });
    assert_eq!(ctrl.active_popover, Some(ActivePopover::TableGrid));

    if let Some(dir) = &dump_dir {
        // Hover over cell (3, 4) so screenshot shows live "4 x 3 Table" blue grid highlight!
        let f_pop = build_word_ui_frame(&ctrl);
        if let Some(cell_hit) = f_pop
            .hits
            .iter()
            .find(|h| matches!(h.action, WidgetAction::InsertTable { rows: 3, cols: 4 }))
        {
            ctrl.hover_pos = (
                cell_hit.rect.x + cell_hit.rect.w * 0.5,
                cell_hit.rect.y + cell_hit.rect.h * 0.5,
            );
        }
        let img = ctrl.render_frame_rgba(&mut renderer);
        save_rgba_png(&img, &Path::new(dir).join("word_ui_insert_table.png")).unwrap();
    }

    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::InsertTable { rows: 2, cols: 3 })
    });
    assert_eq!(ctrl.doc.tables.len(), 2);
    assert!(
        ctrl.ribbon_state()
            .contextual_tabs
            .contains(&RibbonTab::TableLayout)
    );

    // Type inside newly inserted table cell
    ctrl.handle_event(UiEvent::TextInput {
        text: "Cell A1".into(),
        timestamp_ms: 200,
    });
    let active_pid = ctrl.doc.selection.head.paragraph;
    assert_eq!(
        ctrl.doc.paragraph(active_pid).unwrap().plain_text(),
        "Cell A1"
    );

    // 6. Switch to Review tab, add a comment via Inline Modal, open Find & Replace, switch Dark theme
    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::SelectTab(RibbonTab::Review))
    });
    click_action(&mut ctrl, |a| {
        matches!(
            a,
            WidgetAction::OpenInlineModal(InlineModalKind::NewComment)
        )
    });
    ctrl.handle_event(UiEvent::TextInput {
        text: "Verify Q4 numbers before board meeting.".into(),
        timestamp_ms: 300,
    });
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Enter,
        mods: Modifiers::default(),
        timestamp_ms: 310,
    });
    assert_eq!(ctrl.doc.comments.len(), 1);
    assert!(ctrl.show_comments_pane);

    // Open Find & Replace via Ctrl+H and search "Revenue"
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Char('h'),
        mods: Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
        timestamp_ms: 400,
    });
    ctrl.handle_event(UiEvent::TextInput {
        text: "Revenue".into(),
        timestamp_ms: 410,
    });
    assert_ne!(ctrl.find_matches.len(), 0);

    if let Some(dir) = &dump_dir {
        ctrl.theme = UiTheme::Dark;
        let img = ctrl.render_frame_rgba(&mut renderer);
        save_rgba_png(&img, &Path::new(dir).join("word_ui_dark_review.png")).unwrap();
    }

    // 7. Save `.docx` and Export `.pdf` through controller file operations
    let tmp = tempdir().unwrap();
    let docx_path = tmp.path().join("interactive.docx");
    let pdf_path = tmp.path().join("interactive.pdf");
    ctrl.save_file_path(&docx_path);
    ctrl.export_pdf_path(&pdf_path);
    assert!(docx_path.exists());
    assert!(pdf_path.exists());

    // Also verify Academic Paper template with OMML equation renders cleanly
    let mut acad = AppController::new(
        build_template_document(StarterTemplate::AcademicPaper),
        kata_layout::LayoutEngine::deterministic(),
    );
    acad.handle_event(UiEvent::Resize {
        width: 1280,
        height: 820,
    });
    let _ = acad.render_frame_rgba(&mut renderer);
}

/// Verifies Wordcraft / Microsoft Word interactive UX parity:
/// Mini-Toolbar on selection, Right-Click Context Menu with lazy spell suggestions,
/// Tell Me Command Palette (`Alt+Q`), Alt-Key Ribbon Keytips, Mailings Tab Mail Merge,
/// Font/Paragraph/PageSetup/WordCount/Shortcuts dialogs, Hyperlink (`Ctrl+K`),
/// Multi-Paragraph selection editing & copy/paste, and `.txt`/`.tex` format support.
#[test]
fn wordcraft_parity_dialogs_palette_context_menu_mailings_and_multiparagraph() {
    let dump_dir = std::env::var("KATA_DUMP_UI_SCREENSHOTS").ok();
    let mut renderer = CpuPageRenderer::new();

    let mut ctrl = AppController::new(
        build_template_document(StarterTemplate::BusinessReport),
        kata_layout::LayoutEngine::deterministic(),
    );
    ctrl.handle_event(UiEvent::Resize {
        width: 1280,
        height: 820,
    });

    // 1. Insert a misspelled word ("recieve") into a paragraph, move caret away, then right-click it!
    let p_target = ctrl.doc.ordered_paragraph_ids()[3];
    ctrl.autocorrect_enabled = false;
    ctrl.doc.selection = kata_model::Selection::caret(kata_model::DocPos::body(p_target, 0));
    ctrl.handle_event(UiEvent::TextInput {
        text: "recieve ".into(),
        timestamp_ms: 100,
    });
    // Caret is now past the space, so "recieve" is flagged as a live spell issue
    assert!(
        ctrl.spell_issues.iter().any(|s| s.word == "recieve"),
        "misspelled word should be flagged after typing space"
    );

    // Right-click directly over "recieve" on the page canvas
    let (_, c_mid) = ctrl
        .layout
        .caret_rect(kata_model::DocPos::body(p_target, 3))
        .unwrap();
    let frame = build_word_ui_frame(&ctrl);
    let dpi = ctrl.effective_dpi();
    let page_y0 = frame.canvas_rect.y + AppController::PAGE_GAP_PX - ctrl.scroll_y_px;
    let rx = frame.page_left_px + c_mid.x.to_px_f32(dpi);
    let ry = page_y0 + (c_mid.y + kata_primitives::Twip(c_mid.height.0 / 2)).to_px_f32(dpi);
    ctrl.handle_event(UiEvent::ContextMenu { x: rx, y: ry });
    let menu = ctrl.context_menu.as_ref().expect("context menu must open");
    let sp = menu
        .spell_target
        .as_ref()
        .expect("right-click on misspelled word must include spell target");
    assert!(
        sp.suggestions.iter().any(|s| s == "receive"),
        "lazy right-click suggestions must contain 'receive', got {:?}",
        sp.suggestions
    );
    if let Some(dir) = &dump_dir {
        let img = ctrl.render_frame_rgba(&mut renderer);
        save_rgba_png(&img, &Path::new(dir).join("word_ui_context_menu.png")).unwrap();
    }
    // Click the "receive" suggestion in the context menu!
    click_action(&mut ctrl, |a| {
        matches!(
            a,
            WidgetAction::ApplySpellSuggestion { replacement, .. } if replacement == "receive"
        )
    });
    assert!(
        ctrl.doc
            .paragraph(p_target)
            .unwrap()
            .plain_text()
            .starts_with("receive ")
    );

    // 2. Double-click word -> Contextual Mini-Toolbar appears!
    ctrl.handle_event(UiEvent::PointerDown {
        x: rx,
        y: ry,
        clicks: 2,
        mods: Modifiers::default(),
    });
    ctrl.handle_event(UiEvent::PointerUp { x: rx, y: ry });
    assert!(ctrl.show_mini_toolbar);
    assert!(!ctrl.doc.selection.is_collapsed());
    if let Some(dir) = &dump_dir {
        let img = ctrl.render_frame_rgba(&mut renderer);
        save_rgba_png(&img, &Path::new(dir).join("word_ui_mini_toolbar.png")).unwrap();
    }

    // 3. Alt+Q -> Tell Me Command Palette -> filter "font" -> Enter -> Font Dialog!
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Char('q'),
        mods: Modifiers {
            alt: true,
            ..Modifiers::default()
        },
        timestamp_ms: 200,
    });
    assert!(ctrl.command_palette_open);
    ctrl.handle_event(UiEvent::TextInput {
        text: "font".into(),
        timestamp_ms: 210,
    });
    if let Some(dir) = &dump_dir {
        let img = ctrl.render_frame_rgba(&mut renderer);
        save_rgba_png(&img, &Path::new(dir).join("word_ui_tell_me.png")).unwrap();
    }
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Enter,
        mods: Modifiers::default(),
        timestamp_ms: 220,
    });
    assert!(!ctrl.command_palette_open);
    let open = |ctrl: &AppController| ctrl.form.as_ref().map(|f| f.kind);
    assert_eq!(open(&ctrl), Some(FormKind::Font(Target::Selection)));
    if let Some(dir) = &dump_dir {
        let img = ctrl.render_frame_rgba(&mut renderer);
        save_rgba_png(&img, &Path::new(dir).join("word_ui_font_dialog.png")).unwrap();
    }
    // Toggle ALL CAPS inside Font dialog, then close with Escape
    let toggle = |key| WidgetAction::Form(Box::new(FormAction::Toggle(key)));
    click_action(&mut ctrl, |a| *a == toggle("all_caps"));
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Escape,
        mods: Modifiers::default(),
        timestamp_ms: 230,
    });
    assert_eq!(open(&ctrl), None);

    // 4. Verify Paragraph, Page Setup, Word Count (Ctrl+Shift+G), Shortcuts (Ctrl+/), Hyperlink (Ctrl+K)
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Char('g'),
        mods: Modifiers {
            ctrl: true,
            shift: true,
            ..Modifiers::default()
        },
        timestamp_ms: 240,
    });
    assert_eq!(ctrl.modal_dialog, Some(ModalDialogKind::WordCount));
    let _ = ctrl.render_frame_rgba(&mut renderer);
    ctrl.modal_dialog = None;
    for kind in [FormKind::Paragraph(Target::Selection), FormKind::PageSetup] {
        ctrl.dispatch_widget_action(WidgetAction::OpenForm(kind), 0.0, 0.0);
        let _ = ctrl.render_frame_rgba(&mut renderer);
        assert_eq!(open(&ctrl), Some(kind));
        let ok = WidgetAction::Form(Box::new(FormAction::Ok));
        click_action(&mut ctrl, |a| *a == ok);
        assert_eq!(open(&ctrl), None);
    }
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Char('/'),
        mods: Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
        timestamp_ms: 250,
    });
    assert_eq!(ctrl.modal_dialog, Some(ModalDialogKind::Shortcuts));
    let _ = ctrl.render_frame_rgba(&mut renderer);
    ctrl.modal_dialog = None;

    // Ctrl+K -> Hyperlink inline modal -> insert URL
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Char('k'),
        mods: Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
        timestamp_ms: 260,
    });
    assert_eq!(ctrl.inline_modal, Some(InlineModalKind::Hyperlink));
    ctrl.handle_event(UiEvent::TextInput {
        text: "kata-editor.org".into(),
        timestamp_ms: 270,
    });
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Enter,
        mods: Modifiers::default(),
        timestamp_ms: 280,
    });
    assert_eq!(ctrl.inline_modal, None);
    assert!(ctrl.doc.paragraphs.values().any(|p| {
        p.hyperlinks
            .iter()
            .any(|h| h.target.contains("kata-editor.org"))
    }));

    // 5. Alt-Key Ribbon Keytips -> press 'm' -> jumps to Mailings Tab -> Sample Data -> Finish & Merge!
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::AltOnly,
        mods: Modifiers::default(),
        timestamp_ms: 300,
    });
    assert!(ctrl.keytips_active);
    if let Some(dir) = &dump_dir {
        let img = ctrl.render_frame_rgba(&mut renderer);
        save_rgba_png(&img, &Path::new(dir).join("word_ui_keytips.png")).unwrap();
    }
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Char('m'),
        mods: Modifiers::default(),
        timestamp_ms: 310,
    });
    assert!(!ctrl.keytips_active);
    assert_eq!(ctrl.active_tab, RibbonTab::Mailings);

    let mut mail_ctrl = AppController::new_blank_deterministic();
    mail_ctrl.handle_event(UiEvent::Resize {
        width: 1280,
        height: 820,
    });
    mail_ctrl.active_tab = RibbonTab::Mailings;
    mail_ctrl.handle_event(UiEvent::TextInput {
        text: "Dear ".into(),
        timestamp_ms: 320,
    });
    mail_ctrl.mail.list = kata_io::parse_csv_list(
        "Name,Company\nAda Lovelace,Engines\nAlan Turing,Bletchley\nGrace Hopper,COBOL",
    );
    let fields = ActivePopover::Gallery(Gallery::MergeFields);
    click_action(
        &mut mail_ctrl,
        |a| matches!(a, WidgetAction::TogglePopover(p) if *p == fields),
    );
    click_action(
        &mut mail_ctrl,
        |a| matches!(a, WidgetAction::MailInsertField(f) if f == "Name"),
    );
    mail_ctrl.handle_event(UiEvent::TextInput {
        text: " from ".into(),
        timestamp_ms: 330,
    });
    click_action(
        &mut mail_ctrl,
        |a| matches!(a, WidgetAction::TogglePopover(p) if *p == fields),
    );
    click_action(
        &mut mail_ctrl,
        |a| matches!(a, WidgetAction::MailInsertField(f) if f == "Company"),
    );
    if let Some(dir) = &dump_dir {
        let img = mail_ctrl.render_frame_rgba(&mut renderer);
        save_rgba_png(&img, &Path::new(dir).join("word_ui_mailings.png")).unwrap();
    }
    mail_ctrl.dirty_since_save = false;
    mail_ctrl.open_form(FormKind::FinishMerge { print: false });
    mail_ctrl.dispatch_widget_action(WidgetAction::Form(Box::new(FormAction::Ok)), 0.0, 0.0);
    let all_text: String = mail_ctrl
        .doc
        .ordered_paragraph_ids()
        .into_iter()
        .filter_map(|id| {
            mail_ctrl
                .doc
                .paragraph(id)
                .map(kata_model::Paragraph::plain_text)
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(all_text.contains("Ada Lovelace"));
    assert!(all_text.contains("Alan Turing"));
    assert!(all_text.contains("Grace Hopper"));

    // 6. Multi-Paragraph Selection Delete, Copy/Paste & Undo
    let mut mp = AppController::new_blank_deterministic();
    mp.handle_event(UiEvent::TextInput {
        text: "First paragraph".into(),
        timestamp_ms: 10,
    });
    mp.handle_event(UiEvent::KeyDown {
        key: UiKey::Enter,
        mods: Modifiers::default(),
        timestamp_ms: 20,
    });
    mp.handle_event(UiEvent::TextInput {
        text: "Second paragraph".into(),
        timestamp_ms: 30,
    });
    mp.handle_event(UiEvent::KeyDown {
        key: UiKey::Enter,
        mods: Modifiers::default(),
        timestamp_ms: 40,
    });
    mp.handle_event(UiEvent::TextInput {
        text: "Third paragraph".into(),
        timestamp_ms: 50,
    });
    let pids = mp.doc.ordered_paragraph_ids();
    assert_eq!(pids.len(), 3);
    // Select from middle of para 1 to middle of para 3
    mp.doc.selection = kata_model::Selection {
        anchor: kata_model::DocPos::body(pids[0], 6),
        head: kata_model::DocPos::body(pids[2], 6),
    };
    mp.handle_event(UiEvent::RibbonAction(kata_ui::RibbonCommand::Copy));
    let copied = mp.clipboard.as_ref().unwrap().plain_text.clone();
    assert!(copied.contains("paragraph\nSecond paragraph\nThird "));
    // Backspace deletes across all 3 paragraphs and merges cleanly into 1 paragraph!
    mp.handle_event(UiEvent::KeyDown {
        key: UiKey::Backspace,
        mods: Modifiers::default(),
        timestamp_ms: 60,
    });
    assert_eq!(mp.doc.ordered_paragraph_ids().len(), 1);
    assert_eq!(
        mp.doc.paragraph(pids[0]).unwrap().plain_text(),
        "First paragraph"
    );
    // Undo restores all 3 paragraphs atomically!
    mp.handle_event(UiEvent::RibbonAction(kata_ui::RibbonCommand::Undo));
    assert_eq!(mp.doc.ordered_paragraph_ids().len(), 3);

    // 7. `.txt` and `.tex` format round-trip / export
    let tmp = tempdir().unwrap();
    let txt_path = tmp.path().join("notes.txt");
    let tex_path = tmp.path().join("paper.tex");
    mp.save_file_path(&txt_path);
    mp.save_file_path(&tex_path);
    let tex_src = std::fs::read_to_string(&tex_path).unwrap();
    assert!(tex_src.contains("\\documentclass"));
    assert!(tex_src.contains("Second paragraph"));
    let mut reopened = AppController::new_blank_deterministic();
    reopened.open_file_path(&txt_path);
    assert_eq!(reopened.doc.ordered_paragraph_ids().len(), 3);
}

/// Regression gate ensuring keystroke + relayout stays ultra-fast even with a 60,000-word
/// system dictionary loaded (preventing the desktop `/usr/share/dict/words` typing-lag bug).
#[test]
fn typing_performance_with_60k_dictionary_is_fast() {
    let mut ctrl = AppController::new(
        build_template_document(StarterTemplate::BusinessReport),
        kata_layout::LayoutEngine::deterministic(),
    );
    ctrl.handle_event(UiEvent::Resize {
        width: 1280,
        height: 820,
    });
    // Simulate a 60,000-word Linux `/usr/share/dict/words` dictionary
    ctrl.spell_checker
        .add_dictionary_words("en-US", (0..60_000).map(|i| format!("dictword{i}")));
    let p0 = ctrl.doc.ordered_paragraph_ids()[3];
    ctrl.doc.selection = kata_model::Selection::caret(kata_model::DocPos::body(p0, 0));

    let t0 = std::time::Instant::now();
    for (i, ch) in "Typing fast without lag! ".chars().enumerate() {
        ctrl.handle_event(UiEvent::TextInput {
            text: ch.to_string(),
            timestamp_ms: 1000 + (i as u64) * 20,
        });
    }
    let typing_ms = t0.elapsed().as_millis();
    assert!(
        typing_ms < 750,
        "25 keystrokes + incremental relayout + 60k-dict spellcheck took {typing_ms}ms (expected < 750ms even in debug builds!)"
    );

    // Also test desktop zero-allocation XRGB render path
    let mut renderer = CpuPageRenderer::new_desktop();
    let mut xrgb = vec![0_u32; (ctrl.viewport_width * ctrl.viewport_height) as usize];
    let _ = ctrl.draw_frame(|frame| renderer.draw_into_xrgb(frame, &mut xrgb));
    assert!(xrgb.iter().any(|&px| px != 0));
}

/// Verifies legacy Word 97-2003 (`.doc`) binary OLE2 import AND our native built-in
/// Open / Save As File Browser dialog with interactive extension/format picker.
#[test]
fn legacy_word_97_2003_doc_import_and_builtin_file_browser_dialog() {
    let dump_dir = std::env::var("KATA_DUMP_UI_SCREENSHOTS").ok();
    let mut renderer = CpuPageRenderer::new();

    let tmp = tempdir().unwrap();
    let legacy_doc_path = tmp.path().join("legacy_memo.doc");
    let doc_bytes = kata_io::build_minimal_legacy_doc_bytes(&[
        "Legacy Word 97-2003 Report",
        "Imported cleanly via pure-Rust OLE2 CFBF and CLX piece table.",
    ]);
    std::fs::write(&legacy_doc_path, &doc_bytes).unwrap();
    // Also place a sample .txt file in the same directory to verify extension filtering
    std::fs::write(tmp.path().join("readme.txt"), "plain notes").unwrap();

    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.handle_event(UiEvent::Resize {
        width: 1280,
        height: 820,
    });

    // 1. Open built-in File Open dialog, navigate to tmpdir, filter to `.doc (97-03)`!
    ctrl.dispatch_widget_action(WidgetAction::FileOpenDialog, 0.0, 0.0);
    assert!(ctrl.file_browser.is_some());
    ctrl.dispatch_widget_action(
        WidgetAction::FileBrowserNavigate(tmp.path().to_path_buf()),
        0.0,
        0.0,
    );
    assert_eq!(ctrl.file_browser.as_ref().unwrap().entries.len(), 2);
    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::FileBrowserToggleTypes)
    });
    click_action(
        &mut ctrl,
        |a| matches!(a, WidgetAction::FileBrowserSetFormat(ext) if ext == "doc"),
    );
    assert_eq!(ctrl.file_browser.as_ref().unwrap().entries.len(), 1);
    assert_eq!(
        ctrl.file_browser.as_ref().unwrap().entries[0].name,
        "legacy_memo.doc"
    );
    // Select entry 0 once so it's highlighted for the screenshot
    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::FileBrowserClickEntry(0))
    });
    if let Some(dir) = &dump_dir {
        let img = ctrl.render_frame_rgba(&mut renderer);
        save_rgba_png(&img, &Path::new(dir).join("word_ui_open_dialog.png")).unwrap();
    }
    // Confirm open -> imports the binary Word 97-2003 .doc file!
    click_action(&mut ctrl, |a| matches!(a, WidgetAction::FileBrowserConfirm));
    assert!(ctrl.file_browser.is_none());
    let pids = ctrl.doc.ordered_paragraph_ids();
    assert_eq!(pids.len(), 2);
    assert_eq!(
        ctrl.doc.paragraph(pids[0]).unwrap().plain_text(),
        "Legacy Word 97-2003 Report"
    );
    assert!(
        ctrl.doc
            .paragraph(pids[1])
            .unwrap()
            .plain_text()
            .contains("CLX piece table")
    );

    // 2. Open the Save As dialog, choose LaTeX in the list of types, and save
    ctrl.dispatch_widget_action(WidgetAction::FileSaveAsDialog, 0.0, 0.0);
    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::FileBrowserToggleTypes)
    });
    click_action(
        &mut ctrl,
        |a| matches!(a, WidgetAction::FileBrowserSetFormat(ext) if ext == "tex"),
    );
    assert_eq!(
        ctrl.file_browser.as_ref().unwrap().file_name(),
        "legacy_memo.tex"
    );
    if let Some(dir) = &dump_dir {
        let img = ctrl.render_frame_rgba(&mut renderer);
        save_rgba_png(&img, &Path::new(dir).join("word_ui_save_dialog.png")).unwrap();
    }
    click_action(&mut ctrl, |a| matches!(a, WidgetAction::FileBrowserConfirm));
    assert!(ctrl.file_browser.is_none());
    let saved_tex = tmp.path().join("legacy_memo.tex");
    assert!(saved_tex.exists());
    let tex_contents = std::fs::read_to_string(&saved_tex).unwrap();
    assert!(tex_contents.contains("Legacy Word 97-2003 Report"));
}

/// Verifies Group 1 (Format Painter, Change Case, Borders, Sort, Go To),
/// Group 2 (Tabs, Borders & Shading, Bookmark, Symbol, Modify Style, Custom Watermark, Save Changes),
/// and Group 3 (Split Table Design/Layout, Picture Format + handles, Header/Footer, Equation).
#[test]
fn groups_1_2_3_home_tools_extra_dialogs_and_contextual_tabs() {
    let dump_dir = std::env::var("KATA_DUMP_UI_SCREENSHOTS").ok();
    let mut renderer = CpuPageRenderer::new();

    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.handle_event(UiEvent::Resize {
        width: 1280,
        height: 820,
    });

    // Type 3 paragraphs for sorting, case-changing, and format-painting
    for (i, line) in ["zebra item", "apple item", "mango item"]
        .into_iter()
        .enumerate()
    {
        if i > 0 {
            ctrl.handle_event(UiEvent::KeyDown {
                key: UiKey::Enter,
                mods: Modifiers::default(),
                timestamp_ms: 10 + (i as u64) * 10,
            });
        }
        ctrl.handle_event(UiEvent::TextInput {
            text: line.into(),
            timestamp_ms: 15 + (i as u64) * 10,
        });
    }

    // Group 1: Sort Paragraphs A -> Z
    // The button opens the dialog, as in Word.
    click_action(&mut ctrl, |a| *a == WidgetAction::OpenForm(FormKind::Sort));
    click_action(&mut ctrl, |a| {
        *a == WidgetAction::Form(Box::new(FormAction::Ok))
    });
    let pids = ctrl.doc.ordered_paragraph_ids();
    assert_eq!(
        ctrl.doc.paragraph(pids[0]).unwrap().plain_text(),
        "apple item"
    );
    assert_eq!(
        ctrl.doc.paragraph(pids[1]).unwrap().plain_text(),
        "mango item"
    );
    assert_eq!(
        ctrl.doc.paragraph(pids[2]).unwrap().plain_text(),
        "zebra item"
    );

    // Group 1: Change Case (UPPERCASE, then Capitalize Each Word)
    ctrl.doc.selection = kata_model::Selection {
        anchor: kata_model::DocPos::body(pids[0], 0),
        head: kata_model::DocPos::body(pids[0], 10),
    };
    ctrl.dispatch_widget_action(
        WidgetAction::ChangeCase(kata_ui::CaseTransform::Upper),
        0.0,
        0.0,
    );
    assert_eq!(
        ctrl.doc.paragraph(pids[0]).unwrap().plain_text(),
        "APPLE ITEM"
    );
    ctrl.dispatch_widget_action(
        WidgetAction::ChangeCase(kata_ui::CaseTransform::CapitalizeWords),
        0.0,
        0.0,
    );
    assert_eq!(
        ctrl.doc.paragraph(pids[0]).unwrap().plain_text(),
        "Apple Item"
    );

    // Group 1: Format Painter (capture Bold on para 0 -> paint onto para 1)
    ctrl.handle_event(UiEvent::RibbonAction(kata_ui::RibbonCommand::ToggleBold));
    click_action(&mut ctrl, |a| matches!(a, WidgetAction::FormatPainterClick));
    assert!(!matches!(
        ctrl.format_painter,
        kata_ui::FormatPainterState::Inactive
    ));
    ctrl.doc.selection = kata_model::Selection {
        anchor: kata_model::DocPos::body(pids[1], 0),
        head: kata_model::DocPos::body(pids[1], 5),
    };
    ctrl.drag_mode = kata_ui::controller::DragMode::SelectText;
    ctrl.handle_event(UiEvent::PointerUp { x: 200.0, y: 300.0 });
    assert_eq!(
        ctrl.doc.paragraph(pids[1]).unwrap().runs[0].props.bold,
        kata_model::ToggleProp::ToggleOn
    );

    // Group 1 & 2: Paragraph Borders & Shading + Tabs + Bookmark + Symbol + Style + Custom Watermark + Go To
    ctrl.dispatch_widget_action(
        WidgetAction::SetParagraphBorder(kata_ui::BorderPreset::Box),
        0.0,
        0.0,
    );
    assert!(ctrl.doc.paragraph(pids[1]).unwrap().props.borders.is_some());

    let press = |ctrl: &mut AppController, action| {
        let action = WidgetAction::Form(Box::new(action));
        click_action(ctrl, |a| *a == action);
    };
    let tabs = FormKind::Tabs(Target::Selection);
    ctrl.dispatch_widget_action(WidgetAction::OpenForm(tabs), 0.0, 0.0);
    ctrl.handle_event(UiEvent::TextInput {
        text: "3\"".into(),
        timestamp_ms: 200,
    });
    press(&mut ctrl, FormAction::Press("set"));
    press(&mut ctrl, FormAction::Ok);
    assert_eq!(ctrl.doc.paragraph(pids[1]).unwrap().props.tabs.len(), 1);

    ctrl.dispatch_widget_action(
        WidgetAction::OpenModalDialog(ModalDialogKind::Bookmark),
        0.0,
        0.0,
    );
    ctrl.handle_event(UiEvent::TextInput {
        text: "sec_intro".into(),
        timestamp_ms: 200,
    });
    click_action(&mut ctrl, |a| matches!(a, WidgetAction::BookmarkAdd));
    assert_eq!(ctrl.doc.bookmarks.len(), 1);

    ctrl.dispatch_widget_action(
        WidgetAction::OpenModalDialog(ModalDialogKind::Symbol),
        0.0,
        0.0,
    );
    click_action(
        &mut ctrl,
        |a| matches!(a, WidgetAction::InsertSymbol(s) if s == "Ω"),
    );
    assert!(
        ctrl.doc
            .paragraph(pids[1])
            .unwrap()
            .plain_text()
            .contains('Ω')
    );

    let modify = WidgetAction::OpenForm(FormKind::ModifyStyle);
    ctrl.dispatch_widget_action(modify, 0.0, 0.0);
    press(&mut ctrl, FormAction::Toggle("italic"));
    press(&mut ctrl, FormAction::Ok);
    assert_eq!(
        ctrl.doc.styles.styles["Normal"].rpr.italic,
        kata_model::ToggleProp::ToggleOn
    );

    let watermark = WidgetAction::OpenForm(FormKind::Watermark);
    ctrl.dispatch_widget_action(watermark, 0.0, 0.0);
    let form = ctrl.form.as_mut().unwrap();
    form.set_text("text", "DRAFT");
    press(&mut ctrl, FormAction::Ok);
    assert_eq!(
        ctrl.doc.sections[0].props.watermark.as_ref().unwrap().text,
        "DRAFT"
    );

    // Go To Paragraph 3 via Ctrl+G
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Char('g'),
        mods: Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
        timestamp_ms: 250,
    });
    assert_eq!(ctrl.modal_dialog, Some(ModalDialogKind::GoTo));
    ctrl.handle_event(UiEvent::TextInput {
        text: "3".into(),
        timestamp_ms: 260,
    });
    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::GoToSubmitParagraph)
    });
    assert_eq!(ctrl.doc.selection.head.paragraph, pids[2]);

    // Group 3: Split Table Design vs Table Layout + Table Properties
    ctrl.dispatch_widget_action(WidgetAction::InsertTable { rows: 2, cols: 2 }, 0.0, 0.0);
    ctrl.active_tab = RibbonTab::TableDesign;
    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::Word(WordCommand::TableStyle(_)))
    });
    ctrl.active_tab = RibbonTab::TableLayout;
    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::TableInsertColRight)
    });
    let tid = *ctrl.doc.tables.keys().next().unwrap();
    assert_eq!(ctrl.doc.tables.get(&tid).unwrap().grid_cols.len(), 3);
    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::Word(WordCommand::DistributeColumns))
    });

    // Group 3: Picture Format contextual tab + 8-point canvas handles + resize
    ctrl.dispatch_widget_action(WidgetAction::InsertTextBox, 0.0, 0.0);
    assert!(ctrl.selected_float.is_some());
    assert_eq!(ctrl.active_tab, RibbonTab::ShapeFormat);
    if let Some(dir) = &dump_dir {
        let img = ctrl.render_frame_rgba(&mut renderer);
        save_rgba_png(&img, &Path::new(dir).join("word_ui_picture_handles.png")).unwrap();
    }
    let fid = ctrl.selected_float.unwrap();
    let w_before = ctrl.doc.floats.get(&fid).unwrap().width;
    ctrl.dispatch_widget_action(WidgetAction::ObjectScale(110), 0.0, 0.0);
    assert!(ctrl.doc.floats.get(&fid).unwrap().width > w_before);

    // Group 3: Header & Footer contextual tab
    ctrl.dispatch_widget_action(
        WidgetAction::InsertHeaderFooter { is_header: true },
        0.0,
        0.0,
    );
    assert_eq!(ctrl.active_tab, RibbonTab::HeaderFooter);
    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::HeaderFooterToggleDiffFirst)
    });
    assert!(ctrl.doc.sections[0].props.different_first_page);
    click_action(&mut ctrl, |a| matches!(a, WidgetAction::HeaderFooterClose));
    assert!(!ctrl.editing_header_footer);

    // Group 3: Equation contextual tab
    ctrl.run_word_command(kata_ui::commands::WordCommand::NewEquation);
    assert_eq!(ctrl.active_tab, RibbonTab::Equation);
    if let Some(dir) = &dump_dir {
        let img = ctrl.render_frame_rgba(&mut renderer);
        save_rgba_png(&img, &Path::new(dir).join("word_ui_equation_tab.png")).unwrap();
    }

    // Group 2: Save Changes Confirmation Dialog when dirty
    assert!(ctrl.dirty_since_save);
    assert!(!ctrl.request_close_window());
    assert_eq!(ctrl.modal_dialog, Some(ModalDialogKind::SaveChanges));
    click_action(&mut ctrl, |a| matches!(a, WidgetAction::SaveChangesDiscard));
    assert!(ctrl.should_exit);
}

/// Verifies the Wordcraft-based open-source font catalog, script detection, Font Manager UI,
/// and (when `KATA_LIVE_FONT_TEST=1`) live downloading + rendering of Arabic, Chinese, Japanese,
/// and Korean text with per-character fallback and Arabic contextual joining.
#[test]
fn multilingual_font_manager_and_script_fallback() {
    use kata_layout::{
        FONT_CATALOG, LayoutEngine, ScriptTag, catalog_font_by_id, detect_document_scripts,
    };

    let dump_dir = std::env::var("KATA_DUMP_UI_SCREENSHOTS").ok();
    let mut renderer = CpuPageRenderer::new();

    // 1. Verify catalog covers Wordcraft baseline (Office + Arabic + CJK + Global scripts)
    for req_id in [
        "carlito-regular",
        "caladea-regular",
        "inter",
        "noto-sans-arabic",
        "noto-sans-sc",
        "noto-sans-jp",
        "noto-sans-kr",
        "noto-sans-devanagari",
        "noto-sans-thai",
        "noto-sans-hebrew",
    ] {
        assert!(
            catalog_font_by_id(req_id).is_some(),
            "missing required open-source font {req_id} in FONT_CATALOG"
        );
    }
    assert!(FONT_CATALOG.len() >= 20);

    // 2. Build a multilingual document with English, Arabic, Chinese, Japanese, Korean, Hindi, Thai
    let mut ctrl = AppController::new(
        kata_model::Document::new_empty(),
        if std::env::var("KATA_LIVE_FONT_TEST").is_ok() {
            LayoutEngine::system_with_fallback()
        } else {
            LayoutEngine::deterministic()
        },
    );
    ctrl.handle_event(UiEvent::Resize {
        width: 1280,
        height: 820,
    });

    let sample_lines = [
        "Global Multilingual Document — Kata Word Processor",
        "Arabic (RTL): مرحبا بالعالم — معالج نصوص كاتا باللغة العربية",
        "Chinese (SC): 你好世界 — 纯 Rust 编写的现代文字处理器",
        "Japanese (JP): こんにちは世界 — 日本語ドキュメントのテスト",
        "Korean (KR): 안녕하세요 세계 — 한국어 문서 편집기 테스트",
        "Hindi & Thai: नमस्ते दुनिया — สวัสดีชาวโลก",
    ];
    for (i, line) in sample_lines.iter().enumerate() {
        if i > 0 {
            ctrl.handle_event(UiEvent::KeyDown {
                key: UiKey::Enter,
                mods: Modifiers::default(),
                timestamp_ms: 10 + (i as u64) * 10,
            });
        }
        ctrl.handle_event(UiEvent::TextInput {
            text: (*line).to_string(),
            timestamp_ms: 15 + (i as u64) * 10,
        });
    }

    let scripts = detect_document_scripts(&ctrl.doc);
    assert!(scripts.contains(&ScriptTag::Arabic));
    assert!(scripts.contains(&ScriptTag::CjkSc));
    assert!(scripts.contains(&ScriptTag::Japanese));
    assert!(scripts.contains(&ScriptTag::Korean));
    assert!(scripts.contains(&ScriptTag::Devanagari));
    assert!(scripts.contains(&ScriptTag::Thai));

    // 3. Open Font Manager UI via Title Bar `Fonts` button & verify filters
    click_action(&mut ctrl, |a| {
        matches!(
            a,
            WidgetAction::OpenModalDialog(ModalDialogKind::FontManager)
        )
    });
    assert_eq!(ctrl.modal_dialog, Some(ModalDialogKind::FontManager));
    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::FontManagerFilter(2))
    });
    click_action(&mut ctrl, |a| {
        matches!(a, WidgetAction::FontManagerFilter(0))
    });
    if let Some(dir) = &dump_dir {
        let img = ctrl.render_frame_rgba(&mut renderer);
        save_rgba_png(&img, &Path::new(dir).join("word_ui_font_manager.png")).unwrap();
    }
    ctrl.modal_dialog = None;

    // 4. Optional live download & visual glyph verification (Arabic + Chinese + Japanese + Korean + Hindi + Thai)
    if std::env::var("KATA_LIVE_FONT_TEST").is_ok() {
        for fid in [
            "noto-sans-arabic",
            "noto-sans-sc",
            "noto-sans-jp",
            "noto-sans-kr",
            "noto-sans-devanagari",
            "noto-sans-thai",
        ] {
            let entry = catalog_font_by_id(fid).unwrap();
            ctrl.layout_engine
                .fonts_mut()
                .install_catalog_font(entry)
                .unwrap_or_else(|e| panic!("failed to install {fid}: {e}"));
        }
        ctrl.relayout();
        assert!(ctrl.fonts().has_script_coverage(ScriptTag::Arabic));
        assert!(ctrl.fonts().has_script_coverage(ScriptTag::CjkSc));
        assert!(ctrl.fonts().has_script_coverage(ScriptTag::Japanese));
        assert!(ctrl.fonts().has_script_coverage(ScriptTag::Korean));
        assert!(ctrl.fonts().has_script_coverage(ScriptTag::Devanagari));
        assert!(ctrl.fonts().has_script_coverage(ScriptTag::Thai));

        // Verify non-zero glyphs for Arabic, Chinese, Japanese, Korean via fallback
        let base_fid = ctrl.fonts().resolve_font("Liberation Sans", false, false);
        for ch in ['م', 'ع', '你', '好', 'こ', 'ん', '안', '녕', 'न', 'ส'] {
            let (_fid, gid, _adv) = ctrl.fonts().measure_char_with_fallback(
                base_fid,
                false,
                false,
                kata_primitives::HalfPt(24),
                ch,
            );
            assert_ne!(gid, 0, "expected real fallback glyph (gid != 0) for '{ch}'");
        }

        if let Some(dir) = &dump_dir {
            let img = ctrl.render_frame_rgba(&mut renderer);
            save_rgba_png(&img, &Path::new(dir).join("word_ui_multilingual.png")).unwrap();
        }
    }
}

/// Verifies full table editing, interactive column/row/corner drag-resize, top-left whole-table
/// select + multi-cell formatting/shading, multi-line Enter inside cells, and moving the cursor
/// cleanly below (and back above) a table via both keyboard arrows and pointer clicks.
#[test]
fn table_edit_resize_multicell_selection_and_cursor_below_table() {
    use kata_model::{Block, Document, TableAutoFit, ToggleProp};
    use kata_primitives::{Color, NodeId};
    use kata_ui::RibbonCommand;

    let find_cell = |doc: &Document, pid: NodeId| -> Option<(NodeId, usize, usize)> {
        for (&tid, tbl) in &doc.tables {
            for (r, row) in tbl.rows.iter().enumerate() {
                for (c, cell) in row.cells.iter().enumerate() {
                    if cell.blocks.contains(&Block::Paragraph(pid)) {
                        return Some((tid, r, c));
                    }
                }
            }
        }
        None
    };

    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.handle_event(UiEvent::Resize {
        width: 1280,
        height: 820,
    });
    let mut renderer = CpuPageRenderer::new();
    let dump_dir = std::env::var("KATA_DUMP_UI_SCREENSHOTS").ok();

    // Type heading paragraph above the table
    ctrl.handle_event(UiEvent::TextInput {
        text: "Above Table Heading".to_string(),
        timestamp_ms: 10,
    });
    let top_para = ctrl.doc.selection.head.paragraph;

    // 1. Insert a 2x3 table at the end of the document
    ctrl.dispatch_widget_action(
        WidgetAction::Ribbon(RibbonCommand::InsertTable { rows: 2, cols: 3 }),
        0.0,
        0.0,
    );
    assert_eq!(ctrl.doc.tables.len(), 1);
    let tid = *ctrl.doc.tables.keys().next().unwrap();

    // Must automatically have a trailing body paragraph below the newly inserted table!
    let blocks = &ctrl.doc.sections[0].blocks;
    let tbl_idx = blocks
        .iter()
        .position(|b| *b == Block::Table(tid))
        .expect("table in section blocks");
    assert!(
        tbl_idx + 1 < blocks.len(),
        "expected an editable paragraph automatically created below inserted table"
    );
    let Block::Paragraph(below_para) = blocks[tbl_idx + 1] else {
        panic!("expected trailing block after table to be a Paragraph");
    };

    // Caret should currently be inside cell (0, 0)
    let cell_00 = ctrl.doc.selection.head.paragraph;
    assert_ne!(cell_00, top_para);
    assert_ne!(cell_00, below_para);
    assert!(find_cell(&ctrl.doc, cell_00).is_some());

    // 2. Type in cell (0, 0) and press Enter -> must start a new paragraph inside the cell
    ctrl.handle_event(UiEvent::TextInput {
        text: "Header 1".to_string(),
        timestamp_ms: 20,
    });
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Enter,
        mods: Modifiers::default(),
        timestamp_ms: 25,
    });
    ctrl.handle_event(UiEvent::TextInput {
        text: "Line 2".to_string(),
        timestamp_ms: 30,
    });
    let second = ctrl.doc.selection.head.paragraph;
    assert_ne!(second, cell_00);
    assert_eq!(
        find_cell(&ctrl.doc, second),
        find_cell(&ctrl.doc, cell_00),
        "Enter inside a table cell keeps the caret in the cell"
    );
    let text = |id| ctrl.doc.paragraph(id).unwrap().plain_text();
    assert_eq!(
        (text(cell_00).as_str(), text(second).as_str()),
        ("Header 1", "Line 2")
    );

    // 3. Tab across cells & type labels
    for (i, label) in [
        "Header 2",
        "Header 3",
        "Row 2 Col 1",
        "Row 2 Col 2",
        "Row 2 Col 3",
    ]
    .iter()
    .enumerate()
    {
        ctrl.handle_event(UiEvent::KeyDown {
            key: UiKey::Tab,
            mods: Modifiers::default(),
            timestamp_ms: 40 + (i as u64) * 10,
        });
        ctrl.handle_event(UiEvent::TextInput {
            text: (*label).to_string(),
            timestamp_ms: 45 + (i as u64) * 10,
        });
    }
    let cell_12 = ctrl.doc.selection.head.paragraph;
    assert_eq!(find_cell(&ctrl.doc, cell_12), Some((tid, 1, 2)));

    // 4. Press Down arrow from bottom row of table -> MUST exit into the paragraph BELOW the table!
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Down,
        mods: Modifiers::default(),
        timestamp_ms: 120,
    });
    assert_eq!(
        ctrl.doc.selection.head.paragraph, below_para,
        "Down arrow from bottom row of table must move cursor to paragraph below the table"
    );
    ctrl.handle_event(UiEvent::TextInput {
        text: "Cursor moved cleanly below the table!".to_string(),
        timestamp_ms: 130,
    });
    assert_eq!(
        ctrl.doc.paragraph(below_para).unwrap().plain_text(),
        "Cursor moved cleanly below the table!"
    );

    // 5. Press Up arrow from below the table -> MUST re-enter bottom row of table, then top row, then above!
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Up,
        mods: Modifiers::default(),
        timestamp_ms: 140,
    });
    assert_eq!(
        find_cell(&ctrl.doc, ctrl.doc.selection.head.paragraph).map(|(t, r, _)| (t, r)),
        Some((tid, 1)),
        "Up arrow from below table should enter bottom row (row 1)"
    );
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Up,
        mods: Modifiers::default(),
        timestamp_ms: 150,
    });
    assert_eq!(
        find_cell(&ctrl.doc, ctrl.doc.selection.head.paragraph).map(|(t, r, _)| (t, r)),
        Some((tid, 0)),
        "Up arrow from row 1 should enter top row (row 0)"
    );
    // Row 0 has two visual lines in cell 0,0, so press Up until we reach top_para
    for step in 0..4 {
        ctrl.handle_event(UiEvent::KeyDown {
            key: UiKey::Up,
            mods: Modifiers::default(),
            timestamp_ms: 160 + step * 10,
        });
        if ctrl.doc.selection.head.paragraph == top_para {
            break;
        }
    }
    assert_eq!(
        ctrl.doc.selection.head.paragraph, top_para,
        "Up arrow from top row of table must exit to paragraph above the table"
    );

    // 6. Interactive column divider drag resize (`TableResizeCol`)
    let orig_col0 = ctrl.doc.tables[&tid].grid_cols[0].0;
    let frame = build_word_ui_frame(&ctrl);
    let col_hit = frame
        .hits
        .iter()
        .find(|h| matches!(h.action, WidgetAction::TableResizeCol { table_id, col_idx: 0 } if table_id == tid))
        .expect("expected column 0 resize hit target on table")
        .rect;
    let sx = col_hit.x + col_hit.w * 0.5;
    let sy = col_hit.y + col_hit.h * 0.5;
    ctrl.handle_event(UiEvent::PointerDown {
        x: sx,
        y: sy,
        clicks: 1,
        mods: Modifiers::default(),
    });
    ctrl.handle_event(UiEvent::PointerMove {
        x: sx + 45.0,
        y: sy,
    });
    ctrl.handle_event(UiEvent::PointerUp {
        x: sx + 45.0,
        y: sy,
    });
    let new_col0 = ctrl.doc.tables[&tid].grid_cols[0].0;
    assert!(
        new_col0 > orig_col0 + 200,
        "expected column 0 width to grow after right drag: before={orig_col0}, after={new_col0}"
    );
    assert_eq!(ctrl.doc.tables[&tid].auto_fit, TableAutoFit::Fixed);

    // 7. Interactive row border drag resize (`TableResizeRow`)
    let orig_row0_h = ctrl.doc.tables[&tid].rows[0].height.map_or(0, |h| h.0);
    let frame = build_word_ui_frame(&ctrl);
    let row_hit = frame
        .hits
        .iter()
        .find(|h| matches!(h.action, WidgetAction::TableResizeRow { table_id, row_idx: 0 } if table_id == tid))
        .expect("expected row 0 resize hit target on table")
        .rect;
    let rx = row_hit.x + row_hit.w * 0.5;
    let ry = row_hit.y + row_hit.h * 0.5;
    ctrl.handle_event(UiEvent::PointerDown {
        x: rx,
        y: ry,
        clicks: 1,
        mods: Modifiers::default(),
    });
    ctrl.handle_event(UiEvent::PointerMove {
        x: rx,
        y: ry + 24.0,
    });
    ctrl.handle_event(UiEvent::PointerUp {
        x: rx,
        y: ry + 24.0,
    });
    let new_row0_h = ctrl.doc.tables[&tid].rows[0].height.map_or(0, |h| h.0);
    assert!(
        new_row0_h > orig_row0_h,
        "expected row 0 height to increase after downward drag: before={orig_row0_h}, after={new_row0_h}"
    );

    // 8. Interactive bottom-right corner grip drag (`TableResizeCorner`)
    let before_total_w: i32 = ctrl.doc.tables[&tid].grid_cols.iter().map(|w| w.0).sum();
    let frame = build_word_ui_frame(&ctrl);
    let corner_hit = frame
        .hits
        .iter()
        .find(|h| matches!(h.action, WidgetAction::TableResizeCorner(t) if t == tid))
        .expect("expected bottom-right table corner resize grip")
        .rect;
    let gx = corner_hit.x + corner_hit.w * 0.5;
    let gy = corner_hit.y + corner_hit.h * 0.5;
    ctrl.handle_event(UiEvent::PointerDown {
        x: gx,
        y: gy,
        clicks: 1,
        mods: Modifiers::default(),
    });
    ctrl.handle_event(UiEvent::PointerMove {
        x: gx - 30.0,
        y: gy + 18.0,
    });
    ctrl.handle_event(UiEvent::PointerUp {
        x: gx - 30.0,
        y: gy + 18.0,
    });
    let after_total_w: i32 = ctrl.doc.tables[&tid].grid_cols.iter().map(|w| w.0).sum();
    assert!(
        after_total_w < before_total_w,
        "expected corner drag left to shrink total table width: before={before_total_w}, after={after_total_w}"
    );

    // 9. Click top-left `⊞` table select handle (`TableSelectAll`) + Bold + Shade all cells!
    click_action(
        &mut ctrl,
        |a| matches!(a, WidgetAction::TableSelectAll(t) if *t == tid),
    );
    assert!(!ctrl.doc.selection.is_collapsed());
    assert_eq!(ctrl.active_tab, RibbonTab::TableDesign);

    ctrl.dispatch_widget_action(WidgetAction::Ribbon(RibbonCommand::ToggleBold), 0.0, 0.0);
    ctrl.dispatch_widget_action(
        WidgetAction::TableShadeCell(Some(Color::rgb(0xE8, 0xF1, 0xFB))),
        0.0,
        0.0,
    );

    // Verify EVERY cell in the 2x3 table is both shaded AND bold!
    let tbl = &ctrl.doc.tables[&tid];
    for (r_idx, row) in tbl.rows.iter().enumerate() {
        for (c_idx, cell) in row.cells.iter().enumerate() {
            assert!(
                cell.shading.is_some(),
                "expected cell ({r_idx}, {c_idx}) to be shaded after whole-table select + shade"
            );
            for blk in &cell.blocks {
                if let Block::Paragraph(pid) = blk {
                    let p = ctrl.doc.paragraph(*pid).unwrap();
                    assert!(
                        p.runs.iter().all(|r| r.props.bold == ToggleProp::ToggleOn),
                        "expected all runs in cell ({r_idx}, {c_idx}) to be bold"
                    );
                }
            }
        }
    }

    // Dump visual screenshot of the resized, shaded, selected table with handles & text below it
    if let Some(dir) = &dump_dir {
        let img = ctrl.render_frame_rgba(&mut renderer);
        save_rgba_png(&img, &Path::new(dir).join("word_ui_table_handles.png")).unwrap();
    }

    // 10. Verify clicking BELOW a table with NO trailing paragraph auto-creates one!
    let below_idx = ctrl.doc.sections[0]
        .blocks
        .iter()
        .position(|b| *b == Block::Paragraph(below_para))
        .expect("below_para in section blocks");
    ctrl.doc
        .apply(kata_model::Transaction::new(
            "Remove trailing para",
            vec![kata_model::DocOp::DeleteParagraph {
                section_idx: 0,
                block_idx: below_idx,
            }],
        ))
        .expect("delete trailing paragraph cleanly");
    ctrl.relayout();
    let frame = build_word_ui_frame(&ctrl);
    // Click 60px below the corner grip (empty white page area below table)
    let click_y = corner_hit.y + 70.0;
    let click_x = frame.canvas_rect.x + frame.canvas_rect.w * 0.4;
    ctrl.handle_event(UiEvent::PointerDown {
        x: click_x,
        y: click_y,
        clicks: 1,
        mods: Modifiers::default(),
    });
    ctrl.handle_event(UiEvent::PointerUp {
        x: click_x,
        y: click_y,
    });
    assert!(
        find_cell(&ctrl.doc, ctrl.doc.selection.head.paragraph).is_none(),
        "clicking below a trailing table with no trailing paragraph must auto-create and focus a paragraph below it"
    );
    ctrl.handle_event(UiEvent::TextInput {
        text: "Auto-created below table!".to_string(),
        timestamp_ms: 200,
    });
    let created_pid = ctrl.doc.selection.head.paragraph;
    assert_eq!(
        ctrl.doc.paragraph(created_pid).unwrap().plain_text(),
        "Auto-created below table!"
    );
}
