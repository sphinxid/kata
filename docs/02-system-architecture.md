# 02 — System Architecture & Cargo Workspace Design

## 1. Architectural Principles

Kata is designed around five strict architectural boundaries that make a massive codebase maintainable, fast, and deeply testable:

1. **Strict Headless Core Separation**: `kata-model`, `kata-layout`, `kata-ooxml`, `kata-io`, and `kata-review` have **zero** GPU, windowing, or OS-GUI dependencies. Every core feature—including full paginated layout and `.docx`/`.pdf` conversion—runs deterministically in headless tests and CLI pipelines.
2. **Unidirectional Data Flow**:
   `User Input / Command -> Transaction (DocOps) -> kata-model (new Document Revision) -> kata-layout (LayoutSnapshot) -> kata-render (Vello Scene) -> Screen / PDF / Print`
3. **Immutable Snapshots & Copy-on-Write (CoW)**: `kata-model` exposes cheap structural snapshots (`Arc`-backed persistent nodes / versioned revisions) so background workers (pagination, spellcheck, autosave, search indexing) read consistent document states with zero lock contention on the UI thread.
4. **Exact Integer Geometry in Core**: All document dimensions, coordinates, line metrics, and page boxes are stored in integer **Twips** (`1/20 pt = 1/1440 in`) and **EMUs** (`1/914400 in`). Floating point is used strictly at the final GPU/screen rasterization boundary.
5. **Test-First Crate Architecture**: `kata-test-harness` sits as a first-class workspace member with access to headless layout, headless GPU/CPU rendering, golden snapshot engines, and OOXML validators.

---

## 2. High-Level System Architecture

```mermaid
flowchart TD
    subgraph App["kata-app (Desktop Shell & CLI)"]
        Window["Window & Lifecycle (winit)"]
        WAL["Autosave & WAL Crash Recovery"]
        CLI["Headless CLI (--export-pdf, --inspect)"]
    end

    subgraph UI["kata-ui (Custom Rust Ribbon & Editor UI)"]
        Ribbon["Ribbon / Toolbars / Dialogs (taffy)"]
        Canvas["Document Canvas & Selection Controller"]
        A11y["Accessibility Tree (accesskit)"]
        IME["Keyboard, Shortcuts & IME Handler"]
    end

    subgraph Render["kata-render (GPU & Vector Backend)"]
        Vello["Vello + wgpu GPU Pipeline"]
        VelloCpu["vello_cpu Fallback & Headless CI Renderer"]
        DisplayList["Shared PageDisplayList"]
    end

    subgraph Core["Headless Core Engine (Zero GUI Dependencies)"]
        Model["kata-model (DOM, Styles, Transactions, Undo)"]
        Layout["kata-layout (Parley/HarfBuzz, Pagination, Tables)"]
        Review["kata-review (Track Changes, Spellcheck, Search)"]
        OOXML["kata-ooxml (.docx/.dotx Lossless Codec)"]
        IO["kata-io (PDF, Print, MD, HTML, RTF, ODT, Clipboard)"]
        MCP["kata-mcp (Phase 6: AI/Agent MCP Server)"]
    end

    Window --> UI
    UI --> Model
    UI --> Review
    UI --> DisplayList
    Canvas --> Layout
    Model --> Layout
    Model --> Review
    Model --> OOXML
    Model --> IO
    Layout --> DisplayList
    Layout --> IO
    DisplayList --> Vello
    DisplayList --> VelloCpu
    CLI --> OOXML
    CLI --> Layout
    CLI --> IO
    MCP --> Model
    MCP --> Layout
    MCP --> OOXML
    WAL --> Model
```

---

## 3. Cargo Workspace & Crate Dependency Graph

```mermaid
graph BT
    primitives["kata-primitives<br/>(Twips, EMUs, Color, NodeId, Errors)"]
    model["kata-model<br/>(DOM, PieceTable, Styles, Ops, Undo)"]
    ooxml["kata-ooxml<br/>(ECMA-376 .docx Codec + Passthrough)"]
    layout["kata-layout<br/>(Shaping, LineBreak, Pagination, Tables)"]
    review["kata-review<br/>(TrackChanges, Spellcheck, Search, Diff)"]
    io["kata-io<br/>(PDF, Print, HTML, MD, RTF, ODT)"]
    render["kata-render<br/>(wgpu + vello + vello_cpu fallback)"]
    ui["kata-ui<br/>(Ribbon, Canvas, Taffy, AccessKit, winit)"]
    mcp["kata-mcp [Phase 6]<br/>(Headless MCP Agent Server)"]
    app["kata-app<br/>(Binary, WAL, Settings, CLI)"]
    harness["kata-test-harness<br/>(Fixtures, Golden Diffs, Proptest, Fuzz)"]
    xtask["xtask<br/>(cargo xtask ci / layers / goldens)"]

    model --> primitives
    ooxml --> model
    layout --> model
    review --> model
    io --> model
    io --> layout
    io --> ooxml
    render --> layout
    ui --> model
    ui --> layout
    ui --> review
    ui --> render
    ui --> io
    mcp --> model
    mcp --> layout
    mcp --> ooxml
    mcp --> io
    app --> ui
    app --> ooxml
    app --> io
    harness --> model
    harness --> layout
    harness --> ooxml
    harness --> io
    harness --> render
    harness --> review
    harness --> ui
```

### 3.1 Crate Responsibilities & Safety Policies

| Crate | Primary Responsibilities | `unsafe` Policy | Key Dependencies |
|-------|--------------------------|-----------------|------------------|
| **`kata-primitives`** | Units (`Twip`, `Emu`, `HalfPt`, `EighthPt`), `Color`, `Rect`, `NodeId`, `RevisionId`, `Locale`, shared error types. | `#![forbid(unsafe_code)]` | `serde`, `thiserror` |
| **`kata-model`** | Canonical Document Tree, Piece Table / Rope text store, Style Registry & Cascade Resolver, Sections, Tables, Floats, Numbering, Fields, Revisions, Comments, Transaction/Command Engine, Undo/Redo stack, Invariant Checker. | `#![forbid(unsafe_code)]` | `slotmap`, `ropey` (or custom piece table), `smallvec`, `indexmap`, `im` / CoW `Arc` |
| **`kata-ooxml`** | OPC ZIP package reader/writer, ECMA-376 XML parser/serializer (`document.xml`, `styles.xml`, `numbering.xml`, `settings.xml`, `footnotes.xml`, `comments.xml`, `header*.xml`, `theme1.xml`, media, relationships), lossless unknown-XML passthrough store. | `#![forbid(unsafe_code)]` | `zip`, `quick-xml`, `roxmltree` (validation) |
| **`kata-layout`** | Font database (`fontique`), BiDi & Unicode segmentation (`unicode-bidi`, `unicode-segmentation`, `unicode-linebreak`), HarfBuzz shaping (`parley` + `swash`/`rustybuzz`), hyphenation, paragraph/line breaking, table solver, float exclusion, footnote balancing, incremental page pagination, hit-testing API, `PageDisplayList` emitter. | `#![forbid(unsafe_code)]` | `parley`, `fontique`, `swash`, `unicode-bidi`, `unicode-linebreak`, `unicode-segmentation`, `hyphenation`, `icu_segmenter` |
| **`kata-review`** | Spellcheck engine (Hunspell dictionaries), incremental Find & Replace (literal, Word wildcards, regex), Track Changes query/accept/reject engine, word/character stats, Document Compare/Diff. | `#![forbid(unsafe_code)]` | `spellbook`, `regex`, `similar` |
| **`kata-io`** | Vector PDF exporter sharing `PageDisplayList`, OS printing adapter, Markdown/HTML/RTF/ODT import & export, system clipboard rich format codecs. | `#![deny(unsafe_code)]` (FFI isolated to print bindings if needed) | `krilla` (pure Rust vector PDF + font subsetting), `pulldown-cmark`, `html5ever`, `arboard`, `image` |
| **`kata-render`** | Converts `PageDisplayList` + UI draw commands into `vello::Scene`; manages `wgpu` device/surface (GPU primary) with automatic **`vello_cpu` software fallback** for older GPUs/VMs/remote desktops and deterministic headless CI visual golden rendering; HiDPI scaling. | `#![deny(unsafe_code)]` | `wgpu`, `vello`, `vello_cpu`, `peniko`, `kurbo`, `image` |
| **`kata-ui`** | Pure-Rust desktop UI toolkit tailored for Word: `winit` event loop, `taffy` flex/grid layout for Ribbon/Panels/Dialogs, custom crisp controls (Ribbon tabs, gallery dropdowns, font/color pickers, rulers, scrollbars, status bar, context menus), caret/selection/drag state machine, `accesskit` accessibility tree, Fluent i18n. | `#![deny(unsafe_code)]` | `winit`, `taffy`, `accesskit`, `accesskit_winit`, `rfd` (native file dialogs), `fluent-bundle` |
| **`kata-mcp`** *(Phase 6)* | Optional headless Model Context Protocol (MCP) server exposing structured DOM inspection, batched transactional edits (`DocOp`), layout queries, and `.docx`/`.pdf` conversion for AI agents. | `#![forbid(unsafe_code)]` | `serde_json`, `tokio` (or sync stdio JSON-RPC) |
| **`kata-app`** | Executable entrypoint, multi-window/tab document manager, WAL autosave & crash recovery daemon, user preferences, structured logging (`tracing`), CLI subcommands (`export`, `inspect`, `validate`). | `#![deny(unsafe_code)]` | `clap`, `tracing`, `tracing-subscriber`, `directories`, `toml` |
| **`kata-test-harness`** | Test DSL / document builders, bundled deterministic fonts loader, headless layout snapshot runner (`insta`), headless `vello_cpu`/GPU visual renderer + pixel/SSIM diff reporter, OOXML round-trip oracle, property-test generators (`proptest`), fuzz harnesses. | `#![deny(unsafe_code)]` | `insta`, `proptest`, `png`, `dssim` / pixel diff |
| **`xtask`** | Workspace automation binary (`cargo xtask ci`, `cargo xtask layers`, `cargo xtask bless-goldens`, `cargo xtask fuzz`) enforcing strict crate layering rules via `cargo metadata`. | `#![forbid(unsafe_code)]` | `cargo_metadata`, `clap` |

---

## 4. Directory Layout

```text
kata/
├── Cargo.toml                  # Workspace manifest, shared dependencies & lints
├── Cargo.lock
├── deny.toml                   # cargo-deny license & security advisory policy
├── rust-toolchain.toml         # Pinned stable MSRV & components
├── LICENSE-APACHE
├── LICENSE-MIT
├── README.md
├── docs/                       # Architecture, PRD, Specs, Test Strategy, Roadmap
├── assets/
│   ├── fonts/                  # Bundled open-source fallback & deterministic test fonts
│   ├── icons/                  # Vector SVG icons for Ribbon & UI
│   ├── locales/                # Fluent (.ftl) localization files
│   └── dictionaries/           # Bundled base Hunspell spellcheck dictionary (en_US)
├── crates/
│   ├── kata-primitives/
│   ├── kata-model/
│   ├── kata-ooxml/
│   ├── kata-layout/
│   ├── kata-review/
│   ├── kata-io/
│   ├── kata-render/
│   ├── kata-ui/
│   ├── kata-mcp/               # Phase 6: Optional MCP server for AI agents
│   ├── kata-app/
│   └── kata-test-harness/
├── xtask/                      # cargo xtask ci / layers / goldens automation
├── tests/
│   ├── corpus/                 # Real-world & synthetic .docx / .html / .rtf test files
│   ├── snapshots/              # Deterministic LayoutTree & OOXML insta snapshots
│   └── golden_images/          # Headless rendered PNG golden baselines
├── fuzz/                       # cargo-fuzz targets (ooxml, rtf, html, layout)
└── benches/                    # Criterion performance & memory regression suites
```

---

## 5. Threading & Concurrency Model

A word processor feels instant only when the UI/render thread never blocks on I/O, full-document pagination, or spellcheck.

```mermaid
flowchart LR
    UI["Main Thread (winit + kata-ui + kata-render)<br/>60–120 FPS Event Loop"]
    LayoutW["Layout Worker Thread(s)<br/>Incremental Pagination & Shaping"]
    IoW["I/O & Autosave Worker<br/>WAL Flush, .docx Save, PDF Export"]
    ProofW["Proofing & Index Worker<br/>Spellcheck, Word Count, Search Index"]

    UI -- "Arc&lt;DocumentSnapshot&gt; + Viewport Hint" --> LayoutW
    LayoutW -- "Arc&lt;LayoutSnapshot&gt; (Visible Pages First)" --> UI
    UI -- "Committed Transaction Ops" --> IoW
    UI -- "Arc&lt;DocumentSnapshot&gt;" --> ProofW
    ProofW -- "Squiggles / Stats / Search Hits" --> UI
```

### Key Concurrency Rules
- **Single Writer for Document State**: All document mutations happen synchronously as fast atomic transactions (`< 0.2 ms`) on the document controller, producing an incremented `RevisionId` and an immutable `Arc<DocumentSnapshot>`.
- **Synchronous Fast-Path vs. Asynchronous Background Pagination**:
  - Editing the currently visible paragraph executes an **incremental single-paragraph layout fast-path** (`< 2 ms`) so the typed character appears on the **exact same frame** with zero flicker.
  - Downstream page reflow (e.g., typing on page 3 shifts pages 4–400) runs asynchronously on the Layout Worker with cancellation tokens: if a newer `RevisionId` arrives mid-reflow, the worker immediately aborts stale work and restarts from the dirty checkpoint.
- **Zero Blocking Disk I/O on Main Thread**: File open, `.docx` serialization, WAL fsync, PDF export, and image decoding run exclusively on background workers with progress notifications.

---

## 6. Crash Recovery & Write-Ahead Logging (WAL)

Word users expect zero lost work if the OS crashes, power fails, or the app terminates unexpectedly.

1. **Journal File**: Every open dirty document maintains an append-only binary WAL file (`<app_data>/recovery/<doc_uuid>.kata-wal`) storing:
   - Header: original file path, file hash at open time, base revision ID, schema version.
   - Records: length-prefixed, CRC32-checksummed serialized `Transaction` batches (the exact same `DocOp` primitives used by Undo/Redo).
2. **Flush Policy**: Committed transactions are buffered and flushed asynchronously to the WAL every `1,500 ms` (or after 32 edits), keeping data loss bounded to `< 2 seconds` without hurting typing latency.
3. **Clean Save / Close**: Atomic save writes `.docx` to a sibling temp file (`<name>.kata.tmp`), `fsync`s, atomically renames over the target, and truncates/removes the WAL file.
4. **Startup Recovery**: On launch, `kata-app` scans `<app_data>/recovery/`. For any orphaned WAL, it loads the base `.docx` (or empty doc), replays all CRC-valid WAL transactions cleanly via `kata-model`, and presents a familiar Word-style **Document Recovery Pane** allowing the user to compare, save, or discard recovered drafts.

---

## 7. Cross-Platform Strategy

| Subsystem | Linux | Windows | macOS |
|-----------|-------|---------|-------|
| **Windowing & Input** | `winit` (Wayland primary + X11 fallback) | `winit` (Win32) | `winit` (Cocoa/AppKit) |
| **GPU / Fallback Backend** | Vulkan (`wgpu` + `vello`), automatic `vello_cpu` fallback (VMs/older GPUs) | DirectX 12 (`wgpu` + `vello`), Vulkan & `vello_cpu` fallback | Metal (`wgpu` + `vello`), `vello_cpu` fallback |
| **Font Discovery (`fontique`)** | Fontconfig | DirectWrite | CoreText |
| **Accessibility (`accesskit`)** | AT-SPI2 | UI Automation (UIA) | NSAccessibility |
| **File Dialogs (`rfd`)** | XDG Desktop Portal / GTK | IFileDialog (Win32) | NSOpenPanel / NSSavePanel |
| **Printing** | CUPS (vector PDF spooling) | Win32 XPS / Print Spooler | Cocoa NSPrintOperation (PDF) |
| **Shortcuts** | `Ctrl+...` (Word standard) | `Ctrl+...` (Word standard) | `Cmd+...` (Word for Mac standard) |

---

## 8. Headless CLI Mode

Because the core engine is completely headless, `kata-app` ships with built-in CLI subcommands that power both user automation and our automated test suite:

```bash
# Deterministic PDF export (same layout engine as GUI)
kata export input.docx --output output.pdf --fonts ./custom-fonts

# Dump deterministic LayoutTree JSON for debugging or regression testing
kata inspect-layout input.docx --output layout.json --deterministic-fonts

# Validate .docx structure and test lossless round-trip integrity
kata validate input.docx --roundtrip-check
```
