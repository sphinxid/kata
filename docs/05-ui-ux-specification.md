# 05 — UI/UX & Ribbon Architecture Specification

## 1. UX Philosophy: Word Muscle Memory, Modern Speed

Users migrating from Microsoft Word have decades of muscle memory:
- They know where Bold, Styles, Margins, Track Changes, and Insert Table live on the Ribbon.
- They expect `Ctrl+B`, `Ctrl+Shift+V`, `Ctrl+H`, `Ctrl+Enter`, `Alt+Shift+Up` (move paragraph), triple-click to select a paragraph, and clicking in the left margin to select a line.
- They expect instant responsiveness—zero UI stutter, crisp vector icons, clean modern aesthetics (Light, Dark, and Dark-Page modes), and rock-solid keyboard accessibility.

---

## 2. Custom Pure-Rust UI Framework (`kata-ui`)

Built directly on `winit` + `vello` + `taffy` + `accesskit`:

- **Layout (`taffy`)**: Standard CSS Flexbox & Grid layout for the Ribbon, Quick Access Toolbar, Navigation Pane, Rulers, Status Bar, Dialogs, and Context Menus.
- **Retained Widget Tree + Immediate-Style State Binding**: Clean retained tree for hit-testing, hover/focus animations, keyboard Tab navigation, and `accesskit` accessibility node synchronization.
- **Headless Testability**: Every UI event (`KeyDown`, `TextInput`, `ImePreedit`, `ImeCommit`, `PointerDown/Move/Up`, `Scroll`, `RibbonAction`) is an enum `UiEvent` injected into `AppController::handle_event(event)`. The entire UI can be driven deterministically in headless tests without a real OS window!

---

## 3. Window Chrome & Workspace Layout

```text
+------------------------------------------------------------------------------+
| [Save][Undo][Redo]  |     Document1.docx - Kata     | [Search/Tell Me] [-][x]|  <- Title Bar + Quick Access Toolbar
+------------------------------------------------------------------------------+
| File | Home | Insert | Design | Layout | References | Review | View | [Ctx]  |  <- Ribbon Tab Strip
+------------------------------------------------------------------------------+
| [Paste] | [Calibri v][11 v] | [Align][Lists] | [Normal][H1][H2] | [Find]     |  <- Active Ribbon Panel
| [Cut  ] | [B][I][U][ab][A]  | [Indent][Spac] | [Title][Sub...]  | [Replace]  |
+------------------------------------------------------------------------------+
|      | 1   .   2   .   3   .   4   .   5   .   6   .   7   |                 |  <- Horizontal Ruler
+------+-----------------------------------------------------+-----------------+
| Nav  |  +-----------------------------------------------+  | Comments /      |
| Pane |  |                                               |  | Review Pane     |
|      |  |              Paginated WYSIWYG                |  | (Collapsible)   |
| > H1 |  |               Document Canvas                 |  |                 |
| > H2 |  |                                               |  |                 |
|      |  +-----------------------------------------------+  |                 |
+------+-----------------------------------------------------+-----------------+
| Page 1 of 12 | 3,412 words | English (US) | [Read][Print][Web]  [-]===+ 100% |  <- Status Bar
+------------------------------------------------------------------------------+
```

---

## 4. Ribbon Tab Specification

### 4.1 File (Backstage View)
- **New** (Blank Document + Templates `.dotx`), **Open** (opens the file dialog at once), **Save** (asks nothing if the file has been saved before), **Save As** (file dialog; `.docx`, `.md`, `.html`, `.rtf`, `.odt`, `.txt`, `.tex`), **Export to PDF** (file dialog), **Print** (Interactive live Print Preview + printer/page/copies/duplex settings), **Document Info** (Properties, Word stats, Compatibility checker), **Options/Preferences**.

### 4.2 Home Tab (P0–P1)
- **Clipboard**: Paste (dropdown: Keep Source, Merge Formatting, Keep Text Only), Cut, Copy, Format Painter (single-click & double-click lock).
- **Font**: Font Family combobox (live preview on hover), Font Size, Grow/Shrink font, Change Case, Clear All Formatting, Bold, Italic, Underline (dropdown for 17 styles + color), Strikethrough, Subscript, Superscript, Highlight Color, Font Color (Theme + Standard + Custom Picker).
- **Paragraph**: Bullets, Numbering, Multilevel List, Decrease/Increase Indent, Text Direction (LTR/RTL), Sort, Show/Hide Formatting Marks (`¶`), Align Left/Center/Right/Justify, Line & Paragraph Spacing, Shading, Borders dropdown.
- **Styles**: Live visual Style Gallery (Normal, No Spacing, Heading 1–6, Title, Subtitle, Quote, Code) + expandable Styles Side Pane.
- **Editing**: Find, Replace, Select (All, Similar Formatting).

### 4.3 Insert Tab (P1–P3)
- **Pages**: Cover Page, Blank Page, Page Break.
- **Tables**: Visual Grid Picker (`10x8` hover preview), Insert Table Dialog, Draw Table.
- **Illustrations**: Pictures (From File), Shapes, Text Box.
- **Links**: Link/Hyperlink, Bookmark, Cross-reference.
- **Comments**: New Comment.
- **Header & Footer**: Header, Footer, Page Number (Top/Bottom/Margins/Format).
- **Symbols**: Equation (OMML, P3), Symbol picker.

### 4.4 Design Tab (P2)
- **Document Formatting**: Themes, Color Palettes, Font Sets, Paragraph Spacing presets.
- **Page Background**: Watermark, Page Color, Page Borders.

### 4.5 Layout Tab (P1–P2)
- **Page Setup**: Margins (Normal, Narrow, Moderate, Wide, Mirrored, Custom), Orientation (Portrait/Landscape), Size (Letter, A4, Legal, Custom), Columns (1, 2, 3, Left, Right, More), Breaks (Page, Column, Text Wrapping, Section Next Page/Continuous/Even/Odd), Line Numbers, Hyphenation.
- **Paragraph**: Exact numeric spinboxes for Indent Left/Right and Spacing Before/After.
- **Arrange**: Position, Wrap Text, Bring Forward / Send Backward, Align, Rotate.

### 4.6 References Tab (P1–P3)
- **Table of Contents**: Auto TOC, Update Table.
- **Footnotes**: Insert Footnote, Insert Endnote, Next Footnote, Show Notes.
- **Captions**: Insert Caption, Insert Table of Figures, Cross-reference.

### 4.7 Review Tab (P2)
- **Proofing**: Spelling & Grammar check, Word Count dialog, Language selector.
- **Comments**: New, Delete, Previous, Next, Show Comments.
- **Tracking**: Track Changes toggle, Display for Review (`All Markup`, `Simple Markup`, `No Markup`, `Original`), Reviewing Pane.
- **Changes**: Accept (and Move to Next / All), Reject (and Move to Next / All), Previous, Next.
- **Compare**: Compare / Combine documents (P3).

### 4.8 View Tab (P0–P2)
- **Views**: Read Mode, Print Layout (default), Web Layout, Draft, Focus Mode.
- **Show**: Ruler, Gridlines, Navigation Pane, Formatting Marks (`¶`).
- **Zoom**: Zoom dialog, 100%, One Page, Multiple Pages, Page Width.
- **Window**: New Window, Split View, Side-by-Side Sync Scroll.

### 4.9 Contextual Tabs (Auto-appear based on cursor context)
- **Table Design** & **Table Layout** (when cursor is inside a table): Row/Col insert & delete, Merge/Split cells, Cell size, Alignment (9-grid), Repeat Header Rows, Table Styles, Borders & Shading.
- **Picture Format** (when an image is selected): Crop, Wrap Text, Size & Aspect Ratio lock, Borders, Reset Picture.
- **Header & Footer** (when editing a header/footer): Different First Page, Different Odd & Even, Link to Previous, Insert Page Number / Total Pages, Close Header & Footer.

---

## 5. Document Canvas Interaction & Editing Semantics

### 5.1 Caret & Selection Rules (Exact Word Behavior)
- **Soft-Wrap Caret Affinity**: Clicking the end of a soft-wrapped line places the caret visually at the end of line `N` (`Affinity::Upstream`), whereas `Home` on line `N+1` places it at the start of line `N+1` (`Affinity::Downstream`)—even though both map to the same logical byte offset.
- **Vertical Arrow Memory (`preferred_x`)**: Pressing `Up`/`Down` through short or empty lines remembers the original horizontal `x` coordinate until a horizontal move or text edit occurs.
- **Click Multiplicity**:
  - `1x Click`: Place caret (snapped to nearest grapheme cluster boundary).
  - `2x Click`: Select word (including trailing space per Word behavior, configurable).
  - `3x Click`: Select entire paragraph (including paragraph mark).
  - `Ctrl + Click`: Select sentence.
  - `Left Margin Click`: `1x` = select visual line, `2x` = select paragraph, `3x` = select entire document.
  - `Alt + Drag`: Rectangular column selection.
- **Table Navigation**: `Tab` moves to next cell (or inserts a new row when pressed in the last cell of a table!), `Shift+Tab` moves to previous cell, `Ctrl+Tab` inserts a literal tab inside a cell.
- **IME Composition**: Full inline preedit string rendering with composition underline, candidate window anchor positioning (`winit::Window::set_ime_cursor_area`), and clean Undo behavior (only the committed text enters Undo history).

### 5.2 Interactive Rulers
- **Horizontal Ruler** displays left/right page margins, first-line indent triangle, hanging indent triangle, left-indent square, right-indent triangle, tab-stop selector button (cycles Left/Center/Right/Decimal/Bar), clickable tab stops, and table column dividers when inside a table.
- Dragging any ruler marker renders a vertical dashed alignment guide across the full page height (holding `Alt` shows live precise measurements in inches/cm!).

---

## 6. Microsoft Word Keyboard Shortcut Parity Table

*(On macOS, `Ctrl` maps to `Cmd` per Word for Mac conventions.)*

| Action | Windows / Linux | macOS |
|--------|-----------------|-------|
| New / Open / Save / Save As / Print | `Ctrl+N` / `O` / `S` / `F12` / `P` | `Cmd+N` / `O` / `S` / `Cmd+Shift+S` / `P` |
| Undo / Redo | `Ctrl+Z` / `Ctrl+Y` (`Ctrl+Shift+Z`) | `Cmd+Z` / `Cmd+Y` (`Cmd+Shift+Z`) |
| Cut / Copy / Paste / Paste Plain Text | `Ctrl+X` / `C` / `V` / `Ctrl+Shift+V` | `Cmd+X` / `C` / `V` / `Cmd+Shift+V` |
| Bold / Italic / Underline | `Ctrl+B` / `I` / `U` | `Cmd+B` / `I` / `U` |
| Grow / Shrink Font (step / 1pt) | `Ctrl+Shift+>` / `<` (`Ctrl+]` / `[`) | `Cmd+Shift+>` / `<` (`Cmd+]` / `[`) |
| Subscript / Superscript | `Ctrl+=` / `Ctrl+Shift++` | `Cmd+=` / `Cmd+Shift++` |
| Clear Direct Formatting | `Ctrl+Space` (char) / `Ctrl+Q` (para) | `Ctrl+Space` / `Cmd+Shift+N` |
| Align Left / Center / Right / Justify | `Ctrl+L` / `E` / `R` / `J` | `Cmd+L` / `E` / `R` / `J` |
| Line Spacing Single / Double / 1.5 | `Ctrl+1` / `Ctrl+2` / `Ctrl+5` | `Cmd+1` / `Cmd+2` / `Cmd+5` |
| Apply Normal / Heading 1 / 2 / 3 | `Ctrl+Shift+N` / `Ctrl+Alt+1..3` | `Cmd+Shift+N` / `Cmd+Opt+1..3` |
| Soft Line Break / Page Break | `Shift+Enter` / `Ctrl+Enter` | `Shift+Return` / `Cmd+Return` |
| Find / Replace / Go To | `Ctrl+F` / `Ctrl+H` / `Ctrl+G` | `Cmd+F` / `Cmd+Shift+H` / `Cmd+Opt+G` |
| Insert Hyperlink / Comment / Footnote | `Ctrl+K` / `Ctrl+Alt+M` / `Ctrl+Alt+F` | `Cmd+K` / `Cmd+Opt+A` / `Cmd+Opt+F` |
| Toggle Track Changes | `Ctrl+Shift+E` | `Cmd+Shift+E` |
| Toggle Formatting Marks (`¶`) | `Ctrl+Shift+8` (`Ctrl+*`) | `Cmd+8` |
| Move Paragraph Up / Down | `Alt+Shift+Up` / `Down` | `Ctrl+Shift+Up` / `Down` |
| Command Palette ("Tell Me") | `Alt+Q` / `Ctrl+Shift+P` | `Cmd+Shift+P` |

---

## 7. Accessibility, Themes & Localization

- **Screen Readers (`accesskit`)**: Exposes the full Ribbon tree (roles, labels, toggle states, shortcuts) and active Document text runs/selection/caret bounds to Orca (Linux), NVDA/JAWS/Narrator (Windows), and VoiceOver (macOS).
- **Themes**:
  - **Light Mode**: Crisp neutral light chrome with white page sheet.
  - **Dark Mode**: Modern dark chrome with toggleable White Page vs. Dark Canvas Page (visual-only inversion—exported PDF/print always remains true document colors!).
  - **High-Contrast Mode**: Automatically respects OS high-contrast accessibility settings.
- **Localization**: All UI strings live in Fluent (`.ftl`) bundles under `assets/locales/` with pluralization and RTL UI mirroring support.
