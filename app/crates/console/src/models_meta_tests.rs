//! A summary reads the three keys of the capability `meta`, and reads without them as before; the
//! answer of `POST /session/meta` reads leniently.

use super::*;
use crate::models::{SessionIndex, SessionSummary};

const META: &str = include_str!("../fixtures/lobby-meta.json");
const HOME: &str = include_str!("../fixtures/lobby-home.json");

#[test]
fn a_summary_reads_the_title_the_pin_and_the_archive_mark() {
    let index: SessionIndex = serde_json::from_str(META).expect("the fixture reads");
    assert!(index.supports("meta"));
    let first = &index.sessions[0];
    assert_eq!(first.title.as_deref(), Some("Tick band drift"));
    assert!(first.pinned && !first.archived);
    let archived = &index.sessions[2];
    assert_eq!(archived.title, None, "a null title is none");
    assert!(archived.archived && !archived.pinned);
    assert_eq!(index.sessions[5].title.as_deref(), Some(""));
}

#[test]
fn a_summary_without_the_keys_reads_as_before() {
    let index: SessionIndex = serde_json::from_str(HOME).expect("the fixture reads");
    assert!(!index.supports("meta"));
    for summary in &index.sessions {
        assert_eq!(summary.title, None);
        assert!(!summary.pinned && !summary.archived);
    }
    // A value of another shape reads as its default, as the lobby reads a bad meta.json.
    let odd: SessionSummary =
        serde_json::from_str(r#"{"task": "t", "title": 7, "pinned": "yes", "archived": null}"#)
            .expect("a summary reads");
    assert_eq!((odd.title, odd.pinned, odd.archived), (None, false, false));
}

#[test]
fn the_answer_reads_leniently() {
    let meta: SessionMeta =
        serde_json::from_str(r#"{"title": "Ledger formats", "pinned": true, "archived": false}"#)
            .expect("an answer reads");
    assert_eq!(
        meta,
        SessionMeta {
            title: Some("Ledger formats".into()),
            pinned: true,
            archived: false,
        }
    );
    let removed: SessionMeta =
        serde_json::from_str(r#"{"title": null, "pinned": 1, "extra": "x"}"#).expect("reads");
    assert_eq!(removed, SessionMeta::default());
}
