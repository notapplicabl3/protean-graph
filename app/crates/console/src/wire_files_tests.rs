//! The file routes on the wire: each one
//! against the fake server, with its method, its path, its body and its header, and a `files`
//! key on `start`, a Think and a chat question only when the list is not empty.

use super::*;
use crate::brain::{ConsoleEndpoint, LobbyEndpoint};
use crate::chat_key::{ChatKey, FileStore};
use crate::controls::{self, Checked, Press};
use crate::test_support::{FakeServer, Request, fixture, live_pid, respond};
use std::io::Write;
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

fn line(request: &Request) -> &str {
    request.head.lines().next().unwrap_or_default()
}

const KEPT: &str = r#"{"file": {"id": "f3", "name": "a b/c.txt", "bytes": 11, "kind": "text",
    "sha256": "aa", "when": "2026-10-18T09:00:00+00:00"}}"#;

#[test]
fn an_upload_sends_the_bytes_with_their_length_to_the_session_or_to_the_staging() {
    let server = FakeServer::start(|request, stream| {
        if request.path.contains("task=") {
            respond(stream, 200, KEPT)
        } else {
            respond(
                stream,
                200,
                r#"{"file": {"id": "s1", "name": "a b/c.txt", "bytes": 11, "kind": "text"}}"#,
            )
        }
    });
    let bytes = b"hello\x00\xffworld".to_vec();
    let kept = lobby(server.port)
        .upload(Some(&FileStore::session("task 1")), "a b/c.txt", &bytes)
        .expect("a 200");
    assert_eq!(
        (kept.id.as_str(), kept.name.as_str(), kept.bytes),
        ("f3", "a b/c.txt", 11)
    );
    let staged = lobby(server.port)
        .upload(None, "a b/c.txt", &bytes)
        .expect("a staged 200");
    assert_eq!(staged.id, "s1");
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        line(&requests[0]),
        "POST /files?task=task%201&name=a%20b%2Fc.txt HTTP/1.1"
    );
    assert_eq!(
        line(&requests[1]),
        "POST /files?name=a%20b%2Fc.txt HTTP/1.1"
    );
    for request in &requests {
        assert_eq!(request.body, bytes, "the exact bytes, never JSON");
        assert_eq!(
            request.header("content-length").as_deref(),
            Some(bytes.len().to_string().as_str())
        );
        assert_eq!(
            request.header("content-type").as_deref(),
            Some("application/octet-stream")
        );
        assert_eq!(request.header("transfer-encoding"), None);
    }
    assert!(requests.iter().all(token_only_in_the_header));
}

#[test]
fn an_upload_refusal_carries_the_lobbys_words() {
    let server = FakeServer::start(|request, stream| {
        if request.path.contains("name=big") {
            respond(
                stream,
                413,
                r#"{"ok": false, "error": "the file is over the 25165824-byte bound"}"#,
            )
        } else if request.path.contains("name=full") {
            respond(
                stream,
                409,
                r#"{"ok": false, "error": "session task-1 has 20 files"}"#,
            )
        } else {
            respond(stream, 200, r#"{"ok": true}"#)
        }
    });
    let client = lobby(server.port);
    assert_eq!(
        client.upload(Some(&FileStore::session("task-1")), "big", b"x"),
        Err(BrainError::Refused {
            status: 413,
            error: "the file is over the 25165824-byte bound".into()
        })
    );
    assert_eq!(
        client.upload(Some(&FileStore::session("task-1")), "full", b"x"),
        Err(BrainError::Refused {
            status: 409,
            error: "session task-1 has 20 files".into()
        })
    );
    let error = client
        .upload(Some(&FileStore::session("task-1")), "odd", b"x")
        .expect_err("a 200 with no file");
    assert!(matches!(error, BrainError::Malformed(_)), "{error:?}");
}

#[test]
fn the_list_the_content_and_the_removal_send_their_queries_and_bodies() {
    let server = FakeServer::start(|request, stream| match request.path.as_str() {
        "/files" => respond(stream, 200, &fixture("files-limits.json")),
        "/files/remove" => {
            let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
            if body["id"] == "f9" {
                respond(
                    stream,
                    404,
                    r#"{"ok": false, "error": "session task 1 has no file f9"}"#,
                )
            } else {
                respond(
                    stream,
                    200,
                    r#"{"removed": {"id": "f1", "when": "2026-10-18T09:05:00+00:00"}}"#,
                )
            }
        }
        path if path.starts_with("/files/content") => {
            let body = b"%PDF-1.7 the bytes";
            let head = format!(
                "HTTP/1.0 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body);
        }
        _ => respond(stream, 200, &fixture("files-list.json")),
    });
    let client = lobby(server.port);
    let list = client
        .files(Some(&FileStore::session("task 1")))
        .expect("a list");
    assert_eq!(list.files.len(), 4);
    let limits = client.files(None).expect("the limits");
    assert!(limits.files.is_empty());
    assert_eq!(limits.limits().map(|l| l.max_files), Some(20));
    assert_eq!(
        client
            .file_content(&FileStore::session("task 1"), "f1")
            .expect("the bytes"),
        b"%PDF-1.7 the bytes"
    );
    assert_eq!(
        client.remove_file(&FileStore::session("task 1"), "f1"),
        Ok(())
    );
    assert_eq!(
        client.remove_file(&FileStore::session("task 1"), "f9"),
        Err(BrainError::Refused {
            status: 404,
            error: "session task 1 has no file f9".into()
        })
    );
    let requests = server.requests();
    let lines: Vec<&str> = requests.iter().map(line).collect();
    assert_eq!(
        lines,
        [
            "GET /files?task=task%201 HTTP/1.1",
            "GET /files HTTP/1.1",
            "GET /files/content?task=task%201&id=f1 HTTP/1.1",
            "POST /files/remove HTTP/1.1",
            "POST /files/remove HTTP/1.1",
        ]
    );
    let removal: Value = serde_json::from_slice(&requests[3].body).expect("json");
    assert_eq!(removal, json!({ "task": "task 1", "id": "f1" }));
    assert!(requests.iter().all(token_only_in_the_header));
}

#[test]
fn start_think_and_chat_carry_files_only_when_the_list_is_not_empty() {
    let server = FakeServer::start(|request, stream| match request.path.as_str() {
        "/start" => respond(stream, 200, r#"{"task": "task-2", "pid": 7}"#),
        "/chat" => respond(stream, 200, r#"{"reply": "Yes.", "chat_usd": 0.01}"#),
        _ => respond(stream, 200, r#"{"event": {"event": "think"}}"#),
    });
    let client = lobby(server.port);
    let staged = vec!["s1".to_string(), "s2".to_string()];
    for files in [Vec::new(), staged.clone()] {
        let request = StartRequest {
            thought: "Read these.".into(),
            files,
            ..StartRequest::default()
        };
        client.start(&request).expect("launched");
    }
    let named = vec!["f1".to_string()];
    client
        .chat_with(&ChatKey::main("t"), "What is in it?", &[])
        .expect("a reply");
    client
        .chat_with(&ChatKey::main("t"), "What is in it?", &named)
        .expect("a reply");
    let console = ConsoleClient::new(ConsoleEndpoint::for_tests(
        server.port,
        live_pid() as i32,
        "t",
        TOKEN,
    ));
    let snapshot = Snapshot {
        task: "t".into(),
        live: true,
        ..Snapshot::default()
    };
    for files in [Vec::new(), named.clone()] {
        let press = Press::Think {
            text: "Use the brief.".into(),
            decide: false,
            files,
        };
        let Ok(Checked::Ready(cleared)) = controls::check(&snapshot, press) else {
            panic!("a thought is ready")
        };
        console.send(&cleared).expect("an event");
    }
    let bodies: Vec<Value> = server
        .requests()
        .iter()
        .map(|r| serde_json::from_slice(&r.body).expect("json"))
        .collect();
    assert_eq!(
        bodies,
        [
            json!({ "thought": "Read these." }),
            json!({ "thought": "Read these.", "files": ["s1", "s2"] }),
            json!({ "task": "t", "text": "What is in it?" }),
            json!({ "task": "t", "text": "What is in it?", "files": ["f1"] }),
            json!({ "text": "Use the brief." }),
            json!({ "text": "Use the brief.", "files": ["f1"] }),
        ]
    );
    let decided = Press::Think {
        text: "t".into(),
        decide: true,
        files: named,
    };
    assert_eq!(
        decided.body(),
        json!({ "text": "t", "decide": true, "files": ["f1"] })
    );
    assert!(server.requests().iter().all(token_only_in_the_header));
}

#[test]
fn the_file_routes_keep_the_token_out_of_every_error() {
    let server = FakeServer::json(401, r#"{"ok": false, "error": "unauthorized"}"#);
    let mut texts = Vec::new();
    for client in [lobby(closed_port()), lobby(server.port)] {
        let results = [
            client
                .upload(Some(&FileStore::session("t")), "a.txt", b"bytes")
                .map(drop),
            client.upload(None, "a.txt", b"bytes").map(drop),
            client.files(Some(&FileStore::session("t"))).map(drop),
            client.files(None).map(drop),
            client
                .file_content(&FileStore::session("t"), "f1")
                .map(drop),
            client.remove_file(&FileStore::session("t"), "f1"),
            client
                .chat_with(&ChatKey::main("t"), "q", &["f1".to_string()])
                .map(drop),
        ];
        for error in results.into_iter().filter_map(Result::err) {
            texts.extend([error.to_string(), format!("{error:?}")]);
        }
        texts.push(format!("{client:?}"));
    }
    assert_eq!(texts.len(), 2 * 2 * 7 + 2, "every call failed");
    assert!(texts.iter().any(|t| t.contains("unauthorized")));
    texts.push(format!(
        "{:?}",
        crate::lobby::LobbyEffect::Files(crate::lobby::FilesEffect::Upload {
            composer: crate::attach::Composer::Home,
            local: 1,
            name: "a.txt".into(),
            bytes: crate::attach::Payload(b"bytes".to_vec().into()),
        })
    ));
    for text in texts {
        assert!(!text.contains(TOKEN), "the token leaked: {text}");
        assert!(!text.contains("SECRET"), "the token leaked: {text}");
    }
    assert!(server.requests().iter().all(token_only_in_the_header));
}
