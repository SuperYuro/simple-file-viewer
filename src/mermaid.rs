//! Mermaid diagram support for the Markdown viewer.
//!
//! Strategy: fenced `mermaid` code blocks are rewritten into image links with
//! a custom `mermaid://` URI scheme (the diagram source travels base64-encoded
//! inside the URI), and a [`TextureLoader`] registered on the context turns
//! those URIs back into rasterized diagrams at draw time:
//!
//! ```text
//! ```mermaid ─▶ ![](mermaid://l/<base64>.mermaid) ─▶ mermaid-rs-renderer (SVG)
//!                                                   └─▶ resvg (ColorImage)
//! ```
//!
//! The loader is a `TextureLoader` rather than an `ImageLoader` on purpose:
//! egui_commonmark installs `egui_extras`' image/bytes loaders on its first
//! render (after [`install`]) and `try_load_image` prefers the newest loader,
//! so those would intercept (and fail to resolve) our scheme first. A texture
//! loader is consulted by `try_load_texture` — the path `egui::Image` uses —
//! and `egui_extras` never registers one, so we always handle our scheme.
//!
//! Blocks that fail to render are left untouched, so broken diagrams still
//! show up as plain code. The theme marker in the URI (`l`ight / `d`ark) makes
//! egui's texture cache pick a fresh raster automatically when the app theme
//! changes, and `Theme::dark()` gives diagrams an actual dark palette.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use egui::load::{
    LoadError, SizeHint, SizedTexture, TextureLoadResult, TextureLoader, TexturePoll,
};
use egui::{ColorImage, Context, TextureHandle, TextureOptions, Vec2};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

/// URI scheme handled by [`MermaidTextureLoader`].
const SCHEME: &str = "mermaid://";

/// Longest raster edge (in texels); bigger diagrams are clamped to stay in
/// texture memory bounds.
const MAX_RASTER_EDGE: u32 = 4096;

/// A `mermaid` fenced code block that rendered successfully.
struct Diagram {
    /// Range of the whole fenced block in the original source.
    block: Range<usize>,
    /// Base64url-encoded diagram source (shared by both theme variants).
    encoded: String,
}

/// A Markdown document with its `mermaid` code blocks rewritten into
/// `mermaid://` image links, precomputed for both themes.
pub struct Preprocessed {
    light: String,
    dark: String,
}

impl Preprocessed {
    /// The rewritten document for the given theme.
    pub fn source(&self, dark_mode: bool) -> &str {
        if dark_mode {
            &self.dark
        } else {
            &self.light
        }
    }

    /// True when the document has no diagrams (the source is untouched).
    pub fn is_plain(&self) -> bool {
        self.light.is_empty() && self.dark.is_empty()
    }
}

/// Rewrite every successfully parseable `mermaid` fenced code block into an
/// image link. Invalid diagrams are kept verbatim (rendered as code).
pub fn preprocess(markdown: &str) -> Preprocessed {
    let diagrams = find_diagrams(markdown);
    let splice = |theme: char| {
        let mut out = String::with_capacity(markdown.len());
        let mut cursor = 0;
        for diagram in &diagrams {
            out.push_str(&markdown[cursor..diagram.block.start]);
            out.push_str(&format!(
                "\n![]({SCHEME}{theme}/{}.mermaid)\n",
                diagram.encoded
            ));
            cursor = diagram.block.end;
        }
        out.push_str(&markdown[cursor..]);
        out
    };

    if diagrams.is_empty() {
        Preprocessed {
            light: String::new(),
            dark: String::new(),
        }
    } else {
        Preprocessed {
            light: splice('l'),
            dark: splice('d'),
        }
    }
}

/// Collect the fenced `mermaid` blocks that the renderer can parse.
fn find_diagrams(markdown: &str) -> Vec<Diagram> {
    let parser = Parser::new_ext(markdown, Options::empty()).into_offset_iter();
    let mut diagrams = Vec::new();
    let mut iter = parser;

    while let Some((event, range)) = iter.next() {
        let Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) = &event else {
            continue;
        };
        if !is_mermaid_fence(info.as_ref()) {
            continue;
        }

        // Gather the block body up to the closing fence.
        let mut body = String::new();
        let mut block = range.clone();
        for (event, range) in iter.by_ref() {
            match event {
                Event::Text(text) => body.push_str(&text),
                Event::End(TagEnd::CodeBlock) => {
                    block.end = range.end;
                    break;
                }
                _ => {}
            }
        }

        // Only rewrite blocks the pure-Rust renderer can actually draw;
        // anything else falls back to the normal code-block rendering.
        if mermaid_rs_renderer::render(&body).is_ok() {
            diagrams.push(Diagram {
                block,
                encoded: URL_SAFE_NO_PAD.encode(&body),
            });
        }
    }

    diagrams
}

/// True when the fence info string starts with the `mermaid` language token
/// (e.g. `mermaid`, `mermaid title="x"`).
fn is_mermaid_fence(info: &str) -> bool {
    info.split([' ', ','])
        .next()
        .is_some_and(|lang| lang.eq_ignore_ascii_case("mermaid"))
}

fn is_mermaid_uri(uri: &str) -> bool {
    uri.starts_with(SCHEME)
}

/// Rasterizes `mermaid://<l|d>/<base64>.mermaid` URIs synchronously (~1ms per
/// diagram, then cached), so no async machinery is needed.
///
/// Implemented as a [`TextureLoader`] (not an `ImageLoader`): egui_commonmark
/// installs `egui_extras`' image/bytes loaders on its first render, i.e. *after*
/// [`install`], and `try_load_image` prefers the most recently added loader.
/// Those loaders can't resolve our scheme and error out before the request ever
/// reaches us. A `TextureLoader` is consulted by `try_load_texture` directly —
/// the path `egui::Image` actually uses — and `egui_extras` never registers one,
/// so we stay first in line for our scheme and defer everything else.
struct MermaidTextureLoader {
    cache: egui::mutex::Mutex<HashMap<(String, SizeHint), (TextureHandle, Vec2)>>,
    usvg_options: resvg::usvg::Options<'static>,
}

impl Default for MermaidTextureLoader {
    fn default() -> Self {
        let mut usvg_options = resvg::usvg::Options::default();
        // Mermaid diagrams draw their labels as real text; rasterizing them
        // requires access to the system fonts.
        usvg_options.fontdb_mut().load_system_fonts();
        Self {
            cache: Default::default(),
            usvg_options,
        }
    }
}

impl TextureLoader for MermaidTextureLoader {
    fn id(&self) -> &str {
        "simple-file-viewer::MermaidTextureLoader"
    }

    fn load(
        &self,
        ctx: &Context,
        uri: &str,
        texture_options: TextureOptions,
        size_hint: SizeHint,
    ) -> TextureLoadResult {
        if !is_mermaid_uri(uri) {
            return Err(LoadError::NotSupported);
        }

        let mut cache = self.cache.lock();
        if let Some((handle, size)) = cache.get(&(uri.to_owned(), size_hint)) {
            return Ok(TexturePoll::Ready {
                texture: SizedTexture::new(handle.id(), *size),
            });
        }

        let image = rasterize(uri, size_hint, ctx.pixels_per_point(), &self.usvg_options)
            .map_err(LoadError::Loading)?;
        let size = image.source_size();
        let handle = ctx.load_texture(uri, image, texture_options);
        cache.insert((uri.to_owned(), size_hint), (handle.clone(), size));
        Ok(TexturePoll::Ready {
            texture: SizedTexture::new(handle.id(), size),
        })
    }

    fn forget(&self, uri: &str) {
        self.cache.lock().retain(|(key, _), _| key != uri);
    }

    fn forget_all(&self) {
        self.cache.lock().clear();
    }

    fn byte_size(&self) -> usize {
        self.cache
            .lock()
            .values()
            .map(|(handle, _)| {
                let [width, height] = handle.resolution();
                width * height * 4
            })
            .sum()
    }
}

/// Render one diagram to an RGBA image sized from `size_hint`.
fn rasterize(
    uri: &str,
    size_hint: SizeHint,
    pixels_per_point: f32,
    usvg_options: &resvg::usvg::Options<'static>,
) -> Result<ColorImage, String> {
    use resvg::{tiny_skia::Pixmap, usvg::Transform};

    // URI shape: mermaid://<theme>/<base64>.mermaid
    let body = uri
        .strip_prefix(SCHEME)
        .and_then(|body| body.strip_suffix(".mermaid"))
        .ok_or_else(|| format!("malformed mermaid URI: {uri}"))?;
    let (theme, encoded) = body
        .split_once('/')
        .ok_or_else(|| format!("malformed mermaid URI: {uri}"))?;
    let source = URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|err| format!("bad base64 in mermaid URI: {err}"))?;

    let options = match theme {
        "d" => mermaid_rs_renderer::RenderOptions {
            theme: mermaid_rs_renderer::Theme::dark(),
            ..Default::default()
        },
        _ => mermaid_rs_renderer::RenderOptions::default(),
    };
    let svg = mermaid_rs_renderer::render_with_options(&String::from_utf8_lossy(&source), options)
        .map_err(|err| format!("mermaid render failed: {err}"))?;

    let tree = resvg::usvg::Tree::from_data(svg.as_bytes(), usvg_options)
        .map_err(|err| format!("SVG parse failed: {err}"))?;
    let source_size = Vec2::new(tree.size().width(), tree.size().height());
    if source_size.x <= 0.0 || source_size.y <= 0.0 {
        return Err("empty mermaid diagram".to_owned());
    }

    // Point size requested by egui, converted to texels via ppp, then
    // clamped to a sane texture budget.
    let mut points = match size_hint {
        SizeHint::Width(w) => source_size * (w as f32 / source_size.x),
        SizeHint::Height(h) => source_size * (h as f32 / source_size.y),
        SizeHint::Size {
            width,
            height,
            maintain_aspect_ratio: true,
        } => {
            let mut size = source_size;
            size *= width as f32 / source_size.x;
            if size.y > height as f32 {
                size *= height as f32 / size.y;
            }
            size
        }
        SizeHint::Size {
            width,
            height,
            maintain_aspect_ratio: false,
        } => Vec2::new(width as f32, height as f32),
        SizeHint::Scale(scale) => source_size * scale.into_inner(),
    };
    points *= pixels_per_point;
    let scale = (MAX_RASTER_EDGE as f32 / points.x.max(points.y)).min(1.0);
    let size = (points * scale).round();

    let (width, height) = (size.x.max(1.0) as u32, size.y.max(1.0) as u32);
    let mut pixmap = Pixmap::new(width, height)
        .ok_or_else(|| format!("failed to allocate {width}x{height} pixmap for mermaid diagram"))?;
    resvg::render(
        &tree,
        Transform::from_scale(width as f32 / source_size.x, height as f32 / source_size.y),
        &mut pixmap.as_mut(),
    );

    // The point size reported back to egui is the diagram's natural size, so
    // layout is stable no matter which resolution we rasterized at.
    Ok(
        ColorImage::from_rgba_premultiplied([width as usize, height as usize], pixmap.data())
            .with_source_size(source_size),
    )
}

/// Register [`MermaidTextureLoader`] on the context. Call once at startup.
pub fn install(ctx: &Context) {
    ctx.add_texture_loader(Arc::new(MermaidTextureLoader::default()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_valid_mermaid_blocks() {
        let markdown = "# Title\n\n```mermaid\nflowchart LR; A-->B\n```\n\ntext\n";
        let doc = preprocess(markdown);
        let rendered = doc.source(false);
        assert!(!doc.is_plain());
        assert!(rendered.contains("mermaid://l/"));
        assert!(!rendered.contains("```mermaid"));
        assert!(rendered.contains("# Title"));
        assert!(rendered.contains("text"));
    }

    #[test]
    fn keeps_broken_mermaid_as_code() {
        let markdown = "```mermaid\nnot a diagram at all ~~~ ???\n```\n";
        let doc = preprocess(markdown);
        assert!(doc.is_plain());
    }

    #[test]
    fn ignores_other_fenced_blocks() {
        let markdown = "```rust\nfn main() {}\n```\n";
        assert!(preprocess(markdown).is_plain());
    }

    #[test]
    fn rasterize_produces_nonempty_image() {
        let markdown = "```mermaid\nflowchart LR; A[Start]-->B[End]\n```\n";
        let doc = preprocess(markdown);
        let rendered = doc.source(false);
        let uri = rendered
            .split('(')
            .nth(1)
            .and_then(|tail| tail.split(')').next())
            .expect("mermaid uri in rewritten source");
        assert!(uri.starts_with(SCHEME));

        let options = resvg::usvg::Options::default();
        let image = rasterize(uri, SizeHint::Scale(1.0.into()), 1.0, &options).expect("rasterize");
        let size = image.resolution();
        assert!(size[0] > 10 && size[1] > 10);
        // A rendered diagram must contain opaque pixels (shapes/text).
        assert!(image.pixels().iter().any(|pixel| pixel.a() > 0));
    }

    #[test]
    fn theme_marker_changes_uri() {
        let markdown = "```mermaid\nflowchart LR; A-->B\n```\n";
        let doc = preprocess(markdown);
        assert!(doc.source(false).contains("mermaid://l/"));
        assert!(doc.source(true).contains("mermaid://d/"));
    }
}
