use super::*;
use serde_json::json;

fn fixture_bytes(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("fixture {}: {e}", path.display()))
}

/// Bytes that are no signature and not UTF-8.
const RANDOM: [u8; 6] = [0x00, 0xFF, 0x13, 0x80, 0x81, 0xFE];

#[test]
fn a_signature_alone_names_a_pdf_or_an_image() {
    // DocumentKindTests.magic.
    let kind = DocumentKind::of;
    assert_eq!(
        kind("notes/odd.md", "%PDF-1.7\n%âãÏÓ\n".as_bytes()),
        DocumentKind::Pdf
    );
    let png = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0];
    assert_eq!(
        kind("notes.txt", &png),
        DocumentKind::Image { format: "png" }
    );
    assert_eq!(
        kind("x.txt", &[0xFF, 0xD8, 0xFF, 0xE0, 0, 0]),
        DocumentKind::Image { format: "jpeg" }
    );
    assert_eq!(
        kind("x", b"GIF89a\0\0"),
        DocumentKind::Image { format: "gif" }
    );
    for tiff in [
        [0x49, 0x49, 0x2A, 0x00, 1, 2],
        [0x4D, 0x4D, 0x00, 0x2A, 1, 2],
    ] {
        assert_eq!(kind("x", &tiff), DocumentKind::Image { format: "tiff" });
    }
    assert_eq!(
        kind("x", b"RIFF\x01\x02\x03\x04WEBPVP8 "),
        DocumentKind::Image { format: "webp" }
    );
    assert_eq!(
        kind("x", b"\0\0\0\x18ftypheic\0\0\0\0"),
        DocumentKind::Image { format: "heic" }
    );
    assert_eq!(
        kind("x", b"BM\x01\x02\x03\x04\0\0\0\0\x36\0\0\0"),
        DocumentKind::Image { format: "bmp" }
    );
    // "BM" with text after it is no bitmap.
    assert_eq!(kind("logo.bmp", b"BMW notes, a text"), DocumentKind::Text);
}

#[test]
fn the_extension_tells_markdown_and_a_sheet_from_text() {
    // DocumentKindTests.extensions: a `.pdf` of other bytes is no PDF.
    let kind = DocumentKind::of;
    assert_eq!(kind("report.pdf", &RANDOM), DocumentKind::Binary);
    assert_eq!(kind("a/b/PHOTO.JPG", &RANDOM), DocumentKind::Binary);
    assert_eq!(kind("report.pdf", b"not really"), DocumentKind::Text);
    assert_eq!(kind("report.pdf", b"%PDF-1.4\n"), DocumentKind::Pdf);
    assert_eq!(kind("notes/review.md", b"# Hi\n"), DocumentKind::Markdown);
    assert_eq!(kind("README.MARKDOWN", b"# Hi\n"), DocumentKind::Markdown);
    assert_eq!(kind("Makefile", b"all:\n"), DocumentKind::Text);
    assert_eq!(kind(".gitignore", b"x"), DocumentKind::Text);
    assert_eq!(
        kind("notes/odd.md", &[0xFF, 0xFE, 0x00, 0xC3]),
        DocumentKind::Binary
    );
    // A delimited sheet is text with its extension.
    assert_eq!(kind("data/costs.csv", b"a,b\n1,2\n"), DocumentKind::Sheet);
    assert_eq!(kind("data/costs.TSV", b"a\tb\n"), DocumentKind::Sheet);
    assert_eq!(kind("data/costs.csv", &RANDOM), DocumentKind::Binary);
    // A workbook is its extension with its container's signature.
    let zip = [0x50, 0x4B, 0x03, 0x04, 0x14, 0x00, 0xFF, 0x80];
    for name in ["a.xlsx", "a.XLSM", "a.ods", "a.xls"] {
        assert_eq!(kind(name, &zip), DocumentKind::Sheet, "{name}");
    }
    let cfb = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0x00, 0xFF];
    assert_eq!(kind("old.xls", &cfb), DocumentKind::Sheet);
    // A zip with another extension, and a workbook name on text, are what the bytes are.
    assert_eq!(kind("bundle.zip", &zip), DocumentKind::Binary);
    assert_eq!(kind("a.docx", &zip), DocumentKind::Binary);
    assert_eq!(kind("plan.xlsx", b"just text"), DocumentKind::Text);
    assert_eq!(kind("plan.xlsx", &RANDOM), DocumentKind::Binary);
    assert_eq!(extension("a/b.tar.gz"), "gz");
    assert_eq!(extension("noext"), "");
    assert_eq!(extension(".hidden"), "");
    assert_eq!(extension("dir.d/file"), "");
}

#[test]
fn labels_and_sizes_read_as_the_swift_chrome_shows_them() {
    assert_eq!(DocumentKind::Pdf.label(), "PDF");
    assert_eq!(DocumentKind::Image { format: "png" }.label(), "PNG");
    assert_eq!(DocumentKind::Markdown.label(), "Markdown");
    assert_eq!(DocumentKind::Sheet.label(), "Spreadsheet");
    assert_eq!(byte_text(812), "812 B");
    assert_eq!(byte_text(24_300), "24.3 KB");
    assert_eq!(byte_text(1_250_000), "1.2 MB");
    assert_eq!(byte_text(2_500_000_000), "2.50 GB");
}

#[test]
fn the_csv_parser_reads_quotes_doubled_quotes_and_a_newline_inside_quotes() {
    let text = "name,note,cost\r\n\"Alpha\",\"says \"\"hi\"\"\",1.5\r\n\"Beta, two\",\"line one\nline two\",2\n";
    let sheet = parse_delimited(text, ',', "costs.csv");
    assert_eq!(sheet.name, "costs.csv");
    assert_eq!(
        sheet.rows,
        vec![
            vec!["name", "note", "cost"],
            vec!["Alpha", "says \"hi\"", "1.5"],
            vec!["Beta, two", "line one\nline two", "2"],
        ]
    );
    assert!(!sheet.rows_cut && !sheet.columns_cut);
    assert_eq!(sheet.note(), None);
}

#[test]
fn the_csv_parser_keeps_a_ragged_row_and_reads_leniently() {
    let text = "\u{feff}a,b,c\n1\n\n2,,\n\"\"\nx\"y,\"open\"z\n\"never closed,still\n";
    let sheet = parse_delimited(text, ',', "r.csv");
    let rows: Vec<Vec<&str>> = sheet
        .rows
        .iter()
        .map(|r| r.iter().map(String::as_str).collect())
        .collect();
    assert_eq!(
        rows,
        vec![
            vec!["a", "b", "c"],
            vec!["1"],
            vec![],
            vec!["2", "", ""],
            vec![""],
            vec!["x\"y", "openz"],
            vec!["never closed,still\n"],
        ]
    );
    assert_eq!(sheet.columns(), 3);
    let tsv = parse_delimited("a\tb, c\n1\t2", '\t', "t.tsv");
    assert_eq!(tsv.rows, vec![vec!["a", "b, c"], vec!["1", "2"]]);
    // No trailing newline, and one: the same rows.
    assert_eq!(
        parse_delimited("a,b", ',', "").rows,
        parse_delimited("a,b\n", ',', "").rows
    );
    assert!(parse_delimited("", ',', "").rows.is_empty());
}

#[test]
fn a_sheet_keeps_at_most_its_bounds_and_says_what_it_cut() {
    let exact: String = (0..SHEET_ROWS).map(|i| format!("{i}\n")).collect();
    let sheet = parse_delimited(&exact, ',', "");
    assert_eq!((sheet.rows.len(), sheet.rows_cut), (SHEET_ROWS, false));
    let over = format!("{exact}one more\nand another\n");
    let sheet = parse_delimited(&over, ',', "");
    assert_eq!((sheet.rows.len(), sheet.rows_cut), (SHEET_ROWS, true));
    assert_eq!(sheet.rows.last().map(|r| r[0].as_str()), Some("1999"));
    assert_eq!(
        sheet.note().as_deref(),
        Some("Only the first 2000 rows are shown.")
    );
    let wide: String = (0..SHEET_COLUMNS + 5)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let sheet = parse_delimited(&wide, ',', "");
    assert_eq!(sheet.rows[0].len(), SHEET_COLUMNS);
    assert!(sheet.columns_cut && !sheet.rows_cut);
    assert_eq!(
        sheet.note().as_deref(),
        Some("Only the first 200 columns are shown.")
    );
    // The same bounds hold for a workbook's grid.
    let mut grid = Grid::new("g");
    grid.put(SHEET_ROWS, 0, "past".into());
    grid.put(0, SHEET_COLUMNS, "past".into());
    grid.put(1, 1, "kept".into());
    let sheet = grid.finish();
    assert_eq!(
        sheet.rows,
        vec![vec![], vec!["".to_string(), "kept".to_string()]]
    );
    assert!(sheet.rows_cut && sheet.columns_cut);
}

#[test]
fn an_xlsx_reads_through_calamine_sheet_by_sheet() {
    let bytes = fixture_bytes("sheet-two.xlsx");
    assert_eq!(
        DocumentKind::of("out/plan.xlsx", &bytes),
        DocumentKind::Sheet
    );
    let book = read_sheet("out/plan.xlsx", &bytes).expect("the workbook reads");
    let names: Vec<&str> = book.sheets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Plan", "Notes"]);
    assert_eq!(
        book.sheets[0].rows,
        vec![
            vec!["Item", "Cost", "Done"],
            vec!["Alpha", "1.5", "true"],
            vec!["Beta, with a comma", "2"],
        ]
    );
    // The cells keep their places from A1.
    assert_eq!(
        book.sheets[1].rows,
        vec![vec!["first"], vec![], vec!["", "later"]]
    );
    assert!(book.sheets.iter().all(|s| s.note().is_none()));
    assert!(matches!(
        Document::read("out/plan.xlsx", &bytes),
        Document::Sheet(Ok(read)) if read == book
    ));
}

#[test]
fn an_xlsx_keeps_its_first_rows_and_columns_and_says_what_it_cut() {
    // 2005 rows; the first row has 205 cells.
    let book =
        read_sheet("long.xlsx", &fixture_bytes("sheet-long.xlsx")).expect("the workbook reads");
    let sheet = &book.sheets[0];
    assert_eq!(sheet.name, "Long");
    assert_eq!(sheet.rows.len(), SHEET_ROWS);
    assert_eq!(sheet.rows[0].len(), SHEET_COLUMNS);
    assert_eq!(sheet.rows[0][199], "199");
    assert_eq!(sheet.rows[SHEET_ROWS - 1], vec!["2000"]);
    assert!(sheet.rows_cut && sheet.columns_cut);
    assert_eq!(
        sheet.note().as_deref(),
        Some("Only the first 2000 rows and 200 columns are shown.")
    );
}

#[test]
fn a_workbook_that_does_not_parse_gives_words_never_a_panic() {
    let zip = [0x50, 0x4B, 0x03, 0x04, 0x14, 0x00, 0xFF, 0x80, 0x00, 0x01];
    let why = read_sheet("broken.xlsx", &zip).expect_err("no workbook");
    assert!(why.starts_with("the workbook could not be read: "), "{why}");
    // A real workbook cut short.
    let bytes = fixture_bytes("sheet-two.xlsx");
    let why = read_sheet("cut.xlsx", &bytes[..bytes.len() / 2]).expect_err("cut");
    assert!(why.starts_with("the workbook could not be read: "), "{why}");
    assert_eq!(
        read_sheet("x.csv", &RANDOM),
        Err("the file is not UTF-8 text".to_string())
    );
}

#[test]
fn the_text_bound_never_splits_a_character() {
    // "aé" is 3 bytes: a bound of 2 falls inside the é, which goes whole.
    let bytes = "aé".as_bytes();
    let cut = decode_within(bytes, 2).expect("text");
    assert_eq!((cut.text.as_str(), cut.total, cut.is_cut()), ("a", 3, true));
    let whole = decode_within(bytes, 3).expect("text");
    assert_eq!((whole.text.as_str(), whole.is_cut()), ("aé", false));
    // A four-byte character at the bound.
    let bytes = "ab😀".as_bytes();
    for bound in 3..6 {
        assert_eq!(decode_within(bytes, bound).expect("text").text, "ab");
    }
    // Bytes that are not UTF-8 before the bound are no text.
    assert_eq!(decode_within(&[b'a', 0xFF, b'b', b'c'], 3), None);
    // A body that ends inside a character, under the bound, is no text either.
    assert_eq!(decode_within(&"aé".as_bytes()[..2], 10), None);
    // The brain's 24 MiB bound itself.
    let mut big = vec![b'a'; FILE_BOUND - 1];
    big.extend_from_slice("é and more".as_bytes());
    let text = decode_text(&big).expect("text");
    assert_eq!(text.text.len(), FILE_BOUND - 1);
    assert_eq!(text.total, big.len());
    assert_eq!(text.note().as_deref(), Some("Cut at 25.2 MB of 25.2 MB."));
    assert_eq!(DocumentKind::of("big.txt", &big), DocumentKind::Text);
}

#[test]
fn a_document_reads_as_one_value_per_kind() {
    assert_eq!(Document::read("a.pdf", b"%PDF-1.4"), Document::Pdf);
    assert_eq!(
        Document::read("a.txt", &[0xFF, 0xD8, 0xFF, 0xE0]),
        Document::Image { format: "jpeg" }
    );
    assert!(matches!(
        Document::read("notes.md", b"# Title\n"),
        Document::Markdown(Text { text, total: 8 }) if text == "# Title\n"
    ));
    assert!(matches!(
        Document::read("plain.rs", b"fn main() {}"),
        Document::Text(Text { total: 12, .. })
    ));
    assert!(matches!(
        Document::read("d.csv", b"a,b\n1,2"),
        Document::Sheet(Ok(book)) if book.sheets[0].rows == vec![vec!["a", "b"], vec!["1", "2"]]
    ));
    assert_eq!(
        Document::read("blob", &RANDOM),
        Document::Binary { bytes: 6 }
    );
}

#[test]
fn artifacts_read_leniently_and_list_the_task_branch_first() {
    let value = json!({
        "base": "b0",
        "branches": [
            {"branch": "explore/t/1", "tip": "e1", "paths": ["notes.md"]},
            {"branch": "task/t", "tip": "t1", "paths": ["a.md", "b/c.csv"]},
            {"branch": "explore/t/2", "tip": 7, "paths": "not a list"}
        ]
    });
    let artifacts: Artifacts = serde_json::from_value(value).expect("artifacts");
    assert_eq!(artifacts.base.as_deref(), Some("b0"));
    assert_eq!(artifacts.branches[2].tip, "");
    assert!(artifacts.branches[2].paths.is_empty());
    let rows: Vec<(String, String, String)> = artifacts
        .documents()
        .into_iter()
        .map(|d| (d.branch, d.path, d.tip))
        .collect();
    assert_eq!(
        rows,
        [
            ("task/t", "a.md", "t1"),
            ("task/t", "b/c.csv", "t1"),
            ("explore/t/1", "notes.md", "e1"),
        ]
        .map(|(b, p, t)| (b.to_string(), p.to_string(), t.to_string()))
    );
    // A snapshot from an older brain has none; a value of another shape reads as none.
    let old: crate::models::Snapshot =
        serde_json::from_value(json!({"task": "t"})).expect("snapshot");
    assert_eq!(old.artifacts, None);
    let odd: crate::models::Snapshot =
        serde_json::from_value(json!({"task": "t", "artifacts": [1, 2]})).expect("snapshot");
    assert_eq!(odd.artifacts, None);
    let null: crate::models::Snapshot =
        serde_json::from_value(json!({"task": "t", "artifacts": null})).expect("snapshot");
    assert_eq!(null.artifacts, None);
}

/// The review's crash: a 5.6 KB `.xls` with cells at (0,0) and (65535,1000) made calamine
/// allocate 4.2 GB. The dense formats never reach the reader.
#[test]
fn an_xls_or_ods_file_is_refused_in_words_before_any_reader_runs() {
    let cfb = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0x00, 0xFF];
    let zip = [0x50, 0x4B, 0x03, 0x04, 0x14, 0x00, 0xFF, 0x80, 0x00, 0x01];
    assert_eq!(read_sheet("old.xls", &cfb), Err(DENSE_FORMAT.to_string()));
    assert_eq!(read_sheet("table.ods", &zip), Err(DENSE_FORMAT.to_string()));
    // A compound file under a newer name is still the dense format.
    assert_eq!(
        read_sheet("renamed.xlsx", &cfb),
        Err(DENSE_FORMAT.to_string())
    );
    // The document still reads as a sheet, so the viewer shows the words in a sheet's place.
    assert!(matches!(
        Document::read("old.xls", &cfb),
        Document::Sheet(Err(why)) if why == DENSE_FORMAT
    ));
}
