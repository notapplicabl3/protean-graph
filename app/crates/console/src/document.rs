//! What a document is and how it reads, decided from its path and its bytes alone, so the rule
//! is tested without a window: the port of `DocumentKind.swift` and `DocumentText.swift`, plus
//! the spreadsheet reader. The bytes are the brain's: never edited, never written anywhere.
//!
//! A PDF or an image is known by its signature alone: a `.md` that starts with `%PDF-` is a
//! PDF, and a `.pdf` of other bytes is not one. A workbook (`xlsx`, `xlsm`, `xls`, `ods`) is its
//! extension with the signature of its container. The extension tells markdown and a delimited
//! sheet (`csv`, `tsv`) from text. Bytes that are not UTF-8 and have no known kind are binary.
//!
//! The snapshot's `artifacts` model lives here too: each branch, its tip, its changed paths.

use crate::models::lenient;
use serde::Deserialize;
use std::io::Cursor;

/// The brain's `/file` bound (24 MiB): a longer body is its `413`, and cut here if a brain
/// served one anyway.
pub const FILE_BOUND: usize = 25_165_824;
/// The most rows one sheet keeps.
pub const SHEET_ROWS: usize = 2_000;
/// The most columns one sheet row keeps.
pub const SHEET_COLUMNS: usize = 200;

const MARKDOWN: [&str; 2] = ["md", "markdown"];
const DELIMITED: [&str; 2] = ["csv", "tsv"];
const WORKBOOKS: [&str; 4] = ["xlsx", "xlsm", "xls", "ods"];
const ZIP: [u8; 4] = [0x50, 0x4B, 0x03, 0x04];
/// The compound file container of a BIFF `.xls`.
const CFB: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// What a document is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DocumentKind {
    Pdf,
    /// `png`, `jpeg`, `gif`, `tiff`, `webp`, `heic` or `bmp`: the format the signature names.
    Image {
        format: &'static str,
    },
    Markdown,
    /// `csv`, `tsv`, `xlsx`, `xlsm`, `xls` or `ods`.
    Sheet,
    Text,
    /// Neither a known kind nor UTF-8.
    Binary,
}

impl DocumentKind {
    /// The kind of `bytes` at `path`.
    pub fn of(path: &str, bytes: &[u8]) -> DocumentKind {
        if let Some(kind) = from_signature(bytes) {
            return kind;
        }
        let ext = extension(path);
        if is_workbook(&ext, bytes) {
            return DocumentKind::Sheet;
        }
        if utf8_within(bytes, FILE_BOUND).is_none() {
            return DocumentKind::Binary;
        }
        if MARKDOWN.contains(&ext.as_str()) {
            DocumentKind::Markdown
        } else if DELIMITED.contains(&ext.as_str()) {
            DocumentKind::Sheet
        } else {
            DocumentKind::Text
        }
    }

    /// One word for the chrome: `PDF`, `PNG`, `Markdown`, `Spreadsheet`, `Text`, `Binary`.
    pub fn label(self) -> String {
        match self {
            DocumentKind::Pdf => "PDF".to_string(),
            DocumentKind::Image { format } => format.to_uppercase(),
            DocumentKind::Markdown => "Markdown".to_string(),
            DocumentKind::Sheet => "Spreadsheet".to_string(),
            DocumentKind::Text => "Text".to_string(),
            DocumentKind::Binary => "Binary".to_string(),
        }
    }
}

/// The lower-case extension of the path's last component; `""` without one, and for a name that
/// only starts with a dot (`.gitignore`).
pub fn extension(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rfind('.') {
        Some(dot) if dot > 0 => name[dot + 1..].to_lowercase(),
        _ => String::new(),
    }
}

/// The kinds that the first bytes name outright.
fn from_signature(bytes: &[u8]) -> Option<DocumentKind> {
    let head = &bytes[..bytes.len().min(16)];
    let starts = |prefix: &[u8]| head.starts_with(prefix);
    let image = |format| Some(DocumentKind::Image { format });
    if starts(b"%PDF-") {
        return Some(DocumentKind::Pdf);
    }
    if starts(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        return image("png");
    }
    if starts(&[0xFF, 0xD8, 0xFF]) {
        return image("jpeg");
    }
    if starts(b"GIF87a") || starts(b"GIF89a") {
        return image("gif");
    }
    if starts(&[0x49, 0x49, 0x2A, 0x00]) || starts(&[0x4D, 0x4D, 0x00, 0x2A]) {
        return image("tiff");
    }
    if head.len() >= 12 && starts(b"RIFF") && &head[8..12] == b"WEBP" {
        return image("webp");
    }
    if head.len() >= 12
        && &head[4..8] == b"ftyp"
        && [b"heic", b"heix", b"hevc", b"mif1", b"msf1"]
            .contains(&&[head[8], head[9], head[10], head[11]])
    {
        return image("heic");
    }
    // "BM" alone is a weak signature (a text can start with it): the reserved words must be zero.
    if head.len() >= 14 && starts(b"BM") && head[6..10] == [0, 0, 0, 0] {
        return image("bmp");
    }
    None
}

/// A workbook extension with the signature of its container: a zip for `xlsx`, `xlsm` and
/// `ods`, a zip or a compound file for `xls`.
fn is_workbook(ext: &str, bytes: &[u8]) -> bool {
    WORKBOOKS.contains(&ext) && (bytes.starts_with(&ZIP) || bytes.starts_with(&CFB))
}

/// Text as the reader shows it: at most `FILE_BOUND` bytes of a body `total` bytes long.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Text {
    pub text: String,
    pub total: usize,
}

impl Text {
    /// True when the body was cut at the bound.
    pub fn is_cut(&self) -> bool {
        self.text.len() < self.total
    }

    /// `Cut at 25.2 MB of 30.0 MB.` when the body was cut.
    pub fn note(&self) -> Option<String> {
        self.is_cut().then(|| {
            format!(
                "Cut at {} of {}.",
                byte_text(self.text.len()),
                byte_text(self.total)
            )
        })
    }
}

/// The bytes as UTF-8 text, cut at `FILE_BOUND`. A cut never splits a character: a character
/// that the bound splits is left out whole. `None` when the bytes are not UTF-8.
pub fn decode_text(bytes: &[u8]) -> Option<Text> {
    decode_within(bytes, FILE_BOUND)
}

pub(crate) fn decode_within(bytes: &[u8], bound: usize) -> Option<Text> {
    utf8_within(bytes, bound).map(|text| Text {
        text: text.to_string(),
        total: bytes.len(),
    })
}

/// The text of the first `bound` bytes, backed off to a whole character; `None` when the bytes
/// are not UTF-8.
fn utf8_within(bytes: &[u8], bound: usize) -> Option<&str> {
    let head = &bytes[..bytes.len().min(bound)];
    match std::str::from_utf8(head) {
        Ok(text) => Some(text),
        // Only a cut body may end inside a character; then the character goes whole.
        Err(error) if head.len() < bytes.len() && error.error_len().is_none() => {
            std::str::from_utf8(&head[..error.valid_up_to()]).ok()
        }
        Err(_) => None,
    }
}

/// One sheet: its name and its rows of cell text, from the first row and column (`A1`). A row
/// holds its cells up to its last non-empty one, so rows can differ in length.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
    /// More rows exist than `SHEET_ROWS`.
    pub rows_cut: bool,
    /// A row had more cells than `SHEET_COLUMNS`.
    pub columns_cut: bool,
}

impl Sheet {
    /// The width of the widest row.
    pub fn columns(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }

    /// What the bounds left out, in words; `None` when the sheet is whole.
    pub fn note(&self) -> Option<String> {
        match (self.rows_cut, self.columns_cut) {
            (false, false) => None,
            (true, false) => Some(format!("Only the first {SHEET_ROWS} rows are shown.")),
            (false, true) => Some(format!("Only the first {SHEET_COLUMNS} columns are shown.")),
            (true, true) => Some(format!(
                "Only the first {SHEET_ROWS} rows and {SHEET_COLUMNS} columns are shown."
            )),
        }
    }
}

/// The sheets of a workbook, in the workbook's order. A delimited file is one sheet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Workbook {
    pub sheets: Vec<Sheet>,
}

/// What a workbook says when its format is one the reader holds as a whole range.
pub const DENSE_FORMAT: &str = "this viewer opens .xlsx, .xlsm, .csv and .tsv spreadsheets. It does not open .xls or .ods files";

/// The formats that calamine reads into one dense range (`xls`, `ods`): a file of a few
/// kilobytes can name a range of many gigabytes, and an allocation of that size ends the
/// process, which no `catch_unwind` stops. They are not opened.
fn is_dense(ext: &str, bytes: &[u8]) -> bool {
    ext == "xls" || ext == "ods" || bytes.starts_with(&CFB)
}

/// Reads a spreadsheet: `csv` and `tsv` as delimited text, `xlsx` and `xlsm` through calamine,
/// cell by cell. An `xls` or `ods` file is refused in words (`DENSE_FORMAT`). A workbook that
/// does not parse gives the reason in words, never a panic.
pub fn read_sheet(path: &str, bytes: &[u8]) -> Result<Workbook, String> {
    let ext = extension(path);
    let name = path.rsplit('/').next().unwrap_or(path).to_string();
    if DELIMITED.contains(&ext.as_str()) {
        let text = decode_text(bytes).ok_or("the file is not UTF-8 text")?;
        let delimiter = if ext == "tsv" { '\t' } else { ',' };
        return Ok(Workbook {
            sheets: vec![parse_delimited(&text.text, delimiter, &name)],
        });
    }
    if is_dense(&ext, bytes) {
        return Err(DENSE_FORMAT.to_string());
    }
    // A reader that panics on a malformed part still gives words.
    std::panic::catch_unwind(|| read_workbook(bytes))
        .unwrap_or_else(|_| Err("the reader stopped on a malformed part".to_string()))
        .map_err(|why| format!("the workbook could not be read: {why}"))
}

fn read_workbook(bytes: &[u8]) -> Result<Workbook, String> {
    use calamine::Reader;
    let words = |e: &dyn std::fmt::Display| e.to_string();
    let cursor = Cursor::new(bytes);
    let mut book: calamine::Xlsx<_> = calamine::Xlsx::new(cursor).map_err(|e| words(&e))?;
    let mut sheets = Vec::new();
    for name in book.sheet_names() {
        // Cell by cell, so a sheet that names a huge range never allocates it.
        let mut cells = book.worksheet_cells_reader(&name).map_err(|e| words(&e))?;
        let mut grid = Grid::new(&name);
        while let Some(cell) = cells.next_cell().map_err(|e| words(&e))? {
            let (row, column) = cell.get_position();
            let text = cell_text(&calamine::Data::from(cell.get_value().clone()));
            if row as usize >= SHEET_ROWS && !text.is_empty() {
                // Cells come row by row: the rest of the sheet is past the bound.
                grid.sheet.rows_cut = true;
                break;
            }
            grid.put(row as usize, column as usize, text);
        }
        sheets.push(grid.finish());
    }
    Ok(Workbook { sheets })
}

fn cell_text(value: &calamine::Data) -> String {
    value.to_string()
}

/// A sheet as its cells arrive, within the bounds. An empty cell takes no place.
struct Grid {
    sheet: Sheet,
}

impl Grid {
    fn new(name: &str) -> Grid {
        Grid {
            sheet: Sheet {
                name: name.to_string(),
                ..Sheet::default()
            },
        }
    }

    fn put(&mut self, row: usize, column: usize, text: String) {
        if text.is_empty() {
            return;
        }
        if row >= SHEET_ROWS {
            self.sheet.rows_cut = true;
            return;
        }
        if column >= SHEET_COLUMNS {
            self.sheet.columns_cut = true;
            return;
        }
        let rows = &mut self.sheet.rows;
        if rows.len() <= row {
            rows.resize_with(row + 1, Vec::new);
        }
        let cells = &mut rows[row];
        if cells.len() <= column {
            cells.resize_with(column + 1, String::new);
        }
        cells[column] = text;
    }

    fn finish(self) -> Sheet {
        self.sheet
    }
}

/// Delimited text as one sheet, by RFC 4180: a field in double quotes may hold the delimiter, a
/// line break and a doubled quote (`""` is one `"`). The reading is lenient: a quote inside an
/// unquoted field is kept as text, and a quote that never closes runs to the end. A line ends at
/// `\r\n`, `\n` or `\r`; a blank line is a row with no cells. A leading byte order mark is
/// dropped. Rows past `SHEET_ROWS` and cells past `SHEET_COLUMNS` are left out and said.
pub fn parse_delimited(text: &str, delimiter: char, name: &str) -> Sheet {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut sheet = Sheet {
        name: name.to_string(),
        ..Sheet::default()
    };
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    // In a quoted part; the field had a quoted part (so `""` is one empty cell).
    let (mut quoted, mut was_quoted) = (false, false);
    let mut chars = text.chars().peekable();
    let push_field = |row: &mut Vec<String>, field: &mut String, sheet: &mut Sheet| {
        if row.len() < SHEET_COLUMNS {
            row.push(std::mem::take(field));
        } else {
            sheet.columns_cut = true;
            field.clear();
        }
    };
    while let Some(c) = chars.next() {
        if quoted {
            if c != '"' {
                field.push(c);
            } else if chars.peek() == Some(&'"') {
                chars.next();
                field.push('"');
            } else {
                quoted = false;
            }
            continue;
        }
        match c {
            '"' if field.is_empty() && !was_quoted => (quoted, was_quoted) = (true, true),
            c if c == delimiter => {
                push_field(&mut row, &mut field, &mut sheet);
                was_quoted = false;
            }
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                if !row.is_empty() || !field.is_empty() || was_quoted {
                    push_field(&mut row, &mut field, &mut sheet);
                }
                was_quoted = false;
                if sheet.rows.len() == SHEET_ROWS {
                    sheet.rows_cut = true;
                    return sheet;
                }
                sheet.rows.push(std::mem::take(&mut row));
            }
            other => field.push(other),
        }
    }
    if !row.is_empty() || !field.is_empty() || was_quoted {
        push_field(&mut row, &mut field, &mut sheet);
        if sheet.rows.len() == SHEET_ROWS {
            sheet.rows_cut = true;
        } else {
            sheet.rows.push(row);
        }
    }
    sheet
}

/// A document read for the reader: one value per kind. A PDF and an image keep no copy of the
/// bytes; the caller has them.
#[derive(Clone, Debug, PartialEq)]
pub enum Document {
    Pdf,
    Image {
        format: &'static str,
    },
    Markdown(Text),
    /// The workbook, or why it could not be read.
    Sheet(Result<Workbook, String>),
    Text(Text),
    /// Bytes that are none of the other kinds: only their size is shown.
    Binary {
        bytes: usize,
    },
}

impl Document {
    pub fn read(path: &str, bytes: &[u8]) -> Document {
        let text = || decode_text(bytes).unwrap_or_default();
        match DocumentKind::of(path, bytes) {
            DocumentKind::Pdf => Document::Pdf,
            DocumentKind::Image { format } => Document::Image { format },
            DocumentKind::Markdown => Document::Markdown(text()),
            DocumentKind::Sheet => Document::Sheet(read_sheet(path, bytes)),
            DocumentKind::Text => Document::Text(text()),
            DocumentKind::Binary => Document::Binary { bytes: bytes.len() },
        }
    }
}

/// A size in bytes as the reader's chrome shows it: `812 B`, `24.3 KB`, `1.2 MB`, `2.50 GB`.
pub fn byte_text(bytes: usize) -> String {
    let value = bytes as f64;
    if value < 1e3 {
        format!("{bytes} B")
    } else if value < 1e6 {
        format!("{:.1} KB", value / 1e3)
    } else if value < 1e9 {
        format!("{:.1} MB", value / 1e6)
    } else {
        format!("{:.2} GB", value / 1e9)
    }
}

/// The documents the session's branches committed, as the brain read them in the workspace:
/// `base`, where the session began (`None` when the brain could not read the workspace), and
/// each branch that changed a path.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Artifacts {
    #[serde(deserialize_with = "lenient")]
    pub base: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub branches: Vec<ArtifactBranch>,
}

impl Artifacts {
    /// One row per path: the task branch's first, then the explores', each branch's paths in the
    /// brain's order.
    pub fn documents(&self) -> Vec<ArtifactDocument> {
        let (task, rest): (Vec<_>, Vec<_>) = self
            .branches
            .iter()
            .partition(|b| b.branch.starts_with("task/"));
        task.into_iter()
            .chain(rest)
            .flat_map(|branch| {
                branch.paths.iter().map(|path| ArtifactDocument {
                    branch: branch.branch.clone(),
                    path: path.clone(),
                    tip: branch.tip.clone(),
                })
            })
            .collect()
    }
}

/// One branch with changed paths: its ref (`task/<task>`, `explore/<task>/<n>`), its tip (the
/// cache key for its paths' bytes) and its changed paths, sorted, relative to the tree.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ArtifactBranch {
    #[serde(deserialize_with = "lenient")]
    pub branch: String,
    #[serde(deserialize_with = "lenient")]
    pub tip: String,
    #[serde(deserialize_with = "lenient")]
    pub paths: Vec<String>,
}

/// One document row: a path on a branch at its tip.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ArtifactDocument {
    pub branch: String,
    pub path: String,
    pub tip: String,
}

#[cfg(test)]
#[path = "document_tests.rs"]
mod tests;
