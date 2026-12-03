//! The one `State` of the window: the session console and its driver, the lobby and its driver,
//! the route, the composer edits, the pane states, the open dialog and the toasts. The truth is
//! the console crate's: a control asks `Session::can_press`, a press goes through
//! `Session::press` and `Session::confirm`, and the outcome shows in the brain's words.

use crate::route::Route;
use console::lobby::{LandConfirmation, LobbyEffect, LobbyStep};
use console::session::PressStep;
use console::{
    BrainRoot, Confirmation, Driver, Effect, Lobby, LobbyDriver, Mode, Press, PressId,
    PressOutcome, Session, StartRequest,
};
use rune::TextEdit;
use rune_kit::PaneState;
use std::collections::HashMap;
use std::time::Instant;

mod about;
mod aemorph_documents;
mod aemorph_page;
mod aemorph_steer;
mod aemorphs;
mod attach;
mod chat;
mod connection;
mod documents;
mod home;
mod land;
mod meta;
mod modes;
mod page;
mod process;
mod shell;
mod threads;

pub use aemorph_page::{PageUi, change_key, text_key};
pub use aemorphs::{AemorphMenu, AemorphUi};
pub use attach::AttachUi;
pub use chat::{ChatTab, TRANSCRIPT, place, transcript_of, turn_key, turn_key_of};
pub use connection::Times;
pub use documents::{DOCUMENT_LIMIT, Docs, file_name};
pub use home::{CHOOSE_FOLDER, DEFAULT_WORKSPACE, memory_value};
pub use meta::{RowMenu, Rows};
pub use modes::{FLOW, Modes, build_item, build_route};
pub use page::{LogSegment, PageState, Tool};
pub use shell::Shell;
pub use threads::{MenuPlace, ThreadMenu, ThreadsUi};

/// How long a toast shows, in seconds of the app clock.
pub const TOAST_SECONDS: f64 = 6.0;
/// How many toasts show at once; the oldest go first.
pub const TOAST_LIMIT: usize = 3;

/// The window's state.
pub struct State {
    pub root: BrainRoot,
    pub session: Session,
    pub(crate) driver: Option<Driver>,
    /// Effects asked for before the drivers start. A scene never starts them.
    pub(crate) queued: Vec<Effect>,
    pub lobby: Lobby,
    pub(crate) lobby_driver: Option<LobbyDriver>,
    pub(crate) lobby_queued: Vec<LobbyEffect>,
    pub route: Route,
    pub home: Home,
    /// The think composer. `Session::draft` follows it; the session clears it.
    pub think: TextEdit,
    /// One answer field per open question, by question id.
    pub answers: HashMap<String, TextEdit>,
    pub sidebar: PaneState,
    /// The select whose list is open.
    pub open_select: Option<SelectId>,
    pub dialog: Dialog,
    pub extend: ExtendForm,
    pub toasts: Toasts,
    pub hour: Hour,
    /// When the wall clock's hour is read again, on the app clock.
    pub(crate) hour_due: f64,
    pub(crate) start: StartFlow,
    pub(crate) seen_answer: Option<PressId>,
    /// When the drivers started: state that lands in the first second lands without motion.
    pub(crate) started: Option<Instant>,
    /// A start-up note for the first toast (a saved root that could not be written).
    pub(crate) note: Option<String>,
    /// A headless scene: its drivers never start.
    pub(crate) scene: bool,
    /// The mark's image, once the window's setup loaded it.
    pub brand: Option<crate::brand::Brand>,
    /// The display clock stays on while input is recent (`framehold`).
    pub frame_hold: crate::framehold::FrameHold,
    /// The document viewer, once the window's setup made it.
    pub viewer: Option<crate::viewer::Viewer>,
    /// The Document window, once the app registered it.
    pub document_window: Option<crate::viewer::window::DocumentWindow>,
    /// The session page's own choices, by session: the panel, the groups, Logs, the Graph.
    pub page: PageState,
    /// The Chat tab's own choices, by conversation: the composer's text, the transcript's scroll,
    /// the thread list.
    pub chat: ChatTab,
    /// The documents the reader drew, by key, and what Pop out last showed.
    pub docs: Docs,
    /// What the side panel's reader remembers about the document it shows.
    pub reader: crate::viewer::ReaderState,
    /// The times the Connection segment shows.
    pub times: Times,
    /// The session of the last Resume session press, for its outcome line.
    pub(crate) resumed: Option<String>,
    /// The clock a scene fixes: seconds since the epoch and the zone's offset from UTC.
    pub(crate) pinned: Option<(f64, i32)>,
    /// The sidebar's panels and the settings they change.
    pub shell: Shell,
    /// The menu bar's items, once the app is running; `None` in a test or a scene.
    pub(crate) menus: Option<crate::menus::MenuSync>,
    /// What the notices remember between two snapshots.
    pub attention: crate::attention::Attention,
    /// The Dock badge's label as last set; `None` before the first set.
    pub(crate) dock_badge: Option<String>,
    /// The menu-bar extra, inside the bundle once the app runs.
    pub(crate) menu_bar: Option<crate::menu_bar::MenuBar>,
    /// The root's lobby process: the app starts, stops and restarts it.
    pub process: console::LobbyProcess,
    pub(crate) process_driver: Option<console::lobby_process::ProcessDriver>,
    /// Process effects asked for before its driver starts; a test or a scene never starts it.
    pub(crate) process_queued: Vec<console::lobby_process::ProcessEffect>,
    /// The Stop of the last confirmed Restart session, for the words of its toast.
    pub(crate) restart_stop: Option<PressId>,
    /// The open attach menu and the composer under a file drag.
    pub attach: AttachUi,
    /// Restart session's state as its last toast saw it.
    pub(crate) seen_restart: console::restart::Restart,
    /// The mode that shows (Build or Chat), Build's open item, the Chat sidebar's search, and
    /// the remembered state.
    pub modes: Modes,
    /// The aemorphs' open state in the sidebar, their menus, Rename and their pages' composers.
    pub aemorphs: AemorphUi,
}

/// Home's composer and its seed choices.
pub struct Home {
    pub draft: TextEdit,
    /// The project of the next start; `None` is Scratch.
    pub project: Option<String>,
    /// The folder the next start works in; `None` is the default workspace.
    pub workspace: Option<std::path::PathBuf>,
    pub mode: Mode,
    /// The project whose memory was last asked for, while a lobby answers.
    pub(crate) memory_asked: Option<String>,
    /// The projects whose Last session card the operator closed; open by default.
    pub last_closed: std::collections::HashSet<String>,
}

/// The selects of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectId {
    Project,
    Workspace,
    HomeMode,
    Mode,
}

/// The local hour for Home's greeting: the wall clock's, or one a scene fixes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hour {
    Wall(u32),
    Pinned(u32),
}

impl Hour {
    pub fn value(self) -> u32 {
        match self {
            Hour::Wall(h) | Hour::Pinned(h) => h,
        }
    }

    /// The wall clock's hour now.
    pub fn now() -> Hour {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        Hour::Wall(rune::time::LocalTime::at(ms).hour)
    }
}

/// A start from Home, from the press to the attached session.
#[derive(Clone, Debug, PartialEq)]
pub enum StartFlow {
    Idle,
    /// The start went out; the lobby has not answered.
    Sending(PressId),
    /// The lobby took it. The page opens when the session attaches; `None` when the lobby could
    /// not name the session yet.
    Attaching(Option<String>),
}

/// The open dialog.
#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    Closed,
    /// A press that waits for the operator: Confirm sends it, Cancel drops it.
    Confirm(Confirmation),
    /// The Extend form (`State::extend`), then a confirmation of the amounts. `problem` says
    /// why the last try did not go.
    Extend {
        problem: Option<String>,
    },
    /// Land's confirmation: Confirm sends `POST /land` once, Cancel sends nothing.
    Land(LandConfirmation),
    /// Session details: the whole seed, the session id, the workspace.
    Details,
    /// A file's removal: Confirm sends `POST /files/remove` once, Cancel sends nothing.
    RemoveFile(console::lobby::RemoveConfirmation),
    /// A document's removal from an aemorph: Remove sends `POST /files/remove` once, Cancel
    /// sends nothing.
    RemoveDocument(console::lobby::DocumentRemoval),
    /// The sheet of New aemorph (`Lobby::start_sheet`): Create sends, Cancel sends nothing.
    StartAemorph,
}

/// The Extend form's two fields.
pub struct ExtendForm {
    pub dollars: TextEdit,
    pub ticks: TextEdit,
}

/// One toast: an outcome, shown once.
#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub id: u64,
    pub title: String,
    pub line: Option<String>,
    /// When it goes, on the app clock.
    pub due: f64,
}

/// The toasts that show, oldest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Toasts {
    items: Vec<Toast>,
    next: u64,
}

impl Toasts {
    pub fn items(&self) -> &[Toast] {
        &self.items
    }

    /// Adds a toast that goes at `now + TOAST_SECONDS`, and returns that time.
    pub fn push(&mut self, title: String, line: Option<String>, now: f64) -> f64 {
        self.next += 1;
        let due = now + TOAST_SECONDS;
        self.items.push(Toast {
            id: self.next,
            title,
            line,
            due,
        });
        while self.items.len() > TOAST_LIMIT {
            self.items.remove(0);
        }
        due
    }

    pub fn dismiss(&mut self, id: u64) {
        self.items.retain(|t| t.id != id);
    }

    /// Removes every toast due by `now`. True when one went.
    pub fn expire(&mut self, now: f64) -> bool {
        let before = self.items.len();
        self.items.retain(|t| t.due > now);
        self.items.len() != before
    }
}

impl State {
    /// The state for `root`, with no IO started: `start` begins it.
    pub fn new(root: BrainRoot) -> State {
        let (session, effects) = Session::new(&root);
        let process = console::LobbyProcess::new(root.lobby_command());
        State {
            root,
            session,
            driver: None,
            queued: effects,
            lobby: Lobby::new(),
            lobby_driver: None,
            lobby_queued: Vec::new(),
            route: Route::Live,
            home: Home {
                draft: TextEdit::new(""),
                project: None,
                workspace: None,
                mode: Mode::Auto,
                memory_asked: None,
                last_closed: Default::default(),
            },
            think: TextEdit::new(""),
            answers: HashMap::new(),
            sidebar: PaneState::new(crate::theme::SIDEBAR_WIDTH).range(180.0, 420.0),
            open_select: None,
            dialog: Dialog::Closed,
            extend: ExtendForm {
                dollars: TextEdit::new(""),
                ticks: TextEdit::new(""),
            },
            toasts: Toasts::default(),
            hour: Hour::now(),
            hour_due: 0.0,
            start: StartFlow::Idle,
            seen_answer: None,
            started: None,
            note: None,
            scene: false,
            brand: None,
            frame_hold: crate::framehold::FrameHold::default(),
            viewer: None,
            document_window: None,
            page: PageState::default(),
            chat: ChatTab::default(),
            docs: Docs::default(),
            reader: crate::viewer::ReaderState::default(),
            times: Times::default(),
            resumed: None,
            pinned: None,
            shell: Shell::default(),
            menus: None,
            attention: Default::default(),
            dock_badge: None,
            menu_bar: None,
            process,
            process_driver: None,
            process_queued: Vec::new(),
            restart_stop: None,
            seen_restart: Default::default(),
            attach: AttachUi::default(),
            modes: Modes::default(),
            aemorphs: AemorphUi::default(),
        }
    }

    /// The state for the default root, as `BrainRoot::resolve` gives it with no argument.
    pub fn unresolved() -> State {
        State::new(BrainRoot::resolve(None, None))
    }

    /// A note for the first toast.
    pub fn with_note(mut self, note: Option<String>) -> State {
        self.note = note;
        self
    }

    /// Runs the session's effects, or keeps them until the driver starts.
    pub(crate) fn run(&mut self, effects: Vec<Effect>) {
        match &mut self.driver {
            Some(driver) => driver.run(effects),
            None => self.queued.extend(effects),
        }
    }

    /// Runs the lobby's effects, or keeps them until the driver starts.
    pub(crate) fn run_lobby(&mut self, effects: Vec<LobbyEffect>) {
        match &mut self.lobby_driver {
            Some(driver) => driver.run(effects),
            None => self.lobby_queued.extend(effects),
        }
    }

    pub(crate) fn toast(&mut self, title: String, line: Option<String>, tx: &mut rune::Tx) {
        let due = self.toasts.push(title, line, tx.clock());
        tx.wake_at(due);
    }

    // The presses.

    /// A press from a control. A press that needs a confirmation opens the dialog and sends
    /// nothing.
    pub fn press(&mut self, press: Press, tx: &mut rune::Tx) {
        if press == Press::Restart
            && let Some(why) = console::restart::lobby_refusal(&self.lobby)
        {
            return self.toast("Restart not sent".to_string(), Some(why), tx);
        }
        let step = self.session.press(press.clone());
        self.take(&press, step, tx);
    }

    pub(crate) fn take(&mut self, press: &Press, step: PressStep, tx: &mut rune::Tx) {
        match step {
            PressStep::Sent { effects, .. } => self.run(effects),
            PressStep::Confirm(confirmation) => self.dialog = Dialog::Confirm(confirmation),
            PressStep::NotSent(why) => {
                self.toast(format!("{} not sent", press_words(press)), Some(why), tx)
            }
        }
    }

    /// The dialog's Confirm: the confirmed press goes, if the session (or for Land, the lobby)
    /// still allows it.
    pub fn confirm(&mut self, tx: &mut rune::Tx) {
        match std::mem::replace(&mut self.dialog, Dialog::Closed) {
            Dialog::Confirm(confirmation) => {
                let press = confirmation.press().clone();
                let restart = press == Press::Restart;
                if restart && let Some(why) = console::restart::lobby_refusal(&self.lobby) {
                    self.session.cancel_confirmation();
                    return self.toast("Restart not sent".to_string(), Some(why), tx);
                }
                let step = self.session.confirm(confirmation);
                if let (true, PressStep::Sent { id, .. }) = (restart, &step) {
                    self.restart_stop = Some(*id);
                }
                self.take(&press, step, tx);
            }
            Dialog::Land(confirmation) => self.confirm_land(confirmation, tx),
            Dialog::RemoveFile(confirmation) => self.confirm_remove_file(confirmation, tx),
            Dialog::RemoveDocument(removal) => self.confirm_remove_document(removal, tx),
            other => self.dialog = other,
        }
    }

    /// The dialog's Cancel, its close button and Escape: nothing is sent.
    pub fn cancel(&mut self) {
        match self.dialog {
            Dialog::Confirm(_) => self.session.cancel_confirmation(),
            Dialog::Land(_) => self.lobby.cancel_land(),
            Dialog::RemoveFile(_) => self.lobby.cancel_remove(),
            Dialog::RemoveDocument(_) => self.lobby.cancel_remove_document(),
            Dialog::StartAemorph => self.lobby.close_start_sheet(),
            _ => {}
        }
        self.dialog = Dialog::Closed;
    }

    /// Opens the Extend form.
    pub fn open_extend(&mut self) {
        self.extend.dollars = TextEdit::new("");
        self.extend.ticks = TextEdit::new("");
        self.extend.dollars.focused = true;
        self.dialog = Dialog::Extend { problem: None };
    }

    /// The Extend form's button: the press from the two fields, then its confirmation.
    pub fn submit_extend(&mut self, tx: &mut rune::Tx) {
        if !matches!(self.dialog, Dialog::Extend { .. }) {
            return;
        }
        let press = match extend_press(&self.extend.dollars.text, &self.extend.ticks.text) {
            Ok(press) => press,
            Err(why) => return self.set_extend_problem(why),
        };
        match self.session.press(press.clone()) {
            PressStep::NotSent(why) => self.set_extend_problem(why),
            step => self.take(&press, step, tx),
        }
    }

    fn set_extend_problem(&mut self, why: String) {
        if let Dialog::Extend { problem, .. } = &mut self.dialog {
            *problem = Some(why);
        }
    }

    /// An answer to one question, from its field or its Yes and No buttons.
    pub fn answer(&mut self, id: &str, text: String, tx: &mut rune::Tx) {
        self.press(
            Press::Answer {
                id: id.to_string(),
                text,
            },
            tx,
        );
    }

    /// The text in a question's answer field.
    pub fn answer_text(&self, id: &str) -> String {
        self.answers
            .get(id)
            .map(|e| e.text.clone())
            .unwrap_or_default()
    }

    /// Home's Start and Return: `POST /start` through the lobby.
    pub fn start_session(&mut self, tx: &mut rune::Tx) {
        let thought = self.home.draft.text.clone();
        if let Some(why) = self.lobby.start_refusal(&thought) {
            return self.toast("Not started".to_string(), Some(why), tx);
        }
        let request = StartRequest {
            thought,
            workspace: self
                .home
                .workspace
                .as_ref()
                .map(|p| p.display().to_string()),
            project: self.home.project.clone(),
            mode: Some(self.home.mode),
            // The lobby takes the staged ids of Home's draft.
            files: Vec::new(),
        };
        match self.lobby.start(request) {
            LobbyStep::Sent { id, effects } => {
                self.start = StartFlow::Sending(id);
                self.run_lobby(effects);
            }
            LobbyStep::NotSent(why) => self.toast("Not started".to_string(), Some(why), tx),
        }
    }

    /// Toggles the list of one select; another open list closes.
    pub fn toggle_select(&mut self, id: SelectId) {
        self.open_select = if self.open_select == Some(id) {
            None
        } else {
            Some(id)
        };
    }

    // After the drivers applied events.

    /// Shows the brain's answer to the latest press once, as a toast.
    pub(crate) fn note_answer(&mut self, tx: &mut rune::Tx) {
        let Some(answered) = self.session.last_answer() else {
            return;
        };
        if self.seen_answer == Some(answered.id) {
            return;
        }
        let (id, press, outcome) = (
            answered.id,
            answered.press.clone(),
            answered.outcome.clone(),
        );
        self.seen_answer = Some(id);
        let what = if self.restart_stop == Some(id) {
            "Restart's Stop".to_string()
        } else {
            press_words(&press)
        };
        let (title, line) = match &outcome {
            PressOutcome::Landed(event) => (
                format!("{what}: the brain took it"),
                (!event.event.is_empty()).then(|| format!("The brain logged {}.", event.event)),
            ),
            PressOutcome::Refused(error) => (format!("{what}: refused"), Some(error.clone())),
            PressOutcome::NoAnswer(why) => (
                "No answer from the brain".to_string(),
                Some(format!("{what} may or may not have landed: {why}")),
            ),
        };
        if let (PressOutcome::Landed(_), Press::Answer { id, .. }) = (&outcome, &press) {
            self.answers.remove(id);
        }
        self.toast(title, line, tx);
    }

    /// The think composer shows `Session::draft`: only the session clears it.
    pub(crate) fn follow_draft(&mut self) {
        if self.session.draft != self.think.text {
            let focused = self.think.focused;
            self.think = TextEdit::new(self.session.draft.clone());
            self.think.focused = focused;
        }
    }

    /// A confirmation that the session closed (the run ended, another session came, an
    /// extension changed the ceilings) closes its dialog; so does a Land confirmation that the
    /// lobby closed (no lobby answers).
    pub(crate) fn follow_confirmation(&mut self) {
        let closed = match &self.dialog {
            Dialog::Confirm(open) => self.session.confirmation() != Some(open),
            Dialog::Land(open) => self.lobby.land_confirmation() != Some(open),
            Dialog::RemoveFile(open) => self.lobby.remove_confirmation() != Some(open),
            Dialog::RemoveDocument(open) => self.lobby.document_removal() != Some(open),
            _ => false,
        };
        if closed {
            self.dialog = Dialog::Closed;
        }
    }

    /// Now on the window's clock: seconds since the epoch and the local zone's offset from UTC.
    /// A scene fixes both.
    pub fn now(&self) -> (f64, i32) {
        if let Some(pinned) = self.pinned {
            return pinned;
        }
        let now = console::record::clock::seconds(std::time::SystemTime::now());
        let offset = rune::time::LocalTime::at((now * 1000.0) as i64).offset;
        (now, offset)
    }
}

/// The press in words, for its toast.
pub fn press_words(press: &Press) -> String {
    match press {
        Press::Pause => "Pause".to_string(),
        Press::Resume => "Resume".to_string(),
        Press::Stop => "Stop".to_string(),
        Press::Restart => "Restart".to_string(),
        Press::Close => "End session".to_string(),
        Press::Approve => "Approve".to_string(),
        Press::Mode(mode) => format!("Mode {}", mode.as_str()),
        Press::Extend { .. } => "Extend".to_string(),
        Press::Think { .. } => "Thought".to_string(),
        Press::Answer { id, .. } => format!("Answer to {id}"),
    }
}

/// The Extend press from the form's two fields. An empty field is zero.
pub fn extend_press(dollars: &str, ticks: &str) -> Result<Press, String> {
    let dollars = dollars.trim().trim_start_matches('$');
    let usd = if dollars.is_empty() {
        0.0
    } else {
        dollars
            .parse::<f64>()
            .map_err(|_| format!("{dollars} is not an amount of dollars"))?
    };
    let ticks = ticks.trim();
    let ticks = if ticks.is_empty() {
        0
    } else {
        ticks
            .parse::<u64>()
            .map_err(|_| format!("{ticks} is not a whole number of ticks"))?
    };
    Ok(Press::Extend { usd, ticks })
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
