//! The root's lobby process in the window: the start at launch, and Start, Stop and
//! Restart on the Lobby row of Settings. The rules are the console crate's (`LobbyProcess`):
//! this feeds it the lobby driver's lookups and runs its effects. Only a launch starts the
//! process driver with the real acts; a test or a scene never does, so it never starts a
//! process. Restart session follows here too: `restart::follow` after each pump, and
//! its outcome as a toast.

use crate::pump::Wake;
use crate::state::State;
use console::lobby::{LobbyEffect, LobbyEvent};
use console::lobby_process::{
    Acts, OUTPUT_FILE, ProcessDriver, ProcessEffect, ProcessEvent, ProcessPress,
};
use console::restart::{self, Restart};
use std::time::Instant;

impl State {
    /// The real acts, with the lobby's output in the app's folder (`lobby-output.txt`).
    pub fn system_acts(&self) -> Acts {
        Acts::system(self.shell.folder.as_ref().map(|f| f.join(OUTPUT_FILE)))
    }

    /// Starts the process driver with `acts` and runs the effects asked for before it. A second
    /// call does nothing, and so does a call on a scene's state.
    pub fn start_lobby_process(&mut self, acts: Acts, wake: Wake) {
        if self.process_driver.is_some() || self.scene {
            return;
        }
        let driver = ProcessDriver::new(self.root.clone(), acts, Box::new(move || wake()));
        driver.run(std::mem::take(&mut self.process_queued));
        self.process_driver = Some(driver);
    }

    /// Start, Stop or Restart on the Lobby row. None confirms: a lobby spends nothing, and a
    /// live session survives its stop.
    pub fn press_lobby(&mut self, press: ProcessPress, tx: &mut rune::Tx) {
        if let Some(why) = self.process.refusal(press) {
            return self.toast(format!("Lobby {} not sent", press.label()), Some(why), tx);
        }
        let effects = self.process.apply(ProcessEvent::Pressed {
            press,
            now: Instant::now(),
        });
        self.run_process(effects);
    }

    /// Runs the process's effects, or keeps them until its driver starts. `Repoll` goes to the
    /// lobby driver.
    pub(crate) fn run_process(&mut self, effects: Vec<ProcessEffect>) {
        for effect in effects {
            match (effect, &self.process_driver) {
                (ProcessEffect::Repoll, _) => self.run_lobby(vec![LobbyEffect::Repoll]),
                (effect, Some(driver)) => driver.run(vec![effect]),
                (effect, None) => self.process_queued.push(effect),
            }
        }
    }

    /// One lookup of the lobby driver, for the process: an index is a lobby that answered with
    /// its token; an absent lobby gives its reason.
    pub(crate) fn look_lobby(&mut self, event: &LobbyEvent) {
        let (answer, now) = match event {
            LobbyEvent::Index { now, .. } => (Ok(()), *now),
            LobbyEvent::Absent { reason, now } => (Err(reason.clone()), *now),
            _ => return,
        };
        let effects = self.process.apply(ProcessEvent::Looked { answer, now });
        self.run_process(effects);
    }

    /// Drains the process driver and applies its events. True when the phase changed.
    pub(crate) fn pump_process(&mut self) -> bool {
        let Some(driver) = &self.process_driver else {
            return false;
        };
        let events = driver.drain();
        if events.is_empty() {
            return false;
        }
        let before = self.process.phase().clone();
        for event in events {
            let effects = self.process.apply(event);
            self.run_process(effects);
        }
        self.process.phase() != &before
    }

    /// Restart session after each pump: the resume once the brain is gone, then the outcome as
    /// a toast. A refused Stop shows as its press's own toast.
    pub(crate) fn follow_restart(&mut self, tx: &mut rune::Tx) {
        let effects = restart::follow(&mut self.session, &mut self.lobby, Instant::now());
        self.run_lobby(effects);
        let now = self.session.restart().clone();
        if now == self.seen_restart {
            return;
        }
        let before = std::mem::replace(&mut self.seen_restart, now.clone());
        match (before, now) {
            (Restart::Stopping { .. }, Restart::Failed { .. }) => {}
            (_, Restart::Failed { reason, .. }) => {
                self.toast("Restart stopped".to_string(), Some(reason), tx)
            }
            (Restart::Resuming { task, .. }, Restart::Idle) => self.toast(
                "Restart: the lobby resumes the session".to_string(),
                Some(format!("{task} attaches again when its brain is up.")),
                tx,
            ),
            _ => {}
        }
    }
}
