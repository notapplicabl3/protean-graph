//! A streamed chat through the lobby driver: the effect goes out on a thread, each line comes back
//! as its own event while the stream is open, and the end reads the transcript again.

use super::*;
use crate::chat_key::ChatKey;
use crate::lobby::{ChatOutcome, ChatPhase, LobbyPhase, LobbyStep};
use crate::test_support::{
    FakeServer, fixture, live_pid, respond, stream_head, temp_root, write_lobby,
};
use std::io::Write;

const TOKEN: &str = "tok-SECRET-4242";

/// A lobby that lists `chat` and `chat_stream`: two deltas 50 ms apart, then `done`; and the
/// transcript fixture.
fn streaming_lobby() -> FakeServer {
    FakeServer::start(|request, stream| match request.path.split('?').next() {
        Some("/sessions") => respond(
            stream,
            200,
            r#"{"current": "task-1", "capabilities": ["chat", "chat_stream"],
                "sessions": [{"task": "task-1", "live": false}]}"#,
        ),
        Some("/chat") if request.method == "POST" => {
            stream_head(stream);
            for line in [
                r#"{"delta": "It waits "}"#,
                r#"{"delta": "on a choice."}"#,
                r#"{"done": {"reply": "It waits on a choice.", "think": null, "cost_usd": 0.04, "chat_usd": 0.68, "chat_max_usd": 3.0}}"#,
            ] {
                let _ = stream.write_all(line.as_bytes());
                let _ = stream.write_all(b"\n");
                let _ = stream.flush();
                thread::sleep(Duration::from_millis(50));
            }
        }
        Some("/chat") => respond(stream, 200, &fixture("chat-log.json")),
        _ => respond(stream, 200, r#"{"task": "task-1", "live": false}"#),
    })
}

#[test]
fn a_streamed_chat_through_the_driver_lands_each_delta_then_its_end() {
    let server = streaming_lobby();
    let dir = temp_root("chat-stream-driver");
    write_lobby(&dir, "127.0.0.1", server.port, live_pid(), TOKEN);
    let timing = LobbyTiming {
        poll: Duration::from_secs(60),
        absent_poll: Duration::from_millis(20),
    };
    let mut driver = LobbyDriver::with_timing(BrainRoot::at(&dir), Box::new(|| {}), timing);
    let mut lobby = Lobby::new();
    driver.start();
    let deadline = Instant::now() + Duration::from_secs(5);
    while lobby.phase() != &LobbyPhase::Attached && Instant::now() < deadline {
        driver.pump(&mut lobby);
        thread::sleep(Duration::from_millis(5));
    }
    let LobbyStep::Sent { effects, .. } = lobby.chat(&ChatKey::main("task-1"), "Why u-3?", 0.0)
    else {
        panic!(
            "the chat goes: {:?}",
            lobby.chat_refusal(&ChatKey::main("task-1"), "Why u-3?")
        )
    };
    assert!(matches!(effects[..], [LobbyEffect::ChatStream { .. }]));
    driver.run(effects);
    let mut seen = Vec::new();
    let done = |lobby: &Lobby| {
        lobby.chat_state(&ChatKey::main("task-1")).is_some_and(|c| {
            matches!(c.last_outcome(), Some((_, ChatOutcome::Answered(_))))
                && c.phase() == &ChatPhase::Idle
                && !c.is_reading()
        })
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done(&lobby) && Instant::now() < deadline {
        driver.pump(&mut lobby);
        if let Some((_, text)) = lobby
            .chat_state(&ChatKey::main("task-1"))
            .and_then(|c| c.streaming())
            && seen.last().map(String::as_str) != Some(text)
        {
            seen.push(text.to_string());
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert!(done(&lobby), "the end, then the transcript read again");
    assert_eq!(
        seen,
        ["It waits ", "It waits on a choice."],
        "each delta showed before the end"
    );
    let posts: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|r| r.method == "POST")
        .collect();
    assert_eq!(posts.len(), 1, "one question, one POST");
    let body: serde_json::Value = serde_json::from_slice(&posts[0].body).expect("JSON");
    assert_eq!(body["stream"], true);
    driver.stop();
}
