#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod markdown;
mod mermaid;
mod pdf;
mod settings;
mod theme;
mod viewer;

use std::path::PathBuf;

use eframe::egui;
use viewer::{Document, Viewer, ViewerAction};

const APP_NAME: &str = "Simple File Viewer";

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 750.0])
            .with_min_inner_size([360.0, 240.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };

    let initial_file = std::env::args_os().nth(1).map(PathBuf::from);

    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| {
            let settings = settings::Settings::load(cc.storage);
            theme::apply(&cc.egui_ctx, &settings);
            mermaid::install(&cc.egui_ctx);

            let mut app = App {
                document: None,
                status: None,
                window_title: String::new(),
                settings,
            };
            if let Some(path) = initial_file {
                app.open(&cc.egui_ctx, path);
            }
            Ok(Box::new(app))
        }),
    )
}

struct App {
    document: Option<Document>,
    status: Option<String>,
    window_title: String,
    settings: settings::Settings,
}

impl App {
    fn open(&mut self, ctx: &egui::Context, path: PathBuf) {
        // Clone so the borrow checker is happy: `Document::open` needs the
        // settings while `self` is mutably borrowed to store the result.
        let settings = self.settings.clone();
        match Document::open(ctx, &path, &settings) {
            Ok(document) => {
                self.document = Some(document);
                self.status = None;
            }
            Err(message) => self.status = Some(message),
        }
    }

    fn dispatch(&mut self, ctx: &egui::Context, action: ViewerAction) {
        match action {
            ViewerAction::OpenDialog => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(
                        "Supported documents",
                        &["pdf", "md", "markdown", "mdown", "mdtxt"],
                    )
                    .pick_file()
                {
                    self.open(ctx, path);
                }
            }
            action => {
                if let Some(document) = &mut self.document {
                    document.action(action);
                }
            }
        }
    }

    fn welcome(ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(96.0);
            ui.heading("Simple File Viewer");
            ui.add_space(16.0);
            ui.label("Drop a file here, or press Ctrl+O to open one.");
            ui.label("Supported formats: PDF, Markdown");
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // Files dropped onto the window.
        let dropped: Option<PathBuf> = ctx.input_mut(|input| {
            let path = input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .next();
            if !input.raw.dropped_files.is_empty() {
                input.raw.dropped_files.clear();
            }
            path
        });
        if let Some(path) = dropped {
            self.open(&ctx, path);
        }

        // Global keyboard shortcuts.
        let shortcuts = ctx.input(|input| {
            let mut actions = Vec::new();
            if input.modifiers.command {
                if input.key_pressed(egui::Key::O) {
                    actions.push(ViewerAction::OpenDialog);
                }
                if input.key_pressed(egui::Key::Plus) || input.key_pressed(egui::Key::Equals) {
                    actions.push(ViewerAction::ZoomIn);
                }
                if input.key_pressed(egui::Key::Minus) {
                    actions.push(ViewerAction::ZoomOut);
                }
                if input.key_pressed(egui::Key::Num0) {
                    actions.push(ViewerAction::ZoomFit);
                }
            }
            actions
        });
        for action in shortcuts {
            self.dispatch(&ctx, action);
        }

        // Keep persisted settings in sync with the theme buttons below (they
        // write directly to the egui context options).
        let theme_preference = ctx.options(|options| options.theme_preference);
        if theme_preference != self.settings.theme_preference {
            self.settings.theme_preference = theme_preference;
        }

        // Toolbar.
        let mut clicked = Vec::new();
        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button("📂 Open…").clicked() {
                    clicked.push(ViewerAction::OpenDialog);
                }
                ui.separator();
                if let Some(document) = &mut self.document {
                    clicked.extend(document.toolbar(ui));
                }
                ui.separator();
                // 💻 / 🌙 / ☀️ theme preference switcher.
                egui::global_theme_preference_buttons(ui);
            });
        });
        for action in clicked {
            self.dispatch(&ctx, action);
        }

        // Status messages (errors opening files).
        if let Some(message) = &self.status {
            egui::Panel::bottom("status").show(ui, |ui| {
                ui.colored_label(ui.visuals().error_fg_color, message);
            });
        }

        // Document contents.
        egui::CentralPanel::default().show(ui, |ui| match &mut self.document {
            Some(document) => document.ui(ui),
            None => App::welcome(ui),
        });

        // Keep the window title in sync with the open document.
        let title = match &self.document {
            Some(document) => format!("{} — {}", document.title(), APP_NAME),
            None => APP_NAME.to_owned(),
        };
        if title != self.window_title {
            self.window_title = title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.settings.save(storage);
    }
}
