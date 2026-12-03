//! The Document window's headless scenes (`--window document --scene NAME`): each opens one
//! small fixture from `fixtures/viewer/` and waits for its decode (a PDF's first pages too), so
//! the PNG shows the content. Only a scene waits; the app never does.

use super::window::DocState;
use super::{ReaderState, Viewer};
use std::sync::Arc;
use std::time::Duration;

const MARKDOWN: &[u8] = include_bytes!("../../fixtures/viewer/notes.md");
const PDF: &[u8] = include_bytes!("../../fixtures/viewer/three-pages.pdf");
const LOCKED: &[u8] = include_bytes!("../../fixtures/viewer/locked.pdf");
const IMAGE: &[u8] = include_bytes!("../../fixtures/viewer/swatch.png");
const SHEET: &[u8] = include_bytes!("../../fixtures/viewer/sheet-two.xlsx");
const TEXT: &[u8] = include_bytes!("../../fixtures/viewer/brief.txt");
const BINARY: &[u8] = include_bytes!("../../fixtures/viewer/blob.bin");

/// How long a scene waits for its decode.
const LIMIT: Duration = Duration::from_secs(20);

/// One scene: its name and what it sets.
pub type Scene = (&'static str, fn(&mut DocState));

/// The scenes, by name.
pub const SCENES: &[Scene] = &[
    ("markdown", markdown),
    ("pdf", pdf),
    ("image", image),
    ("sheet", sheet),
    ("text", text),
    ("binary", binary),
    ("locked", locked),
];

/// The window's state showing `bytes` named `name`, decoded.
pub fn open(s: &mut DocState, name: &str, bytes: &'static [u8]) {
    let viewer = Viewer::new(Arc::new(|| {}));
    let doc = viewer.open(name, &format!("out/{name}"), Arc::from(bytes));
    doc.wait(LIMIT);
    s.viewer = Some(viewer);
    s.reader = ReaderState::default();
    s.doc = Some(doc);
}

pub fn markdown(s: &mut DocState) {
    open(s, "notes.md", MARKDOWN);
}

pub fn pdf(s: &mut DocState) {
    open(s, "three-pages.pdf", PDF);
}

pub fn image(s: &mut DocState) {
    open(s, "swatch.png", IMAGE);
}

pub fn sheet(s: &mut DocState) {
    open(s, "plan.xlsx", SHEET);
}

pub fn text(s: &mut DocState) {
    open(s, "brief.txt", TEXT);
}

pub fn binary(s: &mut DocState) {
    open(s, "blob.bin", BINARY);
}

pub fn locked(s: &mut DocState) {
    open(s, "locked.pdf", LOCKED);
}
