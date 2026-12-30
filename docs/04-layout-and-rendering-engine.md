# 04. Layout and drawing

`kata-layout` turns a document into pages. Its result, the `LayoutSnapshot`, has the place of every
line, table and object, and a list of drawing commands for each page. The window, the PDF and the
printer (which gets the PDF) all use these pages, so lines and pages break at the same places.

```mermaid
flowchart LR
    Doc["Document"] --> Para["Paragraphs into lines"]
    Para --> Pages["Lines, tables and objects onto pages"]
    Pages --> Snap["LayoutSnapshot: pages with drawing commands"]
    Snap --> Screen["kata-render: pixels for the window and pictures"]
    Snap --> Pdf["kata-io: PDF"] --> Print["Printer"]
```

## Fonts

There are two ways to get fonts:

- **For the window and `kata convert`**: the built-in Liberation fonts, fonts that Kata downloaded, and
  all fonts installed on the computer, also those that Office or macOS bring along.
- **For tests, `kata export`, `validate` and `inspect-layout`**: only the built-in fonts, so that the
  result is the same everywhere. `KATA_FONT_DIR` names another folder for downloaded fonts.

If a font is missing, one with letters of the same width takes its place where possible, so that lines
stay the same:

| Font in the document | Stand-in |
|---|---|
| Times New Roman | Liberation Serif |
| Arial | Liberation Sans |
| Courier New | Liberation Mono |
| Calibri | Carlito, if installed or downloaded |
| Cambria | Caladea, if installed or downloaded |

Fonts that are embedded in a Word file are used for that document if the computer does not have them.
Often such a font holds only the letters that the document needs; other letters come from another font.

If a font lacks a character, another font with it is used for that character, first one made for its
script. If none has it, the window downloads a Noto font for the script in the background and lays out
the document again.

## From a paragraph to lines

1. The format of each run is put together (see [03](03-document-model-and-ooxml.md#styles)). Fields get
   their results, lists their numbers, and tracked changes are shown or hidden.
2. Each character gets its glyph and width. Where letters depend on each other, `shaping.rs` has whole
   pieces of text shaped by HarfRust with the rules in the font: joined Arabic letters, Devanagari,
   Thai and other scripts, accents, and the ligatures, kerning and number forms that are switched on
   for the text. Letters that became one shape stay together in a line.
3. Lines are broken as Word does it: as much as fits, at the places that Unicode allows (UAX #14),
   and between the words of Thai, Lao, Khmer and Burmese, which have no spaces.
   Spaces at the end hang over the margin. If hyphenation is on, words are divided with patterns: the
   English ones are built in, others come from the dictionaries of the computer.
4. Tabs, alignment, line spacing and objects that the text flows around are taken into account.
5. Right-to-left parts are put in the order for reading (UAX #9), with their brackets mirrored.

**What is missing:** numbers of lists, watermarks, the texts in charts and SmartArt, and the menus are
not shaped. A double click in Thai text selects more than one word.

## From lines to pages

- Sections with their own paper, margins, columns, headers and footers. A tall header pushes the text
  down. Columns of a continuous section are balanced.
- Between two paragraphs is the larger of the space after the first and before the second.
- Single lines at the start or end of a page are avoided, and "keep with next", "keep lines together"
  and "page break before" are followed.
- Footnotes stand on the page of their mark and go on to the next page if they are too long.
- **Tables**: widths fixed, from the contents or from the window; merged and nested cells; rows that
  split across pages or not; header rows that repeat. Where two borders meet, the stronger style wins,
  then the wider and then the darker one.
- **Floating objects** are placed relative to the page, margin, column or paragraph. Text goes around
  them as a rectangle, or stops above and below; they can be behind or in front of the text. "Tight"
  uses the rectangle too.

**It always ends.** On an empty page at least one line, row or object is placed, even if it is too big.
And the steps are counted: after 64 for each block (10,000 at least) layout stops with an error instead
of hanging.

## Only what changed

- The lines of each paragraph are kept and used again until its text, format or width changes.
- Each page remembers where it starts. After an edit, the pages before it are used again, and pages are
  made anew from two pages before the edit on.
- With tables, objects, headers, notes or columns in the document all pages are put together again; the
  lines of unchanged paragraphs are still reused.

The tests compare the result of this with a complete layout: they have to be equal.

## Drawing

The commands of a page (`DrawCommand`) fill rectangles and paths, draw lines, glyphs, pictures and soft
shadows, turn what follows, and limit drawing to a part of the page.

- **Window and pictures** (`kata-render`): `canvas.rs` turns the commands into shapes for one of two
  ways to draw, sharp at each zoom. Only visible pages are drawn. `softbuffer` brings the pixels to
  the window.
  - The **processor** with `vello_cpu`. This is the default, and pictures and tests always use it.
  - The **graphics card** with `vello` and `wgpu`, if it is switched on under Options > Display. The
    card gets ready in the background. The finished picture comes back from the card, so that Kata can
    change between the two at any time. The processor takes over if there is no card, if it fails, and
    for single pictures that are too much for it, such as very many full pages at once.
- **PDF** (`kata-io/src/pdf.rs`): `krilla` writes text as text with the used parts of the fonts, links,
  and an outline from the headings.

