//! The scenes of a session's title, pin and archive mark, from the fixture `lobby-meta.json` (a
//! lobby that lists `meta`, written to the contract's keys), the thinking session, and the
//! library's own presses with the lobby's answers applied in place: no lobby, no brain. As every
//! scene, each sets the phase and its drivers never start.

use super::{attach, fresh, lobby_with, stream_lines, thinking};
use crate::route::Route;
use crate::state::State;
use console::SessionIndex;
use console::lobby::{LobbyEvent, LobbyStep, MetaPress};
use console::models::meta::SessionMeta;

const META: &str = include_str!("../../console/fixtures/lobby-meta.json");

/// The live session: pinned, with the title "Hello file in one line".
pub const LIVE: &str = "task-20261018T090000";
/// A pinned session with the title "Tick band drift".
pub const TICKS: &str = "task-20261022T180000";
/// A session in the group of `protean-mac`, with no title.
pub const VIEWER: &str = "task-20261021T120000";
/// An archived session with the title "Ledger formats".
pub const LEDGER: &str = "task-20261019T150000";

/// The fixture's index: six sessions, two pinned, two archived.
pub fn meta_index() -> SessionIndex {
    serde_json::from_str(META).unwrap_or_default()
}

/// The thinking session attached and its page open, under `index`: its row is pinned, renamed
/// and selected.
fn live_under(s: &mut State, index: SessionIndex) {
    fresh(s);
    s.lobby = lobby_with(index);
    attach(s, thinking(), &stream_lines());
    s.route = Route::Live;
}

/// `press` on `task` through the library, and the lobby's answer `meta` to it. Nothing goes out.
pub fn answered(s: &mut State, task: &str, press: MetaPress, meta: SessionMeta) {
    if let LobbyStep::Sent { id, .. } = s.lobby.meta_press(task, press) {
        s.lobby.apply(LobbyEvent::MetaSet {
            id,
            task: task.to_string(),
            result: Ok(meta),
        });
    }
    s.lobby_queued.clear();
}

/// The Pinned group with two renamed sessions, the live one selected with its More button; the
/// groups by project under it, then the Archived row with its count.
pub fn sidebar_pinned(s: &mut State) {
    live_under(s, meta_index());
}

/// The menu of a row in the group of `protean-mac`, open under its More button: Rename, Pin,
/// Archive.
pub fn sidebar_menu(s: &mut State) {
    sidebar_pinned(s);
    s.toggle_row_menu(VIEWER);
}

/// Rename in place: the title of a pinned row is a field, its text selected.
pub fn sidebar_rename(s: &mut State) {
    sidebar_pinned(s);
    s.start_rename(TICKS);
}

/// The lobby answered an Archive: the notice "Session archived" with Undo, and the Archived
/// panel open with its two sessions.
pub fn sidebar_archived(s: &mut State) {
    let mut index = meta_index();
    for row in &mut index.sessions {
        if row.task == LEDGER {
            row.archived = false;
        }
    }
    live_under(s, index);
    let meta = SessionMeta {
        title: Some("Ledger formats".to_string()),
        pinned: false,
        archived: true,
    };
    answered(s, LEDGER, MetaPress::Archive, meta);
    s.toggle_archived();
}

/// The Search panel over the live page, on a query that the seed and the standing hold: two
/// archived sessions with their mark, and one that only its standing names.
pub fn search_archived(s: &mut State) {
    sidebar_pinned(s);
    s.toggle_search();
    s.shell.query = rune::TextEdit::new("budget");
    s.shell.query.focused = true;
}

#[cfg(test)]
#[path = "scenes_sidebar_tests.rs"]
mod tests;
