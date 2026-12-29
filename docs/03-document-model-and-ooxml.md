# 03 — Document Model, Style Cascade & OOXML Fidelity Spec

## 1. Design Goals for `kata-model`

A word processor's Document Object Model (DOM) is its permanent foundation. Every feature—formatting, styles, tables, pagination, undo/redo, Track Changes, `.docx` round-trip, and future collaboration—depends on getting these invariants right on day one:

1. **Semantic Alignment with OOXML (ECMA-376)**: Kata's internal DOM closely mirrors WordprocessingML's semantic hierarchy so `.docx` import/export is direct, predictable, and lossless—without exposing raw XML ugliness to the editor or layout engine.
2. **Exact Integer Units Everywhere**: Zero floating-point coordinates in the document model.
3. **Fast Text Editing + Structural Addressing**: O(log N) text insertions/deletions even in 10-million-character documents, combined with stable `NodeId` addressing for tables, paragraphs, bookmarks, comments, and layout caches.
4. **Atomic, Invertible Operations**: Every edit is expressed as a `Transaction` of `DocOp`s with guaranteed mathematical invertibility (`apply(op)` then `apply(op.invert())` restores bit-identical state).

---

## 2. Exact Units & Measurement System (`kata-primitives`)

Microsoft Word's layout behavior depends on exact integer units. Using `f32`/`f64` inside the DOM causes subtle cumulative drift across pages and platforms.

| Unit Type | Rust Representation | Exact Definition | Primary Usage |
|-----------|---------------------|------------------|---------------|
| **`Twip`** | `struct Twip(pub i32)` | `1/20 pt = 1/1440 inch` (`1 inch = 1440 Twip`, `1 cm ≈ 567 Twip`) | Page sizes, margins, indents, paragraph spacing, tab stops, table cell widths, layout coordinates |
| **`Emu`** | `struct Emu(pub i64)` | `1/914,400 inch` (`1 Twip = 635 EMU`, `1 pt = 12,700 EMU`) | DrawingML images, shapes, crop boxes, floating object offsets |
| **`HalfPt`** | `struct HalfPt(pub u16)` | `1/2 pt` (`11 pt = HalfPt(22)`) | Font sizes (`w:sz`), exact OOXML parity |
| **`EighthPt`** | `struct EighthPt(pub u16)` | `1/8 pt` | Table & paragraph border widths (`w:sz` on borders, 2..96 eighth-pts) |
| **`Line240`** | `struct Line240(pub i32)` | `1/240` of a single line (`240 = Single`, `360 = 1.5x`, `480 = Double`) | Proportional line spacing (`w:lineRule="auto"`) |
| **`Pct50`** | `struct Pct50(pub i32)` | `1/50 %` (`5000 = 100%`) | Percentage table/cell widths (`w:type="pct"`) |

All arithmetic uses checked/saturating integer operations to prevent overflow panics on malicious `.docx` inputs.

---

## 3. Canonical Document Tree Hierarchy

```mermaid
flowchart TD
    Doc["Document"]
    Doc --> Settings["DocumentSettings & CompatibilityFlags"]
    Doc --> Styles["StyleRegistry (Defaults, Para, Char, Table, Numbering)"]
    Doc --> Theme["Theme (ColorScheme, FontScheme)"]
    Doc --> Num["NumberingRegistry (AbstractNum -> Num)"]
    Doc --> Media["MediaStore (Content-Addressed Binary Assets)"]
    Doc --> Passthrough["OoxmlPassthroughStore (Untouched Parts & Unknown XML)"]
    Doc --> Notes["Footnotes / Endnotes / Comments / Headers / Footers Stores"]
    Doc --> Body["Body (Ordered Sections)"]

    Body --> Sec["Section (SectionProperties: PageSize, Margins, Cols, H/F refs)"]
    Sec --> Blocks["BlockList (Paragraph | Table | ContentControl)"]

    Blocks --> Para["Paragraph (NodeId, ParagraphProps, Runs/Inlines)"]
    Blocks --> Table["Table (NodeId, TableProps, TableGrid, Rows)"]

    Table --> Row["TableRow (RowProps, Cells)"]
    Row --> Cell["TableCell (CellProps, GridSpan, VMerge, BlockList)"]

    Para --> Inlines["InlineList"]
    Inlines --> Run["Run (RunProps, TextSpan in TextBuffer | Break | Tab | Drawing | Field)"]
    Inlines --> Hyperlink["Hyperlink (Target, Tooltip, Inlines)"]
    Inlines --> Revision["TrackedChange (Ins | Del, Author, Timestamp, Inlines)"]
    Inlines --> Bookmark["BookmarkStart / BookmarkEnd (Id, Name)"]
    Inlines --> CommentRange["CommentRangeStart / End / Reference (CommentId)"]
```

### 3.1 Text Storage & Node Addressing

- **Structural Nodes** live in a generational arena (`SlotMap<NodeId, Node>`) wrapped in CoW `Arc` containers per subtree/block for cheap snapshotting.
- **Text Storage**: Each `Paragraph` stores its run text in a compact UTF-8 text buffer (small inline buffer for normal paragraphs; rope-backed chunking for mega-paragraphs > 64KB) paired with an ordered `Vec<InlineItem>` where `Run`s reference `(byte_start, byte_len)` slices or compact `Arc<str>` segments.
  - **Why per-paragraph buffers + structural tree instead of a single flat document rope?**
    - Typing inside paragraph `P` mutates *only* `P` (O(1) dirty marking for incremental layout & spellcheck!).
    - Structural invariants (tables, nested cells, headers, footnotes, tracked changes) stay strictly typed and impossible to corrupt via raw offset math.
    - Splitting/merging paragraphs is trivial, fast, and trivially invertible in Undo/Redo.
- **Document Positions (`DocPos`)**:
  - A cursor or selection anchor is represented cleanly as:
    ```rust
    pub struct DocPos {
        pub story: StoryId,         // Body, Header(id), Footer(id), Footnote(id), Comment(id), TextBox(id)
        pub paragraph: NodeId,      // Exact paragraph NodeId
        pub byte_offset: usize,     // Guaranteed valid UTF-8 & grapheme boundary within paragraph logical text
        pub affinity: CaretAffinity,// Upstream / Downstream (critical at soft line wrap boundaries!)
    }
    ```
  - Every `DocPos` is validated against the document after every transaction by the invariant checker.

---

## 4. Word Style Cascade & Property Resolution Engine

One of the #1 reasons open-source Word clones fail formatting parity is getting Word's **Style Property Cascade** wrong. Kata implements the exact ECMA-376 §17.7.2 resolution hierarchy:

### 4.1 Resolution Precedence (Lowest -> Highest)

1. **Application Hardcoded Defaults** (e.g., 10pt/11pt Calibri/Carlito fallback, left-aligned, black text)
2. **Document Defaults** (`w:docDefaults` -> `rPrDefault` & `pPrDefault`)
3. **Table Style** (if inside a table, including conditional `tblStylePr` in exact OOXML priority order:
   `wholeTable` -> `band1Vert`/`band2Vert` -> `band1Horz`/`band2Horz` -> `firstCol`/`lastCol` -> `firstRow`/`lastRow` -> corner cells `neCell`/`nwCell`/`seCell`/`swCell`)
4. **Numbering Level Properties** (indents & run formatting inherited from list level `w:lvl`)
5. **Paragraph Style Chain** (resolved recursively via `basedOn` up to Normal, with cycle detection!)
6. **Direct Paragraph Formatting** (`w:pPr`, including `w:pPr/w:rPr` paragraph mark properties for list bullets/numbers)
7. **Character Style Chain** (resolved recursively via `basedOn`)
8. **Direct Run Formatting** (`w:rPr`)

### 4.2 Word Toggle-Property XOR Semantics (Critical Parity Detail!)

In Microsoft Word / OOXML, boolean **toggle properties** (`bold`, `italic`, `caps`, `smallCaps`, `strike`, `emboss`, `imprint`, `outline`, `shadow`, `vanish`) do **NOT** simply overwrite—they follow **XOR toggle semantics** across the style hierarchy:

- If Paragraph Style `Heading 1` sets `bold = true`, and a Character Style `Emphasis` applied on top also sets `bold = true` (without an explicit `val="0"`), the resolved value is **`bold = false`** (`true XOR true = false`)!
- An explicit `val="0"` (`ToggleProp::ForceOff`) forces `false` regardless of parent state.
- Direct run formatting overrides normally unless explicitly toggling.

`kata-model` models toggle properties explicitly as:
```rust
pub enum ToggleProp {
    Inherit,     // Not specified at this level
    ToggleOn,    // <w:b/> or <w:b w:val="1"/> (participates in style-level XOR)
    ForceOff,    // <w:b w:val="0"/> (explicitly disables)
}
```
This guarantees 100% fidelity with Word's style engine and is thoroughly verified in test cases `TC-STY-001` through `TC-STY-010`.

### 4.3 Theme Resolution (`theme1.xml`)

Colors and fonts may reference theme slots (e.g., `themeColor="accent1"` with `themeTint="CC"` or `themeShade="BF"`, `asciiTheme="majorHAnsi"`). Kata stores **both** the semantic theme reference and resolved RGB/font family so:
- Switching a Document Theme immediately updates every theme-bound element across the entire document.
- Unmodified theme references round-trip cleanly back to `.docx`.

---

## 5. Transaction & Invertible Operation Engine (Undo/Redo + WAL + Future CRDT)

Direct mutation of `Document` fields from UI or I/O code is **forbidden by API design**. All edits pass through `Document::apply(tx: Transaction) -> Result<AppliedTransaction, ModelError>`.

### 5.1 Atomic `DocOp` Primitives

| Category | `DocOp` Variants |
|----------|------------------|
| **Text** | `InsertText { para, offset, text, rpr }`, `DeleteText { para, range }`, `FormatRange { para, range, rpr_delta }` |
| **Paragraphs** | `SplitParagraph { para, offset, new_id }`, `MergeParagraphWithNext { para }`, `SetParagraphProps { para, delta }`, `InsertParagraph { parent, index, node }`, `DeleteParagraph { parent, index }` |
| **Tables** | `InsertTable`, `InsertRow`, `DeleteRow`, `InsertCol`, `DeleteCol`, `MergeCells`, `SplitCell`, `SetTableProps`, `SetCellProps`, `ResizeColumn` |
| **Styles & Sections** | `UpsertStyle`, `DeleteStyle`, `SetSectionProps`, `InsertSectionBreak`, `UpdateNumbering` |
| **Objects & Notes** | `InsertInlineObject`, `UpdateObjectProps`, `InsertFootnote`, `DeleteFootnote`, `InsertComment`, `ResolveComment`, `UpsertBookmark` |
| **Revisions** | `AcceptRevision { rev_id }`, `RejectRevision { rev_id }` |

### 5.2 Undo/Redo & Typing Coalescing Rules
- Every `AppliedTransaction` stores its **exact inverse `Vec<DocOp>`** plus pre-transaction and post-transaction `Selection` snapshots.
- **Coalescing**: Sequential character insertions within `500 ms` on the same run (broken by whitespace/punctuation boundaries or cursor jumps) coalesce into a single logical Undo step—matching Word's natural undo granularity.
- **Compound Atomicity**: "Replace All" (500 replacements), "Paste 3 tables + 20 paragraphs", or "AutoCorrect" execute as a single `Transaction`, so `Ctrl+Z` undoes the entire operation atomically (and AutoCorrect splits cleanly into 2 undo steps just like Word: first `Ctrl+Z` reverts the auto-correction, second reverts the typed character!).

---

## 6. Lossless `.docx` (OOXML ECMA-376) Fidelity Strategy

Microsoft Word's `.docx` format (OPC ZIP archive containing XML parts + relationships + media) contains hundreds of obscure tags (SmartArt diagrams, Excel charts, ActiveX controls, custom XML properties, PowerPoint embeddings, VML fallbacks, Ink annotations).

If a word processor parses `.docx` into a simplified model and re-serializes from scratch, it **destroys** everything it doesn't yet support. Kata prevents this via a **Three-Tier Preservation Architecture**:

### Tier 1: First-Class Modeled Parts (Parsed, Edited, Layout-Rendered, Serialized)
- `word/document.xml`, `word/styles.xml`, `word/numbering.xml`, `word/settings.xml`, `word/fontTable.xml`, `word/theme/theme1.xml`
- `word/header*.xml`, `word/footer*.xml`, `word/footnotes.xml`, `word/endnotes.xml`, `word/comments.xml`, `word/commentsExtended.xml`
- `docProps/core.xml`, `docProps/app.xml`, `word/media/*`

### Tier 2: Node-Level Unknown XML Passthrough (`UnknownXmlBag`)
- Every structural DOM node (`Paragraph`, `Run`, `Table`, `TableCell`, `Section`, `Style`) carries an optional `passthrough: Option<Arc<UnknownXmlBag>>` capturing any unrecognized child elements or attributes with their exact namespace prefixes and sibling ordering anchors.
- On save, Kata re-emits these unknown tags intact in their original schema-valid positions!

### Tier 3: Package-Level Untouched Part Passthrough (`OoxmlPassthroughStore`)
- Any OPC package part not directly regenerated by Kata (e.g., `word/diagrams/*`, `word/charts/*`, `word/embeddings/*`, `word/vbaProject.bin`, `customXml/*`, `[Content_Types].xml` extra overrides, untouched `rId` relationships) is preserved byte-for-byte in the package store and copied verbatim into the saved `.docx` archive with stable relationship IDs (`rId*`).

### Dirty-Tracking Save Optimization
- Unmodified paragraphs/tables/parts retain their original XML fidelity metadata; modified nodes emit clean ECMA-376 Transitional/Strict XML while keeping all untouched sibling parts intact.
- Every `.docx` produced by Kata is validated in CI against **ECMA-376 XML schemas** and tested via round-trip invariance (`TC-OOX-001`..`TC-OOX-020`).
