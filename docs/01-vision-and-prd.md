# 01 — Product Vision, Requirements & Microsoft Word Parity Matrix

## 1. Product Vision

**Kata** aims to be the definitive open-source, native desktop replacement for Microsoft Word—written **100% in Rust**.

Existing open-source word processors either suffer from decades-old C++ architectures with slow UI and fragile `.docx` layout compatibility, or rely on browser-based DOM editors that cannot achieve true paginated print-grade typography. Kata solves this by combining:

1. **Microsoft Word Mental Model & Visual Parity**: Users coming from Microsoft Word should feel immediately at home—familiar Ribbon organization, identical keyboard shortcuts, predictable style inheritance, and faithful `.docx` pagination.
2. **Deterministic, Print-Grade Layout Engine**: A purpose-built headless pagination and typography engine using exact integer units (Twips and EMUs), guaranteeing that what you see on screen matches printed output and exported PDFs to the fraction of a point.
3. **Instant, Fluid Performance**: Pure Rust memory safety + GPU-accelerated vector rendering (`wgpu` + `vello`) + incremental layout caching so a 500-page document opens in under half a second and edits at 120 FPS.
4. **Non-Destructive OOXML Interoperability**: Opening a complex corporate `.docx` created in Microsoft Word, editing one paragraph, and saving it back must preserve unsupported elements (SmartArt, charts, macros, custom XML) without data loss.
5. **Engineering Rigor via Deep Automated Testing**: Word processing has notorious subtle regressions (broken line wrapping, lost styles, corrupted undo stacks, pagination infinite loops). Every subsystem is built behind strict invariants, golden snapshots, and fuzzers.

---

## 2. Target Users & Use Cases

| Persona | Primary Needs |
|---------|---------------|
| **Knowledge Workers & Office Users** | Open/edit `.docx` files exchanged with Microsoft Word users without formatting breakage; familiar Ribbon UI; Track Changes & Comments; PDF export. |
| **Academic & Technical Writers** | Long documents (100–1,000+ pages), strict styles, TOC/cross-references, footnotes/endnotes, captions, OMML equations, zero lag. |
| **Legal & Business Teams** | Document comparison, Track Changes with author attribution, exact pagination stability, headers/footers, section breaks, printing accuracy. |
| **Linux / Open-Source Desktop Users** | A fast, modern, native, truly Word-compatible desktop editor without WINE, VMs, or cloud subscriptions. |
| **Developers & Automation Pipelines** | Headless CLI mode for deterministic `.docx -> .pdf` rendering, layout inspection, and document generation. |

---

## 3. Microsoft Word Feature Parity Matrix

Priority tiers map directly to the [Implementation Roadmap](08-implementation-roadmap.md):
- **P0 (MVP Core — Phases 1–2)**: Essential editing, styling, pagination, and saving.
- **P1 (Daily Driver — Phases 3–4)**: Full `.docx` fidelity, PDF/print, tables, images, headers/footers, lists, footnotes.
- **P2 (Professional Word Parity — Phase 5)**: Complete Ribbon, Track Changes, comments, spellcheck, Find/Replace, multi-column.
- **P3 (Full Suite Parity — Phase 6+)**: Equations (OMML), mail merge, TOC/fields/indexes, drawings/shapes, templates, extensibility.

### 3.1 Document Structure & Editing

| Feature | Word Behavior | Priority |
|---------|--------------|----------|
| Rich text editing (UTF-8, grapheme clusters, BiDi, CJK) | Full Unicode editing, IME composition, RTL/LTR mixing | P0 |
| Multi-level transactional Undo / Redo | Grouped typing coalescing + compound atomic operations | P0 |
| Paragraphs, soft line breaks (`Shift+Enter`), page breaks (`Ctrl+Enter`) | Distinct semantic breaks matching Word | P0 |
| Section breaks (Next Page, Continuous, Even Page, Odd Page) | Per-section page geometry, columns, headers/footers | P1 |
| Clipboard (Copy/Cut/Paste, Paste Plain Text, Keep Source/Merge Formatting) | Rich internal + HTML + RTF + Plain Text clipboard | P1 |
| Bookmarks & Hyperlinks (external URLs, internal bookmark anchors) | `Ctrl+Click` navigation, tooltip, style application | P1 |
| Multi-level Lists (Bulleted, Numbered, Outline/Multilevel, Restart/Continue) | OOXML `numbering.xml` abstract/concrete num definitions | P1 |
| Find & Replace (Literal, Case, Whole Word, Format-aware, Word Wildcards, Regex) | Incremental highlight all + step replace + Replace All | P2 |
| Fields (`PAGE`, `NUMPAGES`, `DATE`, `TOC`, `REF`, `SEQ`, `HYPERLINK`, `STYLEREF`) | Field codes toggle (`Alt+F9`), update fields (`F9`) | P2–P3 |
| Table of Contents, List of Figures, Cross-References, Index | Auto-generated & refreshable from Heading styles / captions | P3 |
| AutoCorrect & Smart Quotes | Configurable automatic replacement on space/punctuation | P2 |
| Content Controls (Structured Document Tags — SDTs) | Passthrough in P1; interactive editing in P3 | P1/P3 |

### 3.2 Typography & Formatting

| Feature | Word Behavior | Priority |
|---------|--------------|----------|
| Font family, size (half-points), bold, italic, underline (17 styles + color), strikethrough, double-strikethrough | Exact half-point sizing, Word underline variants | P0 |
| Superscript, subscript, All Caps, Small Caps, Hidden text | Accurate baseline shift & glyph scaling | P0 |
| Text color, Highlight color, Character shading & borders | Theme colors + tints/shades + direct RGB | P0 |
| Paragraph alignment (Left, Center, Right, Justify, Distributed) | Word justification rules including last-line behavior | P0 |
| Paragraph indentation (Left, Right, First-line, Hanging) & spacing (Before/After, Auto) | Exact twip precision, contextual spacing collapse | P0 |
| Line spacing (Single, 1.5, Double, At Least, Exactly, Multiple) | Word font-metric line height calculation | P0 |
| Tab stops (Left, Center, Right, Decimal, Bar) + Leaders (dots, dashes, underscores) | Default tab interval + per-paragraph overrides | P1 |
| Full Style Hierarchy (Paragraph, Character, Linked, Table, List styles) | Exact Word cascade + toggle-property XOR rules | P0–P1 |
| Document Themes (`theme1.xml`: font schemes & color palettes) | Live theme switching updating all theme-bound formatting | P2 |
| OpenType features (Kerning, Ligatures, Stylistic Sets, Number Forms) | Full HarfBuzz shaping support | P1 |
| Automatic & Manual Hyphenation (Soft hyphen `U+00AD`, Non-breaking hyphen/space) | Language-tagged dictionary hyphenation | P2 |
| Drop Caps, Text Effects (Outline/Shadow/Glow), Character Spacing/Scale | Visual parity with Word text effects | P3 |

### 3.3 Page Layout & Pagination

| Feature | Word Behavior | Priority |
|---------|--------------|----------|
| Page sizes (Letter, A4, Legal, Custom), Orientation (Portrait/Landscape), Margins, Gutter | Per-section configuration | P0 |
| Pagination control: Widow/Orphan, Keep with Next, Keep Lines Together, Page Break Before | Exact Word pagination rules with loop prevention | P0 |
| Headers & Footers (Default, Different First Page, Different Odd & Even, Link to Previous) | Dynamic height expansion pushing body margins down | P1 |
| Footnotes & Endnotes (Numbering formats, separator line, continuation across pages) | Automatic footnote splitting & page-bottom balancing | P1 |
| Multi-column layouts (1–N columns, equal/custom widths, spacing, separator line, column breaks) | Continuous section balancing | P2 |
| Page Borders, Page Background Color, Watermarks (Text & Image) | Rendered behind body content in Print/PDF | P2 |
| Line Numbers (Continuous, Restart each page/section) | Margin-rendered line numbering | P3 |

### 3.4 Tables

| Feature | Word Behavior | Priority |
|---------|--------------|----------|
| Grid tables (Insert/Delete rows & columns, resize column widths & row heights) | Exact OOXML `tblGrid` + `gridSpan` + `vMerge` | P1 |
| Merged & Split cells (Horizontal and vertical spanning) | Full span geometry & cursor navigation across merged cells | P1 |
| Nested tables (Tables inside table cells) | Arbitrary nesting depth with bounded layout | P1 |
| Cell formatting (Vertical alignment, margins/padding, text direction, borders, shading) | Border conflict resolution (Word border priority rules) | P1 |
| Table pagination (Allow/Disallow row split across pages, Repeat Header Rows) | Automatic header row repetition on every overflow page | P1 |
| AutoFit (Fixed width, AutoFit to Contents, AutoFit to Window) | Two-pass min/max content width solver | P1–P2 |
| Table Styles (Banded rows/columns, First/Last row/column conditional formatting) | OOXML `tblStylePr` conditional priority order | P2 |
| Floating Tables (Text wrapping around tables) | Anchored table positioning | P3 |
| Table Formulas (`SUM(ABOVE)`, `AVERAGE(LEFT)`, etc.) | Formula field evaluation inside cells | P3 |

### 3.5 Objects, Graphics & Math

| Feature | Word Behavior | Priority |
|---------|--------------|----------|
| Inline images (PNG, JPEG, WebP, SVG, BMP, TIFF, GIF) with resize & crop | DrawingML `wp:inline` support | P1 |
| Floating images & Text Wrapping (Square, Tight, Through, Top & Bottom, Behind, In Front) | DrawingML `wp:anchor`, relative positioning, contour wrapping | P2 |
| Shapes & Text Boxes (Rectangles, arrows, lines, callouts, rotation, fill/stroke) | DrawingML `wps:wsp` shapes with editable rich text inside | P2–P3 |
| Equations (Office Math Markup Language — OMML) | Native math layout engine + LaTeX-style linear input | P3 |
| Charts & SmartArt | Lossless XML passthrough + fallback preview in P1; native rendering in P3 | P1/P3 |

### 3.6 Review, Proofing & Collaboration

| Feature | Word Behavior | Priority |
|---------|--------------|----------|
| Word Count, Character Count, Page/Paragraph/Line statistics (Live in Status Bar) | Real-time incremental stats + selection stats | P1 |
| Spellcheck (Red squiggly underline, context menu suggestions, custom dictionary) | Hunspell-compatible dictionaries (`spellbook`) per text run language | P2 |
| Track Changes (Insertions, Deletions, Formatting changes, Author + Timestamp) | OOXML `w:ins` / `w:del` / `w:rPrChange`, Markup modes (All/Simple/No/Original), Accept/Reject | P2 |
| Comments & Threaded Replies (Margin balloons, resolve/reopen, anchor ranges) | OOXML `comments.xml` + `commentsExtended.xml` | P2 |
| Document Compare & Combine | Structural diff generating tracked-changes view | P3 |
| Document Protection (Read-only, Track Changes lock, Password encryption Agile/Standard) | OOXML encrypted package (`EncryptedPackage`) support | P3 |

### 3.7 File Formats, Printing & CLI

| Feature | Word Behavior | Priority |
|---------|--------------|----------|
| `.docx` (OOXML ECMA-376 Strict & Transitional) Read & Write | Lossless round-trip of unknown XML parts, media, relationships | P1 |
| `.dotx` Templates | Create new documents from templates without overwriting template | P2 |
| `.pdf` Export (Vector text, embedded font subsets, hyperlinks, bookmarks/outline, PDF/A option) | Pure Rust vector PDF generation sharing `kata-layout` output | P1 |
| Native OS Printing (Print preview, page range, copies, duplex, paper size) | Cross-platform print spooler integration (CUPS, Win32 Print, Cocoa NSPrint) | P1 |
| Import / Export: `.txt`, `.md` (CommonMark/GFM), `.html` | Clean semantic conversion | P1 |
| Import / Export: `.rtf` and `.odt` (OpenDocument Text) | Interoperability with LibreOffice and legacy tools | P2–P3 |
| Headless CLI (`kata --export-pdf`, `kata --inspect-layout`, `kata --validate-docx`) | Scriptable CI/automation & testing entrypoints | P1 |

### 3.8 UI, UX & Accessibility

| Feature | Word Behavior | Priority |
|---------|--------------|----------|
| Word-familiar Ribbon UI (File, Home, Insert, Design, Layout, References, Review, View + Contextual tabs) | Collapsible ribbon, Quick Access Toolbar, Tell-Me / Command Palette | P1–P2 |
| View Modes (Print Layout, Draft, Web Layout, Read Mode, Focus Mode, Side-by-Side) | Zoom slider (10%–500%), Fit Page, Fit Width, Multi-page grid | P0–P2 |
| Horizontal & Vertical Rulers (Margins, Indents, Tab stops, Table columns) | Interactive drag handles with live guide lines | P1 |
| Navigation Pane (Headings Outline, Page Thumbnails, Search Results) | Instant jump & drag-to-reorder heading sections | P2 |
| Accessibility (Screen readers, keyboard-only navigation, High Contrast, UI scaling) | `accesskit` native bridge on Linux (AT-SPI), Windows (UIA), macOS (NSAccessibility) | P1–P2 |
| Themes & Localization | Light, Dark, Dark-Page mode, System theme; Fluent (`fluent-rs`) i18n | P1–P2 |
| Autosave & Crash Recovery | Transparent WAL journaling with automatic recovery prompt after crash | P1 |

---

## 4. Non-Functional Requirements (Hard Measurable Budgets)

Every NFR below is enforced via automated benchmarks in `kata-test-harness` (see [06-testing-and-regression-strategy.md](06-testing-and-regression-strategy.md)):

| Metric | Target Budget | Measurement Method |
|--------|---------------|--------------------|
| **Cold Application Startup** (empty window ready for input) | `< 150 ms` | Automated startup harness on mid-range desktop |
| **Keystroke-to-Glass Latency** (typing in a 100-page document) | `< 8 ms` (p99 `< 16 ms`) | Frame timing telemetry in headless & GPU harness |
| **Incremental Relayout** (single paragraph edit) | `< 2 ms` (p99 `< 4 ms`) | `criterion` benchmark on `kata-layout` |
| **Document Load Time** (100-page `.docx` with styles & tables) | `< 250 ms` | End-to-end parse + initial visible-page layout |
| **Document Load Time** (500-page `.docx` novel/manual) | `< 750 ms` | Streaming parse + background pagination |
| **Memory Footprint** (empty document) | `< 45 MB` RSS | OS memory profiler |
| **Memory Footprint** (100-page text+table document) | `< 150 MB` RSS | OS memory profiler |
| **PDF Export Speed** (100-page document) | `< 500 ms` | `kata --export-pdf` benchmark |
| **Zero Data Loss on Crash** | Max `< 2 s` of unsaved keystrokes | WAL crash-recovery integration tests |
| **Cross-Platform Layout Determinism** | `0 twips` variance with identical fonts across Linux/Windows/macOS | CI layout snapshot comparison matrix |
| **Memory Safety** | `#![forbid(unsafe_code)]` in `kata-model`, `kata-layout`, `kata-ooxml`, `kata-review` | Compiler lint enforced in CI |

---

## 5. Explicit Non-Goals (For v1.0)

To keep Kata focused and shippable at world-class quality:
- **No legacy binary `.doc` (Word 97–2003 OLE2) writer**: Read-only import may be explored post-v1.0 as an optional crate; native format is `.docx`.
- **No VBA runtime in v1.0**: VBA macros in `.docm` files are preserved untouched on round-trip (passthrough), never executed (also a major security win). Future scripting will use a sandboxed WASM/Lua plugin API.
- **No cloud-mandatory accounts or telemetry**: Kata is 100% local-first, offline-capable, zero-telemetry software. Real-time CRDT multiplayer collaboration is designed for cleanly in the operation log (Phase 7+), never forced on single users.
