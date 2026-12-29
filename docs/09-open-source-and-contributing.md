# 09 — Open-Source Governance, Licensing & Contributor Standards

## 1. Licensing & Third-Party Dependency Policy

Kata is dual-licensed under the standard Rust ecosystem terms:
- **MIT License** (`LICENSE-MIT`)
- **Apache License, Version 2.0** (`LICENSE-APACHE`)

### Automated License & Security Enforcement (`cargo-deny`)
Every PR runs `cargo deny check` enforcing:
- **Allowed Dependency Licenses**: `MIT`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`, `Unicode-3.0`, `MPL-2.0` (only where dynamically/file-level compatible), `CC0-1.0`.
- **Disallowed Licenses**: No `GPL`/`AGPL` dependencies inside Kata crates (preserving clean MIT/Apache-2.0 licensing for all downstream users and embedders).
- **Security Advisories**: Fails CI on any known RustSec vulnerability or unmaintained critical crate.
- **Bundled Fonts**: Only OFL-1.1 / Apache-2.0 licensed fonts (`Carlito`, `Caladea`, `Liberation`, `Noto`) with complete license notices in `assets/fonts/LICENSES/`.

---

## 2. Rust Coding & Safety Standards

1. **Memory Safety (`unsafe` Policy)**:
   - `#![forbid(unsafe_code)]` is mandatory in:
     - `kata-primitives`
     - `kata-model`
     - `kata-ooxml`
     - `kata-layout`
     - `kata-review`
     - `kata-mcp` *(Phase 6)*
     - `xtask`
   - Any `unsafe` required for OS print/windowing FFI in `kata-io` or `kata-ui` must be isolated into tiny audited adapter modules with explicit `// SAFETY:` invariants and `#![deny(unsafe_code)]` elsewhere.
2. **Compiler & Lint Discipline**:
   - Workspace-wide `[workspace.lints.clippy]` enables `pedantic` warnings (with noisy stylistic lints selectively allowed) and CI runs `cargo clippy --workspace --all-targets -- -D warnings`.
   - Zero `.unwrap()` / `.expect()` on untrusted user data (`.docx` XML, clipboard HTML/RTF, font tables, WAL files). Fallible operations return typed `thiserror` errors.
   - Strict formatting via `rustfmt` (`cargo fmt --check`).
3. **MSRV (Minimum Supported Rust Version)**:
   - Pinned in `rust-toolchain.toml` (tracking recent stable Rust; bumped deliberately with changelog note).
4. **Determinism Rule**:
   - Core crates (`kata-model`, `kata-layout`, `kata-ooxml`) must **never** iterate over standard `HashMap`/`HashSet` in ways that affect output ordering (XML serialization, layout order, snapshot order). Use `BTreeMap` or `IndexMap` with deterministic hashers (`rustc-hash` / fixed seed) whenever iteration order is observable.

---

## 3. Pull Request & Regression Discipline

Every Pull Request must satisfy:
1. **Scoped & Atomic**: Focused on one feature, fix, or refactor; references an Issue or RFC.
2. **Test Coverage Attached**:
   - Bug fixes include a dedicated regression test reproducing the bug before the fix.
   - Features include unit + invariant (`INV-*`) + deterministic layout/OOXML/UI tests referencing `TC-*` IDs.
3. **Golden Image Reviews**: Any PR updating `tests/golden_images/` or `tests/snapshots/` must include a brief explanation of *why* the visual/layout change is intentional.
4. **Zero Regressions**: All PR CI gates via `cargo xtask ci` (layer boundaries, Linux/Windows/macOS tests, `vello_cpu` visual goldens, clippy, cargo-deny, `iai-callgrind` perf check) must pass green before merge.

---

## 4. RFC Process & Community Structure

Major architectural changes (new file format backends, CRDT collaboration protocol, plugin/WASM scripting API, major DOM schema changes) go through a lightweight **RFC** process under `docs/rfcs/NNNN-short-title.md`:
1. Motivation & Word parity requirements
2. Detailed design & DOM / OOXML impact
3. Invariants & deep test plan (`TC-*`)
4. Alternatives considered & performance/memory impact

Planned repository community files (created in Phase 0):
- `CONTRIBUTING.md` (local setup, running headless/visual/fuzz tests, golden update workflow)
- `CODE_OF_CONDUCT.md` (Contributor Covenant)
- `SECURITY.md` (responsible disclosure for `.docx`/parser vulnerabilities)
- `.github/ISSUE_TEMPLATE/` (`bug_report.yml` with `.docx` reproducer checklist, `word_parity_gap.yml`, `feature_request.yml`)
- `.github/PULL_REQUEST_TEMPLATE.md` (with built-in regression test & invariant checklist)
