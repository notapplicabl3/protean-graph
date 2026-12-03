//! The streamed reply and the actions on a turn: each case runs the question's effect against the
//! fake server through `LobbyClient::chat_stream` and `stream_events`, as the driver does, and
//! applies each event to the lobby in order.

use super::*;
use crate::brain::LobbyEndpoint;
use crate::chat_key::ChatKey;
use crate::lobby::LobbyEvent;
use crate::models::{ChatLog, SessionIndex, SessionSummary};
use crate::test_support::{FakeServer, fixture, live_pid, stream_head};
use crate::wire::LobbyClient;
use std::io::Write;
use std::time::Instant;

const TASK: &str = "task-1";
const NOW: f64 = 1_792_314_300.0;

/// A lobby attached with an index that lists `capabilities`, holding the fixture's transcript
/// (four exchanges, the last one a failed call) when `read`.
fn lobby(capabilities: &[&str], read: Option<ChatLog>) -> Lobby {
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
    if let Some(log) = read {
        let effects = lobby.open_chat(&ChatKey::main(TASK));
        land_read(&mut lobby, &effects, log);
    }
    lobby
}

fn log() -> ChatLog {
    serde_json::from_str(&fixture("chat-log.json")).expect("the log fixture")
}

/// The fixture's transcript with its failed call answered, so its newest reply has words.
fn answered_log() -> ChatLog {
    let mut log = log();
    let last = log.turns.last_mut().expect("a turn");
    last.text = Some("Two items are open: the greeting and the badge.".into());
    last.error = None;
    log
}

fn streams() -> Lobby {
    lobby(&["chat", "chat_stream"], Some(answered_log()))
}

/// Lands the one transcript read in `effects` with `log`.
fn land_read(lobby: &mut Lobby, effects: &[LobbyEffect], log: ChatLog) {
    let [LobbyEffect::FetchChat { ticket, .. }] = effects else {
        panic!("one read of the transcript: {effects:?}")
    };
    lobby.apply(LobbyEvent::ChatRead {
        key: ChatKey::main(TASK),
        ticket: *ticket,
        result: Ok(log),
    });
}

fn chat(lobby: &Lobby) -> &Chat {
    lobby.chat_state(&ChatKey::main(TASK)).expect("the chat")
}

/// A fake lobby that writes `lines`, then closes the connection.
fn serving(lines: &'static [&'static str]) -> FakeServer {
    FakeServer::start(move |_, stream| {
        stream_head(stream);
        for line in lines {
            let _ = stream.write_all(line.as_bytes());
            let _ = stream.write_all(b"\n");
            let _ = stream.flush();
        }
    })
}

/// Runs the one streamed question in `effects` against `server` as the driver does, and
/// returns its events in order.
fn run(server: &FakeServer, effects: &[LobbyEffect]) -> Vec<ChatStreamEvent> {
    let [
        LobbyEffect::ChatStream {
            id,
            key,
            text,
            files,
        },
    ] = effects
    else {
        panic!("one streamed question: {effects:?}")
    };
    let client = LobbyClient::new(LobbyEndpoint::for_tests(
        server.port,
        live_pid() as i32,
        "tok-SECRET",
    ));
    let mut events = Vec::new();
    stream_events(client.chat_stream(key, text, files), *id, key, |e| {
        events.push(e)
    });
    events
}

/// Sends `text`: its press and its effects.
fn ask(lobby: &mut Lobby, text: &str) -> (PressId, Vec<LobbyEffect>) {
    match lobby.chat(&ChatKey::main(TASK), text, NOW - 2.0) {
        LobbyStep::Sent { id, effects } => (id, effects),
        other => panic!("the question goes: {other:?}"),
    }
}

const DONE: &str = r#"{"done": {"reply": "It waits on a choice that only you can make.", "think": null, "cost_usd": 0.04, "chat_usd": 0.68, "chat_max_usd": 3.0}}"#;

#[test]
fn with_chat_stream_a_question_streams_and_without_it_the_plain_call_runs() {
    let mut plain = lobby(&["chat"], Some(log()));
    let (id, effects) = ask(&mut plain, "Why u-3?");
    assert_eq!(
        effects,
        [LobbyEffect::Chat {
            id,
            key: ChatKey::main(TASK),
            text: "Why u-3?".into(),
            files: Vec::new(),
        }]
    );
    let mut streamed = lobby(&["chat", "chat_stream"], Some(log()));
    let (id, effects) = ask(&mut streamed, "Why u-3?");
    assert_eq!(
        effects,
        [LobbyEffect::ChatStream {
            id,
            key: ChatKey::main(TASK),
            text: "Why u-3?".into(),
            files: Vec::new(),
        }]
    );
}

#[test]
fn each_delta_adds_to_the_text_and_done_ends_the_phase_with_its_reply() {
    let server = serving(&[
        r#"{"delta": "It waits "}"#,
        r#"{"delta": "on a choice"}"#,
        DONE,
    ]);
    let mut lobby = streams();
    let (id, effects) = ask(&mut lobby, "Why u-3?");
    assert_eq!(
        chat(&lobby).waiting_since(),
        Some(NOW - 2.0),
        "the waiting row"
    );
    let events = run(&server, &effects);
    assert_eq!(events.len(), 3, "two deltas and the end: {events:?}");
    let body: serde_json::Value =
        serde_json::from_slice(&server.requests()[0].body).expect("a JSON body");
    assert_eq!(body["stream"], true, "the body asks for the stream");
    let mut events = events.into_iter();
    // The first delta: the waiting row goes, and the reply shows its text so far (S24, S26).
    assert_eq!(
        lobby.apply(LobbyEvent::ChatStream(events.next().unwrap())),
        []
    );
    let c = chat(&lobby);
    assert_eq!(
        c.waiting_since(),
        None,
        "the waiting row shows only until the first delta"
    );
    assert_eq!(c.streaming(), Some((9, "It waits ")));
    assert_eq!(c.turn_count(), 10);
    assert_eq!(c.turn(8).and_then(|t| t.text).as_deref(), Some("Why u-3?"));
    assert_eq!(c.turn(9).and_then(|t| t.text).as_deref(), Some("It waits "));
    assert_eq!(
        c.turns(),
        (0..10).filter_map(|i| c.turn(i)).collect::<Vec<_>>()
    );
    // Send, Try again and Ask again are refused while the reply streams.
    assert_eq!(
        lobby.chat_refusal(&ChatKey::main(TASK), "And u-4?"),
        Some(ChatRefusal::Answering)
    );
    assert_eq!(
        lobby.chat(&ChatKey::main(TASK), "And u-4?", NOW),
        LobbyStep::NotSent("The seat is answering".into())
    );
    assert_eq!(
        chat(&lobby).ask_again(),
        None,
        "nothing to ask again while it streams"
    );
    lobby.apply(LobbyEvent::ChatStream(events.next().unwrap()));
    assert_eq!(chat(&lobby).streaming(), Some((9, "It waits on a choice")));
    // `done`: its reply replaces the deltas, and the transcript is read again.
    let read = lobby.apply(LobbyEvent::ChatStream(events.next().unwrap()));
    let c = chat(&lobby);
    assert!(matches!(c.phase(), ChatPhase::Reading { .. }));
    assert_eq!(c.streaming(), None);
    assert_eq!(
        c.turns()[9].text.as_deref(),
        Some("It waits on a choice that only you can make.")
    );
    assert!(matches!(c.last_outcome(), Some((sent, ChatOutcome::Answered(_))) if sent == id));
    assert_eq!(c.spend(), Some((0.68, Some(3.0))));
    let mut whole = answered_log();
    whole.turns.push(ChatTurn::operator("Why u-3?"));
    whole.turns.push(ChatTurn {
        who: "seat".into(),
        text: Some("It waits on a choice that only you can make.".into()),
        ..ChatTurn::default()
    });
    land_read(&mut lobby, &read, whole.clone());
    assert_eq!(chat(&lobby).phase(), &ChatPhase::Idle);
    assert_eq!(
        chat(&lobby).turns(),
        whole.turns,
        "the transcript replaces the turns whole"
    );
    // A late delta of the question that ended changes nothing.
    lobby.apply(LobbyEvent::ChatStream(ChatStreamEvent::Delta {
        id,
        key: ChatKey::main(TASK),
        text: "late".into(),
    }));
    assert_eq!(chat(&lobby).phase(), &ChatPhase::Idle);
}

#[test]
fn a_failed_line_gives_the_failed_turn_with_its_cost() {
    let server = serving(&[
        r#"{"delta": "Part of"}"#,
        r#"{"failed": {"error": "chat seat: timed_out", "cost_usd": 0.5, "chat_usd": 1.18, "chat_max_usd": 3.0}}"#,
    ]);
    let mut lobby = streams();
    let (_, effects) = ask(&mut lobby, "Why u-3?");
    let mut reads = Vec::new();
    for event in run(&server, &effects) {
        reads = lobby.apply(LobbyEvent::ChatStream(event));
    }
    let c = chat(&lobby);
    let turns = c.turns();
    let failed = &turns[9];
    assert!(failed.failed());
    assert_eq!(failed.error.as_deref(), Some("timed_out"));
    assert_eq!(failed.cost_usd, Some(0.5));
    assert_eq!(c.spend(), Some((1.18, Some(3.0))));
    assert!(
        matches!(c.last_outcome(), Some((_, ChatOutcome::Failed(e))) if e == "chat seat: timed_out")
    );
    assert_eq!(c.retry(), Some((9, "Why u-3?".into())), "Try again (R39)");
    assert!(matches!(reads[..], [LobbyEffect::FetchChat { .. }]));
}

#[test]
fn a_stream_cut_after_two_deltas_keeps_its_text_with_the_cut_words_until_the_log_holds_it() {
    let server = serving(&[r#"{"delta": "It waits "}"#, r#"{"delta": "on a"}"#]);
    let mut lobby = streams();
    let (id, effects) = ask(&mut lobby, "Why u-3?");
    let events = run(&server, &effects);
    assert_eq!(events.len(), 3, "two deltas and the cut: {events:?}");
    assert!(matches!(
        events.last(),
        Some(ChatStreamEvent::Ended {
            end: Ok(StreamEnd::Cut(_)),
            ..
        })
    ));
    let mut read = Vec::new();
    for event in events {
        read = lobby.apply(LobbyEvent::ChatStream(event));
    }
    let c = chat(&lobby);
    assert_eq!(
        c.cut(),
        Some((
            9,
            "The reply was cut off: the connection closed before the last line.".into()
        ))
    );
    assert_eq!(
        c.turns()[9].text.as_deref(),
        Some("It waits on a"),
        "the partial text stays"
    );
    assert!(matches!(c.last_outcome(), Some((sent, ChatOutcome::Cut(_))) if sent == id));
    assert_eq!(c.retry(), Some((9, "Why u-3?".into())), "with Try again");
    assert_eq!(c.ask_again(), None, "Try again is its action");
    assert_eq!(
        lobby.chat_refusal(&ChatKey::main(TASK), "And u-4?"),
        None,
        "Send is open again"
    );
    // The transcript is read: it holds only the question, because the call runs on. The cut
    // words stay.
    let mut asked = answered_log();
    asked.turns.push(ChatTurn::operator("Why u-3?"));
    land_read(&mut lobby, &read, asked);
    assert!(chat(&lobby).cut().is_some());
    assert_eq!(chat(&lobby).turn_count(), 10, "the question shows once");
    // A later read holds the whole reply: it shows, and the cut words go.
    let again = lobby.open_chat(&ChatKey::main(TASK));
    let mut whole = answered_log();
    whole.turns.push(ChatTurn::operator("Why u-3?"));
    whole.turns.push(ChatTurn {
        who: "seat".into(),
        text: Some("It waits on a choice that only you can make.".into()),
        ..ChatTurn::default()
    });
    land_read(&mut lobby, &again, whole.clone());
    let c = chat(&lobby);
    assert_eq!(c.cut(), None);
    assert_eq!(c.phase(), &ChatPhase::Idle);
    assert_eq!(c.turns(), whole.turns);
    // A cut whose connection gave a reason says it.
    assert_eq!(
        crate::record::chat::cut_off("connection reset by peer"),
        "The reply was cut off: connection reset by peer."
    );
}

#[test]
fn an_early_refusal_shows_the_lobbys_words_and_gives_the_question_back() {
    let server = FakeServer::json(409, r#"{"ok": false, "error": "a chat is in flight"}"#);
    let mut lobby = streams();
    let (_, effects) = ask(&mut lobby, "Why u-3?");
    let events = run(&server, &effects);
    assert!(matches!(
        &events[..],
        [ChatStreamEvent::Ended {
            end: Err(BrainError::Refused { status: 409, .. }),
            ..
        }]
    ));
    let mut read = Vec::new();
    for event in events {
        read = lobby.apply(LobbyEvent::ChatStream(event));
    }
    // As the plain call does, the transcript is read once more; the lobby wrote no turn.
    land_read(&mut lobby, &read, answered_log());
    let c = chat(&lobby);
    assert_eq!(c.phase(), &ChatPhase::Idle);
    let (_, outcome) = c.last_outcome().expect("an outcome");
    assert_eq!(
        outcome.words().as_deref(),
        Some("Not sent: a chat is in flight")
    );
    assert_eq!(outcome.unsent(), Some("Why u-3?"));
    assert_eq!(c.turns(), answered_log().turns, "no turn shows");
}

#[test]
fn ask_again_is_only_on_the_newest_reply_and_is_refused_where_send_is() {
    let mut ready = streams();
    let c = chat(&ready);
    let newest = c.turn_count() - 1;
    assert_eq!(
        c.ask_again(),
        Some((newest, "What is still open?".into(), Vec::new()))
    );
    assert_eq!(ready.ask_again_refusal(&ChatKey::main(TASK)), None);
    // It sends the same question as a new exchange, with the files that it named.
    let mut named = answered_log();
    named.turns[6].files = vec!["f2".into()];
    let mut lobby_files = lobby(&["chat", "chat_stream"], Some(named));
    let LobbyStep::Sent { id, effects } = lobby_files.ask_again(&ChatKey::main(TASK), NOW) else {
        panic!("Ask again goes")
    };
    assert_eq!(
        effects,
        [LobbyEffect::ChatStream {
            id,
            key: ChatKey::main(TASK),
            text: "What is still open?".into(),
            files: vec!["f2".into()],
        }]
    );
    // While it waits, it is refused with Send's reason.
    assert_eq!(
        chat(&lobby_files).ask_again(),
        None,
        "the newest turn is the question"
    );
    assert_eq!(
        lobby_files.ask_again(&ChatKey::main(TASK), NOW),
        LobbyStep::NotSent("No reply to ask again.".into())
    );
    // A spent budget refuses it as it refuses Send.
    let mut spent = answered_log();
    spent.chat_usd = 2.9;
    let closed = lobby(&["chat", "chat_stream"], Some(spent));
    assert!(matches!(
        closed.ask_again_refusal(&ChatKey::main(TASK)),
        Some(ChatRefusal::Spent { .. })
    ));
    let gone = {
        let mut l = streams();
        l.apply(LobbyEvent::Absent {
            reason: "gone".into(),
            now: Instant::now(),
        });
        l
    };
    assert_eq!(
        gone.ask_again_refusal(&ChatKey::main(TASK)),
        Some(ChatRefusal::Gone)
    );
    // A failed newest reply has Try again, not Ask again.
    let failed = lobby(&["chat"], Some(log()));
    assert_eq!(chat(&failed).ask_again(), None);
    assert!(chat(&failed).retry().is_some());
    assert!(matches!(
        ready.ask_again(&ChatKey::main(TASK), NOW),
        LobbyStep::Sent { .. }
    ));
}

#[test]
fn edit_gives_the_newest_questions_words_and_changes_no_turn() {
    let lobby = streams();
    let before = chat(&lobby).turns();
    assert_eq!(chat(&lobby).edit(), Some((6, "What is still open?".into())));
    assert_eq!(chat(&lobby).turns(), before);
    // During a wait, the newest question is the one on its way.
    let mut waiting = streams();
    ask(&mut waiting, "Why u-3?");
    assert_eq!(chat(&waiting).edit(), Some((8, "Why u-3?".into())));
    // No question, no Edit.
    let empty = lobby_empty();
    assert_eq!(
        empty.chat_state(&ChatKey::main(TASK)).and_then(Chat::edit),
        None
    );
}

fn lobby_empty() -> Lobby {
    lobby(&["chat"], Some(ChatLog::default()))
}

#[test]
fn copy_takes_a_replys_text_as_the_seat_wrote_it() {
    let lobby = lobby(&["chat"], Some(log()));
    let c = chat(&lobby);
    assert_eq!(
        c.copy_text(1),
        log().turns[1].text.clone(),
        "the seat's words, whole"
    );
    assert_eq!(c.copy_text(0), None, "an operator turn has no Copy");
    assert_eq!(c.copy_text(7), None, "a failed turn has no words to copy");
    assert_eq!(c.copy_text(99), None);
}

#[test]
fn a_restart_line_drops_the_text_so_far_and_the_next_deltas_start_the_reply_again() {
    let server = serving(&[
        r#"{"delta": "I will read the file first."}"#,
        r#"{"restart": true}"#,
        r#"{"delta": "It waits "}"#,
        r#"{"delta": "on a choice"}"#,
        DONE,
    ]);
    let mut lobby = streams();
    let (_, effects) = ask(&mut lobby, "Why u-3?");
    let mut events = run(&server, &effects).into_iter();
    lobby.apply(LobbyEvent::ChatStream(events.next().unwrap()));
    assert_eq!(
        chat(&lobby).streaming(),
        Some((9, "I will read the file first."))
    );
    lobby.apply(LobbyEvent::ChatStream(events.next().unwrap()));
    assert_eq!(
        chat(&lobby).streaming(),
        Some((9, "")),
        "the restart drops the first message's text and keeps the reply's row"
    );
    lobby.apply(LobbyEvent::ChatStream(events.next().unwrap()));
    lobby.apply(LobbyEvent::ChatStream(events.next().unwrap()));
    assert_eq!(chat(&lobby).streaming(), Some((9, "It waits on a choice")));
}

/// The files of the one streamed question in `effects`.
fn files_of(effects: &[LobbyEffect]) -> Vec<String> {
    let [LobbyEffect::ChatStream { files, .. }] = effects else {
        panic!("one streamed question: {effects:?}")
    };
    files.clone()
}

#[test]
fn a_retry_before_the_transcript_is_read_again_sends_the_files_of_its_question() {
    // The newest question named f2.
    let mut named = answered_log();
    named.turns[6].files = vec!["f2".into()];
    let mut lobby = lobby(&["chat", "chat_stream"], Some(named));
    let LobbyStep::Sent { id, effects } = lobby.ask_again(&ChatKey::main(TASK), NOW) else {
        panic!("Ask again goes")
    };
    assert_eq!(files_of(&effects), ["f2"]);
    // The seat's call fails; the transcript is not read again yet.
    lobby.apply(LobbyEvent::ChatStream(ChatStreamEvent::Ended {
        id,
        key: ChatKey::main(TASK),
        end: Ok(StreamEnd::Failed(ChatFailed {
            error: "chat seat: timed_out".into(),
            ..ChatFailed::default()
        })),
    }));
    let c = chat(&lobby);
    assert!(c.is_reading(), "the read is on its way");
    let question = &c.turns()[c.turn_count() - 2];
    assert_eq!(question.files, ["f2"], "the local turn keeps its files");
    // Try again sends the question with its files.
    let LobbyStep::Sent { id, effects } = lobby.retry_chat(&ChatKey::main(TASK), NOW) else {
        panic!("Try again goes")
    };
    assert_eq!(files_of(&effects), ["f2"]);
    // The seat answers; before the read lands, Ask again sends them too.
    lobby.apply(LobbyEvent::ChatStream(ChatStreamEvent::Ended {
        id,
        key: ChatKey::main(TASK),
        end: Ok(StreamEnd::Done(ChatAnswer {
            reply: "Two items are open.".into(),
            ..ChatAnswer::default()
        })),
    }));
    assert!(chat(&lobby).is_reading());
    let LobbyStep::Sent { effects, .. } = lobby.ask_again(&ChatKey::main(TASK), NOW) else {
        panic!("Ask again goes again")
    };
    assert_eq!(files_of(&effects), ["f2"]);
}

const SEARCH: &str = r#"{"tool": {"name": "WebSearch", "query": "the newest Rust release"}}"#;
const FETCH: &str = r#"{"tool": {"name": "WebFetch", "url": "https://example.com/"}}"#;

/// A lobby that streams and lists `chat_web`.
fn searches() -> Lobby {
    lobby(&["chat", "chat_stream", "chat_web"], Some(answered_log()))
}

#[test]
fn a_tool_line_shows_its_status_in_the_waiting_row_until_the_first_delta() {
    let server = serving(&[SEARCH, FETCH, r#"{"delta": "Rust 1.91 "}"#, DONE]);
    let mut lobby = searches();
    let (_, effects) = ask(&mut lobby, "web: the newest Rust release");
    assert_eq!(chat(&lobby).status(), None, "no tool call yet");
    let events = run(&server, &effects);
    assert_eq!(
        events.len(),
        4,
        "two tool calls, a delta and the end: {events:?}"
    );
    let mut events = events.into_iter();
    // The search: the waiting row stays, with the status in place of its words.
    assert_eq!(
        lobby.apply(LobbyEvent::ChatStream(events.next().unwrap())),
        []
    );
    let c = chat(&lobby);
    assert_eq!(
        c.status().as_deref(),
        Some("Searching the web: the newest Rust release")
    );
    assert_eq!(c.waiting_since(), Some(NOW - 2.0), "the waiting row shows");
    assert_eq!(c.streaming(), None);
    assert_eq!(c.turn_count(), 9, "the question, and no reply yet");
    // The page read: the last call's words.
    lobby.apply(LobbyEvent::ChatStream(events.next().unwrap()));
    assert_eq!(
        chat(&lobby).status().as_deref(),
        Some("Reading example.com")
    );
    // The first delta removes the status with the waiting row.
    lobby.apply(LobbyEvent::ChatStream(events.next().unwrap()));
    let c = chat(&lobby);
    assert_eq!((c.status(), c.waiting_since()), (None, None));
    assert_eq!(c.streaming(), Some((9, "Rust 1.91 ")));
    // A tool line while the reply has text changes nothing.
    let (id, key) = match c.phase() {
        ChatPhase::Streaming { id, .. } => (*id, ChatKey::main(TASK)),
        other => panic!("the reply streams: {other:?}"),
    };
    lobby.apply(LobbyEvent::ChatStream(ChatStreamEvent::Tool {
        id,
        key,
        call: ToolCall {
            name: "WebSearch".into(),
            query: Some("more".into()),
            url: None,
        },
    }));
    assert_eq!(chat(&lobby).status(), None);
    assert_eq!(chat(&lobby).streaming(), Some((9, "Rust 1.91 ")));
    lobby.apply(LobbyEvent::ChatStream(events.next().unwrap()));
    assert!(matches!(chat(&lobby).phase(), ChatPhase::Reading { .. }));
    assert_eq!(chat(&lobby).status(), None);
}

#[test]
fn after_a_restart_a_tool_line_shows_the_waiting_row_with_its_status_again() {
    let server = serving(&[
        SEARCH,
        r#"{"delta": "I will read the page first."}"#,
        r#"{"restart": true}"#,
        FETCH,
        r#"{"delta": "It waits "}"#,
        DONE,
    ]);
    let mut lobby = searches();
    let (_, effects) = ask(&mut lobby, "web: the newest Rust release");
    let mut events = run(&server, &effects).into_iter();
    lobby.apply(LobbyEvent::ChatStream(events.next().unwrap()));
    lobby.apply(LobbyEvent::ChatStream(events.next().unwrap()));
    assert_eq!(
        chat(&lobby).streaming(),
        Some((9, "I will read the page first."))
    );
    assert_eq!(chat(&lobby).status(), None);
    // The restart drops the text; the reply's row stays until a tool line comes.
    lobby.apply(LobbyEvent::ChatStream(events.next().unwrap()));
    assert_eq!(chat(&lobby).streaming(), Some((9, "")));
    assert_eq!(chat(&lobby).waiting_since(), None);
    // The tool line: the waiting row shows again, with the status and the question's time.
    lobby.apply(LobbyEvent::ChatStream(events.next().unwrap()));
    let c = chat(&lobby);
    assert_eq!(c.status().as_deref(), Some("Reading example.com"));
    assert_eq!(c.waiting_since(), Some(NOW - 2.0));
    assert_eq!(c.streaming(), None);
    assert_eq!(c.turn_count(), 9, "the empty reply's row goes");
    assert_eq!(
        lobby.chat_refusal(&ChatKey::main(TASK), "And u-4?"),
        Some(ChatRefusal::Answering),
        "Send stays refused"
    );
    // The next delta starts the reply again, and the status goes.
    lobby.apply(LobbyEvent::ChatStream(events.next().unwrap()));
    let c = chat(&lobby);
    assert_eq!(c.streaming(), Some((9, "It waits ")));
    assert_eq!((c.status(), c.waiting_since()), (None, None));
    lobby.apply(LobbyEvent::ChatStream(events.next().unwrap()));
    assert!(matches!(chat(&lobby).phase(), ChatPhase::Reading { .. }));
}

#[test]
fn a_lobby_without_chat_web_drops_a_tool_line_and_shows_the_wait_of_before() {
    let server = serving(&[SEARCH, FETCH, r#"{"delta": "Rust 1.91 "}"#, DONE]);
    let mut lobby = streams();
    let (id, effects) = ask(&mut lobby, "web: the newest Rust release");
    let mut events = run(&server, &effects).into_iter();
    for _ in 0..2 {
        assert_eq!(
            lobby.apply(LobbyEvent::ChatStream(events.next().unwrap())),
            []
        );
        let c = chat(&lobby);
        assert_eq!(c.status(), None, "no status without chat_web");
        assert_eq!(
            c.phase(),
            &ChatPhase::Asking {
                id,
                text: "web: the newest Rust release".into(),
                files: Vec::new(),
                since: NOW - 2.0,
                tool: None,
            },
            "the question waits as before"
        );
    }
    for event in events {
        lobby.apply(LobbyEvent::ChatStream(event));
    }
    assert!(matches!(chat(&lobby).phase(), ChatPhase::Reading { .. }));
    // After a restart too, the line goes: the reply's row stays empty.
    let server = serving(&[r#"{"delta": "First."}"#, r#"{"restart": true}"#, FETCH]);
    let mut lobby = streams();
    let (_, effects) = ask(&mut lobby, "web: the newest Rust release");
    let mut events = run(&server, &effects).into_iter();
    for _ in 0..3 {
        lobby.apply(LobbyEvent::ChatStream(events.next().unwrap()));
    }
    assert_eq!(chat(&lobby).streaming(), Some((9, "")));
    assert_eq!(chat(&lobby).status(), None);
}
