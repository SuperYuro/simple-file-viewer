# Simple File Viewer

Performance-first, cross-platform file viewer written in Rust.
Currently supports **PDF** and **Markdown** (with Mermaid diagrams); built for
Windows, macOS, and Linux.

[![Release](https://img.shields.io/github/v/release/SuperYuro/simple-file-viewer)](https://github.com/SuperYuro/simple-file-viewer/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)

## Installation

Prebuilt installers are attached to every [`v*` tag release](https://github.com/SuperYuro/simple-file-viewer/releases):

| Platform | Asset | Notes |
|---|---|---|
| macOS (Apple silicon / Intel) | `SimpleFileViewer_<ver>_<arch>.dmg` | Ad-hoc signed only: right-click → *Open* on first launch to pass Gatekeeper |
| Windows (x64) | `SimpleFileViewer_<ver>_x64-setup.exe` | Per-user NSIS installer; SmartScreen may warn on unsigned builds |
| Linux (x86_64) | `SimpleFileViewer-<ver>-x86_64.AppImage` | `chmod +x` then run; on systems without FUSE use `--appimage-extract` |

The PDFium shared library ships inside every package next to the executable,
so no extra runtime dependency is required. `SHA256SUMS.txt` is attached to
each release for integrity checks.

## Tech stack

| Concern | Choice | Why |
|---|---|---|
| UI | `eframe` / `egui` (wgpu backend) | GPU-accelerated, single binary, instant startup |
| PDF | `pdfium-render` (Google's PDFium) | Same engine as Chrome; fast, accurate; no AGPL (unlike MuPDF) |
| Markdown | `pulldown-cmark` + `egui_commonmark` | Native rendering, no WebView; GFM + syntax highlighting |
| Mermaid | `mermaid-rs-renderer` + `resvg` | Pure-Rust SVG rendering piped into egui via a custom `mermaid://` texture loader |
| Highlighting | `syntect` | VS Code-grade code highlighting |
| File dialog | `rfd` | Native dialogs, tiny footprint |

## Why not Tauri / Electron / MuPDF?

- **Tauri / Electron** carry WebView runtime overhead; egui+wgpu renders
  directly on the GPU with a small, single-binary footprint.
- **MuPDF** is AGPL (commercial license required); PDFium is BSD-style and
  powers Chromium.

## Architecture (PDF hot path)

```
UI thread (egui)                 render thread (Pdfium)
  visible pages in view  ──req──▶  render page → RGBA
  LRU texture cache      ◀─img──  (bounded per-frame uploads)
```

- Single render worker (Pdfium serializes internally anyway).
- Virtualized page list: only the pages intersecting the viewport are
  requested; ±1 page prefetched.
- Byte-budgeted LRU texture cache keyed by (page, scale bucket); zooming
  stretches the nearest cached resolution until the new render arrives.
- Scroll offset owned by the viewer (`ScrollArea::vertical_scroll_offset`)
  so keyboard navigation can jump precisely.

## Build & run

```bash
cargo run --release              # build + launch
cargo run --release -- file.pdf  # open a file at startup
```

The `build.rs` downloads a prebuilt PDFium shared library
([bblanchon/pdfium-binaries](https://github.com/bblanchon/pdfium-binaries))
next to the executable. Environment variables:

- `PDFIUM_SKIP_DOWNLOAD=1` — use your own PDFium library.
- `PDFIUM_VERSION=<tag>` — pin a specific release tag.

## Releasing

`.github/workflows/release.yml` builds the installers and publishes them to
GitHub Releases whenever a `v*` tag is pushed (the tag must match the
`version` in `Cargo.toml`):

```bash
# bump version in Cargo.toml, then:
git commit -am "release v0.2.0"
git tag v0.2.0
git push && git push origin v0.2.0
```

A plain `workflow_dispatch` run builds the same artifacts without publishing
a release, which is useful for testing the packaging steps.

## Theming

The toolbar has a 💻 / 🌙 / ☀️ switcher for **dark**, **light**, and
**follow-system** themes; native window decorations follow along too. Markdown
code blocks switch between a dark and a light syntax theme automatically,
Mermaid diagrams switch between light and dark diagram palettes, and the PDF
viewer draws white pages on a theme-colored canvas.

Settings (theme preference, syntax themes) are persisted to `app.ron` in the
OS data directory via eframe's storage:

- Linux: `~/.local/share/simplefileviewer/app.ron`
- macOS: `~/Library/Application Support/Simple-File-Viewer/app.ron`
- Windows: `%APPDATA%\Simple File Viewer\data\app.ron`

## Roadmap

- [x] Mermaid diagrams in Markdown (pure Rust, no WebView; light/dark palettes)
- [ ] Math (LaTeX) rendering in Markdown
- [ ] PDF text search & text selection
- [ ] Tabs / recent files
- [x] Theme configuration (dark / light / system, persisted)
- [ ] More settings (scroll units, …)

## Status

- [x] Cargo scaffold + release profile (LTO, single codegen unit)
- [x] PDFium integration (auto-fetched shared library)
- [x] Viewer abstraction + app shell (drop, open dialog, toolbar)
- [x] PDF pipeline (worker thread, LRU cache, virtualized list)
- [x] Markdown pipeline (pulldown-cmark + egui_commonmark viewport cache)
- [x] Mermaid pipeline (`mermaid://` texture loader → mermaid-rs-renderer → resvg)
- [x] Controls (Ctrl+wheel zoom, PgUp/PgDn, fit width)
- [x] Performance guards (bounded uploads/inflight, byte-budget cache)
- [x] Theme system (dark/light/system switch + persisted settings)
- [x] CI (Windows / macOS / Linux)
- [x] Release distribution (GitHub Releases: DMG / NSIS / AppImage)

## License

This project is licensed under the MIT License — see [LICENSE](LICENSE) for details.
