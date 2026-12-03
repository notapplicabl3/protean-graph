//! The presses of one session console: when a press can go, the confirmation step, the send,
//! and the brain's answer. Moved out of `session.rs` whole. Restart session's Stop is fed to its
//! state here (`restart.rs`): its confirmed send, and the brain's answer.

use super::{Effect, Phase, PressStep, Session};
use crate::controls::{
    self, Answered, Checked, Cleared, Confirmation, Pending, Press, PressId, PressOutcome,
};
use crate::models::Event;
use crate::restart::{Restart, RestartEffect, RestartEvent};
use crate::wire::BrainError;

impl Session {
    /// Why `press` cannot go now; `None` when it can: attached, allowed by the snapshot, and no
    /// press of the same kind pending.
    pub fn press_refusal(&self, press: &Press) -> Option<String> {
        let Phase::Attached { .. } = self.phase else {
            return Some("no live brain is attached".to_string());
        };
        let Some(snapshot) = &self.snapshot else {
            return Some("no snapshot yet".to_string());
        };
        if let Some(why) = controls::refusal(snapshot, press) {
            return Some(why);
        }
        if self
            .pending
            .iter()
            .any(|p| p.session == snapshot.task && p.press.conflicts(press))
        {
            return Some(format!(
                "a {} is still on its way to the brain",
                press.operation()
            ));
        }
        if matches!(press, Press::Extend { .. }) && self.extend_awaits_snapshot {
            return Some("the last extend is not in the snapshot yet".to_string());
        }
        if matches!(press, Press::Restart) && self.restart.is_busy() {
            return Some("a restart is already on its way".to_string());
        }
        None
    }

    /// Restart session's state.
    pub fn restart(&self) -> &Restart {
        &self.restart
    }

    /// Feeds Restart session's state (`restart::follow` reads the lobby for it).
    pub(crate) fn restart_apply(&mut self, event: RestartEvent) -> Vec<RestartEffect> {
        self.restart.apply(event)
    }

    /// Whether `press` can go now.
    pub fn can_press(&self, press: &Press) -> bool {
        self.press_refusal(press).is_none()
    }

    /// A press. A money press opens a confirmation and sends nothing.
    pub fn press(&mut self, press: Press) -> PressStep {
        if let Some(why) = self.press_refusal(&press) {
            return PressStep::NotSent(why);
        }
        let Some(snapshot) = &self.snapshot else {
            return PressStep::NotSent("no snapshot".to_string());
        };
        match controls::check(snapshot, press) {
            Err(why) => PressStep::NotSent(why),
            Ok(Checked::Ready(cleared)) => self.send(cleared),
            Ok(Checked::Confirm(confirmation)) => {
                self.confirmation = Some(confirmation.clone());
                PressStep::Confirm(confirmation)
            }
        }
    }

    /// The operator confirmed the open confirmation: its press goes, if it still can.
    pub fn confirm(&mut self, confirmation: Confirmation) -> PressStep {
        if self.confirmation.as_ref() != Some(&confirmation) {
            return PressStep::NotSent("that confirmation is no longer open".to_string());
        }
        self.confirmation = None;
        if let Some(why) = self.press_refusal(confirmation.press()) {
            return PressStep::NotSent(why);
        }
        let Some(snapshot) = &self.snapshot else {
            return PressStep::NotSent("no snapshot".to_string());
        };
        let restart = matches!(confirmation.press(), Press::Restart).then(|| snapshot.task.clone());
        let step = match controls::confirm(snapshot, confirmation) {
            Ok(cleared) => self.send(cleared),
            Err(why) => PressStep::NotSent(why),
        };
        // A confirmed Restart went as its Stop: the restart follows that press.
        if let (Some(task), PressStep::Sent { id, .. }) = (restart, &step) {
            self.restart
                .apply(RestartEvent::StopSent { task, stop: *id });
        }
        step
    }

    /// Closes the open confirmation. Nothing is sent.
    pub fn cancel_confirmation(&mut self) {
        self.confirmation = None;
    }

    fn send(&mut self, cleared: Cleared) -> PressStep {
        let (Phase::Attached { endpoint, .. }, Some(snapshot)) = (&self.phase, &self.snapshot)
        else {
            return PressStep::NotSent("no live brain is attached".to_string());
        };
        self.presses += 1;
        let id = PressId(self.presses);
        let endpoint = endpoint.clone();
        self.pending.push(Pending {
            id,
            press: cleared.press().clone(),
            session: snapshot.task.clone(),
        });
        PressStep::Sent {
            id,
            effects: vec![Effect::Send {
                endpoint,
                id,
                press: cleared,
            }],
        }
    }

    pub(super) fn press_answered(
        &mut self,
        id: PressId,
        result: Result<Event, BrainError>,
    ) -> Vec<Effect> {
        let Some(index) = self.pending.iter().position(|p| p.id == id) else {
            return Vec::new();
        };
        let pending = self.pending.remove(index);
        // A restart's Stop: a refusal, or no answer, ends the restart in its words.
        if let Restart::Stopping { stop, .. } = &self.restart
            && *stop == id
        {
            let result = match &result {
                Ok(_) => Ok(()),
                Err(BrainError::Refused { error, .. }) => Err(format!("Not stopped: {error}")),
                Err(other) => Err(format!("No answer from the brain to the stop: {other}")),
            };
            self.restart
                .apply(RestartEvent::StopAnswered { stop: id, result });
        }
        // An answer counts only for the session it was sent for.
        if self.snapshot.as_ref().map(|s| s.task.as_str()) != Some(pending.session.as_str()) {
            return Vec::new();
        }
        let outcome = match result {
            Ok(event) => PressOutcome::Landed(event),
            Err(BrainError::Refused { error, .. }) => PressOutcome::Refused(error),
            Err(other) => PressOutcome::NoAnswer(other.to_string()),
        };
        let landed = matches!(outcome, PressOutcome::Landed(_));
        if landed {
            match &pending.press {
                Press::Think { text, .. } if *text == self.draft => self.draft.clear(),
                Press::Extend { .. } => self.extend_awaits_snapshot = true,
                _ => {}
            }
        }
        self.last_answer = Some(Answered {
            id,
            press: pending.press,
            outcome,
        });
        // A landed press is not shown yet: ask for the snapshot that shows it.
        if landed {
            self.request_fetch()
        } else {
            Vec::new()
        }
    }
}
