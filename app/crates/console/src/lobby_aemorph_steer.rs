//! Steer of an aemorph, with the capability `aemorph_steer`: the operator writes in plain words how
//! the aemorph must change, and `POST /aemorph/steer` starts one keeper call that rewrites the
//! instructions from them. Every event goes through the lobby's one `apply`, and nothing here
//! performs IO.
//!
//! - The gate: the lobby lists `aemorph_steer` with `aemorph_keeper`, and the aemorph is listed
//!   and not archived. Without it, no rule here changes what the page shows or sends.
//! - The field (`SteerPhase`): closed, open, or its words on their way. One press sends once.
//! - Edit and Steer are not open at one time for one aemorph: opening one closes the other when it
//!   holds no change; else the press is off with the reason.
//! - The answer: the field closes and the aemorph is `updating` (the read again of
//!   `lobby_aemorph_keeper.rs` follows it until `idle`), or the field stays with the lobby's words.

use super::aemorph::AemorphEffect;
use super::aemorph_keeper::{EditPhase, lobby_words};
use super::{Lobby, LobbyEffect, LobbyPhase, LobbyStep};
use crate::controls::PressId;
use crate::models::aemorph::{Aemorph, AemorphText};
use crate::record::aemorph_keeper::UPDATING;
use crate::record::aemorph_steer as words;
use crate::wire::BrainError;
use std::collections::HashMap;

/// The capability of Steer: `POST /aemorph/steer`.
pub const AEMORPH_STEER_CAPABILITY: &str = "aemorph_steer";

/// Where the field of Steer of one aemorph is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SteerPhase {
    /// The field is closed; the head of the Instructions section has the press.
    #[default]
    Closed,
    /// The field is open; `refusal` is why the last send did not land, in the lobby's words.
    Open { refusal: Option<String> },
    /// The words are on their way.
    Sending { id: PressId },
}

/// Steer's part of the lobby.
#[derive(Clone, Debug, Default)]
pub(super) struct Steering {
    /// The field of each aemorph that is not closed.
    phases: HashMap<String, SteerPhase>,
    /// The aemorphs whose steer the lobby took, once: the app empties their fields.
    steered: Vec<String>,
}

/// The lobby refused because a keeper of the aemorph runs or waits: `409 "aemorph <id> is
/// updating"`. A `409` that says the aemorph is archived is not this.
fn updating(error: &BrainError) -> bool {
    matches!(error, BrainError::Refused { status: 409, error } if error.ends_with("is updating"))
}

impl Lobby {
    /// Whether the lobby takes a steer: the keeper and `aemorph_steer`.
    pub fn serves_steer(&self) -> bool {
        self.serves_keeper() && self.supports(AEMORPH_STEER_CAPABILITY)
    }

    /// Whether the aemorph `id` has Steer: the lobby takes a steer, and lists `id` not archived.
    /// The press, the field and the menu's item show only then.
    pub fn steer_offered(&self, id: &str) -> bool {
        self.serves_steer() && self.aemorph_summary(id).is_some_and(|a| !a.archived)
    }

    /// Where the field of Steer of `id` is. A refusal that said the aemorph updates is gone once
    /// a read says that it is idle.
    pub fn steer_phase(&self, id: &str) -> SteerPhase {
        if !self.steer_offered(id) {
            return SteerPhase::Closed;
        }
        match self.aemorphs.steer.phases.get(id) {
            Some(SteerPhase::Open { refusal: Some(why) })
                if why == UPDATING && !self.aemorph_updating(id) =>
            {
                SteerPhase::Open { refusal: None }
            }
            Some(phase) => phase.clone(),
            None => SteerPhase::Closed,
        }
    }

    /// Why the field of Steer of `id` cannot open now; `None` when it can. `drafts`: the words in
    /// the field of each text of `id`; an open field whose words differ from the text holds a
    /// change.
    pub fn steer_open_refusal(&self, id: &str, drafts: &[(AemorphText, &str)]) -> Option<String> {
        if !self.serves_steer() {
            return Some("This lobby does not take a steer.".to_string());
        }
        if !self.steer_offered(id) {
            return Some("This aemorph is archived. Unarchive it to steer it.".to_string());
        }
        if self.phase != LobbyPhase::Attached {
            return Some("No lobby is attached.".to_string());
        }
        for text in AemorphText::BOTH {
            match self.edit_phase(id, text) {
                EditPhase::Saving { .. } => return Some(words::edit_on_its_way(text)),
                EditPhase::Editing { .. } if self.edit_changes(id, text, drafts) => {
                    return Some(words::edit_open(text));
                }
                _ => {}
            }
        }
        None
    }

    /// Whether the field of `text` of `id` holds words that differ from the text now.
    fn edit_changes(&self, id: &str, text: AemorphText, drafts: &[(AemorphText, &str)]) -> bool {
        let Some(draft) = drafts.iter().find(|(t, _)| *t == text).map(|(_, d)| *d) else {
            return false;
        };
        let now = self.aemorph_page(id).map(|a| a.text(text));
        now.is_some_and(|now| now != draft)
    }

    /// Steer: the field opens. An open field of a text of `id` with no change closes. An open
    /// field stays as it is. `Err` is why it cannot open.
    pub fn open_steer(&mut self, id: &str, drafts: &[(AemorphText, &str)]) -> Result<(), String> {
        if let Some(why) = self.steer_open_refusal(id, drafts) {
            return Err(why);
        }
        for text in AemorphText::BOTH {
            if self.edit_phase(id, text) != EditPhase::Shown {
                self.cancel_edit(id, text);
            }
        }
        let phases = &mut self.aemorphs.steer.phases;
        phases
            .entry(id.to_string())
            .or_insert(SteerPhase::Open { refusal: None });
        Ok(())
    }

    /// Cancel: the field closes and nothing is sent. While the words are on their way, the field
    /// stays.
    pub fn cancel_steer(&mut self, id: &str) {
        if !matches!(self.steer_phase(id), SteerPhase::Sending { .. }) {
            self.aemorphs.steer.phases.remove(id);
        }
    }

    /// Why the send press of the words `text` for `id` is off now; `None` when it is on.
    pub fn steer_refusal(&self, id: &str, text: &str) -> Option<String> {
        if !self.steer_offered(id) {
            return self.steer_open_refusal(id, &[]);
        }
        if self.phase != LobbyPhase::Attached {
            return Some("No lobby is attached.".to_string());
        }
        if matches!(self.steer_phase(id), SteerPhase::Sending { .. }) {
            return Some(words::SENDING.to_string());
        }
        if self.aemorph_updating(id) {
            return Some(UPDATING.to_string());
        }
        if words::empty(text) {
            return Some(words::EMPTY.to_string());
        }
        words::over(text).then(words::over_bound)
    }

    /// Steer: `POST /aemorph/steer` with the words. It spends: only the operator's press sends,
    /// and one press sends once.
    pub fn send_steer(&mut self, id: &str, text: &str) -> LobbyStep {
        if let Some(why) = self.steer_refusal(id, text) {
            return LobbyStep::NotSent(why);
        }
        self.presses += 1;
        let press = PressId(self.presses);
        let phase = SteerPhase::Sending { id: press };
        self.aemorphs.steer.phases.insert(id.to_string(), phase);
        LobbyStep::Sent {
            id: press,
            effects: vec![LobbyEffect::Aemorphs(AemorphEffect::Steer {
                id: press,
                aemorph: id.to_string(),
                text: text.to_string(),
            })],
        }
    }

    /// Why Edit of a text of `id` is off now, beside the field of Steer: the reasons of
    /// `edit_refusal`, then the steer on its way, then words in the field (`steer`).
    pub fn edit_steer_refusal(&self, id: &str, steer: &str) -> Option<String> {
        if let Some(why) = self.edit_refusal(id) {
            return Some(why);
        }
        match self.steer_phase(id) {
            SteerPhase::Sending { .. } => Some(words::SENDING.to_string()),
            SteerPhase::Open { .. } if !words::empty(steer) => Some(words::EDIT_WAITS.to_string()),
            _ => None,
        }
    }

    /// Edit beside the field of Steer: when the field holds no words it closes, and the text
    /// becomes a field, as `start_edit` makes it. `None` when Edit is off.
    pub fn start_edit_beside_steer(
        &mut self,
        id: &str,
        text: AemorphText,
        steer: &str,
    ) -> Option<String> {
        if self.edit_steer_refusal(id, steer).is_some() {
            return None;
        }
        let now = self.start_edit(id, text)?;
        self.aemorphs.steer.phases.remove(id);
        Some(now)
    }

    /// The aemorphs whose steer the lobby took since the last call, each once.
    pub fn take_steered(&mut self) -> Vec<String> {
        std::mem::take(&mut self.aemorphs.steer.steered)
    }

    /// The answer of a steer: the field closes on the aemorph, which updates now; or the field
    /// stays with the lobby's words. With no answer, or a `5xx`, the steer may have landed, so the
    /// aemorph is read again.
    pub(super) fn steer_answered(
        &mut self,
        press: PressId,
        aemorph: String,
        result: Result<Aemorph, BrainError>,
    ) -> Vec<LobbyEffect> {
        let phase = self.aemorphs.steer.phases.get(&aemorph);
        let waited = phase == Some(&SteerPhase::Sending { id: press });
        match result {
            Ok(page) => {
                if waited {
                    self.aemorphs.steer.phases.remove(&aemorph);
                    self.aemorphs.steer.steered.push(aemorph.clone());
                }
                self.drop_page_reads(&aemorph);
                self.page_read(aemorph, Ok(page));
                Vec::new()
            }
            Err(error) if waited => {
                let refusal = if updating(&error) {
                    self.mark_updating(&aemorph);
                    UPDATING.to_string()
                } else {
                    lobby_words(&error)
                };
                let open = SteerPhase::Open {
                    refusal: Some(refusal),
                };
                self.aemorphs.steer.phases.insert(aemorph.clone(), open);
                // A `4xx` starts no call. With no answer, or a `5xx` of the read that follows
                // the call's registration, the call may run: the aemorph is read again.
                match error {
                    BrainError::Refused { status, .. } if status < 500 => Vec::new(),
                    _ => self.read_aemorph(&aemorph),
                }
            }
            Err(_) => Vec::new(),
        }
    }
}

#[cfg(test)]
#[path = "lobby_aemorph_steer_tests.rs"]
mod tests;
