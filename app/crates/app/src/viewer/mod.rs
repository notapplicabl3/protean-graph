//! The document viewer: one reader for a session's document or a local file, drawn in the
//! side panel's Documents tab and in the Document window (`window`). The library decides what
//! the bytes are (`console::document`); this module decodes and draws them.
//!
//! The interface below is fixed between two build legs. The session page calls `Viewer::open`,
//! keeps the `ViewedDocument` and a `ReaderState`, and draws `reader`. `window` shows the same
//! document in its own window.
//!
//! - `decode`: the bytes to a body, on a thread of the viewer's own, never the main thread.
//! - `pages`: a PDF's pages as images, the first ones first, on the document's render thread.
//! - `pdf`: CoreGraphics, the only foreign calls in the app.
//! - `reader` and `grid`: the reading surface for each kind, and its head.
//! - `window` and `scenes`: the Document window and its headless scenes.
//!
//! A document lands in phases: `Loading`, then `Ready` or `Failed`. Each landing wakes every
//! window that watches the document, and that window's `poll` asks `Viewer::take_landed` (or the
//! window's own watch) whether to run its view again.

mod decode;
mod grid;
pub(crate) mod pages;
mod pdf;
mod reader;
pub(crate) mod scenes;
pub mod window;

use console::document::{DocumentKind, Sheet, Text};
use rune::{El, Image, ImageCache, Waker};
use rune_kit::Kit;
use std::ops::Range;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The widest a reading column or a fitted page draws, in points.
pub const READING_WIDTH: f32 = 720.0;
/// The longest markdown, in bytes, that draws as markdown. A longer file shows as its source
/// text, which draws only the lines on screen. (The limit dates from when the kit built every
/// block of a file on each run of the view, about 26 ms for 1 MB; the reader now builds only
/// the sections near the screen.)
pub const MARKDOWN_LIMIT: usize = 512 * 1024;
/// What the reader says under a markdown file that is over `MARKDOWN_LIMIT`.
pub const MARKDOWN_AS_TEXT: &str = "This markdown file is long. It shows as text.";
/// The zoom's bounds and its step: each press multiplies or divides by the step.
pub const ZOOM_MIN: f32 = 0.25;
pub const ZOOM_MAX: f32 = 4.0;
pub const ZOOM_STEP: f32 = 1.25;

/// The service that turns bytes into a document a view can draw. It decodes and renders off
/// the main thread and wakes the window when a part lands. The state holds one, made in the
/// window's setup; a test that builds the state alone has none.
pub struct Viewer {
    cache: Arc<ImageCache>,
    watch: Watch,
}

impl Viewer {
    pub fn new(waker: Waker) -> Viewer {
        Viewer {
            cache: Arc::new(ImageCache::new(waker.clone())),
            watch: Watch::new(waker),
        }
    }

    /// The document for `bytes`. `path` names it (its extension helps to decide its kind) and
    /// `title` is what a head shows.
    pub fn open(&self, title: &str, path: &str, bytes: Arc<[u8]>) -> ViewedDocument {
        let doc = ViewedDocument::loading(title, path);
        doc.watch(&self.watch);
        decode::spawn(
            doc.clone(),
            self.cache.clone(),
            decode::Source::Bytes(bytes),
        );
        doc
    }

    /// The document for a local file. The file is read off the main thread.
    pub fn open_local(&self, path: &Path) -> ViewedDocument {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let doc = ViewedDocument::loading(&name, &path.to_string_lossy());
        doc.watch(&self.watch);
        decode::spawn(
            doc.clone(),
            self.cache.clone(),
            decode::Source::File(path.to_path_buf()),
        );
        doc
    }

    /// True once after a document that this viewer opened landed or failed: the window's `poll`
    /// returns it, so the view runs again with the new content.
    pub fn take_landed(&self) -> bool {
        self.watch.take()
    }
}

/// A window's interest in documents: the window's waker and a flag that a landing sets.
#[derive(Clone)]
pub(crate) struct Watch {
    flag: Arc<AtomicBool>,
    wake: Waker,
}

impl Watch {
    pub(crate) fn new(wake: Waker) -> Watch {
        Watch {
            flag: Arc::new(AtomicBool::new(false)),
            wake,
        }
    }

    /// Whether a watched document changed since the last call.
    pub(crate) fn take(&self) -> bool {
        self.flag.swap(false, Ordering::AcqRel)
    }

    fn same(&self, other: &Watch) -> bool {
        Arc::ptr_eq(&self.flag, &other.flag)
    }
}

/// One document as the reader draws it. A clone shows the same document in a second place.
#[derive(Clone)]
pub struct ViewedDocument {
    pub title: String,
    pub path: String,
    shared: Arc<Shared>,
}

/// What every clone of one document shares: its phase, and who to wake when it changes.
struct Shared {
    /// Unique per document, so a reader's choices start afresh on another one.
    id: u64,
    phase: Mutex<Phase>,
    /// Signalled on each landing and each drawn PDF page (for `wait`).
    changed: Condvar,
    watchers: Mutex<Vec<Watch>>,
}

/// Where a document is: one value, replaced whole by `ViewedDocument::land`.
#[derive(Clone)]
pub(crate) enum Phase {
    Loading,
    /// Could not be read or drawn; the words say why. The kind, when known, stays for the head.
    Failed {
        kind: Option<DocumentKind>,
        words: String,
    },
    Ready {
        kind: DocumentKind,
        body: Arc<Body>,
    },
}

/// A decoded document, one value per kind.
pub(crate) enum Body {
    Markdown(Chunks),
    Text(Chunks),
    /// A workbook's sheets with their column widths (one sheet for a delimited file).
    Sheet(Vec<Grid>),
    Image {
        image: Image,
        size: [u32; 2],
    },
    Pdf(pages::Pages),
    Binary {
        bytes: usize,
    },
}

/// Text cut into runs of whole lines, so a long file builds only the runs on screen.
pub(crate) struct Chunks {
    pub text: Text,
    pub runs: Vec<Range<usize>>,
    /// Markdown cut into sections at block boundaries, so the reader builds only the sections
    /// near the screen; empty for plain text.
    pub sections: Vec<Range<usize>>,
    /// Markdown's link reference definitions (`[name]: url`), which every section takes, so a
    /// link in one section finds its definition in another.
    pub links: String,
}

/// One sheet and the width of each of its columns, in points.
pub(crate) struct Grid {
    pub sheet: Sheet,
    pub widths: Vec<f32>,
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

impl ViewedDocument {
    /// A document whose bytes have not arrived.
    pub fn loading(title: &str, path: &str) -> ViewedDocument {
        ViewedDocument::with_phase(title, path, Phase::Loading)
    }

    /// A document that could not be read, with the reason in words.
    pub fn failed(title: &str, path: &str, words: &str) -> ViewedDocument {
        let phase = Phase::Failed {
            kind: None,
            words: words.to_string(),
        };
        ViewedDocument::with_phase(title, path, phase)
    }

    fn with_phase(title: &str, path: &str, phase: Phase) -> ViewedDocument {
        ViewedDocument {
            title: title.to_string(),
            path: path.to_string(),
            shared: Arc::new(Shared {
                id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
                phase: Mutex::new(phase),
                changed: Condvar::new(),
                watchers: Mutex::new(Vec::new()),
            }),
        }
    }

    /// What the document is, in a word or two, for a head or a row. Empty until it is known.
    pub fn kind_label(&self) -> String {
        match &*self.lock() {
            Phase::Ready { kind, .. }
            | Phase::Failed {
                kind: Some(kind), ..
            } => kind.label(),
            _ => String::new(),
        }
    }

    /// True while the bytes are on their way or decoding.
    pub fn is_loading(&self) -> bool {
        matches!(&*self.lock(), Phase::Loading)
    }

    /// The reason in words when the document could not be read or drawn.
    pub fn failure(&self) -> Option<String> {
        match &*self.lock() {
            Phase::Failed { words, .. } => Some(words.clone()),
            _ => None,
        }
    }

    /// Unique per document (not per clone): two clones of one document share it.
    pub fn id(&self) -> u64 {
        self.shared.id
    }

    /// Blocks until the document landed and, for a PDF, its first pages are drawn; false when
    /// `limit` ran out first. For headless scenes and tests only: a view never waits.
    pub fn wait(&self, limit: Duration) -> bool {
        let end = Instant::now() + limit;
        let mut phase = self.lock();
        loop {
            let settled = match &*phase {
                Phase::Loading => false,
                Phase::Ready { body, .. } => match &**body {
                    Body::Pdf(pages) => pages.first_drawn(),
                    _ => true,
                },
                Phase::Failed { .. } => true,
            };
            let now = Instant::now();
            if settled || now >= end {
                return settled;
            }
            phase = match self.shared.changed.wait_timeout(phase, end - now) {
                Ok((guard, _)) => guard,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
    }

    pub(crate) fn phase(&self) -> Phase {
        self.lock().clone()
    }

    fn lock(&self) -> MutexGuard<'_, Phase> {
        self.shared
            .phase
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Wakes `watch` whenever this document changes. A second call with the same watch does
    /// nothing.
    pub(crate) fn watch(&self, watch: &Watch) {
        let mut watchers = self
            .shared
            .watchers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !watchers.iter().any(|w| w.same(watch)) {
            watchers.push(watch.clone());
        }
    }

    /// The one change of phase: replace it, tell every watching window, then wake the waiters.
    /// The windows are told while the phase is held, so a waiter that sees the new phase also
    /// sees their flags set; a wake only asks the window's loop for a frame.
    pub(crate) fn land(&self, phase: Phase) {
        let mut held = self.lock();
        *held = phase;
        let watchers = self
            .shared
            .watchers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        for w in watchers {
            w.flag.store(true, Ordering::Release);
            (w.wake)();
        }
        drop(held);
        self.shared.changed.notify_all();
    }

    /// Asks the render thread for PDF page `index` (from 0) and the one after it, when they
    /// are not drawn yet. A page past the first ones asks as it comes on screen.
    pub(crate) fn want_page(&self, index: usize) {
        if let Phase::Ready { body, .. } = &*self.lock()
            && let Body::Pdf(pages) = &**body
        {
            pages.want(index);
            pages.want(index + 1);
        }
    }
}

/// How large the reader draws a PDF or an image.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Zoom {
    /// As wide as the reader (an image never larger than its own pixels).
    #[default]
    Fit,
    /// Points per point of the page, or per pixel of the image at the window's scale.
    Scale(f32),
}

/// What one reader remembers about its document: the zoom, the sheet, and its own width.
/// Its choices belong to one document; another document starts at Fit and the first sheet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReaderState {
    doc: u64,
    zoom: Zoom,
    sheet: usize,
    /// The reader's laid-out width, in points; 0 before its first layout.
    width: f32,
}

impl ReaderState {
    /// The choices for document `doc`, as the view reads them.
    pub fn of(&self, doc: u64) -> ReaderState {
        if self.doc == doc {
            self.clone()
        } else {
            ReaderState {
                doc,
                width: self.width,
                ..ReaderState::default()
            }
        }
    }

    /// The choices for document `doc`, to change them: another document's are dropped first.
    pub fn for_doc(&mut self, doc: u64) -> &mut ReaderState {
        if self.doc != doc {
            *self = self.of(doc);
        }
        self
    }

    pub fn zoom(&self) -> Zoom {
        self.zoom
    }

    /// The scale the reader draws at, where `fit` is the scale that Fit gives.
    pub fn scale(&self, fit: f32) -> f32 {
        match self.zoom {
            Zoom::Fit => fit,
            Zoom::Scale(scale) => scale,
        }
    }

    /// One step larger, from the scale shown now; never past `ZOOM_MAX` (or the fit, when the
    /// fit is larger).
    pub fn zoom_in(&mut self, fit: f32) {
        let now = self.scale(fit);
        self.zoom = Zoom::Scale((now * ZOOM_STEP).min(ZOOM_MAX.max(now)));
    }

    /// One step smaller; never under `ZOOM_MIN` (or the fit, when the fit is smaller).
    pub fn zoom_out(&mut self, fit: f32) {
        let now = self.scale(fit);
        self.zoom = Zoom::Scale((now / ZOOM_STEP).max(ZOOM_MIN.min(now)));
    }

    /// Back to Fit.
    pub fn fit(&mut self) {
        self.zoom = Zoom::Fit;
    }

    /// The sheet shown, from 0.
    pub fn sheet(&self) -> usize {
        self.sheet
    }

    pub fn set_sheet(&mut self, sheet: usize) {
        self.sheet = sheet;
    }

    /// The reader's laid-out width; 0 before its first layout.
    pub fn width(&self) -> f32 {
        self.width
    }

    pub(crate) fn set_width(&mut self, width: f32) {
        self.width = width;
    }
}

/// The reading surface for `doc`, filling its parent and scrolling inside it. `access` finds
/// this reader's state in the window's state, so the reader's own controls can change it.
/// `layer` takes what must draw above the page (an open select's list).
pub fn reader<S: 'static>(
    doc: &ViewedDocument,
    state: &ReaderState,
    access: fn(&mut S) -> &mut ReaderState,
    k: &Kit,
    layer: &mut Vec<El>,
) -> El {
    reader::draw(doc, state, access, k, layer)
}

#[cfg(test)]
#[path = "viewer_tests.rs"]
mod tests;
