//! A session's title, pin and archive mark (`POST /session/meta`, the capability `meta`), by
//! the rules S61, S63 to S69 and S72, as later rulings change them (no groups by time, no
//! Delete, a search of what `/sessions` carries).
//!
//! - The title: the operator's title, else the first line of the seed, else the session id.
//! - The sidebar's list: a Pinned group first, then the groups by project without the pinned
//!   and the archived sessions, then the archived sessions, which show in no group.
//! - The presses Rename, Pin or Unpin, Archive or Unarchive: each goes through `meta_press`,
//!   which mirrors the refusals that the app can see first. A press is pending until the lobby
//!   answers, and the local list changes only from the lobby's answer and the next `/sessions`.
//! - Undo: the last session that the lobby archived on a press, until the operator dismisses
//!   the notice or archives another session. One Undo press unarchives it.
//!
//! Without `meta` in the lobby's capabilities every rule gives the sidebar of before: the seed's
//! first line, the groups by project, the search of the seed, the project and the id.

use super::{Lobby, LobbyEffect, LobbyPhase, LobbyStep, SidebarGroup, group_by_project, wire_time};
use crate::controls::PressId;
use crate::models::SessionSummary;
use crate::models::meta::SessionMeta;
use crate::wire::{BrainError, MetaChange};
use std::collections::HashMap;

/// The capability string of `POST /session/meta` and of the three keys of a summary.
pub const META_CAPABILITY: &str = "meta";
/// The longest title, in characters, after its outer white space is removed.
pub const TITLE_LIMIT: usize = 120;

/// The head of the group of pinned sessions.
pub const PINNED: &str = "Pinned";
/// The row of the archived sessions, and the mark of an archived session in the results.
pub const ARCHIVED: &str = "Archived";
/// The head of the Archived panel.
pub const ARCHIVED_SESSIONS: &str = "Archived sessions";
/// The notice after an archive, and its press.
pub const SESSION_ARCHIVED: &str = "Session archived";
pub const UNDO: &str = "Undo";

/// One item of a session's menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetaItem {
    Rename,
    Pin,
    Unpin,
    Archive,
    Unarchive,
}

impl MetaItem {
    /// The item's name in a row's menu.
    pub fn label(self) -> &'static str {
        match self {
            MetaItem::Rename => "Rename",
            MetaItem::Pin => "Pin",
            MetaItem::Unpin => "Unpin",
            MetaItem::Archive => "Archive",
            MetaItem::Unarchive => "Unarchive",
        }
    }

    /// The item's name in the File menu.
    pub fn menu_title(self) -> &'static str {
        match self {
            MetaItem::Rename => "Rename Session…",
            MetaItem::Pin => "Pin Session",
            MetaItem::Unpin => "Unpin Session",
            MetaItem::Archive => "Archive Session",
            MetaItem::Unarchive => "Unarchive Session",
        }
    }

    /// The press of an item that sends at once; `None` for Rename, which opens the field first.
    pub fn press(self) -> Option<MetaPress> {
        match self {
            MetaItem::Rename => None,
            MetaItem::Pin => Some(MetaPress::Pin),
            MetaItem::Unpin => Some(MetaPress::Unpin),
            MetaItem::Archive => Some(MetaPress::Archive),
            MetaItem::Unarchive => Some(MetaPress::Unarchive),
        }
    }
}

/// The items of a session's menu, in their order (S66, S67): Rename, Pin or Unpin, Archive. An
/// archived session shows in no group, so it has Unarchive only.
pub fn items(summary: &SessionSummary) -> Vec<MetaItem> {
    if summary.archived {
        return vec![MetaItem::Unarchive];
    }
    let pin = if summary.pinned {
        MetaItem::Unpin
    } else {
        MetaItem::Pin
    };
    vec![MetaItem::Rename, pin, MetaItem::Archive]
}

/// A press that writes a session's title, pin or archive mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MetaPress {
    /// The new title; an empty one removes the title.
    Rename(String),
    Pin,
    Unpin,
    Archive,
    Unarchive,
}

impl MetaPress {
    /// The press in words, for its notice.
    pub fn words(&self) -> &'static str {
        match self {
            MetaPress::Rename(_) => "Rename",
            MetaPress::Pin => "Pin",
            MetaPress::Unpin => "Unpin",
            MetaPress::Archive => "Archive",
            MetaPress::Unarchive => "Unarchive",
        }
    }

    /// The one key that the press changes: only it goes on the wire.
    pub fn change(&self) -> MetaChange {
        let mut change = MetaChange::default();
        match self {
            MetaPress::Rename(text) => change.title = Some(text.trim().to_string()),
            MetaPress::Pin => change.pinned = Some(true),
            MetaPress::Unpin => change.pinned = Some(false),
            MetaPress::Archive => change.archived = Some(true),
            MetaPress::Unarchive => change.archived = Some(false),
        }
        change
    }
}

/// The first line of `text` with words, or `fallback` when it has none.
pub fn first_line(text: &str, fallback: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty());
    line.unwrap_or(fallback).to_string()
}

/// A session's title (S61): with `meta`, the operator's title when it has words; else the first
/// line of the seed; else the session id.
pub fn title(summary: &SessionSummary, meta: bool) -> String {
    let named = summary.title.as_deref().map(str::trim);
    match named.filter(|t| meta && !t.is_empty()) {
        Some(title) => title.to_string(),
        None => first_line(&summary.thought, &summary.task),
    }
}

/// The mark of a search result: `Archived` for an archived session with `meta`.
pub fn mark(summary: &SessionSummary, meta: bool) -> Option<&'static str> {
    (meta && summary.archived).then_some(ARCHIVED)
}

/// The sidebar's sessions, in their order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SidebarList {
    /// Every pinned session that is not archived, newest first; empty without `meta`.
    pub pinned: Vec<SessionSummary>,
    /// The groups by project (`group_by_project`), without the pinned and archived sessions.
    pub groups: Vec<SidebarGroup>,
    /// The archived sessions, newest first; empty without `meta`.
    pub archived: Vec<SessionSummary>,
}

impl SidebarList {
    /// How many sessions the list shows under its heading: the pinned and the grouped ones; the
    /// archived ones are apart.
    pub fn shown(&self) -> usize {
        let grouped: usize = self.groups.iter().map(|g| g.rows.len()).sum();
        self.pinned.len() + grouped
    }
}

/// The sidebar's list of `sessions` (S63). Without `meta`, every session in its project's group.
pub fn sidebar_list(sessions: &[SessionSummary], meta: bool) -> SidebarList {
    if !meta {
        return SidebarList {
            groups: group_by_project(sessions),
            ..SidebarList::default()
        };
    }
    let (archived, kept): (Vec<_>, Vec<_>) = sessions.iter().cloned().partition(|s| s.archived);
    let (pinned, rest): (Vec<_>, Vec<_>) = kept.into_iter().partition(|s| s.pinned);
    SidebarList {
        pinned: newest_first(pinned),
        groups: group_by_project(&rest),
        archived: newest_first(archived),
    }
}

/// The newest `created` first; a time that is not a wire time after every dated one; equal
/// times keep the lobby's order, as `group_by_project` sorts.
fn newest_first(mut rows: Vec<SessionSummary>) -> Vec<SessionSummary> {
    rows.sort_by(
        |a, b| match (wire_time(&a.created), wire_time(&b.created)) {
            (Some(x), Some(y)) => y.cmp(&x),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        },
    );
    rows
}

/// A press's outcome or refusal, for one toast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetaNotice {
    pub title: String,
    pub line: Option<String>,
}

impl MetaNotice {
    /// The lobby's answer to `press` that changed nothing, in its own words.
    pub(super) fn failed(press: &MetaPress, error: BrainError) -> MetaNotice {
        let what = press.words();
        match error {
            BrainError::Refused { error, .. } => MetaNotice {
                title: format!("{what}: refused"),
                line: Some(error),
            },
            BrainError::Endpoint(error) => MetaNotice {
                title: format!("{what} not sent"),
                line: Some(format!("no lobby: {error}")),
            },
            other => MetaNotice {
                title: "No answer from the lobby".to_string(),
                line: Some(format!("{what} may or may not have landed: {other}")),
            },
        }
    }
}

/// The meta presses on their way, Undo's session and the notices.
#[derive(Clone, Debug, Default)]
pub(super) struct Meta {
    /// Each session's write that waits for its answer: one at a time for a session.
    pending: HashMap<String, (PressId, MetaPress)>,
    /// The session that Undo unarchives.
    undo: Option<String>,
    notices: Vec<MetaNotice>,
}

impl Lobby {
    /// Whether the lobby lists `meta`: titles, pins and archives show only then.
    pub fn serves_meta(&self) -> bool {
        self.supports(META_CAPABILITY)
    }

    fn listed(&self, task: &str) -> Option<&SessionSummary> {
        self.index
            .as_ref()?
            .sessions
            .iter()
            .find(|s| s.task == task)
    }

    /// The sidebar's list from the latest index.
    pub fn sidebar_list(&self) -> SidebarList {
        let sessions = self.index.as_ref().map_or(&[][..], |i| &i.sessions[..]);
        sidebar_list(sessions, self.serves_meta())
    }

    /// The title of a listed session by the rule.
    pub fn title_of(&self, summary: &SessionSummary) -> String {
        title(summary, self.serves_meta())
    }

    /// The title of the session `task` with the seed `seed`: as the index lists it, else the
    /// first line of the seed.
    pub fn title_for(&self, task: &str, seed: &str) -> String {
        match self.listed(task) {
            Some(summary) if self.serves_meta() => self.title_of(summary),
            _ => first_line(seed, task),
        }
    }

    /// Home's "Current session" line: the session that `current` names, with its title by the
    /// rule; `None` when the index names none or does not list it.
    pub fn current_titled(&self) -> Option<(&SessionSummary, String)> {
        let summary = self.listed(self.index.as_ref()?.current.as_deref()?)?;
        Some((summary, self.title_of(summary)))
    }

    /// The title by the rule of a session that the index lists, for Home's Last session card
    /// (its memory line names the session); `None` when the index does not list it.
    pub fn listed_title(&self, task: &str) -> Option<String> {
        self.listed(task).map(|summary| self.title_of(summary))
    }

    /// The sidebar's Projects section: with `meta`, its status words do not count an archived
    /// session.
    pub fn project_rows(&self) -> Vec<crate::record::search::ProjectRow> {
        let sessions = self.index.as_ref().map_or(&[][..], |i| &i.sessions[..]);
        crate::record::search::projects_of(sessions, self.serves_meta())
    }

    /// The sessions that match `query` (S72), in the lobby's order, the archived ones included.
    /// Without `meta` the search of before.
    pub fn search(&self, query: &str) -> Vec<&SessionSummary> {
        let sessions = self.index.as_ref().map_or(&[][..], |i| &i.sessions[..]);
        crate::record::search::found(sessions, query, self.serves_meta())
    }

    /// The menu items of `task`: none without `meta` or for a session that is not listed.
    pub fn meta_items(&self, task: &str) -> Vec<MetaItem> {
        match self.listed(task) {
            Some(summary) if self.serves_meta() => items(summary),
            _ => Vec::new(),
        }
    }

    /// Whether a write of `task` waits for its answer.
    pub fn is_meta_pending(&self, task: &str) -> bool {
        self.meta.pending.contains_key(task)
    }

    /// Why `press` on `task` cannot go now; `None` when it can. The lobby still checks each.
    pub fn meta_refusal(&self, task: &str, press: &MetaPress) -> Option<String> {
        if task.is_empty() {
            return Some("no session named".to_string());
        }
        if !self.serves_meta() {
            return Some("this lobby does not keep titles, pins or archive marks".to_string());
        }
        if self.phase != LobbyPhase::Attached {
            return Some("no lobby is attached".to_string());
        }
        if let MetaPress::Rename(text) = press
            && text.trim().chars().count() > TITLE_LIMIT
        {
            return Some(format!("the title is longer than {TITLE_LIMIT} characters"));
        }
        if self.listed(task).is_none() {
            return Some(format!("no session {task}"));
        }
        if self.is_meta_pending(task) {
            return Some(format!(
                "a change to {task} is already waiting for its answer"
            ));
        }
        None
    }

    /// Whether a rename of `task` to `text` changes the title that shows: Return on the same
    /// words sends nothing.
    pub fn renames(&self, task: &str, text: &str) -> bool {
        let Some(summary) = self.listed(task) else {
            return true;
        };
        let text = text.trim();
        match summary.title.as_deref().map(str::trim) {
            Some(title) if !title.is_empty() => text != title,
            _ => !text.is_empty() && text != first_line(&summary.thought, &summary.task),
        }
    }

    /// A press on a session's title, pin or archive mark: `POST /session/meta` with the one key
    /// that it changes. An Archive ends the Undo of an earlier one; an Unarchive of Undo's
    /// session ends its Undo.
    pub fn meta_press(&mut self, task: &str, press: MetaPress) -> LobbyStep {
        if let Some(why) = self.meta_refusal(task, &press) {
            return LobbyStep::NotSent(why);
        }
        match press {
            MetaPress::Archive => self.meta.undo = None,
            MetaPress::Unarchive if self.meta.undo.as_deref() == Some(task) => {
                self.meta.undo = None
            }
            _ => {}
        }
        self.presses += 1;
        let id = PressId(self.presses);
        let change = press.change();
        self.meta.pending.insert(task.to_string(), (id, press));
        LobbyStep::Sent {
            id,
            effects: vec![LobbyEffect::Meta {
                id,
                task: task.to_string(),
                change,
            }],
        }
    }

    /// The session that the notice "Session archived" names, while the index lists it archived.
    pub fn archived_notice(&self) -> Option<&SessionSummary> {
        let task = self.meta.undo.as_deref()?;
        self.listed(task)
            .filter(|s| s.archived && self.serves_meta())
    }

    /// Undo on the notice: one Unarchive of its session. Nothing to undo sends nothing.
    pub fn undo_archive(&mut self) -> LobbyStep {
        let Some(task) = self.archived_notice().map(|s| s.task.clone()) else {
            return LobbyStep::NotSent("nothing to undo".to_string());
        };
        self.meta_press(&task, MetaPress::Unarchive)
    }

    /// The notice's close: Undo is gone.
    pub fn dismiss_archived(&mut self) {
        self.meta.undo = None;
    }

    /// The notices since the last call, each once.
    pub fn take_meta_notices(&mut self) -> Vec<MetaNotice> {
        std::mem::take(&mut self.meta.notices)
    }

    /// The lobby's answer: its three values go into the listed summary at once, and the next
    /// `/sessions` follows. A refusal changes nothing and says why in the lobby's words.
    pub(super) fn meta_answered(
        &mut self,
        id: PressId,
        task: String,
        result: Result<SessionMeta, BrainError>,
    ) -> Vec<LobbyEffect> {
        match self.meta.pending.get(&task) {
            Some((sent, _)) if *sent == id => {}
            _ => return Vec::new(),
        }
        let Some((_, press)) = self.meta.pending.remove(&task) else {
            return Vec::new();
        };
        let meta = match result {
            Ok(meta) => meta,
            Err(error) => {
                let refused = matches!(error, BrainError::Refused { .. });
                self.meta.notices.push(MetaNotice::failed(&press, error));
                // No answer: the write may have landed, so the list is read again.
                return if refused {
                    Vec::new()
                } else {
                    vec![LobbyEffect::Repoll]
                };
            }
        };
        if let Some(row) = self
            .index
            .as_mut()
            .and_then(|i| i.sessions.iter_mut().find(|s| s.task == task))
        {
            row.title = meta.title.clone();
            row.pinned = meta.pinned;
            row.archived = meta.archived;
        }
        if press == MetaPress::Archive && meta.archived {
            self.meta.undo = Some(task);
        }
        vec![LobbyEffect::Repoll]
    }
}

#[cfg(test)]
#[path = "lobby_meta_tests.rs"]
mod tests;
