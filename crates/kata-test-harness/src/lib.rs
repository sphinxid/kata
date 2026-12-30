#![deny(unsafe_code)]

use std::path::{Path, PathBuf};

use kata_layout::{LayoutEngine, LayoutSnapshot};
use kata_model::{
    DocOp, Document, Paragraph, ParagraphProps, Run, RunProps, SectionProps, Transaction,
};
use kata_ooxml::{read_docx_bytes, write_docx_bytes};
use kata_render::{CpuPageRenderer, RgbaImage, diff_rgba_images, load_rgba_png, save_rgba_png};
use kata_ui::{AppController, Modifiers, RibbonCommand, UiEvent, UiKey};
use sha2::{Digest, Sha256};

/// Fluent DSL for building rich test documents cleanly across all test layers.
pub struct DocBuilder {
    doc: Document,
    para_count: usize,
}

impl Default for DocBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl DocBuilder {
    pub fn new() -> Self {
        Self {
            doc: Document::new_empty(),
            para_count: 0,
        }
    }

    pub fn section_props(mut self, props: SectionProps) -> Self {
        self.doc
            .apply(Transaction::new(
                "sec props",
                vec![DocOp::SetSectionProps {
                    section_idx: 0,
                    props,
                }],
            ))
            .unwrap();
        self
    }

    pub fn paragraph(mut self, text: impl Into<String>, props: ParagraphProps) -> Self {
        let text = text.into();
        if self.para_count == 0 {
            let p0 = self.doc.first_paragraph_id();
            let mut ops = vec![DocOp::SetParagraphProps { para: p0, props }];
            if !text.is_empty() {
                ops.push(DocOp::InsertText {
                    para: p0,
                    offset: 0,
                    text,
                    props: RunProps::default(),
                });
            }
            self.doc.apply(Transaction::new("p0", ops)).unwrap();
        } else {
            let pid = self.doc.alloc_node_id();
            self.doc
                .apply(Transaction::new(
                    "add para",
                    vec![DocOp::InsertParagraph {
                        section_idx: 0,
                        block_idx: self.para_count,
                        paragraph: Paragraph::with_text(pid, text, props),
                    }],
                ))
                .unwrap();
        }
        self.para_count += 1;
        self
    }

    pub fn paragraph_runs(mut self, runs: Vec<Run>, props: ParagraphProps) -> Self {
        if self.para_count == 0 {
            let p0 = self.doc.first_paragraph_id();
            self.doc
                .apply(Transaction::new(
                    "p0 runs",
                    vec![
                        DocOp::SetParagraphProps { para: p0, props },
                        DocOp::ReplaceRuns { para: p0, runs },
                    ],
                ))
                .unwrap();
        } else {
            let pid = self.doc.alloc_node_id();
            self.doc
                .apply(Transaction::new(
                    "add para runs",
                    vec![DocOp::InsertParagraph {
                        section_idx: 0,
                        block_idx: self.para_count,
                        paragraph: Paragraph {
                            id: pid,
                            props,
                            runs,
                            hyperlinks: Vec::new(),
                            passthrough: None,
                            revision: kata_model::ParagraphRevision::default(),
                        },
                    }],
                ))
                .unwrap();
        }
        self.para_count += 1;
        self
    }

    pub fn build(self) -> Document {
        self.doc.assert_invariants();
        self.doc
    }
}

/// Headless E2E UI test driver wrapping `AppController`.
pub struct TestApp {
    pub ctrl: AppController,
    pub clock_ms: u64,
}

impl Default for TestApp {
    fn default() -> Self {
        Self::new_blank()
    }
}

impl TestApp {
    pub fn new_blank() -> Self {
        Self {
            ctrl: AppController::new_blank_deterministic(),
            clock_ms: 1_000,
        }
    }

    pub fn from_doc(doc: Document) -> Self {
        Self {
            ctrl: AppController::new(doc, LayoutEngine::deterministic()),
            clock_ms: 1_000,
        }
    }

    pub fn advance_ms(&mut self, delta: u64) {
        self.clock_ms += delta;
    }

    pub fn type_text(&mut self, text: &str) {
        self.ctrl.handle_event(UiEvent::TextInput {
            text: text.to_string(),
            timestamp_ms: self.clock_ms,
        });
        self.clock_ms += 50;
    }

    pub fn press_key(&mut self, key: UiKey, mods: Modifiers) {
        self.ctrl.handle_event(UiEvent::KeyDown {
            key,
            mods,
            timestamp_ms: self.clock_ms,
        });
        self.clock_ms += 50;
    }

    pub fn press_ctrl(&mut self, ch: char) {
        self.press_key(
            UiKey::Char(ch),
            Modifiers {
                ctrl: true,
                ..Modifiers::default()
            },
        );
    }

    pub fn ribbon(&mut self, cmd: RibbonCommand) {
        self.ctrl.handle_event(UiEvent::RibbonAction(cmd));
    }

    pub fn paragraph_text(&self, idx: usize) -> String {
        let ids = self.ctrl.doc.ordered_paragraph_ids();
        self.ctrl
            .doc
            .paragraph(ids[idx])
            .map(Paragraph::plain_text)
            .unwrap_or_default()
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

/// Verifies `.docx` round-trip preserves invariants, plain text, styles, and bit-identical layout.
pub fn assert_ooxml_roundtrip(doc: &Document) -> (Document, LayoutSnapshot) {
    doc.assert_invariants();
    let mut engine = LayoutEngine::deterministic();
    let before_layout = engine.layout_full(doc).expect("layout before save");

    let bytes = write_docx_bytes(doc).expect("write docx");
    let reloaded = read_docx_bytes(&bytes).expect("read docx");
    reloaded.assert_invariants();

    let after_layout = engine.layout_full(&reloaded).expect("layout after reload");
    assert_eq!(
        before_layout.pages.len(),
        after_layout.pages.len(),
        "page count diverged across .docx round-trip"
    );
    for (p_before, p_after) in before_layout.pages.iter().zip(after_layout.pages.iter()) {
        assert_eq!(
            p_before.display_list, p_after.display_list,
            "page {} display_list diverged across .docx round-trip",
            p_before.page_index
        );
    }
    (reloaded, after_layout)
}

pub fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden_images")
}

/// Verifies rendered RGBA image against golden PNG baseline (blessing if `KATA_BLESS_GOLDENS=1`).
pub fn assert_golden_png(name: &str, actual: &RgbaImage) {
    let dir = golden_dir();
    let golden_path = dir.join(format!("{name}.png"));
    let bless = std::env::var("KATA_BLESS_GOLDENS").ok().as_deref() == Some("1");

    if bless || !golden_path.exists() {
        save_rgba_png(actual, &golden_path).expect("save golden png");
        return;
    }

    let expected = load_rgba_png(&golden_path).expect("load golden png");
    let (metrics, heatmap) = diff_rgba_images(&expected, actual).expect("diff rgba");
    if metrics.changed_ratio > 0.001 || metrics.mean_abs_error > 0.0005 {
        let diff_dir = Path::new("target/test-diffs");
        let _ = save_rgba_png(&expected, &diff_dir.join(format!("{name}.expected.png")));
        let _ = save_rgba_png(actual, &diff_dir.join(format!("{name}.actual.png")));
        let _ = save_rgba_png(&heatmap, &diff_dir.join(format!("{name}.diff.png")));
        panic!(
            "Visual golden mismatch for `{name}`: changed_ratio={:.5}, max_delta={}, mae={:.6}. Diff written to target/test-diffs/",
            metrics.changed_ratio, metrics.max_channel_delta, metrics.mean_abs_error
        );
    }
}

pub fn render_first_page_cpu(doc: &Document, dpi: f32) -> RgbaImage {
    let mut engine = LayoutEngine::deterministic();
    let snap = engine.layout_full(doc).expect("layout");
    let mut renderer = CpuPageRenderer::new();
    renderer.render_page_to_rgba(&snap.pages[0].display_list, engine.fonts(), dpi)
}
