//! The lobby process of the root: the app starts, stops and restarts it, so no
//! terminal is necessary. `LobbyProcess::apply` is the one transition: it takes an event and
//! returns the effects, and it performs no IO. `lobby_process_io.rs` carries the effects out on
//! background threads, with the spawn and the signal injected, as the brain's own lobby injects
//! its `spawn`.
//!
//! The rules:
//!
//! - At the first lookup of the root, when no lobby answers and the command exists, the app
//!   starts one lobby. It does this once in a launch, and never again by itself: not after the
//!   operator's Stop, not when a lobby goes away later.
//! - A second `protean lobby` on one root writes `state/lobby.json` again and leaves the first
//!   one serving with no file, where no client reaches it. So the app starts no lobby while one
//!   answers: Start is off then, and the spawn looks again just before it starts the process.
//! - Stop sends SIGTERM only to a lobby that answers a request with its token, so the pid of a
//!   stale `lobby.json` gets no signal. It needs no confirmation: a lobby spends nothing, and a
//!   live session survives it.
//! - Restart is Stop, then the wait until that lobby is gone, then Start.

use crate::brain::LobbyCommand;
use std::time::{Duration, Instant};

#[path = "lobby_process_io.rs"]
mod io;

pub use io::{Acts, Child, ProcessDriver, STOP_WAIT, SignalFn, SpawnFn, child_path, stop_lobby};

/// How long a started lobby may take to answer before the start is a failure.
pub const START_TIMEOUT: Duration = Duration::from_secs(20);

/// The file in the app's folder that takes the output of a lobby that the app started.
pub const OUTPUT_FILE: &str = "lobby-output.txt";

/// What the root's lobby process is doing, as the app knows it.
#[derive(Clone, Debug, PartialEq)]
pub enum ProcessPhase {
    /// No lobby answers on the root, and why, in the lookup's words.
    Absent(String),
    /// The app started a lobby, and it does not answer yet. `pid` is `None` until the spawn
    /// answers.
    Starting { pid: Option<u32>, since: Instant },
    /// A lobby answers with its token.
    Serving,
    /// The stop went out. With `restart`, a new lobby starts when this one is gone.
    Stopping { restart: bool },
    /// A start or a stop failed, in the OS's or the brain's words.
    Failed(String),
}

/// The operator's three presses on the Lobby row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessPress {
    Start,
    Stop,
    Restart,
}

impl ProcessPress {
    pub const ALL: [ProcessPress; 3] = [
        ProcessPress::Start,
        ProcessPress::Stop,
        ProcessPress::Restart,
    ];

    /// The press's name on its button.
    pub fn label(self) -> &'static str {
        match self {
            ProcessPress::Start => "Start",
            ProcessPress::Stop => "Stop",
            ProcessPress::Restart => "Restart",
        }
    }
}

/// How a spawn went.
#[derive(Clone, Debug, PartialEq)]
pub enum SpawnOutcome {
    /// The lobby process runs.
    Started { pid: u32 },
    /// A lobby answered just before the spawn, so the app started none.
    Answers,
    /// The OS did not start the process, in its words.
    Failed(String),
}

/// How a stop went.
#[derive(Clone, Debug, PartialEq)]
pub enum StopOutcome {
    /// The lobby answered with its token, took SIGTERM, and its process is gone.
    Gone { pid: i32 },
    /// No signal went: no lobby answered with its token. The words say why.
    NotSent(String),
    /// The signal failed, or the process still runs after the wait.
    Failed(String),
}

/// What happened, fed back into `apply`.
#[derive(Clone, Debug, PartialEq)]
pub enum ProcessEvent {
    /// One lookup of the root's lobby: `Ok` when a lobby answered `/sessions` with its token,
    /// else why not.
    Looked {
        answer: Result<(), String>,
        now: Instant,
    },
    /// The operator pressed Start, Stop or Restart.
    Pressed { press: ProcessPress, now: Instant },
    /// The answer to `Spawn`.
    Spawned(SpawnOutcome),
    /// A lobby that the app started ended; `words` are the OS's and the end of its output.
    Exited { pid: u32, words: String },
    /// The answer to `Stop`.
    Stopped { outcome: StopOutcome, now: Instant },
}

/// The IO a transition asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum ProcessEffect {
    /// Start `command` detached; answer with `Spawned`, then `Exited` when it ends.
    Spawn { command: LobbyCommand },
    /// Stop the lobby that `state/lobby.json` names, only after it answers with its token;
    /// answer with `Stopped`.
    Stop,
    /// Look at the lobby now, not at the next poll.
    Repoll,
}

/// The root's lobby process.
#[derive(Clone, Debug)]
pub struct LobbyProcess {
    phase: ProcessPhase,
    /// The command that starts the lobby, or why there is none.
    command: Result<LobbyCommand, String>,
    /// The first lookup came back: the one start by the app itself is decided, and no lookup
    /// after it starts a lobby (after the operator's Stop, or when a lobby goes away).
    looked: bool,
}

impl LobbyProcess {
    /// The process state of a root whose command `BrainRoot::lobby_command` gave.
    pub fn new(command: Result<LobbyCommand, String>) -> LobbyProcess {
        LobbyProcess {
            phase: ProcessPhase::Absent("No lobby has answered yet.".to_string()),
            command,
            looked: false,
        }
    }

    pub fn phase(&self) -> &ProcessPhase {
        &self.phase
    }

    /// The command that starts the lobby, or why there is none.
    pub fn command(&self) -> &Result<LobbyCommand, String> {
        &self.command
    }

    /// The one transition. It performs no IO.
    pub fn apply(&mut self, event: ProcessEvent) -> Vec<ProcessEffect> {
        match event {
            ProcessEvent::Looked { answer, now } => self.looked(answer, now),
            ProcessEvent::Pressed { press, now } => self.pressed(press, now),
            ProcessEvent::Spawned(outcome) => self.spawned(outcome),
            ProcessEvent::Exited { pid, words } => {
                // Only a start in progress fails here; a lobby that served and then ended shows
                // as absent at the next lookup.
                if let ProcessPhase::Starting { pid: Some(p), .. } = self.phase
                    && p == pid
                {
                    self.phase = ProcessPhase::Failed(words);
                }
                Vec::new()
            }
            ProcessEvent::Stopped { outcome, now } => self.stopped(outcome, now),
        }
    }

    fn looked(&mut self, answer: Result<(), String>, now: Instant) -> Vec<ProcessEffect> {
        let first = !self.looked;
        self.looked = true;
        match (&self.phase, answer) {
            // The stop's own answer ends a stop.
            (ProcessPhase::Stopping { .. }, _) => Vec::new(),
            (_, Ok(())) => {
                self.phase = ProcessPhase::Serving;
                Vec::new()
            }
            (ProcessPhase::Starting { since, .. }, Err(why)) => {
                if now.saturating_duration_since(*since) > START_TIMEOUT {
                    self.phase = ProcessPhase::Failed(format!(
                        "The lobby did not answer in {} s: {why}",
                        START_TIMEOUT.as_secs()
                    ));
                }
                Vec::new()
            }
            // A failure stays until a press, or until a lobby answers.
            (ProcessPhase::Failed(_), Err(_)) => Vec::new(),
            (_, Err(why)) => match (&self.command, first) {
                (Ok(command), true) => {
                    let command = command.clone();
                    self.start(command, now)
                }
                _ => {
                    self.phase = ProcessPhase::Absent(why);
                    Vec::new()
                }
            },
        }
    }

    /// Why `press` cannot go now; `None` when it can.
    pub fn refusal(&self, press: ProcessPress) -> Option<String> {
        if !self.looked {
            return Some("No lookup of the lobby has come back yet.".to_string());
        }
        let busy = match &self.phase {
            ProcessPhase::Starting { .. } => Some("The lobby is starting."),
            ProcessPhase::Stopping { .. } => Some("The lobby is stopping."),
            _ => None,
        };
        if let Some(busy) = busy {
            return Some(busy.to_string());
        }
        let serving = self.phase == ProcessPhase::Serving;
        match press {
            ProcessPress::Start if serving => Some("A lobby answers on this root.".to_string()),
            ProcessPress::Stop | ProcessPress::Restart if !serving => {
                Some("No lobby answers on this root.".to_string())
            }
            ProcessPress::Start | ProcessPress::Restart => self.command.clone().err(),
            ProcessPress::Stop => None,
        }
    }

    fn pressed(&mut self, press: ProcessPress, now: Instant) -> Vec<ProcessEffect> {
        if self.refusal(press).is_some() {
            return Vec::new();
        }
        match (press, &self.command) {
            (ProcessPress::Start, Ok(command)) => {
                let command = command.clone();
                self.start(command, now)
            }
            (ProcessPress::Start, Err(_)) => Vec::new(),
            (ProcessPress::Stop | ProcessPress::Restart, _) => {
                self.phase = ProcessPhase::Stopping {
                    restart: press == ProcessPress::Restart,
                };
                vec![ProcessEffect::Stop]
            }
        }
    }

    fn start(&mut self, command: LobbyCommand, now: Instant) -> Vec<ProcessEffect> {
        self.phase = ProcessPhase::Starting {
            pid: None,
            since: now,
        };
        vec![ProcessEffect::Spawn { command }]
    }

    fn spawned(&mut self, outcome: SpawnOutcome) -> Vec<ProcessEffect> {
        let ProcessPhase::Starting { since, .. } = self.phase else {
            return Vec::new();
        };
        match outcome {
            SpawnOutcome::Started { pid } => {
                self.phase = ProcessPhase::Starting {
                    pid: Some(pid),
                    since,
                };
                vec![ProcessEffect::Repoll]
            }
            SpawnOutcome::Answers => {
                self.phase = ProcessPhase::Serving;
                vec![ProcessEffect::Repoll]
            }
            SpawnOutcome::Failed(words) => {
                self.phase = ProcessPhase::Failed(words);
                Vec::new()
            }
        }
    }

    fn stopped(&mut self, outcome: StopOutcome, now: Instant) -> Vec<ProcessEffect> {
        let ProcessPhase::Stopping { restart } = self.phase else {
            return Vec::new();
        };
        match (outcome, &self.command) {
            (StopOutcome::Gone { .. }, Ok(command)) if restart => {
                let command = command.clone();
                self.start(command, now)
            }
            (StopOutcome::Gone { pid }, _) => {
                self.phase =
                    ProcessPhase::Absent(format!("The app stopped the lobby (pid {pid})."));
                vec![ProcessEffect::Repoll]
            }
            (StopOutcome::NotSent(words) | StopOutcome::Failed(words), _) => {
                self.phase = ProcessPhase::Failed(words);
                vec![ProcessEffect::Repoll]
            }
        }
    }

    /// The process in words for the Lobby row, when it has something to say beyond the lobby's
    /// own state: a start or a stop in progress, a failure, or no command.
    pub fn words(&self) -> Option<String> {
        match &self.phase {
            ProcessPhase::Starting { pid: Some(pid), .. } => Some(format!(
                "The app started the lobby (pid {pid}). It does not answer yet."
            )),
            ProcessPhase::Starting { pid: None, .. } => {
                Some("The app starts the lobby.".to_string())
            }
            ProcessPhase::Stopping { restart: true } => {
                Some("The app restarts the lobby: it stops the lobby first.".to_string())
            }
            ProcessPhase::Stopping { restart: false } => {
                Some("The app stops the lobby.".to_string())
            }
            ProcessPhase::Failed(words) => Some(words.clone()),
            ProcessPhase::Absent(_) | ProcessPhase::Serving => self.command.clone().err(),
        }
    }
}

#[cfg(test)]
#[path = "lobby_process_tests.rs"]
mod tests;
