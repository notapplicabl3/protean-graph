use super::*;
use crate::chat_key::ChatKey;
use crate::controls::{Press, PressOutcome};
use crate::lobby::LobbyPhase;
use crate::session::{EventItem, Phase, PressStep};
use crate::test_support::{
    FakeServer, Request, dead_pid, fixture, live_pid, respond, stream_head, temp_root,
    write_console, write_lobby,
};
use crate::wire::StartRequest;
use std::io::Write;
use std::net::TcpStream;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;

const TOKEN: &str = "tok-SECRET-4242";

fn snapshot_json(tick: i64) -> String {
    serde_json::json!({ "task": "task-1", "live": true, "tick": tick, "mode": "auto", "paused": false }).to_string()
}

/// A console that streams one snapshot and holds the stream open until `release` is dropped or
/// sent. `/snapshot` answers tick 2; every operation answers `ops`.
fn console(ops: (u16, &'static str)) -> (FakeServer, mpsc::Sender<()>) {
    let (release, held) = mpsc::channel::<()>();
    let held = Mutex::new(held);
    let server =
        FakeServer::start(move |request: &Request, stream: &mut TcpStream| {
            match request.path.as_str() {
                "/stream" => {
                    stream_head(stream);
                    let _ = writeln!(stream, r#"{{"snapshot": {}}}"#, snapshot_json(1));
                    let _ = stream.flush();
                    let _ = held
                        .lock()
                        .expect("lock")
                        .recv_timeout(Duration::from_secs(10));
                    let _ = writeln!(stream, r#"{{"ts": "t", "event": "think", "text": "late"}}"#);
                }
                "/snapshot" => respond(stream, 200, &snapshot_json(2)),
                _ => respond(stream, ops.0, ops.1),
            }
        });
    (server, release)
}

fn pump_until(driver: &mut Driver, session: &mut Session, done: impl Fn(&Session) -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        driver.pump(session);
        if done(session) {
            return true;
        }
        thread::sleep(Duration::from_millis(5));
    }
    false
}

/// A session attached through the driver to a fake console under `dir`.
fn attach(dir: &Path, port: u16) -> (Driver, Session, Arc<AtomicUsize>) {
    write_console(dir, "task-1", "127.0.0.1", port, live_pid(), TOKEN);
    let root = BrainRoot::at(dir);
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = wakes.clone();
    let mut driver = Driver::new(
        root.clone(),
        Box::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        }),
    );
    let (mut session, effects) = Session::new(&root);
    driver.run(effects);
    assert!(
        pump_until(&mut driver, &mut session, |s| matches!(
            s.phase(),
            Phase::Attached { .. }
        )),
        "attach"
    );
    (driver, session, wakes)
}

fn posts(server: &FakeServer) -> Vec<String> {
    server
        .requests()
        .iter()
        .filter(|r| r.method == "POST")
        .map(|r| r.path.clone())
        .collect()
}

#[test]
fn stop_without_a_confirmation_sends_nothing() {
    let (server, _release) = console((200, r#"{"ok": true, "event": {"event": "stop"}}"#));
    let (mut driver, mut session, wakes) = attach(&temp_root("stop-unconfirmed"), server.port);
    assert!(
        wakes.load(Ordering::SeqCst) > 0,
        "each queued event wakes the app"
    );
    let PressStep::Confirm(confirmation) = session.press(Press::Stop) else {
        panic!("stop asks first")
    };
    assert_eq!(confirmation.confirm_label, "Stop");
    session.cancel_confirmation();
    thread::sleep(Duration::from_millis(200));
    driver.pump(&mut session);
    assert_eq!(
        posts(&server),
        Vec::<String>::new(),
        "a fake server counts zero operations"
    );
    // The cancelled confirmation can no longer send.
    assert!(matches!(
        session.confirm(confirmation),
        PressStep::NotSent(_)
    ));
    thread::sleep(Duration::from_millis(100));
    assert_eq!(posts(&server).len(), 0);
}

#[test]
fn stop_with_a_confirmation_sends_one_post_stop() {
    let (server, _release) = console((
        200,
        r#"{"ok": true, "event": {"ts": "t", "event": "stop", "actor": "console"}}"#,
    ));
    let (mut driver, mut session, _) = attach(&temp_root("stop-confirmed"), server.port);
    let PressStep::Confirm(confirmation) = session.press(Press::Stop) else {
        panic!("stop asks first")
    };
    let PressStep::Sent { id, effects } = session.confirm(confirmation) else {
        panic!("the confirmed stop goes")
    };
    driver.run(effects);
    assert!(pump_until(&mut driver, &mut session, |s| s
        .last_answer()
        .is_some_and(|a| a.id == id)));
    let answered = session.last_answer().expect("the answer");
    assert!(
        matches!(&answered.outcome, PressOutcome::Landed(event) if event.event == "stop"),
        "{answered:?}"
    );
    assert_eq!(posts(&server), vec!["/stop".to_string()]);
    let stop = server
        .requests()
        .into_iter()
        .find(|r| r.path == "/stop")
        .expect("the stop request");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&stop.body).expect("json"),
        serde_json::json!({})
    );
}

#[test]
fn a_4xx_leaves_the_snapshot_unchanged_and_surfaces_the_brains_error_text() {
    let (server, _release) = console((409, r#"{"ok": false, "error": "already paused"}"#));
    let (mut driver, mut session, _) = attach(&temp_root("refused"), server.port);
    let before = session.snapshot().cloned().expect("the first snapshot");
    let PressStep::Sent { effects, .. } = session.press(Press::Pause) else {
        panic!("pause goes")
    };
    driver.run(effects);
    assert!(pump_until(&mut driver, &mut session, |s| s
        .last_answer()
        .is_some()));
    assert_eq!(
        session.last_answer().map(|a| &a.outcome),
        Some(&PressOutcome::Refused("already paused".into()))
    );
    assert_eq!(session.snapshot(), Some(&before));
    assert_eq!(posts(&server), vec!["/pause".to_string()]);
    assert!(
        server.requests().iter().all(|r| r.path != "/snapshot"),
        "a refusal asks for no snapshot"
    );
}

#[test]
fn the_driver_follows_a_run_to_its_end_and_keeps_the_last_snapshot() {
    let (server, release) = console((200, r#"{"ok": true, "event": {"event": "pause"}}"#));
    let dir = temp_root("run-end");
    let (mut driver, mut session, _) = attach(&dir, server.port);
    assert_eq!(session.snapshot().map(|s| s.tick), Some(1));
    // The brain exits: its pid is gone, then the stream sends one more line and closes.
    write_console(&dir, "task-1", "127.0.0.1", server.port, dead_pid(), TOKEN);
    release.send(()).expect("the stream waits");
    assert!(
        pump_until(&mut driver, &mut session, |s| matches!(
            s.phase(),
            Phase::Ended { .. }
        )),
        "{:?}",
        session.phase()
    );
    let kinds: Vec<&str> = session
        .events()
        .iter()
        .map(|e| match e {
            EventItem::Event(_) => "event",
            EventItem::Raw(_) => "raw",
            EventItem::Gap(_) => "gap",
            EventItem::Ended(_) => "ended",
        })
        .collect();
    assert_eq!(kinds, ["event", "ended"]);
    assert!(session.snapshot().is_some(), "the last snapshot stays");
}

#[test]
fn the_lobby_driver_reports_the_index_and_the_lobbys_absence() {
    let server = FakeServer::start(|request, stream| match request.path.as_str() {
        "/sessions" => respond(stream, 200, &fixture("lobby-sessions.json")),
        "/start" => respond(
            stream,
            200,
            r#"{"ok": true, "task": "task-9", "pid": 9, "log": "/l"}"#,
        ),
        _ => respond(stream, 404, r#"{"ok": false, "error": "no such endpoint"}"#),
    });
    let dir = temp_root("lobby-driver");
    write_lobby(&dir, "127.0.0.1", server.port, live_pid(), TOKEN);
    let timing = LobbyTiming {
        poll: Duration::from_millis(20),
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
    assert_eq!(lobby.index().map(|i| i.sessions.len()), Some(3));
    // A live session refuses a start before anything is sent.
    let request = StartRequest {
        thought: "t".into(),
        ..StartRequest::default()
    };
    assert!(
        matches!(lobby.start(request), crate::lobby::LobbyStep::NotSent(why) if why.contains("a brain is live"))
    );
    std::fs::remove_file(dir.join("state/lobby.json")).expect("remove lobby.json");
    let deadline = Instant::now() + Duration::from_secs(5);
    while lobby.phase() == &LobbyPhase::Attached && Instant::now() < deadline {
        driver.pump(&mut lobby);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        lobby.phase(),
        &LobbyPhase::Absent("no lobby.json: run protean lobby".into())
    );
    driver.stop();
    assert!(
        server
            .requests()
            .iter()
            .all(|r| r.header("authorization") == Some(format!("Bearer {TOKEN}")))
    );
}

/// A console that streams one snapshot (listing `history`, with one artifacts row) and serves
/// `/file` and `/history`.
fn reading_console() -> (FakeServer, mpsc::Sender<()>) {
    let (release, held) = mpsc::channel::<()>();
    let held = Mutex::new(held);
    let server = FakeServer::start(move |request: &Request, stream: &mut TcpStream| {
        let path = request.path.as_str();
        if path == "/stream" {
            stream_head(stream);
            let snapshot = serde_json::json!({ "snapshot": {
                "task": "task-1", "live": true, "capabilities": ["history"],
                "artifacts": { "base": "b0", "branches": [
                    { "branch": "task/task-1", "tip": "t1", "paths": ["notes.md"] } ] } } });
            let _ = writeln!(stream, "{snapshot}");
            let _ = stream.flush();
            let _ = held
                .lock()
                .expect("lock")
                .recv_timeout(Duration::from_secs(10));
        } else if path.starts_with("/file?") {
            respond(stream, 200, "# notes\n");
        } else if path.starts_with("/history?") {
            respond(
                stream,
                200,
                r#"{"ok": true, "task": "task-1", "source": "log", "size": 0}"#,
            );
        } else {
            respond(stream, 404, r#"{"ok": false, "error": "no such endpoint"}"#);
        }
    });
    (server, release)
}

#[test]
fn the_driver_fetches_a_document_and_a_page_on_background_threads() {
    let (server, _release) = reading_console();
    let (mut driver, mut session, _) = attach(&temp_root("reads"), server.port);
    let row = session
        .snapshot()
        .and_then(|s| s.artifacts.as_ref())
        .map(|a| a.documents())
        .and_then(|d| d.into_iter().next())
        .expect("one artifacts row");
    let effects = session.request_document(&row);
    driver.run(effects);
    let effects = session.request_history(
        crate::models::HistorySource::Log,
        crate::models::HistoryCursor::Newest,
        None,
    );
    driver.run(effects);
    assert!(pump_until(&mut driver, &mut session, |s| {
        matches!(s.document(&row), DocumentState::Ready(_))
            && s.history_page(crate::models::HistorySource::Log).is_some()
    }));
    assert!(matches!(session.document(&row), DocumentState::Ready(b) if &b[..] == b"# notes\n"));
    // Kept for the tip: a second request sends nothing.
    assert!(session.request_document(&row).is_empty());
    // Two threads: the order of the two requests is free.
    let mut reads: Vec<String> = server
        .requests()
        .iter()
        .filter(|r| r.path.starts_with("/file") || r.path.starts_with("/history"))
        .map(|r| r.path.clone())
        .collect();
    reads.sort();
    assert_eq!(
        reads,
        [
            "/file?branch=task%2Ftask-1&path=notes.md",
            "/history?source=log"
        ]
    );
}

/// A lobby that lists `capabilities`, serves one ended session's record with accepted work, and
/// lands it.
fn landing_lobby(capabilities: &'static [&'static str]) -> FakeServer {
    FakeServer::start(
        move |request, stream| match request.path.split('?').next() {
            Some("/sessions") => respond(
                stream,
                200,
                &serde_json::json!({ "current": "task-1", "capabilities": capabilities,
                "sessions": [{ "task": "task-1", "live": false }] })
                .to_string(),
            ),
            Some("/session") => respond(
                stream,
                200,
                r#"{"task": "task-1", "live": false, "project": "protean", "accepted": "abc1234def"}"#,
            ),
            Some("/land") => respond(
                stream,
                200,
                r#"{"landed": {"branch": "protean/task-1", "tip": "abc1234def", "repo": "/r", "when": "w"}}"#,
            ),
            _ => respond(
                stream,
                200,
                r#"{"project": "protean", "sessions": [], "projects": []}"#,
            ),
        },
    )
}

fn attached_lobby(server: &FakeServer, name: &str) -> (LobbyDriver, Lobby) {
    let dir = temp_root(name);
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
    let effects = lobby.open_record("task-1");
    driver.run(effects);
    let deadline = Instant::now() + Duration::from_secs(5);
    while lobby.record("task-1").is_none() && Instant::now() < deadline {
        driver.pump(&mut lobby);
        thread::sleep(Duration::from_millis(5));
    }
    (driver, lobby)
}

fn lobby_posts(server: &FakeServer) -> Vec<String> {
    server
        .requests()
        .iter()
        .filter(|r| r.method == "POST")
        .map(|r| r.path.clone())
        .collect()
}

#[test]
fn land_through_the_driver_posts_only_after_the_confirm_step() {
    use crate::lobby::{LandStep, LobbyStep};
    let server = landing_lobby(&["land"]);
    let (mut driver, mut lobby) = attached_lobby(&server, "land-confirm");
    let LandStep::Confirm(confirmation) = lobby.land("task-1") else {
        panic!("a land asks first: {:?}", lobby.land_refusal("task-1"))
    };
    thread::sleep(Duration::from_millis(100));
    driver.pump(&mut lobby);
    assert_eq!(
        lobby_posts(&server),
        Vec::<String>::new(),
        "the press sent nothing"
    );
    let LobbyStep::Sent { effects, .. } = lobby.confirm_land(confirmation) else {
        panic!("the confirmed land goes")
    };
    driver.run(effects);
    let deadline = Instant::now() + Duration::from_secs(5);
    while lobby.land_outcome("task-1").is_none() && Instant::now() < deadline {
        driver.pump(&mut lobby);
        thread::sleep(Duration::from_millis(5));
    }
    assert!(matches!(
        lobby.land_outcome("task-1"),
        Some(crate::lobby::LandOutcome::Landed(Some(l))) if l.tip == "abc1234def"
    ));
    assert_eq!(lobby_posts(&server), ["/land"]);
    driver.stop();
}

#[test]
fn a_lobby_without_the_capabilities_is_never_asked() {
    let server = landing_lobby(&[]);
    let (mut driver, mut lobby) = attached_lobby(&server, "no-capabilities");
    let mut effects = lobby.fetch_memory("protean");
    effects.extend(lobby.fetch_projects());
    effects.extend(lobby.request_history(
        "task-1",
        crate::models::HistorySource::Transcript,
        crate::models::HistoryCursor::Newest,
        None,
    ));
    assert!(effects.is_empty());
    assert!(
        matches!(lobby.land("task-1"), crate::lobby::LandStep::NotSent(why) if why == "this lobby cannot land")
    );
    driver.run(effects);
    thread::sleep(Duration::from_millis(100));
    driver.pump(&mut lobby);
    let asked: Vec<String> = server
        .requests()
        .iter()
        .map(|r| r.path.split('?').next().unwrap_or("").to_string())
        .filter(|p| p != "/sessions" && p != "/session")
        .collect();
    assert_eq!(
        asked,
        Vec::<String>::new(),
        "no memory, projects, history or land request"
    );
    driver.stop();
}

/// A lobby that lists `capabilities` and answers the chat routes: a reply to each question, and
/// the transcript fixture.
fn chat_lobby(capabilities: &'static [&'static str]) -> FakeServer {
    FakeServer::start(
        move |request, stream| match request.path.split('?').next() {
            Some("/sessions") => respond(
                stream,
                200,
                &serde_json::json!({ "current": "task-1", "capabilities": capabilities,
                "sessions": [{ "task": "task-1", "live": false }] })
                .to_string(),
            ),
            Some("/chat") if request.method == "POST" => respond(
                stream,
                200,
                r#"{"reply": "It waits on a choice.", "think": null, "cost_usd": 0.04,
                    "chat_usd": 0.68, "chat_max_usd": 3.0}"#,
            ),
            Some("/chat") => respond(stream, 200, &fixture("chat-log.json")),
            _ => respond(stream, 200, r#"{"task": "task-1", "live": false}"#),
        },
    )
}

#[test]
fn a_chat_through_the_driver_posts_once_then_reads_the_transcript() {
    use crate::lobby::{ChatOutcome, ChatPhase, LobbyStep};
    let server = chat_lobby(&["chat"]);
    let (mut driver, mut lobby) = attached_lobby(&server, "chat-driver");
    let effects = lobby.open_chat(&ChatKey::main("task-1"));
    driver.run(effects);
    let LobbyStep::Sent { effects, .. } = lobby.chat(&ChatKey::main("task-1"), "Why u-3?", 0.0)
    else {
        panic!(
            "the chat goes: {:?}",
            lobby.chat_refusal(&ChatKey::main("task-1"), "Why u-3?")
        )
    };
    driver.run(effects);
    let read = |lobby: &Lobby| {
        lobby.chat_state(&ChatKey::main("task-1")).is_some_and(|c| {
            matches!(c.last_outcome(), Some((_, ChatOutcome::Answered(_))))
                && c.phase() == &ChatPhase::Idle
                && !c.is_reading()
        })
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while !read(&lobby) && Instant::now() < deadline {
        driver.pump(&mut lobby);
        thread::sleep(Duration::from_millis(5));
    }
    assert!(read(&lobby), "the answer, then the transcript read again");
    assert_eq!(
        lobby
            .chat_state(&ChatKey::main("task-1"))
            .and_then(|c| c.log())
            .map(|l| l.turns.len()),
        Some(8)
    );
    assert_eq!(lobby_posts(&server), ["/chat"], "one question, one POST");
    let reads = server
        .requests()
        .iter()
        .filter(|r| r.method == "GET" && r.path.starts_with("/chat?task=task-1"))
        .count();
    assert_eq!(
        reads, 2,
        "a read when the tab opens and one after the answer"
    );
    driver.stop();
}

#[test]
fn a_lobby_without_chat_gets_no_chat_request() {
    use crate::lobby::{ChatRefusal, LobbyStep};
    let server = chat_lobby(&[]);
    let (mut driver, mut lobby) = attached_lobby(&server, "chat-unserved");
    let mut effects = lobby.open_chat(&ChatKey::main("task-1"));
    effects.extend(lobby.follow_chat(&ChatKey::main("task-1")));
    assert!(effects.is_empty(), "no read of the transcript");
    assert_eq!(
        lobby.chat_refusal(&ChatKey::main("task-1"), "Why?"),
        Some(ChatRefusal::NotServed)
    );
    assert!(matches!(
        lobby.chat(&ChatKey::main("task-1"), "Why?", 0.0),
        LobbyStep::NotSent(why) if why == "This brain does not serve chat."
    ));
    assert!(matches!(
        lobby.retry_chat(&ChatKey::main("task-1"), 0.0),
        LobbyStep::NotSent(_)
    ));
    driver.run(effects);
    thread::sleep(Duration::from_millis(100));
    driver.pump(&mut lobby);
    assert!(
        !server
            .requests()
            .iter()
            .any(|r| r.path.starts_with("/chat")),
        "no chat request of either method"
    );
    driver.stop();
}
