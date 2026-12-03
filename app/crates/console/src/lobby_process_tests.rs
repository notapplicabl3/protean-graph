use super::*;
use crate::brain::BrainRoot;
use crate::test_support::{FakeServer, dead_pid, fixture, live_pid, temp_root, write_lobby};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

const TOKEN: &str = "tok-LOBBY-4242";

fn command() -> LobbyCommand {
    LobbyCommand {
        program: PathBuf::from("/repo/.venv/bin/protean"),
        args: vec![
            "--brain".into(),
            "/repo/brain/protean".into(),
            "lobby".into(),
        ],
    }
}

fn no_answer(now: Instant) -> ProcessEvent {
    ProcessEvent::Looked {
        answer: Err("no lobby.json: run protean lobby".to_string()),
        now,
    }
}

fn answer(now: Instant) -> ProcessEvent {
    ProcessEvent::Looked {
        answer: Ok(()),
        now,
    }
}

fn pressed(press: ProcessPress, now: Instant) -> ProcessEvent {
    ProcessEvent::Pressed { press, now }
}

fn spawns(effects: &[ProcessEffect]) -> usize {
    effects
        .iter()
        .filter(|e| matches!(e, ProcessEffect::Spawn { .. }))
        .count()
}

#[test]
fn a_start_when_the_first_lookup_finds_no_lobby_and_the_command_exists() {
    let now = Instant::now();
    let mut process = LobbyProcess::new(Ok(command()));
    let effects = process.apply(no_answer(now));
    assert_eq!(effects, vec![ProcessEffect::Spawn { command: command() }]);
    assert_eq!(
        process.phase(),
        &ProcessPhase::Starting {
            pid: None,
            since: now
        }
    );
    // The spawn answers with the pid, then the lobby answers.
    let effects = process.apply(ProcessEvent::Spawned(SpawnOutcome::Started { pid: 77 }));
    assert_eq!(effects, vec![ProcessEffect::Repoll]);
    assert_eq!(
        process.phase(),
        &ProcessPhase::Starting {
            pid: Some(77),
            since: now
        }
    );
    assert!(process.words().is_some_and(|w| w.contains("pid 77")));
    // A lookup before the lobby is up keeps the start, and starts nothing more.
    assert!(process.apply(no_answer(now)).is_empty());
    assert!(process.apply(answer(now)).is_empty());
    assert_eq!(process.phase(), &ProcessPhase::Serving);
}

#[test]
fn no_start_when_a_lobby_answers_and_none_when_it_goes_away_later() {
    let now = Instant::now();
    let mut process = LobbyProcess::new(Ok(command()));
    assert!(process.apply(answer(now)).is_empty());
    assert_eq!(process.phase(), &ProcessPhase::Serving);
    assert_eq!(
        process.refusal(ProcessPress::Start).as_deref(),
        Some("A lobby answers on this root.")
    );
    // The lobby that answered goes away: the app starts none by itself.
    for _ in 0..3 {
        assert!(process.apply(no_answer(now)).is_empty());
    }
    assert!(matches!(process.phase(), ProcessPhase::Absent(_)));
    assert_eq!(process.refusal(ProcessPress::Start), None);
}

#[test]
fn no_start_when_the_command_file_is_missing_and_the_reason_shows() {
    let now = Instant::now();
    let why =
        "No lobby program at /scratch/.venv/bin/protean. The app starts no lobby on this root.";
    let mut process = LobbyProcess::new(Err(why.to_string()));
    assert!(process.apply(no_answer(now)).is_empty());
    assert!(matches!(process.phase(), ProcessPhase::Absent(_)));
    assert_eq!(process.words().as_deref(), Some(why));
    assert_eq!(process.refusal(ProcessPress::Start).as_deref(), Some(why));
    // A press of Start sends nothing either.
    assert!(process.apply(pressed(ProcessPress::Start, now)).is_empty());
    // With a lobby that answers (a dry root starts its own), Stop can go and Restart cannot.
    process.apply(answer(now));
    assert_eq!(process.refusal(ProcessPress::Stop), None);
    assert_eq!(process.refusal(ProcessPress::Restart).as_deref(), Some(why));
}

#[test]
fn no_second_start_by_the_app_after_the_operators_stop() {
    let now = Instant::now();
    let mut process = LobbyProcess::new(Ok(command()));
    // The one start at launch, and its lobby serves.
    assert_eq!(spawns(&process.apply(no_answer(now))), 1);
    process.apply(ProcessEvent::Spawned(SpawnOutcome::Started { pid: 77 }));
    process.apply(answer(now));
    // Stop needs no confirmation: the press asks for the stop at once.
    assert_eq!(
        process.apply(pressed(ProcessPress::Stop, now)),
        vec![ProcessEffect::Stop]
    );
    assert_eq!(process.phase(), &ProcessPhase::Stopping { restart: false });
    // Lookups during the stop change nothing; the stop's answer ends it.
    assert!(process.apply(answer(now)).is_empty());
    let effects = process.apply(ProcessEvent::Stopped {
        outcome: StopOutcome::Gone { pid: 77 },
        now,
    });
    assert_eq!(effects, vec![ProcessEffect::Repoll]);
    assert!(matches!(process.phase(), ProcessPhase::Absent(_)));
    // No lookup after the Stop starts a lobby.
    for _ in 0..5 {
        assert_eq!(spawns(&process.apply(no_answer(now))), 0);
    }
    // The operator's own Start does.
    assert_eq!(spawns(&process.apply(pressed(ProcessPress::Start, now))), 1);
}

#[test]
fn restart_stops_waits_for_the_lobby_to_go_then_starts() {
    let now = Instant::now();
    let mut process = LobbyProcess::new(Ok(command()));
    process.apply(answer(now));
    assert_eq!(
        process.apply(pressed(ProcessPress::Restart, now)),
        vec![ProcessEffect::Stop]
    );
    assert_eq!(process.phase(), &ProcessPhase::Stopping { restart: true });
    // Every press waits while the stop is on its way.
    for press in ProcessPress::ALL {
        assert!(process.refusal(press).is_some());
        assert!(process.apply(pressed(press, now)).is_empty());
    }
    let later = now + Duration::from_secs(1);
    let effects = process.apply(ProcessEvent::Stopped {
        outcome: StopOutcome::Gone { pid: 70 },
        now: later,
    });
    assert_eq!(effects, vec![ProcessEffect::Spawn { command: command() }]);
    assert_eq!(
        process.phase(),
        &ProcessPhase::Starting {
            pid: None,
            since: later
        }
    );
}

#[test]
fn a_stop_that_sent_no_signal_is_a_failure_in_its_words_and_restart_starts_nothing() {
    let now = Instant::now();
    let mut process = LobbyProcess::new(Ok(command()));
    process.apply(answer(now));
    process.apply(pressed(ProcessPress::Restart, now));
    let words = "The lobby (pid 9) does not answer with its token: refused. No signal went.";
    let effects = process.apply(ProcessEvent::Stopped {
        outcome: StopOutcome::NotSent(words.to_string()),
        now,
    });
    assert_eq!(spawns(&effects), 0);
    assert_eq!(process.phase(), &ProcessPhase::Failed(words.to_string()));
    assert_eq!(process.words().as_deref(), Some(words));
    // The failure stays at a lookup that finds none, and goes when a lobby answers.
    process.apply(no_answer(now));
    assert!(matches!(process.phase(), ProcessPhase::Failed(_)));
    process.apply(answer(now));
    assert_eq!(process.phase(), &ProcessPhase::Serving);
}

#[test]
fn a_start_fails_in_the_os_words_or_the_lobbys_own_and_after_the_timeout() {
    let now = Instant::now();
    // The OS refuses the program.
    let mut process = LobbyProcess::new(Ok(command()));
    process.apply(no_answer(now));
    let refused = "The lobby did not start: Permission denied (os error 13)";
    process.apply(ProcessEvent::Spawned(SpawnOutcome::Failed(refused.into())));
    assert_eq!(process.phase(), &ProcessPhase::Failed(refused.into()));
    // The lobby ends before it answers: its own words.
    let mut process = LobbyProcess::new(Ok(command()));
    process.apply(no_answer(now));
    process.apply(ProcessEvent::Spawned(SpawnOutcome::Started { pid: 5 }));
    let ended = "The lobby ended (exit status: 2): protean: no brain root";
    process.apply(ProcessEvent::Exited {
        pid: 5,
        words: ended.into(),
    });
    assert_eq!(process.phase(), &ProcessPhase::Failed(ended.into()));
    // A lobby that runs and never answers.
    let mut process = LobbyProcess::new(Ok(command()));
    process.apply(no_answer(now));
    process.apply(ProcessEvent::Spawned(SpawnOutcome::Started { pid: 6 }));
    process.apply(no_answer(now + START_TIMEOUT));
    assert!(matches!(process.phase(), ProcessPhase::Starting { .. }));
    process.apply(no_answer(now + START_TIMEOUT + Duration::from_secs(1)));
    assert!(
        matches!(process.phase(), ProcessPhase::Failed(w) if w.contains("did not answer")),
        "{:?}",
        process.phase()
    );
    // A lobby that came up just before the spawn: the app started none, and it serves.
    let mut process = LobbyProcess::new(Ok(command()));
    process.apply(no_answer(now));
    process.apply(ProcessEvent::Spawned(SpawnOutcome::Answers));
    assert_eq!(process.phase(), &ProcessPhase::Serving);
}

#[test]
fn every_press_waits_for_the_first_lookup() {
    let process = LobbyProcess::new(Ok(command()));
    for press in ProcessPress::ALL {
        assert!(process.refusal(press).is_some(), "{press:?}");
    }
    let mut process = process;
    for press in ProcessPress::ALL {
        assert!(process.apply(pressed(press, Instant::now())).is_empty());
    }
}

// The IO: the spawn and the signal are fakes; no process starts and no signal goes.

/// A signal that only records the pids it was asked for.
fn recorder() -> (Arc<SignalFn>, Arc<Mutex<Vec<i32>>>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    let signal: Arc<SignalFn> = Arc::new(move |pid| {
        log.lock().expect("the log").push(pid);
        Ok(())
    });
    (signal, asked)
}

/// A lobby that answers `/sessions` with an index to the token `TOKEN` only.
fn lobby_server() -> FakeServer {
    let index = fixture("lobby-home.json");
    FakeServer::start(move |request, stream| {
        let bearer = format!("Bearer {TOKEN}");
        if request.header("authorization").as_deref() == Some(bearer.as_str()) {
            crate::test_support::respond(stream, 200, &index);
        } else {
            crate::test_support::respond(stream, 401, r#"{"ok": false, "error": "bad token"}"#);
        }
    })
}

#[test]
fn no_signal_to_the_pid_of_a_stale_lobby_json() {
    let dir = temp_root("stale-lobby");
    let root = BrainRoot::at(&dir);
    let (signal, asked) = recorder();
    let wait = Duration::from_millis(50);
    // No file.
    let outcome = stop_lobby(&root, &*signal, &crate::brain::pid_alive, wait);
    assert!(matches!(outcome, StopOutcome::NotSent(ref w) if w.contains("No signal")));
    // A file whose pid is dead.
    let server = lobby_server();
    write_lobby(&dir, "127.0.0.1", server.port, dead_pid(), TOKEN);
    let outcome = stop_lobby(&root, &*signal, &crate::brain::pid_alive, wait);
    assert!(
        matches!(outcome, StopOutcome::NotSent(ref w) if w.contains("is gone")),
        "{outcome:?}"
    );
    // A file whose pid lives (this test) but whose port answers nothing.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = closed.local_addr().expect("its address").port();
    drop(closed);
    write_lobby(&dir, "127.0.0.1", port, live_pid(), TOKEN);
    let outcome = stop_lobby(&root, &*signal, &crate::brain::pid_alive, wait);
    assert!(
        matches!(outcome, StopOutcome::NotSent(ref w) if w.contains("does not answer with its token")),
        "{outcome:?}"
    );
    // A live pid whose lobby answers, but not to the token of this file.
    write_lobby(&dir, "127.0.0.1", server.port, live_pid(), "tok-OTHER");
    let outcome = stop_lobby(&root, &*signal, &crate::brain::pid_alive, wait);
    assert!(matches!(outcome, StopOutcome::NotSent(_)), "{outcome:?}");
    assert!(asked.lock().expect("the log").is_empty(), "no signal went");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_lobby_that_answers_with_its_token_gets_sigterm_and_the_stop_waits_until_it_is_gone() {
    let dir = temp_root("stop-lobby");
    let root = BrainRoot::at(&dir);
    let server = lobby_server();
    let pid = 4_000_001;
    write_lobby(&dir, "127.0.0.1", server.port, i64::from(pid), TOKEN);
    // The pid lives until the signal; the fake signal ends it.
    let running = Arc::new(AtomicBool::new(true));
    let (ends, asked) = (running.clone(), Arc::new(Mutex::new(Vec::new())));
    let log = asked.clone();
    let signal: Arc<SignalFn> = Arc::new(move |pid| {
        log.lock().expect("the log").push(pid);
        ends.store(false, Ordering::SeqCst);
        Ok(())
    });
    let alive = move |p: i32| p == pid && running.load(Ordering::SeqCst);
    let outcome = stop_lobby(&root, &*signal, &alive, Duration::from_secs(2));
    assert_eq!(outcome, StopOutcome::Gone { pid });
    assert_eq!(*asked.lock().expect("the log"), vec![pid]);
    // A process that does not end within the wait is a failure in words.
    let (signal, _) = recorder();
    let stays = move |p: i32| p == pid;
    let outcome = stop_lobby(&root, &*signal, &stays, Duration::from_millis(100));
    assert!(
        matches!(outcome, StopOutcome::Failed(ref w) if w.contains("still runs")),
        "{outcome:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A child that ends when the test says so.
struct FakeChild {
    pid: u32,
    ends: mpsc::Receiver<()>,
}

impl Child for FakeChild {
    fn pid(&self) -> u32 {
        self.pid
    }

    fn wait(&mut self) -> String {
        let _ = self.ends.recv_timeout(Duration::from_secs(5));
        "The lobby ended (exit status: 1): protean: the root is not a brain".to_string()
    }
}

/// Fake acts: the spawn records the command and gives a `FakeChild`; the signal records the pid.
fn fake_acts() -> (Acts, Arc<Mutex<Vec<LobbyCommand>>>, mpsc::Sender<()>) {
    let started = Arc::new(Mutex::new(Vec::new()));
    let (end, ends) = mpsc::channel();
    let ends = Arc::new(Mutex::new(Some(ends)));
    let log = started.clone();
    let spawn: Arc<SpawnFn> = Arc::new(move |command: &LobbyCommand| {
        log.lock().expect("the log").push(command.clone());
        let ends = ends.lock().expect("the child").take().expect("one child");
        Ok(Box::new(FakeChild { pid: 4242, ends }) as Box<dyn Child>)
    });
    let (signal, _) = recorder();
    (Acts { spawn, signal }, started, end)
}

fn drain_until(driver: &ProcessDriver, count: usize) -> Vec<ProcessEvent> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut events = Vec::new();
    while events.len() < count && Instant::now() < deadline {
        events.extend(driver.drain());
        std::thread::sleep(Duration::from_millis(5));
    }
    events
}

#[test]
fn the_driver_spawns_through_the_injected_act_and_reports_the_end_of_its_child() {
    let dir = temp_root("spawn-lobby");
    let (acts, started, end) = fake_acts();
    let driver = ProcessDriver::new(BrainRoot::at(&dir), acts, Box::new(|| {}));
    driver.run(vec![ProcessEffect::Spawn { command: command() }]);
    let events = drain_until(&driver, 1);
    assert_eq!(
        events,
        vec![ProcessEvent::Spawned(SpawnOutcome::Started { pid: 4242 })]
    );
    assert_eq!(*started.lock().expect("the log"), vec![command()]);
    end.send(()).expect("end the child");
    let events = drain_until(&driver, 1);
    assert!(
        matches!(&events[..], [ProcessEvent::Exited { pid: 4242, words }] if words.contains("not a brain")),
        "{events:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_driver_starts_no_second_lobby_when_one_answers_just_before_the_spawn() {
    let dir = temp_root("spawn-answers");
    let server = lobby_server();
    write_lobby(&dir, "127.0.0.1", server.port, live_pid(), TOKEN);
    let (acts, started, _end) = fake_acts();
    let driver = ProcessDriver::new(BrainRoot::at(&dir), acts, Box::new(|| {}));
    driver.run(vec![ProcessEffect::Spawn { command: command() }]);
    assert_eq!(
        drain_until(&driver, 1),
        vec![ProcessEvent::Spawned(SpawnOutcome::Answers)]
    );
    assert!(started.lock().expect("the log").is_empty(), "no spawn");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_lobby_gets_the_users_program_folders_before_the_apps_own_path() {
    use std::ffi::OsStr;
    use std::path::Path;
    // An app from the Dock: only the system folders.
    let dock = child_path(
        Some(Path::new("/home/op")),
        Some(OsStr::new("/usr/bin:/bin:/usr/sbin:/sbin")),
    );
    assert_eq!(
        dock,
        OsStr::new(
            "/home/op/.local/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
        )
    );
    // A folder that the app's path already has is not repeated, and an empty entry goes.
    let terminal = child_path(
        Some(Path::new("/home/op")),
        Some(OsStr::new("/opt/tools/bin:/opt/homebrew/bin::/usr/bin")),
    );
    assert_eq!(
        terminal,
        OsStr::new("/home/op/.local/bin:/opt/homebrew/bin:/usr/local/bin:/opt/tools/bin:/usr/bin")
    );
    // No home and no path: the package manager's folders alone.
    assert_eq!(
        child_path(None, None),
        OsStr::new("/opt/homebrew/bin:/usr/local/bin")
    );
}
