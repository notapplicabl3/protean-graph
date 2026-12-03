//! The threads of each home, with the capability
//! `chat_threads`. Every event goes through the lobby's one `apply`, and nothing here performs IO.
//!
//! - The list: `GET /chat/threads`, read when the tab opens, after each answer and each meta
//!   write, and when the lobby comes back. A read replaces the list whole: the app owns no truth.
//!   A thread that this app asked in, and that the list does not have yet, has a row from its own
//!   exchange.
//! - The open thread: the operator's pick; at the first list of a launch, the thread of the
//!   latest activity that is not archived, else `main` when it has no turn.
//! - A draft: New chat makes a client id in memory and opens it. No row exists and no call goes
//!   until its first send, which carries the id and so makes the thread. When the open
//!   conversation is a draft with an empty composer, New chat only focuses the composer.
//! - The marks: one for each row, by its own shape: a spinner while a question waits or its
//!   reply streams, a triangle when the last exchange failed, a dot for a reply that landed while
//!   its thread was not open. Opening the thread clears the dot.
//! - Rename, Pin, Archive: `POST /chat/thread/meta`, as `lobby_meta.rs` does it for a session,
//!   with the notice "Chat archived" and Undo. An archived thread refuses a send
//!   (`lobby_threads_meta.rs`).
//!
//! A lobby that does not list `chat_threads` has one thread for each session, `main`, and every
//! rule here gives the Chat tab of before.

use super::meta::{MetaNotice, MetaPress};
use super::{CHAT_CAPABILITY, Chat, ChatPhase, Lobby, LobbyEffect, LobbyPhase};
use crate::chat_key::{ChatHome, ChatKey, ThreadId};
use crate::controls::PressId;
use crate::models::ChatTurn;
use crate::models::chat::{ThreadIndex, ThreadSummary};
use crate::record::chat::SpendLine;
use crate::record::clock;
use crate::record::threads::{self as words, MarkKind};
use crate::wire::BrainError;
use std::collections::{HashMap, HashSet};

#[path = "lobby_threads_meta.rs"]
mod meta;

/// The capability of the thread routes and of `thread` on the chat and file routes.
pub const CHAT_THREADS_CAPABILITY: &str = "chat_threads";
/// The capability of the chat home: threads with no session (leg C2).
pub const CHAT_HOME_CAPABILITY: &str = "chat_home";

/// One row of the thread list.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreadRow {
    pub key: ChatKey,
    pub title: String,
    /// The last activity, in seconds since the epoch; `None` when no time is known.
    pub last: Option<f64>,
    pub pinned: bool,
    pub archived: bool,
    pub mark: Option<MarkKind>,
    /// The thread is the open one of its home.
    pub open: bool,
}

/// A home's list, in its order (Decision 4): the pinned threads, then the others by their last
/// activity, newest first; the archived threads apart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThreadList {
    pub pinned: Vec<ThreadRow>,
    pub recent: Vec<ThreadRow>,
    pub archived: Vec<ThreadRow>,
    /// The first list of the home has not landed yet.
    pub loading: bool,
    /// Why the latest read failed; cleared by the next one that lands.
    pub read_error: Option<String>,
}

impl ThreadList {
    /// The rows that the list shows, in their order: pinned, then recent.
    pub fn shown(&self) -> impl Iterator<Item = &ThreadRow> {
        self.pinned.iter().chain(&self.recent)
    }

    /// The search: the rows of each group whose title holds `query`, trimmed, in any case, each
    /// group in its order. An empty query keeps every row.
    pub fn filtered(&self, query: &str) -> ThreadList {
        let keep = |rows: &[ThreadRow]| -> Vec<ThreadRow> {
            let held = rows.iter().filter(|r| words::title_holds(&r.title, query));
            held.cloned().collect()
        };
        ThreadList {
            pinned: keep(&self.pinned),
            recent: keep(&self.recent),
            archived: keep(&self.archived),
            loading: self.loading,
            read_error: self.read_error.clone(),
        }
    }
}

/// What New chat did.
#[derive(Clone, Debug, PartialEq)]
pub enum NewChat {
    /// The open conversation is an empty draft already: only the focus moves to its composer.
    Focus(ChatKey),
    /// A new draft is open, with its new id. Nothing was sent.
    Opened(ChatKey),
}

impl NewChat {
    pub fn key(&self) -> &ChatKey {
        match self {
            NewChat::Focus(key) | NewChat::Opened(key) => key,
        }
    }
}

/// One home's list and choices.
#[derive(Clone, Debug, Default)]
struct HomeThreads {
    listed: Option<Vec<ThreadSummary>>,
    read_error: Option<String>,
    /// The read on its way: an older read that lands after it is dropped.
    asked: Option<u64>,
    /// The open thread; `None` until the first list lands or the operator picks one.
    open: Option<ThreadId>,
    /// The thread that the app remembered from its last launch, until the first list lands.
    remembered: Option<ThreadId>,
    /// Each listed thread's turns at the latest list, for the unread dot.
    turns: HashMap<ThreadId, i64>,
    unread: HashSet<ThreadId>,
    /// The cap of one chat of the home, from the latest list that landed.
    cap: Option<f64>,
}

/// The threads' part of the lobby.
#[derive(Clone, Debug, Default)]
pub(super) struct Threads {
    homes: HashMap<ChatHome, HomeThreads>,
    /// Each thread's meta write that waits for its answer: one at a time for a thread.
    pending: HashMap<ChatKey, (PressId, MetaPress)>,
    /// The thread that Undo unarchives, and whether it was open when the lobby archived it.
    undo: Option<(ChatKey, bool)>,
    notices: Vec<MetaNotice>,
    /// The ids that New chat made in this launch, and the latest clock that the tab gave.
    made: u64,
    clock: f64,
    /// The question chats that show now: the side panel's home (`Lobby::show_about`).
    pub(super) about_shown: Option<ChatHome>,
}

impl Lobby {
    /// Whether the lobby lists `chat_threads`: the header, the list and New chat show only then.
    pub fn serves_threads(&self) -> bool {
        self.supports(CHAT_THREADS_CAPABILITY)
    }

    /// Whether the lobby serves the threads of `home`: a session's with `chat_threads`, the chat
    /// home's with `chat_home` too, an aemorph's with `aemorphs` too, and the question chats of a
    /// chat with `chat_about` where it serves the chat's own home.
    pub(super) fn serves_home(&self, home: &ChatHome) -> bool {
        self.serves_threads()
            && match home {
                ChatHome::Session(_) => true,
                ChatHome::Home => self.supports(CHAT_HOME_CAPABILITY),
                ChatHome::Aemorph(_) => self.serves_aemorph_chats(),
                ChatHome::About(chat) => {
                    self.supports(super::about::CHAT_ABOUT_CAPABILITY)
                        && self.serves_home(&chat.home)
                }
            }
    }

    /// Whether a call of the conversation `key` can go to this lobby: `main` of a session
    /// always; any other thread only where the lobby serves its home's threads.
    pub(super) fn reaches(&self, key: &ChatKey) -> bool {
        (key.task().is_some() && key.thread.is_main()) || self.serves_home(&key.home)
    }

    /// The conversation that the Chat tab of `home` shows: `main` without `chat_threads`; else
    /// the open thread, `main` until the first list lands.
    pub fn open_key(&self, home: &ChatHome) -> ChatKey {
        let open = self
            .serves_home(home)
            .then(|| self.threads.homes.get(home)?.open.clone())
            .flatten();
        ChatKey {
            home: home.clone(),
            thread: open.unwrap_or_else(ThreadId::main),
        }
    }

    /// The first list of `home` has not landed: the tab shows that it loads, not an empty state.
    pub fn threads_loading(&self, home: &ChatHome) -> bool {
        self.serves_home(home)
            && self
                .threads
                .homes
                .get(home)
                .is_none_or(|h| h.listed.is_none() && h.read_error.is_none())
    }

    /// The cap of one chat of `home`, as its latest list gave it; `None` before a list, or when
    /// the latest list gave none.
    pub fn home_cap(&self, home: &ChatHome) -> Option<f64> {
        let state = self
            .threads
            .homes
            .get(home)
            .filter(|_| self.serves_home(home));
        state.and_then(|h| h.cap)
    }

    /// The spend line of `key` (R34): the chat's own spend and cap (`Chat::spend`). A chat that
    /// its home's list does not have spent nothing yet: `$0.00` of its home's cap, else no line.
    /// A listed chat shows its line when its transcript is read.
    pub fn spend_line(&self, key: &ChatKey) -> Option<SpendLine> {
        if let Some((spent, cap)) = self.chats.get(key).and_then(Chat::spend) {
            return Some(SpendLine::new(spent, cap));
        }
        let new = self.thread_summary(key).is_none();
        let cap = self.home_cap(&key.home).filter(|_| new)?;
        Some(SpendLine::new(0.0, Some(cap)))
    }

    /// The listed thread of `key`, as `GET /chat/threads` last gave it.
    pub fn thread_summary(&self, key: &ChatKey) -> Option<&ThreadSummary> {
        let listed = self.threads.homes.get(&key.home)?.listed.as_ref()?;
        listed.iter().find(|t| t.id == key.thread.as_str())
    }

    /// The thread is archived: its composer is closed, and the lobby refuses a send.
    pub fn is_archived(&self, key: &ChatKey) -> bool {
        self.serves_home(&key.home) && self.thread_summary(key).is_some_and(|t| t.archived)
    }

    /// A draft: the list landed and does not have the thread, and this app has no turn of it.
    /// It has no row and no menu, and its title is "New chat".
    pub fn is_draft(&self, key: &ChatKey) -> bool {
        let landed = self
            .threads
            .homes
            .get(&key.home)
            .is_some_and(|h| h.listed.is_some());
        self.serves_home(&key.home)
            && landed
            && self.thread_summary(key).is_none()
            && self
                .chats
                .get(key)
                .is_none_or(|c| c.turn_count() == 0 && *c.phase() == ChatPhase::Idle)
    }

    /// A draft that New chat made: a client id that no call named yet. Its transcript is not
    /// read. A session's `main` with no turn is read as before threads: its spend line comes from
    /// that read.
    pub fn is_new_thread(&self, key: &ChatKey) -> bool {
        !(key.task().is_some() && key.thread.is_main()) && self.is_draft(key)
    }

    /// A thread's title (Decision 2): the list's, else the first line of its first question that
    /// this app holds, else "New chat" for a draft.
    pub fn thread_title(&self, key: &ChatKey) -> String {
        if let Some(listed) = self.thread_summary(key)
            && !listed.title.trim().is_empty()
        {
            return listed.title.trim().to_string();
        }
        let asked = self
            .chats
            .get(key)
            .map(Chat::turns)
            .and_then(|turns| turns.into_iter().find(ChatTurn::is_operator));
        match asked.and_then(|t| t.text) {
            Some(text) => words::first_line_title(&text),
            None => words::NEW_CHAT.to_string(),
        }
    }

    /// The one state mark of a thread (Decision 5). This app's own exchange is newer than the
    /// list, so it decides when the app holds the thread; else the list's `state`.
    pub fn thread_mark(&self, key: &ChatKey) -> Option<MarkKind> {
        let chat = self.chats.get(key);
        if chat.is_some_and(Chat::is_asking) {
            return Some(MarkKind::Streaming);
        }
        let listed = self.thread_summary(key);
        let held = chat.is_some_and(|c| c.log().is_some() || *c.phase() != ChatPhase::Idle);
        let failed = match chat.filter(|_| held) {
            Some(chat) => ended_in_failure(chat),
            None if listed.is_some_and(ThreadSummary::is_asking) => {
                return Some(MarkKind::Streaming);
            }
            None => listed.is_some_and(ThreadSummary::is_failed),
        };
        let unread = self
            .threads
            .homes
            .get(&key.home)
            .is_some_and(|h| h.unread.contains(&key.thread));
        if failed {
            Some(MarkKind::Failed)
        } else if unread {
            Some(MarkKind::Unread)
        } else {
            None
        }
    }

    /// The list of `home` from the latest read and this app's own exchanges.
    pub fn thread_list(&self, home: &ChatHome) -> ThreadList {
        let mut list = ThreadList {
            loading: self.threads_loading(home),
            ..ThreadList::default()
        };
        if !self.serves_home(home) {
            return list;
        }
        let state = self.threads.homes.get(home);
        list.read_error = state.and_then(|h| h.read_error.clone());
        let open = self.open_key(home);
        let shown = self.home_shown(home);
        let row = |key: ChatKey, last: Option<f64>, pinned: bool, archived: bool| ThreadRow {
            title: self.thread_title(&key),
            mark: self.thread_mark(&key),
            open: shown && key == open,
            key,
            last,
            pinned,
            archived,
        };
        let listed = state.and_then(|h| h.listed.as_deref()).unwrap_or_default();
        let mut rows: Vec<ThreadRow> = listed
            .iter()
            .filter_map(|t| {
                let key = ChatKey {
                    home: home.clone(),
                    thread: ThreadId::parse(&t.id)?,
                };
                let local = self.chats.get(&key).and_then(local_last);
                let last = match (clock::unix(&t.last), local) {
                    (Some(listed), Some(local)) => Some(listed.max(local)),
                    (listed, local) => listed.or(local),
                };
                Some(row(key, last, t.pinned, t.archived))
            })
            .collect();
        // A thread that this app asked in, and that the list does not have yet.
        let mut own: Vec<&ChatKey> = self
            .chats
            .iter()
            .filter(|(key, chat)| {
                key.home == *home && chat.turn_count() > 0 && self.thread_summary(key).is_none()
            })
            .map(|(key, _)| key)
            .collect();
        own.sort();
        for key in own {
            let last = self.chats.get(key).and_then(local_last);
            rows.push(row(key.clone(), last, false, false));
        }
        rows.sort_by(|a, b| {
            b.last
                .partial_cmp(&a.last)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.key.thread.cmp(&a.key.thread))
        });
        for row in rows {
            match (row.archived, row.pinned) {
                (true, _) => list.archived.push(row),
                (false, true) => list.pinned.push(row),
                (false, false) => list.recent.push(row),
            }
        }
        list
    }

    /// The Chat tab opened on `home`: the list is read (with `chat_threads`), and the open
    /// conversation's transcript, once the first list landed. `now` is the window's clock, for
    /// the id of a draft.
    pub fn open_tab(&mut self, home: &ChatHome, now: f64) -> Vec<LobbyEffect> {
        self.threads.clock = now;
        let asked = self
            .threads
            .homes
            .get(home)
            .is_some_and(|h| h.asked.is_some());
        let mut effects = if asked {
            Vec::new()
        } else {
            self.read_threads(home)
        };
        if !self.threads_loading(home) {
            effects.extend(self.open_chat(&self.open_key(home)));
        }
        effects
    }

    /// The tab shows `home`: the list is read once when nothing read it yet, and the open
    /// conversation's transcript once, after the first list.
    pub fn follow_tab(&mut self, home: &ChatHome, now: f64) -> Vec<LobbyEffect> {
        self.threads.clock = now;
        let read = self
            .threads
            .homes
            .get(home)
            .is_some_and(|h| h.listed.is_some() || h.read_error.is_some() || h.asked.is_some());
        let mut effects = if read {
            Vec::new()
        } else {
            self.read_threads(home)
        };
        if !self.threads_loading(home) {
            effects.extend(self.follow_chat(&self.open_key(home)));
        }
        effects
    }

    /// A press on a row: its thread opens, its dot clears, and its transcript is read again.
    pub fn open_thread(&mut self, key: &ChatKey) -> Vec<LobbyEffect> {
        if !self.serves_home(&key.home) {
            return Vec::new();
        }
        let home = self.threads.homes.entry(key.home.clone()).or_default();
        home.open = Some(key.thread.clone());
        home.unread.remove(&key.thread);
        self.place_on(&key.home);
        self.open_chat(key)
    }

    /// New chat (Decision 3): a draft with a new id opens, and nothing is sent. When the open
    /// conversation is a draft already and its composer is `empty` (no words, no file), only
    /// the focus moves. `now` is seconds since the epoch, for the id.
    pub fn new_chat(&mut self, home: &ChatHome, empty: bool, now: f64) -> Option<NewChat> {
        if !self.serves_home(home) || self.threads_loading(home) {
            return None;
        }
        let open = self.open_key(home);
        let files = self.draft(&crate::attach::Composer::Chat(open.clone()));
        let empty = empty && files.is_none_or(|d| d.files().is_empty());
        self.place_on(home);
        if self.is_draft(&open) && empty {
            return Some(NewChat::Focus(open));
        }
        self.threads.clock = now;
        let key = self.fresh_draft(home);
        self.threads.homes.entry(home.clone()).or_default().open = Some(key.thread.clone());
        Some(NewChat::Opened(key))
    }

    /// A new id that no listed thread and no conversation of this app has.
    fn fresh_draft(&mut self, home: &ChatHome) -> ChatKey {
        loop {
            self.threads.made += 1;
            let key = ChatKey {
                home: home.clone(),
                thread: ThreadId::fresh(self.threads.clock, self.threads.made),
            };
            if self.thread_summary(&key).is_none() && !self.chats.contains_key(&key) {
                return key;
            }
        }
    }

    /// The thread to open when the open one goes (an archive) or none was picked: the latest
    /// activity that is not archived, else `main` when it has no turn, else a new draft.
    fn default_thread(&mut self, home: &ChatHome, not: Option<&ThreadId>) -> ThreadId {
        let listed = self.threads.homes.get(home).and_then(|h| h.listed.as_ref());
        let first = listed.and_then(|l| {
            l.iter()
                .filter(|t| !t.archived && Some(t.id.as_str()) != not.map(ThreadId::as_str))
                .find_map(|t| ThreadId::parse(&t.id))
        });
        let main_listed = listed.is_some_and(|l| l.iter().any(|t| t.id == crate::chat_key::MAIN));
        match first {
            Some(thread) => thread,
            None if !main_listed && home.task().is_some() => ThreadId::main(),
            None => self.fresh_draft(home).thread,
        }
    }

    /// The thread of `home` that the app remembered across a restart. The first list of the home
    /// opens it when the list has it and does not mark it archived; else the rule of today
    /// (`default_thread`). Once a thread is open, by the first list or by the operator, it changes
    /// nothing.
    pub fn remember_thread(&mut self, home: &ChatHome, thread: ThreadId) {
        let state = self.threads.homes.entry(home.clone()).or_default();
        if state.open.is_none() {
            state.remembered = Some(thread);
        }
    }

    /// The remembered thread of `home`, once, when the list has it and it is not archived.
    fn remembered_thread(&mut self, home: &ChatHome) -> Option<ThreadId> {
        let state = self.threads.homes.get_mut(home)?;
        let thread = state.remembered.take()?;
        let listed = state.listed.as_deref().unwrap_or_default();
        let open = listed
            .iter()
            .any(|t| t.id == thread.as_str() && !t.archived);
        open.then_some(thread)
    }

    /// A reply landed in `key`: when the thread is not the open one of its home, or its home is
    /// question chats that do not show (`Lobby::show_about`), it is unread.
    pub(super) fn mark_unread(&mut self, key: &ChatKey) {
        if !self.serves_home(&key.home) || self.in_view(key) {
            return;
        }
        let home = self.threads.homes.entry(key.home.clone()).or_default();
        home.unread.insert(key.thread.clone());
    }

    /// Whether a thread of `home` has a reply that the operator has not seen.
    pub(super) fn has_unread(&self, home: &ChatHome) -> bool {
        let state = self.threads.homes.get(home);
        state.is_some_and(|h| !h.unread.is_empty())
    }

    /// The open thread of `home` comes into view: its dot clears.
    pub(super) fn seen_open(&mut self, home: &ChatHome) {
        let open = self.open_key(home).thread;
        if let Some(state) = self.threads.homes.get_mut(home) {
            state.unread.remove(&open);
        }
    }

    /// A new read of `home`'s list; nothing when no lobby that serves its threads answers.
    pub(super) fn read_threads(&mut self, home: &ChatHome) -> Vec<LobbyEffect> {
        if self.phase != LobbyPhase::Attached
            || !self.supports(CHAT_CAPABILITY)
            || !self.serves_home(home)
        {
            return Vec::new();
        }
        self.presses += 1;
        let ticket = self.presses;
        self.threads.homes.entry(home.clone()).or_default().asked = Some(ticket);
        vec![LobbyEffect::FetchThreads {
            home: home.clone(),
            ticket,
        }]
    }

    /// The list of `home` is read once, when nothing read it yet.
    pub(super) fn follow_list(&mut self, home: &ChatHome) -> Vec<LobbyEffect> {
        let state = self.threads.homes.get(home);
        let read = state.is_some_and(|h| h.listed.is_some() || h.read_error.is_some());
        if read || state.is_some_and(|h| h.asked.is_some()) {
            return Vec::new();
        }
        self.read_threads(home)
    }

    /// The lobby is attached again: each list that was read is read once more.
    pub(super) fn read_threads_again(&mut self) -> Vec<LobbyEffect> {
        let mut homes: Vec<ChatHome> = self
            .threads
            .homes
            .iter()
            .filter(|(_, h)| h.asked.is_none() && (h.listed.is_some() || h.read_error.is_some()))
            .map(|(home, _)| home.clone())
            .collect();
        homes.sort();
        homes
            .iter()
            .flat_map(|home| self.read_threads(home))
            .collect()
    }

    /// A read of the list landed: it replaces the list whole. A listed thread whose turns grew
    /// since the latest list, and that is not open, is unread; the first list of a launch marks
    /// none. At the first list the open thread is chosen, and its transcript is read when the
    /// home shows.
    pub(super) fn threads_fetched(
        &mut self,
        home: ChatHome,
        ticket: u64,
        result: Result<ThreadIndex, BrainError>,
    ) -> Vec<LobbyEffect> {
        let state = self.threads.homes.entry(home.clone()).or_default();
        if state.asked != Some(ticket) {
            return Vec::new();
        }
        state.asked = None;
        let index = match result {
            Ok(index) => index,
            Err(error) => {
                state.read_error = Some(error.to_string());
                let first = state.open.is_none();
                return if first && self.home_shown(&home) {
                    self.follow_chat(&self.open_key(&home))
                } else {
                    Vec::new()
                };
            }
        };
        let open = state.open.clone();
        let before = state.listed.is_some();
        let mut grew = Vec::new();
        for thread in &index.threads {
            let Some(id) = ThreadId::parse(&thread.id) else {
                continue;
            };
            let known = self.chats.contains_key(&ChatKey {
                home: home.clone(),
                thread: id.clone(),
            });
            let more = match state.turns.get(&id) {
                Some(seen) => thread.turns > *seen,
                None => before && !known,
            };
            if more && open.as_ref() != Some(&id) {
                grew.push(id.clone());
            }
            state.turns.insert(id, thread.turns);
        }
        state.unread.extend(grew);
        state.cap = index.chat_max_usd;
        state.listed = Some(index.threads);
        state.read_error = None;
        if open.is_some() {
            return Vec::new();
        }
        let chosen = match self.remembered_thread(&home) {
            Some(thread) => thread,
            None => self.default_thread(&home, None),
        };
        self.threads.homes.entry(home.clone()).or_default().open = Some(chosen);
        // The transcript of a home of Chat mode that the page does not show waits for a press.
        if !self.home_shown(&home) {
            return Vec::new();
        }
        self.follow_chat(&self.open_key(&home))
    }

    /// A chat of the chat home moved into the aemorph `aemorph` (a start from a chat): it leaves
    /// the chat home's list and this app's copy of it at once, so the loose list no longer has it,
    /// and it is the open chat of the aemorph. When it was the open chat of the chat home, the
    /// next one opens there. Both lists are read again.
    pub(super) fn chat_moved(&mut self, from: &ChatKey, aemorph: &str) -> Vec<LobbyEffect> {
        let to = ChatHome::Aemorph(aemorph.to_string());
        let mut was_open = false;
        if let Some(home) = self.threads.homes.get_mut(&from.home) {
            if let Some(listed) = home.listed.as_mut() {
                listed.retain(|t| t.id != from.thread.as_str());
            }
            home.turns.remove(&from.thread);
            home.unread.remove(&from.thread);
            was_open = home.open.as_ref() == Some(&from.thread);
        }
        if was_open {
            let next = self.default_thread(&from.home, Some(&from.thread));
            self.threads
                .homes
                .entry(from.home.clone())
                .or_default()
                .open = Some(next);
        }
        self.chats.remove(from);
        self.threads.homes.entry(to.clone()).or_default().open = Some(from.thread.clone());
        let mut effects = self.read_threads(&from.home);
        effects.extend(self.read_threads(&to));
        effects
    }
}

/// The last exchange of `chat` failed: its stream was cut, its last seat turn has no answer, or
/// its last turn is a question with no seat turn after it and none is on its way.
fn ended_in_failure(chat: &Chat) -> bool {
    if chat.cut().is_some() {
        return true;
    }
    let count = chat.turn_count();
    match count.checked_sub(1).and_then(|at| chat.turn(at)) {
        Some(turn) if turn.is_operator() => !chat.is_asking(),
        Some(turn) => turn.failed(),
        None => false,
    }
}

/// The time of this app's latest activity in `chat`: its question on its way, else the
/// transcript's last turn.
fn local_last(chat: &Chat) -> Option<f64> {
    match chat.phase() {
        ChatPhase::Asking { since, .. } | ChatPhase::Streaming { since, .. } => Some(*since),
        _ => {
            let at = chat.log()?.turns.last()?;
            clock::unix(&at.when)
        }
    }
}

#[cfg(test)]
#[path = "lobby_threads_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "lobby_threads_home_tests.rs"]
mod home_tests;

#[cfg(test)]
#[path = "lobby_threads_cap_tests.rs"]
mod cap_tests;
