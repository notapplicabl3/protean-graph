use super::*;

const THREE: &[u8] = include_bytes!("../../fixtures/viewer/three-pages.pdf");
const LOCKED: &[u8] = include_bytes!("../../fixtures/viewer/locked.pdf");

/// The share of pixels in `rgba` whose colour is far from white.
fn ink(rgba: &[u8]) -> f32 {
    let (pixels, _) = rgba.as_chunks::<4>();
    let dark = pixels
        .iter()
        .filter(|p| p[0] < 200 || p[1] < 200 || p[2] < 200)
        .count();
    dark as f32 / (rgba.len() / 4) as f32
}

#[test]
fn a_fixture_pdf_gives_its_pages_and_their_sizes() {
    let pdf = Pdf::open(THREE).expect("the fixture opens");
    assert_eq!(pdf.page_count(), 3);
    for i in 0..3 {
        assert_eq!(
            pdf.page_size(i),
            Some(PageSize {
                width: 612.0,
                height: 792.0
            })
        );
    }
    assert_eq!(pdf.page_size(3), None);
}

#[test]
fn a_page_draws_into_the_bitmap_with_its_top_row_first() {
    let pdf = Pdf::open(THREE).expect("the fixture opens");
    let (w, h) = (612u32, 792u32);
    let rgba = pdf.render(0, w, h).expect("page one draws");
    assert_eq!(rgba.len(), (w * h * 4) as usize);
    // Every pixel is opaque: the ground is white.
    assert!(rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    let row = (w * 4) as usize;
    // The fixture's dark band is the top 80 points; its foot line is near the bottom.
    let top = &rgba[..row * 40];
    let middle = &rgba[row * 200..row * 240];
    assert!(ink(top) > 0.9, "the top rows hold the dark band");
    assert!(ink(middle) < 0.05, "the rows under the text are white");
    assert!(ink(&rgba) > 0.1, "the page is not blank");
    // Past the last page, and at no size, nothing draws.
    assert_eq!(pdf.render(3, w, h), None);
    assert_eq!(pdf.render(0, 0, h), None);
}

#[test]
fn a_locked_or_broken_pdf_gives_its_reason_and_no_panic() {
    assert_eq!(Pdf::open(LOCKED).err(), Some(PdfError::Locked));
    for broken in [
        &b"%PDF-1.4\nnot a body at all"[..],
        &b"%PDF-"[..],
        &b""[..],
        &THREE[..THREE.len() / 3],
    ] {
        assert_eq!(Pdf::open(broken).err(), Some(PdfError::Broken));
    }
    assert_eq!(
        PdfError::Locked.words("locked.pdf"),
        "locked.pdf is a locked PDF. This viewer does not open a locked PDF."
    );
    assert_eq!(
        PdfError::Broken.words("a.pdf"),
        "a.pdf starts as a PDF, but its body does not open."
    );
}
