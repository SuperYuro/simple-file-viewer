//! Markdown viewer: pulldown-cmark → egui_commonmark with the crate's
//! viewport-cached scrollable rendering, which only lays out the visible
//! slice of the document each frame (fast even for very large documents).

use std::path::Path;

use egui_commonmark::{CommonMarkCache, CommonMarkScrollOptions, CommonMarkViewer};

use crate::mermaid::{self, Preprocessed};
use crate::settings::Settings;
use crate::viewer::{Viewer, ViewerAction};

/// Documents below this many characters skip viewport caching (simpler path,
/// identical behavior for small files).
const VIEWPORT_CACHE_THRESHOLD: usize = 16 * 1024;

pub struct MarkdownViewer {
    label: String,
    /// Original document text (kept for reference; rendering uses `diagrams`).
    source: String,
    /// The source with `mermaid` blocks rewritten into image links
    /// (precomputed per theme).
    diagrams: Preprocessed,
    cache: CommonMarkCache,
    /// Syntect theme for fenced code blocks (dark/light mode).
    syntax_theme_dark: String,
    syntax_theme_light: String,
}

impl MarkdownViewer {
    pub fn open(path: &Path, settings: &Settings) -> Result<Self, String> {
        let source = std::fs::read_to_string(path)
            .map_err(|err| format!("Failed to read {}: {err}", path.display()))?;

        let label = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());

        let diagrams = mermaid::preprocess(&source);

        Ok(Self {
            label,
            source,
            diagrams,
            cache: CommonMarkCache::default(),
            syntax_theme_dark: settings.syntax_theme_dark.clone(),
            syntax_theme_light: settings.syntax_theme_light.clone(),
        })
    }
}

impl Viewer for MarkdownViewer {
    fn ui(&mut self, ui: &mut egui::Ui) {
        // Diagrams use the light mermaid palette in light mode and a real dark
        // palette in dark mode; the theme is encoded in the image URI, so egui
        // re-rasterizes automatically when the theme flips.
        let source = if self.diagrams.is_plain() {
            self.source.as_str()
        } else {
            self.diagrams.source(ui.visuals().dark_mode)
        };
        let scroll_options = CommonMarkScrollOptions::default()
            .viewport_cache(source.len() >= VIEWPORT_CACHE_THRESHOLD);

        // The backend picks between the two syntax themes automatically based
        // on the active (dark/light) visuals, so code blocks follow the theme.
        CommonMarkViewer::new()
            .syntax_theme_dark(self.syntax_theme_dark.clone())
            .syntax_theme_light(self.syntax_theme_light.clone())
            .show_scrollable(
                egui::Id::unique("markdown-document"),
                ui,
                &mut self.cache,
                &scroll_options,
                source,
            );
    }

    fn action(&mut self, _action: ViewerAction) {
        // Zoom / page navigation do not apply to Markdown (v1).
    }

    fn toolbar(&mut self, _ui: &mut egui::Ui) -> Vec<ViewerAction> {
        Vec::new()
    }

    fn title(&self) -> &str {
        &self.label
    }
}
