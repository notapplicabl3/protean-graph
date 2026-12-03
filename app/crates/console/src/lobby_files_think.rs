//! A thought with files: its send through `Session::press` with the ids of the thought
//! composer's attached files (`send_think`), and the brain's answer to it after each session
//! event (`follow_attach`). Only a thought composer's draft follows a session: a chat's draft
//! follows the lobby's answer to its question.

use crate::attach::{Composer, DraftEvent};
use crate::controls::{Press, PressId, PressOutcome};
use crate::lobby::{Lobby, LobbyEffect};
use crate::session::{PressStep, Session};

/// Send and Return on a session's thought composer: the thought with the ids of its attached
/// files, through `Session::press`. A file that is read or sent refuses it (S12). The draft
/// clears only when the brain takes the thought (`follow_attach`).
pub fn send_think(lobby: &mut Lobby, session: &mut Session, text: &str) -> PressStep {
    let Some(task) = session.snapshot().map(|s| s.task.clone()) else {
        return PressStep::NotSent("no snapshot yet".to_string());
    };
    let composer = Composer::Thought(task);
    if let Some(why) = lobby.draft_refusal(&composer) {
        return PressStep::NotSent(why.to_string());
    }
    let press = Press::Think {
        text: text.to_string(),
        decide: false,
        files: lobby.draft_ids(&composer),
    };
    let carries = match &press {
        Press::Think { files, .. } => !files.is_empty(),
        _ => false,
    };
    let step = session.press(press);
    if let (true, PressStep::Sent { id, .. }) = (carries, &step) {
        lobby.draft_apply(&composer, DraftEvent::Sent { press: *id });
    }
    step
}

/// After each session event: a thought with files that the brain took takes them out of the
/// draft; one that it refused, or that no answer reached, leaves them. A thought with no answer
/// may have landed: its files wait for a snapshot newer than that, which shows whether it did.
/// True when one changed, and the removals to run.
pub fn follow_attach(lobby: &mut Lobby, session: &Session) -> (bool, Vec<LobbyEffect>) {
    let answer = session.last_answer();
    let seen = session.snapshot_count();
    type Follow = (Composer, Option<PressId>, Option<Vec<String>>);
    let drafts: Vec<Follow> = lobby
        .files
        .drafts
        .iter()
        .filter(|(composer, _)| matches!(composer, Composer::Thought(_)))
        .map(|(composer, draft)| {
            let unsure = draft.unanswered().filter(|(since, _)| seen > *since);
            let ids = unsure.map(|(_, ids)| ids.into_iter().map(str::to_string).collect());
            (composer.clone(), draft.sent_press(), ids)
        })
        .collect();
    let (mut changed, mut effects) = (false, Vec::new());
    for (composer, press, unsure) in drafts {
        let snapshot = session
            .snapshot()
            .filter(|s| composer.task() == Some(s.task.as_str()));
        if let (Some(ids), Some(snapshot)) = (unsure, snapshot) {
            let landed = ids
                .iter()
                .any(|id| lobby.file_named(&composer, id, Some(snapshot)) == Some(true));
            let event = DraftEvent::Snapshot { seen, landed };
            effects.extend(lobby.draft_apply(&composer, event));
        }
        let Some(press) = press else { continue };
        let event = match answer.filter(|a| a.id == press) {
            Some(answered) => match answered.outcome {
                PressOutcome::Landed(_) => DraftEvent::Accepted { press },
                PressOutcome::Refused(_) => DraftEvent::Declined { press },
                PressOutcome::NoAnswer(_) => DraftEvent::NoAnswer { press, seen },
            },
            None if session.pending().iter().any(|p| p.id == press) => continue,
            None => DraftEvent::NoAnswer { press, seen },
        };
        effects.extend(lobby.draft_apply(&composer, event));
        changed = true;
    }
    (changed, effects)
}
