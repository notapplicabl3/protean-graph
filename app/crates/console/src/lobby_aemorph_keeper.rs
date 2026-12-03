//! The aemorph page (rules A9 to A18), with the capability `aemorph_keeper`. Every
//! event goes through the lobby's one `apply`, and nothing here performs IO.
//!
//! - The gate: the lobby lists `aemorph_keeper` (with `aemorphs`). Without it, no rule here
//!   changes what Chat mode shows, and the app draws leg C2's.
//! - The two texts (A11): each is shown, or a field with Save and Cancel (`EditPhase`). Edit and
//!   Save are off while the aemorph is updating; a `409` keeps the field and says so.
//! - The read again while a keeper runs or waits (`poll_aemorphs`): every `POLL_SECONDS` on the
//!   window's clock, until each aemorph that the app knows is `idle`, and then no more.
//! - The opened change (A15) and its restore (A16): one entry read whole, and a put-back that is
//!   a new entry, with no dialog.
//! - The line under a reply (A13) and the pointers of the memory (A12).

use super::aemorph::{AemorphEffect, AemorphEvent, ChatPlace};
use super::{Chat, Lobby, LobbyEffect, LobbyPhase, LobbyStep};
use crate::chat_key::{ChatHome, ChatKey, ThreadId};
use crate::controls::PressId;
use crate::models::aemorph::{Aemorph, AemorphEntry, AemorphText, UPDATING};
use crate::record::aemorph_keeper::{self as words, ChangeLine, NOT_LOADED};
use crate::record::pointers::{self, Pointer};
use crate::wire::BrainError;
use std::collections::{BTreeSet, HashMap};

/// The capability of the keeper: the log, the edit and the put-back of the two texts.
pub const AEMORPH_KEEPER_CAPABILITY: &str = "aemorph_keeper";
/// The capability of a start from a chat: `from` on `POST /aemorphs`.
pub const AEMORPH_FROM_CAPABILITY: &str = "aemorph_from";
/// How long the app waits between two reads of an aemorph that is updating, in seconds.
pub const POLL_SECONDS: f64 = 2.0;

/// Where one text of an aemorph is (A11).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum EditPhase {
    /// The text shows as text, with Edit.
    #[default]
    Shown,
    /// The text is a field with Save and Cancel; `refusal` is why the last save did not land, in
    /// the lobby's words.
    Editing { refusal: Option<String> },
    /// The save is on its way.
    Saving { id: PressId },
}

/// The outcome of a restore, once, as a toast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeeperNotice {
    pub title: String,
    pub line: Option<String>,
}

/// The keeper's part of the lobby.
#[derive(Clone, Debug, Default)]
pub(super) struct Keeper {
    /// Each text that is not shown as text, by aemorph and text.
    edits: HashMap<(String, AemorphText), EditPhase>,
    /// The restore on its way, by aemorph: one at a time for an aemorph.
    restoring: HashMap<String, PressId>,
    /// The opened change: its aemorph and its entry.
    opened: Option<(String, i64)>,
    /// Each entry read whole, by aemorph and number, or why it could not be read.
    entries: HashMap<(String, i64), Result<AemorphEntry, String>>,
    entries_asked: HashMap<(String, i64), u64>,
    /// When the next read of an aemorph that updates is due, on the window's clock.
    due: Option<f64>,
    notices: Vec<KeeperNotice>,
    /// The text that the latest restore put back, once.
    restored: Option<(String, AemorphText)>,
    /// Why the latest read of an aemorph failed, in the lobby's words, by aemorph: kept beside
    /// the last page that a read gave, until the next read lands.
    read_errors: HashMap<String, String>,
}

/// The lobby's own words for an error: a refusal's `error`, else the error in words.
pub(super) fn lobby_words(error: &BrainError) -> String {
    match error {
        BrainError::Refused { error, .. } => error.clone(),
        other => other.to_string(),
    }
}

/// The lobby refused because a keeper of the aemorph runs or waits.
fn busy(error: &BrainError) -> bool {
    matches!(error, BrainError::Refused { status: 409, .. })
}

impl Lobby {
    /// Whether the lobby serves the keeper: `aemorphs` and `aemorph_keeper`.
    pub fn serves_keeper(&self) -> bool {
        self.serves_aemorphs() && self.supports(AEMORPH_KEEPER_CAPABILITY)
    }

    /// Whether the lobby takes a start from a chat: the keeper and `aemorph_from`.
    pub fn serves_aemorph_from(&self) -> bool {
        self.serves_keeper() && self.supports(AEMORPH_FROM_CAPABILITY)
    }

    /// The aemorph `id` as `GET /aemorph` last gave it.
    pub fn aemorph_page(&self, id: &str) -> Option<&Aemorph> {
        match self.aemorphs.pages.get(id) {
            Some(Ok(page)) => Some(page),
            _ => None,
        }
    }

    /// Why the latest read of the aemorph `id` failed, in the lobby's words, while the page that
    /// an earlier read gave still shows; `None` once a read lands, and when no page was read
    /// (then the error is the page: `aemorph_read`).
    pub fn aemorph_read_error(&self, id: &str) -> Option<&str> {
        self.aemorphs.keeper.read_errors.get(id).map(String::as_str)
    }

    /// Whether a keeper of the aemorph `id` runs or waits, as the newest read says: the list's,
    /// and with the keeper also the page's.
    pub fn aemorph_updating(&self, id: &str) -> bool {
        let listed = self.aemorph_summary(id).is_some_and(|a| a.is_updating());
        if !self.serves_keeper() {
            return listed;
        }
        listed || self.aemorph_page(id).is_some_and(Aemorph::is_updating)
    }

    /// A new aemorph whose keeper writes its first instructions (A9).
    pub fn writing_first(&self, id: &str) -> bool {
        self.serves_keeper() && self.aemorph_page(id).is_some_and(words::writing_first)
    }

    /// Where the text `text` of `id` is.
    pub fn edit_phase(&self, id: &str, text: AemorphText) -> EditPhase {
        let key = (id.to_string(), text);
        self.aemorphs
            .keeper
            .edits
            .get(&key)
            .cloned()
            .unwrap_or_default()
    }

    /// Why Edit of a text of `id` is off now; `None` when it is on.
    pub fn edit_refusal(&self, id: &str) -> Option<String> {
        if !self.serves_keeper() {
            return Some("This lobby does not keep the texts of an aemorph.".to_string());
        }
        if self.phase != LobbyPhase::Attached {
            return Some("No lobby is attached.".to_string());
        }
        if self.aemorph_page(id).is_none() {
            return Some(NOT_LOADED.to_string());
        }
        self.aemorph_updating(id)
            .then(|| words::UPDATING.to_string())
    }

    /// Edit: the text becomes a field. The text now, for the field to start from; `None` when
    /// Edit is off.
    pub fn start_edit(&mut self, id: &str, text: AemorphText) -> Option<String> {
        if self.edit_refusal(id).is_some() {
            return None;
        }
        let now = self.aemorph_page(id)?.text(text).to_string();
        let phase = EditPhase::Editing { refusal: None };
        self.aemorphs
            .keeper
            .edits
            .insert((id.to_string(), text), phase);
        Some(now)
    }

    /// Cancel: the field closes and nothing is sent.
    pub fn cancel_edit(&mut self, id: &str, text: AemorphText) {
        self.aemorphs.keeper.edits.remove(&(id.to_string(), text));
    }

    /// Why Save of `value` as the text `text` of `id` is off now; `None` when it is on.
    pub fn save_refusal(&self, id: &str, text: AemorphText, value: &str) -> Option<String> {
        if let Some(why) = self.edit_refusal(id) {
            return Some(why);
        }
        if matches!(self.edit_phase(id, text), EditPhase::Saving { .. }) {
            return Some("The text is on its way.".to_string());
        }
        let bound = self.aemorph_page(id).and_then(|a| a.bound(text))?;
        words::over(value, bound).then(|| words::over_bound(text, bound))
    }

    /// Save: `POST /aemorph/text` with the field's value. The answer replaces the aemorph.
    pub fn save_text(&mut self, id: &str, text: AemorphText, value: &str) -> LobbyStep {
        if let Some(why) = self.save_refusal(id, text, value) {
            return LobbyStep::NotSent(why);
        }
        self.presses += 1;
        let press = PressId(self.presses);
        let phase = EditPhase::Saving { id: press };
        self.aemorphs
            .keeper
            .edits
            .insert((id.to_string(), text), phase);
        LobbyStep::Sent {
            id: press,
            effects: vec![LobbyEffect::Aemorphs(AemorphEffect::Text {
                id: press,
                aemorph: id.to_string(),
                text,
                value: value.to_string(),
            })],
        }
    }

    /// A read of the page of `id` is on its way.
    fn page_waits(&self, id: &str) -> bool {
        self.aemorphs
            .pages_asked
            .get(id)
            .is_some_and(Option::is_some)
    }

    /// An answer that gives the page of `id` landed: each read of it that is on its way is older,
    /// and is dropped when it lands.
    pub(super) fn drop_page_reads(&mut self, id: &str) {
        if let Some(asked) = self.aemorphs.pages_asked.get_mut(id) {
            *asked = None;
        }
    }

    /// The aemorph `id` is updating, as a `409` says: the reads again begin.
    pub(super) fn mark_updating(&mut self, id: &str) {
        if let Some(Ok(page)) = self.aemorphs.pages.get_mut(id) {
            page.state = UPDATING.to_string();
        }
        if let Some(row) = self.aemorph_row_mut(id) {
            row.state = UPDATING.to_string();
        }
    }

    /// The answer of a save: the field closes on the new aemorph, or stays with why.
    fn text_answered(
        &mut self,
        press: PressId,
        aemorph: String,
        text: AemorphText,
        result: Result<Aemorph, BrainError>,
    ) -> Vec<LobbyEffect> {
        let key = (aemorph.clone(), text);
        let waited = self.aemorphs.keeper.edits.get(&key) == Some(&EditPhase::Saving { id: press });
        match result {
            Ok(page) => {
                if waited {
                    self.aemorphs.keeper.edits.remove(&key);
                }
                self.drop_page_reads(&aemorph);
                self.page_read(aemorph, Ok(page));
            }
            Err(error) if waited => {
                let refusal = if busy(&error) {
                    self.mark_updating(&aemorph);
                    words::UPDATING.to_string()
                } else {
                    lobby_words(&error)
                };
                let phase = EditPhase::Editing {
                    refusal: Some(refusal),
                };
                self.aemorphs.keeper.edits.insert(key, phase);
            }
            Err(_) => {}
        }
        Vec::new()
    }

    /// Why a restore of a text of `id` is off now; `None` when it is on.
    pub fn restore_refusal(&self, id: &str) -> Option<String> {
        if let Some(why) = self.edit_refusal(id) {
            return Some(why);
        }
        self.aemorphs
            .keeper
            .restoring
            .contains_key(id)
            .then(|| "A restore of this aemorph is on its way.".to_string())
    }

    /// The restore press (A16): `POST /aemorph/restore`, the text of before entry `entry` back,
    /// as a new entry. No dialog: the new entry goes back too.
    pub fn restore_text(&mut self, id: &str, entry: i64, text: AemorphText) -> LobbyStep {
        if let Some(why) = self.restore_refusal(id) {
            return LobbyStep::NotSent(why);
        }
        self.presses += 1;
        let press = PressId(self.presses);
        self.aemorphs.keeper.restoring.insert(id.to_string(), press);
        LobbyStep::Sent {
            id: press,
            effects: vec![LobbyEffect::Aemorphs(AemorphEffect::Restore {
                id: press,
                aemorph: id.to_string(),
                entry,
                text,
            })],
        }
    }

    /// The answer of a restore: the page shows the text and its new row, and the result shows
    /// once; a refusal says why in the lobby's words.
    fn restore_answered(
        &mut self,
        press: PressId,
        aemorph: String,
        text: AemorphText,
        result: Result<Aemorph, BrainError>,
    ) -> Vec<LobbyEffect> {
        if self.aemorphs.keeper.restoring.get(&aemorph) != Some(&press) {
            return Vec::new();
        }
        self.aemorphs.keeper.restoring.remove(&aemorph);
        let notice = match result {
            Ok(page) => {
                self.drop_page_reads(&aemorph);
                self.page_read(aemorph.clone(), Ok(page));
                self.aemorphs.keeper.restored = Some((aemorph, text));
                KeeperNotice {
                    title: words::restored(text),
                    line: None,
                }
            }
            Err(error) => {
                if busy(&error) {
                    self.mark_updating(&aemorph);
                }
                KeeperNotice {
                    title: "Restore not done".to_string(),
                    line: Some(lobby_words(&error)),
                }
            }
        };
        self.aemorphs.keeper.notices.push(notice);
        Vec::new()
    }

    /// The outcomes of the restores since the last call, each once.
    pub fn take_keeper_notices(&mut self) -> Vec<KeeperNotice> {
        std::mem::take(&mut self.aemorphs.keeper.notices)
    }

    /// The text that the latest restore put back, once: the page scrolls to it.
    pub fn take_restored(&mut self) -> Option<(String, AemorphText)> {
        self.aemorphs.keeper.restored.take()
    }

    /// The entry of `id` whose change is open; `None` when none is.
    pub fn opened_change(&self, id: &str) -> Option<i64> {
        let (aemorph, entry) = self.aemorphs.keeper.opened.as_ref()?;
        (aemorph == id).then_some(*entry)
    }

    /// Entry `entry` of `id` whole, or why it could not be read; `None` while it is on its way.
    pub fn change_entry(&self, id: &str, entry: i64) -> Option<&Result<AemorphEntry, String>> {
        self.aemorphs.keeper.entries.get(&(id.to_string(), entry))
    }

    /// A press on a row of the log: its change opens, and the opened one closes.
    pub fn toggle_change(&mut self, id: &str, entry: i64) -> Vec<LobbyEffect> {
        if self.opened_change(id) == Some(entry) {
            self.aemorphs.keeper.opened = None;
            return Vec::new();
        }
        self.open_change(id, entry)
    }

    /// The change of entry `entry` of `id` opens (A15): the entry is read whole, once.
    pub fn open_change(&mut self, id: &str, entry: i64) -> Vec<LobbyEffect> {
        if !self.serves_keeper() {
            return Vec::new();
        }
        self.aemorphs.keeper.opened = Some((id.to_string(), entry));
        let key = (id.to_string(), entry);
        if matches!(self.aemorphs.keeper.entries.get(&key), Some(Ok(_)))
            || self.phase != LobbyPhase::Attached
        {
            return Vec::new();
        }
        self.presses += 1;
        let ticket = self.presses;
        self.aemorphs.keeper.entries_asked.insert(key, ticket);
        vec![LobbyEffect::Aemorphs(AemorphEffect::Entry {
            aemorph: id.to_string(),
            entry,
            ticket,
        })]
    }

    /// The aemorphs that update now, by the list's and each read's state, in the order of their
    /// ids.
    fn updating_ids(&self) -> Vec<String> {
        let listed = self.aemorphs().iter().map(|a| a.id.clone());
        let read = self.aemorphs.pages.keys().cloned();
        let all: BTreeSet<String> = listed.chain(read).collect();
        all.into_iter()
            .filter(|id| self.aemorph_updating(id))
            .collect()
    }

    /// The window's clock passed `clock`: while an aemorph updates, the list (when it says so)
    /// and each read that says so, or the aemorph that the Chat page shows, are read again every
    /// `POLL_SECONDS`; when none updates, the reads stop. The first call of a wait only sets
    /// when the first read is due. A read that is on its way is not asked again until it lands.
    pub fn poll_aemorphs(&mut self, clock: f64) -> Vec<LobbyEffect> {
        let updating = self.updating_ids();
        if !self.serves_keeper() || self.phase != LobbyPhase::Attached || updating.is_empty() {
            self.aemorphs.keeper.due = None;
            return Vec::new();
        }
        match self.aemorphs.keeper.due {
            Some(due) if clock < due => return Vec::new(),
            None => {
                self.aemorphs.keeper.due = Some(clock + POLL_SECONDS);
                return Vec::new();
            }
            Some(_) => {}
        }
        self.aemorphs.keeper.due = Some(clock + POLL_SECONDS);
        let mut effects = Vec::new();
        let listed = self.aemorphs().iter().any(|a| a.is_updating());
        if listed && self.aemorphs.asked.is_none() {
            effects.extend(self.read_aemorphs());
        }
        let shown = self.chat_place().aemorph().map(str::to_string);
        for id in updating {
            let read = self.aemorph_page(&id).is_some_and(Aemorph::is_updating);
            if (read || shown.as_deref() == Some(id.as_str())) && !self.page_waits(&id) {
                effects.extend(self.read_aemorph(&id));
            }
        }
        effects
    }

    /// When the next read of an aemorph that updates is due, on the window's clock.
    pub fn poll_due(&self) -> Option<f64> {
        self.aemorphs.keeper.due
    }

    /// The line under the reply at `index` of the chat `key` of an aemorph (A13): what the
    /// keeper's row for that turn says. None while no row names the turn (its keeper waits), and
    /// none for a keeper that changed nothing.
    pub fn change_line(&self, key: &ChatKey, index: usize) -> Option<ChangeLine> {
        let ChatHome::Aemorph(id) = &key.home else {
            return None;
        };
        if !self.serves_keeper() {
            return None;
        }
        let log = self.chats.get(key).and_then(Chat::log)?;
        let turn = log.turns.get(index)?;
        if turn.is_operator() || turn.failed() {
            return None;
        }
        let line = log.first_line.unwrap_or(1) + index as i64;
        let page = self.aemorph_page(id)?;
        words::change_line(words::keeper_row(&page.log, key.thread.as_str(), line)?)
    }

    /// The words of the link of the pointer `p` in the memory of `id`: its chat's title, when the
    /// aemorph lists the chat and the line is not before the page of the chat that the lobby
    /// serves; else `None`, and the pointer shows as its text.
    fn pointer_title(&self, id: &str, p: &Pointer) -> Option<String> {
        let key = ChatKey::aemorph(id, ThreadId::parse(&p.chat)?);
        self.thread_summary(&key)?;
        if let Some(log) = self.chats.get(&key).and_then(Chat::log)
            && p.line < log.first_line.unwrap_or(1)
        {
            return None;
        }
        Some(self.thread_title(&key))
    }

    /// Each pointer of the memory of `id`, with the words of its link, or `None` for a pointer
    /// that shows as its text (A12).
    pub fn memory_pointers(&self, id: &str) -> Vec<(Pointer, Option<String>)> {
        let Some(page) = self.aemorph_page(id) else {
            return Vec::new();
        };
        let found = pointers::pointers(&page.memory).into_iter();
        found
            .map(|p| {
                let title = self.pointer_title(id, &p);
                (p, title)
            })
            .collect()
    }

    /// The memory of `id` as markdown, each pointer that is a link with its chat's title.
    pub fn memory_markdown(&self, id: &str) -> String {
        let Some(page) = self.aemorph_page(id) else {
            return String::new();
        };
        pointers::linked(&page.memory, |p| self.pointer_title(id, p))
    }

    /// Where the message at `line` of the chat `key` is among the turns that the page serves;
    /// `None` when it is not there.
    pub fn pointer_index(&self, key: &ChatKey, line: i64) -> Option<usize> {
        let log = self.chats.get(key).and_then(Chat::log)?;
        let at = line - log.first_line.unwrap_or(1);
        (at >= 0 && (at as usize) < log.turns.len()).then_some(at as usize)
    }

    /// Each chat that a pointer of the memory of `id` names, and that the aemorph lists, is read
    /// once: its first served line decides whether a pointer to it is a link.
    fn follow_pointers(&mut self, id: &str) -> Vec<LobbyEffect> {
        let mut keys: Vec<ChatKey> = self
            .memory_pointers(id)
            .into_iter()
            .filter_map(|(p, _)| Some(ChatKey::aemorph(id, ThreadId::parse(&p.chat)?)))
            .filter(|key| self.thread_summary(key).is_some())
            .collect();
        keys.sort();
        keys.dedup();
        keys.iter().flat_map(|key| self.follow_chat(key)).collect()
    }

    /// Chat mode shows (`follow_aemorphs`): the aemorph that the Chat page shows, its page or a
    /// chat of it, is read once when nothing read it yet; on its page, the chats that its
    /// pointers name too.
    pub(super) fn follow_keeper(&mut self) -> Vec<LobbyEffect> {
        if !self.serves_keeper() || self.phase != LobbyPhase::Attached {
            return Vec::new();
        }
        let place = self.chat_place();
        let Some(id) = place.aemorph().map(str::to_string) else {
            return Vec::new();
        };
        let mut effects = Vec::new();
        if !self.aemorphs.pages_asked.contains_key(&id) {
            effects.extend(self.read_aemorph(&id));
        }
        if matches!(place, ChatPlace::Page(_)) {
            effects.extend(self.follow_pointers(&id));
        }
        effects
    }

    /// A read of the aemorph `id` landed. With the keeper, its state is the newest: the list
    /// takes it, and an idle aemorph's field no longer says that it updates.
    pub(super) fn page_read(&mut self, id: String, page: Result<Aemorph, String>) {
        if self.serves_keeper()
            && let Ok(read) = &page
        {
            let state = read.state.clone();
            if let Some(row) = self.aemorph_row_mut(&id) {
                row.state = state;
            }
            if !read.is_updating() {
                for (key, phase) in self.aemorphs.keeper.edits.iter_mut() {
                    let stale = EditPhase::Editing {
                        refusal: Some(words::UPDATING.to_string()),
                    };
                    if key.0 == id && *phase == stale {
                        *phase = EditPhase::Editing { refusal: None };
                    }
                }
            }
        }
        if page.is_ok() {
            self.aemorphs.keeper.read_errors.remove(&id);
        }
        self.aemorphs.pages.insert(id, page);
    }

    /// A read of the aemorph `id` failed. The last page that a read gave stays (its texts, its
    /// log, an open field), and the error is kept beside it in the lobby's words until a read
    /// lands. With no page read yet, the error is the page, as before.
    pub(super) fn page_failed(&mut self, id: String, error: &BrainError) {
        if matches!(self.aemorphs.pages.get(&id), Some(Ok(_))) {
            let words = lobby_words(error);
            self.aemorphs.keeper.read_errors.insert(id, words);
        } else {
            self.page_read(id, Err(error.to_string()));
        }
    }

    /// A list landed: each aemorph that it says is idle, and whose read says that it updates, is
    /// read again, for its newest log.
    pub(super) fn read_ended(&mut self) -> Vec<LobbyEffect> {
        if !self.serves_keeper() {
            return Vec::new();
        }
        let ended: Vec<String> = self
            .aemorphs()
            .iter()
            .filter(|a| !a.is_updating())
            .filter(|a| self.aemorph_page(&a.id).is_some_and(Aemorph::is_updating))
            .map(|a| a.id.clone())
            .collect();
        ended.iter().flat_map(|id| self.read_aemorph(id)).collect()
    }

    /// The keeper's events.
    pub(super) fn keeper_apply(&mut self, event: AemorphEvent) -> Vec<LobbyEffect> {
        match event {
            AemorphEvent::EntryRead {
                aemorph,
                entry,
                ticket,
                result,
            } => {
                let key = (aemorph, entry);
                if self.aemorphs.keeper.entries_asked.get(&key) == Some(&ticket) {
                    let read = result.map_err(|e| lobby_words(&e));
                    self.aemorphs.keeper.entries.insert(key, read);
                }
                Vec::new()
            }
            AemorphEvent::TextSet {
                id,
                aemorph,
                text,
                result,
            } => self.text_answered(id, aemorph, text, result),
            AemorphEvent::Restored {
                id,
                aemorph,
                text,
                result,
            } => self.restore_answered(id, aemorph, text, result),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
#[path = "lobby_aemorph_keeper_tests.rs"]
pub(super) mod tests;
