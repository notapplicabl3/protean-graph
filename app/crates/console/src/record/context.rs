//! The Context tab. Its structure: nine
//! sections in one fixed order (`Section`), each with a header that starts with its meaning word
//! and one quiet line while it is empty, built from one snapshot (`ContextPanel`). Long lists show
//! five rows, then "Show all N" (`Rows`). The Delivered section is the brain's running summary,
//! ported from the Swift app's `Delivered.swift` and `ContextSummary.swift`: read leniently from
//! the snapshot's raw `delivered` value, as markdown blocks with one receipt line. Also the
//! describer's three events as the event pane writes them.

use serde_json::{Map, Value};

use crate::models::{Event, Mode, OpenItem, Snapshot};
use crate::record::beat::unit_question;
use crate::record::clock::WireTime;
use crate::record::current::{CurrentRequest, Destination};
use crate::record::last_session::project_name;
use crate::record::markdown::{self, Block};
use crate::record::readouts::SpendDetails;
use crate::record::{clock, int, text, unit_headline, usd};
use crate::status::Status;

/// One branch tip the summary read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeliveredTip {
    pub branch: String,
    pub tip: String,
}

/// The brain's running summary of what the session delivered: the four blocks as markdown
/// (`text`), when the describer wrote it and at which tick, the base and the tips it read, the
/// call's cost, the session's describer spend (`total_usd`) and whether the diff was cut. The
/// brain's own `seen` is not read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Delivered {
    pub text: String,
    pub created: String,
    pub tick: i64,
    pub base: Option<String>,
    pub tips: Vec<DeliveredTip>,
    /// This summary's call.
    pub cost_usd: f64,
    /// Every describer call of the session: booked in `cost_usd`, never counted against the
    /// allowance.
    pub total_usd: f64,
    /// The brain cut the diff's patch before the call.
    pub cut: bool,
}

impl Delivered {
    /// The summary in a snapshot's raw `delivered`; `None` for null, another type, or an object
    /// without a string `text`. Every other part is read leniently.
    pub fn from_value(value: &Value) -> Option<Delivered> {
        let fields = value.as_object()?;
        let number = |key: &str| fields.get(key).and_then(Value::as_f64).unwrap_or(0.0);
        Some(Delivered {
            text: text(fields, "text")?.to_string(),
            created: text(fields, "created").unwrap_or_default().to_string(),
            tick: fields.get("tick").and_then(int).unwrap_or(0),
            base: text(fields, "base").map(str::to_string),
            tips: tips(fields),
            cost_usd: number("cost_usd"),
            total_usd: number("total_usd"),
            cut: fields.get("cut").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

fn tips(fields: &Map<String, Value>) -> Vec<DeliveredTip> {
    let Some(Value::Array(items)) = fields.get("tips") else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(Value::as_object)
        .map(|tip| DeliveredTip {
            branch: text(tip, "branch").unwrap_or_default().to_string(),
            tip: text(tip, "tip").unwrap_or_default().to_string(),
        })
        .collect()
}

/// What Context shows in the summary's place: the summary's blocks with one receipt line, or one
/// quiet line before the first summary. `describing` is true while the snapshot names a
/// describer call on a live page.
#[derive(Clone, Debug, PartialEq)]
pub struct ContextSummary {
    /// The current summary; `None` before the first, or when its text is blank.
    pub delivered: Option<Delivered>,
    /// The summary's markdown blocks; empty before the first summary.
    pub blocks: Vec<Block>,
    pub describing: bool,
}

impl ContextSummary {
    /// The line before the first summary.
    pub const FIRST_TICK: &'static str = "The summary arrives after the first tick.";
    /// The seat of the describer's call in `doing`.
    pub const DESCRIBER_SEAT: &'static str = "describer";

    pub fn new(snapshot: Option<&Snapshot>, live: bool) -> ContextSummary {
        let delivered = snapshot
            .and_then(|s| Delivered::from_value(&s.delivered))
            .filter(|d| !d.text.trim().is_empty());
        let blocks = match &delivered {
            Some(d) => {
                let parsed = markdown::blocks(&d.text);
                if parsed.is_empty() {
                    vec![Block::paragraph(&d.text)]
                } else {
                    parsed
                }
            }
            None => Vec::new(),
        };
        let describing = live
            && snapshot
                .and_then(|s| s.doing.as_ref())
                .is_some_and(|d| d.seat == Self::DESCRIBER_SEAT);
        ContextSummary {
            delivered,
            blocks,
            describing,
        }
    }

    /// The line in the summary's place before the first summary; `None` once one landed.
    pub fn quiet(&self) -> Option<&'static str> {
        self.delivered.is_none().then_some(Self::FIRST_TICK)
    }

    /// `as of tick 4 · $0.37 this session · 3m 00s ago`, with ` · diff cut` when the brain cut the
    /// patch. The age is left out when `created` is not a wire time. `None` before the first
    /// summary. `now` is in seconds since the Unix epoch.
    pub fn receipt(&self, now: f64) -> Option<String> {
        let d = self.delivered.as_ref()?;
        let mut parts = vec![
            format!("as of tick {}", d.tick),
            format!("{} this session", usd(d.total_usd)),
        ];
        if let Some(created) = clock::unix(&d.created) {
            parts.push(clock::ago(created, now));
        }
        if d.cut {
            parts.push("diff cut".to_string());
        }
        Some(parts.join(" · "))
    }
}

/// What a describer event says about its call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DescriberOutcome {
    /// `described`: a new summary landed.
    Landed,
    /// `describe_failed`: a call ended with no text.
    Failed,
    /// `describe_skipped`: the node made no call.
    Skipped,
}

/// One of the describer's three events. None raises a notice or lights a node.
#[derive(Clone, Debug, PartialEq)]
pub struct DescriberEvent {
    pub outcome: DescriberOutcome,
    pub tick: Option<i64>,
    pub reason: Option<String>,
    pub cost_usd: Option<f64>,
    pub total_usd: Option<f64>,
    pub cut: bool,
}

impl DescriberEvent {
    /// `None` for any other event.
    pub fn of(event: &Event) -> Option<DescriberEvent> {
        let outcome = match event.event.as_str() {
            "described" => DescriberOutcome::Landed,
            "describe_failed" => DescriberOutcome::Failed,
            "describe_skipped" => DescriberOutcome::Skipped,
            _ => return None,
        };
        let f = &event.fields;
        Some(DescriberEvent {
            outcome,
            tick: f.get("tick").and_then(int),
            reason: text(f, "reason").map(str::to_string),
            cost_usd: f.get("cost_usd").and_then(Value::as_f64),
            total_usd: f.get("total_usd").and_then(Value::as_f64),
            cut: f.get("cut") == Some(&Value::Bool(true)),
        })
    }

    /// `summary landed · tick 4 · $0.12 · $0.40 this session · diff cut`,
    /// `summary failed · tick 4 · refused · $0.05`, `summary skipped · tick 4 · budget`.
    pub fn text(&self) -> String {
        let at = format!(
            "tick {}",
            self.tick.map_or("?".to_string(), |t| t.to_string())
        );
        let reason = self.reason.clone().unwrap_or_else(|| "?".to_string());
        let mut parts: Vec<String> = match self.outcome {
            DescriberOutcome::Landed => vec!["summary landed".to_string(), at],
            DescriberOutcome::Failed => vec!["summary failed".to_string(), at, reason],
            DescriberOutcome::Skipped => vec!["summary skipped".to_string(), at, reason],
        };
        if self.outcome != DescriberOutcome::Skipped {
            parts.extend(self.cost_usd.map(usd));
        }
        if self.outcome == DescriberOutcome::Landed {
            parts.extend(self.total_usd.map(|t| format!("{} this session", usd(t))));
            if self.cut {
                parts.push("diff cut".to_string());
            }
        }
        parts.join(" · ")
    }
}

/// The Context tab's sections, top to bottom. The order never changes between ticks (A10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    /// Two key-value lines: the project, the state, the mode, the spend and the ticks.
    Status,
    /// The seed thought, verbatim.
    Goal,
    /// What waits on the operator.
    NeedsYou,
    /// Where the work stands, in the thinker's words.
    Standing,
    /// The brain's summary of what the session delivered.
    Delivered,
    /// The units in plan order.
    Plan,
    /// The thought record's open items.
    Open,
    /// The operator's decisions.
    YourWords,
    /// The workspace and the branches; collapsed until the operator opens it.
    Details,
}

impl Section {
    pub const ALL: [Section; 9] = [
        Section::Status,
        Section::Goal,
        Section::NeedsYou,
        Section::Standing,
        Section::Delivered,
        Section::Plan,
        Section::Open,
        Section::YourWords,
        Section::Details,
    ];

    /// The header: sentence case, the meaning word first (A12).
    pub fn title(self) -> &'static str {
        match self {
            Section::Status => "Status",
            Section::Goal => "Goal",
            Section::NeedsYou => "Needs you",
            Section::Standing => "Standing",
            // The brain's summary opens with its own "Delivered." block, so the header does not
            // say that word a second time.
            Section::Delivered => "Summary",
            Section::Plan => "Plan",
            Section::Open => "Open",
            Section::YourWords => "Your words",
            Section::Details => "Details",
        }
    }

    /// The section's part of the view's keys: `context-head-needs-you`.
    pub fn key(self) -> &'static str {
        match self {
            Section::Status => "status",
            Section::Goal => "goal",
            Section::NeedsYou => "needs-you",
            Section::Standing => "standing",
            Section::Delivered => "delivered",
            Section::Plan => "plan",
            Section::Open => "open",
            Section::YourWords => "your-words",
            Section::Details => "details",
        }
    }

    /// The one quiet line under the header of an empty section: what will show there (A18,
    /// A19). `None` for Status and Details, which always have values.
    pub fn empty_line(self) -> Option<&'static str> {
        match self {
            Section::Goal => Some("No seed thought is recorded."),
            Section::NeedsYou => Some("Nothing waits on you."),
            Section::Standing => {
                Some("The standing arrives with the thinker's first accepted move.")
            }
            Section::Delivered => Some(ContextSummary::FIRST_TICK),
            Section::Plan => Some("No units yet. The plan arrives with the first task move."),
            Section::Open => Some("No open items. The thinker lists what is still live here."),
            Section::YourWords => {
                Some("No decisions yet. A thought marked as a decision shows here.")
            }
            Section::Status | Section::Details => None,
        }
    }

    /// Only Details is behind a collapse (A3); Status, Goal, Needs you and Standing never are
    /// (A15).
    pub fn collapses(self) -> bool {
        self == Section::Details
    }

    /// A list that shows `ROWS_SHOWN` rows, then "Show all N" (A17).
    pub fn truncates(self) -> bool {
        matches!(self, Section::Plan | Section::Open | Section::YourWords)
    }
}

/// How many rows a long list shows before "Show all N" (A17: a shipped convention).
pub const ROWS_SHOWN: usize = 5;
/// The words of the press that returns a list to its first rows.
pub const SHOW_FEWER: &str = "Show fewer";
/// How many lines the goal shows until the operator asks for the whole text.
pub const GOAL_LINES: usize = 2;
/// The words of the Details press that opens the Documents tab.
pub const DOCUMENTS_PRESS: &str = "Open the Documents tab";

/// The goal's press: `Show the whole goal` while it is clamped, `Show less` while it is whole.
pub fn goal_toggle(whole: bool) -> &'static str {
    if whole {
        "Show less"
    } else {
        "Show the whole goal"
    }
}

/// `4 of 100`: the ticks against the limit; the count alone without ceilings.
pub fn ticks_against(tick: i64, max_ticks: Option<i64>) -> String {
    match max_ticks {
        Some(max) => format!("{tick} of {max}"),
        None => tick.to_string(),
    }
}

/// A list's rows as the panel shows them: the first `ROWS_SHOWN`, or every row once the operator
/// asked for all.
#[derive(Clone, Debug, PartialEq)]
pub struct Rows<T> {
    pub shown: Vec<T>,
    pub total: usize,
    /// `Show all 7` while rows are hidden, `Show fewer` while every row shows; `None` for a list
    /// of `ROWS_SHOWN` rows or fewer.
    pub toggle: Option<String>,
}

impl<T: Clone> Rows<T> {
    pub fn of(rows: &[T], all: bool) -> Rows<T> {
        let total = rows.len();
        let long = total > ROWS_SHOWN;
        let shown = if long && !all {
            rows[..ROWS_SHOWN].to_vec()
        } else {
            rows.to_vec()
        };
        let toggle = long.then(|| {
            if all {
                SHOW_FEWER.to_string()
            } else {
                format!("Show all {total}")
            }
        });
        Rows {
            shown,
            total,
            toggle,
        }
    }
}

/// A section's header: its title, then ` · ` and the count where the section has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub title: &'static str,
    pub count: Option<String>,
}

impl Header {
    /// `Needs you · 2`, `Plan · 3 of 7 passed`, `Standing`.
    pub fn text(&self) -> String {
        match &self.count {
            Some(count) => format!("{} · {count}", self.title),
            None => self.title.to_string(),
        }
    }
}

/// One labelled fact (A14).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub key: &'static str,
    pub value: String,
}

/// The status strip: the project and the state, then the mode, the spend against the allowance
/// and the ticks against the limit (A1, A14, A25). The state is the status row's own words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusStrip {
    pub lines: [Vec<Fact>; 2],
}

impl StatusStrip {
    /// The space between two facts on a line.
    pub const SEPARATOR: &'static str = "  ·  ";

    pub fn new(snapshot: &Snapshot, status: &Status) -> StatusStrip {
        let fact = |key, value: String| Fact { key, value };
        let mode = match snapshot.mode() {
            Some(mode) => Mode::as_str(mode).to_string(),
            None => snapshot.mode_text.clone(),
        };
        StatusStrip {
            lines: [
                vec![
                    fact(
                        "Project",
                        project_name(&snapshot.project)
                            .unwrap_or("Scratch")
                            .to_string(),
                    ),
                    fact("State", status.label.clone()),
                ],
                vec![
                    fact("Mode", mode),
                    fact("Spend", SpendDetails::of(snapshot).headline),
                    fact(
                        "Ticks",
                        ticks_against(
                            snapshot.tick,
                            snapshot.ceilings.as_ref().map(|c| c.max_ticks),
                        ),
                    ),
                ],
            ],
        }
    }

    /// One line as text (`Mode hold  ·  Spend $1.60 of $25.80`) and the byte range of each key.
    pub fn text(line: &[Fact]) -> (String, Vec<(usize, usize)>) {
        let mut words = String::new();
        let mut keys = Vec::new();
        for (i, fact) in line.iter().enumerate() {
            if i > 0 {
                words.push_str(StatusStrip::SEPARATOR);
            }
            keys.push((words.len(), words.len() + fact.key.len()));
            words.push_str(fact.key);
            words.push(' ');
            words.push_str(&fact.value);
        }
        (words, keys)
    }
}

/// One thing that waits on the operator, named exactly (A21): the chooser's name for the
/// request, and what it waits on in the record's own words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    /// The request's identity (`CurrentRequest::id`).
    pub id: String,
    pub name: String,
    pub detail: String,
}

impl Waiting {
    /// `None` for the plain thought wait, which needs no response.
    pub fn of(request: &CurrentRequest, snapshot: &Snapshot) -> Option<Waiting> {
        let detail = match request {
            CurrentRequest::Thought => return None,
            CurrentRequest::Extend { reason } if reason.is_empty() => {
                "The brain supplied no reason. Extend to continue.".to_string()
            }
            CurrentRequest::Extend { reason } => format!("{reason}. Extend to continue."),
            CurrentRequest::Resume => "Resume to let the session continue.".to_string(),
            CurrentRequest::Question { id, .. } => snapshot
                .open_question(id)
                .map(|q| q.text.clone())
                .unwrap_or_default(),
            CurrentRequest::Approval { label, .. } => format!("Approve releases {label}."),
            CurrentRequest::Pick { move_id } => {
                let line = snapshot
                    .moves
                    .iter()
                    .find(|m| &m.id == move_id)
                    .map(|m| m.line.clone())
                    .unwrap_or_default();
                format!("Pick one idea of {move_id}: {line}")
            }
        };
        Some(Waiting {
            id: request.id(),
            name: request.short(),
            detail,
        })
    }
}

/// A unit's status mark: states that must be told apart look different (A11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitMark {
    Passed,
    Failed,
    Blocked,
    Pending,
    /// A word this app does not mark (`descoped`); the row keeps the brain's word.
    Other,
}

impl UnitMark {
    pub fn of(status: &str) -> UnitMark {
        match status {
            "passed" => UnitMark::Passed,
            "failed" => UnitMark::Failed,
            "blocked" => UnitMark::Blocked,
            "pending" => UnitMark::Pending,
            _ => UnitMark::Other,
        }
    }
}

/// One unit of the plan (A22): its mark, its id, its one sentence, the attempts above one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanRow {
    pub id: String,
    /// The brain's word, verbatim.
    pub status: String,
    pub mark: UnitMark,
    /// The summary; the intent's first sentence when the summary is empty.
    pub line: String,
    /// `2 attempts`; `None` at one attempt or none.
    pub attempts: Option<String>,
    /// The worker's open question, with the words that it waits for the thinker (`beat`).
    pub question: Option<String>,
}

/// One decision of the operator, verbatim, with its time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub text: String,
    pub time: WireTime,
}

/// What the Context tab shows, section by section, from one snapshot. The view draws these
/// values in `Section::ALL`'s order.
#[derive(Clone, Debug, PartialEq)]
pub struct ContextPanel {
    pub strip: StatusStrip,
    /// The seed thought, verbatim; `""` when the record has none.
    pub goal: String,
    /// The requests that need a response, in the status precedence: the status row's rule.
    pub needs: Vec<Waiting>,
    pub standing: String,
    pub summary: ContextSummary,
    pub plan: Vec<PlanRow>,
    pub passed: usize,
    pub open: Vec<OpenItem>,
    /// The decisions, newest first.
    pub words: Vec<Said>,
    /// The workspace path and the branch count.
    pub details: Vec<Fact>,
}

impl ContextPanel {
    /// `destination` is the status row's (`Destination::new`); `live` is a live page, where the
    /// describer's call shows; `now` is in seconds since the Unix epoch.
    pub fn new(
        snapshot: &Snapshot,
        status: &Status,
        destination: &Destination,
        live: bool,
        now: f64,
    ) -> ContextPanel {
        let record = snapshot.thought.clone().unwrap_or_default();
        let plan: Vec<PlanRow> = snapshot
            .units
            .iter()
            .map(|u| PlanRow {
                id: u.id.clone(),
                status: u.status.clone(),
                mark: UnitMark::of(&u.status),
                line: unit_headline(&u.summary, &u.intent),
                attempts: (u.attempts > 1).then(|| format!("{} attempts", u.attempts)),
                question: unit_question(u),
            })
            .collect();
        let workspace = if snapshot.workspace.trim().is_empty() {
            "No workspace recorded".to_string()
        } else {
            snapshot.workspace.clone()
        };
        let branches = snapshot.artifacts.as_ref().map_or_else(
            || "Not published by this brain".to_string(),
            |a| a.branches.len().to_string(),
        );
        ContextPanel {
            strip: StatusStrip::new(snapshot, status),
            goal: record.thought,
            needs: destination
                .requests
                .iter()
                .filter_map(|r| Waiting::of(r, snapshot))
                .collect(),
            standing: record.standing,
            summary: ContextSummary::new(Some(snapshot), live),
            passed: plan.iter().filter(|r| r.mark == UnitMark::Passed).count(),
            plan,
            open: record.open,
            words: record
                .decided
                .iter()
                .rev()
                .map(|d| Said {
                    text: d.text.clone(),
                    time: WireTime::new(&d.created, now),
                })
                .collect(),
            details: vec![
                Fact {
                    key: "Workspace",
                    value: workspace,
                },
                Fact {
                    key: "Branches",
                    value: branches,
                },
            ],
        }
    }

    /// The section's header, with the count of Needs you and the passed units of the Plan.
    pub fn header(&self, section: Section) -> Header {
        let count = match section {
            Section::NeedsYou if !self.needs.is_empty() => Some(self.needs.len().to_string()),
            Section::Plan if !self.plan.is_empty() => {
                Some(format!("{} of {} passed", self.passed, self.plan.len()))
            }
            _ => None,
        };
        Header {
            title: section.title(),
            count,
        }
    }

    /// The section shows nothing but its header and its quiet line.
    pub fn is_empty(&self, section: Section) -> bool {
        match section {
            Section::Status | Section::Details => false,
            Section::Goal => self.goal.trim().is_empty(),
            Section::NeedsYou => self.needs.is_empty(),
            Section::Standing => self.standing.trim().is_empty(),
            Section::Delivered => self.summary.delivered.is_none(),
            Section::Plan => self.plan.is_empty(),
            Section::Open => self.open.is_empty(),
            Section::YourWords => self.words.is_empty(),
        }
    }

    /// The quiet line in place of an empty section's content; `None` while it has content.
    pub fn quiet(&self, section: Section) -> Option<&'static str> {
        if self.is_empty(section) {
            section.empty_line()
        } else {
            None
        }
    }
}

#[cfg(test)]
#[path = "context_tests.rs"]
mod tests;
