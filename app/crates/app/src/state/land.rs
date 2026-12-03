//! The record's two lobby presses: Land and Resume session. Land opens its confirmation and
//! sends nothing (`Lobby::land`); only Confirm sends, once (`Lobby::confirm_land`). Resume
//! session goes through `Lobby::resume`, and the page opens the session once it attaches, as a
//! start from Home does.

use crate::state::{Dialog, StartFlow, State};
use console::lobby::{LandConfirmation, LandStep, LobbyOutcome, LobbyStep};

impl State {
    /// Land on a record: the confirmation opens, or why not as a toast.
    pub fn land(&mut self, task: &str, tx: &mut rune::Tx) {
        self.page.tool = None;
        match self.lobby.land(task) {
            LandStep::Confirm(confirmation) => self.dialog = Dialog::Land(confirmation),
            LandStep::NotSent(why) => self.toast("Land not sent".to_string(), Some(why), tx),
        }
    }

    /// The Land dialog's Confirm: `POST /land` once, if the lobby still allows it.
    pub(crate) fn confirm_land(&mut self, confirmation: LandConfirmation, tx: &mut rune::Tx) {
        match self.lobby.confirm_land(confirmation) {
            LobbyStep::Sent { effects, .. } => self.run_lobby(effects),
            LobbyStep::NotSent(why) => self.toast("Land not sent".to_string(), Some(why), tx),
        }
    }

    /// Resume session on a record: `POST /resume` through the lobby. The page opens the session
    /// when it attaches.
    pub fn resume_session(&mut self, task: &str, tx: &mut rune::Tx) {
        match self.lobby.resume(task) {
            LobbyStep::Sent { id, effects } => {
                self.resumed = Some(task.to_string());
                self.start = StartFlow::Sending(id);
                self.run_lobby(effects);
            }
            LobbyStep::NotSent(why) => self.toast("Not resumed".to_string(), Some(why), tx),
        }
    }

    /// The lobby's answer to the last Resume session of `task`, in words; `None` when it took
    /// it or none was pressed.
    pub fn resume_words(&self, task: &str) -> Option<String> {
        if self.resumed.as_deref() != Some(task) || self.lobby.is_starting() {
            return None;
        }
        match self.lobby.last_outcome()? {
            LobbyOutcome::Refused(error) => Some(format!("Not resumed: {error}")),
            LobbyOutcome::NoAnswer(why) => Some(format!("No answer from the lobby: {why}")),
            LobbyOutcome::NoLobby(why) => Some(format!("Not resumed: no lobby: {why}")),
            LobbyOutcome::NoConsole { .. } => {
                Some("Not resumed: no session console came up in time.".to_string())
            }
            LobbyOutcome::Launched { .. } => None,
        }
    }
}
