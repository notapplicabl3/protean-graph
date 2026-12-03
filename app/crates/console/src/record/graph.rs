//! The graph's nodes, ported from the Swift app's `GraphNode.swift` and the node status of
//! `Ring.swift`: the node set, which node a stream line lights, and each node's status and two
//! stats from the snapshot. The runtime node reads the page's one `Status`. A snapshot that
//! lists the registry's nodes (`graph.nodes`) gives the node set; else the built-in list does.
//! Presentation only: a lit node moves a marker for one beat and never drives a control.

use crate::models::beat::Registry;
use crate::models::{Event, Snapshot};
use crate::record::order::{self, LimitSpend};
use crate::record::readouts::{SpendFigures, SpendLevel, counted_spend};
use crate::record::usd;
use crate::status::{Kind, Status, Tint};
use crate::wire::StreamLine;

/// The graph's nodes: the cortex (the thinker) at the hub, its two seats beside it, four nodes on
/// the orbit, and the runtime's questions node outside it. The registry adds the connectors node
/// and the describer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GraphNode {
    Cortex,
    Worker,
    Reader,
    Budget,
    Gate,
    Grader,
    Runtime,
    Questions,
    Connectors,
    Describer,
}

impl GraphNode {
    /// The built-in nodes, in the order the Swift app lists them.
    pub const ALL: [GraphNode; 8] = [
        GraphNode::Cortex,
        GraphNode::Worker,
        GraphNode::Reader,
        GraphNode::Budget,
        GraphNode::Gate,
        GraphNode::Grader,
        GraphNode::Runtime,
        GraphNode::Questions,
    ];

    /// The node's label.
    pub fn name(self) -> &'static str {
        match self {
            GraphNode::Cortex => "cortex",
            GraphNode::Worker => "worker",
            GraphNode::Reader => "reader",
            GraphNode::Budget => "budget",
            GraphNode::Gate => "gate",
            GraphNode::Grader => "grader",
            GraphNode::Runtime => "runtime",
            GraphNode::Questions => "questions",
            GraphNode::Connectors => "connectors",
            GraphNode::Describer => "describer",
        }
    }

    /// The node of a registry id: `thinker` is the cortex; `None` for an id this app does not
    /// draw.
    pub fn of_registry(id: &str) -> Option<GraphNode> {
        match id {
            "thinker" => Some(GraphNode::Cortex),
            "worker" => Some(GraphNode::Worker),
            "connectors" => Some(GraphNode::Connectors),
            "grader" => Some(GraphNode::Grader),
            "gate" => Some(GraphNode::Gate),
            "describer" => Some(GraphNode::Describer),
            _ => None,
        }
    }

    /// The node an event lights first; `None` for `launch`, `fired`, the describer's lines, a
    /// `call` from a seat the contract does not list, and a kind this app does not know.
    pub fn lit(event: &Event) -> Option<GraphNode> {
        GraphNode::lit_path(event).first().copied()
    }

    /// Every node an event lights, the one the marker moves to first. The reader's call,
    /// `branch_admitted`, `branch_refused` and `weakening` light the reader and the gate. An
    /// `order` event lights the connectors node, a worker's question the worker, a reply the
    /// cortex.
    pub fn lit_path(event: &Event) -> Vec<GraphNode> {
        use GraphNode::*;
        let seat = event.field("seat").and_then(|v| v.as_str());
        match event.event.as_str() {
            "call" => match seat {
                Some("director") => vec![Cortex],
                Some("worker") => vec![Worker],
                Some("reader") => vec![Reader, Gate],
                _ => vec![],
            },
            "branch_admitted" | "branch_refused" | "weakening" => vec![Gate, Reader],
            "verdict" | "integrated" | "branch_accepted" => vec![Grader],
            "ceiling" | "extend" | "released" | "stopped" => vec![Budget],
            "question" | "answer" => {
                if event.field("asker").and_then(|v| v.as_str()) == Some("runtime") {
                    vec![Questions]
                } else {
                    vec![Cortex]
                }
            }
            "runtime_answer" | "parked" | "repaired" | "abandoned" => vec![Questions],
            "held" | "approved" | "returned" | "blocked" | "start" | "pause" | "resume"
            | "mode" | "memory" | "no_progress" | "approve" | "stop" | "close" => vec![Runtime],
            "ideas" | "rest" | "thought" | "director" | "delivered" | "think" => vec![Cortex],
            "explore" | "worker_question" => vec![Worker],
            "reply" => vec![Cortex],
            "order" => vec![Connectors],
            "interrupted" => match seat {
                Some("director") => vec![Cortex],
                Some("worker") => vec![Worker],
                Some("reader") => vec![Reader],
                _ => vec![Budget],
            },
            _ => vec![],
        }
    }

    /// The first node of `lit_path` that the graph shows; `None` when it shows none of them.
    pub fn lit_among(event: &Event, shown: &[ShownNode]) -> Option<GraphNode> {
        GraphNode::lit_path(event)
            .into_iter()
            .find(|n| shown.iter().any(|s| s.node == *n))
    }

    /// Any stream line: an event lights its node, a transcript line the worker; a snapshot or a
    /// line this app does not read lights none.
    pub fn lit_by_line(line: &StreamLine) -> Option<GraphNode> {
        match line {
            StreamLine::Log(event) => GraphNode::lit(event),
            StreamLine::Transcript(_) => Some(GraphNode::Worker),
            StreamLine::Snapshot(_) | StreamLine::Raw(_) => None,
        }
    }
}

/// One node that the graph shows: its node and the name it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownNode {
    pub node: GraphNode,
    /// The registry's name (`thinker` for the cortex), or the built-in name.
    pub name: String,
    /// The thinker's move fires it: a line joins it to the hub.
    pub from_hub: bool,
}

/// The nodes the graph shows: the registry's (`graph.nodes`) in their order when the snapshot
/// lists them, the connectors node only with the `connectors` capability; else the built-in
/// list, with lines from the cortex to the worker and the reader. A node that this app does not
/// draw, as the node of an older brain, is left out.
pub fn shown_nodes(snapshot: Option<&Snapshot>) -> Vec<ShownNode> {
    let registry = snapshot.map(|s| Registry::of(&s.graph)).unwrap_or_default();
    let serves = snapshot.is_some_and(order::serves);
    let listed: Vec<ShownNode> = registry
        .nodes
        .iter()
        .filter_map(|n| {
            let node = GraphNode::of_registry(&n.id)?;
            (node != GraphNode::Connectors || serves).then(|| ShownNode {
                node,
                name: if n.name.is_empty() {
                    n.id.clone()
                } else {
                    n.name.clone()
                },
                from_hub: n.fired_by == "thinker",
            })
        })
        .collect();
    if !listed.is_empty() {
        return listed;
    }
    GraphNode::ALL
        .iter()
        .map(|&node| ShownNode {
            node,
            name: node.name().to_string(),
            from_hub: matches!(node, GraphNode::Worker | GraphNode::Reader),
        })
        .collect()
}

/// The connectors node is lit while an order is open and its beat runs: the snapshot has an
/// `order`, and the latest beat walked the `connectors` node. Only with the `connectors`
/// capability.
pub fn connectors_lit(snapshot: &Snapshot) -> bool {
    let walked = snapshot
        .fired
        .get("walked")
        .and_then(|w| w.as_array())
        .is_some_and(|w| w.iter().any(|n| n.as_str() == Some("connectors")));
    order::serves(snapshot) && snapshot.order.is_some() && walked
}

/// The `NOW` line while the connectors node is lit: `<name> · ord-… · work`, with the order's
/// connector from the wire (`connectors` when it names none).
pub fn order_caption(snapshot: &Snapshot) -> Option<String> {
    let order = snapshot.order.as_ref()?;
    let id = order.id.clone().unwrap_or_else(|| order.move_id.clone());
    let name = match order.connector.trim() {
        "" => GraphNode::Connectors.name(),
        name => name,
    };
    Some(format!("{name} · {id} · {}", order.state))
}

/// The colour family of a node's status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeTint {
    Idle,
    Good,
    Warning,
    Critical,
    /// The session status's own tint (the runtime node).
    Status(Tint),
}

/// A node's status from the snapshot, always with a glyph: colour is never alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeStatus {
    pub glyph: &'static str,
    pub label: String,
    pub tint: NodeTint,
    pub idle: bool,
}

impl NodeStatus {
    pub fn idle() -> NodeStatus {
        NodeStatus {
            glyph: "○",
            label: "idle".to_string(),
            tint: NodeTint::Idle,
            idle: true,
        }
    }

    fn lit(glyph: &'static str, label: &str, tint: NodeTint) -> NodeStatus {
        NodeStatus {
            glyph,
            label: label.to_string(),
            tint,
            idle: false,
        }
    }

    /// `status` is the page's one `Status`, so a lost brain reads Brain gone here too.
    pub fn of(node: GraphNode, snapshot: Option<&Snapshot>, status: &Status) -> NodeStatus {
        let Some(s) = snapshot else {
            return NodeStatus::idle();
        };
        let open = |runtime: bool| {
            s.questions
                .iter()
                .filter(|q| q.status == "open" && (q.asker == "runtime") == runtime)
                .count()
        };
        match node {
            GraphNode::Budget => {
                if matches!(status.kind, Kind::Ceiling { .. }) {
                    return NodeStatus::lit("■", "ceiling", NodeTint::Critical);
                }
                match SpendLevel::of(SpendFigures::of(s).fraction_of_allowance()) {
                    SpendLevel::Normal => NodeStatus::lit("●", "within ceilings", NodeTint::Good),
                    _ => NodeStatus::lit("▲", "near ceiling", NodeTint::Warning),
                }
            }
            GraphNode::Cortex if open(false) > 0 => {
                NodeStatus::lit("?", "asking", NodeTint::Warning)
            }
            GraphNode::Gate if s.held.as_ref().is_some_and(|h| !h.approved) => {
                NodeStatus::lit("⏸", "holding", NodeTint::Warning)
            }
            GraphNode::Grader if s.units.iter().any(|u| u.status == "failed") => {
                NodeStatus::lit("✗", "a unit failed", NodeTint::Critical)
            }
            GraphNode::Grader if s.units.iter().any(|u| u.status == "passed") => {
                NodeStatus::lit("✓", "passing", NodeTint::Good)
            }
            GraphNode::Runtime => NodeStatus {
                glyph: glyph(&status.kind),
                label: status.label.clone(),
                tint: NodeTint::Status(status.tint),
                idle: false,
            },
            GraphNode::Questions if open(true) > 0 => {
                NodeStatus::lit("?", &format!("{} open", open(true)), NodeTint::Warning)
            }
            GraphNode::Connectors if !order::serves(s) => NodeStatus::idle(),
            GraphNode::Connectors
                if s.held
                    .as_ref()
                    .is_some_and(|h| h.kind == "order" && !h.approved) =>
            {
                NodeStatus::lit("⏸", "order held", NodeTint::Warning)
            }
            GraphNode::Connectors => match &s.order {
                Some(order) if order.unreachable() => {
                    NodeStatus::lit("!", "no answer", NodeTint::Critical)
                }
                Some(order) => NodeStatus::lit("●", &order.state, NodeTint::Good),
                None => NodeStatus::idle(),
            },
            GraphNode::Describer if s.doing.as_ref().is_some_and(|d| d.seat == "describer") => {
                NodeStatus::lit("●", "writing", NodeTint::Good)
            }
            _ => NodeStatus::idle(),
        }
    }
}

/// At most two live stats per node, from the snapshot.
pub fn node_stats(node: GraphNode, snapshot: Option<&Snapshot>, status: &Status) -> Vec<String> {
    let Some(s) = snapshot else {
        return vec!["–".to_string()];
    };
    let c = s.ceilings.as_ref();
    let plural = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
    let count = |status: &str| s.units.iter().filter(|u| u.status == status).count();
    match node {
        GraphNode::Budget => vec![
            format!(
                "{}/{}",
                usd(counted_spend(s)),
                c.and_then(|c| c.allowance_usd).map_or("–".to_string(), usd)
            ),
            format!(
                "ticks {}/{}",
                s.tick,
                c.map_or("–".to_string(), |c| c.max_ticks.to_string())
            ),
        ],
        GraphNode::Cortex => vec![
            plural(s.units.len(), "unit"),
            plural(s.thoughts.len(), "thought"),
        ],
        GraphNode::Gate => vec![
            format!("mode {}", s.mode_text),
            s.held.as_ref().map_or("nothing held".to_string(), |h| {
                format!(
                    "{} {}",
                    if h.approved { "approved" } else { "held" },
                    h.kind
                )
            }),
        ],
        GraphNode::Grader => vec![
            format!("{}/{} passed", count("passed"), s.units.len()),
            format!("{} failed", count("failed")),
        ],
        GraphNode::Runtime => vec![format!("tick {}", s.tick), status.label.clone()],
        GraphNode::Worker => vec![format!(
            "cap {}",
            c.and_then(|c| c.worker_call_usd)
                .map_or("–".to_string(), usd)
        )],
        GraphNode::Reader => vec![format!(
            "cap {}",
            c.and_then(|c| c.reader_call_usd)
                .map_or("–".to_string(), usd)
        )],
        GraphNode::Questions => vec![format!(
            "{} open",
            s.questions
                .iter()
                .filter(|q| q.status == "open" && q.asker == "runtime")
                .count()
        )],
        GraphNode::Connectors => match s.order.as_ref().filter(|_| order::serves(s)) {
            Some(order) => vec![
                LimitSpend::new(&order.spend, &order.limits).text,
                plural(order.questions.len(), "question"),
            ],
            None => vec!["no order".to_string()],
        },
        GraphNode::Describer => vec![format!(
            "{}/{}",
            c.and_then(|c| c.describer_usd).map_or("–".to_string(), usd),
            c.and_then(|c| c.describer_max_usd)
                .map_or("–".to_string(), usd)
        )],
    }
}

/// The glyph of a status kind, as the Swift app draws it beside the words: never colour alone.
pub fn glyph(kind: &Kind) -> &'static str {
    match kind {
        Kind::NoBrain | Kind::Starting | Kind::BetweenCalls | Kind::Unknown => "○",
        Kind::Thinking
        | Kind::Working { .. }
        | Kind::Exploring { .. }
        | Kind::Checking { .. }
        | Kind::Describing
        | Kind::Busy => "●",
        Kind::WaitingPick { .. } | Kind::WaitingThought | Kind::WaitingAnswer { .. } => "?",
        Kind::WaitingApproval { .. } | Kind::RetryHeld { .. } | Kind::Paused => "⏸",
        Kind::Retrying { .. } | Kind::RetryQueued { .. } | Kind::Reconnecting { .. } => "↻",
        Kind::Ceiling { .. } => "◆",
        Kind::Parked => "⏾",
        Kind::Ended | Kind::Abandoned | Kind::Stopped { .. } => "■",
        Kind::BrainGone => "!",
    }
}

#[cfg(test)]
#[path = "graph_tests.rs"]
mod tests;
