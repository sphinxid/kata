# 06 — Deep Testing Strategy & Regression Safety Net

## 1. Core Testing Philosophy

A word processor is one of the highest-regression-risk software systems in existence: fixing a bug in table border resolution can break page breaks in a 200-page report; optimizing paragraph caching can corrupt caret placement after an undo; adding a new OOXML tag can silently drop Word comments on save.

Kata eliminates silent regressions through **five non-negotiable engineering rules**:

1. **Test Harness First (Phase 0)**: `kata-test-harness`, deterministic test fonts, invariant checkers, and headless snapshot runners are built *before* the first user-facing feature.
2. **Every Bug Becomes a Permanent Regression Test**: No bug fix PR is merged without a failing-then-passing regression test citing the issue ID and test case ID (`TC-*`).
3. **Every New Feature Ships with Multi-Layer Coverage**: Features are never considered done with only happy-path unit tests—they require invariant checks, deterministic layout snapshots, OOXML round-trip tests (when persisted), and headless interaction tests.
4. **Zero Flakiness, Zero OS Font Variance**: Layout tests run strictly in `FontMode::DeterministicOnly` with pinned bundled fonts and integer Twips—yielding identical test outputs across Linux, Windows, and macOS.
5. **Automated CI Gates Block Regressions Before Merge**: Every PR runs the full fast regression matrix automatically; nightly CI runs extended corpus, fuzzing, and performance regression suites.

---

## 2. The 8-Layer Automated Testing Pyramid

```mermaid
flowchart TB
    L8["Layer 8: Performance & Memory Regression Benchmarks<br/>(criterion + iai-callgrind + RSS tracker)"]
    L7["Layer 7: Continuous Fuzzing & Security Robustness<br/>(cargo-fuzz: OOXML, RTF, HTML, Pagination Loop Guard)"]
    L6["Layer 6: Headless End-to-End UI & Interaction Tests<br/>(Scripted Keystrokes, IME, Mouse Drags, Ribbon, WAL Crash Recovery)"]
    L5["Layer 5: OOXML (.docx) Round-Trip, Schema & PDF Interop Corpus<br/>(ECMA-376 XSD Validation + Untouched Part Diff + Real Word Corpus)"]
    L4["Layer 4: Visual Golden Image Regression Tests<br/>(Headless Vello PNG Render + Exact Hash & Perceptual SSIM Diff)"]
    L3["Layer 3: Deterministic Headless Layout Snapshot Tests<br/>(insta JSON/YAML snapshots of Pages, LineBoxes, GlyphRuns in Twips)"]
    L2["Layer 2: Structural Invariant & Property-Based Tests<br/>(proptest: 10,000+ random edit/undo/table/style sequences)"]
    L1["Layer 1: Fast Unit & Contract Tests<br/>(Twip Math, Style XOR Cascade, Piece Table, Tab Stops, Parsers)"]

    L1 --> L2 --> L3 --> L4 --> L5 --> L6 --> L7 --> L8
```

---

## 3. Detailed Architecture of Each Testing Layer

### Layer 1: Fast Unit & Contract Tests (`cargo test --lib`)
- **Scope**: Pure functions and isolated modules inside every crate (`kata-primitives`, `kata-model`, `kata-layout`, `kata-ooxml`, `kata-review`, `kata-io`).
- **Examples**:
  - Twip/EMU/HalfPt checked arithmetic & overflow clamping.
  - Exact OOXML style cascade & toggle-property XOR truth table.
  - Paragraph run merging/splitting when adjacent runs have identical `RunProps`.
  - Tab stop leader alignment math (`Left`, `Center`, `Right`, `Decimal`, `Bar`).
  - Word wildcard (`[a-z]{2,4}`, `<word>`) and regex search matching.
- **Target Speed**: `< 5 seconds` total for entire workspace.

### Layer 2: Structural Invariant Checker & Property-Based Tests (`proptest`)
`kata-model` exposes a built-in **`Document::assert_invariants(&self)`** auditor (invoked automatically after *every* transaction in debug/test builds!) that verifies **18 hard structural invariants**:

| # | Hard Invariant | What Regression It Catches |
|---|----------------|----------------------------|
| `INV-01` | Every `NodeId` referenced by parent/child/selection/bookmark/comment exists in the arena and has a unique parent. | Dangling pointers, orphaned nodes, memory leaks |
| `INV-02` | Tree is strictly acyclic and obeys schema hierarchy (`Section -> Block -> Paragraph/Table -> Row -> Cell -> Block`). | Corrupted paste/split/merge mutations |
| `INV-03` | Every paragraph has non-empty valid UTF-8 run slices whose offsets partition `[0, text.len())` strictly in order without gaps or overlaps. | Off-by-one byte offset panics, corrupted runs |
| `INV-04` | All `DocPos` offsets (caret, selection anchor/head, bookmarks, comment anchors) lie strictly on valid UTF-8 **and** Unicode grapheme cluster boundaries. | Panics on emoji / combining marks / CJK edits |
| `INV-05` | Adjacent identical runs are normalized (or adhere strictly to run normalization policy) with zero accidental empty orphan runs unless caret-holding. | Exponential run fragmentation over long editing sessions |
| `INV-06` | `StyleRegistry` `basedOn` inheritance graph is a strict DAG (zero cycles). | Infinite recursion stack overflows during style resolution |
| `INV-07` | Every table row's cumulative `gridSpan` matches valid grid bounds, and every `vMerge::Continue` has a matching `vMerge::Restart` above it in the same grid column. | Broken table cell merge/split corruption |
| `INV-08` | **Undo Exactness**: For ANY generated transaction `T`: `let before = doc.clone(); doc.apply(T); doc.undo(); assert_eq!(doc, before);` | Silent undo corruption or lost metadata |
| `INV-09` | **Redo Exactness**: After `apply(T) -> undo() -> redo()`, `doc` equals the exact post-`T` state (including `Selection` and `RunProps`). | Broken redo replay |
| `INV-10` | **Bookmark & Comment Pairing**: Every `BookmarkStart(id)` has exactly one matching `BookmarkEnd(id)` in the same story with `start <= end` (same for `CommentRangeStart/End`). | Corrupted XML export when deleting across bookmarks/comments |
| `INV-11` | **Track Changes Integrity**: Nested `w:ins` inside `w:ins` or invalid revision states are rejected; accepting all or rejecting all produces a valid revision-free document. | Broken Track Changes state |
| `INV-12` | **No Empty Body/Section/Cell**: Every `Section` and every `TableCell` contains at least one `Paragraph` (OOXML schema requirement!). | Invalid `.docx` files that Microsoft Word refuses to open |
| `INV-13` | **Layout Termination**: Layout always finishes within strict iteration fuel budget with zero infinite loops. | App hang / OOM on tricky pagination |
| `INV-14` | **Incremental == Full Layout Equivalence**: After ANY sequence of edits, `incremental_layout(doc)` produces a **100% bit-identical `LayoutSnapshot`** to `full_fresh_layout(doc)`! | **Catches EVERY caching / dirty-tracking / checkpointing bug immediately!** |
| `INV-15` | **Hit-Test Round-Trip**: For every visible glyph cluster in `LayoutSnapshot`, `hit_test(caret_rect_center(pos)) == pos`. | Misaligned click-to-place-cursor bugs |
| `INV-16` | **Caret Geometry Boundedness**: Every valid `DocPos` resolves to a finite, non-NaN caret rectangle inside its owning page/cell bounds. | Invisible or off-screen cursor |
| `INV-17` | **PDF/DisplayList Consistency**: Total page count and page dimensions in exported PDF match `LayoutSnapshot.pages`. | Print/PDF divergence |
| `INV-18` | **OOXML Media & Relationship Integrity**: Every referenced `MediaId` and `rId` exists in the store; zero dangling references on save. | Broken images / Word "unreadable content" warning |

> **Highlight on `INV-14` (Incremental == Full Layout Equivalence)**: This single property test is a superpower in word processor engineering. By generating random 50-step edit sequences (typing, deleting, resizing tables, toggling keep-with-next, inserting page breaks and footnotes) and asserting `incremental_layout == full_from_scratch_layout` after *every* edit, any subtle cache invalidation bug is caught instantaneously with a minimal shrunk counterexample from `proptest`!

### Layer 3: Deterministic Headless Layout Snapshot Tests (`insta`)
- Uses `FontMode::DeterministicOnly` (bundled `Carlito`, `Caladea`, `Liberation Serif/Sans/Mono`, `Noto Sans`, `Noto Sans Arabic`, `Noto Sans CJK`).
- Serializes `LayoutSnapshot` into clean human-readable YAML/JSON snapshots capturing:
  - Page count, page dimensions, margin rects, header/footer rects
  - Every `LineBox` (`y`, `height`, `baseline`, `text_slice`, `width_twips`, `alignment`)
  - Every `TableLayout` (column widths, row heights, split page indices, repeated header flags)
  - Footnote & float bounding boxes
- Any change of even `1 twip` in line breaking, pagination, or table widths produces an explicit diff in `cargo insta review`.

### Layer 4: Visual Golden Image Regression Tests (`kata-render` Headless)
- Layout snapshots verify geometry; **Visual Golden Tests** verify actual pixels (glyph rasterization, anti-aliasing, underlines, wavy squiggles, table border joins, shadows, image cropping, theme colors, watermarks, selections, Ribbon UI widgets).
- Runs `kata-render` headlessly via **`vello_cpu`** at `144 DPI` (2x) for **100% deterministic, zero-GPU-driver-variance** PNG rendering across Linux, Windows, and macOS CI runners (plus GPU `vello` vs `vello_cpu` parity tests in `TC-UI-008`), comparing against `tests/golden_images/*.png`:
  - **Fast path**: SHA-256 exact match.
  - **Tolerance path** (for GPU parity tests): Computes **max pixel delta** and **perceptual DSSIM** (`threshold <= 0.0005`, max changed pixels `<= 0.1%`).
  - **On Failure**: Automatically outputs a 3-panel visual diff artifact (`expected.png`, `actual.png`, `diff_heatmap.png`) into `target/test-diffs/` so developers can see the exact broken pixel in 2 seconds!
  - **Updating Goldens**: Strictly opt-in via `cargo xtask bless-goldens` (wrapping `KATA_BLESS_GOLDENS=1`) and reviewed visually in PR diffs.

### Layer 5: OOXML (`.docx`) Round-Trip, Schema Validation & Interop Corpus
Three progressive fidelity levels:
1. **Synthetic Round-Trip (`Kata -> .docx -> Kata`)**:
   - Build document via DSL -> Save `.docx` -> Re-open `.docx` -> Assert **semantic AST equality** + **bit-identical `LayoutSnapshot` equality**!
2. **Real Microsoft Word Corpus Round-Trip (`Word .docx -> Kata -> Edit 1 Paragraph -> Save .docx`)**:
   - Curated open/MIT corpus in `tests/corpus/docx/` covering real complex `.docx` documents (tables, headers/footers, footnotes, Track Changes, comments, SmartArt, charts, embedded images, BiDi Arabic/Hebrew, CJK, multi-column newsletters, math equations).
   - Verifies:
     - **Zero crash / zero parse error**.
     - **ECMA-376 Schema Validity**: Output XML passes strict XML well-formedness, OPC relationship integrity, and XSD structural validation.
     - **Passthrough Preservation**: Byte-for-byte hash equality on all untouched OPC parts (`word/diagrams/*`, `word/charts/*`, `word/media/*`, `customXml/*`, `word/vbaProject.bin`) and XML structural preservation on untouched paragraphs.
3. **PDF Export Verification**:
   - Exports corpus documents to `.pdf`, parses the resulting PDF with an independent PDF reader (`lopdf`/`pdf-extract`), verifying: valid PDF header/xref, exact page count, embedded font subsets, extractable Unicode text (ToUnicode CMap!), working hyperlink annotations, and heading outline bookmarks.

### Layer 6: Headless End-to-End UI & Interaction Simulation Tests
- Drives `kata-ui::AppController` directly via a clean scripted test DSL—**no OS display server, no flaky mouse sleeps**:
  ```rust
  let mut app = TestApp::new_blank();
  app.type_text("Hello World");
  app.press_keys(&[Key::Shift, Key::Home]);
  app.click_ribbon("home.font.bold");
  app.press_keys(&[Key::Ctrl, Key::Char('z')]); // Undo bold
  app.assert_paragraph_plain_text(0, "Hello World");
  app.assert_run_is_bold(0, 0, false);
  app.press_keys(&[Key::Ctrl, Key::Char('y')]); // Redo bold
  app.assert_run_is_bold(0, 0, true);
  ```
- Tests full realistic user workflows: IME composition (Japanese/Chinese/Korean), multi-click selection, ruler drag, table Tab row-insertion, clipboard round-trip, Find/Replace dialog, Track Changes toggle/accept/reject, and **WAL Crash Recovery** (write edits -> flush WAL -> drop process abruptly without save -> restart `TestApp` -> verify exact document recovery!).

### Layer 7: Fuzzing & Security Robustness (`cargo-fuzz`)
Word processors open untrusted `.docx`, `.rtf`, and `.html` files from the internet. Fuzz targets run nightly and on parser PRs:
- `fuzz_ooxml_open`: Arbitrary byte slices fed to `kata-ooxml` (ZIP bombs with decompression ratio guard, billion-laughs entity expansion, 10,000-level nested XML, huge `Twip`/`Emu` overflow dimensions, invalid UTF-8, cyclic styles, missing relationships).
- `fuzz_rtf_html_paste`: Malformed clipboard HTML/RTF payloads.
- `fuzz_layout_engine`: Fuzzed valid DOM trees (extreme margins, zero-width columns, giant inline images, deep nested tables, massive `keepNext` chains) asserting zero panics and bounded fuel termination (`INV-13`).
- `fuzz_doc_ops`: Arbitrary operation sequences asserting `INV-01`..`INV-12` never panic or violate invariants.

### Layer 8: Performance & Memory Regression Benchmarks
- **`criterion` micro & macro benchmarks** in `benches/`:
  - `bench_keystroke_incremental_100p`: Typing latency on page 50 of a 100-page doc (Budget: `< 2 ms`).
  - `bench_open_docx_100p` & `bench_open_docx_500p`: Full parse + initial layout (Budget: `< 250 ms` / `< 750 ms`).
  - `bench_full_relayout_100p`: Complete pagination from scratch.
  - `bench_pdf_export_100p`: Vector PDF export (Budget: `< 500 ms`).
  - `bench_search_replace_500p`: Regex & literal find-all across 500 pages.
- **`iai-callgrind` deterministic instruction-count benchmarks** (immune to noisy cloud CI CPU jitter!): Fails CI if instruction count regresses by `> 10%` on critical hot paths (shaping, incremental layout, text insert).
- **Peak RSS Memory Gate**: Automated memory profiler test opens a 100-page fixture and asserts peak RSS `< 150 MB`.

---

## 4. `kata-test-harness` Design

`crates/kata-test-harness` provides ergonomic, reusable test infrastructure across the entire workspace:

```text
crates/kata-test-harness/src/
├── lib.rs
├── doc_builder.rs       # Fluent Rust DSL to construct complex Documents cleanly
├── invariant_auditor.rs # Full INV-01..INV-18 automated verifier
├── proptest_gen.rs      # Arbitrary Document, Style, Table, and DocOp strategies
├── layout_snapshot.rs   # Deterministic FontMode + insta snapshot serializer
├── visual_golden.rs     # Headless Vello renderer + DSSIM/pixel diff + heatmap writer
├── ooxml_oracle.rs      # Round-trip verifier, OPC diff, XSD validator, PDF verifier
└── ui_driver.rs         # Headless TestApp event injector & assertion helpers
```

---

## 5. CI/CD Quality Gates & Developer Workflow

### 5.1 On Every Pull Request (Run Locally & in CI via `cargo xtask ci` — Target Runtime `< 6 min`)
1. `cargo xtask layers` — Programmatically inspects `cargo metadata` to verify zero forbidden crate dependency edges (e.g., `kata-model` or `kata-layout` can never accidentally depend on `kata-ui`, `winit`, or `wgpu`)!
2. `cargo fmt --check` & `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo deny check` (license compliance MIT/Apache-2.0 compatible + RustSec security advisories)
4. `cargo test --workspace` across **Linux, Windows, and macOS** (Layers 1, 2 [standard cases], 3, 5 [fast corpus], 6)
5. Headless Visual Golden Regression Suite (Layer 4) on `vello_cpu` across CI runners + GPU parity check where hardware/software Vulkan is available
6. `iai-callgrind` hot-path regression check (Layer 8)

### 5.2 Nightly Automated Runs
1. Extended `proptest` run (`PROPTEST_CASES=50000`) across all state machines (`INV-01`..`INV-18`)
2. 2-hour `cargo-fuzz` corpus run across all 4 fuzz targets (auto-files issue with minimized crash reproducer on any failure!)
3. Full external Microsoft Word `.docx` compatibility corpus + LibreOffice visual similarity score tracking
4. Full `criterion` + Peak RSS memory trend report published to benchmark dashboard

### 5.3 Feature-to-Regression Traceability Matrix Rule
Whenever a new feature is implemented (e.g., "Multi-column section balancing"), its PR checklist requires:
- [ ] New `TC-*` test cases added to the automated suite matching [07-deep-test-cases-catalog.md](07-deep-test-cases-catalog.md)
- [ ] `Document::assert_invariants()` updated if new structural invariants apply
- [ ] `proptest_gen.rs` updated so random fuzz/property sequences exercise the new feature alongside all existing features (catching cross-feature interactions!)
- [ ] Layout snapshot + visual golden + `.docx` round-trip test added
