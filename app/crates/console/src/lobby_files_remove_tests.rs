//! A chip's remove button and the lobby's copy (leg C2's follow-up): a file that the draft itself
//! sent to the session, and that no thought and no chat turn names, is removed from the session
//! too, with no confirmation. Each case runs the effects of the press against the fake server, as
//! the driver does, and reads back what the lobby was asked.

use super::*;
use crate::brain::{BrainRoot, ConsoleEndpoint, ConsoleLookup, LobbyEndpoint};
use crate::chat_key::{ChatKey, FileStore};
use crate::lobby::{LobbyEvent, LobbyStep};
use crate::models::{ChatLog, ChatTurn, SessionIndex, SessionSummary, Thought};
use crate::session::{Effect, PressStep, Session, SessionEvent};
use crate::test_support::{FakeServer, Request, fixture, live_pid, respond};
use crate::wire::{LobbyClient, StreamLine};
use std::time::Instant;

const TASK: &str = "task-1";

/// A lobby that lists `files`, `chat` and `chat_stream`, with the configured limits landed.
fn lobby() -> Lobby {
    let mut lobby = Lobby::new();
    let effects = lobby.apply(LobbyEvent::Index {
        index: SessionIndex {
            current: Some(TASK.into()),
            sessions: vec![SessionSummary {
                task: TASK.into(),
                live: true,
                ..SessionSummary::default()
            }],
            capabilities: vec!["files".into(), "chat".into(), "chat_stream".into()],
        },
        now: Instant::now(),
    });
    let [
        LobbyEffect::Files(FilesEffect::List {
            store: None,
            ticket,
        }),
    ] = effects[..]
    else {
        panic!("one read of the limits: {effects:?}")
    };
    lobby.apply(LobbyEvent::Files(FilesEvent::Listed {
        store: None,
        ticket,
        result: Ok(serde_json::from_str(&fixture("files-limits.json")).expect("the limits")),
    }));
    lobby
}

/// A live session of `TASK` whose snapshot holds `thoughts` (each with its file ids).
fn session(thoughts: &[&[&str]]) -> Session {
    let (mut session, effects) = Session::new(&BrainRoot::at("/brains/a"));
    let [Effect::ReadConsoleFile { read }] = effects[..] else {
        panic!("the first effect reads the file")
    };
    let endpoint = ConsoleEndpoint::for_tests(4242, live_pid() as i32, TASK, "secret-token");
    let effects = session.apply(SessionEvent::ConsoleRead {
        read,
        lookup: ConsoleLookup::Live(endpoint),
        now: Instant::now(),
    });
    let [Effect::OpenStream { stream, .. }] = effects[..] else {
        panic!("a live file opens the stream")
    };
    session.apply(SessionEvent::Line {
        stream,
        line: StreamLine::Snapshot(Box::new(Snapshot {
            task: TASK.into(),
            live: true,
            mode_text: "auto".into(),
            capabilities: vec!["files".into()],
            thoughts: thoughts
                .iter()
                .map(|files| Thought {
                    text: "Use it.".into(),
                    files: files.iter().map(|f| f.to_string()).collect(),
                    ..Thought::default()
                })
                .collect(),
            ..Snapshot::default()
        })),
    });
    session
}

/// One file of `name` in `composer`'s draft, which the lobby kept as `id`: its chip.
fn attach(lobby: &mut Lobby, composer: &Composer, session: Option<&Snapshot>, id: &str) -> u64 {
    let effects = lobby
        .attach_bytes(
            composer,
            "a.txt",
            Payload(b"hello".to_vec().into()),
            session,
        )
        .expect("the attach works");
    let local = effects
        .iter()
        .find_map(|e| match e {
            LobbyEffect::Files(FilesEffect::Upload { local, .. }) => Some(*local),
            _ => None,
        })
        .expect("one upload");
    lobby.apply(LobbyEvent::Files(FilesEvent::Uploaded {
        composer: composer.clone(),
        local,
        result: Ok(FileEntry {
            id: id.into(),
            name: "a.txt".into(),
            bytes: 5,
            kind_text: "text".into(),
            ..FileEntry::default()
        }),
    }));
    local
}

/// The removals in `effects`, sent to a fake lobby as the driver sends them: what it was asked.
fn sent(lobby: &mut Lobby, effects: Vec<LobbyEffect>) -> Vec<Request> {
    let server = FakeServer::start(|_, stream| {
        respond(
            stream,
            200,
            r#"{"removed": {"id": "f1", "when": "2026-10-18T09:05:00+00:00"}}"#,
        )
    });
    let client = LobbyClient::new(LobbyEndpoint::for_tests(
        server.port,
        live_pid() as i32,
        "tok-SECRET",
    ));
    for effect in effects {
        if let LobbyEffect::Files(FilesEffect::Remove { store, id }) = effect {
            let result = client.remove_file(&store, &id);
            lobby.apply(LobbyEvent::Files(FilesEvent::Removed { store, id, result }));
        }
    }
    server.requests()
}

fn removal(requests: &[Request]) -> Vec<(String, serde_json::Value)> {
    requests
        .iter()
        .map(|r| {
            (
                format!("{} {}", r.method, r.path),
                serde_json::from_slice(&r.body).unwrap_or_default(),
            )
        })
        .collect()
}

#[test]
fn a_thoughts_chip_that_no_thought_names_is_removed_from_the_session_with_no_confirmation() {
    let mut lobby = lobby();
    let session = session(&[&["f9"]]);
    let thought = Composer::Thought(TASK.into());
    let local = attach(&mut lobby, &thought, session.snapshot(), "f1");
    let effects = lobby.remove_draft_file(&thought, local, session.snapshot());
    assert!(lobby.draft(&thought).is_some_and(AttachDraft::is_empty));
    assert!(lobby.remove_confirmation().is_none(), "no confirmation");
    assert!(lobby.is_removing(&FileStore::session(TASK), "f1"));
    let requests = sent(&mut lobby, effects);
    assert_eq!(
        removal(&requests),
        [(
            "POST /files/remove".to_string(),
            serde_json::json!({"task": TASK, "id": "f1"})
        )]
    );
    assert!(
        !lobby.is_removing(&FileStore::session(TASK), "f1"),
        "the answer landed"
    );
    assert!(lobby.take_file_notices().is_empty(), "it went");
}

#[test]
fn a_file_that_a_thought_or_the_seed_names_is_never_removed_this_way() {
    let mut lobby = lobby();
    let session = session(&[&["f1"]]);
    let thought = Composer::Thought(TASK.into());
    let local = attach(&mut lobby, &thought, session.snapshot(), "f1");
    let effects = lobby.remove_draft_file(&thought, local, session.snapshot());
    assert!(
        lobby.draft(&thought).is_some_and(AttachDraft::is_empty),
        "the chip goes"
    );
    assert!(sent(&mut lobby, effects).is_empty(), "the lobby keeps it");
    // The seed's files count as a thought's.
    let mut snapshot = session.snapshot().cloned().expect("a snapshot");
    snapshot.thoughts.clear();
    snapshot.thought = Some(crate::models::ThoughtRecord {
        files: vec!["f2".into()],
        ..Default::default()
    });
    let local = attach(&mut lobby, &thought, Some(&snapshot), "f2");
    let effects = lobby.remove_draft_file(&thought, local, Some(&snapshot));
    assert!(sent(&mut lobby, effects).is_empty());
    // Without the session's snapshot the app cannot know: it keeps the copy.
    let local = attach(&mut lobby, &thought, session.snapshot(), "f3");
    let effects = lobby.remove_draft_file(&thought, local, None);
    assert!(sent(&mut lobby, effects).is_empty());
}

#[test]
fn a_file_on_a_send_that_waits_for_its_answer_stays() {
    let mut lobby = lobby();
    let mut session = session(&[]);
    let thought = Composer::Thought(TASK.into());
    let local = attach(&mut lobby, &thought, session.snapshot(), "f1");
    let crate::session::PressStep::Sent { .. } = send_think(&mut lobby, &mut session, "Use it.")
    else {
        panic!("the thought goes")
    };
    let effects = lobby.remove_draft_file(&thought, local, session.snapshot());
    assert!(
        sent(&mut lobby, effects).is_empty(),
        "the thought may name it"
    );
}

#[test]
fn a_chats_chip_is_removed_unless_a_chat_turn_names_it() {
    let mut lobby = lobby();
    let chat = Composer::Chat(ChatKey::main(TASK));
    let read = lobby.open_chat(&ChatKey::main(TASK));
    let [LobbyEffect::FetchChat { ticket, .. }] = read[..] else {
        panic!("one read")
    };
    let mut log = ChatLog::default();
    log.turns.push(ChatTurn {
        files: vec!["f1".into()],
        ..ChatTurn::operator("What is in it?")
    });
    lobby.apply(LobbyEvent::ChatRead {
        key: ChatKey::main(TASK),
        ticket,
        result: Ok(log),
    });
    // A turn names f1: the chip goes, the lobby keeps the file.
    let local = attach(&mut lobby, &chat, None, "f1");
    let effects = lobby.remove_draft_file(&chat, local, None);
    assert!(sent(&mut lobby, effects).is_empty());
    // No turn names f2: the lobby removes it.
    let local = attach(&mut lobby, &chat, None, "f2");
    let effects = lobby.remove_draft_file(&chat, local, None);
    assert_eq!(
        removal(&sent(&mut lobby, effects)),
        [(
            "POST /files/remove".to_string(),
            serde_json::json!({"task": TASK, "id": "f2"})
        )]
    );
    // A question that the lobby took names its files: they leave the draft and stay.
    let local = attach(&mut lobby, &chat, None, "f3");
    let LobbyStep::Sent { .. } = lobby.chat(&ChatKey::main(TASK), "And this?", 0.0) else {
        panic!("the question goes")
    };
    let effects = lobby.remove_draft_file(&chat, local, None);
    assert!(sent(&mut lobby, effects).is_empty());
}

#[test]
fn a_staged_file_on_home_leaves_the_draft_only() {
    let mut lobby = lobby();
    let local = attach(&mut lobby, &Composer::Home, None, "s1");
    let effects = lobby.remove_draft_file(&Composer::Home, local, None);
    assert!(effects.is_empty(), "no remove route for a staged file");
    assert!(sent(&mut lobby, effects).is_empty());
    assert!(
        lobby
            .draft(&Composer::Home)
            .is_some_and(AttachDraft::is_empty)
    );
}

/// The upload's press in `effects`: the chip's place in its draft.
fn uploading(effects: &[LobbyEffect]) -> u64 {
    effects
        .iter()
        .find_map(|e| match e {
            LobbyEffect::Files(FilesEffect::Upload { local, .. }) => Some(*local),
            _ => None,
        })
        .expect("one upload")
}

fn kept(id: &str) -> FileEntry {
    FileEntry {
        id: id.into(),
        name: "a.txt".into(),
        bytes: 5,
        kind_text: "text".into(),
        ..FileEntry::default()
    }
}

fn removed(id: &str) -> (String, serde_json::Value) {
    (
        "POST /files/remove".to_string(),
        serde_json::json!({"task": TASK, "id": id}),
    )
}

#[test]
fn a_chip_removed_while_its_file_is_sent_has_the_lobby_remove_the_file_when_the_upload_answers() {
    let mut lobby = lobby();
    let session = session(&[]);
    for (composer, id) in [
        (Composer::Thought(TASK.into()), "f7"),
        (Composer::Chat(ChatKey::main(TASK)), "f8"),
    ] {
        let bytes = Payload(b"hello".to_vec().into());
        let effects = lobby
            .attach_bytes(&composer, "a.txt", bytes, session.snapshot())
            .expect("the attach works");
        let local = uploading(&effects);
        // The remove button works while the chip loads: the chip goes, and the lobby has
        // nothing to remove yet.
        let effects = lobby.remove_draft_file(&composer, local, session.snapshot());
        assert!(sent(&mut lobby, effects).is_empty());
        assert!(lobby.draft(&composer).is_some_and(AttachDraft::is_empty));
        // The late answer: the lobby kept the file, which nothing names. It removes it.
        let effects = lobby.apply(LobbyEvent::Files(FilesEvent::Uploaded {
            composer: composer.clone(),
            local,
            result: Ok(kept(id)),
        }));
        assert_eq!(removal(&sent(&mut lobby, effects)), [removed(id)]);
        assert!(
            lobby.draft(&composer).is_some_and(AttachDraft::is_empty),
            "the chip does not come back"
        );
    }
    // A staged file of Home has no remove route: its late answer asks for nothing.
    let bytes = Payload(b"hello".to_vec().into());
    let effects = lobby
        .attach_bytes(&Composer::Home, "a.txt", bytes, None)
        .expect("the attach works");
    let local = uploading(&effects);
    assert!(
        lobby
            .remove_draft_file(&Composer::Home, local, None)
            .is_empty()
    );
    let effects = lobby.apply(LobbyEvent::Files(FilesEvent::Uploaded {
        composer: Composer::Home,
        local,
        result: Ok(kept("s1")),
    }));
    assert!(sent(&mut lobby, effects).is_empty());
}

#[test]
fn a_chip_removed_while_its_send_is_on_its_way_goes_from_the_session_when_the_send_is_refused() {
    let mut lobby = lobby();
    let mut session = session(&[]);
    let thought = Composer::Thought(TASK.into());
    let local = attach(&mut lobby, &thought, session.snapshot(), "f1");
    let PressStep::Sent { id, .. } = send_think(&mut lobby, &mut session, "Use it.") else {
        panic!("the thought goes")
    };
    let effects = lobby.remove_draft_file(&thought, local, session.snapshot());
    assert!(
        sent(&mut lobby, effects).is_empty(),
        "the thought may name it"
    );
    // The brain refuses the thought: no thought names f1, and the draft no longer holds it.
    session.apply(SessionEvent::PressAnswered {
        id,
        result: Err(BrainError::Refused {
            status: 409,
            error: "a thought is pending".into(),
        }),
    });
    let (_, effects) = follow_attach(&mut lobby, &session);
    assert_eq!(removal(&sent(&mut lobby, effects)), [removed("f1")]);
    // The chat's question: the lobby refuses it, so it wrote no turn that names f2.
    let chat = Composer::Chat(ChatKey::main(TASK));
    let local = attach(&mut lobby, &chat, None, "f2");
    let LobbyStep::Sent { id, .. } = lobby.chat(&ChatKey::main(TASK), "What is in it?", 0.0) else {
        panic!("the question goes")
    };
    let effects = lobby.remove_draft_file(&chat, local, None);
    assert!(sent(&mut lobby, effects).is_empty());
    let effects = lobby.apply(LobbyEvent::ChatStream(
        crate::lobby::ChatStreamEvent::Ended {
            id,
            key: ChatKey::main(TASK),
            end: Err(BrainError::Refused {
                status: 409,
                error: "a chat is in flight".into(),
            }),
        },
    ));
    assert_eq!(removal(&sent(&mut lobby, effects)), [removed("f2")]);
    // A send that the brain takes names its files: they stay.
    let local = attach(&mut lobby, &thought, session.snapshot(), "f3");
    let PressStep::Sent { id, .. } = send_think(&mut lobby, &mut session, "Use it.") else {
        panic!("the thought goes again")
    };
    let effects = lobby.remove_draft_file(&thought, local, session.snapshot());
    assert!(sent(&mut lobby, effects).is_empty());
    session.apply(SessionEvent::PressAnswered {
        id,
        result: Ok(crate::models::Event {
            event: "think".into(),
            ..Default::default()
        }),
    });
    let (_, effects) = follow_attach(&mut lobby, &session);
    assert!(sent(&mut lobby, effects).is_empty(), "the thought names f3");
}

#[test]
fn a_send_with_no_answer_keeps_its_files_until_a_newer_snapshot_shows_whether_it_landed() {
    for landed in [true, false] {
        let mut lobby = lobby();
        let mut session = session(&[]);
        let thought = Composer::Thought(TASK.into());
        let first = attach(&mut lobby, &thought, session.snapshot(), "f1");
        let second = attach(&mut lobby, &thought, session.snapshot(), "f2");
        let PressStep::Sent { id, .. } = send_think(&mut lobby, &mut session, "Use them.") else {
            panic!("the thought goes")
        };
        // The connection broke: no answer, and the thought may have landed. The chips stay.
        session.apply(SessionEvent::PressAnswered {
            id,
            result: Err(BrainError::Transport("connection reset by peer".into())),
        });
        follow_attach(&mut lobby, &session);
        assert_eq!(lobby.draft_ids(&thought), ["f1", "f2"]);
        // The snapshot in hand, and a record of the session that the lobby holds, are older
        // than the send: a removal judged on either asks for nothing.
        let effects = lobby.remove_draft_file(&thought, first, session.snapshot());
        assert!(
            sent(&mut lobby, effects).is_empty(),
            "the thought may name f1"
        );
        let older = session.snapshot().cloned().expect("a snapshot");
        lobby.apply(LobbyEvent::Record {
            task: TASK.into(),
            result: Ok(Box::new(older.clone())),
        });
        let effects = lobby.remove_draft_file(&thought, second, None);
        assert!(
            sent(&mut lobby, effects).is_empty(),
            "the thought may name f2"
        );
        assert!(lobby.draft(&thought).is_some_and(AttachDraft::is_empty));
        // A newer snapshot shows whether the thought landed.
        let crate::session::Phase::Attached { stream, .. } = session.phase() else {
            panic!("still attached")
        };
        let stream = *stream;
        let mut newer = older;
        newer.tick += 1;
        if landed {
            newer.thoughts.push(Thought {
                text: "Use them.".into(),
                files: vec!["f1".into(), "f2".into()],
                ..Thought::default()
            });
        }
        session.apply(SessionEvent::Line {
            stream,
            line: StreamLine::Snapshot(Box::new(newer)),
        });
        let (_, effects) = follow_attach(&mut lobby, &session);
        let asked = removal(&sent(&mut lobby, effects));
        if landed {
            assert!(asked.is_empty(), "the thought names both: {asked:?}");
        } else {
            assert_eq!(asked, [removed("f1"), removed("f2")], "nothing names them");
        }
    }
}
