//! The Ticks segment, ported from the Swift app's `Walks.swift` and `Firing.swift`: the log's
//! events grouped into bands by the brain's walk (by tick when it names none), the firing set
//! that closes a tick, the `launch` line, and the snapshot's line for the latest tick. Two walks
//! at one recorded tick are two bands (`T4·1`, `T4·2`); a walk cut before its tick was counted is
//! named. The completed count stays the snapshot's `tick`. Presentation only.

use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::models::beat::Trigger;
use crate::models::{Event, HistoryEntry, Move, Snapshot};
use crate::record::flow::units_of;
use crate::record::graph::GraphNode;
use crate::record::{int, text};

/// One firing of a tick: a node the thinker fires (`worker`, `console`, `rest`), the move it came
/// from, and the unit for a worker on a unit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Firing {
    pub node: String,
    pub move_id: Option<String>,
    pub unit: Option<String>,
}

impl Firing {
    fn from_fields(fields: &Map<String, Value>) -> Firing {
        Firing {
            node: text(fields, "node").unwrap_or_default().to_string(),
            move_id: text(fields, "move").map(str::to_string),
            unit: text(fields, "unit").map(str::to_string),
        }
    }

    /// `worker u-1`, `worker m2` (an explore), `console m1`, `rest m4`.
    pub fn label(&self) -> String {
        match self.unit.as_ref().or(self.move_id.as_ref()) {
            Some(on) => format!("{} {on}", self.node),
            None => self.node.clone(),
        }
    }
}

/// One tick's firing set: `tick` as the tick's `call` and `launch` lines carry it, the firings it
/// drew, and the registry nodes it walked, in order, up to where it ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fired {
    pub tick: i64,
    pub fire: Vec<Firing>,
    pub walked: Vec<String>,
    /// The walk's own id; `None` from an older brain.
    pub walk: Option<String>,
    /// What triage found (`question u-1`); empty on a record from before the field.
    pub triggers: Vec<String>,
}

impl Fired {
    /// `None` without a numeric `tick` that an `i64` holds.
    pub fn from_fields(fields: &Map<String, Value>) -> Option<Fired> {
        let tick = fields.get("tick").and_then(int)?;
        let list = |key: &str| match fields.get(key) {
            Some(Value::Array(items)) => items.as_slice(),
            _ => &[],
        };
        Some(Fired {
            tick,
            fire: list("fire")
                .iter()
                .filter_map(Value::as_object)
                .map(Firing::from_fields)
                .collect(),
            walked: list("walked")
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect(),
            walk: walk_of(fields),
            triggers: Trigger::list(fields),
        })
    }

    /// The `fired` event's set; `None` for any other event.
    pub fn of(event: &Event) -> Option<Fired> {
        (event.event == "fired")
            .then(|| Fired::from_fields(&event.fields))
            .flatten()
    }

    /// The snapshot's raw `fired`: the latest tick's set; `None` before the first tick and from an
    /// older brain.
    pub fn of_snapshot(snapshot: &Snapshot) -> Option<Fired> {
        Fired::from_fields(snapshot.fired.as_object()?)
    }

    /// The firings, then the nodes the last one brought, as the walk ran them:
    /// `worker u-1 → grader → gate → ref`, `rest m4 → memory`; `none` for an empty set. The brought
    /// nodes stop at the runtime's nodes that end every tick (`block`, `describe`, `save`), or at
    /// the beat's `close`.
    pub fn set_text(&self) -> String {
        let Some(last) = self.fire.last() else {
            return "none".to_string();
        };
        let mut parts = vec![
            self.fire
                .iter()
                .map(Firing::label)
                .collect::<Vec<_>>()
                .join(", "),
        ];
        if let Some(at) = self.walked.iter().rposition(|n| *n == last.node) {
            parts.extend(
                self.walked[at + 1..]
                    .iter()
                    .take_while(|n| !matches!(n.as_str(), "block" | "describe" | "save" | "close"))
                    .cloned(),
            );
        }
        parts.join(" → ")
    }

    /// `fired tick 4 · worker u-1 → grader → gate → ref`.
    pub fn event_text(&self) -> String {
        format!("fired tick {} · {}", self.tick, self.set_text())
    }

    /// `repair → block → … → save`.
    pub fn walked_text(&self) -> String {
        self.walked.join(" → ")
    }
}

/// The walk a line belongs to; `None` when absent, empty or not a string.
fn walk_of(fields: &Map<String, Value>) -> Option<String> {
    text(fields, "walk")
        .filter(|w| !w.is_empty())
        .map(str::to_string)
}

/// A model call about to start: its call id, its seat, its unit, the attempt and the tick.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Launch {
    pub call: String,
    pub seat: String,
    pub unit: Option<String>,
    pub attempt: i64,
    pub tick: i64,
    pub walk: Option<String>,
}

impl Launch {
    /// The `launch` event's fields; `None` for any other event.
    pub fn of(event: &Event) -> Option<Launch> {
        if event.event != "launch" {
            return None;
        }
        let f = &event.fields;
        Some(Launch {
            call: text(f, "call").unwrap_or("?").to_string(),
            seat: text(f, "seat").unwrap_or("?").to_string(),
            unit: text(f, "unit").map(str::to_string),
            // An attempt the brain does not name is the first: a retry is never inferred.
            attempt: f.get("attempt").and_then(int).unwrap_or(1),
            tick: f.get("tick").and_then(int).unwrap_or(0),
            walk: walk_of(f),
        })
    }

    /// `launch c5 · worker · u-1 · attempt 1` (no unit for the thinker and an explore).
    pub fn text(&self) -> String {
        let mut parts = vec![format!("launch {}", self.call), self.seat.clone()];
        parts.extend(self.unit.clone());
        parts.push(format!("attempt {}", self.attempt));
        parts.join(" · ")
    }
}

/// The session page's line for the latest tick: `tick 4 · fired: worker u-1 → grader → gate →
/// ref`. An empty set says `queued: worker` and the move when the latest move's worker firing
/// waits in the queue, else `fired: none`. `None` without `fired`.
pub fn firing_line(snapshot: &Snapshot) -> Option<String> {
    let fired = Fired::of_snapshot(snapshot)?;
    Some(if !fired.fire.is_empty() {
        format!("tick {} · fired: {}", fired.tick, fired.set_text())
    } else if let Some(m) = queued_worker_move(snapshot) {
        format!("tick {} · queued: worker {}", fired.tick, m.id)
    } else {
        format!("tick {} · fired: none", fired.tick)
    })
}

/// The latest move when its worker firing waits in the queue: an explore still `pending`, or a
/// task held for approve or with a unit still `pending`.
pub fn queued_worker_move(snapshot: &Snapshot) -> Option<&Move> {
    let m = snapshot.moves.last()?;
    let waits = match m.kind.as_str() {
        "explore" => m.outcome == "pending",
        "task" => {
            m.outcome == "held" || units_of(snapshot, m).iter().any(|u| u.status == "pending")
        }
        _ => false,
    };
    waits.then_some(m)
}

/// What a band is keyed by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum BandKey {
    Walk(String),
    Tick(i64),
    BeforeFirstTick,
}

/// One event in a band.
#[derive(Clone, Debug, PartialEq)]
pub struct BandItem {
    /// The pane's sequence number, or the log row's byte offset.
    pub id: u64,
    pub event: Event,
    /// The node the event lights; the runtime's row when it lights none.
    pub node: GraphNode,
    /// A seat `call`: drawn as a span.
    pub is_call: bool,
}

/// One band of the Ticks segment: a walk, a tick, or the time before the first tick.
#[derive(Clone, Debug, PartialEq)]
pub struct TickBand {
    pub key: BandKey,
    /// The tick the walk ran at; `None` before the first tick.
    pub tick: Option<i64>,
    pub items: Vec<BandItem>,
    /// The walk's `fired` line, once it came.
    pub fired: Option<Fired>,
    /// From 1, among the bands that share this tick, in the order they began.
    pub ordinal: usize,
    /// Another band carries the same tick.
    pub shares_tick: bool,
    /// A walk with no `fired` line that a later walk at the same tick replaced: it ended before
    /// its tick was counted.
    pub is_cut: bool,
}

impl TickBand {
    pub fn walk(&self) -> Option<&str> {
        match &self.key {
            BandKey::Walk(w) => Some(w),
            _ => None,
        }
    }

    pub fn id(&self) -> String {
        match &self.key {
            BandKey::Walk(w) => format!("walk:{w}"),
            BandKey::Tick(t) => format!("tick:{t}"),
            BandKey::BeforeFirstTick => "before".to_string(),
        }
    }

    /// `T4`; `T4·1`, `T4·2` for walks that share tick 4; `PRE` before the first tick.
    pub fn label(&self) -> String {
        match self.tick {
            None => "PRE".to_string(),
            Some(t) if self.shares_tick => format!("T{t}·{}", self.ordinal),
            Some(t) => format!("T{t}"),
        }
    }

    /// `Walk at recorded tick 4`, `Walk 2 at recorded tick 4` when walks share it, `Tick 4` from a
    /// brain that names no walk, `Before the first tick`. Never a progress claim.
    pub fn title(&self) -> String {
        match (self.tick, self.walk()) {
            (None, _) => "Before the first tick".to_string(),
            (Some(t), None) => format!("Tick {t}"),
            (Some(t), Some(_)) if self.shares_tick => {
                format!("Walk {} at recorded tick {t}", self.ordinal)
            }
            (Some(t), Some(_)) => format!("Walk at recorded tick {t}"),
        }
    }

    /// `Ended before its tick was counted` for a cut walk.
    pub fn note(&self) -> Option<&'static str> {
        self.is_cut.then_some("Ended before its tick was counted")
    }

    /// Dollars charged by this band's calls.
    pub fn charged(&self) -> f64 {
        self.items
            .iter()
            .filter(|i| i.is_call)
            .filter_map(|i| i.event.field("charge_usd").and_then(Value::as_f64))
            .sum()
    }

    /// The bands of log rows (history), each item identified by its byte offset; the last
    /// `limit`.
    pub fn from_log(rows: &[HistoryEntry], limit: usize) -> Vec<TickBand> {
        let events: Vec<(u64, Event)> = rows
            .iter()
            .filter_map(|row| {
                let line = row.line.clone()?;
                let event: Event = serde_json::from_value(Value::Object(line)).ok()?;
                (!event.event.is_empty()).then_some((row.offset, event))
            })
            .collect();
        TickBand::bands(&events, limit)
    }

    /// The bands of `events` in order, each with its id; the last `limit`. An event's band is its
    /// walk's, else its tick's (joining the latest walk at that tick); an event with neither
    /// joins the band before it, or the first band after it, or the band before the first tick.
    /// A `launch` or a `fired` line without a walk draws and keys nothing.
    pub fn bands(events: &[(u64, Event)], limit: usize) -> Vec<TickBand> {
        let kept: Vec<&(u64, Event)> = events
            .iter()
            .filter(|(_, e)| {
                !matches!(e.event.as_str(), "launch" | "fired") || walk_of(&e.fields).is_some()
            })
            .collect();
        let tick = |e: &Event| e.field("tick").and_then(int);
        let mut walk_tick: HashMap<String, i64> = HashMap::new();
        let mut latest_walk_at: HashMap<i64, String> = HashMap::new();
        let mut keys: Vec<Option<BandKey>> = vec![None; kept.len()];
        let mut own = vec![false; kept.len()];
        let mut last: Option<BandKey> = None;
        for (index, (_, event)) in kept.iter().enumerate() {
            if let Some(walk) = walk_of(&event.fields) {
                if !walk_tick.contains_key(&walk)
                    && let Some(at) = tick(event)
                {
                    walk_tick.insert(walk.clone(), at);
                }
                if let Some(&at) = walk_tick.get(&walk) {
                    latest_walk_at.insert(at, walk.clone());
                }
                keys[index] = Some(BandKey::Walk(walk));
            } else if let Some(at) = tick(event) {
                keys[index] = Some(match latest_walk_at.get(&at) {
                    Some(walk) => BandKey::Walk(walk.clone()),
                    None => BandKey::Tick(at),
                });
            } else {
                keys[index] = last.clone();
                continue;
            }
            own[index] = true;
            last = keys[index].clone();
        }
        let mut next: Option<BandKey> = None;
        for index in (0..kept.len()).rev() {
            if own[index] {
                next = keys[index].clone();
            }
            if keys[index].is_none() {
                keys[index] = next.clone();
            }
        }
        let mut bands: Vec<TickBand> = Vec::new();
        let mut position: HashMap<BandKey, usize> = HashMap::new();
        for (index, (id, event)) in kept.iter().enumerate() {
            let key = keys[index].clone().unwrap_or(BandKey::BeforeFirstTick);
            let slot = *position.entry(key.clone()).or_insert_with(|| {
                let at = match &key {
                    BandKey::Walk(w) => walk_tick.get(w).copied(),
                    BandKey::Tick(t) => Some(*t),
                    BandKey::BeforeFirstTick => None,
                };
                bands.push(TickBand {
                    key: key.clone(),
                    tick: at,
                    items: Vec::new(),
                    fired: None,
                    ordinal: 1,
                    shares_tick: false,
                    is_cut: false,
                });
                bands.len() - 1
            });
            match event.event.as_str() {
                "fired" => bands[slot].fired = Fired::of(event),
                "launch" => {}
                _ => bands[slot].items.push(BandItem {
                    id: *id,
                    event: event.clone(),
                    node: GraphNode::lit(event).unwrap_or(GraphNode::Runtime),
                    is_call: event.event == "call",
                }),
            }
        }
        // By tick (none first), then the order each band began.
        bands.sort_by_key(|b| b.tick.unwrap_or(-1));
        let mut by_tick: HashMap<i64, Vec<usize>> = HashMap::new();
        for (index, band) in bands.iter().enumerate() {
            if let Some(at) = band.tick {
                by_tick.entry(at).or_default().push(index);
            }
        }
        for indices in by_tick.values() {
            for (ordinal, &index) in indices.iter().enumerate() {
                let band = &mut bands[index];
                band.ordinal = ordinal + 1;
                band.shares_tick = indices.len() > 1;
                band.is_cut =
                    band.walk().is_some() && band.fired.is_none() && ordinal + 1 < indices.len();
            }
        }
        let skip = bands.len().saturating_sub(limit);
        bands.split_off(skip)
    }
}

#[cfg(test)]
#[path = "walks_tests.rs"]
mod tests;
