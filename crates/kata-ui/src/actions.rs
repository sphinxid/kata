use kata_model::{
    Block, BookmarkSpan, BorderSpec, BorderStyle, CellBorders, ColorValue, DocOp, DocPos, FontRef,
    InlineKind, ListRef, Orientation, RunProps, Selection, ToggleProp, Transaction, VerticalAlign,
};
use kata_primitives::{Color, HalfPt, Twip};
use kata_review::{FindOptions, find_all_with_options, replace_all};

use crate::commands::DeleteCells;
use crate::controller::{
    AppController, DragMode, FormatPainterState, PendingConfirmAction, RibbonCommand, RibbonTab,
    UiTheme,
};
use crate::file_panel::FilePanelMode;
use crate::object_geometry::{DragKind, format_inches, parse_degrees, parse_length};
use crate::overlays::{ModalDialogKind, filtered_palette_commands};
use crate::templates::build_template_document;
use crate::widgets::{
    BackstageSection, BorderPreset, CaseTransform, InlineModalKind, WidgetAction,
};
use crate::workspace::{WindowCommand, WindowRequest};

impl AppController {
    /// Dispatches any interactive Ribbon, Backstage, Ruler, Pane, Find, or Popover `WidgetAction`.
    pub fn dispatch_widget_action(&mut self, action: WidgetAction, click_x: f32, click_y: f32) {
        let edits = self.edits_made;
        let remembered = action.clone();
        self.run_widget_action(action, click_x, click_y);
        self.remember_edit(remembered, edits);
        self.refit_view();
    }

    fn run_widget_action(&mut self, action: WidgetAction, click_x: f32, click_y: f32) {
        self.caret_visible = true;
        // Clicking any non-popover action closes open dropdown popovers & context menus automatically
        if !matches!(
            action,
            WidgetAction::TogglePopover(_)
                | WidgetAction::ScrollPopup(_)
                | WidgetAction::Control(crate::control_edit::ControlAction::Turn(_))
        ) {
            self.active_popover = None;
        }
        self.context_menu = None;
        self.keytips_active = false;

        match action {
            WidgetAction::Noop | WidgetAction::FocusInlineModalInput => {}
            WidgetAction::Control(action) => self.control_action(action),
            WidgetAction::OpenBackstage(BackstageSection::Print) => self.open_print_page(None),
            WidgetAction::OpenBackstage(section) => {
                self.close_popups();
                self.print = None;
                self.backstage_open = true;
                self.backstage_section = section;
            }
            WidgetAction::CloseBackstage => self.close_backstage(),
            WidgetAction::BackstageNewTemplate(kind) => {
                let action = PendingConfirmAction::NewTemplate(kind);
                if self.ask_workspace(WindowRequest::Start(action)) {
                } else if self.dirty_since_save {
                    self.ask_to_save(PendingConfirmAction::NewTemplate(kind));
                } else {
                    self.load_new_template_now(kind);
                }
            }
            WidgetAction::UseTemplate(path) => self.new_from_template(path),
            WidgetAction::FileOpenDialog => {
                self.open_builtin_file_browser(FilePanelMode::OpenDocument, "");
            }
            WidgetAction::FileSave => self.save(),
            WidgetAction::FileSaveAsDialog => self.save_as(),
            WidgetAction::FileExportPdfDialog => {
                let name = self.pdf_file_name();
                self.open_builtin_file_browser(FilePanelMode::ExportPdf, &name);
            }
            WidgetAction::Print(action) => self.run_print_action(action),
            WidgetAction::ClickField { id, text_x } => self.click_field(id, click_x - text_x),
            WidgetAction::SelectTab(tab) => {
                self.active_tab = tab;
                self.active_popover = None;
            }
            WidgetAction::Change(change) => self.apply_change(*change),
            WidgetAction::PaneSelect(id) => {
                let mods = self.held_modifiers;
                if mods.shift || mods.primary() {
                    self.add_to_selection(id);
                } else if self.clicks == 2 {
                    self.run_word_command(crate::commands::WordCommand::Ask(
                        crate::commands::Prompt::ObjectName,
                    ));
                } else {
                    self.select_object(crate::object_geometry::ObjectRef::Float(id));
                }
            }
            WidgetAction::PaneToggle(id) => self.toggle_hidden(id),
            WidgetAction::TogglePopover(pop) => {
                self.menu_place = self.place_for_menu(click_x, click_y);
                if self.active_popover == Some(pop) {
                    self.active_popover = None;
                } else {
                    self.menu_scroll = 0;
                    self.active_popover = Some(pop);
                    if pop == crate::widgets::ActivePopover::FontFamily {
                        self.start_font_menu();
                    }
                }
            }
            WidgetAction::Ribbon(cmd) => self.handle_ribbon_command(cmd),
            WidgetAction::Word(command) => self.run_word_command(command),
            WidgetAction::Answer(prompt, text) => self.answer_word_prompt(prompt, &text),
            WidgetAction::SetFontFamily(family) => {
                self.toggle_run_format(|_, delta| {
                    delta.font = Some(FontRef::Direct(family));
                });
            }
            WidgetAction::SetFontSize(sz) => {
                self.toggle_run_format(|_, delta| {
                    delta.size = Some(sz);
                });
            }
            WidgetAction::GrowFont => {
                let cur_hp = self.active_resolved_run_props().size.0;
                let next = (cur_hp + 4).min(144);
                self.toggle_run_format(|_, delta| {
                    delta.size = Some(HalfPt(next));
                });
            }
            WidgetAction::ShrinkFont => {
                let cur_hp = self.active_resolved_run_props().size.0;
                let next = cur_hp.saturating_sub(4).max(12);
                self.toggle_run_format(|_, delta| {
                    delta.size = Some(HalfPt(next));
                });
            }
            WidgetAction::SetTextColor(col) => {
                self.toggle_run_format(|_, delta| {
                    delta.color = Some(col.map_or(ColorValue::Auto, ColorValue::Rgb));
                });
            }
            WidgetAction::SetHighlightColor(col) => self.highlight_text(col),
            WidgetAction::ToggleStrikethrough => {
                self.toggle_run_format(|cur, delta| {
                    delta.strike = if cur.strike {
                        ToggleProp::ForceOff
                    } else {
                        ToggleProp::ToggleOn
                    };
                });
            }
            WidgetAction::ToggleSubscript => {
                self.toggle_run_format(|cur, delta| {
                    delta.vertical_align =
                        Some(if cur.vertical_align == VerticalAlign::Subscript {
                            VerticalAlign::Baseline
                        } else {
                            VerticalAlign::Subscript
                        });
                });
            }
            WidgetAction::ToggleSuperscript => {
                self.toggle_run_format(|cur, delta| {
                    delta.vertical_align =
                        Some(if cur.vertical_align == VerticalAlign::Superscript {
                            VerticalAlign::Baseline
                        } else {
                            VerticalAlign::Superscript
                        });
                });
            }
            WidgetAction::ToggleList(num_id) => {
                self.toggle_list_by_id(num_id);
            }
            WidgetAction::IndentDelta(delta) => {
                self.edit_paragraphs("Change Indent", |props| {
                    let cur = props.indent_left.unwrap_or(Twip::ZERO);
                    props.indent_left = Some((cur + delta).max_zero());
                });
            }
            WidgetAction::SetParaShading(col) => {
                let first = self.selected_paragraphs()[0];
                let shaded = self
                    .doc
                    .paragraph(first)
                    .is_some_and(|p| p.props.shading.is_some());
                let shading = col.filter(|_| !shaded).map(ColorValue::Rgb);
                self.edit_paragraphs("Paragraph Shading", |props| {
                    props.shading.clone_from(&shading);
                });
            }
            WidgetAction::InsertTable { rows, cols } => {
                self.handle_ribbon_command(RibbonCommand::InsertTable { rows, cols });
                self.active_tab = RibbonTab::TableLayout;
                self.status_message = Some(format!("Inserted {cols}x{rows} table"));
            }
            WidgetAction::InsertPictureDialog => {
                self.open_builtin_file_browser(FilePanelMode::InsertPicture, "");
            }
            WidgetAction::InsertTextBox => self.insert_text_box(),
            WidgetAction::InsertHeaderFooter { is_header } => self.edit_margin_text(is_header),
            WidgetAction::InsertPageNumber => {
                let item = InlineKind::Field {
                    code: "PAGE".into(),
                    cached_result: "1".into(),
                    flags: kata_model::FieldFlags::default(),
                };
                self.insert_inline("Insert Page Number", item);
            }
            WidgetAction::InsertFootnote => self.insert_note(false),
            WidgetAction::InsertCaption => self.open_form(crate::forms::FormKind::Caption),
            WidgetAction::TableSelectAll(tid) => {
                if let Some(whole) = self.doc.tables.get(&tid).map(kata_model::Table::whole) {
                    self.select_cells(tid, &whole);
                    self.active_tab = RibbonTab::TableDesign;
                }
            }
            WidgetAction::TableResizeCol { table_id, col_idx } => {
                self.drag_mode = DragMode::TableResizeCol {
                    table_id,
                    col_idx,
                    last_x: click_x,
                };
            }
            WidgetAction::TableResizeRow { table_id, row_idx } => {
                self.drag_mode = DragMode::TableResizeRow {
                    table_id,
                    row_idx,
                    last_y: click_y,
                };
            }
            WidgetAction::TableResizeCorner(table_id) => {
                self.drag_mode = DragMode::TableResizeCorner {
                    table_id,
                    last_x: click_x,
                    last_y: click_y,
                };
            }
            WidgetAction::InsertToc => {
                self.run_word_command(crate::commands::WordCommand::TableOfContents);
            }
            WidgetAction::UpdateAllFields => {
                let n = self.refresh_fields();
                self.status_message = Some(format!("Updated {n} dynamic field(s)"));
            }
            WidgetAction::OpenInlineModal(kind) => {
                if let InlineModalKind::Word(prompt) = kind {
                    self.run_word_command(crate::commands::WordCommand::Ask(prompt));
                    return;
                }
                self.inline_modal = Some(kind);
                self.inline_modal_text = match kind {
                    InlineModalKind::Equation => self.equation_latex(),
                    InlineModalKind::NewComment | InlineModalKind::Word(_) => String::new(),
                    InlineModalKind::Hyperlink => "https://".to_string(),
                    InlineModalKind::ObjectWidth
                    | InlineModalKind::ObjectHeight
                    | InlineModalKind::ObjectRotation => {
                        let state = self.selected_object().and_then(|o| self.object_state(o));
                        state.map_or_else(String::new, |s| match kind {
                            InlineModalKind::ObjectWidth => format_inches(s.width),
                            InlineModalKind::ObjectHeight => format_inches(s.height),
                            _ => format!("{:.0}", s.transform.degrees()),
                        })
                    }
                };
            }
            WidgetAction::CancelInlineModal => {
                self.inline_modal = None;
                self.inline_modal_text.clear();
            }
            WidgetAction::SubmitInlineModal => {
                let Some(kind) = self.inline_modal.take() else {
                    return;
                };
                let text = std::mem::take(&mut self.inline_modal_text);
                if let InlineModalKind::Word(prompt) = kind {
                    let answer = WidgetAction::Answer(prompt, text);
                    self.dispatch_widget_action(answer, click_x, click_y);
                    return;
                }
                if text.trim().is_empty() {
                    return;
                }
                match kind {
                    InlineModalKind::Equation => self.set_equation_latex(&text),
                    InlineModalKind::NewComment => {
                        self.handle_ribbon_command(RibbonCommand::AddComment {
                            author: self.doc.track_author.clone(),
                            text,
                        });
                        self.show_comments_pane = true;
                        self.status_message = Some("Added comment".into());
                    }
                    InlineModalKind::Hyperlink => {
                        let url = text.trim().to_string();
                        let sel = self.doc.selection;
                        let next_id = self
                            .doc
                            .paragraph(sel.head.paragraph)
                            .map_or(1, |p| (p.hyperlinks.len() as u32) + 1);
                        if !sel.is_collapsed() && sel.anchor.paragraph == sel.head.paragraph {
                            let lo = sel.anchor.byte_offset.min(sel.head.byte_offset);
                            let hi = sel.anchor.byte_offset.max(sel.head.byte_offset);
                            self.commit_tx(Transaction::new(
                                "Insert Hyperlink",
                                vec![
                                    DocOp::FormatRange {
                                        para: sel.head.paragraph,
                                        start: lo,
                                        end: hi,
                                        delta: RunProps {
                                            color: Some(ColorValue::Rgb(Color::rgb(
                                                0x05, 0x63, 0xC1,
                                            ))),
                                            underline: Some(kata_model::UnderlineStyle::Single),
                                            ..RunProps::default()
                                        },
                                    },
                                    DocOp::SetHyperlink {
                                        para: sel.head.paragraph,
                                        id: next_id,
                                        start: lo,
                                        end: hi,
                                        target: url.clone(),
                                        tooltip: Some(url.clone()),
                                    },
                                ],
                            ));
                        } else {
                            let head = sel.head;
                            let end = head.byte_offset + url.len();
                            let next_sel = Selection::caret(DocPos::body(head.paragraph, end));
                            self.commit_tx(
                                Transaction::new(
                                    "Insert Hyperlink",
                                    vec![
                                        DocOp::InsertText {
                                            para: head.paragraph,
                                            offset: head.byte_offset,
                                            text: url.clone(),
                                            props: RunProps {
                                                color: Some(ColorValue::Rgb(Color::rgb(
                                                    0x05, 0x63, 0xC1,
                                                ))),
                                                underline: Some(kata_model::UnderlineStyle::Single),
                                                ..RunProps::default()
                                            },
                                        },
                                        DocOp::SetHyperlink {
                                            para: head.paragraph,
                                            id: next_id,
                                            start: head.byte_offset,
                                            end,
                                            target: url.clone(),
                                            tooltip: Some(url.clone()),
                                        },
                                    ],
                                )
                                .with_selections(sel, next_sel),
                            );
                        }
                        self.status_message = Some(format!("Added hyperlink: {url}"));
                    }
                    InlineModalKind::ObjectWidth | InlineModalKind::ObjectHeight => {
                        if let Some(side) = parse_length(&text) {
                            let is_width = kind == InlineModalKind::ObjectWidth;
                            self.set_selected_object_side(side, is_width);
                        } else {
                            self.status_message =
                                Some(format!("\"{}\" is not a size", text.trim()));
                        }
                    }
                    InlineModalKind::ObjectRotation => {
                        if let Some(degrees) = parse_degrees(&text) {
                            self.set_selected_object_rotation(degrees);
                        } else {
                            self.status_message =
                                Some(format!("\"{}\" is not an angle", text.trim()));
                        }
                    }
                    InlineModalKind::Word(_) => {}
                }
            }
            WidgetAction::ApplyDesignTheme(name) => {
                let mut theme = self.doc.theme.clone();
                match name {
                    "Office" => {
                        theme.colors.accent1 = Color::rgb(0x18, 0x5A, 0xBD);
                        theme.fonts.major_latin = "Liberation Sans".into();
                        theme.fonts.minor_latin = "Liberation Sans".into();
                    }
                    "Classic" => {
                        theme.colors.accent1 = Color::rgb(0x2F, 0x54, 0x96);
                        theme.fonts.major_latin = "Liberation Serif".into();
                        theme.fonts.minor_latin = "Liberation Serif".into();
                    }
                    "Slate" => {
                        theme.colors.accent1 = Color::rgb(0x33, 0x4E, 0x68);
                        theme.fonts.major_latin = "Liberation Sans".into();
                        theme.fonts.minor_latin = "Liberation Serif".into();
                    }
                    _ => {
                        theme.colors.accent1 = Color::rgb(0x8C, 0x3B, 0x2B);
                        theme.fonts.major_latin = "Liberation Serif".into();
                        theme.fonts.minor_latin = "Liberation Sans".into();
                    }
                }
                self.commit_tx(Transaction::new(
                    "Apply Design Theme",
                    vec![DocOp::SetTheme { theme }],
                ));
                self.status_message = Some(format!("Applied {name} theme"));
            }
            WidgetAction::SetWatermark(wm) => {
                self.edit_all_sections("Set Watermark", |props| {
                    props.watermark.clone_from(&wm);
                });
            }
            WidgetAction::SetPageBorders(enabled) => {
                self.edit_all_sections("Toggle Page Borders", |props| {
                    let spec = enabled.then_some(BorderSpec {
                        style: BorderStyle::Single,
                        width: kata_primitives::EighthPt(12),
                        color: ColorValue::Rgb(Color::rgb(0x18, 0x5A, 0xBD)),
                        space_pt: 24,
                    });
                    props.page_borders.top.clone_from(&spec);
                    props.page_borders.bottom.clone_from(&spec);
                    props.page_borders.left.clone_from(&spec);
                    props.page_borders.right = spec;
                });
            }
            WidgetAction::SetMargins(tw) => {
                self.edit_section("Set Page Margins", |props| {
                    props.margin_top = tw;
                    props.margin_bottom = tw;
                    props.margin_left = tw;
                    props.margin_right = tw;
                });
            }
            WidgetAction::ToggleOrientation => {
                self.edit_section("Toggle Orientation", |props| {
                    std::mem::swap(&mut props.page_width, &mut props.page_height);
                    props.orientation = if props.orientation == Orientation::Portrait {
                        Orientation::Landscape
                    } else {
                        Orientation::Portrait
                    };
                });
            }
            WidgetAction::SetPaperSize { width, height } => {
                self.edit_section("Set Paper Size", |props| {
                    if props.orientation == Orientation::Landscape {
                        props.page_width = height;
                        props.page_height = width;
                    } else {
                        props.page_width = width;
                        props.page_height = height;
                    }
                });
            }
            WidgetAction::SetColumns(cols) => {
                self.edit_section("Set Columns", |props| {
                    props.columns = u16::from(cols.clamp(1, 3));
                    props.column_separator = cols > 1;
                });
            }
            WidgetAction::SpaceBeforeDelta(delta) => {
                self.edit_paragraphs("Spacing Before", |props| {
                    let cur = props.space_before.unwrap_or(Twip::ZERO);
                    props.space_before = Some((cur + delta).max_zero());
                });
            }
            WidgetAction::SpaceAfterDelta(delta) => {
                self.edit_paragraphs("Spacing After", |props| {
                    let cur = props.space_after.unwrap_or(Twip(160));
                    props.space_after = Some((cur + delta).max_zero());
                });
            }
            WidgetAction::ToggleSpellcheck => {
                self.spellcheck_enabled = !self.spellcheck_enabled;
                self.refresh_spellcheck();
            }
            WidgetAction::Pane(action) => self.pane_action(*action),
            WidgetAction::ToggleCommentsPane => {
                self.show_comments_pane = !self.show_comments_pane;
                self.side_pane = None;
            }
            WidgetAction::ResolveComment(cid) => {
                if let Some(mut cm) = self.doc.comments.get(&cid).cloned() {
                    cm.resolved = !cm.resolved;
                    self.commit_tx(Transaction::new(
                        "Toggle Comment Resolved",
                        vec![DocOp::UpsertComment { comment: cm }],
                    ));
                }
            }
            WidgetAction::DeleteComment(cid) => self.remove_comments(&[cid]),
            WidgetAction::ToggleRuler => self.show_ruler = !self.show_ruler,
            WidgetAction::ToggleNavigationPane => {
                self.show_navigation_pane = !self.show_navigation_pane;
            }
            WidgetAction::SetTheme(th) => self.use_theme_look(th),
            WidgetAction::CycleTheme => {
                self.use_theme_look(match self.theme {
                    UiTheme::Light => UiTheme::Dark,
                    UiTheme::Dark => UiTheme::DarkPage,
                    UiTheme::DarkPage => UiTheme::HighContrast,
                    UiTheme::HighContrast => UiTheme::Light,
                });
            }
            WidgetAction::SetViewMode(vm) => self.set_view(vm),
            WidgetAction::SetZoom(z) => self.zoom_percent = z.clamp(50, 250),
            WidgetAction::ZoomDelta(d) => {
                let next = (i32::from(self.zoom_percent) + i32::from(d)).clamp(50, 250) as u16;
                self.zoom_percent = next;
            }
            WidgetAction::ZoomFitWidth => self.zoom_to_width(),
            WidgetAction::JumpToHeading(pid) => {
                self.doc.selection = Selection::caret(DocPos::body(pid, 0));
                self.pending_run_props = None;
                self.ensure_caret_visible();
            }
            WidgetAction::TableInsertRowBelow => self.insert_table_rows(true),
            WidgetAction::TableInsertRowAbove => self.insert_table_rows(false),
            WidgetAction::TableDeleteRow => self.delete_cells(DeleteCells::Rows),
            WidgetAction::TableDeleteCol => self.delete_cells(DeleteCells::Columns),
            WidgetAction::TableShadeCell(color) => {
                self.shade_cells(color.map(ColorValue::Rgb).as_ref());
            }
            WidgetAction::TableSelectColumn { table_id, col } => {
                self.select_table_column(table_id, col);
            }
            WidgetAction::TableSelectRow { table_id, row } => self.select_table_row(table_id, row),
            WidgetAction::OpenFind { with_replace } => {
                self.find_open = true;
                self.find_replace_mode = with_replace;
                self.find_focus_replace = false;
                self.refresh_find_matches();
            }
            WidgetAction::CloseFind => {
                self.find_open = false;
                self.find_matches.clear();
            }
            WidgetAction::FocusFindInput => self.find_focus_replace = false,
            WidgetAction::FocusReplaceInput => self.find_focus_replace = true,
            WidgetAction::FindNext => {
                if !self.find_matches.is_empty() {
                    self.find_active_idx = (self.find_active_idx + 1) % self.find_matches.len();
                    self.select_active_find_match();
                }
            }
            WidgetAction::FindPrev => {
                if !self.find_matches.is_empty() {
                    self.find_active_idx = if self.find_active_idx == 0 {
                        self.find_matches.len() - 1
                    } else {
                        self.find_active_idx - 1
                    };
                    self.select_active_find_match();
                }
            }
            WidgetAction::FindReplaceOne => {
                if let Some(m) = self.find_matches.get(self.find_active_idx).cloned() {
                    let rpr = self
                        .doc
                        .paragraph(m.paragraph)
                        .map(|p| p.run_props_at(m.start))
                        .unwrap_or_default();
                    let rep = self.replace_query.clone();
                    let after = Selection::caret(DocPos::body(m.paragraph, m.start + rep.len()));
                    self.commit_tx(
                        Transaction::new(
                            "Replace Match",
                            vec![
                                DocOp::DeleteRange {
                                    para: m.paragraph,
                                    start: m.start,
                                    end: m.end,
                                },
                                DocOp::InsertText {
                                    para: m.paragraph,
                                    offset: m.start,
                                    text: rep,
                                    props: rpr,
                                },
                            ],
                        )
                        .with_selections(self.doc.selection, after),
                    );
                    self.refresh_find_matches();
                }
            }
            WidgetAction::FindReplaceAll => {
                if !self.find_query.is_empty() {
                    let opts = FindOptions {
                        case_sensitive: self.find_match_case,
                        use_wildcards: self.find_wildcards,
                        ..FindOptions::default()
                    };
                    if let Ok(n) = replace_all(
                        &mut self.doc,
                        &self.find_query,
                        Some(&self.replace_query),
                        &opts,
                        None,
                    ) {
                        self.edited();
                        self.refresh_find_matches();
                        self.status_message = Some(format!("Replaced {n} occurrence(s)"));
                    }
                }
            }
            WidgetAction::ToggleFindCase => {
                self.find_match_case = !self.find_match_case;
                self.refresh_find_matches();
            }
            WidgetAction::ToggleFindWildcards => {
                self.find_wildcards = !self.find_wildcards;
                self.refresh_find_matches();
            }
            WidgetAction::RulerFirstLineHandle => {
                self.drag_mode = DragMode::RulerFirstLine { last_x: click_x };
            }
            WidgetAction::RulerLeftIndentHandle => {
                self.drag_mode = DragMode::RulerLeftIndent { last_x: click_x };
            }
            WidgetAction::RulerTrackClick(body_left_px) => {
                let dpi = self.effective_dpi();
                let pos_tw = Twip::from_px_f32((click_x - body_left_px).max(0.0), dpi);
                self.handle_event(crate::controller::UiEvent::RulerAddTabStop {
                    position: pos_tw,
                    alignment: kata_model::TabAlignment::Left,
                });
                self.status_message = Some(format!(
                    "Added tab stop at {:.2}\"",
                    pos_tw.0 as f32 / 1440.0
                ));
            }
            WidgetAction::ScrollbarTrackClick(canvas_top) => {
                self.drag_mode = DragMode::Scrollbar { canvas_top };
                self.update_scroll_from_pointer_y(click_y, canvas_top);
            }
            WidgetAction::NavTab(tab) => {
                self.nav_tab = tab;
                self.nav_scroll = 0.0;
            }
            WidgetAction::GoToPage(page) => self.go_to_page(page),
            WidgetAction::GoToMatch(n) => self.go_to_match(n),
            WidgetAction::TurnRibbon(by) => self.turn_ribbon(by as f32 * 240.0),
            WidgetAction::SideScrollClick => {
                self.drag_mode = DragMode::SideScroll;
                self.update_scroll_from_pointer_x(click_x);
            }
            WidgetAction::SplitBar => {
                if self.clicks == 2 {
                    self.end_split();
                } else {
                    self.drag_mode = DragMode::SplitBar;
                }
            }
            WidgetAction::RulerMargin(side) => {
                self.margin_grab = self.grab_of_margin(side, click_x, click_y);
                self.drag_mode = DragMode::Margin(side);
            }
            WidgetAction::ZoomSliderClick(slider_x) => {
                self.drag_mode = DragMode::ZoomSlider { slider_x };
                self.update_zoom_from_slider_x(click_x, slider_x);
            }
            WidgetAction::OpenCommandPalette => {
                self.command_palette_open = !self.command_palette_open;
                self.command_palette_query.clear();
                self.command_palette_idx = 0;
                self.menu_scroll = 0;
            }
            WidgetAction::CloseCommandPalette => {
                self.command_palette_open = false;
                self.command_palette_query.clear();
            }
            WidgetAction::ExecutePaletteCommand(idx) => {
                let items = filtered_palette_commands(&self.command_palette_query);
                self.command_palette_open = false;
                self.command_palette_query.clear();
                if let Some(entry) = items.into_iter().nth(idx) {
                    self.dispatch_widget_action(entry.action, click_x, click_y);
                }
            }
            WidgetAction::OpenModalDialog(dlg) => {
                self.modal_dialog = Some(dlg);
                self.menu_scroll = 0;
                self.show_mini_toolbar = false;
                if matches!(dlg, ModalDialogKind::GoTo | ModalDialogKind::Bookmark) {
                    self.dialog_text_input.clear();
                }
            }
            WidgetAction::CloseModalDialog => self.close_modal_dialog(),
            WidgetAction::CloseContextMenu => {
                self.context_menu = None;
            }
            WidgetAction::ApplySpellSuggestion {
                para,
                start,
                end,
                replacement,
            } => {
                let props = self
                    .doc
                    .paragraph(para)
                    .map(|p| p.run_props_at(start))
                    .unwrap_or_default();
                let next_sel = Selection::caret(DocPos::body(para, start + replacement.len()));
                self.commit_tx(
                    Transaction::new(
                        "Spell Correction",
                        vec![
                            DocOp::DeleteRange { para, start, end },
                            DocOp::InsertText {
                                para,
                                offset: start,
                                text: replacement.clone(),
                                props,
                            },
                        ],
                    )
                    .with_selections(self.doc.selection, next_sel),
                );
                self.status_message = Some(format!("Replaced with \"{replacement}\""));
            }
            WidgetAction::AddWordToDictionary(word) => {
                self.learn_word(&word);
                self.status_message = Some(format!("Added \"{word}\" to dictionary"));
            }
            WidgetAction::ToggleAllCaps => {
                self.toggle_run_format(|cur, delta| {
                    delta.all_caps = if cur.all_caps {
                        ToggleProp::ForceOff
                    } else {
                        ToggleProp::ToggleOn
                    };
                });
            }
            WidgetAction::ToggleKeepWithNext => {
                let para = self.doc.selection.head.paragraph;
                let cur = self
                    .doc
                    .resolve_paragraph_props(para)
                    .is_some_and(|rp| rp.keep_next);
                self.edit_paragraphs("Keep With Next", |props| {
                    props.keep_next = Some(!cur);
                });
            }
            WidgetAction::ToggleKeepTogether => {
                let para = self.doc.selection.head.paragraph;
                let cur = self
                    .doc
                    .resolve_paragraph_props(para)
                    .is_some_and(|rp| rp.keep_lines);
                self.edit_paragraphs("Keep Lines Together", |props| {
                    props.keep_lines = Some(!cur);
                });
            }
            WidgetAction::ToggleWidowControl => {
                let para = self.doc.selection.head.paragraph;
                let cur = self
                    .doc
                    .resolve_paragraph_props(para)
                    .is_none_or(|rp| rp.widow_control);
                self.edit_paragraphs("Widow/Orphan Control", |props| {
                    props.widow_control = Some(!cur);
                });
            }
            WidgetAction::TogglePageBreakBefore => {
                let para = self.doc.selection.head.paragraph;
                let cur = self
                    .doc
                    .resolve_paragraph_props(para)
                    .is_some_and(|rp| rp.page_break_before);
                self.edit_paragraphs("Page Break Before", |props| {
                    props.page_break_before = Some(!cur);
                });
            }
            WidgetAction::RightIndentDelta(delta) => {
                self.edit_paragraphs("Right Indent", |props| {
                    let cur = props.indent_right.unwrap_or(Twip::ZERO);
                    props.indent_right = Some((cur + delta).max_zero());
                });
            }
            WidgetAction::FirstLineIndentDelta(delta) => {
                self.edit_paragraphs("First-Line Indent", |props| {
                    let cur = props.first_line_indent.unwrap_or(Twip::ZERO);
                    props.first_line_indent = Some(cur + delta);
                });
            }
            WidgetAction::MarginDelta { side, delta } => {
                self.edit_section("Adjust Page Margin", |props| {
                    let clamp_margin = |m: Twip| Twip((m.0 + delta.0).clamp(360, 4320));
                    match side {
                        0 => props.margin_top = clamp_margin(props.margin_top),
                        1 => props.margin_bottom = clamp_margin(props.margin_bottom),
                        2 => props.margin_left = clamp_margin(props.margin_left),
                        _ => props.margin_right = clamp_margin(props.margin_right),
                    }
                });
            }
            WidgetAction::MailInsertField(name) => self.insert_merge_field(&name),
            // =========================================================================
            // BUILT-IN FILE BROWSER DIALOG (Open / Save As / Insert Picture / Mail Data)
            // =========================================================================
            WidgetAction::FileBrowserNavigate(dir) => {
                if let Some(fb) = &mut self.file_browser {
                    fb.navigate_to(dir);
                }
            }
            WidgetAction::FileBrowserUp => {
                if let Some(fb) = &mut self.file_browser {
                    fb.navigate_up();
                }
            }
            WidgetAction::FileBrowserBack => {
                if let Some(fb) = &mut self.file_browser {
                    fb.navigate_back();
                }
            }
            WidgetAction::FileBrowserForward => {
                if let Some(fb) = &mut self.file_browser {
                    fb.navigate_forward();
                }
            }
            WidgetAction::FileBrowserSort(sort) => {
                if let Some(fb) = &mut self.file_browser {
                    fb.sort_by(sort);
                }
            }
            WidgetAction::FileBrowserToggleTypes => {
                if let Some(fb) = &mut self.file_browser {
                    fb.types_open = !fb.types_open;
                    fb.new_folder = None;
                }
            }
            WidgetAction::FileBrowserSetFormat(ext) => {
                if let Some(fb) = &mut self.file_browser {
                    fb.set_format(&ext);
                }
            }
            WidgetAction::FileBrowserNewFolder => {
                if let Some(fb) = &mut self.file_browser {
                    fb.start_new_folder();
                }
            }
            WidgetAction::FileBrowserTrack { top, height } => {
                self.drag_file_list(click_y, top, height);
            }
            WidgetAction::FileBrowserClickEntry(n) => {
                let (clicks, rows) = (self.clicks, self.browser_rows());
                if let Some(fb) = &mut self.file_browser
                    && fb.click_entry(n, clicks, rows)
                {
                    self.confirm_file_browser();
                }
            }
            WidgetAction::OpenForm(kind) => self.open_form(kind),
            WidgetAction::Form(action) => self.form_action(*action),
            WidgetAction::FileBrowserCancel => self.cancel_file_browser(),
            WidgetAction::FileBrowserConfirm => self.confirm_file_browser(),
            WidgetAction::FileBrowserReplace(yes) => self.answer_replace(yes),
            WidgetAction::UnlockFile => self.unlock_file(),
            // =========================================================================
            // GROUP 1: HOME POWER TOOLS (Format Painter, Change Case, Borders, Sort)
            // =========================================================================
            WidgetAction::FormatPainterClick => {
                let rpr = self.capture_current_run_props();
                self.format_painter = match self.format_painter {
                    FormatPainterState::Inactive => {
                        self.status_message =
                            Some("Format Painter active: drag-select text to apply".into());
                        FormatPainterState::Single(rpr)
                    }
                    FormatPainterState::Single(_) => {
                        self.status_message =
                            Some("Format Painter LOCKED (sticky): Esc to exit".into());
                        FormatPainterState::Sticky(rpr)
                    }
                    FormatPainterState::Sticky(_) => {
                        self.status_message = Some("Format Painter off".into());
                        FormatPainterState::Inactive
                    }
                };
            }
            WidgetAction::FormatPainterStickyToggle => {
                let rpr = self.capture_current_run_props();
                self.format_painter = FormatPainterState::Sticky(rpr);
            }
            WidgetAction::ChangeCase(mode) => {
                self.apply_change_case(mode);
            }
            WidgetAction::SetParagraphBorder(preset) => {
                self.apply_paragraph_border(preset);
            }
            WidgetAction::SetBorderDialogStyle(st) => {
                self.border_dialog_style = st;
            }
            WidgetAction::SetBorderDialogColor(col) => {
                self.border_dialog_color = col;
            }
            WidgetAction::SetParaShadingDirect(col) => {
                self.edit_paragraphs("Paragraph Shading", |props| {
                    props.shading = col.map(ColorValue::Rgb);
                });
            }
            WidgetAction::SortParagraphs { ascending } => {
                let result = self.sort_paragraphs_by(0, |a, b| {
                    let order = a.to_lowercase().cmp(&b.to_lowercase());
                    if ascending { order } else { order.reverse() }
                });
                if let Err(why) = result {
                    self.say(why);
                }
            }
            // =========================================================================
            // GROUP 2: GO TO, TABS, BOOKMARK, SYMBOL, MODIFY STYLE, WATERMARK, SAVE CHANGES
            // =========================================================================
            WidgetAction::GoToSubmitPage => {
                if let Ok(page_num) = self.dialog_text_input.trim().parse::<usize>()
                    && page_num >= 1
                    && let Some(page) = self.print_pages().pages.get(page_num - 1)
                    && let Some(first_line) = page.lines.first()
                {
                    self.doc.selection = Selection::caret(DocPos::body(first_line.line.para_id, 0));
                    self.modal_dialog = None;
                    self.ensure_caret_visible();
                    self.status_message = Some(format!("Jumped to Page {page_num}"));
                }
            }
            WidgetAction::GoToSubmitParagraph => {
                let ids = self.doc.ordered_paragraph_ids();
                if let Ok(num) = self.dialog_text_input.trim().parse::<usize>()
                    && num >= 1
                    && let Some(&pid) = ids.get(num - 1)
                {
                    self.doc.selection = Selection::caret(DocPos::body(pid, 0));
                    self.modal_dialog = None;
                    self.ensure_caret_visible();
                    self.status_message = Some(format!("Jumped to Paragraph {num}"));
                }
            }
            WidgetAction::BookmarkAdd => {
                let name = self.dialog_text_input.trim().replace(' ', "_");
                if !name.is_empty() {
                    let next_id = self.doc.bookmarks.keys().next_back().copied().unwrap_or(0) + 1;
                    let sel = self.doc.selection;
                    self.commit_tx(Transaction::new(
                        "Add Bookmark",
                        vec![DocOp::UpsertBookmark {
                            bookmark: BookmarkSpan {
                                editors: None,
                                control: None,
                                id: next_id,
                                name: name.clone(),
                                start_para: sel.anchor.paragraph,
                                start_offset: sel.anchor.byte_offset,
                                end_para: sel.head.paragraph,
                                end_offset: sel.head.byte_offset,
                            },
                        }],
                    ));
                    self.dialog_text_input.clear();
                    self.status_message = Some(format!("Added bookmark \"{name}\""));
                }
            }
            WidgetAction::BookmarkGoTo(id) => {
                if let Some(bm) = self.doc.bookmarks.get(&id).cloned() {
                    self.doc.selection = Selection {
                        anchor: DocPos::body(bm.start_para, bm.start_offset),
                        head: DocPos::body(bm.end_para, bm.end_offset),
                    };
                    self.modal_dialog = None;
                    self.ensure_caret_visible();
                    self.status_message = Some(format!("Jumped to bookmark \"{}\"", bm.name));
                }
            }
            WidgetAction::BookmarkDelete(id) => {
                self.commit_tx(Transaction::new(
                    "Remove Bookmark",
                    vec![DocOp::RemoveBookmark { id }],
                ));
            }
            WidgetAction::InsertSymbol(sym) if self.equation().is_some() => {
                self.insert_in_equation("Insert Symbol", &kata_model::MathExpr::text(sym));
            }
            WidgetAction::InsertSymbol(sym) => {
                let sel = self.doc.selection;
                let (mut ops, para, off) = self.delete_selection_ops(sel);
                let props = self
                    .doc
                    .paragraph(para)
                    .map(|p| p.run_props_at(off))
                    .unwrap_or_default();
                let next_sel = Selection::caret(DocPos::body(para, off + sym.len()));
                ops.push(DocOp::InsertText {
                    para,
                    offset: off,
                    text: sym.clone(),
                    props,
                });
                self.commit_tx(
                    Transaction::new("Insert Symbol", ops).with_selections(sel, next_sel),
                );
                self.status_message = Some(format!("Inserted symbol {sym}"));
            }
            WidgetAction::CloseWindow => {
                self.backstage_open = false;
                self.run_window_command(WindowCommand::Close);
            }
            WidgetAction::SaveChangesConfirmSave => {
                self.modal_dialog = None;
                if let Some(path) = self.current_file.clone() {
                    let saved = self.save_file_path(&path);
                    let pending = self.pending_confirm.take();
                    if let Some(pending) = pending.filter(|_| saved) {
                        self.execute_pending_confirm(pending);
                    }
                } else {
                    self.dispatch_widget_action(WidgetAction::FileSaveAsDialog, click_x, click_y);
                }
            }
            WidgetAction::SaveChangesDiscard => {
                self.modal_dialog = None;
                self.dirty_since_save = false;
                if let Some(pending) = self.pending_confirm.take() {
                    self.execute_pending_confirm(pending);
                }
            }
            WidgetAction::SaveChangesCancel => {
                self.modal_dialog = None;
                self.pending_confirm = None;
            }
            // =========================================================================
            // GROUP 3: SPLIT TABLE DESIGN/LAYOUT, PICTURE FORMAT, HEADER/FOOTER, EQUATION
            // =========================================================================
            WidgetAction::TableToggleHeaderRow => {
                if let Some((tid, _, _)) =
                    self.find_containing_table(self.doc.selection.head.paragraph)
                {
                    self.edit_table("Header Row", tid, |tbl| tbl.first_row = !tbl.first_row);
                }
            }
            WidgetAction::TableToggleBandedRows => {
                if let Some((tid, _, _)) =
                    self.find_containing_table(self.doc.selection.head.paragraph)
                {
                    self.edit_table("Banded Rows", tid, |tbl| tbl.band_rows = !tbl.band_rows);
                }
            }
            WidgetAction::TableSetCellVAlign(va) => self.align_cells(va),
            WidgetAction::TableInsertColLeft => self.insert_table_columns(false),
            WidgetAction::TableInsertColRight => self.insert_table_columns(true),
            WidgetAction::TableInsertSumFormula => {
                let head = self.doc.selection.head;
                let item = InlineKind::Field {
                    code: "=SUM(ABOVE)".into(),
                    cached_result: "0".into(),
                    flags: kata_model::FieldFlags::default(),
                };
                let adv = item.logical_len();
                let next_sel =
                    Selection::caret(DocPos::body(head.paragraph, head.byte_offset + adv));
                self.commit_tx(
                    Transaction::new(
                        "Insert Table SUM Formula",
                        vec![DocOp::InsertInline {
                            para: head.paragraph,
                            offset: head.byte_offset,
                            item,
                            props: RunProps::default(),
                        }],
                    )
                    .with_selections(self.doc.selection, next_sel),
                );
                self.refresh_fields();
            }
            WidgetAction::ObjectSelect(frame) => {
                self.context_menu = None;
                self.active_popover = None;
                self.show_mini_toolbar = false;
                self.press_object(frame.object, click_x, click_y);
            }
            WidgetAction::ObjectResize { object, handle, .. } => {
                self.begin_object_drag(object, DragKind::Resize(handle), click_x, click_y);
            }
            WidgetAction::ObjectCrop { object, handle, .. } => {
                self.begin_crop_drag(object, handle, click_x, click_y);
            }
            WidgetAction::ShapeHandle { id, handle } => {
                let shape = self.doc.floats.get(&id).and_then(|f| f.shape());
                if let Some(shape) = shape {
                    self.handle_drag = Some(crate::shape_edit::HandleDrag {
                        id,
                        handle,
                        before: shape.geometry.clone(),
                    });
                    self.drag_mode = DragMode::ShapeHandle;
                }
            }
            WidgetAction::ObjectRotate(object) => {
                self.begin_object_drag(object, DragKind::Rotate, click_x, click_y);
            }
            WidgetAction::ObjectSetWrap(wrap) => self.set_selected_object_wrap(wrap),
            WidgetAction::ObjectScale(percent) => {
                self.scale_selected_object(f64::from(percent) / 100.0);
            }
            WidgetAction::ObjectRotateBy(degrees) => {
                self.rotate_selected_object(f64::from(degrees));
            }
            WidgetAction::ObjectFlip { horizontal } => self.flip_selected_object(horizontal),
            WidgetAction::ObjectReset => self.reset_selected_picture(),
            WidgetAction::ObjectDelete => self.delete_selected_object(),
            WidgetAction::HeaderFooterToggleDiffFirst => {
                self.edit_section("Different First Page", |props| {
                    props.different_first_page = !props.different_first_page;
                });
                self.follow_margin_text();
            }
            WidgetAction::HeaderFooterToggleDiffOddEven => {
                let on = self.doc.sections[self.current_section()]
                    .props
                    .different_odd_even;
                self.edit_all_sections("Different Odd & Even Pages", |props| {
                    props.different_odd_even = !on;
                });
                self.follow_margin_text();
            }
            WidgetAction::HeaderFooterInsertDate => self.insert_date(),
            WidgetAction::HeaderFooterClose => {
                self.close_margin_text();
                self.active_tab = RibbonTab::Home;
            }
            WidgetAction::FontDownloadOne(id) => {
                if let Some(entry) = kata_layout::catalog_font_by_id(&id) {
                    self.spawn_catalog_font_download(entry);
                }
            }
            WidgetAction::FontDownloadDefaultPack => {
                let mut started = 0_usize;
                for entry in kata_layout::FONT_CATALOG {
                    if entry.in_default_pack
                        && !self.fonts().has_family(entry.family)
                        && !self.fonts_downloading.contains(entry.id)
                    {
                        self.spawn_catalog_font_download(entry);
                        started += 1;
                    }
                }
                if started == 0 {
                    self.status_message =
                        Some("Default Global Font Pack is already installed!".into());
                } else {
                    self.status_message = Some(format!(
                        "Downloading {started} open-source global font(s)..."
                    ));
                }
            }
            WidgetAction::ScrollPopup(step) => self.scroll_popup(step),
            WidgetAction::FontManagerFilter(f) => {
                self.font_manager_filter = f;
                self.menu_scroll = 0;
            }
        }
    }

    pub fn refresh_find_matches(&mut self) {
        if self.find_query.is_empty() {
            self.find_matches.clear();
            self.find_active_idx = 0;
            return;
        }
        let opts = FindOptions {
            case_sensitive: self.find_match_case,
            use_wildcards: self.find_wildcards,
            ..FindOptions::default()
        };
        self.find_matches =
            find_all_with_options(&self.doc, &self.find_query, &opts).unwrap_or_default();
        if self.find_active_idx >= self.find_matches.len() {
            self.find_active_idx = 0;
        }
        self.select_active_find_match();
    }

    pub(crate) fn select_active_find_match(&mut self) {
        if let Some(m) = self.find_matches.get(self.find_active_idx) {
            self.doc.selection = Selection {
                anchor: DocPos::body(m.paragraph, m.start),
                head: DocPos::body(m.paragraph, m.end),
            };
            self.ensure_caret_visible();
        }
    }

    pub fn refresh_spellcheck(&mut self) {
        if !self.spellcheck_enabled {
            self.spell_issues.clear();
            return;
        }
        let caret = self.doc.selection.is_collapsed().then_some((
            self.doc.selection.head.paragraph,
            self.doc.selection.head.byte_offset,
        ));
        self.spell_issues = self.spell_checker.check_document_fast(&self.doc, caret);
    }

    pub(crate) fn toggle_list_by_id(&mut self, num_id: u32) {
        let first = self.selected_paragraphs()[0];
        let props = self.doc.paragraph(first).map(|p| &p.props);
        let on = props.is_some_and(|p| p.list_ref.is_some_and(|l| l.num_id == num_id));
        self.edit_paragraphs("Toggle List", |props| {
            let ilvl = props.list_ref.map_or(0, |l| l.ilvl);
            props.list_ref = (!on).then_some(ListRef { num_id, ilvl });
        });
    }

    pub(crate) fn close_modal_dialog(&mut self) {
        match self.modal_dialog.take() {
            Some(ModalDialogKind::SaveChanges) => self.pending_confirm = None,
            Some(ModalDialogKind::FilePassword) => {
                self.locked_file = None;
                self.dialog_text_input.clear();
            }
            _ => {}
        }
    }

    pub fn request_close_window(&mut self) -> bool {
        if self.dirty_since_save {
            self.ask_to_save(PendingConfirmAction::CloseWindow);
            false
        } else {
            self.should_exit = true;
            true
        }
    }

    fn load_new_template_now(&mut self, kind: crate::templates::StarterTemplate) {
        let mut doc = build_template_document(kind);
        self.settings.apply_to(&mut doc);
        self.replace_document(doc);
        self.current_file = None;
        self.suggested_file = None;
        self.dirty_since_save = false;
        self.pending_run_props = None;
        self.scroll_y_px = 0.0;
        self.backstage_open = false;
        self.status_message = Some("Created new document".into());
        self.relayout();
    }

    pub(crate) fn execute_pending_confirm(&mut self, pending: PendingConfirmAction) {
        match pending {
            PendingConfirmAction::CloseWindow => self.should_exit = true,
            PendingConfirmAction::CloseDocument => {
                self.load_new_template_now(crate::templates::StarterTemplate::Blank);
                self.say("Closed the document");
            }
            PendingConfirmAction::NewTemplate(kind) => self.load_new_template_now(kind),
            PendingConfirmAction::Open(path) => {
                self.open_file_path(&path);
            }
            PendingConfirmAction::UseTemplate(path) => self.new_from_template(path),
        }
    }

    pub(crate) fn capture_current_run_props(&self) -> RunProps {
        crate::forms::plain_props(&self.active_resolved_run_props())
    }

    /// Changes capital letters and leaves formatting, pictures and fields alone.
    fn apply_change_case(&mut self, mode: CaseTransform) {
        let sel = self.doc.selection;
        let paras = self.selected_paragraphs();
        let reversed = paras.first() == Some(&sel.head.paragraph);
        let (first, last) = if paras.len() > 1 && !reversed {
            (sel.anchor, sel.head)
        } else if paras.len() > 1 || sel.head.byte_offset < sel.anchor.byte_offset {
            (sel.head, sel.anchor)
        } else {
            (sel.anchor, sel.head)
        };
        let mut ops = Vec::new();
        let mut ends = Vec::new();
        for para in paras {
            let Some(p) = self.doc.paragraph(para) else {
                continue;
            };
            let len = p.logical_len();
            let (lo, hi) = if sel.is_collapsed() {
                (0, len)
            } else {
                (
                    if para == first.paragraph {
                        first.byte_offset
                    } else {
                        0
                    },
                    if para == last.paragraph {
                        last.byte_offset
                    } else {
                        len
                    },
                )
            };
            let mut start_of_unit = true;
            let mut changes = Vec::new();
            let mut at = 0;
            let mut end = hi;
            for run in &p.runs {
                let from = lo.max(at) - at;
                let to = hi.min(at + run.logical_len()).saturating_sub(at);
                if let InlineKind::Text(text) = &run.content
                    && let Some(old) = text.get(from..to.max(from))
                {
                    let new = change_case(old, mode, &mut start_of_unit);
                    if new != old {
                        end = end + new.len() - old.len();
                        changes.push((at + from, at + to, new, run.props.clone()));
                    }
                } else if run.logical_len() > 0 {
                    start_of_unit = mode == CaseTransform::CapitalizeWords;
                }
                at += run.logical_len();
            }
            // From the end, so that earlier positions stay right.
            for (start, end, text, props) in changes.into_iter().rev() {
                ops.push(DocOp::DeleteRange { para, start, end });
                ops.push(DocOp::InsertText {
                    para,
                    offset: start,
                    text,
                    props,
                });
            }
            ends.push((para, end));
        }
        if ops.is_empty() {
            return;
        }
        let after = match ends.last() {
            Some(&(para, end)) if !sel.is_collapsed() => Selection {
                anchor: first,
                head: DocPos::body(para, end),
            },
            _ => sel,
        };
        self.commit_tx(Transaction::new("Change Case", ops).with_selections(sel, after));
    }

    fn apply_paragraph_border(&mut self, preset: BorderPreset) {
        let spec = BorderSpec {
            style: self.border_dialog_style,
            width: kata_primitives::EighthPt(12),
            color: ColorValue::Rgb(self.border_dialog_color),
            space_pt: 4,
        };
        let borders = match preset {
            BorderPreset::None => None,
            BorderPreset::Bottom => Some(CellBorders {
                bottom: Some(spec),
                ..CellBorders::default()
            }),
            BorderPreset::Top => Some(CellBorders {
                top: Some(spec),
                ..CellBorders::default()
            }),
            BorderPreset::Left => Some(CellBorders {
                left: Some(spec),
                ..CellBorders::default()
            }),
            BorderPreset::Right => Some(CellBorders {
                right: Some(spec),
                ..CellBorders::default()
            }),
            BorderPreset::Box => Some(CellBorders {
                top: Some(spec.clone()),
                bottom: Some(spec.clone()),
                left: Some(spec.clone()),
                right: Some(spec),
            }),
        };
        self.edit_paragraphs("Paragraph Border", |props| {
            props.borders.clone_from(&borders);
        });
    }

    /// Sorts the selected paragraphs, or all of the section if only one is selected. Tables
    /// stay where they are.
    pub(crate) fn sort_paragraphs_by(
        &mut self,
        headers: usize,
        compare: impl Fn(&str, &str) -> std::cmp::Ordering,
    ) -> Result<(), String> {
        let Some((section_idx, mut run_indices)) = self.sort_range() else {
            return Err("Paragraphs in notes and headers cannot be sorted".into());
        };
        run_indices.drain(..headers.min(run_indices.len()));
        if run_indices.len() < 2 {
            return Err("There is nothing to sort".into());
        }
        let blocks = &self.doc.sections[section_idx].blocks;
        let mut pids: Vec<(kata_primitives::NodeId, String)> = run_indices
            .iter()
            .filter_map(|&i| match blocks[i] {
                Block::Paragraph(id) => Some((id, self.text_of_paragraph(id))),
                Block::Table(_) => None,
            })
            .collect();
        pids.sort_by(|a, b| compare(&a.1, &b.1));
        let pids: Vec<_> = pids.into_iter().map(|p| p.0).collect();
        // Bookmarks are dropped with the paragraph they are in, so they are set aside meanwhile.
        let bookmarks: Vec<_> = self
            .doc
            .bookmarks
            .values()
            .filter(|b| pids.contains(&b.start_para) || pids.contains(&b.end_para))
            .cloned()
            .collect();
        let mut ops: Vec<DocOp> = bookmarks
            .iter()
            .map(|b| DocOp::RemoveBookmark { id: b.id })
            .collect();
        let mut order = self.doc.sections[section_idx].blocks.clone();
        for (at, wanted) in run_indices.into_iter().zip(pids) {
            let from = order.iter().position(|b| *b == Block::Paragraph(wanted));
            let (Some(from), Block::Paragraph(current)) = (from, order[at]) else {
                continue;
            };
            let (Some(a), Some(b)) = (self.doc.paragraph(current), self.doc.paragraph(wanted))
            else {
                continue;
            };
            if from == at {
                continue;
            }
            // Swap the two, never leaving the section empty in between.
            let (a, b) = (a.clone(), b.clone());
            let delete = |block_idx| DocOp::DeleteParagraph {
                section_idx,
                block_idx,
            };
            let insert = |block_idx, paragraph| DocOp::InsertParagraph {
                section_idx,
                block_idx,
                paragraph,
            };
            ops.push(delete(at));
            if from > at + 1 {
                ops.push(delete(from - 1));
                ops.push(insert(at, b));
            }
            ops.push(insert(from, a));
            order.swap(at, from);
        }
        ops.extend(
            bookmarks
                .into_iter()
                .map(|bookmark| DocOp::UpsertBookmark { bookmark }),
        );
        self.commit_tx(Transaction::new("Sort Paragraphs", ops).untracked());
        self.say("Sorted");
        Ok(())
    }

    /// Spawns a non-blocking background thread to download & validate an open-source `CatalogFont`.
    pub fn spawn_catalog_font_download(&mut self, entry: &'static kata_layout::CatalogFont) {
        if self.fonts_downloading.contains(entry.id) {
            return;
        }
        self.fonts_downloading.insert(entry.id.to_string());
        self.status_message = Some(format!(
            "Downloading font {} ({})...",
            entry.family, entry.description
        ));
        let tx = self.font_tx.clone();
        let cache_dir = kata_layout::kata_font_cache_dir();
        std::thread::spawn(move || {
            let result = kata_layout::download_catalog_font(entry, &cache_dir).map(|(_, b)| b);
            let _ = tx.send(crate::controller::FontDownloadResult {
                id: entry.id.to_string(),
                family: entry.family.to_string(),
                bold: entry.bold,
                italic: entry.italic,
                result,
            });
        });
    }

    /// Polls completed background font downloads, registers them into `FontDatabase`, and
    /// immediately triggers a relayout so non-English text snaps into crisp typography!
    pub fn poll_font_downloads(&mut self) -> bool {
        let mut any_loaded = false;
        while let Ok(msg) = self.font_rx.try_recv() {
            self.fonts_downloading.remove(&msg.id);
            match msg.result {
                Ok(bytes) => {
                    if self
                        .layout_engine
                        .fonts_mut()
                        .register_font_bytes(&msg.family, msg.bold, msg.italic, bytes)
                        .is_some()
                    {
                        any_loaded = true;
                        self.status_message = Some(format!("Installed font: {}", msg.family));
                    }
                }
                Err(e) => {
                    self.status_message =
                        Some(format!("Font download failed ({}): {e}", msg.family));
                }
            }
        }
        if any_loaded {
            self.relayout();
        }
        any_loaded
    }

    /// When running in interactive desktop mode (`FontMode::SystemWithFallback`), scans the open
    /// document for missing non-Latin scripts (Arabic, Chinese, Japanese, Korean, Devanagari, Thai,
    /// Hebrew, etc.) and automatically downloads their open-source Noto fonts in the background!
    pub fn maybe_auto_download_missing_scripts(&mut self) {
        if self.fonts().mode() != kata_layout::FontMode::SystemWithFallback {
            return;
        }
        let scripts = kata_layout::detect_document_scripts(&self.doc);
        for sc in scripts {
            if !self.fonts().has_script_coverage(sc)
                && let Some(entry) = kata_layout::primary_catalog_font_for_script(sc)
            {
                self.spawn_catalog_font_download(entry);
            }
        }
    }
}

/// `start` carries over whether the next letter begins a sentence or word.
fn change_case(text: &str, mode: CaseTransform, start: &mut bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let upper = match mode {
            CaseTransform::Lower => false,
            CaseTransform::Upper => true,
            CaseTransform::Toggle => !c.is_uppercase(),
            CaseTransform::Sentence | CaseTransform::CapitalizeWords => *start,
        };
        if upper {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
        match mode {
            CaseTransform::CapitalizeWords => *start = c.is_whitespace(),
            _ if matches!(c, '.' | '!' | '?') => *start = true,
            _ if c.is_alphabetic() => *start = false,
            _ => {}
        }
    }
    out
}
