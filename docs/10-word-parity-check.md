# 10. Comparison with Microsoft Word

Which features of Word does Kata have? The list of 529 features follows the ribbon of Word. It was
taken from the feature catalogue of [WordCraft](https://github.com/storytold/wordcraft) (MIT or
Apache-2.0, commit 4967264), an open-source word processor written in Rust. Only this list comes from
there; the code and the icons of Kata are its own.

The test `ribbon_buttons` has the names of the buttons Word shows on each tab and checks that Kata
shows them too, each with an icon. Buttons for features with "no" below are left out.

"Partly" means that the feature exists but does less than in Word; the last column says what.
Names in `code` are the names of commands or buttons: find them with Alt+Q, on the ribbon, or in the
"More" menu at the right end of the tabs. The test `word_parity` checks that they exist and that the
numbers below are right.

| Area | yes | partly | no | all |
|---|---|---|---|---|
| File | 23 | 0 | 1 | 24 |
| Quick Access | 5 | 0 | 0 | 5 |
| Title Bar | 1 | 0 | 0 | 1 |
| Home | 108 | 0 | 1 | 109 |
| Insert | 48 | 0 | 5 | 53 |
| Draw | 10 | 0 | 1 | 11 |
| Design | 9 | 0 | 1 | 10 |
| Layout | 24 | 0 | 0 | 24 |
| References | 24 | 0 | 1 | 25 |
| Mailings | 23 | 0 | 0 | 23 |
| Review | 31 | 0 | 2 | 33 |
| View | 26 | 1 | 2 | 29 |
| Read Mode | 3 | 0 | 0 | 3 |
| Developer | 11 | 0 | 0 | 11 |
| Table Design | 8 | 0 | 0 | 8 |
| Table Layout | 33 | 0 | 0 | 33 |
| Equation | 21 | 0 | 1 | 22 |
| Outlining | 13 | 0 | 0 | 13 |
| Picture Format | 14 | 0 | 0 | 14 |
| Shape Format | 13 | 0 | 0 | 13 |
| SmartArt Design | 7 | 0 | 0 | 7 |
| Chart Design | 5 | 0 | 0 | 5 |
| Header & Footer | 5 | 0 | 0 | 5 |
| Editing | 41 | 0 | 0 | 41 |
| Tools | 7 | 0 | 0 | 7 |
| **All** | **513** | **1** | **15** | **529** |

## Not in the list

- Kata opens PDF files as editable text with their pictures and drawings. Scanned pages come in as
  pictures, and pages can break elsewhere.
- `.doc` files of Word 6 to 2003 open with their formatting, tables, pictures and notes. Kata saves them
  as `.docx`.
- Known differences when showing or saving Word files are described in
  [03](03-document-model-and-ooxml.md) and [04](04-layout-and-rendering-engine.md).

## File

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Backstage | New | yes | `New Blank Document` |
| Backstage | Open | yes | `Open Document...`; .docx, .dotx, .doc, .odt, .rtf, .md, .html, .txt, .pdf |
| Backstage | Save | yes | `Save Document` |
| Backstage | Save As | yes | `Save As...` |
| Backstage | Print | yes | `Print...`: preview, page range, copies, both sides, pages per sheet |
| Backstage | Print Markup | yes | A check box on the Print page; comments are listed on a page of their own |
| Backstage | Close | yes | `Close Document` |
| Backstage | Info | yes | `Info` |
| Backstage | Properties | yes | `Document Properties...`, or File > Info |
| Backstage | Export PDF | yes | `Export to PDF...` |
| Backstage | Export Image | yes | `Export Pages as Pictures...`: PNG or JPEG |
| Backstage | Options | yes | `Options...` |
| Options | Numerals | yes | `Numerals: Arabic-Indic`, `Numerals: As the Text Around` |
| Options | Reset Default Formatting | yes | `Reset Default Formatting` |
| Backstage | Share | no |  |
| Backstage | Protect Document | yes | `Protect`, or File > Info |
| Backstage | Inspect Document | yes | `Inspect Document...` |
| Backstage | Check Accessibility | yes | `Check Accessibility`: a list of places at the right |
| Backstage | Check Compatibility | yes | `Check Compatibility` |
| Backstage | Version History | yes | `Version History...`: copies on this computer, made at each save |
| Backstage | Recover Unsaved | yes | `Recover Unsaved Documents...` |
| Backstage | New from Template | yes | File > New: `Executive Report`, `Modern Resume`, `Academic Paper`, and your own templates |
| Backstage | Save as Template | yes | `Save as Template...` |
| Backstage | Personal Templates | yes | File > New, "Your Templates" |

## Quick Access

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Toolbar | Undo | yes | Ctrl+Z |
| Toolbar | Undo List | yes | `Undo List...` |
| Toolbar | Redo | yes | Ctrl+Y |
| Toolbar | Repeat | yes | `Repeat Last Action` |
| Toolbar | AutoSave | yes | `AutoSave (on/off)`, or in the title bar; for .docx files |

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
| Clipboard | Paste Special | yes | `Paste Special...` |
| Clipboard | Cut | yes | Ctrl+X |
| Clipboard | Copy | yes | Ctrl+C |
| Clipboard | Format Painter | yes | `Format Painter` |
| Clipboard | Copy Formatting | yes | `Copy Formatting` |
| Clipboard | Paste Formatting | yes | `Paste Formatting` |
| Clipboard | Clipboard Pane | yes | `Clipboard Pane`: the last 24 pieces |
| Font | Font | yes | `Font` |
| Font | Font Size | yes | `Font Size` |
| Font | Increase Font Size | yes | `Increase Font Size` |
| Font | Decrease Font Size | yes | `Decrease Font Size` |
| Font | Change Case | yes | `Change Case (next)` |
| Font | Clear All Formatting | yes | `Clear Direct Formatting` |
| Font | Set As Default (Font dialog) | yes | `Set As Default...` in the font dialog, for this or all new documents |
| Font | Bold | yes | `Bold` |
| Font | Italic | yes | `Italic` |
| Font | Underline | yes | `Underline` |
| Font | Double Underline | yes | `Double Underline` |
| Font | Underline Color | yes | Any colour in `Font Dialog...` |
| Font | Strikethrough | yes | `Strikethrough` |
| Font | Subscript | yes | `Subscript` |
| Font | Superscript | yes | `Superscript` |
| Font | Text Effects Outline | yes | `Text Outline` |
| Font | Text Effects Shadow | yes | `Text Shadow` |
| Font | Text Effects and Typography | yes | The menu on the Home tab and `Font Dialog...`: outline, shadow, emboss, the effects of WordArt, number styles, ligatures and stylistic sets |
| Font | Text Highlight Color | yes | `Text Highlight Color` |
| Font | Font Color | yes | `Font Color` |
| Font | Character Shading | yes | `Character Shading` |
| Font | Font Dialog | yes | `Font Dialog...` |
| Font | Double Strikethrough | yes | `Double Strikethrough` |
| Font | Small Caps | yes | `Small Caps` |
| Font | Emphasis Mark | yes | `Emphasis Mark`; four kinds in the font dialog |
| Font | All Caps | yes | `All Caps` |
| Font | Hidden | yes | `Hidden Text` |
| Font | Emboss | yes | `Emboss` |
| Font | Engrave | yes | `Engrave` |
| Font | Character Spacing | yes | `Character Spacing...` |
| Font | Character Scale | yes | `Font Dialog...`, tab Advanced |
| Font | Character Position | yes | `Font Dialog...`, tab Advanced |
| Font | Character Border | yes | `Character Border` |
| Font | Phonetic Guide | yes | `Phonetic Guide...` |
| Font | Enclose Characters | yes | `Enclose Characters...` |
| Paragraph | Bullets | yes | `Bulleted List` |
| Paragraph | Numbering | yes | `Numbered List` |
| Paragraph | Multilevel List | yes | `Multilevel List` |
| Paragraph | Define New Multilevel List | yes | `Define New Multilevel List...` |
| Paragraph | Multilevel List Library | yes | `Multilevel List...` |
| Paragraph | Change List Level | yes | `Promote`, `Demote` |
| Paragraph | Restart Numbering | yes | `Restart Numbering`, `Continue Numbering` |
| Paragraph | Define New Bullet | yes | `Define New Bullet...` |
| Paragraph | Define New Number Format | yes | `Define New Number Format...` |
| Paragraph | Set Numbering Value | yes | `Set Numbering Value...` |
| Paragraph | Decrease Indent | yes | `Decrease Indent` |
| Paragraph | Increase Indent | yes | `Increase Indent` |
| Paragraph | Sort | yes | `Sort...`: up to three keys, by text, number or date |
| Paragraph | Show/Hide Marks | yes | `Toggle Formatting Marks (Pilcrow)` |
| Paragraph | Align Left | yes | `Align Left` |
| Paragraph | Center | yes | `Align Center` |
| Paragraph | Align Right | yes | `Align Right` |
| Paragraph | Justify | yes | `Justify` |
| Paragraph | Distributed | yes | `Distributed` |
| Paragraph | Line Spacing | yes | `Line and Paragraph Spacing` |
| Paragraph | Add Space Before | yes | `Add or Remove Space Before` |
| Paragraph | Remove Space After | yes | `Less Space After Paragraph` |
| Paragraph | Shading | yes | `Text Background Color (Shading)` |
| Paragraph | Borders | yes | `Borders and Shading Dialog...` |
| Paragraph | Horizontal Line | yes | `Horizontal Line` |
| Paragraph | Paragraph Dialog | yes | `Paragraph Dialog...` |
| Paragraph | Set As Default (Paragraph dialog) | yes | `Set As Default...` in the paragraph dialog |
| Paragraph | Tabs | yes | `Tabs & Leaders Dialog...` |
| Paragraph | Keep with Next | yes | `Keep with next` in the paragraph dialog |
| Paragraph | Keep Lines Together | yes | `Keep lines together` in the paragraph dialog |
| Paragraph | Page Break Before | yes | In the paragraph dialog |
| Paragraph | Widow/Orphan Control | yes | `Widow/Orphan control` in the paragraph dialog |
| Paragraph | Outline Level | yes | `Outline level:` in the paragraph dialog |
| Paragraph | Hanging Indent | yes | `Hanging Indent` |
| Paragraph | Right-to-Left Text Direction | yes | `Right-to-Left Text Direction` |
| Paragraph | Left-to-Right Text Direction | yes | `Left-to-Right Text Direction` |
| Paragraph | Asian Typography | yes | `Paragraph Dialog...`, tab Asian Typography |
| Styles | Styles Gallery | yes | `Styles Gallery...` |
| Styles | Normal | yes | `Apply Normal Style` |
| Styles | Heading 1 | yes | `Apply Heading 1 Style` |
| Styles | Heading 2 | yes | `Apply Heading 2 Style` |
| Styles | Heading 3 | yes | `Apply Heading 3 Style` |
| Styles | Create a Style | yes | `Create a Style...` |
| Styles | Modify Style | yes | `Modify Style...` |
| Styles | New Documents Based on This Template | yes | In `New Style...` and `Modify Style...` |
| Styles | Update Style to Match | yes | `Update Style to Match Selection` |
| Styles | Delete Style | yes | `Delete Style` |
| Styles | Styles Pane | yes | `Styles Pane` |
| Styles | Style Inspector | yes | `Style Inspector...` |
| Styles | Manage Styles | yes | `Manage Styles...` |
| Styles | Apply Styles | yes | `Apply Styles...` |
| Styles | Character Style | yes | `New Style...`, type Character |
| Editing | Find | yes | `Find in Document` |
| Editing | Find Next | yes | `Next Match` |
| Editing | Find Previous | yes | `Previous Match` |
| Editing | Advanced Find | yes | `Advanced Find...`: also by font format and style |
| Editing | Replace | yes | `Find and Replace` |
| Editing | Replace All | yes | `Replace All` |
| Editing | Go To | yes | `Go To Page / Paragraph / Bookmark...` |
| Editing | Select All | yes | Ctrl+A |
| Editing | Select Objects | yes | `Select Objects`: drag a frame around objects; Shift+click adds one, `Select All Objects` |
| Editing | Select Similar Formatting | yes | `Select All Text with Similar Formatting` |
| Voice | Dictate | no |  |
| Editor | Editor | yes | `Spelling and Grammar...`: rules for common mistakes, no advice on style |

## Insert

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Pages | Cover Page | yes | `Cover Page...`: six designs, `Remove Cover Page` |
| Pages | Blank Page | yes | `Blank Page` |
| Pages | Page Break | yes | `Insert Page Break` |
| Tables | Insert Table | yes | `Insert table`, `Insert Table...` |
| Tables | Draw Table | yes | `Draw Table` |
| Tables | Convert Text to Table | yes | `Convert Text to Table` |
| Tables | Excel Spreadsheet | yes | `Excel Spreadsheet...`: a workbook with formulas, formats and several sheets; formulas with functions that Kata does not know keep their last result |
| Tables | Quick Tables | yes | `Quick Tables...`: five of them |
| Illustrations | Pictures | yes | `Insert Picture...` |
| Illustrations | Online Pictures | no |  |
| Illustrations | Shapes | yes | `Shapes...`, then drag on the page; `Draw Curve`, `Draw Freeform`, `Draw Scribble` |
| Illustrations | Icons | yes | `Icons...`: 325 icons that come with Kata; the online library of Word is not used |
| Illustrations | 3D Models | no |  |
| Illustrations | SmartArt | yes | `SmartArt...`: 151 layouts; the pictures in a file from Word whose layout is unknown are shown as saved |
| Illustrations | Chart | yes | `Chart...`: all kinds except maps, which need data from the internet |
| Illustrations | Screenshot | yes | `Screenshot`: the whole screen or a part of it |
| Illustrations | Drawing Canvas | yes | `New Drawing Canvas` |
| Add-ins | Get Add-ins | no |  |
| Media | Online Video | no |  |
| Links | Link | yes | `Insert Hyperlink...` |
| Links | Remove Link | yes | `Remove Link` |
| Links | Bookmark | yes | `Insert Bookmark...` |
| Links | Cross-reference | yes | `Cross-reference...`: headings, numbered items, bookmarks, notes and captions |
| Comments | Comment | yes | `Add New Comment...` |
| Header & Footer | Header | yes | `Edit Header`, or double-click the margin |
| Header & Footer | Footer | yes | `Edit Footer`, or double-click the margin |
| Header & Footer | Page Number | yes | `Page Number` |
| Header & Footer | Edit Header | yes | `Edit Header` |
| Header & Footer | Edit Footer | yes | `Edit Footer` |
| Header & Footer | Remove Header | yes | `Remove Header` |
| Header & Footer | Remove Footer | yes | `Remove Footer` |
| Header & Footer | Format Page Numbers | yes | `Format i, ii, iii`, `Start Page Numbers at...` |
| Header & Footer | Close Header and Footer | yes | `Close Header & Footer`, or Esc |
| Header & Footer | Different First Page | yes | `Different First Page` |
| Header & Footer | Different Odd & Even | yes | `Different Odd & Even Pages` |
| Header & Footer | Link to Previous | yes | `Link to Previous` |
| Text | Text Box | yes | `Simple Text Box` |
| Text | Quick Parts | yes | `Quick Parts...`, F3 inserts one by its name |
| Text | AutoText | yes | `AutoText...` |
| Text | Document Property | yes | `Document Property...` |
| Text | Field | yes | `Field...`: 41 fields with their options; Alt+F9 shows the codes |
| Text | WordArt | yes | `WordArt...` |
| Text | Drop Cap | yes | `Drop Cap...` |
| Text | Signature Line | yes | `Signature Line...`, `Sign This Document...`, `View Signatures...`; signs with a certificate from a file or one made in Kata, and does not check who issued it |
| Text | Date & Time | yes | `Date and Time Formats...`: 17 formats, also updating by itself |
| Text | Object | yes | `Object...`: any file, opened in its own program; also `Text from File...` |
| Text | Text from File | yes | `Text from File...` |
| Symbols | Equation | yes | `Insert New Equation` (Alt+=), `Equation Gallery...` |
| Symbols | Ink Equation | no |  |
| Symbols | Symbol | yes | `Insert Symbol (Omega)...` |
| Symbols | Nonbreaking Space | yes | `Nonbreaking Space` |
| Symbols | Nonbreaking Hyphen | yes | `Nonbreaking Hyphen` |
| Symbols | Optional Hyphen | yes | `Optional Hyphen` |

## Draw

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Tools | Select | yes | `Put Pens Away (Select)` or Esc |
| Tools | Lasso Select | yes | `Lasso Select` |
| Tools | Eraser | yes | `Stroke Eraser`, `Small Eraser`, `Medium Eraser`, `Large Eraser` |
| Pens | Pen | yes | `Pen` |
| Pens | Pencil | yes | `Pencil` |
| Pens | Highlighter | yes | `Highlighter Pen` |
| Pens | Add Pen | yes | `Add Pen`, `Add Pencil`, `Add Highlighter`; `Pen Color and Thickness...` |
| Convert | Ink to Shape | yes | `Ink to Shape`: lines, arrows, rectangles, ellipses, triangles, diamonds and other straight-sided shapes |
| Convert | Ink to Math | no |  |
| Insert | Drawing Canvas | yes | `New Drawing Canvas` |
| Replay | Ink Replay | yes | `Ink Replay` |

## Design

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Document Formatting | Themes | yes | `Themes...`: 32 themes, and theme files (.thmx) can be opened and saved |
| Document Formatting | Style Set | yes | `Style Sets...`: ten |
| Document Formatting | Colors | yes | `Theme Colors...` |
| Document Formatting | Fonts | yes | `Theme Fonts...` |
| Document Formatting | Paragraph Spacing | yes | `Paragraph Spacing...` |
| Document Formatting | Effects | no |  |
| Document Formatting | Set as Default | yes | `Set as Default for New Documents` |
| Page Background | Watermark | yes | `Watermark...`: text or picture |
| Page Background | Page Color | yes | `More Page Colours...` |
| Page Background | Page Borders | yes | `Page Borders...`: style, colour, width and sides |

## Layout

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Page Setup | Margins | yes | `Margins` |
| Page Setup | Orientation | yes | `Orientation` |
| Page Setup | Size | yes | `Paper Size...`: 22 sizes; any other in `Page Setup...` |
| Page Setup | Columns | yes | `Number of Columns...`, `Line Between Columns`; equal widths |
| Page Setup | Breaks | yes | `Section Break: Next Page`, `Column Break` |
| Page Setup | Line Numbers | yes | `Line Numbers: Continuous` |
| Page Setup | Hyphenation | yes | `Hyphenation: Automatic`, `Hyphenation Options...`; English |
| Page Setup | Fit One Page | yes | `Fit One Page` |
| Page Setup | Page Setup Dialog | yes | `Page Setup...` |
| Page Setup | Set As Default (Page Setup dialog) | yes | `Set As Default...` in `Page Setup...` |
| Page Setup | Vertical Alignment | yes | `Page Setup...`, tab Layout |
| Page Setup | Document Grid | yes | `Page Setup...`, tab Document Grid |
| Page Setup | Section Direction | yes | `Page Setup...`, tab Layout |
| Page Setup | Text Direction | yes | `Text Direction: Vertical`, `Text Direction: Rotate All Text 90°`, `Text Direction: Rotate All Text 270°`, `Text Direction: Rotate Asian Characters 270°` |
| Paragraph | Indent | yes | In the paragraph dialog and on the ruler |
| Paragraph | Spacing | yes | `Space before:`, `Space after:` |
| Arrange | Position | yes | `Position on Page...` |
| Arrange | Wrap Text | yes | `Wrap Text` |
| Arrange | Bring Forward | yes | `Bring Forward`, `Bring to Front`, `Bring in Front of Text` |
| Arrange | Send Backward | yes | `Send Backward`, `Send to Back`, `Send Behind Text` |
| Arrange | Selection Pane | yes | `Selection Pane` (Alt+F10) |
| Arrange | Align | yes | `Align Objects Left` and the others of that menu |
| Arrange | Group | yes | `Group Objects`, `Ungroup Objects` |
| Arrange | Rotate | yes | Drag the round handle, `Rotation...`, `Flip Horizontal`, `Flip Vertical` |

## References

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Table of Contents | Table of Contents | yes | `Insert Table of Contents` |
| Table of Contents | Add Text | yes | `Add Text...` |
| Table of Contents | Update Table | yes | `Update All Dynamic Fields`, F9 |
| Table of Contents | Remove Table of Contents | yes | `Remove Table of Contents` |
| Footnotes | Insert Footnote | yes | `Insert Footnote` |
| Footnotes | Insert Endnote | yes | `Insert Endnote` |
| Footnotes | Next Footnote | yes | `Next Note` |
| Footnotes | Show Notes | yes | `Go Between Note and Text` |
| Footnotes | Footnote Options | yes | `Footnote and Endnote Options...` |
| Research | Researcher | no |  |
| Citations | Insert Citation | yes | `Insert Citation...` |
| Citations | Manage Sources | yes | `Manage Sources...` |
| Citations | Style | yes | `Citation Style...`: 8 styles |
| Citations | Bibliography | yes | `Bibliography...` |
| Captions | Insert Caption | yes | `Insert Caption...` |
| Captions | Insert Table of Figures | yes | `Insert Table of Figures...` |
| Captions | Update Generated Lists | yes | `Update All Dynamic Fields`, F9 |
| Captions | Cross-reference | yes | `Cross-reference...` |
| Index | Mark Entry | yes | `Mark Entry...` |
| Index | Insert Index | yes | `Insert Index...` |
| Index | Update Index | yes | `Update All Dynamic Fields`, F9 |
| Table of Authorities | Mark Citation | yes | `Mark Citation...` |
| Table of Authorities | Insert Table of Authorities | yes | `Insert Table of Authorities...` |
| Table of Authorities | Update Table | yes | `Update All Dynamic Fields`, F9 |
| Fields | Update Fields | yes | `Update All Dynamic Fields` |

## Mailings

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Create | Envelopes | yes | `Envelopes...` |
| Create | Labels | yes | `Labels...` |
| Start Mail Merge | Start Mail Merge | yes | `Start Mail Merge: Letters`, `Start Mail Merge: E-mail Messages`, envelopes, labels, directory, `Step-by-Step Mail Merge Wizard...`; e-mail goes through a mail server (`Mail Account...`) or into message files |
| Start Mail Merge | Select Recipients | yes | `Select Recipients: Use an Existing List...` (Excel, CSV, Word, web page), `Select Recipients: Type a New List...`, `Select Recipients: Choose from Outlook Contacts...` (the file that Outlook exports) |
| Start Mail Merge | Edit Recipient List | yes | `Edit Recipient List...` |
| Start Mail Merge | Filter Recipients | yes | `Edit Recipient List...`, Filter |
| Start Mail Merge | Sort Recipients | yes | `Edit Recipient List...`, Sort or a click on a column |
| Write & Insert Fields | Highlight Merge Fields | yes | `Highlight Merge Fields` |
| Write & Insert Fields | Address Block | yes | `Address Block...` |
| Write & Insert Fields | Greeting Line | yes | `Greeting Line...` |
| Write & Insert Fields | Insert Merge Field | yes | `Insert Merge Field...` |
| Write & Insert Fields | Rules | yes | `Rule: If...Then...Else...` and the others |
| Write & Insert Fields | Match Fields | yes | `Match Fields...` |
| Preview Results | Preview Results | yes | `Preview Results` |
| Preview Results | Next Record | yes | `Next Record` |
| Preview Results | Previous Record | yes | `Previous Record` |
| Preview Results | First Record | yes | `First Record` |
| Preview Results | Last Record | yes | `Last Record` |
| Preview Results | Go to Record | yes | `Go to Record...` |
| Preview Results | Find Recipient | yes | `Find Recipient...` |
| Preview Results | Check for Errors | yes | `Check for Errors` |
| Finish | Finish & Merge | yes | `Edit Individual Documents...` |
| Finish | Print Documents | yes | `Print Merged Documents...` |

## Review

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Proofing | Spelling & Grammar | yes | `Spelling and Grammar...`: uses the Hunspell dictionaries of the computer, and rules for common mistakes |
| Proofing | Thesaurus | yes | `Thesaurus...`: the thesaurus files of the computer, else the English WordNet that is part of Kata |
| Proofing | Word Count | yes | `Word Count & Statistics` |
| Speech | Read Aloud | yes | `Read Aloud (on/off)`, with the speech program of the system |
| Accessibility | Check Accessibility | yes | `Check Accessibility` |
| Accessibility | Alt Text | yes | `Alt Text...` |
| Language | Translate | no |  |
| Language | Language | yes | `Set Proofing Language...` |
| Comments | New Comment | yes | `Add New Comment...` |
| Comments | Delete | yes | `Delete Comment` |
| Comments | Delete All Comments in Document | yes | `Delete All Comments` |
| Comments | Delete All Resolved Comments | yes | `Delete All Resolved Comments` |
| Comments | Previous | yes | `Previous Comment` |
| Comments | Next | yes | `Next Comment` |
| Comments | Show Comments | yes | `Show Comments` |
| Comments | Resolve | yes | `Resolve or Reopen Comment` |
| Comments | Reply | yes | `Reply to Comment...` |
| Tracking | Track Changes | yes | `Toggle Track Changes`: text, formats, paragraphs, tables, pictures |
| Tracking | Display for Review | yes | The list "All Markup" on the Review tab |
| Tracking | Show Markup | yes | `Show Markup...` |
| Tracking | Reviewing Pane | yes | `Reviewing Pane` |
| Tracking | Track Changes Options | yes | `Track Changes Options...` |
| Changes | Accept | yes | `Accept This Change` |
| Changes | Reject | yes | `Reject This Change` |
| Changes | Accept All | yes | `Accept All Tracked Changes` |
| Changes | Reject All | yes | `Reject All Tracked Changes` |
| Changes | Previous Change | yes | `Previous Change` |
| Changes | Next Change | yes | `Next Change` |
| Compare | Compare | yes | `Compare Documents...` |
| Compare | Combine | yes | `Combine Documents...` |
| Protect | Block Authors | no | Needs a server where several people edit at once |
| Protect | Restrict Editing | yes | `Restrict Editing...` |
| Ink | Hide Ink | yes | `Hide Ink` |

## View

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Views | Read Mode | yes | `Read Mode` |
| Views | Print Layout | yes | `Print Layout` |
| Views | Web Layout | yes | `Web Layout` |
| Views | Outline | yes | `Outline` |
| Views | Draft | yes | `Draft` |
| Immersive | Focus | yes | `Toggle Focus Mode` |
| Immersive | Immersive Reader | yes | `Immersive Reader` |
| Page Movement | Vertical | yes | The only way pages are shown |
| Page Movement | Side to Side | yes | `Side to Side` |
| Show | Ruler | yes | `Toggle Ruler` |
| Show | Gridlines | yes | `Gridlines (on/off)` |
| Show | Navigation Pane | yes | `Toggle Navigation Pane`: headings, pages and results |
| Zoom | Zoom | yes | The slider at the bottom right |
| Zoom | 100% | yes | `Zoom to 100%` |
| Zoom | One Page | yes | `One Page` |
| Zoom | Multiple Pages | yes | `Multiple Pages` |
| Zoom | Page Width | yes | `Page Width` |
| Zoom | Zoom In | yes | `Zoom In` |
| Zoom | Zoom Out | yes | `Zoom Out` |
| Dark Mode | Switch Modes | yes | `Dark`, `Dark Page`, `High Contrast` |
| Window | New Window | yes | `New Window` |
| Window | Arrange All | yes | `Arrange All Windows` |
| Window | Split | yes | `Split Window (on/off)` |
| Window | View Side by Side | yes | `View Side by Side (on/off)` |
| Window | Synchronous Scrolling | yes | `Synchronous Scrolling (on/off)` |
| Window | Switch Windows | yes | `Switch Windows...` |
| Macros | Macros | no |  |
| Macros | Record Macro | no |  |
| SharePoint | Properties | partly | `Document Properties...`; no SharePoint server |

## Read Mode

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| View | Column Width | yes | `Column Width: Narrow`, `Column Width: Normal`, `Column Width: Wide` |
| View | Page Color | yes | `Reading Color: None`, `Reading Color: Sepia`, `Reading Color: Inverse` |
| View | Layout | yes | `Reading Layout: Columns`, `Reading Layout: Paper` |

## Developer

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Controls | Rich Text Content Control | yes | `Rich Text Content Control` |
| Controls | Plain Text Content Control | yes | `Plain Text Content Control` |
| Controls | Picture Content Control | yes | `Picture Content Control` |
| Controls | Building Block Gallery Content Control | yes | `Building Block Gallery Content Control` |
| Controls | Check Box Content Control | yes | `Check Box Content Control` |
| Controls | Combo Box Content Control | yes | `Combo Box Content Control` |
| Controls | Drop-Down List Content Control | yes | `Drop-Down List Content Control` |
| Controls | Date Picker Content Control | yes | `Date Picker Content Control` |
| Controls | Repeating Section Content Control | yes | `Repeating Section Content Control` |
| Controls | Design Mode | yes | `Design Mode (on/off)` |
| Controls | Properties | yes | `Content Control Properties...` |

## Table Design

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Table Style Options | Table Style Options | yes | `Header Row`, `Total Row`, `Banded Rows`, `First Column`, `Last Column`, `Banded Columns` |
| Table Styles | Table Styles | yes | `Table Styles...`: the 105 designs of Word |
| Table Styles | New Table Style | yes | `New Table Style...` |
| Table Styles | Modify Table Style | yes | `Modify Table Style...` |
| Table Styles | Delete Table Style | yes | `Delete Table Style` |
| Table Styles | Shading | yes | `Cell Shading...` |
| Borders | Borders | yes | `Table Borders...`, `Table Borders and Shading...` |
| Borders | Border Painter | yes | `Border Painter` with the style, weight and color of the pen |

## Table Layout

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Table | Select Table | yes | `Select Table` |
| Table | Select Row | yes | `Select Row` |
| Table | Select Column | yes | `Select Column`, or a click above the column |
| Table | Select Cell | yes | `Select Cell` |
| Table | View Gridlines | yes | `View Gridlines` |
| Table | Properties | yes | `Table Properties...` |
| Table | Alt Text | yes | In `Table Properties...` |
| Table | Table Direction | yes | `Right-to-Left Table`, `Left-to-Right Table` |
| Draw | Draw Table | yes | `Draw Table` |
| Draw | Eraser | yes | `Eraser` |
| Rows & Columns | Delete Cells | yes | `Delete Cells...` |
| Rows & Columns | Delete Rows | yes | `Delete Rows` |
| Rows & Columns | Delete Columns | yes | `Delete Columns` |
| Rows & Columns | Delete Table | yes | `Delete Table` |
| Rows & Columns | Insert Above | yes | `Insert Row Above` |
| Rows & Columns | Insert Below | yes | `Insert Row Below` |
| Rows & Columns | Insert Left | yes | `Insert Left` |
| Rows & Columns | Insert Right | yes | `Insert Right` |
| Merge | Merge Cells | yes | `Merge Cells` |
| Merge | Split Cells | yes | `Split Cells...` |
| Merge | Split Table | yes | `Split Table` |
| Cell Size | AutoFit | yes | `AutoFit Contents`, `AutoFit Window`, `Fixed Column Width` |
| Cell Size | Row Height | yes | `Row Height...` |
| Cell Size | Column Width | yes | `Column Width...` |
| Cell Size | Distribute Rows | yes | `Distribute Rows` |
| Cell Size | Distribute Columns | yes | `Distribute Columns` |
| Alignment | Alignment | yes | `Align Top Left` and so on, and the paragraph alignment |
| Alignment | Text Direction | yes | `Turn Text in Cells` |
| Alignment | Cell Margins | yes | In `Table Properties...` |
| Data | Sort | yes | `Sort...`, `Sort Table A to Z` |
| Data | Repeat Header Rows | yes | `Repeat Header Rows` |
| Data | Convert to Text | yes | `Convert to Text` |
| Data | Formula | yes | `Formula...` |

## Equation

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Tools | Equation | yes | `Insert New Equation`, `Equation Gallery...`: typed and changed where it is |
| Tools | Ink Equation | no |  |
| Conversions | Unicode | yes | `Unicode Equations` |
| Conversions | LaTeX | yes | `LaTeX Equations`, `Edit Equation as LaTeX...` |
| Conversions | Convert | yes | `Equation to Professional`, `Equation to Linear`, also for all equations |
| Conversions | Normal Text | yes | `Normal Text in Equation` |
| Symbols | Symbols | yes | `Math Symbols...`: 15 sets |
| Structures | Fraction | yes | `Fraction...` |
| Structures | Script | yes | `Script...` |
| Structures | Radical | yes | `Radical...` |
| Structures | Integral | yes | `Integral...` |
| Structures | Large Operator | yes | `Large Operator...` |
| Structures | Bracket | yes | `Bracket...` |
| Structures | Function | yes | `Math Function...` |
| Structures | Accent | yes | `Accent...` |
| Structures | Limit and Log | yes | `Limit and Log...` |
| Structures | Operator | yes | `Operator...` |
| Structures | Matrix | yes | `Matrix...` |
| Equation Options | Change to Inline / Display | yes | `Change Equation to Inline`, `Change Equation to Display` |
| Equation Options | Justification | yes | `Equation on the Left` and the other three |
| Equation Options | Equation Number (#) | yes | `Equation Number`, or `#` and Enter while typing |
| Equation Options | Structure Commands | yes | The right-click menu in an equation; `Insert Row in Matrix` and others |

## Outlining

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Outline Tools | Promote to Heading 1 | yes | `Promote to Heading 1` |
| Outline Tools | Promote | yes | `Promote` |
| Outline Tools | Outline Level | yes | `Outline Level...` |
| Outline Tools | Demote | yes | `Demote` |
| Outline Tools | Demote to Body Text | yes | `Demote to Body Text` |
| Outline Tools | Move Up | yes | `Move Heading Up` |
| Outline Tools | Move Down | yes | `Move Heading Down` |
| Outline Tools | Expand | yes | `Expand` |
| Outline Tools | Collapse | yes | `Collapse` |
| Outline Tools | Show Level | yes | `Show Level...` |
| Outline Tools | Show Text Formatting | yes | `Show Text Formatting` |
| Outline Tools | Show First Line Only | yes | `Show First Line Only` |
| Close | Close Outline View | yes | `Close Outline View` |

## Picture Format

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Adjust | Remove Background | yes | `Remove Background`: finds the background; lines drawn by hand keep or remove areas |
| Adjust | Corrections | yes | `Picture Corrections...` |
| Adjust | Color | yes | `Picture Color...` |
| Adjust | Artistic Effects | yes | `Artistic Effects...`: all 22 |
| Adjust | Transparency | yes | `Picture Transparency...` |
| Adjust | Compress Pictures | yes | `Compress Pictures...` |
| Adjust | Change Picture | yes | `Change Picture...` |
| Adjust | Reset Picture | yes | `Reset Picture Look`, `Reset Picture` |
| Picture Styles | Picture Styles | yes | `Picture Styles...`, `Picture Layout...` |
| Picture Styles | Picture Border | yes | `Picture Border...` |
| Accessibility | Alt Text | yes | `Alt Text...` |
| Size | Crop | yes | `Crop by Dragging`, `Crop to Shape...`, `Crop...` with numbers |
| Size | Size | yes | Drag the handles, `Width:`, `Height:` |
| Size | Rotation | yes | Drag the round handle, `Rotation...` |

## Shape Format

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Accessibility | Alt Text | yes | `Alt Text...` |
| Shape Styles | Shape Fill | yes | `Shape Fill...`, `Fill with Picture...` |
| Shape Styles | Shape Fill Gradient | yes | `Gradient Fill...`: ready-made ones and own stops, direction and angle |
| Shape Styles | Format Shape Pane | yes | `Format Shape...` |
| Shape Styles | Shape Outline | yes | `Shape Outline...` |
| Shape Styles | Shape Effects | yes | `Shape Effects...`: shadow, reflection, glow, soft edges, bevel, 3-D rotation |
| WordArt Styles | WordArt Quick Styles | yes | `Text Effects...` |
| WordArt Styles | Text Fill | yes | `Text Fill...` |
| WordArt Styles | Text Outline | yes | `Text Outline...` |
| WordArt Styles | Text Effects Transform | yes | `Transform Text...` |
| Text | Text Direction | yes | `Text Direction in Shape...` |
| Text | Align Text | yes | `Align Text in Shape...` |
| Text | Create Link | yes | `Create Text Box Link`, `Break Text Box Link` |

## SmartArt Design

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Create Graphic | Add Shape | yes | `Add Shape After`, `Add Shape Before`, `Add Shape Above`, `Add Shape Below`, `Add Assistant` |
| Create Graphic | Promote | yes | `Promote Shape` |
| Create Graphic | Demote | yes | `Demote Shape` |
| Create Graphic | Text Pane | yes | `SmartArt Text Pane...` |
| Layouts | Layouts | yes | `SmartArt Layouts...` |
| SmartArt Styles | Change Colors | yes | `Change SmartArt Colors...` |
| Reset | Reset Graphic | yes | `Reset Graphic` |

## Chart Design

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Type | Change Chart Type | yes | `Change Chart Type...` |
| Data | Edit Data | yes | `Edit Chart Data...` |
| Chart Layouts | Chart Title | yes | `Chart Title...` |
| Chart Layouts | Legend | yes | `Legend...` |
| Chart Layouts | Data Labels | yes | `Data Labels...` |

## Header & Footer

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Navigation | Go to Header | yes | `Go to Header` |
| Navigation | Go to Footer | yes | `Go to Footer` |
| Navigation | Previous Section | yes | `Previous Section` |
| Navigation | Next Section | yes | `Next Section` |
| Position | Header from Top | yes | `Header and Footer Position...` |

## Editing

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Keyboard | Type Text | yes |  |
| Keyboard | New Paragraph | yes | Enter |
| Keyboard | Line Break | yes | Shift+Enter |
| Keyboard | Column Break | yes | `Column Break` |
| Keyboard | Tab | yes | Tab |
| Keyboard | Tab Character | yes | Ctrl+Tab in a table cell |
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
| Selection | Column Selection | yes | Alt and drag; further pieces with Ctrl and drag |
| Fields | Show Field Codes | yes | `Show Field Codes` |
| Fields | Toggle Field Codes | yes | `Show or Hide Code of This Field` |
| Fields | Edit Field Code | yes | `Edit Field Code...` |
| Fields | Unlink Fields | yes | `Turn Fields into Text` |
| Fields | Lock Fields | yes | `Lock Field` |
| Fields | Unlock Fields | yes | `Unlock Field` |
| Fields | Next Field | yes | `Next Field` |
| Fields | Previous Field | yes | `Previous Field` |

## Tools

| Group | Feature | Kata | Where, or what is missing |
|---|---|---|---|
| Proofing | AutoCorrect Options | yes | `AutoCorrect Options...` |
| Proofing | Set Proofing Language | yes | `Set Proofing Language...` |
| Customize | Customize Ribbon | yes | `Customize Ribbon...`: hide, move, rename and add tabs, groups and commands |
| Customize | Customize Keyboard | yes | `Customize Keyboard...` |
| Protection | Encrypt with Password | yes | `Encrypt with Password...` |
| Templates | Templates and Add-ins | yes | `Document Template...` |
| Views | Full Screen View | yes | `Full Screen View (on/off)` |
