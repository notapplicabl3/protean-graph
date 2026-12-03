//! The session flow's moves, ported from the Swift app's `FlowGroups.swift` and the move parts of
//! `ThoughtPage.swift`: where each thought landed among the moves (from the log), the groups of
//! moves between two thoughts with their counts, ticks, cost and headline, when a group opens by
//! default, and one line per move with its body. Presentation only: nothing here sends a request.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::models::{Held, HeldUnit, HistoryEntry, Idea, Move, Question, Snapshot, Thought, Unit};
use crate::record::beat::{ReplyBody, reply_headline};
use crate::record::current::PickGate;
use crate::record::order::{self, ConnectBody, HeldOrderCard};
use crate::record::{int, text, usd};

/// Where each operator thought landed among the moves. The snapshot orders the thoughts and the
/// moves apart; the session's log orders them together: a `think` row names its thought's index,
/// and a move's rows name the move. Only the log's run without a hole from byte 0 counts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlowPlacement {
    /// By thought index (from 1): how many moves the log had recorded when that thought landed.
    pub moves_before: BTreeMap<i64, usize>,
    /// The moves the run recorded in all. A thought the run does not name landed after these.
    pub recorded: usize,
    /// By span (0: before the first thought; k: after thought k): how many ticks the log's lines
    /// ran in during it.
    pub ticks: BTreeMap<usize, usize>,
}

impl FlowPlacement {
    /// The placement the log's rows give, read in offset order from byte 0 up to the first hole.
    /// A row whose `move` names one of `moves` records that move and every move before it; a
    /// `think` row with an `index` places that thought after the moves recorded so far; a row with
    /// a `tick` counts that tick in the current span. `None` without a row at byte 0.
    pub fn from_log(rows: &[HistoryEntry], moves: &[Move]) -> Option<FlowPlacement> {
        let mut ordered: Vec<&HistoryEntry> = rows.iter().collect();
        ordered.sort_by_key(|row| row.offset);
        ordered.dedup_by_key(|row| row.offset);
        if ordered.first()?.offset != 0 {
            return None;
        }
        let mut position: HashMap<&str, usize> = HashMap::new();
        for (index, m) in moves.iter().enumerate() {
            position.entry(m.id.as_str()).or_insert(index + 1);
        }
        let mut placement = FlowPlacement::default();
        let mut span = 0usize;
        let mut ticks: BTreeMap<usize, BTreeSet<i64>> = BTreeMap::new();
        let mut end = 0u64;
        for row in ordered {
            if row.offset != end {
                break;
            }
            end = row.offset + row.bytes;
            let Some(fields) = &row.line else { continue };
            if let Some(&at) = text(fields, "move").and_then(|id| position.get(id)) {
                placement.recorded = placement.recorded.max(at);
            }
            if text(fields, "event") == Some("think")
                && let Some(index) = fields.get("index").and_then(int)
                && index >= 1
                && !placement.moves_before.contains_key(&index)
            {
                placement.moves_before.insert(index, placement.recorded);
                span = index as usize;
            }
            if let Some(tick) = fields.get("tick").and_then(int) {
                ticks.entry(span).or_default().insert(tick);
            }
        }
        placement.ticks = ticks.into_iter().map(|(k, v)| (k, v.len())).collect();
        Some(placement)
    }
}

/// The moves between two operator thoughts: after the opening thought (`after` 0) or after
/// thought k, up to the next thought or now.
#[derive(Clone, Debug, PartialEq)]
pub struct MoveGroup {
    /// `g0` after the opening thought, `g<k>` after thought k: stable while moves join it.
    pub id: String,
    /// The thought the group follows: 0 for the opening thought, k (from 1) for thought k.
    pub after: usize,
    pub moves: Vec<Move>,
    /// The ticks the log's lines ran in while these moves were made; `None` when the log does not
    /// say.
    pub ticks: Option<usize>,
    /// The moves' booked cost, summed.
    pub cost_usd: f64,
}

impl MoveGroup {
    pub fn new(after: usize, moves: Vec<Move>, ticks: Option<usize>) -> MoveGroup {
        MoveGroup {
            id: format!("g{after}"),
            after,
            cost_usd: moves.iter().map(|m| m.cost_usd).sum(),
            moves,
            ticks,
        }
    }

    /// `$0.44`.
    pub fn cost(&self) -> String {
        usd(self.cost_usd)
    }

    /// The newest move's line, as the closed row shows it after the counts (`Task · u-1 passed`).
    pub fn headline(&self) -> String {
        self.moves.last().map(group_headline).unwrap_or_default()
    }

    /// `headline` on `snapshot`'s page: a `connect` move without the `connectors` capability
    /// keeps the fallback line.
    pub fn headline_on(&self, snapshot: &Snapshot) -> String {
        match self.moves.last() {
            Some(m) if m.kind == "connect" && !order::serves(snapshot) => fallback_headline(m),
            _ => self.headline(),
        }
    }

    /// `Worked 3 ticks · 2 moves · $0.44`; without the log's ticks, `2 moves · $0.44`.
    pub fn summary(&self) -> String {
        let n = self.moves.len();
        let count = format!("{n} {}", if n == 1 { "move" } else { "moves" });
        match self.ticks {
            None => format!("{count} · {}", self.cost()),
            Some(t) => format!(
                "Worked {t} {} · {count} · {}",
                if t == 1 { "tick" } else { "ticks" },
                self.cost()
            ),
        }
    }
}

/// The flow's groups in order: the moves after the opening thought up to the first thought,
/// between each two thoughts, and after the last thought up to now, each by `placement`. Without
/// a placement every thought counts as before the first move, so the moves form one group after
/// the last thought. A group with no moves is left out.
pub fn move_groups(
    thoughts: &[Thought],
    moves: &[Move],
    placement: Option<&FlowPlacement>,
) -> Vec<MoveGroup> {
    // The moves before each thought: never fewer than before the one ahead of it, never more
    // than exist.
    let mut bounds = vec![0usize];
    for index in 0..thoughts.len() {
        let raw = placement.map_or(0, |p| {
            p.moves_before
                .get(&(index as i64 + 1))
                .copied()
                .unwrap_or(p.recorded)
        });
        let last = bounds[bounds.len() - 1];
        bounds.push(moves.len().min(last.max(raw)));
    }
    bounds.push(moves.len());
    (0..=thoughts.len())
        .filter(|&after| bounds[after] < bounds[after + 1])
        .map(|after| {
            let ticks = placement.and_then(|p| p.ticks.get(&after).copied());
            MoveGroup::new(
                after,
                moves[bounds[after]..bounds[after + 1]].to_vec(),
                ticks,
            )
        })
        .collect()
}

/// Whether a group shows its moves when the operator has not chosen: only the newest group, and
/// only while the session runs (`WorkMotion::running`) and does not wait on the operator. The
/// gap between two calls is part of the run, so the group does not close and open at each call.
pub fn group_default_open(is_newest: bool, running: bool, waiting: bool) -> bool {
    is_newest && running && !waiting
}

/// The flow's line for a move without the log: the record does not place the thoughts.
pub const UNPLACED: &str = "The record does not say which move each message came before.";
/// The flow's line before the first move.
pub const NO_MOVES: &str = "Nothing is recorded yet. The activity appears after the first move.";

/// One move as one line inside an open group: a kind glyph, a headline that the glyph does not
/// repeat, UNVERIFIED on an explore, the cost, and the body that opens under it.
#[derive(Clone, Debug, PartialEq)]
pub struct MoveLine {
    pub id: String,
    pub glyph: &'static str,
    pub headline: String,
    /// `UNVERIFIED` on every explore and on a `connect` move with its report; `None` on every
    /// other move.
    pub unverified: Option<&'static str>,
    /// `$0.60`: the move's `cost_usd`.
    pub cost: String,
    /// Ideas, an explore, a task and an ask open to a body; a rest is its line.
    pub has_body: bool,
    pub body: Option<MoveBody>,
}

impl MoveLine {
    /// The line of `m` on `snapshot`'s page; `live` when the page has live controls. A
    /// `connect` move on a snapshot without the `connectors` capability keeps the fallback.
    pub fn of(m: &Move, snapshot: &Snapshot, live: bool) -> MoveLine {
        let typed = m.kind != "connect" || order::serves(snapshot);
        let report = m.kind == "connect" && m.unverified && m.report.is_some();
        MoveLine {
            id: m.id.clone(),
            glyph: if typed {
                glyph(m, &units_of(snapshot, m))
            } else {
                "·"
            },
            headline: if typed {
                headline(m)
            } else {
                fallback_headline(m)
            },
            unverified: (m.kind == "explore" || (typed && report)).then_some(UNVERIFIED),
            cost: usd(m.cost_usd),
            has_body: typed && has_body(m),
            body: MoveBody::of(m, snapshot, live),
        }
    }
}

/// What a move's body shows, by kind.
#[derive(Clone, Debug, PartialEq)]
pub enum MoveBody {
    Ideas {
        /// The live page's newest ideas move while a thought is awaited: the body links to the
        /// current card (`CURRENT_CHOICE`) and does not list the ideas.
        current: bool,
        /// `EARLIER_OPTIONS` for ideas that nobody picked and that take no pick now.
        note: Option<&'static str>,
        /// The ideas the body lists; empty while the current card shows them.
        ideas: Vec<Idea>,
        /// The acknowledged picks, each with its "You sent" line.
        picks: Vec<IdeaPick>,
    },
    Explore {
        /// The brain's outcome whole; `–` when it gave none.
        outcome: String,
        brief: Option<String>,
        branch: Option<String>,
        report: Option<String>,
    },
    Task {
        line: String,
        /// The units the move names, as the snapshot has them.
        units: Vec<Unit>,
        /// The held plan's units that this move proposed.
        held: Vec<HeldUnit>,
        /// The plan went back to the thinker or the reader refused it: no unit entered.
        dropped: bool,
    },
    Ask {
        line: String,
        /// The question the move asked, while the snapshot carries it.
        question: Option<Question>,
    },
    /// What a reply answers, and the answer whole.
    Reply(ReplyBody),
    /// An order to a connector: its task, what it returns, its outcome, the thinker's own
    /// answers, the report.
    Connect(ConnectBody),
}

/// The link in a current ideas move's body.
pub const CURRENT_CHOICE: &str = "Current choice · Go to choice";
/// The note on ideas that nobody picked and that take no pick now.
pub const EARLIER_OPTIONS: &str = "Earlier options. They are history and take no pick now.";

impl MoveBody {
    /// The body of `m`; `None` for a rest, a kind this app does not know, and a `connect` move
    /// without the `connectors` capability.
    pub fn of(m: &Move, snapshot: &Snapshot, live: bool) -> Option<MoveBody> {
        match m.kind.as_str() {
            "ideas" => {
                let current = live && PickGate::is_current(m, snapshot);
                let picks = picks(snapshot, m);
                let note = (!current && picks.is_empty() && !m.ideas.is_empty())
                    .then_some(EARLIER_OPTIONS);
                let shows = PickGate::flow_shows_ideas(m, snapshot, live);
                Some(MoveBody::Ideas {
                    current,
                    note,
                    ideas: if shows { m.ideas.clone() } else { Vec::new() },
                    picks,
                })
            }
            "explore" => Some(MoveBody::Explore {
                outcome: if m.outcome.is_empty() {
                    "–".to_string()
                } else {
                    m.outcome.clone()
                },
                brief: m.brief.clone(),
                branch: m.branch.clone(),
                report: m.report.clone(),
            }),
            "task" => Some(MoveBody::Task {
                line: m.line.clone(),
                units: units_of(snapshot, m),
                held: held_units(snapshot, m),
                dropped: matches!(m.outcome.as_str(), "returned" | "refused"),
            }),
            "ask" => Some(MoveBody::Ask {
                line: m.line.clone(),
                question: m
                    .question
                    .as_deref()
                    .and_then(|id| snapshot.questions.iter().find(|q| q.id == id).cloned()),
            }),
            "reply" => Some(MoveBody::Reply(ReplyBody::of(m, snapshot))),
            "connect" if order::serves(snapshot) => Some(MoveBody::Connect(ConnectBody::of(m))),
            _ => None,
        }
    }
}

/// The label on every explore: nothing grades one.
pub const UNVERIFIED: &str = "UNVERIFIED";

/// The row's headline: a task's outcome (`u-1 passed`), `explore: <the brief's first line>`,
/// `3 ideas`, an ask's line, `rested`, `reply to u-1`, an order's outcome; a kind this app does
/// not know, its outcome or its kind.
pub fn headline(m: &Move) -> String {
    let or = |value: &str, fallback: &str| {
        if value.is_empty() {
            fallback.to_string()
        } else {
            value.to_string()
        }
    };
    match m.kind.as_str() {
        "task" => {
            if m.outcome.is_empty() {
                or(&m.line, "task")
            } else {
                m.outcome.clone()
            }
        }
        "explore" => {
            let brief = first_line(m.brief.as_deref().unwrap_or(&m.line));
            if brief.is_empty() {
                "explore".to_string()
            } else {
                format!("explore: {brief}")
            }
        }
        "ideas" => {
            let n = m.ideas.len();
            format!("{n} {}", if n == 1 { "idea" } else { "ideas" })
        }
        "ask" => or(&m.line, "asked"),
        "rest" => or(&m.outcome, "rested"),
        "reply" => reply_headline(m),
        "connect" if m.outcome == "held" => "order held for your approve".to_string(),
        "connect" => or(&m.outcome, "order"),
        _ => fallback_headline(m),
    }
}

/// The headline of a kind this app does not know: its outcome, else its kind.
fn fallback_headline(m: &Move) -> String {
    if m.outcome.is_empty() {
        m.kind.clone()
    } else {
        m.outcome.clone()
    }
}

/// The first line of `text` that is not empty, without the spaces around it.
pub(crate) fn first_line(text: &str) -> String {
    text.lines()
        .find(|l| !l.is_empty())
        .map(|l| l.trim_matches([' ', '\t']).to_string())
        .unwrap_or_default()
}

/// The closed group's line after its counts: a task names its kind and an order its connector
/// in sentence case (`Task · u-1 passed`, `<Connector> · <outcome>`); every other headline
/// already says what the move is.
pub fn group_headline(m: &Move) -> String {
    match m.kind.as_str() {
        "task" => format!("Task · {}", headline(m)),
        "connect" => format!("{} · {}", order::move_title(m), headline(m)),
        _ => headline(m),
    }
}

/// The kind glyph: a task ✓ when every unit passed, ✗ when one failed or is blocked, ○ while it is
/// held or under way; an explore ◇, ideas ∘, an ask ?, a reply ↩, an order □, a rest and any
/// other kind ·.
pub fn glyph(m: &Move, units: &[Unit]) -> &'static str {
    match m.kind.as_str() {
        "task" => {
            if units
                .iter()
                .any(|u| u.status == "failed" || u.status == "blocked")
            {
                "✗"
            } else if !units.is_empty() && units.iter().all(|u| u.status == "passed") {
                "✓"
            } else {
                "○"
            }
        }
        "explore" => "◇",
        "ideas" => "∘",
        "ask" => "?",
        "reply" => "↩",
        "connect" => "□",
        _ => "·",
    }
}

/// Ideas, an explore, a task, an ask, a reply and an order have a body to open; a rest is its
/// line.
pub fn has_body(m: &Move) -> bool {
    matches!(
        m.kind.as_str(),
        "ideas" | "explore" | "task" | "ask" | "reply" | "connect"
    )
}

/// The units a move names, in its order, as the snapshot has them; an id it lacks is left out.
pub fn units_of(snapshot: &Snapshot, m: &Move) -> Vec<Unit> {
    m.units
        .iter()
        .filter_map(|id| snapshot.units.iter().find(|u| &u.id == id).cloned())
        .collect()
}

/// The held plan's units that `m` proposed: only while the move's outcome is `held` and the plan
/// is not approved, and only the units whose ids the move names.
pub fn held_units(snapshot: &Snapshot, m: &Move) -> Vec<HeldUnit> {
    match &snapshot.held {
        Some(held)
            if held.kind == "plan"
                && !held.approved
                && m.kind == "task"
                && m.outcome == "held"
                && !m.units.is_empty() =>
        {
            held.units
                .iter()
                .filter(|u| m.units.contains(&u.id))
                .cloned()
                .collect()
        }
        _ => Vec::new(),
    }
}

/// A move's header: its id, its kind in sentence case, the brain's outcome word, the cost, and
/// UNVERIFIED on every explore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveHeader {
    pub id: String,
    /// `Ideas`, `Explore`, `Task`, `Ask`, `Rest`, `Reply`, `Connect`; a kind this app does not
    /// know, as written.
    pub kind: String,
    pub outcome: String,
    pub unverified: Option<&'static str>,
    pub cost: String,
}

impl MoveHeader {
    pub fn of(m: &Move) -> MoveHeader {
        let kind = match m.kind.as_str() {
            "ideas" => "Ideas",
            "explore" => "Explore",
            "task" => "Task",
            "ask" => "Ask",
            "rest" => "Rest",
            "reply" => "Reply",
            "connect" => "Connect",
            other => other,
        };
        MoveHeader {
            id: m.id.clone(),
            kind: kind.to_string(),
            outcome: m.outcome.clone(),
            unverified: (m.kind == "explore").then_some(UNVERIFIED),
            cost: usd(m.cost_usd),
        }
    }
}

/// One acknowledged pick on an ideas move: the idea and the thought whose text is its pick.
#[derive(Clone, Debug, PartialEq)]
pub struct IdeaPick {
    pub idea: Idea,
    pub thought: Thought,
}

impl IdeaPick {
    /// `You sent: “Go with m1/i2: <case>”`, the thought's own text.
    pub fn line(&self) -> String {
        format!("You sent: “{}”", self.thought.text)
    }
}

/// The thought a pick sends: `Go with m1/i2: <case>`.
pub fn pick_text(m: &Move, idea: &Idea) -> String {
    format!("Go with {}/{}: {}", m.id, idea.id, idea.case_line)
        .trim()
        .to_string()
}

/// Whether `thought` is a pick of `idea` on `m`: exactly the pick's text, never a near match. A
/// thought with a `request_id` counts only when the id names this move and idea in the short
/// form `pick-<32 hex>-<move>-<idea>`.
pub fn acknowledges(thought: &Thought, m: &Move, idea: &Idea) -> bool {
    if thought.text != pick_text(m, idea) {
        return false;
    }
    let Some(id) = &thought.request_id else {
        return true;
    };
    let Some(rest) = id.strip_prefix("pick-") else {
        return false;
    };
    rest.len() > 33
        && rest.is_char_boundary(32)
        && rest[..32]
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        && rest[32..] == format!("-{}-{}", m.id, idea.id)
}

/// The ideas of `m` that the operator's thoughts picked, in the order the thoughts landed.
pub fn picks(snapshot: &Snapshot, m: &Move) -> Vec<IdeaPick> {
    snapshot
        .thoughts
        .iter()
        .filter_map(|thought| {
            m.ideas
                .iter()
                .find(|idea| acknowledges(thought, m, idea))
                .map(|idea| IdeaPick {
                    idea: idea.clone(),
                    thought: thought.clone(),
                })
        })
        .collect()
}

/// Which proposal a hold is, so a choice made on one held plan never carries to the next: the
/// thought count it was held at, then its unit ids (`3:u-1,u-2`), or its move or unit.
pub fn held_identity(held: &Held) -> String {
    let what = if held.kind == "plan" {
        held.units
            .iter()
            .map(|u| u.id.as_str())
            .collect::<Vec<_>>()
            .join(",")
    } else {
        held.move_id
            .clone()
            .or_else(|| held.unit.clone())
            .unwrap_or_else(|| held.kind.clone())
    };
    format!("{}:{what}", held.thoughts)
}

/// What is held for approval, by its kind, with the Approve label that names its target.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldProposal {
    pub body: HeldBody,
    /// What Approve releases (`Held::label`).
    pub releases: String,
    /// `Approve plan · 2 units`, `Approve retry of u-1 (attempt 2)`, `Approve explore (m2)`,
    /// `Approve order (m1)`.
    pub approve_label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum HeldBody {
    /// A plan's units, as proposed.
    Plan(Vec<HeldUnit>),
    Retry {
        unit: String,
        attempt: Option<i64>,
    },
    /// An explore's move id and its brief, whole.
    Explore {
        move_id: String,
        brief: String,
    },
    /// An order to a connector: its rows, its limits, its one unit.
    Order(HeldOrderCard),
    /// A kind this app does not know, as the brain wrote it.
    Other(String),
}

impl HeldProposal {
    pub fn of(held: &Held) -> HeldProposal {
        let releases = held.label();
        let (body, approve_label) = match held.kind.as_str() {
            "plan" => {
                let n = held.units.len();
                (
                    HeldBody::Plan(held.units.clone()),
                    format!("Approve plan · {n} unit{}", if n == 1 { "" } else { "s" }),
                )
            }
            "retry" => (
                HeldBody::Retry {
                    unit: held.unit.clone().unwrap_or_else(|| "?".to_string()),
                    attempt: held.attempt,
                },
                format!("Approve {releases}"),
            ),
            "explore" => (
                HeldBody::Explore {
                    move_id: held.move_id.clone().unwrap_or_else(|| "?".to_string()),
                    brief: held.brief.clone().unwrap_or_default(),
                },
                format!("Approve {releases}"),
            ),
            "order" => (
                HeldBody::Order(HeldOrderCard::of(held)),
                format!("Approve {releases}"),
            ),
            other => (
                HeldBody::Other(other.to_string()),
                format!("Approve {releases}"),
            ),
        };
        HeldProposal {
            body,
            releases,
            approve_label,
        }
    }

    /// `of` on `snapshot`'s page: a held order without the `connectors` capability keeps the
    /// fallback body.
    pub fn on(held: &Held, snapshot: &Snapshot) -> HeldProposal {
        let mut proposal = HeldProposal::of(held);
        if matches!(proposal.body, HeldBody::Order(_)) && !order::serves(snapshot) {
            proposal.body = HeldBody::Other(held.kind.clone());
        }
        proposal
    }
}

#[cfg(test)]
#[path = "flow_tests.rs"]
mod tests;
