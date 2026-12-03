//! The Chat page's capability gate and its states: no lobby, a lobby without the chat home, the
//! first list on its way, a first run with no chat (a draft), and a listed chat.

use super::*;
use crate::chat_key::ThreadId;
use crate::lobby::{LobbyEffect, LobbyEvent};
use crate::models::chat::ThreadIndex;
use crate::models::{SessionIndex, SessionSummary};
use crate::test_support::fixture;
use std::time::Instant;

const NOW: f64 = 1_792_314_300.0;
const HOME: &[&str] = &["chat", "chat_stream", "chat_threads", "chat_home"];
/// The latest thread of the fixture that is not archived.
const RETRY: &str = "9a8b7c6d5e4f3a21";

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

fn index() -> ThreadIndex {
    serde_json::from_str(&fixture("chat-threads.json")).expect("the thread fixture")
}

/// The page opens the home, and its first list lands with `list`.
fn first_list(lobby: &mut Lobby, list: ThreadIndex) {
    let effects = lobby.open_tab(&ChatHome::Home, NOW);
    let ticket = effects.iter().find_map(|e| match e {
        LobbyEffect::FetchThreads { ticket, .. } => Some(*ticket),
        _ => None,
    });
    let ticket = ticket.expect("one list read");
    lobby.apply(LobbyEvent::ThreadsRead {
        home: ChatHome::Home,
        ticket,
        result: Ok(list),
    });
}

#[test]
fn a_lobby_without_the_chat_home_gives_the_unserved_page_and_asks_nothing() {
    for capabilities in [
        &["chat", "chat_stream", "chat_threads"][..],
        &["chat", "chat_home"][..],
        &["chat_threads", "chat_home"][..],
        &[][..],
    ] {
        let mut lobby = lobby(capabilities);
        assert!(!lobby.serves_chat_home(), "{capabilities:?}");
        assert_eq!(lobby.home_page(), HomePage::Unserved, "{capabilities:?}");
        assert!(
            lobby.open_tab(&ChatHome::Home, NOW).is_empty(),
            "no home call reaches a lobby that does not serve it: {capabilities:?}"
        );
        assert_eq!(HomePage::Unserved.key(), None, "no composer");
    }
}

#[test]
fn before_a_lobby_answers_the_page_says_so() {
    assert_eq!(Lobby::new().home_page(), HomePage::NoLobby);
}

#[test]
fn a_lobby_with_the_chat_home_loads_then_opens_its_latest_chat() {
    let mut lobby = lobby(HOME);
    assert!(lobby.serves_chat_home());
    assert_eq!(lobby.home_page(), HomePage::Loading);
    first_list(&mut lobby, index());
    let open = ChatKey {
        home: ChatHome::Home,
        thread: ThreadId::parse(RETRY).expect("an id"),
    };
    assert_eq!(lobby.home_page(), HomePage::Conversation(open.clone()));
    assert_eq!(lobby.home_page().key(), Some(&open));
}

#[test]
fn a_first_run_with_no_chat_opens_a_draft() {
    let mut lobby = lobby(HOME);
    first_list(&mut lobby, ThreadIndex::default());
    let HomePage::Draft(key) = lobby.home_page() else {
        panic!("a draft: {:?}", lobby.home_page());
    };
    assert_eq!(key.home, ChatHome::Home);
    assert!(
        !key.thread.is_main(),
        "a fresh id, never the session's main"
    );
    assert!(lobby.thread_list(&ChatHome::Home).shown().next().is_none());
}
