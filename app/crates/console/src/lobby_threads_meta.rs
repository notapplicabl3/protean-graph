//! Rename, Pin and Archive of a thread: `POST /chat/thread/meta`, as `lobby_meta.rs` does
//! it for a session, with the notice "Chat archived" and Undo. An archived thread refuses a send.
//! A part of `lobby_threads.rs`, in its own file so that the threads stay under the cap of lines.

use super::super::meta::{MetaItem, MetaNotice, MetaPress, TITLE_LIMIT};
use super::super::{Lobby, LobbyEffect, LobbyPhase, LobbyStep};
use crate::chat_key::ChatKey;
use crate::controls::PressId;
use crate::models::chat::ThreadMeta;
use crate::wire::BrainError;

impl Lobby {
    /// The menu items of a thread (Rename, Pin or Unpin, Archive; Unarchive for an archived
    /// one): none without `chat_threads`, and none for a thread that the list does not have.
    pub fn thread_items(&self, key: &ChatKey) -> Vec<MetaItem> {
        let Some(listed) = self
            .thread_summary(key)
            .filter(|_| self.serves_home(&key.home))
        else {
            return Vec::new();
        };
        if listed.archived {
            return vec![MetaItem::Unarchive];
        }
        let pin = if listed.pinned {
            MetaItem::Unpin
        } else {
            MetaItem::Pin
        };
        vec![MetaItem::Rename, pin, MetaItem::Archive]
    }

    /// Whether a meta write of `key` waits for its answer.
    pub fn is_thread_pending(&self, key: &ChatKey) -> bool {
        self.threads.pending.contains_key(key)
    }

    /// Why `press` on the thread `key` cannot go now; `None` when it can. The lobby still checks
    /// each.
    pub fn thread_refusal(&self, key: &ChatKey, press: &MetaPress) -> Option<String> {
        if !self.serves_home(&key.home) {
            return Some("this lobby does not keep chat titles, pins or archive marks".to_string());
        }
        if self.phase != LobbyPhase::Attached {
            return Some("no lobby is attached".to_string());
        }
        if let MetaPress::Rename(text) = press
            && text.trim().chars().count() > TITLE_LIMIT
        {
            return Some(format!("the title is longer than {TITLE_LIMIT} characters"));
        }
        if self.thread_summary(key).is_none() {
            return Some("this chat has no question yet".to_string());
        }
        if self.is_thread_pending(key) {
            return Some("a change to this chat is already waiting for its answer".to_string());
        }
        None
    }

    /// Whether a rename of `key` to `text` changes the title that shows: Return on the same
    /// words sends nothing.
    pub fn thread_renames(&self, key: &ChatKey, text: &str) -> bool {
        text.trim() != self.thread_title(key)
    }

    /// A press on a thread's title, pin or archive mark: `POST /chat/thread/meta` with the one
    /// key that it changes. An Archive ends the Undo of an earlier one; an Unarchive of Undo's
    /// thread ends its Undo.
    pub fn thread_press(&mut self, key: &ChatKey, press: MetaPress) -> LobbyStep {
        if let Some(why) = self.thread_refusal(key, &press) {
            return LobbyStep::NotSent(why);
        }
        match press {
            MetaPress::Archive => self.threads.undo = None,
            MetaPress::Unarchive if self.threads.undo.as_ref().is_some_and(|(k, _)| k == key) => {
                self.threads.undo = None
            }
            _ => {}
        }
        self.presses += 1;
        let id = PressId(self.presses);
        let change = press.change();
        self.threads.pending.insert(key.clone(), (id, press));
        LobbyStep::Sent {
            id,
            effects: vec![LobbyEffect::ThreadMeta {
                id,
                key: key.clone(),
                change,
            }],
        }
    }

    /// The thread that the notice "Chat archived" names, while the list has it archived.
    pub fn archived_thread(&self) -> Option<&ChatKey> {
        let (key, _) = self.threads.undo.as_ref()?;
        self.is_archived(key).then_some(key)
    }

    /// Undo on the notice: one Unarchive of its thread, which opens again when it was open.
    pub fn undo_thread_archive(&mut self) -> LobbyStep {
        let Some(key) = self.archived_thread().cloned() else {
            return LobbyStep::NotSent("nothing to undo".to_string());
        };
        let was_open = self.threads.undo.as_ref().is_some_and(|(_, open)| *open);
        let step = self.thread_press(&key, MetaPress::Unarchive);
        if was_open && matches!(step, LobbyStep::Sent { .. }) {
            let home = self.threads.homes.entry(key.home.clone()).or_default();
            home.open = Some(key.thread.clone());
        }
        step
    }

    /// The notice's close: Undo is gone.
    pub fn dismiss_thread_archived(&mut self) {
        self.threads.undo = None;
    }

    /// The notices since the last call, each once.
    pub fn take_thread_notices(&mut self) -> Vec<MetaNotice> {
        std::mem::take(&mut self.threads.notices)
    }

    /// The lobby's answer: its four values go into the listed thread at once, and the list is
    /// read again. An archived open thread gives its place to the next one, or to a draft. A
    /// refusal changes nothing and says why in the lobby's words.
    pub(in super::super) fn thread_meta_answered(
        &mut self,
        id: PressId,
        key: ChatKey,
        result: Result<ThreadMeta, BrainError>,
    ) -> Vec<LobbyEffect> {
        match self.threads.pending.get(&key) {
            Some((sent, _)) if *sent == id => {}
            _ => return Vec::new(),
        }
        let Some((_, press)) = self.threads.pending.remove(&key) else {
            return Vec::new();
        };
        let meta = match result {
            Ok(meta) => meta,
            Err(error) => {
                let refused = matches!(error, BrainError::Refused { .. });
                self.threads.notices.push(MetaNotice::failed(&press, error));
                // No answer: the write may have landed, so the list is read again.
                return if refused {
                    Vec::new()
                } else {
                    self.renew_threads(&key.home)
                };
            }
        };
        let home = self.threads.homes.entry(key.home.clone()).or_default();
        let row = home
            .listed
            .as_mut()
            .and_then(|l| l.iter_mut().find(|t| t.id == key.thread.as_str()));
        if let Some(row) = row {
            row.title = meta.title.clone();
            row.title_source = meta.title_source.clone();
            row.pinned = meta.pinned;
            row.archived = meta.archived;
        }
        let mut effects = Vec::new();
        if press == MetaPress::Archive && meta.archived {
            let was_open = home.open.as_ref() == Some(&key.thread);
            self.threads.undo = Some((key.clone(), was_open));
            if was_open {
                let next = self.default_thread(&key.home, Some(&key.thread));
                self.threads.homes.entry(key.home.clone()).or_default().open = Some(next);
                effects.extend(self.open_chat(&self.open_key(&key.home)));
            }
        }
        effects.extend(self.renew_threads(&key.home));
        effects
    }
}
