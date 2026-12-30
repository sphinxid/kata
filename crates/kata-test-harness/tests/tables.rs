//! Tables: blocks of cells, drawing and erasing lines, borders, styles, turned text, and that all
//! of it is still there after saving.

use kata_layout::{DrawCommand, LayoutEngine};
use kata_model::{
    Block, CellBlock, CellDirection, ColorValue, DocPos, Document, Paragraph, ParagraphProps,
    Selection, Table, TableAlign, TableAutoFit, ToggleProp, VMerge,
};
use kata_ooxml::{read_docx_bytes, write_docx_bytes};
use kata_primitives::{Color, NodeId, Twip};
use kata_ui::widgets::{WidgetAction, build_word_ui_frame};
use kata_ui::{
    AppController, CellLines, DeleteCells, FormAction, FormKind, Modifiers, RibbonCommand,
    TableTool, UiEvent, UiKey, WordCommand as C,
};

/// A document with a paragraph, a table whose cells say where they are, and another paragraph.
fn with_table(rows: usize, cols: usize) -> (AppController, NodeId) {
    let mut doc = Document::new_empty();
    let first = doc.first_paragraph_id();
    let p = Paragraph::with_text(first, "Above", ParagraphProps::default());
    doc.paragraphs.insert(first, p);
    let id = doc.insert_table_grid(0, 1, rows, cols, Vec::new()).unwrap();
    for r in 0..rows {
        for c in 0..cols {
            let Block::Paragraph(p) = doc.tables[&id].rows[r].cells[c].blocks[0] else {
                unreachable!()
            };
            let text = format!("{}{}", char::from(b'A' + c as u8), r + 1);
            let text = Paragraph::with_text(p, text, ParagraphProps::default());
            doc.paragraphs.insert(p, text);
        }
    }
    let below = doc.alloc_node_id();
    let p = Paragraph::with_text(below, "Below", ParagraphProps::default());
    doc.paragraphs.insert(below, p);
    doc.sections[0].blocks.push(Block::Paragraph(below));
    let mut ctrl = AppController::new(doc, LayoutEngine::deterministic());
    ctrl.use_system_clipboard = false;
    ctrl.viewport_width = 1280;
    ctrl.viewport_height = 900;
    ctrl.relayout();
    select(&mut ctrl, id, (0, 0), (0, 0));
    (ctrl, id)
}

fn text_in(ctrl: &AppController, id: NodeId, row: usize, cell: usize) -> NodeId {
    let blocks = &ctrl.doc.tables[&id].rows[row].cells[cell].blocks;
    let mut found = blocks.iter().filter_map(|b| match b {
        Block::Paragraph(p) => Some(*p),
        Block::Table(_) => None,
    });
    found.next().unwrap()
}

fn select(ctrl: &mut AppController, id: NodeId, from: (usize, usize), to: (usize, usize)) {
    let (a, b) = (
        text_in(ctrl, id, from.0, from.1),
        text_in(ctrl, id, to.0, to.1),
    );
    ctrl.doc.selection = Selection {
        anchor: DocPos::body(a, 0),
        head: DocPos::body(b, 0),
    };
}

fn run(ctrl: &mut AppController, command: C) {
    ctrl.dispatch_widget_action(WidgetAction::Word(command), 0.0, 0.0);
    ctrl.doc.assert_invariants();
}

fn open(ctrl: &mut AppController, kind: FormKind) {
    ctrl.dispatch_widget_action(WidgetAction::OpenForm(kind), 0.0, 0.0);
    assert_eq!(ctrl.form.as_ref().map(|f| f.kind), Some(kind));
    build_word_ui_frame(ctrl);
}

fn ok(ctrl: &mut AppController) {
    ctrl.dispatch_widget_action(WidgetAction::Form(Box::new(FormAction::Ok)), 0.0, 0.0);
    let error = ctrl.form.as_ref().and_then(|f| f.error.clone());
    assert!(ctrl.form.is_none(), "{error:?}");
    ctrl.doc.assert_invariants();
}

/// The text of the table, row by row. Cells that only go on from above are left out.
fn texts(ctrl: &AppController, id: NodeId) -> Vec<Vec<String>> {
    let text = |b: &Block| match b {
        Block::Paragraph(p) => ctrl.doc.paragraph(*p).unwrap().plain_text(),
        Block::Table(_) => "[table]".to_string(),
    };
    let rows = ctrl.doc.tables[&id].rows.iter();
    rows.map(|r| {
        let cells = r.cells.iter().filter(|c| c.v_merge != VMerge::Continue);
        cells
            .map(|c| c.blocks.iter().map(text).collect::<Vec<_>>().join("/"))
            .collect()
    })
    .collect()
}

fn reopened(ctrl: &AppController) -> Document {
    let doc = read_docx_bytes(&write_docx_bytes(&ctrl.doc).unwrap()).unwrap();
    doc.assert_invariants();
    doc
}

fn only_table(doc: &Document) -> &Table {
    assert_eq!(doc.tables.len(), 1);
    doc.tables.values().next().unwrap()
}

/// A point of the first page in the window.
fn on_page(ctrl: &AppController, x: Twip, y: Twip) -> (f32, f32) {
    let [left, top, ..] = ctrl.page_rects()[0].1;
    let dpi = ctrl.effective_dpi();
    (left + x.to_px_f32(dpi), top + y.to_px_f32(dpi))
}

fn drag(ctrl: &mut AppController, from: (Twip, Twip), to: (Twip, Twip)) {
    let (x, y) = on_page(ctrl, from.0, from.1);
    let (x1, y1) = on_page(ctrl, to.0, to.1);
    let mods = Modifiers::default();
    ctrl.handle_event(UiEvent::PointerDown {
        x,
        y,
        clicks: 1,
        mods,
    });
    for n in 1..=4 {
        let part = n as f32 / 4.0;
        ctrl.handle_event(UiEvent::PointerMove {
            x: x + (x1 - x) * part,
            y: y + (y1 - y) * part,
        });
    }
    ctrl.handle_event(UiEvent::PointerUp { x: x1, y: y1 });
    ctrl.doc.assert_invariants();
}

fn key(ctrl: &mut AppController, key: UiKey) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods: Modifiers::default(),
        timestamp_ms: 0,
    });
}

#[test]
fn cells_are_selected_as_a_rectangle() {
    let (mut ctrl, id) = with_table(3, 3);
    select(&mut ctrl, id, (0, 1), (1, 2));
    let block = CellBlock {
        rows: 0..2,
        cols: 1..3,
    };
    assert_eq!(ctrl.cell_block(), Some((id, block)));
    ctrl.dispatch_widget_action(WidgetAction::Ribbon(RibbonCommand::ToggleBold), 0.0, 0.0);
    let bold = |r, c| {
        let p = ctrl.doc.paragraph(text_in(&ctrl, id, r, c)).unwrap();
        p.runs[0].props.bold == ToggleProp::ToggleOn
    };
    assert!(bold(0, 1) && bold(0, 2) && bold(1, 1) && bold(1, 2));
    assert!(!bold(1, 0), "text order would take this cell along");
    // The other direction is the same block.
    select(&mut ctrl, id, (1, 1), (0, 2));
    assert_eq!(ctrl.cell_block().unwrap().1.rows, 0..2);

    run(&mut ctrl, C::SelectColumn);
    assert_eq!(ctrl.cell_block().unwrap().1.rows, 0..3);
    assert_eq!(ctrl.cell_block().unwrap().1.cols, 1..3);
    // Delete empties the cells and leaves them there.
    key(&mut ctrl, UiKey::Delete);
    assert_eq!(texts(&ctrl, id)[1], ["A2", "", ""]);
}

#[test]
fn dragging_over_cells_and_pointing_beside_the_table_selects() {
    let (mut ctrl, id) = with_table(3, 3);
    let slice = ctrl.layout.pages[0].tables[0].clone();
    let cell = |n: usize| slice.cells[n].rect;
    let middle = |n| {
        let r = cell(n);
        (r.x + Twip(r.width.0 / 2), r.y + Twip(r.height.0 / 2))
    };
    drag(&mut ctrl, middle(1), middle(5));
    let (_, block) = ctrl.cell_block().unwrap();
    assert_eq!((block.rows, block.cols), (0..2, 1..3));

    let click = |ctrl: &mut AppController, wanted: WidgetAction| {
        ctrl.show_mini_toolbar = false;
        let frame = build_word_ui_frame(ctrl);
        let hit = frame.hits.iter().find(|h| h.action == wanted);
        let r = hit.unwrap().rect;
        let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        ctrl.handle_event(UiEvent::PointerDown {
            x,
            y,
            clicks: 1,
            mods: Modifiers::default(),
        });
        ctrl.handle_event(UiEvent::PointerUp { x, y });
    };
    click(
        &mut ctrl,
        WidgetAction::TableSelectColumn {
            table_id: id,
            col: 2,
        },
    );
    let (_, block) = ctrl.cell_block().unwrap();
    assert_eq!((block.rows, block.cols), (0..3, 2..3));
    click(
        &mut ctrl,
        WidgetAction::TableSelectRow {
            table_id: id,
            row: 1,
        },
    );
    let (_, block) = ctrl.cell_block().unwrap();
    assert_eq!((block.rows, block.cols), (1..2, 0..3));
}

#[test]
fn a_block_becomes_one_cell_and_is_divided_again() {
    let (mut ctrl, id) = with_table(3, 3);
    select(&mut ctrl, id, (0, 0), (1, 1));
    run(&mut ctrl, C::MergeCells);
    assert_eq!(
        texts(&ctrl, id),
        [
            vec!["A1/B1/A2/B2", "C1"],
            vec!["C2"],
            vec!["A3", "B3", "C3"]
        ]
    );
    let doc = reopened(&ctrl);
    let t = only_table(&doc);
    assert_eq!(t.rows_of(0, 0), 0..2);
    assert_eq!(t.columns_of(0, 0), 0..2);

    select(&mut ctrl, id, (0, 0), (0, 0));
    open(&mut ctrl, FormKind::SplitCells);
    let form = ctrl.form.as_mut().unwrap();
    form.set_text("columns", "3");
    form.set_text("rows", "2");
    ok(&mut ctrl);
    let t = &ctrl.doc.tables[&id];
    assert_eq!(t.rows.len(), 3);
    assert_eq!(t.rows[0].cells.len(), 4);
    assert_eq!(t.rows[1].cells.len(), 4);
    // The parts are equally wide and together as wide as before.
    let wide = |c: usize| {
        let cols = t.columns_of(0, c);
        t.grid_cols[cols].iter().map(|w| w.0).sum::<i32>()
    };
    assert!((wide(0) - wide(1)).abs() < 80 && (wide(1) - wide(2)).abs() < 80);

    // Asked for one part, the dialog says that this is nothing.
    open(&mut ctrl, FormKind::SplitCells);
    ctrl.form.as_mut().unwrap().set_text("columns", "1");
    ctrl.dispatch_widget_action(WidgetAction::Form(Box::new(FormAction::Ok)), 0.0, 0.0);
    assert!(ctrl.form.as_ref().unwrap().error.is_some());
}

#[test]
fn cells_rows_and_columns_go_away() {
    let (mut ctrl, id) = with_table(3, 3);
    select(&mut ctrl, id, (0, 0), (0, 0));
    run(&mut ctrl, C::DeleteCells(DeleteCells::ShiftLeft));
    assert_eq!(texts(&ctrl, id)[0], ["B1", "C1"]);
    run(&mut ctrl, C::Undo(1));

    select(&mut ctrl, id, (0, 1), (0, 1));
    run(&mut ctrl, C::DeleteCells(DeleteCells::ShiftUp));
    assert_eq!(texts(&ctrl, id)[0][1], "B2");
    assert_eq!(texts(&ctrl, id)[2][1], "");

    let (mut ctrl, id) = with_table(3, 3);
    select(&mut ctrl, id, (0, 0), (1, 0));
    run(&mut ctrl, C::InsertRows { below: true });
    assert_eq!(ctrl.doc.tables[&id].rows.len(), 5);
    select(&mut ctrl, id, (2, 0), (3, 0));
    run(&mut ctrl, C::DeleteCells(DeleteCells::Rows));
    assert_eq!(texts(&ctrl, id)[2], ["A3", "B3", "C3"]);
    select(&mut ctrl, id, (0, 1), (0, 2));
    run(&mut ctrl, C::DeleteCells(DeleteCells::Columns));
    assert_eq!(texts(&ctrl, id), [["A1"], ["A2"], ["A3"]]);

    // Backspace asks when some cells are selected, and takes whole ones out.
    let (mut ctrl, id) = with_table(3, 3);
    select(&mut ctrl, id, (0, 0), (1, 1));
    key(&mut ctrl, UiKey::Backspace);
    assert_eq!(
        ctrl.form.as_ref().map(|f| f.kind),
        Some(FormKind::DeleteCells)
    );
    ctrl.dispatch_widget_action(WidgetAction::Form(Box::new(FormAction::Cancel)), 0.0, 0.0);
    select(&mut ctrl, id, (1, 0), (1, 2));
    key(&mut ctrl, UiKey::Backspace);
    assert_eq!(texts(&ctrl, id).len(), 2);
    run(&mut ctrl, C::SelectTable);
    key(&mut ctrl, UiKey::Backspace);
    assert!(ctrl.doc.tables.is_empty());
    ctrl.doc.assert_invariants();
    run(&mut ctrl, C::Undo(1));
    assert_eq!(ctrl.doc.tables.len(), 1);
}

#[test]
fn cells_are_copied_with_their_places() {
    let (mut ctrl, id) = with_table(3, 3);
    select(&mut ctrl, id, (0, 0), (1, 1));
    ctrl.dispatch_widget_action(WidgetAction::Ribbon(RibbonCommand::Copy), 0.0, 0.0);
    let paste = WidgetAction::Ribbon(RibbonCommand::Paste(kata_io::PasteMode::KeepSource));
    // Over other cells, with rows and columns added where there are too few
    select(&mut ctrl, id, (2, 2), (2, 2));
    ctrl.dispatch_widget_action(paste.clone(), 0.0, 0.0);
    ctrl.doc.assert_invariants();
    let now = texts(&ctrl, id);
    assert_eq!(now[2], ["A3", "B3", "A1", "B1"]);
    assert_eq!(now[3], ["", "", "A2", "B2"]);
    run(&mut ctrl, C::Undo(1));
    assert_eq!(texts(&ctrl, id).len(), 3);
    // Outside a table they are one of their own.
    let above = ctrl.doc.first_paragraph_id();
    ctrl.doc.selection = Selection::caret(DocPos::body(above, 5));
    ctrl.dispatch_widget_action(paste, 0.0, 0.0);
    ctrl.doc.assert_invariants();
    assert_eq!(ctrl.doc.tables.len(), 2);
    let new = *ctrl.doc.tables.keys().find(|t| **t != id).unwrap();
    assert_eq!(texts(&ctrl, new), [["A1", "B1"], ["A2", "B2"]]);
}

#[test]
fn a_table_goes_into_a_cell_and_away_with_it() {
    let (mut ctrl, id) = with_table(2, 2);
    select(&mut ctrl, id, (1, 1), (1, 1));
    let insert = WidgetAction::InsertTable { rows: 2, cols: 2 };
    ctrl.dispatch_widget_action(insert, 0.0, 0.0);
    ctrl.doc.assert_invariants();
    assert_eq!(texts(&ctrl, id)[1][1], "B2/[table]/");
    let doc = reopened(&ctrl);
    assert_eq!(doc.tables.len(), 2);
    // Cells of the inner table are a block of their own.
    let inner = *ctrl.doc.tables.keys().find(|t| **t != id).unwrap();
    select(&mut ctrl, inner, (0, 0), (1, 0));
    assert_eq!(ctrl.cell_block().unwrap().0, inner);
    select(&mut ctrl, id, (1, 1), (1, 1));
    run(&mut ctrl, C::DeleteCells(DeleteCells::Rows));
    assert_eq!(ctrl.doc.tables.len(), 1);
    run(&mut ctrl, C::Undo(1));
    assert_eq!(ctrl.doc.tables.len(), 2);
}

#[test]
fn lines_are_set_cell_by_cell() {
    let (mut ctrl, id) = with_table(3, 3);
    select(&mut ctrl, id, (0, 0), (2, 2));
    run(&mut ctrl, C::CellLines(CellLines::None));
    let bare = |ctrl: &AppController| ctrl.layout.pages[0].tables[0].bare.len();
    assert!(bare(&ctrl) >= 12, "all lines are gone: {}", bare(&ctrl));
    let strokes = |ctrl: &AppController| {
        let commands = &ctrl.layout.pages[0].display_list.commands;
        let line = |c: &&DrawCommand| matches!(c, DrawCommand::StrokeLine { .. });
        commands.iter().filter(line).count()
    };
    assert_eq!(strokes(&ctrl), 0);

    select(&mut ctrl, id, (1, 1), (1, 1));
    open(&mut ctrl, FormKind::TableBorders);
    let form = ctrl.form.as_mut().unwrap();
    assert!(!form.is_on("top"));
    form.set_check("top", true);
    form.set_check("falling", true);
    form.choose("style", 1);
    form.set_color("line_color", Some(ColorValue::Rgb(Color::rgb(200, 0, 0))));
    form.set_color("fill", Some(ColorValue::Rgb(Color::rgb(250, 250, 200))));
    ok(&mut ctrl);
    for doc in [ctrl.doc.clone(), reopened(&ctrl)] {
        let t = only_table(&doc);
        let cell = &t.rows[1].cells[1];
        let top = cell.borders.top.as_ref().unwrap();
        assert_eq!(top.style, kata_model::BorderStyle::Double);
        assert!(cell.diagonals[0].is_some() && cell.diagonals[1].is_none());
        assert!(cell.shading.is_some());
        // The cell above shares the line.
        assert_eq!(t.rows[0].cells[1].borders.bottom.as_ref(), Some(top));
        let left = t.rows[1].cells[1].borders.left.as_ref();
        assert!(left.is_some_and(|l| l.style == kata_model::BorderStyle::None));
    }
    // The dialog shows what is there.
    open(&mut ctrl, FormKind::TableBorders);
    let form = ctrl.form.as_ref().unwrap();
    assert!(form.is_on("top") && form.is_on("falling") && !form.is_on("left"));
}

#[test]
fn the_painter_and_the_eraser_work_on_lines() {
    let (mut ctrl, id) = with_table(2, 2);
    let slice = ctrl.layout.pages[0].tables[0].clone();
    let (first, second) = (slice.cells[0].rect, slice.cells[1].rect);
    ctrl.table_pen.width = kata_primitives::EighthPt(24);
    run(&mut ctrl, C::TableTool(TableTool::Paint));
    let middle = first.y + Twip(first.height.0 / 2);
    drag(&mut ctrl, (second.x, middle), (second.x, middle));
    let t = &ctrl.doc.tables[&id];
    let right = t.rows[0].cells[0].borders.right.as_ref().unwrap();
    assert_eq!(right.width.0, 24);
    assert_eq!(t.rows[0].cells[1].borders.left.as_ref(), Some(right));
    assert_eq!(t.rows[1].cells[0].borders.right, None);

    run(&mut ctrl, C::TableTool(TableTool::Erase));
    drag(&mut ctrl, (second.x, middle), (second.x, middle));
    assert_eq!(texts(&ctrl, id)[0], ["A1/B1"]);
    // Along the line between the rows: the cells above and below join.
    let slice = ctrl.layout.pages[0].tables[0].clone();
    let between = slice.y + slice.row_heights[0];
    let quarter = Twip(slice.width.0 / 4);
    drag(
        &mut ctrl,
        (slice.x + quarter, between),
        (slice.x + quarter + Twip(200), between),
    );
    key(&mut ctrl, UiKey::Escape);
    assert_eq!(ctrl.table_tool, None);
}

#[test]
fn tables_and_their_lines_are_drawn_with_the_mouse() {
    let (mut ctrl, _) = with_table(1, 1);
    run(&mut ctrl, C::DeleteTable);
    let body = ctrl.layout.pages[0].body_rect;
    let at = |x: i32, y: i32| (body.x + Twip(x), body.y + Twip(y));
    run(&mut ctrl, C::TableTool(TableTool::Draw));
    drag(&mut ctrl, at(700, 2000), at(6700, 5000));
    let id = *ctrl.doc.tables.keys().next().expect("a table");
    let slice = ctrl.layout.pages[0].tables[0].clone();
    assert!((slice.width.0 - 6000).abs() < 40, "{:?}", slice.width);
    assert!((slice.height.0 - 3000).abs() < 40, "{:?}", slice.height);
    assert!((slice.x.0 - body.x.0 - 700).abs() < 120);

    let (left, top) = (slice.x, slice.y);
    // Across at a third of the height
    drag(
        &mut ctrl,
        (left + Twip(200), top + Twip(1000)),
        (left + Twip(5800), top + Twip(1030)),
    );
    let t = &ctrl.doc.tables[&id];
    assert_eq!(t.rows.len(), 2);
    assert!((t.rows[0].height.unwrap().0 - 1000).abs() < 60);
    // Down through the lower row only
    drag(
        &mut ctrl,
        (left + Twip(2000), top + Twip(1200)),
        (left + Twip(2000), top + Twip(2900)),
    );
    let t = &ctrl.doc.tables[&id];
    assert_eq!((t.rows[0].cells.len(), t.rows[1].cells.len()), (1, 2));
    assert!((t.grid_cols[0].0 - 2000).abs() < 60, "{:?}", t.grid_cols);
    // From corner to corner of the upper cell
    drag(
        &mut ctrl,
        (left + Twip(100), top + Twip(900)),
        (left + Twip(3000), top + Twip(100)),
    );
    let t = &ctrl.doc.tables[&id];
    assert!(t.rows[0].cells[0].diagonals[1].is_some());
    assert!(t.rows[0].cells[0].diagonals[0].is_none());
    let doc = reopened(&ctrl);
    assert_eq!(only_table(&doc).rows, {
        let mut rows = ctrl.doc.tables[&id].rows.clone();
        for (own, new) in rows.iter_mut().zip(&only_table(&doc).rows) {
            for (own, new) in own.cells.iter_mut().zip(&new.cells) {
                own.blocks.clone_from(&new.blocks);
            }
        }
        rows
    });
}

#[test]
fn properties_change_the_table_and_survive_saving() {
    let (mut ctrl, id) = with_table(3, 3);
    let steps = ctrl.doc.undo_stack.undo.len();
    open(&mut ctrl, FormKind::TableProperties);
    ok(&mut ctrl);
    assert_eq!(ctrl.doc.undo_stack.undo.len(), steps, "nothing was changed");
    select(&mut ctrl, id, (1, 1), (1, 1));
    open(&mut ctrl, FormKind::TableProperties);
    let form = ctrl.form.as_mut().unwrap();
    form.set_text("wide", "4\"");
    form.choose("align", 1);
    form.set_text("m_left", "0.2\"");
    form.set_check("tall", true);
    form.set_text("height", "0.6\"");
    form.choose("rule", 1);
    form.set_check("break", false);
    form.set_text("title", "Places");
    form.set_text("description", "Where the cells are");
    form.choose("cell_align", 2);
    form.choose("turned", 2);
    ok(&mut ctrl);
    for doc in [ctrl.doc.clone(), reopened(&ctrl)] {
        let t = only_table(&doc);
        let total: i32 = t.grid_cols.iter().map(|w| w.0).sum();
        assert!((total - 5760).abs() < 6, "{total}");
        assert_eq!(t.align, TableAlign::Center);
        assert_eq!(t.cell_margins.left, Some(Twip(288)));
        let row = &t.rows[1];
        assert_eq!((row.height, row.exact), (Some(Twip(864)), true));
        assert!(row.cant_split && !t.rows[0].cant_split);
        assert_eq!(
            (t.title.as_str(), t.description.as_str()),
            ("Places", "Where the cells are")
        );
        assert_eq!(row.cells[1].direction, CellDirection::Up);
        assert_eq!(row.cells[0].direction, CellDirection::Across);
    }
    let slice = &ctrl.layout.pages[0].tables[0];
    assert_eq!(slice.row_heights[1], Twip(864));
    let body = ctrl.layout.pages[0].body_rect;
    let (left, right) = (
        slice.x - body.x,
        body.x + body.width - slice.x - slice.width,
    );
    assert!(
        (left.0 - right.0).abs() < 4,
        "in the middle: {left:?} {right:?}"
    );
}

#[test]
fn turned_text_is_found_where_it_shows() {
    let (mut ctrl, id) = with_table(1, 2);
    select(&mut ctrl, id, (0, 1), (0, 1));
    run(&mut ctrl, C::CellText(CellDirection::Down));
    let page = &ctrl.layout.pages[0];
    let placed = &page.turned[0];
    let cell = page.tables[0].cells[1].rect;
    let bounds = placed.transform.bounding_rect(placed.frame);
    let (left, top) = (bounds.x.0, bounds.y.0);
    let (right, bottom) = (left + bounds.width.0, top + bounds.height.0);
    assert!(left >= cell.x.0 - 2 && right <= cell.x.0 + cell.width.0 + 2);
    assert!(top >= cell.y.0 - 2 && bottom <= cell.y.0 + cell.height.0 + 2);
    // Pointing at the text puts the cursor there, and typing works.
    let at = kata_primitives::PointTwip {
        x: Twip(i32::midpoint(left, right)),
        y: Twip(i32::midpoint(top, bottom)),
    };
    let hit = ctrl.layout.hit_test(0, at).unwrap();
    assert_eq!(hit.paragraph, text_in(&ctrl, id, 0, 1));
}

#[test]
fn a_table_from_right_to_left_begins_at_the_right() {
    let (mut ctrl, id) = with_table(1, 3);
    run(
        &mut ctrl,
        C::TableDirection {
            right_to_left: true,
        },
    );
    let slice = &ctrl.layout.pages[0].tables[0];
    let first = slice.cells.iter().find(|c| c.cell == 0).unwrap().rect;
    let last = slice.cells.iter().find(|c| c.cell == 2).unwrap().rect;
    assert!(first.x > last.x);
    assert!(only_table(&reopened(&ctrl)).right_to_left);
    let t = &ctrl.doc.tables[&id];
    assert_eq!(t.rows[0].cells.len(), 3);
}

#[test]
fn columns_fit_to_the_text_or_the_page() {
    let (mut ctrl, id) = with_table(2, 3);
    run(&mut ctrl, C::AutoFit(TableAutoFit::Contents));
    let slice = ctrl.layout.pages[0].tables[0].clone();
    let body = ctrl.layout.pages[0].body_rect.width;
    assert!(slice.width.0 * 2 < body.0, "narrow: {:?}", slice.width);
    // Long text needs its room but does not squeeze words of others.
    let p = text_in(&ctrl, id, 0, 0);
    ctrl.doc.selection = Selection::caret(DocPos::body(p, 0));
    ctrl.handle_event(UiEvent::TextInput {
        text: "many words that go on for more than one line ".repeat(8),
        timestamp_ms: 0,
    });
    let slice = ctrl.layout.pages[0].tables[0].clone();
    assert!((slice.width.0 - body.0).abs() < 40);
    for cell in [1, 2] {
        let id = text_in(&ctrl, id, 0, cell);
        let lines = ctrl.layout.pages[0].editable_lines();
        let own = lines.filter(|l| l.line.para_id == id).count();
        assert_eq!(own, 1, "a short word stays whole");
    }
    run(&mut ctrl, C::AutoFit(TableAutoFit::Window));
    let t = only_table(&reopened(&ctrl)).clone();
    assert_eq!(t.auto_fit, TableAutoFit::Window);
}

#[test]
fn styles_are_made_changed_and_deleted() {
    let (mut ctrl, id) = with_table(4, 3);
    // Every design of the gallery can be used and is kept.
    for n in [0, 5, 10, 47, 99] {
        run(&mut ctrl, C::TableStyle(n));
        let name = ctrl.doc.tables[&id].style_id.clone().unwrap();
        let doc = reopened(&ctrl);
        assert_eq!(only_table(&doc).style_id.as_ref(), Some(&name));
        assert_eq!(
            doc.table_styles[&name], ctrl.doc.table_styles[&name],
            "{name}"
        );
    }

    open(&mut ctrl, FormKind::NewTableStyle);
    let set = |ctrl: &mut AppController, key: &'static str, at: usize| {
        let action = FormAction::Choose(key, at);
        ctrl.dispatch_widget_action(WidgetAction::Form(Box::new(action)), 0.0, 0.0);
    };
    set(&mut ctrl, "part", 1);
    ctrl.dispatch_widget_action(
        WidgetAction::Form(Box::new(FormAction::Toggle("italic"))),
        0.0,
        0.0,
    );
    set(&mut ctrl, "align", 2);
    ctrl.form.as_mut().unwrap().set_text("name", "My design");
    ok(&mut ctrl);
    let style = ctrl.doc.tables[&id].style_id.clone().unwrap();
    assert_eq!(style, "Mydesign");
    // The style decides how the text of the first row looks.
    let p = text_in(&ctrl, id, 0, 1);
    let look = ctrl.doc.cell_text(p).expect("text of the style");
    assert_eq!(look.rpr.italic, ToggleProp::ToggleOn);
    let doc = reopened(&ctrl);
    assert_eq!(doc.table_styles[&style], ctrl.doc.table_styles[&style]);
    assert_eq!(doc.table_styles[&style].name, "My design");

    run(&mut ctrl, C::DeleteTableStyle);
    assert!(!ctrl.doc.table_styles.contains_key(&style));
    assert_eq!(ctrl.doc.tables[&id].style_id.as_deref(), Some("TableGrid"));
    run(&mut ctrl, C::Undo(1));
    assert!(ctrl.doc.table_styles.contains_key(&style));
}

#[test]
fn quick_tables_and_the_insert_dialog_make_tables() {
    for n in 0..5 {
        let mut ctrl = AppController::new_blank_deterministic();
        run(&mut ctrl, C::QuickTable(n));
        let t = only_table(&ctrl.doc);
        assert!(t.rows.len() >= 5, "{n}");
        let last = ctrl.doc.sections[0].blocks.last();
        assert!(matches!(last, Some(Block::Paragraph(_))));
        run(&mut ctrl, C::Undo(1));
        assert!(ctrl.doc.tables.is_empty());
    }
    let mut ctrl = AppController::new_blank_deterministic();
    open(&mut ctrl, FormKind::InsertTable);
    let form = ctrl.form.as_mut().unwrap();
    form.set_text("columns", "4");
    form.set_text("rows", "3");
    ok(&mut ctrl);
    let t = only_table(&ctrl.doc);
    assert_eq!((t.rows.len(), t.grid_cols.len()), (3, 4));
}

#[test]
fn new_rows_and_columns_reach_through_merged_cells() {
    let (mut ctrl, id) = with_table(3, 3);
    select(&mut ctrl, id, (0, 0), (2, 0));
    run(&mut ctrl, C::MergeCells);
    select(&mut ctrl, id, (1, 1), (1, 1));
    run(&mut ctrl, C::InsertRows { below: true });
    let t = &ctrl.doc.tables[&id];
    assert_eq!(t.rows_of(0, 0), 0..4);
    // Deleting the row where a merged cell begins keeps its text.
    select(&mut ctrl, id, (0, 1), (0, 1));
    run(&mut ctrl, C::DeleteCells(DeleteCells::Rows));
    assert_eq!(texts(&ctrl, id)[0][0], "A1/A2/A3");
    assert_eq!(ctrl.doc.tables[&id].rows_of(0, 0), 0..3);
}
