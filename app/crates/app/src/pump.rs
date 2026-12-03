//! IO reaches the view through the app handle. `start` makes both drivers; each driver's wake
//! asks the main thread to `pump`, which drains the events, applies them, runs their effects and
//! says whether the window must draw again. No HTTP call runs in a view or a handler.

use crate::route::Route;
use crate::state::{StartFlow, State};
use console::lobby::{Launching, LobbyEvent, LobbyOutcome};
use console::session::Phase;
use console::{Driver, LobbyDriver, Session, SessionEvent, StreamLine};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What a driver calls when it queued an event. The app's wake asks the main thread to pump.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// The part of a session that the window shows, without the transcript and the timers.
#[derive(PartialEq)]
struct Face {
    phase: u8,
    task: Option<String>,
    reason: Option<String>,
    events: (usize, u64),
    answer: Option<console::PressId>,
    confirmation: bool,
    draft: String,
    refresh_error: Option<String>,
    connection_error: Option<String>,
}

fn face(session: &Session) -> Face {
    let (phase, task, reason) = match session.phase() {
        Phase::NoBrain { task, reason, .. } => (0, task.clone(), Some(reason.clone())),
        Phase::Connecting { attempt, .. } => (1 + u8::from(*attempt > 0), None, None),
        Phase::Attached { .. } => (3, None, None),
        Phase::Reconnecting { .. } => (4, None, None),
        Phase::Ended { task, .. } => (5, task.clone(), None),
    };
    Face {
        phase,
        task,
        reason,
        events: (session.events().len(), session.events_dropped()),
        answer: session.last_answer().map(|a| a.id),
        confirmation: session.confirmation().is_some(),
        draft: session.draft.clone(),
        refresh_error: session.refresh_error().map(str::to_string),
        connection_error: session.connection_error().map(str::to_string),
    }
}

impl State {
    /// Starts both drivers: the session's queued effects, the lobby's poll and its queued
    /// effects. A second call does nothing, and so does a call on a scene's state.
    pub fn start(&mut self, wake: Wake) {
        if self.driver.is_some() || self.scene {
            return;
        }
        let on_session = wake.clone();
        let mut driver = Driver::new(self.root.clone(), Box::new(move || on_session()));
        driver.run(std::mem::take(&mut self.queued));
        let mut lobby = LobbyDriver::new(self.root.clone(), Box::new(move || wake()));
        lobby.start();
        lobby.run(std::mem::take(&mut self.lobby_queued));
        self.driver = Some(driver);
        self.lobby_driver = Some(lobby);
        self.started = Some(Instant::now());
    }

    /// Drains both drivers and applies their events on the main thread. True when the window
    /// must draw again.
    pub fn pump(&mut self, tx: &mut rune::Tx) -> bool {
        let mut changed = self.pump_session();
        changed |= self.pump_lobby();
        changed |= self.pump_process();
        if let Some(note) = self.note.take() {
            self.toast("The brain root was not saved".to_string(), Some(note), tx);
            changed = true;
        }
        if !changed {
            return false;
        }
        if self
            .started
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        {
            tx.instant();
        }
        self.settle(tx);
        true
    }

    /// True when an event changed what the window shows. A transcript line and a timer that
    /// finds the brain still gone change nothing there.
    fn pump_session(&mut self) -> bool {
        let Some(driver) = self.driver.as_mut() else {
            return false;
        };
        let events = driver.drain();
        if events.is_empty() {
            return false;
        }
        let before = face(&self.session);
        let mut shown = false;
        for event in events {
            shown |= self.apply_session(event);
        }
        shown || face(&self.session) != before
    }

    /// Applies one session event as the pump does: its times noted, its effects run. True when
    /// it changes what the window shows whatever the face says: a stream line other than the
    /// transcript, a snapshot fetched, a document or a history page landed.
    pub(crate) fn apply_session(&mut self, event: SessionEvent) -> bool {
        let shown = match &event {
            SessionEvent::Line { line, .. } => !matches!(line, StreamLine::Transcript(_)),
            SessionEvent::Fetched { .. }
            | SessionEvent::Document { .. }
            | SessionEvent::History { .. } => true,
            _ => false,
        };
        let (now, _) = self.now();
        self.times.note(&event, now);
        let effects = self.session.apply(event);
        self.run(effects);
        self.times.follow(&self.session, now);
        // A proposed thought on its way follows its answer at once: a later answer replaces it.
        let thoughts = self.follow_chat_thoughts();
        // A thought with files that the brain answered takes them out of its draft, or not.
        let (attach, removals) = console::lobby::follow_attach(&mut self.lobby, &self.session);
        self.run_lobby(removals);
        attach || thoughts || shown
    }

    /// True when an event changed what the window shows: a poll that finds the same index
    /// changes nothing.
    fn pump_lobby(&mut self) -> bool {
        let Some(driver) = self.lobby_driver.as_mut() else {
            return false;
        };
        let events = driver.drain();
        if events.is_empty() {
            return false;
        }
        let (index, phase) = (self.lobby.index().cloned(), self.lobby.phase().clone());
        let launching = self.lobby.launching().clone();
        let process = self.process.phase().clone();
        let mut shown = false;
        for event in events {
            shown |= self.apply_lobby(event);
        }
        shown
            || self.lobby.index() != index.as_ref()
            || self.lobby.phase() != &phase
            || self.lobby.launching() != &launching
            || self.process.phase() != &process
    }

    /// Applies one lobby event as the pump does: a lookup for the lobby process, the event, its
    /// effects run. True when it changes what the window shows whatever the index says.
    pub(crate) fn apply_lobby(&mut self, event: LobbyEvent) -> bool {
        // Each poll is a lookup for the lobby process: its one start at launch.
        self.look_lobby(&event);
        let shown = matches!(
            event,
            LobbyEvent::Answered { .. }
                | LobbyEvent::Record { .. }
                | LobbyEvent::History { .. }
                | LobbyEvent::Document { .. }
                | LobbyEvent::Landed { .. }
                | LobbyEvent::Chatted { .. }
                | LobbyEvent::ChatRead { .. }
                | LobbyEvent::ChatStream(_)
                | LobbyEvent::ThreadsRead { .. }
                | LobbyEvent::ThreadMetaSet { .. }
                | LobbyEvent::Files(_)
                | LobbyEvent::MetaSet { .. }
                | LobbyEvent::Aemorphs(_)
        );
        let effects = self.lobby.apply(event);
        self.run_lobby(effects);
        shown
    }

    /// After an apply: the press outcome as a toast, the composer, the dialog, and a start that
    /// opens its session's page.
    pub(crate) fn settle(&mut self, tx: &mut rune::Tx) {
        self.note_answer(tx);
        self.follow_draft();
        self.follow_confirmation();
        self.follow_restart(tx);
        self.follow_start();
        self.follow_documents();
        self.follow_chat(tx);
        self.follow_aemorph_ui(tx);
        self.follow_start_sheet(tx);
        self.follow_aemorph_page(tx);
        self.tick_aemorphs(tx.clock(), tx);
        self.follow_files(tx);
        self.follow_meta(tx);
        self.follow_history();
        self.follow_home();
        self.follow_attention();
        self.follow_flow_parts();
        self.sync_dock();
        self.sync_menu_bar();
        self.follow_modes(tx);
    }

    /// The live page asks once for the newest page of its log, where the brain lists
    /// `history`: the flow places the operator's thoughts among the moves from it.
    fn follow_history(&mut self) {
        let serves = self
            .session
            .snapshot()
            .is_some_and(|s| s.supports("history"));
        if self.route == Route::Live && serves {
            self.ask_history(console::models::HistorySource::Log);
        }
    }

    fn follow_start(&mut self) {
        match &self.start {
            StartFlow::Idle => {}
            StartFlow::Sending(_) => {
                if matches!(self.lobby.launching(), Launching::Sending { .. }) {
                    return;
                }
                self.start = match self.lobby.last_outcome() {
                    Some(LobbyOutcome::Launched { task, thought, .. }) => {
                        // Only the acknowledged start clears its draft, and only that text.
                        if thought.as_deref() == Some(self.home.draft.text.as_str()) {
                            let focused = self.home.draft.focused;
                            self.home.draft = rune::TextEdit::new("");
                            self.home.draft.focused = focused;
                        }
                        StartFlow::Attaching(task.clone())
                    }
                    _ => StartFlow::Idle,
                };
                self.follow_start();
            }
            StartFlow::Attaching(task) => {
                if let Some(LobbyOutcome::NoConsole { .. }) = self.lobby.last_outcome() {
                    self.start = StartFlow::Idle;
                    return;
                }
                let attached = matches!(self.session.phase(), Phase::Attached { .. });
                let arrived = self.session.snapshot().is_some_and(|s| match task {
                    Some(task) => s.task == *task,
                    None => true,
                });
                if attached && arrived {
                    self.start = StartFlow::Idle;
                    self.open(Route::Live);
                }
            }
        }
    }

    /// The frame's timers: toasts that are due go, and the greeting's hour follows the wall
    /// clock once a minute. True when the window must draw again.
    pub fn tick(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = self.toasts.expire(clock);
        if matches!(self.hour, crate::state::Hour::Wall(_)) && clock >= self.hour_due {
            let now = crate::state::Hour::now();
            changed |= now != self.hour;
            self.hour = now;
            self.hour_due = clock + 60.0;
            tx.wake_at(self.hour_due);
        }
        // A question waits: its row shows the elapsed time, once a second (R9).
        changed |= self.tick_chat(clock, tx);
        // An aemorph updates: it is read again every few seconds, until it is idle.
        self.tick_aemorphs(clock, tx);
        // A document's decoded part landed off the main thread: the view runs again to show it.
        changed |= self.viewer.as_ref().is_some_and(|v| v.take_landed());
        // The modes' file keeps the mode and each mode's item when a press changed them.
        self.follow_modes(tx);
        // The menu bar follows the state; it is no part of the window's view.
        self.sync_menus();
        // The display clock stays on while input is recent (`framehold`). Never in a scene.
        if !self.scene {
            changed |= self
                .frame_hold
                .follow(rune::last_input(), std::time::Instant::now());
        }
        changed
    }
}
