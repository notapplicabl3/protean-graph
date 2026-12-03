//! The chat home proposes no thought: a reply of a thread of the chat home shows no thought row,
//! and no "Send as a thought" press leaves the console, while the same turn of a session's thread
//! goes to its live session.

use super::*;
use crate::brain::{BrainRoot, ConsoleEndpoint, ConsoleLookup};
use crate::chat_key::{ChatHome, ThreadId};
use crate::session::{Phase, SessionEvent};
use crate::test_support::live_pid;
use crate::wire::StreamLine;
use std::time::Instant;

const TASK: &str = "task-1";

/// A session attached to a live brain on `TASK`.
fn attached() -> Session {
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
            ..Snapshot::default()
        })),
    });
    assert!(matches!(session.phase(), Phase::Attached { .. }));
    session
}

/// A seat turn of the transcript that carries a thought: a lobby that did not clear it.
fn proposing() -> ChatTurn {
    ChatTurn {
        when: "2026-10-18T09:01:00+00:00".into(),
        who: "seat".into(),
        text: Some("Yes. Stop after u-2.".into()),
        think: Some("Stop after u-2.".into()),
        cost_usd: Some(0.02),
        ..ChatTurn::default()
    }
}

#[test]
fn a_reply_in_the_chat_home_shows_no_thought_and_no_press_leaves() {
    let mut lobby = Lobby::new();
    let mut session = attached();
    let turn = proposing();
    let thread = ThreadId::parse("abcdefgh").unwrap();
    let home = ChatKey {
        home: ChatHome::Home,
        thread: thread.clone(),
    };
    let session_key = ChatKey::session(TASK, thread);
    // The same turn in a session's thread proposes its thought, and in the chat home none.
    assert_eq!(
        proposed_thought(&session_key, &turn),
        Some("Stop after u-2.")
    );
    assert_eq!(proposed_thought(&home, &turn), None);
    assert_eq!(proposed_thought(&home, &ChatTurn::operator("Why?")), None);
    assert_eq!(
        thought_refusal(&lobby, &session, &home, &turn).as_deref(),
        Some("this chat has no session")
    );
    assert_eq!(
        thought_refusal(&lobby, &session, &home, &ChatTurn::operator("Why?")).as_deref(),
        Some("this chat has no session"),
        "the chat home's refusal comes first"
    );
    assert_eq!(
        send_thought(&mut lobby, &mut session, &home, &turn).err(),
        Some("this chat has no session".to_string())
    );
    assert!(session.pending().is_empty(), "no press went");
    assert_eq!(lobby.thought_state(&session, &home, &turn), None);
    assert!(!follow_thoughts(&mut lobby, &session, 0.0));
    // The session's thread sends it, once, to its live session.
    assert_eq!(thought_refusal(&lobby, &session, &session_key, &turn), None);
    let effects =
        send_thought(&mut lobby, &mut session, &session_key, &turn).expect("the session's goes");
    assert!(effects.iter().any(|e| matches!(e, Effect::Send { .. })));
    assert_eq!(session.pending().len(), 1);
}
