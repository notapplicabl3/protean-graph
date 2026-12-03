//! The reading surface: a head (the title, the kind, the kind's controls) over the body that
//! the document's kind draws. Each body has its own key (`reader-markdown`, `reader-pdf`,
//! `reader-image`, `reader-sheet`, `reader-text`, `reader-binary`, `reader-loading`,
//! `reader-failed`), so a test and a tree tell which drawing the reader picked.
//!
//! The reader keeps its laid-out width in its `ReaderState`, so Fit and the zoom's percentage
//! follow the place the reader is drawn in. Nothing here reads a file or draws a page: a view
//! only reads what the decode threads landed.

use super::pages::Pages;
use super::{
    Body, MARKDOWN_AS_TEXT, MARKDOWN_LIMIT, Phase, READING_WIDTH, ReaderState, ViewedDocument,
    ZOOM_MAX, ZOOM_MIN, Zoom,
};
use super::{decode::RUN_LINES, grid};
use crate::theme;
use crate::views::{quiet, seam};
use console::document::byte_text;
use rune::{El, GrowthSpec, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Markdown, SegmentedControl, Spinner};
use std::borrow::Cow;
use std::sync::Arc;

/// Device pixels per point at which an image shows at its own size: an image never draws
/// larger than its pixels on a 2× screen.
const IMAGE_SCALE: f32 = 2.0;

/// What a ready body adds to the head and above itself.
struct Drawn {
    controls: Option<El>,
    note: Option<String>,
    body: El,
}

pub(super) fn draw<S: 'static>(
    doc: &ViewedDocument,
    state: &ReaderState,
    access: fn(&mut S) -> &mut ReaderState,
    k: &Kit,
    _layer: &mut Vec<El>,
) -> El {
    let st = state.of(doc.id());
    // Before its first layout the reader takes the reading column's width.
    let width = if st.width() > 0.0 {
        st.width()
    } else {
        READING_WIDTH + 2.0 * theme::S3
    };
    // The room inside the body's padding.
    let room = (width - 2.0 * theme::S3).max(1.0);
    let drawn = match doc.phase() {
        Phase::Loading => Drawn {
            controls: None,
            note: None,
            body: loading(doc, k),
        },
        Phase::Failed { words, .. } => Drawn {
            controls: None,
            note: None,
            body: one_line(k, "reader-failed", words),
        },
        Phase::Ready { body, .. } => ready(doc, body, &st, access, room, k),
    };
    // Keyed by the document, so another document (a reset state too) hears its first layout.
    let mut inner = col()
        .key(format!("reader-doc-{}", doc.id()))
        .w_full()
        .h_full()
        .min_h(0.0)
        .on_layout_tx(move |s: &mut S, r: [f32; 4], tx: &mut Tx| {
            let st = access(s);
            if (st.width() - r[2]).abs() < 0.5 {
                tx.live_only();
            } else {
                st.set_width(r[2]);
            }
        })
        .child(head(doc, drawn.controls, k))
        .child(seam(k));
    if let Some(note) = drawn.note {
        inner = inner.child(
            row()
                .key("reader-note-row")
                .w_full()
                .px(theme::S3)
                .py(theme::S2)
                .child(quiet(k, "reader-note", note)),
        );
    }
    col()
        .key("reader")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(inner.child(drawn.body))
}

fn ready<S: 'static>(
    doc: &ViewedDocument,
    body: Arc<Body>,
    st: &ReaderState,
    access: fn(&mut S) -> &mut ReaderState,
    room: f32,
    k: &Kit,
) -> Drawn {
    let id = doc.id();
    match &*body {
        Body::Markdown(c) if c.text.text.len() <= MARKDOWN_LIMIT => Drawn {
            controls: None,
            note: c.text.note(),
            body: markdown::<S>(body.clone(), k),
        },
        // A long markdown file shows as its source, in runs: only the lines on screen draw.
        Body::Markdown(c) => Drawn {
            controls: None,
            note: Some(match c.text.note() {
                Some(cut) => format!("{MARKDOWN_AS_TEXT} {cut}"),
                None => MARKDOWN_AS_TEXT.to_string(),
            }),
            body: runs::<S>(body.clone(), k),
        },
        Body::Text(c) => Drawn {
            controls: None,
            note: c.text.note(),
            body: runs::<S>(body.clone(), k),
        },
        Body::Sheet(grids) => {
            let shown = st.sheet().min(grids.len().saturating_sub(1));
            let note = grids.get(shown).and_then(|g| g.sheet.note());
            let names: Vec<String> = grids.iter().map(|g| g.sheet.name.clone()).collect();
            let controls = (names.len() > 1).then(|| {
                row().key("sheet-tabs").child(
                    SegmentedControl::new(&names, Some(shown))
                        .fit()
                        .label("Sheet")
                        .on_pick(move |s: &mut S, pick, _tx: &mut Tx| {
                            access(s).for_doc(id).set_sheet(pick);
                        })
                        .build(k),
                )
            });
            Drawn {
                controls,
                note,
                body: grid::draw::<S>(body.clone(), shown, k),
            }
        }
        Body::Image { image, size } => {
            let (w, h) = (
                size[0].max(1) as f32 / IMAGE_SCALE,
                size[1].max(1) as f32 / IMAGE_SCALE,
            );
            let fit = (room / w).min(1.0);
            let scale = st.scale(fit);
            let picture = el()
                .key("picture")
                .label(doc.title.clone())
                .role("img")
                .w(w * scale)
                .h(h * scale)
                .pixels(image.pixels());
            Drawn {
                controls: Some(zoom(id, st, fit, access, k)),
                note: None,
                body: surface("reader-image", vec![picture]),
            }
        }
        Body::Pdf(pages) => {
            // A fitted page is at most the reading column's width: its bitmap is twice that.
            let fit = room.min(READING_WIDTH) / pages.widest();
            let scale = st.scale(fit);
            let count = text(match pages.count() {
                1 => "1 page".to_string(),
                n => format!("{n} pages"),
            })
            .key("page-count")
            .font(k.ty.small)
            .color(k.c.text_muted);
            Drawn {
                controls: Some(
                    row()
                        .gap(theme::S2)
                        .center_y()
                        .child(count)
                        .child(zoom(id, st, fit, access, k)),
                ),
                note: None,
                body: pdf::<S>(doc, body.clone(), scale, k),
            }
        }
        Body::Binary { bytes } => Drawn {
            controls: None,
            note: None,
            body: one_line(
                k,
                "reader-binary",
                format!(
                    "{} is {} of bytes that this viewer does not show.",
                    doc.title,
                    byte_text(*bytes)
                ),
            ),
        },
    }
}

/// The title, the kind's label and the kind's controls, in one row.
fn head(doc: &ViewedDocument, controls: Option<El>, k: &Kit) -> El {
    let label = doc.kind_label();
    let mut head = row()
        .key("reader-head")
        .w_full()
        .min_h(40.0)
        .px(theme::S3)
        .py(theme::S1)
        .gap(theme::S2)
        .center_y()
        .child(
            text(doc.title.clone())
                .key("reader-title")
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .truncate()
                .shrink()
                .min_w(0.0)
                .help_when_truncated(doc.path.clone()),
        );
    if !label.is_empty() {
        let t = theme::tokens(k.dark);
        head = head.child(
            row()
                .key("reader-kind")
                .px(theme::S1)
                .radius(theme::BADGE_RADIUS)
                .fill(t.raised)
                .border(1.0, t.hair)
                .child(text(label).font(theme::mono_small()).color(k.c.text_muted)),
        );
    }
    head = head.child(el().grow(1.0));
    match controls {
        Some(c) => head.child(c),
        None => head,
    }
}

/// Zoom out, the scale in percent, zoom in, and Fit.
fn zoom<S: 'static>(
    id: u64,
    st: &ReaderState,
    fit: f32,
    access: fn(&mut S) -> &mut ReaderState,
    k: &Kit,
) -> El {
    let scale = st.scale(fit);
    let button = |words: &str| {
        Button::new(words)
            .variant(ButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
    };
    let out = button("\u{2212}")
        .disabled(scale <= ZOOM_MIN)
        .help("Zoom out")
        .on_press(move |s: &mut S| access(s).for_doc(id).zoom_out(fit))
        .build(k)
        .key("zoom-out")
        .label("Zoom out");
    let fitted = st.zoom() == Zoom::Fit;
    let percent = text(format!("{}%", (scale * 100.0).round() as i64))
        .key("zoom-percent")
        .font(theme::mono_small())
        .color(k.c.text_muted)
        .help(if fitted {
            "Fitted to the width"
        } else {
            "The zoom"
        });
    let more = button("+")
        .disabled(scale >= ZOOM_MAX)
        .help("Zoom in")
        .on_press(move |s: &mut S| access(s).for_doc(id).zoom_in(fit))
        .build(k)
        .key("zoom-in")
        .label("Zoom in");
    let fit_button = button("Fit")
        .disabled(fitted)
        .help("Fit to the width")
        .on_press(move |s: &mut S| access(s).for_doc(id).fit())
        .build(k)
        .key("zoom-fit");
    row()
        .key("zoom")
        .gap(theme::S1)
        .center_y()
        .child(out)
        .child(percent)
        .child(more)
        .child(fit_button)
}

/// A PDF's pages in a list that builds only the pages near the screen (`virtual_rows`), so a
/// frame of a scroll walks the same few pages in a document of any length. The list scrolls
/// down in its own viewport, and sideways inside an outer one once zoomed past the width, as
/// the sheet's grid does: Rune remounts the rows of a viewport that scrolls down only without
/// a run of the view.
fn pdf<S: 'static>(doc: &ViewedDocument, body: Arc<Body>, scale: f32, k: &Kit) -> El {
    let Body::Pdf(pages) = &*body else {
        return el().key("reader-pdf");
    };
    let count = pages.count();
    // Each row is its page and the gap under it; a page of another size measures as it mounts.
    let estimate = pages.size(0).height * scale + theme::S3;
    let (doc, kit) = (doc.clone(), k.clone());
    let version = doc.id();
    let rows = col()
        .key("pages")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            estimate,
            |_: &S, i| Cow::Owned(format!("page-row-{i}")),
            move |_: &S, i| page_row::<S>(&doc, &body, i, scale, &kit),
        )
        // The keys follow the index alone, so a remount never asks for them again.
        .virtual_rows_version(version);
    // In the sideways viewport, `w_full` is the pages' own width, at least the reader's.
    let viewport = col()
        .key("pages-viewport")
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(rows);
    col()
        .key("reader-pdf")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll_x()
        .child(viewport)
}

/// Row `i` of the pages: the page, centred, with the gap under it as padding (a virtual row
/// takes no stack gap).
fn page_row<S: 'static>(doc: &ViewedDocument, body: &Body, i: usize, scale: f32, k: &Kit) -> El {
    let Body::Pdf(pages) = body else {
        return el();
    };
    let row = col()
        .key(format!("page-row-{i}"))
        .w_full()
        .px(theme::S3)
        .pb(theme::S3)
        .items_center()
        .child(page::<S>(doc, pages, i, scale, k));
    if i == 0 { row.pt(theme::S3) } else { row }
}

/// A page: a quiet placeholder of the page's size, under the page's tiles once it is drawn. A
/// page past the first ones asks for itself as it comes on screen.
fn page<S: 'static>(doc: &ViewedDocument, pages: &Pages, i: usize, scale: f32, k: &Kit) -> El {
    let size = pages.size(i);
    let (w, h) = (size.width * scale, size.height * scale);
    let t = theme::tokens(k.dark);
    let page = el()
        .key(format!("page-{}", i + 1))
        .label(format!("Page {}", i + 1))
        .w(w)
        .h(h)
        .fill(t.panel)
        .border(1.0, k.c.border_muted)
        .children(pages.tiles(i).iter().map(|tile| {
            let [x, y, tw, th] = tile.place;
            el().absolute(x * w, y * h)
                .w(tw * w)
                .h(th * h)
                .pixels(&tile.pixels)
        }));
    // Each page asks for itself as it comes on screen: a later page that was never drawn, and
    // a page that gave its bitmap back while it was far away.
    let doc = doc.clone();
    page.on_visible(move |_: &mut S, on: bool, tx: &mut Tx| {
        if on {
            doc.want_page(i);
        }
        tx.live_only();
    })
}

/// A scrolling surface for a picture, centred, scrolling both ways once zoomed past the width.
fn surface(key: &str, children: Vec<El>) -> El {
    col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll_xy()
        .child(
            col()
                .w_full()
                .padding(theme::S3)
                .gap(theme::S3)
                .items_center()
                .children(children),
        )
}

/// Markdown through the kit (headings, lists, code, quotes, tables, links), selectable, in a
/// reading column that scrolls. Each section of the file is one row of a list that builds only
/// the sections near the screen (`virtual_rows`), so a frame of a scroll walks the same few
/// blocks in a file of any length. One selection runs across the sections.
fn markdown<S: 'static>(body: Arc<Body>, k: &Kit) -> El {
    let Body::Markdown(c) = &*body else {
        return el().key("reader-markdown");
    };
    let count = c.sections.len();
    let lines = c.text.text.lines().count().max(1);
    // A section's height before it mounts: its share of the lines, at the body's line height.
    let estimate = k.ty.body.line_height * 1.4 * lines as f32 / count.max(1) as f32;
    let kit = k.clone();
    let rows = col()
        .key("sections")
        .w_full()
        .growth(GrowthSpec::default())
        .selection_group(true)
        .virtual_rows(
            count,
            estimate,
            |_: &S, i| Cow::Owned(format!("section-{i}")),
            move |_: &S, i| section(&body, i, count, &kit),
        )
        // The keys follow the index alone, so a remount never asks for them again.
        .virtual_rows_version(0u8);
    col()
        .key("reader-markdown")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(rows)
}

/// Section `i` of `count`, in the reading column. The kit sets no margin above a section's first
/// block, so the row takes the margin that block takes after a paragraph (a virtual row takes
/// no stack gap).
fn section(body: &Body, i: usize, count: usize, k: &Kit) -> El {
    let Body::Markdown(c) = body else {
        return el();
    };
    let words = c.sections.get(i).map_or("", |r| &c.text.text[r.clone()]);
    let source = super::decode::section_source(words, &c.links);
    let marks = words.chars().take_while(|ch| *ch == '#').count();
    let heading = words[marks..].starts_with([' ', '\t', '\n']);
    let top = match marks {
        _ if i == 0 => theme::S3,
        1 if heading => 28.0,
        2 if heading => 24.0,
        3..=6 if heading => 20.0,
        _ => 12.0,
    };
    let page = col()
        .key("markdown-column")
        .w_full()
        .max_w(READING_WIDTH)
        .child(Markdown::new(source).selectable(true).build(k));
    let row = col()
        .key(format!("section-{i}"))
        .w_full()
        .items_center()
        .px(theme::S4)
        .pt(top)
        .child(page);
    if i + 1 == count {
        row.pb(theme::S3)
    } else {
        row
    }
}

/// Text in runs of lines in the mono face (and markdown's source, where a caller asks for
/// it as text). One selection runs across the runs.
fn runs<S: 'static>(body: Arc<Body>, k: &Kit) -> El {
    let (count, mono) = match &*body {
        Body::Markdown(c) => (c.runs.len(), false),
        Body::Text(c) => (c.runs.len(), true),
        _ => (0, true),
    };
    let style = if mono { k.ty.mono } else { k.ty.body };
    let estimate = style.line_height * RUN_LINES as f32;
    let kit = k.clone();
    let rows = col()
        .key("runs")
        .w_full()
        .growth(GrowthSpec::default())
        .selection_group(true)
        .virtual_rows(
            count,
            estimate,
            |_: &S, i| Cow::Owned(format!("run-{i}")),
            move |_: &S, i| run(&body, i, count, &kit),
        );
    col()
        .key(if mono {
            "reader-text"
        } else {
            "reader-markdown"
        })
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(rows)
}

/// Run `i` of `count`: its lines without the last line end, padded at the text's two ends.
fn run(body: &Body, i: usize, count: usize, k: &Kit) -> El {
    let (c, mono) = match body {
        Body::Markdown(c) => (c, false),
        Body::Text(c) => (c, true),
        _ => return el(),
    };
    let words = c.runs.get(i).map_or("", |r| &c.text.text[r.clone()]);
    let words = words.strip_suffix('\n').unwrap_or(words);
    let line = text(words.to_string())
        .key(format!("run-text-{i}"))
        .font(if mono { k.ty.mono } else { k.ty.body })
        .color(k.c.text_base)
        .wrap()
        .selectable(true)
        .selection_color(k.selection())
        .w_full()
        .max_w(if mono { f32::INFINITY } else { READING_WIDTH });
    let mut wrap = col().w_full().px(theme::S3).items_center().child(line);
    if i == 0 {
        wrap = wrap.pt(theme::S3);
    }
    if i + 1 == count {
        wrap = wrap.pb(theme::S4);
    }
    wrap
}

fn loading(doc: &ViewedDocument, k: &Kit) -> El {
    col()
        .key("reader-loading")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .child(
            row()
                .gap(theme::S2)
                .center_y()
                .child(Spinner::new().build(k))
                .child(
                    text(format!("Loading {}…", doc.title))
                        .font(k.ty.ui)
                        .color(k.c.text_muted),
                ),
        )
}

/// One quiet line in the middle of the reader.
fn one_line(k: &Kit, key: &str, words: impl Into<String>) -> El {
    col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(theme::S4)
        .center()
        .child(
            text(words.into())
                .key(format!("{key}-words"))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap()
                .max_w(READING_WIDTH),
        )
}
