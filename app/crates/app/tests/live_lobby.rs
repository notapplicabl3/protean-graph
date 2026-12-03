//! The live lobby: the app starts, stops and restarts a real
//! `protean lobby` on a scratch tree, with no window. The tree is `<tmp>/repo/brain/protean` (the
//! root, with the tracked files of the brain's own root copied in) and
//! `<tmp>/repo/.venv/bin/protean` (a symlink to the brain's program). The test builds a
//! `Runtime` over `State` on that root with the real acts, pumps the drivers in real time, and
//! presses Stop, Start and Restart on the Settings page's Lobby row.
//!
//! It never touches a lobby that it did not start: a drop guard stops each lobby whose command
//! names the scratch root, also when the test fails, and then removes the tree.

use console::BrainRoot;
use console::brain::pid_alive;
use console::lobby_process::ProcessPhase;
use protean_rune::{State, views};
use rune::{Env, Runtime};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(30);
const STEP: Duration = Duration::from_millis(50);
/// How long the test watches for a start by the app itself after Stop: five absent polls.
const QUIET: Duration = Duration::from_secs(5);

/// The brain's checkout: read only. `PROTEAN_BRAIN_REPO` names it, as for `scripts/dry-brain.sh`;
/// with no such variable it is `protean` in the home folder.
fn brain_repo() -> PathBuf {
    if let Some(repo) = std::env::var_os("PROTEAN_BRAIN_REPO") {
        return PathBuf::from(repo);
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join("protean")
}

/// The pids of the processes whose command line names `root` as a lobby's root.
fn lobbies_on(root: &Path) -> Vec<i32> {
    let needle = format!("--brain {} lobby", root.display());
    let out = Command::new("/bin/ps")
        .args(["-Aww", "-o", "pid=,command="])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|line| line.contains(&needle))
        .filter_map(|line| line.split_whitespace().next()?.parse().ok())
        .collect()
}

/// Stops each lobby on the scratch root and removes the tree when it goes out of scope.
struct Guard {
    tree: PathBuf,
    root: PathBuf,
}

impl Drop for Guard {
    fn drop(&mut self) {
        for pid in lobbies_on(&self.root) {
            let _ = Command::new("/bin/kill")
                .args(["-TERM", &pid.to_string()])
                .status();
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while !lobbies_on(&self.root).is_empty() && Instant::now() < deadline {
            std::thread::sleep(STEP);
        }
        for pid in lobbies_on(&self.root) {
            eprintln!("guard: lobby pid {pid} still runs after SIGTERM; SIGKILL");
            let _ = Command::new("/bin/kill")
                .args(["-KILL", &pid.to_string()])
                .status();
        }
        let _ = std::fs::remove_dir_all(&self.tree);
    }
}

/// The scratch tree: the tracked files of the brain's root copied, and the program linked.
fn scratch_tree() -> Guard {
    let tree = std::env::temp_dir().join(format!("protean-rune-live-lobby-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tree);
    let repo = tree.join("repo");
    let root = repo.join("brain/protean");
    std::fs::create_dir_all(&root).expect("the scratch root");
    let guard = Guard {
        tree: tree.clone(),
        root: root.clone(),
    };
    let source = brain_repo();
    let listed = Command::new("git")
        .arg("-C")
        .arg(&source)
        .args(["ls-files", "-z", "brain/protean"])
        .output()
        .expect("git ls-files");
    assert!(
        listed.status.success(),
        "git ls-files in {}",
        source.display()
    );
    let mut copied = Vec::new();
    for name in String::from_utf8_lossy(&listed.stdout).split('\0') {
        if name.is_empty() {
            continue;
        }
        let target = repo.join(name);
        std::fs::create_dir_all(target.parent().expect("a parent")).expect("a folder");
        std::fs::copy(source.join(name), &target).expect("copy a tracked file");
        copied.push(name.to_string());
    }
    assert!(
        copied.iter().any(|n| n.ends_with("config.json")),
        "{copied:?}"
    );
    let bin = repo.join(".venv/bin");
    std::fs::create_dir_all(&bin).expect("the venv folder");
    std::os::unix::fs::symlink(source.join(".venv/bin/protean"), bin.join("protean"))
        .expect("the program link");
    println!(
        "scratch root: {} ({} tracked files)",
        root.display(),
        copied.len()
    );
    guard
}

/// Pumps the drivers and draws a frame every 50 ms until `done`, for 30 s at most.
fn pump_until(rt: &mut Runtime<State>, done: impl Fn(&Runtime<State>) -> bool) -> Option<Duration> {
    let start = Instant::now();
    while start.elapsed() < LIMIT {
        rt.update_if(|s, tx| s.pump(tx));
        rt.frame(STEP.as_secs_f64());
        if done(rt) {
            return Some(start.elapsed());
        }
        std::thread::sleep(STEP);
    }
    None
}

/// Scrolls the element keyed `key` into the window, then presses it.
fn press(rt: &mut Runtime<State>, key: &str) {
    let target = key.to_string();
    rt.update(move |_, tx| tx.scroll_into_view(target));
    rt.frame(STEP.as_secs_f64());
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(STEP.as_secs_f64());
}

/// The pid that `lobby.json` names, when the file is there.
fn file_pid(root: &BrainRoot) -> Option<i32> {
    root.lobby_endpoint().ok().map(|e| e.pid)
}

/// A lobby serves: the process says so, the lobby driver reached it with its token, and the
/// file names a live pid.
fn serving(rt: &Runtime<State>, root: &BrainRoot) -> bool {
    rt.state.process.phase() == &ProcessPhase::Serving
        && rt.state.lobby.phase() == &console::LobbyPhase::Attached
        && file_pid(root).is_some_and(pid_alive)
}

fn report(rt: &Runtime<State>, root: &BrainRoot, step: &str, took: Option<Duration>) {
    println!(
        "{step}: {} | process {:?} | lobby {:?} | lobby.json pid {:?}",
        took.map_or("not reached in 30 s".to_string(), |d| format!(
            "{} ms",
            d.as_millis()
        )),
        rt.state.process.phase(),
        rt.state.lobby.phase(),
        file_pid(root),
    );
}

#[test]
#[ignore = "starts a real protean lobby on a scratch tree; needs ~/protean/.venv"]
fn the_app_starts_stops_and_restarts_a_real_lobby_on_a_scratch_root() {
    let guard = scratch_tree();
    let root = BrainRoot::at(&guard.root);
    assert!(root.lobby_command().is_ok(), "{:?}", root.lobby_command());
    assert!(file_pid(&root).is_none(), "a fresh root has no lobby");

    // The app's folder in the scratch tree: the lobby's output goes to its lobby-output.txt.
    let mut state = State::new(root.clone()).with_prefs(Some(guard.tree.join("app")));
    let acts = state.system_acts();
    let wake: protean_rune::pump::Wake = Arc::new(|| {});
    state.start(wake.clone());
    state.start_lobby_process(acts, wake);
    state.open_settings();
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, views::view, (1040.0, 1500.0), env);
    rt.frame(0.0);

    // 1. Launch: no lobby answers and the command exists, so the app starts one.
    let took = pump_until(&mut rt, |rt| serving(rt, &root));
    report(&rt, &root, "start at launch", took);
    assert!(took.is_some(), "the app started no lobby that answers");
    let first = file_pid(&root).expect("lobby.json");
    assert_eq!(lobbies_on(&guard.root), vec![first], "one lobby, the app's");
    let output =
        std::fs::read_to_string(guard.tree.join("app/lobby-output.txt")).unwrap_or_default();
    println!("lobby-output.txt: {}", output.trim().replace('\n', " | "));
    assert!(output.contains("lobby served on"), "{output}");

    // 2. Stop: the process ends, and its file is gone.
    press(&mut rt, "lobby-stop");
    let took = pump_until(&mut rt, |rt| {
        matches!(rt.state.process.phase(), ProcessPhase::Absent(_))
            && file_pid(&root).is_none()
            && !pid_alive(first)
    });
    report(&rt, &root, "stop", took);
    assert!(took.is_some(), "the stop did not end the lobby");
    assert!(!root.path().join("state/lobby.json").exists());
    assert!(!pid_alive(first), "no zombie answers signal 0");

    // 3. After the operator's Stop the app starts no lobby by itself, through several polls.
    let quiet = Instant::now();
    while quiet.elapsed() < QUIET {
        rt.update_if(|s, tx| s.pump(tx));
        rt.frame(STEP.as_secs_f64());
        std::thread::sleep(STEP);
    }
    let restarted = file_pid(&root).is_some() || !lobbies_on(&guard.root).is_empty();
    report(&rt, &root, "no start after Stop", Some(quiet.elapsed()));
    assert!(!restarted, "a lobby came back after Stop");
    assert!(matches!(rt.state.process.phase(), ProcessPhase::Absent(_)));

    // 4. Start: a new lobby answers.
    press(&mut rt, "lobby-start");
    let took = pump_until(&mut rt, |rt| serving(rt, &root));
    report(&rt, &root, "start", took);
    assert!(took.is_some(), "Start gave no lobby that answers");
    let second = file_pid(&root).expect("lobby.json");
    assert_ne!(second, first);

    // 5. Restart: the lobby goes, and a new one answers with a new pid.
    press(&mut rt, "lobby-restart");
    let took = pump_until(&mut rt, |rt| {
        serving(rt, &root) && file_pid(&root).is_some_and(|p| p != second)
    });
    report(&rt, &root, "restart", took);
    assert!(took.is_some(), "Restart gave no new lobby");
    let third = file_pid(&root).expect("lobby.json");
    assert_ne!(third, second, "a new pid");
    assert!(!pid_alive(second), "the old lobby is gone");
    assert_eq!(
        lobbies_on(&guard.root),
        vec![third],
        "one lobby on the root"
    );

    // 6. The app stops its last lobby; the guard finds none.
    press(&mut rt, "lobby-stop");
    let took = pump_until(&mut rt, |_| file_pid(&root).is_none() && !pid_alive(third));
    report(&rt, &root, "stop at the end", took);
    assert!(took.is_some(), "the last stop did not end the lobby");
    assert!(lobbies_on(&guard.root).is_empty());
    println!("pids: launch {first}, start {second}, restart {third}");
}
