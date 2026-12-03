use super::*;
use crate::brain::{BrainRoot, ConsoleEndpoint, LobbyEndpoint};
use crate::chat_key::ChatKey;
use crate::controls::{self, Checked, Press};
use crate::session::Phase;
use crate::test_support::{
    FakeServer, fixture, live_pid, respond, stream_head, temp_root, write_console,
};
use std::io::Write;
use std::net::TcpListener;
use std::sync::Mutex;
use std::sync::mpsc;

const TOKEN: &str = "tok-SECRET-4242";

fn client(port: u16) -> ConsoleClient {
    ConsoleClient::new(ConsoleEndpoint::for_tests(
        port,
        live_pid() as i32,
        "task-1",
        TOKEN,
    ))
}

/// A port nothing listens on.
fn closed_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.local_addr().expect("address").port()
}

fn live_snapshot() -> Snapshot {
    Snapshot {
        task: "task-1".into(),
        live: true,
        mode_text: "auto".into(),
        ..Snapshot::default()
    }
}

#[test]
fn debug_output_and_every_error_string_lack_the_token() {
    let client = client(closed_port());
    let mut texts = vec![format!("{client:?}"), format!("{:?}", client.endpoint())];
    // A transport failure.
    let error = client.snapshot().expect_err("nothing listens");
    assert!(matches!(error, BrainError::Transport(_)), "{error:?}");
    texts.extend([error.to_string(), format!("{error:?}")]);
    // A refusal, with the brain's own words.
    let server = FakeServer::json(401, r#"{"ok": false, "error": "unauthorized"}"#);
    let error = self::client(server.port).snapshot().expect_err("401");
    assert_eq!(
        error,
        BrainError::Refused {
            status: 401,
            error: "unauthorized".into()
        }
    );
    texts.extend([error.to_string(), format!("{error:?}")]);
    // A 200 that is not the contract's.
    let server = FakeServer::json(200, r#"{"ok": true}"#);
    let Ok(Checked::Ready(pause)) = controls::check(&live_snapshot(), Press::Pause) else {
        panic!("pause")
    };
    let error = self::client(server.port)
        .send(&pause)
        .expect_err("no event");
    texts.extend([error.to_string(), format!("{error:?}")]);
    // A stream that does not open.
    let error = self::client(closed_port())
        .stream()
        .expect_err("nothing listens");
    texts.extend([error.to_string(), format!("{error:?}")]);
    // The lobby client, a refused host, the session phase and its effects.
    let lobby = LobbyClient::new(LobbyEndpoint::for_tests(
        closed_port(),
        live_pid() as i32,
        TOKEN,
    ));
    let error = lobby.sessions().expect_err("nothing listens");
    texts.extend([
        format!("{lobby:?}"),
        error.to_string(),
        format!("{error:?}"),
    ]);
    let dir = temp_root("wire-redacted");
    write_console(&dir, "task-1", "10.1.2.3", 4242, live_pid(), TOKEN);
    let refused = BrainRoot::at(&dir)
        .console_endpoint("task-1")
        .expect_err("refused host");
    texts.extend([
        refused.to_string(),
        format!("{refused:?}"),
        BrainError::from(refused).to_string(),
    ]);
    let phase = Phase::Reconnecting {
        attempt: 1,
        due: std::time::Instant::now(),
    };
    let effect = crate::session::Effect::FetchSnapshot {
        endpoint: client.endpoint().clone(),
        ticket: Default::default(),
    };
    texts.extend([format!("{phase:?}"), format!("{effect:?}")]);
    texts.extend(new_route_texts(&client, &lobby));
    for text in texts {
        assert!(!text.contains(TOKEN), "the token leaked: {text}");
        assert!(!text.contains("SECRET"), "the token leaked: {text}");
    }
}

#[test]
fn the_token_goes_in_the_authorization_header_only() {
    let server = FakeServer::json(200, &fixture("snapshot-thinking.json"));
    let snapshot = client(server.port).snapshot().expect("a snapshot");
    assert_eq!(snapshot.task, "task-20261018T090000");
    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("GET", "/snapshot")
    );
    assert_eq!(
        request.header("authorization").as_deref(),
        Some(format!("Bearer {TOKEN}").as_str())
    );
    let elsewhere = request.head.replace(&format!("Bearer {TOKEN}"), "");
    assert!(
        !elsewhere.contains(TOKEN),
        "the token is somewhere else too: {elsewhere}"
    );
    assert!(!request.path.contains(TOKEN));
}

#[test]
fn a_press_posts_its_body_and_returns_the_logged_event() {
    let event = r#"{"ok": true, "event": {"ts": "2026-11-09T01:00:00+00:00", "event": "mode", "mode": "hold", "was": "auto"}}"#;
    let server = FakeServer::json(200, event);
    let Ok(Checked::Ready(mode)) =
        controls::check(&live_snapshot(), Press::Mode(crate::Mode::Hold))
    else {
        panic!("mode")
    };
    let logged = client(server.port).send(&mode).expect("the event");
    assert_eq!(logged.event, "mode");
    assert_eq!(logged.field("was"), Some(&Value::from("auto")));
    let request = &server.requests()[0];
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("POST", "/mode")
    );
    assert_eq!(
        request.header("content-type").as_deref(),
        Some("application/json")
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&request.body).expect("json"),
        json!({ "mode": "hold" })
    );
}

#[test]
fn a_refusal_without_json_keeps_the_raw_text() {
    let server = FakeServer::start(|_, stream| {
        let _ = stream.write_all(b"HTTP/1.0 500 X\r\nContent-Length: 9\r\n\r\nboom here");
    });
    let error = client(server.port).snapshot().expect_err("500");
    assert_eq!(
        error,
        BrainError::Refused {
            status: 500,
            error: "boom here".into()
        }
    );
}

#[test]
fn the_stream_iterator_yields_a_line_before_the_body_ends() {
    let (release, released) = mpsc::channel::<()>();
    let released = Mutex::new(released);
    let (report, reported) = mpsc::channel::<bool>();
    let report = Mutex::new(report);
    let snapshot =
        serde_json::to_string(&json!({ "snapshot": { "task": "task-1", "live": true } }))
            .expect("json");
    let server = FakeServer::start(move |request, stream| {
        assert_eq!(request.path, "/stream");
        stream_head(stream);
        let _ = writeln!(stream, "{snapshot}");
        let _ = writeln!(stream, r#"{{"ts": "t", "event": "think", "text": "one"}}"#);
        let _ = stream.flush();
        // The third line waits for the client to have read the first two.
        let in_time = released
            .lock()
            .expect("lock")
            .recv_timeout(Duration::from_secs(5))
            .is_ok();
        let _ = writeln!(
            stream,
            r#"{{"ts": "t", "event": "transcript", "line": "{{}}"}}"#
        );
        let _ = report.lock().expect("lock").send(in_time);
    });
    let mut lines = client(server.port).stream().expect("the stream opens");
    let first = lines.next().expect("a line").expect("no error");
    assert!(
        matches!(&first, StreamLine::Snapshot(s) if s.task == "task-1"),
        "{first:?}"
    );
    let second = lines.next().expect("a line").expect("no error");
    assert!(
        matches!(&second, StreamLine::Log(e) if e.event == "think"),
        "{second:?}"
    );
    release.send(()).expect("the server waits");
    assert!(
        reported
            .recv_timeout(Duration::from_secs(10))
            .expect("the server reports"),
        "the client read ahead"
    );
    let third = lines.next().expect("a line").expect("no error");
    assert!(matches!(third, StreamLine::Transcript(_)));
    assert!(lines.next().is_none(), "the body ended");
}

#[test]
fn a_stream_that_is_refused_carries_the_brains_words() {
    let server = FakeServer::json(401, r#"{"ok": false, "error": "unauthorized"}"#);
    let error = client(server.port).stream().expect_err("refused");
    assert_eq!(
        error,
        BrainError::Refused {
            status: 401,
            error: "unauthorized".into()
        }
    );
}

#[test]
fn stream_lines_decode_as_snapshot_log_transcript_or_raw() {
    let kinds: Vec<&str> = fixture("stream-think.ndjson")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| match StreamLine::decode(l) {
            StreamLine::Snapshot(_) => "snapshot",
            StreamLine::Log(_) => "log",
            StreamLine::Transcript(_) => "transcript",
            StreamLine::Raw(_) => "raw",
        })
        .collect();
    assert_eq!(kinds.iter().filter(|k| **k == "transcript").count(), 1);
    assert_eq!(
        kinds.iter().filter(|k| **k == "log").count(),
        kinds.len() - 1
    );
    assert!(matches!(StreamLine::decode("not json"), StreamLine::Raw(_)));
    assert!(matches!(StreamLine::decode("[1, 2]"), StreamLine::Raw(_)));
    assert!(matches!(
        StreamLine::decode(r#"{"no": "event"}"#),
        StreamLine::Raw(_)
    ));
    assert!(matches!(
        StreamLine::decode(r#"{"snapshot": 3}"#),
        StreamLine::Raw(_)
    ));
    assert!(matches!(
        StreamLine::decode(r#"{"snapshot": {}}"#),
        StreamLine::Snapshot(_)
    ));
}

#[test]
fn the_lobby_client_forms_its_queries_and_bodies() {
    let server = FakeServer::start(|request, stream| match request.path.split('?').next() {
        Some("/sessions") => respond(stream, 200, &fixture("lobby-sessions.json")),
        Some("/session") => respond(stream, 200, r#"{"task": "a b/c", "live": false}"#),
        Some("/history") => respond(
            stream,
            200,
            r#"{"ok": true, "task": "a b/c", "source": "log", "size": 10,
            "from": 0, "to": 10, "older": false, "newer": false,
            "lines": [{"offset": 0, "bytes": 10, "line": {"event": "start"}}]}"#,
        ),
        Some("/start") => respond(
            stream,
            200,
            r#"{"ok": true, "task": "task-2", "pid": 77, "log": "/l"}"#,
        ),
        _ => respond(
            stream,
            409,
            r#"{"ok": false, "error": "a brain is live: task-2"}"#,
        ),
    });
    let lobby = LobbyClient::new(LobbyEndpoint::for_tests(
        server.port,
        live_pid() as i32,
        TOKEN,
    ));
    assert_eq!(lobby.sessions().expect("an index").sessions.len(), 3);
    assert_eq!(lobby.session("a b/c").expect("a record").task, "a b/c");
    let page = lobby
        .history(
            "a b/c",
            HistorySource::Log,
            HistoryCursor::Before(40960),
            Some(50),
        )
        .expect("a page");
    assert_eq!(
        page.lines[0].line.as_ref().and_then(|l| l.get("event")),
        Some(&Value::from("start"))
    );
    let request = StartRequest {
        thought: "a thought".into(),
        project: Some("p".into()),
        ..StartRequest::default()
    };
    let launched = lobby.start(&request).expect("launched");
    assert_eq!(
        (launched.task.as_deref(), launched.pid),
        (Some("task-2"), Some(77))
    );
    let error = lobby.resume("task-1").expect_err("refused");
    assert_eq!(
        error,
        BrainError::Refused {
            status: 409,
            error: "a brain is live: task-2".into()
        }
    );
    let requests = server.requests();
    let paths: Vec<&str> = requests.iter().map(|r| r.path.as_str()).collect();
    assert_eq!(paths[1], "/session?task=a%20b%2Fc");
    assert_eq!(
        paths[2],
        "/history?task=a%20b%2Fc&source=log&before=40960&limit=50"
    );
    let start: Value = serde_json::from_slice(&requests[3].body).expect("json");
    assert_eq!(start, json!({ "thought": "a thought", "project": "p" }));
    let resume: Value = serde_json::from_slice(&requests[4].body).expect("json");
    assert_eq!(resume, json!({ "task": "task-1" }));
    assert!(
        requests
            .iter()
            .all(|r| r.header("authorization") == Some(format!("Bearer {TOKEN}")))
    );
}

/// The new routes' error strings and `Debug` output: each route with nothing listening, then
/// refused by a server that answers every request with `401`; and the effects that carry them.
fn new_route_texts(client: &ConsoleClient, lobby: &LobbyClient) -> Vec<String> {
    use crate::lobby::LobbyEffect;
    use crate::reads::{DocumentKey, DocumentState};
    let mut texts = Vec::new();
    let mut errors = |results: Vec<Result<(), BrainError>>| {
        for error in results.into_iter().filter_map(Result::err) {
            texts.extend([error.to_string(), format!("{error:?}")]);
        }
    };
    let routes = |client: &ConsoleClient, lobby: &LobbyClient| {
        vec![
            client.file("task/t", "a.md").map(drop),
            client
                .history(HistorySource::Log, HistoryCursor::Newest, None)
                .map(drop),
            lobby.file("t", "task/t", "a.md").map(drop),
            lobby.memory("protean").map(drop),
            lobby.projects().map(drop),
            lobby.land("t").map(drop),
        ]
    };
    errors(routes(client, lobby));
    let server = FakeServer::json(401, r#"{"ok": false, "error": "unauthorized"}"#);
    let refusing = self::client(server.port);
    let refusing_lobby = LobbyClient::new(LobbyEndpoint::for_tests(
        server.port,
        live_pid() as i32,
        TOKEN,
    ));
    let refused = routes(&refusing, &refusing_lobby);
    assert!(
        refused
            .iter()
            .all(|r| matches!(r, Err(BrainError::Refused { status: 401, .. })))
    );
    errors(refused);
    assert!(
        server.requests().iter().all(token_only_in_the_header),
        "every new route sends the token in the header"
    );
    let key = DocumentKey {
        task: "t".into(),
        branch: "task/t".into(),
        path: "a.md".into(),
        tip: "1".into(),
    };
    let effects = [
        format!(
            "{:?}",
            crate::session::Effect::FetchDocument {
                endpoint: client.endpoint().clone(),
                key: key.clone(),
                generation: Default::default(),
            }
        ),
        format!(
            "{:?}",
            crate::session::Effect::FetchHistory {
                endpoint: client.endpoint().clone(),
                ticket: Default::default(),
                source: HistorySource::Transcript,
                cursor: HistoryCursor::Newest,
                limit: None,
            }
        ),
        format!(
            "{:?}",
            LobbyEffect::Land {
                id: crate::controls::PressId(1),
                task: "t".into()
            }
        ),
        format!("{:?}", DocumentState::Failed("x".into())),
    ];
    texts.extend(effects);
    texts
}

/// The token is in the `Authorization` header and nowhere else, and the request went to
/// `127.0.0.1`.
fn token_only_in_the_header(request: &crate::test_support::Request) -> bool {
    let bearer = format!("Bearer {TOKEN}");
    request.header("authorization").as_deref() == Some(bearer.as_str())
        && !request.head.replace(&bearer, "").contains(TOKEN)
        && !String::from_utf8_lossy(&request.body).contains(TOKEN)
        && request
            .header("host")
            .is_some_and(|host| host.starts_with("127.0.0.1:"))
}

/// Writes one answer with these bytes as its body.
fn respond_bytes(stream: &mut std::net::TcpStream, status: u16, body: &[u8]) {
    let head = format!(
        "HTTP/1.0 {status} X\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

#[test]
fn a_query_value_keeps_only_the_unreserved_characters() {
    assert_eq!(
        query_value("notes/a b&c#d é.md"),
        "notes%2Fa%20b%26c%23d%20%C3%A9.md"
    );
    assert_eq!(query_value("A-z_0.9~"), "A-z_0.9~");
    assert_eq!(query_value("x=1?y+z%"), "x%3D1%3Fy%2Bz%25");
}

/// The bytes of a document that is not UTF-8.
const BYTES: [u8; 6] = [0x25, 0x50, 0x44, 0x46, 0xFF, 0x00];

#[test]
fn the_console_file_route_sends_its_query_and_reads_the_bytes() {
    let server = FakeServer::start(|request, stream| {
        if request.path.contains("big.pdf") {
            respond(
                stream,
                413,
                r#"{"ok": false, "error": "big.pdf is over the 25165824-byte bound"}"#,
            );
        } else if request.path.contains("missing") {
            respond(stream, 404, r#"{"ok": false, "error": "not found"}"#);
        } else {
            respond_bytes(stream, 200, &BYTES);
        }
    });
    let client = client(server.port);
    let bytes = client
        .file("task/task-1", "notes/a b&c#d é.md")
        .expect("the bytes");
    assert_eq!(bytes, BYTES);
    assert_eq!(
        client.file("task/task-1", "big.pdf"),
        Err(BrainError::Refused {
            status: 413,
            error: "big.pdf is over the 25165824-byte bound".into()
        })
    );
    assert_eq!(
        client.file("task/task-1", "missing.md"),
        Err(BrainError::Refused {
            status: 404,
            error: "not found".into()
        })
    );
    let requests = server.requests();
    assert_eq!(
        requests[0].head.lines().next(),
        Some("GET /file?branch=task%2Ftask-1&path=notes%2Fa%20b%26c%23d%20%C3%A9.md HTTP/1.1")
    );
    assert!(requests.iter().all(token_only_in_the_header));
}

#[test]
fn the_console_history_route_sends_its_cursor_and_reads_a_page() {
    let server = FakeServer::start(|request, stream| {
        if request.path.contains("before=") {
            respond(
                stream,
                409,
                r#"{"ok": false, "error": "offset 999 is past the end of log (10 bytes)"}"#,
            );
        } else {
            respond(
                stream,
                200,
                r#"{"ok": true, "task": "task-1", "source": "transcript", "size": 40,
                "from": 10, "to": 40, "older": true, "newer": false,
                "lines": [{"offset": 10, "bytes": 30, "omitted": "over_line_bound"}]}"#,
            );
        }
    });
    let client = client(server.port);
    let page = client
        .history(HistorySource::Transcript, HistoryCursor::After(10), Some(5))
        .expect("a page");
    assert_eq!(
        (page.source.as_str(), page.from, page.older),
        ("transcript", 10, true)
    );
    assert_eq!(page.lines[0].omitted.as_deref(), Some("over_line_bound"));
    assert_eq!(
        client.history(HistorySource::Log, HistoryCursor::Before(999), None),
        Err(BrainError::Refused {
            status: 409,
            error: "offset 999 is past the end of log (10 bytes)".into()
        })
    );
    let requests = server.requests();
    let lines: Vec<&str> = requests
        .iter()
        .filter_map(|r| r.head.lines().next())
        .collect();
    assert_eq!(
        lines,
        [
            "GET /history?source=transcript&after=10&limit=5 HTTP/1.1",
            "GET /history?source=log&before=999 HTTP/1.1"
        ]
    );
    assert!(requests.iter().all(token_only_in_the_header));
}

#[test]
fn the_lobby_routes_send_their_queries_and_read_their_answers() {
    let server = FakeServer::start(|request, stream| {
        let path = request.path.as_str();
        match path.split('?').next() {
            Some("/file") if path.contains("gone") => {
                respond(stream, 404, r#"{"ok": false, "error": "no session gone"}"#)
            }
            Some("/file") => respond_bytes(stream, 200, &BYTES),
            Some("/memory") if path.contains("%2F") => respond(
                stream,
                400,
                r#"{"ok": false, "error": "project must be one path component"}"#,
            ),
            Some("/memory") => respond(
                stream,
                200,
                r#"{"project": "protean", "sessions": [
                    {"session": "task-0", "when": "2026-11-08T10:00:00+00:00", "event": "park",
                     "hold": "question", "thought": "t", "standing": "s", "open": ["o"],
                     "decided": [], "delivered": "**Delivered.** x", "tick": 4, "cost_usd": 1.5},
                    {"session": "task-old", "event": "rest", "open": "not a list"}]}"#,
            ),
            Some("/projects") => respond(
                stream,
                200,
                r#"{"projects": [{"name": "protean", "repo": "/r/protean", "sessions": 2}]}"#,
            ),
            Some("/land") => {
                let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
                match body["task"].as_str() {
                    Some("task-1") => respond(
                        stream,
                        200,
                        r#"{"landed": {"branch": "protean/task-1", "tip": "abc1234",
                            "repo": "/r/protean", "when": "2026-11-09T10:00:00+00:00"}}"#,
                    ),
                    Some("task-2") => respond(stream, 200, r#"{"ok": true}"#),
                    _ => respond(
                        stream,
                        409,
                        r#"{"ok": false, "error": "session task-3 is already landed at abc1234"}"#,
                    ),
                }
            }
            _ => respond(stream, 404, r#"{"ok": false, "error": "no such endpoint"}"#),
        }
    });
    let lobby = LobbyClient::new(LobbyEndpoint::for_tests(
        server.port,
        live_pid() as i32,
        TOKEN,
    ));
    assert_eq!(
        lobby.file("task 1", "task/task 1", "a#b.md"),
        Ok(BYTES.to_vec())
    );
    assert_eq!(
        lobby.file("gone", "task/gone", "a.md"),
        Err(BrainError::Refused {
            status: 404,
            error: "no session gone".into()
        })
    );
    let memory = lobby.memory("protean").expect("memory");
    assert_eq!(memory.project, "protean");
    assert_eq!(memory.sessions[0].hold.as_deref(), Some("question"));
    assert_eq!(memory.sessions[0].cost_usd, Some(1.5));
    assert_eq!(
        memory.sessions[1].tick, None,
        "an older line reads leniently"
    );
    assert!(memory.sessions[1].open.is_empty());
    assert_eq!(
        lobby.memory("a/b"),
        Err(BrainError::Refused {
            status: 400,
            error: "project must be one path component".into()
        })
    );
    let projects = lobby.projects().expect("projects");
    assert_eq!(
        (
            projects.projects[0].name.as_str(),
            projects.projects[0].sessions
        ),
        ("protean", 2)
    );
    let landed = lobby.land("task-1").expect("landed").expect("a landing");
    assert_eq!(
        (landed.branch.as_str(), landed.tip.as_str()),
        ("protean/task-1", "abc1234")
    );
    assert_eq!(lobby.land("task-2"), Ok(None), "a 200 is a landing");
    assert_eq!(
        lobby.land("task-3"),
        Err(BrainError::Refused {
            status: 409,
            error: "session task-3 is already landed at abc1234".into()
        })
    );
    let requests = server.requests();
    let lines: Vec<&str> = requests
        .iter()
        .filter_map(|r| r.head.lines().next())
        .collect();
    assert_eq!(
        lines[..5],
        [
            "GET /file?task=task%201&branch=task%2Ftask%201&path=a%23b.md HTTP/1.1",
            "GET /file?task=gone&branch=task%2Fgone&path=a.md HTTP/1.1",
            "GET /memory?project=protean HTTP/1.1",
            "GET /memory?project=a%2Fb HTTP/1.1",
            "GET /projects HTTP/1.1",
        ]
    );
    let lands: Vec<Value> = requests
        .iter()
        .filter(|r| r.method == "POST")
        .map(|r| {
            assert_eq!(
                (r.path.as_str(), r.header("content-type").as_deref()),
                ("/land", Some("application/json"))
            );
            serde_json::from_slice(&r.body).expect("json")
        })
        .collect();
    assert_eq!(
        lands,
        [
            json!({ "task": "task-1" }),
            json!({ "task": "task-2" }),
            json!({ "task": "task-3" })
        ]
    );
    assert!(requests.iter().all(token_only_in_the_header));
}

#[test]
fn a_projects_refusal_carries_the_lobbys_words() {
    let server = FakeServer::json(
        500,
        r#"{"ok": false, "error": "operator profile: no projects"}"#,
    );
    let lobby = LobbyClient::new(LobbyEndpoint::for_tests(
        server.port,
        live_pid() as i32,
        TOKEN,
    ));
    assert_eq!(
        lobby.projects(),
        Err(BrainError::Refused {
            status: 500,
            error: "operator profile: no projects".into()
        })
    );
}

#[test]
fn the_chat_routes_send_their_method_path_body_and_header_and_map_each_answer() {
    let server = FakeServer::start(|request, stream| {
        if request.method == "GET" {
            return respond(stream, 200, &fixture("chat-log.json"));
        }
        let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
        match body["text"].as_str().unwrap_or_default() {
            "Why u-3?" => respond(
                stream,
                200,
                r#"{"reply": "It waits on a choice.", "think": "Ask me before u-3.",
                    "cost_usd": 0.04, "chat_usd": 0.68, "chat_max_usd": 3.0}"#,
            ),
            "" => respond(
                stream,
                400,
                r#"{"ok": false, "error": "text must be a non-empty string"}"#,
            ),
            "gone" => respond(stream, 404, r#"{"ok": false, "error": "no session gone"}"#),
            "twice" => respond(
                stream,
                409,
                r#"{"ok": false, "error": "a chat is in flight"}"#,
            ),
            _ => respond(
                stream,
                502,
                r#"{"ok": false, "error": "chat seat: timed_out"}"#,
            ),
        }
    });
    let lobby = LobbyClient::new(LobbyEndpoint::for_tests(
        server.port,
        live_pid() as i32,
        TOKEN,
    ));
    let answer = lobby.chat("task 1", "Why u-3?").expect("a 200");
    assert_eq!(answer.reply, "It waits on a choice.");
    assert_eq!(answer.think.as_deref(), Some("Ask me before u-3."));
    assert_eq!(
        (answer.cost_usd, answer.chat_usd, answer.chat_max_usd),
        (Some(0.04), 0.68, Some(3.0))
    );
    let refused = |status: u16, error: &str| {
        Err(BrainError::Refused {
            status,
            error: error.into(),
        })
    };
    assert_eq!(
        lobby.chat("task 1", ""),
        refused(400, "text must be a non-empty string")
    );
    assert_eq!(lobby.chat("gone", "gone"), refused(404, "no session gone"));
    assert_eq!(
        lobby.chat("task 1", "twice"),
        refused(409, "a chat is in flight")
    );
    assert_eq!(
        lobby.chat("task 1", "slow"),
        refused(502, "chat seat: timed_out")
    );
    let log = lobby.fetch_chat(&ChatKey::main("task 1")).expect("the log");
    assert_eq!(log.turns.len(), 8);
    assert_eq!(log.chat_usd, 0.64);
    let requests = server.requests();
    let posts: Vec<Value> = requests
        .iter()
        .filter(|r| r.method == "POST")
        .map(|r| {
            assert_eq!(
                (r.path.as_str(), r.header("content-type").as_deref()),
                ("/chat", Some("application/json"))
            );
            serde_json::from_slice(&r.body).expect("json")
        })
        .collect();
    assert_eq!(
        posts,
        [
            json!({ "task": "task 1", "text": "Why u-3?" }),
            json!({ "task": "task 1", "text": "" }),
            json!({ "task": "gone", "text": "gone" }),
            json!({ "task": "task 1", "text": "twice" }),
            json!({ "task": "task 1", "text": "slow" }),
        ]
    );
    let get = requests.iter().find(|r| r.method == "GET").expect("a GET");
    assert_eq!(
        get.head.lines().next(),
        Some("GET /chat?task=task%201 HTTP/1.1")
    );
    assert!(requests.iter().all(token_only_in_the_header));
}

#[test]
fn the_chat_routes_keep_the_token_out_of_every_error() {
    let mut texts = Vec::new();
    let closed = LobbyClient::new(LobbyEndpoint::for_tests(
        closed_port(),
        live_pid() as i32,
        TOKEN,
    ));
    let server = FakeServer::json(401, r#"{"ok": false, "error": "unauthorized"}"#);
    let refusing = LobbyClient::new(LobbyEndpoint::for_tests(
        server.port,
        live_pid() as i32,
        TOKEN,
    ));
    for lobby in [&closed, &refusing] {
        let chat = lobby.chat("t", "a question").map(drop);
        let fetch = lobby.fetch_chat(&ChatKey::main("t")).map(drop);
        for error in [chat, fetch].into_iter().filter_map(Result::err) {
            texts.extend([error.to_string(), format!("{error:?}")]);
        }
    }
    assert!(matches!(
        refusing.fetch_chat(&ChatKey::main("t")),
        Err(BrainError::Refused { status: 401, .. })
    ));
    // A 200 whose body is not the contract's object.
    let junk = FakeServer::json(200, "[1, 2]");
    let lobby = LobbyClient::new(LobbyEndpoint::for_tests(
        junk.port,
        live_pid() as i32,
        TOKEN,
    ));
    let error = lobby.chat("t", "x").expect_err("not an object");
    assert!(matches!(error, BrainError::Malformed(_)), "{error:?}");
    texts.extend([error.to_string(), format!("{error:?}")]);
    texts.push(format!(
        "{:?}",
        crate::lobby::LobbyEffect::Chat {
            id: crate::controls::PressId(1),
            key: ChatKey::main("t"),
            text: "a question".into(),
            files: Vec::new(),
        }
    ));
    assert!(server.requests().iter().all(token_only_in_the_header));
    for text in texts {
        assert!(!text.contains(TOKEN), "the token leaked: {text}");
        assert!(!text.contains("SECRET"), "the token leaked: {text}");
    }
}
