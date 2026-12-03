//! The menu of an aemorph (rules A10 and A19): Rename, Pin or
//! Unpin, Archive or Unarchive, through `POST /aemorph/meta`, as `lobby_meta.rs` does it for a
//! session and `lobby_threads.rs` for a chat. A press is pending until the lobby answers; the
//! answer goes into the listed aemorph at once, and the list is read again. Archive opens no
//! dialog: the notice "Aemorph archived" with Undo, and the aemorph under the sidebar's Archived
//! row. And a creation (`POST /aemorphs`), which leg C3 draws. Nothing here performs IO.

use super::aemorph::AemorphEffect;
use super::{Lobby, LobbyEffect, LobbyPhase, LobbyStep, MetaItem, MetaNotice, MetaPress};
use crate::controls::{PressId, TEXT_LIMIT};
use crate::models::aemorph::{Aemorph, AemorphMeta};
use crate::record::aemorph::{NAME_REFUSED, name_fits};
use crate::wire::{AemorphChange, BrainError};

/// The one key that `press` changes, as an aemorph's meta write sends it: a rename sends `name`.
pub fn change_of(press: &MetaPress) -> AemorphChange {
    let mut change = AemorphChange::default();
    match press {
        MetaPress::Rename(text) => change.name = Some(text.trim().to_string()),
        MetaPress::Pin => change.pinned = Some(true),
        MetaPress::Unpin => change.pinned = Some(false),
        MetaPress::Archive => change.archived = Some(true),
        MetaPress::Unarchive => change.archived = Some(false),
    }
    change
}

impl Lobby {
    /// The menu items of the aemorph `id` (Rename, Pin or Unpin, Archive; Unarchive for an
    /// archived one): none without the capability, and none for an aemorph that the list does
    /// not have.
    pub fn aemorph_items(&self, id: &str) -> Vec<MetaItem> {
        let Some(listed) = self.aemorph_summary(id).filter(|_| self.serves_aemorphs()) else {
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

    /// Whether a meta write of the aemorph `id` waits for its answer.
    pub fn is_aemorph_pending(&self, id: &str) -> bool {
        self.aemorphs.pending.contains_key(id)
    }

    /// Why `press` on the aemorph `id` cannot go now; `None` when it can. The lobby still checks
    /// each.
    pub fn aemorph_refusal(&self, id: &str, press: &MetaPress) -> Option<String> {
        if !self.serves_aemorphs() {
            return Some("this lobby does not keep aemorphs".to_string());
        }
        if self.phase != LobbyPhase::Attached {
            return Some("no lobby is attached".to_string());
        }
        if let MetaPress::Rename(text) = press
            && !name_fits(text)
        {
            return Some(NAME_REFUSED.to_string());
        }
        if self.aemorph_summary(id).is_none() {
            return Some(format!("the lobby does not list the aemorph {id}"));
        }
        if self.is_aemorph_pending(id) {
            return Some("a change to this aemorph is already waiting for its answer".to_string());
        }
        None
    }

    /// Whether a rename of `id` to `text` changes the name that shows: Return on the same words
    /// sends nothing.
    pub fn aemorph_renames(&self, id: &str, text: &str) -> bool {
        text.trim() != self.aemorph_name(id)
    }

    /// A press on an aemorph's name, pin or archive mark: `POST /aemorph/meta` with the one key
    /// that it changes. An Archive ends the Undo of an earlier one; an Unarchive of Undo's
    /// aemorph ends its Undo.
    pub fn aemorph_press(&mut self, id: &str, press: MetaPress) -> LobbyStep {
        if let Some(why) = self.aemorph_refusal(id, &press) {
            return LobbyStep::NotSent(why);
        }
        match press {
            MetaPress::Archive => self.aemorphs.undo = None,
            MetaPress::Unarchive if self.aemorphs.undo.as_deref() == Some(id) => {
                self.aemorphs.undo = None
            }
            _ => {}
        }
        self.presses += 1;
        let press_id = PressId(self.presses);
        let change = change_of(&press);
        self.aemorphs
            .pending
            .insert(id.to_string(), (press_id, press));
        LobbyStep::Sent {
            id: press_id,
            effects: vec![LobbyEffect::Aemorphs(AemorphEffect::Meta {
                id: press_id,
                aemorph: id.to_string(),
                change,
            })],
        }
    }

    /// The aemorph that the notice "Aemorph archived" names, while the list has it archived.
    pub fn archived_aemorph(&self) -> Option<&str> {
        let id = self.aemorphs.undo.as_deref()?;
        let archived = self.aemorph_summary(id).is_some_and(|a| a.archived);
        (archived && self.serves_aemorphs()).then_some(id)
    }

    /// Undo on the notice: one Unarchive of its aemorph. Nothing to undo sends nothing.
    pub fn undo_aemorph_archive(&mut self) -> LobbyStep {
        let Some(id) = self.archived_aemorph().map(str::to_string) else {
            return LobbyStep::NotSent("nothing to undo".to_string());
        };
        self.aemorph_press(&id, MetaPress::Unarchive)
    }

    /// The notice's close: Undo is gone.
    pub fn dismiss_aemorph_archived(&mut self) {
        self.aemorphs.undo = None;
    }

    /// The notices since the last call, each once.
    pub fn take_aemorph_notices(&mut self) -> Vec<MetaNotice> {
        std::mem::take(&mut self.aemorphs.notices)
    }

    /// The lobby's answer: its three values go into the listed aemorph at once, and the list is
    /// read again. A refusal changes nothing and says why in the lobby's words.
    pub(super) fn aemorph_meta_answered(
        &mut self,
        id: PressId,
        aemorph: String,
        result: Result<AemorphMeta, BrainError>,
    ) -> Vec<LobbyEffect> {
        match self.aemorphs.pending.get(&aemorph) {
            Some((sent, _)) if *sent == id => {}
            _ => return Vec::new(),
        }
        let Some((_, press)) = self.aemorphs.pending.remove(&aemorph) else {
            return Vec::new();
        };
        let meta = match result {
            Ok(meta) => meta,
            Err(error) => {
                let refused = matches!(error, BrainError::Refused { .. });
                self.aemorphs
                    .notices
                    .push(MetaNotice::failed(&press, error));
                // No answer: the write may have landed, so the list is read again.
                return if refused {
                    Vec::new()
                } else {
                    self.read_aemorphs()
                };
            }
        };
        if let Some(row) = self.aemorph_row_mut(&aemorph) {
            row.name = meta.name.clone();
            row.pinned = meta.pinned;
            row.archived = meta.archived;
        }
        if press == MetaPress::Archive && meta.archived {
            self.aemorphs.undo = Some(aemorph);
        }
        self.read_aemorphs()
    }

    /// Why a creation of `name` about `about` cannot go now; `None` when it can.
    pub fn create_refusal(&self, name: &str, about: &str) -> Option<String> {
        if !self.serves_aemorphs() {
            return Some("this lobby does not keep aemorphs".to_string());
        }
        if self.phase != LobbyPhase::Attached {
            return Some("no lobby is attached".to_string());
        }
        if !name_fits(name) {
            return Some(NAME_REFUSED.to_string());
        }
        if about.trim().is_empty() {
            return Some("say what the aemorph is about".to_string());
        }
        if about.chars().count() > TEXT_LIMIT {
            return Some(format!("the text is longer than {TEXT_LIMIT} characters"));
        }
        if self.aemorphs.creating.is_some() {
            return Some("an aemorph is already on its way".to_string());
        }
        None
    }

    /// `POST /aemorphs`: one new aemorph with `name` and the text of what it is about. The
    /// operator's press is the go. Leg C3 has its sheet.
    pub fn create_aemorph(&mut self, name: &str, about: &str) -> LobbyStep {
        if let Some(why) = self.create_refusal(name, about) {
            return LobbyStep::NotSent(why);
        }
        self.presses += 1;
        let id = PressId(self.presses);
        self.aemorphs.creating = Some(id);
        LobbyStep::Sent {
            id,
            effects: vec![LobbyEffect::Aemorphs(AemorphEffect::Create {
                id,
                name: name.trim().to_string(),
                about: about.to_string(),
            })],
        }
    }

    /// The aemorph that the latest creation made, or why the lobby refused it, once.
    pub fn take_created(&mut self) -> Option<Result<Aemorph, String>> {
        self.aemorphs.created.take()
    }

    /// The answer of a creation: the new aemorph joins the list at once, and the list is read
    /// again.
    pub(super) fn aemorph_created(
        &mut self,
        id: PressId,
        result: Result<Aemorph, BrainError>,
    ) -> Vec<LobbyEffect> {
        if self.aemorphs.creating != Some(id) {
            return Vec::new();
        }
        self.aemorphs.creating = None;
        if let Ok(aemorph) = &result {
            self.add_aemorph(aemorph.summary());
        }
        // The sheet of leg C3: its place after the start, or the lobby's words in it.
        let mut effects = self.start_answered(id, &result);
        self.aemorphs.created = Some(result.map_err(|e| e.to_string()));
        effects.extend(self.read_aemorphs());
        effects
    }
}

#[cfg(test)]
#[path = "lobby_aemorph_meta_tests.rs"]
mod tests;
