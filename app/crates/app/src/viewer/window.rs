//! The Document window: a second window that shows one document in the reader, with its own
//! state. Closing it hides it; `show` gives it a document and brings it forward. A file dropped
//! on it opens through its own viewer, read off the main thread.
//!
//! The window has its own scenes (`--window document --scene NAME`, `super::scenes`).

use super::{ReaderState, ViewedDocument, Viewer, Watch, scenes};
use crate::theme;
use rune::{AppHandle, AppSpec, Chrome, Cx, El, Tx, Waker, WindowOptions, WindowSpec, col, text};
use rune_kit::shell::Page;
use std::path::PathBuf;

/// The window's key for `App::window` and `--window`.
pub const KEY: &str = "document";
/// The window's title and its title bar's words.
pub const TITLE: &str = "Document";
/// The window's first size and its least size, in points.
pub const SIZE: (f32, f32) = (900.0, 700.0);
const MIN_SIZE: (f32, f32) = (480.0, 360.0);

/// The handle the main window keeps to show a document in the Document window.
#[derive(Clone)]
pub struct DocumentWindow {
    app: AppHandle<DocState>,
}

impl DocumentWindow {
    /// Shows `doc` in the Document window and brings the window forward.
    pub fn show(&self, doc: ViewedDocument) {
        self.app.update(move |s, _| s.show(doc));
        self.app.open();
    }
}

/// The Document window's state: the document it shows, its reader's choices, its own viewer
/// (for a dropped file) and its watch on the shown document.
#[derive(Default)]
pub struct DocState {
    pub viewer: Option<Viewer>,
    pub doc: Option<ViewedDocument>,
    pub reader: ReaderState,
    watch: Option<Watch>,
    /// The display clock stays on while input is recent (`framehold`).
    frame_hold: crate::framehold::FrameHold,
}

impl DocState {
    /// Shows `doc`; this window wakes when it lands.
    pub fn show(&mut self, doc: ViewedDocument) {
        if let Some(watch) = &self.watch {
            doc.watch(watch);
        }
        self.doc = Some(doc);
    }

    /// Opens the first dropped file.
    pub fn open_files(&mut self, files: &[PathBuf]) {
        let Some(path) = files.first() else {
            return;
        };
        if let Some(viewer) = &self.viewer {
            let doc = viewer.open_local(path);
            self.show(doc);
        }
    }

    /// Whether a document this window shows or opened changed since the last frame.
    fn landed(&self) -> bool {
        let watched = self.watch.as_ref().is_some_and(Watch::take);
        let opened = self.viewer.as_ref().is_some_and(Viewer::take_landed);
        watched || opened
    }
}

/// Makes the viewer and the watch once the window has a waker. A scene's state already has a
/// viewer: it stays.
fn setup(s: &mut DocState, waker: Waker) {
    if s.viewer.is_none() {
        s.viewer = Some(Viewer::new(waker.clone()));
    }
    let watch = Watch::new(waker);
    if let Some(doc) = &s.doc {
        doc.watch(&watch);
    }
    s.watch = Some(watch);
}

fn poll(s: &mut DocState, _clock: f64, _tx: &mut Tx) -> bool {
    let held = s
        .frame_hold
        .follow(rune::last_input(), std::time::Instant::now());
    s.landed() | held
}

/// The window's view: the reader under the title bar band, or one line before any document.
pub fn view(s: &DocState, cx: &mut Cx<DocState>) -> El {
    let k = theme::kit(cx.system_dark());
    let mut layer = Vec::new();
    let body = match &s.doc {
        Some(doc) => super::reader(
            doc,
            &s.reader,
            |s: &mut DocState| &mut s.reader,
            &k,
            &mut layer,
        ),
        None => col()
            .key("document-empty")
            .w_full()
            .h_full()
            .padding(theme::S4)
            .center()
            .child(
                text("Open a document from a session's list, or drop a file on this window.")
                    .font(k.ty.body)
                    .color(k.c.text_muted)
                    .wrap(),
            ),
    };
    let page = Page::new(col().key("document").w_full().h_full().child(body))
        .title(TITLE)
        .titlebar_inset(cx.titlebar_inset())
        .frame_inset(0.0)
        .toolbar_in_panel()
        .build(&theme::shell(&k));
    if s.frame_hold.on() {
        layer.push(crate::framehold::keeper());
    }
    rune_kit::root(page, layer)
        .on_drop_files(|s: &mut DocState, files: &[PathBuf], _tx: &mut Tx| s.open_files(files))
}

/// Adds the Document window to `app`, hidden until the first `show`.
pub fn attach<S: 'static>(
    app: &mut rune::App<S>,
    frames: Option<&crate::framelog::FrameLog>,
) -> DocumentWindow {
    let spec = AppSpec {
        scenes: scenes::SCENES,
        min_size: Some(MIN_SIZE),
        fonts: theme::FONTS,
        families: theme::FAMILIES,
        setup: Some(setup),
        poll: Some(poll),
        ..AppSpec::new(TITLE, SIZE, DocState::default, view)
    };
    let mut window = rune::App::new(spec).chrome(Chrome {
        full_size_content: true,
        traffic_lights: Some((16.0, 25.0)),
        drag_regions: true,
    });
    if let Some(log) = frames {
        window = window.on_frame_encoded(log.recorder("document"));
    }
    let hidden = WindowOptions {
        visible: false,
        min_size: Some(MIN_SIZE),
        ..WindowOptions::default()
    };
    let (handle, _window) = app.window(WindowSpec::from_app(KEY, window).options(hidden));
    DocumentWindow { app: handle }
}

#[cfg(test)]
#[path = "window_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "scroll_tests.rs"]
mod scroll_tests;
