//! Markdown viewer: pulldown-cmark → egui_commonmark with the crate's
//! viewport-cached scrollable rendering, which only lays out the visible
//! slice of the document each frame (fast even for very large documents).

use std::path::Path;

use egui_commonmark::{CommonMarkCache, CommonMarkScrollOptions, CommonMarkViewer};

use crate::settings::Settings;
use crate::viewer::{Viewer, ViewerAction};

/// Documents below this many characters skip viewport caching (simpler path,
/// identical behavior for small files).
const VIEWPORT_CACHE_THRESHOLD: usize = 16 * 1024;

pub struct MarkdownViewer {
    label: String,
    source: String,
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

        Ok(Self {
            label,
            source,
            cache: CommonMarkCache::default(),
            syntax_theme_dark: settings.syntax_theme_dark.clone(),
            syntax_theme_light: settings.syntax_theme_light.clone(),
        })
    }
}

impl Viewer for MarkdownViewer {
    fn ui(&mut self, ui: &mut egui::Ui) {
        let scroll_options = CommonMarkScrollOptions::default()
            .viewport_cache(self.source.len() >= VIEWPORT_CACHE_THRESHOLD);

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
                &self.source,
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
