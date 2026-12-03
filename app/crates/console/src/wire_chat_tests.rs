//! The streamed chat against the fake server: the body with `"stream": true` and `files`, the
//! token in its one header, the `delta` lines and the last line read as they arrive, a refusal
//! before the call in the lobby's words, and a stream that the connection cuts.

use super::*;
use crate::brain::LobbyEndpoint;
use crate::chat_key::ChatKey;
use crate::test_support::{FakeServer, Request, live_pid, respond, stream_head};
use std::io::Write;

const TOKEN: &str = "tok-SECRET-4242";

fn lobby(port: u16) -> LobbyClient {
    LobbyClient::new(LobbyEndpoint::for_tests(port, live_pid() as i32, TOKEN))
}

fn body(request: &Request) -> serde_json::Value {
    serde_json::from_slice(&request.body).expect("a JSON body")
}

/// A fake lobby that streams `lines`, one write each, then closes the connection.
fn streaming(lines: &'static [&'static str]) -> FakeServer {
    FakeServer::start(move |_, stream| {
        stream_head(stream);
        for line in lines {
            let _ = stream.write_all(line.as_bytes());
            let _ = stream.write_all(b"\n");
            let _ = stream.flush();
        }
    })
}

const DONE: &str = r#"{"done": {"reply": "It waits on a choice.", "think": null, "cost_usd": 0.04, "chat_usd": 0.68, "chat_max_usd": 3.0}}"#;

#[test]
fn a_streamed_question_posts_stream_true_and_reads_each_delta_then_done() {
    let server = streaming(&[
        r#"{"delta": "It waits "}"#,
        "",
        r#"{"delta": "on a choice."}"#,
        DONE,
        r#"{"delta": "after the last line"}"#,
    ]);
    let files = vec!["f1".to_string()];
    let lines: Vec<_> = lobby(server.port)
        .chat_stream(&ChatKey::main("task-1"), "Why u-3?", &files)
        .expect("a stream")
        .collect();
    assert_eq!(
        lines,
        vec![
            Ok(ChatLine::Delta("It waits ".into())),
            Ok(ChatLine::Delta("on a choice.".into())),
            Ok(ChatLine::Done(ChatAnswer {
                reply: "It waits on a choice.".into(),
                think: None,
                cost_usd: Some(0.04),
                chat_usd: 0.68,
                chat_max_usd: Some(3.0),
                title: None,
                tools: Vec::new(),
            })),
        ],
        "the blank line is skipped, and nothing after the last line is read"
    );
    let requests = server.requests();
    let [request] = &requests[..] else {
        panic!("one request: {requests:?}")
    };
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("POST", "/chat")
    );
    assert_eq!(
        body(request),
        serde_json::json!({"task": "task-1", "text": "Why u-3?", "stream": true, "files": ["f1"]})
    );
    let bearer = format!("Bearer {TOKEN}");
    assert_eq!(
        request.header("authorization").as_deref(),
        Some(bearer.as_str())
    );
    assert!(!String::from_utf8_lossy(&request.body).contains(TOKEN));
    // No file: no `files` key.
    let server = streaming(&[DONE]);
    let _: Vec<_> = lobby(server.port)
        .chat_stream(&ChatKey::main("task-1"), "Why?", &[])
        .expect("a stream")
        .collect();
    assert_eq!(
        body(&server.requests()[0]),
        serde_json::json!({"task": "task-1", "text": "Why?", "stream": true})
    );
}

#[test]
fn a_failed_call_ends_with_its_failed_line() {
    let server = streaming(&[
        r#"{"delta": "Part"}"#,
        r#"{"failed": {"error": "chat seat: timed_out", "cost_usd": 0.5, "chat_usd": 1.18, "chat_max_usd": 3.0}}"#,
    ]);
    let lines: Vec<_> = lobby(server.port)
        .chat_stream(&ChatKey::main("task-1"), "Why?", &[])
        .expect("a stream")
        .collect();
    assert_eq!(
        lines,
        vec![
            Ok(ChatLine::Delta("Part".into())),
            Ok(ChatLine::Failed(crate::models::chat::ChatFailed {
                error: "chat seat: timed_out".into(),
                cost_usd: Some(0.5),
                chat_usd: Some(1.18),
                chat_max_usd: Some(3.0),
            })),
        ]
    );
}

#[test]
fn a_refusal_before_the_call_is_the_lobbys_own_words() {
    let server = FakeServer::json(409, r#"{"ok": false, "error": "a chat is in flight"}"#);
    let error = lobby(server.port)
        .chat_stream(&ChatKey::main("task-1"), "Why?", &[])
        .expect_err("a refusal");
    assert_eq!(
        error,
        BrainError::Refused {
            status: 409,
            error: "a chat is in flight".into()
        }
    );
    let server = FakeServer::json(
        400,
        r#"{"ok": false, "error": "stream must be true or false"}"#,
    );
    assert!(matches!(
        lobby(server.port).chat_stream(&ChatKey::main("task-1"), "Why?", &[]),
        Err(BrainError::Refused { status: 400, .. })
    ));
}

#[test]
fn a_stream_that_the_connection_cuts_ends_with_no_last_line() {
    let server = streaming(&[r#"{"delta": "One "}"#, r#"{"delta": "two"}"#]);
    let lines: Vec<_> = lobby(server.port)
        .chat_stream(&ChatKey::main("task-1"), "Why?", &[])
        .expect("a stream")
        .collect();
    assert_eq!(
        lines,
        vec![
            Ok(ChatLine::Delta("One ".into())),
            Ok(ChatLine::Delta("two".into()))
        ],
        "the iterator ends with no last line"
    );
}

#[test]
fn a_plain_answer_to_a_streamed_question_is_its_one_last_line() {
    let server = FakeServer::start(|_, stream| {
        respond(
            stream,
            200,
            r#"{"reply": "Whole.", "think": null, "cost_usd": 0.01, "chat_usd": 0.01, "chat_max_usd": 3.0}"#,
        )
    });
    let lines: Vec<_> = lobby(server.port)
        .chat_stream(&ChatKey::main("task-1"), "Why?", &[])
        .expect("an answer")
        .collect();
    assert!(
        matches!(&lines[..], [Ok(ChatLine::Done(a))] if a.reply == "Whole."),
        "{lines:?}"
    );
}

#[test]
fn a_thread_rides_on_the_chat_calls_except_main_which_names_none() {
    let server = FakeServer::json(
        200,
        r#"{"reply": "Yes.", "think": null, "cost_usd": 0.01, "chat_usd": 0.01, "chat_max_usd": 3.0, "thread": "abcdefgh", "title": "Retry rules"}"#,
    );
    let client = lobby(server.port);
    let other = ChatKey::session(
        "task-1",
        crate::chat_key::ThreadId::parse("abcdefgh").unwrap(),
    );
    let answer = client
        .chat_with(&other, "Which rule?", &[])
        .expect("an answer");
    assert_eq!(answer.title.as_deref(), Some("Retry rules"));
    client
        .chat_with(&ChatKey::main("task-1"), "And main?", &[])
        .expect("an answer");
    let requests = server.requests();
    assert_eq!(
        body(&requests[0]),
        serde_json::json!({"task": "task-1", "text": "Which rule?", "thread": "abcdefgh"})
    );
    // `main` is the call of before threads: no `thread` key.
    assert_eq!(
        body(&requests[1]),
        serde_json::json!({"task": "task-1", "text": "And main?"})
    );
}

#[test]
fn the_transcript_read_names_its_thread_and_the_thread_routes_take_their_keys() {
    let server = FakeServer::start(|request, stream| {
        let answer = if request.path.starts_with("/chat/threads") {
            r#"{"threads": [{"id": "main", "title": "Hello", "turns": 2, "state": "idle"}]}"#
        } else if request.path.starts_with("/chat/thread/meta") {
            r#"{"meta": {"title": "Retry rules", "title_source": "operator", "pinned": true, "archived": false}}"#
        } else {
            r#"{"turns": [], "chat_usd": 0.0, "chat_max_usd": 3.0, "thread": "abcdefgh"}"#
        };
        respond(stream, 200, answer);
    });
    let client = lobby(server.port);
    let other = ChatKey::session("a b", crate::chat_key::ThreadId::parse("abcdefgh").unwrap());
    client.fetch_chat(&other).expect("a log");
    client.fetch_chat(&ChatKey::main("a b")).expect("a log");
    let index = client
        .fetch_threads(&ChatKey::main("a b").home)
        .expect("a list");
    assert_eq!(index.threads[0].id, "main");
    let change = MetaChange {
        title: Some("Retry rules".into()),
        ..MetaChange::default()
    };
    let meta = client.set_thread_meta(&other, &change).expect("the meta");
    assert!(meta.pinned && meta.title_source == "operator");
    let requests = server.requests();
    let paths: Vec<&str> = requests.iter().map(|r| r.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "/chat?task=a%20b&thread=abcdefgh",
            "/chat?task=a%20b",
            "/chat/threads?task=a%20b",
            "/chat/thread/meta",
        ]
    );
    assert_eq!(
        body(&requests[3]),
        serde_json::json!({"task": "a b", "thread": "abcdefgh", "title": "Retry rules"})
    );
    // The token rides in its one header on each route.
    for request in &requests {
        assert_eq!(
            request.header("authorization").as_deref(),
            Some("Bearer tok-SECRET-4242")
        );
        assert!(!request.path.contains("SECRET"));
    }
}
