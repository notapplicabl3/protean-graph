use super::*;
use crate::models::{ChatTurn, Snapshot};
use crate::test_support::fixture;

#[test]
fn a_list_reads_each_file_and_the_three_limits() {
    let index: FileIndex = serde_json::from_str(&fixture("files-list.json")).expect("a list");
    assert_eq!(index.files.len(), 4);
    assert_eq!(index.bytes, 2_421_076);
    assert_eq!(
        index.limits(),
        Some(FileLimits {
            max_files: 20,
            max_bytes: 104_857_600,
            file_max_bytes: 25_165_824,
        })
    );
    let first = &index.files[0];
    assert_eq!(
        (first.id.as_str(), first.name.as_str(), first.bytes),
        ("f1", "brief.pdf", 482_133)
    );
    assert_eq!(first.when, "2026-10-18T09:00:12+00:00");
    assert_eq!(first.sha256.len(), 64);
    let kinds: Vec<FileKind> = index.files.iter().map(FileEntry::kind).collect();
    assert_eq!(
        kinds,
        [
            FileKind::Pdf,
            FileKind::Image,
            FileKind::Text,
            FileKind::Other
        ]
    );
    assert_eq!(index.file("f3").map(|f| f.name.as_str()), Some("notes.md"));
    assert_eq!(index.file("f9"), None);
}

#[test]
fn an_answer_with_none_of_the_keys_reads_as_the_defaults() {
    let index: FileIndex = serde_json::from_str("{}").expect("an empty object");
    assert_eq!(index, FileIndex::default());
    assert_eq!(index.limits(), None, "no limit is guessed");
    let file: FileEntry = serde_json::from_str("{}").expect("an empty file");
    assert_eq!(file, FileEntry::default());
    assert_eq!(file.kind(), FileKind::Other);
    let uploaded: Uploaded = serde_json::from_str("{}").expect("an empty upload answer");
    assert_eq!(uploaded.file, None);
    let thought: Thought = serde_json::from_str("{}").expect("an empty thought");
    assert!(thought.files.is_empty());
    let turn: ChatTurn = serde_json::from_str("{}").expect("an empty turn");
    assert!(turn.files.is_empty());
}

#[test]
fn a_field_of_another_type_reads_as_its_default() {
    let index: FileIndex = serde_json::from_str(
        r#"{"files": "none", "bytes": -3, "max_files": "20", "max_bytes": 104857600,
            "file_max_bytes": 25165824}"#,
    )
    .expect("a lenient list");
    assert!(index.files.is_empty());
    assert_eq!(index.bytes, 0);
    assert_eq!(index.limits(), None, "a limit of another type is no limit");
    let uploaded: Uploaded =
        serde_json::from_str(r#"{"file": ["f1"]}"#).expect("a list in place of the file");
    assert_eq!(uploaded.file, None, "only an object is a file");
    let file: FileEntry =
        serde_json::from_str(r#"{"id": "f2", "kind": "spreadsheet", "bytes": 2.5}"#)
            .expect("a file");
    assert_eq!((file.kind(), file.bytes), (FileKind::Other, 0));
}

#[test]
fn an_upload_answer_reads_its_file_and_a_staged_id() {
    let uploaded: Uploaded = serde_json::from_str(
        r#"{"file": {"id": "s1", "name": "a b.txt", "bytes": 5, "kind": "text",
            "sha256": "abc", "when": "2026-10-18T09:00:00+00:00"}}"#,
    )
    .expect("an answer");
    let file = uploaded.file.expect("a file");
    assert_eq!((file.id.as_str(), file.name.as_str()), ("s1", "a b.txt"));
    assert_eq!((file.bytes, file.kind()), (5, FileKind::Text));
}

#[test]
fn a_thought_and_a_chat_turn_keep_the_ids_of_their_files() {
    let snapshot: Snapshot = serde_json::from_str(
        r#"{"task": "t", "thoughts": [
            {"text": "Read the brief.", "created": "2026-10-18T09:00:20+00:00",
             "actor": "console", "files": ["f1", "f2"]},
            {"text": "Go on.", "created": "2026-10-18T09:00:30+00:00", "actor": "console"}
        ]}"#,
    )
    .expect("a snapshot");
    assert_eq!(snapshot.thoughts[0].files, ["f1", "f2"]);
    assert!(
        snapshot.thoughts[1].files.is_empty(),
        "a thought from before files"
    );
    let turn: ChatTurn = serde_json::from_str(
        r#"{"when": "2026-10-18T09:00:40+00:00", "who": "operator", "text": "What is in it?",
            "files": ["f3"]}"#,
    )
    .expect("a turn");
    assert_eq!(turn.files, ["f3"]);
}

#[test]
fn each_kind_has_one_word() {
    assert_eq!(FileKind::parse("pdf").label(), "PDF");
    assert_eq!(FileKind::parse("image").label(), "Image");
    assert_eq!(FileKind::parse("text").label(), "Text");
    assert_eq!(FileKind::parse("other").label(), "File");
    assert_eq!(
        FileKind::parse("PDF"),
        FileKind::Other,
        "the wire's words are lower case"
    );
}
