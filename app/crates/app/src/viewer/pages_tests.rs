use super::*;
use crate::viewer::Viewer;
use std::time::Duration;

const PDF: &[u8] = include_bytes!("../../fixtures/viewer/three-pages.pdf");

#[test]
fn a_page_bitmap_is_bounded() {
    let letter = PageSize {
        width: 612.0,
        height: 792.0,
    };
    assert_eq!(bitmap_size(letter), (1_440, 1_864));
    // A long page keeps its shape inside the long-side bound.
    let scroll = PageSize {
        width: 600.0,
        height: 6_000.0,
    };
    assert_eq!(bitmap_size(scroll), (410, 4_096));
    // A wide page is the width; a degenerate one is still a pixel.
    let wide = PageSize {
        width: 2_000.0,
        height: 100.0,
    };
    assert_eq!(bitmap_size(wide), (1_440, 72));
    let none = PageSize {
        width: 0.0,
        height: 0.0,
    };
    let (w, h) = bitmap_size(none);
    assert!(w >= 1 && h >= 1 && w <= BITMAP_MAX_SIDE && h <= BITMAP_MAX_SIDE);
}

#[test]
fn tiles_cover_the_bitmap_once_and_fit_the_shared_atlas() {
    for (w, h) in [
        (1_440, 1_864),
        (410, 4_096),
        (1_440, 72),
        (1, 1),
        (1_439, 1_865),
    ] {
        let tiles = tile_rects(w, h);
        let area: u64 = tiles
            .iter()
            .map(|r| u64::from(r[2] - r[0]) * u64::from(r[3] - r[1]))
            .sum();
        assert_eq!(
            area,
            u64::from(w) * u64::from(h),
            "{w} x {h} is covered once"
        );
        for r in &tiles {
            assert!(r[0] < r[2] && r[1] < r[3], "{w} x {h}: {r:?} is empty");
            assert!(r[2] - r[0] <= TILE_WIDTH && r[3] - r[1] <= TILE_HEIGHT);
        }
        // Neighbours share their edges: the last tile of each row ends at the bitmap's edge.
        assert!(tiles.iter().any(|r| r[2] == w && r[3] == h));
    }
    assert_eq!(tile_rects(1_440, 1_864)[1], [720, 0, 1_440, 233]);
    assert_eq!(tile_rects(410, 4_096).len(), 16);
}

#[test]
fn a_pdf_lands_its_page_count_and_draws_its_first_pages_at_the_bound() {
    let viewer = Viewer::new(Arc::new(|| {}));
    let doc = viewer.open("three-pages.pdf", "three-pages.pdf", Arc::from(PDF));
    assert!(doc.wait(Duration::from_secs(20)));
    let Phase::Ready { body, .. } = doc.phase() else {
        panic!("the PDF lands");
    };
    let Body::Pdf(pages) = &*body else {
        panic!("a PDF body");
    };
    assert_eq!(pages.count(), 3);
    assert!(pages.first_drawn());
    for i in 0..3 {
        assert!(pages.is_drawn(i));
        // A letter page's 1,440 × 1,864 bitmap is two columns of eight tiles.
        let sizes: Vec<(u32, u32)> = pages.tiles(i).iter().map(|t| t.pixels.size()).collect();
        assert_eq!(sizes, vec![(720, 233); 16], "page {i}");
    }
    assert_eq!(pages.widest(), 612.0);
    // Asking again for a drawn page, or past the last, changes nothing.
    pages.want(0);
    pages.want(9);
    assert_eq!(pages.count(), 3);
}
