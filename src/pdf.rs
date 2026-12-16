//! PDF viewer: virtualized page list + background Pdfium render thread.
//!
//! Pdfium itself is not thread-safe (`pdfium-render` serializes all calls
//! behind a global mutex), so a single dedicated worker thread renders pages
//! off the UI thread. Rendered pages live in a byte-budgeted LRU texture
//! cache keyed by (page, scale bucket) so interactive zooming can reuse
//! previously rendered resolutions (a lower-resolution bucket is stretched
//! until the higher-resolution render completes).

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;

use crossbeam_channel::{unbounded, Receiver, Sender};
use egui::{Color32, ColorImage, Context, Rect, Stroke, TextureHandle, TextureOptions};
use pdfium_render::prelude::*;

use crate::viewer::{Viewer, ViewerAction};

/// Vertical gap between two pages (logical pixels).
const PAGE_GAP: f32 = 12.0;
/// Page margin around the document (logical pixels).
const DOCUMENT_MARGIN: f32 = 24.0;
/// Maximum number of outstanding render requests.
const MAX_INFLIGHT: usize = 8;
/// Maximum texture uploads per frame (keeps scrolling smooth during bursts).
const MAX_UPLOADS_PER_FRAME: usize = 4;
/// Texture cache budget, in bytes of RGBA data.
const CACHE_BUDGET: usize = 192 * 1024 * 1024;
/// Maximum rendered page dimension (pixels) — keeps within universal GPU limits.
const MAX_RENDER_DIM: f32 = 8192.0;

const MIN_ZOOM: f32 = 0.1;
const MAX_ZOOM: f32 = 16.0;

/// Global Pdfium instance; `pdfium-render` stores the library bindings in a
/// global static, so binding happens exactly once per process.
fn pdfium() -> Result<&'static Pdfium, String> {
    static PDFIUM: OnceLock<Result<Pdfium, String>> = OnceLock::new();

    PDFIUM
        .get_or_init(|| {
            let mut dirs: Vec<PathBuf> = Vec::new();
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    dirs.push(dir.to_path_buf());
                }
            }
            dirs.push(PathBuf::from("./"));

            let mut tried = Vec::new();
            for dir in &dirs {
                let name = Pdfium::pdfium_platform_library_name_at_path(dir);
                match Pdfium::bind_to_library(&name) {
                    Ok(bindings) => return Ok(Pdfium::new(bindings)),
                    Err(err) => tried.push(format!("{}: {err}", name.display())),
                }
            }

            match Pdfium::bind_to_system_library() {
                Ok(bindings) => Ok(Pdfium::new(bindings)),
                Err(err) => {
                    tried.push(format!("system library: {err}"));
                    Err(format!(
                        "Could not load the Pdfium dynamic library. Tried:\n  {}\n\
                         Expected the Pdfium library next to the executable (downloaded \
                         automatically at build time) or installed on the system.",
                        tried.join("\n  ")
                    ))
                }
            }
        })
        .as_ref()
        .map_err(Clone::clone)
}

#[derive(Clone, Copy, Debug)]
struct RenderRequest {
    generation: u64,
    page: usize,
    /// Scale bucket (half-octaves of two; see [`bucket_of`]).
    bucket: i32,
    /// Pixels rendered per PDF point.
    factor: f32,
}

struct RenderedImage {
    generation: u64,
    page: usize,
    bucket: i32,
    image: ColorImage,
    bytes: usize,
}

/// Quantize a continuous render factor into half-octave buckets so zooming
/// stays smooth (the nearest cached bucket is stretched) while the number of
/// distinct render resolutions stays small.
fn bucket_of(factor: f32) -> i32 {
    (factor.max(0.05).log2() * 2.0).round() as i32
}

/// Cap the render factor so no rendered page exceeds the GPU texture limit.
fn cap_factor(factor: f32, widest_page_pt: f32) -> f32 {
    factor.min(MAX_RENDER_DIM / widest_page_pt.max(1.0))
}

/// Byte-budgeted LRU cache of rendered page textures.
struct PageCache {
    entries: HashMap<(usize, i32), Entry>,
    /// Most recently used at the front.
    order: VecDeque<(usize, i32)>,
    bytes: usize,
    budget: usize,
}

struct Entry {
    handle: TextureHandle,
    bytes: usize,
}

impl PageCache {
    fn new(budget: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            budget,
        }
    }

    fn contains(&self, key: &(usize, i32)) -> bool {
        self.entries.contains_key(key)
    }

    fn get(&mut self, page: usize, bucket: i32) -> Option<TextureHandle> {
        let key = (page, bucket);
        let handle = self.entries.get(&key)?.handle.clone();
        self.touch(&key);
        Some(handle)
    }

    /// The cached texture for `page` whose bucket is closest to `bucket`.
    fn nearest(&mut self, page: usize, bucket: i32) -> Option<TextureHandle> {
        let mut best: Option<(i32, TextureHandle)> = None;
        for (&(cached_page, cached_bucket), entry) in &self.entries {
            if cached_page != page {
                continue;
            }
            let distance = (cached_bucket - bucket).abs();
            let better = match &best {
                Some((best_distance, _)) => distance < *best_distance,
                None => true,
            };
            if better {
                best = Some((distance, entry.handle.clone()));
            }
        }
        let (_, handle) = best?;
        self.touch(&(page, bucket));
        Some(handle)
    }

    fn put(&mut self, page: usize, bucket: i32, handle: TextureHandle, bytes: usize) {
        let key = (page, bucket);
        if let Some(old) = self.entries.insert(key, Entry { handle, bytes }) {
            self.bytes = self.bytes.saturating_sub(old.bytes);
        }
        self.bytes += bytes;
        self.order.retain(|&existing| existing != key);
        self.order.push_front(key);
        self.touch(&key);
        self.evict();
    }

    fn touch(&mut self, key: &(usize, i32)) {
        self.order.retain(|&existing| existing != *key);
        if self.entries.contains_key(key) {
            self.order.push_front(*key);
        }
    }

    fn evict(&mut self) {
        while self.bytes > self.budget {
            let Some(evicted) = self.order.pop_back() else { break };
            if let Some(entry) = self.entries.remove(&evicted) {
                self.bytes = self.bytes.saturating_sub(entry.bytes);
            }
        }
    }
}

pub struct PdfViewer {
    label: String,
    #[allow(dead_code)] // keeps the Pdfium document alive alongside the worker
    document: Arc<PdfDocument<'static>>,
    generation: Arc<AtomicU64>,
    worker: Option<JoinHandle<()>>,
    render_tx: Sender<RenderRequest>,
    render_rx: Receiver<RenderedImage>,
    /// Page sizes in PDF points.
    page_sizes: Vec<(f32, f32)>,
    /// Continuous zoom: logical pixels per PDF point.
    zoom: f32,
    /// When true, zoom is recomputed each frame to fit the widest page.
    fit_width: bool,
    cache: PageCache,
    inflight: HashSet<(usize, i32)>,
    staged: VecDeque<RenderedImage>,
    /// Scroll offset applied/read each frame.
    offset_y: f32,
    /// When set, forces the scroll offset for the next frame (jump navigation).
    jump_to: Option<f32>,
    current_page: usize,
    viewport_height: f32,
}

impl PdfViewer {
    pub fn open(ctx: &Context, path: &Path) -> Result<Self, String> {
        let pdfium = pdfium()?;
        let document = pdfium
            .load_pdf_from_file(path, None)
            .map_err(|err| format!("Failed to open {}: {err}", path.display()))?;

        let page_sizes = document
            .pages()
            .page_sizes()
            .map_err(|err| format!("Failed to read page sizes: {err}"))?
            .into_iter()
            .map(|rect| (rect.width().value, rect.height().value))
            .collect();

        let document = Arc::new(document);
        let generation = Arc::new(AtomicU64::new(0));
        let (render_tx, render_rx_worker) = unbounded::<RenderRequest>();
        let (image_tx_worker, render_rx) = unbounded::<RenderedImage>();

        let worker = {
            let document = Arc::clone(&document);
            let generation = Arc::clone(&generation);
            let ctx = ctx.clone();

            std::thread::Builder::new()
                .name("pdf-render".to_owned())
                .spawn(move || {
                    while let Ok(request) = render_rx_worker.recv() {
                        if request.generation != generation.load(Ordering::Relaxed) {
                            continue; // stale document
                        }
                        let Ok(page) = document.pages().get(request.page as PdfPageIndex) else {
                            continue;
                        };
                        let config =
                            PdfRenderConfig::new().scale_page_by_factor(request.factor);
                        let Ok(bitmap) = page.render_with_config(&config) else {
                            continue;
                        };
                        let width = bitmap.width().max(0) as usize;
                        let height = bitmap.height().max(0) as usize;
                        let bytes = bitmap.as_rgba_bytes();
                        let image = ColorImage::from_rgba_unmultiplied([width, height], &bytes);
                        let rendered = RenderedImage {
                            generation: request.generation,
                            page: request.page,
                            bucket: request.bucket,
                            image,
                            bytes: width.checked_mul(height).map_or(0, |px| px * 4),
                        };
                        if image_tx_worker.send(rendered).is_err() {
                            break; // viewer was dropped
                        }
                        ctx.request_repaint();
                    }
                })
                .map_err(|err| format!("Failed to spawn render thread: {err}"))?
        };

        let label = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());

        Ok(Self {
            label,
            document,
            generation,
            worker: Some(worker),
            render_tx,
            render_rx,
            page_sizes,
            zoom: 1.0,
            fit_width: true,
            cache: PageCache::new(CACHE_BUDGET),
            inflight: HashSet::new(),
            staged: VecDeque::new(),
            offset_y: 0.0,
            jump_to: None,
            current_page: 0,
            viewport_height: 0.0,
        })
    }

    /// Cumulative page tops in content space for the given zoom.
    fn page_tops(&self, zoom: f32) -> Vec<f32> {
        let mut tops = Vec::with_capacity(self.page_sizes.len());
        let mut y = DOCUMENT_MARGIN;
        for (_, height_pt) in &self.page_sizes {
            tops.push(y);
            y += height_pt * zoom + PAGE_GAP;
        }
        tops
    }

    fn widest_page(&self) -> f32 {
        self.page_sizes
            .iter()
            .map(|(width, _)| *width)
            .fold(1.0f32, f32::max)
    }

    fn page_count(&self) -> usize {
        self.page_sizes.len()
    }

    /// Drain finished renders into egui textures, bounded per frame.
    fn ingest_textures(&mut self, ctx: &Context) {
        while let Ok(image) = self.render_rx.try_recv() {
            self.staged.push_back(image);
        }

        let generation = self.generation.load(Ordering::Relaxed);
        for _ in 0..MAX_UPLOADS_PER_FRAME {
            let Some(image) = self.staged.pop_front() else { break };
            self.inflight.remove(&(image.page, image.bucket));
            if image.generation != generation {
                continue;
            }
            let handle = ctx.load_texture(
                format!("pdf-{}-{}", image.page, image.bucket),
                image.image,
                TextureOptions::LINEAR,
            );
            self.cache.put(image.page, image.bucket, handle, image.bytes);
        }
    }

    /// Send render requests for `pages` (priority order) at `scale` pixels/pt.
    fn request_pages(&mut self, pages: &[usize], scale: f32) {
        let bucket = bucket_of(scale);
        let factor = cap_factor(scale, self.widest_page());
        for &page in pages {
            let key = (page, bucket);
            if self.cache.contains(&key) || self.inflight.contains(&key) {
                continue;
            }
            if self.inflight.len() >= MAX_INFLIGHT {
                break;
            }
            if self
                .render_tx
                .send(RenderRequest {
                    generation: self.generation.load(Ordering::Relaxed),
                    page,
                    bucket,
                    factor,
                })
                .is_ok()
            {
                self.inflight.insert(key);
            }
        }
    }

    /// Current page whose content is displayed (0-based).
    fn page_number(&self) -> usize {
        self.current_page.min(self.page_count().saturating_sub(1))
    }
}

impl Viewer for PdfViewer {
    fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.ingest_textures(&ctx);

        // Ctrl+wheel (and pinch) zoom.
        let zoom_delta = ctx.input(|input| input.zoom_delta());
        let zoom_changed = (zoom_delta - 1.0).abs() > f32::EPSILON;
        if zoom_changed {
            self.fit_width = false;
            self.zoom = (self.zoom * zoom_delta).clamp(MIN_ZOOM, MAX_ZOOM);
        }
        if self.fit_width {
            self.zoom = ((ui.available_width() - 2.0 * DOCUMENT_MARGIN) / self.widest_page())
                .clamp(MIN_ZOOM, MAX_ZOOM);
        }

        // Keyboard navigation, using the layout computed last frame.
        let nav = ctx.input(|input| {
            let command = input.modifiers.command;
            if input.key_pressed(egui::Key::PageUp) {
                Some(Nav::PageUp)
            } else if input.key_pressed(egui::Key::PageDown) {
                Some(Nav::PageDown)
            } else if command && input.key_pressed(egui::Key::Home) {
                Some(Nav::First)
            } else if command && input.key_pressed(egui::Key::End) {
                Some(Nav::Last)
            } else {
                None
            }
        });
        let viewport = self.viewport_height.max(100.0);
        match nav {
            Some(Nav::First) => self.jump_to = Some(0.0),
            Some(Nav::Last) => self.jump_to = Some(1e9),
            Some(Nav::PageUp) => self.jump_to = Some((self.offset_y - viewport * 0.9).max(0.0)),
            Some(Nav::PageDown) => self.jump_to = Some(self.offset_y + viewport * 0.9),
            None => {}
        }

        if zoom_changed && !self.fit_width {
            // Keep the current page anchored while zooming.
            self.jump_to = self.page_tops(self.zoom).get(self.page_number()).copied();
        }

        let scale = self.zoom * ctx.pixels_per_point();
        let zoom = self.zoom;

        let mut scroll_area = egui::ScrollArea::vertical()
            .id_salt("pdf-scroll")
            .auto_shrink([false, false]);
        let base_offset = self.jump_to.take().unwrap_or(self.offset_y);
        scroll_area = scroll_area.vertical_scroll_offset(base_offset);

        let page_sizes = &self.page_sizes;
        let cache = &mut self.cache;
        let mut visible_pages: Vec<usize> = Vec::new();

        // Canvas behind the pages, so white pages stand out in both themes.
        let canvas = egui::Frame::new().fill(ui.visuals().extreme_bg_color);
        // Placeholder page outline, derived from the active theme.
        let placeholder_stroke = ui.visuals().widgets.noninteractive.bg_stroke.color;

        let output = canvas
            .show(ui, |ui| scroll_area.show(ui, |ui| {
            let content_width = ui.max_rect().width() - 1.0;
            let origin = ui.cursor().min;
            let viewport_rect = ui.clip_rect();

            // Reserve the full scrollable extent so the scrollbar is stable.
            let mut total_height = DOCUMENT_MARGIN * 2.0 - PAGE_GAP;
            for &(_, height_pt) in page_sizes {
                total_height += height_pt * zoom + PAGE_GAP;
            }
            ui.set_min_size(egui::vec2(content_width, total_height));

            let top_c = viewport_rect.min.y - origin.y;
            let bottom_c = viewport_rect.max.y - origin.y;

            let mut y = DOCUMENT_MARGIN;
            for (index, &(width_pt, height_pt)) in page_sizes.iter().enumerate() {
                let page_w = width_pt * zoom;
                let page_h = height_pt * zoom;

                if y + page_h >= top_c - page_h && y <= bottom_c + page_h {
                    visible_pages.push(index);

                    let x = origin.x + (content_width - page_w) * 0.5;
                    let rect = Rect::from_min_size(egui::pos2(x, origin.y + y), egui::vec2(page_w, page_h));
                    let painter = ui.painter();

                    let texture = cache
                        .get(index, bucket_of(scale))
                        .or_else(|| cache.nearest(index, bucket_of(scale)));
                    match texture {
                        Some(texture) => {
                            painter.image(
                                texture.id(),
                                rect,
                                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        }
                        None => {
                            // Pages are always "paper white"; only the outline
                            // follows the theme.
                            painter.rect_filled(rect, 0.0, Color32::WHITE);
                            painter.rect_stroke(
                                rect,
                                0.0,
                                Stroke::new(1.0, placeholder_stroke),
                                egui::StrokeKind::Middle,
                            );
                            painter.text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                (index + 1).to_string(),
                                egui::FontId::proportional(16.0),
                                Color32::from_gray(140),
                            );
                        }
                    }
                }

                y += page_h + PAGE_GAP;
            }
            }))
            .inner;

        // Track scroll state.
        self.offset_y = output.state.clamped_offset().y;
        self.viewport_height = output.inner_rect.height();
        let tops = self.page_tops(zoom);
        self.current_page = tops
            .partition_point(|&top| top <= self.offset_y + DOCUMENT_MARGIN)
            .saturating_sub(1);

        // Request renders: visible pages plus a one-page prefetch margin.
        let mut queue = visible_pages;
        if let Some(&first) = queue.first() {
            if first > 0 {
                queue.insert(0, first - 1);
            }
        }
        if let Some(&last) = queue.last() {
            if last + 1 < self.page_count() {
                queue.push(last + 1);
            }
        }
        self.request_pages(&queue, scale);
    }

    fn action(&mut self, action: ViewerAction) {
        match action {
            ViewerAction::ZoomIn => {
                self.fit_width = false;
                self.zoom = (self.zoom * 1.2).clamp(MIN_ZOOM, MAX_ZOOM);
            }
            ViewerAction::ZoomOut => {
                self.fit_width = false;
                self.zoom = (self.zoom / 1.2).clamp(MIN_ZOOM, MAX_ZOOM);
            }
            ViewerAction::ZoomFit => self.fit_width = true,
            ViewerAction::FirstPage => self.jump_to = Some(0.0),
            ViewerAction::PrevPage => {
                let target = self.page_number().saturating_sub(1);
                self.current_page = target;
                self.jump_to = self
                    .page_tops(self.zoom)
                    .get(target)
                    .copied()
                    .map(|top| (top - PAGE_GAP).max(0.0));
            }
            ViewerAction::NextPage => {
                let target = (self.page_number() + 1).min(self.page_count().saturating_sub(1));
                self.current_page = target;
                self.jump_to = self.page_tops(self.zoom).get(target).copied();
            }
            ViewerAction::LastPage => {
                let target = self.page_count().saturating_sub(1);
                self.current_page = target;
                self.jump_to = self.page_tops(self.zoom).get(target).copied();
            }
            ViewerAction::PageUp => {
                self.jump_to = Some((self.offset_y - self.viewport_height.max(100.0) * 0.9).max(0.0));
            }
            ViewerAction::PageDown => {
                self.jump_to = Some(self.offset_y + self.viewport_height.max(100.0) * 0.9);
            }
            ViewerAction::OpenDialog => {}
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) -> Vec<ViewerAction> {
        let mut actions = Vec::new();
        let count = self.page_count();

        if ui.button("◀").clicked() {
            actions.push(ViewerAction::PrevPage);
        }
        ui.label(format!("{} / {}", self.page_number() + 1, count));
        if ui.button("▶").clicked() {
            actions.push(ViewerAction::NextPage);
        }
        ui.separator();
        if ui.button("−").clicked() {
            actions.push(ViewerAction::ZoomOut);
        }
        ui.label(format!("{:.0}%", self.zoom * 100.0));
        if ui.button("+").clicked() {
            actions.push(ViewerAction::ZoomIn);
        }
        if ui.button("Fit width").clicked() {
            actions.push(ViewerAction::ZoomFit);
        }
        actions
    }

    fn title(&self) -> &str {
        &self.label
    }
}

impl Drop for PdfViewer {
    fn drop(&mut self) {
        // Invalidate in-flight work; dropping our sender (this struct owns it)
        // closes the channel so the worker thread exits after its current job.
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.worker.take();
    }
}

#[derive(Clone, Copy)]
enum Nav {
    First,
    Last,
    PageUp,
    PageDown,
}
