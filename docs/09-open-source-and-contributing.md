# 09. Contributing

## Licenses

Kata is under the MIT license or the Apache License 2.0, as the user chooses. Contributions are under
both.

- **Libraries** need a license that fits. `deny.toml` has the list (MIT, Apache-2.0, BSD, ISC, Zlib,
  Unicode, MPL-2.0, CC0, BSL-1.0); GPL and AGPL are not allowed. `cargo deny check` compares it; it does
  not run on GitHub yet, so run it after adding a library.
- **Fonts** that are built in need the SIL Open Font License or Apache-2.0, with the text in
  `assets/fonts/LICENSES`.
- **Icons** are drawn for Kata. Do not copy them from other programs; how they are made is in
  [their note](../crates/kata-ui/assets/icons/README.md).

## Rules for code

- **No `unsafe`.** The workspace rejects it; the core crates forbid it for good.
- **No crash on bad input.** Files, the clipboard and the journal can contain anything. Return an error
  that says what is wrong.
- **The core stays without windows.** `cargo xtask layers` knows which crate may use which.
- **The same input gives the same output.** Do not let the order of a `HashMap` decide the order in a
  file or on a page; use `BTreeMap` or `IndexMap`.
- **Changes to a document** go through `Document::apply`, so that undo, tracking, protection and
  recovery work.
- `cargo fmt` and `cargo clippy` with all warnings as errors (`pedantic`, with exceptions in
  `Cargo.toml`).
- Rust edition 2024, at least Rust 1.88. GitHub uses the version named in the workflows.

## Rules for the interface

- Dialogs look and work as in Word, with clear labels.
- A button for each feature that can be used with the mouse, and a name in the search (`Alt+Q`).
- A new or changed feature also changes the [comparison with Word](10-word-parity-check.md); a test
  compares it with the program.

## Pull requests

1. One subject for each pull request, with the reason.
2. Tests as in [06](06-testing-and-regression-strategy.md#rules). For a changed golden picture, say why
   it looks different.
3. `cargo xtask ci` passes.
4. The documents say what is true after the change.
5. No personal or confidential documents, in tests or anywhere else. `.gitignore` leaves out all `.pdf`,
   `.doc`, `.docx` and `.xlsx` files outside of `tests/corpus`.

For a big change, such as a new format or another structure of the document, open an issue first and
describe what it is for and how it would work.

Report bugs and wishes at <https://github.com/sphinxid/kata/issues>. For a file that looks wrong, a small
example without private contents helps most.
