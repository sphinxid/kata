# 10. Comparison with Microsoft Word

Which features of Word does Kata have? The list of 529 features follows the ribbon of Word. It was
taken from the feature catalogue of [WordCraft](https://github.com/storytold/wordcraft) (MIT or
Apache-2.0, commit 4967264), an open-source word processor written in Rust; only the names of the
features were used, not its code.

"Partly" means that the feature exists but does less than in Word; the last column says what.
Names in `code` are the names of commands or buttons: find them with Alt+Q, on the ribbon, or in the
"More" menu at the right end of the tabs. The test `word_parity` checks that they exist and that the
numbers below are right.

| Area | yes | partly | no | all |
|---|---|---|---|---|
| File | 8 | 4 | 12 | 24 |
| Quick Access | 3 | 1 | 1 | 5 |
| Title Bar | 1 | 0 | 0 | 1 |
| Home | 69 | 10 | 30 | 109 |
| Insert | 28 | 4 | 21 | 53 |
| Draw | 0 | 0 | 11 | 11 |
| Design | 1 | 5 | 4 | 10 |
| Layout | 10 | 4 | 10 | 24 |
| References | 11 | 5 | 9 | 25 |
| Mailings | 6 | 2 | 15 | 23 |
| Review | 20 | 3 | 10 | 33 |
| View | 10 | 4 | 15 | 29 |
| Read Mode | 0 | 0 | 3 | 3 |
| Developer | 0 | 0 | 11 | 11 |
| Table Design | 1 | 3 | 4 | 8 |
| Table Layout | 21 | 4 | 8 | 33 |
| Equation | 7 | 2 | 13 | 22 |
| Outlining | 4 | 2 | 7 | 13 |
| Picture Format | 4 | 2 | 8 | 14 |
| Shape Format | 0 | 0 | 13 | 13 |
| SmartArt Design | 0 | 0 | 7 | 7 |
| Chart Design | 0 | 0 | 5 | 5 |
| Header & Footer | 4 | 0 | 1 | 5 |
| Editing | 35 | 0 | 6 | 41 |
| Tools | 1 | 0 | 6 | 7 |
| **All** | **244** | **55** | **230** | **529** |

## Not in the list

- Kata opens PDF files as editable text. Drawings made of lines are left out, scanned pages come in as
  pictures, and pages can break elsewhere.
- Known differences when showing or saving Word files are described in
  [03](03-document-model-and-ooxml.md) and [04](04-layout-and-rendering-engine.md).

## File

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Backstage | New | yes | `New Blank Document` |
| Backstage | Open | yes | `Open Document...`; .docx, .dotx, .doc, .odt, .rtf, .md, .html, .txt, .pdf |
| Backstage | Save | yes | `Save Document` |
| Backstage | Save As | yes | `Save As...` |
| Backstage | Print | yes | `Print...`: preview, page range, copies, both sides, pages per sheet; Linux and macOS only so far |
| Backstage | Print Markup | yes | A check box on the Print page; comments are listed on a page of their own |
| Backstage | Close | partly | Close the window; one document per window |
| Backstage | Info | yes | `Info` |
| Backstage | Properties | no |  |
| Backstage | Export PDF | yes | `Export to PDF...` |
| Backstage | Export Image | no |  |
| Backstage | Options | no |  |
| Options | Numerals | no |  |
| Options | Reset Default Formatting | no |  |
| Backstage | Share | no |  |
| Backstage | Protect Document | no |  |
| Backstage | Inspect Document | no |  |
| Backstage | Check Accessibility | partly | `Check Accessibility (next)`: alt text, heading levels, table headers |
| Backstage | Check Compatibility | no |  |
| Backstage | Version History | no |  |
| Backstage | Recover Unsaved | partly | Offered when the same file is opened after a crash |
| Backstage | New from Template | partly | `Executive Report`, `Modern Resume`, `Academic Paper`; no templates of one's own |
| Backstage | Save as Template | no |  |
| Backstage | Personal Templates | no |  |

## Quick Access

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Toolbar | Undo | yes | Ctrl+Z |
| Toolbar | Undo List | no |  |
| Toolbar | Redo | yes | Ctrl+Y |
| Toolbar | Repeat | yes | `Repeat Last Action` |
| Toolbar | AutoSave | partly | A recovery copy is kept; the file itself is only saved on request |

## Title Bar

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Search | Search (Tell Me) | yes | Alt+Q |

## Home

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Clipboard | Paste | yes | Ctrl+V |
| Clipboard | Paste Keep Text Only | yes | `Paste: Keep Text Only` |
| Clipboard | Paste Merge Formatting | yes | `Paste: Merge Formatting` |
| Clipboard | Paste Special | no |  |
| Clipboard | Cut | yes | Ctrl+X |
| Clipboard | Copy | yes | Ctrl+C |
| Clipboard | Format Painter | yes | `Format Painter` |
| Clipboard | Copy Formatting | no |  |
| Clipboard | Paste Formatting | no |  |
| Clipboard | Clipboard Pane | no |  |
| Font | Font | yes | `Font Family` |
| Font | Font Size | yes | `Font Size` |
| Font | Increase Font Size | yes | `Increase Font Size` |
| Font | Decrease Font Size | yes | `Decrease Font Size` |
| Font | Change Case | yes | `Change Case (next)` |
| Font | Clear All Formatting | yes | `Clear Direct Formatting` |
| Font | Set As Default (Font dialog) | partly | `Use This Font as Default`, for this document only |
| Font | Bold | yes | `Bold` |
| Font | Italic | yes | `Italic` |
| Font | Underline | yes | `Underline` |
| Font | Double Underline | yes | `Double Underline` |
| Font | Underline Color | partly | `Underline Colour: Red`, `Underline Colour: Blue`; no free choice |
| Font | Strikethrough | yes | `Strikethrough` |
| Font | Subscript | yes | `Subscript` |
| Font | Superscript | yes | `Superscript` |
| Font | Text Effects Outline | no |  |
| Font | Text Effects Shadow | no |  |
| Font | Text Effects and Typography | no |  |
| Font | Text Highlight Color | yes | `Text Highlight Color` |
| Font | Font Color | yes | `Font Color` |
| Font | Character Shading | no |  |
| Font | Font Dialog | yes | `Font Dialog...` |
| Font | Double Strikethrough | yes | `Double Strikethrough` |
| Font | Small Caps | yes | `Small Caps` |
| Font | Emphasis Mark | no |  |
| Font | All Caps | yes | `All Caps` |
| Font | Hidden | yes | `Hidden Text` |
| Font | Emboss | no |  |
| Font | Engrave | no |  |
| Font | Character Spacing | yes | `Character Spacing...` |
| Font | Character Scale | no |  |
| Font | Character Position | no |  |
| Font | Character Border | no |  |
| Font | Phonetic Guide | no |  |
| Font | Enclose Characters | no |  |
| Paragraph | Bullets | yes | `Bulleted List` |
| Paragraph | Numbering | yes | `Numbered List` |
| Paragraph | Multilevel List | yes | `Multilevel Outline List` |
| Paragraph | Define New Multilevel List | no |  |
| Paragraph | Multilevel List Library | no |  |
| Paragraph | Change List Level | yes | `Promote`, `Demote` |
| Paragraph | Restart Numbering | yes | `Restart Numbering`, `Continue Numbering` |
| Paragraph | Define New Bullet | no |  |
| Paragraph | Define New Number Format | no |  |
| Paragraph | Set Numbering Value | no |  |
| Paragraph | Decrease Indent | yes | `Decrease Indent` |
| Paragraph | Increase Indent | yes | `Increase Indent` |
| Paragraph | Sort | partly | `Sort Paragraphs (A to Z)`; by text only |
| Paragraph | Show/Hide Marks | yes | `Toggle Formatting Marks (Pilcrow)` |
| Paragraph | Align Left | yes | `Align Left` |
| Paragraph | Center | yes | `Align Center` |
| Paragraph | Align Right | yes | `Align Right` |
| Paragraph | Justify | yes | `Justify` |
| Paragraph | Distributed | yes | `Distributed` |
| Paragraph | Line Spacing | yes | `Line & Paragraph Spacing` |
| Paragraph | Add Space Before | yes | `Add or Remove Space Before` |
| Paragraph | Remove Space After | yes | `Decrease Spacing After` |
| Paragraph | Shading | yes | `Paragraph Shading` |
| Paragraph | Borders | yes | `Borders and Shading Dialog...` |
| Paragraph | Horizontal Line | yes | `Horizontal Line` |
| Paragraph | Paragraph Dialog | yes | `Paragraph Dialog...` |
| Paragraph | Set As Default (Paragraph dialog) | no |  |
| Paragraph | Tabs | yes | `Tabs & Leaders Dialog...` |
| Paragraph | Keep with Next | yes | `Keep Next` in the paragraph dialog |
| Paragraph | Keep Lines Together | yes | `Keep Lines` in the paragraph dialog |
| Paragraph | Page Break Before | yes | In the paragraph dialog |
| Paragraph | Widow/Orphan Control | yes | `Widow/Orphan` in the paragraph dialog |
| Paragraph | Outline Level | partly | From heading styles; cannot be set on its own |
| Paragraph | Hanging Indent | yes | `Hanging Indent` |
| Paragraph | Right-to-Left Text Direction | yes | `Right-to-Left Text Direction` |
| Paragraph | Left-to-Right Text Direction | yes | `Left-to-Right Text Direction` |
| Paragraph | Asian Typography | no |  |
| Styles | Styles Gallery | partly | Five styles on the ribbon; the others through `Modify Document Styles...` |
| Styles | Normal | yes | `Apply Normal Style` |
| Styles | Heading 1 | yes | `Apply Heading 1 Style` |
| Styles | Heading 2 | yes | `Apply Heading 2 Style` |
| Styles | Heading 3 | yes | `Apply Heading 3 Style` |
| Styles | Create a Style | yes | `Create a Style...` |
| Styles | Modify Style | partly | `Modify Document Styles...`: font, size, bold, italic, alignment, colour |
| Styles | New Documents Based on This Template | no |  |
| Styles | Update Style to Match | yes | `Update Style to Match Selection` |
| Styles | Delete Style | yes | `Delete Style` |
| Styles | Styles Pane | no |  |
| Styles | Style Inspector | no |  |
| Styles | Manage Styles | no |  |
| Styles | Apply Styles | no |  |
| Styles | Character Style | no |  |
| Editing | Find | yes | `Find in Document` |
| Editing | Find Next | yes | `Next Match` |
| Editing | Find Previous | yes | `Previous Match` |
| Editing | Advanced Find | partly | `Match Case`, `Word Wildcards`; no search for formatting |
| Editing | Replace | yes | `Find and Replace` |
| Editing | Replace All | yes | `Replace All` |
| Editing | Go To | yes | `Go To Page / Paragraph / Bookmark...` |
| Editing | Select All | yes | Ctrl+A |
| Editing | Select Objects | partly | Click a picture or text box; one at a time |
| Editing | Select Similar Formatting | partly | `Select Next Similar Text`, one place at a time |
| Voice | Dictate | no |  |
| Editor | Editor | partly | Spelling only |

## Insert

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Pages | Cover Page | partly | `Cover Page`: one design |
| Pages | Blank Page | yes | `Blank Page` |
| Pages | Page Break | yes | `Insert Page Break` |
| Tables | Insert Table | yes | `Insert table` |
| Tables | Draw Table | no |  |
| Tables | Convert Text to Table | yes | `Convert Text to Table` |
| Tables | Excel Spreadsheet | no |  |
| Tables | Quick Tables | no |  |
| Illustrations | Pictures | yes | `Insert Picture...` |
| Illustrations | Online Pictures | no |  |
| Illustrations | Shapes | no |  |
| Illustrations | Icons | no |  |
| Illustrations | 3D Models | no |  |
| Illustrations | SmartArt | no |  |
| Illustrations | Chart | no |  |
| Illustrations | Screenshot | no |  |
| Illustrations | Drawing Canvas | no |  |
| Add-ins | Get Add-ins | no |  |
| Media | Online Video | no |  |
| Links | Link | yes | `Insert Hyperlink...` |
| Links | Remove Link | yes | `Remove Link` |
| Links | Bookmark | yes | `Insert Bookmark...` |
| Links | Cross-reference | partly | `Cross-reference...` to bookmarks; not to headings or captions |
| Comments | Comment | yes | `Add New Comment...` |
| Header & Footer | Header | yes | `Edit Header`, or double-click the margin |
| Header & Footer | Footer | yes | `Edit Footer`, or double-click the margin |
| Header & Footer | Page Number | yes | `Insert Live Page Number Field` |
| Header & Footer | Edit Header | yes | `Edit Header` |
| Header & Footer | Edit Footer | yes | `Edit Footer` |
| Header & Footer | Remove Header | yes | `Remove Header` |
| Header & Footer | Remove Footer | yes | `Remove Footer` |
| Header & Footer | Format Page Numbers | yes | `Format i, ii, iii`, `Start Page Numbers at...` |
| Header & Footer | Close Header and Footer | yes | `Close Header & Footer Tools`, or Esc |
| Header & Footer | Different First Page | yes | `Toggle Different First Page Header/Footer` |
| Header & Footer | Different Odd & Even | yes | `Toggle Different Odd & Even Pages` |
| Header & Footer | Link to Previous | yes | `Link to Previous` |
| Text | Text Box | yes | `Insert Floating Text Box` |
| Text | Quick Parts | no |  |
| Text | AutoText | no |  |
| Text | Document Property | no |  |
| Text | Field | partly | `Field...`: any code is kept, and the common ones are updated |
| Text | WordArt | no |  |
| Text | Drop Cap | no |  |
| Text | Signature Line | no |  |
| Text | Date & Time | partly | `Date & Time`: one format; others as a DATE field with \@ |
| Text | Object | no |  |
| Text | Text from File | yes | `Text from File...` |
| Symbols | Equation | yes | `Insert Equation (OMML/LaTeX)...` |
| Symbols | Ink Equation | no |  |
| Symbols | Symbol | yes | `Insert Symbol (Omega)...` |
| Symbols | Nonbreaking Space | yes | `Nonbreaking Space` |
| Symbols | Nonbreaking Hyphen | yes | `Nonbreaking Hyphen` |
| Symbols | Optional Hyphen | yes | `Optional Hyphen` |

## Draw

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Tools | Select | no |  |
| Tools | Lasso Select | no |  |
| Tools | Eraser | no |  |
| Pens | Pen | no |  |
| Pens | Pencil | no |  |
| Pens | Highlighter | no |  |
| Pens | Add Pen | no |  |
| Convert | Ink to Shape | no |  |
| Convert | Ink to Math | no |  |
| Insert | Drawing Canvas | no |  |
| Replay | Ink Replay | no |  |

## Design

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Document Formatting | Themes | partly | `Office`, `Classic`, `Slate`, `Warm` |
| Document Formatting | Style Set | no |  |
| Document Formatting | Colors | partly | Only together with a theme |
| Document Formatting | Fonts | partly | Only together with a theme |
| Document Formatting | Paragraph Spacing | no |  |
| Document Formatting | Effects | no |  |
| Document Formatting | Set as Default | no |  |
| Page Background | Watermark | partly | `Custom Watermark...`: text, no picture |
| Page Background | Page Color | yes | `More Page Colours...` |
| Page Background | Page Borders | partly | `Toggle Page Border Box`: one style |

## Layout

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Page Setup | Margins | yes | `Page Margins` |
| Page Setup | Orientation | yes | `Toggle Portrait / Landscape` |
| Page Setup | Size | partly | `US Letter`, `A4`; no free size |
| Page Setup | Columns | yes | `Number of Columns...`, `Line Between Columns`; equal widths |
| Page Setup | Breaks | yes | `Section Break: Next Page`, `Column Break` |
| Page Setup | Line Numbers | yes | `Line Numbers: Continuous` |
| Page Setup | Hyphenation | no |  |
| Page Setup | Fit One Page | no |  |
| Page Setup | Page Setup Dialog | yes | `Page Setup...` |
| Page Setup | Set As Default (Page Setup dialog) | no |  |
| Page Setup | Vertical Alignment | no |  |
| Page Setup | Document Grid | no |  |
| Page Setup | Section Direction | no |  |
| Page Setup | Text Direction | no |  |
| Paragraph | Indent | yes | In the paragraph dialog and on the ruler |
| Paragraph | Spacing | yes | `Increase Spacing Before`, `Increase Spacing After` |
| Arrange | Position | partly | Drag the object; no presets |
| Arrange | Wrap Text | yes | `Choose how text flows around the object` |
| Arrange | Bring Forward | partly | `In Front` of the text; no order among objects |
| Arrange | Send Backward | partly | `Behind` the text; no order among objects |
| Arrange | Selection Pane | no |  |
| Arrange | Align | no |  |
| Arrange | Group | no |  |
| Arrange | Rotate | yes | Drag the round handle, `Type an exact angle`, `Flip H`, `Flip V` |

## References

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Table of Contents | Table of Contents | yes | `Insert Table of Contents` |
| Table of Contents | Add Text | partly | Through a heading style |
| Table of Contents | Update Table | yes | `Update All Dynamic Fields`, F9 |
| Table of Contents | Remove Table of Contents | yes | `Remove Table of Contents` |
| Footnotes | Insert Footnote | yes | `Insert Footnote` |
| Footnotes | Insert Endnote | yes | `Insert Endnote` |
| Footnotes | Next Footnote | yes | `Next Note` |
| Footnotes | Show Notes | yes | `Go Between Note and Text` |
| Footnotes | Footnote Options | no |  |
| Research | Researcher | no |  |
| Citations | Insert Citation | no |  |
| Citations | Manage Sources | no |  |
| Citations | Style | no |  |
| Citations | Bibliography | no |  |
| Captions | Insert Caption | partly | `Insert Auto-Numbered Figure Caption`: figures only |
| Captions | Insert Table of Figures | yes | `Insert Table of Figures` |
| Captions | Update Generated Lists | yes | `Update All Dynamic Fields`, F9 |
| Captions | Cross-reference | partly | `Cross-reference...` to bookmarks only |
| Index | Mark Entry | partly | `Mark Index Entry`; no sub-entries |
| Index | Insert Index | partly | `Insert Index`: one level, one column |
| Index | Update Index | yes | `Update All Dynamic Fields`, F9 |
| Table of Authorities | Mark Citation | no |  |
| Table of Authorities | Insert Table of Authorities | no |  |
| Table of Authorities | Update Table | no |  |
| Fields | Update Fields | yes | `Update All Dynamic Fields` |

## Mailings

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Create | Envelopes | no |  |
| Create | Labels | no |  |
| Start Mail Merge | Start Mail Merge | partly | Letters only |
| Start Mail Merge | Select Recipients | partly | `Load CSV/JSON`; no Excel or address book |
| Start Mail Merge | Edit Recipient List | no |  |
| Start Mail Merge | Filter Recipients | no |  |
| Start Mail Merge | Sort Recipients | no |  |
| Write & Insert Fields | Highlight Merge Fields | no |  |
| Write & Insert Fields | Address Block | no |  |
| Write & Insert Fields | Greeting Line | no |  |
| Write & Insert Fields | Insert Merge Field | yes | `Insert custom MERGEFIELD` |
| Write & Insert Fields | Rules | no |  |
| Write & Insert Fields | Match Fields | no |  |
| Preview Results | Preview Results | yes | `Preview Active Recipient Data` |
| Preview Results | Next Record | yes | `Next Mail Merge Record` |
| Preview Results | Previous Record | yes | `Previous Mail Merge Record` |
| Preview Results | First Record | no |  |
| Preview Results | Last Record | no |  |
| Preview Results | Go to Record | no |  |
| Preview Results | Find Recipient | no |  |
| Preview Results | Check for Errors | no |  |
| Finish | Finish & Merge | yes | `Execute Mail Merge across all loaded records` |
| Finish | Print Documents | yes | `Print Merged Documents...` |

## Review

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Proofing | Spelling & Grammar | partly | `Next Spelling Error`; no grammar. Uses the Hunspell dictionaries installed on the computer |
| Proofing | Thesaurus | no |  |
| Proofing | Word Count | yes | `Word Count & Statistics` |
| Speech | Read Aloud | no |  |
| Accessibility | Check Accessibility | partly | `Check Accessibility (next)`: alt text, heading levels, table headers |
| Accessibility | Alt Text | yes | `Alt Text...` |
| Language | Translate | no |  |
| Language | Language | yes | `Set Proofing Language...` |
| Comments | New Comment | yes | `Add New Comment...` |
| Comments | Delete | yes | `Delete Comment` |
| Comments | Delete All Comments in Document | yes | `Delete All Comments` |
| Comments | Delete All Resolved Comments | yes | `Delete All Resolved Comments` |
| Comments | Previous | yes | `Previous Comment` |
| Comments | Next | yes | `Next Comment` |
| Comments | Show Comments | yes | `Show/Hide Comments Pane` |
| Comments | Resolve | yes | `Resolve or Reopen Comment` |
| Comments | Reply | yes | `Reply to Comment...` |
| Tracking | Track Changes | partly | `Toggle Track Changes`: typing, deleting and character formatting; not split or joined paragraphs, tables or pictures |
| Tracking | Display for Review | yes | `Switch Markup Display Mode` |
| Tracking | Show Markup | no |  |
| Tracking | Reviewing Pane | no |  |
| Tracking | Track Changes Options | no |  |
| Changes | Accept | yes | `Accept This Change` |
| Changes | Reject | yes | `Reject This Change` |
| Changes | Accept All | yes | `Accept All Tracked Changes` |
| Changes | Reject All | yes | `Reject All Tracked Changes` |
| Changes | Previous Change | yes | `Previous Change` |
| Changes | Next Change | yes | `Next Change` |
| Compare | Compare | yes | `Compare with Another Version...` |
| Compare | Combine | no |  |
| Protect | Block Authors | no |  |
| Protect | Restrict Editing | no |  |
| Ink | Hide Ink | no |  |

## View

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Views | Read Mode | no |  |
| Views | Print Layout | yes | `Print Layout View` |
| Views | Web Layout | yes | `Web Layout View` |
| Views | Outline | no |  |
| Views | Draft | no |  |
| Immersive | Focus | yes | `Toggle Focus Mode` |
| Immersive | Immersive Reader | no |  |
| Page Movement | Vertical | yes | The only way pages are shown |
| Page Movement | Side to Side | no |  |
| Show | Ruler | partly | `Toggle Ruler`: horizontal only |
| Show | Gridlines | no |  |
| Show | Navigation Pane | partly | `Toggle Navigation Pane`: headings only |
| Zoom | Zoom | yes | The slider at the bottom right |
| Zoom | 100% | partly | With the slider or the zoom buttons |
| Zoom | One Page | yes | `One Page` |
| Zoom | Multiple Pages | no |  |
| Zoom | Page Width | yes | `Fit Page Width` |
| Zoom | Zoom In | yes | `Zoom In` |
| Zoom | Zoom Out | yes | `Zoom Out` |
| Dark Mode | Switch Modes | yes | `Dark`, `Dark Page`, `Contrast` |
| Window | New Window | partly | Start Kata again |
| Window | Arrange All | no |  |
| Window | Split | no |  |
| Window | View Side by Side | no |  |
| Window | Synchronous Scrolling | no |  |
| Window | Switch Windows | no |  |
| Macros | Macros | no |  |
| Macros | Record Macro | no |  |
| SharePoint | Properties | no |  |

## Read Mode

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| View | Column Width | no |  |
| View | Page Color | no |  |
| View | Layout | no |  |

## Developer

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Controls | Rich Text Content Control | no |  |
| Controls | Plain Text Content Control | no |  |
| Controls | Picture Content Control | no |  |
| Controls | Building Block Gallery Content Control | no |  |
| Controls | Check Box Content Control | no |  |
| Controls | Combo Box Content Control | no |  |
| Controls | Drop-Down List Content Control | no |  |
| Controls | Date Picker Content Control | no |  |
| Controls | Repeating Section Content Control | no |  |
| Controls | Design Mode | no |  |
| Controls | Properties | no |  |

## Table Design

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Table Style Options | Table Style Options | yes | `Toggle Bold/Shaded Header Row`, `Total Row`, `Banded Columns` |
| Table Styles | Table Styles | partly | `Apply Table Design Preset`: four designs |
| Table Styles | New Table Style | no |  |
| Table Styles | Modify Table Style | no |  |
| Table Styles | Delete Table Style | no |  |
| Table Styles | Shading | partly | `Cell Shading`: four colours |
| Borders | Borders | partly | Through a table design; not cell by cell |
| Borders | Border Painter | no |  |

## Table Layout

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Table | Select Table | yes | `Select Table` |
| Table | Select Row | yes | `Select Row` |
| Table | Select Column | no |  |
| Table | Select Cell | yes | `Select Cell` |
| Table | View Gridlines | no |  |
| Table | Properties | yes | `Table Properties...` |
| Table | Alt Text | no |  |
| Table | Table Direction | no |  |
| Draw | Draw Table | no |  |
| Draw | Eraser | no |  |
| Rows & Columns | Delete Cells | no |  |
| Rows & Columns | Delete Rows | yes | `Delete Current Row` |
| Rows & Columns | Delete Columns | yes | `Delete Current Column` |
| Rows & Columns | Delete Table | yes | `Delete Table` |
| Rows & Columns | Insert Above | yes | `Insert Row Above` |
| Rows & Columns | Insert Below | yes | `Insert Row Below` |
| Rows & Columns | Insert Left | yes | `Insert Column Left` |
| Rows & Columns | Insert Right | yes | `Insert Column Right` |
| Merge | Merge Cells | partly | `Merge Cells in Current Row`; not over several rows |
| Merge | Split Cells | partly | `Split Merged Cell Back Into Columns` |
| Merge | Split Table | yes | `Split Table` |
| Cell Size | AutoFit | partly | `AutoFit Table Columns Evenly`; not to the contents |
| Cell Size | Row Height | yes | `Row Height...` |
| Cell Size | Column Width | yes | `Column Width...` |
| Cell Size | Distribute Rows | yes | `Distribute Rows` |
| Cell Size | Distribute Columns | yes | `Distribute Columns` |
| Alignment | Alignment | yes | `Cell Vertical Alignment` and the paragraph alignment |
| Alignment | Text Direction | no |  |
| Alignment | Cell Margins | yes | In `Table Properties...` |
| Data | Sort | partly | `Sort Table A to Z`: by the column with the cursor |
| Data | Repeat Header Rows | yes | `Repeat Header Rows` |
| Data | Convert to Text | yes | `Convert to Text` |
| Data | Formula | yes | `Formula...` |

## Equation

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Tools | Equation | yes | `Insert Equation (OMML/LaTeX)...` |
| Tools | Ink Equation | no |  |
| Conversions | Unicode | no |  |
| Conversions | LaTeX | yes | `Edit LaTeX` |
| Conversions | Convert | no |  |
| Conversions | Normal Text | no |  |
| Symbols | Symbols | partly | `Insert Math Symbol`: the common ones |
| Structures | Fraction | yes | LaTeX, or the button a/b |
| Structures | Script | yes | LaTeX, or the button for powers |
| Structures | Radical | yes | LaTeX, or the root button |
| Structures | Integral | yes | LaTeX, or the integral button |
| Structures | Large Operator | yes | LaTeX, or the sum button |
| Structures | Bracket | no |  |
| Structures | Function | no |  |
| Structures | Accent | no |  |
| Structures | Limit and Log | partly | LaTeX, or the button lim |
| Structures | Operator | no |  |
| Structures | Matrix | no |  |
| Equation Options | Change to Inline / Display | no |  |
| Equation Options | Justification | no |  |
| Equation Options | Equation Number (#) | no |  |
| Equation Options | Structure Commands | no |  |

## Outlining

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Outline Tools | Promote to Heading 1 | yes | `Apply Heading 1 Style` |
| Outline Tools | Promote | yes | `Promote` |
| Outline Tools | Outline Level | no |  |
| Outline Tools | Demote | yes | `Demote` |
| Outline Tools | Demote to Body Text | yes | `Demote to Body Text` |
| Outline Tools | Move Up | partly | `Move Paragraph Up`; without the text below a heading |
| Outline Tools | Move Down | partly | `Move Paragraph Down`; without the text below a heading |
| Outline Tools | Expand | no |  |
| Outline Tools | Collapse | no |  |
| Outline Tools | Show Level | no |  |
| Outline Tools | Show Text Formatting | no |  |
| Outline Tools | Show First Line Only | no |  |
| Close | Close Outline View | no |  |

## Picture Format

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Adjust | Remove Background | no |  |
| Adjust | Corrections | no |  |
| Adjust | Color | no |  |
| Adjust | Artistic Effects | no |  |
| Adjust | Transparency | no |  |
| Adjust | Compress Pictures | no |  |
| Adjust | Change Picture | yes | `Change Picture...` |
| Adjust | Reset Picture | partly | `Reset Picture`: size, angle and flips |
| Picture Styles | Picture Styles | no |  |
| Picture Styles | Picture Border | no |  |
| Accessibility | Alt Text | yes | `Alt Text...` |
| Size | Crop | partly | `Crop...` with numbers; not with the mouse |
| Size | Size | yes | Drag the handles, `Type an exact width`, `Type an exact height` |
| Size | Rotation | yes | Drag the round handle, `Type an exact angle` |

## Shape Format

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Accessibility | Alt Text | no |  |
| Shape Styles | Shape Fill | no |  |
| Shape Styles | Shape Fill Gradient | no |  |
| Shape Styles | Format Shape Pane | no |  |
| Shape Styles | Shape Outline | no |  |
| Shape Styles | Shape Effects | no |  |
| WordArt Styles | WordArt Quick Styles | no |  |
| WordArt Styles | Text Fill | no |  |
| WordArt Styles | Text Outline | no |  |
| WordArt Styles | Text Effects Transform | no |  |
| Text | Text Direction | no |  |
| Text | Align Text | no |  |
| Text | Create Link | no |  |

## SmartArt Design

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Create Graphic | Add Shape | no |  |
| Create Graphic | Promote | no |  |
| Create Graphic | Demote | no |  |
| Create Graphic | Text Pane | no |  |
| Layouts | Layouts | no |  |
| SmartArt Styles | Change Colors | no |  |
| Reset | Reset Graphic | no |  |

## Chart Design

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Type | Change Chart Type | no |  |
| Data | Edit Data | no |  |
| Chart Layouts | Chart Title | no |  |
| Chart Layouts | Legend | no |  |
| Chart Layouts | Data Labels | no |  |

## Header & Footer

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Navigation | Go to Header | yes | `Go to Header` |
| Navigation | Go to Footer | yes | `Go to Footer` |
| Navigation | Previous Section | yes | `Previous Section` |
| Navigation | Next Section | yes | `Next Section` |
| Position | Header from Top | no |  |

## Editing

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Keyboard | Type Text | yes |  |
| Keyboard | New Paragraph | yes | Enter |
| Keyboard | Line Break | yes | Shift+Enter |
| Keyboard | Column Break | yes | `Column Break` |
| Keyboard | Tab | yes | Tab |
| Keyboard | Tab Character | no |  |
| Keyboard | Backspace | yes | Backspace |
| Keyboard | Delete | yes | Delete |
| Keyboard | Delete Previous Word | yes | `Delete Previous Word` |
| Keyboard | Delete Next Word | yes | `Delete Next Word` |
| Keyboard | Move Paragraph Up | yes | `Move Paragraph Up` |
| Keyboard | Move Paragraph Down | yes | `Move Paragraph Down` |
| Keyboard | Promote | yes | `Promote` |
| Keyboard | Demote | yes | `Demote` |
| Keyboard | Toggle Unicode Character | yes | `Character from Code` |
| Keyboard | Spike | yes | `Cut to Spike` |
| Keyboard | Insert Spike | yes | `Insert Spike` |
| Navigation | Word Left | yes | `Go to Previous Word` |
| Navigation | Word Right | yes | `Go to Next Word` |
| Navigation | Line Start | yes | `Go to Line Start` |
| Navigation | Line End | yes | `Go to Line End` |
| Navigation | Paragraph Up | yes | `Go to Previous Paragraph` |
| Navigation | Paragraph Down | yes | `Go to Next Paragraph` |
| Navigation | Document Start | yes | `Go to Document Start` |
| Navigation | Document End | yes | `Go to Document End` |
| Navigation | Page Up | yes | `Page Up` |
| Navigation | Page Down | yes | `Page Down` |
| Navigation | Go Back | yes | `Go Back to Last Edit` |
| Selection | Select Word | yes | `Select Word`, or double-click |
| Selection | Select Sentence | yes | `Select Sentence` |
| Selection | Select Paragraph | yes | `Select Paragraph`, or three clicks |
| Selection | Extend Selection (F8) | yes | `Extend Selection` |
| Selection | Column Selection | no |  |
| Fields | Show Field Codes | no |  |
| Fields | Toggle Field Codes | no |  |
| Fields | Edit Field Code | yes | `Edit Field Code...` |
| Fields | Unlink Fields | yes | `Turn Fields into Text` |
| Fields | Lock Fields | no |  |
| Fields | Unlock Fields | no |  |
| Fields | Next Field | yes | `Next Field` |
| Fields | Previous Field | yes | `Previous Field` |

## Tools

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Proofing | AutoCorrect Options | no |  |
| Proofing | Set Proofing Language | yes | `Set Proofing Language...` |
| Customize | Customize Ribbon | no |  |
| Customize | Customize Keyboard | no |  |
| Protection | Encrypt with Password | no |  |
| Templates | Templates and Add-ins | no |  |
| Views | Full Screen View | no |  |
