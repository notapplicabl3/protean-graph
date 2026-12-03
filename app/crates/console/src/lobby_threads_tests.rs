//! The threads of a session's Chat tab: the capability gate, the first list and the open thread,
//! separate conversations, a stream event that reaches only its own thread, the draft rule, the
//! marks and the unread dot, the archive with its refusal and Undo.

use super::*;
use crate::attach::Composer;
use crate::lobby::{
    ChatOutcome, ChatRefusal, ChatStreamEvent, LobbyEvent, LobbyStep, MetaItem, StreamEnd,
};
use crate::models::chat::{ThreadIndex, ThreadMeta};
use crate::models::{ChatAnswer, ChatLog, SessionIndex, SessionSummary};
use crate::test_support::fixture;
use std::time::Instant;

const TASK: &str = "task-20261018T090000";
/// 2026-10-18 09:05:00 UTC.
const NOW: f64 = 1_792_314_300.0;
/// Threads of the fixture: a question streams in one, one failed, one is pinned.
const RETRY: &str = "9a8b7c6d5e4f3a21";
const TEST_LOG: &str = "5d4c3b2a1f0e9d81";
const SLOW: &str = "3e2d1c0b9a8f7e61";
const NOTE: &str = "7c1e0a9b2d4f6e81";
const OLD: &str = "2b1a0f9e8d7c6b51";

fn home() -> ChatHome {
    ChatHome::Session(TASK.to_string())
}

fn key(thread: &str) -> ChatKey {
    ChatKey::session(TASK, ThreadId::parse(thread).expect("a thread id"))
}

fn index() -> ThreadIndex {
    serde_json::from_str(&fixture("chat-threads.json")).expect("the thread fixture")
}

/// A lobby attached with an index that lists `capabilities` and `TASK`.
fn lobby(capabilities: &[&str]) -> Lobby {
    let mut lobby = Lobby::new();
    lobby.apply(LobbyEvent::Index {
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
    lobby
}

const THREADS: &[&str] = &["chat", "chat_stream", "chat_threads"];

/// The ticket of the one list read in `effects`.
fn list_ticket(effects: &[LobbyEffect]) -> u64 {
    let tickets: Vec<u64> = effects
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::FetchThreads { ticket, .. } => Some(*ticket),
            _ => None,
        })
        .collect();
    assert_eq!(tickets.len(), 1, "one list read: {effects:?}");
    tickets[0]
}

/// The transcript reads in `effects`, by key and ticket.
fn reads(effects: &[LobbyEffect]) -> Vec<(ChatKey, u64)> {
    effects
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::FetchChat { key, ticket } => Some((key.clone(), *ticket)),
            _ => None,
        })
        .collect()
}

/// The tab opened and the list landed with `list`; the effects that the landing asked for.
fn listed(lobby: &mut Lobby, list: ThreadIndex) -> Vec<LobbyEffect> {
    let effects = lobby.open_tab(&home(), NOW);
    let ticket = list_ticket(&effects);
    lobby.apply(LobbyEvent::ThreadsRead {
        home: home(),
        ticket,
        result: Ok(list),
    })
}

/// A transcript of one question and its answer.
fn exchange(question: &str, reply: &str) -> ChatLog {
    let asked = ChatTurn {
        when: "2026-10-18T09:00:00+00:00".into(),
        ..ChatTurn::operator(question)
    };
    let answered = ChatTurn {
        when: "2026-10-18T09:00:20+00:00".into(),
        who: "seat".into(),
        text: Some(reply.into()),
        cost_usd: Some(0.02),
        ..ChatTurn::default()
    };
    ChatLog {
        turns: vec![asked, answered],
        chat_usd: 0.02,
        chat_max_usd: Some(3.0),
        ..Default::default()
    }
}

fn land(lobby: &mut Lobby, (key, ticket): (ChatKey, u64), log: ChatLog) {
    lobby.apply(LobbyEvent::ChatRead {
        key,
        ticket,
        result: Ok(log),
    });
}

/// Sends `text` in `key`: its press, and the conversation that its one effect names.
fn send(lobby: &mut Lobby, key: &ChatKey, text: &str) -> PressId {
    let LobbyStep::Sent { id, effects } = lobby.chat(key, text, NOW - 2.0) else {
        panic!("the question goes: {:?}", lobby.chat_refusal(key, text))
    };
    let [LobbyEffect::ChatStream { key: asked, .. }] = &effects[..] else {
        panic!("one streamed question: {effects:?}")
    };
    assert_eq!(asked, key);
    id
}

fn done(reply: &str) -> ChatAnswer {
    ChatAnswer {
        reply: reply.into(),
        cost_usd: Some(0.02),
        chat_usd: 0.04,
        chat_max_usd: Some(3.0),
        ..ChatAnswer::default()
    }
}

#[test]
fn a_lobby_without_chat_threads_gets_the_calls_of_before_and_no_thread_part() {
    let mut lobby = lobby(&["chat", "chat_stream"]);
    let effects = lobby.open_tab(&home(), NOW);
    assert!(
        matches!(&effects[..], [LobbyEffect::FetchChat { key, .. }] if *key == ChatKey::main(TASK)),
        "the transcript of main, and no list: {effects:?}"
    );
    assert!(!lobby.serves_threads());
    assert_eq!(lobby.open_key(&home()), ChatKey::main(TASK));
    assert!(!lobby.threads_loading(&home()));
    assert_eq!(lobby.thread_list(&home()), ThreadList::default());
    assert_eq!(lobby.new_chat(&home(), true, NOW), None);
    assert!(lobby.thread_items(&ChatKey::main(TASK)).is_empty());
    assert!(!lobby.is_draft(&ChatKey::main(TASK)));
    // A thread other than main is not served: its composer is closed and nothing goes.
    let other = key("abcdefgh");
    assert_eq!(lobby.composer_refusal(&other), Some(ChatRefusal::NotServed));
    assert!(matches!(
        lobby.chat(&other, "Hello?", NOW),
        LobbyStep::NotSent(_)
    ));
    assert!(lobby.open_thread(&other).is_empty());
    assert!(matches!(
        lobby.thread_press(&ChatKey::main(TASK), MetaPress::Pin),
        LobbyStep::NotSent(_)
    ));
    // main itself asks as before.
    assert!(matches!(
        lobby.chat(&ChatKey::main(TASK), "Hello?", NOW),
        LobbyStep::Sent { .. }
    ));
}

#[test]
fn the_first_list_opens_the_latest_thread_that_is_not_archived_and_reads_it() {
    let mut lobby = lobby(THREADS);
    let effects = lobby.open_tab(&home(), NOW);
    // The list first: no transcript is read before it lands.
    assert!(reads(&effects).is_empty(), "{effects:?}");
    assert!(lobby.threads_loading(&home()));
    assert!(lobby.thread_list(&home()).loading);
    let ticket = list_ticket(&effects);
    let after = lobby.apply(LobbyEvent::ThreadsRead {
        home: home(),
        ticket,
        result: Ok(index()),
    });
    assert!(!lobby.threads_loading(&home()));
    assert_eq!(lobby.open_key(&home()), key(RETRY));
    assert_eq!(reads(&after).len(), 1);
    assert_eq!(reads(&after)[0].0, key(RETRY));
    // An older read that lands late changes nothing.
    let late = lobby.apply(LobbyEvent::ThreadsRead {
        home: home(),
        ticket,
        result: Ok(ThreadIndex::default()),
    });
    assert!(late.is_empty());
    assert_eq!(lobby.thread_list(&home()).recent.len(), 4);
    // A session with no thread opens main, which a first send makes. Its transcript is read as
    // before threads, for the spend line.
    let mut empty = self::lobby(THREADS);
    let after = listed(&mut empty, ThreadIndex::default());
    assert_eq!(reads(&after).len(), 1);
    assert_eq!(reads(&after)[0].0, ChatKey::main(TASK));
    assert_eq!(empty.open_key(&home()), ChatKey::main(TASK));
    assert!(empty.is_draft(&ChatKey::main(TASK)));
    assert!(!empty.is_new_thread(&ChatKey::main(TASK)));
    assert_eq!(empty.thread_title(&ChatKey::main(TASK)), "New chat");
}

#[test]
fn the_list_has_the_pinned_group_then_the_latest_first_with_one_mark_for_each_row() {
    let mut lobby = lobby(THREADS);
    listed(&mut lobby, index());
    let list = lobby.thread_list(&home());
    let ids = |rows: &[ThreadRow]| -> Vec<String> {
        rows.iter().map(|r| r.key.thread.to_string()).collect()
    };
    assert_eq!(ids(&list.pinned), [NOTE]);
    assert_eq!(ids(&list.recent), [RETRY, "main", TEST_LOG, SLOW]);
    assert_eq!(ids(&list.archived), [OLD, "0f9e8d7c6b5a4f31"]);
    assert_eq!(list.recent[0].title, "Compare two retry rules");
    let marks: Vec<Option<MarkKind>> = list.recent.iter().map(|r| r.mark).collect();
    assert_eq!(
        marks,
        [
            Some(MarkKind::Streaming),
            None,
            None,
            Some(MarkKind::Failed)
        ]
    );
    assert!(list.recent[0].open, "the open row has its cue");
    assert_eq!(list.shown().count(), 5);
    // Each listed thread has its menu: an archived one has Unarchive only.
    assert_eq!(
        lobby.thread_items(&key(NOTE)),
        [MetaItem::Rename, MetaItem::Unpin, MetaItem::Archive]
    );
    assert_eq!(lobby.thread_items(&key(OLD)), [MetaItem::Unarchive]);
}

#[test]
fn two_threads_of_one_session_hold_separate_transcripts_drafts_and_spend() {
    let mut lobby = lobby(&["chat", "chat_stream", "chat_threads", "files"]);
    listed(&mut lobby, index());
    let (a, b) = (ChatKey::main(TASK), key(TEST_LOG));
    let read_a = reads(&lobby.open_thread(&a));
    land(
        &mut lobby,
        read_a[0].clone(),
        exchange("What did the explore find?", "A tick."),
    );
    let read_b = reads(&lobby.open_thread(&b));
    let mut log_b = exchange("Summarize the test log.", "Two tests fail.");
    log_b.chat_usd = 0.05;
    land(&mut lobby, read_b[0].clone(), log_b);
    let text = |key: &ChatKey| -> Vec<String> {
        lobby
            .chat_state(key)
            .map(|c| c.turns().into_iter().filter_map(|t| t.text).collect())
            .unwrap_or_default()
    };
    assert_eq!(text(&a), ["What did the explore find?", "A tick."]);
    assert_eq!(text(&b), ["Summarize the test log.", "Two tests fail."]);
    assert_eq!(
        lobby.chat_state(&a).and_then(Chat::spend),
        Some((0.02, Some(3.0)))
    );
    assert_eq!(
        lobby.chat_state(&b).and_then(Chat::spend),
        Some((0.05, Some(3.0)))
    );
    // Each thread's composer is its own: a draft's files stay with their thread.
    assert_ne!(Composer::Chat(a.clone()), Composer::Chat(b.clone()));
    assert!(lobby.draft(&Composer::Chat(a)).is_none());
    // The open thread is the last one pressed.
    assert_eq!(lobby.open_key(&home()), b);
}

#[test]
fn a_stream_event_reaches_only_its_own_thread() {
    let mut lobby = lobby(THREADS);
    listed(&mut lobby, index());
    let (a, b) = (ChatKey::main(TASK), key(TEST_LOG));
    let first = send(&mut lobby, &a, "Which unit failed?");
    let second = send(&mut lobby, &b, "Which test is slow?");
    // A second thread asks while the first waits: one chat in flight for each thread.
    assert!(lobby.chat_state(&a).is_some_and(Chat::is_asking));
    assert!(lobby.chat_state(&b).is_some_and(Chat::is_asking));
    lobby.apply(LobbyEvent::ChatStream(ChatStreamEvent::Delta {
        id: second,
        key: b.clone(),
        text: "The grader test.".into(),
    }));
    // The press of one thread with the key of the other reaches neither.
    lobby.apply(LobbyEvent::ChatStream(ChatStreamEvent::Delta {
        id: first,
        key: b.clone(),
        text: "wrong thread".into(),
    }));
    assert_eq!(
        lobby
            .chat_state(&b)
            .and_then(Chat::streaming)
            .map(|(_, t)| t.to_string()),
        Some("The grader test.".to_string())
    );
    assert!(lobby.chat_state(&a).and_then(Chat::streaming).is_none());
    assert!(matches!(
        lobby.chat_state(&a).map(Chat::phase),
        Some(ChatPhase::Asking { .. })
    ));
    let effects = lobby.apply(LobbyEvent::ChatStream(ChatStreamEvent::Ended {
        id: first,
        key: a.clone(),
        end: Ok(StreamEnd::Done(done("u-2 failed."))),
    }));
    assert_eq!(
        reads(&effects)[0].0,
        a,
        "the transcript of its own thread is read"
    );
    assert_eq!(list_ticket(&effects), list_ticket(&effects), "and the list");
    assert!(matches!(
        lobby.chat_state(&a).and_then(Chat::last_outcome),
        Some((_, ChatOutcome::Answered(_)))
    ));
    assert!(lobby.chat_state(&b).and_then(Chat::streaming).is_some());
    assert!(lobby.chat_state(&b).and_then(Chat::last_outcome).is_none());
}

#[test]
fn a_new_chat_is_a_draft_and_no_call_goes_before_its_first_send() {
    let mut lobby = lobby(THREADS);
    listed(&mut lobby, index());
    let made = lobby.new_chat(&home(), true, NOW).expect("New chat");
    let NewChat::Opened(draft) = made else {
        panic!("a new draft opens: {made:?}")
    };
    assert!(crate::chat_key::is_thread_id(draft.thread.as_str()));
    assert!(lobby.thread_summary(&draft).is_none());
    assert_eq!(lobby.open_key(&home()), draft);
    assert!(lobby.is_draft(&draft));
    assert_eq!(lobby.thread_title(&draft), "New chat");
    // No row, and no read of a transcript that does not exist.
    let list = lobby.thread_list(&home());
    assert!(list.shown().all(|r| r.key != draft));
    assert!(lobby.follow_tab(&home(), NOW).is_empty());
    assert!(lobby.open_chat(&draft).is_empty());
    assert!(lobby.thread_items(&draft).is_empty());
    // New chat on an empty draft only moves the focus.
    assert_eq!(
        lobby.new_chat(&home(), true, NOW),
        Some(NewChat::Focus(draft.clone()))
    );
    // A draft with words gives way to a new draft.
    let other = lobby.new_chat(&home(), false, NOW).expect("New chat");
    assert!(matches!(&other, NewChat::Opened(k) if *k != draft));
    lobby.open_thread(&draft);
    // The first send carries the new id, and the thread has its row at once.
    send(&mut lobby, &draft, "Compare the two caches.\nIn short.");
    assert!(!lobby.is_draft(&draft));
    let list = lobby.thread_list(&home());
    let row = list.recent.iter().find(|r| r.key == draft).expect("a row");
    assert_eq!(row.title, "Compare the two caches.");
    assert_eq!(row.mark, Some(MarkKind::Streaming));
    assert_eq!(list.recent[0].key, draft, "the newest activity is first");
}

#[test]
fn a_reply_in_a_thread_that_is_not_open_is_unread_until_the_thread_opens() {
    let mut lobby = lobby(THREADS);
    listed(&mut lobby, index());
    let (a, b) = (ChatKey::main(TASK), key(TEST_LOG));
    lobby.open_thread(&b);
    let id = send(&mut lobby, &b, "Summarize it again.");
    lobby.open_thread(&a);
    let ended = lobby.apply(LobbyEvent::ChatStream(ChatStreamEvent::Ended {
        id,
        key: b.clone(),
        end: Ok(StreamEnd::Done(done("Two tests fail."))),
    }));
    assert_eq!(lobby.thread_mark(&b), Some(MarkKind::Unread));
    assert_eq!(lobby.thread_mark(&a), None, "the open thread has no dot");
    lobby.open_thread(&b);
    assert_eq!(lobby.thread_mark(&b), None, "opening it clears the dot");
    // A list whose turns grew while a thread was not open marks it too; the first marks none.
    let mut grown = index();
    for thread in &mut grown.threads {
        if thread.id == NOTE {
            thread.turns += 2;
        }
    }
    // The answer asked for the list again.
    let ticket = list_ticket(&ended);
    lobby.apply(LobbyEvent::ThreadsRead {
        home: home(),
        ticket,
        result: Ok(grown),
    });
    assert_eq!(lobby.thread_mark(&key(NOTE)), Some(MarkKind::Unread));
    assert_eq!(lobby.thread_mark(&key(TEST_LOG)), None);
}

#[test]
fn an_archived_thread_closes_its_composer_and_the_lobbys_refusal_reads_the_list_again() {
    let mut lobby = lobby(THREADS);
    listed(&mut lobby, index());
    let old = key(OLD);
    assert!(lobby.is_archived(&old));
    let refusal = lobby.composer_refusal(&old).expect("closed");
    assert_eq!(refusal, ChatRefusal::Archived);
    assert!(refusal.closes());
    assert_eq!(
        refusal.words(),
        "This chat is archived. Unarchive it to ask again."
    );
    assert!(matches!(
        lobby.chat(&old, "Still there?", NOW),
        LobbyStep::NotSent(_)
    ));
    // The list was older than the lobby: the lobby refuses, the question returns, the list is
    // read again.
    let b = key(TEST_LOG);
    let id = send(&mut lobby, &b, "One more?");
    let effects = lobby.apply(LobbyEvent::ChatStream(ChatStreamEvent::Ended {
        id,
        key: b.clone(),
        end: Err(crate::wire::BrainError::Refused {
            status: 409,
            error: "thread is archived".into(),
        }),
    }));
    assert!(matches!(
        lobby.chat_state(&b).and_then(Chat::last_outcome),
        Some((_, ChatOutcome::Refused { status: 409, .. }))
    ));
    list_ticket(&effects);
}

#[test]
fn archive_opens_the_next_thread_and_undo_brings_it_back() {
    let mut lobby = lobby(THREADS);
    listed(&mut lobby, index());
    let open = lobby.open_key(&home());
    assert_eq!(open, key(RETRY));
    let LobbyStep::Sent { id, effects } = lobby.thread_press(&open, MetaPress::Archive) else {
        panic!("Archive goes")
    };
    assert_eq!(
        effects,
        vec![LobbyEffect::ThreadMeta {
            id,
            key: open.clone(),
            change: MetaPress::Archive.change(),
        }]
    );
    assert!(lobby.is_thread_pending(&open));
    assert!(matches!(
        lobby.thread_press(&open, MetaPress::Pin),
        LobbyStep::NotSent(_)
    ));
    let after = lobby.apply(LobbyEvent::ThreadMetaSet {
        id,
        key: open.clone(),
        result: Ok(ThreadMeta {
            title: "Compare two retry rules".into(),
            title_source: "seat".into(),
            pinned: false,
            archived: true,
        }),
    });
    assert_eq!(lobby.archived_thread(), Some(&open));
    assert_eq!(
        lobby.open_key(&home()),
        ChatKey::main(TASK),
        "the next thread opens"
    );
    assert_eq!(reads(&after)[0].0, ChatKey::main(TASK));
    list_ticket(&after);
    let LobbyStep::Sent { effects, .. } = lobby.undo_thread_archive() else {
        panic!("Undo goes")
    };
    assert!(matches!(
        &effects[..],
        [LobbyEffect::ThreadMeta { change, .. }] if change.archived == Some(false)
    ));
    assert_eq!(lobby.open_key(&home()), open, "Undo opens it again");
    // A refusal says why once, and changes nothing.
    let LobbyStep::Sent { id, .. } = lobby.thread_press(&key(NOTE), MetaPress::Unpin) else {
        panic!("Unpin goes")
    };
    lobby.apply(LobbyEvent::ThreadMetaSet {
        id,
        key: key(NOTE),
        result: Err(crate::wire::BrainError::Refused {
            status: 404,
            error: format!("no thread {NOTE}"),
        }),
    });
    let notices = lobby.take_thread_notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(
        notices[0].line.as_deref(),
        Some(format!("no thread {NOTE}").as_str())
    );
    assert!(lobby.thread_summary(&key(NOTE)).is_some_and(|t| t.pinned));
}

#[test]
fn a_rename_sends_only_a_new_title_and_a_draft_has_nothing_to_rename() {
    let mut lobby = lobby(THREADS);
    listed(&mut lobby, index());
    let note = key(NOTE);
    assert!(!lobby.thread_renames(&note, "  Draft the release note "));
    assert!(lobby.thread_renames(&note, "Release note"));
    let long = MetaPress::Rename("x".repeat(121));
    assert!(lobby.thread_refusal(&note, &long).is_some());
    let Some(NewChat::Opened(draft)) = lobby.new_chat(&home(), true, NOW) else {
        panic!("a draft")
    };
    assert_eq!(
        lobby
            .thread_refusal(&draft, &MetaPress::Rename("A".into()))
            .as_deref(),
        Some("this chat has no question yet")
    );
}
