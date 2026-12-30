# Kata

**Kata** is an open-source, cross-platform Microsoft Word–compatible word processor written entirely in **Rust**.

> **Project Status: Phases 0–6 Implemented & Passing `cargo xtask ci` (v1.0 Feature-Complete Workspace)**
> The 12-crate pure-Rust workspace implements all 6 roadmap phases end-to-end—covering Core DOM, Style XOR Cascade, Multi-Page WYSIWYG Pagination & Incremental Checkpointing, Lossless `.docx`/`.dotx` OOXML Codec + Passthrough & Password-Encrypted Packages, Tables (Merges, Nested Tables, AutoFit, Repeating Headers, OOXML Border Conflict Resolution & Table Styles), Multi-Level Outline Lists, Inline/Floating Images & Cropping, Text Wrapping & Rich Text Boxes, Dynamic Headers/Footers, Footnotes/Endnotes, OMML Math Equations (`<m:oMath>` + LaTeX linear input), Auto-TOC / `REF` / `SEQ` / `STYLEREF` & Table Formulas, Document Compare & Mail Merge (CSV/JSON), Track Changes (4 Markup Modes + Accept/Reject), Threaded Comments, Multilingual Spellcheck, Word-Wildcard Find & Replace, Multi-Column Continuous Section Balancing, Watermarks & Page Borders, Full 8+4 Contextual Ribbon State, Localized `accesskit` Screen-Reader Tree (`en-US`, `id-ID`, `fr-FR`, `ja-JP`), AutoCorrect 2-Step Undo, Vector PDF Export, `.rtf`/`.odt`/Markdown/HTML/Clipboard converters, `vello_cpu` Fallback Renderer, Native Desktop UI, WAL Crash Recovery, Headless CLI, Headless MCP Server (`kata-mcp` over stdio JSON-RPC 2.0), Linux Desktop/AppStream packaging manifests, and a deep 8-layer regression test suite. Architecture and roadmap specifications live under [`docs/`](docs/README.md).

## Core Design Goals

- **100% Pure Rust**: Built from the ground up with `winit`, `wgpu`, `vello` (with automatic `vello_cpu` software fallback), and `parley` (HarfBuzz-grade text shaping)—zero Electron, zero WebView, zero C++ office suite legacy.
- **True WYSIWYG Pagination**: Deterministic, integer-twip layout engine where screen display, print output, and PDF export share the exact same layout geometry.
- **Lossless `.docx` (OOXML) Fidelity**: Native ECMA-376 `.docx` reader and writer that preserves unknown/advanced Word XML parts untouched on round-trip.
- **Cross-Platform Desktop**: First-class support for Linux, Windows, and macOS with native accessibility (`accesskit`), IME, printing, and OS conventions.
- **Regression-Proof Engineering**: An 8-layer automated testing strategy (unit, property-based invariants, deterministic headless layout snapshots, visual golden image diffs, OOXML round-trip corpus, E2E UI simulation, fuzzing, and performance benchmarks) built *before* feature code.
- **Open-Source**: Dual-licensed under **MIT** and **Apache-2.0**.

## Installing

Each release on GitHub has these files:

| System | File |
| --- | --- |
| Ubuntu 26.04, 24.04 and 22.04 | `.deb` for that version: `sudo apt install ./kata-….deb` |
| Fedora, Red Hat, AlmaLinux and Rocky Linux from 8 on | `.rpm`: `sudo dnf install ./kata-….rpm` |
| Other Linux systems | `.tar.gz`; the one of `ubuntu22` also runs on older systems |
| Windows | `.msi` installer, or `.zip` to run without installing |
| macOS | `universal.tar.gz`, for Apple silicon and Intel |

A tag such as `v0.1.0` starts the release: `.github/workflows/release.yml` builds, tries and publishes the files.

## Documentation Index

Start with the [Documentation Index & Review Checklist](docs/README.md), or jump directly to any specification:

1. [Product Vision, Requirements & Word Parity Matrix](docs/01-vision-and-prd.md)
2. [System Architecture & Cargo Workspace Design](docs/02-system-architecture.md)
3. [Document Model, Style Cascade & OOXML Fidelity Spec](docs/03-document-model-and-ooxml.md)
4. [Typography, Pagination & GPU Rendering Engine Design](docs/04-layout-and-rendering-engine.md)
5. [UI/UX & Ribbon Architecture Specification](docs/05-ui-ux-specification.md)
6. [Deep Testing Strategy & Regression Safety Net](docs/06-testing-and-regression-strategy.md)
7. [Comprehensive Deep Test Case Catalog](docs/07-deep-test-cases-catalog.md)
8. [Phased Implementation Roadmap & Definition of Done](docs/08-implementation-roadmap.md)
9. [Open-Source Governance, Licensing & Contributor Standards](docs/09-open-source-and-contributing.md)
10. [Comparison with Microsoft Word, feature by feature](docs/10-word-parity-check.md)

## License

Kata will be dual-licensed under either of:

- Apache License, Version 2.0 (`LICENSE-APACHE`)
- MIT License (`LICENSE-MIT`)

at your option.
