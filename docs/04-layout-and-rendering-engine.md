# 04 — Typography, Pagination & GPU Rendering Engine Design

## 1. Core Design Principle: One Layout Engine for Screen, Print, and PDF

Microsoft Word's defining characteristic is **true WYSIWYG pagination**: line breaks, page breaks, headers, footers, footnotes, and tables appear in the exact same position on screen, on paper, and in exported PDFs.

Kata achieves this by making `kata-layout` produce an immutable, platform-independent **`LayoutSnapshot`** composed of integer-twip **`PageDisplayList`** primitives:

```mermaid
flowchart LR
    Doc["Arc&lt;DocumentSnapshot&gt;"] --> StyleRes["Style Cascade Resolver"]
    StyleRes --> Shaper["BiDi + Script + HarfBuzz Shaper<br/>(parley + fontique + swash)"]
    Shaper --> LineBreak["Paragraph Line Breaker<br/>(Tabs, Hyphenation, Justification)"]
    LineBreak --> Paginator["Pagination & Flow Engine<br/>(Tables, Floats, Footnotes, Columns, H/F)"]
    Paginator --> Snapshot["LayoutSnapshot<br/>(Pages, LineBoxes, HitTest Index, PageDisplayList)"]

    Snapshot --> GPU["kata-render: Vello + wgpu<br/>(Interactive 120 FPS GPU)"]
    Snapshot --> CPU["kata-render: vello_cpu<br/>(Software Fallback & CI Goldens)"]
    Snapshot --> PDF["kata-io: krilla Vector PDF<br/>(Embedded Subsets & Links)"]
    Snapshot --> Print["kata-io: OS Print Spooler"]
```

Because **GPU Screen**, **Headless PNG**, **PDF**, and **Print** all consume the exact same `PageDisplayList` (glyph IDs + font IDs + integer twip positions + vector paths + image draws), visual divergence between editing and printing is architecturally impossible.

---

## 2. Font Management & Deterministic Metric Compatibility

### 2.1 Font Resolution (`fontique`)
- Discovers OS system fonts via Fontconfig (Linux), DirectWrite (Windows), and CoreText (macOS).
- Supports **embedded OOXML fonts** (`.odttf` de-obfuscation per ECMA-376) and document-bundled fonts.
- Implements **metric-compatible open-source substitution** when proprietary Windows/Office fonts are absent on Linux/macOS:
  - `Calibri` -> `Carlito` (exact glyph advance metrics!)
  - `Cambria` -> `Caladea`
  - `Times New Roman` -> `Liberation Serif`
  - `Arial` -> `Liberation Sans`
  - `Courier New` -> `Liberation Mono`
  - `Symbol` / `Wingdings` -> OpenSymbol / Noto Symbols fallback
  - Full Unicode fallback chain via `Noto Sans` / `Noto Serif` / `Noto Color Emoji` for Arabic, Hebrew, Devanagari, CJK, Thai, Emoji.

### 2.2 Deterministic Test Mode (`FontMode::DeterministicOnly`)
- For CI and automated regression tests, `kata-layout` disables OS font discovery entirely and loads **only** the version-pinned fonts bundled in `assets/fonts/`.
- Combined with integer Twip layout arithmetic, this guarantees **0-twip difference** in line breaks and page breaks across Linux, Windows, and macOS CI runners.

---

## 3. Text Shaping & Paragraph Layout Pipeline

Every dirty paragraph runs through a 6-stage deterministic pipeline:

1. **Logical Run Flattening**:
   - Resolves effective `ResolvedRunProps` for every inline item using `kata-model`'s style cascade (including Track Changes markup visibility mode: All/Simple/No/Original).
   - Substitutes live Field results (`PAGE`, `NUMPAGES`, `DATE`, `REF`, etc.) and list marker prefixes (`1.`, `a)`, `•`).
   - Inserts soft hyphens (`U+00AD`) from language-tagged dictionary hyphenation if enabled for the paragraph/document.
2. **Unicode Segmentation & BiDi Reordering (UAX #9)**:
   - Splits paragraph into directional runs using `unicode-bidi` respecting paragraph base direction (`w:bidi` RTL vs LTR).
   - Identifies grapheme cluster boundaries (`unicode-segmentation`, UAX #29) and legal line-break opportunities (`unicode-linebreak`, UAX #14 + `icu_segmenter` for Thai/Khmer/CJK).
3. **Font & Script Itemization**:
   - Partitions runs by `(font_id, font_size, script, bidi_level, opentype_features)`.
   - Handles synthetic bold/oblique fallback when a font family lacks native bold/italic faces (matching Word behavior).
4. **HarfBuzz-Grade Glyph Shaping (`parley` / `swash` / `rustybuzz`)**:
   - Produces positioned `GlyphRun`s with glyph IDs, cluster byte offsets, x/y advances, and x/y offsets rounded deterministically to exact **Twips** (or sub-twip 1/64 pt accumulators quantized at line boundaries).
   - Applies kerning, standard ligatures, superscript/subscript scaling & baseline shifts, Small Caps / All Caps transforms, and character spacing/scaling.
5. **Line Breaking with Tab Stops & Float Obstacles**:
   - Computes available horizontal line segments `[x_start, x_end]` at the current vertical `y` cursor by subtracting paragraph indents (First-Line / Hanging / Left / Right) and any intersecting **Floating Object Exclusion Polygons**.
   - Resolves Tab characters (`\t`) against the paragraph's explicit tab stops (`Left`, `Center`, `Right`, `Decimal`, `Bar`) or the document default tab interval (`720 Twip = 0.5 in`), generating Tab Leader geometry (`.`, `-`, `_`).
   - Breaks lines greedily (matching Word's exact greedy line-breaker, not Knuth-Plass, so line breaks match `.docx`!).
   - Handles Word's special **trailing whitespace overhang rule**: trailing spaces at the end of a wrapped line extend into the margin without forcing a wrap or shifting center/right alignment.
6. **Line Height, Alignment & Justification**:
   - Computes exact Word line box metrics from font `ascent`, `descent`, `line_gap`, inline image heights, and paragraph `LineSpacing`:
     - `Single` / `1.5` / `Double` / `Multiple (Line240)`
     - `AtLeast(Twip)` (grows for tall images/fonts)
     - `Exactly(Twip)` (strictly fixed height, clips tall content just like Word)
   - Applies horizontal alignment (`Left`, `Center`, `Right`, `Justify`, `Distributed`). For `Justify`, distributes residual width evenly across inter-word spaces (and kashida/inter-ideograph spacing for Arabic/CJK), skipping the final line of a paragraph or lines ending in a hard break (unless Word compatibility flag `doNotExpandShiftReturn` is unset for `Shift+Enter`!).

---

## 4. Multi-Page Pagination & Flow Engine

Pagination places laid-out paragraphs, tables, and floating objects into concrete **Pages** per **Section**.

### 4.1 Section & Page Geometry
Each section defines:
- Page width & height (`Twip`), Orientation (`Portrait` / `Landscape`)
- Margins (Top, Bottom, Left, Right, Gutter, Header distance, Footer distance)
- Header/Footer variants (`Default`, `FirstPage`, `EvenPage`)
- Multi-column definitions (column count, widths, spacing, separator line)

**Dynamic Header/Footer Expansion**: Headers and footers are laid out *before* body pagination for each page. If a header's content height exceeds `top_margin - header_distance`, the body top boundary automatically pushes downward (exact Word behavior).

### 4.2 Vertical Spacing Collapse & Keep Constraints
- **Spacing Between Paragraphs**: Vertical gap between adjacent paragraphs `A` and `B` is `max(A.space_after, B.space_before)` (Word collapse rule), suppressed at top of a page unless preceded by an explicit break, and collapsed to `0` when `contextualSpacing` matches consecutive same-style paragraphs.
- **Pagination Control Flags**:
  - `pageBreakBefore`: Always starts on a fresh page.
  - `widowControl` (default ON in Word): Prevents leaving a single orphan first line at the bottom of a page or a single widow last line at the top of the next page (requires at least 2 lines on each side for paragraphs of >= 4 lines).
  - `keepLines`: Keeps all lines of the paragraph together on one page (unless taller than an entire page, in which case it splits safely without looping!).
  - `keepNext`: Moves paragraph `A` to the next page if paragraph `B` starts on the next page (used by Headings so a Heading is never stranded at the bottom of a page).

### 4.3 Table Layout & Pagination Solver
1. **Two-Pass Column Width Solver**:
   - Honors explicit `tblGrid` widths for `Fixed` layout.
   - Computes recursive `min_content_width` and `max_content_width` across cells (including nested tables!) for `AutoFit to Contents` and `AutoFit to Window`.
   - Resolves horizontal merges (`gridSpan`) and vertical merges (`vMerge` restart/continue).
2. **Border Conflict Resolution**:
   - Implements OOXML §17.4.40 exact precedence (style priority, border width, border brightness/color) when adjacent cell borders meet.
3. **Cross-Page Row Splitting & Repeating Header Rows**:
   - Rows with `tblHeader` repeat automatically at the top of every continuation page.
   - Rows with `cantSplit` move as an intact unit to the next page (unless taller than available body height on an empty page).
   - Vertically merged cells spanning a page break split cleanly with bottom/top continuation borders.

### 4.4 Footnote & Endnote Balancing
- When a line containing a footnote reference is placed on page `P`, the paginator reserves space at the bottom of page `P` for the footnote separator + footnote content.
- Adding the footnote shrinks available body height on page `P`. If that pushes the referencing line itself to page `P+1` (**footnote oscillation trap**), the paginator detects the oscillation and splits the footnote cleanly across page `P` and `P+1` (or moves the line + footnote together to `P+1` per Word's exact rule).

### 4.5 Floating Objects & Text Wrapping
- Supports `wp:anchor` positioning relative to `page`, `margin`, `column`, `paragraph`, `line`, or `character`.
- Wrap modes: `Inline`, `Square`, `Tight` (polygon hull), `Through`, `TopAndBottom`, `BehindText`, `InFrontOfText`.
- Tracks an active **Exclusion Zone List** per page so paragraph line breaking automatically flows text around floats (both sides, left only, right only, or largest side).

### 4.6 Termination & Infinite-Loop Prevention Guarantee (Critical Safety Invariant!)
Pagination engines are notorious for infinite loops on pathological documents (e.g., an image taller than a page, a `keepNext` chain spanning 10 pages, a huge repeating table header leaving zero body height, or footnote oscillation).

Kata enforces **two hard mathematical termination guarantees**:
1. **Forward Progress Guarantee**: On an empty page/column, the paginator **must** commit at least one line, one row slice, or one oversized object (clipping if taller than the page) before advancing to a new page—never emitting an empty page and retrying the same element.
2. **Strict Iteration Fuel Budget**: Every pagination pass tracks a deterministic step counter (`max_iterations = max(10_000, block_count * 64)`). Exceeding the budget triggers a graceful fallback break + diagnostic warning in production and a **hard test failure** in debug/test/fuzz builds (`TC-LAY-015`, `TC-FUZZ-004`).

---

## 5. Incremental Dirty-Tracking & Page Checkpointing

To achieve `< 2 ms` keystroke relayout on a 500-page document:

1. **Paragraph Layout Cache (`HashMap<(NodeId, u64), Arc<LaidOutParagraph>>`)**:
   - Keyed by `(NodeId, content_and_style_hash, available_width_twips)`.
   - Editing paragraph #1,240 invalidates **only** paragraph #1,240's line-layout cache. All other 4,999 paragraphs reuse their `Arc<LaidOutParagraph>` in O(1).
2. **Page Checkpoints**:
   - Every committed `Page` stores a lightweight `PageStartCheckpoint { section_idx, block_idx, line_idx, footnote_state, running_fields_hash, active_floats_hash }`.
   - When paragraph #1,240 on Page 215 changes, pagination resumes from Page 214's checkpoint (handling `keepNext` lookback by 1–2 pages) rather than page 1.
   - **Early Stopping**: As soon as a newly paginated page `P` ends at the **exact same `PageStartCheckpoint`** as the previous `LayoutSnapshot`'s page `P+1`, pagination **stops immediately** and reuses pages `P+1 .. N` untouched!

---

## 6. GPU Rendering Pipeline (`kata-render`)

### 6.1 Shared `PageDisplayList`
`kata-layout` emits a flat, serializable vector of draw commands per page:
- `FillRect { rect, color, radius }` (page background, shading, selection highlights, table fills)
- `StrokeLine { p0, p1, width, style, color }` (borders, underlines, strikethroughs, footnote separators, wavy spellcheck squiggles)
- `DrawGlyphRun { font_id, font_size, origin, color, glyphs: Arc<[PositionedGlyph]> }`
- `DrawImage { media_id, dest_rect, crop_rect, opacity }`
- `DrawVectorPath { path, fill, stroke }` (shapes, arrows, callouts, equation radicals)
- `PushClip(rect)` / `PopClip`

### 6.2 Interactive GPU Rendering (`wgpu` + `vello`)
- **Single GPU Render Pass**: Both the document viewport (page drop shadows, crisp vector text, images, selections, blinking caret, revision bars) and the Ribbon/UI chrome are encoded into `vello::Scene` and rasterized on the GPU via `wgpu` compute shaders.
- **Crisp Typography at Any Zoom (10%–500%) & HiDPI**:
  - Vello renders glyph outlines analytically at arbitrary scale factors with high-quality antialiasing—zero blurry bitmap scaling when zooming in/out!
  - Pixel-snapped horizontal/vertical rules and UI borders (`1px` crisp strokes at `1.0x`, `1.25x`, `1.5x`, `2.0x` display scales).
- **Viewport Culling**: Only pages intersecting the visible scroll viewport (plus 1 prefetch page above/below) are encoded into the GPU scene each frame.

### 6.3 Automatic `vello_cpu` Software Fallback & Headless CI Renderer
Because `vello` (GPU) relies on modern `wgpu` compute shaders, some environments—Linux VMs, remote desktop sessions, older integrated GPUs, or single-board computers (e.g., Raspberry Pi)—lack required compute shader support or hit driver limits.

`kata-render` therefore supports a **dual rendering backend** over the exact same vector encoding abstraction:
1. **Primary (`RenderBackend::GpuVello`)**: `wgpu` + `vello` GPU compute pipeline for full 120 FPS interactive zoom/scroll.
2. **Automatic Fallback (`RenderBackend::CpuVello`)**: `vello_cpu` software rasterizer (presented via simple blit/softbuffer or basic textured quad) activated automatically if `wgpu` adapter creation fails, device compute limits are insufficient, or the user sets `KATA_RENDERER=cpu`.
   - Note: Configured with explicit thread-pool bounds (avoiding busy-spin dispatcher stalls on 1-core containers/VMs).
3. **Deterministic Headless CI Rendering**:
   - `kata-render` exposes `render_page_to_rgba(page: &PageDisplayList, dpi: u32, backend: RenderBackend) -> RgbaImage`.
   - Visual golden regression tests run primarily on **`vello_cpu`** for **100% deterministic, zero-GPU-driver-variance pixel outputs** across Linux, Windows, and macOS CI runners—supplemented by GPU parity spot-checks (`TC-UI-008`) verifying GPU `vello` matches `vello_cpu` within perceptual tolerance.
