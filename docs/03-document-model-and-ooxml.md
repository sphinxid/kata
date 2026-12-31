# 03. Document model and .docx files

## Units

| Type | One is | Used for |
|---|---|---|
| `Twip` | 1/20 point, 1/1440 inch | Pages, margins, indents, spacing, tables, layout |
| `Emu` | 1/914,400 inch (635 make a twip) | Pictures and shapes |
| `HalfPt` | 1/2 point | Font sizes |
| `EighthPt` | 1/8 point | Width of borders |
| `Line240` | 1/240 of a line | Line spacing |
| `Pct50` | 1/50 percent | Widths in percent |

The model has no fractional places, so results do not differ between computers. Calculations stop at
the largest value instead of overflowing, because files can contain anything.

## The document

```mermaid
flowchart TD
    Doc["Document"] --> Sections["Sections: page size, margins, columns, headers"]
    Doc --> Stores["By number: paragraphs, tables, floating objects, headers, footers, notes, comments"]
    Doc --> Shared["Styles, numbering, theme, settings, bookmarks, pictures"]
    Doc --> Kept["Parts of the file that Kata does not know"]
    Sections -- "list of blocks" --> Stores
    Stores --> Para["Paragraph: properties and runs"]
    Stores --> Table["Table: rows, cells, blocks in each cell"]
    Para --> Run["Run: format and text, break, tab, picture, field, equation, ..."]
```

- Each paragraph and table has a `NodeId`. Sections and cells list their blocks by these numbers.
- A `Paragraph` holds its text in `Run`s: stretches with one format. Neighbours with the same format
  are joined.
- A place (`DocPos`) is the part of the document it is in (body, header, note, ...), the paragraph and
  the byte in its text. It is always between two characters as people see them, never inside an emoji.
- The collections are sorted, so that the same document always gives the same file and layout.

`Document::check_invariants()` checks the rules of a valid document. They are listed in
[06](06-testing-and-regression-strategy.md#rules-of-a-valid-document).

## Styles

The format of text is put together from these layers; a later one wins:

1. the defaults of the document
2. the table style with its parts (header row, bands, first column, ...)
3. the paragraph style and those it is based on
4. the character style and those it is based on
5. the format given to the text itself

Paragraphs have the same layers without the fourth; the indents of a list level come in as Word does it.

**Switches.** Bold, italic, caps, small caps, strikethrough and similar properties are switches in
styles: a bold character style on top of a bold paragraph style gives text that is not bold. The format
of the text itself simply sets the value.

**Themes.** Colors and fonts can refer to the theme. The reference is kept beside the value, so another
theme changes all of them, and saving keeps the reference.

## Edits and undo

All edits go through `Document::apply(Transaction)`. A transaction is a list of `DocOp`s and is applied
as a whole; if one of them fails, the document is as before. The kinds of `DocOp` are in
`kata-model/src/ops.rs`: text, runs, paragraphs, sections, styles, tables, objects, headers, notes,
comments, bookmarks, links, settings.

- Each `DocOp` gives its opposite. Undo applies these, redo the original ones; the selection comes back
  too.
- Letters typed within half a second of each other are one step of undo. "Replace All" or a paste is
  one step. After an automatic correction the first undo takes back the correction, the second the
  letter.
- With Track Changes on, the edits are turned into tracked ones here, so every command is tracked.
- Protection of the document and of content controls is checked here too.
- The same operations are written to the journal for crash recovery.

## .docx files

### What is read and saved

The body, styles, numbering, theme, settings, headers, footers, footnotes, endnotes, comments with
replies, building blocks (glossary), document properties, pictures, shapes, charts, SmartArt, ink,
equations, content controls and embedded files. Both kinds of the format, Transitional and Strict, are
read; files are saved as Transitional. `.dotx` templates open as a new document.

### What Kata does not know

- **Whole parts of the file**, such as `vbaProject.bin` or custom XML, are kept byte for byte, with
  their relations and content types.
- **Elements and attributes** inside paragraphs, runs, tables, sections and settings are kept as text
  and written back in their place.

So a file can be opened, changed and saved without losing them. They are not shown.

### Passwords

Kata opens files that are encrypted by Word 2007 and later and saves them with the newer method (agile
encryption, AES). The password for editing restrictions is stored as Word does it.

### Signatures

Kata signs a document as Word does (XML signatures in `_xmlsignatures`), with a certificate from a
`.pfx`, `.p12` or `.pem` file or one it makes itself, and checks the signatures of a file it opens. A
signed document cannot be edited until its signatures are removed. Kata checks that nothing was changed
since; it does not check who issued the certificate.

### Limits for harmful files

| Limit | Value |
|---|---|
| Parts in a file | 4,096 |
| Size of a part, unpacked | 32 MB |
| Size of all parts, unpacked | 128 MB |
| Compression | 200 : 1 |
| Nested XML elements | 256 |

XML entities are not expanded. The other formats have limits of their own.

### Known differences from Word

- Saving compresses the package anew, so the file is not the same byte for byte, even without changes.
- Maps in charts are kept but not drawn. SmartArt with a layout that Kata does not know is shown as it
  was saved.
