# Release checklist

GitHub builds, tries and publishes a release (`.github/workflows/release.yml`). By hand:

1. **Version**: `version` in `Cargo.toml` is that of the release, and the metainfo file in
   `packaging/linux` lists it.
2. **Documents**: the README and `docs/` say what is true.
3. **Checks**: the last CI run on `main` passed on Linux, Windows and macOS.
4. **Trial**: run the workflow "Release" by hand (`gh workflow run release.yml -f tag=v0.1.1-dev`). It
   does everything except publishing.
5. **Look at the program** from the trial on the systems you have: open, edit and save a document, print
   it, export a PDF.
6. **Tag**: `git tag v0.1.1 && git push origin v0.1.1`. The workflow publishes the release if all files
   were built and tried.

## Files of a release

| System | Files |
| --- | --- |
| Ubuntu 26.04, 24.04, 22.04 (Intel/AMD) | a `.deb` and a `.tar.gz` for each |
| Ubuntu 22.04 (ARM) | `.deb` and `.tar.gz` |
| Fedora, Red Hat, AlmaLinux, Rocky Linux from 8 on | `.rpm` |
| Windows | `.msi` and `.zip` |
| macOS | `.tar.gz` for Apple silicon, for Intel, and for both |
| all | `SHA256SUMS` |

Each has `kata`, `kata-mcp`, the licenses and the license of the fonts. The Windows files also have
`kata-cli.exe`, for the commands.

## Not done yet

The programs are not signed. There is no `.dmg`, Flatpak or AppImage.
