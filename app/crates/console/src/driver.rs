//! The drivers carry the effects out on background threads and queue the results as events.
//! Each queued event calls `wake`, so the app knows to `drain` on its main thread and apply the
//! events there. No state lives here but the threads' channels.

use crate::attach::{Payload, ReadFailure};
use crate::brain::BrainRoot;
use crate::chat_key::FileStore;
use crate::lobby::{
    AemorphEffect, AemorphEvent, FilesEffect, FilesEvent, Lobby, LobbyEffect, LobbyEvent,
};
use crate::reads::DocumentState;
use crate::session::{Effect, Session, SessionEvent};
use crate::wire::{BrainError, ConsoleClient, LobbyClient};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

type Wake = Arc<dyn Fn() + Send + Sync>;

/// One queue of events and the wake that announces each one.
pub(crate) struct Outbox<E> {
    sender: Sender<E>,
    wake: Wake,
}

impl<E> Clone for Outbox<E> {
    fn clone(&self) -> Self {
        Outbox {
            sender: self.sender.clone(),
            wake: self.wake.clone(),
        }
    }
}

impl<E> Outbox<E> {
    /// A new queue that calls `wake` for each event, and its receiving end.
    pub(crate) fn with_wake(wake: Box<dyn Fn() + Send + Sync>) -> (Outbox<E>, Receiver<E>) {
        let (sender, receiver) = mpsc::channel();
        let wake = Arc::from(wake);
        (Outbox { sender, wake }, receiver)
    }

    /// Queues `event` and wakes the app. A closed queue (the driver is gone) drops it.
    pub(crate) fn send(&self, event: E) {
        if self.sender.send(event).is_ok() {
            (self.wake)();
        }
    }
}

pub(crate) fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    // A thread that cannot start leaves its effect without an answer; the state stays as it is.
    let _ = thread::Builder::new().name(name.to_string()).spawn(work);
}

/// Runs a session's effects.
pub struct Driver {
    root: BrainRoot,
    outbox: Outbox<SessionEvent>,
    receiver: Receiver<SessionEvent>,
    /// The open stream's stop flag: a stream that is replaced stops at its next line.
    stream: Option<Arc<AtomicBool>>,
}

impl std::fmt::Debug for Driver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Driver").field("root", &self.root).finish()
    }
}

impl Driver {
    pub fn new(root: BrainRoot, wake: Box<dyn Fn() + Send + Sync>) -> Driver {
        let (sender, receiver) = mpsc::channel();
        Driver {
            root,
            outbox: Outbox {
                sender,
                wake: Arc::from(wake),
            },
            receiver,
            stream: None,
        }
    }

    /// Starts each effect on a background thread.
    pub fn run(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            self.run_one(effect);
        }
    }

    fn run_one(&mut self, effect: Effect) {
        let outbox = self.outbox.clone();
        match effect {
            Effect::ReadConsoleFile { read } => {
                let root = self.root.clone();
                spawn("console-read", move || {
                    let lookup = root.lookup_console();
                    outbox.send(SessionEvent::ConsoleRead {
                        read,
                        lookup,
                        now: Instant::now(),
                    });
                });
            }
            Effect::OpenStream { endpoint, stream } => {
                if let Some(old) = self.stream.take() {
                    old.store(true, Ordering::SeqCst);
                }
                let stop = Arc::new(AtomicBool::new(false));
                self.stream = Some(stop.clone());
                let root = self.root.clone();
                spawn("console-stream", move || {
                    let reason = match ConsoleClient::new(endpoint).stream() {
                        Err(error) => error.to_string(),
                        Ok(lines) => {
                            let mut reason = "the stream ended".to_string();
                            for item in lines {
                                if stop.load(Ordering::SeqCst) {
                                    return;
                                }
                                match item {
                                    Ok(line) => outbox.send(SessionEvent::Line { stream, line }),
                                    Err(error) => {
                                        reason = error.to_string();
                                        break;
                                    }
                                }
                            }
                            reason
                        }
                    };
                    if stop.load(Ordering::SeqCst) {
                        return;
                    }
                    let lookup = root.lookup_console();
                    outbox.send(SessionEvent::StreamEnded {
                        stream,
                        reason,
                        lookup,
                        now: Instant::now(),
                    });
                });
            }
            Effect::FetchSnapshot { endpoint, ticket } => spawn("console-snapshot", move || {
                let result = ConsoleClient::new(endpoint).snapshot().map(Box::new);
                outbox.send(SessionEvent::Fetched { ticket, result });
            }),
            Effect::Send {
                endpoint,
                id,
                press,
            } => spawn("console-press", move || {
                let result = ConsoleClient::new(endpoint).send(&press);
                outbox.send(SessionEvent::PressAnswered { id, result });
            }),
            Effect::WakeAt(due) => spawn("console-timer", move || {
                thread::sleep(due.saturating_duration_since(Instant::now()));
                outbox.send(SessionEvent::Wake {
                    now: Instant::now(),
                });
            }),
            Effect::FetchDocument {
                endpoint,
                key,
                generation,
            } => spawn("console-file", move || {
                let result = ConsoleClient::new(endpoint).file(&key.branch, &key.path);
                outbox.send(SessionEvent::Document {
                    key,
                    generation,
                    state: DocumentState::from_answer(result),
                });
            }),
            Effect::FetchHistory {
                endpoint,
                ticket,
                source,
                cursor,
                limit,
            } => spawn("console-history", move || {
                let result = ConsoleClient::new(endpoint).history(source, cursor, limit);
                outbox.send(SessionEvent::History {
                    ticket,
                    source,
                    result,
                });
            }),
        }
    }

    /// Every event queued since the last drain, oldest first.
    pub fn drain(&self) -> Vec<SessionEvent> {
        self.receiver.try_iter().collect()
    }

    /// Applies every queued event to `session` and runs the effects. True when an event landed.
    pub fn pump(&mut self, session: &mut Session) -> bool {
        let events = self.drain();
        let landed = !events.is_empty();
        for event in events {
            let effects = session.apply(event);
            self.run(effects);
        }
        landed
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        if let Some(stop) = self.stream.take() {
            stop.store(true, Ordering::SeqCst);
        }
    }
}

/// How often the lobby driver polls `/sessions`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LobbyTiming {
    /// While a lobby answers.
    pub poll: Duration,
    /// While no lobby answers.
    pub absent_poll: Duration,
}

impl Default for LobbyTiming {
    fn default() -> LobbyTiming {
        LobbyTiming {
            poll: Duration::from_secs(2),
            absent_poll: Duration::from_secs(1),
        }
    }
}

enum Control {
    Repoll,
    Stop,
}

/// Polls the lobby while started, and runs the lobby's effects.
pub struct LobbyDriver {
    root: BrainRoot,
    outbox: Outbox<LobbyEvent>,
    receiver: Receiver<LobbyEvent>,
    control: Option<Sender<Control>>,
    timing: LobbyTiming,
}

impl std::fmt::Debug for LobbyDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LobbyDriver")
            .field("root", &self.root)
            .field("started", &self.control.is_some())
            .finish()
    }
}

impl LobbyDriver {
    pub fn new(root: BrainRoot, wake: Box<dyn Fn() + Send + Sync>) -> LobbyDriver {
        LobbyDriver::with_timing(root, wake, LobbyTiming::default())
    }

    pub fn with_timing(
        root: BrainRoot,
        wake: Box<dyn Fn() + Send + Sync>,
        timing: LobbyTiming,
    ) -> LobbyDriver {
        let (sender, receiver) = mpsc::channel();
        LobbyDriver {
            root,
            outbox: Outbox {
                sender,
                wake: Arc::from(wake),
            },
            receiver,
            control: None,
            timing,
        }
    }

    /// Starts polling `/sessions`: at once, then on the interval.
    pub fn start(&mut self) {
        if self.control.is_some() {
            return;
        }
        let (control, orders) = mpsc::channel();
        self.control = Some(control);
        let (root, outbox, timing) = (self.root.clone(), self.outbox.clone(), self.timing);
        spawn("lobby-poll", move || {
            loop {
                let event = poll_once(&root);
                let wait = if matches!(event, LobbyEvent::Index { .. }) {
                    timing.poll
                } else {
                    timing.absent_poll
                };
                outbox.send(event);
                match orders.recv_timeout(wait) {
                    Ok(Control::Repoll) | Err(RecvTimeoutError::Timeout) => {}
                    Ok(Control::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        });
    }

    /// Stops polling. A press already sent still gets its answer.
    pub fn stop(&mut self) {
        if let Some(control) = self.control.take() {
            let _ = control.send(Control::Stop);
        }
    }

    /// Polls now instead of at the next interval.
    pub fn repoll(&self) {
        if let Some(control) = &self.control {
            let _ = control.send(Control::Repoll);
        }
    }

    /// Starts each effect on a background thread. The lobby file is read again for each one.
    pub fn run(&mut self, effects: Vec<LobbyEffect>) {
        for effect in effects {
            if effect == LobbyEffect::Repoll {
                self.repoll();
                continue;
            }
            let (root, outbox) = (self.root.clone(), self.outbox.clone());
            spawn("lobby-request", move || {
                let client = root
                    .lobby_endpoint()
                    .map(LobbyClient::new)
                    .map_err(BrainError::from);
                // A streamed chat answers in many events: each line as it arrives, then its end.
                if let LobbyEffect::ChatStream {
                    id,
                    key,
                    text,
                    files,
                } = effect
                {
                    let stream = client.and_then(|c| c.chat_stream(&key, &text, &files));
                    let send = |event| outbox.send(LobbyEvent::ChatStream(event));
                    return crate::lobby::stream_events(stream, id, &key, send);
                }
                if let Some(event) = answer(client, effect) {
                    outbox.send(event);
                }
            });
        }
    }

    pub fn drain(&self) -> Vec<LobbyEvent> {
        self.receiver.try_iter().collect()
    }

    /// Applies every queued event to `lobby` and runs the effects. True when an event landed.
    pub fn pump(&mut self, lobby: &mut Lobby) -> bool {
        let events = self.drain();
        let landed = !events.is_empty();
        for event in events {
            let effects = lobby.apply(event);
            self.run(effects);
        }
        landed
    }
}

impl Drop for LobbyDriver {
    fn drop(&mut self) {
        self.stop();
    }
}

/// One look: `lobby.json` read again (a new token, a removed file and a dead pid all show here),
/// then `GET /sessions`.
fn poll_once(root: &BrainRoot) -> LobbyEvent {
    let now = Instant::now;
    let endpoint = match root.lobby_endpoint() {
        Ok(endpoint) => endpoint,
        Err(crate::brain::EndpointError::Missing) => {
            return LobbyEvent::Absent {
                reason: "no lobby.json: run protean lobby".to_string(),
                now: now(),
            };
        }
        Err(error) => {
            return LobbyEvent::Absent {
                reason: format!("lobby.json: {error}"),
                now: now(),
            };
        }
    };
    if !endpoint.is_running() {
        return LobbyEvent::Absent {
            reason: format!("the lobby (pid {}) is gone", endpoint.pid),
            now: now(),
        };
    }
    match LobbyClient::new(endpoint).sessions() {
        Ok(index) => LobbyEvent::Index { index, now: now() },
        Err(BrainError::Refused { status, error }) => LobbyEvent::Absent {
            reason: format!("the lobby refused: {status} {error}"),
            now: now(),
        },
        Err(error) => LobbyEvent::Absent {
            reason: format!("the lobby does not answer: {error}"),
            now: now(),
        },
    }
}

/// The request an effect names, and its answer as an event; `None` for `Repoll`, which is no
/// request.
fn answer(client: Result<LobbyClient, BrainError>, effect: LobbyEffect) -> Option<LobbyEvent> {
    Some(match effect {
        LobbyEffect::Start { id, request } => {
            let result = client.and_then(|c| c.start(&request));
            LobbyEvent::Answered {
                id,
                result,
                now: Instant::now(),
            }
        }
        LobbyEffect::Resume { id, task } => {
            let result = client.and_then(|c| c.resume(&task));
            LobbyEvent::Answered {
                id,
                result,
                now: Instant::now(),
            }
        }
        LobbyEffect::FetchRecord { task } => {
            let result = client.and_then(|c| c.session(&task)).map(Box::new);
            LobbyEvent::Record { task, result }
        }
        LobbyEffect::FetchHistory {
            task,
            source,
            cursor,
            limit,
        } => {
            let result = client.and_then(|c| c.history(&task, source, cursor, limit));
            LobbyEvent::History {
                task,
                source,
                result,
            }
        }
        LobbyEffect::FetchDocument { key, generation } => {
            let result = client.and_then(|c| c.file(&key.task, &key.branch, &key.path));
            LobbyEvent::Document {
                key,
                generation,
                state: DocumentState::from_answer(result),
            }
        }
        LobbyEffect::FetchMemory { project } => {
            let result = client.and_then(|c| c.memory(&project));
            LobbyEvent::Memory { project, result }
        }
        LobbyEffect::FetchProjects => LobbyEvent::Projects {
            result: client.and_then(|c| c.projects()),
        },
        LobbyEffect::Land { id, task } => {
            let result = client.and_then(|c| c.land(&task));
            LobbyEvent::Landed { id, task, result }
        }
        LobbyEffect::Chat {
            id,
            key,
            text,
            files,
        } => {
            let result = client.and_then(|c| c.chat_with(&key, &text, &files));
            LobbyEvent::Chatted { id, key, result }
        }
        LobbyEffect::Files(effect) => files_answer(client, effect),
        LobbyEffect::Aemorphs(effect) => LobbyEvent::Aemorphs(aemorph_answer(client, effect)),
        LobbyEffect::Meta { id, task, change } => {
            let result = client.and_then(|c| c.set_meta(&task, &change));
            LobbyEvent::MetaSet { id, task, result }
        }
        LobbyEffect::FetchChat { key, ticket } => {
            let result = client.and_then(|c| c.fetch_chat(&key));
            LobbyEvent::ChatRead {
                key,
                ticket,
                result,
            }
        }
        LobbyEffect::FetchThreads { home, ticket } => {
            let result = client.and_then(|c| c.fetch_threads(&home));
            LobbyEvent::ThreadsRead {
                home,
                ticket,
                result,
            }
        }
        LobbyEffect::ThreadMeta { id, key, change } => {
            let result = client.and_then(|c| c.set_thread_meta(&key, &change));
            LobbyEvent::ThreadMetaSet { id, key, result }
        }
        // `run` answers a stream line by line; these give no one answer.
        LobbyEffect::Repoll | LobbyEffect::ChatStream { .. } => return None,
    })
}

/// An effect of the aemorph routes and its answer.
fn aemorph_answer(client: Result<LobbyClient, BrainError>, effect: AemorphEffect) -> AemorphEvent {
    match effect {
        AemorphEffect::List { ticket } => AemorphEvent::Listed {
            ticket,
            result: client.and_then(|c| c.aemorphs()),
        },
        AemorphEffect::Read { aemorph, ticket } => AemorphEvent::Read {
            result: client.and_then(|c| c.aemorph(&aemorph)),
            aemorph,
            ticket,
        },
        AemorphEffect::Create { id, name, about } => AemorphEvent::Created {
            id,
            result: client.and_then(|c| c.create_aemorph(&name, &about)),
        },
        AemorphEffect::Meta {
            id,
            aemorph,
            change,
        } => AemorphEvent::MetaSet {
            id,
            result: client.and_then(|c| c.set_aemorph_meta(&aemorph, &change)),
            aemorph,
        },
        AemorphEffect::CreateFrom {
            id,
            name,
            about,
            from,
        } => AemorphEvent::Created {
            id,
            result: client.and_then(|c| c.create_aemorph_from(&name, &about, from.as_str())),
        },
        AemorphEffect::Entry {
            aemorph,
            entry,
            ticket,
        } => AemorphEvent::EntryRead {
            result: client.and_then(|c| c.aemorph_entry(&aemorph, entry)),
            aemorph,
            entry,
            ticket,
        },
        AemorphEffect::Text {
            id,
            aemorph,
            text,
            value,
        } => AemorphEvent::TextSet {
            id,
            result: client.and_then(|c| c.set_aemorph_text(&aemorph, text, &value)),
            aemorph,
            text,
        },
        AemorphEffect::Restore {
            id,
            aemorph,
            entry,
            text,
        } => AemorphEvent::Restored {
            id,
            result: client.and_then(|c| c.restore_aemorph_text(&aemorph, entry, text)),
            aemorph,
            text,
        },
        AemorphEffect::Steer { id, aemorph, text } => AemorphEvent::Steered {
            id,
            result: client.and_then(|c| c.steer_aemorph(&aemorph, &text)),
            aemorph,
        },
    }
}

/// A files effect and its answer. A read from disk and a save need no lobby.
fn files_answer(client: Result<LobbyClient, BrainError>, effect: FilesEffect) -> LobbyEvent {
    LobbyEvent::Files(match effect {
        FilesEffect::List { store, ticket } => FilesEvent::Listed {
            result: client.and_then(|c| c.files(store.as_ref())),
            store,
            ticket,
        },
        FilesEffect::Read {
            composer,
            local,
            path,
            limit,
        } => FilesEvent::Read {
            composer,
            local,
            result: read_file(&path, limit),
        },
        FilesEffect::Upload {
            composer,
            local,
            name,
            bytes,
        } => FilesEvent::Uploaded {
            result: client.and_then(|c| c.upload(composer.store().as_ref(), &name, &bytes.0)),
            composer,
            local,
        },
        FilesEffect::Remove { store, id } => FilesEvent::Removed {
            result: client.and_then(|c| c.remove_file(&store, &id)),
            store,
            id,
        },
        FilesEffect::Content { key, generation } => {
            let store = FileStore::session(&key.task);
            let result = client.and_then(|c| c.file_content(&store, &key.tip));
            return LobbyEvent::Document {
                key,
                generation,
                state: DocumentState::from_answer(result),
            };
        }
        FilesEffect::Save { path, bytes } => FilesEvent::Saved {
            result: std::fs::write(&path, &bytes.0[..]).map_err(|e| e.to_string()),
            path,
        },
    })
}

/// A regular file's bytes, at most `limit`: a larger file is not read past one more byte.
pub(crate) fn read_file(path: &std::path::Path, limit: u64) -> Result<Payload, ReadFailure> {
    use std::io::Read;
    let unreadable = |e: std::io::Error| ReadFailure::Unreadable(e.to_string());
    let file = std::fs::File::open(path).map_err(unreadable)?;
    let meta = file.metadata().map_err(unreadable)?;
    if !meta.is_file() {
        return Err(ReadFailure::Unreadable("not a regular file".to_string()));
    }
    if meta.len() > limit {
        return Err(ReadFailure::Larger(meta.len()));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    if bytes.len() as u64 > limit {
        return Err(ReadFailure::Larger(bytes.len() as u64));
    }
    Ok(Payload(bytes.into()))
}

#[cfg(test)]
#[path = "driver_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "driver_stream_tests.rs"]
mod stream_tests;

#[cfg(test)]
#[path = "driver_home_tests.rs"]
mod home_tests;
