# 01. Vision and scope

## What Kata is for

Kata is a free word processor for the desktop that people can use in place of Microsoft Word:

1. **Familiar.** The ribbon, the dialogs, the shortcuts and the behaviour of text are those of Word.
2. **Real pages.** The screen, the printer and the PDF get their pages from the same layout.
3. **Careful with Word files.** What Kata does not know in a `.docx` file is kept and saved again.
4. **Private.** No account, no data about its use. Kata only goes online to fetch a font for a script
   that no installed font has, and to send the e-mail of a mail merge.
5. **Tested.** Each part has automatic tests, and each fixed bug gets one.

## Who it is for

| People | What they need |
|---|---|
| Office workers | Open and return `.docx` files with their formatting; tracked changes, comments, PDF |
| Students and authors | Styles, table of contents, footnotes, citations, equations, long documents |
| Law and business | Compare versions, changes with names, headers and footers, protection |
| People on Linux | A desktop program for Word files without Windows |
| Developers | A command line and a server without a window to convert and change documents |

## What it has

The [comparison with Word](10-word-parity-check.md) lists 529 features: 513 are there, one partly, 15
not. In short:

| Area | In Kata | Not, or not fully |
|---|---|---|
| Text and paragraphs | All 17 underlines of Word, text and paragraph colors and borders, WordArt effects, tabs with leaders, lists with levels, drop caps, hyphenation, styles, themes, kerning, ligatures, number forms | |
| Languages | Right-to-left text, scripts whose letters join or change (Arabic, Devanagari, Thai and others), Chinese, Japanese, Korean, input methods, vertical pages, the line rules for Asian text | |
| Pages | Sections, columns with balancing, headers and footers, notes, borders, watermarks, line numbers | |
| Tables | Merged, split and nested cells, styles, repeated header rows, rows across pages, AutoFit, formulas, sorting, floating tables | |
| Objects | Pictures, shapes, icons, text boxes, charts, SmartArt, ink, equations, Excel sheets, embedded files | 3D models, online pictures and videos, maps |
| References | Contents, captions, cross-references, index, citations, table of authorities | |
| Mail merge | Letters, e-mail, envelopes, labels, directory, rules, preview | |
| Review | Tracked changes, comments, compare, combine, spelling, grammar rules, thesaurus, protection, signatures | Translation |
| Files | See the table in the [README](../README.md#files) | |
| Automation | Command line, `kata-mcp` | Macros are kept but never run |

## Goals for speed and size

These are goals. The column on the right says what is tested now; the tests run in debug builds on
shared computers, so their limits are loose.

| What | Goal | Tested |
|---|---|---|
| Layout again after a key press, 100 pages | under 8 ms | under 250 ms, and that only the pages from the change on are made anew (`TC-PERF-001`) |
| Open a file of 100 / 500 pages | 250 / 750 ms | that a long file opens, no time limit |
| PDF of 100 pages | 500 ms | that all pages are there, no time limit |
| Memory for an empty document | 45 MB | no |
| Memory for 100 pages | 150 MB | no |
| Work lost when the power fails | under 2 s | recovery is tested; the journal is written to the disk every second |

## Not planned

- **Writing `.doc` files** (Word 97 to 2003). Kata opens them and saves them as `.docx`.
- **Running VBA macros.** They stay in the file.
- **Accounts and tracking.** Never.
- **Working on one document with several people** needs a server; it is not planned for 1.0.
