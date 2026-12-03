//! The scenes of Steer, over a
//! lobby that lists `aemorph_steer` with the keeper's two capabilities: the page of Calculus II
//! with the field of Steer open and words in it, and the page of Thesis notes after a steer, with
//! the steer row at the top of Changes, opened on the operator's words and the instructions of
//! before and of after. From the fixtures `aemorph-keeper.json` and `aemorph-steer.json`, and the
//! fixtures of the aemorphs' scenes. The library's own presses run, with the lobby's answers
//! applied in place: no lobby, no brain, no request. As every scene, each sets the phase and its
//! drivers never start.

use super::aemorph_page::{Reads, answer, over, page_of};
use super::aemorphs::{CALCULUS, THESIS};
use crate::state::State;
use console::lobby::{AEMORPH_STEER_CAPABILITY, LobbyEvent};
use console::models::aemorph::{Aemorph, AemorphEntry};
use rune::TextEdit;
use std::time::Instant;

const STEERED: &str = include_str!("../../console/fixtures/aemorph-steer.json");

/// The words in the field of `aemorph-steer`.
pub const STEER_WORDS: &str = "Answer with Socratic questions. Ask me one question at a time, \
     and wait for my answer before the next step.\nStop using LaTeX: write the math in plain words.";

/// The page of Thesis notes after a steer, and the steer's entry whole.
pub fn steered() -> (Aemorph, AemorphEntry) {
    let whole: serde_json::Value = serde_json::from_str(STEERED).unwrap_or_default();
    (
        serde_json::from_value(whole["page"].clone()).unwrap_or_default(),
        serde_json::from_value(whole["entry"].clone()).unwrap_or_default(),
    )
}

/// The reads of the aemorphs' scenes, with Thesis notes after the steer.
pub(super) fn steer_reads() -> Reads {
    let (page, entry) = steered();
    let mut reads = Reads::new();
    reads.pages.insert(THESIS.to_string(), page);
    reads.entries.insert((THESIS.to_string(), 4), entry);
    reads
}

/// The Chat page over a lobby that also lists `aemorph_steer`, with `reads`.
pub(super) fn over_steer(s: &mut State, reads: &Reads) {
    over(s, reads);
    let mut index = s.lobby.index().cloned().unwrap_or_default();
    index
        .capabilities
        .push(AEMORPH_STEER_CAPABILITY.to_string());
    s.lobby.apply(LobbyEvent::Index {
        index,
        now: Instant::now(),
    });
    s.lobby_queued.clear();
}

/// The page of Calculus II with the field of Steer open under the head of its Instructions, the
/// operator's words in it and the cursor at their end.
pub fn aemorph_steer(s: &mut State) {
    let reads = steer_reads();
    over_steer(s, &reads);
    page_of(s, CALCULUS, &reads);
    if s.lobby.open_steer(CALCULUS, &[]).is_ok() {
        let mut field = TextEdit::new(STEER_WORDS);
        field.focused = true;
        *s.aemorphs.page.steer_field_mut(CALCULUS) = field;
    }
}

/// The page of Thesis notes after a steer: its new instructions, and the steer row at the top of
/// Changes, opened on `Your words` over the instructions of before and of after.
pub fn aemorph_steered(s: &mut State) {
    let reads = steer_reads();
    over_steer(s, &reads);
    page_of(s, THESIS, &reads);
    let effects = s.lobby.open_change(THESIS, 4);
    s.lobby_queued.extend(effects);
    answer(s, &reads);
    s.lobby_queued.clear();
}

#[cfg(test)]
#[path = "scenes_aemorph_steer_tests.rs"]
mod tests;
