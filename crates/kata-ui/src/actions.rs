use kata_io::{mail_merge_combined, parse_csv_records};
use kata_model::{
    Block, BookmarkSpan, BorderSpec, BorderStyle, CellBorders, ColorValue, DocOp, DocPos,
    FloatContent, FloatingObject, FontRef, InlineKind, ListRef, MathExpr, Orientation, Paragraph,
    ParagraphProps, Run, RunProps, Selection, TabStop, TableAutoFit, TableCell, ToggleProp,
    Transaction, VerticalAlign, Watermark, WrapMode,
};
use kata_primitives::{Color, HalfPt, Twip};
use kata_review::{FindOptions, find_all_with_options, replace_all};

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

impl AppController {
    /// Dispatches any interactive Ribbon, Backstage, Ruler, Pane, Find, or Popover `WidgetAction`.
    pub fn dispatch_widget_action(&mut self, action: WidgetAction, click_x: f32, click_y: f32) {
        let edits = self.edits_made;
        let remembered = action.clone();
        self.run_widget_action(action, click_x, click_y);
        self.remember_edit(remembered, edits);
    }

    fn run_widget_action(&mut self, action: WidgetAction, click_x: f32, click_y: f32) {
        self.caret_visible = true;
        // Clicking any non-popover action closes open dropdown popovers & context menus automatically
        if !matches!(
            action,
            WidgetAction::TogglePopover(_) | WidgetAction::ScrollPopup(_)
        ) {
            self.active_popover = None;
        }
        self.context_menu = None;
        self.keytips_active = false;

        match action {
            WidgetAction::Noop | WidgetAction::FocusInlineModalInput => {}
            WidgetAction::OpenBackstage(BackstageSection::Print) => self.open_print_page(None),
            WidgetAction::OpenBackstage(section) => {
                self.close_popups();
                self.print = None;
                self.backstage_open = true;
                self.backstage_section = section;
            }
            WidgetAction::CloseBackstage => self.close_backstage(),
            WidgetAction::BackstageNewTemplate(kind) => {
                if self.dirty_since_save {
                    self.ask_to_save(PendingConfirmAction::NewTemplate(kind));
                } else {
                    self.load_new_template_now(kind);
                }
            }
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
            WidgetAction::TogglePopover(pop) => {
                if self.active_popover == Some(pop) {
                    self.active_popover = None;
                } else {
                    self.menu_scroll = 0;
                    self.active_popover = Some(pop);
                }
            }
            WidgetAction::Ribbon(cmd) => self.handle_ribbon_command(cmd),
            WidgetAction::Word(command) => self.run_word_command(command),
            WidgetAction::Answer(prompt, text) => self.answer_prompt(prompt, &text),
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
            WidgetAction::SetHighlightColor(col) => {
                self.toggle_run_format(|_, delta| {
                    delta.highlight = col;
                });
            }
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
            WidgetAction::InsertTextBox => {
                let fid = self.doc.floats.keys().next_back().copied().unwrap_or(0) + 1;
                let tb_pid = self.doc.alloc_node_id();
                let tb_para = Paragraph::with_text(
                    tb_pid,
                    "Callout Text Box — formatted floating container.",
                    ParagraphProps::default(),
                );
                let anchor_para = if self
                    .doc
                    .find_paragraph_location(self.doc.selection.head.paragraph)
                    .is_some()
                {
                    self.doc.selection.head.paragraph
                } else {
                    self.doc.first_paragraph_id()
                };
                let float = FloatingObject {
                    id: fid,
                    anchor_para,
                    x_offset: Twip(3600),
                    y_offset: Twip(360),
                    width: Twip(3200),
                    height: Twip(1200),
                    wrap_mode: WrapMode::Square,
                    rel_h: kata_model::AnchorRelH::Margin,
                    rel_v: kata_model::AnchorRelV::Paragraph,
                    content: FloatContent::TextBox {
                        blocks: vec![Block::Paragraph(tb_pid)],
                        rotation_deg: 0,
                        fill: Some(ColorValue::Rgb(Color::rgb(0xE8, 0xF1, 0xFC))),
                        border: Some(BorderSpec {
                            style: BorderStyle::Single,
                            width: kata_primitives::EighthPt(12),
                            color: ColorValue::Rgb(Color::rgb(0x18, 0x5A, 0xBD)),
                            space_pt: 4,
                        }),
                    },
                };
                self.commit_tx(Transaction::new(
                    "Insert Text Box",
                    vec![DocOp::UpsertFloat {
                        float,
                        owned_paragraphs: vec![tb_para],
                    }],
                ));
                self.selected_float = Some(fid);
                self.active_tab = RibbonTab::PictureFormat;
                self.status_message = Some("Inserted floating text box".into());
            }
            WidgetAction::InsertHeaderFooter { is_header } => self.edit_margin_text(is_header),
            WidgetAction::InsertPageNumber => {
                let item = InlineKind::Field {
                    code: "PAGE".into(),
                    cached_result: "1".into(),
                };
                self.insert_inline("Insert Page Number", item);
            }
            WidgetAction::InsertFootnote => self.insert_note(false),
            WidgetAction::InsertCaption => {
                let head = self.doc.selection.head;
                let pid = self.doc.alloc_node_id();
                let (sec_idx, blk_idx) = self
                    .doc
                    .find_paragraph_location(head.paragraph)
                    .map_or((0, self.doc.sections[0].blocks.len()), |(s, b)| (s, b + 1));
                let p = Paragraph {
                    id: pid,
                    props: ParagraphProps::default(),
                    runs: vec![
                        Run::text(
                            "Figure ",
                            RunProps {
                                italic: ToggleProp::ToggleOn,
                                ..RunProps::default()
                            },
                        ),
                        Run {
                            props: RunProps {
                                italic: ToggleProp::ToggleOn,
                                ..RunProps::default()
                            },
                            content: InlineKind::Field {
                                code: "SEQ Figure".into(),
                                cached_result: "1".into(),
                            },
                            revision: None,
                            passthrough: None,
                        },
                        Run::text(
                            ": Caption description",
                            RunProps {
                                italic: ToggleProp::ToggleOn,
                                ..RunProps::default()
                            },
                        ),
                    ],
                    hyperlinks: Vec::new(),
                    passthrough: None,
                };
                self.commit_tx(Transaction::new(
                    "Insert Caption",
                    vec![DocOp::InsertParagraph {
                        section_idx: sec_idx,
                        block_idx: blk_idx,
                        paragraph: p,
                    }],
                ));
                self.refresh_fields();
            }
            WidgetAction::TableSelectAll(tid) => {
                let mut cell_pids = Vec::new();
                if let Some(tbl) = self.doc.tables.get(&tid) {
                    for row in &tbl.rows {
                        for cell in &row.cells {
                            for blk in &cell.blocks {
                                if let Block::Paragraph(pid) = blk {
                                    cell_pids.push(*pid);
                                }
                            }
                        }
                    }
                }
                if let (Some(&first), Some(&last)) = (cell_pids.first(), cell_pids.last()) {
                    let end_len = self
                        .doc
                        .paragraph(last)
                        .map_or(0, kata_model::Paragraph::logical_len);
                    self.doc.selection = Selection {
                        anchor: DocPos::body(first, 0),
                        head: DocPos::body(last, end_len),
                    };
                    self.active_tab = RibbonTab::TableDesign;
                    self.status_message =
                        Some(format!("Selected entire table ({} cells)", cell_pids.len()));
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
                    InlineModalKind::Equation => r"\frac{a+b}{c} = \sqrt{x^2 + y^2}".to_string(),
                    InlineModalKind::NewComment | InlineModalKind::Word(_) => String::new(),
                    InlineModalKind::Hyperlink => "https://".to_string(),
                    InlineModalKind::MergeField => "Email".to_string(),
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
                    InlineModalKind::Equation => {
                        let expr = MathExpr::parse_linear(&text);
                        let head = self.doc.selection.head;
                        let next_sel =
                            Selection::caret(DocPos::body(head.paragraph, head.byte_offset + 1));
                        self.commit_tx(
                            Transaction::new(
                                "Insert OMML Equation",
                                vec![DocOp::InsertInline {
                                    para: head.paragraph,
                                    offset: head.byte_offset,
                                    item: InlineKind::Math {
                                        expr,
                                        display: true,
                                    },
                                    props: RunProps::default(),
                                }],
                            )
                            .with_selections(self.doc.selection, next_sel),
                        );
                        self.editing_equation = true;
                        self.active_tab = RibbonTab::Equation;
                        self.status_message = Some("Inserted OMML math equation".into());
                    }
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
                    InlineModalKind::MergeField => {
                        self.dispatch_widget_action(
                            WidgetAction::MailInsertField(text.trim().to_string()),
                            click_x,
                            click_y,
                        );
                    }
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
            WidgetAction::ToggleCommentsPane => {
                self.show_comments_pane = !self.show_comments_pane;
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
            WidgetAction::SetTheme(th) => self.theme = th,
            WidgetAction::CycleTheme => {
                self.theme = match self.theme {
                    UiTheme::Light => UiTheme::Dark,
                    UiTheme::Dark => UiTheme::DarkPage,
                    UiTheme::DarkPage => UiTheme::HighContrast,
                    UiTheme::HighContrast => UiTheme::Light,
                };
            }
            WidgetAction::SetViewMode(vm) => self.view_mode = vm,
            WidgetAction::SetZoom(z) => self.zoom_percent = z.clamp(50, 250),
            WidgetAction::ZoomDelta(d) => {
                let next = (i32::from(self.zoom_percent) + i32::from(d)).clamp(50, 250) as u16;
                self.zoom_percent = next;
            }
            WidgetAction::ZoomFitWidth => {
                if let Some(p) = self.layout.pages.first() {
                    let base_w = p.width.to_px_f32(96.0).max(100.0);
                    let avail = (self.viewport_width as f32 - 80.0).max(200.0);
                    let pct = ((avail / base_w) * 100.0).round().clamp(50.0, 250.0) as u16;
                    self.zoom_percent = pct;
                }
            }
            WidgetAction::JumpToHeading(pid) => {
                self.doc.selection = Selection::caret(DocPos::body(pid, 0));
                self.pending_run_props = None;
                self.ensure_caret_visible();
            }
            WidgetAction::TableInsertRowBelow => {
                if let Some((tid, ri, _)) =
                    self.find_containing_table(self.doc.selection.head.paragraph)
                    && self.doc.table_insert_row(tid, ri + 1).is_ok()
                {
                    self.edited();
                }
            }
            WidgetAction::TableInsertRowAbove => {
                if let Some((tid, ri, _)) =
                    self.find_containing_table(self.doc.selection.head.paragraph)
                    && self.doc.table_insert_row(tid, ri).is_ok()
                {
                    self.edited();
                }
            }
            WidgetAction::TableDeleteRow => {
                if let Some((tid, ri, _)) =
                    self.find_containing_table(self.doc.selection.head.paragraph)
                    && self.doc.table_delete_row(tid, ri).is_ok()
                {
                    let rows = &self.doc.tables[&tid].rows;
                    if let Block::Paragraph(pid) = rows[ri.min(rows.len() - 1)].cells[0].blocks[0] {
                        self.doc.selection = Selection::caret(DocPos::body(pid, 0));
                    }
                    self.edited();
                }
            }
            WidgetAction::TableDeleteCol => {
                if let Some((tid, _, ci)) =
                    self.find_containing_table(self.doc.selection.head.paragraph)
                    && self.doc.table_delete_col(tid, ci).is_ok()
                {
                    if let Some(Block::Paragraph(pid)) = self
                        .doc
                        .tables
                        .get(&tid)
                        .and_then(|t| t.rows.first())
                        .and_then(|r| r.cells.first())
                        .and_then(|c| c.blocks.first())
                        .copied()
                    {
                        self.doc.selection = Selection::caret(DocPos::body(pid, 0));
                    }
                    self.edited();
                }
            }
            WidgetAction::TableMergeRow => {
                if let Some((tid, ri, _)) =
                    self.find_containing_table(self.doc.selection.head.paragraph)
                {
                    let cols = self
                        .doc
                        .tables
                        .get(&tid)
                        .and_then(|t| t.rows.get(ri))
                        .map_or(0, |r| r.cells.len());
                    if cols > 1 && self.doc.table_merge_cells(tid, ri, 0, ri, cols - 1).is_ok() {
                        self.edited();
                    }
                }
            }
            WidgetAction::TableShadeCell(col) => {
                // Shade every table cell spanned by the current selection (multi-cell or single caret)!
                let ids = self.doc.all_editable_paragraph_ids();
                let sel = self.doc.selection;
                let selected_pids: Vec<kata_primitives::NodeId> = if sel.is_collapsed() {
                    vec![sel.head.paragraph]
                } else if let (Some(ia), Some(ih)) = (
                    ids.iter().position(|&id| id == sel.anchor.paragraph),
                    ids.iter().position(|&id| id == sel.head.paragraph),
                ) {
                    let (lo, hi) = if ia <= ih { (ia, ih) } else { (ih, ia) };
                    ids[lo..=hi].to_vec()
                } else {
                    vec![sel.head.paragraph]
                };
                let targets: Vec<_> = selected_pids
                    .into_iter()
                    .filter_map(|pid| self.find_containing_table(pid))
                    .collect();
                if !targets.is_empty() {
                    let mut tables = std::collections::BTreeMap::new();
                    for (tid, ri, ci) in targets {
                        tables.entry(tid).or_insert_with(Vec::new).push((ri, ci));
                    }
                    for (tid, cells) in tables {
                        self.edit_table("Shade Cells", tid, |tbl| {
                            for (ri, ci) in cells {
                                tbl.rows[ri].cells[ci].shading = col.map(ColorValue::Rgb);
                            }
                        });
                    }
                }
            }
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
                        &self.replace_query,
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
                } else if dlg == ModalDialogKind::CustomWatermark {
                    self.dialog_text_input = self
                        .doc
                        .sections
                        .first()
                        .and_then(|s| s.props.watermark.as_ref())
                        .map_or_else(|| "CONFIDENTIAL".to_string(), |w| w.text.clone());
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
                self.spell_checker.add_custom_word(&word);
                self.refresh_spellcheck();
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
            WidgetAction::MailLoadDataFile => {
                self.open_builtin_file_browser(FilePanelMode::LoadMailData, "");
            }
            WidgetAction::MailLoadSampleData => {
                let csv = "Name,Company,Date,Amount\n\
                           Ada Lovelace,Analytical Engines Ltd,2026-12-29,$4200\n\
                           Alan Turing,Bletchley Labs,2026-12-29,$5800\n\
                           Grace Hopper,COBOL Systems,2026-12-29,$6400\n";
                self.mail_merge_records = parse_csv_records(csv);
                self.mail_merge_index = 0;
                self.status_message = Some(format!(
                    "Loaded {} sample recipients (Name, Company, Date, Amount)",
                    self.mail_merge_records.len()
                ));
            }
            WidgetAction::MailInsertField(field_name) => {
                if !field_name.is_empty() {
                    let head = self.doc.selection.head;
                    let item = InlineKind::Field {
                        code: format!("MERGEFIELD {field_name}"),
                        cached_result: format!("«{field_name}»"),
                    };
                    let adv = item.logical_len();
                    let next_sel =
                        Selection::caret(DocPos::body(head.paragraph, head.byte_offset + adv));
                    self.commit_tx(
                        Transaction::new(
                            "Insert Mail Merge Field",
                            vec![DocOp::InsertInline {
                                para: head.paragraph,
                                offset: head.byte_offset,
                                item,
                                props: RunProps::default(),
                            }],
                        )
                        .with_selections(self.doc.selection, next_sel),
                    );
                    self.status_message = Some(format!("Inserted MERGEFIELD «{field_name}»"));
                }
            }
            WidgetAction::MailPrevRecord => {
                if !self.mail_merge_records.is_empty() {
                    self.mail_merge_index = if self.mail_merge_index == 0 {
                        self.mail_merge_records.len() - 1
                    } else {
                        self.mail_merge_index - 1
                    };
                    if let Some(rec) = self.mail_merge_records.get(self.mail_merge_index) {
                        let summary: Vec<String> = rec
                            .iter()
                            .take(2)
                            .map(|(k, v)| format!("{k}={v}"))
                            .collect();
                        self.status_message = Some(format!(
                            "Record {}/{}: {}",
                            self.mail_merge_index + 1,
                            self.mail_merge_records.len(),
                            summary.join(", ")
                        ));
                    }
                }
            }
            WidgetAction::MailNextRecord => {
                if !self.mail_merge_records.is_empty() {
                    self.mail_merge_index =
                        (self.mail_merge_index + 1) % self.mail_merge_records.len();
                    if let Some(rec) = self.mail_merge_records.get(self.mail_merge_index) {
                        let summary: Vec<String> = rec
                            .iter()
                            .take(2)
                            .map(|(k, v)| format!("{k}={v}"))
                            .collect();
                        self.status_message = Some(format!(
                            "Record {}/{}: {}",
                            self.mail_merge_index + 1,
                            self.mail_merge_records.len(),
                            summary.join(", ")
                        ));
                    }
                }
            }
            WidgetAction::MailTogglePreview => {
                self.mail_merge_preview = !self.mail_merge_preview;
                if self.mail_merge_preview
                    && let Some(rec) = self.mail_merge_records.get(self.mail_merge_index)
                {
                    let summary: Vec<String> =
                        rec.iter().map(|(k, v)| format!("{k}: {v}")).collect();
                    self.status_message = Some(format!("Previewing: {}", summary.join(" | ")));
                } else {
                    self.status_message = Some("Mail Merge preview off".into());
                }
            }
            WidgetAction::MailFinishMerge => {
                if self.mail_merge_records.is_empty() {
                    self.status_message =
                        Some("Load CSV/JSON or Sample Data first before merging".into());
                } else {
                    let count = self.mail_merge_records.len();
                    let merged = mail_merge_combined(&self.doc, &self.mail_merge_records);
                    self.replace_document(merged);
                    self.dirty_since_save = true;
                    self.scroll_y_px = 0.0;
                    self.relayout();
                    self.status_message =
                        Some(format!("Mail Merge complete ({count} records combined)"));
                }
            }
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
                self.sort_body_paragraphs(ascending);
            }
            // =========================================================================
            // GROUP 2: GO TO, TABS, BOOKMARK, SYMBOL, MODIFY STYLE, WATERMARK, SAVE CHANGES
            // =========================================================================
            WidgetAction::GoToSubmitPage => {
                if let Ok(page_num) = self.dialog_text_input.trim().parse::<usize>()
                    && page_num >= 1
                    && let Some(page) = self.layout.pages.get(page_num - 1)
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
            WidgetAction::TabsPosDelta(delta) => {
                self.tabs_pos_twips = (self.tabs_pos_twips + delta.0).clamp(360, 9360);
            }
            WidgetAction::TabsSetAlign(al) => self.tabs_align = al,
            WidgetAction::TabsSetLeader(ld) => self.tabs_leader = ld,
            WidgetAction::TabsAdd => {
                let tab = TabStop {
                    position: Twip(self.tabs_pos_twips),
                    alignment: self.tabs_align,
                    leader: self.tabs_leader,
                };
                self.edit_paragraphs("Add Tab Stop", |props| {
                    props.tabs.retain(|t| t.position != tab.position);
                    props.tabs.push(tab);
                    props.tabs.sort_by_key(|t| t.position);
                });
            }
            WidgetAction::TabsRemove(pos) => {
                self.edit_paragraphs("Remove Tab Stop", |props| {
                    props.tabs.retain(|t| t.position != pos);
                });
            }
            WidgetAction::TabsClearAll => {
                self.edit_paragraphs("Clear Tab Stops", |props| {
                    props.tabs.clear();
                });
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
            WidgetAction::StyleSelect(id) => {
                self.style_editor_target = id;
            }
            WidgetAction::StyleSetSize(sz) => {
                self.modify_active_style(|st| st.rpr.size = Some(sz));
            }
            WidgetAction::StyleToggleBold => {
                self.modify_active_style(|st| {
                    st.rpr.bold = if st.rpr.bold == ToggleProp::ToggleOn {
                        ToggleProp::ForceOff
                    } else {
                        ToggleProp::ToggleOn
                    };
                });
            }
            WidgetAction::StyleToggleItalic => {
                self.modify_active_style(|st| {
                    st.rpr.italic = if st.rpr.italic == ToggleProp::ToggleOn {
                        ToggleProp::ForceOff
                    } else {
                        ToggleProp::ToggleOn
                    };
                });
            }
            WidgetAction::StyleSetFont(fam) => {
                self.modify_active_style(|st| st.rpr.font = Some(FontRef::Direct(fam)));
            }
            WidgetAction::StyleSetAlign(al) => {
                self.modify_active_style(|st| st.ppr.alignment = Some(al));
            }
            WidgetAction::StyleSetColor(col) => {
                self.modify_active_style(|st| st.rpr.color = Some(ColorValue::Rgb(col)));
            }
            WidgetAction::WatermarkSetPresetText(txt) => {
                self.dialog_text_input = txt;
            }
            WidgetAction::WatermarkSetDiagonal(diag) => {
                self.watermark_diagonal = diag;
            }
            WidgetAction::WatermarkApplyCustom => {
                let txt = self.dialog_text_input.trim().to_string();
                let wm = (!txt.is_empty()).then_some(Watermark {
                    text: txt,
                    color: Color::rgb(0xC8, 0xC8, 0xD0),
                    font_family: "Liberation Sans".to_string(),
                    diagonal: self.watermark_diagonal,
                });
                self.dispatch_widget_action(WidgetAction::SetWatermark(wm), click_x, click_y);
                self.modal_dialog = None;
            }
            WidgetAction::CloseWindow => {
                self.request_close_window();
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
            WidgetAction::TableApplyStyle(style_preset) => {
                if let Some((tid, _, _)) =
                    self.find_containing_table(self.doc.selection.head.paragraph)
                {
                    let (hdr_bg, band_bg) = match style_preset {
                        "AccentBlue" => (
                            Some(ColorValue::Rgb(Color::rgb(0xD4, 0xE6, 0xFC))),
                            Some(ColorValue::Rgb(Color::rgb(0xF5, 0xF9, 0xFF))),
                        ),
                        "ClassicGreen" => (
                            Some(ColorValue::Rgb(Color::rgb(0xD7, 0xF0, 0xDD))),
                            Some(ColorValue::Rgb(Color::rgb(0xF3, 0xFA, 0xF5))),
                        ),
                        "SlateBanded" => (
                            Some(ColorValue::Rgb(Color::rgb(0xD9, 0xE2, 0xEC))),
                            Some(ColorValue::Rgb(Color::rgb(0xF4, 0xF6, 0xF8))),
                        ),
                        _ => (None, None),
                    };
                    self.edit_table("Table Style", tid, |tbl| {
                        for (ri, row) in tbl.rows.iter_mut().enumerate() {
                            for cell in &mut row.cells {
                                if ri == 0 && tbl.first_row {
                                    cell.shading.clone_from(&hdr_bg);
                                } else if tbl.band_rows && ri % 2 == 1 {
                                    cell.shading.clone_from(&band_bg);
                                } else {
                                    cell.shading = None;
                                }
                            }
                        }
                    });
                    self.status_message = Some(format!("Applied {style_preset} table style"));
                }
            }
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
            WidgetAction::TableSetCellVAlign(va) => {
                if let Some((tid, ri, ci)) =
                    self.find_containing_table(self.doc.selection.head.paragraph)
                {
                    self.edit_table("Cell Alignment", tid, |tbl| {
                        tbl.rows[ri].cells[ci].v_align = va;
                    });
                }
            }
            WidgetAction::TableSetCellPadding(pad) => {
                if let Some((tid, _, _)) =
                    self.find_containing_table(self.doc.selection.head.paragraph)
                {
                    self.edit_table("Cell Margins", tid, |tbl| tbl.cell_margins = pad);
                }
            }
            WidgetAction::TableSplitCell => {
                if let Some((tid, ri, ci)) =
                    self.find_containing_table(self.doc.selection.head.paragraph)
                {
                    let span = self
                        .doc
                        .tables
                        .get(&tid)
                        .and_then(|t| t.rows.get(ri))
                        .and_then(|r| r.cells.get(ci))
                        .map_or(1, |c| c.grid_span);
                    if span > 1 {
                        let new_pid = self.doc.alloc_node_id();
                        let mut table = self.doc.tables[&tid].clone();
                        let row = &mut table.rows[ri];
                        row.cells[ci].grid_span = span - 1;
                        row.cells.insert(ci + 1, TableCell::simple(new_pid));
                        self.commit_tx(Transaction::new(
                            "Split Cell",
                            vec![DocOp::ReplaceTable {
                                table_id: tid,
                                table,
                                upsert_paragraphs: vec![Paragraph::new(
                                    new_pid,
                                    ParagraphProps::default(),
                                )],
                                remove_paragraphs: Vec::new(),
                            }],
                        ));
                        self.status_message = Some("Split merged table cell".into());
                    }
                }
            }
            WidgetAction::TableAutoFit => {
                if let Some((tid, _, _)) =
                    self.find_containing_table(self.doc.selection.head.paragraph)
                {
                    self.edit_table("AutoFit Table", tid, |tbl| {
                        tbl.auto_fit = TableAutoFit::Window;
                        let n = tbl.grid_cols.len().max(1);
                        let even = Twip(9360 / (n as i32));
                        tbl.grid_cols = vec![even; n];
                    });
                    self.status_message = Some("Distributed table columns evenly".into());
                }
            }
            WidgetAction::TableInsertColLeft | WidgetAction::TableInsertColRight => {
                let insert_right = matches!(action, WidgetAction::TableInsertColRight);
                if let Some((tid, ri, ci)) =
                    self.find_containing_table(self.doc.selection.head.paragraph)
                {
                    // Position in the grid; merged cells cover several columns.
                    let cells = &self.doc.tables[&tid].rows[ri].cells;
                    let covered = if insert_right { ci + 1 } else { ci };
                    let at: usize = cells[..covered]
                        .iter()
                        .map(|c| usize::from(c.grid_span.max(1)))
                        .sum();
                    if self.doc.table_insert_col(tid, at).is_ok() {
                        self.edited();
                        self.status_message = Some("Inserted table column".into());
                    }
                }
            }
            WidgetAction::TableInsertSumFormula => {
                let head = self.doc.selection.head;
                let item = InlineKind::Field {
                    code: "=SUM(ABOVE)".into(),
                    cached_result: "0".into(),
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
                self.begin_object_drag(frame.object, DragKind::Move, click_x, click_y);
            }
            WidgetAction::ObjectResize { object, handle, .. } => {
                self.begin_object_drag(object, DragKind::Resize(handle), click_x, click_y);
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
            WidgetAction::EquationInsertSnippet(latex) => {
                let expr = MathExpr::parse_linear(latex);
                let head = self.doc.selection.head;
                let next_sel = Selection::caret(DocPos::body(head.paragraph, head.byte_offset + 1));
                self.commit_tx(
                    Transaction::new(
                        "Insert OMML Equation",
                        vec![DocOp::InsertInline {
                            para: head.paragraph,
                            offset: head.byte_offset,
                            item: InlineKind::Math {
                                expr,
                                display: true,
                            },
                            props: RunProps::default(),
                        }],
                    )
                    .with_selections(self.doc.selection, next_sel),
                );
                self.editing_equation = true;
                self.active_tab = RibbonTab::Equation;
                self.status_message = Some(format!("Inserted equation: {latex}"));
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

    fn select_active_find_match(&mut self) {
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
        self.replace_document(build_template_document(kind));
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
            PendingConfirmAction::NewTemplate(kind) => self.load_new_template_now(kind),
            PendingConfirmAction::Open(path) => {
                self.open_file_path(&path);
            }
        }
    }

    fn capture_current_run_props(&self) -> RunProps {
        let rpr = self.active_resolved_run_props();
        RunProps {
            font: Some(FontRef::Direct(rpr.font_family)),
            size: Some(rpr.size),
            bold: if rpr.bold {
                ToggleProp::ToggleOn
            } else {
                ToggleProp::ForceOff
            },
            italic: if rpr.italic {
                ToggleProp::ToggleOn
            } else {
                ToggleProp::ForceOff
            },
            underline: Some(rpr.underline),
            strike: if rpr.strike {
                ToggleProp::ToggleOn
            } else {
                ToggleProp::ForceOff
            },
            color: Some(ColorValue::Rgb(rpr.color)),
            highlight: rpr.highlight,
            ..RunProps::default()
        }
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

    fn sort_body_paragraphs(&mut self, ascending: bool) {
        // Sort consecutive top-level paragraphs in section 0 (preserving any tables in place)
        let mut run_indices: Vec<usize> = Vec::new();
        for (i, blk) in self.doc.sections[0].blocks.iter().enumerate() {
            if matches!(blk, Block::Paragraph(_)) {
                run_indices.push(i);
            }
        }
        if run_indices.len() < 2 {
            return;
        }
        let mut pids: Vec<kata_primitives::NodeId> = run_indices
            .iter()
            .filter_map(|&i| match self.doc.sections[0].blocks[i] {
                Block::Paragraph(pid) => Some(pid),
                Block::Table(_) => None,
            })
            .collect();
        pids.sort_by(|a, b| {
            let ta = self
                .doc
                .paragraph(*a)
                .map_or_else(String::new, |p| p.plain_text().to_lowercase());
            let tb = self
                .doc
                .paragraph(*b)
                .map_or_else(String::new, |p| p.plain_text().to_lowercase());
            if ascending { ta.cmp(&tb) } else { tb.cmp(&ta) }
        });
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
        let mut order = self.doc.sections[0].blocks.clone();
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
                section_idx: 0,
                block_idx,
            };
            let insert = |block_idx, paragraph| DocOp::InsertParagraph {
                section_idx: 0,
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
        self.commit_tx(Transaction::new("Sort Paragraphs", ops));
        self.status_message = Some(
            if ascending {
                "Sorted paragraphs A -> Z"
            } else {
                "Sorted paragraphs Z -> A"
            }
            .into(),
        );
    }

    fn modify_active_style(&mut self, f: impl FnOnce(&mut kata_model::StyleDef)) {
        if let Some(mut st) = self
            .doc
            .styles
            .styles
            .get(&self.style_editor_target)
            .cloned()
        {
            f(&mut st);
            self.doc
                .styles
                .styles
                .insert(self.style_editor_target.clone(), st);
            self.edited();
            self.status_message = Some(format!("Updated style \"{}\"", self.style_editor_target));
        }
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
