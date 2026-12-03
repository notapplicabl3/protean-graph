//! The files of a thread of the chat home: the attach gate (`files`, `chat_stream` and
//! `chat_home`), the thread's own store for its upload, its list and its removal, and no store
//! shared with a session's thread of the same id.

use super::*;
use crate::chat_key::{ChatHome, ThreadId};
use crate::lobby::LobbyEvent;
use crate::models::chat::ThreadIndex;
use crate::models::{SessionIndex, SessionSummary};
use crate::test_support::fixture;
use std::time::Instant;

const TASK: &str = "task-1";
const NOW: f64 = 1_792_314_300.0;
const ALL: &[&str] = &["files", "chat", "chat_stream", "chat_threads", "chat_home"];

/// A lobby attached with an index that lists `capabilities` and `TASK` live, with the limits
/// landed when it lists `files`.
fn lobby(capabilities: &[&str]) -> Lobby {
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
    for effect in effects {
        if let LobbyEffect::Files(FilesEffect::List {
            store: None,
            ticket,
        }) = effect
        {
            lobby.apply(LobbyEvent::Files(FilesEvent::Listed {
                store: None,
                ticket,
                result: Ok(serde_json::from_str(&fixture("files-limits.json")).expect("limits")),
            }));
        }
    }
    lobby
}

/// The chat home's first list lands empty: its open conversation is a new draft.
fn home_draft(lobby: &mut Lobby) -> ChatKey {
    let effects = lobby.open_tab(&ChatHome::Home, NOW);
    let ticket = effects
        .iter()
        .find_map(|e| match e {
            LobbyEffect::FetchThreads {
                home: ChatHome::Home,
                ticket,
            } => Some(*ticket),
            _ => None,
        })
        .expect("one read of the chat home's list");
    lobby.apply(LobbyEvent::ThreadsRead {
        home: ChatHome::Home,
        ticket,
        result: Ok(ThreadIndex::default()),
    });
    let key = lobby.open_key(&ChatHome::Home);
    assert!(lobby.is_new_thread(&key), "a first run opens a draft");
    key
}

fn bytes(n: usize) -> Payload {
    Payload(vec![7u8; n].into())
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

/// The one upload in `effects`: its place in the draft.
fn upload(effects: &[LobbyEffect]) -> u64 {
    let locals: Vec<u64> = effects
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::Files(FilesEffect::Upload { local, .. }) => Some(*local),
            _ => None,
        })
        .collect();
    assert_eq!(locals.len(), 1, "one upload: {effects:?}");
    locals[0]
}

fn lists(effects: &[LobbyEffect]) -> Vec<(Option<FileStore>, u64)> {
    effects
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::Files(FilesEffect::List { store, ticket }) => {
                Some((store.clone(), *ticket))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_chat_home_threads_attach_press_needs_files_chat_stream_and_chat_home() {
    let thread = ThreadId::parse("abcdefgh").unwrap();
    let home = Composer::Chat(ChatKey {
        home: ChatHome::Home,
        thread: thread.clone(),
    });
    let session = Composer::Chat(ChatKey::session(TASK, thread));
    let served = lobby(ALL);
    assert!(served.attach_shown(&home, None));
    assert_eq!(served.attach_refusal(&home, None), None);
    let not_home = lobby(&["files", "chat", "chat_stream", "chat_threads"]);
    assert!(!not_home.attach_shown(&home, None));
    assert_eq!(
        not_home.attach_refusal(&home, None).as_deref(),
        Some("This brain's chat does not take files.")
    );
    assert!(
        not_home.attach_shown(&session, None),
        "a session's thread keeps the rule of before"
    );
    let not_stream = lobby(&["files", "chat", "chat_threads", "chat_home"]);
    assert!(!not_stream.attach_shown(&home, None));
    assert_eq!(
        not_stream.attach_refusal(&home, None).as_deref(),
        Some("This brain's chat does not take files.")
    );
    let not_files = lobby(&["chat", "chat_stream", "chat_threads", "chat_home"]);
    assert!(!not_files.attach_shown(&home, None));
    assert_eq!(
        not_files.attach_refusal(&home, None).as_deref(),
        Some("This brain does not take files.")
    );
    // A lobby that serves no chat home thread closes the composer, and its files with it.
    let not_threads = lobby(&["files", "chat", "chat_stream", "chat_home"]);
    assert_eq!(
        not_threads.attach_refusal(&home, None).as_deref(),
        Some("This brain does not serve chat.")
    );
}

#[test]
fn a_chat_home_threads_upload_list_and_removal_name_its_own_store() {
    let mut lobby = lobby(ALL);
    let key = home_draft(&mut lobby);
    let store = FileStore::Thread(key.thread.clone());
    let composer = Composer::Chat(key.clone());
    let effects = lobby
        .attach_bytes(&composer, "a.txt", bytes(5), None)
        .expect("the attach works");
    let local = upload(&effects);
    let effects = lobby.apply(LobbyEvent::Files(FilesEvent::Uploaded {
        composer: composer.clone(),
        local,
        result: Ok(kept("f1")),
    }));
    let read = lists(&effects);
    let [(Some(listed), ticket)] = &read[..] else {
        panic!("one read of the thread's list: {effects:?}")
    };
    assert_eq!(listed, &store, "the thread's own list, never a session's");
    lobby.apply(LobbyEvent::Files(FilesEvent::Listed {
        store: Some(store.clone()),
        ticket: *ticket,
        result: Ok(FileIndex {
            files: vec![kept("f1")],
            bytes: 5,
            ..FileIndex::default()
        }),
    }));
    assert!(
        lobby
            .file_list(&store)
            .is_some_and(|l| l.file("f1").is_some())
    );
    assert_eq!(lobby.file_list(&FileStore::session(TASK)), None);
    assert_eq!(lobby.draft_ids(&composer), ["f1"]);
    // The chip goes before the first send: no turn can name the file, so its copy goes too.
    let effects = lobby.remove_draft_file(&composer, local, None);
    assert_eq!(
        effects,
        [LobbyEffect::Files(FilesEffect::Remove {
            store: store.clone(),
            id: "f1".into()
        })]
    );
    assert!(lobby.is_removing(&store, "f1"));
    assert!(!lobby.is_removing(&FileStore::session(TASK), "f1"));
    let effects = lobby.apply(LobbyEvent::Files(FilesEvent::Removed {
        store: store.clone(),
        id: "f1".into(),
        result: Ok(()),
    }));
    assert!(!lobby.is_removing(&store, "f1"));
    assert_eq!(
        lists(&effects)
            .into_iter()
            .map(|(s, _)| s)
            .collect::<Vec<_>>(),
        [Some(store)]
    );
}

#[test]
fn a_session_thread_and_a_chat_home_thread_of_one_id_share_no_room() {
    let mut lobby = lobby(ALL);
    let thread = ThreadId::parse("abcdefgh").unwrap();
    // The session's store is near its limits: 89,089,015 of 104,857,600 bytes.
    let ticket = match &lobby.open_files(&FileStore::session(TASK))[..] {
        [LobbyEffect::Files(FilesEffect::List { ticket, .. })] => *ticket,
        other => panic!("one list read: {other:?}"),
    };
    lobby.apply(LobbyEvent::Files(FilesEvent::Listed {
        store: Some(FileStore::session(TASK)),
        ticket,
        result: Ok(serde_json::from_str(&fixture("files-near-limit.json")).expect("a list")),
    }));
    let session = Composer::Chat(ChatKey::session(TASK, thread.clone()));
    let effects = lobby
        .attach_bytes(&session, "big.bin", bytes(20_000_000), None)
        .expect("the attach works");
    assert!(effects.is_empty(), "the session has no room: {effects:?}");
    assert!(
        lobby
            .draft(&session)
            .and_then(AttachDraft::refusal)
            .is_some()
    );
    let home = Composer::Chat(ChatKey {
        home: ChatHome::Home,
        thread,
    });
    let effects = lobby
        .attach_bytes(&home, "big.bin", bytes(20_000_000), None)
        .expect("the attach works");
    upload(&effects);
    assert!(lobby.draft(&home).and_then(AttachDraft::refusal).is_none());
}

#[test]
fn a_lobby_without_chat_home_reads_no_chat_home_store() {
    let mut lobby = lobby(&["files", "chat", "chat_stream", "chat_threads"]);
    let store = FileStore::Thread(ThreadId::parse("abcdefgh").unwrap());
    assert!(lobby.open_files(&store).is_empty());
    assert!(lobby.follow_files(&store).is_empty());
    let home = Composer::Chat(ChatKey {
        home: ChatHome::Home,
        thread: ThreadId::parse("abcdefgh").unwrap(),
    });
    assert!(lobby.attach_bytes(&home, "a.txt", bytes(5), None).is_err());
    // The session's own store still reads.
    assert_eq!(lists(&lobby.open_files(&FileStore::session(TASK))).len(), 1);
}
