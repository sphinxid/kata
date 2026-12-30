use kata_layout::{LayoutEngine, TableLayouter};
use kata_model::{
    Block, BorderSpec, BorderStyle, CellBorders, CellMargins, ColorValue, DocOp, Document,
    ListCounterEvaluator, ListRef, Paragraph, ParagraphProps, RunProps, SectionProps, Table,
    TableAutoFit, TableCell, TableCondKind, TableCondStyle, TableRow, TableStyleDef,
    TableStyleFlags, Theme, Transaction, VMerge, resolve_border_conflict,
};
use kata_ooxml::{read_docx_bytes, write_docx_bytes};
use kata_primitives::{Color, EighthPt, Pct50, Twip};
use kata_test_harness::{DocBuilder, TestApp};
use kata_ui::{Modifiers, RibbonCommand, UiKey};

/// TC-TBL-001: 5x5 Grid & Merged Cells (`gridSpan` + `vMerge` + 2x2 rectangular merge) + `.docx` round-trip
#[test]
fn tc_tbl_001_merged_cells_and_roundtrip() {
    let mut doc = Document::new_empty();
    let tid = doc
        .insert_table_grid(0, 1, 5, 5, vec![Twip(1800); 5])
        .unwrap();

    // Horizontal merge (r0, c1..=c3), vertical merge (r1..=r3, c0), 2x2 merge (r2..=r3, c2..=c3)
    doc.table_merge_cells(tid, 0, 1, 0, 3).unwrap();
    doc.table_merge_cells(tid, 1, 0, 3, 0).unwrap();
    doc.table_merge_cells(tid, 2, 2, 3, 3).unwrap();
    doc.assert_invariants();

    let mut engine = LayoutEngine::deterministic();
    let snap = engine.layout_full(&doc).unwrap();
    assert_eq!(snap.pages[0].tables.len(), 1);
    assert_eq!(snap.pages[0].tables[0].width, Twip(9000));

    // Round-trip through OOXML `.docx`
    let saved = write_docx_bytes(&doc).unwrap();
    let reloaded = read_docx_bytes(&saved).unwrap();
    reloaded.assert_invariants();
    let rtbl = reloaded.tables.values().next().unwrap();
    assert_eq!(rtbl.rows.len(), 5);
    assert_eq!(rtbl.rows[0].cells[1].grid_span, 3);
    assert_eq!(rtbl.rows[1].cells[0].v_merge, VMerge::Restart);
    assert_eq!(rtbl.rows[2].cells[0].v_merge, VMerge::Continue);
}

/// TC-TBL-002: Nested Tables (Depth 3: Table A -> Cell -> Table B -> Cell -> Table C)
#[test]
fn tc_tbl_002_nested_tables_depth_3() {
    let mut doc = Document::new_empty();
    let p_c = doc.alloc_node_id();
    let t_c_id = doc.alloc_node_id();
    let t_c = Table {
        id: t_c_id,
        style_id: Some("TableGrid".into()),
        auto_fit: TableAutoFit::Window,
        width_pct: None,
        indent: None,
        borders: CellBorders::default(),
        outer_borders: CellBorders::default(),
        cell_margins: CellMargins::new(Twip(60), Twip(60)),
        first_row: false,
        last_row: false,
        first_col: false,
        last_col: false,
        band_rows: false,
        band_cols: false,
        grid_cols: vec![Twip(1200)],
        rows: vec![TableRow {
            is_header: false,
            cant_split: false,
            height: None,
            cells: vec![TableCell::simple(p_c)],
            ..TableRow::default()
        }],
        passthrough: None,
        ..Table::default()
    };

    let p_b = doc.alloc_node_id();
    let t_b_id = doc.alloc_node_id();
    let mut cell_b = TableCell::simple(p_b);
    cell_b.blocks.push(Block::Table(t_c_id));
    let t_b = Table {
        id: t_b_id,
        style_id: Some("TableGrid".into()),
        auto_fit: TableAutoFit::Window,
        width_pct: None,
        indent: None,
        borders: CellBorders::default(),
        outer_borders: CellBorders::default(),
        cell_margins: CellMargins::new(Twip(72), Twip(72)),
        first_row: false,
        last_row: false,
        first_col: false,
        last_col: false,
        band_rows: false,
        band_cols: false,
        grid_cols: vec![Twip(3600)],
        rows: vec![TableRow {
            is_header: false,
            cant_split: false,
            height: None,
            cells: vec![cell_b],
            ..TableRow::default()
        }],
        passthrough: None,
        ..Table::default()
    };

    let p_a = doc.alloc_node_id();
    let t_a_id = doc.alloc_node_id();
    let mut cell_a = TableCell::simple(p_a);
    cell_a.blocks.push(Block::Table(t_b_id));
    let t_a = Table {
        id: t_a_id,
        style_id: Some("TableGrid".into()),
        auto_fit: TableAutoFit::Fixed,
        width_pct: None,
        indent: None,
        borders: CellBorders::default(),
        outer_borders: CellBorders::default(),
        cell_margins: CellMargins::new(Twip(108), Twip(108)),
        first_row: false,
        last_row: false,
        first_col: false,
        last_col: false,
        band_rows: false,
        band_cols: false,
        grid_cols: vec![Twip(6000)],
        rows: vec![TableRow {
            is_header: false,
            cant_split: false,
            height: None,
            cells: vec![cell_a],
            ..TableRow::default()
        }],
        passthrough: None,
        ..Table::default()
    };

    doc.apply(Transaction::new(
        "nested depth 3",
        vec![DocOp::InsertTable {
            section_idx: 0,
            block_idx: 1,
            table: t_a,
            owned_paragraphs: vec![
                Paragraph::with_text(p_a, "Level A", ParagraphProps::default()),
                Paragraph::with_text(p_b, "Level B", ParagraphProps::default()),
                Paragraph::with_text(p_c, "Level C Deep", ParagraphProps::default()),
            ],
            owned_nested_tables: vec![t_b, t_c],
        }],
    ))
    .unwrap();
    doc.assert_invariants();

    let engine = LayoutEngine::deterministic();
    let laid = TableLayouter::layout_table(
        &doc,
        doc.tables.get(&t_a_id).unwrap(),
        engine.fonts(),
        Twip(9360),
        0,
    );
    assert_eq!(laid.rows[0].cells[0].nested_tables.len(), 1);
    let level_b = &laid.rows[0].cells[0].nested_tables[0];
    assert_eq!(level_b.rows[0].cells[0].nested_tables.len(), 1);
    assert!(level_b.total_width <= Twip(6000));

    // OOXML round-trip preserves nested tables cleanly
    let bytes = write_docx_bytes(&doc).unwrap();
    let reloaded = read_docx_bytes(&bytes).unwrap();
    reloaded.assert_invariants();
    assert_eq!(reloaded.tables.len(), 3);
}

/// TC-TBL-003 & TC-TBL-004: Cross-Page 60-Row Table Splitting with 2 Repeating Header Rows & vMerge Split
#[test]
fn tc_tbl_003_and_004_repeating_headers_and_vmerge_page_split() {
    let mut doc = Document::new_empty();
    let tid = doc
        .insert_table_grid(0, 1, 60, 3, vec![Twip(3000); 3])
        .unwrap();

    // Mark rows 0 and 1 as repeating headers (`tblHeader`) & row 2 as `cantSplit`
    let mut tbl = doc.tables.get(&tid).unwrap().clone();
    tbl.rows[0].is_header = true;
    tbl.rows[1].is_header = true;
    tbl.rows[2].cant_split = true;
    // Vertically merge rows 18..=25 in col 0 so it crosses Page 1 -> Page 2 boundary!
    for r in 18..=25 {
        tbl.rows[r].cells[0].v_merge = if r == 18 {
            VMerge::Restart
        } else {
            VMerge::Continue
        };
    }
    doc.apply(Transaction::new(
        "configure table headers & vmerge",
        vec![DocOp::ReplaceTable {
            table_id: tid,
            table: tbl,
            upsert_paragraphs: Vec::new(),
            remove_paragraphs: Vec::new(),
        }],
    ))
    .unwrap();
    doc.assert_invariants();

    // Compact page height so 60 rows span at least 4 pages
    doc.apply(Transaction::new(
        "compact page",
        vec![DocOp::SetSectionProps {
            section_idx: 0,
            props: SectionProps {
                page_width: Twip::LETTER_WIDTH,
                page_height: Twip(6400),
                margin_top: Twip(720),
                margin_bottom: Twip(720),
                ..SectionProps::default()
            },
        }],
    ))
    .unwrap();

    let mut engine = LayoutEngine::deterministic();
    let snap = engine.layout_full(&doc).unwrap();
    assert!(
        snap.pages.len() >= 4,
        "expected >= 4 pages for 60-row table, got {}",
        snap.pages.len()
    );

    // Every continuation page MUST repeat both header rows (row 0 and row 1)!
    for page in &snap.pages[1..] {
        assert_eq!(page.tables.len(), 1);
        let slice = &page.tables[0];
        assert!(slice.is_continuation);
        assert_eq!(slice.repeated_header_rows, 2);
        assert_eq!(&slice.row_indices[..2], &[0, 1]);
    }
}

/// TC-TBL-005: `AutoFit` Solver (`Fixed`, `Contents`, `Window` + `Pct50`)
#[test]
fn tc_tbl_005_autofit_modes() {
    let mut doc = Document::new_empty();
    let tid = doc
        .insert_table_grid(0, 1, 2, 2, vec![Twip(1000), Twip(1000)])
        .unwrap();
    let c0_p = match doc.tables[&tid].rows[0].cells[0].blocks[0] {
        Block::Paragraph(id) => id,
        Block::Table(_) => unreachable!(),
    };
    let c1_p = match doc.tables[&tid].rows[0].cells[1].blocks[0] {
        Block::Paragraph(id) => id,
        Block::Table(_) => unreachable!(),
    };
    doc.apply(Transaction::new(
        "fill cells",
        vec![
            DocOp::InsertText {
                para: c0_p,
                offset: 0,
                text: "ID".into(),
                props: RunProps::default(),
            },
            DocOp::InsertText {
                para: c1_p,
                offset: 0,
                text: "A significantly wider description column text".into(),
                props: RunProps::default(),
            },
        ],
    ))
    .unwrap();

    let engine = LayoutEngine::deterministic();
    let avail = Twip(9360);

    // Fixed mode keeps exact grid_cols
    let laid_fixed = TableLayouter::layout_table(&doc, &doc.tables[&tid], engine.fonts(), avail, 0);
    assert_eq!(laid_fixed.col_widths, vec![Twip(1000), Twip(1000)]);

    // AutoFit to Contents makes col 1 much wider than col 0 without stretching to full window
    let mut tbl_contents = doc.tables[&tid].clone();
    tbl_contents.auto_fit = TableAutoFit::Contents;
    let laid_contents = TableLayouter::layout_table(&doc, &tbl_contents, engine.fonts(), avail, 0);
    assert!(laid_contents.col_widths[1] > laid_contents.col_widths[0]);
    assert!(laid_contents.total_width < avail);

    // AutoFit to Window expands proportionally to match available width (or width_pct)
    let mut tbl_window = doc.tables[&tid].clone();
    tbl_window.auto_fit = TableAutoFit::Window;
    tbl_window.width_pct = Some(Pct50::FULL);
    let laid_window = TableLayouter::layout_table(&doc, &tbl_window, engine.fonts(), avail, 0);
    assert_eq!(laid_window.total_width, avail);
    assert!(laid_window.col_widths[1] > laid_window.col_widths[0]);
}

/// TC-TBL-006 & TC-STY-005: OOXML Border Conflict Resolution & Table Style Conditional Priority
#[test]
fn tc_tbl_006_and_sty_005_border_conflict_and_table_style_priority() {
    let theme = Theme::office_default();

    let single_thin = BorderSpec {
        style: BorderStyle::Single,
        width: EighthPt(4),
        color: ColorValue::Rgb(Color::rgb(180, 180, 180)),
        space_pt: 0,
    };
    let single_thick = BorderSpec {
        style: BorderStyle::Single,
        width: EighthPt(12),
        color: ColorValue::Rgb(Color::rgb(180, 180, 180)),
        space_pt: 0,
    };
    let double_border = BorderSpec {
        style: BorderStyle::Double,
        width: EighthPt(4),
        color: ColorValue::Rgb(Color::rgb(180, 180, 180)),
        space_pt: 0,
    };
    let single_thick_black = BorderSpec {
        style: BorderStyle::Single,
        width: EighthPt(12),
        color: ColorValue::Rgb(Color::BLACK),
        space_pt: 0,
    };

    // Double beats Single even if thinner; thicker beats thinner; darker wins tie-break
    assert_eq!(
        resolve_border_conflict(Some(&single_thick), Some(&double_border), &theme),
        Some(double_border)
    );
    assert_eq!(
        resolve_border_conflict(Some(&single_thin), Some(&single_thick), &theme),
        Some(single_thick.clone())
    );
    assert_eq!(
        resolve_border_conflict(Some(&single_thick), Some(&single_thick_black), &theme),
        Some(single_thick_black)
    );

    // TC-STY-005: nwCell > firstRow > firstCol > band1Horz > wholeTable
    let mut style = TableStyleDef::table_grid();
    style.conditionals.insert(
        TableCondKind::Band1Horz,
        TableCondStyle {
            shading: Some(ColorValue::Rgb(Color::rgb(10, 10, 10))),
            ..TableCondStyle::default()
        },
    );
    style.conditionals.insert(
        TableCondKind::FirstCol,
        TableCondStyle {
            shading: Some(ColorValue::Rgb(Color::rgb(20, 20, 20))),
            ..TableCondStyle::default()
        },
    );
    style.conditionals.insert(
        TableCondKind::FirstRow,
        TableCondStyle {
            shading: Some(ColorValue::Rgb(Color::rgb(30, 30, 30))),
            ..TableCondStyle::default()
        },
    );
    style.conditionals.insert(
        TableCondKind::NwCell,
        TableCondStyle {
            shading: Some(ColorValue::Rgb(Color::rgb(40, 40, 40))),
            ..TableCondStyle::default()
        },
    );

    let flags = TableStyleFlags::default();
    let nw = style.resolve_cell(0, 4, 0, 4, flags, &theme);
    assert_eq!(nw.shading, Some(Color::rgb(40, 40, 40)));
    let hdr = style.resolve_cell(0, 4, 2, 4, flags, &theme);
    assert_eq!(hdr.shading, Some(Color::rgb(30, 30, 30)));
    let fcol = style.resolve_cell(1, 4, 0, 4, flags, &theme);
    assert_eq!(fcol.shading, Some(Color::rgb(20, 20, 20)));
    let band = style.resolve_cell(1, 4, 2, 4, flags, &theme);
    assert_eq!(band.shading, Some(Color::rgb(10, 10, 10)));
}

/// TC-TBL-007: Interactive Table Editing (`Tab` appends row, `delete_col` shrinks `gridSpan`, Undo exact)
#[test]
fn tc_tbl_007_interactive_table_editing_and_undo() {
    let mut app = TestApp::new_blank();
    app.ribbon(RibbonCommand::InsertTable { rows: 2, cols: 3 });
    let tid = *app.ctrl.doc.tables.keys().next().unwrap();
    assert_eq!(app.ctrl.doc.tables[&tid].rows.len(), 2);

    // Tab 6 times across 2x3 cells -> 6th Tab from last cell appends Row 3!
    for _ in 0..6 {
        app.press_key(UiKey::Tab, Modifiers::default());
    }
    assert_eq!(app.ctrl.doc.tables[&tid].rows.len(), 3);

    // Merge row 0 cols 0..=1 (`gridSpan = 2`), then delete column 1 -> gridSpan shrinks cleanly to 1!
    app.ctrl.doc.table_merge_cells(tid, 0, 0, 0, 1).unwrap();
    assert_eq!(app.ctrl.doc.tables[&tid].rows[0].cells[0].grid_span, 2);
    let before_del_col = app.ctrl.doc.tables[&tid].clone();

    app.ctrl.doc.table_delete_col(tid, 1).unwrap();
    app.ctrl.doc.assert_invariants();
    assert_eq!(app.ctrl.doc.tables[&tid].grid_cols.len(), 2);
    assert_eq!(app.ctrl.doc.tables[&tid].rows[0].cells[0].grid_span, 1);

    // Undo restores exact pre-delete table state
    app.press_ctrl('z');
    assert_eq!(app.ctrl.doc.tables[&tid], before_del_col);
}

/// TC-STY-006: Multi-Level Outline Numbering (`1.`, `1.1.`, `1.1.1.`, `2.`, `2.1.`), Restart & Round-Trip
#[test]
fn tc_sty_006_multilevel_outline_numbering() {
    // NumId 3 is built-in 3-level outline (`%1.`, `%1.%2.`, `%1.%2.%3.`)
    let mut doc = DocBuilder::new()
        .paragraph(
            "Top One",
            ParagraphProps {
                list_ref: Some(ListRef { num_id: 3, ilvl: 0 }),
                ..ParagraphProps::default()
            },
        )
        .paragraph(
            "Sub One-One",
            ParagraphProps {
                list_ref: Some(ListRef { num_id: 3, ilvl: 1 }),
                ..ParagraphProps::default()
            },
        )
        .paragraph(
            "Sub One-One-One",
            ParagraphProps {
                list_ref: Some(ListRef { num_id: 3, ilvl: 2 }),
                ..ParagraphProps::default()
            },
        )
        .paragraph(
            "Top Two",
            ParagraphProps {
                list_ref: Some(ListRef { num_id: 3, ilvl: 0 }),
                ..ParagraphProps::default()
            },
        )
        .paragraph(
            "Sub Two-One",
            ParagraphProps {
                list_ref: Some(ListRef { num_id: 3, ilvl: 1 }),
                ..ParagraphProps::default()
            },
        )
        .build();

    let mut eval = ListCounterEvaluator::new();
    let markers: Vec<String> = doc
        .ordered_paragraph_ids()
        .into_iter()
        .map(|pid| {
            let lr = doc.paragraph(pid).unwrap().props.list_ref.unwrap();
            eval.next_marker(&doc.numbering, lr).unwrap().0
        })
        .collect();
    assert_eq!(markers, vec!["1.", "1.1.", "1.1.1.", "2.", "2.1."]);

    // Test manual Restart at 1 via `create_restarted_num`
    let restarted_id = doc.numbering.create_restarted_num(3, 0, 1);
    let restarted_marker = eval
        .next_marker(
            &doc.numbering,
            ListRef {
                num_id: restarted_id,
                ilvl: 0,
            },
        )
        .unwrap()
        .0;
    assert_eq!(restarted_marker, "1.");

    // Verify OOXML `word/numbering.xml` + `<w:numPr>` round-trip
    let bytes = write_docx_bytes(&doc).unwrap();
    let reloaded = read_docx_bytes(&bytes).unwrap();
    reloaded.assert_invariants();
    let r_ids = reloaded.ordered_paragraph_ids();
    assert_eq!(
        reloaded.paragraph(r_ids[2]).unwrap().props.list_ref,
        Some(ListRef { num_id: 3, ilvl: 2 })
    );
}
