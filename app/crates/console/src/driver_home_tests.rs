//! The key separation through the lobby and the driver: the presses of a chat home thread (its
//! list, its transcript, a question, an upload, its list of files and a removal) reach the fake
//! lobby with `thread` and never `task`, and the same presses of a session's thread always carry
//! its `task`.

use super::*;
use crate::attach::{Composer, Payload};
use crate::chat_key::{ChatHome, ChatKey};
use crate::lobby::{LobbyPhase, LobbyStep};
use crate::test_support::{FakeServer, Request, live_pid, respond, temp_root, write_lobby};
use serde_json::Value;

const TOKEN: &str = "tok-SECRET-4242";
const NOW: f64 = 1_792_314_300.0;

/// A lobby that lists every capability of the chat home and one ended session, and answers each
/// chat route and each file route with a body of its shape.
fn home_lobby() -> FakeServer {
    FakeServer::start(|request, stream| {
        let route = request.path.split('?').next().unwrap_or_default();
        let answer = match (request.method.as_str(), route) {
            ("GET", "/sessions") => serde_json::json!({
                "current": "task-1",
                "capabilities": ["chat", "chat_stream", "chat_threads", "chat_home", "files"],
                "sessions": [{"task": "task-1", "live": false}],
            })
            .to_string(),
            ("POST", "/chat") => r#"{"reply": "Yes.", "think": null, "cost_usd": 0.01,
                "chat_usd": 0.01, "chat_max_usd": 3.0}"#
                .to_string(),
            ("GET", "/chat") => {
                r#"{"turns": [], "chat_usd": 0.0, "chat_max_usd": 3.0}"#.to_string()
            }
            ("GET", "/chat/threads") => r#"{"threads": []}"#.to_string(),
            ("POST", "/files") => {
                let id = if request.path.contains("name=b.txt") {
                    "f2"
                } else {
                    "f1"
                };
                format!(
                    r#"{{"file": {{"id": "{id}", "name": "a.txt", "bytes": 5, "kind": "text"}}}}"#
                )
            }
            ("GET", "/files") => r#"{"files": [], "bytes": 0, "max_files": 20,
                "max_bytes": 104857600, "file_max_bytes": 25165824}"#
                .to_string(),
            ("POST", "/files/remove") => r#"{"removed": {"id": "f2", "when": "w"}}"#.to_string(),
            _ => r#"{"task": "task-1", "live": false}"#.to_string(),
        };
        respond(stream, 200, &answer)
    })
}

fn pump_until(driver: &mut LobbyDriver, lobby: &mut Lobby, done: impl Fn(&Lobby) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done(lobby) && Instant::now() < deadline {
        driver.pump(lobby);
        thread::sleep(Duration::from_millis(5));
    }
    assert!(done(lobby), "the lobby did not get there in time");
}

/// A driver on a root whose lobby is `server`, attached, with the limits landed.
fn attached(server: &FakeServer, name: &str) -> (LobbyDriver, Lobby) {
    let dir = temp_root(name);
    write_lobby(&dir, "127.0.0.1", server.port, live_pid(), TOKEN);
    let timing = LobbyTiming {
        poll: Duration::from_secs(60),
        absent_poll: Duration::from_millis(20),
    };
    let mut driver = LobbyDriver::with_timing(BrainRoot::at(&dir), Box::new(|| {}), timing);
    let mut lobby = Lobby::new();
    driver.start();
    pump_until(&mut driver, &mut lobby, |l| {
        l.phase() == &LobbyPhase::Attached && l.file_limits().is_some()
    });
    (driver, lobby)
}

/// One conversation's presses through the driver: its tab, two files (the second one's chip
/// removed), and a question with the first file.
fn converse(driver: &mut LobbyDriver, lobby: &mut Lobby, home: &ChatHome) -> ChatKey {
    let effects = lobby.open_tab(home, NOW);
    driver.run(effects);
    pump_until(driver, lobby, |l| {
        let key = l.open_key(home);
        !l.threads_loading(home)
            && (l.is_new_thread(&key) || l.chat_state(&key).is_some_and(|c| c.log().is_some()))
    });
    let key = lobby.open_key(home);
    let composer = Composer::Chat(key.clone());
    for name in ["a.txt", "b.txt"] {
        let effects = lobby
            .attach_bytes(&composer, name, Payload(b"hello".to_vec().into()), None)
            .expect("the attach works");
        driver.run(effects);
    }
    pump_until(driver, lobby, |l| {
        l.draft(&composer).is_some_and(|d| d.ids().len() == 2)
            && l.file_list(&composer.store().expect("a store")).is_some()
    });
    let local = lobby.draft(&composer).expect("a draft").files()[1].local;
    let effects = lobby.remove_draft_file(&composer, local, None);
    assert_eq!(effects.len(), 1, "the second chip's copy goes: {effects:?}");
    driver.run(effects);
    let LobbyStep::Sent { effects, .. } = lobby.chat(&key, "What is in it?", NOW) else {
        panic!(
            "the question goes: {:?}",
            lobby.chat_refusal(&key, "What is in it?")
        )
    };
    driver.run(effects);
    pump_until(driver, lobby, |l| {
        l.chat_state(&key)
            .is_some_and(|c| c.last_outcome().is_some() && !c.is_asking() && !c.is_reading())
    });
    key
}

/// The requests of one conversation: all but the index and the read of the limits.
fn asked(server: &FakeServer) -> Vec<Request> {
    let requests = server.requests();
    requests
        .into_iter()
        .filter(|r| r.path != "/sessions" && !(r.method == "GET" && r.path == "/files"))
        .collect()
}

fn names(request: &Request, key: &str) -> bool {
    let query = request.path.split_once('?').map(|(_, q)| q).unwrap_or("");
    let in_query = query.split('&').any(|p| p.split('=').next() == Some(key));
    let in_body = serde_json::from_slice::<Value>(&request.body)
        .ok()
        .is_some_and(|b| b.get(key).is_some());
    in_query || in_body
}

fn routes(requests: &[Request]) -> Vec<String> {
    let mut routes: Vec<String> = requests
        .iter()
        .map(|r| format!("{} {}", r.method, r.path.split('?').next().unwrap_or("")))
        .collect();
    routes.sort();
    routes.dedup();
    routes
}

const ROUTES: [&str; 6] = [
    "GET /chat",
    "GET /chat/threads",
    "GET /files",
    "POST /chat",
    "POST /files",
    "POST /files/remove",
];

#[test]
fn a_chat_home_thread_never_reaches_a_session_call() {
    let server = home_lobby();
    let (mut driver, mut lobby) = attached(&server, "home-keys");
    let key = converse(&mut driver, &mut lobby, &ChatHome::Home);
    let requests = asked(&server);
    assert_eq!(routes(&requests), ROUTES, "each route of a conversation");
    for request in &requests {
        assert!(
            !names(request, "task"),
            "{} {}: a task",
            request.method,
            request.path
        );
        if request.path != "/chat/threads" {
            assert!(names(request, "thread"), "{}: no thread", request.path);
        }
    }
    let question = requests
        .iter()
        .find(|r| r.method == "POST" && r.path == "/chat")
        .expect("the question");
    let body: Value = serde_json::from_slice(&question.body).expect("json");
    assert_eq!(body["thread"], key.thread.as_str());
    assert_eq!(body["files"], serde_json::json!(["f1"]));
    driver.stop();
}

#[test]
fn a_session_thread_never_reaches_a_chat_home_call() {
    let server = home_lobby();
    let (mut driver, mut lobby) = attached(&server, "session-keys");
    let key = converse(&mut driver, &mut lobby, &ChatHome::Session("task-1".into()));
    assert!(key.thread.is_main(), "a session with no chat opens main");
    let requests = asked(&server);
    assert_eq!(routes(&requests), ROUTES, "each route of a conversation");
    for request in &requests {
        assert!(
            names(request, "task"),
            "{} {}: no task",
            request.method,
            request.path
        );
        assert!(!names(request, "thread"), "{}: a thread", request.path);
    }
    driver.stop();
}
