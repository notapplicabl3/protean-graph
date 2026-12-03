//! Steer of an aemorph as the window's state (`console::lobby` and `console::record::aemorph_steer`):
//! the words in the field of
//! Steer of each aemorph, the press that opens the field (in the head of the Instructions section
//! and as `Steer…` in the aemorph's menu), Cancel, and the send press. Every press goes through
//! the lobby (`Lobby::open_steer`, `Lobby::send_steer`); a view calls no wire. A steer spends:
//! only the send press sends one, and Return in the field adds a line.

use super::aemorph_page::PageUi;
use crate::state::State;
use console::lobby::{EditPhase, LobbyStep, SteerPhase};
use console::models::aemorph::AemorphText;
use rune::{TextEdit, Tx};

impl PageUi {
    /// The field of Steer of `id`.
    pub fn steer_field(&self, id: &str) -> TextEdit {
        self.steer
            .get(id)
            .cloned()
            .unwrap_or_else(|| TextEdit::new(""))
    }

    /// The words in the field of Steer of `id`.
    pub fn steer_words(&self, id: &str) -> String {
        self.steer
            .get(id)
            .map(|e| e.text.clone())
            .unwrap_or_default()
    }

    pub fn steer_field_mut(&mut self, id: &str) -> &mut TextEdit {
        self.steer
            .entry(id.to_string())
            .or_insert_with(|| TextEdit::new(""))
    }

    /// The words in the field of each text of `id`, for the rule that Edit and Steer are not
    /// open at one time.
    pub fn text_drafts(&self, id: &str) -> Vec<(AemorphText, String)> {
        AemorphText::BOTH
            .into_iter()
            .map(|text| (text, self.field(id, text).text.clone()))
            .collect()
    }
}

impl State {
    /// Why the press that opens the field of Steer of `id` is off now; `None` when it is on.
    pub fn steer_open_refusal(&self, id: &str) -> Option<String> {
        let drafts = self.aemorphs.page.text_drafts(id);
        let drafts: Vec<(AemorphText, &str)> =
            drafts.iter().map(|(t, d)| (*t, d.as_str())).collect();
        self.lobby.steer_open_refusal(id, &drafts)
    }

    /// Steer: the field opens under the head of the Instructions section, with the cursor in it.
    /// An open field of a text with no change closes; one with a change holds Steer back, and a
    /// toast says why.
    pub fn open_steer(&mut self, id: &str, tx: &mut Tx) {
        let drafts = self.aemorphs.page.text_drafts(id);
        let drafts: Vec<(AemorphText, &str)> =
            drafts.iter().map(|(t, d)| (*t, d.as_str())).collect();
        let open: Vec<AemorphText> = AemorphText::BOTH
            .into_iter()
            .filter(|t| self.lobby.edit_phase(id, *t) != EditPhase::Shown)
            .collect();
        if let Err(why) = self.lobby.open_steer(id, &drafts) {
            return self.toast("Steer not open".to_string(), Some(why), tx);
        }
        for text in open {
            if self.lobby.edit_phase(id, text) == EditPhase::Shown {
                *self.aemorphs.page.field_mut(id, text) = TextEdit::new("");
            }
        }
        self.aemorphs.page.steer_field_mut(id).focused = true;
    }

    /// Cancel: the field closes, and its words go. Nothing is sent.
    pub fn cancel_steer(&mut self, id: &str) {
        self.lobby.cancel_steer(id);
        if self.lobby.steer_phase(id) == SteerPhase::Closed {
            *self.aemorphs.page.steer_field_mut(id) = TextEdit::new("");
        }
    }

    /// The send press of the field: the words go to the keeper, once. The field stays until the
    /// lobby takes them; a refusal keeps it with its words.
    pub fn send_steer(&mut self, id: &str, tx: &mut Tx) {
        let words = self.aemorphs.page.steer_words(id);
        match self.lobby.send_steer(id, &words) {
            LobbyStep::Sent { effects, .. } => self.run_lobby(effects),
            LobbyStep::NotSent(why) => self.toast("Steer not sent".to_string(), Some(why), tx),
        }
    }

    /// `Steer…` in the aemorph's menu, on its row and on its page: the page opens with the field
    /// open and the cursor in it.
    pub fn steer_from_menu(&mut self, id: &str, tx: &mut Tx) {
        self.close_aemorph_menu();
        self.open_aemorph(id, tx);
        self.open_steer(id, tx);
    }

    /// After an apply: the field of each aemorph whose steer the lobby took is empty again.
    pub(crate) fn follow_steer(&mut self) {
        for id in self.lobby.take_steered() {
            *self.aemorphs.page.steer_field_mut(&id) = TextEdit::new("");
        }
    }
}
