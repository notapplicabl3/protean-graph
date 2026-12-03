//! Math, drawn. The library's math pass (`console::record::math`) finds
//! each formula; this module turns one into pixels, and `views::reply` places them. A formula on
//! its own line is laid out in the engine's display style; one inside a line of text in its text
//! style (`Style::Text`), as KaTeX sets `\( … \)`, with its baseline for the line.
//!
//! The engine is RaTeX 0.1.15: it parses and lays out a formula and writes it as SVG, each glyph a
//! path from the KaTeX faces (`fonts`). `resvg` turns the SVG into pixels at the screen's scale
//! and in the theme's ink, which the view draws through Rune's image path. A raster over 1,024
//! pixels a side is cut into tiles as the PDF reader cuts a page (`viewer::pages`): Rune gives
//! such an image an atlas page of its own on each frame that it comes on screen. A formula is kept
//! by its source, its size, the theme and the scale, so a scroll or a new delta of a stream never
//! lays out a closed formula again.
//!
//! A formula that the engine refuses, that would need a font other than the KaTeX faces, or that
//! is too large is `Refused`, and the view shows its source. Nothing here panics on any input: a
//! panic in the engine is caught and refuses the formula.

mod fonts;

use crate::theme;
use crate::viewer::pages::{cut, tile_rects};
use ratex_font::FontId;
use ratex_layout::LayoutOptions;
use ratex_svg::SvgOptions;
use ratex_types::display_item::{DisplayItem, DisplayList};
use ratex_types::math_style::MathStyle;
use rune::{Image, ImageCache, InlineImage, Pixels};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// Rune gives an image wider or taller than this, in pixels, an atlas page of its own.
pub const ATLAS_SIDE: u32 = 1_024;
/// The clear margin around a formula, in points, so the edge of a glyph is never cut.
const PAD: f64 = 1.0;
/// The margin around a formula in a line of text. It is part of the height that the line must
/// hold, so it is small: with it, a common formula keeps the height of a reply's line.
const INLINE_PAD: f64 = 0.4;
/// The longest source that the engine reads, in bytes.
const MAX_SOURCE: usize = 8 * 1024;
/// The widest or tallest raster, in pixels, and the largest (16 MiB of RGBA).
const MAX_SIDE: u32 = 8_192;
const MAX_AREA: u64 = 4 * 1024 * 1024;
/// The cache's bounds: drawn formulas, and the bytes of their pixels.
const CACHE_ENTRIES: usize = 512;
const CACHE_BYTES: usize = 64 * 1024 * 1024;

/// How the engine sets a formula.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    /// In a row of its own: `\[ … \]`, `$$ … $$`.
    Display,
    /// Inside a line of text: `\( … \)`, `$ … $`. Sums and fractions are smaller, and the limits
    /// of a sum sit at its side.
    Text,
}

impl Style {
    /// The clear margin around a formula of this style, in points.
    fn pad(self) -> f64 {
        match self {
            Style::Display => PAD,
            Style::Text => INLINE_PAD,
        }
    }

    fn engine(self) -> MathStyle {
        match self {
            Style::Display => MathStyle::Display,
            Style::Text => MathStyle::Text,
        }
    }
}

/// One tile of a formula's raster.
pub struct Tile {
    /// Its place on the formula as fractions of the formula's width and height: `[x, y, w, h]`.
    pub place: [f32; 4],
    /// Its size in pixels.
    pub size: [u32; 2],
    pub pixels: Pixels,
}

/// A formula as set math.
pub struct Formula {
    /// Its size in points, as it shows: its raster at the scale it was drawn for.
    pub width: f32,
    pub height: f32,
    /// Its baseline, in points from the top (for a formula in a line, leg C4).
    pub baseline: f32,
    /// The raster's size in pixels.
    pub size: [u32; 2],
    /// One tile when the raster fits Rune's shared atlas pages, else tiles of at most 720 by 256.
    pub tiles: Vec<Tile>,
}

impl Formula {
    /// The picture that a line of text holds: the raster, its size in points, and its baseline
    /// from its top. `None` for a raster in tiles, which a line cannot hold.
    pub fn in_line(&self) -> Option<InlineImage> {
        let [one] = &self.tiles[..] else {
            return None;
        };
        Some(InlineImage::new(one.pixels.clone(), self.width, self.height).baseline(self.baseline))
    }
}

/// What the engine made of a formula.
pub enum Drawn {
    Set(Formula),
    /// The engine refused it, and why: the view shows the formula's source.
    Refused(String),
}

impl Drawn {
    fn bytes(&self) -> usize {
        match self {
            Drawn::Set(f) => f.size[0] as usize * f.size[1] as usize * 4,
            Drawn::Refused(why) => why.len(),
        }
    }
}

/// A formula's ink: straight sRGB, and its opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    pub rgb: [u8; 3],
    pub alpha: f32,
}

impl Ink {
    /// The ink of a theme colour.
    pub fn of(color: rune::Color) -> Ink {
        let [r, g, b, _] = color.alpha(1.0).premul_srgb(1.0);
        Ink {
            rgb: [r, g, b].map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8),
            alpha: color.a.clamp(0.0, 1.0),
        }
    }
}

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
    /// The window's scale, which the view sets on each run (`views::view`).
    static SCALE: Cell<f32> = const { Cell::new(2.0) };
    /// One clear pixel, decoded: the kit draws an image's frame only for an image that has its
    /// picture, so each display formula gives the kit this one, and the frame draws the formula.
    static HOLDER: (ImageCache, Image) = {
        let cache = ImageCache::new(Arc::new(|| {}));
        let image = cache.rgba(1, 1, vec![0; 4]);
        let _ = image.wait();
        (cache, image)
    };
}

/// The picture that the kit takes for a display formula: one clear pixel, ready.
pub fn placeholder() -> Image {
    HOLDER.with(|(_, image)| image.clone())
}

/// The device pixels for each point that formulas are drawn for: the window's scale.
pub fn set_scale(scale: f32) {
    if scale.is_finite() && scale > 0.0 {
        SCALE.set(scale);
    }
}

pub fn scale() -> f32 {
    SCALE.get()
}

/// The display formula `source` at `size` points to the em, in the ink of the theme (`dark`),
/// at the window's scale: from the cache, or drawn now and kept.
pub fn drawn(source: &str, size: f32, dark: bool) -> Rc<Drawn> {
    drawn_as(Style::Display, source, size, dark)
}

/// The inline formula `source`, in the engine's text style, as `drawn` gives a display formula.
/// The same source on its own line and inside a line are two rasters.
pub fn drawn_inline(source: &str, size: f32, dark: bool) -> Rc<Drawn> {
    drawn_as(Style::Text, source, size, dark)
}

fn drawn_as(style: Style, source: &str, size: f32, dark: bool) -> Rc<Drawn> {
    let scale = scale();
    let key = Key {
        source: source.to_string(),
        style,
        size: size.to_bits(),
        dark,
        scale: scale.to_bits(),
    };
    if let Some(hit) = CACHE.with_borrow_mut(|c| c.get(&key)) {
        return hit;
    }
    let ink = Ink::of(theme::tokens(dark).ink);
    let made = Rc::new(draw_as(style, source, size, ink, scale));
    CACHE.with_borrow_mut(|c| c.put(key, made.clone()));
    made
}

/// The display formula `source`, drawn now, with no cache.
pub fn draw(source: &str, size: f32, ink: Ink, scale: f32) -> Drawn {
    draw_as(Style::Display, source, size, ink, scale)
}

/// The formula `source` in `style`, drawn now, with no cache.
pub fn draw_as(style: Style, source: &str, size: f32, ink: Ink, scale: f32) -> Drawn {
    let set = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        set(style, source, size, ink, scale)
    }));
    match set {
        Ok(Ok(formula)) => Drawn::Set(formula),
        Ok(Err(why)) => Drawn::Refused(why),
        Err(_) => Drawn::Refused("the engine stopped on this formula".to_string()),
    }
}

fn set(style: Style, source: &str, size: f32, ink: Ink, scale: f32) -> Result<Formula, String> {
    let raster = rasterize_as(style, source, size, ink, scale)?;
    let [w, h] = raster.size;
    Ok(Formula {
        width: w as f32 / scale,
        height: h as f32 / scale,
        baseline: raster.baseline,
        size: raster.size,
        tiles: tiles(raster.rgba, w, h),
    })
}

/// A formula's raster before it is cut: straight RGBA, its size in pixels, its baseline in points
/// from the top.
struct Raster {
    rgba: Vec<u8>,
    size: [u32; 2],
    baseline: f32,
}

/// The display formula's raster (`rasterize_as`).
#[cfg(test)]
fn rasterize(source: &str, size: f32, ink: Ink, scale: f32) -> Result<Raster, String> {
    rasterize_as(Style::Display, source, size, ink, scale)
}

fn rasterize_as(
    style: Style,
    source: &str,
    size: f32,
    ink: Ink,
    scale: f32,
) -> Result<Raster, String> {
    if source.len() > MAX_SOURCE {
        return Err(format!("the source is over {MAX_SOURCE} bytes"));
    }
    if !(size.is_finite() && size > 0.0 && scale.is_finite() && scale > 0.0) {
        return Err("no size".to_string());
    }
    let list = layout(style, source, ink)?;
    katex_only(&list)?;
    let em = f64::from(size);
    let pad = style.pad();
    let font_dir = fonts::folder()?.to_string();
    let svg = ratex_svg::render_to_svg(
        &list,
        &SvgOptions {
            font_size: em,
            padding: pad,
            stroke_width: 1.5 * em / 40.0,
            embed_glyphs: true,
            font_dir,
        },
    );
    // A glyph that the faces could not give is text in the SVG, which draws nothing here.
    if svg.contains("<text") {
        return Err("a glyph has no outline".to_string());
    }
    let (vb_w, vb_h) = (
        list.width * em + 2.0 * pad,
        (list.height + list.depth) * em + 2.0 * pad,
    );
    if !(vb_w.is_finite() && vb_h.is_finite()) {
        return Err("no size".to_string());
    }
    let side = |points: f64| (points * f64::from(scale)).ceil().max(1.0);
    let (w, h) = (side(vb_w), side(vb_h));
    if w > f64::from(MAX_SIDE) || h > f64::from(MAX_SIDE) || w * h > MAX_AREA as f64 {
        return Err(format!("the formula is too large: {w} by {h} pixels"));
    }
    let size = [w as u32, h as u32];
    Ok(Raster {
        rgba: raster(&svg, vb_w as f32, size, scale, ink)?,
        size,
        baseline: (pad + list.height * em) as f32,
    })
}

/// Parses and lays out `source` in `style` in `ink`, at full opacity: the opacity is the
/// raster's, so two shapes that overlap never show darker.
fn layout(style: Style, source: &str, ink: Ink) -> Result<DisplayList, String> {
    let ast = ratex_parser::parser::parse(source).map_err(|e| e.to_string())?;
    let [r, g, b] = ink.rgb.map(|c| f32::from(c) / 255.0);
    let options = LayoutOptions::default()
        .with_style(style.engine())
        .with_color(ratex_types::color::Color { r, g, b, a: 1.0 });
    let laid = ratex_layout::layout(&ast, &options);
    ratex_layout::validate_layout(&laid)?;
    Ok(ratex_layout::to_display_list(&laid))
}

/// Refuses a formula with a glyph that the KaTeX faces do not hold: the engine would look for it
/// in the system's fonts, which math never reads.
fn katex_only(list: &DisplayList) -> Result<(), String> {
    for item in &list.items {
        let DisplayItem::GlyphPath {
            font, char_code, ..
        } = item
        else {
            continue;
        };
        let face = FontId::parse(font).filter(|id| fonts::KATEX.contains(id));
        let held = face.is_some_and(|id| ratex_font::get_char_metrics(id, *char_code).is_some());
        if !held {
            let glyph = char::from_u32(*char_code).unwrap_or(char::REPLACEMENT_CHARACTER);
            return Err(format!("the math fonts have no glyph {glyph:?} in {font}"));
        }
    }
    Ok(())
}

/// The SVG as straight-alpha RGBA of `size` pixels: the viewBox, `width` points wide, at `scale`
/// pixels a point, in the ink's opacity.
fn raster(svg: &str, width: f32, size: [u32; 2], scale: f32, ink: Ink) -> Result<Vec<u8>, String> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).map_err(|e| e.to_string())?;
    let mut pixmap =
        resvg::tiny_skia::Pixmap::new(size[0], size[1]).ok_or("no room for the formula")?;
    // usvg reads the SVG's `pt` size at 96 dots an inch; this maps the viewBox to the scale.
    let s = width * scale / tree.size().width();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(s, s),
        &mut pixmap.as_mut(),
    );
    let mut rgba = pixmap.take();
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = u32::from(px[3]);
        if a == 0 {
            continue;
        }
        for c in &mut px[..3] {
            *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
        }
        px[3] = (a as f32 * ink.alpha).round() as u8;
    }
    Ok(rgba)
}

/// The raster as tiles: whole when it fits Rune's shared atlas pages, else cut as a PDF page is.
fn tiles(rgba: Vec<u8>, width: u32, height: u32) -> Vec<Tile> {
    let whole = |rgba: Vec<u8>| {
        let pixels = Pixels::new();
        pixels.set(width, height, rgba);
        vec![Tile {
            place: [0.0, 0.0, 1.0, 1.0],
            size: [width, height],
            pixels,
        }]
    };
    if width <= ATLAS_SIDE && height <= ATLAS_SIDE {
        return whole(rgba);
    }
    let (w, h) = (width as f32, height as f32);
    tile_rects(width, height)
        .into_iter()
        .map(|rect| {
            let size = [rect[2] - rect[0], rect[3] - rect[1]];
            let pixels = Pixels::new();
            pixels.set(size[0], size[1], cut(&rgba, width, rect));
            Tile {
                place: [
                    rect[0] as f32 / w,
                    rect[1] as f32 / h,
                    size[0] as f32 / w,
                    size[1] as f32 / h,
                ],
                size,
                pixels,
            }
        })
        .collect()
}

/// What a drawn formula is kept by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    source: String,
    style: Style,
    size: u32,
    dark: bool,
    scale: u32,
}

/// The drawn formulas of this thread, bounded in entries and in the bytes of their pixels. When
/// one more passes a bound, the formula used least lately goes; it is drawn again when it shows.
#[derive(Default)]
struct Cache {
    entries: HashMap<Key, (Rc<Drawn>, u64)>,
    bytes: usize,
    clock: u64,
}

impl Cache {
    fn get(&mut self, key: &Key) -> Option<Rc<Drawn>> {
        self.clock += 1;
        let clock = self.clock;
        self.entries.get_mut(key).map(|(drawn, used)| {
            *used = clock;
            drawn.clone()
        })
    }

    fn put(&mut self, key: Key, drawn: Rc<Drawn>) {
        self.clock += 1;
        self.bytes += drawn.bytes();
        if let Some((old, _)) = self.entries.insert(key, (drawn, self.clock)) {
            self.bytes -= old.bytes();
        }
        while self.entries.len() > CACHE_ENTRIES || self.bytes > CACHE_BYTES {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, (_, used))| *used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some((gone, _)) = self.entries.remove(&oldest) {
                self.bytes -= gone.bytes();
            }
            if self.entries.len() <= 1 {
                break;
            }
        }
    }
}

#[cfg(test)]
#[path = "math_tests.rs"]
mod tests;
