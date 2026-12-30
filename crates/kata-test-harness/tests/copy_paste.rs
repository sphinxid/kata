//! Copying and pasting whole paragraphs, lists, tables, notes and pages from the web, and reading
//! and writing HTML and Markdown.

use kata_io::{
    ClipboardBundle, PasteMode, export_html, export_markdown, import_html, import_markdown,
};
use kata_model::{
    Alignment, Block, ColorValue, DocPos, Document, FontRef, InlineKind, Selection, ToggleProp,
    VMerge,
};
use kata_primitives::{Color, HalfPt, NodeId};
use kata_ui::controller::{AppController, RibbonCommand};
use kata_ui::widgets::WidgetAction;

fn open(doc: Document) -> AppController {
    let mut ctrl = AppController::new(doc, kata_layout::LayoutEngine::deterministic());
    // Tests neither read nor write the clipboard of the person who runs them.
    ctrl.use_system_clipboard = false;
    ctrl
}

fn texts(doc: &Document) -> Vec<String> {
    let ids = doc.all_editable_paragraph_ids();
    ids.iter()
        .map(|id| doc.paragraph(*id).unwrap().plain_text())
        .collect()
}

/// `# ` for headings, `*` for items of lists, `|` for tables.
fn outline(doc: &Document) -> String {
    let mut out = Vec::new();
    for block in doc.sections.iter().flat_map(|s| &s.blocks) {
        out.push(match block {
            Block::Paragraph(id) => {
                let p = doc.paragraph(*id).unwrap();
                let style = p.props.style_id.as_deref().unwrap_or("");
                let list = p.props.list_ref.map_or(String::new(), |l| {
                    let kind = doc.numbering.nums[&l.num_id].abstract_num_id;
                    let sign = if kind == 1 { "*" } else { "1" };
                    format!("{}{sign} ", " ".repeat(usize::from(l.ilvl)))
                });
                let head = style.strip_prefix("Heading").map_or(String::new(), |n| {
                    format!("{} ", "#".repeat(n.parse().unwrap()))
                });
                format!("{head}{list}{}", p.plain_text())
            }
            Block::Table(id) => {
                let rows = doc.tables[id].rows.iter().map(|row| {
                    let cells = row.cells.iter().map(|c| {
                        let ids = c.blocks.iter().map(|b| match b {
                            Block::Paragraph(id) => doc.paragraph(*id).unwrap().plain_text(),
                            Block::Table(_) => "[]".into(),
                        });
                        ids.collect::<Vec<_>>().join("/")
                    });
                    format!("|{}|", cells.collect::<Vec<_>>().join("|"))
                });
                rows.collect::<Vec<_>>().join("\n")
            }
        });
    }
    out.join("\n")
}

fn select(ctrl: &mut AppController, from: (NodeId, usize), to: (NodeId, usize)) {
    ctrl.doc.selection = Selection {
        anchor: DocPos::body(from.0, from.1),
        head: DocPos::body(to.0, to.1),
    };
}

fn run(ctrl: &mut AppController, command: RibbonCommand) {
    ctrl.dispatch_widget_action(WidgetAction::Ribbon(command), 0.0, 0.0);
    ctrl.doc.assert_invariants();
}

fn copy_all(ctrl: &mut AppController) {
    run(ctrl, RibbonCommand::SelectAll);
    run(ctrl, RibbonCommand::Copy);
}

fn paste(ctrl: &mut AppController, mode: PasteMode) {
    run(ctrl, RibbonCommand::Paste(mode));
}

const SAMPLE: &str = "# Title\n\nFirst **bold** text with a [link](https://example.org/a).\n\n\
    - one\n- two\n  1. deep\n  2. deeper\n- three\n\n\
    | Name | Count |\n|---|---:|\n| Pears | 3 |\n| Plums | 14 |\n\nLast[^1] words.\n\n\
    [^1]: The note.\n";

// -------------------------------------------------------------------------------------- Markdown

#[test]
fn markdown_has_lists_tables_and_notes() {
    let doc = import_markdown(SAMPLE);
    doc.assert_invariants();
    assert_eq!(
        outline(&doc),
        "# Title\nFirst bold text with a link.\n* one\n* two\n 1 deep\n 1 deeper\n* three\n\
         |Name|Count|\n|Pears|3|\n|Plums|14|\nLast\u{fffc} words."
            .replace('\u{fffc}', note_sign(&doc).as_str())
    );
    let table = doc.tables.values().next().unwrap();
    assert!(table.rows[0].is_header);
    assert_eq!(table.style_id.as_deref(), Some("TableGrid"));
    let Block::Paragraph(count) = table.rows[1].cells[1].blocks[0] else {
        panic!("no text");
    };
    let count = doc.paragraph(count).unwrap();
    assert_eq!(count.props.alignment, Some(Alignment::Right));
    assert_eq!(doc.footnotes.len(), 1);
    let note = doc.footnotes.values().next().unwrap();
    let Block::Paragraph(id) = note.blocks[0] else {
        panic!("no text");
    };
    assert_eq!(doc.paragraph(id).unwrap().plain_text(), "The note.");
}

/// What `plain_text` writes for a note.
fn note_sign(doc: &Document) -> String {
    let last = texts(doc).pop().unwrap();
    last.trim_start_matches("Last")
        .trim_end_matches(" words.")
        .to_string()
}

#[test]
fn markdown_survives_writing_and_reading() {
    let doc = import_markdown(SAMPLE);
    let text = export_markdown(&doc);
    assert_eq!(
        text,
        SAMPLE
            .replace("|---|", "| --- |")
            .replace("---:|", " ---: |")
    );
    let more = "Signs \\*like\\* these # and `code` and ~~gone~~ and snake_case.\n\n\
        ```\nfn main() {\n    \"*x*\"\n}\n```\n\n> Quoted *words*\n\n3. three\n4. four\n\n\
        Water H<sub>2</sub>O, <u>line</u>, $a+b$\n\n- [x] done\n- [ ] open\n\n\\- no list\n\n\
        1\\. no list either\n";
    let doc = import_markdown(more);
    doc.assert_invariants();
    assert_eq!(export_markdown(&doc), more);
}

#[test]
fn marks_do_not_touch_spaces() {
    let mut doc = import_markdown("a **b** c");
    let id = doc.first_paragraph_id();
    let runs = vec![
        kata_model::Run::text("a", kata_model::RunProps::default()),
        kata_model::Run::text(
            " b ",
            kata_model::RunProps {
                bold: ToggleProp::ToggleOn,
                ..kata_model::RunProps::default()
            },
        ),
        kata_model::Run::text("c", kata_model::RunProps::default()),
    ];
    let op = kata_model::DocOp::ReplaceRuns { para: id, runs };
    doc.apply(kata_model::Transaction::new("", vec![op]))
        .unwrap();
    assert_eq!(export_markdown(&doc), "a **b** c\n");
}

// ------------------------------------------------------------------------------------------ HTML

#[test]
fn html_keeps_what_a_page_shows() {
    let html = "<html><head><style>.big { font-size: 20pt } p.MsoNormal {margin:0cm}</style>\
        <title>Not text</title></head><body>\n  <h2>Head</h2>\n\n<p align=center>Some\n   \
        <span class=big style='color:#c00;font-family:\"Open Sans\",Arial'>big</span>   \
        <b>text</b>&nbsp;&eacute;</p>\
        <ul><li>one<li><p>two</p><p>more of two</p><ol start=4><li>four</ol></ul>\
        <table border=1><tr><th rowspan=2>A<th colspan=2>B<tr><td>c<td bgcolor=yellow>d</table>\
        <pre>\n  x\ty\n  z</pre></body></html>";
    let doc = import_html(html);
    doc.assert_invariants();
    assert_eq!(
        outline(&doc),
        "## Head\nSome big text\u{a0}é\n* one\n* two\nmore of two\n 1 four\n|A|B|\n||c|d|\n  x\ty\n  z"
    );
    let ids = doc.all_editable_paragraph_ids();
    let p = doc.paragraph(ids[1]).unwrap();
    assert_eq!(p.props.alignment, Some(Alignment::Center));
    let big = &p.runs[1].props;
    assert_eq!(big.size, Some(HalfPt(40)));
    assert_eq!(big.color, Some(ColorValue::Rgb(Color::rgb(0xcc, 0, 0))));
    assert_eq!(big.font, Some(FontRef::Direct("Open Sans".into())));
    let labels = doc.list_labels();
    assert_eq!(labels[&ids[5]].own, "d");
    let table = doc.tables.values().next().unwrap();
    assert_eq!(table.rows[0].cells[0].v_merge, VMerge::Restart);
    assert_eq!(table.rows[1].cells[0].v_merge, VMerge::Continue);
    assert_eq!(table.rows[0].cells[1].grid_span, 2);
    assert!(table.rows[1].cells[2].shading.is_some());
}

#[test]
fn html_survives_writing_and_reading() {
    let doc = import_markdown(SAMPLE);
    let html = export_html(&doc);
    let again = import_html(&html);
    again.assert_invariants();
    assert_eq!(outline(&again), outline(&doc));
    assert_eq!(again.footnotes.len(), 1);
    assert_eq!(export_markdown(&again), export_markdown(&doc));
    // Another time nothing changes any more.
    assert_eq!(
        export_html(&import_html(&export_html(&again))),
        export_html(&again)
    );
}

#[test]
fn text_from_word_keeps_its_lists() {
    let html = "<html><body><!--StartFragment-->\
        <p class=MsoListParagraphCxSpFirst style='text-indent:-18.0pt;mso-list:l0 level1 lfo1'>\
        <![if !supportLists]><span style='font-family:Symbol'>·<span>&nbsp;&nbsp; </span></span>\
        <![endif]><span lang=EN>Dots<o:p></o:p></span></p>\
        <p class=MsoListParagraph style='mso-list:l1 level1 lfo2'><!--[if !supportLists]-->\
        <span>2.<span>&nbsp; </span></span><!--[endif]-->Two</p>\
        <p class=MsoListParagraph style='mso-list:l1 level2 lfo2'><!--[if !supportLists]-->\
        <span>a.<span>&nbsp; </span></span><!--[endif]-->Deep</p>\
        <p class=MsoNormal>Plain</p><!--EndFragment--></body></html>";
    let doc = import_html(html);
    assert_eq!(outline(&doc), "* Dots\n1 Two\n 1 Deep\nPlain");
    let ids = doc.all_editable_paragraph_ids();
    assert_eq!(doc.list_labels()[&ids[1]].own, "2");
}

#[test]
fn broken_html_never_panics() {
    let deep = "<div><table><tr><td><ul><li>".repeat(400);
    let spans = "<table><tr><td colspan=99999 rowspan=99999>x<td rowspan=3>y<tr><td>z</table>";
    for bad in [
        deep.as_str(),
        spans,
        "</p></td></table><li>x</ul></ul>",
        "<table>loose<tr>text<td>in</table>",
        "<a href='",
        "<style>p{color:red",
        "<img src=data:image/png;base64,AAAA alt='lost'>",
        "<p style='font-size:1e99px;margin:-1e9em;color:#é12345;width:calc(1px)'>x",
        "<sup class=footnote-reference><a href='#gone'>1</a></sup>",
        "<ol start=-5><li value=99999999999>x",
        "&#xffffffff;&#0;&;&&amp",
        "<!-- <!-- -->a--><!DOCTYPE x>",
        "<pre>\n</pre><pre></pre><hr><br><br>",
    ] {
        let doc = import_html(bad);
        doc.assert_invariants();
        import_html(&export_html(&doc)).assert_invariants();
        import_markdown(&export_markdown(&doc)).assert_invariants();
    }
}

#[test]
fn pictures_beside_a_page_are_read_but_none_outside_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    let mut png = std::io::Cursor::new(Vec::new());
    let picture = image::RgbaImage::from_pixel(8, 4, image::Rgba([9, 9, 9, 255]));
    picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
    std::fs::create_dir(dir.path().join("site")).unwrap();
    std::fs::write(dir.path().join("site/a b.png"), png.get_ref()).unwrap();
    std::fs::write(dir.path().join("secret.png"), png.get_ref()).unwrap();
    let html = "<p>x<img src='a%20b.png' width=80>y<img src='../secret.png' alt='no'></p>";
    let page = dir.path().join("site/page.html");
    std::fs::write(&page, html).unwrap();
    let doc = kata_io::open_document_file(&page).unwrap();
    assert_eq!(doc.media.len(), 1);
    let p = doc.paragraph(doc.first_paragraph_id()).unwrap();
    let InlineKind::InlineImage { width, height, .. } = &p.runs[1].content else {
        panic!("no picture");
    };
    assert_eq!((width.to_twip().0, height.to_twip().0), (1200, 600));
    assert!(p.plain_text().ends_with("y[no]"));
    // Everything goes into one file when it is saved.
    let again = import_html(&export_html(&doc));
    assert_eq!(again.media.values().next(), doc.media.values().next());
}

#[test]
fn lines_and_links_survive_html() {
    let html = "<p>and <a href='https://example.org'>here</a> too</p><hr><p \
        style='border:2pt dashed #ff0000;margin-left:36pt'>framed</p>";
    let doc = import_html(&export_html(&import_html(html)));
    let ids = doc.all_editable_paragraph_ids();
    let link = &doc.paragraph(ids[0]).unwrap().hyperlinks[0];
    assert_eq!((link.start_offset, link.end_offset), (4, 8));
    let rule = doc
        .paragraph(ids[1])
        .unwrap()
        .props
        .borders
        .clone()
        .unwrap();
    assert!(rule.bottom.is_some() && rule.top.is_none());
    let framed = &doc.paragraph(ids[2]).unwrap().props;
    let line = framed.borders.clone().unwrap().left.unwrap();
    assert_eq!(line.style, kata_model::BorderStyle::Dashed);
    assert_eq!(line.width.0, 16);
    assert_eq!(line.color, ColorValue::Rgb(Color::rgb(255, 0, 0)));
    assert_eq!(framed.indent_left.unwrap().0, 720);
}

// ------------------------------------------------------------------------------------- clipboard

#[test]
fn whole_paragraphs_lists_and_tables_are_pasted() {
    let mut ctrl = open(import_markdown(SAMPLE));
    let before = outline(&ctrl.doc);
    copy_all(&mut ctrl);
    let clip = ctrl.clipboard.clone().unwrap();
    assert!(clip.plain_text.contains("Pears\t3\nPlums\t14"));
    assert!(clip.html.contains("<table") && clip.html.contains("<li>"));

    let mut other = open(Document::new_empty());
    other.clipboard = Some(clip);
    paste(&mut other, PasteMode::KeepSource);
    assert_eq!(outline(&other.doc), before);
    assert_eq!(other.doc.footnotes.len(), 1);
    let ids = other.doc.all_editable_paragraph_ids();
    assert_eq!(other.doc.paragraph(ids[1]).unwrap().hyperlinks.len(), 1);

    // It is one step, and is still there after saving.
    let bytes = kata_ooxml::write_docx_bytes(&other.doc).unwrap();
    let again = kata_ooxml::read_docx_bytes(&bytes).unwrap();
    assert_eq!(outline(&again), before);
    run(&mut other, RibbonCommand::Undo);
    assert_eq!(texts(&other.doc), [""]);
    assert!(other.doc.tables.is_empty() && other.doc.footnotes.is_empty());
    run(&mut other, RibbonCommand::Redo);
    assert_eq!(outline(&other.doc), before);
}

#[test]
fn text_around_the_cursor_keeps_its_look() {
    let mut ctrl = open(import_markdown("# Head\n\n- item\n\nplain end"));
    let ids = ctrl.doc.all_editable_paragraph_ids();
    select(&mut ctrl, (ids[0], 2), (ids[2], 5));
    run(&mut ctrl, RibbonCommand::Copy);
    assert_eq!(
        ctrl.clipboard.as_ref().unwrap().plain_text,
        "ad\nitem\nplain"
    );
    let at = Selection::caret(DocPos::body(ids[2], 6));
    ctrl.doc.selection = at;
    paste(&mut ctrl, PasteMode::KeepSource);
    assert_eq!(
        outline(&ctrl.doc),
        "# Head\n* item\nplain ad\n* item\nplainend"
    );
    let caret = ctrl.doc.selection.head;
    assert_eq!(caret.byte_offset, 5);
    // The selection may also go from the end to the start.
    run(&mut ctrl, RibbonCommand::Undo);
    select(&mut ctrl, (ids[2], 5), (ids[0], 2));
    run(&mut ctrl, RibbonCommand::Copy);
    assert_eq!(
        ctrl.clipboard.as_ref().unwrap().plain_text,
        "ad\nitem\nplain"
    );
}

#[test]
fn part_of_a_heading_is_only_text() {
    let mut ctrl = open(import_markdown("# Some heading\n\nx"));
    let ids = ctrl.doc.all_editable_paragraph_ids();
    select(&mut ctrl, (ids[0], 5), (ids[0], 12));
    run(&mut ctrl, RibbonCommand::Copy);
    select(&mut ctrl, (ids[1], 0), (ids[1], 1));
    paste(&mut ctrl, PasteMode::KeepSource);
    assert_eq!(outline(&ctrl.doc), "# Some heading\nheading");
}

#[test]
fn plain_text_and_merging_take_the_look_of_the_place() {
    let mut ctrl = open(import_html(
        "<h1 style='color:red'>Big <i>red</i></h1><p style='color:blue'>blue&#9;end</p>",
    ));
    copy_all(&mut ctrl);
    let clip = ctrl.clipboard.clone();
    let mut other = open(import_html("<p><span style='color:#0a0'>green</span></p>"));
    other.clipboard = clip;
    let id = other.doc.first_paragraph_id();
    let green = other.doc.paragraph(id).unwrap().runs[0].props.clone();
    for (mode, italic) in [
        (PasteMode::KeepTextOnly, false),
        (PasteMode::MergeFormatting, true),
    ] {
        other.doc.selection = Selection::caret(DocPos::body(id, 5));
        paste(&mut other, mode);
        assert_eq!(texts(&other.doc), ["greenBig red", "blue end"], "{mode:?}");
        for id in other.doc.all_editable_paragraph_ids() {
            let p = other.doc.paragraph(id).unwrap();
            assert!(p.props.style_id.is_none());
            assert!(p.runs.iter().all(|r| r.props.color == green.color));
        }
        let first = other.doc.paragraph(id).unwrap();
        let slanted = first
            .runs
            .iter()
            .any(|r| r.props.italic == ToggleProp::ToggleOn);
        assert_eq!(slanted, italic);
        run(&mut other, RibbonCommand::Undo);
    }
}

#[test]
fn lines_of_plain_text_become_paragraphs() {
    let mut ctrl = open(Document::new_empty());
    ctrl.clipboard = Some(ClipboardBundle::from_plain_text("one\r\ntwo\tx\n\nfour"));
    paste(&mut ctrl, PasteMode::KeepSource);
    assert_eq!(texts(&ctrl.doc), ["one", "two\tx", "", "four"]);
    let p = ctrl.doc.all_editable_paragraph_ids()[1];
    let p = ctrl.doc.paragraph(p).unwrap();
    assert!(p.runs.iter().any(|r| r.content == InlineKind::Tab));
}

#[test]
fn a_page_from_the_web_is_pasted_with_its_formatting() {
    let mut ctrl = open(import_markdown("before after"));
    ctrl.clipboard = Some(ClipboardBundle::from_external_html(
        "<meta charset='utf-8'><h2>News</h2><ul><li>a</li><li>b</li></ul>\
         <table border=1><tr><td>1</td><td>2</td></tr></table>",
    ));
    let id = ctrl.doc.first_paragraph_id();
    ctrl.doc.selection = Selection::caret(DocPos::body(id, 7));
    paste(&mut ctrl, PasteMode::KeepSource);
    assert_eq!(outline(&ctrl.doc), "before News\n* a\n* b\n|1|2|\nafter");
}

#[test]
fn tables_go_into_cells_and_only_their_text_into_notes() {
    let clip = ClipboardBundle::from_external_html(
        "<p>x</p><table border=1><tr><td>1</td><td>2</td></tr></table><p>y</p>",
    );
    let mut ctrl = open(import_markdown(
        "| a | b |\n|---|---|\n| cd | e |\n\nend[^1]\n\n[^1]: note",
    ));
    ctrl.clipboard = Some(clip);
    let table = ctrl.doc.tables.values().next().unwrap();
    let Block::Paragraph(cell) = table.rows[1].cells[0].blocks[0] else {
        panic!("no text");
    };
    ctrl.doc.selection = Selection::caret(DocPos::body(cell, 1));
    paste(&mut ctrl, PasteMode::KeepSource);
    assert_eq!(ctrl.doc.tables.len(), 2);
    assert!(outline(&ctrl.doc).contains("|cx/[]/yd|e|"));
    run(&mut ctrl, RibbonCommand::Undo);
    assert_eq!(ctrl.doc.tables.len(), 1);
    // Cells alone fill the cells from the cursor on.
    ctrl.clipboard = Some(ClipboardBundle::from_external_html(
        "<table><tr><td>1</td><td>2</td></tr><tr><td>3</td><td>4</td></tr></table>",
    ));
    paste(&mut ctrl, PasteMode::KeepSource);
    assert!(outline(&ctrl.doc).contains("|1|2|\n|3|4|"));
    run(&mut ctrl, RibbonCommand::Undo);

    let note = ctrl.doc.footnotes.values().next().unwrap().blocks[0];
    let Block::Paragraph(note) = note else {
        panic!("no text");
    };
    ctrl.doc.selection = Selection::caret(DocPos::body(note, 4));
    paste(&mut ctrl, PasteMode::KeepSource);
    assert_eq!(ctrl.doc.footnotes.values().next().unwrap().blocks.len(), 5);
}

#[test]
fn pasting_is_tracked() {
    let mut ctrl = open(import_markdown("# Head\n\n- item\n\nend"));
    copy_all(&mut ctrl);
    let before = outline(&ctrl.doc);
    run(&mut ctrl, RibbonCommand::ToggleTrackChanges);
    let last = *ctrl.doc.all_editable_paragraph_ids().last().unwrap();
    ctrl.doc.selection = Selection::caret(DocPos::body(last, 3));
    paste(&mut ctrl, PasteMode::KeepSource);
    assert_eq!(outline(&ctrl.doc), "# Head\n* item\nendHead\n* item\nend");
    assert_ne!(ctrl.doc.changes().len(), 0);
    ctrl.run_word_command(kata_ui::commands::WordCommand::SettleAll {
        accept: false,
        only_shown: false,
    });
    assert_eq!(outline(&ctrl.doc), before);
}

#[test]
fn long_texts_are_pasted_quickly() {
    let text = "A line of text that is not very long.\n".repeat(3000);
    let mut ctrl = open(Document::new_empty());
    ctrl.clipboard = Some(ClipboardBundle::from_plain_text(&text));
    let start = std::time::Instant::now();
    paste(&mut ctrl, PasteMode::KeepSource);
    assert_eq!(texts(&ctrl.doc).len(), 3001);
    let took = start.elapsed();
    assert!(took.as_secs() < 20, "{took:?}");
}
