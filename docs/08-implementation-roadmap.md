# 08 — Phased Implementation Roadmap & Definition of Done

Kata will be implemented incrementally across **7 disciplined phases (Phase 0 through Phase 6)**. Every phase produces a runnable, verifiable milestone with a strict **Definition of Done (DoD)** backed by automated `TC-*` test cases from [07-deep-test-cases-catalog.md](07-deep-test-cases-catalog.md).

```mermaid
flowchart LR
    P0["Phase 0<br/>Workspace, CI &<br/>Test Harness"] --> P1["Phase 1<br/>Core DOM, Styles &<br/>Basic GPU Editor"]
    P1 --> P2["Phase 2<br/>True WYSIWYG<br/>Pagination & Typography"]
    P2 --> P3["Phase 3<br/>Lossless .docx,<br/>PDF & Print"]
    P3 --> P4["Phase 4<br/>Tables, Lists, Images,<br/>H/F & Footnotes"]
    P4 --> P5["Phase 5<br/>Full Ribbon UI, Review,<br/>Track Changes & Spell"]
    P5 --> P6["Phase 6<br/>Full Word Parity,<br/>OMML, A11y & v1.0"]
```

---

## Phase 0 — Repository Scaffolding, CI & Test Harness First

**Goal**: Establish rock-solid engineering rails so the very first line of feature code runs inside a deterministic, regression-protected pipeline.

### Deliverables
- Initialize Git repository, dual `LICENSE-MIT` / `LICENSE-APACHE`, `rust-toolchain.toml`, `deny.toml`, `.github/workflows/ci.yml` (Linux, Windows, macOS matrix).
- Create Cargo workspace skeleton for all core crates (`kata-primitives` through `kata-test-harness`) plus `xtask/` with `#![forbid(unsafe_code)]` lints on core crates.
- Build `xtask` automation (`cargo xtask ci`, `cargo xtask layers` enforcing strict architectural layer boundaries via `cargo metadata`, `cargo xtask bless-goldens`).
- Bundle pinned open-source deterministic test fonts in `assets/fonts/` (`Carlito`, `Caladea`, `Liberation Serif/Sans/Mono`, `Noto Sans`).
- Build foundational `kata-test-harness`:
  - `Document` fluent test DSL (`doc_builder.rs`)
  - `Document::assert_invariants()` scaffold (`INV-01`..`INV-18`)
  - `insta` deterministic layout snapshot helper
  - Headless `vello_cpu` + `wgpu`/`vello` dual-backend offscreen PNG renderer + pixel/DSSIM visual diff reporter
  - Initial `criterion` benchmark harness & `cargo-fuzz` workspace skeleton.

### Definition of Done
- `cargo xtask ci` (covering `cargo xtask layers`, `fmt`, `clippy -D warnings`, `cargo deny check`, and `cargo test --workspace`) passes green on Linux, Windows, and macOS.
- Smoke visual golden test renders a test rectangle + deterministic text glyph via headless `vello_cpu` (and GPU `vello` parity check) and verifies pixel-diff pass & failure heatmap generation.

---

## Phase 1 — Core Document Model, Style Cascade & Basic Interactive Editor

**Goal**: A launchable pure-Rust GPU desktop app where you can type, select, format text, apply styles, and undo/redo smoothly at 120 FPS.

### Deliverables
- `kata-primitives`: Exact `Twip`, `Emu`, `HalfPt`, `EighthPt`, `Line240`, `Pct50`, `Color`, `Rect`, `NodeId`.
- `kata-model`: Canonical Document Tree, UTF-8/grapheme-safe paragraph text buffers, full 8-level Style Cascade with Word toggle-property XOR rules, atomic invertible `Transaction`/`DocOp` engine, Undo/Redo with typing coalescing.
- `kata-layout` (MVP): `parley` + `fontique` shaping, BiDi (UAX #9), UAX #14 greedy line breaking, single-page flow, hit-testing, caret geometry & Upstream/Downstream affinity.
- `kata-render` + `kata-ui` (MVP): `winit` + `wgpu` + `vello` window with automatic `vello_cpu` fallback (`TC-UI-008`), crisp vector document canvas, caret blinking, mouse click/drag/double/triple-click selection, keyboard editing + core shortcuts (`Ctrl+B/I/U/Z/Y/A/C/X/V`), IME preedit/commit, minimal Home toolbar + Status Bar.
- `kata-app`: WAL crash recovery journal & atomic save infrastructure.

### Mandatory Test Cases Passing Before Phase 2
- `TC-DOM-001` through `TC-DOM-010` (including `proptest` random edit/undo fuzzing)
- `TC-STY-001`, `TC-STY-002`, `TC-STY-003`, `TC-STY-007`, `TC-STY-008`
- `TC-LAY-001`, `TC-LAY-002`, `TC-LAY-003`, `TC-LAY-017`
- `TC-UI-002`, `TC-UI-003`, `TC-UI-008`, `TC-REC-001`, `TC-REC-002`

---

## Phase 2 — True WYSIWYG Pagination, Typography & Incremental Relayout

**Goal**: Full multi-page Word-grade pagination engine with incremental checkpointing and deterministic cross-platform layout.

### Deliverables
- `kata-layout`:
  - Page sizes, margins, orientation, section breaks (Next Page, Continuous, Even, Odd)
  - All 6 line spacing modes (`Single`, `1.5`, `Double`, `Multiple`, `AtLeast`, `Exactly`)
  - All 5 tab stop types (`Left`, `Center`, `Right`, `Decimal`, `Bar`) + leaders
  - Justification (including `Shift+Enter` compatibility rules) & paragraph spacing collapse
  - Widow/orphan control, `keepLines`, `keepNext`, `pageBreakBefore`
  - Strict forward-progress & fuel-budget termination guarantees (`INV-13`)
  - Paragraph layout cache + Page Checkpointing + Early Stopping (`INV-14`: Incremental == Full Equivalence!)
- `kata-ui`: Print Layout / Draft / Web Layout view modes, Zoom (10%–500%), Fit Page/Width, Formatting Marks (`¶`), interactive Horizontal & Vertical Rulers (margins, indents, tab stops).

### Mandatory Test Cases Passing Before Phase 3
- `TC-LAY-004` through `TC-LAY-009`, `TC-LAY-014` through `TC-LAY-018`
- `TC-UI-004`
- `TC-PERF-001` (`< 2 ms` incremental keystroke latency on 100-page doc)
- `TC-FUZZ-004` (pathological layout fuzzer clean)

---

## Phase 3 — Lossless `.docx` (OOXML) Fidelity, PDF Export & Native Printing

**Goal**: Kata becomes a genuinely useful everyday `.docx` editor that interoperates safely with Microsoft Word and exports publication-grade PDFs.

### Deliverables
- `kata-ooxml`:
  - Full ECMA-376 Strict & Transitional `.docx` reader & writer (`document.xml`, `styles.xml`, `settings.xml`, `fontTable.xml`, `theme1.xml`, `docProps/*`, `media/*`)
  - Tier 2 (`UnknownXmlBag`) & Tier 3 (`OoxmlPassthroughStore`) lossless preservation of unsupported Word XML & OPC parts
  - Embedded `.odttf` font de-obfuscation
  - Security limits (ZIP bomb ratio guard, XML nesting depth limit, entity expansion defense)
- `kata-io`:
  - Pure Rust vector PDF exporter (`krilla`) consuming `PageDisplayList` with embedded font subsets, ToUnicode CMaps, clickable hyperlinks, and heading outline bookmarks
  - Cross-platform OS Print dialog & print spooling (CUPS / Win32 / Cocoa)
  - Markdown, HTML, and Plain Text import/export + Rich Clipboard (Internal / HTML / RTF / Plain + 3 Paste modes)
- `kata-app`: Headless CLI (`kata export`, `kata inspect-layout`, `kata validate`) + Atomic file save (`TC-REC-003`).

### Mandatory Test Cases Passing Before Phase 4
- `TC-OOX-001` through `TC-OOX-008` (including real Word `.docx` corpus + passthrough SHA-256 verification!)
- `TC-STY-004` (Theme switching)
- `TC-IO-001` through `TC-IO-005`
- `TC-REC-003`
- `TC-PERF-002`, `TC-PERF-004`
- `TC-FUZZ-001`, `TC-FUZZ-002`, `TC-FUZZ-003`

---

## Phase 4 — Tables, Lists, Images/Floats, Headers/Footers & Footnotes

**Goal**: Complete structural parity for business reports, contracts, books, and academic papers.

### Deliverables
- **Tables**: Full `tblGrid`, `gridSpan`, `vMerge`, nested tables, AutoFit (Fixed/Contents/Window), OOXML border conflict resolution, conditional Table Styles, cross-page row splitting, `cantSplit`, repeating `tblHeader` rows, interactive cell/row/column editing & mouse resize.
- **Lists**: Full `numbering.xml` abstract/concrete numbering, multi-level outlines (`1.1.2`), `Tab`/`Shift+Tab` promote/demote, Restart/Continue numbering.
- **Images & Floating Objects**: Inline images (PNG/JPEG/WebP/SVG) with resize/crop, floating anchored images with `Square`/`Tight`/`TopAndBottom`/`Behind`/`InFront` wrapping, anchor page following, basic DrawingML shapes & rich Text Boxes.
- **Headers, Footers & Footnotes**: Default/First/Odd-Even/Linked headers & footers with dynamic expansion, Footnotes & Endnotes with oscillation-proof splitting and continuation separators, live Fields (`PAGE`, `NUMPAGES`, `DATE`, `STYLEREF`), Bookmarks & Hyperlinks.

### Mandatory Test Cases Passing Before Phase 5
- `TC-TBL-001` through `TC-TBL-007`
- `TC-STY-005`, `TC-STY-006`
- `TC-LAY-010`, `TC-LAY-011`, `TC-LAY-012`
- `TC-OBJ-001` through `TC-OBJ-004`
- `TC-PERF-003` (`< 150 MB` peak RSS for 100-page doc with tables & images)

---

## Phase 5 — Full Ribbon UI, Review, Track Changes, Spellcheck & Multi-Column

**Goal**: Complete professional Microsoft Word desktop experience.

### Deliverables
- **Full Word Ribbon UI**: All primary tabs (`File` Backstage, `Home`, `Insert`, `Design`, `Layout`, `References`, `Review`, `View`) + Contextual tabs (`Table Design/Layout`, `Picture Format`, `Header & Footer`), Quick Access Toolbar, Command Palette ("Tell Me"), Navigation Pane (Headings + Page Thumbnails + Search), Light / Dark / Dark-Page / High-Contrast themes.
- **Review & Proofing (`kata-review`)**:
  - Track Changes (`w:ins`, `w:del`, `w:rPrChange`, All/Simple/No/Original markup, Accept/Reject + Undo)
  - Comments & Threaded Replies with margin balloons & resolve/reopen
  - Multi-language Hunspell spellcheck (`spellbook`) with red squiggles, right-click suggestions, custom dictionary
  - Full Find & Replace (Case, Whole Word, Format-aware, Word Wildcards, Regex, Replace All)
  - Live Word/Character/Page statistics
- **Layout Polish**: Multi-column continuous section balancing, automatic dictionary hyphenation, page borders & watermarks, AutoCorrect & Smart Quotes.

### Mandatory Test Cases Passing Before Phase 6
- `TC-REV-001` through `TC-REV-007`
- `TC-LAY-013`
- `TC-UI-001`, `TC-UI-005`, `TC-UI-007`

---

## Phase 6 — Full Suite Parity, Accessibility, Interop Polish & v1.0 Release

**Goal**: Achieve production v1.0 readiness with full accessibility, advanced document features, and broad interoperability.

### Deliverables
- **Advanced Word Features**:
  - OMML Math Equations (`<m:oMath>`) layout + LaTeX-style linear input (`TC-OBJ-005`)
  - Auto-updating Table of Contents (`TOC`), Cross-References (`REF`), Captions (`SEQ`), Index, and Table Formulas
  - Document Compare & Combine (structural diff -> Track Changes)
  - `.dotx` Templates, Mail Merge (CSV/JSON data sources), Password-encrypted OOXML (`EncryptedPackage`)
  - `.rtf` and `.odt` import/export converters
- **AI & Agent Automation (`kata-mcp`)**:
  - Dedicated headless `kata-mcp` crate exposing a Model Context Protocol (MCP) server over stdio JSON-RPC for structured document inspection, batched transactional edits (`DocOp`), layout queries, and `.docx`/`.pdf` export (`TC-IO-006`).
- **Accessibility & i18n**: Complete `accesskit` screen-reader tree for Ribbon + Document (`TC-UI-006`), full keyboard-only navigation audit, Fluent localization framework (`en-US` + initial community locales).
- **Hardening & Packaging**:
  - 72-hour continuous fuzzing campaign with zero unresolved crashes
  - 100+ document real-world Word corpus verification
  - Native installers & distribution packages: Linux (`.deb`, `.rpm`, Flatpak, AppImage), Windows (`.msi` / `.exe`), macOS (Universal `.dmg` signed).
