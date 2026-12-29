# Kata Preparation Documentation Index

This directory contains the complete pre-implementation blueprint for **Kata**—an open-source Microsoft Word equivalent written entirely in Rust.

## How to Review

Each document covers one pillar of the system. Review them in order (or jump to the areas you care most about), note any changes you want, and once approved we will begin **Phase 0** (repository scaffolding, CI pipeline, bundled deterministic test fonts, and the test harness).

| # | Document | Purpose | Key Decisions to Review |
|---|----------|---------|-------------------------|
| 01 | [01-vision-and-prd.md](01-vision-and-prd.md) | Vision, Word feature parity matrix, and measurable performance targets | Scope priorities, NFR latency/memory budgets, MVP vs. v1.0 parity |
| 02 | [02-system-architecture.md](02-system-architecture.md) | Multi-crate Cargo workspace, layering, concurrency, crash recovery | Crate boundaries, dependency stack (`winit`/`wgpu`/`vello`/`parley`), WAL recovery |
| 03 | [03-document-model-and-ooxml.md](03-document-model-and-ooxml.md) | Canonical DOM, integer twips/EMUs, style cascade, lossless `.docx` round-trip | Piece-table + arena tree model, Word XOR toggle properties, OOXML passthrough store |
| 04 | [04-layout-and-rendering-engine.md](04-layout-and-rendering-engine.md) | Shaping, BiDi, line breaking, pagination, incremental relayout, GPU rendering | Pagination loop guards, footnote splitting, incremental checkpointing, PDF/screen parity |
| 05 | [05-ui-ux-specification.md](05-ui-ux-specification.md) | Custom Rust Ribbon UI, canvas editing interactions, shortcuts, accessibility | Word-familiar Ribbon layout, caret/selection rules, AccessKit & IME support |
| 06 | [06-testing-and-regression-strategy.md](06-testing-and-regression-strategy.md) | 8-layer automated regression safety net & CI quality gates | Deterministic fonts, property invariants, visual golden diffs, fuzzing, perf gates |
| 07 | [07-deep-test-cases-catalog.md](07-deep-test-cases-catalog.md) | Concrete, traceable test cases (`TC-*`) across every subsystem and edge case | Edge-case coverage for pagination, OOXML, tables, BiDi, undo/redo, crash recovery |
| 08 | [08-implementation-roadmap.md](08-implementation-roadmap.md) | Phased delivery plan (Phase 0–6) with Definition of Done per phase | Milestone ordering, test-harness-first approach, gating criteria |
| 09 | [09-open-source-and-contributing.md](09-open-source-and-contributing.md) | Licensing, safety rules, coding standards, RFC & contribution workflow | MIT/Apache-2.0, `#![forbid(unsafe_code)]` policy, `cargo-deny` & `clippy` gates |
| 10 | [10-word-parity-check.md](10-word-parity-check.md) | Every Word feature: present, partly or missing | What to build next |

## Locked-In Architectural Choices

The following foundational decisions are already reflected across all documents:

- **UI & Rendering Stack**: 100% Pure Rust GPU engine (`winit` + `wgpu` + `vello` with automatic `vello_cpu` fallback + `parley`/HarfBuzz + `taffy` + `accesskit`)
- **Workspace Automation**: `cargo xtask` (`cargo xtask ci`, `cargo xtask layers` dependency boundary enforcement)
- **AI & Automation (Phase 6)**: Optional `kata-mcp` Model Context Protocol server built on the headless core engine
- **Target Platforms**: Cross-platform Desktop (**Linux**, **Windows**, **macOS**)
- **Open-Source License**: Dual **MIT / Apache-2.0**
- **Primary File Format**: Native **`.docx` (ECMA-376 OOXML)** with lossless round-trip preservation

## Pre-Implementation Approval Checklist

Before implementation starts, please verify you are happy with:

- [ ] Feature prioritization across Phases 0–6 in [08-implementation-roadmap.md](08-implementation-roadmap.md)
- [ ] Crate layout and core library selections in [02-system-architecture.md](02-system-architecture.md)
- [ ] Integer Twip/EMU geometry and lossless OOXML passthrough strategy in [03-document-model-and-ooxml.md](03-document-model-and-ooxml.md)
- [ ] Ribbon UI scope and Word keyboard shortcut parity in [05-ui-ux-specification.md](05-ui-ux-specification.md)
- [ ] 8-layer regression testing architecture and `TC-*` catalog in [06-testing-and-regression-strategy.md](06-testing-and-regression-strategy.md) and [07-deep-test-cases-catalog.md](07-deep-test-cases-catalog.md)
- [ ] Coding standards (`forbid(unsafe_code)` in core crates, strict clippy, MSRV policy) in [09-open-source-and-contributing.md](09-open-source-and-contributing.md)
