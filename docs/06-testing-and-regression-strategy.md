# 06. Testing

## Rules

1. Each new feature comes with tests: what it does, undo, and saving and opening the file.
2. Each fixed bug gets a test that failed before.
3. Tests lay out text with the built-in fonts only, so results do not depend on the computer.
4. Tests of the interface use the same `UiEvent`s as the window. They need no screen.
5. Tests never print, send mail or go online. The test that downloads a font only runs with
   `KATA_LIVE_FONT_TEST` set.

## Kinds of tests

There are about 580 tests.

| Kind | What it does | Where |
|---|---|---|
| Unit tests | One function or module | beside the code, `cargo test -p kata-model` and so on |
| Random edits | `proptest` makes random edits and checks the rules of a document, undo and redo after each | `kata-model/src/document.rs` |
| Layout | Places of lines, tables and pages; the quick layout has to equal the complete one | `kata-layout`, `phase4_*` |
| Pictures | Draws a page and compares it with `tests/golden_images` | `visual_golden` |
| Files | Saves, opens and compares; checks the parts and relations of the `.docx` package | `ooxml_interop`, `save_fidelity`, `object_persistence` |
| PDF | Reads PDF files and those that Kata made | `pdf_import*`, `io_pdf_and_converters` |
| Interface | Clicks, types and looks at the result | most files of the test harness |
| Harmful files | Bombs, broken and extreme input | `ooxml_interop`, `phase6_corpus_fuzz_and_perf` |
| Speed | Limits for the layout after a key press | `visual_golden` |

### Where the tests are

The tests that need several crates are in `crates/kata-test-harness/tests`:

| Area | Files |
|---|---|
| Ribbon, commands, dialogs | `ribbon_buttons`, `word_commands`, `word_parity`, `word_ui_interactive`, `dialogs`, `insert_dialogs`, `popup_scrolling`, `colors` |
| Files and printing | `file_page`, `file_screen`, `print_page`, `protection`, `save_fidelity`, `ooxml_interop` |
| Text and review | `scripts`, `asian_text`, `vertical_pages`, `long_documents`, `copy_paste`, `paragraphs_everywhere`, `references`, `tracking`, `outline`, `undo_everything`, `mailings`, `content_controls` |
| Tables and objects | `tables`, `picture_editing`, `shape_editing`, `object_transform`, `object_persistence`, `charts`, `smart_art`, `ink`, `equations`, `embedded` (also signatures) |
| Views and windows | `views`, `windows`, `ui_e2e_and_recovery`, `screen_readers`, `graphics_card`, `scaling` |
| PDF and other formats | `pdf_import`, `pdf_import_forms`, `pdf_import_drawings`, `old_word_files`, `io_pdf_and_converters` |
| Numbered cases of the first phases | `phase4_*`, `phase5_*`, `phase6_*`, see [07](07-deep-test-cases-catalog.md) |

Helpers are in `crates/kata-test-harness/src/lib.rs`: `DocBuilder` makes documents, `TestApp` types and
clicks, `assert_ooxml_roundtrip` saves and opens, `assert_golden_png` compares pictures.

The files in `tests/corpus` were made for the tests. Never add documents of real people or companies.

## Rules of a valid document

`Document::check_invariants()` checks these. Kata calls it after opening a file and after recovery,
`kata-mcp` after each edit, and the tests with `assert_invariants()`.

| # | Rule |
|---|---|
| `INV-01` | Every paragraph, table and object that is referred to exists, and none is left over |
| `INV-02` | Each has exactly one place in the document |
| `INV-03` | Runs have valid contents |
| `INV-04` | The selection is between two characters as people see them |
| `INV-05` | There are no empty text runs, and equal neighbours are joined |
| `INV-06` | Styles are not based on each other in a circle |
| `INV-07` | Merged cells fit the grid of the table |
| `INV-10` | Bookmarks, comments and links have a valid start and end |
| `INV-12` | Each section and each cell has at least one block |
| `INV-18` | Every picture that is used is there |

Tests check these as well:

| # | Rule |
|---|---|
| `INV-08` | Undo brings back exactly what was before |
| `INV-09` | Redo brings back exactly what was after |
| `INV-13` | Layout ends within its number of steps |
| `INV-14` | The quick layout after an edit equals a complete one |
| `INV-15` | A click on a letter puts the cursor there |

`INV-11`, `INV-16` and `INV-17` (tracked changes, place of the cursor, pages of a PDF) have no check
under these numbers.

## Running the checks

```bash
cargo xtask ci                              # everything, as on GitHub
cargo test -p kata-test-harness --test tables   # one file
cargo xtask bless-goldens                   # accept a new look of the pictures
KATA_DUMP_UI_SCREENSHOTS=/tmp/kata cargo test   # some tests then also save pictures there
```

`cargo xtask ci` runs four steps: the allowed dependencies between crates, `cargo fmt --check`,
`cargo clippy` with warnings as errors, and all tests. It reports all tests that fail, not only the
first.

If a picture differs, `target/test-diffs` has the expected one, the new one and the difference. Look at
them before accepting a new picture.

## On GitHub

- **`ci.yml`** runs `cargo xtask ci` on Linux, Windows and macOS for each push to `main` and each pull
  request.
- **`release.yml`** starts with a tag `v…`. It runs the checks, builds the packages, installs each
  Linux package and the Windows installer and starts the program, and publishes the release only if
  everything worked. Started by hand, it does the same without publishing.

Both use the Rust version named in `RUSTUP_TOOLCHAIN` in these files, so that new rules in a new Rust do
not stop a build. Raise it on purpose, in both files, and fix what the new version reports.

## Not there yet

Snapshots of layouts, fuzzing with `cargo-fuzz`, benchmarks, measuring memory, a collection of real Word
files, and checking licenses and known security problems of libraries with `cargo deny` on GitHub (the
rules are in `deny.toml`).
