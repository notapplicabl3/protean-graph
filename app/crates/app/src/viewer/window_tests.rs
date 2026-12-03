//! The Document window driven through `rune::Runtime`, as `scenes_tests.rs` drives the main
//! window: presses on keyed elements, and the state and the elements read back.

use super::*;
use crate::viewer::pages::{EAGER, KEPT_PAGES};
use crate::viewer::{Body, Phase, Viewer};
use crate::viewer::{Zoom, scenes};
use rune::{Env, Runtime};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A scene, its name, and the key of the drawing it shows.
type Case = (&'static str, fn(&mut DocState), &'static str);

fn runtime(scene: fn(&mut DocState)) -> Runtime<DocState> {
    let mut state = DocState::default();
    scene(&mut state);
    runtime_with(state)
}

fn runtime_with(state: DocState) -> Runtime<DocState> {
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, view, SIZE, env);
    // The window's own poll, as the app sets it: a document that lands after a frame makes the
    // view run again. Without it, the test passes only when the decode beats the first frame.
    rt.poll = Some(poll);
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<DocState>) {
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
}

fn click(rt: &mut Runtime<DocState>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn keys(rt: &Runtime<DocState>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.key).collect()
}

fn text_of(rt: &Runtime<DocState>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
}

#[test]
fn the_reader_shows_a_key_for_each_kind() {
    let cases: [Case; 7] = [
        ("markdown", scenes::markdown, "reader-markdown"),
        ("pdf", scenes::pdf, "reader-pdf"),
        ("image", scenes::image, "reader-image"),
        ("sheet", scenes::sheet, "reader-sheet"),
        ("text", scenes::text, "reader-text"),
        ("binary", scenes::binary, "reader-binary"),
        ("locked", scenes::locked, "reader-failed"),
    ];
    for (name, scene, key) in cases {
        let rt = runtime(scene);
        let k = keys(&rt);
        for want in [key, "reader", "reader-head", "reader-title", "reader-kind"] {
            assert!(k.iter().any(|x| x == want), "{name} shows {want}");
        }
    }
    // Every scene the window lists is one of these.
    assert_eq!(scenes::SCENES.len(), cases.len());
    // A document on its way shows the spinner's line; no document shows the window's line.
    let rt = runtime(|s| s.show(ViewedDocument::loading("a.md", "a.md")));
    assert!(keys(&rt).iter().any(|x| x == "reader-loading"));
    let rt = runtime(|_| {});
    assert!(keys(&rt).iter().any(|x| x == "document-empty"));
}

#[test]
fn the_kinds_draw_their_content() {
    let rt = runtime(scenes::markdown);
    // Markdown draws through the kit: the heading shows as a heading, never as its source.
    let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(
        texts.iter().any(|t| t == "Review notes"),
        "the markdown's heading shows"
    );
    assert!(
        !texts.iter().any(|t| t.starts_with("# ")),
        "no markdown source shows"
    );
    let rt = runtime(scenes::text);
    assert!(text_of(&rt, "run-text-0").is_some_and(|t| t.starts_with("BRIEF")));
    let rt = runtime(scenes::binary);
    assert_eq!(
        text_of(&rt, "reader-binary-words").as_deref(),
        Some("blob.bin is 2.1 KB of bytes that this viewer does not show.")
    );
    let mut rt = runtime(scenes::pdf);
    let k = keys(&rt);
    for page in ["page-1", "page-2", "page-count", "zoom"] {
        assert!(k.iter().any(|x| x == page), "the PDF shows {page}");
    }
    assert_eq!(text_of(&rt, "page-count").as_deref(), Some("3 pages"));
    // Only the pages near the screen are built: the last one once the reader scrolls to it.
    rt.wheel(450.0, 400.0, -2_000.0);
    settle(&mut rt);
    assert!(
        keys(&rt).iter().any(|x| x == "page-3"),
        "the PDF shows page-3"
    );
    let rt = runtime(scenes::image);
    assert!(keys(&rt).iter().any(|x| x == "picture"));
}

#[test]
fn a_press_on_the_second_sheet_shows_its_cells() {
    let mut rt = runtime(scenes::sheet);
    assert_eq!(text_of(&rt, "cell-0-0").as_deref(), Some("Item"));
    assert_eq!(
        text_of(&rt, "cell-2-0").as_deref(),
        Some("Beta, with a comma")
    );
    click(&mut rt, "segment1");
    assert_eq!(rt.state.reader.sheet(), 1);
    assert_eq!(text_of(&rt, "cell-0-0").as_deref(), Some("first"));
    assert_eq!(text_of(&rt, "cell-2-1").as_deref(), Some("later"));
    assert_eq!(text_of(&rt, "cell-2-0"), None, "Notes has no A3");
    click(&mut rt, "segment0");
    assert_eq!(text_of(&rt, "cell-0-0").as_deref(), Some("Item"));
}

#[test]
fn zoom_presses_change_the_scale_and_fit_returns() {
    let mut rt = runtime(scenes::pdf);
    // The reader keeps its laid-out width: the window's, as the frame has no inset.
    assert_eq!(rt.state.reader.width(), SIZE.0);
    let fitted = text_of(&rt, "zoom-percent").expect("a percent");
    // A fitted letter page is the reading column's width: 720 of 612 points.
    assert_eq!(fitted, "118%");
    click(&mut rt, "zoom-in");
    let larger = text_of(&rt, "zoom-percent").expect("a percent");
    assert_ne!(fitted, larger);
    assert!(matches!(rt.state.reader.zoom(), Zoom::Scale(_)));
    click(&mut rt, "zoom-fit");
    assert_eq!(rt.state.reader.zoom(), Zoom::Fit);
    assert_eq!(text_of(&rt, "zoom-percent"), Some(fitted.clone()));
    // Another document with a state reset to its default hears the reader's width again.
    rt.update(|s, _| scenes::pdf(s));
    assert_eq!(rt.state.reader.width(), 0.0);
    settle(&mut rt);
    assert_eq!(rt.state.reader.width(), SIZE.0);
    assert_eq!(text_of(&rt, "zoom-percent"), Some(fitted));
}

/// A PDF of `pages` small pages, each with one black square.
fn pdf_with(pages: usize) -> Vec<u8> {
    let content = "0 0 0 rg 10 10 50 50 re f";
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {pages} >>",
            (0..pages)
                .map(|i| format!("{} 0 R", 3 + 2 * i))
                .collect::<Vec<_>>()
                .join(" ")
        ),
    ];
    for i in 0..pages {
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents {} 0 R >>",
            4 + 2 * i
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ));
    }
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out += &format!("{} 0 obj\n{body}\nendobj\n", i + 1);
    }
    let xref = out.len();
    out += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for at in offsets {
        out += &format!("{at:010} 00000 n \n");
    }
    out += &format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    );
    out.into_bytes()
}

/// Whether page `index` of `doc` is drawn.
fn drawn(doc: &ViewedDocument, index: usize) -> bool {
    match doc.phase() {
        Phase::Ready { body, .. } => matches!(&*body, Body::Pdf(p) if p.is_drawn(index)),
        _ => false,
    }
}

#[test]
fn a_page_past_the_first_ones_draws_as_it_comes_on_screen() {
    let viewer = Viewer::new(Arc::new(|| {}));
    let doc = viewer.open("long.pdf", "long.pdf", Arc::from(pdf_with(24)));
    assert!(doc.wait(Duration::from_secs(20)), "the first pages draw");
    assert!((0..EAGER).all(|i| drawn(&doc, i)));
    assert!(!drawn(&doc, EAGER) && !drawn(&doc, 23), "later pages wait");
    let mut state = DocState {
        viewer: Some(viewer),
        ..DocState::default()
    };
    state.show(doc.clone());
    let mut rt = runtime_with(state);
    // Only the pages near the screen are built (`virtual_rows`): not the last one at the top.
    assert!(keys(&rt).iter().any(|k| k == "page-1"));
    assert!(!keys(&rt).iter().any(|k| k == "page-24"));
    // Scroll to the end: the last pages come on screen and ask for themselves.
    for _ in 0..20 {
        rt.wheel(450.0, 400.0, -2_000.0);
        settle(&mut rt);
    }
    assert!(keys(&rt).iter().any(|k| k == "page-24"));
    let end = Instant::now() + Duration::from_secs(20);
    while !drawn(&doc, 23) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
        rt.frame(1.0 / 60.0);
    }
    assert!(drawn(&doc, 23), "the last page draws once it shows");
    // The review's finding: a drawn page stayed for good. A document keeps `KEPT_PAGES` drawn
    // pages at most, and the pages farthest from the screen give their bitmaps back.
    let count = (0..24).filter(|&i| drawn(&doc, i)).count();
    assert!(count <= KEPT_PAGES, "{count} pages stay drawn");
    assert!(!drawn(&doc, 0), "the first page gave its bitmap back");
    // Back at the top, the first page asks for itself and draws again.
    for _ in 0..20 {
        rt.wheel(450.0, 400.0, 2_000.0);
        settle(&mut rt);
    }
    let end = Instant::now() + Duration::from_secs(20);
    while !drawn(&doc, 0) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
        rt.frame(1.0 / 60.0);
    }
    assert!(drawn(&doc, 0), "the first page draws again once it shows");
}

#[test]
fn a_dropped_file_opens_in_the_window() {
    let state = DocState {
        viewer: Some(Viewer::new(Arc::new(|| {}))),
        ..DocState::default()
    };
    let mut rt = runtime_with(state);
    assert!(keys(&rt).iter().any(|k| k == "document-empty"));
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/viewer/brief.txt");
    rt.drop_files(vec![file], Some((450.0, 400.0)));
    settle(&mut rt);
    let doc = rt.state.doc.clone().expect("the drop opens a document");
    assert_eq!(doc.title, "brief.txt");
    assert!(doc.wait(Duration::from_secs(20)));
    settle(&mut rt);
    assert!(keys(&rt).iter().any(|k| k == "reader-text"));
}

/// The review's finding: the kit builds every block of a markdown file on each run of the view,
/// so a long file froze the page. Over the limit the file shows as its source, in runs.
#[test]
fn a_long_markdown_file_shows_as_text_with_a_note() {
    let viewer = Viewer::new(Arc::new(|| {}));
    let line = "# A heading that repeats\n\nA paragraph of plain words.\n\n";
    let long = line.repeat(crate::viewer::MARKDOWN_LIMIT / line.len() + 1);
    let doc = viewer.open("long.md", "long.md", Arc::from(long.into_bytes()));
    assert!(doc.wait(Duration::from_secs(20)));
    let mut state = DocState {
        viewer: Some(viewer),
        ..DocState::default()
    };
    state.show(doc);
    let rt = runtime_with(state);
    assert!(
        keys(&rt).iter().any(|k| k == "runs"),
        "the source draws in runs"
    );
    assert!(
        text_of(&rt, "run-text-0").is_some_and(|t| t.starts_with("# A heading")),
        "the source shows, not the kit's blocks"
    );
    assert_eq!(
        text_of(&rt, "reader-note").as_deref(),
        Some(crate::viewer::MARKDOWN_AS_TEXT)
    );
}
