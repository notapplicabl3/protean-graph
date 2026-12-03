//! The key separation on the wire: each call of a chat home key or store names its `thread` and
//! never a `task`, and each call of a session key or store names its `task`, so a session's call
//! is never in the chat home. Every chat route and every file route, against the fake server.

use super::*;
use crate::chat_key::{ChatHome, ChatKey, ThreadId};
use crate::test_support::{FakeServer, Request, live_pid, respond};
use std::io::Write;

const TOKEN: &str = "tok-SECRET-4242";
const THREAD: &str = "abcdefgh";

fn lobby(port: u16) -> LobbyClient {
    LobbyClient::new(LobbyEndpoint::for_tests(port, live_pid() as i32, TOKEN))
}

/// A fake lobby that answers each chat route and each file route with a body of its shape.
fn every_route() -> FakeServer {
    FakeServer::start(|request, stream| {
        let route = request.path.split('?').next().unwrap_or_default();
        let answer = match (request.method.as_str(), route) {
            ("POST", "/chat") => {
                r#"{"reply": "Yes.", "think": null, "cost_usd": 0.01, "chat_usd": 0.01, "chat_max_usd": 3.0, "thread": "abcdefgh"}"#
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

fn names_key(request: &Request, key: &str) -> bool {
    names(request).iter().any(|k| k == key)
}

/// Every chat call and every file call of one conversation and its store.
fn every_call(client: &LobbyClient, key: &ChatKey, store: &FileStore) {
    let change = MetaChange {
        title: Some("Notes".into()),
        ..MetaChange::default()
    };
    let files = ["f1".to_string()];
    client.chat_with(key, "Why?", &files).expect("a reply");
    client
        .chat_stream(key, "Why?", &files)
        .expect("a stream")
        .for_each(drop);
    client.fetch_chat(key).expect("a log");
    client.fetch_threads(&key.home).expect("a list");
    client.set_thread_meta(key, &change).expect("the meta");
    client.upload(Some(store), "a.txt", b"hello").expect("kept");
    client.files(Some(store)).expect("the list");
    client.file_content(store, "f1").expect("the bytes");
    client.remove_file(store, "f1").expect("removed");
}

#[test]
fn a_chat_home_key_never_names_a_task_and_always_names_its_thread() {
    let server = every_route();
    let thread = ThreadId::parse(THREAD).unwrap();
    let key = ChatKey {
        home: ChatHome::Home,
        thread: thread.clone(),
    };
    every_call(&lobby(server.port), &key, &FileStore::Thread(thread));
    let requests = server.requests();
    assert_eq!(requests.len(), 9, "every call reached the lobby");
    for request in &requests {
        assert!(!names_key(request, "task"), "{}: a task", request.path);
        // The list of the chat home's threads names no thread: it lists them all.
        if request.path != "/chat/threads" {
            assert!(names_key(request, "thread"), "{}: no thread", request.path);
        }
    }
    let paths: Vec<String> = requests
        .iter()
        .map(|r| format!("{} {}", r.method, r.path))
        .collect();
    assert_eq!(
        paths,
        [
            "POST /chat",
            "POST /chat",
            "GET /chat?thread=abcdefgh",
            "GET /chat/threads",
            "POST /chat/thread/meta",
            "POST /files?thread=abcdefgh&name=a.txt",
            "GET /files?thread=abcdefgh",
            "GET /files/content?thread=abcdefgh&id=f1",
            "POST /files/remove",
        ]
    );
    let body = |at: usize| serde_json::from_slice::<Value>(&requests[at].body).expect("json");
    assert_eq!(
        body(0),
        json!({"text": "Why?", "thread": THREAD, "files": ["f1"]})
    );
    assert_eq!(body(4), json!({"thread": THREAD, "title": "Notes"}));
    assert_eq!(body(8), json!({"thread": THREAD, "id": "f1"}));
}

#[test]
fn a_session_key_always_names_its_task_and_its_files_name_no_thread() {
    let thread = ThreadId::parse(THREAD).unwrap();
    for key in [ChatKey::main("task-1"), ChatKey::session("task-1", thread)] {
        let server = every_route();
        every_call(&lobby(server.port), &key, &FileStore::of(&key));
        let requests = server.requests();
        assert_eq!(requests.len(), 9, "every call reached the lobby");
        for request in &requests {
            assert!(names_key(request, "task"), "{}: no task", request.path);
            // A session's threads share its files, and `main` is the chat call of before
            // threads. The meta route names its thread always, `main` too.
            let files = request.path.starts_with("/files");
            let meta = request.path == "/chat/thread/meta";
            if files || (key.thread.is_main() && !meta) {
                assert!(!names_key(request, "thread"), "{}: a thread", request.path);
            }
        }
        let remove = requests.last().expect("the removal");
        assert_eq!(
            serde_json::from_slice::<Value>(&remove.body).expect("json"),
            json!({"task": "task-1", "id": "f1"})
        );
    }
}

#[test]
fn a_question_chat_names_its_chat_by_about_and_its_own_thread_and_never_a_task() {
    let server = every_route();
    let chat = ChatKey {
        home: ChatHome::Home,
        thread: ThreadId::parse("c4a1d0e9b8f70004").unwrap(),
    };
    let key = ChatKey::about(&chat, ThreadId::parse(THREAD).unwrap());
    let client = lobby(server.port);
    let change = MetaChange {
        title: Some("Notes".into()),
        ..MetaChange::default()
    };
    client.chat_with(&key, "Why?", &[]).expect("a reply");
    client
        .chat_stream(&key, "Why?", &[])
        .expect("a stream")
        .for_each(drop);
    client.fetch_chat(&key).expect("a log");
    client.fetch_threads(&key.home).expect("a list");
    client.set_thread_meta(&key, &change).expect("the meta");
    let requests = server.requests();
    let paths: Vec<String> = requests
        .iter()
        .map(|r| format!("{} {}", r.method, r.path))
        .collect();
    assert_eq!(
        paths,
        [
            "POST /chat",
            "POST /chat",
            "GET /chat?about=c4a1d0e9b8f70004&thread=abcdefgh",
            "GET /chat/threads?about=c4a1d0e9b8f70004",
            "POST /chat/thread/meta",
        ]
    );
    for request in &requests {
        assert!(!names_key(request, "task"), "{}: a task", request.path);
        assert!(!names_key(request, "files"), "{}: files", request.path);
        assert!(names_key(request, "about"), "{}: no about", request.path);
    }
    let body = |at: usize| serde_json::from_slice::<Value>(&requests[at].body).expect("json");
    assert_eq!(
        body(0),
        json!({"text": "Why?", "about": "c4a1d0e9b8f70004", "thread": THREAD})
    );
    assert_eq!(
        body(1),
        json!({"text": "Why?", "about": "c4a1d0e9b8f70004", "thread": THREAD, "stream": true})
    );
    assert_eq!(
        body(4),
        json!({"about": "c4a1d0e9b8f70004", "thread": THREAD, "title": "Notes"})
    );
}

#[test]
fn the_store_of_a_question_chat_is_its_chats_and_its_file_calls_name_no_about() {
    let server = every_route();
    let chat = ChatKey {
        home: ChatHome::Home,
        thread: ThreadId::parse("c4a1d0e9b8f70004").unwrap(),
    };
    let key = ChatKey::about(&chat, ThreadId::parse(THREAD).unwrap());
    let client = lobby(server.port);
    client.files(Some(&FileStore::of(&key))).expect("the list");
    let requests = server.requests();
    assert_eq!(requests[0].path, "/files?thread=c4a1d0e9b8f70004");
    assert!(!names_key(&requests[0], "about"));
}
