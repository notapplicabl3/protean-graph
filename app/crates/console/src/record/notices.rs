//! The notices the app posts, ported from the Swift app's `Notices.swift`, `NoticeKind.swift` and
//! `NoticeSettings.swift`. `Notice::between` derives them from two snapshots of one session:
//! the session starting to wait for a thought, an explore landing its report, a unit's verdict,
//! the session ended or stopped. Transitions only: a first snapshot earns nothing, so a client
//! that attaches late is told nothing about what already stood. A notice about a wait, an end or
//! a loss reads the status words of `crate::status`; a result keeps its own words.

use std::collections::{BTreeSet, HashMap};

use crate::models::{Held, Move, Question, Snapshot};
use crate::record::unit_headline;
use crate::status::{Facts, Link, Status};

/// One kind per thing the app posts: its switch, whether it sounds, and where a click lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NoticeKind {
    Question,
    Ceiling,
    Held,
    Thought,
    Explore,
    Verdict,
    Document,
    Ended,
    BrainGone,
    Landed,
}

impl NoticeKind {
    pub const ALL: [NoticeKind; 10] = [
        NoticeKind::Question,
        NoticeKind::Ceiling,
        NoticeKind::Held,
        NoticeKind::Thought,
        NoticeKind::Explore,
        NoticeKind::Verdict,
        NoticeKind::Document,
        NoticeKind::Ended,
        NoticeKind::BrainGone,
        NoticeKind::Landed,
    ];

    /// The kind's name in the switch set: the Swift app's raw value.
    pub fn name(self) -> &'static str {
        match self {
            NoticeKind::Question => "question",
            NoticeKind::Ceiling => "ceiling",
            NoticeKind::Held => "held",
            NoticeKind::Thought => "thought",
            NoticeKind::Explore => "explore",
            NoticeKind::Verdict => "verdict",
            NoticeKind::Document => "document",
            NoticeKind::Ended => "ended",
            NoticeKind::BrainGone => "brainGone",
            NoticeKind::Landed => "landed",
        }
    }

    pub fn parse(name: &str) -> Option<NoticeKind> {
        NoticeKind::ALL.into_iter().find(|k| k.name() == name)
    }

    /// The switch's words in Settings.
    pub fn label(self) -> &'static str {
        match self {
            NoticeKind::Question => "Questions",
            NoticeKind::Ceiling => "Ceiling stops",
            NoticeKind::Held => "Held for approve",
            NoticeKind::Thought => "Waiting for a thought",
            NoticeKind::Explore => "Explores landed",
            NoticeKind::Verdict => "Unit verdicts",
            NoticeKind::Document => "Documents committed",
            NoticeKind::Ended => "Session ended or stopped",
            NoticeKind::BrainGone => "Brain gone",
            NoticeKind::Landed => "Work landed",
        }
    }

    /// What waits on the operator, or ended, sounds; what informs is silent.
    pub fn sound(self) -> bool {
        matches!(
            self,
            NoticeKind::Question
                | NoticeKind::Ceiling
                | NoticeKind::Held
                | NoticeKind::Thought
                | NoticeKind::Ended
                | NoticeKind::BrainGone
        )
    }

    /// The group whose switches hold this kind's switch in Settings.
    pub fn group(self) -> NoticeGroup {
        match self {
            NoticeKind::Question | NoticeKind::Held | NoticeKind::Thought | NoticeKind::Ceiling => {
                NoticeGroup::NeedsYou
            }
            NoticeKind::Explore
            | NoticeKind::Verdict
            | NoticeKind::Document
            | NoticeKind::Landed => NoticeGroup::Progress,
            NoticeKind::Ended | NoticeKind::BrainGone => NoticeGroup::Session,
        }
    }

    /// Where a click lands when the notice names nothing more specific.
    pub fn route(self) -> NoticeRoute {
        match self {
            NoticeKind::Thought | NoticeKind::Explore | NoticeKind::Document => {
                NoticeRoute::Flow { move_id: None }
            }
            NoticeKind::Question | NoticeKind::Held | NoticeKind::Ceiling | NoticeKind::Verdict => {
                NoticeRoute::Session { question: None }
            }
            NoticeKind::Ended | NoticeKind::BrainGone | NoticeKind::Landed => NoticeRoute::Window,
        }
    }
}

/// The titled groups of the notice switches in Settings, in their order: what waits on the
/// operator, what the session got done, and the session's own end or loss. Each kind is in one
/// group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeGroup {
    NeedsYou,
    Progress,
    Session,
}

impl NoticeGroup {
    pub const ALL: [NoticeGroup; 3] = [
        NoticeGroup::NeedsYou,
        NoticeGroup::Progress,
        NoticeGroup::Session,
    ];

    /// The group's title over its switches.
    pub fn title(self) -> &'static str {
        match self {
            NoticeGroup::NeedsYou => "Needs you",
            NoticeGroup::Progress => "Progress",
            NoticeGroup::Session => "Session",
        }
    }

    /// The group's name in a key.
    pub fn name(self) -> &'static str {
        match self {
            NoticeGroup::NeedsYou => "needs-you",
            NoticeGroup::Progress => "progress",
            NoticeGroup::Session => "session",
        }
    }

    /// The group's kinds, in the order the group shows them.
    pub fn kinds(self) -> &'static [NoticeKind] {
        match self {
            NoticeGroup::NeedsYou => &[
                NoticeKind::Question,
                NoticeKind::Held,
                NoticeKind::Thought,
                NoticeKind::Ceiling,
            ],
            NoticeGroup::Progress => &[
                NoticeKind::Explore,
                NoticeKind::Verdict,
                NoticeKind::Document,
                NoticeKind::Landed,
            ],
            NoticeGroup::Session => &[NoticeKind::Ended, NoticeKind::BrainGone],
        }
    }
}

/// Where a click on a notice lands, always on the page of its session: the flow at the named
/// move, the page at the named question, or the page as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoticeRoute {
    /// The Swift app's `home`.
    Flow {
        move_id: Option<String>,
    },
    /// The Swift app's `run`.
    Session {
        question: Option<String>,
    },
    Window,
}

/// One notice: stable per occurrence, so the same transition seen twice posts once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub id: String,
    pub title: String,
    /// The notice's line.
    pub body: String,
    pub kind: NoticeKind,
    pub route: NoticeRoute,
}

/// One document a branch committed, as the notice reads it: (branch, path, tip).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CommittedDocument {
    pub branch: String,
    pub path: String,
    pub tip: String,
}

impl Notice {
    fn new(
        id: String,
        title: &str,
        body: &str,
        kind: NoticeKind,
        route: Option<NoticeRoute>,
    ) -> Notice {
        Notice {
            id,
            title: title.to_string(),
            body: body.to_string(),
            kind,
            route: route.unwrap_or_else(|| kind.route()),
        }
    }

    /// The notices the change from `old` to `new` earns; none without an `old` of the same
    /// session. The document notices are apart (`Notice::documents`).
    pub fn between(old: Option<&Snapshot>, new: &Snapshot) -> Vec<Notice> {
        let Some(old) = old.filter(|o| o.task == new.task) else {
            return Vec::new();
        };
        let task = &new.task;
        let mut notices = Vec::new();
        if !old.awaiting_thought
            && new.awaiting_thought
            && let Some(m) = new.moves.last()
        {
            let status = Status::of(&Facts {
                awaiting_thought: true,
                last_move_kind: Some(m.kind.clone()),
                last_ideas: m.ideas.len() as i64,
                has_record: true,
                ..Facts::default()
            });
            let after = match m.kind.as_str() {
                "ideas" => {
                    let n = m.ideas.len();
                    format!(
                        "{n} idea{} on the record.",
                        if n == 1 { " is" } else { "s are" }
                    )
                }
                "rest" => String::new(),
                _ => m.line.clone(),
            };
            notices.push(Notice::new(
                format!("{task}-thought-{}", m.id),
                &status.label,
                &joined(&status.explanation, &after),
                NoticeKind::Thought,
                Some(NoticeRoute::Flow {
                    move_id: Some(m.id.clone()),
                }),
            ));
        }
        let old_moves: HashMap<&str, &Move> =
            old.moves.iter().rev().map(|m| (m.id.as_str(), m)).collect();
        for m in new.moves.iter().filter(|m| m.kind == "explore") {
            let Some(report) = &m.report else { continue };
            if old_moves
                .get(m.id.as_str())
                .is_some_and(|o| o.report.is_some())
            {
                continue;
            }
            notices.push(Notice::new(
                format!("{task}-explore-{}", m.id),
                &format!("Explore {} landed, unverified", m.id),
                &first_line(report, &m.line),
                NoticeKind::Explore,
                Some(NoticeRoute::Flow {
                    move_id: Some(m.id.clone()),
                }),
            ));
        }
        let old_units: HashMap<&str, &str> = old
            .units
            .iter()
            .rev()
            .map(|u| (u.id.as_str(), u.status.as_str()))
            .collect();
        for u in new.units.iter().filter(|u| {
            matches!(u.status.as_str(), "passed" | "failed" | "blocked")
                && old_units.get(u.id.as_str()) != Some(&u.status.as_str())
        }) {
            notices.push(Notice::new(
                format!("{task}-verdict-{}-{}-{}", u.id, u.status, u.attempts),
                &format!("{} {}", u.id, u.status),
                &unit_headline(&u.summary, &u.intent),
                NoticeKind::Verdict,
                None,
            ));
        }
        // Ended by the operator, or stopped outright (never a ceiling wait); one, not both.
        let end = Status::of(&Facts {
            live: new.live,
            terminal: new.terminal.clone(),
            stop_reason: new.stop_reason.clone(),
            has_record: true,
            ..Facts::default()
        });
        if !is_ended(old) && is_ended(new) {
            notices.push(Notice::new(
                format!("{task}-ended"),
                &end.label,
                &end.explanation,
                NoticeKind::Ended,
                None,
            ));
        } else if !stopped_outright(old) && stopped_outright(new) {
            notices.push(Notice::new(
                format!(
                    "{task}-stopped-{}",
                    new.stop_reason.as_deref().unwrap_or_default()
                ),
                &end.label,
                &end.explanation,
                NoticeKind::Ended,
                None,
            ));
        }
        notices
    }

    /// One notice per path newly present on a branch of `new`. `old` and `new` are each
    /// snapshot's committed documents, `None` when its artifacts are absent or unread (the base
    /// unknown): then nothing is told, so a passing read failure never tells every document again.
    /// Each notice routes to the newest explore move on its branch.
    pub fn documents(
        task: &str,
        old: Option<&[CommittedDocument]>,
        new: Option<&[CommittedDocument]>,
        moves: &[Move],
    ) -> Vec<Notice> {
        let (Some(old), Some(new)) = (old, new) else {
            return Vec::new();
        };
        // A path is known by its branch and path: a new tip of it is no new document.
        let seen: BTreeSet<(&str, &str)> = old
            .iter()
            .map(|d| (d.branch.as_str(), d.path.as_str()))
            .collect();
        new.iter()
            .filter(|d| !seen.contains(&(d.branch.as_str(), d.path.as_str())))
            .map(|d| {
                let explore = moves.iter().rev().find(|m| {
                    m.kind == "explore" && m.branch.as_deref() == Some(d.branch.as_str())
                });
                Notice::new(
                    format!("{task}-document-{}-{}-{}", d.branch, d.path, d.tip),
                    "Document committed",
                    &format!("{} on {}", d.path, d.branch),
                    NoticeKind::Document,
                    Some(NoticeRoute::Flow {
                        move_id: explore.map(|m| m.id.clone()),
                    }),
                )
            })
            .collect()
    }

    /// A question not seen before: "Waiting for your answer", then the question itself (or the
    /// runtime's reason).
    pub fn question(question: &Question, task: &str) -> Notice {
        let status = Status::of(&Facts {
            open_questions: 1,
            has_record: true,
            ..Facts::default()
        });
        let words = if question.text.is_empty() {
            &question.reason
        } else {
            &question.text
        };
        Notice::new(
            format!("{task}-question-{}", question.id),
            &status.label,
            &format!("{} ({}): {words}", question.id, question.asker),
            NoticeKind::Question,
            Some(NoticeRoute::Session {
                question: Some(question.id.clone()),
            }),
        )
    }

    /// Work newly held for approve: "Waiting for approval", or "Retry held" for a retry.
    /// `occurrence` keeps two holds of one session apart (the caller's own count).
    pub fn held(held: &Held, task: &str, occurrence: u64) -> Notice {
        let status = Status::of(&Facts {
            held: Some(held.clone()),
            has_record: true,
            ..Facts::default()
        });
        Notice::new(
            format!("{task}-held-{occurrence}"),
            &status.label,
            &status.explanation,
            NoticeKind::Held,
            None,
        )
    }

    /// A ceiling stop that starts to wait for extend: "Spending limit".
    pub fn ceiling(snapshot: &Snapshot, occurrence: u64) -> Notice {
        let status = Status::of(&Facts {
            link: Link::Attached,
            live: true,
            terminal: Some("stopped".to_string()),
            stop_reason: snapshot.stop_reason.clone(),
            has_record: true,
            ..Facts::default()
        });
        Notice::new(
            format!("{}-ceiling-{occurrence}", snapshot.task),
            &status.label,
            &status.explanation,
            NoticeKind::Ceiling,
            None,
        )
    }

    /// The brain gone while attached: "Brain gone", then why.
    pub fn brain_gone(task: &str, why: &str, occurrence: u64) -> Notice {
        let status = Status::of(&Facts {
            link: Link::NoBrain,
            has_record: true,
            ..Facts::default()
        });
        Notice::new(
            format!("{task}-brain-gone-{occurrence}"),
            &status.label,
            &joined(&status.explanation, why),
            NoticeKind::BrainGone,
            None,
        )
    }

    /// Whether a held notice's Approve may press: the notice named a hold and a session, and that
    /// very hold still waits in that very session.
    pub fn approve_permitted(
        named: Option<&str>,
        task: Option<&str>,
        hold: Option<&str>,
        current_task: &str,
    ) -> bool {
        match (named, task, hold) {
            (Some(named), Some(task), Some(hold)) => task == current_task && named == hold,
            _ => false,
        }
    }
}

/// The operator ended it: `stop_reason` `closed`.
fn is_ended(s: &Snapshot) -> bool {
    s.stop_reason.as_deref() == Some("closed")
}

/// `stopped`, neither the operator's close nor a ceiling stop that waits for extend.
fn stopped_outright(s: &Snapshot) -> bool {
    s.terminal.as_deref() == Some("stopped") && !is_ended(s) && !(s.live && !s.is_closed())
}

/// Two sentences with one space between; the second left out when empty.
fn joined(first: &str, second: &str) -> String {
    if second.is_empty() {
        first.to_string()
    } else {
        format!("{first} {second}")
    }
}

/// The first line that is not blank, cut at 140 characters; `fallback` when none.
pub fn first_line(text: &str, fallback: &str) -> String {
    let line = text
        .lines()
        .map(|l| l.trim_matches([' ', '\t']))
        .find(|l| !l.is_empty())
        .unwrap_or(fallback);
    if line.chars().count() > 140 {
        let head: String = line.chars().take(139).collect();
        format!("{head}…")
    } else {
        line.to_string()
    }
}

/// The master switch, on by default, and the kinds the operator switched off, as a plain set of
/// kind names; none by default. Switching a kind off stops new posts of it and never clears what
/// is posted. With the master off no kind posts, and each kind keeps its own choice for when the
/// master is on again. The app keeps both where it keeps its settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoticeSettings {
    pub master: bool,
    pub disabled: BTreeSet<String>,
}

impl Default for NoticeSettings {
    fn default() -> NoticeSettings {
        NoticeSettings {
            master: true,
            disabled: BTreeSet::new(),
        }
    }
}

impl NoticeSettings {
    /// The settings key the Swift app keeps the set under.
    pub const KEY: &'static str = "notices.disabled";

    /// Whether a notice of `kind` posts: the master is on and the kind's own switch is on.
    pub fn enabled(&self, kind: NoticeKind) -> bool {
        self.master && self.chosen(kind)
    }

    /// The kind's own switch, whatever the master says.
    pub fn chosen(&self, kind: NoticeKind) -> bool {
        !self.disabled.contains(kind.name())
    }

    /// The master switch. The kinds' own choices do not change.
    pub fn set_master(&mut self, on: bool) {
        self.master = on;
    }

    /// The kind's own switch.
    pub fn set_enabled(&mut self, on: bool, kind: NoticeKind) {
        if on {
            self.disabled.remove(kind.name());
        } else {
            self.disabled.insert(kind.name().to_string());
        }
    }
}

#[cfg(test)]
#[path = "notices_tests.rs"]
mod tests;
