//! The lobby process's effects outside the app, each on a background thread. The two acts that
//! reach the OS, the spawn and the signal, are injected (`Acts`): a test or a headless scene
//! gives fakes and never starts a process. `Acts::system` gives the real ones, in safe code.

use super::{ProcessEffect, ProcessEvent, SpawnOutcome, StopOutcome};
use crate::brain::{BrainRoot, EndpointError, LobbyCommand, pid_alive};
use crate::driver::{Outbox, spawn};
use crate::wire::LobbyClient;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

/// How long a stop waits for the lobby's process to end after SIGTERM.
pub const STOP_WAIT: Duration = Duration::from_secs(10);

/// How much of the end of a lobby's output a failure shows, in characters.
const TAIL: usize = 400;

/// The folders that go before the app's own `PATH` for the lobby: one under the home folder,
/// then the package manager's.
const USER_BIN: &str = ".local/bin";
const SYSTEM_BIN: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];

/// The `PATH` that the app gives the lobby. An app that the Dock starts has only the system
/// folders on its `PATH`, and the lobby's sessions find `claude` and `git` by `PATH`. So the
/// user's and the package manager's program folders go first, then the app's own `PATH`.
pub fn child_path(home: Option<&Path>, inherited: Option<&OsStr>) -> OsString {
    let mut folders: Vec<PathBuf> = Vec::new();
    if let Some(home) = home {
        folders.push(home.join(USER_BIN));
    }
    folders.extend(SYSTEM_BIN.iter().map(PathBuf::from));
    if let Some(inherited) = inherited {
        folders.extend(std::env::split_paths(inherited).filter(|p| !p.as_os_str().is_empty()));
    }
    let mut kept: Vec<PathBuf> = Vec::new();
    for folder in folders {
        if !kept.contains(&folder) {
            kept.push(folder);
        }
    }
    std::env::join_paths(kept).unwrap_or_default()
}

/// A started lobby, as the spawn gives it.
pub trait Child: Send {
    fn pid(&self) -> u32;
    /// Waits until the process ends and collects it, so it leaves no zombie whose pid still
    /// answers signal 0. The end in the OS's words, with the end of the lobby's output.
    fn wait(&mut self) -> String;
}

/// Starts a lobby process.
pub type SpawnFn = dyn Fn(&LobbyCommand) -> std::io::Result<Box<dyn Child>> + Send + Sync;
/// Sends SIGTERM to a pid.
pub type SignalFn = dyn Fn(i32) -> std::io::Result<()> + Send + Sync;

/// The two acts that reach the OS.
#[derive(Clone)]
pub struct Acts {
    pub spawn: Arc<SpawnFn>,
    pub signal: Arc<SignalFn>,
}

impl std::fmt::Debug for Acts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Acts")
    }
}

impl Acts {
    /// The real acts. The spawn starts the program detached, so it lives after the app quits:
    /// in its own process group, stdin null, `PYTHONUNBUFFERED=1`, and stdout and stderr to
    /// `output` (none when `output` is `None`). The signal is `kill(2)` with SIGTERM.
    pub fn system(output: Option<PathBuf>) -> Acts {
        Acts {
            spawn: Arc::new(move |command| spawn_system(command, output.as_deref())),
            signal: Arc::new(signal_system),
        }
    }
}

fn spawn_system(command: &LobbyCommand, output: Option<&Path>) -> std::io::Result<Box<dyn Child>> {
    let mut process = Command::new(&command.program);
    process
        .args(&command.args)
        .stdin(Stdio::null())
        .env("PYTHONUNBUFFERED", "1")
        .env(
            "PATH",
            child_path(
                std::env::var_os("HOME").map(PathBuf::from).as_deref(),
                std::env::var_os("PATH").as_deref(),
            ),
        )
        .process_group(0);
    // The lobby works in its repository, as a start by hand does: `<repo>/.venv/bin/protean`.
    if let Some(repo) = command.program.ancestors().nth(3).filter(|p| p.is_dir()) {
        process.current_dir(repo);
    }
    match output {
        Some(path) => {
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            let file = File::create(path)?;
            process.stdout(file.try_clone()?).stderr(file);
        }
        None => {
            process.stdout(Stdio::null()).stderr(Stdio::null());
        }
    }
    let child = process.spawn()?;
    Ok(Box::new(SystemChild {
        child,
        output: output.map(Path::to_path_buf),
    }))
}

struct SystemChild {
    child: std::process::Child,
    output: Option<PathBuf>,
}

impl Child for SystemChild {
    fn pid(&self) -> u32 {
        self.child.id()
    }

    fn wait(&mut self) -> String {
        let status = match self.child.wait() {
            Ok(status) => status.to_string(),
            Err(error) => error.to_string(),
        };
        let tail = self.output.as_deref().and_then(tail_of);
        match tail {
            Some(tail) => format!("The lobby ended ({status}): {tail}"),
            None => format!("The lobby ended ({status})."),
        }
    }
}

/// The last characters of a file's text, trimmed; `None` when it is empty or cannot be read.
fn tail_of(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let text = text.trim();
    let skip = text.chars().count().saturating_sub(TAIL);
    let tail: String = text.chars().skip(skip).collect();
    (!tail.is_empty()).then_some(tail)
}

fn signal_system(pid: i32) -> std::io::Result<()> {
    // A pid of zero or less names a process group or every process: never one lobby.
    let pid = (pid > 0)
        .then(|| rustix::process::Pid::from_raw(pid))
        .flatten()
        .ok_or_else(|| std::io::Error::other(format!("{pid} is not one process")))?;
    rustix::process::kill_process(pid, rustix::process::Signal::TERM).map_err(Into::into)
}

/// Whether a lobby answers `/sessions` on `root` with the token of its file.
fn answers(root: &BrainRoot) -> bool {
    root.lobby_endpoint()
        .ok()
        .filter(|e| e.is_running())
        .is_some_and(|e| LobbyClient::new(e).sessions().is_ok())
}

/// The stop: SIGTERM to the pid in `state/lobby.json` only after that lobby answered
/// `/sessions` with the token of the same file, then the wait (at most `wait`) until `alive`
/// says the pid is gone. A missing file, a dead pid or a lobby that does not answer gets no
/// signal.
pub fn stop_lobby(
    root: &BrainRoot,
    signal: &SignalFn,
    alive: &dyn Fn(i32) -> bool,
    wait: Duration,
) -> StopOutcome {
    let endpoint = match root.lobby_endpoint() {
        Ok(endpoint) => endpoint,
        Err(EndpointError::Missing) => {
            return StopOutcome::NotSent("No lobby.json: no lobby to stop. No signal went.".into());
        }
        Err(error) => {
            return StopOutcome::NotSent(format!("lobby.json: {error}. No signal went."));
        }
    };
    let pid = endpoint.pid;
    if !alive(pid) {
        return StopOutcome::NotSent(format!("The lobby (pid {pid}) is gone. No signal went."));
    }
    if let Err(error) = LobbyClient::new(endpoint).sessions() {
        return StopOutcome::NotSent(format!(
            "The lobby (pid {pid}) does not answer with its token: {error}. No signal went."
        ));
    }
    if let Err(error) = signal(pid) {
        return StopOutcome::Failed(format!("SIGTERM to the lobby (pid {pid}) failed: {error}"));
    }
    let deadline = Instant::now() + wait;
    while alive(pid) {
        if Instant::now() >= deadline {
            return StopOutcome::Failed(format!(
                "The lobby (pid {pid}) still runs {} s after SIGTERM.",
                wait.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    StopOutcome::Gone { pid }
}

/// Runs the lobby process's effects. `Repoll` is the lobby driver's; the app gives it there.
pub struct ProcessDriver {
    root: BrainRoot,
    acts: Acts,
    outbox: Outbox<ProcessEvent>,
    receiver: Receiver<ProcessEvent>,
    stop_wait: Duration,
}

impl std::fmt::Debug for ProcessDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProcessDriver")
            .field("root", &self.root)
            .finish()
    }
}

impl ProcessDriver {
    pub fn new(root: BrainRoot, acts: Acts, wake: Box<dyn Fn() + Send + Sync>) -> ProcessDriver {
        let (outbox, receiver) = Outbox::with_wake(wake);
        ProcessDriver {
            root,
            acts,
            outbox,
            receiver,
            stop_wait: STOP_WAIT,
        }
    }

    /// The same driver with another wait for a stop.
    pub fn with_stop_wait(mut self, wait: Duration) -> ProcessDriver {
        self.stop_wait = wait;
        self
    }

    /// Starts each effect on a background thread. `Repoll` is left to the lobby driver.
    pub fn run(&self, effects: Vec<ProcessEffect>) {
        for effect in effects {
            let (root, acts, outbox) = (self.root.clone(), self.acts.clone(), self.outbox.clone());
            match effect {
                ProcessEffect::Spawn { command } => spawn("lobby-spawn", move || {
                    // A lobby that came up since the press is not started a second time.
                    if answers(&root) {
                        return outbox.send(ProcessEvent::Spawned(SpawnOutcome::Answers));
                    }
                    let mut child = match (acts.spawn)(&command) {
                        Ok(child) => child,
                        Err(error) => {
                            let words = format!("The lobby did not start: {error}");
                            return outbox.send(ProcessEvent::Spawned(SpawnOutcome::Failed(words)));
                        }
                    };
                    let pid = child.pid();
                    outbox.send(ProcessEvent::Spawned(SpawnOutcome::Started { pid }));
                    // This thread collects the lobby when it ends, so it leaves no zombie.
                    let words = child.wait();
                    outbox.send(ProcessEvent::Exited { pid, words });
                }),
                ProcessEffect::Stop => {
                    let wait = self.stop_wait;
                    spawn("lobby-stop", move || {
                        let outcome = stop_lobby(&root, &*acts.signal, &pid_alive, wait);
                        outbox.send(ProcessEvent::Stopped {
                            outcome,
                            now: Instant::now(),
                        });
                    })
                }
                ProcessEffect::Repoll => {}
            }
        }
    }

    /// Every event queued since the last drain, oldest first.
    pub fn drain(&self) -> Vec<ProcessEvent> {
        self.receiver.try_iter().collect()
    }
}
