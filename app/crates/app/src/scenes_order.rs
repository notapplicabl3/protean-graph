//! The scenes of the beat and of an order to a connector, from the captured snapshots of the
//! brain's scripted fixtures in `crates/console/fixtures/`. As every scene, each sets the phase
//! without a brain, a lobby or a request.

use super::{attach, fresh, index_with_live, lobby_with, snapshot};
use crate::route::Route;
use crate::state::{LogSegment, State};
use console::StreamLine;
use console::record::panel::SidePanelTab;

const ORDER_HELD: &str = include_str!("../../console/fixtures/snapshot-order-held.json");
const FIX_HELD: &str = include_str!("../../console/fixtures/snapshot-fix-held.json");
const ORDER_INTAKE: &str = include_str!("../../console/fixtures/snapshot-order-intake.json");
const ORDER_QUESTION: &str = include_str!("../../console/fixtures/snapshot-order-question.json");
const ORDER_SHIPPED: &str = include_str!("../../console/fixtures/snapshot-order-shipped.json");
const ORDER_STOPPED: &str = include_str!("../../console/fixtures/snapshot-order-stopped.json");
const UNIT_QUESTION: &str = include_str!("../../console/fixtures/snapshot-unit-question.json");
const UNIT_REPLY: &str = include_str!("../../console/fixtures/snapshot-unit-reply.json");
const BEAT_LOG: &str = include_str!("../../console/fixtures/stream-beat.ndjson");

/// The question scenario's log as stream lines: the lines numbered in `which` (from 0).
fn beat_lines(which: impl Fn(usize) -> bool) -> Vec<StreamLine> {
    BEAT_LOG
        .lines()
        .enumerate()
        .filter(|(i, _)| which(*i))
        .map(|(_, line)| StreamLine::decode(line))
        .collect()
}

/// The fixture's session attached and live, after `lines` on its stream.
fn live_on(s: &mut State, json: &str, lines: &[StreamLine]) {
    fresh(s);
    let snapshot = snapshot(json);
    s.lobby = lobby_with(index_with_live(&snapshot));
    attach(s, snapshot, lines);
    s.route = Route::Live;
}

/// The page's group of moves open, and these moves open in it.
fn open_moves(s: &mut State, group: &str, moves: &[&str]) {
    let Some(task) = s.page_task() else { return };
    s.page.set_group(&task, group, true);
    for id in moves {
        s.page.toggle_move(&task, id);
    }
}

/// An order that returns a document, held for Approve: its rows, its limits and the words above
/// Approve.
pub fn order_held(s: &mut State) {
    live_on(s, ORDER_HELD, &[]);
}

/// An order with one unit held for Approve, with its unit.
pub fn order_held_fix(s: &mut State) {
    live_on(s, FIX_HELD, &[]);
}

/// The order in flight at `work`, with an open question of the order that the thinker answers.
pub fn order_flight(s: &mut State) {
    live_on(s, ORDER_QUESTION, &[]);
}

/// The order shipped: the `connect` move open in the flow with its report, unverified.
pub fn order_shipped(s: &mut State) {
    live_on(s, ORDER_SHIPPED, &[]);
    open_moves(s, "g0", &["m1"]);
}

/// A unit's question on the stream, then the thinker's `reply` move, open in the flow, and the
/// two events in words in Logs ▸ Events.
pub fn reply_move(s: &mut State) {
    // Lines 13, 21 and 22 of the log: the worker's question, the reply and its `thought`.
    live_on(s, UNIT_REPLY, &beat_lines(|i| [13, 21, 22].contains(&i)));
    open_moves(s, "g0", &["m2"]);
    s.page.logs_open = true;
    s.page.log_segment = LogSegment::Events;
}

/// A unit whose worker asked a question: the line under its row in the flow and in Context.
pub fn unit_question(s: &mut State) {
    live_on(s, UNIT_QUESTION, &[]);
    open_moves(s, "g0", &["m1"]);
    s.toggle_panel(SidePanelTab::Context);
}

/// A limit stopped the order: the runtime question with its two presses, under the order's block.
pub fn order_stopped(s: &mut State) {
    live_on(s, ORDER_STOPPED, &[]);
}

/// The Graph of a brain with a connector on: six nodes from the registry, the connectors node
/// lit.
pub fn graph_connectors(s: &mut State) {
    live_on(s, ORDER_INTAKE, &[]);
    s.show_graph(true);
}

/// Logs ▸ Ticks over the question scenario's log up to the beat of tick 2: each band names its
/// phases with the step's nodes, and the band of tick 2 says what triage found.
pub fn ticks_beat(s: &mut State) {
    // Line 26 of the log is the `fired` line of tick 2.
    live_on(s, UNIT_REPLY, &beat_lines(|i| i <= 26));
    s.page.logs_open = true;
    s.page.log_segment = LogSegment::Ticks;
}

#[cfg(test)]
#[path = "scenes_order_tests.rs"]
mod tests;
