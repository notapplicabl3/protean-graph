use super::*;
use crate::brain::{BrainRoot, ConsoleEndpoint, ConsoleLookup};
use crate::models::Snapshot;
use crate::reads::DocumentKey;
use crate::session::SessionEvent;
use crate::test_support::live_pid;
use crate::wire::StreamLine;
use std::sync::Arc;
use std::time::Instant;

fn endpoint() -> ConsoleEndpoint {
    ConsoleEndpoint::for_tests(4242, live_pid() as i32, "task-1", "secret-token")
}

fn snapshot(task: &str, capabilities: &[&str]) -> Snapshot {
    Snapshot {
        task: task.into(),
        live: true,
        capabilities: capabilities.iter().map(|c| c.to_string()).collect(),
        ..Snapshot::default()
    }
}

/// A session attached to a stream whose first line is `first`, and the stream's attempt.
fn attached(first: Snapshot) -> (Session, Attempt) {
    let (mut session, effects) = Session::new(&BrainRoot::at("/brains/a"));
    let [Effect::ReadConsoleFile { read }] = effects[..] else {
        panic!("the first effect reads the file")
    };
    let effects = session.apply(SessionEvent::ConsoleRead {
        read,
        lookup: ConsoleLookup::Live(endpoint()),
        now: Instant::now(),
    });
    let [Effect::OpenStream { stream, .. }] = effects[..] else {
        panic!("a live file opens the stream")
    };
    session.apply(SessionEvent::Line {
        stream,
        line: StreamLine::Snapshot(Box::new(first)),
    });
    assert!(matches!(session.phase(), Phase::Attached { .. }));
    (session, stream)
}

fn row(path: &str, tip: &str) -> ArtifactDocument {
    ArtifactDocument {
        branch: "task/task-1".into(),
        path: path.into(),
        tip: tip.into(),
    }
}

/// The one document fetch in `effects`.
fn fetch(effects: &[Effect]) -> (DocumentKey, crate::reads::Generation) {
    match effects {
        [
            Effect::FetchDocument {
                key, generation, ..
            },
        ] => (key.clone(), *generation),
        other => panic!("one document fetch, not {other:?}"),
    }
}

#[test]
fn a_document_is_asked_once_and_kept_by_its_tip() {
    let (mut session, _) = attached(snapshot("task-1", &[]));
    let notes = row("notes.md", "t1");
    let (key, generation) = fetch(&session.request_document(&notes));
    assert_eq!(key.task, "task-1", "the key names the session shown");
    assert_eq!(session.document(&notes), DocumentState::Loading);
    assert!(session.request_document(&notes).is_empty(), "on its way");
    session.apply(SessionEvent::Document {
        key,
        generation,
        state: DocumentState::Ready(Arc::from(&b"# notes"[..])),
    });
    assert!(matches!(session.document(&notes), DocumentState::Ready(b) if &b[..] == b"# notes"));
    assert!(
        session.request_document(&notes).is_empty(),
        "kept for the tip"
    );
    // A new tip is other bytes.
    fetch(&session.request_document(&row("notes.md", "t2")));
    // A refusal other than 413 is asked again.
    let gone = row("gone.md", "t1");
    let (key, generation) = fetch(&session.request_document(&gone));
    session.apply(SessionEvent::Document {
        key,
        generation,
        state: DocumentState::Failed("404: not found".into()),
    });
    assert_eq!(
        session.document(&gone),
        DocumentState::Failed("404: not found".into())
    );
    fetch(&session.request_document(&gone));
}

#[test]
fn the_documents_go_when_the_session_detaches() {
    let (mut session, stream) = attached(snapshot("task-1", &[]));
    let notes = row("notes.md", "t1");
    let (key, generation) = fetch(&session.request_document(&notes));
    session.apply(SessionEvent::Document {
        key,
        generation,
        state: DocumentState::Ready(Arc::from(&b"x"[..])),
    });
    // Another session on the same console: its own documents only.
    session.apply(SessionEvent::Line {
        stream,
        line: StreamLine::Snapshot(Box::new(snapshot("task-2", &[]))),
    });
    assert_eq!(session.document(&notes), DocumentState::Absent);
    let (late, generation) = fetch(&session.request_document(&notes));
    // The run ends: the brain is gone, and so are the documents; a late answer lands in nothing.
    session.apply(SessionEvent::StreamEnded {
        stream,
        reason: "the stream ended".into(),
        lookup: ConsoleLookup::Missing {
            task: "task-2".into(),
        },
        now: Instant::now(),
    });
    assert!(matches!(session.phase(), Phase::Ended { .. }));
    session.apply(SessionEvent::Document {
        key: late,
        generation,
        state: DocumentState::Ready(Arc::from(&b"late"[..])),
    });
    assert_eq!(session.document(&notes), DocumentState::Absent);
    // With no live brain, a request fails at once and sends nothing.
    assert!(session.request_document(&notes).is_empty());
    assert_eq!(
        session.document(&notes),
        DocumentState::Failed("no live brain is attached".into())
    );
}

#[test]
fn a_history_page_is_asked_only_when_the_brain_lists_history() {
    let (mut old, _) = attached(snapshot("task-1", &[]));
    assert!(
        old.request_history(HistorySource::Log, HistoryCursor::Newest, None)
            .is_empty(),
        "an older brain is never asked"
    );
    let (mut session, _) = attached(snapshot("task-1", &["history"]));
    let ask = |session: &mut Session, cursor| match &session.request_history(
        HistorySource::Transcript,
        cursor,
        Some(50),
    )[..]
    {
        [
            Effect::FetchHistory {
                ticket,
                source: HistorySource::Transcript,
                cursor: c,
                limit: Some(50),
                ..
            },
        ] if *c == cursor => *ticket,
        other => panic!("one history fetch, not {other:?}"),
    };
    let first = ask(&mut session, HistoryCursor::Newest);
    let second = ask(&mut session, HistoryCursor::Before(4096));
    let page = HistoryPage {
        task: "task-1".into(),
        source: "transcript".into(),
        size: 4096,
        ..HistoryPage::default()
    };
    // The older request's answer is not the page shown.
    session.apply(SessionEvent::History {
        ticket: first,
        source: HistorySource::Transcript,
        result: Ok(page.clone()),
    });
    assert_eq!(session.history_page(HistorySource::Transcript), None);
    session.apply(SessionEvent::History {
        ticket: second,
        source: HistorySource::Transcript,
        result: Err(BrainError::Refused {
            status: 409,
            error: "offset 4096 is past the end of transcript (100 bytes)".into(),
        }),
    });
    assert_eq!(
        session.history_page(HistorySource::Transcript),
        Some(&Err(
            "409: offset 4096 is past the end of transcript (100 bytes)".to_string()
        ))
    );
    assert_eq!(session.history_page(HistorySource::Log), None);
    let third = ask(&mut session, HistoryCursor::Newest);
    session.apply(SessionEvent::History {
        ticket: third,
        source: HistorySource::Transcript,
        result: Ok(page.clone()),
    });
    assert_eq!(
        session.history_page(HistorySource::Transcript),
        Some(&Ok(page))
    );
}
