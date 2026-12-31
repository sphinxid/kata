# 02. Architecture

## Principles

1. **The core knows nothing of windows.** The document, layout, files, review and PDF work without a
   screen. The command line, the tests and `kata-mcp` use the same code as the window.
2. **One way for changes.** A command makes a `Transaction` of `DocOp`s, the document applies it, the
   layout is made again, the window is drawn from the layout.
3. **Whole numbers in the core.** Sizes and places are twips (1/20 point) or EMU. Fractions only
   appear when pixels are drawn.
4. **No `unsafe` code.** The compiler rejects it in the whole workspace.

## The crates

```mermaid
graph BT
    primitives["kata-primitives"]
    model["kata-model"] --> primitives
    ooxml["kata-ooxml"] --> model
    layout["kata-layout"] --> model
    review["kata-review"] --> model
    io["kata-io"] --> layout
    io --> ooxml
    render["kata-render"] --> layout
    ui["kata-ui"] --> io
    ui --> review
    ui --> render
    mcp["kata-mcp"] --> io
    mcp --> review
    app["kata-app"] --> ui
```

| Crate | What is in it | Main libraries |
|---|---|---|
| `kata-primitives` | Units, colors, rectangles, node numbers | |
| `kata-model` | The document, styles, numbering, tables, fields, equations, workbooks and their formulas, tracked changes, edits, undo, the check of the rules of a valid document | `unicode-segmentation` |
| `kata-ooxml` | Reading and saving `.docx` and `.dotx`, passwords, signatures, charts, SmartArt, ink, embedded files | `zip`, `quick-xml`, `aes`, `sha2`, `ring` |
| `kata-layout` | Fonts, lines, pages, tables, equations, shapes, hyphenation; the drawing commands of a page | `skrifa`, `harfrust`, `icu_segmenter`, `unicode-bidi`, `unicode-linebreak` |
| `kata-review` | Spelling, grammar, thesaurus, search, compare and combine, fields, formulas, citations, mail merge | `regex` |
| `kata-io` | PDF export and import, `.doc`, `.odt`, `.rtf`, `.html`, `.md`, `.txt`, `.tex`, clipboard, printing, lists of recipients, e-mail | `krilla`, `lopdf`, `pulldown-cmark`, `arboard`, `image` |
| `kata-render` | Turns the drawing commands into pixels; picture effects | `vello_cpu`, `vello`, `wgpu`, `image` |
| `kata-ui` | The window: ribbon, dialogs, panes, mouse, keyboard, settings | `winit`, `softbuffer`, `taffy`, `accesskit`, `accesskit_winit` |
| `kata-app` | The program `kata`: command line and crash recovery | `clap` |
| `kata-mcp` | The program `kata-mcp`: a server without a window | `serde_json` |
| `kata-test-harness` | Tests that need several crates, and helpers for them | `proptest`, `lopdf` |
| `xtask` | `cargo xtask ci`, `layers`, `bless-goldens` | `cargo_metadata` |

`cargo xtask layers` holds the list of allowed dependencies between the crates (`xtask/src/main.rs`)
and fails if a crate uses another one, or if a core crate uses a library for windows or graphics.

## Folders

```text
assets/fonts/        the Liberation fonts, built into the program, with their license
crates/              the crates above
docs/                these documents
packaging/linux/     .deb and .rpm, desktop entry, icon, AppStream data
packaging/windows/   the .msi installer
tests/corpus/        small .docx, .doc and .pdf files and certificates made for the tests
tests/golden_images/ the picture that the drawing of a page is compared with
xtask/               checks and tasks
.github/workflows/   ci.yml (checks), release.yml (packages)
```

Icons, equation symbols and similar data are in the crates that use them.

## Threads

Editing, layout, spelling and drawing run one after the other on the main thread. That is fast enough
because only the changed part of a document is laid out again (see
[04](04-layout-and-rendering-engine.md#only-what-changed)). `vello_cpu` uses several threads to draw.

Other threads are used for what can take long outside of Kata: downloading a font, asking for the
printers, printing, sending e-mail, and waiting for programs that Kata starts.

Opening and saving run on the main thread. Reading and saving a file of 400 pages takes about half a
second, and laying it out for the first time about a second. Doing this in the background is planned.

## Keeping work safe

- **Crash recovery** (`kata-app/src/recovery.rs`, `wal.rs`). Each running Kata has a folder below
  `recovery/`. It gets a copy of the document at the first unsaved edit, and a journal of all edits
  after that. Each entry has a checksum; a damaged end is left out. The journal reaches the disk within
  a second, so a power failure costs about that much, and a crash of Kata alone nothing. At the next
  start Kata offers the lost work.
- **Saving** writes a new file beside the old one, waits until it is on the disk, and then puts it in
  place of the old one. If something fails, the old file is untouched.
- **AutoSave** can be switched on. It saves a few seconds after the last change.
- **Version history** keeps a copy at each save, at most 50 and 200 MB.

These files, the settings (`settings.json`) and downloaded fonts are in one folder:

| System | Folder |
|---|---|
| Linux | `~/.local/share/kata`, or `$XDG_DATA_HOME/kata` |
| Windows | `%LOCALAPPDATA%\kata` |
| macOS | `~/Library/Application Support/kata` |

## The systems

| | Linux | Windows | macOS |
|---|---|---|---|
| Window | Wayland or X11 | Win32 | AppKit |
| Drawing | `vello_cpu`, or `vello` on the graphics card; shown with `softbuffer` | same | same |
| Scaling, such as 125 % | from Wayland, or `Xft.dpi` on X11 | for each screen | for each screen |
| Printing | CUPS (`lp`, `lpstat`) gets a PDF | PowerShell with .NET gets pictures of the pages | CUPS |
| Screen readers | AT-SPI | UI Automation | the accessibility of AppKit |
| Files | the dialog of Kata | same | same |
| Packages | `.deb`, `.rpm`, `.tar.gz` | `.msi`, `.zip` | `.tar.gz` |

Kata counts in units of 1/96 inch. `screen.rs` turns them into the pixels of the screen, and the places
of mouse, pen and touch back into units; the drawing itself is made larger in `canvas.rs`. The user can
choose another scaling than that of the system in the options.

The processor draws the window unless **Use the graphics card** is on in the options, see
[04](04-layout-and-rendering-engine.md#drawing). `KATA_RENDERER=cpu` never uses the card, and
`KATA_RENDERER=gpu` always does, on Linux and macOS even through a driver that works without a card. The
one of Windows crashes, so there the tests do not try the drawing with a card.

## Command line and server

The [README](../README.md#command-line) shows the commands of `kata`. `export`, `validate` and
`inspect-layout` use only the built-in fonts, so that the result is the same on every computer;
`convert` uses the fonts that are installed.

`kata-mcp` speaks JSON-RPC 2.0 on standard input and output (Model Context Protocol, version
2024-11-05). Its tools: `create_document`, `open_document`, `save_document`, `export_pdf`,
`inspect_outline`, `inspect_tree`, `inspect_layout`, `word_count`, `apply_edits`, `undo`, `redo`,
`compare_documents`. Edits of one call are applied together or not at all.
