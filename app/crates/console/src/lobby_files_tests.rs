use super::*;
use crate::brain::{BrainRoot, ConsoleEndpoint, ConsoleLookup, LobbyEndpoint};
use crate::chat_key::{ChatKey, FileStore};
use crate::controls::{Pending, Press};
use crate::lobby::{LobbyEvent, LobbyStep};
use crate::models::{ChatAnswer, Event, SessionIndex, SessionSummary};
use crate::session::{Effect, Phase, PressStep, Session, SessionEvent};
use crate::test_support::{FakeServer, fixture, live_pid, temp_root};
use crate::wire::{LobbyClient, StartRequest, StreamLine};
use std::time::Instant;

const TASK: &str = "task-1";
const NOW: f64 = 1_792_314_300.0;

/// A lobby attached with an index that lists `capabilities` and `TASK` live, and the effects of
/// that first index.
fn indexed(capabilities: &[&str]) -> (Lobby, Vec<LobbyEffect>) {
    let mut lobby = Lobby::new();
    let effects = lobby.apply(LobbyEvent::Index {
        index: SessionIndex {
            current: Some(TASK.into()),
            sessions: vec![SessionSummary {
                task: TASK.into(),
                live: true,
                ..SessionSummary::default()
            }],
            capabilities: capabilities.iter().map(|c| c.to_string()).collect(),
        },
        now: Instant::now(),
    });
    (lobby, effects)
}

fn lobby(capabilities: &[&str]) -> Lobby {
    indexed(capabilities).0
}

/// The limits that a fake lobby gives through `GET /files`: two files, 15 bytes together, 10
/// bytes each.
fn served_limits() -> Result<FileIndex, BrainError> {
    let server = FakeServer::json(
        200,
        r#"{"files": [], "bytes": 0, "max_files": 2, "max_bytes": 15, "file_max_bytes": 10}"#,
    );
    let client = LobbyClient::new(LobbyEndpoint::for_tests(
        server.port,
        live_pid() as i32,
        "tok-SECRET",
    ));
    client.files(None)
}

/// A lobby that lists `files` (and `chat` with `chat_stream`), with the limits of `result` landed.
fn limited(result: Result<FileIndex, BrainError>) -> Lobby {
    let (mut lobby, effects) = indexed(&["files", "chat", "chat_stream"]);
    let ticket = limits_ticket(&effects);
    lobby.apply(LobbyEvent::Files(FilesEvent::Listed {
        store: None,
        ticket,
        result,
    }));
    lobby
}

/// A lobby with the limits of the fake lobby: two files, 15 bytes together, 10 bytes each.
fn served() -> Lobby {
    let lobby = limited(served_limits());
    assert!(
        lobby.file_limits().is_some(),
        "the fake lobby gave the limits"
    );
    lobby
}

/// A lobby with the lobby's configured limits.
fn configured() -> Lobby {
    limited(Ok(
        serde_json::from_str(&fixture("files-limits.json")).expect("the limits")
    ))
}

fn limits_ticket(effects: &[LobbyEffect]) -> u64 {
    let [
        LobbyEffect::Files(FilesEffect::List {
            store: None,
            ticket,
        }),
    ] = effects
    else {
        panic!("one read of the limits: {effects:?}")
    };
    *ticket
}

/// A session attached with a live snapshot of `TASK` that lists `capabilities`.
fn attached(capabilities: &[&str]) -> Session {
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
            capabilities: capabilities.iter().map(|c| c.to_string()).collect(),
            ..Snapshot::default()
        })),
    });
    assert!(matches!(session.phase(), Phase::Attached { .. }));
    session
}

fn reads(effects: &[LobbyEffect]) -> Vec<(u64, PathBuf, u64)> {
    effects
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::Files(FilesEffect::Read {
                local, path, limit, ..
            }) => Some((*local, path.clone(), *limit)),
            _ => None,
        })
        .collect()
}

fn uploads(effects: &[LobbyEffect]) -> Vec<(u64, String, usize)> {
    effects
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::Files(FilesEffect::Upload {
                local, name, bytes, ..
            }) => Some((*local, name.clone(), bytes.0.len())),
            _ => None,
        })
        .collect()
}

/// Reads each asked file from disk as the driver does, and applies the answers.
fn read_all(lobby: &mut Lobby, composer: &Composer, effects: &[LobbyEffect]) -> Vec<LobbyEffect> {
    let mut out = Vec::new();
    for (local, path, limit) in reads(effects) {
        let result = crate::driver::read_file(&path, limit);
        out.extend(lobby.apply(LobbyEvent::Files(FilesEvent::Read {
            composer: composer.clone(),
            local,
            result,
        })));
    }
    out
}

fn kept(id: &str, name: &str, bytes: u64) -> FileEntry {
    FileEntry {
        id: id.into(),
        name: name.into(),
        bytes,
        kind_text: "text".into(),
        ..FileEntry::default()
    }
}

/// Attaches one file of `size` bytes to `composer` (not a thought): the upload and the
/// lobby's `id`.
fn attach(lobby: &mut Lobby, composer: &Composer, name: &str, size: usize, id: &str) -> u64 {
    let effects = lobby
        .attach_bytes(composer, name, Payload(vec![1u8; size].into()), None)
        .expect("the attach works");
    let [(local, _, _)] = uploads(&effects)[..] else {
        panic!("one upload: {effects:?}")
    };
    lobby.apply(LobbyEvent::Files(FilesEvent::Uploaded {
        composer: composer.clone(),
        local,
        result: Ok(kept(id, name, size as u64)),
    }));
    local
}

#[test]
fn no_attach_press_without_the_files_capability() {
    let mut old = lobby(&["chat"]);
    let session = attached(&["files"]);
    for composer in [
        Composer::Home,
        Composer::Thought(TASK.into()),
        Composer::Chat(ChatKey::main(TASK)),
        Composer::Documents(TASK.into()),
    ] {
        assert!(!old.attach_shown(&composer, session.snapshot()));
        assert_eq!(
            old.attach_refusal(&composer, session.snapshot()).as_deref(),
            Some("This brain does not take files.")
        );
        assert!(
            old.attach_paths(&composer, &["/x/a.txt".into()], session.snapshot())
                .is_err()
        );
        assert!(old.draft(&composer).is_none(), "nothing of a draft shows");
    }
    assert!(
        old.open_files(&FileStore::session(TASK)).is_empty(),
        "an older lobby is never asked"
    );
    assert!(old.follow_files(&FileStore::session(TASK)).is_empty());
    // The lobby lists `files`, and the session does not: the thought composer has no press.
    let lobby = served();
    let older_brain = attached(&[]);
    let thought = Composer::Thought(TASK.into());
    assert!(!lobby.attach_shown(&thought, older_brain.snapshot()));
    assert_eq!(
        lobby
            .attach_refusal(&thought, older_brain.snapshot())
            .as_deref(),
        Some("This session's brain does not take files.")
    );
    assert!(lobby.attach_shown(&Composer::Home, None));
    assert_eq!(lobby.attach_refusal(&Composer::Home, None), None);
    assert!(lobby.attach_shown(&thought, session.snapshot()));
    assert_eq!(lobby.attach_refusal(&thought, session.snapshot()), None);
}

#[test]
fn the_limits_are_read_once_when_the_index_first_lists_files() {
    let (mut lobby, first) = indexed(&["files"]);
    assert_eq!(lobby.file_limits(), None, "never a constant");
    assert_eq!(
        lobby.attach_refusal(&Composer::Home, None).as_deref(),
        Some("The lobby has not given its file limits yet.")
    );
    // The next index asks nothing more while the read is on its way.
    let again = lobby.apply(LobbyEvent::Index {
        index: SessionIndex {
            capabilities: vec!["files".into()],
            ..SessionIndex::default()
        },
        now: Instant::now(),
    });
    assert!(again.is_empty(), "{again:?}");
    let ticket = limits_ticket(&first);
    lobby.apply(LobbyEvent::Files(FilesEvent::Listed {
        store: None,
        ticket,
        result: served_limits(),
    }));
    assert_eq!(
        lobby.file_limits(),
        Some(FileLimits {
            max_files: 2,
            max_bytes: 15,
            file_max_bytes: 10,
        })
    );
}

#[test]
fn each_local_refusal_has_its_words_from_the_limits_that_the_lobby_gave() {
    let mut lobby = served();
    let dir = temp_root("attach-refusals");
    let write = |name: &str, bytes: &[u8]| {
        let path = dir.join(name);
        std::fs::write(&path, bytes).expect("a scratch file");
        path
    };
    let paths = [
        write("big.txt", &[b'x'; 11]),
        write("blank.txt", b""),
        dir.join("missing.txt"),
        dir.join("state"),
    ];
    let home = Composer::Home;
    // Two drops of two files each: a refused file does not count against the two files.
    for pair in paths.chunks(2) {
        let effects = lobby
            .attach_paths(&home, pair, None)
            .expect("the attach works");
        assert_eq!(
            reads(&effects).iter().map(|r| r.2).collect::<Vec<_>>(),
            [10, 10],
            "each read stops at the file limit"
        );
        let sent = read_all(&mut lobby, &home, &effects);
        assert!(uploads(&sent).is_empty(), "nothing refused is sent");
    }
    let words: Vec<String> = lobby
        .draft(&home)
        .expect("the draft")
        .files()
        .iter()
        .map(|f| match &f.phase {
            FilePhase::Refused(why) => why.clone(),
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(
        words,
        [
            "big.txt is larger than 10 B.",
            "blank.txt is empty.",
            "missing.txt could not be read. Try again.",
            "state could not be read. Try again.",
        ]
    );
    // Two files of 8 bytes: the second passes the 15 bytes together.
    for name in ["one.txt", "two.txt"] {
        let effects = lobby
            .attach_paths(&home, &[write(name, &[b'y'; 8])], None)
            .expect("the attach works");
        let sent = read_all(&mut lobby, &home, &effects);
        if name == "one.txt" {
            assert_eq!(uploads(&sent), [(5, "one.txt".to_string(), 8)]);
        } else {
            assert!(uploads(&sent).is_empty());
        }
    }
    let draft = lobby.draft(&home).expect("the draft");
    assert_eq!(
        draft.refusal(),
        Some("two.txt does not fit. The files can be up to 15 B together.")
    );
    // Two bytes more fit; then a third file passes the two files.
    let effects = lobby
        .attach_bytes(&home, "three.png", Payload(vec![1u8; 2].into()), None)
        .expect("the attach works");
    assert_eq!(uploads(&effects), [(7, "three.png".to_string(), 2)]);
    let effects = lobby
        .attach_bytes(&home, "four.png", Payload(vec![1u8; 2].into()), None)
        .expect("the attach works");
    assert!(uploads(&effects).is_empty());
    assert_eq!(
        lobby.draft(&home).and_then(AttachDraft::refusal),
        Some("You can attach up to 2 files.")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_lobby_refusal_shows_the_lobbys_words_on_its_chip() {
    let mut lobby = served();
    let home = Composer::Home;
    let effects = lobby
        .attach_bytes(&home, "a.txt", Payload(b"hello".to_vec().into()), None)
        .expect("the attach works");
    let [(local, _, 5)] = uploads(&effects)[..] else {
        panic!("one upload")
    };
    lobby.apply(LobbyEvent::Files(FilesEvent::Uploaded {
        composer: home.clone(),
        local,
        result: Err(BrainError::Refused {
            status: 409,
            error: "the lobby has 20 staged files".into(),
        }),
    }));
    assert_eq!(
        lobby.draft(&home).and_then(AttachDraft::refusal),
        Some("the lobby has 20 staged files")
    );
}

#[test]
fn a_staged_draft_on_home_sends_its_ids_with_the_start_and_clears_when_it_is_taken() {
    let mut lobby = configured();
    // A start needs no live session.
    lobby.apply(LobbyEvent::Index {
        index: SessionIndex {
            capabilities: vec!["files".into()],
            ..SessionIndex::default()
        },
        now: Instant::now(),
    });
    let home = Composer::Home;
    let effects = lobby
        .attach_bytes(&home, "a.txt", Payload(b"hello".to_vec().into()), None)
        .expect("the attach works");
    // Start is refused while the file is sent (S12).
    assert_eq!(
        lobby.start_refusal("Read the notes.").as_deref(),
        Some("Files are still loading")
    );
    assert_eq!(
        lobby.start(StartRequest {
            thought: "Read the notes.".into(),
            ..StartRequest::default()
        }),
        LobbyStep::NotSent("Files are still loading".into())
    );
    let [(local, _, _)] = uploads(&effects)[..] else {
        panic!("one upload")
    };
    lobby.apply(LobbyEvent::Files(FilesEvent::Uploaded {
        composer: home.clone(),
        local,
        result: Ok(kept("s1", "a.txt", 5)),
    }));
    attach(&mut lobby, &home, "b.txt", 3, "s2");
    assert_eq!(lobby.start_refusal("Read the notes."), None);
    // A refused start keeps the files.
    let LobbyStep::Sent { id, effects } = lobby.start(StartRequest {
        thought: "Read the notes.".into(),
        ..StartRequest::default()
    }) else {
        panic!("the start goes")
    };
    let [LobbyEffect::Start { request, .. }] = &effects[..] else {
        panic!("one start: {effects:?}")
    };
    assert_eq!(request.files, ["s1", "s2"]);
    lobby.apply(LobbyEvent::Answered {
        id,
        result: Err(BrainError::Refused {
            status: 400,
            error: "no staged file s2".into(),
        }),
        now: Instant::now(),
    });
    assert_eq!(lobby.draft_ids(&home), ["s1", "s2"]);
    // A taken start clears them.
    let LobbyStep::Sent { id, .. } = lobby.start(StartRequest {
        thought: "Read the notes.".into(),
        ..StartRequest::default()
    }) else {
        panic!("the start goes again")
    };
    lobby.apply(LobbyEvent::Answered {
        id,
        result: Ok(crate::models::Launched::default()),
        now: Instant::now(),
    });
    assert!(lobby.draft(&home).is_some_and(AttachDraft::is_empty));
}

#[test]
fn a_think_carries_its_files_and_the_draft_clears_only_when_the_brain_takes_it() {
    let mut lobby = served();
    let mut session = attached(&["files"]);
    let thought = Composer::Thought(TASK.into());
    let effects = lobby
        .attach_bytes(
            &thought,
            "a.txt",
            Payload(b"hello".to_vec().into()),
            session.snapshot(),
        )
        .expect("the attach works");
    assert_eq!(
        send_think(&mut lobby, &mut session, "Use the file."),
        PressStep::NotSent("Files are still loading".into())
    );
    let [(local, _, _)] = uploads(&effects)[..] else {
        panic!("one upload")
    };
    let read = lobby.apply(LobbyEvent::Files(FilesEvent::Uploaded {
        composer: thought.clone(),
        local,
        result: Ok(kept("f1", "a.txt", 5)),
    }));
    assert_eq!(
        read,
        [LobbyEffect::Files(FilesEffect::List {
            store: Some(FileStore::session(TASK)),
            ticket: match &read[..] {
                [LobbyEffect::Files(FilesEffect::List { ticket, .. })] => *ticket,
                _ => 0,
            }
        })],
        "an upload reads the session's list again"
    );
    let sent = |session: &Session| -> Vec<Vec<String>> {
        session
            .pending()
            .iter()
            .filter_map(|p: &Pending| match &p.press {
                Press::Think { files, .. } => Some(files.clone()),
                _ => None,
            })
            .collect()
    };
    // The brain refuses it: the files stay.
    let PressStep::Sent { id, .. } = send_think(&mut lobby, &mut session, "Use the file.") else {
        panic!("the thought goes")
    };
    assert_eq!(sent(&session), [vec!["f1".to_string()]]);
    session.apply(SessionEvent::PressAnswered {
        id,
        result: Err(BrainError::Refused {
            status: 400,
            error: "no file f1 in the session".into(),
        }),
    });
    assert!(follow_attach(&mut lobby, &session).0);
    assert_eq!(lobby.draft_ids(&thought), ["f1"]);
    // The brain takes it: the draft clears.
    let PressStep::Sent { id, .. } = send_think(&mut lobby, &mut session, "Use the file.") else {
        panic!("the thought goes again")
    };
    assert!(
        !follow_attach(&mut lobby, &session).0,
        "it waits for its answer"
    );
    session.apply(SessionEvent::PressAnswered {
        id,
        result: Ok(Event {
            event: "think".into(),
            ..Event::default()
        }),
    });
    assert!(follow_attach(&mut lobby, &session).0);
    assert!(lobby.draft(&thought).is_some_and(AttachDraft::is_empty));
    // A thought with no file sends none.
    let PressStep::Sent { .. } = send_think(&mut lobby, &mut session, "Next.") else {
        panic!("a plain thought goes")
    };
    assert_eq!(sent(&session), [Vec::<String>::new()]);
}

#[test]
fn a_chat_question_carries_its_files_and_keeps_them_when_the_lobby_refuses() {
    let mut lobby = served();
    let chat = Composer::Chat(ChatKey::main(TASK));
    let effects = lobby
        .attach_bytes(&chat, "a.txt", Payload(b"hello".to_vec().into()), None)
        .expect("the attach works");
    assert_eq!(
        lobby.chat_refusal(&ChatKey::main(TASK), "What is in it?"),
        Some(ChatRefusal::FilesLoading)
    );
    assert_eq!(
        lobby.chat(&ChatKey::main(TASK), "What is in it?", NOW),
        LobbyStep::NotSent("Files are still loading".into())
    );
    let [(local, _, _)] = uploads(&effects)[..] else {
        panic!("one upload")
    };
    lobby.apply(LobbyEvent::Files(FilesEvent::Uploaded {
        composer: chat.clone(),
        local,
        result: Ok(kept("f1", "a.txt", 5)),
    }));
    let ask = |lobby: &mut Lobby| {
        let LobbyStep::Sent { id, effects } =
            lobby.chat(&ChatKey::main(TASK), "What is in it?", NOW)
        else {
            panic!("the question goes")
        };
        let [LobbyEffect::ChatStream { files, .. }] = &effects[..] else {
            panic!("one question")
        };
        assert_eq!(files, &["f1".to_string()]);
        id
    };
    let id = ask(&mut lobby);
    lobby.apply(LobbyEvent::Chatted {
        id,
        key: ChatKey::main(TASK),
        result: Err(BrainError::Refused {
            status: 409,
            error: "a chat is in flight".into(),
        }),
    });
    assert_eq!(
        lobby.draft_ids(&chat),
        ["f1"],
        "a refused question keeps its files"
    );
    let id = ask(&mut lobby);
    lobby.apply(LobbyEvent::Chatted {
        id,
        key: ChatKey::main(TASK),
        result: Ok(ChatAnswer {
            reply: "It holds a greeting.".into(),
            ..ChatAnswer::default()
        }),
    });
    assert!(lobby.draft(&chat).is_some_and(AttachDraft::is_empty));
}

#[test]
fn the_session_and_its_other_drafts_count_against_the_limits() {
    let mut lobby = served();
    let session = attached(&["files"]);
    // The session holds one file of 4 bytes; the chat's draft sends another.
    let ticket = match &lobby.open_files(&FileStore::session(TASK))[..] {
        [LobbyEffect::Files(FilesEffect::List { ticket, .. })] => *ticket,
        other => panic!("one list read: {other:?}"),
    };
    lobby.apply(LobbyEvent::Files(FilesEvent::Listed {
        store: Some(FileStore::session(TASK)),
        ticket,
        result: Ok(FileIndex {
            files: vec![kept("f1", "one.txt", 4)],
            bytes: 4,
            max_files: 2,
            max_bytes: 15,
            file_max_bytes: 10,
        }),
    }));
    let chat = Composer::Chat(ChatKey::main(TASK));
    lobby
        .attach_bytes(&chat, "two.txt", Payload(vec![1; 5].into()), None)
        .expect("the chat's attach works");
    let thought = Composer::Thought(TASK.into());
    let effects = lobby
        .attach_bytes(
            &thought,
            "three.txt",
            Payload(vec![1; 1].into()),
            session.snapshot(),
        )
        .expect("the thought's attach works");
    assert!(uploads(&effects).is_empty());
    assert_eq!(
        lobby.draft(&thought).and_then(AttachDraft::refusal),
        Some("You can attach up to 2 files.")
    );
}

#[test]
fn the_documents_add_goes_to_the_session_and_its_file_leaves_the_draft() {
    let mut lobby = served();
    let documents = Composer::Documents(TASK.into());
    let local = attach(&mut lobby, &documents, "a.txt", 5, "f1");
    assert!(local > 0);
    assert!(
        lobby.draft(&documents).is_some_and(AttachDraft::is_empty),
        "the list shows it now"
    );
}

/// The list of `TASK` from the fixture, landed.
fn listed(lobby: &mut Lobby, fixture_name: &str) {
    let effects = lobby.open_files(&FileStore::session(TASK));
    let [LobbyEffect::Files(FilesEffect::List { ticket, .. })] = effects[..] else {
        panic!("one list read: {effects:?}")
    };
    assert!(
        lobby.open_files(&FileStore::session(TASK)).is_empty(),
        "one read at a time"
    );
    lobby.apply(LobbyEvent::Files(FilesEvent::Listed {
        store: Some(FileStore::session(TASK)),
        ticket,
        result: Ok(serde_json::from_str(&fixture(fixture_name)).expect("a list")),
    }));
}

#[test]
fn the_list_replaces_whole_and_gives_the_capacity_line_and_the_sent_chips() {
    let mut lobby = served();
    assert!(lobby.file_capacity(&FileStore::session(TASK)).is_none());
    listed(&mut lobby, "files-near-limit.json");
    assert_eq!(
        lobby
            .file_list(&FileStore::session(TASK))
            .map(|l| l.files.len()),
        Some(6)
    );
    let capacity = lobby
        .file_capacity(&FileStore::session(TASK))
        .expect("a capacity");
    assert_eq!(capacity.text, "6 of 20 files · 89.1 MB of 104.9 MB");
    assert!(capacity.warns());
    assert!(
        lobby.follow_files(&FileStore::session(TASK)).is_empty(),
        "read once is enough to follow"
    );
    listed(&mut lobby, "files-list.json");
    assert_eq!(
        lobby
            .file_list(&FileStore::session(TASK))
            .map(|l| l.files.len()),
        Some(4)
    );
    let ids: Vec<String> = ["f1", "f5"].iter().map(|s| s.to_string()).collect();
    let chips = lobby.sent_chips(&FileStore::session(TASK), &ids);
    assert_eq!(chips[0].name(), "brief.pdf");
    assert_eq!(chips[1], SentChip::Removed { id: "f5".into() });
    // A failed read keeps the list and says why.
    let effects = lobby.open_files(&FileStore::session(TASK));
    let [LobbyEffect::Files(FilesEffect::List { ticket, .. })] = effects[..] else {
        panic!("one list read")
    };
    lobby.apply(LobbyEvent::Files(FilesEvent::Listed {
        store: Some(FileStore::session(TASK)),
        ticket,
        result: Err(BrainError::Transport("closed".into())),
    }));
    assert_eq!(
        lobby
            .file_list(&FileStore::session(TASK))
            .map(|l| l.files.len()),
        Some(4)
    );
    assert_eq!(
        lobby.file_list_error(&FileStore::session(TASK)),
        Some("no answer: closed")
    );
}

#[test]
fn a_removal_confirms_first_then_reads_the_list_again() {
    let mut lobby = served();
    listed(&mut lobby, "files-list.json");
    let file = lobby
        .file_list(&FileStore::session(TASK))
        .expect("a list")
        .files[0]
        .clone();
    let confirmation = lobby.ask_remove(TASK, &file).expect("a confirmation");
    assert_eq!(confirmation.title, "Remove brief.pdf?");
    assert_eq!(confirmation.confirm_label, "Remove");
    assert_eq!(lobby.remove_confirmation(), Some(&confirmation));
    lobby.cancel_remove();
    assert!(
        lobby.confirm_remove(confirmation.clone()).is_err(),
        "a closed one sends nothing"
    );
    let confirmation = lobby.ask_remove(TASK, &file).expect("a confirmation");
    let effects = lobby
        .confirm_remove(confirmation)
        .expect("the removal goes");
    assert_eq!(
        effects,
        [LobbyEffect::Files(FilesEffect::Remove {
            store: FileStore::session(TASK),
            id: "f1".into()
        })]
    );
    assert!(lobby.is_removing(&FileStore::session(TASK), "f1"));
    assert!(lobby.ask_remove(TASK, &file).is_err(), "once at a time");
    let effects = lobby.apply(LobbyEvent::Files(FilesEvent::Removed {
        store: FileStore::session(TASK),
        id: "f1".into(),
        result: Err(BrainError::Refused {
            status: 404,
            error: "session task-1 has no file f1".into(),
        }),
    }));
    assert!(matches!(
        effects[..],
        [LobbyEffect::Files(FilesEffect::List { .. })]
    ));
    assert!(!lobby.is_removing(&FileStore::session(TASK), "f1"));
    assert_eq!(
        lobby.take_file_notices(),
        [FilesNotice {
            title: "The file was not removed".into(),
            line: Some("session task-1 has no file f1".into()),
        }]
    );
    assert!(
        lobby.take_file_notices().is_empty(),
        "each notice shows once"
    );
}

#[test]
fn a_files_bytes_come_by_the_path_of_a_document_and_a_copy_is_saved_off_the_main_thread() {
    let mut lobby = served();
    listed(&mut lobby, "files-list.json");
    let file = lobby
        .file_list(&FileStore::session(TASK))
        .expect("a list")
        .files[2]
        .clone();
    let document = file_document(&file);
    assert!(is_operator_file(&document));
    assert_eq!(
        (document.path.as_str(), document.tip.as_str()),
        ("notes.md", "f3")
    );
    let effects = lobby.request_file(TASK, &file);
    let [LobbyEffect::Files(FilesEffect::Content { key, generation })] = &effects[..] else {
        panic!("one read of the bytes: {effects:?}")
    };
    assert_eq!(key, &DocumentKey::new(TASK, &document));
    assert!(
        lobby.request_file(TASK, &file).is_empty(),
        "one read at a time"
    );
    lobby.apply(LobbyEvent::Document {
        key: key.clone(),
        generation: *generation,
        state: crate::reads::DocumentState::Ready(b"# Notes".to_vec().into()),
    });
    assert!(matches!(
        lobby.document(TASK, &document),
        crate::reads::DocumentState::Ready(_)
    ));
    let path = PathBuf::from("/tmp/notes copy.md");
    let effects = lobby.save_copy(&path, Payload(b"# Notes".to_vec().into()));
    assert!(matches!(
        &effects[..],
        [LobbyEffect::Files(FilesEffect::Save { path: p, .. })] if *p == path
    ));
    lobby.apply(LobbyEvent::Files(FilesEvent::Saved {
        path: path.clone(),
        result: Err("Permission denied".into()),
    }));
    assert_eq!(
        lobby.take_file_notices(),
        [FilesNotice {
            title: "The copy was not saved".into(),
            line: Some("Permission denied".into()),
        }]
    );
}

#[test]
fn the_driver_reads_a_file_up_to_its_limit_and_saves_a_copy() {
    let dir = temp_root("attach-driver");
    let path = dir.join("a.txt");
    std::fs::write(&path, b"hello").expect("a file");
    assert_eq!(
        crate::driver::read_file(&path, 5),
        Ok(Payload(b"hello".to_vec().into()))
    );
    assert_eq!(
        crate::driver::read_file(&path, 4),
        Err(ReadFailure::Larger(5))
    );
    assert!(matches!(
        crate::driver::read_file(&dir, 5),
        Err(ReadFailure::Unreadable(_))
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The body of the one plain question in `effects`, sent to a fake lobby as the driver sends it.
fn question_body(effects: &[LobbyEffect]) -> serde_json::Value {
    let [
        LobbyEffect::Chat {
            key, text, files, ..
        },
    ] = effects
    else {
        panic!("one plain question: {effects:?}")
    };
    let server = FakeServer::json(200, r#"{"reply": "It holds a greeting.", "think": null}"#);
    let client = LobbyClient::new(LobbyEndpoint::for_tests(
        server.port,
        live_pid() as i32,
        "tok-SECRET",
    ));
    client
        .chat_with(key, text, files)
        .expect("the fake answers");
    let requests = server.requests();
    assert_eq!(requests.len(), 1, "one request");
    serde_json::from_slice(&requests[0].body).expect("a JSON body")
}

#[test]
fn without_chat_stream_the_chat_composer_takes_no_file_and_its_question_names_none() {
    // The lobby lists `chat` and `files`, not `chat_stream`: its `POST /chat` reads no `files`.
    let (mut lobby, effects) = indexed(&["files", "chat"]);
    let ticket = limits_ticket(&effects);
    lobby.apply(LobbyEvent::Files(FilesEvent::Listed {
        store: None,
        ticket,
        result: served_limits(),
    }));
    let session = attached(&["files"]);
    let chat = Composer::Chat(ChatKey::main(TASK));
    assert!(
        !lobby.attach_shown(&chat, None),
        "the chat composer shows no attach press"
    );
    assert_eq!(
        lobby.attach_refusal(&chat, None).as_deref(),
        Some("This brain's chat does not take files.")
    );
    let bytes = Payload(b"hello".to_vec().into());
    assert!(lobby.attach_bytes(&chat, "a.txt", bytes, None).is_err());
    assert!(
        lobby
            .attach_paths(&chat, &["/x/a.txt".into()], None)
            .is_err(),
        "a drop or the File menu adds nothing"
    );
    assert!(lobby.draft(&chat).is_none_or(AttachDraft::is_empty));
    // Home and the thought composer keep their rule.
    assert!(lobby.attach_shown(&Composer::Home, None));
    let thought = Composer::Thought(TASK.into());
    assert!(lobby.attach_shown(&thought, session.snapshot()));
    assert_eq!(lobby.attach_refusal(&thought, session.snapshot()), None);
    // The question goes as before the files: its body has no `files` key.
    let LobbyStep::Sent { effects, .. } = lobby.chat(&ChatKey::main(TASK), "What is in it?", NOW)
    else {
        panic!("the question goes")
    };
    let body = question_body(&effects);
    assert_eq!(body["text"], "What is in it?");
    assert!(body.get("files").is_none(), "{body}");
}

#[test]
fn a_chat_draft_from_a_lobby_with_chat_stream_is_not_sent_by_one_without_it() {
    let mut lobby = served();
    let chat = Composer::Chat(ChatKey::main(TASK));
    attach(&mut lobby, &chat, "a.txt", 5, "f1");
    assert_eq!(lobby.draft_ids(&chat), ["f1"]);
    // The lobby answers again without `chat_stream`.
    lobby.apply(LobbyEvent::Index {
        index: SessionIndex {
            current: Some(TASK.into()),
            sessions: vec![SessionSummary {
                task: TASK.into(),
                live: true,
                ..SessionSummary::default()
            }],
            capabilities: vec!["files".into(), "chat".into()],
        },
        now: Instant::now(),
    });
    assert!(!lobby.attach_shown(&chat, None), "the chips do not show");
    let LobbyStep::Sent { id, effects } = lobby.chat(&ChatKey::main(TASK), "What is in it?", NOW)
    else {
        panic!("the question goes")
    };
    let body = question_body(&effects);
    assert!(body.get("files").is_none(), "{body}");
    // The file did not go, so the answer leaves the draft as it was.
    lobby.apply(LobbyEvent::Chatted {
        id,
        key: ChatKey::main(TASK),
        result: Ok(ChatAnswer {
            reply: "It holds a greeting.".into(),
            ..ChatAnswer::default()
        }),
    });
    assert_eq!(lobby.draft_ids(&chat), ["f1"]);
}
