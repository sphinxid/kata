# 08. Roadmap

## Finished

| Step | What came with it |
|---|---|
| Foundation | Workspace, checks, built-in fonts, test harness |
| Editor | Document, styles, edits and undo, layout, window, crash recovery |
| Pages | Sections, breaks, tabs, spacing, layout of only what changed, rulers, views |
| Files | `.docx`, `.dotx`, PDF export, printing, `.odt`, `.rtf`, `.html`, `.md`, `.txt`, `.tex`, command line |
| Structure | Tables, lists, pictures, headers and footers, notes |
| Review | Tracked changes, comments, spelling, search, compare |
| Later features | Equations, contents, mail merge, passwords, `kata-mcp` |
| Parity 1 | Shapes, WordArt and pictures: fill, effects, order, groups, resizing, turning, cropping |
| Parity 2 | Text effects, lists, styles, AutoCorrect, hyphenation, page setup |
| Parity 3 | Drawing tables, table styles, AutoFit; equations |
| Parity 4 | Outline, citations, index, table of authorities, field codes, Quick Parts |
| Parity 5 | All of Track Changes, combine, thesaurus, protection, properties, versions, print preview |
| Parity 6 | Mail merge with rules, envelopes, labels; content controls |
| Parity 7 | Charts, SmartArt, embedded files, ink |
| Parity 8 | Read mode, split and several windows, read aloud, own ribbon and shortcuts |
| PDF import | Text, tables, lists, pictures, forms, links and passwords, as an editable document |
| Ribbon | All buttons of Word for what Kata can do, the full color picker, the fonts of the computer |
| Scripts and fonts | Shaping with ligatures and kerning, embedded fonts |
| Screen readers | The whole window for the screen readers of the three systems |
| Windows printing | All options of the Print page |
| Graphics card | Drawing with the card, as an option |
| Scaling | As the system says, or as set in the options |
| The rest of Word | What was there only in part: SmartArt, all charts but maps, signatures, e-mail merge, Excel sheets, vertical pages, themes, icons, effects |
| Old and foreign files | `.doc` with its formatting, PDF with its drawings |
| Long documents | Only the changed pages are made again, with tables and objects too |
| Own icons | All icons drawn for Kata |
| Packages | `.deb`, `.rpm`, `.msi`, `.zip` and `.tar.gz`, built and tried on GitHub for each tag |

The [comparison with Word](10-word-parity-check.md) counts 513 features of 529 as complete.

## Releases

0.1.1 was the first one, 0.1.2 is the newest. The steps for a release are in the [release checklist](../packaging/RELEASE-CHECKLIST.md).

## Open

In the order of what they would give to people:

1. **Files in the background**, so that the window does not wait while a long document is opened or saved.
2. **Other languages** for the interface.
3. **Signed programs** for Windows and macOS, a `.dmg`, Flatpak and AppImage.
4. **More tests**, see [06](06-testing-and-regression-strategy.md#not-there-yet).

## Not decided

These features of Word are missing, and it is open whether Kata should get them. Most need a service on
the internet or run foreign code:

- sharing, translation, Researcher, online pictures, online video, add-ins, dictation
- handwriting to equations, 3D models
- running and recording macros
- theme effects, blocking authors
