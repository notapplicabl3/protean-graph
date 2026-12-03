use super::*;
use crate::lobby::LobbyEvent;
use crate::models::{SessionIndex, SessionSummary};
use crate::reads::Generation;
use std::time::Instant;

/// A lobby attached with an index that lists `capabilities`.
fn lobby(capabilities: &[&str]) -> Lobby {
    let mut lobby = Lobby::new();
    lobby.apply(LobbyEvent::Index {
        index: SessionIndex {
            current: None,
            sessions: vec![SessionSummary {
                task: "task-1".into(),
                ..SessionSummary::default()
            }],
            capabilities: capabilities.iter().map(|c| c.to_string()).collect(),
        },
        now: Instant::now(),
    });
    lobby
}

fn row(path: &str) -> ArtifactDocument {
    ArtifactDocument {
        branch: "task/task-1".into(),
        path: path.into(),
        tip: "t1".into(),
    }
}

#[test]
fn a_capability_that_is_absent_sends_nothing() {
    let mut old = lobby(&[]);
    assert!(old.fetch_memory("protean").is_empty());
    assert!(old.fetch_projects().is_empty());
    assert!(
        old.request_history(
            "task-1",
            HistorySource::Transcript,
            HistoryCursor::Newest,
            None
        )
        .is_empty()
    );
    // `/file` is a frozen route: it needs no capability.
    assert_eq!(old.request_document("task-1", &row("a.md")).len(), 1);
    // No index at all is an older lobby too.
    let mut none = Lobby::new();
    assert!(none.fetch_memory("protean").is_empty());
    assert!(none.fetch_projects().is_empty());
}

#[test]
fn memory_is_asked_once_per_named_project_and_a_failure_keeps_the_last_list() {
    let mut lobby = lobby(&["memory"]);
    assert!(
        lobby.fetch_memory("_root").is_empty(),
        "no memory of scratch"
    );
    assert!(lobby.fetch_memory(" ").is_empty());
    assert_eq!(
        lobby.fetch_memory("protean"),
        vec![LobbyEffect::FetchMemory {
            project: "protean".into()
        }]
    );
    assert!(lobby.fetch_memory("protean").is_empty(), "one at a time");
    let entry = MemoryEntry {
        session: "task-0".into(),
        event: "rest".into(),
        ..MemoryEntry::default()
    };
    lobby.apply(LobbyEvent::Memory {
        project: "protean".into(),
        result: Ok(MemoryIndex {
            project: "protean".into(),
            sessions: vec![entry.clone()],
        }),
    });
    assert_eq!(lobby.memory("protean"), Some(&[entry.clone()][..]));
    assert_eq!(lobby.memory("other"), None);
    assert_eq!(
        lobby.fetch_memory("protean").len(),
        1,
        "asked again on a later call"
    );
    lobby.apply(LobbyEvent::Memory {
        project: "protean".into(),
        result: Err(BrainError::Transport("closed".into())),
    });
    assert_eq!(lobby.memory("protean"), Some(&[entry][..]));
}

#[test]
fn the_projects_are_asked_while_the_lobby_lists_them() {
    let mut lobby = lobby(&["projects"]);
    assert_eq!(lobby.fetch_projects(), vec![LobbyEffect::FetchProjects]);
    assert!(lobby.fetch_projects().is_empty(), "one at a time");
    lobby.apply(LobbyEvent::Projects {
        result: Err(BrainError::Refused {
            status: 500,
            error: "operator profile: no projects object".into(),
        }),
    });
    assert_eq!(
        lobby.projects(),
        Some(&Err("500: operator profile: no projects object".to_string()))
    );
    lobby.fetch_projects();
    let project = ProjectEntry {
        name: "protean".into(),
        repo: "/r/protean".into(),
        sessions: 3,
    };
    lobby.apply(LobbyEvent::Projects {
        result: Ok(ProjectIndex {
            projects: vec![project.clone()],
        }),
    });
    assert_eq!(lobby.projects(), Some(&Ok(vec![project])));
}

#[test]
fn a_lobby_document_is_kept_by_task_and_dropped_when_the_lobby_goes() {
    let mut lobby = lobby(&[]);
    let notes = row("notes.md");
    let [LobbyEffect::FetchDocument { key, generation }] =
        &lobby.request_document("task-1", &notes)[..]
    else {
        panic!("one fetch")
    };
    let (key, generation): (DocumentKey, Generation) = (key.clone(), *generation);
    assert_eq!(key.task, "task-1");
    assert!(
        lobby.request_document("task-1", &notes).is_empty(),
        "on its way"
    );
    assert_eq!(
        lobby.request_document("task-2", &notes).len(),
        1,
        "another session"
    );
    lobby.apply(LobbyEvent::Document {
        key,
        generation,
        state: DocumentState::TooLarge("notes.md is over the 25165824-byte bound".into()),
    });
    assert!(
        lobby.request_document("task-1", &notes).is_empty(),
        "a 413 is kept"
    );
    assert_eq!(
        lobby.document("task-1", &notes),
        DocumentState::TooLarge("notes.md is over the 25165824-byte bound".into())
    );
    lobby.apply(LobbyEvent::Absent {
        reason: "no lobby.json: run protean lobby".into(),
        now: Instant::now(),
    });
    assert_eq!(lobby.document("task-2", &notes), DocumentState::Absent);
    assert!(lobby.request_document("task-1", &notes).is_empty());
    assert_eq!(
        lobby.document("task-1", &notes),
        DocumentState::Failed("no lobby is attached".into())
    );
}

#[test]
fn history_pages_are_kept_per_task_and_source() {
    let mut lobby = lobby(&["history"]);
    assert_eq!(
        lobby.request_history(
            "task-1",
            HistorySource::Transcript,
            HistoryCursor::After(10),
            Some(5)
        ),
        vec![LobbyEffect::FetchHistory {
            task: "task-1".into(),
            source: HistorySource::Transcript,
            cursor: HistoryCursor::After(10),
            limit: Some(5)
        }]
    );
    let page = |source: &str| HistoryPage {
        task: "task-1".into(),
        source: source.into(),
        ..HistoryPage::default()
    };
    lobby.apply(LobbyEvent::History {
        task: "task-1".into(),
        source: HistorySource::Transcript,
        result: Ok(page("transcript")),
    });
    lobby.apply(LobbyEvent::History {
        task: "task-1".into(),
        source: HistorySource::Log,
        result: Ok(page("log")),
    });
    assert_eq!(
        lobby.history_page("task-1", HistorySource::Transcript),
        Some(&Ok(page("transcript")))
    );
    assert_eq!(
        lobby.page("task-1"),
        Some(&Ok(page("log"))),
        "page is the log's"
    );
    assert_eq!(lobby.history_page("task-2", HistorySource::Log), None);
}
