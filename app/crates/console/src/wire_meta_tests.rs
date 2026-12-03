//! `POST /session/meta` on the wire (`~/protean/docs/console-api.md` § The lobby): only the keys
//! that change, with the method, the path and the header, against the fake server; the answer's
//! three values; a refusal in the lobby's own words; the token in the header only.

use super::*;
use crate::brain::LobbyEndpoint;
use crate::test_support::{FakeServer, Request, live_pid, respond};
use std::net::TcpListener;

const TOKEN: &str = "tok-SECRET-4242";

fn lobby(port: u16) -> LobbyClient {
    LobbyClient::new(LobbyEndpoint::for_tests(port, live_pid() as i32, TOKEN))
}

fn closed_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.local_addr().expect("address").port()
}

/// The token is in the `Authorization` header and nowhere else, to `127.0.0.1`.
fn token_only_in_the_header(request: &Request) -> bool {
    let bearer = format!("Bearer {TOKEN}");
    request.header("authorization").as_deref() == Some(bearer.as_str())
        && !request.head.replace(&bearer, "").contains(TOKEN)
        && !String::from_utf8_lossy(&request.body).contains(TOKEN)
        && request
            .header("host")
            .is_some_and(|host| host.starts_with("127.0.0.1:"))
}

fn body(request: &Request) -> Value {
    serde_json::from_slice(&request.body).expect("a JSON body")
}

const ANSWER: &str = r#"{"meta": {"title": "Ledger formats", "pinned": true, "archived": false}}"#;

#[test]
fn set_meta_sends_only_the_keys_that_change() {
    let server = FakeServer::json(200, ANSWER);
    let client = lobby(server.port);
    let title = MetaChange {
        title: Some("Ledger formats".into()),
        ..MetaChange::default()
    };
    let meta = client.set_meta("task 1", &title).expect("a 200");
    assert_eq!(
        (meta.title.as_deref(), meta.pinned, meta.archived),
        (Some("Ledger formats"), true, false),
        "the three values after the write"
    );
    let pin = MetaChange {
        pinned: Some(true),
        ..MetaChange::default()
    };
    let archive = MetaChange {
        archived: Some(false),
        ..MetaChange::default()
    };
    let removal = MetaChange {
        title: Some(String::new()),
        ..MetaChange::default()
    };
    for change in [&pin, &archive, &removal] {
        client.set_meta("task 1", change).expect("a 200");
    }
    let requests = server.requests();
    assert_eq!(requests.len(), 4);
    for request in &requests {
        assert_eq!(request.method, "POST");
        assert_eq!(request.path, "/session/meta", "the task is in the body");
        assert_eq!(
            request.header("content-type").as_deref(),
            Some("application/json")
        );
    }
    let bodies: Vec<Value> = requests.iter().map(body).collect();
    assert_eq!(
        bodies,
        [
            json!({"task": "task 1", "title": "Ledger formats"}),
            json!({"task": "task 1", "pinned": true}),
            json!({"task": "task 1", "archived": false}),
            json!({"task": "task 1", "title": ""}),
        ]
    );
    assert!(requests.iter().all(token_only_in_the_header));
}

#[test]
fn a_refusal_is_the_lobbys_own_words_and_a_200_without_meta_is_malformed() {
    let server = FakeServer::start(|request, stream| {
        let sent = String::from_utf8_lossy(&request.body).to_string();
        if sent.contains("nope") {
            respond(stream, 404, r#"{"ok": false, "error": "no session nope"}"#)
        } else if sent.contains("long") {
            respond(
                stream,
                400,
                r#"{"ok": false, "error": "title must be a string of at most 120 characters"}"#,
            )
        } else if sent.contains("odd") {
            respond(stream, 200, r#"{"meta": [1, 2]}"#)
        } else {
            respond(
                stream,
                500,
                r#"{"ok": false, "error": "session meta: disk full"}"#,
            )
        }
    });
    let client = lobby(server.port);
    let pin = MetaChange {
        pinned: Some(true),
        ..MetaChange::default()
    };
    assert_eq!(
        client.set_meta("nope", &pin),
        Err(BrainError::Refused {
            status: 404,
            error: "no session nope".into()
        })
    );
    let long = MetaChange {
        title: Some("long".into()),
        ..MetaChange::default()
    };
    assert_eq!(
        client.set_meta("task-1", &long),
        Err(BrainError::Refused {
            status: 400,
            error: "title must be a string of at most 120 characters".into()
        })
    );
    assert_eq!(
        client.set_meta("task-1", &pin),
        Err(BrainError::Refused {
            status: 500,
            error: "session meta: disk full".into()
        })
    );
    let error = client.set_meta("odd", &pin).expect_err("no meta object");
    assert!(matches!(error, BrainError::Malformed(_)), "{error:?}");
}

#[test]
fn the_meta_route_keeps_the_token_out_of_every_error() {
    let server = FakeServer::json(401, r#"{"ok": false, "error": "unauthorized"}"#);
    let change = MetaChange {
        archived: Some(true),
        ..MetaChange::default()
    };
    let mut texts = Vec::new();
    for client in [lobby(closed_port()), lobby(server.port)] {
        let error = client.set_meta("t", &change).expect_err("each call fails");
        texts.extend([
            error.to_string(),
            format!("{error:?}"),
            format!("{client:?}"),
        ]);
    }
    assert!(texts.iter().any(|t| t.contains("unauthorized")));
    for text in texts {
        assert!(!text.contains(TOKEN), "the token leaked: {text}");
        assert!(!text.contains("SECRET"), "the token leaked: {text}");
    }
    assert!(server.requests().iter().all(token_only_in_the_header));
}
