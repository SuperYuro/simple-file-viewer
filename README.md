# Simple File Viewer

Performance-first, cross-platform file viewer written in Rust.
Currently supports **PDF** and **Markdown**; built for Windows, macOS, and Linux.

## Tech stack

| Concern | Choice | Why |
|---|---|---|
| UI | `eframe` / `egui` (wgpu backend) | GPU-accelerated, single binary, instant startup |
| PDF | `pdfium-render` (Google's PDFium) | Same engine as Chrome; fast, accurate; no AGPL (unlike MuPDF) |
| Markdown | `pulldown-cmark` + `egui_commonmark` | Native rendering, no WebView; GFM + syntax highlighting |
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

## Roadmap

- [ ] Math (LaTeX) rendering in Markdown
- [ ] PDF text search & text selection
- [ ] Tabs / recent files
- [ ] Configuration (theme, scroll units)

## Status

- [x] Cargo scaffold + release profile (LTO, single codegen unit)
- [x] PDFium integration (auto-fetched shared library)
- [x] Viewer abstraction + app shell (drop, open dialog, toolbar)
- [x] PDF pipeline (worker thread, LRU cache, virtualized list)
- [x] Markdown pipeline (pulldown-cmark + egui_commonmark viewport cache)
- [x] Controls (Ctrl+wheel zoom, PgUp/PgDn, fit width)
- [x] Performance guards (bounded uploads/inflight, byte-budget cache)
- [x] CI (Windows / macOS / Linux)
