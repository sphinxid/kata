# 05. User interface

People who know Word should find everything where they expect it. Dialogs are the usual ones with clear
names, and what cannot be done says so.

## How it is built

`kata-ui` draws its own controls. Every action is a `UiEvent` for the `AppController`, so tests can use
the whole interface without a window. Each document has one controller; several windows of a document
take turns with it.

## The window

```text
+--------------------------------------------------------------------------+
| Save  Undo  Redo  AutoSave      Letter.docx - Kata                       |
| File  Home  Insert  Draw  Design  Layout  References  Mailings  Review … |
| [ buttons of the tab, in groups                                        ] |
+--------------------------------------------------------------------------+
| Navigation |            ruler                             | Pane at the  |
| headings,  |  +----------------------------------------+  | right:       |
| pages,     |  |              the page                  |  | styles,      |
| results    |  |                                        |  | comments, …  |
+--------------------------------------------------------------------------+
| Page 1 of 12 | 3,412 words | language      views      zoom ---+--- 100% |
+--------------------------------------------------------------------------+
```

- **Themes**: light, dark, dark with dark pages, high contrast. Dark pages change only the screen.
- **Views**: Print Layout, Web Layout, Draft, Outline, Read Mode, Focus and Immersive Reader; split
  window, side by side, several windows.
- **Zoom**: the slider goes from 50 to 250 %, the zoom commands from 10 to 500 %.
- **Scaling of the system**, for example 125 %: the whole window is drawn larger, sharp and not
  stretched. It follows at once when the scaling changes or the window goes to another screen. New
  windows are not larger than the screen. **File > Options > Scaling** sets another size for the whole
  window, and one for the ribbon, menus and dialogs only, which leaves the page as it is. Kata does not
  read the setting for larger text of the system.
- **Language**: the interface is in English. Labels for screen readers also exist in Indonesian, French
  and Japanese.

## The ribbon

Every button and what it does is in the [comparison with Word](10-word-parity-check.md); a test checks
that the list and the ribbon agree.

| Tab | Groups of buttons for |
|---|---|
| File | New, Open, Info, Save, Save As, Export to PDF, Print, Options, Close |
| Home | Clipboard, font, paragraph, styles, find and replace |
| Insert | Pages, tables, pictures, shapes, icons, charts, SmartArt, links, comments, headers, text, symbols |
| Draw | Pens, eraser, lasso |
| Design | Themes, colors, fonts, watermark, page color and borders |
| Layout | Margins, paper, columns, breaks, line numbers, hyphenation, indents, arranging objects |
| References | Contents, notes, citations, captions, index, table of authorities |
| Mailings | Envelopes, labels, mail merge, e-mail |
| Review | Spelling, thesaurus, read aloud, comments, tracked changes, compare, protect |
| View | Views, ruler, gridlines, panes, zoom, windows |
| Developer | Content controls, form fields, protection |

More tabs appear with what is selected: Table Design, Table Layout, Picture Format, Shape Format, Chart
Design, SmartArt Design, Equation, Header & Footer, Outlining. Tabs can be hidden, moved and added.
Commands without a button are in the "More" menu and in the search (`Alt+Q`).

### Files

**Open** and **Save As** show a file dialog with folders, a list and the file type. **Save** asks nothing
if the document has a name. A PDF is made with **Export to PDF**, not with Save As. **Print** shows a
preview with printer, pages, copies, both sides and pages per sheet.

## Mouse

| Action | Result |
|---|---|
| Click, double click, triple click | Place the cursor, select the word, the paragraph |
| Click left of the text once, twice, three times | Select the line, the paragraph, everything |
| `Shift` + click | Extend the selection |
| `Ctrl` + drag | Add to the selection |
| `Alt` + drag | Select a rectangle |
| `Ctrl` + click on a link | Open it |
| Double click in the margin at the top or bottom | Edit the header or footer |
| Wheel | Scroll the pages, or the menu or list under the pointer |
| Handles of a picture or shape | Resize; the round one turns it. `Shift` keeps to steps of 15° |
| Markers on the ruler | First-line indent and left indent |

## Keyboard

On a Mac, `Cmd` works like `Ctrl`. `Alt` alone shows a letter on each tab. Shortcuts can be changed in
the dialog `Customize Keyboard...`.

| Action | Keys |
|---|---|
| New, open, save, print | `Ctrl+N`, `Ctrl+O`, `Ctrl+S`, `Ctrl+P` |
| Save As | `F12` |
| Undo, redo or repeat | `Ctrl+Z`, `Ctrl+Y` (`Ctrl+Shift+Z`, `F4`) |
| Cut, copy, paste, paste only text | `Ctrl+X`, `Ctrl+C`, `Ctrl+V`, `Ctrl+Shift+V` |
| Copy and paste the format | `Ctrl+Alt+C`, `Ctrl+Alt+V` |
| Bold, italic, underline, double underline | `Ctrl+B`, `Ctrl+I`, `Ctrl+U`, `Ctrl+Shift+D` |
| Font dialog, larger, smaller | `Ctrl+D`, `Ctrl+]`, `Ctrl+[` (`Ctrl+Shift+>`, `Ctrl+Shift+<`) |
| Subscript, superscript | `Ctrl+=`, `Ctrl+Shift++` |
| All caps, small caps, change case | `Ctrl+Shift+A`, `Ctrl+Shift+K`, `Shift+F3` |
| Remove the format of the text, of the paragraph | `Ctrl+Space`, `Ctrl+Q` |
| Left, center, right, justify, distribute | `Ctrl+L`, `Ctrl+E`, `Ctrl+R`, `Ctrl+J`, `Ctrl+Shift+J` |
| Line spacing 1, 1.5, 2 | `Ctrl+1`, `Ctrl+5`, `Ctrl+2` |
| Indent more, less; hanging indent | `Ctrl+M`, `Ctrl+Shift+M`; `Ctrl+T` |
| Bullets | `Ctrl+Shift+L` |
| Normal, Heading 1 to 3 | `Ctrl+Shift+N`, `Ctrl+Alt+1` to `3` |
| Move a paragraph; change its level | `Alt+Shift+Up`, `Down`; `Alt+Shift+Left`, `Right` |
| Line break, page break, column break | `Shift+Enter`, `Ctrl+Enter`, `Ctrl+Shift+Enter` |
| Find, replace, go to | `Ctrl+F`, `Ctrl+H`, `Ctrl+G` (`F5`) |
| Link, comment, footnote, endnote | `Ctrl+K`, `Ctrl+Alt+M`, `Ctrl+Alt+F`, `Ctrl+Alt+D` |
| Equation | `Alt+=` |
| Track changes | `Ctrl+Shift+E` |
| Spelling, thesaurus | `F7`, `Shift+F7` |
| Update fields, show their codes | `F9`, `Alt+F9` |
| Marks for paragraphs and spaces | `Ctrl+Shift+8` |
| Word count | `Ctrl+Shift+G` |
| Search for a command, list of shortcuts | `Alt+Q`, `F1` |

In a table, `Tab` goes to the next cell and adds a row after the last one.

## Screen readers

`accessibility.rs` describes the window, and `accesskit` passes that on to the system: AT-SPI on Linux,
UI Automation on Windows, and AppKit on macOS. It is made only while a screen reader asks for it.

- **Controls**: taken from what can be clicked on the screen, so none can be forgotten. Each has a name,
  what it is, its state and its shortcut. A test opens every command, dialog and list and fails if
  something has no name.
- **Dialogs and menus**: with their title, their texts, and the field that has the keyboard.
- **The document**: headings with their level, lists, tables with rows and cells, pictures with their
  alternative text, and each line with the cursor and the selection. Only the pages on the screen and
  around the cursor are described.
- **Back to Kata**: a screen reader can press buttons, fill in fields, move the cursor and type.

Rulers, scroll bars and handles are left out; there are commands for what they do. **Read Aloud** reads
the text with the speech program of the system.
