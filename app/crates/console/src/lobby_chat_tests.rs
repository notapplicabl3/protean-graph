use super::*;
use crate::brain::EndpointError;
use crate::brain::{BrainRoot, ConsoleEndpoint, ConsoleLookup};
use crate::chat_key::ChatKey;
use crate::controls::Press;
use crate::lobby::LobbyEvent;
use crate::models::{Event, SessionIndex, SessionSummary, Snapshot, Thought};
use crate::session::{Effect, Phase, Session, SessionEvent};
use crate::test_support::{fixture, live_pid};
use crate::wire::StreamLine;
use std::time::Instant;

const TASK: &str = "task-1";
/// 2026-10-18 09:05:00 UTC.
const NOW: f64 = 1_792_314_300.0;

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

fn log() -> ChatLog {
    serde_json::from_str(&fixture("chat-log.json")).expect("the log fixture")
}

/// A lobby that serves chat and holds the fixture's transcript for `TASK`.
fn read() -> Lobby {
    let mut lobby = lobby(&["chat"]);
    let effects = lobby.open_chat(&ChatKey::main(TASK));
    let [LobbyEffect::FetchChat { ticket, .. }] = effects[..] else {
        panic!("the tab reads the transcript: {effects:?}")
    };
    lobby.apply(LobbyEvent::ChatRead {
        key: ChatKey::main(TASK),
        ticket,
        result: Ok(log()),
    });
    lobby
}

/// Sends `text`: its press and the one effect.
fn ask(lobby: &mut Lobby, text: &str) -> PressId {
    let LobbyStep::Sent { id, effects } = lobby.chat(&ChatKey::main(TASK), text, NOW - 3.0) else {
        panic!(
            "the question goes: {:?}",
            lobby.chat_refusal(&ChatKey::main(TASK), text)
        )
    };
    assert_eq!(
        effects,
        vec![LobbyEffect::Chat {
            id,
            key: ChatKey::main(TASK),
            text: text.into(),
            files: Vec::new(),
        }]
    );
    id
}

fn answer(reply: &str, think: Option<&str>) -> ChatAnswer {
    ChatAnswer {
        reply: reply.into(),
        think: think.map(str::to_string),
        cost_usd: Some(0.04),
        chat_usd: 0.68,
        chat_max_usd: Some(3.0),
        title: None,
        tools: Vec::new(),
    }
}

/// The one read that an answer or a failure asks for.
fn the_read(effects: &[LobbyEffect]) -> u64 {
    match effects {
        [LobbyEffect::FetchChat { key, ticket }] if *key == ChatKey::main(TASK) => *ticket,
        other => panic!("one read of the transcript: {other:?}"),
    }
}

fn chat(lobby: &Lobby) -> &Chat {
    lobby.chat_state(&ChatKey::main(TASK)).expect("the chat")
}

#[test]
fn each_refusal_mirrors_what_the_app_can_know_in_its_words() {
    let words = |lobby: &Lobby, text: &str| {
        lobby
            .chat_refusal(&ChatKey::main(TASK), text)
            .map(|r| r.words())
    };
    let unserved = lobby(&["history"]);
    assert_eq!(
        words(&unserved, "Why?").as_deref(),
        Some("This brain does not serve chat.")
    );
    let mut gone = read();
    gone.apply(LobbyEvent::Absent {
        reason: "the lobby (pid 9) is gone".into(),
        now: Instant::now(),
    });
    assert_eq!(
        words(&gone, "Why?").as_deref(),
        Some("The lobby is gone. Chat returns when it answers.")
    );
    // No lobby has answered yet: it is gone too, not unserved.
    assert_eq!(
        words(&Lobby::new(), "Why?").as_deref(),
        Some("The lobby is gone. Chat returns when it answers.")
    );
    // A lobby that went away without `chat` in its last index does not serve it.
    let mut old = lobby(&[]);
    old.apply(LobbyEvent::Absent {
        reason: "gone".into(),
        now: Instant::now(),
    });
    assert_eq!(
        old.chat_refusal(&ChatKey::main(TASK), "Why?"),
        Some(ChatRefusal::NotServed)
    );
    let mut spent = lobby(&["chat"]);
    let ticket = the_read(&spent.open_chat(&ChatKey::main(TASK)));
    spent.apply(LobbyEvent::ChatRead {
        key: ChatKey::main(TASK),
        ticket,
        result: Ok(ChatLog {
            chat_usd: 3.0,
            chat_max_usd: Some(3.0),
            ..log()
        }),
    });
    assert_eq!(
        words(&spent, "Why?").as_deref(),
        Some("This session's chat budget is spent ($3.00 of $3).")
    );
    let mut waiting = read();
    ask(&mut waiting, "Why u-3?");
    assert_eq!(
        words(&waiting, "And u-4?").as_deref(),
        Some("The seat is answering")
    );
    let ready = read();
    assert_eq!(
        words(&ready, "  \n").as_deref(),
        Some("The question is empty.")
    );
    assert_eq!(
        words(&ready, &"a".repeat(8001)).as_deref(),
        Some("The question is longer than 8000 characters.")
    );
    assert_eq!(
        words(&ready, &"é".repeat(8000)),
        None,
        "characters, not bytes"
    );
    assert_eq!(ready.chat_refusal(&ChatKey::main(TASK), "Why?"), None);
    // Only the first three close the composer; during a wait the field stays open.
    let closes: Vec<bool> = [
        ChatRefusal::NotServed,
        ChatRefusal::Gone,
        ChatRefusal::Spent {
            spent: 3.0,
            cap: 3.0,
            thread: false,
        },
        ChatRefusal::Answering,
        ChatRefusal::Empty,
        ChatRefusal::TooLong,
    ]
    .iter()
    .map(ChatRefusal::closes)
    .collect();
    assert_eq!(closes, [true, true, true, false, false, false]);
    // A refusal sends nothing and leaves the phase as it was.
    let mut refused = read();
    assert_eq!(
        refused.chat(&ChatKey::main(TASK), "", NOW),
        LobbyStep::NotSent("The question is empty.".into())
    );
    assert_eq!(chat(&refused).phase(), &ChatPhase::Idle);
}

/// A lobby that serves chat and holds a transcript that spent `spent` of a $3 cap.
fn spent(spent: f64) -> Lobby {
    let mut lobby = lobby(&["chat"]);
    let ticket = the_read(&lobby.open_chat(&ChatKey::main(TASK)));
    lobby.apply(LobbyEvent::ChatRead {
        key: ChatKey::main(TASK),
        ticket,
        result: Ok(ChatLog {
            chat_usd: spent,
            chat_max_usd: Some(3.0),
            ..log()
        }),
    });
    lobby
}

#[test]
fn the_composer_closes_where_the_lobby_refuses_under_the_call_floor() {
    // $0.50 left is the call floor: the lobby takes the question.
    assert_eq!(CALL_FLOOR_USD, 0.50);
    assert_eq!(spent(2.50).composer_refusal(&ChatKey::main(TASK)), None);
    assert_eq!(spent(2.50).chat_refusal(&ChatKey::main(TASK), "Why?"), None);
    // Under it the lobby refuses: the composer closes with the real numbers.
    assert_eq!(
        spent(2.51).composer_refusal(&ChatKey::main(TASK)),
        Some(ChatRefusal::Spent {
            spent: 2.51,
            cap: 3.0,
            thread: false,
        })
    );
    assert_eq!(
        spent(2.60)
            .chat_refusal(&ChatKey::main(TASK), "Why?")
            .map(|r| r.words())
            .as_deref(),
        Some("This session's chat budget is spent ($2.60 of $3).")
    );
    // Try again follows the same test (R36, R40).
    assert_eq!(
        spent(2.51)
            .retry_refusal(&ChatKey::main(TASK))
            .map(|r| r.words())
            .as_deref(),
        Some("This session's chat budget is spent ($2.51 of $3).")
    );
    let mut closed = spent(2.51);
    assert!(matches!(
        closed.chat(&ChatKey::main(TASK), "Why?", NOW),
        LobbyStep::NotSent(_)
    ));
    // The answer's spend counts as the transcript's does.
    let mut lobby = read();
    let id = ask(&mut lobby, "Why u-3?");
    lobby.apply(LobbyEvent::Chatted {
        id,
        key: ChatKey::main(TASK),
        result: Ok(ChatAnswer {
            chat_usd: 2.55,
            ..answer("It waits on a choice.", None)
        }),
    });
    assert!(matches!(
        lobby.composer_refusal(&ChatKey::main(TASK)),
        Some(ChatRefusal::Spent { .. })
    ));
}

#[test]
fn a_question_shows_at_once_waits_then_its_answer_shows_until_the_transcript_is_read() {
    let mut lobby = read();
    let id = ask(&mut lobby, "Why u-3?");
    let c = chat(&lobby);
    assert!(c.is_asking());
    assert_eq!(c.waiting_since(), Some(NOW - 3.0));
    let turns = c.turns();
    assert_eq!(turns.len(), 9, "the transcript and the question");
    assert_eq!(turns[8], ChatTurn::operator("Why u-3?"));
    assert_eq!(c.reply_index(), None);
    // A second question during the wait is refused and sends nothing.
    assert_eq!(
        lobby.chat(&ChatKey::main(TASK), "And u-4?", NOW),
        LobbyStep::NotSent("The seat is answering".into())
    );
    // An answer to another press changes nothing.
    assert!(
        lobby
            .apply(LobbyEvent::Chatted {
                id: PressId(id.0 + 100),
                key: ChatKey::main(TASK),
                result: Ok(answer("x", None)),
            })
            .is_empty()
    );
    assert!(chat(&lobby).is_asking());
    let effects = lobby.apply(LobbyEvent::Chatted {
        id,
        key: ChatKey::main(TASK),
        result: Ok(answer("It waits on a choice.", Some("Ask me before u-3."))),
    });
    let ticket = the_read(&effects);
    let c = chat(&lobby);
    assert!(!c.is_asking() && c.is_reading());
    assert!(matches!(c.phase(), ChatPhase::Reading { .. }));
    let turns = c.turns();
    assert_eq!(turns.len(), 10, "the question and the reply");
    assert_eq!(turns[9].text.as_deref(), Some("It waits on a choice."));
    assert_eq!(turns[9].proposed(), Some("Ask me before u-3."));
    assert_eq!(c.reply_index(), Some(9));
    assert_eq!(c.spend(), Some((0.68, Some(3.0))), "the answer's spend");
    assert!(matches!(c.last_outcome(), Some((sent, ChatOutcome::Answered(_))) if sent == id));
    // An older read lands after it: dropped.
    assert!(
        lobby
            .apply(LobbyEvent::ChatRead {
                key: ChatKey::main(TASK),
                ticket: ticket - 1,
                result: Ok(ChatLog::default()),
            })
            .is_empty()
    );
    assert_eq!(chat(&lobby).turns().len(), 10);
    // The read replaces the turns whole.
    let mut after = log();
    after.turns.push(ChatTurn {
        when: "2026-10-18T09:05:20+00:00".into(),
        ..ChatTurn::operator("Why u-3?")
    });
    after.turns.push(ChatTurn {
        when: "2026-10-18T09:05:31+00:00".into(),
        ..answer("It waits on a choice.", Some("Ask me before u-3.")).turn()
    });
    after.chat_usd = 0.68;
    lobby.apply(LobbyEvent::ChatRead {
        key: ChatKey::main(TASK),
        ticket,
        result: Ok(after.clone()),
    });
    let c = chat(&lobby);
    assert_eq!(c.phase(), &ChatPhase::Idle);
    assert!(!c.is_reading());
    assert_eq!(c.turns(), after.turns);
    assert_eq!(c.log(), Some(&after));
    assert_eq!(c.reply_index(), None);
    assert_eq!(
        lobby.chat_refusal(&ChatKey::main(TASK), "And u-4?"),
        None,
        "the next one can go"
    );
}

#[test]
fn a_transcript_read_during_the_wait_shows_the_question_once() {
    let mut lobby = read();
    ask(&mut lobby, "Why u-3?");
    let ticket = the_read(&lobby.open_chat(&ChatKey::main(TASK)));
    let mut during = log();
    during.turns.push(ChatTurn {
        when: "2026-10-18T09:04:57+00:00".into(),
        ..ChatTurn::operator("Why u-3?")
    });
    lobby.apply(LobbyEvent::ChatRead {
        key: ChatKey::main(TASK),
        ticket,
        result: Ok(during),
    });
    let c = chat(&lobby);
    assert!(c.is_asking(), "the question still waits");
    let turns = c.turns();
    assert_eq!(turns.len(), 9);
    assert_eq!(turns[8].when, "2026-10-18T09:04:57+00:00");
    // A read on its way is not asked again when the tab opens again.
    let mut again = read();
    let first = again.open_chat(&ChatKey::main(TASK));
    assert_eq!(first.len(), 1);
    assert!(again.open_chat(&ChatKey::main(TASK)).is_empty());
    assert!(
        again.follow_chat(&ChatKey::main(TASK)).is_empty(),
        "the tab read it already"
    );
}

#[test]
fn a_seat_failure_shows_as_a_failed_turn_and_try_again_sends_its_question_once() {
    let mut lobby = read();
    // The fixture's newest turn failed: Try again names its question.
    assert_eq!(
        chat(&lobby).retry(),
        Some((7, "What is still open?".into()))
    );
    let id = ask(&mut lobby, "Why u-3?");
    let effects = lobby.apply(LobbyEvent::Chatted {
        id,
        key: ChatKey::main(TASK),
        result: Err(BrainError::Refused {
            status: 502,
            error: "chat seat: timed_out".into(),
        }),
    });
    let ticket = the_read(&effects);
    let c = chat(&lobby);
    let turns = c.turns();
    assert_eq!(turns.len(), 10);
    assert!(turns[9].failed());
    assert_eq!(turns[9].error.as_deref(), Some("timed_out"));
    assert_eq!(
        c.spend(),
        Some((0.64, Some(3.0))),
        "the transcript's, until read"
    );
    assert_eq!(
        c.retry(),
        Some((9, "Why u-3?".into())),
        "the newest failed turn"
    );
    assert!(
        matches!(c.last_outcome(), Some((_, ChatOutcome::Failed(e))) if e == "chat seat: timed_out")
    );
    assert_eq!(
        c.last_outcome().and_then(|(_, o)| o.words()),
        None,
        "the turn says it"
    );
    let mut after = log();
    after.turns.push(ChatTurn {
        when: "2026-10-18T09:05:00+00:00".into(),
        ..ChatTurn::operator("Why u-3?")
    });
    after.turns.push(ChatTurn {
        when: "2026-10-18T09:07:00+00:00".into(),
        who: "seat".into(),
        cost_usd: Some(0.5),
        error: Some("timed_out".into()),
        ..ChatTurn::default()
    });
    lobby.apply(LobbyEvent::ChatRead {
        key: ChatKey::main(TASK),
        ticket,
        result: Ok(after),
    });
    assert_eq!(chat(&lobby).retry(), Some((9, "Why u-3?".into())));
    assert_eq!(lobby.retry_refusal(&ChatKey::main(TASK)), None);
    // Try again: the same question, one new exchange, through the same path.
    let LobbyStep::Sent { id, effects } = lobby.retry_chat(&ChatKey::main(TASK), NOW) else {
        panic!("Try again goes")
    };
    assert_eq!(
        effects,
        vec![LobbyEffect::Chat {
            id,
            key: ChatKey::main(TASK),
            text: "Why u-3?".into(),
            files: Vec::new(),
        }]
    );
    // While it waits, Try again is refused with Send's reason and sends nothing.
    assert_eq!(
        lobby.retry_refusal(&ChatKey::main(TASK)),
        Some(ChatRefusal::Answering)
    );
    assert_eq!(
        lobby.retry_chat(&ChatKey::main(TASK), NOW),
        LobbyStep::NotSent("The seat is answering".into())
    );
    // With no failed turn there is nothing to try again.
    let mut clean = self::lobby(&["chat"]);
    assert_eq!(clean.retry_refusal(&ChatKey::main(TASK)), None);
    assert!(matches!(
        clean.retry_chat(&ChatKey::main(TASK), NOW),
        LobbyStep::NotSent(_)
    ));
}

#[test]
fn try_again_shows_only_on_a_failure_that_nothing_followed() {
    let mut lobby = read();
    // The fixture's last seat turn failed: Try again names its question.
    assert_eq!(
        chat(&lobby).retry(),
        Some((7, "What is still open?".into()))
    );
    // The same question was asked again and answered: nothing failed last.
    let ticket = the_read(&lobby.open_chat(&ChatKey::main(TASK)));
    let mut after = log();
    after.turns.push(ChatTurn {
        when: "2026-10-18T09:04:30+00:00".into(),
        ..ChatTurn::operator("What is still open?")
    });
    after.turns.push(ChatTurn {
        when: "2026-10-18T09:04:50+00:00".into(),
        ..answer("The choice before u-3 is still open.", None).turn()
    });
    lobby.apply(LobbyEvent::ChatRead {
        key: ChatKey::main(TASK),
        ticket,
        result: Ok(after.clone()),
    });
    assert_eq!(chat(&lobby).retry(), None, "the failure was followed");
    assert_eq!(lobby.retry_refusal(&ChatKey::main(TASK)), None);
    assert!(matches!(
        lobby.retry_chat(&ChatKey::main(TASK), NOW),
        LobbyStep::NotSent(_)
    ));
    assert!(!chat(&lobby).is_asking(), "nothing went, nothing spent");
    // A later failure is the last seat turn again: Try again names its question.
    let ticket = the_read(&lobby.open_chat(&ChatKey::main(TASK)));
    after.turns.push(ChatTurn {
        when: "2026-10-18T09:04:55+00:00".into(),
        ..ChatTurn::operator("And u-4?")
    });
    after.turns.push(ChatTurn {
        when: "2026-10-18T09:04:58+00:00".into(),
        who: "seat".into(),
        cost_usd: Some(0.5),
        error: Some("cap_hit".into()),
        ..ChatTurn::default()
    });
    lobby.apply(LobbyEvent::ChatRead {
        key: ChatKey::main(TASK),
        ticket,
        result: Ok(after),
    });
    assert_eq!(chat(&lobby).retry(), Some((11, "And u-4?".into())));
}

#[test]
fn a_refusal_or_no_lobby_writes_no_turn_and_gives_the_question_back() {
    let mut lobby = read();
    let id = ask(&mut lobby, "Why u-3?");
    let effects = lobby.apply(LobbyEvent::Chatted {
        id,
        key: ChatKey::main(TASK),
        result: Err(BrainError::Refused {
            status: 409,
            error: "chat budget spent: $3.00 of $3.00".into(),
        }),
    });
    the_read(&effects);
    let c = chat(&lobby);
    assert_eq!(c.phase(), &ChatPhase::Idle);
    assert_eq!(c.turns(), log().turns, "no turn for a refused question");
    let (_, outcome) = c.last_outcome().expect("an outcome");
    assert_eq!(
        outcome.words().as_deref(),
        Some("Not sent: chat budget spent: $3.00 of $3.00")
    );
    assert_eq!(outcome.unsent(), Some("Why u-3?"));
    let id = ask(&mut lobby, "Why u-3?");
    lobby.apply(LobbyEvent::Chatted {
        id,
        key: ChatKey::main(TASK),
        result: Err(BrainError::Endpoint(EndpointError::Missing)),
    });
    let (_, outcome) = chat(&lobby).last_outcome().expect("an outcome");
    assert!(matches!(outcome, ChatOutcome::NoLobby { .. }));
    assert!(
        outcome
            .words()
            .is_some_and(|w| w.starts_with("Not sent: no lobby: "))
    );
    assert_eq!(outcome.unsent(), Some("Why u-3?"));
    // No answer at all: the call may have run, so the transcript is read to show what it holds.
    let id = ask(&mut lobby, "Why u-3?");
    let effects = lobby.apply(LobbyEvent::Chatted {
        id,
        key: ChatKey::main(TASK),
        result: Err(BrainError::Transport("timed out".into())),
    });
    the_read(&effects);
    let c = chat(&lobby);
    let turns = c.turns();
    assert!(turns[9].failed());
    assert!(
        turns[9]
            .error
            .as_deref()
            .is_some_and(|e| e.starts_with("the lobby gave no answer"))
    );
    assert_eq!(c.last_outcome().and_then(|(_, o)| o.unsent()), None);
}

#[test]
fn a_lobby_5xx_that_is_not_the_seats_writes_no_turn_and_gives_the_question_back() {
    // The lobby's own files failed: it wrote no turn, so none shows, and the read after it
    // removes nothing.
    for error in [
        "config: Expecting value: line 1 column 1 (char 0)",
        "operator profile: [Errno 2] No such file or directory",
        "chat prompt: [Errno 2] No such file or directory",
        "chat transcript: [Errno 13] Permission denied",
        "session task-1: its record names another id",
    ] {
        let mut lobby = read();
        let id = ask(&mut lobby, "Why u-3?");
        let effects = lobby.apply(LobbyEvent::Chatted {
            id,
            key: ChatKey::main(TASK),
            result: Err(BrainError::Refused {
                status: 500,
                error: error.into(),
            }),
        });
        the_read(&effects);
        let c = chat(&lobby);
        assert_eq!(c.phase(), &ChatPhase::Idle, "{error}");
        assert_eq!(c.turns(), log().turns, "no turn for {error}");
        let (_, outcome) = c.last_outcome().expect("an outcome");
        assert_eq!(
            outcome.words(),
            Some(format!("Not sent: {error}")),
            "the lobby's words once"
        );
        assert_eq!(outcome.unsent(), Some("Why u-3?"), "the question goes back");
    }
    // Only the seat's 502 follows a turn that the lobby wrote.
    let mut lobby = read();
    let id = ask(&mut lobby, "Why u-3?");
    lobby.apply(LobbyEvent::Chatted {
        id,
        key: ChatKey::main(TASK),
        result: Err(BrainError::Refused {
            status: 502,
            error: "chat seat: interrupted".into(),
        }),
    });
    let c = chat(&lobby);
    assert!(matches!(
        c.last_outcome(),
        Some((_, ChatOutcome::Failed(_)))
    ));
    assert_eq!(c.turns()[9].error.as_deref(), Some("interrupted"));
    assert_eq!(c.last_outcome().and_then(|(_, o)| o.unsent()), None);
}

#[test]
fn a_failed_read_keeps_the_turns_and_says_why() {
    let mut lobby = read();
    let ticket = the_read(&lobby.open_chat(&ChatKey::main(TASK)));
    lobby.apply(LobbyEvent::ChatRead {
        key: ChatKey::main(TASK),
        ticket,
        result: Err(BrainError::Refused {
            status: 404,
            error: "no session task-1".into(),
        }),
    });
    let c = chat(&lobby);
    assert_eq!(c.turns().len(), 8);
    assert_eq!(c.read_error(), Some("404: no session task-1"));
    assert!(!c.is_reading());
    // The tab does not read it again on its own; the next open does.
    assert!(lobby.follow_chat(&ChatKey::main(TASK)).is_empty());
    assert_eq!(lobby.open_chat(&ChatKey::main(TASK)).len(), 1);
    // With no lobby, nothing is read.
    let mut gone = self::lobby(&["chat"]);
    gone.apply(LobbyEvent::Absent {
        reason: "gone".into(),
        now: Instant::now(),
    });
    assert!(gone.open_chat(&ChatKey::main(TASK)).is_empty());
    assert!(gone.follow_chat(&ChatKey::main(TASK)).is_empty());
}

/// The lobby answers a poll again with its last index.
fn back(lobby: &mut Lobby) -> Vec<LobbyEffect> {
    let index = lobby.index().cloned().expect("an index");
    lobby.apply(LobbyEvent::Index {
        index,
        now: Instant::now(),
    })
}

fn gone(lobby: &mut Lobby) {
    lobby.apply(LobbyEvent::Absent {
        reason: "the lobby (pid 9) is gone".into(),
        now: Instant::now(),
    });
}

#[test]
fn the_transcript_is_read_again_when_the_lobby_returns() {
    // The lobby is lost during a call: the local failed turn shows, and no read can go.
    let mut lobby = read();
    let id = ask(&mut lobby, "Why u-3?");
    gone(&mut lobby);
    let effects = lobby.apply(LobbyEvent::Chatted {
        id,
        key: ChatKey::main(TASK),
        result: Err(BrainError::Transport("connection reset".into())),
    });
    assert!(effects.is_empty(), "no lobby, no read");
    let c = chat(&lobby);
    assert!(matches!(c.phase(), ChatPhase::Reading { .. }) && !c.is_reading());
    assert!(
        lobby.follow_chat(&ChatKey::main(TASK)).is_empty(),
        "the tab holds a log"
    );
    // The lobby returns: one read; a second poll asks for none.
    let ticket = the_read(&back(&mut lobby));
    assert!(back(&mut lobby).is_empty(), "a read is on its way");
    // The transcript holds the interrupted turn and its cost: they replace the local copy.
    let mut after = log();
    after.turns.push(ChatTurn {
        when: "2026-10-18T09:04:57+00:00".into(),
        ..ChatTurn::operator("Why u-3?")
    });
    after.turns.push(ChatTurn {
        when: "2026-10-18T09:05:00+00:00".into(),
        who: "seat".into(),
        cost_usd: Some(0.5),
        error: Some("interrupted".into()),
        ..ChatTurn::default()
    });
    after.chat_usd = 1.14;
    lobby.apply(LobbyEvent::ChatRead {
        key: ChatKey::main(TASK),
        ticket,
        result: Ok(after.clone()),
    });
    let c = chat(&lobby);
    assert_eq!(c.phase(), &ChatPhase::Idle);
    assert_eq!(c.turns(), after.turns);
    assert_eq!(c.spend(), Some((1.14, Some(3.0))));
    assert_eq!(c.retry(), Some((9, "Why u-3?".into())));
    // A chat that holds its transcript is not read again when the lobby returns.
    gone(&mut lobby);
    assert!(back(&mut lobby).is_empty());

    // A read that failed while the lobby was lost is read once when it returns.
    let mut lobby = read();
    let ticket = the_read(&lobby.open_chat(&ChatKey::main(TASK)));
    gone(&mut lobby);
    lobby.apply(LobbyEvent::ChatRead {
        key: ChatKey::main(TASK),
        ticket,
        result: Err(BrainError::Transport("connection refused".into())),
    });
    assert!(chat(&lobby).read_error().is_some());
    let ticket = the_read(&back(&mut lobby));
    lobby.apply(LobbyEvent::ChatRead {
        key: ChatKey::main(TASK),
        ticket,
        result: Ok(log()),
    });
    assert_eq!(chat(&lobby).read_error(), None);
    assert!(back(&mut lobby).is_empty(), "read: nothing more");
}

/// A session attached to a live brain on `task`.
fn attached(task: &str) -> Session {
    let (mut session, effects) = Session::new(&BrainRoot::at("/brains/a"));
    let [Effect::ReadConsoleFile { read }] = effects[..] else {
        panic!("the first effect reads the file")
    };
    let endpoint = ConsoleEndpoint::for_tests(4242, live_pid() as i32, task, "secret-token");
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
            task: task.into(),
            live: true,
            mode_text: "auto".into(),
            ..Snapshot::default()
        })),
    });
    assert!(matches!(session.phase(), Phase::Attached { .. }));
    session
}

/// The fixture's reply that proposes "Stop after u-2 and ask me before u-3."
fn proposing(lobby: &Lobby) -> ChatTurn {
    chat(lobby).turns()[5].clone()
}

fn thinks(effects: &[Effect]) -> Vec<String> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Send { press, .. } => match press.press() {
                Press::Think { text, decide, .. } => {
                    assert!(!decide, "a proposed thought never decides");
                    Some(text.clone())
                }
                _ => None,
            },
            _ => None,
        })
        .collect()
}

#[test]
fn a_proposed_thought_goes_once_through_the_press_and_shows_sent() {
    let mut lobby = read();
    let mut session = attached(TASK);
    let turn = proposing(&lobby);
    let key = ThoughtKey::of(&turn).expect("a key");
    assert_eq!(
        thought_refusal(&lobby, &session, &ChatKey::main(TASK), &turn),
        None
    );
    let effects =
        send_thought(&mut lobby, &mut session, &ChatKey::main(TASK), &turn).expect("it goes");
    assert_eq!(thinks(&effects), ["Stop after u-2 and ask me before u-3."]);
    let Some(ThoughtSend::Sending { press }) = chat(&lobby).thought(&key).cloned() else {
        panic!("Sending")
    };
    // A second press, and a redraw, send nothing.
    assert_eq!(
        thought_refusal(&lobby, &session, &ChatKey::main(TASK), &turn).as_deref(),
        Some("the thought is on its way to the brain")
    );
    assert!(send_thought(&mut lobby, &mut session, &ChatKey::main(TASK), &turn).is_err());
    assert_eq!(session.pending().len(), 1, "one think on its way");
    assert!(!follow_thoughts(&mut lobby, &session, NOW), "no answer yet");
    session.apply(SessionEvent::PressAnswered {
        id: press,
        result: Ok(Event {
            ts: Some("2026-10-18T09:03:10+00:00".into()),
            event: "think".into(),
            fields: Default::default(),
        }),
    });
    assert!(follow_thoughts(&mut lobby, &session, NOW));
    assert_eq!(
        chat(&lobby).thought(&key),
        Some(&ThoughtSend::Sent { when: NOW - 110.0 }),
        "the brain's time"
    );
    assert_eq!(
        thought_refusal(&lobby, &session, &ChatKey::main(TASK), &turn).as_deref(),
        Some("the thought was sent")
    );
    assert!(send_thought(&mut lobby, &mut session, &ChatKey::main(TASK), &turn).is_err());
    assert!(session.pending().is_empty(), "nothing more went");
    // The other proposed thought is its own.
    let other = chat(&lobby).turns()[3].clone();
    assert_eq!(
        thought_refusal(&lobby, &session, &ChatKey::main(TASK), &other),
        None
    );
}

#[test]
fn a_refused_thought_says_why_and_can_go_again() {
    let mut lobby = read();
    let mut session = attached(TASK);
    let turn = proposing(&lobby);
    let key = ThoughtKey::of(&turn).expect("a key");
    send_thought(&mut lobby, &mut session, &ChatKey::main(TASK), &turn).expect("it goes");
    let Some(ThoughtSend::Sending { press }) = chat(&lobby).thought(&key).cloned() else {
        panic!("Sending")
    };
    session.apply(SessionEvent::PressAnswered {
        id: press,
        result: Err(BrainError::Refused {
            status: 409,
            error: "the session is closed".into(),
        }),
    });
    follow_thoughts(&mut lobby, &session, NOW);
    assert_eq!(
        chat(&lobby).thought(&key),
        Some(&ThoughtSend::Failed {
            reason: "the session is closed".into()
        })
    );
    assert_eq!(
        thought_refusal(&lobby, &session, &ChatKey::main(TASK), &turn),
        None,
        "on again"
    );
    let effects =
        send_thought(&mut lobby, &mut session, &ChatKey::main(TASK), &turn).expect("it goes again");
    assert_eq!(thinks(&effects).len(), 1);
}

#[test]
fn a_thought_goes_only_to_the_session_that_this_app_holds_live() {
    let mut lobby = read();
    let turn = proposing(&lobby);
    // The app holds another session live: nothing goes to it.
    let mut other = attached("task-2");
    let why = thought_refusal(&lobby, &other, &ChatKey::main(TASK), &turn);
    assert_eq!(why.as_deref(), Some("no live brain is attached"));
    assert!(send_thought(&mut lobby, &mut other, &ChatKey::main(TASK), &turn).is_err());
    assert!(other.pending().is_empty());
    // An ended session's record gives its own reason.
    lobby.apply(LobbyEvent::Record {
        task: TASK.into(),
        result: Ok(Box::new(Snapshot {
            task: TASK.into(),
            live: false,
            terminal: Some("stopped".into()),
            stop_reason: Some("closed".into()),
            ..Snapshot::default()
        })),
    });
    assert_eq!(
        thought_refusal(&lobby, &other, &ChatKey::main(TASK), &turn).as_deref(),
        Some("the session is closed (closed)")
    );
    let (mut none, _) = Session::new(&BrainRoot::at("/brains/a"));
    assert_eq!(
        thought_refusal(&lobby, &none, &ChatKey::main(TASK), &turn).as_deref(),
        Some("the session is closed (closed)")
    );
    assert!(send_thought(&mut lobby, &mut none, &ChatKey::main(TASK), &turn).is_err());
    // A reply the transcript does not hold yet, and a turn with no thought.
    let fresh = answer("x", Some("y")).turn();
    assert_eq!(
        thought_refusal(&lobby, &other, &ChatKey::main(TASK), &fresh).as_deref(),
        Some("the transcript is read again first")
    );
    let plain = chat(&lobby).turns()[1].clone();
    assert_eq!(
        thought_refusal(&lobby, &other, &ChatKey::main(TASK), &plain).as_deref(),
        Some("this turn proposes no thought")
    );
}

#[test]
fn a_thought_whose_session_changed_before_its_answer_may_have_landed() {
    let mut lobby = read();
    let mut session = attached(TASK);
    let turn = proposing(&lobby);
    send_thought(&mut lobby, &mut session, &ChatKey::main(TASK), &turn).expect("it goes");
    let key = ThoughtKey::of(&turn).expect("a key");
    let Some(ThoughtSend::Sending { press }) = chat(&lobby).thought(&key).cloned() else {
        panic!("Sending")
    };
    // Another session attached on the same console before the answer: the answer counts for no
    // session, so the press leaves the pending list with no answer.
    let Phase::Attached { stream, .. } = session.phase().clone() else {
        panic!("attached")
    };
    session.apply(SessionEvent::Line {
        stream,
        line: StreamLine::Snapshot(Box::new(Snapshot {
            task: "task-2".into(),
            live: true,
            ..Snapshot::default()
        })),
    });
    session.apply(SessionEvent::PressAnswered {
        id: press,
        result: Ok(Event::default()),
    });
    assert!(session.pending().is_empty());
    follow_thoughts(&mut lobby, &session, NOW);
    assert_eq!(chat(&lobby).thought(&key), Some(&ThoughtSend::Unconfirmed));
}

/// A snapshot line of `task` on the session's stream, with the operator's thoughts as
/// `(text, created)`.
fn snapshot_line(session: &mut Session, task: &str, thoughts: &[(&str, &str)]) {
    let Phase::Attached { stream, .. } = session.phase().clone() else {
        panic!("attached")
    };
    session.apply(SessionEvent::Line {
        stream,
        line: StreamLine::Snapshot(Box::new(Snapshot {
            task: task.into(),
            live: true,
            mode_text: "auto".into(),
            thoughts: thoughts
                .iter()
                .map(|(text, created)| Thought {
                    text: text.to_string(),
                    created: created.to_string(),
                    actor: "console".into(),
                    request_id: None,
                    files: Vec::new(),
                })
                .collect(),
            ..Snapshot::default()
        })),
    });
}

/// The fixture's turn 5 proposes this thought; the turn's `when` is 08:59:01.
const THINK: &str = "Stop after u-2 and ask me before u-3.";

#[test]
fn a_thought_that_the_live_snapshot_holds_shows_sent_after_a_relaunch() {
    // A new launch: no press in memory, and the brain holds the thought from 09:00:05.
    let mut lobby = read();
    let mut session = attached(TASK);
    let turn = proposing(&lobby);
    let key = ThoughtKey::of(&turn).expect("a key");
    snapshot_line(&mut session, TASK, &[(THINK, "2026-10-18T09:00:05+00:00")]);
    assert_eq!(chat(&lobby).thought(&key), None, "nothing in memory");
    assert_eq!(
        lobby.thought_state(&session, &ChatKey::main(TASK), &turn),
        Some(ThoughtSend::Sent { when: NOW - 295.0 }),
        "the brain's time"
    );
    assert_eq!(
        thought_refusal(&lobby, &session, &ChatKey::main(TASK), &turn).as_deref(),
        Some("the thought was sent")
    );
    assert!(send_thought(&mut lobby, &mut session, &ChatKey::main(TASK), &turn).is_err());
    assert!(session.pending().is_empty(), "no second paid tick");
    // At the turn's own second it counts; the same words from before the reply, or other words,
    // do not.
    snapshot_line(&mut session, TASK, &[(THINK, "2026-10-18T08:59:01Z")]);
    assert!(matches!(
        lobby.thought_state(&session, &ChatKey::main(TASK), &turn),
        Some(ThoughtSend::Sent { .. })
    ));
    snapshot_line(
        &mut session,
        TASK,
        &[
            (THINK, "2026-10-18T08:59:00+00:00"),
            ("Stop after u-2.", "2026-10-18T09:00:05+00:00"),
        ],
    );
    assert_eq!(
        lobby.thought_state(&session, &ChatKey::main(TASK), &turn),
        None
    );
    assert_eq!(
        thought_refusal(&lobby, &session, &ChatKey::main(TASK), &turn),
        None
    );
    // Another session's snapshot says nothing about this one.
    let mut other = attached("task-2");
    snapshot_line(
        &mut other,
        "task-2",
        &[(THINK, "2026-10-18T09:00:05+00:00")],
    );
    assert_eq!(
        lobby.thought_state(&other, &ChatKey::main(TASK), &turn),
        None
    );
}

/// A thought pressed on `TASK`, whose answer the session dropped: another session attached first.
fn unanswered() -> (Lobby, Session, ChatTurn, ThoughtKey) {
    let mut lobby = read();
    let mut session = attached(TASK);
    let turn = proposing(&lobby);
    let key = ThoughtKey::of(&turn).expect("a key");
    send_thought(&mut lobby, &mut session, &ChatKey::main(TASK), &turn).expect("it goes");
    let Some(ThoughtSend::Sending { press }) = chat(&lobby).thought(&key).cloned() else {
        panic!("Sending")
    };
    snapshot_line(&mut session, "task-2", &[]);
    session.apply(SessionEvent::PressAnswered {
        id: press,
        result: Ok(Event::default()),
    });
    assert!(follow_thoughts(&mut lobby, &session, NOW));
    (lobby, session, turn, key)
}

#[test]
fn a_thought_with_no_answer_resolves_from_the_snapshot_when_its_session_is_live_again() {
    let (mut lobby, mut session, turn, key) = unanswered();
    assert_eq!(chat(&lobby).thought(&key), Some(&ThoughtSend::Unconfirmed));
    // The press stays off with its words, and a press sends nothing.
    assert_eq!(
        thought_refusal(&lobby, &session, &ChatKey::main(TASK), &turn).as_deref(),
        Some(crate::record::chat::NO_ANSWER_YET)
    );
    assert!(send_thought(&mut lobby, &mut session, &ChatKey::main(TASK), &turn).is_err());
    assert!(session.pending().is_empty());
    // While the other session is live, its events change nothing.
    snapshot_line(&mut session, "task-2", &[]);
    assert!(!follow_thoughts(&mut lobby, &session, NOW));
    assert_eq!(chat(&lobby).thought(&key), Some(&ThoughtSend::Unconfirmed));
    // The session is live again and the brain holds the thought: sent, at the brain's time, and
    // it stays sent when the app holds another session again.
    snapshot_line(&mut session, TASK, &[(THINK, "2026-10-18T09:00:05+00:00")]);
    assert!(follow_thoughts(&mut lobby, &session, NOW));
    assert_eq!(
        chat(&lobby).thought(&key),
        Some(&ThoughtSend::Sent { when: NOW - 295.0 })
    );
    snapshot_line(&mut session, "task-2", &[]);
    assert_eq!(
        thought_refusal(&lobby, &session, &ChatKey::main(TASK), &turn).as_deref(),
        Some("the thought was sent")
    );

    // The session is live again and the brain does not hold it: the press is on again.
    let (mut lobby, mut session, turn, key) = unanswered();
    snapshot_line(&mut session, TASK, &[]);
    assert!(follow_thoughts(&mut lobby, &session, NOW));
    assert_eq!(chat(&lobby).thought(&key), None);
    assert_eq!(
        thought_refusal(&lobby, &session, &ChatKey::main(TASK), &turn),
        None
    );
    let effects =
        send_thought(&mut lobby, &mut session, &ChatKey::main(TASK), &turn).expect("it goes again");
    assert_eq!(thinks(&effects), [THINK]);
}
