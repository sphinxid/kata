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
| Packages | `.deb`, `.rpm`, `.msi`, `.zip` and `.tar.gz`, built and tried on GitHub for each tag |

The [comparison with Word](10-word-parity-check.md) counts 497 features of 529 as complete.

## Next: release 0.1.0

The steps are in the [release checklist](../packaging/RELEASE-CHECKLIST.md).

## Open

In the order of what they would give to people:

1. **Printing from Windows.**
2. **Screen readers**: pass the description of the window to the system, and describe all controls.
3. **Shaping of text** for Devanagari, Thai and other scripts, with ligatures and kerning.
4. **Use fonts that are embedded** in a Word file.
5. **Layout and files in the background**, so that the window never waits for a long document.
6. **Quick layout for documents with tables, objects and headers**, which now put all pages together
   again after each edit.
7. **Drawing with the graphics card.**
8. **Other languages** for the interface.
9. **Signed programs** for Windows and macOS, a `.dmg`, Flatpak and AppImage.
10. **More tests**, see [06](06-testing-and-regression-strategy.md#not-there-yet).
11. The 17 features that are there in part.

## Not decided

These features of Word are missing, and it is open whether Kata should get them. Most need a service on
the internet or run foreign code:

- sharing, translation, Researcher, online pictures, online video, add-ins, dictation
- handwriting to equations, 3D models
- running and recording macros
- theme effects, blocking authors
