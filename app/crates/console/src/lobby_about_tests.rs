//! Question chats: the gate, the calls of a question chat (`about` and `thread`, never `task`),
//! the chat home's list that never holds one, two composers that never send to each other and can
//! stream at one time, the dot of a reply that does not show, an archived chat, and no file.

use super::*;
use crate::attach::Composer;
use crate::controls::PressId;
use crate::lobby::{
    ChatRefusal, ChatStreamEvent, LobbyEffect, LobbyEvent, LobbyStep, MetaPress, StreamEnd,
};
use crate::models::chat::ThreadIndex;
use crate::models::{ChatAnswer, SessionIndex, SessionSummary};
use crate::record::threads::MarkKind;
use crate::test_support::fixture;
use std::time::Instant;

/// 2026-10-18 09:05:00 UTC.
const NOW: f64 = 1_792_314_300.0;
const ABOUT: &[&str] = &[
    "chat",
    "chat_stream",
    "chat_threads",
    "chat_home",
    "files",
    "chat_about",
];
/// A chat of the chat home's fixture, an archived one, and the question chats about the first.
const LECTURE: &str = "c4a1d0e9b8f70004";
const OLD_BUDGET: &str = "c4a1d0e9b8f70008";
const HARDEST: &str = "a7e0c3b2d1f40001";
const TERMS: &str = "a7e0c3b2d1f40002";

fn thread(id: &str) -> crate::chat_key::ThreadId {
    crate::chat_key::ThreadId::parse(id).expect("a thread id")
}

fn chat(id: &str) -> ChatKey {
    ChatKey {
        home: ChatHome::Home,
        thread: thread(id),
    }
}

fn question(about: &str, id: &str) -> ChatKey {
    ChatKey::about(&chat(about), thread(id))
}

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

fn list(name: &str) -> ThreadIndex {
    serde_json::from_str(&fixture(name)).expect("a thread fixture")
}

/// The list of `home` is read and lands with `index`: the effects that the landing asked for.
fn listed(lobby: &mut Lobby, home: &ChatHome, index: ThreadIndex) -> Vec<LobbyEffect> {
    let effects = lobby.open_tab(home, NOW);
    let ticket = effects
        .iter()
        .find_map(|e| match e {
            LobbyEffect::FetchThreads {
                home: asked,
                ticket,
            } if asked == home => Some(*ticket),
            _ => None,
        })
        .unwrap_or_else(|| panic!("one list read of {home:?}: {effects:?}"));
    lobby.apply(LobbyEvent::ThreadsRead {
        home: home.clone(),
        ticket,
        result: Ok(index),
    })
}

/// A lobby that serves question chats, with the chat home listed and the lecture's chat open.
fn served() -> Lobby {
    let mut lobby = lobby(ABOUT);
    listed(&mut lobby, &ChatHome::Home, list("chat-home-threads.json"));
    lobby.open_thread(&chat(LECTURE));
    lobby
}

/// Sends `text` in `key`: its press and the one streamed question that it asks for.
fn send(lobby: &mut Lobby, key: &ChatKey, text: &str) -> PressId {
    let LobbyStep::Sent { id, effects } = lobby.chat(key, text, NOW - 2.0) else {
        panic!("the question goes: {:?}", lobby.chat_refusal(key, text))
    };
    let [
        LobbyEffect::ChatStream {
            key: asked, files, ..
        },
    ] = &effects[..]
    else {
        panic!("one streamed question: {effects:?}")
    };
    assert_eq!(asked, key, "the question goes to its own conversation");
    assert!(files.is_empty(), "a question names no file here");
    id
}

fn done(reply: &str) -> ChatAnswer {
    ChatAnswer {
        reply: reply.into(),
        cost_usd: Some(0.01),
        chat_usd: 0.01,
        chat_max_usd: Some(3.0),
        ..ChatAnswer::default()
    }
}

fn end(lobby: &mut Lobby, id: PressId, key: &ChatKey, reply: &str) -> Vec<LobbyEffect> {
    lobby.apply(LobbyEvent::ChatStream(ChatStreamEvent::Ended {
        id,
        key: key.clone(),
        end: Ok(StreamEnd::Done(done(reply))),
    }))
}

#[test]
fn a_lobby_without_chat_about_or_a_draft_chat_has_no_question_chats() {
    let mut without = lobby(&ABOUT[..5]);
    listed(
        &mut without,
        &ChatHome::Home,
        list("chat-home-threads.json"),
    );
    assert!(!without.serves_about());
    assert_eq!(without.about_home(&chat(LECTURE)), None);
    assert!(
        without
            .open_tab(&ChatHome::about(&chat(LECTURE)), NOW)
            .is_empty()
    );
    let mut lobby = served();
    assert!(lobby.serves_about());
    assert_eq!(
        lobby.about_home(&chat(LECTURE)),
        Some(ChatHome::about(&chat(LECTURE)))
    );
    // A draft has nothing to ask about: no row and no turn.
    let draft = lobby
        .new_chat(&ChatHome::Home, true, NOW)
        .expect("a draft")
        .key()
        .clone();
    assert!(lobby.is_draft(&draft));
    assert_eq!(lobby.about_home(&draft), None);
    // A session's chat has the Chat tab, not question chats.
    assert_eq!(lobby.about_home(&ChatKey::main("task-1")), None);
}

#[test]
fn each_call_of_a_question_chat_names_its_own_conversation() {
    let mut lobby = served();
    let home = ChatHome::about(&chat(LECTURE));
    let effects = lobby.open_tab(&home, NOW);
    let [
        LobbyEffect::FetchThreads {
            home: asked,
            ticket,
        },
    ] = &effects[..]
    else {
        panic!("the question chats of the chat are listed: {effects:?}")
    };
    assert_eq!(*asked, home);
    lobby.apply(LobbyEvent::ThreadsRead {
        home: home.clone(),
        ticket: *ticket,
        result: Ok(list("chat-about-threads.json")),
    });
    // The latest question chat that is not archived opens, and its transcript is read.
    let open = lobby.open_key(&home);
    assert_eq!(open, question(LECTURE, HARDEST));
    let effects = lobby.open_chat(&question(LECTURE, TERMS));
    assert!(
        matches!(&effects[..], [LobbyEffect::FetchChat { key, .. }] if *key == question(LECTURE, TERMS))
    );
    send(&mut lobby, &open, "Which point is the hardest?");
    let LobbyStep::Sent { effects, .. } =
        lobby.thread_press(&open, MetaPress::Rename("Hard points".into()))
    else {
        panic!("the rename goes")
    };
    assert!(
        matches!(&effects[..], [LobbyEffect::ThreadMeta { key, .. }] if *key == open),
        "{effects:?}"
    );
    // A question chat proposes no thought.
    let turn = crate::models::ChatTurn {
        who: "seat".into(),
        text: Some("The ratio test.".into()),
        think: Some("Study the ratio test".into()),
        ..crate::models::ChatTurn::default()
    };
    assert_eq!(crate::lobby::proposed_thought(&open, &turn), None);
}

#[test]
fn the_chat_homes_own_list_never_holds_a_question_chat() {
    let mut lobby = served();
    let home = ChatHome::about(&chat(LECTURE));
    listed(&mut lobby, &home, list("chat-about-threads.json"));
    let made = lobby
        .new_chat(&home, true, NOW)
        .expect("a new question chat");
    let id = send(&mut lobby, made.key(), "What does the second point mean?");
    end(&mut lobby, id, made.key(), "It is the ratio test.");
    let chats = lobby.thread_list(&ChatHome::Home);
    let rows: Vec<&ChatKey> = chats
        .shown()
        .chain(&chats.archived)
        .map(|r| &r.key)
        .collect();
    assert!(
        rows.iter().all(|key| key.home == ChatHome::Home),
        "the chat home's list holds only its chats: {rows:?}"
    );
    let questions = lobby.thread_list(&home);
    assert!(questions.shown().any(|r| r.key == *made.key()));
}

#[test]
fn a_send_from_one_composer_never_goes_to_the_other_and_both_stream_at_one_time() {
    let mut lobby = served();
    let home = ChatHome::about(&chat(LECTURE));
    listed(&mut lobby, &home, list("chat-about-threads.json"));
    let (main, side) = (chat(LECTURE), lobby.open_key(&home));
    let asked_main = send(&mut lobby, &main, "Add a fourth point.");
    // The main chat streams, and the question chat can still ask.
    assert_eq!(lobby.chat_refusal(&side, "Why?"), None);
    let asked_side = send(&mut lobby, &side, "Why is the ratio test first?");
    assert_ne!(asked_main, asked_side);
    for (id, key, text) in [
        (asked_main, &main, "A fourth point:"),
        (asked_side, &side, "It is first because"),
    ] {
        lobby.apply(LobbyEvent::ChatStream(ChatStreamEvent::Delta {
            id,
            key: key.clone(),
            text: text.into(),
        }));
    }
    let streamed = |key: &ChatKey| {
        let chat = lobby.chat_state(key).expect("a chat");
        chat.streaming().map(|(_, text)| text.to_string())
    };
    assert_eq!(streamed(&main).as_deref(), Some("A fourth point:"));
    assert_eq!(streamed(&side).as_deref(), Some("It is first because"));
    // Each one is refused a second question while its own streams, not for the other's.
    assert_eq!(
        lobby.chat_refusal(&main, "More?"),
        Some(ChatRefusal::Answering)
    );
    assert_eq!(
        lobby.chat_refusal(&side, "More?"),
        Some(ChatRefusal::Answering)
    );
    // The side reply ends, and the main one still streams.
    end(
        &mut lobby,
        asked_side,
        &side,
        "It is first because it is the simplest.",
    );
    assert!(lobby.chat_state(&main).is_some_and(|c| c.is_asking()));
    assert!(!lobby.chat_state(&side).is_some_and(|c| c.is_asking()));
    // The two transcripts hold their own questions only.
    let words = |key: &ChatKey| -> Vec<String> {
        let turns = lobby.chat_state(key).map(|c| c.turns()).unwrap_or_default();
        turns.into_iter().filter_map(|t| t.text).collect()
    };
    assert!(!words(&main).iter().any(|t| t.contains("ratio test first")));
    assert!(!words(&side).iter().any(|t| t.contains("fourth point")));
}

#[test]
fn a_reply_that_lands_while_the_question_chats_do_not_show_is_the_chats_dot() {
    let mut lobby = served();
    let lecture = chat(LECTURE);
    let home = ChatHome::about(&lecture);
    listed(&mut lobby, &home, list("chat-about-threads.json"));
    let open = lobby.open_key(&home);
    // The panel shows: a reply in its open question chat is seen.
    lobby.show_about(Some(home.clone()));
    let id = send(&mut lobby, &open, "Which point is the hardest?");
    end(&mut lobby, id, &open, "The third.");
    assert!(!lobby.about_unread(&lecture));
    assert_eq!(lobby.thread_mark(&open), None);
    // The panel closes while the next reply streams: the reply lands unseen.
    let id = send(&mut lobby, &open, "And the easiest?");
    lobby.show_about(None);
    end(&mut lobby, id, &open, "The first.");
    assert!(lobby.about_unread(&lecture), "the dot shows");
    assert_eq!(lobby.thread_mark(&open), Some(MarkKind::Unread));
    // Another chat's question chats have no dot.
    assert!(!lobby.about_unread(&chat("c4a1d0e9b8f70001")));
    // The panel shows again: the dot clears.
    lobby.show_about(Some(home));
    assert!(!lobby.about_unread(&lecture));
    assert_eq!(lobby.thread_mark(&open), None);
}

#[test]
fn an_archived_chat_shows_its_question_chats_and_closes_their_composer() {
    let mut lobby = served();
    let old = chat(OLD_BUDGET);
    assert!(lobby.is_archived(&old));
    let home = lobby
        .about_home(&old)
        .expect("an archived chat has its question chats");
    listed(&mut lobby, &home, list("chat-about-threads.json"));
    let key = lobby.open_key(&home);
    let refusal = lobby.composer_refusal(&key).expect("closed");
    assert_eq!(refusal, ChatRefusal::ChatArchived);
    assert!(refusal.closes());
    assert_eq!(
        refusal.words(),
        "This chat is archived. Unarchive it to ask about it."
    );
    assert!(matches!(
        lobby.chat(&key, "Why?", NOW),
        LobbyStep::NotSent(_)
    ));
    // A read still works: the open question chat was read at the list, and another one reads.
    let reads = lobby.open_chat(&ChatKey::about(&old, thread(TERMS)));
    assert!(matches!(&reads[..], [LobbyEffect::FetchChat { .. }]));
    // A question chat of a chat that is not archived is open.
    let open = lobby.open_key(&ChatHome::about(&chat(LECTURE)));
    assert_eq!(lobby.composer_refusal(&open), None);
}

#[test]
fn a_question_chat_takes_no_file() {
    let lobby = served();
    let side = Composer::Chat(question(LECTURE, HARDEST));
    assert!(!lobby.attach_shown(&side, None));
    assert_eq!(
        lobby.attach_refusal(&side, None).as_deref(),
        Some("This brain's chat does not take files.")
    );
    // The chat itself takes files.
    assert!(lobby.attach_shown(&Composer::Chat(chat(LECTURE)), None));
}
