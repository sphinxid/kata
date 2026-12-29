# Kata v1.0 Release & Packaging Checklist

## 1. Automated Quality Gate
- [ ] `cargo fmt --all -- --check` passes cleanly
- [ ] `cargo xtask layers` verifies all 12 workspace crates (`#![forbid(unsafe_code)]` on headless core crates including `kata-mcp`)
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` produces 0 warnings
- [ ] `cargo test --workspace` passes 100% of unit, property, layout, golden PNG, OOXML corpus, MCP, fuzz, and performance gates
- [ ] `cargo build --release --bin kata --bin kata-mcp` builds stripped release binaries

## 2. Platform Packages
- **Linux**: `.deb`, `.rpm`, Flatpak (`packaging/linux/io.github.kata_editor.Kata.metainfo.xml`, `packaging/linux/kata.desktop`), AppImage
- **Windows**: `.msi` (WiX) / `.exe` installer with `.docx`/`.dotx`/`.rtf`/`.odt` file associations
- **macOS**: Universal (`aarch64-apple-darwin` + `x86_64-apple-darwin`) signed & notarized `.dmg`

## 3. Distribution Artifacts
- `kata` desktop + CLI binary
- `kata-mcp` headless stdio JSON-RPC MCP server binary
- Bundled OFL Liberation fonts (`assets/fonts/`) + `LICENSE-MIT`, `LICENSE-APACHE`, `assets/fonts/LICENSES/LIBERATION-OFL.txt`
