//! The aemorphs of Chat mode (rules A1 to A6, A10, A19 and A20), with the
//! capability `aemorphs`. An aemorph is a folder of chats with an identity. Its chats are the
//! threads of the home `ChatHome::Aemorph(id)`, so their list, the open chat, a draft, the marks,
//! Rename, Pin and Archive of a chat are the rules of `lobby_threads.rs`, and a question is the
//! chat seat's call of `lobby_chat.rs`. What is their own is here:
//!
//! - The gate: the lobby lists `chat`, `chat_threads`, `chat_home` and `aemorphs`. Without it,
//!   no rule here changes what Chat mode shows.
//! - The list of aemorphs (`GET /aemorphs`): read when Chat mode shows, again by the rule that
//!   renews the chat home's list (after an answer and a meta write), and when the lobby comes
//!   back. When it lands, the chats of each aemorph whose activity changed are read.
//! - The place of the Chat page: a chat of the chat home, a chat of one aemorph, or the page of
//!   one aemorph. A press on a row, New chat and a page move it.
//! - The sidebar group (A1 to A5): the aemorphs that are not archived, the pinned ones first,
//!   then by their last activity; each with its chats. A search finds the chats of the aemorphs
//!   by title, each row with its aemorph's name (A4). The archived aemorphs and the archived
//!   chats of an aemorph are under the Archived row.
//! - The closed composer of a chat of an archived aemorph, and of a question chat about it.
//!
//! The menu of an aemorph (Rename, Pin, Archive with Undo) and a creation are in
//! `lobby_aemorph_meta.rs`. Nothing here performs IO.

use super::ChatRefusal;
use super::threads::{CHAT_HOME_CAPABILITY, ThreadRow};
use super::{Lobby, LobbyEffect, LobbyPhase, MetaNotice, MetaPress};
use crate::chat_key::{ChatHome, ChatKey, ThreadId};
use crate::controls::{PressId, TEXT_LIMIT};
use crate::models::aemorph::{
    Aemorph, AemorphEntry, AemorphIndex, AemorphMeta, AemorphSummary, AemorphText,
};
use crate::record::aemorph::PAGE_CLOSED;
use crate::record::clock;
use crate::record::threads::title_holds;
use crate::wire::{AemorphChange, BrainError};
use std::collections::HashMap;

/// The capability of the aemorph routes and of `aemorph` on the chat and file routes.
pub const AEMORPHS_CAPABILITY: &str = "aemorphs";

/// What the Chat page shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ChatPlace {
    /// The open chat of the chat home.
    #[default]
    Home,
    /// The open chat of the aemorph with this id.
    Chat(String),
    /// The page of the aemorph with this id.
    Page(String),
}

impl ChatPlace {
    /// The aemorph that the place is in: its page or one of its chats.
    pub fn aemorph(&self) -> Option<&str> {
        match self {
            ChatPlace::Home => None,
            ChatPlace::Chat(id) | ChatPlace::Page(id) => Some(id),
        }
    }
}

/// The IO of the aemorph routes.
#[derive(Clone, Debug, PartialEq)]
pub enum AemorphEffect {
    /// `GET /aemorphs`.
    List { ticket: u64 },
    /// `GET /aemorph?id=`.
    Read { aemorph: String, ticket: u64 },
    /// `POST /aemorphs`: only `Lobby::create_aemorph` asks for it.
    Create {
        id: PressId,
        name: String,
        about: String,
    },
    /// `POST /aemorph/meta`: only `Lobby::aemorph_press` asks for it.
    Meta {
        id: PressId,
        aemorph: String,
        change: AemorphChange,
    },
    /// `POST /aemorphs` with `from` (capability `aemorph_from`): only the sheet's confirm press
    /// asks for it. It answers with `AemorphEvent::Created`.
    CreateFrom {
        id: PressId,
        name: String,
        about: String,
        from: ThreadId,
    },
    /// `GET /aemorph/log?id=&entry=` (capability `aemorph_keeper`).
    Entry {
        aemorph: String,
        entry: i64,
        ticket: u64,
    },
    /// `POST /aemorph/text`: only `Lobby::save_text` asks for it.
    Text {
        id: PressId,
        aemorph: String,
        text: AemorphText,
        value: String,
    },
    /// `POST /aemorph/restore`: only `Lobby::restore_text` asks for it.
    Restore {
        id: PressId,
        aemorph: String,
        entry: i64,
        text: AemorphText,
    },
    /// `POST /aemorph/steer` (capability `aemorph_steer`): only `Lobby::send_steer` asks for it.
    Steer {
        id: PressId,
        aemorph: String,
        text: String,
    },
}

/// The answers of the aemorph routes.
#[derive(Clone, Debug, PartialEq)]
pub enum AemorphEvent {
    Listed {
        ticket: u64,
        result: Result<AemorphIndex, BrainError>,
    },
    Read {
        aemorph: String,
        ticket: u64,
        result: Result<Aemorph, BrainError>,
    },
    Created {
        id: PressId,
        result: Result<Aemorph, BrainError>,
    },
    MetaSet {
        id: PressId,
        aemorph: String,
        result: Result<AemorphMeta, BrainError>,
    },
    EntryRead {
        aemorph: String,
        entry: i64,
        ticket: u64,
        result: Result<AemorphEntry, BrainError>,
    },
    TextSet {
        id: PressId,
        aemorph: String,
        text: AemorphText,
        result: Result<Aemorph, BrainError>,
    },
    Restored {
        id: PressId,
        aemorph: String,
        text: AemorphText,
        result: Result<Aemorph, BrainError>,
    },
    Steered {
        id: PressId,
        aemorph: String,
        result: Result<Aemorph, BrainError>,
    },
}

/// One aemorph's row in the Chat sidebar.
#[derive(Clone, Debug, PartialEq)]
pub struct AemorphRow {
    pub id: String,
    pub name: String,
    pub pinned: bool,
    pub archived: bool,
    /// The last activity, in seconds since the epoch: the list's, or a newer one of its chats.
    pub last: Option<f64>,
    /// Its keeper writes its texts now.
    pub updating: bool,
    /// Its chats in their order: the pinned ones, then by last activity. The archived chats are
    /// under the sidebar's Archived row.
    pub chats: Vec<ThreadRow>,
    /// Its page shows now.
    pub selected: bool,
}

/// A chat of an aemorph as a row that names its aemorph: a search result, or an archived chat.
#[derive(Clone, Debug, PartialEq)]
pub struct FoundChat {
    pub row: ThreadRow,
    /// The aemorph's id and name.
    pub aemorph: String,
    pub name: String,
}

/// The aemorphs' part of the Chat sidebar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AemorphGroup {
    /// The aemorphs that are not archived: the pinned ones first, then by last activity, newest
    /// first. Empty during a search.
    pub rows: Vec<AemorphRow>,
    /// During a search: the chats of those aemorphs whose title holds the words, newest first.
    pub found: Vec<FoundChat>,
    /// The archived aemorphs, newest first. Empty during a search.
    pub archived: Vec<AemorphRow>,
    /// The archived chats of the aemorphs that are not archived, newest first. During a search,
    /// those whose title holds the words, and the found chats of the archived aemorphs.
    pub archived_chats: Vec<FoundChat>,
    /// With the keeper (`aemorph_keeper`), outside a search: no aemorph shows, so the group shows
    /// one quiet row "New aemorph…" (leg C3).
    pub offers_new: bool,
}

impl AemorphGroup {
    /// The group shows in the sidebar: it has a row, or it offers the first aemorph.
    pub fn shows(&self) -> bool {
        self.has_rows() || self.offers_new
    }

    /// The group has an aemorph's row or a found chat.
    pub fn has_rows(&self) -> bool {
        !self.rows.is_empty() || !self.found.is_empty()
    }

    /// How many rows the Archived row holds for the aemorphs.
    pub fn archived_count(&self) -> usize {
        self.archived.len() + self.archived_chats.len()
    }
}

/// The aemorphs' part of the lobby.
#[derive(Clone, Debug, Default)]
pub(super) struct Aemorphs {
    listed: Option<Vec<AemorphSummary>>,
    read_error: Option<String>,
    /// The list read on its way: an older read that lands after it is dropped.
    pub(super) asked: Option<u64>,
    /// Each aemorph's `last` and `chats` at the list that last read its chats.
    seen: HashMap<String, (String, i64)>,
    /// Each aemorph as `GET /aemorph` last gave it, or why it could not be read.
    pub(super) pages: HashMap<String, Result<Aemorph, String>>,
    /// Each aemorph whose page a read asked, with the ticket of its read on its way: a read with
    /// another ticket is dropped when it lands. `None`: no read is on its way.
    pub(super) pages_asked: HashMap<String, Option<u64>>,
    pub(super) place: ChatPlace,
    /// Each aemorph's meta write that waits for its answer: one at a time for an aemorph.
    pub(super) pending: HashMap<String, (PressId, MetaPress)>,
    /// The aemorph that Undo unarchives.
    pub(super) undo: Option<String>,
    pub(super) notices: Vec<MetaNotice>,
    /// The creation on its way, and the aemorph that the latest one made.
    pub(super) creating: Option<PressId>,
    pub(super) created: Option<Result<Aemorph, String>>,
    /// The sheet of New aemorph, and the latest start that it made (`lobby_aemorph_start.rs`).
    pub(super) sheet: Option<super::aemorph_start::StartSheet>,
    pub(super) started: Option<super::aemorph_start::Started>,
    /// The latest chat that a start moved, from its old key to its new key, once: the app moves
    /// the composer's words with it.
    pub(super) moved: Option<(ChatKey, ChatKey)>,
    /// The edits, the log, the restores and the read again while a keeper runs
    /// (`lobby_aemorph_keeper.rs`).
    pub(super) keeper: super::aemorph_keeper::Keeper,
    /// The field of Steer of each aemorph (`lobby_aemorph_steer.rs`).
    pub(super) steer: super::aemorph_steer::Steering,
}

impl Lobby {
    /// Whether the latest index serves aemorphs: `chat`, `chat_threads`, `chat_home` and
    /// `aemorphs`. A lobby that went away is judged by its last index.
    pub fn serves_aemorphs(&self) -> bool {
        self.serves_chat_home() && self.supports(AEMORPHS_CAPABILITY)
    }

    /// Whether the lobby serves the chats of an aemorph: the routes take `aemorph`.
    pub(super) fn serves_aemorph_chats(&self) -> bool {
        self.supports(CHAT_HOME_CAPABILITY) && self.supports(AEMORPHS_CAPABILITY)
    }

    /// The aemorphs as `GET /aemorphs` last listed them; empty before the first list.
    pub fn aemorphs(&self) -> &[AemorphSummary] {
        self.aemorphs.listed.as_deref().unwrap_or_default()
    }

    /// One listed aemorph.
    pub fn aemorph_summary(&self, id: &str) -> Option<&AemorphSummary> {
        self.aemorphs().iter().find(|a| a.id == id)
    }

    /// The name of the aemorph `id` as the list gives it, else its id.
    pub fn aemorph_name(&self, id: &str) -> String {
        match self.aemorph_summary(id) {
            Some(listed) if !listed.name.trim().is_empty() => listed.name.trim().to_string(),
            _ => id.to_string(),
        }
    }

    /// The listed aemorph `id`, for an answer that changes it in place.
    pub(super) fn aemorph_row_mut(&mut self, id: &str) -> Option<&mut AemorphSummary> {
        let listed = self.aemorphs.listed.as_mut()?;
        listed.iter_mut().find(|a| a.id == id)
    }

    /// A new aemorph joins the list, before the next read of the list.
    pub(super) fn add_aemorph(&mut self, made: AemorphSummary) {
        let listed = self.aemorphs.listed.get_or_insert_with(Vec::new);
        listed.retain(|a| a.id != made.id);
        listed.insert(0, made);
    }

    /// The first list of aemorphs has not landed yet.
    pub fn aemorphs_loading(&self) -> bool {
        self.serves_aemorphs()
            && self.aemorphs.listed.is_none()
            && self.aemorphs.read_error.is_none()
    }

    /// Why the latest list read failed; cleared by the next one that lands.
    pub fn aemorphs_read_error(&self) -> Option<&str> {
        self.aemorphs.read_error.as_deref()
    }

    /// One aemorph as `GET /aemorph` last gave it (its two texts and their bounds), or why it
    /// could not be read. Leg C3 draws the texts.
    pub fn aemorph_read(&self, id: &str) -> Option<&Result<Aemorph, String>> {
        self.aemorphs.pages.get(id)
    }

    /// What the Chat page shows: always the chat home when the lobby does not serve aemorphs.
    pub fn chat_place(&self) -> ChatPlace {
        if self.serves_aemorphs() {
            self.aemorphs.place.clone()
        } else {
            ChatPlace::Home
        }
    }

    /// The Chat page follows a press in `home`: a chat of the chat home, or a chat of an aemorph.
    pub(super) fn place_on(&mut self, home: &ChatHome) {
        match home {
            ChatHome::Home => self.aemorphs.place = ChatPlace::Home,
            ChatHome::Aemorph(id) => self.aemorphs.place = ChatPlace::Chat(id.clone()),
            _ => {}
        }
    }

    /// Whether the chats of `home` are the ones that the Chat page can show now: the chat home's
    /// while it shows a chat of the chat home, an aemorph's while it shows a chat of that aemorph.
    /// Every other home shows as before.
    pub(super) fn home_shown(&self, home: &ChatHome) -> bool {
        match (home, self.chat_place()) {
            (ChatHome::Home, place) => place == ChatPlace::Home,
            (ChatHome::Aemorph(id), ChatPlace::Chat(shown)) => *id == shown,
            (ChatHome::Aemorph(_), _) => false,
            _ => true,
        }
    }

    /// The page of the aemorph `id` shows: it is read once, for its texts; with the keeper
    /// (`aemorph_keeper`), each time it opens, for its newest log. With `aemorph_documents`, its
    /// documents are read each time it opens.
    pub fn open_aemorph_page(&mut self, id: &str) -> Vec<LobbyEffect> {
        if !self.serves_aemorphs() {
            return Vec::new();
        }
        self.aemorphs.place = ChatPlace::Page(id.to_string());
        let mut effects = if self.aemorphs.pages_asked.contains_key(id) && !self.serves_keeper() {
            Vec::new()
        } else {
            self.read_aemorph(id)
        };
        effects.extend(self.open_documents(id));
        effects
    }

    /// A new read of the aemorph `id` (`GET /aemorph`); a later read replaces an earlier one on
    /// its way. Nothing when no lobby answers.
    pub(super) fn read_aemorph(&mut self, id: &str) -> Vec<LobbyEffect> {
        if !self.serves_aemorphs() || self.phase != LobbyPhase::Attached {
            return Vec::new();
        }
        self.presses += 1;
        let ticket = self.presses;
        self.aemorphs
            .pages_asked
            .insert(id.to_string(), Some(ticket));
        vec![LobbyEffect::Aemorphs(AemorphEffect::Read {
            aemorph: id.to_string(),
            ticket,
        })]
    }

    /// Chat mode shows: the list of aemorphs is read once when nothing read it yet, and the chat
    /// home's list too, for the sidebar, whatever the page shows.
    pub fn follow_aemorphs(&mut self) -> Vec<LobbyEffect> {
        if !self.serves_aemorphs() || self.phase != LobbyPhase::Attached {
            return Vec::new();
        }
        let read = self.aemorphs.listed.is_some()
            || self.aemorphs.read_error.is_some()
            || self.aemorphs.asked.is_some();
        let mut effects = self.follow_list(&ChatHome::Home);
        if !read {
            effects.extend(self.read_aemorphs());
        }
        effects.extend(self.follow_keeper());
        effects
    }

    /// A new read of the list of aemorphs; nothing when no lobby that serves them answers.
    pub(super) fn read_aemorphs(&mut self) -> Vec<LobbyEffect> {
        if !self.serves_aemorphs() || self.phase != LobbyPhase::Attached {
            return Vec::new();
        }
        self.presses += 1;
        let ticket = self.presses;
        self.aemorphs.asked = Some(ticket);
        vec![LobbyEffect::Aemorphs(AemorphEffect::List { ticket })]
    }

    /// The rule that renews a list after an answer or a meta write: the list of `home`, and for
    /// a home of Chat mode the list of aemorphs too.
    pub(super) fn renew_threads(&mut self, home: &ChatHome) -> Vec<LobbyEffect> {
        let mut effects = self.read_threads(home);
        if matches!(home, ChatHome::Home | ChatHome::Aemorph(_)) {
            effects.extend(self.read_aemorphs());
        }
        // With the keeper, an exchange in a chat of an aemorph starts a keeper: its log is read.
        if let ChatHome::Aemorph(id) = home
            && self.serves_keeper()
        {
            effects.extend(self.read_aemorph(id));
        }
        effects
    }

    /// The lobby is attached again: the list of aemorphs is read once more when it was read.
    pub(super) fn read_aemorphs_again(&mut self) -> Vec<LobbyEffect> {
        let read = self.aemorphs.listed.is_some() || self.aemorphs.read_error.is_some();
        if read && self.aemorphs.asked.is_none() {
            self.read_aemorphs()
        } else {
            Vec::new()
        }
    }

    /// The one transition of the aemorph routes' answers.
    pub(super) fn aemorphs_apply(&mut self, event: AemorphEvent) -> Vec<LobbyEffect> {
        match event {
            AemorphEvent::Listed { ticket, result } => self.aemorphs_listed(ticket, result),
            AemorphEvent::Read {
                aemorph,
                ticket,
                result,
            } => {
                if self.aemorphs.pages_asked.get(&aemorph) == Some(&Some(ticket)) {
                    self.aemorphs.pages_asked.insert(aemorph.clone(), None);
                    match result {
                        Ok(page) => self.page_read(aemorph, Ok(page)),
                        Err(error) => self.page_failed(aemorph, &error),
                    }
                }
                Vec::new()
            }
            AemorphEvent::Created { id, result } => self.aemorph_created(id, result),
            AemorphEvent::MetaSet {
                id,
                aemorph,
                result,
            } => self.aemorph_meta_answered(id, aemorph, result),
            AemorphEvent::Steered {
                id,
                aemorph,
                result,
            } => self.steer_answered(id, aemorph, result),
            event => self.keeper_apply(event),
        }
    }

    /// A read of the list landed: it replaces the list whole. The chats of each aemorph that no
    /// read listed yet, or whose last activity or count of chats changed, are read.
    fn aemorphs_listed(
        &mut self,
        ticket: u64,
        result: Result<AemorphIndex, BrainError>,
    ) -> Vec<LobbyEffect> {
        if self.aemorphs.asked != Some(ticket) {
            return Vec::new();
        }
        self.aemorphs.asked = None;
        let index = match result {
            Ok(index) => index,
            Err(error) => {
                self.aemorphs.read_error = Some(error.to_string());
                return Vec::new();
            }
        };
        let changed: Vec<String> = index
            .aemorphs
            .iter()
            .filter(|a| self.aemorphs.seen.get(&a.id) != Some(&(a.last.clone(), a.chats)))
            .map(|a| a.id.clone())
            .collect();
        for aemorph in &index.aemorphs {
            let seen = (aemorph.last.clone(), aemorph.chats);
            self.aemorphs.seen.insert(aemorph.id.clone(), seen);
        }
        self.aemorphs.listed = Some(index.aemorphs);
        self.aemorphs.read_error = None;
        let homes = changed.into_iter().map(ChatHome::Aemorph);
        let mut effects: Vec<LobbyEffect> =
            homes.flat_map(|home| self.read_threads(&home)).collect();
        effects.extend(self.read_ended());
        effects
    }

    /// The aemorph that the conversation `key` lives in is archived: the chat is read, and its
    /// composer closes, as the lobby refuses a send (`409 "aemorph <id> is archived"`). So does
    /// the composer of a question chat about such a chat.
    pub fn aemorph_archived(&self, key: &ChatKey) -> bool {
        let id = key.home.aemorph();
        id.and_then(|id| self.aemorph_summary(id))
            .is_some_and(|a| a.archived)
    }

    /// Why the composer on the page of `id` is closed, in words; `None` when it is open: the
    /// reasons that close the composer of a new chat of the aemorph, an archived aemorph in the
    /// page's own words.
    pub fn page_closed(&self, id: &str) -> Option<String> {
        let fresh = ChatKey::aemorph(id, ThreadId::main());
        match self.composer_refusal(&fresh)? {
            ChatRefusal::AemorphArchived => Some(PAGE_CLOSED.to_string()),
            why => Some(why.words()),
        }
    }

    /// Why the composer on the page of `id` cannot start a chat with `text` now, in words;
    /// `None` when it can: the reasons that close it, then the text.
    pub fn page_refusal(&self, id: &str, text: &str) -> Option<String> {
        if let Some(why) = self.page_closed(id) {
            return Some(why);
        }
        let why = match text {
            _ if text.trim().is_empty() => ChatRefusal::Empty,
            _ if text.chars().count() > TEXT_LIMIT => ChatRefusal::TooLong,
            _ => return None,
        };
        Some(why.words())
    }

    /// The Chat sidebar's part of the aemorphs; `query` is the search field's words. Nothing
    /// without the capability.
    pub fn aemorph_group(&self, query: &str) -> AemorphGroup {
        let mut group = AemorphGroup::default();
        if !self.serves_aemorphs() {
            return group;
        }
        let searching = !query.trim().is_empty();
        let page = match self.chat_place() {
            ChatPlace::Page(id) => Some(id),
            _ => None,
        };
        for listed in self.aemorphs() {
            let list = self.thread_list(&ChatHome::Aemorph(listed.id.clone()));
            let chats: Vec<ThreadRow> = list.shown().cloned().collect();
            let local = chats.iter().filter_map(|c| c.last).fold(None, newer);
            let name = self.aemorph_name(&listed.id);
            let found = |row: &ThreadRow| FoundChat {
                row: row.clone(),
                aemorph: listed.id.clone(),
                name: name.clone(),
            };
            let held = |row: &&ThreadRow| title_holds(&row.title, query);
            match (searching, listed.archived) {
                (true, false) => {
                    group.found.extend(chats.iter().filter(held).map(found));
                    let archived = list.archived.iter().filter(held);
                    group.archived_chats.extend(archived.map(found));
                }
                (true, true) => {
                    let all = chats.iter().chain(&list.archived);
                    group.archived_chats.extend(all.filter(held).map(found));
                }
                (false, archived) => {
                    if !archived {
                        group.archived_chats.extend(list.archived.iter().map(found));
                    }
                    let row = AemorphRow {
                        id: listed.id.clone(),
                        selected: page.as_deref() == Some(listed.id.as_str()),
                        name: name.clone(),
                        pinned: listed.pinned,
                        archived,
                        last: newer(clock::unix(&listed.last), local.unwrap_or(f64::MIN)),
                        updating: self.aemorph_updating(&listed.id),
                        chats,
                    };
                    match archived {
                        true => group.archived.push(row),
                        false => group.rows.push(row),
                    }
                }
            }
        }
        sort_rows(&mut group.rows);
        sort_rows(&mut group.archived);
        sort_found(&mut group.found);
        sort_found(&mut group.archived_chats);
        group.offers_new =
            self.serves_keeper() && !searching && group.rows.is_empty() && !self.aemorphs_loading();
        group
    }
}

/// The newer of two times; `f64::MIN` stands for no time.
fn newer(a: Option<f64>, b: f64) -> Option<f64> {
    match a {
        Some(a) => Some(a.max(b)),
        None => (b > f64::MIN).then_some(b),
    }
}

/// The pinned aemorphs first, then by the last activity, newest first; a tie by the id,
/// descending, as the lobby orders its list.
fn sort_rows(rows: &mut [AemorphRow]) {
    rows.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| {
                b.last
                    .partial_cmp(&a.last)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| b.id.cmp(&a.id))
    });
}

/// The newest activity first; a tie by the chat's id, descending.
fn sort_found(rows: &mut [FoundChat]) {
    rows.sort_by(|a, b| {
        let (x, y) = (&a.row, &b.row);
        y.last
            .partial_cmp(&x.last)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| y.key.thread.cmp(&x.key.thread))
    });
}

#[cfg(test)]
#[path = "lobby_aemorph_tests.rs"]
pub(super) mod tests;
