//! A scroll through the reader, counted. Rune moves a scroll with no commit, so each commit on a
//! frame of a scroll is the app's: `rune::commit_generation` counts them on the test's thread.

use super::*;
use crate::viewer::{Body, Phase, Viewer};
use rune::{Cx, El, Env, Runtime};
use std::cell::Cell;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A PDF of `pages` letter pages, each with a few lines of text and a box.
fn letter_pdf(pages: usize) -> Vec<u8> {
    let font = 3 + 2 * pages;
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
        let mut content = String::from(
            "0.9 0.9 0.95 rg 60 60 492 672 re f 0 0 0 rg BT /F1 12 Tf 72 720 Td 16 TL ",
        );
        for line in 0..40 {
            content += &format!(
                "(Page {} line {line}: plain words for the reader.) Tj T* ",
                i + 1
            );
        }
        content += "ET";
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 {font} 0 R >> >> /Contents {} 0 R >>",
            4 + 2 * i
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ));
    }
    objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string());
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

thread_local! {
    /// The runs of the window's view on this thread.
    static VIEWS: Cell<u64> = const { Cell::new(0) };
}

/// The window's view, counted.
fn counted(s: &DocState, cx: &mut Cx<DocState>) -> El {
    VIEWS.set(VIEWS.get() + 1);
    view(s, cx)
}

/// The main window's view, counted.
fn counted_main(s: &crate::State, cx: &mut Cx<crate::State>) -> El {
    VIEWS.set(VIEWS.get() + 1);
    crate::views::view(s, cx)
}

fn drawn_pages(doc: &ViewedDocument) -> usize {
    match doc.phase() {
        Phase::Ready { body, .. } => match &*body {
            Body::Pdf(p) => (0..p.count()).filter(|&i| p.is_drawn(i)).count(),
            _ => 0,
        },
        _ => 0,
    }
}

fn window_with(doc: ViewedDocument, viewer: Viewer) -> Runtime<DocState> {
    let mut state = DocState {
        viewer: Some(viewer),
        ..DocState::default()
    };
    state.show(doc);
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, counted, SIZE, env);
    rt.poll = Some(poll);
    rt.check_live_only(false);
    rt.frame(0.0);
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

/// The bytes of image rows this frame left for the GPU, taken as the renderer's upload takes
/// them, and the atlas pages larger than Rune's shared 1,024-pixel pages (each one its own
/// texture, made again each time its image comes on screen).
fn take_upload<S: 'static>(rt: &mut Runtime<S>) -> (u64, usize) {
    let mut bytes = 0u64;
    for page in &mut rt.images.pages {
        if let Some((y0, y1)) = page.dirty.take() {
            bytes += u64::from(y1 - y0) * u64::from(page.width) * 4;
        }
    }
    let own = rt
        .images
        .pages
        .iter()
        .filter(|p| !p.data.is_empty() && (p.width > 1_024 || p.height > 1_024))
        .count();
    (bytes, own)
}

/// Runs frames until every page of `doc` is drawn; false when `limit` ran out first.
fn draw_all<S: 'static>(rt: &mut Runtime<S>, doc: &ViewedDocument, limit: Duration) -> bool {
    let Phase::Ready { body, .. } = doc.phase() else {
        return false;
    };
    let Body::Pdf(pages) = &*body else {
        return false;
    };
    for i in 0..pages.count() {
        pages.want(i);
    }
    let end = Instant::now() + limit;
    while Instant::now() < end {
        rt.frame(1.0 / 120.0);
        let _ = take_upload(rt);
        if (0..pages.count()).all(|i| pages.is_drawn(i)) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

/// The most bytes one frame of a PDF scroll may send to the GPU: one row of a page's tiles as
/// Rune's shared atlas pages hold them (two tiles of at most 256 rows, 1,024 pixels a row).
const FRAME_UPLOAD: u64 = 2 * 256 * 1_024 * 4;

/// The most commits a scroll of `frames` frames may make: Rune's own remounts of the page rows
/// (a commit that does not run the view), about one a page, never one a frame.
fn remounts(frames: u64) -> u64 {
    frames / 20
}

/// The cause, measured: the reader ran no view during a scroll, but each page that came on
/// screen sent its whole 1,440 × 1,864 bitmap (10.7 MB) to the GPU in one frame, through an
/// atlas page and a texture of its own that Rune frees again once the page leaves the screen.
#[test]
fn a_pdf_scroll_runs_no_view_and_sends_only_the_tiles_that_come_on_screen() {
    let viewer = Viewer::new(Arc::new(|| {}));
    let doc = viewer.open("long.pdf", "long.pdf", Arc::from(letter_pdf(10)));
    assert!(doc.wait(Duration::from_secs(20)), "the first pages draw");
    let mut rt = window_with(doc.clone(), viewer);
    assert!(
        draw_all(&mut rt, &doc, Duration::from_secs(30)),
        "every page draws"
    );
    for _ in 0..10 {
        rt.frame(1.0 / 120.0);
    }
    let _ = take_upload(&mut rt);
    let (commits, views) = (rune::commit_generation(), VIEWS.get());
    let (mut most, mut total, mut own) = (0u64, 0u64, 0usize);
    // Down through all ten drawn pages and back: no page lands, pages only come on screen.
    for dy in [-40.0, 40.0] {
        for _ in 0..260 {
            rt.wheel(450.0, 400.0, dy);
            rt.frame(1.0 / 120.0);
            let (bytes, pages) = take_upload(&mut rt);
            most = most.max(bytes);
            total += bytes;
            own = own.max(pages);
        }
    }
    assert_eq!(VIEWS.get() - views, 0, "the scroll runs the view");
    let made = rune::commit_generation() - commits;
    assert!(made <= remounts(520), "the scroll commits {made} times");
    assert!(total > 0, "pages came on screen and were sent");
    assert_eq!(own, 0, "an atlas page of its own for a page bitmap");
    assert!(
        most <= FRAME_UPLOAD,
        "one frame sent {most} bytes; the bound is {FRAME_UPLOAD}"
    );
}

/// The most bytes the frame in which a page lands may send: the page's tiles that show, at
/// most all sixteen of a letter page, two to each half of a shared atlas page.
const LANDING_UPLOAD: u64 = 8 * 512 * 1_024 * 4;

/// A page that lands while it shows runs no view: its tiles go to the GPU in the next frame,
/// each in Rune's shared atlas pages, never one image of 10.7 MB with a texture of its own.
#[test]
fn a_page_that_lands_on_screen_sends_its_tiles_and_runs_no_view() {
    let viewer = Viewer::new(Arc::new(|| {}));
    let doc = viewer.open("long.pdf", "long.pdf", Arc::from(letter_pdf(10)));
    assert!(doc.wait(Duration::from_secs(20)), "the first pages draw");
    let mut rt = window_with(doc.clone(), viewer);
    let _ = take_upload(&mut rt);
    let (commits, views) = (rune::commit_generation(), VIEWS.get());
    // One wheel step far down: page 7 comes on screen before it was ever drawn.
    rt.wheel(450.0, 400.0, -5_800.0);
    let (mut most, mut own, mut frames) = (0u64, 0usize, 0u64);
    let end = Instant::now() + Duration::from_secs(20);
    let landed = loop {
        rt.frame(1.0 / 120.0);
        frames += 1;
        let (bytes, pages) = take_upload(&mut rt);
        most = most.max(bytes);
        own = own.max(pages);
        if drawn(&doc, 6) && bytes > 0 {
            break true;
        }
        if Instant::now() > end {
            break false;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(landed, "page 7 lands and is sent");
    assert_eq!(VIEWS.get() - views, 0, "the landing runs the view");
    // The jump mounts the rows around page 7 (one remount), and the overscan fills after it.
    let made = rune::commit_generation() - commits;
    assert!(
        made <= 2 + remounts(frames),
        "the landing commits {made} times"
    );
    assert_eq!(own, 0, "an atlas page of its own for a page bitmap");
    assert!(
        most <= LANDING_UPLOAD,
        "one frame sent {most} bytes; the bound is {LANDING_UPLOAD}"
    );
}

/// The most elements a frame of a markdown scroll may walk: the sections near the screen, not
/// the document (6,026 elements for this one before the fix, all laid out on every frame).
const MARKDOWN_ELEMENTS: usize = 2_000;

/// Markdown's own cause, measured: no commit, but every block of the document was an element,
/// walked on every frame, so the frame cost grew with the file (6.5 ms a frame at 51 KB, 11.5 ms
/// at 206 KB, 14.6 ms at 484 KB, in release).
#[test]
fn a_markdown_scroll_runs_no_view_and_walks_only_the_sections_near_the_screen() {
    let (mut rt, _doc) = window_on("long.md", long_markdown(150));
    let at = middle(&rt, "reader-markdown");
    let (commits, views) = (rune::commit_generation(), VIEWS.get());
    let mut most = 0;
    for dy in [-40.0, 40.0] {
        for _ in 0..240 {
            rt.wheel(at.0, at.1, dy);
            rt.frame(1.0 / 120.0);
            most = most.max(rt.elements().len());
        }
    }
    assert_eq!(VIEWS.get() - views, 0, "the scroll runs the view");
    let made = rune::commit_generation() - commits;
    assert!(made <= remounts(480), "the scroll commits {made} times");
    assert!(
        most <= MARKDOWN_ELEMENTS,
        "a frame walks {most} elements; the bound is {MARKDOWN_ELEMENTS}"
    );
}

/// The pages scroll down in their own viewport and sideways in the reader once a zoom makes
/// them wider than it: the down viewport takes the pages' width.
#[test]
fn zoomed_pages_scroll_sideways_and_down() {
    let viewer = Viewer::new(Arc::new(|| {}));
    let doc = viewer.open("long.pdf", "long.pdf", Arc::from(letter_pdf(4)));
    assert!(doc.wait(Duration::from_secs(20)));
    let mut rt = window_with(doc, viewer);
    let width = |rt: &Runtime<DocState>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .map_or(0.0, |e| e.rect[2])
    };
    assert_eq!(
        width(&rt, "pages-viewport"),
        SIZE.0,
        "fitted pages fill the reader"
    );
    for _ in 0..8 {
        let (x, y) = rt.find("zoom-in").expect("zoom in");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
    }
    assert!(
        width(&rt, "pages-viewport") > 2.0 * SIZE.0,
        "zoomed pages are wider"
    );
    let top = |rt: &Runtime<DocState>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("page-1"))
            .map(|e| e.rect)
            .expect("page 1")
    };
    let before = top(&rt);
    rt.wheel(450.0, 400.0, -300.0);
    rt.frame(1.0 / 60.0);
    assert!(top(&rt)[1] < before[1] - 200.0, "the pages scroll down");
}

/// The keys and the line counts of the text runs that are elements now.
fn runs_now<S: 'static>(rt: &Runtime<S>) -> Vec<(String, usize)> {
    rt.elements()
        .into_iter()
        .filter_map(|e| {
            let key = e.key.filter(|k| k.starts_with("run-text-"))?;
            Some((key, e.text.map_or(0, |t| t.lines().count())))
        })
        .collect()
}

/// The most lines of text one frame of a scroll may mount (and so shape): two runs of 40.
const TEXT_LINES: usize = 80;

/// Text's own cause, measured: no view run, but a run of 120 lines was shaped whole in the
/// frame Rune mounted it (9 to 10 ms in release). A frame now shapes at most `TEXT_LINES`.
#[test]
fn a_text_scroll_runs_no_view_and_shapes_few_lines_a_frame() {
    let (mut rt, _doc) = window_on("long.txt", long_text(5_000));
    let at = middle(&rt, "reader-text");
    let (commits, views) = (rune::commit_generation(), VIEWS.get());
    let mut shown: Vec<String> = runs_now(&rt).into_iter().map(|(k, _)| k).collect();
    let mut most = 0;
    for _ in 0..240 {
        rt.wheel(at.0, at.1, -40.0);
        rt.frame(1.0 / 120.0);
        let now = runs_now(&rt);
        let new: usize = now
            .iter()
            .filter(|(k, _)| !shown.contains(k))
            .map(|(_, n)| n)
            .sum();
        most = most.max(new);
        shown = now.into_iter().map(|(k, _)| k).collect();
    }
    assert_eq!(VIEWS.get() - views, 0, "the scroll runs the view");
    let made = rune::commit_generation() - commits;
    assert!(made <= 240 / 8, "the scroll commits {made} times");
    assert!(
        most <= TEXT_LINES,
        "a frame mounted {most} lines of text; the bound is {TEXT_LINES}"
    );
}

/// The sheet runs no view in a scroll either. Rune remounts its rows (a commit with no view
/// run) about every fifth frame, 4 to 7 ms each in release: measured, not changed here.
#[test]
fn a_sheet_scroll_runs_no_view() {
    let (mut rt, _doc) = window_on("long.csv", long_csv(5_000));
    let at = middle(&rt, "sheet-viewport");
    let (commits, views) = (rune::commit_generation(), VIEWS.get());
    for _ in 0..240 {
        rt.wheel(at.0, at.1, -40.0);
        rt.frame(1.0 / 120.0);
    }
    assert_eq!(VIEWS.get() - views, 0, "the scroll runs the view");
    let made = rune::commit_generation() - commits;
    assert!(made <= 240 / 4, "the scroll commits {made} times");
    // 240 steps of 40 points pass 400 rows of 24 points.
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("cell-400-0")),
        "the scroll reached row 401"
    );
}

/// Whether page `index` of `doc` is drawn.
fn drawn(doc: &ViewedDocument, index: usize) -> bool {
    match doc.phase() {
        Phase::Ready { body, .. } => matches!(&*body, Body::Pdf(p) if p.is_drawn(index)),
        _ => false,
    }
}

/// The renderer's work for one frame, as a window does it after the runtime's frame: the
/// instances and glyphs, the image rows (`upload_images`), the draw and the submit. Its time
/// is the main thread's; the GPU then finishes the frame before the next one (a present).
struct Render {
    gpu: rune::render::Gpu,
    renderer: rune::render::Renderer,
    target: rune::render::Offscreen,
    size: (u32, u32),
}

impl Render {
    fn new(points: (f32, f32)) -> Render {
        let gpu = rune::render::Gpu::headless();
        let renderer = rune::render::Renderer::new(&gpu.device, rune::render::OFFSCREEN_FORMAT);
        let size = ((points.0 * 2.0) as u32, (points.1 * 2.0) as u32);
        let target = rune::render::Offscreen::new(&gpu.device, size.0, size.1);
        Render {
            gpu,
            renderer,
            target,
            size,
        }
    }

    /// One frame's render on the main thread, in ms; then waits for the GPU.
    fn frame<S: 'static>(&mut self, rt: &mut Runtime<S>) -> f64 {
        let start = Instant::now();
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        self.renderer
            .prepare(device, queue, &mut rt.text.atlas, &rt.instances, self.size);
        self.renderer.upload_images(device, queue, &mut rt.images);
        let mut encoder = device.create_command_encoder(&Default::default());
        self.renderer
            .draw(&mut encoder, &self.target.view, [0.0; 4]);
        self.target.copy(&mut encoder);
        self.renderer.submit(queue, encoder);
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        let _ = self.target.read(device);
        ms
    }
}

/// What a scroll cost: frames, commits, view runs, live-only events, the frame times in ms
/// (the runtime's frame, then the render's), and the image rows left to upload.
struct Cost {
    frames: usize,
    commits: u64,
    views: u64,
    live_only: u64,
    frame_ms: Vec<f64>,
    render_ms: Vec<f64>,
    /// The runtime and render time of each frame that committed.
    commit_ms: Vec<f64>,
    /// The runtime and render time of each frame that uploaded image rows.
    upload_ms: Vec<f64>,
    /// Bytes of image rows the frames left for the GPU to upload, and the frames that left any.
    upload_bytes: u64,
    upload_frames: usize,
    upload_most: u64,
    /// The most image pages the atlas held at once, and their bytes on the CPU side.
    atlas_pages: usize,
    atlas_bytes: usize,
}

fn median(v: &[f64]) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

fn most(v: &[f64]) -> f64 {
    v.iter().copied().fold(0.0, f64::max)
}

impl Cost {
    fn line(&self, name: &str) -> String {
        let total: Vec<f64> = self
            .frame_ms
            .iter()
            .zip(self.render_ms.iter().chain(std::iter::repeat(&0.0)))
            .map(|(a, b)| a + b)
            .collect();
        let over = total.iter().filter(|&&ms| ms > 8.3).count();
        format!(
            "{name}: {} frames, {} commits, {} view runs, {} live-only events; runtime frame median {:.2} ms, max {:.2}; render median {:.2} ms, max {:.2}; frame+render over 8.3 ms on {} frames; commit frames median {:.2} ms, max {:.2}; upload {:.1} MB on {} frames (at most {:.1} MB in one), those frames median {:.2} ms, max {:.2}; atlas at most {} pages, {:.1} MB",
            self.frames,
            self.commits,
            self.views,
            self.live_only,
            median(&self.frame_ms),
            most(&self.frame_ms),
            median(&self.render_ms),
            most(&self.render_ms),
            over,
            median(&self.commit_ms),
            most(&self.commit_ms),
            self.upload_bytes as f64 / 1e6,
            self.upload_frames,
            self.upload_most as f64 / 1e6,
            median(&self.upload_ms),
            most(&self.upload_ms),
            self.atlas_pages,
            self.atlas_bytes as f64 / 1e6
        )
    }
}

/// `frames` wheel steps of `dy` points at (x, y), one frame each, `pause` of real time between
/// frames so the render thread can land pages as it would during a real scroll. With `render`,
/// each frame is rendered as a window renders it.
fn scroll<S: 'static>(
    rt: &mut Runtime<S>,
    at: (f32, f32),
    frames: usize,
    dy: f32,
    pause: Duration,
    mut render: Option<&mut Render>,
) -> Cost {
    let (c0, l0, v0) = (
        rune::commit_generation(),
        rt.live_only_events(),
        VIEWS.get(),
    );
    let mut cost = Cost {
        frames,
        commits: 0,
        views: 0,
        live_only: 0,
        frame_ms: Vec::new(),
        render_ms: Vec::new(),
        commit_ms: Vec::new(),
        upload_ms: Vec::new(),
        upload_bytes: 0,
        upload_frames: 0,
        upload_most: 0,
        atlas_pages: 0,
        atlas_bytes: 0,
    };
    for _ in 0..frames {
        let before = rune::commit_generation();
        let start = Instant::now();
        rt.wheel(at.0, at.1, dy);
        rt.frame(1.0 / 120.0);
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        cost.frame_ms.push(ms);
        let mut bytes = 0u64;
        for page in &rt.images.pages {
            if let Some((y0, y1)) = page.dirty {
                bytes += u64::from(y1 - y0) * u64::from(page.width) * 4;
            }
        }
        let drawn = match render.as_deref_mut() {
            Some(r) => r.frame(rt),
            None => {
                // Take the dirty rows as the renderer's upload does.
                for page in &mut rt.images.pages {
                    page.dirty = None;
                }
                0.0
            }
        };
        if render.is_some() {
            cost.render_ms.push(drawn);
        }
        if rune::commit_generation() != before {
            cost.commit_ms.push(ms + drawn);
        }
        if bytes > 0 {
            cost.upload_ms.push(ms + drawn);
        }
        cost.upload_bytes += bytes;
        cost.upload_frames += usize::from(bytes > 0);
        cost.upload_most = cost.upload_most.max(bytes);
        let held: Vec<usize> = rt
            .images
            .pages
            .iter()
            .map(|p| p.data.len())
            .filter(|&n| n > 0)
            .collect();
        cost.atlas_pages = cost.atlas_pages.max(held.len());
        cost.atlas_bytes = cost.atlas_bytes.max(held.iter().sum());
        std::thread::sleep(pause);
    }
    cost.commits = rune::commit_generation() - c0;
    cost.views = VIEWS.get() - v0;
    cost.live_only = rt.live_only_events() - l0;
    cost
}

/// The measurement for the notes: run with `--ignored --nocapture`.
#[test]
#[ignore]
fn measure_a_pdf_scroll_in_the_document_window() {
    let viewer = Viewer::new(Arc::new(|| {}));
    let doc = viewer.open("long.pdf", "long.pdf", Arc::from(letter_pdf(60)));
    assert!(doc.wait(Duration::from_secs(20)));
    let mut rt = window_with(doc.clone(), viewer);
    let mut gpu = Render::new(SIZE);
    let at = (450.0, 400.0);
    eprintln!("pages drawn before: {}", drawn_pages(&doc));
    let down = scroll(
        &mut rt,
        at,
        240,
        -40.0,
        Duration::from_millis(8),
        Some(&mut gpu),
    );
    eprintln!("{}", down.line("window down 240 x 40 pt"));
    eprintln!("pages drawn after: {}", drawn_pages(&doc));
    // Let every asked page land, then scroll over pages already drawn.
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(5));
        rt.frame(1.0 / 120.0);
        gpu.frame(&mut rt);
    }
    let up = scroll(
        &mut rt,
        at,
        40,
        40.0,
        Duration::from_millis(8),
        Some(&mut gpu),
    );
    eprintln!("{}", up.line("window up 40 x 40 pt over drawn pages"));
    let still = scroll(
        &mut rt,
        at,
        60,
        0.0,
        Duration::from_millis(1),
        Some(&mut gpu),
    );
    eprintln!("{}", still.line("window no scroll, 60 frames"));
}

/// The measurement for the notes: a long PDF, where a frame's cost must not grow with pages.
#[test]
#[ignore]
fn measure_a_long_pdf() {
    let viewer = Viewer::new(Arc::new(|| {}));
    let doc = viewer.open("long.pdf", "long.pdf", Arc::from(letter_pdf(300)));
    assert!(doc.wait(Duration::from_secs(60)));
    let mut rt = window_with(doc, viewer);
    let mut gpu = Render::new(SIZE);
    let pause = Duration::from_millis(8);
    let down = scroll(&mut rt, (450.0, 400.0), 240, -40.0, pause, Some(&mut gpu));
    eprintln!(
        "{} ({} elements)",
        down.line("300 pages, down 240 x 40 pt"),
        rt.elements().len()
    );
    let still = scroll(&mut rt, (450.0, 400.0), 60, 0.0, pause, Some(&mut gpu));
    eprintln!("{}", still.line("300 pages, no scroll"));
}

/// The main window on a live session's page with the side panel's reader on `bytes`, as the
/// app runs it: its own `poll` (`State::tick`) and a viewer.
fn panel_with(bytes: Vec<u8>) -> (Runtime<crate::State>, ViewedDocument) {
    use console::{DocumentState, Effect, SessionEvent};
    let mut state = crate::State::unresolved();
    crate::scenes::panel_documents(&mut state);
    state.viewer = Some(Viewer::new(Arc::new(|| {})));
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, counted_main, crate::SIZE, env);
    rt.poll = Some(|s: &mut crate::State, clock, tx| s.tick(clock, tx));
    rt.check_live_only(false);
    rt.frame(0.0);
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
    let (x, y) = rt.find("doc-row-0").expect("a document row");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
    let (key, generation) = rt
        .state
        .queued
        .iter()
        .find_map(|e| match e {
            Effect::FetchDocument {
                key, generation, ..
            } => Some((key.clone(), *generation)),
            _ => None,
        })
        .expect("the row asks for its document");
    let bytes: Arc<[u8]> = Arc::from(bytes);
    rt.update_if(move |s, tx| {
        s.apply_session(SessionEvent::Document {
            key,
            generation,
            state: DocumentState::Ready(bytes),
        });
        s.settle(tx);
        true
    });
    let mut doc = None;
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        rt.frame(1.0 / 60.0);
        let task = rt.state.page_task().expect("a page");
        let open = rt.state.page.document(&task).cloned().expect("a document");
        if let Some(d) = rt.state.viewed(&task, &open)
            && d.wait(Duration::from_millis(10))
        {
            doc = Some(d.clone());
            break;
        }
    }
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
    (rt, doc.expect("the document lands"))
}

/// The point in the middle of the element keyed `key`.
fn middle<S: 'static>(rt: &Runtime<S>, key: &str) -> (f32, f32) {
    let r = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .rect;
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

/// The measurement for the notes: run with `--ignored --nocapture`.
#[test]
#[ignore]
fn measure_a_pdf_scroll_in_the_side_panel() {
    let (mut rt, doc) = panel_with(letter_pdf(60));
    let mut gpu = Render::new(crate::SIZE);
    let at = middle(&rt, "reader-pdf");
    eprintln!(
        "panel reader at {at:?}; pages drawn before: {}",
        drawn_pages(&doc)
    );
    let down = scroll(
        &mut rt,
        at,
        240,
        -40.0,
        Duration::from_millis(8),
        Some(&mut gpu),
    );
    eprintln!("{}", down.line("panel down 240 x 40 pt"));
    eprintln!("pages drawn after: {}", drawn_pages(&doc));
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(5));
        rt.frame(1.0 / 120.0);
        gpu.frame(&mut rt);
    }
    let up = scroll(
        &mut rt,
        at,
        40,
        40.0,
        Duration::from_millis(8),
        Some(&mut gpu),
    );
    eprintln!("{}", up.line("panel up 40 x 40 pt over drawn pages"));
    let still = scroll(
        &mut rt,
        at,
        60,
        0.0,
        Duration::from_millis(1),
        Some(&mut gpu),
    );
    eprintln!("{}", still.line("panel no scroll, 60 frames"));
}

/// A markdown file of `sections` sections: a heading, a paragraph, a list, a code block, a quote
/// and a table each.
fn long_markdown(sections: usize) -> Vec<u8> {
    let mut out = String::new();
    for i in 0..sections {
        out += &format!(
            "## Section {i}\n\nA paragraph of plain words for the reader, with `code` and a [link](https://example.com) in it, long enough to wrap across the column once or twice.\n\n- one item\n- a second item\n  - a nested item\n\n```rust\nfn section_{i}() -> u32 {{\n    {i}\n}}\n```\n\n> A quote of a few words.\n\n| Name | Value |\n| --- | --- |\n| a | {i} |\n| b | {} |\n\n",
            i * 2
        );
    }
    out.into_bytes()
}

/// A CSV file of `rows` rows of five columns.
fn long_csv(rows: usize) -> Vec<u8> {
    let mut out = String::from("Item,Owner,State,Count,Note\n");
    for i in 0..rows {
        out += &format!(
            "Item {i},Owner {},open,{},A short note on row {i}\n",
            i % 7,
            i * 3
        );
    }
    out.into_bytes()
}

/// A text file of `lines` lines.
fn long_text(lines: usize) -> Vec<u8> {
    (0..lines)
        .map(|i| format!("{i:05} A line of plain text in the mono face for the reader.\n"))
        .collect::<String>()
        .into_bytes()
}

/// One document in the Document window, landed, with the key of its scrolling body.
fn window_on(name: &str, bytes: Vec<u8>) -> (Runtime<DocState>, ViewedDocument) {
    let viewer = Viewer::new(Arc::new(|| {}));
    let doc = viewer.open(name, name, Arc::from(bytes));
    assert!(doc.wait(Duration::from_secs(20)), "{name} lands");
    let rt = window_with(doc.clone(), viewer);
    (rt, doc)
}

/// The measurement for the notes: run with `--ignored --nocapture`.
#[test]
#[ignore]
fn measure_each_kind_scroll_in_the_document_window() {
    let cases: [(&str, Vec<u8>, &str); 3] = [
        ("long.md", long_markdown(150), "reader-markdown"),
        ("long.csv", long_csv(5_000), "sheet-viewport"),
        ("long.txt", long_text(5_000), "reader-text"),
    ];
    for (name, bytes, key) in cases {
        let size = bytes.len();
        let (mut rt, _doc) = window_on(name, bytes);
        let mut gpu = Render::new(SIZE);
        let at = middle(&rt, key);
        let down = scroll(
            &mut rt,
            at,
            240,
            -40.0,
            Duration::from_millis(1),
            Some(&mut gpu),
        );
        eprintln!(
            "{}",
            down.line(&format!("{name} ({size} bytes) down 240 x 40 pt"))
        );
        let still = scroll(
            &mut rt,
            at,
            60,
            0.0,
            Duration::from_millis(1),
            Some(&mut gpu),
        );
        eprintln!("{}", still.line(&format!("{name} no scroll")));
        eprintln!(
            "{name}: {} elements, {} instances, {} layout nodes, {} glyphs",
            rt.elements().len(),
            rt.instances.len(),
            rt.stats.layout_nodes,
            rt.stats.glyphs
        );
    }
}

/// The measurement for the notes: a fast flick, 120 pt a frame at 120 frames a second.
#[test]
#[ignore]
fn measure_a_fast_pdf_scroll() {
    let viewer = Viewer::new(Arc::new(|| {}));
    let doc = viewer.open("long.pdf", "long.pdf", Arc::from(letter_pdf(60)));
    assert!(doc.wait(Duration::from_secs(20)));
    let mut rt = window_with(doc.clone(), viewer);
    let mut gpu = Render::new(SIZE);
    let at = (450.0, 400.0);
    let down = scroll(
        &mut rt,
        at,
        120,
        -120.0,
        Duration::from_millis(8),
        Some(&mut gpu),
    );
    eprintln!("{}", down.line("window fast down 120 x 120 pt"));
    let (mut rt, _doc) = panel_with(letter_pdf(60));
    let mut gpu = Render::new(crate::SIZE);
    let at = middle(&rt, "reader-pdf");
    let down = scroll(
        &mut rt,
        at,
        120,
        -120.0,
        Duration::from_millis(8),
        Some(&mut gpu),
    );
    eprintln!("{}", down.line("panel fast down 120 x 120 pt"));
}

/// The measurement for the notes: markdown's frame cost against its length.
#[test]
#[ignore]
fn measure_markdown_by_its_length() {
    for sections in [30, 150, 600, 1_400] {
        let bytes = long_markdown(sections);
        let size = bytes.len();
        let (mut rt, _doc) = window_on("long.md", bytes);
        let mut gpu = Render::new(SIZE);
        let at = middle(&rt, "reader-markdown");
        let down = scroll(
            &mut rt,
            at,
            120,
            -40.0,
            Duration::from_millis(8),
            Some(&mut gpu),
        );
        eprintln!(
            "{} ({} elements)",
            down.line(&format!("markdown {size} bytes down 120 x 40 pt")),
            rt.elements().len()
        );
    }
}

/// How long the render thread takes for each page of a real PDF: `PROTEAN_RUNE_PDF=<path>`.
/// A page that takes longer than a scroll takes to pass it shows as a blank page first.
#[test]
#[ignore]
fn measure_the_render_of_a_real_pdf() {
    use crate::viewer::pages::bitmap_size;
    use crate::viewer::pdf::Pdf;
    let Some(path) = std::env::var_os("PROTEAN_RUNE_PDF") else {
        println!("set PROTEAN_RUNE_PDF to a PDF's path");
        return;
    };
    let bytes = std::fs::read(&path).expect("the PDF");
    let begin = Instant::now();
    let Ok(pdf) = Pdf::open(&bytes) else {
        panic!("the file is no PDF that opens");
    };
    let opened = begin.elapsed().as_secs_f64() * 1000.0;
    let count = pdf.page_count();
    let step = (count / 24).max(1);
    let mut times = Vec::new();
    for index in (0..count).step_by(step).take(24) {
        let size = pdf.page_size(index).expect("a page size");
        let (w, h) = bitmap_size(size);
        let begin = Instant::now();
        let drawn = pdf.render(index, w, h).is_some();
        let ms = begin.elapsed().as_secs_f64() * 1000.0;
        println!(
            "page {:>4}: {w}x{h} px, {ms:>7.1} ms, drawn {drawn}",
            index + 1
        );
        times.push(ms);
    }
    println!(
        "{} MB, {count} pages, open {opened:.1} ms; render median {:.1} ms, max {:.1} ms over {} pages",
        bytes.len() / 1_000_000,
        median(&times),
        most(&times),
        times.len()
    );
}
