# Documentation of Kata

These documents describe Kata as it is now. What is only planned is marked as such or listed in the
[roadmap](08-implementation-roadmap.md).

| # | Document | What it tells |
|---|---|---|
| 01 | [Vision and scope](01-vision-and-prd.md) | What Kata is for, what it has, its goals for speed, what it will not do |
| 02 | [Architecture](02-system-architecture.md) | The crates, how data flows, threads, crash recovery, command line |
| 03 | [Document model and .docx](03-document-model-and-ooxml.md) | Units, the document tree, styles, edits and undo, reading and saving Word files |
| 04 | [Layout and drawing](04-layout-and-rendering-engine.md) | Fonts, lines, pages, tables, how pages get on the screen and into a PDF |
| 05 | [User interface](05-ui-ux-specification.md) | The window, the ribbon tabs, mouse and keyboard, settings |
| 06 | [Testing](06-testing-and-regression-strategy.md) | The kinds of tests, the rules of a valid document, the checks on GitHub |
| 07 | [Test cases](07-deep-test-cases-catalog.md) | The numbered test cases (`TC-…`) and where each one is tested |
| 08 | [Roadmap](08-implementation-roadmap.md) | What is finished and what is open |
| 09 | [Contributing](09-open-source-and-contributing.md) | Licenses, rules for code, pull requests |
| 10 | [Comparison with Word](10-word-parity-check.md) | All 529 features of Word: yes, partly or no |

Also: the [release checklist](../packaging/RELEASE-CHECKLIST.md) and the
[note on the icons](../crates/kata-ui/assets/icons/README.md).

A change to Kata changes these documents too. The test `word_parity` checks document 10 against the
program; the others are checked by people.
