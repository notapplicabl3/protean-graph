use super::*;
use console::document::DocumentKind;
use std::time::Duration;

const MARKDOWN: &[u8] = include_bytes!("../../fixtures/viewer/notes.md");
const SHEET: &[u8] = include_bytes!("../../fixtures/viewer/sheet-two.xlsx");
const TEXT: &[u8] = include_bytes!("../../fixtures/viewer/brief.txt");
const BINARY: &[u8] = include_bytes!("../../fixtures/viewer/blob.bin");
const IMAGE: &[u8] = include_bytes!("../../fixtures/viewer/swatch.png");
const PDF: &[u8] = include_bytes!("../../fixtures/viewer/three-pages.pdf");
const LOCKED: &[u8] = include_bytes!("../../fixtures/viewer/locked.pdf");

const LIMIT: Duration = Duration::from_secs(20);

fn viewer() -> Viewer {
    Viewer::new(Arc::new(|| {}))
}

/// The drawing a landed document picks, in one word.
fn drawing(doc: &ViewedDocument) -> &'static str {
    match doc.phase() {
        Phase::Loading => "loading",
        Phase::Failed { .. } => "failed",
        Phase::Ready { body, .. } => match &*body {
            Body::Markdown(_) => "markdown",
            Body::Text(_) => "text",
            Body::Sheet(_) => "sheet",
            Body::Image { .. } => "image",
            Body::Pdf(_) => "pdf",
            Body::Binary { .. } => "binary",
        },
    }
}

fn opened(name: &str, bytes: &[u8]) -> ViewedDocument {
    let doc = viewer().open(name, &format!("out/{name}"), Arc::from(bytes));
    assert!(doc.wait(LIMIT), "{name} lands in time");
    doc
}

#[test]
fn open_picks_the_drawing_for_each_kind() {
    let cases: [(&str, &[u8], &str, &str); 7] = [
        ("notes.md", MARKDOWN, "markdown", "Markdown"),
        ("plan.xlsx", SHEET, "sheet", "Spreadsheet"),
        ("brief.txt", TEXT, "text", "Text"),
        ("blob.bin", BINARY, "binary", "Binary"),
        // The bytes decide: a PNG named `.txt` is an image.
        ("swatch.txt", IMAGE, "image", "PNG"),
        ("three-pages.pdf", PDF, "pdf", "PDF"),
        ("locked.pdf", LOCKED, "failed", "PDF"),
    ];
    for (name, bytes, want, label) in cases {
        let doc = opened(name, bytes);
        assert_eq!(drawing(&doc), want, "{name}");
        assert_eq!(doc.kind_label(), label, "{name}");
        assert!(!doc.is_loading());
    }
}

#[test]
fn a_workbook_lands_with_both_sheets_and_their_widths() {
    let doc = opened("plan.xlsx", SHEET);
    let Phase::Ready { kind, body } = doc.phase() else {
        panic!("the workbook lands");
    };
    assert_eq!(kind, DocumentKind::Sheet);
    let Body::Sheet(grids) = &*body else {
        panic!("a sheet body");
    };
    let names: Vec<&str> = grids.iter().map(|g| g.sheet.name.as_str()).collect();
    assert_eq!(names, ["Plan", "Notes"]);
    assert_eq!(grids[0].widths.len(), 3);
    assert_eq!(grids[1].widths.len(), 2);
    // "Beta, with a comma" is the widest cell of the first column.
    assert!(grids[0].widths[0] > grids[0].widths[2]);
}

#[test]
fn a_failure_says_why_in_words() {
    let doc = opened("locked.pdf", LOCKED);
    assert_eq!(
        doc.failure().as_deref(),
        Some("locked.pdf is a locked PDF. This viewer does not open a locked PDF.")
    );
    let broken = opened("broken.pdf", b"%PDF-1.4\nno body");
    assert_eq!(
        broken.failure().as_deref(),
        Some("broken.pdf starts as a PDF, but its body does not open.")
    );
    let workbook = opened("cut.xlsx", &SHEET[..SHEET.len() / 2]);
    let words = workbook.failure().expect("a cut workbook fails");
    assert!(
        words.starts_with("The workbook could not be read: ") && words.ends_with('.'),
        "{words}"
    );
    // The placeholders the session page makes stay as they are.
    let waiting = ViewedDocument::loading("a.md", "a.md");
    assert!(waiting.is_loading() && waiting.kind_label().is_empty());
    let gone = ViewedDocument::failed("a.md", "a.md", "The brain refused it.");
    assert_eq!(gone.failure().as_deref(), Some("The brain refused it."));
    assert!(!gone.wait(Duration::ZERO) || gone.failure().is_some());
}

#[test]
fn a_local_file_is_read_off_the_main_thread_within_the_bound() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/viewer");
    let doc = viewer().open_local(&dir.join("brief.txt"));
    assert_eq!(doc.title, "brief.txt");
    assert!(doc.wait(LIMIT));
    assert_eq!(drawing(&doc), "text");
    // A folder is no regular file; a missing file says it could not be read.
    let folder = viewer().open_local(&dir);
    assert!(folder.wait(LIMIT));
    assert!(
        folder
            .failure()
            .is_some_and(|w| w.starts_with("This is not a regular file."))
    );
    let missing = viewer().open_local(&dir.join("no-such-file.md"));
    assert!(missing.wait(LIMIT));
    assert!(
        missing
            .failure()
            .is_some_and(|w| w.starts_with("The file could not be read: "))
    );
}

#[test]
fn a_landing_wakes_the_viewer_once() {
    let woken = Arc::new(AtomicU64::new(0));
    let count = woken.clone();
    let viewer = Viewer::new(Arc::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
    }));
    let doc = viewer.open("brief.txt", "brief.txt", Arc::from(TEXT));
    assert!(doc.wait(LIMIT));
    assert!(woken.load(Ordering::Relaxed) >= 1);
    assert!(viewer.take_landed(), "the landing is told once");
    assert!(!viewer.take_landed());
    // A second window's watch hears the same document; one watch registers once.
    let second = Watch::new(Arc::new(|| {}));
    doc.watch(&second);
    doc.watch(&second);
    assert_eq!(doc.shared.watchers.lock().map(|w| w.len()).unwrap_or(0), 2);
    doc.land(doc.phase());
    assert!(second.take() && viewer.take_landed());
}

#[test]
fn zoom_steps_stay_inside_their_bounds() {
    let mut st = ReaderState::default().of(7);
    assert_eq!(st.zoom(), Zoom::Fit);
    assert_eq!(st.scale(0.8), 0.8);
    st.zoom_in(0.8);
    assert_eq!(st.zoom(), Zoom::Scale(0.8 * ZOOM_STEP));
    for _ in 0..40 {
        st.zoom_in(0.8);
    }
    assert_eq!(st.scale(0.8), ZOOM_MAX);
    for _ in 0..40 {
        st.zoom_out(0.8);
    }
    assert_eq!(st.scale(0.8), ZOOM_MIN);
    st.fit();
    assert_eq!(st.zoom(), Zoom::Fit);
    // A fit outside the bounds is never pushed the wrong way by a step.
    let mut tiny = ReaderState::default();
    tiny.zoom_out(0.1);
    assert_eq!(tiny.scale(0.1), 0.1);
    tiny.zoom_in(0.1);
    assert!((tiny.scale(0.1) - 0.125).abs() < 1e-6);
    let mut huge = ReaderState::default();
    huge.zoom_in(6.0);
    assert_eq!(huge.scale(6.0), 6.0);
    huge.zoom_out(6.0);
    assert!((huge.scale(6.0) - 4.8).abs() < 1e-6);
}

#[test]
fn a_reader_state_belongs_to_one_document() {
    let mut st = ReaderState::default();
    st.for_doc(1).set_sheet(1);
    st.for_doc(1).zoom_in(1.0);
    st.set_width(500.0);
    assert_eq!(st.of(1).sheet(), 1);
    // Another document starts at Fit and the first sheet; the width stays.
    let other = st.of(2);
    assert_eq!(
        (other.sheet(), other.zoom(), other.width()),
        (0, Zoom::Fit, 500.0)
    );
    st.for_doc(2);
    assert_eq!(st.sheet(), 0);
}

/// Where the sections of `md` start, as their first lines.
fn section_starts(md: &str) -> Vec<String> {
    let (cuts, _) = decode::sections(md);
    assert_eq!(cuts.first().map(|r| r.start), Some(0));
    assert_eq!(cuts.last().map(|r| r.end), Some(md.len()));
    for pair in cuts.windows(2) {
        assert_eq!(
            pair[0].end, pair[1].start,
            "the sections cover the text once"
        );
    }
    cuts.iter()
        .map(|r| md[r.clone()].lines().next().unwrap_or("").to_string())
        .collect()
}

#[test]
fn markdown_sections_end_only_where_a_top_level_block_starts() {
    use decode::SECTION_LINES;
    let paragraph = "Words of a paragraph.\n".repeat(SECTION_LINES);
    // Cut before headings, each section at least `SECTION_LINES` lines but the last.
    let parts: String = (0..4)
        .map(|i| format!("## Part {i}\n\n{paragraph}\n"))
        .collect();
    let (cuts, links) = decode::sections(&parts);
    assert_eq!(
        section_starts(&parts),
        ["## Part 0", "## Part 1", "## Part 2", "## Part 3"]
    );
    assert!(
        cuts[..3]
            .iter()
            .all(|r| parts[r.clone()].lines().count() >= SECTION_LINES)
    );
    assert!(links.is_empty());
    // Never inside a fence, even at a heading or after a blank line in it.
    let inside = "\n# not a heading\n\nnot a block\n".repeat(SECTION_LINES);
    let fenced = format!("{paragraph}```text\n{inside}```\n\n# After\n");
    assert_eq!(
        section_starts(&fenced),
        ["Words of a paragraph.", "# After"]
    );
    let tilde = format!("{paragraph}~~~~\n{inside}~~~\n~~~~\n\n# After\n");
    assert_eq!(section_starts(&tilde), ["Words of a paragraph.", "# After"]);
    // Never inside an HTML comment.
    let comment = format!("{paragraph}<!-- a note\n{inside}-->\n\n# After\n");
    assert_eq!(
        section_starts(&comment),
        ["Words of a paragraph.", "# After"]
    );
    // Never between the items of a loose list, or before an indented block.
    let list = format!(
        "{paragraph}{}\nA paragraph after.\n",
        "- item\n\n    code\n\n".repeat(30)
    );
    assert_eq!(
        section_starts(&list),
        ["Words of a paragraph.", "A paragraph after."]
    );
    let ordered = format!(
        "{paragraph}{}\nA paragraph after.\n",
        "12. item\n\n".repeat(30)
    );
    assert_eq!(
        section_starts(&ordered),
        ["Words of a paragraph.", "A paragraph after."]
    );
    // A short file is one section.
    assert_eq!(section_starts("# One\n\nWords.\n"), ["# One"]);
    assert_eq!(section_starts(""), [""]);
}

#[test]
fn every_markdown_section_takes_the_link_definitions() {
    let md = "[a]: https://a.example\n[b]: https://b.example \"Bee\"\n[^1]: A footnote.\n[c]: some words here\n";
    let (_, links) = decode::sections(md);
    assert_eq!(
        links,
        "[a]: https://a.example\n[b]: https://b.example \"Bee\"\n"
    );
    // A definition inside a fence is code, not a definition.
    let (_, links) = decode::sections("```\n[d]: https://d.example\n```\n");
    assert!(links.is_empty());
    // The reader's markdown carries them with the sections.
    let doc = opened(
        "links.md",
        b"# Links\n\nSee [a].\n\n[a]: https://a.example\n",
    );
    let Phase::Ready { body, .. } = doc.phase() else {
        panic!("the markdown lands");
    };
    let Body::Markdown(chunks) = &*body else {
        panic!("a markdown body");
    };
    // A short file is one section, the whole text.
    assert_eq!(chunks.sections.len(), 1);
    assert_eq!(chunks.sections[0], 0..chunks.text.text.len());
    assert_eq!(chunks.links, "[a]: https://a.example\n");
}

/// Review findings of 2026-11-10: the sectioner stays in step with the real blocks.
#[test]
fn a_section_never_ends_inside_a_block_that_only_looks_closed() {
    use decode::SECTION_LINES;
    let paragraph = "Words of a paragraph.\n".repeat(SECTION_LINES);
    let code = "fn one() {}\n\nfn two() {}\n".repeat(SECTION_LINES);
    // Inline code at the first column is no fence: a backtick fence's info has no backtick.
    let md = format!("```a``` is inline code\n\n{paragraph}\n```\n{code}```\n\nAfter the code.\n");
    assert_eq!(
        section_starts(&md),
        ["```a``` is inline code", "```", "After the code."],
        "inline code at the first column opened a fence"
    );
    // `<!--` inside a paragraph opens no comment block, so the fence after it is tracked.
    let md = format!(
        "Write `<!--` to open a comment.\n\n{paragraph}\n```mermaid\nA --> B\n\n{code}```\n\nAfter.\n"
    );
    assert_eq!(
        section_starts(&md),
        ["Write `<!--` to open a comment.", "```mermaid", "After."],
        "a comment mark in a paragraph hid the fence"
    );
    // A comment block at the first column still holds the cut.
    let md = format!("<!--\n\n{paragraph}\nstill a comment\n\n-->\n\nAfter the comment.\n");
    assert_eq!(section_starts(&md), ["<!--", "After the comment."]);
    // A tab-indented line after a blank line belongs to the list item.
    let items = "- item\n\n\t- nested item\n\n\tcontinuation\n".repeat(SECTION_LINES);
    let md = format!("{items}\nAfter the list.\n");
    assert_eq!(
        section_starts(&md),
        ["- item", "After the list."],
        "a tab-indented line started a section"
    );
    // A `<pre>` block ends at its closing tag, not at a blank line.
    let md = format!("<pre>\n{code}</pre>\n\nAfter the listing.\n");
    assert_eq!(
        section_starts(&md),
        ["<pre>", "After the listing."],
        "a pre block was cut at a blank line"
    );
}

#[test]
fn the_link_definitions_never_land_inside_a_sections_open_fence() {
    // The file ends inside a fence: the definitions go before the words, where they are
    // definitions, and not after the fence's last line, where they would show as code.
    let source = decode::section_source("```\nlet x = 1;\n", "[a]: https://a.example\n");
    let fence = source.find("```").expect("the fence");
    let link = source.find("[a]:").expect("the definition");
    assert!(link < fence, "the definition is inside the open fence");
    assert_eq!(decode::section_source("Words.\n", ""), "Words.\n");
}
