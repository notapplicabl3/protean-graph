//! The size rule of this repository: "Files stay under 800 non-test lines; tests sit beside their
//! module as `*_tests.rs`" (`CLAUDE.md` § Rules). These tests apply the rule to each `.rs` file
//! under `crates/*/src`. So a change that puts a source file over the cap fails here until code
//! moves into a sibling module. A test file has no cap.
//!
//! The two records that each session reads first have a cap in bytes (`CLAUDE.md` § Rules): the
//! map `CLAUDE.md` and the present `docs/STATE.md`. The history goes to `docs/LOG.md`, which has no
//! cap. A clone without `docs/STATE.md` skips the test of the caps: it returns at once and prints
//! one line that says why.

use std::path::Path;

/// The most lines that a source file can have.
const CAP: usize = 800;

const HOW: &str = "move code into a sibling module, and keep each public path with a `pub use` \
                   (the rule is in CLAUDE.md)";

/// The count of lines of a file: the count of `wc -l`, which the repository's records use. It is
/// the number of newline bytes, so a last line with no newline does not count, and the
/// declaration of a module's tests counts.
fn line_count(bytes: &[u8]) -> usize {
    bytes.iter().filter(|&&byte| byte == b'\n').count()
}

/// A test file is a file named `*_tests.rs` or a file under a `tests/` folder. Each other file is
/// source, `test_support.rs` too.
fn is_test_file(path: &str) -> bool {
    let mut parts: Vec<&str> = path.split('/').collect();
    let name = parts.pop().unwrap_or_default();
    name.ends_with("_tests.rs") || parts.contains(&"tests")
}

/// The rule: one problem text for each source file of more than `CAP` lines. Each file comes with
/// its path and its count by `line_count`.
fn problems(files: &[(String, usize)]) -> Vec<String> {
    files
        .iter()
        .filter(|(path, lines)| *lines > CAP && !is_test_file(path))
        .map(|(path, lines)| format!("{path} has {lines} lines, more than {CAP}"))
        .collect()
}

/// Each `.rs` file under `crates/*/src`, by its path from the repository's root, with its count.
fn tree() -> Vec<(String, usize)> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&crates).expect("crates/ reads") {
        let entry = entry.expect("an entry of crates/ reads");
        let src = entry.path().join("src");
        if src.is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            walk(&src, &format!("crates/{name}/src"), &mut files);
        }
    }
    files.sort();
    files
}

fn walk(folder: &Path, shown: &str, files: &mut Vec<(String, usize)>) {
    for entry in std::fs::read_dir(folder).expect("a source folder reads") {
        let entry = entry.expect("an entry of a source folder reads");
        let name = entry.file_name().to_string_lossy().into_owned();
        let shown = format!("{shown}/{name}");
        let path = entry.path();
        if path.is_dir() {
            walk(&path, &shown, files);
        } else if name.ends_with(".rs") {
            let bytes = std::fs::read(&path).expect("a source file reads");
            files.push((shown, line_count(&bytes)));
        }
    }
}

fn one(path: &str, lines: usize) -> Vec<(String, usize)> {
    vec![(path.to_string(), lines)]
}

#[test]
fn a_source_file_of_801_lines_is_a_problem() {
    assert_eq!(
        problems(&one("crates/console/src/models.rs", 801)),
        ["crates/console/src/models.rs has 801 lines, more than 800"]
    );
}

#[test]
fn a_source_file_of_800_lines_is_not_a_problem() {
    assert!(problems(&one("crates/console/src/models.rs", 800)).is_empty());
}

#[test]
fn a_test_file_of_2000_lines_is_not_a_problem() {
    for path in [
        "crates/console/src/models_tests.rs",
        "crates/app/src/viewer/scroll_tests.rs",
        "crates/app/tests/live_dry.rs",
        "crates/console/src/tests/scratch.rs",
    ] {
        assert!(
            problems(&one(path, 2000)).is_empty(),
            "{path} is a test file"
        );
    }
}

#[test]
fn test_support_is_a_source_file() {
    assert_eq!(
        problems(&one("crates/console/src/test_support.rs", 801)).len(),
        1
    );
}

#[test]
fn a_line_counts_as_wc_counts_it() {
    assert_eq!(line_count(b""), 0);
    assert_eq!(line_count(b"one\ntwo\n"), 2);
    assert_eq!(line_count(b"one\ntwo"), 1);
    assert_eq!(line_count(b"\n\n\n"), 3);
}

#[test]
fn each_source_file_of_the_app_has_800_lines_at_most() {
    let files = tree();
    for known in ["crates/console/src/lib.rs", "crates/app/src/main.rs"] {
        assert!(
            files.iter().any(|(path, _)| path == known),
            "the scan does not find {known}, so it does not read the tree"
        );
    }
    let found = problems(&files);
    assert!(found.is_empty(), "{}; {HOW}", found.join("; "));
}

/// The records with a cap, each with its most bytes: the map and the present.
const RECORDS: [(&str, usize); 2] = [("CLAUDE.md", 14_000), ("docs/STATE.md", 24_000)];

/// One problem text for a record of more than `cap` bytes.
fn record_problem(name: &str, bytes: usize, cap: usize) -> Option<String> {
    (bytes > cap).then(|| {
        format!(
            "{name} has {bytes} bytes, more than {cap}; move a dated entry to docs/LOG.md, \
             and keep only the present"
        )
    })
}

#[test]
fn a_record_over_its_cap_is_a_problem_and_one_at_its_cap_is_not() {
    assert_eq!(
        record_problem("docs/STATE.md", 24_001, 24_000),
        Some(
            "docs/STATE.md has 24001 bytes, more than 24000; move a dated entry to docs/LOG.md, \
             and keep only the present"
                .to_string()
        )
    );
    assert_eq!(record_problem("docs/STATE.md", 24_000, 24_000), None);
    assert_eq!(record_problem("CLAUDE.md", 0, 14_000), None);
}

#[test]
fn the_map_and_the_present_are_under_their_caps() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if !root.join("docs/STATE.md").is_file() {
        println!(
            "skipped: this clone has no docs/STATE.md, so the caps of the records do not apply"
        );
        return;
    }
    for (name, cap) in RECORDS {
        let bytes = std::fs::read(root.join(name))
            .unwrap_or_else(|error| panic!("{name} does not read: {error}"))
            .len();
        assert_eq!(record_problem(name, bytes, cap), None);
    }
}
