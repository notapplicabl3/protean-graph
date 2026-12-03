//! The aemorph routes and a chat of an aemorph on the wire, against the fake server: each route's
//! path and body; each chat call and each file call of a chat of an aemorph names `aemorph` and
//! `thread` and never `task`; a question chat about it adds `about`; each file call of the
//! documents of an aemorph names `aemorph` alone.

use super::*;
use crate::brain::LobbyEndpoint;
use crate::chat_key::{ChatKey, FileStore, ThreadId};
use crate::test_support::{FakeServer, Request, live_pid, respond};
use crate::wire::MetaChange;
use std::io::Write;

const TOKEN: &str = "tok-SECRET-4242";
const AEMORPH: &str = "ae0c3b2d1f400001";
const THREAD: &str = "c8e1a2b3d4f50001";
const ONE: &str = include_str!("../fixtures/aemorph.json");
const LIST: &str = include_str!("../fixtures/aemorphs.json");

fn lobby(port: u16) -> LobbyClient {
    LobbyClient::new(LobbyEndpoint::for_tests(port, live_pid() as i32, TOKEN))
}

/// A fake lobby that answers each aemorph route, chat route and file route with a body of its
/// shape.
fn every_route() -> FakeServer {
    FakeServer::start(|request, stream| {
        let route = request.path.split('?').next().unwrap_or_default();
        let answer = match (request.method.as_str(), route) {
            ("GET", "/aemorphs") => LIST,
            ("GET", "/aemorph") | ("POST", "/aemorphs") => ONE,
            ("POST", "/aemorph/meta") => {
                r#"{"meta": {"name": "Calculus 2", "pinned": true, "archived": false}}"#
            }
            ("POST", "/chat") => {
                r#"{"reply": "Yes.", "think": null, "cost_usd": 0.01, "chat_usd": 0.01, "chat_max_usd": 3.0, "thread": "c8e1a2b3d4f50001"}"#
            }
            ("GET", "/chat") => r#"{"turns": [], "chat_usd": 0.0, "chat_max_usd": 3.0}"#,
            ("GET", "/chat/threads") => r#"{"threads": []}"#,
            ("POST", "/chat/thread/meta") => {
                r#"{"meta": {"title": "Notes", "title_source": "operator", "pinned": false, "archived": false}}"#
            }
            ("POST", "/files") => {
                r#"{"file": {"id": "f1", "name": "a.txt", "bytes": 5, "kind": "text"}}"#
            }
            ("GET", "/files") => {
                r#"{"files": [], "bytes": 0, "max_files": 20, "max_bytes": 104857600, "file_max_bytes": 25165824}"#
            }
            ("GET", "/files/content") => {
                let head = "HTTP/1.0 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: 5\r\n\r\n";
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(b"hello");
                return;
            }
            ("POST", "/files/remove") => r#"{"removed": {"id": "f1", "when": "w"}}"#,
            _ => r#"{"ok": false, "error": "unknown"}"#,
        };
        respond(stream, 200, answer)
    })
}

fn paths(requests: &[Request]) -> Vec<String> {
    requests
        .iter()
        .map(|r| format!("{} {}", r.method, r.path))
        .collect()
}

fn body(request: &Request) -> Value {
    serde_json::from_slice(&request.body).expect("a JSON body")
}

/// The keys that a request names: the query's, then the JSON body's.
fn names(request: &Request) -> Vec<String> {
    let query = request.path.split_once('?').map(|(_, q)| q).unwrap_or("");
    let mut keys: Vec<String> = query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| p.split('=').next().unwrap_or(p).to_string())
        .collect();
    if let Ok(Value::Object(body)) = serde_json::from_slice::<Value>(&request.body) {
        keys.extend(body.keys().cloned());
    }
    keys
}

#[test]
fn the_four_aemorph_routes_have_their_paths_and_bodies() {
    let server = every_route();
    let client = lobby(server.port);
    let list = client.aemorphs().expect("the list");
    assert_eq!(list.aemorphs.len(), 4);
    let one = client.aemorph(AEMORPH).expect("one aemorph");
    assert_eq!(one.bounds.map(|b| b.memory), Some(12000));
    let made = client
        .create_aemorph("Calculus II", "Help me with series.")
        .expect("a new aemorph");
    assert_eq!(made.id, AEMORPH);
    let change = AemorphChange {
        pinned: Some(true),
        ..AemorphChange::default()
    };
    let meta = client.set_aemorph_meta(AEMORPH, &change).expect("the meta");
    assert!(meta.pinned);
    let requests = server.requests();
    assert_eq!(
        paths(&requests),
        [
            "GET /aemorphs",
            format!("GET /aemorph?id={AEMORPH}").as_str(),
            "POST /aemorphs",
            "POST /aemorph/meta",
        ]
    );
    assert_eq!(
        body(&requests[2]),
        json!({"name": "Calculus II", "about": "Help me with series."})
    );
    assert_eq!(body(&requests[3]), json!({"id": AEMORPH, "pinned": true}));
    // A rename sends `name`, never a session's `title`.
    let rename = AemorphChange {
        name: Some("Calculus 2".into()),
        ..AemorphChange::default()
    };
    assert_eq!(
        rename.body(AEMORPH),
        json!({"id": AEMORPH, "name": "Calculus 2"})
    );
}

#[test]
fn a_refusal_of_an_aemorph_route_is_the_lobbys_own_words() {
    let server = FakeServer::start(|_, stream| {
        respond(
            stream,
            404,
            r#"{"ok": false, "error": "no aemorph ae0c3b2d1f400009"}"#,
        )
    });
    let error = lobby(server.port).aemorph("ae0c3b2d1f400009").unwrap_err();
    assert_eq!(
        error,
        BrainError::Refused {
            status: 404,
            error: "no aemorph ae0c3b2d1f400009".into()
        }
    );
    let server = FakeServer::start(|_, stream| respond(stream, 200, r#"{"ok": true}"#));
    let change = AemorphChange::default();
    assert!(matches!(
        lobby(server.port).set_aemorph_meta(AEMORPH, &change),
        Err(BrainError::Malformed(_))
    ));
}

#[test]
fn a_chat_of_an_aemorph_names_aemorph_and_thread_and_never_a_task() {
    let server = every_route();
    let key = ChatKey::aemorph(AEMORPH, ThreadId::parse(THREAD).unwrap());
    let client = lobby(server.port);
    let change = MetaChange {
        title: Some("Notes".into()),
        ..MetaChange::default()
    };
    let files = ["f1".to_string()];
    client.chat_with(&key, "Why?", &files).expect("a reply");
    client
        .chat_stream(&key, "Why?", &files)
        .expect("a stream")
        .for_each(drop);
    client.fetch_chat(&key).expect("a log");
    client.fetch_threads(&key.home).expect("a list");
    client.set_thread_meta(&key, &change).expect("the meta");
    let requests = server.requests();
    assert_eq!(
        paths(&requests),
        [
            "POST /chat",
            "POST /chat",
            format!("GET /chat?aemorph={AEMORPH}&thread={THREAD}").as_str(),
            format!("GET /chat/threads?aemorph={AEMORPH}").as_str(),
            "POST /chat/thread/meta",
        ]
    );
    for request in &requests {
        let named = names(request);
        assert!(
            !named.contains(&"task".to_string()),
            "{}: a task",
            request.path
        );
        assert!(named.contains(&"aemorph".to_string()), "{}", request.path);
    }
    assert_eq!(
        body(&requests[0]),
        json!({"text": "Why?", "aemorph": AEMORPH, "thread": THREAD, "files": ["f1"]})
    );
    assert_eq!(
        body(&requests[1]),
        json!({"text": "Why?", "aemorph": AEMORPH, "thread": THREAD, "stream": true, "files": ["f1"]})
    );
    assert_eq!(
        body(&requests[4]),
        json!({"aemorph": AEMORPH, "thread": THREAD, "title": "Notes"})
    );
}

#[test]
fn a_question_chat_about_a_chat_of_an_aemorph_adds_about() {
    let server = every_route();
    let chat = ChatKey::aemorph(AEMORPH, ThreadId::parse(THREAD).unwrap());
    let key = ChatKey::about(&chat, ThreadId::parse("a7e0c3b2d1f40001").unwrap());
    let client = lobby(server.port);
    client.chat_with(&key, "Why?", &[]).expect("a reply");
    client.fetch_chat(&key).expect("a log");
    client.fetch_threads(&key.home).expect("a list");
    let requests = server.requests();
    assert_eq!(
        paths(&requests),
        [
            "POST /chat",
            format!("GET /chat?aemorph={AEMORPH}&about={THREAD}&thread=a7e0c3b2d1f40001").as_str(),
            format!("GET /chat/threads?aemorph={AEMORPH}&about={THREAD}").as_str(),
        ]
    );
    assert_eq!(
        body(&requests[0]),
        json!({"text": "Why?", "aemorph": AEMORPH, "about": THREAD, "thread": "a7e0c3b2d1f40001"})
    );
}

#[test]
fn the_files_of_a_chat_of_an_aemorph_name_aemorph_and_thread() {
    let server = every_route();
    let key = ChatKey::aemorph(AEMORPH, ThreadId::parse(THREAD).unwrap());
    let store = FileStore::of(&key);
    assert_eq!(
        store,
        FileStore::Aemorph(AEMORPH.to_string(), ThreadId::parse(THREAD).unwrap())
    );
    let client = lobby(server.port);
    client
        .upload(Some(&store), "a.txt", b"hello")
        .expect("kept");
    client.files(Some(&store)).expect("the list");
    client.file_content(&store, "f1").expect("the bytes");
    client.remove_file(&store, "f1").expect("removed");
    let requests = server.requests();
    assert_eq!(
        paths(&requests),
        [
            format!("POST /files?aemorph={AEMORPH}&thread={THREAD}&name=a.txt").as_str(),
            format!("GET /files?aemorph={AEMORPH}&thread={THREAD}").as_str(),
            format!("GET /files/content?aemorph={AEMORPH}&thread={THREAD}&id=f1").as_str(),
            "POST /files/remove",
        ]
    );
    assert_eq!(
        body(&requests[3]),
        json!({"aemorph": AEMORPH, "thread": THREAD, "id": "f1"})
    );
    // A question chat about it has no store of its own: its chat's.
    let question = ChatKey::about(&key, ThreadId::parse("a7e0c3b2d1f40001").unwrap());
    assert_eq!(FileStore::of(&question), store);
}

const KEEPER_PAGE: &str = include_str!("../fixtures/aemorph-keeper.json");
const ENTRY: &str = include_str!("../fixtures/aemorph-entry.json");

/// A fake lobby that answers the keeper's routes (capability `aemorph_keeper`) and a start from a
/// chat (`aemorph_from`) with a body of their shape.
fn keeper_routes() -> FakeServer {
    FakeServer::start(|request, stream| {
        let route = request.path.split('?').next().unwrap_or_default();
        let moved = r#"{"id": "ae0c3b2d1f400010", "name": "Lecture", "state": "updating", "moved": "c4a1d0e9b8f70004"}"#;
        let answer = match (request.method.as_str(), route) {
            ("GET", "/aemorph/log") => ENTRY,
            ("POST", "/aemorph/text") | ("POST", "/aemorph/restore") => KEEPER_PAGE,
            ("POST", "/aemorphs") => moved,
            _ => r#"{"ok": false, "error": "unknown"}"#,
        };
        respond(stream, 200, answer)
    })
}

#[test]
fn the_keepers_routes_and_a_start_from_a_chat_have_their_paths_and_bodies() {
    let server = keeper_routes();
    let client = lobby(server.port);
    let made = client
        .create_aemorph_from("Lecture", "Notes of the lecture.", "c4a1d0e9b8f70004")
        .expect("a start from a chat");
    assert_eq!(made.moved.as_deref(), Some("c4a1d0e9b8f70004"));
    let entry = client.aemorph_entry(AEMORPH, 6).expect("one entry");
    assert_eq!(entry.row.n, 6);
    assert!(entry.after.memory.is_some_and(|m| m.contains("homework 6")));
    let edited = client
        .set_aemorph_text(AEMORPH, AemorphText::Memory, "Focus: series.")
        .expect("an edit");
    assert_eq!(edited.log.len(), 6);
    let restored = client
        .restore_aemorph_text(AEMORPH, 6, AemorphText::Memory)
        .expect("a put-back");
    assert_eq!(restored.keeper_usd, Some(0.038));
    let requests = server.requests();
    assert_eq!(
        paths(&requests),
        [
            "POST /aemorphs",
            format!("GET /aemorph/log?id={AEMORPH}&entry=6").as_str(),
            "POST /aemorph/text",
            "POST /aemorph/restore",
        ]
    );
    assert_eq!(
        body(&requests[0]),
        json!({"name": "Lecture", "about": "Notes of the lecture.", "from": "c4a1d0e9b8f70004"})
    );
    assert_eq!(
        body(&requests[2]),
        json!({"id": AEMORPH, "text": "memory", "value": "Focus: series."})
    );
    assert_eq!(
        body(&requests[3]),
        json!({"id": AEMORPH, "entry": 6, "text": "memory"})
    );
    // A start from scratch sends no `from`, as before.
    let server = keeper_routes();
    lobby(server.port)
        .create_aemorph("Physics", "Mechanics.")
        .expect("a start");
    let sent = body(&server.requests()[0]);
    assert!(sent.get("from").is_none(), "{sent}");
}

#[test]
fn a_steer_posts_the_id_and_the_words_and_its_answer_is_the_aemorph_or_the_lobbys_words() {
    let server = FakeServer::start(|request, stream| {
        let answer = match (request.method.as_str(), request.path.as_str()) {
            ("POST", "/aemorph/steer") => {
                r#"{"id": "ae0c3b2d1f400001", "name": "Calculus II", "state": "updating", "instructions": "Help me."}"#
            }
            _ => r#"{"ok": false, "error": "unknown"}"#,
        };
        respond(stream, 200, answer)
    });
    let words = "Answer with Socratic questions.\nStop using LaTeX.";
    let page = lobby(server.port)
        .steer_aemorph(AEMORPH, words)
        .expect("a steer");
    assert!(page.is_updating(), "the keeper runs in the background");
    assert_eq!(page.instructions, "Help me.");
    let requests = server.requests();
    assert_eq!(paths(&requests), ["POST /aemorph/steer"]);
    assert_eq!(body(&requests[0]), json!({"id": AEMORPH, "text": words}));
    assert_eq!(names(&requests[0]), ["id", "text"], "no other key");
    // Each refusal of the contract is the lobby's own words.
    for (status, words) in [
        (400, "text must be a non-empty string"),
        (400, "text is longer than 8000 characters"),
        (404, "no aemorph ae0c3b2d1f400001"),
        (409, "aemorph ae0c3b2d1f400001 is updating"),
        (409, "aemorph ae0c3b2d1f400001 is archived"),
    ] {
        let server = FakeServer::start(move |_, stream| {
            let answer = json!({"ok": false, "error": words}).to_string();
            respond(stream, status, &answer)
        });
        let error = lobby(server.port)
            .steer_aemorph(AEMORPH, "Shorter answers.")
            .unwrap_err();
        assert_eq!(
            error,
            BrainError::Refused {
                status,
                error: words.into()
            }
        );
    }
}

#[test]
fn a_refused_edit_is_the_lobbys_words_and_an_entry_answer_without_entry_is_not_the_contracts() {
    let server = FakeServer::start(|_, stream| {
        respond(
            stream,
            409,
            r#"{"ok": false, "error": "aemorph ae0c3b2d1f400001 is updating"}"#,
        )
    });
    let error = lobby(server.port)
        .set_aemorph_text(AEMORPH, AemorphText::Instructions, "x")
        .unwrap_err();
    assert_eq!(
        error,
        BrainError::Refused {
            status: 409,
            error: "aemorph ae0c3b2d1f400001 is updating".into()
        }
    );
    let server = FakeServer::start(|_, stream| respond(stream, 200, r#"{"ok": true}"#));
    assert!(matches!(
        lobby(server.port).aemorph_entry(AEMORPH, 1),
        Err(BrainError::Malformed(_))
    ));
}

#[test]
fn the_documents_of_an_aemorph_name_aemorph_and_no_thread_and_no_task() {
    let server = every_route();
    let store = FileStore::AemorphDocuments(AEMORPH.to_string());
    let client = lobby(server.port);
    let file = client
        .upload(Some(&store), "Thesis proposal.pdf", b"%PDF-")
        .expect("kept");
    assert_eq!(file.id, "f1");
    let list = client.files(Some(&store)).expect("the list");
    assert_eq!(list.max_files, 20);
    assert_eq!(
        client.file_content(&store, "f1").expect("the bytes"),
        b"hello"
    );
    client.remove_file(&store, "f1").expect("removed");
    let requests = server.requests();
    assert_eq!(
        paths(&requests),
        [
            format!("POST /files?aemorph={AEMORPH}&name=Thesis%20proposal.pdf").as_str(),
            format!("GET /files?aemorph={AEMORPH}").as_str(),
            format!("GET /files/content?aemorph={AEMORPH}&id=f1").as_str(),
            "POST /files/remove",
        ]
    );
    assert_eq!(body(&requests[3]), json!({"aemorph": AEMORPH, "id": "f1"}));
    for request in &requests {
        let named = names(request);
        assert!(named.contains(&"aemorph".to_string()), "{}", request.path);
        for absent in ["thread", "task"] {
            assert!(
                !named.contains(&absent.to_string()),
                "{}: {absent}",
                request.path
            );
        }
    }
}

#[test]
fn the_list_of_the_documents_reads_leniently_and_a_refusal_is_the_lobbys_words() {
    let server = FakeServer::start(|request, stream| {
        if request.path.starts_with("/files?") && request.method == "GET" {
            respond(
                stream,
                200,
                r#"{"files": [{"id": "f1", "name": "a.pdf", "bytes": "many", "kind": 7,
                    "when": null, "more": true}, {"id": "f2", "name": "b.txt", "bytes": 5,
                    "kind": "text"}], "bytes": 5, "max_files": 20, "max_bytes": 104857600,
                    "file_max_bytes": 25165824, "later": {"key": 1}}"#,
            )
        } else {
            respond(
                stream,
                409,
                r#"{"ok": false, "error": "aemorph ae0c3b2d1f400001: its files would pass 104857600 bytes"}"#,
            )
        }
    });
    let store = FileStore::AemorphDocuments(AEMORPH.to_string());
    let client = lobby(server.port);
    let list = client.files(Some(&store)).expect("a lenient list");
    assert_eq!(list.files.len(), 2);
    assert_eq!(
        (list.files[0].bytes, list.files[0].kind_text.as_str()),
        (0, ""),
        "a field of another type reads as its default"
    );
    assert_eq!(list.files[1].name, "b.txt");
    assert!(list.limits().is_some());
    assert_eq!(
        client.upload(Some(&store), "c.pdf", b"x"),
        Err(BrainError::Refused {
            status: 409,
            error: "aemorph ae0c3b2d1f400001: its files would pass 104857600 bytes".into()
        })
    );
}
