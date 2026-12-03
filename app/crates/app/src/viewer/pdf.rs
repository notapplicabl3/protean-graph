//! A PDF's pages through CoreGraphics: the bytes become a `CGPDFDocument`, and one page at a
//! time draws into a bitmap context over a white ground, which gives straight RGBA rows, top
//! row first. This is the one module with `unsafe` in the app: each block says why it is sound.
//!
//! A `Pdf` is made and used on one thread (the document's render thread); nothing here touches
//! the main thread.

use objc2_core_foundation::{CFData, CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGDataProvider, CGImageAlphaInfo,
    CGInterpolationQuality, CGPDFBox, CGPDFDocument, CGPDFPage, kCGColorSpaceSRGB,
};
use std::f64::consts::FRAC_PI_2;

/// Why a PDF does not open, in words a reader shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PdfError {
    /// The bytes do not parse as a PDF, or the PDF has no pages.
    Broken,
    /// The PDF asks for a password.
    Locked,
}

impl PdfError {
    /// One line for the reader, with the document's name.
    pub fn words(&self, name: &str) -> String {
        match self {
            PdfError::Broken => format!("{name} starts as a PDF, but its body does not open."),
            PdfError::Locked => {
                format!("{name} is a locked PDF. This viewer does not open a locked PDF.")
            }
        }
    }
}

/// An open PDF.
pub struct Pdf {
    doc: CFRetained<CGPDFDocument>,
    pages: usize,
}

/// One page's size as it shows, in PDF points (the crop box, turned by the page's rotation).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageSize {
    pub width: f32,
    pub height: f32,
}

impl Pdf {
    /// Opens `bytes`. A PDF that needs a password, or that does not parse, gives the reason.
    pub fn open(bytes: &[u8]) -> Result<Pdf, PdfError> {
        let data = CFData::from_bytes(bytes);
        let provider = CGDataProvider::with_cf_data(Some(&data)).ok_or(PdfError::Broken)?;
        let doc = CGPDFDocument::with_provider(Some(&provider)).ok_or(PdfError::Broken)?;
        if !CGPDFDocument::is_unlocked(Some(&doc)) {
            // A PDF with only an owner password opens with the empty user password.
            let empty = std::ptr::NonNull::new(c"".as_ptr().cast_mut()).ok_or(PdfError::Locked)?;
            // SAFETY: `empty` points at a static NUL-terminated C string that CoreGraphics only reads.
            let opened = unsafe { CGPDFDocument::unlock_with_password(Some(&doc), empty) };
            if !opened {
                return Err(PdfError::Locked);
            }
        }
        let pages = CGPDFDocument::number_of_pages(Some(&doc));
        if pages == 0 {
            return Err(PdfError::Broken);
        }
        Ok(Pdf { doc, pages })
    }

    pub fn page_count(&self) -> usize {
        self.pages
    }

    fn page(&self, index: usize) -> Option<CFRetained<CGPDFPage>> {
        // CoreGraphics numbers pages from 1.
        CGPDFDocument::page(Some(&self.doc), index + 1)
    }

    /// The size of page `index` (from 0) as it shows; `None` past the last page.
    pub fn page_size(&self, index: usize) -> Option<PageSize> {
        let page = self.page(index)?;
        let crop = CGPDFPage::box_rect(Some(&page), CGPDFBox::CropBox);
        let (w, h) = (crop.size.width.abs() as f32, crop.size.height.abs() as f32);
        Some(if quarter_turns(&page) % 2 == 1 {
            PageSize {
                width: h,
                height: w,
            }
        } else {
            PageSize {
                width: w,
                height: h,
            }
        })
    }

    /// Page `index` drawn into `width` × `height` pixels over white: straight sRGB RGBA, top row
    /// first. `None` past the last page, for a size of zero, or when CoreGraphics makes no
    /// context.
    pub fn render(&self, index: usize, width: u32, height: u32) -> Option<Vec<u8>> {
        let page = self.page(index)?;
        if width == 0 || height == 0 {
            return None;
        }
        let (w, h) = (width as usize, height as usize);
        let stride = w.checked_mul(4)?;
        let mut rgba = vec![0u8; stride.checked_mul(h)?];
        // SAFETY: reading an immutable extern static that CoreGraphics defines.
        let name = unsafe { kCGColorSpaceSRGB };
        let space = CGColorSpace::with_name(Some(name))?;
        // SAFETY: `rgba` holds `stride * h` bytes and is left alone until `context` is dropped.
        let context = unsafe {
            CGBitmapContextCreate(
                rgba.as_mut_ptr().cast(),
                w,
                h,
                8,
                stride,
                Some(&space),
                CGImageAlphaInfo::PremultipliedLast.0,
            )
        }?;
        draw(&context, &page, w as f64, h as f64);
        drop(context);
        // The ground is opaque, so the premultiplied rows are the straight rows.
        Some(rgba)
    }
}

/// The page's rotation in quarter turns clockwise: 0 to 3.
fn quarter_turns(page: &CGPDFPage) -> i32 {
    let degrees = CGPDFPage::rotation_angle(Some(page));
    (degrees.rem_euclid(360) / 90).rem_euclid(4)
}

/// Draws `page` to fill a `w` × `h` context, turned by its rotation.
fn draw(context: &CGContext, page: &CGPDFPage, w: f64, h: f64) {
    let c = Some(context);
    let all = CGRect {
        origin: CGPoint { x: 0.0, y: 0.0 },
        size: CGSize {
            width: w,
            height: h,
        },
    };
    CGContext::set_rgb_fill_color(c, 1.0, 1.0, 1.0, 1.0);
    CGContext::fill_rect(c, all);
    CGContext::set_interpolation_quality(c, CGInterpolationQuality::High);
    let crop = CGPDFPage::box_rect(Some(page), CGPDFBox::CropBox);
    let (bw, bh) = (crop.size.width.abs(), crop.size.height.abs());
    if bw <= 0.0 || bh <= 0.0 {
        return;
    }
    let turns = quarter_turns(page);
    // The page's own width as it shows sets the scale; the caller sized the height to match.
    let scale = if turns % 2 == 1 { w / bh } else { w / bw };
    // A point p of the page lands at shift + R(-90° × turns) · scale · (p - origin).
    let (shift_x, shift_y) = match turns {
        1 => (0.0, scale * bw),
        2 => (scale * bw, scale * bh),
        3 => (scale * bh, 0.0),
        _ => (0.0, 0.0),
    };
    CGContext::clip_to_rect(c, all);
    CGContext::translate_ctm(c, shift_x, shift_y);
    CGContext::rotate_ctm(c, -FRAC_PI_2 * f64::from(turns));
    CGContext::scale_ctm(c, scale, scale);
    CGContext::translate_ctm(c, -crop.origin.x, -crop.origin.y);
    CGContext::clip_to_rect(c, crop);
    CGContext::draw_pdf_page(c, Some(page));
}

#[cfg(test)]
#[path = "pdf_tests.rs"]
mod tests;
