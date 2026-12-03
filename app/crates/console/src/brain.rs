//! The brain root and the two endpoint files under it. The app reads `state/current`,
//! `state/<task>/console.json` and `state/lobby.json`, and nothing else under the root. It never
//! writes there.

use crate::flavour::Flavour;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// The one host a client reaches. A file that names any other host is refused before a request
/// can be formed.
pub const LOOPBACK: &str = "127.0.0.1";

/// The brain root that the app attaches to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrainRoot {
    path: PathBuf,
    is_default: bool,
}

impl BrainRoot {
    /// The root in this order: the `--brain` argument, then the app's saved path, then the
    /// flavour's default root (`~/protean/brain/protean` for Protean Dev). A path that starts with `~` is read under the home folder.
    pub fn resolve(arg: Option<PathBuf>, default_key: Option<PathBuf>) -> BrainRoot {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        Self::resolve_in(arg, default_key, &home)
    }

    /// `resolve` with the home folder given.
    pub fn resolve_in(
        arg: Option<PathBuf>,
        default_key: Option<PathBuf>,
        home: &Path,
    ) -> BrainRoot {
        let given = [arg, default_key]
            .into_iter()
            .flatten()
            .find(|p| !p.as_os_str().is_empty());
        match given {
            Some(path) => BrainRoot {
                path: expand(&path, home),
                is_default: false,
            },
            None => BrainRoot {
                path: home.join(Flavour::built().default_root()),
                is_default: true,
            },
        }
    }

    /// A root at `path`, as an argument names it.
    pub fn at(path: impl Into<PathBuf>) -> BrainRoot {
        BrainRoot {
            path: path.into(),
            is_default: false,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// True when no argument and no saved path named the root.
    pub fn is_default(&self) -> bool {
        self.is_default
    }

    /// The command that starts this root's lobby: the brain's own program beside the
    /// root, `<root>/../../.venv/bin/protean --brain <root> lobby`. `Err` says why there is none:
    /// no such program file. A scratch or a dry root has none, and the app starts no lobby there.
    pub fn lobby_command(&self) -> Result<LobbyCommand, String> {
        let repo = self.path.join("../..");
        // The OS resolves `..` as the brain does; a root that does not exist falls back to its
        // parents by name, so the reason names a plain path.
        let repo = fs::canonicalize(&repo).unwrap_or_else(|_| {
            self.path
                .parent()
                .and_then(Path::parent)
                .map_or(repo, Path::to_path_buf)
        });
        let program = repo.join(".venv/bin/protean");
        if !program.is_file() {
            return Err(format!(
                "No lobby program at {}. The app starts no lobby on this root.",
                program.display()
            ));
        }
        Ok(LobbyCommand {
            program,
            args: vec![
                "--brain".into(),
                self.path.clone().into_os_string(),
                "lobby".into(),
            ],
        })
    }

    /// The command that continues a parked session, as the no-brain state names it.
    pub fn resume_command(&self) -> String {
        // The short form is true only in the Dev checkout: there `protean` is the Dev brain.
        if self.is_default && Flavour::built() == Flavour::Dev {
            "protean resume".to_string()
        } else {
            format!("protean --brain {} resume", self.path.display())
        }
    }

    /// The session that `state/current` names. `None` when there is none, or when the name is
    /// not one path component.
    pub fn current_task(&self) -> Option<String> {
        let text = fs::read_to_string(self.path.join("state/current")).ok()?;
        let task = text.trim();
        let one_component = !task.is_empty() && !task.contains('/') && task != "." && task != "..";
        one_component.then(|| task.to_string())
    }

    /// Reads and checks `state/<task>/console.json`.
    pub fn console_endpoint(&self, task: &str) -> Result<ConsoleEndpoint, EndpointError> {
        let file = read_endpoint_file(&self.path.join("state").join(task).join("console.json"))?;
        let task = match file.task {
            Some(task) => task,
            None => return Err(EndpointError::Malformed),
        };
        Ok(ConsoleEndpoint {
            port: file.port,
            pid: file.pid,
            task,
            token: file.token,
        })
    }

    /// Reads and checks `state/lobby.json`.
    pub fn lobby_endpoint(&self) -> Result<LobbyEndpoint, EndpointError> {
        let file = read_endpoint_file(&self.path.join("state/lobby.json"))?;
        Ok(LobbyEndpoint {
            port: file.port,
            pid: file.pid,
            token: file.token,
        })
    }

    /// What the console files say now: the session `state/current` names, its `console.json`,
    /// and whether the pid in it is alive.
    pub fn lookup_console(&self) -> ConsoleLookup {
        let Some(task) = self.current_task() else {
            return ConsoleLookup::NoTask;
        };
        match self.console_endpoint(&task) {
            Ok(endpoint) if endpoint.is_running() => ConsoleLookup::Live(endpoint),
            Ok(endpoint) => ConsoleLookup::Dead {
                task,
                pid: endpoint.pid,
            },
            Err(EndpointError::Missing) => ConsoleLookup::Missing { task },
            Err(error) => ConsoleLookup::Invalid {
                task,
                reason: error.to_string(),
            },
        }
    }
}

/// The program and the arguments that start a root's lobby.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LobbyCommand {
    pub program: PathBuf,
    pub args: Vec<OsString>,
}

fn expand(path: &Path, home: &Path) -> PathBuf {
    match path.strip_prefix("~") {
        Ok(rest) => home.join(rest),
        Err(_) => path.to_path_buf(),
    }
}

/// What `BrainRoot::lookup_console` found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConsoleLookup {
    /// `state/current` names no session.
    NoTask,
    /// No `console.json`: no live brain serves the session.
    Missing { task: String },
    /// `console.json` is there, but the process it names is gone.
    Dead { task: String, pid: i32 },
    /// `console.json` is not usable (malformed, or a refused host).
    Invalid { task: String, reason: String },
    /// A live brain serves the session.
    Live(ConsoleEndpoint),
}

/// Why an endpoint file could not be used. No variant carries the file's contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EndpointError {
    /// The file does not exist.
    Missing,
    /// The file exists but cannot be read.
    Unreadable(String),
    /// The file is not the contract's object.
    Malformed,
    /// The file names a host other than `127.0.0.1`.
    RefusedHost(String),
}

impl fmt::Display for EndpointError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EndpointError::Missing => {
                write!(f, "the endpoint file is missing: no live process serves it")
            }
            EndpointError::Unreadable(why) => write!(f, "the endpoint file cannot be read: {why}"),
            EndpointError::Malformed => write!(f, "the endpoint file is not the contract's object"),
            EndpointError::RefusedHost(host) => {
                write!(
                    f,
                    "the endpoint file names host {host}; only {LOOPBACK} is reached"
                )
            }
        }
    }
}

impl std::error::Error for EndpointError {}

/// A bearer token, in memory only. `Debug` prints `<redacted>`, and no `Display` exists. The
/// wire puts it in the `Authorization` header and nowhere else.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    pub(crate) fn bearer(&self) -> String {
        format!("Bearer {}", self.0)
    }

    #[cfg(test)]
    pub(crate) fn for_tests(text: &str) -> Token {
        Token(text.to_string())
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// One live session console, as its `console.json` names it. The host is always `127.0.0.1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleEndpoint {
    pub port: u16,
    pub pid: i32,
    pub task: String,
    pub(crate) token: Token,
}

impl ConsoleEndpoint {
    /// Whether the brain process is alive.
    pub fn is_running(&self) -> bool {
        pid_alive(self.pid)
    }

    #[cfg(test)]
    pub(crate) fn for_tests(port: u16, pid: i32, task: &str, token: &str) -> ConsoleEndpoint {
        ConsoleEndpoint {
            port,
            pid,
            task: task.to_string(),
            token: Token::for_tests(token),
        }
    }
}

/// The root's lobby, as `state/lobby.json` names it. The host is always `127.0.0.1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LobbyEndpoint {
    pub port: u16,
    pub pid: i32,
    pub(crate) token: Token,
}

impl LobbyEndpoint {
    /// Whether the lobby process is alive.
    pub fn is_running(&self) -> bool {
        pid_alive(self.pid)
    }

    #[cfg(test)]
    pub(crate) fn for_tests(port: u16, pid: i32, token: &str) -> LobbyEndpoint {
        LobbyEndpoint {
            port,
            pid,
            token: Token::for_tests(token),
        }
    }
}

/// Whether a process with this pid exists: `kill(pid, 0)` reaches it, or it belongs to another
/// user. A pid of zero or less is never alive.
pub fn pid_alive(pid: i32) -> bool {
    let Some(pid) = (pid > 0)
        .then(|| rustix::process::Pid::from_raw(pid))
        .flatten()
    else {
        return false;
    };
    match rustix::process::test_kill_process(pid) {
        Ok(()) => true,
        Err(errno) => errno == rustix::io::Errno::PERM,
    }
}

struct EndpointFile {
    port: u16,
    pid: i32,
    task: Option<String>,
    token: Token,
}

fn read_endpoint_file(path: &Path) -> Result<EndpointFile, EndpointError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(EndpointError::Missing);
        }
        Err(error) => return Err(EndpointError::Unreadable(error.kind().to_string())),
    };
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| EndpointError::Malformed)?;
    let object = value.as_object().ok_or(EndpointError::Malformed)?;
    let host = object
        .get("host")
        .and_then(|h| h.as_str())
        .ok_or(EndpointError::Malformed)?;
    if host != LOOPBACK {
        return Err(EndpointError::RefusedHost(host.to_string()));
    }
    let port = object
        .get("port")
        .and_then(|p| p.as_u64())
        .and_then(|p| u16::try_from(p).ok())
        .filter(|p| *p > 0)
        .ok_or(EndpointError::Malformed)?;
    let token = object
        .get("token")
        .and_then(|t| t.as_str())
        .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_graphic()))
        .ok_or(EndpointError::Malformed)?;
    let pid = object
        .get("pid")
        .and_then(|p| p.as_i64())
        .and_then(|p| i32::try_from(p).ok())
        .unwrap_or(0);
    let task = match object.get("task") {
        Some(serde_json::Value::String(task)) => Some(task.clone()),
        Some(_) => return Err(EndpointError::Malformed),
        None => None,
    };
    Ok(EndpointFile {
        port,
        pid,
        task,
        token: Token(token.to_string()),
    })
}

#[cfg(test)]
#[path = "brain_tests.rs"]
mod tests;
