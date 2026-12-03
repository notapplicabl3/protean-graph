use super::*;

fn key(task: &str, branch: &str, path: &str, tip: &str) -> DocumentKey {
    DocumentKey {
        task: task.into(),
        branch: branch.into(),
        path: path.into(),
        tip: tip.into(),
    }
}

fn refused(status: u16, error: &str) -> Result<Vec<u8>, BrainError> {
    Err(BrainError::Refused {
        status,
        error: error.into(),
    })
}

#[test]
fn the_cache_key_is_task_branch_path_and_tip() {
    let mut cache = Documents::default();
    let a = key("task-1", "task/task-1", "notes.md", "t1");
    let generation = cache.begin(&a).expect("a first request goes out");
    assert_eq!(cache.state(&a), DocumentState::Loading);
    assert_eq!(cache.begin(&a), None, "a request on its way sends nothing");
    cache.answer(
        a.clone(),
        generation,
        DocumentState::from_answer(Ok(b"# notes".to_vec())),
    );
    assert_eq!(
        cache.state(&a),
        DocumentState::Ready(Arc::from(&b"# notes"[..]))
    );
    assert_eq!(cache.begin(&a), None, "the bytes are kept for the tip");
    // Each part of the key names other bytes.
    for other in [
        key("task-2", "task/task-1", "notes.md", "t1"),
        key("task-1", "explore/task-1/1", "notes.md", "t1"),
        key("task-1", "task/task-1", "other.md", "t1"),
        key("task-1", "task/task-1", "notes.md", "t2"),
    ] {
        assert_eq!(cache.state(&other), DocumentState::Absent);
        assert!(cache.begin(&other).is_some(), "{other:?}");
    }
}

#[test]
fn a_413_is_kept_and_any_other_failure_is_asked_again() {
    let mut cache = Documents::default();
    let big = key("t", "task/t", "big.pdf", "t1");
    let generation = cache.begin(&big).expect("asked");
    let words = "big.pdf is over the 25165824-byte bound";
    cache.answer(
        big.clone(),
        generation,
        DocumentState::from_answer(refused(413, words)),
    );
    assert_eq!(cache.state(&big), DocumentState::TooLarge(words.into()));
    assert_eq!(
        cache.begin(&big),
        None,
        "a 413 is a fact of the bytes at that tip"
    );
    let gone = key("t", "task/t", "gone.md", "t1");
    let generation = cache.begin(&gone).expect("asked");
    cache.answer(
        gone.clone(),
        generation,
        DocumentState::from_answer(refused(404, "not found")),
    );
    assert_eq!(
        cache.state(&gone),
        DocumentState::Failed("404: not found".into())
    );
    assert!(cache.begin(&gone).is_some(), "a 404 is asked again");
    let generation = cache.begin(&key("t", "b", "p", "x")).expect("asked");
    cache.answer(
        key("t", "b", "p", "x"),
        generation,
        DocumentState::from_answer(Err(BrainError::Transport("closed".into()))),
    );
    assert_eq!(
        cache.state(&key("t", "b", "p", "x")),
        DocumentState::Failed("no answer: closed".into())
    );
}

#[test]
fn a_drop_forgets_everything_and_a_late_answer_lands_in_nothing() {
    let mut cache = Documents::default();
    let a = key("t", "b", "a.md", "1");
    let b = key("t", "b", "b.md", "1");
    let first = cache.begin(&a).expect("asked");
    cache.answer(a.clone(), first, DocumentState::Ready(Arc::from(&b"a"[..])));
    let late = cache.begin(&b).expect("asked");
    // A reconnect: the answers stay, the fetch in flight goes.
    cache.forget_loading();
    assert!(cache.state(&a).is_kept());
    assert_eq!(cache.state(&b), DocumentState::Absent);
    cache.answer(b.clone(), late, DocumentState::Ready(Arc::from(&b"b"[..])));
    assert_eq!(
        cache.state(&b),
        DocumentState::Absent,
        "the old fetch's answer"
    );
    // A detach: everything goes.
    let again = cache.begin(&b).expect("asked again");
    cache.clear();
    assert_eq!(cache.state(&a), DocumentState::Absent);
    cache.answer(b.clone(), again, DocumentState::Ready(Arc::from(&b"b"[..])));
    assert_eq!(cache.state(&b), DocumentState::Absent);
}

#[test]
fn a_debug_line_holds_the_size_of_the_bytes_never_the_bytes() {
    let state = DocumentState::Ready(Arc::from(&b"SECRET-CONTENT"[..]));
    assert_eq!(format!("{state:?}"), "Ready(14 bytes)");
}

/// The review's finding: every fetched document kept its bytes for the life of the app.
#[test]
fn the_cache_keeps_the_bytes_of_the_newest_documents_only() {
    let mut cache = Documents::default();
    let keys: Vec<DocumentKey> = (0..KEPT_DOCUMENTS + 2)
        .map(|i| key("task-1", "task/task-1", &format!("doc-{i}.md"), "abc"))
        .collect();
    for k in &keys {
        let generation = cache.begin(k).expect("a new key is fetched");
        cache.answer(
            k.clone(),
            generation,
            DocumentState::Ready(Arc::from(&b"bytes"[..])),
        );
    }
    // The two that arrived first are gone, and the next request fetches them again.
    assert_eq!(cache.state(&keys[0]), DocumentState::Absent);
    assert_eq!(cache.state(&keys[1]), DocumentState::Absent);
    assert!(cache.begin(&keys[0]).is_some());
    // The newest stay, and nothing goes out for them.
    for k in &keys[2..] {
        assert!(cache.state(k).is_kept());
        assert!(cache.begin(k).is_none());
    }
}
