//! Charts: putting them in, changing their numbers and parts, and keeping them in files.

use std::collections::BTreeMap;
use std::io::{Read, Write};

use kata_model::graphic::{Chart, ChartColors, ChartKind, ChartPlace, ChartType, LabelPlace};
use kata_model::{Document, Graphic, WrapMode};
use kata_ooxml::{read_docx_bytes, write_docx_bytes};
use kata_ui::chart_edit::ChartCommand;
use kata_ui::commands::{COMMANDS, WordCommand};
use kata_ui::gallery::Gallery;
use kata_ui::widgets::build_word_ui_frame;
use kata_ui::{
    ActivePopover, AppController, FormAction, FormKind, Modifiers, RibbonCommand, RibbonTab,
    UiEvent, UiKey, WidgetAction,
};

fn blank() -> AppController {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.use_system_clipboard = false;
    ctrl
}

fn act(ctrl: &mut AppController, action: WidgetAction) {
    ctrl.dispatch_widget_action(action, 0.0, 0.0);
}

fn form(ctrl: &mut AppController, action: FormAction) {
    act(ctrl, WidgetAction::Form(Box::new(action)));
}

fn word(ctrl: &mut AppController, command: WordCommand) {
    act(ctrl, WidgetAction::Word(command));
}

/// Goes through Insert > Chart and closes the table with the numbers.
fn insert(ctrl: &mut AppController, group: usize, n: usize) {
    word(ctrl, WordCommand::Form(FormKind::InsertChart));
    form(ctrl, FormAction::Choose("group", group));
    form(ctrl, FormAction::Choose("type", n));
    form(ctrl, FormAction::Ok);
    let open = ctrl.form.as_ref().map(|f| f.kind);
    assert_eq!(open, Some(FormKind::ChartData), "the numbers come next");
    form(ctrl, FormAction::Cancel);
    assert!(ctrl.form.is_none());
}

fn press(ctrl: &mut AppController, key: UiKey) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods: Modifiers::default(),
        timestamp_ms: 0,
    });
}

fn chart(ctrl: &AppController) -> Chart {
    ctrl.selected_chart().cloned().expect("a chart is selected")
}

fn charts(doc: &Document) -> Vec<Chart> {
    let inline = doc.paragraphs.values().flat_map(|p| &p.runs);
    let inline = inline.filter_map(|run| match &run.content {
        kata_model::InlineKind::InlineImage { format, .. } => format.graphic.as_deref(),
        _ => None,
    });
    let floats = doc.floats.values().filter_map(|f| f.graphic());
    inline
        .chain(floats)
        .filter_map(Graphic::chart)
        .cloned()
        .map(|chart| Chart {
            origin: None,
            ..chart
        })
        .collect()
}

fn unzip(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a package");
    let mut out = BTreeMap::new();
    for n in 0..zip.len() {
        let mut part = zip.by_index(n).expect("a part");
        let mut data = Vec::new();
        part.read_to_end(&mut data).expect("readable");
        let name = part.name().expect("a name").into_owned();
        out.insert(name, data);
    }
    out
}

fn zipped(parts: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for (name, data) in parts {
        zip.start_file(name, opts).expect("a part");
        zip.write_all(data).expect("written");
    }
    zip.finish().expect("a package").into_inner()
}

fn draws(ctrl: &AppController, wanted: &str) -> bool {
    ctrl.layout.pages.iter().any(|page| {
        page.display_list.commands.iter().any(|c| {
            matches!(c, kata_layout::DrawCommand::DrawGlyphRun { text, .. } if text.contains(wanted))
        })
    })
}

#[test]
fn a_chart_is_inserted_drawn_and_undone() {
    let mut ctrl = blank();
    insert(&mut ctrl, 0, 0);
    assert_eq!(chart(&ctrl).kind.kind, ChartKind::Column);
    for text in ["Chart Title", "Category", "Series 2"] {
        assert!(draws(&ctrl, text), "{text}");
    }
    let state = ctrl.ribbon_state();
    assert_eq!(state.active_tab, RibbonTab::ChartDesign);
    assert!(state.contextual_tabs.contains(&RibbonTab::PictureFormat));
    ctrl.doc.check_invariants().expect("a sound document");
    act(&mut ctrl, WidgetAction::Ribbon(RibbonCommand::Undo));
    assert_eq!(charts(&ctrl.doc).len(), 0);
    act(&mut ctrl, WidgetAction::Ribbon(RibbonCommand::Redo));
    assert_eq!(charts(&ctrl.doc).len(), 1);
}

#[test]
fn every_type_can_be_chosen_and_survives_a_file() {
    let mut ctrl = blank();
    let mut wanted = Vec::new();
    for (g, (_, types)) in ChartType::ALL.iter().enumerate() {
        for (n, (name, kind)) in types.iter().enumerate() {
            insert(&mut ctrl, g, n);
            assert_eq!(chart(&ctrl).kind, *kind, "{name}");
            wanted.push(chart(&ctrl));
            press(&mut ctrl, UiKey::Escape);
            ctrl.handle_event(UiEvent::KeyDown {
                key: UiKey::Enter,
                mods: Modifiers::default(),
                timestamp_ms: 0,
            });
        }
    }
    let bytes = write_docx_bytes(&ctrl.doc).expect("written");
    let again = read_docx_bytes(&bytes).expect("read");
    assert_eq!(charts(&again), wanted);
}

#[test]
fn numbers_are_changed_in_a_sheet() {
    let mut ctrl = blank();
    insert(&mut ctrl, 0, 0);
    word(&mut ctrl, WordCommand::Form(FormKind::ChartData));
    // The cell of the first number
    form(&mut ctrl, FormAction::Cell("data", 1, 1));
    ctrl.handle_event(UiEvent::TextInput {
        text: "17.5".into(),
        timestamp_ms: 0,
    });
    // A new series in the empty column at the right
    form(&mut ctrl, FormAction::Cell("data", 0, 4));
    ctrl.handle_event(UiEvent::TextInput {
        text: "Added".into(),
        timestamp_ms: 0,
    });
    form(&mut ctrl, FormAction::Cell("data", 2, 4));
    ctrl.handle_event(UiEvent::TextInput {
        text: "3%".into(),
        timestamp_ms: 0,
    });
    form(&mut ctrl, FormAction::Ok);
    let now = chart(&ctrl);
    assert_eq!(now.series[0].values[0], "17.5");
    assert_eq!(now.series.len(), 4);
    assert_eq!(now.series[3].name, "Added");
    assert_eq!(now.series[3].value(1), Some(0.03));
    assert!(draws(&ctrl, "Added"), "it is in the legend");
    assert!(draws(&ctrl, "20"), "the axis has grown");

    // Without numbers there is nothing to show.
    word(&mut ctrl, WordCommand::Form(FormKind::ChartData));
    if let Some(grid) = ctrl.form.as_mut().and_then(|f| f.grid_mut("data")) {
        for row in grid.rows.iter_mut().skip(1) {
            row.iter_mut().for_each(String::clear);
        }
    }
    form(&mut ctrl, FormAction::Ok);
    assert!(ctrl.form.as_ref().is_some_and(|f| f.error.is_some()));
    form(&mut ctrl, FormAction::Cancel);
    assert_eq!(chart(&ctrl), now);
    act(&mut ctrl, WidgetAction::Ribbon(RibbonCommand::Undo));
    assert_eq!(charts(&ctrl.doc)[0].series.len(), 3);
}

#[test]
fn cells_of_a_workbook_are_pasted_into_the_sheet() {
    let mut ctrl = blank();
    insert(&mut ctrl, 0, 0);
    word(&mut ctrl, WordCommand::Form(FormKind::ChartData));
    form(&mut ctrl, FormAction::Cell("data", 0, 0));
    ctrl.clipboard = Some(kata_io::ClipboardBundle::from_plain_text(
        "\tA\tB\tC\tD\tE\tF\nx\t1\t2\t3\t4\t5\t6\ny\t6\t5\t4\t3\t2\t1\n",
    ));
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Char('v'),
        mods: Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
        timestamp_ms: 0,
    });
    form(&mut ctrl, FormAction::Ok);
    let now = chart(&ctrl);
    let names: Vec<&str> = now.series.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["A", "B", "C", "D", "E", "F"]);
    assert_eq!(now.series[5].values[..2], ["6", "1"]);
}

#[test]
fn parts_are_shown_and_hidden() {
    let mut ctrl = blank();
    insert(&mut ctrl, 0, 0);
    let run = |ctrl: &mut AppController, command| word(ctrl, WordCommand::Chart(command));
    run(&mut ctrl, ChartCommand::Legend(Some(ChartPlace::Left)));
    run(&mut ctrl, ChartCommand::Labels(Some(LabelPlace::InsideEnd)));
    run(&mut ctrl, ChartCommand::AxisTitle { up: true });
    run(&mut ctrl, ChartCommand::Gridlines { up: true });
    run(&mut ctrl, ChartCommand::Colors(ChartColors::Shades(3)));
    run(&mut ctrl, ChartCommand::Style(5));
    let now = chart(&ctrl);
    assert_eq!(now.legend, Some(ChartPlace::Left));
    assert_eq!(now.up.title.as_deref(), Some("Axis Title"));
    assert_eq!(now.colors, ChartColors::Shades(3));
    assert!(now.light_text);
    assert!(draws(&ctrl, "4.3"), "a data label");
    run(&mut ctrl, ChartCommand::SwitchTable);
    assert_eq!(chart(&ctrl).series[0].name, "Category 1");
    run(&mut ctrl, ChartCommand::Layout(5));
    let now = chart(&ctrl);
    assert_eq!((now.title, now.legend, now.labels), (None, None, None));

    // Slices have no axes.
    insert_after(&mut ctrl, 2);
    let before = chart(&ctrl);
    run(&mut ctrl, ChartCommand::AxisTitle { up: false });
    assert_eq!(chart(&ctrl), before);
    assert!(ctrl.status_message.is_some());
}

fn insert_after(ctrl: &mut AppController, group: usize) {
    press(ctrl, UiKey::Escape);
    insert(ctrl, group, 0);
}

#[test]
fn the_dialog_changes_titles_axes_and_colors() {
    let mut ctrl = blank();
    insert(&mut ctrl, 0, 0);
    word(&mut ctrl, WordCommand::Form(FormKind::ChartOptions));
    if let Some(f) = &mut ctrl.form {
        f.set_text("title", "Sales & more");
        f.set_text("up_max", "ten");
    }
    form(&mut ctrl, FormAction::Ok);
    let error = ctrl.form.as_ref().and_then(|f| f.error.clone());
    assert!(error.is_some_and(|e| e.contains("ten")), "not a number");
    if let Some(f) = &mut ctrl.form {
        f.set_text("up_max", "10");
        f.set_text("up_format", "0.0");
    }
    form(&mut ctrl, FormAction::Choose("which", 1));
    form(&mut ctrl, FormAction::Toggle("as_line"));
    form(&mut ctrl, FormAction::Toggle("value"));
    form(&mut ctrl, FormAction::Toggle("category"));
    form(&mut ctrl, FormAction::Ok);
    assert!(ctrl.form.is_none());
    let now = chart(&ctrl);
    assert_eq!(now.title.as_deref(), Some("Sales & more"));
    assert_eq!(now.up.max, "10");
    assert!(now.series[1].as_line && !now.series[0].as_line);
    assert!(now.labels.is_some_and(|l| l.category && !l.value));
    assert!(draws(&ctrl, "10.0"));
    let bytes = write_docx_bytes(&ctrl.doc).expect("written");
    assert_eq!(charts(&read_docx_bytes(&bytes).expect("read")), [now]);
}

#[test]
fn a_chart_moves_and_resizes_but_does_not_turn() {
    let mut ctrl = blank();
    insert(&mut ctrl, 0, 0);
    act(&mut ctrl, WidgetAction::ObjectRotateBy(90));
    let object = ctrl.selected_object().expect("selected");
    let state = ctrl.object_state(object).expect("has a size");
    assert_eq!(state.transform.rotation, 0);
    let frame = build_word_ui_frame(&ctrl);
    let turns = |a: &WidgetAction| matches!(a, WidgetAction::ObjectRotate(_));
    assert!(!frame.hits.iter().any(|h| turns(&h.action)));
    act(&mut ctrl, WidgetAction::ObjectScale(50));
    let half = ctrl.object_state(object).expect("has a size");
    assert!((half.width.0 - state.width.0 / 2).abs() <= 1);
    act(
        &mut ctrl,
        WidgetAction::ObjectSetWrap(Some(WrapMode::Square)),
    );
    assert_eq!(ctrl.doc.floats.len(), 1);
    assert!(ctrl.selected_chart().is_some(), "still selected");
    let bytes = write_docx_bytes(&ctrl.doc).expect("written");
    let again = read_docx_bytes(&bytes).expect("read");
    let float = again.floats.values().next().expect("floats");
    assert_eq!(float.wrap_mode, WrapMode::Square);
    assert_eq!(charts(&again).len(), 1);
    // Tools for pixels leave it alone.
    for title in ["Remove Background", "Crop by Dragging"] {
        let entry = COMMANDS.iter().find(|c| c.title == title).expect("exists");
        word(&mut ctrl, entry.command);
        assert!(!ctrl.cropping);
    }
    assert!(ctrl.selected_chart().is_some());
}

#[test]
fn a_copy_is_a_chart_of_its_own() {
    let mut ctrl = blank();
    insert(&mut ctrl, 0, 0);
    let key = |ctrl: &mut AppController, c| {
        ctrl.handle_event(UiEvent::KeyDown {
            key: UiKey::Char(c),
            mods: Modifiers {
                ctrl: true,
                ..Modifiers::default()
            },
            timestamp_ms: 0,
        });
    };
    key(&mut ctrl, 'c');
    press(&mut ctrl, UiKey::Escape);
    key(&mut ctrl, 'v');
    assert_eq!(charts(&ctrl.doc).len(), 2);
    let bytes = write_docx_bytes(&ctrl.doc).expect("written");
    let mut again = read_docx_bytes(&bytes).expect("read");
    assert_eq!(charts(&again).len(), 2);
    // Two copies of a chart that came from a file need two parts.
    for p in again.paragraphs.values_mut() {
        p.runs.truncate(1);
        let first = p.runs.first().cloned();
        p.runs.extend(first);
    }
    let parts = unzip(&write_docx_bytes(&again).expect("written"));
    let charts = parts.keys().filter(|p| p.starts_with("word/charts/chart"));
    assert_eq!(charts.count(), 2);
}

#[test]
fn an_untouched_chart_is_written_back_as_it_was() {
    let mut ctrl = blank();
    insert(&mut ctrl, 0, 0);
    let mut parts = unzip(&write_docx_bytes(&ctrl.doc).expect("written"));
    // Something Kata does not know has to stay.
    let path = "word/charts/chart1.xml";
    let xml = String::from_utf8(parts[path].clone()).expect("text");
    let xml = xml.replace("<c:plotVisOnly", "<!-- by someone else --><c:plotVisOnly");
    parts.insert(path.into(), xml.into_bytes());
    let mut doc = read_docx_bytes(&zipped(&parts)).expect("read");
    let same = unzip(&write_docx_bytes(&doc).expect("written"));
    assert_eq!(same[path], parts[path]);
    let book = "word/embeddings/Microsoft_Excel_Worksheet1.xlsx";
    assert_eq!(same[book], parts[book]);

    // A changed one is written anew, without the old parts.
    for p in doc.paragraphs.values_mut() {
        for run in &mut p.runs {
            if let kata_model::InlineKind::InlineImage { format, .. } = &mut run.content
                && let Some(Graphic::Chart(chart)) = format.graphic.as_deref_mut()
            {
                chart.title = Some("New".into());
            }
        }
    }
    let new = unzip(&write_docx_bytes(&doc).expect("written"));
    let names = |start: &str| new.keys().filter(|p| p.starts_with(start)).count();
    assert_eq!(
        (names("word/charts/chart"), names("word/embeddings/")),
        (1, 1)
    );
    let types = String::from_utf8(new["[Content_Types].xml"].clone()).expect("text");
    assert_eq!(types.matches("drawingml.chart+xml").count(), 1);

    // And nothing is left of a deleted one.
    for p in doc.paragraphs.values_mut() {
        p.runs.clear();
    }
    let gone = unzip(&write_docx_bytes(&doc).expect("written"));
    assert!(
        !gone
            .keys()
            .any(|p| p.contains("chart") || p.contains("embeddings"))
    );
    let types = String::from_utf8(gone["[Content_Types].xml"].clone()).expect("text");
    assert!(!types.contains("chart"));
    let rels = String::from_utf8(gone["word/_rels/document.xml.rels"].clone()).expect("text");
    assert!(!rels.contains("chart"));
}

#[test]
fn charts_of_a_kind_kata_does_not_draw_stay() {
    let mut ctrl = blank();
    insert(&mut ctrl, 0, 0);
    let mut parts = unzip(&write_docx_bytes(&ctrl.doc).expect("written"));
    let path = "word/charts/chart1.xml";
    let xml = String::from_utf8(parts[path].clone()).expect("text");
    let xml = xml.replace("c:barChart>", "c:oddChart>");
    parts.insert(path.into(), xml.into_bytes());
    let doc = read_docx_bytes(&zipped(&parts)).expect("read");
    assert_eq!(charts(&doc).len(), 0);
    let same = unzip(&write_docx_bytes(&doc).expect("written"));
    assert_eq!(same[path], parts[path]);
    let text = String::from_utf8(same["word/document.xml"].clone()).expect("text");
    assert!(text.contains("<c:chart "));
}

#[test]
fn a_chart_in_a_header_keeps_its_relationship() {
    let mut ctrl = blank();
    act(
        &mut ctrl,
        WidgetAction::InsertHeaderFooter { is_header: true },
    );
    insert(&mut ctrl, 2, 0);
    let bytes = write_docx_bytes(&ctrl.doc).expect("written");
    let parts = unzip(&bytes);
    let rels = parts.get("word/_rels/header1.xml.rels").expect("has some");
    assert!(String::from_utf8_lossy(rels).contains("charts/chart1.xml"));
    let again = read_docx_bytes(&bytes).expect("read");
    assert_eq!(charts(&again).len(), 1);
    let twice = unzip(&write_docx_bytes(&again).expect("written"));
    assert_eq!(
        twice["word/charts/chart1.xml"],
        parts["word/charts/chart1.xml"]
    );
}

#[test]
fn a_double_click_opens_the_numbers() {
    let mut ctrl = blank();
    insert(&mut ctrl, 0, 0);
    press(&mut ctrl, UiKey::Escape);
    let frame = build_word_ui_frame(&ctrl);
    let hit = frame
        .hits
        .iter()
        .find(|h| matches!(h.action, WidgetAction::ObjectSelect(_)))
        .expect("the chart can be clicked");
    let (x, y) = (hit.rect.x + 40.0, hit.rect.y + 40.0);
    for clicks in 1..=2 {
        ctrl.handle_event(UiEvent::PointerDown {
            x,
            y,
            clicks,
            mods: Modifiers::default(),
        });
        ctrl.handle_event(UiEvent::PointerUp { x, y });
    }
    let open = ctrl.form.as_ref().map(|f| f.kind);
    assert_eq!(open, Some(FormKind::ChartData));
}

#[test]
fn menus_of_the_tab_have_entries() {
    let mut ctrl = blank();
    insert(&mut ctrl, 0, 0);
    for gallery in [
        Gallery::ChartTitle,
        Gallery::ChartAxisTitles,
        Gallery::ChartAxes,
        Gallery::ChartGridlines,
        Gallery::ChartLegend,
        Gallery::ChartLabels,
        Gallery::ChartStyles,
        Gallery::ChartColors,
        Gallery::ChartLayouts,
    ] {
        ctrl.active_popover = Some(ActivePopover::Gallery(gallery));
        let frame = build_word_ui_frame(&ctrl);
        let of_chart = |a: &WidgetAction| matches!(a, WidgetAction::Word(WordCommand::Chart(_)));
        let entries = frame.hits.iter().filter(|h| of_chart(&h.action));
        assert!(entries.count() >= 2, "{gallery:?}");
    }
}

#[test]
fn web_pages_and_markdown_show_charts() {
    let mut ctrl = blank();
    insert(&mut ctrl, 2, 0);
    let page = kata_io::html::export_html(&ctrl.doc);
    assert!(page.contains("data:image/svg+xml;base64,"));
    let text = kata_io::markdown::export_markdown(&ctrl.doc);
    assert!(text.contains("data:image/svg+xml;base64,"));
    let graphic = Graphic::Chart(chart(&ctrl));
    let size = kata_primitives::Emu(914_400 * 3);
    let svg = kata_io::svg::graphic_svg(&graphic, &ctrl.doc.theme, (size, size));
    assert!(svg.contains(">1st Qtr</text>") && svg.ends_with("</svg>"));
}

/// Group and place of a type by its name.
fn place(name: &str) -> (usize, usize) {
    let mut all = ChartType::ALL.iter().enumerate();
    let found = all.find_map(|(g, (_, types))| {
        let n = types.iter().position(|t| t.0 == name)?;
        Some((g, n))
    });
    found.expect("there is one")
}

#[test]
fn charts_of_office_2016_are_saved_for_word() {
    let mut ctrl = blank();
    for name in ["Waterfall", "Funnel", "Pareto"] {
        let (g, n) = place(name);
        insert(&mut ctrl, g, n);
        press(&mut ctrl, UiKey::Escape);
        press(&mut ctrl, UiKey::Enter);
    }
    let bytes = write_docx_bytes(&ctrl.doc).expect("written");
    let parts = unzip(&bytes);
    let text = |path: &str| String::from_utf8(parts[path].clone()).expect("text");
    let body = text("word/document.xml");
    assert_eq!(body.matches("<cx:chart ").count(), 3);
    assert_eq!(body.matches(r#"Requires="cx1""#).count(), 2);
    assert_eq!(body.matches(r#"Requires="cx2""#).count(), 1);
    let types = text("[Content_Types].xml");
    assert_eq!(types.matches("vnd.ms-office.chartex+xml").count(), 3);
    let rels = text("word/_rels/document.xml.rels");
    assert_eq!(rels.matches("2014/relationships/chartEx").count(), 3);
    assert!(text("word/charts/chartEx3.xml").contains(r#"layoutId="paretoLine""#));

    // Not touched, all parts stay as they are.
    let doc = read_docx_bytes(&bytes).expect("read");
    let same = unzip(&write_docx_bytes(&doc).expect("written"));
    for (path, bytes) in parts.iter().filter(|(p, _)| p.contains("charts/")) {
        assert_eq!(&same[path], bytes, "{path}");
    }

    // One that floats is a chart as well.
    let mut ctrl = blank();
    let (g, n) = place("Treemap");
    insert(&mut ctrl, g, n);
    let wrap = Some(kata_model::WrapMode::Square);
    act(&mut ctrl, WidgetAction::ObjectSetWrap(wrap));
    let again = read_docx_bytes(&write_docx_bytes(&ctrl.doc).expect("written")).expect("read");
    let float = again.floats.values().next().expect("it floats");
    let kept = float.graphic().and_then(|g| g.chart()).expect("a chart");
    assert_eq!(kept.kind.kind, ChartKind::Treemap);
    assert_eq!(kept.tree().len(), 3);
}

#[test]
fn what_only_some_kinds_have_is_in_their_dialog() {
    let mut ctrl = blank();
    let (g, n) = place("Histogram");
    insert(&mut ctrl, g, n);
    word(&mut ctrl, WordCommand::Form(FormKind::ChartOptions));
    form(&mut ctrl, FormAction::Choose("bins", 2));
    if let Some(f) = &mut ctrl.form {
        f.set_text("bin_count", "6");
        f.set_text("overflow", "50");
    }
    form(&mut ctrl, FormAction::Ok);
    let now = chart(&ctrl);
    assert_eq!(now.more.bins, kata_model::graphic::ChartBins::Count(6));
    assert_eq!(now.histogram().len(), 7);
    assert!(draws(&ctrl, "> 50"));

    word(&mut ctrl, WordCommand::Form(FormKind::ChartType));
    let (g, n) = place("Box and Whisker");
    form(&mut ctrl, FormAction::Choose("group", g));
    form(&mut ctrl, FormAction::Choose("type", n));
    form(&mut ctrl, FormAction::Ok);
    word(&mut ctrl, WordCommand::Form(FormKind::ChartOptions));
    form(&mut ctrl, FormAction::Choose("quartiles", 1));
    form(&mut ctrl, FormAction::Toggle("mean_line"));
    form(&mut ctrl, FormAction::Ok);
    let now = chart(&ctrl);
    assert!(now.more.inclusive && now.more.mean_line);

    word(&mut ctrl, WordCommand::Form(FormKind::ChartType));
    let (g, n) = place("Waterfall");
    form(&mut ctrl, FormAction::Choose("group", g));
    form(&mut ctrl, FormAction::Choose("type", n));
    form(&mut ctrl, FormAction::Ok);
    word(&mut ctrl, WordCommand::Form(FormKind::ChartOptions));
    form(&mut ctrl, FormAction::Choose("total_row", 2));
    form(&mut ctrl, FormAction::Toggle("total"));
    form(&mut ctrl, FormAction::Ok);
    let now = chart(&ctrl);
    assert_eq!(now.more.totals, [2]);
    assert_eq!(now.waterfall()[2].map(|p| p.0), Some(0.0));

    word(&mut ctrl, WordCommand::Form(FormKind::ChartType));
    let (g, n) = place("Bar of Pie");
    form(&mut ctrl, FormAction::Choose("group", g));
    form(&mut ctrl, FormAction::Choose("type", n));
    form(&mut ctrl, FormAction::Ok);
    assert!(draws(&ctrl, "Other"));
}

#[test]
fn odd_numbers_do_no_harm_to_any_kind() {
    let fonts = kata_layout::FontDatabase::deterministic();
    let theme = kata_model::Theme::default();
    for (_, types) in ChartType::ALL {
        for (_, kind) in types {
            for values in [
                &[][..],
                &["", "", ""],
                &["0", "0"],
                &["-5", "-3", "x"],
                &["1e300", "-1e300", "4"],
                &["1e99", "-1e99", "4"],
                &["7"],
            ] {
                for size in [(1.0, 1.0), (30.0, 20.0), (300.0, 200.0)] {
                    let mut chart = Chart::sample(*kind);
                    chart.labels = Some(kata_model::graphic::ChartLabels::default());
                    for series in &mut chart.series {
                        series.values = values.iter().map(|v| (*v).to_string()).collect();
                    }
                    let side = |v: f32| kata_primitives::Twip((v * 20.0) as i32);
                    let rect = kata_primitives::RectTwip::new(
                        side(0.0),
                        side(0.0),
                        side(size.0),
                        side(size.1),
                    );
                    let graphic = Graphic::Chart(chart.clone());
                    let _ = kata_layout::graphic::graphic_commands(&graphic, &theme, &fonts, rect);
                    chart.series.clear();
                    chart.categories.clear();
                    let graphic = Graphic::Chart(chart);
                    let _ = kata_layout::graphic::graphic_commands(&graphic, &theme, &fonts, rect);
                }
            }
        }
    }
}
