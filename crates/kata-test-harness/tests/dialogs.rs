//! The dialogs for text, styles, lists and pages: they open, fit into the window, change
//! nothing without being asked, and do what they say.

use kata_model::{
    Alignment, Block, ColorValue, DocPos, Document, FontRef, LineSpacing, NumFmt,
    PageVerticalAlign, Paragraph, ParagraphProps, Run, RunProps, Selection, ToggleProp,
    UnderlineStyle,
};
use kata_primitives::{Color, HalfPt, NodeId, Twip};
use kata_ui::widgets::{WidgetAction, build_word_ui_frame};
use kata_ui::{
    AppController, FormAction, FormKind, Input, Modifiers, Target, UiEvent, UiKey, WordCommand,
};

fn document(texts: &[&str]) -> AppController {
    let mut doc = Document::new_empty();
    let mut ids = Vec::new();
    for text in texts {
        let id = doc.alloc_node_id();
        let p = Paragraph::with_text(id, *text, ParagraphProps::default());
        doc.paragraphs.insert(id, p);
        ids.push(id);
    }
    doc.paragraphs.remove(&NodeId(1));
    doc.sections[0].blocks = ids.iter().map(|id| Block::Paragraph(*id)).collect();
    doc.selection = Selection::caret(DocPos::body(ids[0], 0));
    let mut ctrl = AppController::new(doc, kata_layout::LayoutEngine::deterministic());
    ctrl.use_system_clipboard = false;
    ctrl.viewport_width = 1280;
    ctrl.viewport_height = 800;
    ctrl.relayout();
    ctrl
}

fn ids(ctrl: &AppController) -> Vec<NodeId> {
    let blocks = ctrl.doc.sections[0].blocks.iter();
    blocks
        .filter_map(|b| match b {
            Block::Paragraph(id) => Some(*id),
            Block::Table(_) => None,
        })
        .collect()
}

fn lines(ctrl: &AppController) -> Vec<String> {
    let text = |id: &NodeId| ctrl.doc.paragraph(*id).unwrap().plain_text();
    ids(ctrl).iter().map(text).collect()
}

fn select(ctrl: &mut AppController, from: (usize, usize), to: (usize, usize)) {
    let ids = ids(ctrl);
    ctrl.doc.selection = Selection {
        anchor: DocPos::body(ids[from.0], from.1),
        head: DocPos::body(ids[to.0], to.1),
    };
}

fn open(ctrl: &mut AppController, kind: FormKind) {
    ctrl.dispatch_widget_action(WidgetAction::OpenForm(kind), 0.0, 0.0);
    let is = ctrl.form.as_ref().map(|f| f.kind);
    assert_eq!(is, Some(kind), "{:?}", ctrl.status_message);
}

fn act(ctrl: &mut AppController, action: FormAction) {
    ctrl.dispatch_widget_action(WidgetAction::Form(Box::new(action)), 0.0, 0.0);
}

fn choose(ctrl: &mut AppController, key: &'static str, name: &str) {
    let form = ctrl.form.as_ref().unwrap();
    let options = match &form.part(key).expect(key).input {
        Input::Pick { options, .. } | Input::List { options, .. } => options.clone(),
        other => panic!("{key} is {other:?}"),
    };
    let at = options.iter().position(|o| o == name);
    let at = at.unwrap_or_else(|| panic!("{name} is not in {options:?}"));
    act(ctrl, FormAction::Choose(key, at));
}

/// Types into a field as a person would: click it, then write over what is selected.
fn fill(ctrl: &mut AppController, key: &'static str, text: &str) {
    ctrl.form.as_mut().unwrap().focus_on(key);
    ctrl.handle_event(UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 0,
    });
}

fn ok(ctrl: &mut AppController) {
    act(ctrl, FormAction::Ok);
    let error = ctrl.form.as_ref().and_then(|f| f.error.clone());
    assert!(error.is_none(), "{error:?}");
}

fn key(ctrl: &mut AppController, key: UiKey, mods: Modifiers) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods,
        timestamp_ms: 0,
    });
}

const ALL: [FormKind; 28] = {
    use FormKind as F;
    use Target::Selection as S;
    [
        F::Font(S),
        F::Paragraph(S),
        F::Tabs(S),
        F::Borders(S),
        F::PageSetup,
        F::Columns,
        F::PageBorders,
        F::Hyphenation,
        F::Watermark,
        F::HeaderPosition,
        F::NewStyle,
        F::ModifyStyle,
        F::ManageStyles,
        F::ApplyStyles,
        F::StyleInspector,
        F::DefineBullet,
        F::DefineNumber,
        F::DefineList,
        F::NumberValue,
        F::PasteSpecial,
        F::Sort,
        F::DateTime,
        F::DropCap,
        F::AutoCorrect,
        F::Find,
        F::SetDefault,
        F::PhoneticGuide,
        F::EncloseCharacters,
    ]
};

#[test]
fn every_dialog_fits_and_closes() {
    for size in [(1280, 800), (900, 600)] {
        for kind in ALL {
            let mut ctrl = document(&["First paragraph", "Second paragraph"]);
            (ctrl.viewport_width, ctrl.viewport_height) = size;
            if kind == FormKind::SetDefault {
                open(&mut ctrl, FormKind::Font(Target::Selection));
            }
            open(&mut ctrl, kind);
            let tabs = ctrl.form.as_ref().unwrap().tabs.len().max(1);
            for tab in 0..tabs {
                act(&mut ctrl, FormAction::Tab(tab));
                let frame = build_word_ui_frame(&ctrl);
                let mut found = 0;
                for hit in &frame.hits {
                    let WidgetAction::Form(action) = &hit.action else {
                        continue;
                    };
                    let (x, y) = (hit.rect.x + hit.rect.w / 2.0, hit.rect.y + hit.rect.h / 2.0);
                    if matches!(**action, FormAction::Ok | FormAction::Cancel) {
                        found += 1;
                        assert!(
                            x > 0.0 && y > 0.0 && x < size.0 as f32 && y < size.1 as f32,
                            "{kind:?} {tab} {size:?}: {:?}",
                            hit.rect
                        );
                    }
                }
                assert!(found >= 1, "{kind:?} has no buttons");
            }
            key(&mut ctrl, UiKey::Escape, Modifiers::default());
            if kind == FormKind::SetDefault {
                key(&mut ctrl, UiKey::Escape, Modifiers::default());
            }
            assert!(ctrl.form.is_none(), "{kind:?}");
        }
    }
}

#[test]
fn ok_without_a_change_leaves_the_document_alone() {
    use FormKind as F;
    for kind in ALL {
        // These insert or apply something by themselves.
        if matches!(
            kind,
            F::NewStyle
                | F::DefineBullet
                | F::DefineNumber
                | F::DefineList
                | F::PasteSpecial
                | F::Sort
                | F::DateTime
                | F::DropCap
                | F::SetDefault
                | F::ApplyStyles
                | F::NumberValue
                | F::Watermark
                | F::PhoneticGuide
                | F::EncloseCharacters
        ) {
            continue;
        }
        let mut ctrl = document(&["First paragraph", "Second paragraph"]);
        select(&mut ctrl, (0, 2), (1, 4));
        let before = ctrl.doc.clone();
        open(&mut ctrl, kind);
        act(&mut ctrl, FormAction::Ok);
        assert_eq!(ctrl.doc.paragraphs, before.paragraphs, "{kind:?}");
        assert_eq!(ctrl.doc.sections, before.sections, "{kind:?}");
        assert_eq!(ctrl.doc.settings, before.settings, "{kind:?}");
        assert_eq!(ctrl.doc.styles, before.styles, "{kind:?}");
    }
}

#[test]
fn font_dialog_changes_the_selection_as_one_step() {
    let mut ctrl = document(&["Hello world", "Second"]);
    select(&mut ctrl, (0, 6), (1, 3));
    open(&mut ctrl, FormKind::Font(Target::Selection));
    fill(&mut ctrl, "size", "17.5");
    choose(&mut ctrl, "face", "Bold Italic");
    choose(&mut ctrl, "underline", "Wave");
    let red = ColorValue::Rgb(Color::rgb(200, 0, 0));
    act(&mut ctrl, FormAction::Color("color", Some(red.clone())));
    act(&mut ctrl, FormAction::Toggle("small_caps"));
    act(&mut ctrl, FormAction::Tab(1));
    fill(&mut ctrl, "scale", "150");
    ok(&mut ctrl);
    let all = ids(&ctrl);
    for (id, at) in [(all[0], 8), (all[1], 2)] {
        let props = ctrl.doc.paragraph(id).unwrap().run_props_at(at);
        assert_eq!(props.size, Some(HalfPt(35)));
        assert_eq!(props.bold, ToggleProp::ToggleOn);
        assert_eq!(props.italic, ToggleProp::ToggleOn);
        assert_eq!(props.underline, Some(UnderlineStyle::Wave));
        assert_eq!(props.color, Some(red.clone()));
        assert_eq!(props.small_caps, ToggleProp::ToggleOn);
        assert_eq!(props.scale, Some(150));
    }
    let start = ctrl.doc.paragraph(all[0]).unwrap().run_props_at(1);
    assert_eq!(start, RunProps::default());
    assert!(ctrl.doc.undo().is_ok());
    let props = ctrl.doc.paragraph(all[0]).unwrap().run_props_at(8);
    assert_eq!(props, RunProps::default());
}

#[test]
fn a_mixed_selection_shows_nothing_and_stays_mixed() {
    let mut ctrl = document(&["one two"]);
    let id = ids(&ctrl)[0];
    let big = RunProps {
        size: Some(HalfPt(60)),
        ..RunProps::default()
    };
    let p = ctrl.doc.paragraphs.get_mut(&id).unwrap();
    p.runs = vec![
        Run::text("one ", RunProps::default()),
        Run::text("two", big.clone()),
    ];
    ctrl.relayout();
    select(&mut ctrl, (0, 0), (0, 7));
    open(&mut ctrl, FormKind::Font(Target::Selection));
    assert_eq!(ctrl.form.as_ref().unwrap().text_of("size"), "");
    choose(&mut ctrl, "face", "Bold");
    ok(&mut ctrl);
    let p = ctrl.doc.paragraph(id).unwrap();
    assert_eq!(p.run_props_at(1).size, None);
    assert_eq!(p.run_props_at(6).size, big.size);
    assert_eq!(p.run_props_at(6).bold, ToggleProp::ToggleOn);
}

#[test]
fn wrong_numbers_are_refused_with_a_reason() {
    let mut ctrl = document(&["Hello"]);
    open(&mut ctrl, FormKind::Paragraph(Target::Selection));
    fill(&mut ctrl, "left", "wide");
    act(&mut ctrl, FormAction::Ok);
    assert!(ctrl.form.as_ref().unwrap().error.is_some());
    fill(&mut ctrl, "left", "2 cm");
    ok(&mut ctrl);
    let p = ctrl.doc.paragraph(ids(&ctrl)[0]).unwrap();
    let left = p.props.indent_left.unwrap();
    assert!((left.0 - 1134).abs() <= 1, "{left:?}");
}

#[test]
fn paragraph_dialog_sets_spacing_and_flow() {
    let mut ctrl = document(&["Hello", "World"]);
    select(&mut ctrl, (0, 0), (1, 1));
    open(&mut ctrl, FormKind::Paragraph(Target::Selection));
    choose(&mut ctrl, "align", "Justified");
    choose(&mut ctrl, "rule", "Exactly");
    fill(&mut ctrl, "at", "20");
    ok(&mut ctrl);
    for id in ids(&ctrl) {
        let props = &ctrl.doc.paragraph(id).unwrap().props;
        assert_eq!(props.alignment, Some(Alignment::Justify));
        assert_eq!(props.line_spacing, Some(LineSpacing::Exact(Twip(400))));
    }
}

#[test]
fn a_new_style_is_made_applied_and_changed() {
    let mut ctrl = document(&["Chapter one", "Text"]);
    open(&mut ctrl, FormKind::NewStyle);
    fill(&mut ctrl, "name", "My Heading");
    act(&mut ctrl, FormAction::Toggle("bold"));
    ok(&mut ctrl);
    let id = ids(&ctrl)[0];
    let style = ctrl.doc.paragraph(id).unwrap().props.style_id.clone();
    let style = style.expect("the new style is applied");
    assert_eq!(ctrl.doc.styles.styles[&style].name, "My Heading");
    let shown = |ctrl: &AppController| {
        let p = ctrl.doc.paragraph(id).unwrap();
        ctrl.doc.resolve_run_props(id, &p.run_props_at(1)).unwrap()
    };
    assert!(shown(&ctrl).bold);
    // The Font dialog works on the style and not on the text.
    open(&mut ctrl, FormKind::ModifyStyle);
    act(&mut ctrl, FormAction::Press("font_more"));
    let kind = ctrl.form.as_ref().map(|f| f.kind);
    assert_eq!(kind, Some(FormKind::Font(Target::Style)));
    fill(&mut ctrl, "size", "30");
    ok(&mut ctrl);
    let kind = ctrl.form.as_ref().map(|f| f.kind);
    assert_eq!(kind, Some(FormKind::ModifyStyle));
    assert_eq!(shown(&ctrl).size, HalfPt(22), "not before OK");
    ok(&mut ctrl);
    assert_eq!(shown(&ctrl).size, HalfPt(60));
    assert_eq!(ctrl.doc.paragraph(id).unwrap().run_props_at(1).size, None);
}

#[test]
fn drop_cap_is_made_and_taken_back() {
    let text =
        "Once upon a time there was a word processor with quite a lot of text in it. ".repeat(8);
    let mut ctrl = document(&[text.trim_end(), "After"]);
    open(&mut ctrl, FormKind::DropCap);
    ok(&mut ctrl);
    let all = lines(&ctrl);
    assert_eq!((all.len(), all[0].as_str()), (3, "O"));
    assert!(all[1].starts_with("nce upon"));
    // The letter stands next to the first three lines and on the same line as the third.
    let page = &ctrl.layout.pages[0];
    let of = |id| page.lines.iter().filter(move |l| l.line.para_id == id);
    let (cap, body) = (ids(&ctrl)[0], ids(&ctrl)[1]);
    let body: Vec<_> = of(body).collect();
    let lefts: Vec<i32> = body.iter().take(4).map(|l| l.line.x_start.0).collect();
    assert!(lefts[0] > lefts[3] && lefts[2] == lefts[0], "{lefts:?}");
    let cap = of(cap).next().unwrap();
    let raise = ctrl.doc.paragraph(cap.line.para_id).unwrap();
    let raise = raise.run_props_at(0).raise.unwrap();
    let letter = cap.y + cap.line.baseline - raise;
    let third = body[2].y + body[2].line.baseline;
    assert!((letter.0 - third.0).abs() < 20, "{letter:?} {third:?}");
    open(&mut ctrl, FormKind::DropCap);
    choose(&mut ctrl, "place", "None");
    ok(&mut ctrl);
    assert_eq!(lines(&ctrl), [text.trim_end(), "After"]);
    let first = ctrl.doc.paragraph(ids(&ctrl)[0]).unwrap();
    assert_eq!(first.props.drop_cap, None);
    assert_eq!(first.run_props_at(0).size, None);
}

#[test]
fn sorting_by_two_keys_with_a_header() {
    let mut ctrl = document(&["Name,Age", "Bo,9", "Al,30", "Cy,9"]);
    select(&mut ctrl, (0, 0), (3, 1));
    open(&mut ctrl, FormKind::Sort);
    choose(&mut ctrl, "split", "Commas");
    act(&mut ctrl, FormAction::Toggle("headers"));
    choose(&mut ctrl, "by1", "Field 2");
    choose(&mut ctrl, "type1", "Number");
    choose(&mut ctrl, "by2", "Field 1");
    choose(&mut ctrl, "order2", "Descending");
    ok(&mut ctrl);
    assert_eq!(lines(&ctrl), ["Name,Age", "Cy,9", "Bo,9", "Al,30"]);
    assert!(ctrl.doc.undo().is_ok());
    assert_eq!(lines(&ctrl), ["Name,Age", "Bo,9", "Al,30", "Cy,9"]);
}

#[test]
fn find_by_format_and_change_only_the_look() {
    let mut ctrl = document(&["red green red", "red"]);
    let first = ids(&ctrl)[0];
    let bold = RunProps {
        bold: ToggleProp::ToggleOn,
        ..RunProps::default()
    };
    ctrl.doc.paragraphs.get_mut(&first).unwrap().runs = vec![
        Run::text("red green ", RunProps::default()),
        Run::text("red", bold),
    ];
    open(&mut ctrl, FormKind::Find);
    fill(&mut ctrl, "find", "red");
    act(&mut ctrl, FormAction::Press("format"));
    choose(&mut ctrl, "face", "Bold");
    ok(&mut ctrl);
    act(&mut ctrl, FormAction::Press("next"));
    let sel = ctrl.doc.selection;
    assert_eq!((sel.anchor.byte_offset, sel.head.byte_offset), (10, 13));
    // "Replace with" stays empty: the words stay and get the format.
    choose(&mut ctrl, "side", "Replace with");
    act(&mut ctrl, FormAction::Press("format"));
    choose(&mut ctrl, "underline", "Double");
    ok(&mut ctrl);
    act(&mut ctrl, FormAction::Press("every"));
    let error = ctrl.form.as_ref().unwrap().error.clone().unwrap();
    assert_eq!(error, "Replaced 1 time(s)");
    assert_eq!(lines(&ctrl), ["red green red", "red"]);
    let p = ctrl.doc.paragraph(first).unwrap();
    assert_eq!(p.run_props_at(12).underline, Some(UnderlineStyle::Double));
    assert_eq!(p.run_props_at(1).underline, None);
}

#[test]
fn replacing_one_by_one_goes_through_the_document() {
    let mut ctrl = document(&["cat cat", "cat"]);
    open(&mut ctrl, FormKind::Find);
    fill(&mut ctrl, "find", "cat");
    fill(&mut ctrl, "with", "catcat");
    act(&mut ctrl, FormAction::Press("next"));
    for left in [
        ["catcat cat", "cat"],
        ["catcat catcat", "cat"],
        ["catcat catcat", "catcat"],
    ] {
        act(&mut ctrl, FormAction::Press("one"));
        assert_eq!(lines(&ctrl), left);
    }
}

#[test]
fn all_found_places_are_selected_and_formatted_together() {
    let mut ctrl = document(&["a cat and a cat", "cat"]);
    open(&mut ctrl, FormKind::Find);
    fill(&mut ctrl, "find", "cat");
    act(&mut ctrl, FormAction::Press("all"));
    act(&mut ctrl, FormAction::Ok);
    assert_eq!(ctrl.marked_ranges().len(), 3);
    key(
        &mut ctrl,
        UiKey::Char('b'),
        Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
    );
    let p = ctrl.doc.paragraph(ids(&ctrl)[0]).unwrap();
    assert_eq!(p.run_props_at(4).bold, ToggleProp::ToggleOn);
    assert_eq!(p.run_props_at(8).bold, ToggleProp::Inherit);
    assert_eq!(p.run_props_at(14).bold, ToggleProp::ToggleOn);
    // Deleting takes all pieces and one undo brings them back.
    key(&mut ctrl, UiKey::Delete, Modifiers::default());
    assert_eq!(lines(&ctrl), ["a  and a ", ""]);
    assert!(ctrl.doc.undo().is_ok());
    assert_eq!(lines(&ctrl), ["a cat and a cat", "cat"]);
}

#[test]
fn alt_and_drag_selects_a_block() {
    let mut ctrl = document(&["abcdef", "abcdef", "abcdef"]);
    let all = ids(&ctrl);
    let (index, [left, top, ..]) = ctrl.page_rects()[0];
    let dpi = ctrl.effective_dpi();
    let place = |ctrl: &AppController, n: usize, at: usize| {
        let caret = ctrl.layout.range_rects(all[n], at, at + 1);
        let (page, r) = caret[0];
        assert_eq!(page, index);
        let y = r.y + Twip(r.height.0 / 2);
        (left + r.x.to_px_f32(dpi) + 0.5, top + y.to_px_f32(dpi))
    };
    let (from, to) = (place(&ctrl, 0, 1), place(&ctrl, 2, 4));
    ctrl.handle_event(UiEvent::PointerDown {
        x: from.0,
        y: from.1,
        clicks: 1,
        mods: Modifiers {
            alt: true,
            ..Modifiers::default()
        },
    });
    ctrl.handle_event(UiEvent::PointerMove { x: to.0, y: to.1 });
    ctrl.handle_event(UiEvent::PointerUp { x: to.0, y: to.1 });
    let marked = ctrl.marked_ranges().to_vec();
    assert_eq!(marked, all.iter().map(|id| (*id, 1, 4)).collect::<Vec<_>>());
    key(
        &mut ctrl,
        UiKey::Char('x'),
        Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
    );
    assert_eq!(lines(&ctrl), ["aef", "aef", "aef"]);
    assert_eq!(ctrl.clipboard.as_ref().unwrap().plain_text, "bcd\nbcd\nbcd");
}

#[test]
fn page_setup_applies_to_the_document() {
    let mut ctrl = document(&["Hello"]);
    open(&mut ctrl, FormKind::PageSetup);
    fill(&mut ctrl, "left", "2");
    choose(&mut ctrl, "vertical", "Center");
    ok(&mut ctrl);
    let props = &ctrl.doc.sections[0].props;
    assert_eq!(props.margin_left, Twip(2880));
    assert_eq!(props.vertical_align, PageVerticalAlign::Center);
}

#[test]
fn defaults_change_the_style_and_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut ctrl = document(&["Hello"]);
    ctrl.settings_path = Some(path.clone());
    open(&mut ctrl, FormKind::Font(Target::Selection));
    fill(&mut ctrl, "font", "Liberation Serif");
    fill(&mut ctrl, "size", "14");
    act(&mut ctrl, FormAction::Press("default"));
    choose(&mut ctrl, "to", "This and all new documents");
    ok(&mut ctrl);
    act(&mut ctrl, FormAction::Cancel);
    let normal = &ctrl.doc.styles.styles["Normal"].rpr;
    assert_eq!(normal.size, Some(HalfPt(28)));
    assert_eq!(
        normal.font,
        Some(FontRef::Direct("Liberation Serif".into()))
    );
    let settings = kata_ui::settings::UserSettings::load(&path);
    let mut new = Document::new_empty();
    settings.apply_to(&mut new);
    assert_eq!(new.styles.styles["Normal"].rpr.size, Some(HalfPt(28)));
}

#[test]
fn own_numbers_and_levels() {
    let mut ctrl = document(&["one", "two"]);
    select(&mut ctrl, (0, 0), (1, 1));
    open(&mut ctrl, FormKind::DefineNumber);
    choose(&mut ctrl, "style", "I, II, III");
    ok(&mut ctrl);
    let props = &ctrl.doc.paragraph(ids(&ctrl)[1]).unwrap().props;
    let list = props.list_ref.expect("a list");
    let level = ctrl.doc.numbering.get_level(list).unwrap();
    assert_eq!(level.fmt, NumFmt::UpperRoman);
    // The second paragraph gets a number of its own choice.
    select(&mut ctrl, (1, 0), (1, 0));
    open(&mut ctrl, FormKind::NumberValue);
    fill(&mut ctrl, "value", "7");
    ok(&mut ctrl);
    let shown = |n: usize| {
        let mut lines = ctrl.layout.pages[0].lines.iter();
        let line = lines.find(|l| l.line.para_id == ids(&ctrl)[n]).unwrap();
        line.line.list_marker.as_ref().unwrap().text.clone()
    };
    assert!(shown(0).starts_with("I.") && shown(1).starts_with("VII."));
}

#[test]
fn typing_is_corrected_and_can_be_undone() {
    let mut ctrl = document(&["x"]);
    ctrl.settings.auto_correct = kata_ui::AutoCorrect::default();
    select(&mut ctrl, (0, 0), (0, 1));
    for c in "teh quick (c) 1/2 ".chars() {
        ctrl.handle_event(UiEvent::TextInput {
            text: c.to_string(),
            timestamp_ms: 0,
        });
    }
    assert_eq!(lines(&ctrl), ["The quick © ½ "]);
    assert!(ctrl.doc.undo().is_ok());
    assert_eq!(lines(&ctrl), ["The quick © 1/2 "]);
}

#[test]
fn all_dialogs_open_from_the_command_search() {
    let has = |kind: FormKind| {
        let all = kata_ui::COMMANDS.iter();
        all.clone().any(|c| c.command == WordCommand::Form(kind))
    };
    for kind in ALL {
        // Opened by a button of another dialog.
        if kind != FormKind::SetDefault {
            assert!(has(kind), "{kind:?}");
        }
    }
}

fn run(ctrl: &mut AppController, title: &str) {
    let command = kata_ui::COMMANDS.iter().find(|c| c.title == title);
    ctrl.run_word_command(command.unwrap_or_else(|| panic!("{title}")).command);
}

#[test]
fn every_entry_of_the_text_galleries_works() {
    use kata_ui::gallery::Gallery as G;
    for gallery in [
        G::Underlines,
        G::Bullets,
        G::Numbers,
        G::Multilevel,
        G::Styles,
        G::StyleSets,
        G::ThemeColors,
        G::ThemeFonts,
        G::Spacing,
        G::CoverPages,
        G::Papers,
        G::UndoList,
    ] {
        let mut seen = 0;
        for n in 0.. {
            let mut ctrl = document(&["Heading", "Some text", "More text"]);
            select(&mut ctrl, (0, 0), (1, 4));
            run(&mut ctrl, "Small Caps");
            ctrl.run_word_command(WordCommand::Gallery(gallery));
            // Those that show without turning the wheel.
            let frame = build_word_ui_frame(&ctrl);
            let shell = frame
                .hits
                .iter()
                .rposition(|h| h.action == WidgetAction::Noop);
            let entries = &frame.hits[shell.unwrap() + 1..];
            let Some(entry) = entries.get(n) else {
                break;
            };
            seen += 1;
            ctrl.dispatch_widget_action(entry.action.clone(), entry.rect.x, entry.rect.y);
            let _ = build_word_ui_frame(&ctrl);
            assert!(ctrl.active_popover.is_none(), "{gallery:?} {n}");
        }
        assert!(seen > 0, "{gallery:?}");
    }
}

#[test]
fn cover_pages_replace_each_other_and_can_be_removed() {
    let mut ctrl = document(&["Text", "End"]);
    for design in 0..6 {
        ctrl.run_word_command(WordCommand::CoverDesign(design));
        assert_eq!(ctrl.layout.pages.len(), 2, "design {design}");
        let all = lines(&ctrl);
        assert_eq!(all.iter().filter(|l| *l == "Document title").count(), 1);
        assert_eq!(all[all.len() - 2..], ["Text", "End"]);
    }
    run(&mut ctrl, "Remove Cover Page");
    assert_eq!(lines(&ctrl), ["Text", "End"]);
    assert_eq!(ctrl.layout.pages.len(), 1);
}

#[test]
fn text_shrinks_until_it_needs_a_page_less() {
    let long = vec!["A line of text"; 35];
    let mut ctrl = document(&long);
    let pages = ctrl.layout.pages.len();
    assert!(pages > 1);
    run(&mut ctrl, "Fit One Page");
    let left = ctrl.layout.pages.len();
    assert_eq!(left, pages - 1, "{:?}", ctrl.status_message);
    assert!(ctrl.doc.undo().is_ok());
    ctrl.relayout();
    assert_eq!(ctrl.layout.pages.len(), pages);
}

#[test]
fn formatting_is_copied_with_the_keyboard() {
    let mut ctrl = document(&["one", "two"]);
    let ctrl_alt = Modifiers {
        ctrl: true,
        alt: true,
        ..Modifiers::default()
    };
    select(&mut ctrl, (0, 0), (0, 3));
    run(&mut ctrl, "Emboss");
    run(&mut ctrl, "Character Border");
    key(&mut ctrl, UiKey::Char('c'), ctrl_alt);
    select(&mut ctrl, (1, 0), (1, 3));
    key(&mut ctrl, UiKey::Char('v'), ctrl_alt);
    let props = ctrl.doc.paragraph(ids(&ctrl)[1]).unwrap().run_props_at(1);
    assert_eq!(props.emboss, ToggleProp::ToggleOn);
    assert!(props.border.is_some());
}

#[test]
fn the_clipboard_pane_keeps_what_was_copied() {
    let mut ctrl = document(&["one", "two", ""]);
    for n in 0..2 {
        select(&mut ctrl, (n, 0), (n, 3));
        ctrl.handle_event(UiEvent::RibbonAction(kata_ui::RibbonCommand::Copy));
    }
    run(&mut ctrl, "Clipboard Pane");
    select(&mut ctrl, (2, 0), (2, 0));
    let frame = build_word_ui_frame(&ctrl);
    let paste = kata_ui::side_panes::PaneAction::PasteClip(1);
    let paste = WidgetAction::Pane(Box::new(paste));
    let hit = frame.hits.iter().find(|h| h.action == paste).unwrap();
    let (x, y) = (hit.rect.x + 20.0, hit.rect.y + 20.0);
    ctrl.handle_event(UiEvent::PointerDown {
        x,
        y,
        clicks: 1,
        mods: Modifiers::default(),
    });
    assert_eq!(lines(&ctrl)[2], "one");
    let all = kata_ui::side_panes::PaneAction::PasteAllClips;
    ctrl.dispatch_widget_action(WidgetAction::Pane(Box::new(all)), 0.0, 0.0);
    assert_eq!(lines(&ctrl)[2], "oneonetwo");
}

#[test]
fn several_steps_are_undone_at_once() {
    let mut ctrl = document(&["one"]);
    select(&mut ctrl, (0, 0), (0, 3));
    let before = ctrl.doc.paragraphs.clone();
    for title in ["Emboss", "Character Border", "Small Caps"] {
        run(&mut ctrl, title);
    }
    ctrl.run_word_command(WordCommand::Undo(3));
    assert_eq!(ctrl.doc.paragraphs, before);
}

fn reopened(doc: &Document) -> Document {
    let bytes = kata_ooxml::write_docx_bytes(doc).unwrap();
    kata_ooxml::read_docx_bytes(&bytes).unwrap()
}

#[test]
fn readings_and_enclosed_characters_survive_saving() {
    let mut ctrl = document(&["see Tokyo & more", "item A here"]);
    select(&mut ctrl, (0, 4), (0, 9));
    open(&mut ctrl, FormKind::PhoneticGuide);
    fill(&mut ctrl, "ruby", "to (kyo), <x>");
    ok(&mut ctrl);
    let height = |ctrl: &AppController, n: usize| {
        let lines = &ctrl.layout.pages[0].lines;
        let id = ids(ctrl)[n];
        lines
            .iter()
            .find(|l| l.line.para_id == id)
            .unwrap()
            .line
            .height
    };
    assert!(
        height(&ctrl, 0) > height(&ctrl, 1),
        "no room for the reading"
    );
    select(&mut ctrl, (1, 5), (1, 6));
    open(&mut ctrl, FormKind::EncloseCharacters);
    choose(&mut ctrl, "shape", "Square");
    ok(&mut ctrl);
    // The words still read as before.
    assert_eq!(lines(&ctrl), ["see Tokyo & more", "item A here"]);
    let runs = |doc: &Document| -> Vec<Vec<kata_model::InlineKind>> {
        let blocks = doc.sections[0].blocks.iter();
        let of = |b: &Block| match b {
            Block::Paragraph(id) => {
                let runs = doc.paragraph(*id).unwrap().runs.iter();
                runs.map(|r| r.content.clone()).collect()
            }
            Block::Table(_) => Vec::new(),
        };
        blocks.map(of).collect()
    };
    let new = reopened(&ctrl.doc);
    assert_eq!(runs(&new), runs(&ctrl.doc));
    // An empty reading takes it away.
    select(&mut ctrl, (0, 6), (0, 6));
    open(&mut ctrl, FormKind::PhoneticGuide);
    assert_eq!(ctrl.form.as_ref().unwrap().text_of("ruby"), "to (kyo), <x>");
    let form = ctrl.form.as_mut().unwrap();
    form.set_text("ruby", "");
    ok(&mut ctrl);
    let text = ctrl.doc.paragraph(ids(&ctrl)[0]).unwrap();
    let is_text = |r: &Run| matches!(r.content, kata_model::InlineKind::Text(_));
    assert!(text.runs.iter().all(is_text));
}

/// One document with everything from the dialogs for text and pages. With `KATA_DUMP_DOCX` set
/// it is also written to that folder, to be looked at in other programs.
#[test]
fn a_document_with_everything_survives_saving() {
    let text = "The quick brown fox jumps over the lazy dog. ".repeat(6);
    let samples = [
        ("Underlines", "Font"),
        ("Emboss", "Emboss"),
        ("Engrave", "Engrave"),
        ("Text Outline", "Text Outline"),
        ("Text Shadow", "Text Shadow"),
        ("Character Shading", "Character Shading"),
        ("Character Border", "Character Border"),
        ("Emphasis Mark", "Emphasis Mark"),
    ];
    let mut content = vec!["Text and pages"];
    content.extend(samples.iter().map(|s| s.0));
    let first_list = content.len();
    content.extend(["First", "Second", "Third", "Bullet one", "Bullet two"]);
    let reading = content.len();
    content.extend(["Reading Tokyo here", "Enclosed A here"]);
    let scaled = content.len();
    content.extend(["Wide letters", "Raised letters", "Framed paragraph"]);
    let cap = content.len();
    content.extend([text.trim_end(), text.trim_end()]);
    let mut ctrl = document(&content);
    let whole = |ctrl: &mut AppController, n: usize| {
        let end = ctrl.doc.paragraph(ids(ctrl)[n]).unwrap().logical_len();
        select(ctrl, (n, 0), (n, end));
    };
    // From the end on, as the drop cap adds a paragraph.
    select(&mut ctrl, (cap, 0), (cap, 0));
    open(&mut ctrl, FormKind::DropCap);
    ok(&mut ctrl);
    whole(&mut ctrl, scaled);
    open(&mut ctrl, FormKind::Font(Target::Selection));
    fill(&mut ctrl, "scale", "150");
    ok(&mut ctrl);
    select(&mut ctrl, (scaled + 1, 0), (scaled + 1, 6));
    open(&mut ctrl, FormKind::Font(Target::Selection));
    choose(&mut ctrl, "position", "Raised");
    fill(&mut ctrl, "position_by", "6");
    ok(&mut ctrl);
    whole(&mut ctrl, scaled + 2);
    open(&mut ctrl, FormKind::Borders(Target::Selection));
    choose(&mut ctrl, "setting", "Box");
    ok(&mut ctrl);
    select(&mut ctrl, (reading, 8), (reading, 13));
    open(&mut ctrl, FormKind::PhoneticGuide);
    fill(&mut ctrl, "ruby", "tokyo");
    ok(&mut ctrl);
    select(&mut ctrl, (reading + 1, 9), (reading + 1, 10));
    open(&mut ctrl, FormKind::EncloseCharacters);
    ok(&mut ctrl);
    select(&mut ctrl, (first_list + 3, 0), (first_list + 4, 3));
    ctrl.run_word_command(WordCommand::Bullet(7));
    select(&mut ctrl, (first_list, 0), (first_list + 2, 3));
    ctrl.run_word_command(WordCommand::NumberFormat(2));
    for (n, (_, command)) in samples.iter().enumerate().skip(1) {
        whole(&mut ctrl, n + 1);
        run(&mut ctrl, command);
    }
    whole(&mut ctrl, 1);
    ctrl.run_word_command(WordCommand::Underline(UnderlineStyle::Wave));
    select(&mut ctrl, (0, 0), (0, 0));
    ctrl.dispatch_widget_action(
        WidgetAction::Ribbon(kata_ui::RibbonCommand::ApplyStyle("Heading1".into())),
        0.0,
        0.0,
    );
    ctrl.run_word_command(WordCommand::StyleSet(6));
    ctrl.run_word_command(WordCommand::Hyphenate(true));
    open(&mut ctrl, FormKind::PageBorders);
    choose(&mut ctrl, "setting", "Box");
    ok(&mut ctrl);
    open(&mut ctrl, FormKind::Watermark);
    fill(&mut ctrl, "text", "DRAFT");
    ok(&mut ctrl);

    let new = reopened(&ctrl.doc);
    if let Ok(dir) = std::env::var("KATA_DUMP_DOCX") {
        let bytes = kata_ooxml::write_docx_bytes(&ctrl.doc).unwrap();
        std::fs::write(std::path::Path::new(&dir).join("text.docx"), bytes).unwrap();
    }
    let show = |doc: &Document| -> Vec<_> {
        let paragraph = |b: &Block| match b {
            Block::Paragraph(id) => {
                let p = doc.paragraph(*id).unwrap();
                let runs = p.runs.iter().filter(|r| r.logical_len() > 0);
                let runs = runs.map(|r| {
                    let mut props = doc.resolve_run_props(*id, &r.props).unwrap();
                    props.lang.clear();
                    (r.content.clone(), props)
                });
                (doc.resolve_paragraph_props(*id), runs.collect::<Vec<_>>())
            }
            Block::Table(_) => unreachable!(),
        };
        doc.sections[0].blocks.iter().map(paragraph).collect()
    };
    for (n, (old, new)) in show(&ctrl.doc).iter().zip(show(&new)).enumerate() {
        assert_eq!(*old, new, "paragraph {n}");
    }
    // A watermark is kept in a header, so there is one from then on.
    let mut section = new.sections[0].props.clone();
    section.header_default = None;
    assert!(section.page_borders.top.is_some());
    assert_eq!(section, ctrl.doc.sections[0].props);
    assert_eq!(new.settings.hyphenation, ctrl.doc.settings.hyphenation);
    let again = AppController::new(new, kata_layout::LayoutEngine::deterministic());
    assert_eq!(again.layout.pages.len(), ctrl.layout.pages.len());
    for (old, new) in ctrl.layout.pages.iter().zip(&again.layout.pages) {
        let places = |p: &kata_layout::LayoutPage| -> Vec<(Twip, Twip)> {
            p.lines
                .iter()
                .map(|l| (l.x + l.line.x_start, l.y))
                .collect()
        };
        assert_eq!(places(old), places(new));
    }
}
