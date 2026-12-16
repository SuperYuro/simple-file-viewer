//! Viewer abstraction: every supported document format implements [`Viewer`]
//! so new formats can be added without touching the application shell.

use std::path::Path;

use crate::markdown::MarkdownViewer;
use crate::pdf::PdfViewer;
use crate::settings::Settings;

/// Actions dispatched from the toolbar and keyboard shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // Full navigation set: some viewers do not use every variant yet.
pub enum ViewerAction {
    OpenDialog,
    ZoomIn,
    ZoomOut,
    ZoomFit,
    FirstPage,
    PrevPage,
    NextPage,
    LastPage,
    PageUp,
    PageDown,
}

/// A viewable document. Rendering, navigation and toolbar controls are all
/// owned by the viewer implementation.
pub trait Viewer {
    /// Draw the document contents (fills the available space).
    fn ui(&mut self, ui: &mut egui::Ui);

    /// Handle a dispatched action (zoom / navigation / ...).
    fn action(&mut self, action: ViewerAction);

    /// Draw viewer-specific toolbar widgets, returning the actions the user
    /// triggered this frame.
    fn toolbar(&mut self, ui: &mut egui::Ui) -> Vec<ViewerAction> {
        let _ = ui;
        Vec::new()
    }

    /// Short human-readable title (file name) for the window title bar.
    fn title(&self) -> &str;
}

/// The currently open document.
pub enum Document {
    Pdf(PdfViewer),
    Markdown(MarkdownViewer),
}

impl Document {
    /// Open a file, choosing the viewer by extension.
    pub fn open(ctx: &egui::Context, path: &Path, settings: &Settings) -> Result<Self, String> {
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        match extension.as_str() {
            "pdf" => Ok(Self::Pdf(PdfViewer::open(ctx, path)?)),
            "md" | "markdown" | "mdown" | "mdtxt" => Ok(Self::Markdown(MarkdownViewer::open(
                path, settings,
            )?)),
            other => Err(format!(
                "Unsupported file type: .{other} — supported extensions are .pdf, .md, .markdown"
            )),
        }
    }

    fn inner(&mut self) -> &mut dyn Viewer {
        match self {
            Self::Pdf(viewer) => viewer,
            Self::Markdown(viewer) => viewer,
        }
    }
}

impl Viewer for Document {
    fn ui(&mut self, ui: &mut egui::Ui) {
        self.inner().ui(ui);
    }

    fn action(&mut self, action: ViewerAction) {
        self.inner().action(action);
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) -> Vec<ViewerAction> {
        self.inner().toolbar(ui)
    }

    fn title(&self) -> &str {
        match self {
            Self::Pdf(viewer) => viewer.title(),
            Self::Markdown(viewer) => viewer.title(),
        }
    }
}
