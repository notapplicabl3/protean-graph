//! The Protean brand in the window: the mark (eight lobes, the star cut from the centre, the
//! slit between the halves, the blue to purple gradient) and where the wordmark sits. The mark
//! is the Swift app's own drawing, `assets/brand/protean-mark.svg`, rasterised once at launch.

use rune::{El, Image, ImageCache, Waker, el};

/// The mark as the Swift app's design record draws it.
const MARK_SVG: &[u8] = include_bytes!("../assets/brand/protean-mark.svg");
/// The largest size the mark shows at, in points: Home's greeting.
pub const MARK_SIZE: f32 = 34.0;
/// The device pixels per point the mark is rasterised for.
const SCALE: f32 = 2.0;

/// The images the window draws. They exist once `load` ran: a window has them, and a test
/// that builds the state alone does not.
pub struct Brand {
    /// Kept so the decoded image lives as long as the window.
    _cache: ImageCache,
    mark: Image,
    /// The mark in one ink, white and black: the still face of the run indicator.
    plain: [Image; 2],
}

impl Brand {
    /// Decodes the mark. `waker` wakes the window when an image lands.
    pub fn load(waker: Waker) -> Brand {
        let cache = ImageCache::new(waker);
        let mark = cache.svg(MARK_SVG, MARK_SIZE, SCALE);
        // The mark is small; waiting makes the first frame and each headless scene show it.
        let _ = mark.wait();
        let plain = ["#ffffff", "#000000"].map(|ink| {
            let image = cache.svg(plain_svg(ink).as_bytes(), MARK_SIZE, SCALE);
            let _ = image.wait();
            image
        });
        Brand {
            _cache: cache,
            mark,
            plain,
        }
    }

    /// The mark at `size` points, or nothing when its image did not decode.
    pub fn mark(&self, size: f32) -> Option<El> {
        self.mark.is_ready().then(|| {
            el().key("mark")
                .size(size, size)
                .pixels(self.mark.pixels())
                .a11y_hidden()
        })
    }

    /// The mark at `size` points in one ink, white on a dark window and black on a light one.
    /// The caller sets the ink's opacity. Nothing when its image did not decode.
    pub fn plain(&self, size: f32, dark: bool) -> Option<El> {
        let image = &self.plain[usize::from(!dark)];
        image.is_ready().then(|| {
            el().key("mark-plain")
                .size(size, size)
                .pixels(image.pixels())
                .a11y_hidden()
        })
    }
}

/// The mark's drawing with `ink` in place of its gradient.
fn plain_svg(ink: &str) -> String {
    String::from_utf8_lossy(MARK_SVG).replace("url(#final)", ink)
}
