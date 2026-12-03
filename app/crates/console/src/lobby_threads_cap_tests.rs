//! The cap of a home: `chat_max_usd` of a
//! threads list, kept for that home until a later list; and the spend line of a chat that spent
//! nothing yet, `$0.00` of its home's cap (R34), in each home.

use super::*;
use crate::lobby::{ChatStreamEvent, LobbyEvent, LobbyStep, StreamEnd};
use crate::models::chat::ThreadIndex;
use crate::models::{ChatAnswer, ChatLog, SessionIndex, SessionSummary};
use crate::record::chat::SpendLine;
use crate::test_support::fixture;
use std::time::Instant;

const TASK: &str = "task-20261018T090000";
/// 2026-10-18 09:05:00 UTC.
const NOW: f64 = 1_792_314_300.0;
/// A chat of the chat home's fixture: the list has it.
const LECTURE: &str = "c4a1d0e9b8f70004";
const SERVED: &[&str] = &[
    "chat",
    "chat_stream",
    "chat_threads",
    "chat_home",
    "chat_about",
    "aemorphs",
];

/// A lobby attached with an index that lists `SERVED` and the live session `TASK`.
fn lobby() -> Lobby {
    let mut lobby = Lobby::new();
    lobby.apply(LobbyEvent::Index {
        index: SessionIndex {
            current: Some(TASK.into()),
            sessions: vec![SessionSummary {
                task: TASK.into(),
                live: true,
                ..SessionSummary::default()
            }],
            capabilities: SERVED.iter().map(|c| c.to_string()).collect(),
        },
        now: Instant::now(),
    });
    lobby
}

fn chat(id: &str) -> ChatKey {
    ChatKey {
        home: ChatHome::Home,
        thread: ThreadId::parse(id).expect("a thread id"),
    }
}

/// The fixture `name` as the lobby lists it, with the cap `cap`.
fn list(name: &str, cap: Option<f64>) -> ThreadIndex {
    let mut index: ThreadIndex = serde_json::from_str(&fixture(name)).expect("a thread fixture");
    index.chat_max_usd = cap;
    index
}

/// An empty list with the cap `cap`.
fn empty(cap: Option<f64>) -> ThreadIndex {
    ThreadIndex {
        chat_max_usd: cap,
        ..ThreadIndex::default()
    }
}

/// A new read of the list of `home`: its ticket.
fn ask(lobby: &mut Lobby, home: &ChatHome) -> u64 {
    match &lobby.read_threads(home)[..] {
        [LobbyEffect::FetchThreads { ticket, .. }] => *ticket,
        other => panic!("one list read of {home:?}: {other:?}"),
    }
}

/// The read `ticket` of the list of `home` lands with `result`.
fn lands(lobby: &mut Lobby, home: &ChatHome, ticket: u64, result: Result<ThreadIndex, BrainError>) {
    lobby.apply(LobbyEvent::ThreadsRead {
        home: home.clone(),
        ticket,
        result,
    });
}

/// The list of `home` is read, and the read lands with `index`.
fn listed(lobby: &mut Lobby, home: &ChatHome, index: ThreadIndex) {
    let ticket = ask(lobby, home);
    lands(lobby, home, ticket, Ok(index));
}

fn refused() -> BrainError {
    BrainError::Refused {
        status: 503,
        error: "the lobby is busy".into(),
    }
}

/// The words of the spend line of `key`.
fn line(lobby: &Lobby, key: &ChatKey) -> Option<String> {
    lobby.spend_line(key).map(|l| l.text)
}

#[test]
fn a_home_keeps_the_cap_of_its_latest_list_and_a_list_without_one_clears_it() {
    let mut lobby = lobby();
    let about = ChatHome::about(&chat(LECTURE));
    assert_eq!(lobby.home_cap(&ChatHome::Home), None, "no list yet");
    listed(
        &mut lobby,
        &ChatHome::Home,
        list("chat-home-threads.json", Some(25.0)),
    );
    assert_eq!(lobby.home_cap(&ChatHome::Home), Some(25.0));
    // The question chats of a chat have their own cap.
    listed(
        &mut lobby,
        &about,
        list("chat-about-threads.json", Some(10.0)),
    );
    assert_eq!(lobby.home_cap(&about), Some(10.0));
    assert_eq!(
        lobby.home_cap(&ChatHome::Home),
        Some(25.0),
        "each home keeps its own cap"
    );
    // A failed read is no list: the cap stays.
    let ticket = ask(&mut lobby, &ChatHome::Home);
    lands(&mut lobby, &ChatHome::Home, ticket, Err(refused()));
    assert_eq!(lobby.home_cap(&ChatHome::Home), Some(25.0));
    // An older read that lands after a newer one was asked changes nothing.
    let (older, newer) = (
        ask(&mut lobby, &ChatHome::Home),
        ask(&mut lobby, &ChatHome::Home),
    );
    lands(&mut lobby, &ChatHome::Home, older, Ok(empty(Some(5.0))));
    assert_eq!(lobby.home_cap(&ChatHome::Home), Some(25.0));
    // A later list with no cap (a lobby from before the key) clears it.
    lands(
        &mut lobby,
        &ChatHome::Home,
        newer,
        Ok(list("chat-home-threads.json", None)),
    );
    assert_eq!(lobby.home_cap(&ChatHome::Home), None);
    assert_eq!(lobby.home_cap(&about), Some(10.0));
}

#[test]
fn a_draft_shows_0_of_its_homes_cap_in_each_home_and_no_line_without_a_cap() {
    let mut lobby = lobby();
    let about = ChatHome::about(&chat(LECTURE));
    let homes = [
        (ChatHome::Session(TASK.into()), 25.0, "$0.00 of $25 chat"),
        (ChatHome::Home, 25.0, "$0.00 of $25 chat"),
        (
            ChatHome::Aemorph("calculus".into()),
            25.0,
            "$0.00 of $25 chat",
        ),
        (about.clone(), 10.0, "$0.00 of $10 chat"),
    ];
    // The question chat's draft has the cap of a question chat, not the chat's.
    for (home, cap, words) in &homes {
        listed(&mut lobby, home, empty(Some(*cap)));
        let draft = lobby
            .new_chat(home, false, NOW)
            .expect("New chat")
            .key()
            .clone();
        assert!(lobby.is_new_thread(&draft), "{draft:?} is a draft");
        assert_eq!(lobby.chat_state(&draft).and_then(Chat::spend), None);
        assert_eq!(
            lobby.spend_line(&draft),
            Some(SpendLine::new(0.0, Some(*cap))),
            "{home:?}"
        );
        assert_eq!(line(&lobby, &draft).as_deref(), Some(*words));
    }
    // With no cap of its home, a draft has no line, as before.
    for (home, _, _) in &homes {
        listed(&mut lobby, home, empty(None));
        let draft = lobby.open_key(home);
        assert!(lobby.is_new_thread(&draft));
        assert_eq!(lobby.spend_line(&draft), None, "{home:?}");
    }
}

#[test]
fn a_chat_with_a_spend_shows_its_own_and_a_listed_chat_waits_for_its_transcript() {
    let mut lobby = lobby();
    listed(
        &mut lobby,
        &ChatHome::Home,
        list("chat-home-threads.json", Some(25.0)),
    );
    // The list has the lecture's chat: it spent, so no line shows `$0.00` while its transcript
    // is on its way.
    let lecture = chat(LECTURE);
    let effects = lobby.open_thread(&lecture);
    let ticket = effects
        .iter()
        .find_map(|e| match e {
            LobbyEffect::FetchChat { ticket, .. } => Some(*ticket),
            _ => None,
        })
        .expect("the transcript is read");
    assert_eq!(lobby.spend_line(&lecture), None);
    // Its transcript gives its spend and its cap, as before.
    lobby.apply(LobbyEvent::ChatRead {
        key: lecture.clone(),
        ticket,
        result: Ok(ChatLog {
            chat_usd: 0.42,
            chat_max_usd: Some(25.0),
            ..ChatLog::default()
        }),
    });
    assert_eq!(line(&lobby, &lecture).as_deref(), Some("$0.42 of $25 chat"));
    // A transcript with no cap: the spend alone, as before; the home's cap does not stand in.
    let effects = lobby.open_thread(&lecture);
    let ticket = effects
        .iter()
        .find_map(|e| match e {
            LobbyEffect::FetchChat { ticket, .. } => Some(*ticket),
            _ => None,
        })
        .expect("the transcript is read again");
    lobby.apply(LobbyEvent::ChatRead {
        key: lecture.clone(),
        ticket,
        result: Ok(ChatLog {
            chat_usd: 0.42,
            ..ChatLog::default()
        }),
    });
    assert_eq!(line(&lobby, &lecture).as_deref(), Some("$0.42 chat"));
}

#[test]
fn a_drafts_first_question_keeps_0_until_its_answer_gives_the_spend() {
    let mut lobby = lobby();
    let about = ChatHome::about(&chat(LECTURE));
    listed(
        &mut lobby,
        &ChatHome::Home,
        list("chat-home-threads.json", Some(25.0)),
    );
    listed(&mut lobby, &about, empty(Some(10.0)));
    let question = lobby.open_key(&about);
    let LobbyStep::Sent { id, .. } = lobby.chat(&question, "Which point is hardest?", NOW) else {
        panic!("the question goes")
    };
    assert_eq!(
        line(&lobby, &question).as_deref(),
        Some("$0.00 of $10 chat")
    );
    lobby.apply(LobbyEvent::ChatStream(ChatStreamEvent::Ended {
        id,
        key: question.clone(),
        end: Ok(StreamEnd::Done(ChatAnswer {
            reply: "The third.".into(),
            cost_usd: Some(0.01),
            chat_usd: 0.01,
            chat_max_usd: Some(10.0),
            ..ChatAnswer::default()
        })),
    }));
    assert_eq!(
        line(&lobby, &question).as_deref(),
        Some("$0.01 of $10 chat")
    );
}
