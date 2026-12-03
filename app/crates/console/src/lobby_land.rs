//! Land: the lobby's `POST /land` pushes a session's accepted work (`task/<task>` in its clone)
//! into its project's repository as `protean/<task>`. The brain never touches `main` and never
//! merges; the operator merges by hand. It is a press with an effect outside the app, so it
//! confirms first: `Lobby::land` opens a `LandConfirmation` and sends nothing, and only
//! `Lobby::confirm_land` with that open confirmation sends. `land_refusal` mirrors the lobby's
//! refusals that the record can show; the lobby still checks every one.

use super::{Lobby, LobbyEffect, LobbyPhase, LobbyStep, SCRATCH_PROJECT};
use crate::controls::PressId;
use crate::models::Landed;
use crate::wire::BrainError;

/// The capability string of the land route.
pub const LAND_CAPABILITY: &str = "land";

/// What the operator must confirm before a land goes out. Only `Lobby::land` makes one.
#[derive(Clone, Debug, PartialEq)]
pub struct LandConfirmation {
    task: String,
    pub title: String,
    pub message: String,
    pub confirm_label: String,
}

impl LandConfirmation {
    /// The session this confirmation lands.
    pub fn task(&self) -> &str {
        &self.task
    }
}

/// What a press of Land did at once.
#[derive(Clone, Debug, PartialEq)]
pub enum LandStep {
    /// Nothing was sent: the operator must confirm first.
    Confirm(LandConfirmation),
    /// Nothing was sent, and why.
    NotSent(String),
}

/// How the lobby answered a land. The record read again after it shows the landing.
#[derive(Clone, Debug, PartialEq)]
pub enum LandOutcome {
    /// `200`: the push landed; the landing as the answer names it, `None` when it names none.
    Landed(Option<Landed>),
    /// A `4xx` or `5xx`, in the lobby's own words. A `5xx` can follow a push that happened.
    Refused { status: u16, error: String },
    /// No answer came back. The push may or may not have happened.
    NoAnswer(String),
    /// No request was made: the lobby file is missing, stale or refused.
    NoLobby(String),
}

impl LandOutcome {
    /// The outcome in words for the record's foot.
    pub fn words(&self, task: &str) -> String {
        match self {
            LandOutcome::Landed(Some(landed)) => landed_line(landed, task),
            LandOutcome::Landed(None) => format!("Landed as protean/{task}."),
            LandOutcome::Refused { status, error } if (400..500).contains(status) => {
                format!("Not landed: {error}")
            }
            LandOutcome::Refused { error, .. } => format!("The lobby answered: {error}"),
            LandOutcome::NoAnswer(why) => format!("No answer from the lobby: {why}"),
            LandOutcome::NoLobby(why) => format!("Not landed: no lobby: {why}"),
        }
    }
}

/// `Landed as protean/<task> at <7-character tip>, <when>`: the time as the wire wrote it.
pub fn landed_line(landed: &Landed, task: &str) -> String {
    let branch = if landed.branch.is_empty() {
        format!("protean/{task}")
    } else {
        landed.branch.clone()
    };
    let tip: String = landed.tip.chars().take(7).collect();
    format!("Landed as {branch} at {tip}, {}", landed.when)
}

/// Two names of one commit: equal, or one a prefix of the other at seven characters or more.
pub(crate) fn same_commit(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let (short, long) = if a.len() < b.len() { (a, b) } else { (b, a) };
    a == b || (short.len() >= 7 && long.starts_with(short))
}

impl Lobby {
    /// Why a land of `task` cannot go now; `None` when it can. The lobby lists `land`, a lobby
    /// answers, no land of it waits for its answer, no session is coming up, its record is read,
    /// and the record shows what the lobby checks: not live, accepted work, not landed at that
    /// tip. The live, accepted and landed refusals are the lobby's own `409` words.
    pub fn land_refusal(&self, task: &str) -> Option<String> {
        if task.is_empty() {
            return Some("no session named".to_string());
        }
        if !self.supports(LAND_CAPABILITY) {
            return Some("this lobby cannot land".to_string());
        }
        if self.phase != LobbyPhase::Attached {
            return Some("no lobby is attached".to_string());
        }
        if self.landing.contains_key(task) {
            return Some(format!(
                "a land of {task} is already waiting for its answer"
            ));
        }
        if self.is_starting() {
            return Some("a session is still coming up".to_string());
        }
        let record = match self.records.get(task) {
            None => return Some(format!("the record of {task} is not read yet")),
            Some(Err(why)) => {
                return Some(format!("the record of {task} could not be read: {why}"));
            }
            Some(Ok(record)) => record,
        };
        // The index and the record are both the lobby's word: either one says live.
        let listed = self
            .index
            .as_ref()
            .is_some_and(|i| i.sessions.iter().any(|s| s.task == task && s.live));
        if listed || record.live {
            return Some(format!("session {task} is live: stop or close it first"));
        }
        let Some(accepted) = record.accepted_tip() else {
            return Some(format!("session {task} has no accepted work"));
        };
        if record
            .landed
            .as_ref()
            .is_some_and(|l| same_commit(&l.tip, accepted))
        {
            return Some(format!("session {task} is already landed at {accepted}"));
        }
        None
    }

    /// A press of Land: it opens a confirmation and sends nothing.
    pub fn land(&mut self, task: &str) -> LandStep {
        if let Some(why) = self.land_refusal(task) {
            return LandStep::NotSent(why);
        }
        let record = self.records.get(task).and_then(|r| r.as_ref().ok());
        let target = record
            .and_then(|r| r.landed.as_ref())
            .map(|l| l.repo.clone())
            .filter(|repo| !repo.is_empty())
            .or_else(|| {
                record
                    .map(|r| r.project.trim().to_string())
                    .filter(|p| !p.is_empty() && p != SCRATCH_PROJECT)
            })
            .unwrap_or_else(|| "the project's repository".to_string());
        let confirmation = LandConfirmation {
            task: task.to_string(),
            title: format!("Push the accepted work to {target} as protean/{task}?"),
            message: "The brain never touches main; you merge the branch yourself.".to_string(),
            confirm_label: "Land".to_string(),
        };
        self.land_confirmation = Some(confirmation.clone());
        LandStep::Confirm(confirmation)
    }

    /// The operator confirmed the open Land confirmation: the land goes, if it still can.
    pub fn confirm_land(&mut self, confirmation: LandConfirmation) -> LobbyStep {
        if self.land_confirmation.as_ref() != Some(&confirmation) {
            return LobbyStep::NotSent("that confirmation is no longer open".to_string());
        }
        self.land_confirmation = None;
        let task = confirmation.task;
        if let Some(why) = self.land_refusal(&task) {
            return LobbyStep::NotSent(why);
        }
        self.presses += 1;
        let id = PressId(self.presses);
        self.landing.insert(task.clone(), id);
        LobbyStep::Sent {
            id,
            effects: vec![LobbyEffect::Land { id, task }],
        }
    }

    /// Closes the open Land confirmation. Nothing is sent.
    pub fn cancel_land(&mut self) {
        self.land_confirmation = None;
    }

    /// The Land confirmation waiting for the operator, if any.
    pub fn land_confirmation(&self) -> Option<&LandConfirmation> {
        self.land_confirmation.as_ref()
    }

    /// Whether a land of `task` waits for its answer.
    pub fn is_landing(&self, task: &str) -> bool {
        self.landing.contains_key(task)
    }

    /// The lobby's latest answer to a land of `task`.
    pub fn land_outcome(&self, task: &str) -> Option<&LandOutcome> {
        self.lands.get(task)
    }

    /// The answer: kept for its session, then the record is read again (it shows the landing,
    /// or what changed) and the index is polled.
    pub(super) fn land_answered(
        &mut self,
        id: PressId,
        task: String,
        result: Result<Option<Landed>, BrainError>,
    ) -> Vec<LobbyEffect> {
        if self.landing.get(&task) != Some(&id) {
            return Vec::new();
        }
        self.landing.remove(&task);
        let outcome = match result {
            Ok(landed) => LandOutcome::Landed(landed),
            Err(BrainError::Refused { status, error }) => LandOutcome::Refused { status, error },
            Err(BrainError::Endpoint(error)) => LandOutcome::NoLobby(error.to_string()),
            Err(other) => LandOutcome::NoAnswer(other.to_string()),
        };
        self.lands.insert(task.clone(), outcome);
        vec![LobbyEffect::FetchRecord { task }, LobbyEffect::Repoll]
    }
}

#[cfg(test)]
#[path = "lobby_land_tests.rs"]
mod tests;
