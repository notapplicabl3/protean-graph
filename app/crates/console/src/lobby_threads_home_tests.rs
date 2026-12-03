//! The chat home's threads: the remembered thread at the first list, the rule of before when it is
//! archived or gone, and the search filter on the list.

use super::*;
use crate::lobby::LobbyEvent;
use crate::models::chat::ThreadIndex;
use crate::models::{SessionIndex, SessionSummary};
use crate::test_support::fixture;
use std::time::Instant;

const NOW: f64 = 1_792_314_300.0;
const HOME: &[&str] = &["chat", "chat_stream", "chat_threads", "chat_home"];
/// Threads of the fixture: the latest that is not archived, one older, one archived.
const RETRY: &str = "9a8b7c6d5e4f3a21";
const SLOW: &str = "3e2d1c0b9a8f7e61";
const OLD: &str = "2b1a0f9e8d7c6b51";

fn thread(id: &str) -> ThreadId {
    ThreadId::parse(id).expect("a thread id")
}

fn home_key(id: &str) -> ChatKey {
    ChatKey {
        home: ChatHome::Home,
        thread: thread(id),
    }
}

/// A lobby attached with an index that lists `capabilities` and no session.
fn lobby(capabilities: &[&str]) -> Lobby {
    let mut lobby = Lobby::new();
    lobby.apply(LobbyEvent::Index {
        index: SessionIndex {
            current: None,
            sessions: Vec::<SessionSummary>::new(),
            capabilities: capabilities.iter().map(|c| c.to_string()).collect(),
        },
        now: Instant::now(),
    });
    lobby
}

/// The fixture's threads, as the chat home lists them.
fn index() -> ThreadIndex {
    serde_json::from_str(&fixture("chat-threads.json")).expect("the thread fixture")
}

/// The Chat page shows the chat home, and its first list lands with `list`: the transcript reads
/// that the landing asked for.
fn first_list(lobby: &mut Lobby, list: ThreadIndex) -> Vec<ChatKey> {
    let effects = lobby.open_tab(&ChatHome::Home, NOW);
    let ticket = effects
        .iter()
        .find_map(|e| match e {
            LobbyEffect::FetchThreads { ticket, .. } => Some(*ticket),
            _ => None,
        })
        .expect("one list read");
    let effects = lobby.apply(LobbyEvent::ThreadsRead {
        home: ChatHome::Home,
        ticket,
        result: Ok(list),
    });
    effects
        .into_iter()
        .filter_map(|e| match e {
            LobbyEffect::FetchChat { key, .. } => Some(key),
            _ => None,
        })
        .collect()
}

#[test]
fn the_remembered_thread_opens_at_the_first_list_when_it_is_listed_and_not_archived() {
    let mut lobby = lobby(HOME);
    lobby.remember_thread(&ChatHome::Home, thread(SLOW));
    let reads = first_list(&mut lobby, index());
    assert_eq!(lobby.open_key(&ChatHome::Home), home_key(SLOW));
    assert_eq!(reads, [home_key(SLOW)], "its transcript is read");
    // Without a remembered thread, the rule of before: the latest that is not archived.
    let mut fresh = lobby_with_default();
    assert_eq!(fresh.open_key(&ChatHome::Home), home_key(RETRY));
    assert!(fresh.thread_list(&ChatHome::Home).recent[0].open);
    fresh.remember_thread(&ChatHome::Home, thread(SLOW));
    assert_eq!(
        fresh.open_key(&ChatHome::Home),
        home_key(RETRY),
        "once a thread is open, a remembered one changes nothing"
    );
}

fn lobby_with_default() -> Lobby {
    let mut lobby = lobby(HOME);
    first_list(&mut lobby, index());
    lobby
}

#[test]
fn a_remembered_thread_that_is_archived_or_not_listed_gives_the_rule_of_before() {
    for remembered in [OLD, "0123456789abcdef"] {
        let mut lobby = lobby(HOME);
        lobby.remember_thread(&ChatHome::Home, thread(remembered));
        first_list(&mut lobby, index());
        assert_eq!(
            lobby.open_key(&ChatHome::Home),
            home_key(RETRY),
            "{remembered}: the latest thread that is not archived"
        );
    }
    // A first run with no chat opens a new draft, remembered thread or not.
    let mut lobby = lobby(HOME);
    lobby.remember_thread(&ChatHome::Home, thread(SLOW));
    let reads = first_list(&mut lobby, ThreadIndex::default());
    let open = lobby.open_key(&ChatHome::Home);
    assert!(lobby.is_new_thread(&open), "{open:?} is a draft");
    assert_ne!(open.thread, thread(SLOW));
    assert!(reads.is_empty(), "a draft has no transcript to read");
}

#[test]
fn a_failed_first_list_keeps_the_remembered_thread_for_the_next_one() {
    let mut lobby = lobby(HOME);
    lobby.remember_thread(&ChatHome::Home, thread(SLOW));
    let effects = lobby.open_tab(&ChatHome::Home, NOW);
    let [LobbyEffect::FetchThreads { ticket, .. }] = effects[..] else {
        panic!("one list read: {effects:?}")
    };
    lobby.apply(LobbyEvent::ThreadsRead {
        home: ChatHome::Home,
        ticket,
        result: Err(crate::wire::BrainError::Transport("closed".into())),
    });
    let effects = lobby.read_threads(&ChatHome::Home);
    let [LobbyEffect::FetchThreads { ticket, .. }] = effects[..] else {
        panic!("one list read: {effects:?}")
    };
    lobby.apply(LobbyEvent::ThreadsRead {
        home: ChatHome::Home,
        ticket,
        result: Ok(index()),
    });
    assert_eq!(lobby.open_key(&ChatHome::Home), home_key(SLOW));
}

#[test]
fn the_search_keeps_the_rows_whose_title_holds_the_query_in_any_case() {
    let lobby = lobby_with_default();
    let list = lobby.thread_list(&ChatHome::Home);
    let titles = |list: &ThreadList| -> Vec<Vec<String>> {
        [&list.pinned, &list.recent, &list.archived]
            .iter()
            .map(|rows| rows.iter().map(|r| r.title.clone()).collect())
            .collect()
    };
    // An empty query, or white space, keeps every row in its group and its order.
    assert_eq!(titles(&list.filtered("")), titles(&list));
    assert_eq!(titles(&list.filtered("  ")), titles(&list));
    assert_eq!(list.filtered("").shown().count(), 5);
    assert_eq!(
        titles(&list.filtered("  THE  ")),
        [
            vec!["Draft the release note".to_string()],
            vec![
                "What the first explore found".to_string(),
                "Summarize the test log".to_string(),
                "List the slow tests".to_string(),
            ],
            vec!["Rename the data folders".to_string()],
        ]
    );
    assert_eq!(
        titles(&list.filtered("Retry")),
        [vec![], vec!["Compare two retry rules".to_string()], vec![]]
    );
    assert_eq!(list.filtered("no such chat").shown().count(), 0);
    let filtered = list.filtered("budget");
    assert_eq!(
        filtered.archived.len(),
        1,
        "an archived row is a result too"
    );
    assert_eq!((filtered.loading, filtered.read_error), (false, None));
}

#[test]
fn a_title_holds_a_query_by_the_rule_of_the_session_search() {
    use crate::record::threads::title_holds;
    assert!(title_holds("Compare two retry rules", ""));
    assert!(title_holds("Compare two retry rules", " RETRY "));
    assert!(
        title_holds("Ärger mit Öl", "äRGER"),
        "the case folds beyond ASCII"
    );
    assert!(!title_holds("Compare two retry rules", "retry  rules"));
    assert!(!title_holds("", "a"));
}
