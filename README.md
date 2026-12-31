# Kata

**Kata** is an open-source word processor for Linux, Windows and macOS, written in **Rust**. It opens,
edits and saves Microsoft Word `.docx` files and looks and works much like Word: the same ribbon, the
same shortcuts, real pages.

> **Status: early releases (0.1).** Of 529 features of Word, Kata has 513 fully and one in
> part; 15 are missing. The [comparison with Word](docs/10-word-parity-check.md) lists every one.

## What it can do

- **Write and format**: fonts, styles, themes, lists, tabs, columns, sections, headers and footers,
  footnotes and endnotes, page borders, watermarks, line numbers, hyphenation.
- **Tables**: merged and nested cells, table styles, header rows that repeat, formulas, drawing by hand.
- **Pictures and drawings**: resize, rotate, flip, crop, effects, removing the background and text
  wrapping; shapes, icons, text boxes, WordArt, ink, charts, SmartArt, Excel sheets and equations.
- **Long documents**: table of contents, captions, cross-references, index, citations, outline view.
- **Review**: tracked changes, comments with replies, compare and combine, spelling and simple grammar
  checks, thesaurus, document protection, passwords and signatures with a certificate.
- **Mail merge**: letters, e-mail, envelopes, labels and directories from Excel, CSV, Word or web page
  lists and exported Outlook contacts.
- **Languages**: right-to-left text and scripts whose letters join or change shape, such as Arabic,
  Devanagari and Thai; vertical pages and the line rules for Chinese, Japanese and Korean; ligatures
  and kerning; fonts that are embedded in a Word file.
- **Screen readers** get every button, dialog and menu and the text with the cursor.
- **Any screen**: follows the scaling of the system, such as 125 %, or the one set under
  File > Options > Scaling.
- **Safe work**: unsaved work comes back after a crash, AutoSave, copies of earlier versions.

### Files

| | Open | Save or export |
| --- | --- | --- |
| Word | `.docx`, `.dotx`, `.doc` | `.docx`, `.dotx` |
| PDF | `.pdf`, as an editable document | `.pdf` |
| Others | `.odt`, `.rtf`, `.txt`, `.html`, `.md` | `.odt`, `.rtf`, `.txt`, `.html`, `.md`, `.tex` |
| Pictures of the pages | | `.png`, `.jpg` |

Parts of a Word file that Kata does not know, such as macros, are kept and saved again unchanged.

### Not there yet

- Other languages for the menus; they are in English.
- Printing on Windows, the use with screen readers and the option to draw with the graphics card are
  new and have not been tried with many printers, screen readers and cards yet.
- The features marked "no" in the [comparison](docs/10-word-parity-check.md), such as sharing online,
  translation, macros and 3D models.

## Installing

The [releases](https://github.com/sphinxid/kata/releases) have these files:

| System | File |
| --- | --- |
| Ubuntu 26.04, 24.04 and 22.04 | `.deb` for that version: `sudo apt install ./kata-….deb` |
| Fedora, Red Hat, AlmaLinux and Rocky Linux from 8 on | `.rpm`: `sudo dnf install ./kata-….rpm` |
| Other Linux systems | `.tar.gz`; the one of `ubuntu22` also runs on older systems |
| Windows | `.msi` installer, or `.zip` to run without installing |
| macOS | `universal.tar.gz`, for Apple silicon and Intel |

The Windows and macOS files are not signed, so the system warns when they are started the first time.

### Fonts and the network

Kata uses the fonts installed on the computer. The Liberation fonts are built in and stand in for
Times New Roman, Arial and Courier New.

Kata has no accounts and sends no data about its use. It goes online for two things: if a text needs a
script that no installed font has, it downloads a free font (from `cdn.jsdelivr.net` or
`raw.githubusercontent.com`; `kata download-fonts` gets the usual ones in advance). And if you merge to
e-mail, it sends the messages through the mail server that you enter; this needs the program `curl`.

## Command line

`kata` without arguments opens the window. On Windows, use `kata-cli.exe` for these commands.

```bash
kata convert letter.docx -o letter.pdf              # make a PDF with the fonts of this computer
kata export letter.docx -o letter.pdf               # the same with the built-in fonts, equal everywhere
kata convert scan.pdf -o scan.docx                  # change the format; --password for a locked PDF
kata compare old.docx new.docx -o changes.docx      # differences as tracked changes
kata mail-merge letter.docx people.csv -o all.docx  # one letter for each row (CSV or JSON)
kata validate report.docx --roundtrip-check         # check a file, and that saving keeps it
kata inspect-layout report.docx                     # where everything is on the pages, as JSON
kata download-fonts                                 # free fonts for many scripts
```

`kata-mcp` is a second program without a window. Other programs can open, change and export documents
with it over the Model Context Protocol (JSON-RPC on standard input and output).

## Building

Kata needs a current stable Rust.

```bash
cargo run --release --bin kata   # build and start
cargo xtask ci                   # all checks: layers, format, lints, tests
```

GitHub runs the same checks on Linux, Windows and macOS. A tag such as `v0.1.0` starts
`.github/workflows/release.yml`, which builds, tries and publishes the files above.

## Documentation

[docs/README.md](docs/README.md) lists the documents: how Kata is built, how it is tested and what is
planned. Start with [02 Architecture](docs/02-system-architecture.md) to work on the code, and
[09 Contributing](docs/09-open-source-and-contributing.md) for the rules.

## License

Either of these, as you choose:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT License ([LICENSE-MIT](LICENSE-MIT))

The icons were drawn for Kata and are under the same licenses. The Liberation fonts are under the SIL Open Font
License. The words of the thesaurus are from WordNet 3.0 of Princeton University, under
[its own license](crates/kata-review/assets/LICENSE-WORDNET).
