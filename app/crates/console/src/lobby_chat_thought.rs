//! A reply's proposed thought (R20 to R25): it goes to the live
//! session through `Session::press`, once (`send_thought`), and `follow_thoughts` reads the brain's
//! answer to it after each session event. The key of a proposed thought is its conversation's
//! `ChatKey` and the seat turn that proposed it. A thread of the chat home has no session, so its
//! reply proposes no thought.

use crate::chat_key::ChatKey;
use crate::controls::{self, Press, PressId, PressOutcome};
use crate::lobby::{Lobby, wire_time};
use crate::models::{ChatTurn, Snapshot};
use crate::record::chat::NO_ANSWER_YET;
use crate::record::clock;
use crate::session::{Effect, PressStep, Session};

/// The refusal of a thought in a thread of the chat home.
const NO_SESSION: &str = "this chat has no session";

/// One proposed thought: the transcript's seat turn that proposed it, by its time and its words.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ThoughtKey {
    pub when: String,
    pub think: String,
}

impl ThoughtKey {
    /// The key of a seat turn that proposes a thought; `None` for any other turn, and for a
    /// reply that the transcript does not hold yet (it has no time).
    pub fn of(turn: &ChatTurn) -> Option<ThoughtKey> {
        let think = turn.proposed()?;
        (!turn.when.is_empty()).then(|| ThoughtKey {
            when: turn.when.clone(),
            think: think.to_string(),
        })
    }
}

/// Where one proposed thought is (R22 to R25). A thought with no entry was never pressed in this
/// launch, or its press can go again; `Lobby::thought_state` reads the snapshot first.
#[derive(Clone, Debug, PartialEq)]
pub enum ThoughtSend {
    /// The press went to the live session; no answer yet.
    Sending { press: PressId },
    /// The brain took it, at `when` (seconds since the epoch).
    Sent { when: f64 },
    /// The brain refused it, or no answer came back, in those words. The press is on again.
    Failed { reason: String },
    /// The session changed before the brain answered: the thought may have landed. The press
    /// stays off until the session is live in the app again and its snapshot says.
    Unconfirmed,
}

impl Lobby {
    /// Where the proposed thought of `turn` is: sent when the snapshot of the session that this
    /// app holds live has it (the brain's truth, so a relaunch keeps it), else the state of its
    /// press in this launch. `None`: never pressed, or the press can go again.
    pub fn thought_state(
        &self,
        session: &Session,
        chat: &ChatKey,
        turn: &ChatTurn,
    ) -> Option<ThoughtSend> {
        let key = ThoughtKey::of(turn)?;
        let live = session
            .snapshot()
            .filter(|s| chat.task() == Some(s.task.as_str()));
        if let Some(when) = live.and_then(|s| landed(s, &key)) {
            return Some(ThoughtSend::Sent { when });
        }
        self.chats.get(chat)?.thought(&key).cloned()
    }
}

/// The thought that a seat turn of the conversation `chat` proposes, for its row: `None` for a
/// turn that proposes none, and always `None` in the chat home, whose threads have no session.
pub fn proposed_thought<'a>(chat: &ChatKey, turn: &'a ChatTurn) -> Option<&'a str> {
    chat.task()?;
    turn.proposed()
}

/// Why the proposed thought of `turn` in the conversation `chat` cannot go now; `None` when it
/// can (R21, R24). It goes only to the session that this app holds live, through its press rules;
/// any other session's reason is the record's, else `press_refusal`'s. A thread of the chat home
/// has no session to send it to, so its refusal comes first.
pub fn thought_refusal(
    lobby: &Lobby,
    session: &Session,
    chat: &ChatKey,
    turn: &ChatTurn,
) -> Option<String> {
    let Some(task) = chat.task() else {
        return Some(NO_SESSION.to_string());
    };
    let Some(key) = ThoughtKey::of(turn) else {
        return Some(match turn.proposed() {
            None => "this turn proposes no thought".to_string(),
            Some(_) => "the transcript is read again first".to_string(),
        });
    };
    match lobby.thought_state(session, chat, turn) {
        Some(ThoughtSend::Sending { .. }) => {
            return Some("the thought is on its way to the brain".to_string());
        }
        Some(ThoughtSend::Sent { .. }) => return Some("the thought was sent".to_string()),
        Some(ThoughtSend::Unconfirmed) => return Some(NO_ANSWER_YET.to_string()),
        _ => {}
    }
    let press = think(&key);
    if session.snapshot().is_some_and(|s| s.task == task) {
        return session.press_refusal(&press);
    }
    let record = lobby.record(task).and_then(|r| r.as_ref().ok());
    Some(
        record
            .and_then(|r| controls::refusal(r, &press))
            .unwrap_or_else(|| "no live brain is attached".to_string()),
    )
}

fn think(key: &ThoughtKey) -> Press {
    Press::Think {
        text: key.think.clone(),
        decide: false,
        files: Vec::new(),
    }
}

/// "Send as a thought" (R20, R22): the proposed thought of `turn` goes through `Session::press`
/// as `Press::Think { decide: false }`, once. The session's effects come back to run.
pub fn send_thought(
    lobby: &mut Lobby,
    session: &mut Session,
    chat: &ChatKey,
    turn: &ChatTurn,
) -> Result<Vec<Effect>, String> {
    if let Some(why) = thought_refusal(lobby, session, chat, turn) {
        return Err(why);
    }
    let Some(key) = ThoughtKey::of(turn) else {
        return Err("the transcript is read again first".to_string());
    };
    match session.press(think(&key)) {
        PressStep::Sent { id, effects } => {
            lobby
                .chat_mut(chat)
                .thoughts
                .insert(key, ThoughtSend::Sending { press: id });
            Ok(effects)
        }
        PressStep::Confirm(_) => {
            // A thought never confirms; a session that asks sends nothing.
            session.cancel_confirmation();
            Err("the session asked for a confirmation".to_string())
        }
        PressStep::NotSent(why) => Err(why),
    }
}

/// The time at which the brain took the proposed thought of `key`, from `snapshot`: an
/// operator's thought with the same words, created at or after the turn that proposed it.
/// `None` when no thought matches, or a time is not a wire time.
fn landed(snapshot: &Snapshot, key: &ThoughtKey) -> Option<f64> {
    let proposed = wire_time(&key.when)?;
    snapshot
        .thoughts
        .iter()
        .filter(|t| t.text == key.think)
        .filter_map(|t| wire_time(&t.created))
        .find(|created| *created >= proposed)
        .map(|(seconds, nanos)| seconds as f64 + f64::from(nanos) / 1e9)
}

/// After each session event: a thought on its way that the brain answered becomes sent, or
/// failed in the brain's words (R23, R25). One whose press the session no longer waits for, with
/// no answer, is unconfirmed: it may have landed. An unconfirmed thought resolves when its
/// session is live in the app again: sent when the snapshot has it, else its press is on again.
/// `now` is seconds since the epoch. True when one changed.
pub fn follow_thoughts(lobby: &mut Lobby, session: &Session, now: f64) -> bool {
    let answer = session.last_answer();
    let mut changed = false;
    for (key, chat) in lobby.chats.iter_mut() {
        // First the thoughts that were unconfirmed before this event: one that became so now
        // waits for a later snapshot.
        let task = key.task();
        if let Some(live) = session.snapshot().filter(|s| task == Some(s.task.as_str())) {
            chat.thoughts.retain(|key, state| {
                if *state != ThoughtSend::Unconfirmed {
                    return true;
                }
                changed = true;
                match landed(live, key) {
                    Some(when) => {
                        *state = ThoughtSend::Sent { when };
                        true
                    }
                    None => false,
                }
            });
        }
        for state in chat.thoughts.values_mut() {
            let ThoughtSend::Sending { press } = state else {
                continue;
            };
            let press = *press;
            let next = match answer.filter(|a| a.id == press) {
                Some(answered) => match &answered.outcome {
                    PressOutcome::Landed(event) => ThoughtSend::Sent {
                        when: event.ts.as_deref().and_then(clock::unix).unwrap_or(now),
                    },
                    PressOutcome::Refused(error) => ThoughtSend::Failed {
                        reason: error.clone(),
                    },
                    PressOutcome::NoAnswer(why) => ThoughtSend::Failed {
                        reason: format!("no answer from the brain, it may have landed ({why})"),
                    },
                },
                None if session.pending().iter().any(|p| p.id == press) => continue,
                None => ThoughtSend::Unconfirmed,
            };
            *state = next;
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
#[path = "lobby_chat_thought_tests.rs"]
mod tests;
