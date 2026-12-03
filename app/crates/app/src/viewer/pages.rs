//! A PDF's pages as images. The document's own render thread opens the PDF, lands the page
//! sizes at once (so the reader lays out every page as a quiet placeholder of its size), then
//! draws the first `EAGER` pages in order. A later page draws when the reader asks for it, as it
//! comes on screen. Each page's image is cut into tiles, each one `rune::Pixels`, so a page that
//! lands redraws the windows that show it without a view run.
//!
//! The tiles keep a scroll smooth. Rune gives an image over 1,024 pixels a side an atlas page and
//! a texture of its own, frees them when the image leaves the screen, and makes them again when
//! it comes back: one 1,440-pixel page cost 6 to 10 ms of the main thread in the frame it came
//! on screen. A tile fits Rune's shared atlas pages, and only the tiles that come on screen are
//! sent.
//!
//! The thread holds the document weakly: when the last clone of the document goes, the request
//! channel closes and the thread ends.

use super::pdf::{PageSize, Pdf};
use super::{Body, Phase, ViewedDocument};
use console::document::DocumentKind;
use rune::Pixels;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Weak};

/// The pages drawn at once, before any is asked for.
pub const EAGER: usize = 3;
/// The drawn pages one document keeps, about 10 MB each. When one more is drawn, the page
/// farthest from it gives its bitmap back; it draws again when it comes on screen.
pub const KEPT_PAGES: usize = 12;
/// A page's bitmap is this many pixels wide: twice the widest reading column.
pub const BITMAP_WIDTH: u32 = 1_440;
/// The long side of a page's bitmap never passes this.
pub const BITMAP_MAX_SIDE: u32 = 4_096;
/// A tile is at most this wide and this tall, in pixels: two tiles of a 1,440-pixel page side by
/// side, each inside Rune's shared atlas pages of 1,024 pixels a side, each sent in one write of
/// at most 1 MiB (the largest staging buffer that Rune keeps for the next write).
pub const TILE_WIDTH: u32 = 720;
pub const TILE_HEIGHT: u32 = 256;

/// The pages of a PDF as the reader draws them.
pub(crate) struct Pages {
    slots: Arc<Slots>,
    /// Page requests for the render thread.
    wants: Sender<usize>,
}

/// What the render thread and the reader share: each page's size, tiles and drawn flag.
struct Slots {
    sizes: Vec<PageSize>,
    tiles: Vec<Vec<Tile>>,
    drawn: Vec<AtomicBool>,
}

/// One tile of a page's bitmap: where it sits, and its image.
pub(crate) struct Tile {
    /// Its rectangle in the page's bitmap, in pixels: `[x0, y0, x1, y1]`.
    pub rect: [u32; 4],
    /// Its place on the page as fractions of the page's width and height: `[x, y, w, h]`.
    pub place: [f32; 4],
    pub pixels: Pixels,
}

impl Pages {
    pub fn count(&self) -> usize {
        self.slots.sizes.len()
    }

    /// Page `index`'s size in points, as it shows.
    pub fn size(&self, index: usize) -> PageSize {
        self.slots.sizes[index]
    }

    /// Page `index`'s tiles, row by row.
    pub fn tiles(&self, index: usize) -> &[Tile] {
        &self.slots.tiles[index]
    }

    pub fn is_drawn(&self, index: usize) -> bool {
        self.slots
            .drawn
            .get(index)
            .is_some_and(|d| d.load(Ordering::Acquire))
    }

    /// True once the pages drawn at once are drawn.
    pub fn first_drawn(&self) -> bool {
        (0..self.count().min(EAGER)).all(|i| self.is_drawn(i))
    }

    /// The widest page, in points.
    pub fn widest(&self) -> f32 {
        self.slots.sizes.iter().map(|s| s.width).fold(1.0, f32::max)
    }

    /// Asks for page `index` when it is not drawn. A closed thread drops the request.
    pub fn want(&self, index: usize) {
        if index < self.count() && !self.is_drawn(index) {
            let _ = self.wants.send(index);
        }
    }
}

/// The bitmap's size for a page of `size` points: `BITMAP_WIDTH` wide at the page's shape, the
/// long side at most `BITMAP_MAX_SIDE`, each side at least one pixel.
pub fn bitmap_size(size: PageSize) -> (u32, u32) {
    let (w, h) = (size.width.max(1.0), size.height.max(1.0));
    let mut width = BITMAP_WIDTH as f32;
    let mut height = width * h / w;
    let long = width.max(height);
    if long > BITMAP_MAX_SIDE as f32 {
        let shrink = BITMAP_MAX_SIDE as f32 / long;
        width *= shrink;
        height *= shrink;
    }
    (
        (width.round() as u32).clamp(1, BITMAP_MAX_SIDE),
        (height.round() as u32).clamp(1, BITMAP_MAX_SIDE),
    )
}

/// The tiles of a bitmap of `width` × `height` pixels, row by row: `[x0, y0, x1, y1]` each. The
/// bitmap splits into equal columns of at most `TILE_WIDTH` and equal rows of at most
/// `TILE_HEIGHT`; the tiles cover it once.
pub fn tile_rects(width: u32, height: u32) -> Vec<[u32; 4]> {
    let (width, height) = (width.max(1), height.max(1));
    let (cols, rows) = (width.div_ceil(TILE_WIDTH), height.div_ceil(TILE_HEIGHT));
    let edge = |length: u32, parts: u32, k: u32| length * k / parts;
    (0..rows)
        .flat_map(|r| {
            (0..cols).map(move |c| {
                [
                    edge(width, cols, c),
                    edge(height, rows, r),
                    edge(width, cols, c + 1),
                    edge(height, rows, r + 1),
                ]
            })
        })
        .collect()
}

/// The empty tiles of a page of `size` points, before it is drawn.
fn tiles_for(size: PageSize) -> Vec<Tile> {
    let (width, height) = bitmap_size(size);
    let (w, h) = (width as f32, height as f32);
    tile_rects(width, height)
        .into_iter()
        .map(|rect| Tile {
            rect,
            place: [
                rect[0] as f32 / w,
                rect[1] as f32 / h,
                (rect[2] - rect[0]) as f32 / w,
                (rect[3] - rect[1]) as f32 / h,
            ],
            pixels: Pixels::new(),
        })
        .collect()
}

/// The rows of `rect` from `rgba`, a bitmap `width` pixels wide.
pub(crate) fn cut(rgba: &[u8], width: u32, rect: [u32; 4]) -> Vec<u8> {
    let (row, x0, x1) = (
        width as usize * 4,
        rect[0] as usize * 4,
        rect[2] as usize * 4,
    );
    let mut out = Vec::with_capacity((x1 - x0) * (rect[3] - rect[1]) as usize);
    for y in rect[1] as usize..rect[3] as usize {
        out.extend_from_slice(&rgba[y * row + x0..y * row + x1]);
    }
    out
}

/// Opens `bytes` as a PDF on this thread (the document's render thread), lands its pages, and
/// draws them until the document goes.
pub(crate) fn run(doc: ViewedDocument, bytes: &[u8]) {
    let pdf = match Pdf::open(bytes) {
        Ok(pdf) => pdf,
        Err(why) => {
            doc.land(Phase::Failed {
                kind: Some(DocumentKind::Pdf),
                words: why.words(&doc.title),
            });
            return;
        }
    };
    let sizes: Vec<PageSize> = (0..pdf.page_count())
        .map(|i| {
            pdf.page_size(i).unwrap_or(PageSize {
                width: 612.0,
                height: 792.0,
            })
        })
        .collect();
    let slots = Arc::new(Slots {
        tiles: sizes.iter().map(|&size| tiles_for(size)).collect(),
        drawn: sizes.iter().map(|_| AtomicBool::new(false)).collect(),
        sizes,
    });
    let (wants, asked) = channel::<usize>();
    let shared = Arc::downgrade(&doc.shared);
    doc.land(Phase::Ready {
        kind: DocumentKind::Pdf,
        body: Arc::new(Body::Pdf(Pages {
            slots: slots.clone(),
            wants,
        })),
    });
    // From here the thread keeps the document only weakly.
    drop(doc);
    for index in 0..slots.sizes.len().min(EAGER) {
        if shared.strong_count() == 0 {
            return;
        }
        draw(&pdf, &slots, index, &shared);
    }
    while let Ok(index) = asked.recv() {
        draw(&pdf, &slots, index, &shared);
    }
}

/// Draws page `index` once into its tiles and tells a waiting scene.
fn draw(pdf: &Pdf, slots: &Slots, index: usize, shared: &Weak<super::Shared>) {
    let Some(flag) = slots.drawn.get(index) else {
        return;
    };
    if flag.load(Ordering::Acquire) {
        return;
    }
    let (width, height) = bitmap_size(slots.sizes[index]);
    if let Some(rgba) = pdf.render(index, width, height) {
        for tile in &slots.tiles[index] {
            let [x0, y0, x1, y1] = tile.rect;
            tile.pixels
                .set(x1 - x0, y1 - y0, cut(&rgba, width, tile.rect));
        }
    }
    flag.store(true, Ordering::Release);
    release_far_pages(slots, index);
    if let Some(shared) = shared.upgrade() {
        let _held = shared.phase.lock();
        shared.changed.notify_all();
    }
}

/// Keeps at most `KEPT_PAGES` drawn pages: while there are more, the drawn page farthest from
/// `near` (the page just drawn, so the one on screen) gives its bitmap back.
fn release_far_pages(slots: &Slots, near: usize) {
    loop {
        let drawn: Vec<usize> = (0..slots.drawn.len())
            .filter(|&i| slots.drawn[i].load(Ordering::Acquire))
            .collect();
        if drawn.len() <= KEPT_PAGES {
            return;
        }
        let Some(&far) = drawn.iter().max_by_key(|&&i| i.abs_diff(near)) else {
            return;
        };
        slots.drawn[far].store(false, Ordering::Release);
        // One clear pixel takes each tile's place and frees it.
        for tile in &slots.tiles[far] {
            tile.pixels.set(1, 1, vec![0; 4]);
        }
    }
}

#[cfg(test)]
#[path = "pages_tests.rs"]
mod tests;
