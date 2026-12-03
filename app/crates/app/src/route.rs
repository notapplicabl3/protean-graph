//! What the main pane shows, and what opens where: Home, the live session's page, the record of
//! one session that the lobby reads, Settings, or the Chat page of Chat mode. A route of a session
//! or Home is Build mode; the Chat page is Chat mode; Settings keeps the mode
//! (`State::enter_route`).

use crate::state::State;
use console::lobby::HomePage;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    /// The composer that starts a session.
    Home,
    /// The page of the session that `state/current` names, live or not.
    Live,
    /// The record of one session, as the lobby gives it.
    Record(String),
    /// The settings and profile page.
    Settings,
    /// The Chat page: the open chat of the lobby's chat home, which belongs to no session. No
    /// session's key, menu item or press acts on it (`State::page_task` is `None`).
    Chat,
}

impl Route {
    /// The toolbar's title for this route: on a session page and a record, the session's title
    /// by the lobby's rule (its title with `meta`, else the first line of the seed).
    pub fn title(&self, s: &State) -> String {
        match self {
            Route::Home => "Home".to_string(),
            Route::Live => match s.session.snapshot() {
                Some(snapshot) => s.lobby.title_for(&snapshot.task, &thought_of(snapshot)),
                None => "Session".to_string(),
            },
            Route::Record(task) => match s.lobby.record(task) {
                Some(Ok(snapshot)) => s.lobby.title_for(task, &thought_of(snapshot)),
                _ => task.clone(),
            },
            Route::Settings => "Settings".to_string(),
            Route::Chat => match s.lobby.home_page() {
                HomePage::Draft(_) => console::record::threads::NEW_CHAT.to_string(),
                HomePage::Conversation(key) => s.lobby.thread_title(&key),
                HomePage::Aemorph(id) => s.lobby.aemorph_name(&id),
                _ => console::record::modes::label(console::modes::AppMode::Chat).to_string(),
            },
        }
    }
}

/// The seed thought of a snapshot.
pub fn thought_of(snapshot: &console::Snapshot) -> String {
    snapshot
        .thought
        .as_ref()
        .map(|t| t.thought.clone())
        .unwrap_or_default()
}

/// The first line of `text`, or `fallback` when it has none.
pub fn one_line(text: &str, fallback: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty());
    line.unwrap_or(fallback).to_string()
}

impl State {
    /// Opens a route. A record route asks the lobby for the record and one page of its log.
    pub fn open(&mut self, route: Route) {
        if let Route::Record(task) = &route {
            let effects = self.lobby.open_record(task);
            self.run_lobby(effects);
        }
        self.open_select = None;
        self.enter_route(&route);
        self.route = route;
        self.follow_home();
        // A page whose panel shows Chat, and the Chat page, read the transcript again.
        self.open_chat();
    }

    /// A sidebar row: the live session opens its page, any other its record.
    pub fn open_row(&mut self, task: &str, live: bool) {
        self.open(if live {
            Route::Live
        } else {
            Route::Record(task.to_string())
        });
    }

    /// Settings (the sidebar's gear, the foot's name, Settings… and ⌘,): the page in the main
    /// pane; the Search panel closes. A sidebar row leaves it as it leaves any page.
    pub fn open_settings(&mut self) {
        self.close_shell_panels();
        self.open(Route::Settings);
    }

    /// New session (the sidebar row and ⌘N): Home, with the composer focused.
    pub fn new_session(&mut self) {
        self.open(Route::Home);
        self.home.draft.focused = true;
    }
}

#[cfg(test)]
#[path = "route_tests.rs"]
mod tests;
