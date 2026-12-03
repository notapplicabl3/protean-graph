//! The session page in the Swift shape, driven through `rune::Runtime`: the panel's toggles,
//! a document asked for once and read when its bytes land, Pop out, the groups, the status row,
//! Spend, More ▸ Graph, Logs, Land on a record, Escape, and the Context tab's sections.

use super::tests::{click, disabled, keys, open_more, runtime, runtime_at, settle};
use super::*;
use crate::state::Dialog;
use console::lobby::LobbyEffect;
use console::record::context::Section;
use console::{DocumentKey, DocumentState, Effect, Phase};
use rune::{Key, KeyEvent, Mods, Runtime};
use std::sync::Arc;

fn has(rt: &Runtime<State>, key: &str) -> bool {
    keys(rt).iter().any(|k| k == key)
}

/// The element keyed `key`: its rect `[x, y, w, h]` in window points.
fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .rect
}

/// The documents the session asked for, in the effects it queued.
fn fetches(rt: &Runtime<State>) -> Vec<(DocumentKey, console::reads::Generation)> {
    rt.state
        .queued
        .iter()
        .filter_map(|e| match e {
            Effect::FetchDocument {
                key, generation, ..
            } => Some((key.clone(), *generation)),
            _ => None,
        })
        .collect()
}

fn lands(rt: &Runtime<State>) -> usize {
    rt.state
        .lobby_queued
        .iter()
        .filter(|e| matches!(e, LobbyEffect::Land { .. }))
        .count()
}

#[test]
fn each_panel_toggle_shows_its_tab_and_a_second_press_closes_the_panel() {
    let mut rt = runtime(live);
    for (tool, tab) in [
        ("tool-documents", "panel-documents"),
        ("tool-context", "panel-context"),
        ("tool-chat", "panel-chat"),
    ] {
        assert!(!has(&rt, "side-panel"), "the panel starts closed");
        click(&mut rt, tool);
        assert!(has(&rt, tab), "{tool} shows {tab}");
        click(&mut rt, tool);
        assert!(!has(&rt, "side-panel"), "a second {tool} closes the panel");
    }
}

/// The Documents tab with a viewer, as the window's setup makes one.
fn documents_with_a_viewer() -> Runtime<State> {
    let mut rt = runtime(panel_documents);
    rt.state.viewer = Some(crate::viewer::Viewer::new(Arc::new(|| {})));
    rt.frame(1.0 / 60.0);
    rt
}

/// Opens the first row, then lands its bytes as the driver would: the library's ready event
/// through the one apply path, then the settle after a pump.
fn read_the_first_document(rt: &mut Runtime<State>) -> DocumentKey {
    click(rt, "doc-row-0");
    let asked = fetches(rt);
    assert_eq!(asked.len(), 1, "a row asks for its document once");
    let (key, generation) = asked[0].clone();
    rt.update_if(move |s, tx| {
        s.apply_session(SessionEvent::Document {
            key: key.clone(),
            generation,
            state: DocumentState::Ready(Arc::from(b"hello\n".to_vec())),
        });
        s.settle(tx);
        true
    });
    settle(rt);
    asked[0].0.clone()
}

#[test]
fn a_document_row_asks_once_and_shows_the_reader_when_the_bytes_land() {
    let mut rt = documents_with_a_viewer();
    click(&mut rt, "doc-row-0");
    assert!(has(&rt, "doc-reader"), "the reader opens in the panel");
    assert!(has(&rt, "reader-loading"), "Loading in the library's words");
    click(&mut rt, "doc-back");
    assert!(has(&rt, "document-list"), "Back returns to the list");
    let key = read_the_first_document(&mut rt);
    assert!(
        has(&rt, "reader-body"),
        "the reader draws once the bytes land"
    );
    assert!(!has(&rt, "reader-loading"));
    assert!(
        rt.state
            .viewed(
                "task-20261018T090000",
                &console::ArtifactDocument {
                    branch: key.branch.clone(),
                    path: key.path.clone(),
                    tip: key.tip.clone(),
                }
            )
            .is_some()
    );
    assert_eq!(rt.state.docs.len(), 1);
    // A second open asks nothing and decodes nothing again.
    click(&mut rt, "doc-back");
    click(&mut rt, "doc-row-0");
    assert_eq!(
        fetches(&rt).len(),
        1,
        "a kept document is not asked for again"
    );
    assert_eq!(
        rt.state.docs.len(),
        1,
        "a second open does not decode again"
    );
    assert!(has(&rt, "reader-body"));
}

#[test]
fn pop_out_hands_the_document_to_the_document_window() {
    let mut rt = documents_with_a_viewer();
    click(&mut rt, "doc-row-0");
    assert!(disabled(&rt, "doc-pop-out"), "Pop out waits for the bytes");
    click(&mut rt, "doc-back");
    let key = read_the_first_document(&mut rt);
    assert!(!disabled(&rt, "doc-pop-out"));
    assert_eq!(rt.state.docs.popped, None);
    click(&mut rt, "doc-pop-out");
    assert_eq!(
        rt.state.docs.popped,
        Some(key),
        "Pop out showed it in the window"
    );
}

#[test]
fn a_group_row_opens_and_closes_and_the_choice_survives_a_new_snapshot() {
    let mut rt = runtime(live);
    assert!(
        has(&rt, "group-row-g2"),
        "the moves after the last thought are one group"
    );
    assert!(
        !has(&rt, "move-m1"),
        "the group is closed while nothing runs"
    );
    click(&mut rt, "group-row-g2");
    assert!(
        has(&rt, "move-m1") && has(&rt, "move-m4"),
        "open: one row per move"
    );
    let stream = match rt.state.session.phase() {
        Phase::Attached { stream, .. } => *stream,
        other => panic!("not attached: {other:?}"),
    };
    rt.update_if(move |s, tx| {
        s.apply_session(SessionEvent::Line {
            stream,
            line: StreamLine::Snapshot(Box::new(thinking())),
        });
        s.settle(tx);
        true
    });
    settle(&mut rt);
    assert!(has(&rt, "move-m1"), "the choice survives a new snapshot");
    click(&mut rt, "move-m2");
    assert!(has(&rt, "move-body-m2"), "a move opens its body in place");
    click(&mut rt, "group-row-g2");
    assert!(!has(&rt, "move-m1"), "a second press closes the group");
}

#[test]
fn the_status_row_scrolls_the_flow_to_the_current_card() {
    fn long(s: &mut State) {
        live(s);
        s.page.logs_open = true;
        let task = thinking().task;
        s.page.set_group(&task, "g2", true);
    }
    let mut rt = runtime_at(long, (720.0, 520.0));
    let flow = rect(&rt, "flow");
    let below = |rt: &Runtime<State>| rect(rt, "current")[1] >= flow[1] + flow[3];
    assert!(below(&rt), "the current card starts under the flow's view");
    click(&mut rt, "status-row");
    let card = rect(&rt, "current");
    assert!(
        card[1] >= flow[1] - 1.0 && card[1] < flow[1] + flow[3],
        "the press brings the current card into the flow's view: {card:?} in {flow:?}"
    );
}

#[test]
fn spend_opens_its_lines() {
    let mut rt = runtime(live);
    assert!(!has(&rt, "spend-counted"));
    click(&mut rt, "spend");
    let details = console::record::readouts::SpendDetails::of(&thinking());
    let counted = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("spend-counted"))
        .and_then(|e| e.text);
    assert_eq!(counted, Some(details.counted));
    assert!(has(&rt, "spend-total") && has(&rt, "spend-parts"));
    assert!(
        has(&rt, "press-extend"),
        "the live page offers Extend… there"
    );
    click(&mut rt, "press-extend");
    assert!(
        matches!(rt.state.dialog, Dialog::Extend { .. }),
        "the existing dialog"
    );
}

#[test]
fn more_graph_shows_the_graph_and_session_returns() {
    let mut rt = runtime(live);
    open_more(&mut rt);
    click(&mut rt, "more-graph");
    assert!(
        has(&rt, "graph") && !has(&rt, "flow"),
        "the graph takes the pane"
    );
    for node in console::record::graph::GraphNode::ALL {
        assert!(
            has(&rt, &format!("node-{}", node.name())),
            "{} is drawn",
            node.name()
        );
    }
    assert!(has(&rt, "edge-worker") && has(&rt, "edge-reader"));
    click(&mut rt, "graph-back");
    assert!(has(&rt, "flow") && !has(&rt, "graph"), "Session returns");
}

#[test]
fn logs_show_four_segments_and_ticks_lists_a_band() {
    let mut rt = runtime(live);
    open_more(&mut rt);
    click(&mut rt, "more-logs");
    assert!(
        has(&rt, "logs") && has(&rt, "events"),
        "Logs opens on Events"
    );
    for i in 0..4 {
        assert!(
            rt.find(&format!("logs-segments/segment{i}")).is_some(),
            "segment {i}"
        );
    }
    assert!(rt.find("logs-segments/segment4").is_none(), "four segments");
    click(&mut rt, "logs-segments/segment2");
    assert!(
        has(&rt, "ticks-list") && has(&rt, "band-row-0"),
        "Ticks lists a band"
    );
    click(&mut rt, "band-row-0");
    assert!(has(&rt, "band-0-items"), "a band opens to its events");
    click(&mut rt, "logs-segments/segment3");
    assert!(has(&rt, "connection-headline"));
    click(&mut rt, "logs-close");
    assert!(!has(&rt, "logs"));
}

/// The record with the lobby's `land` and accepted work that is not landed.
fn landable(s: &mut State) {
    record(s);
    let mut index = home_index();
    index.capabilities.push("land".to_string());
    s.lobby.apply(LobbyEvent::Index {
        index,
        now: Instant::now(),
    });
    let Route::Record(task) = s.route.clone() else {
        return;
    };
    let Some(Ok(mut snapshot)) = s.lobby.record(&task).cloned() else {
        return;
    };
    snapshot.accepted = Some("1a2b3c4d5e6f".to_string());
    s.lobby.apply(LobbyEvent::Record {
        task,
        result: Ok(Box::new(snapshot)),
    });
}

#[test]
fn land_opens_its_confirmation_cancel_sends_nothing_and_confirm_queues_one_land() {
    let mut rt = runtime(landable);
    assert!(
        !disabled(&rt, "land"),
        "a record with accepted work can land"
    );
    click(&mut rt, "land");
    assert!(
        matches!(rt.state.dialog, Dialog::Land(_)),
        "Land confirms first"
    );
    assert!(has(&rt, "dialog-confirm"));
    assert_eq!(lands(&rt), 0, "nothing is sent before Confirm");
    click(&mut rt, "dialog-cancel");
    assert_eq!(rt.state.dialog, Dialog::Closed);
    assert!(rt.state.lobby.land_confirmation().is_none());
    assert_eq!(lands(&rt), 0, "Cancel sends nothing");
    click(&mut rt, "land");
    click(&mut rt, "dialog-confirm");
    assert_eq!(rt.state.dialog, Dialog::Closed);
    assert_eq!(lands(&rt), 1, "Confirm queues exactly one land");
}

#[test]
fn a_record_that_cannot_land_shows_why_and_opens_no_dialog() {
    let mut rt = runtime(record);
    let task = match &rt.state.route {
        Route::Record(task) => task.clone(),
        other => panic!("not a record: {other:?}"),
    };
    let refusal = rt.state.lobby.land_refusal(&task);
    assert!(refusal.is_some(), "this lobby lists no land");
    assert!(disabled(&rt, "land"));
    let help = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("land"))
        .and_then(|e| e.help);
    assert!(
        help.is_some_and(|h| h.contains(refusal.as_deref().unwrap_or("?"))),
        "the refusal is the help"
    );
    click(&mut rt, "land");
    assert_eq!(rt.state.dialog, Dialog::Closed);
    assert_eq!(lands(&rt), 0);
}

#[test]
fn escape_closes_the_panel() {
    let mut rt = runtime(panel_chat);
    rt.on_key = Some(crate::keys::on_key);
    assert!(has(&rt, "side-panel"));
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(!has(&rt, "side-panel"), "Escape closes the panel");
}

#[test]
fn held_work_waits_in_the_current_card_with_approve() {
    let rt = runtime(held);
    assert!(has(&rt, "current") && has(&rt, "held-body"));
    assert!(
        !disabled(&rt, "press-approve"),
        "Approve releases the held plan"
    );
}

/// A window tall enough that the whole Context tab lays out in view.
const TALL: (f32, f32) = (1040.0, 2400.0);

/// The text, else the label, of the element keyed `key`.
fn words(rt: &Runtime<State>, key: &str) -> String {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    e.text.or(e.label).unwrap_or_default()
}

/// The Context tab over a session with something in every section: a goal longer than two
/// lines, seven units, seven open items, seven decisions and a long workspace path.
fn context_full(s: &mut State) {
    live(s);
    let mut snapshot = delivered();
    snapshot.workspace =
        "/home/operator/clones/a-workspace-folder-whose-name-has-no-space-at-all-and-goes-on/protean-mac"
            .to_string();
    let record = snapshot.thought.get_or_insert_with(Default::default);
    record.thought = "Make the greeting friendly for a newcomer who opens the workspace for the first time, name the project in it, keep it to one line, and check that nothing at the root clashes with it before the task branch lands.".to_string();
    record.open = (1..=7)
        .map(|i| console::models::OpenItem {
            id: format!("o{i}"),
            line: format!("open item {i}: where the greeting for a newcomer should live"),
        })
        .collect();
    record.decided = (1..=7)
        .map(|i| console::models::Decision {
            text: format!("Decision {i}: keep greetings to one line."),
            created: format!("2026-10-18T09:0{i}:00+00:00"),
            think: i,
        })
        .collect();
    snapshot.units = (1..=7)
        .map(|i| console::models::Unit {
            id: format!("u-{i}"),
            status: [
                "passed", "failed", "pending", "blocked", "passed", "pending", "descoped",
            ][i as usize - 1]
                .to_string(),
            attempts: if i == 2 { 3 } else { 1 },
            summary: format!(
                "Unit {i} adds one part of the greeting and checks that it reads well at the root."
            ),
            ..console::models::Unit::default()
        })
        .collect();
    attach(s, snapshot, &[]);
    s.toggle_panel(SidePanelTab::Context);
}

/// The Context tab over a session with nothing yet: no thought record, no unit, no question
/// and no summary.
fn context_bare(s: &mut State) {
    live(s);
    let mut snapshot = thinking();
    snapshot.thought = None;
    snapshot.units.clear();
    snapshot.questions.clear();
    snapshot.delivered = serde_json::Value::Null;
    attach(s, snapshot, &[]);
    s.toggle_panel(SidePanelTab::Context);
}

#[test]
fn the_context_tab_shows_its_nine_section_headers_in_order() {
    let rt = runtime_at(panel_context, TALL);
    let heads: Vec<(String, String, f32)> = rt
        .elements()
        .into_iter()
        .filter_map(|e| {
            let key = e.key.clone()?;
            key.starts_with("context-head-")
                .then(|| (key, e.text.unwrap_or_default(), e.rect[1]))
        })
        .collect();
    let expected: Vec<String> = Section::ALL
        .iter()
        .map(|s| format!("context-head-{}", s.key()))
        .collect();
    assert_eq!(
        heads.iter().map(|h| h.0.clone()).collect::<Vec<_>>(),
        expected,
        "nine headers in the tree, in the library's order"
    );
    for ((_, text, _), section) in heads.iter().zip(Section::ALL) {
        assert!(text.starts_with(section.title()), "{text}");
    }
    assert!(
        heads.windows(2).all(|w| w[0].2 < w[1].2),
        "each header sits under the one before: {heads:?}"
    );
    assert_eq!(words(&rt, "context-head-needs-you"), "Needs you · 1");
    assert_eq!(words(&rt, "context-head-plan"), "Plan · 1 of 1 passed");
    assert!(
        has(&rt, "context-blocks") && has(&rt, "context-receipt"),
        "Delivered keeps the summary's blocks and its receipt"
    );
}

#[test]
fn an_empty_section_keeps_its_header_and_its_quiet_line() {
    let rt = runtime_at(context_bare, TALL);
    for section in [
        Section::Goal,
        Section::NeedsYou,
        Section::Standing,
        Section::Delivered,
        Section::Plan,
        Section::Open,
        Section::YourWords,
    ] {
        let key = section.key();
        assert_eq!(words(&rt, &format!("context-head-{key}")), section.title());
        assert_eq!(
            Some(words(&rt, &format!("context-empty-{key}")).as_str()),
            section.empty_line(),
            "{key} keeps one quiet line"
        );
    }
    assert!(has(&rt, "context-status-0") && has(&rt, "context-status-1"));
}

#[test]
fn show_all_shows_the_rest_and_show_fewer_returns_to_five() {
    let mut rt = runtime_at(context_full, TALL);
    for (section, row) in [
        (Section::Plan, "context-plan"),
        (Section::Open, "context-open"),
        (Section::YourWords, "context-said"),
    ] {
        let more = format!("context-more-{}", section.key());
        assert!(has(&rt, &format!("{row}-4")), "{row}: five rows");
        assert!(!has(&rt, &format!("{row}-5")), "{row}: no sixth row yet");
        assert_eq!(words(&rt, &more), "Show all 7");
        click(&mut rt, &more);
        assert!(
            has(&rt, &format!("{row}-6")),
            "{row}: Show all shows the rest"
        );
        assert_eq!(words(&rt, &more), "Show fewer");
        assert!(rt.state.page.context_open(&thinking().task, section));
        click(&mut rt, &more);
        assert!(!has(&rt, &format!("{row}-5")), "{row}: Show fewer");
    }
    assert_eq!(
        words(&rt, "context-said-0-text"),
        "Decision 7: keep greetings to one line.",
        "newest first"
    );
    assert_eq!(words(&rt, "context-head-plan"), "Plan · 2 of 7 passed");
}

#[test]
fn details_start_closed_open_on_a_press_and_stay_open_for_the_session() {
    let mut rt = runtime_at(panel_context, TALL);
    assert!(has(&rt, "context-head-details"));
    assert!(!has(&rt, "context-workspace"), "Details start closed");
    click(&mut rt, "context-details-toggle");
    assert_eq!(
        words(&rt, "context-workspace-value"),
        "/tmp/protean-dry-fixture/workspace"
    );
    assert_eq!(words(&rt, "context-branches-value"), "2");
    assert!(!has(&rt, "doc-row-0"), "no list of documents here");
    // The choice stays while the app runs: another tab and back keep it open.
    click(&mut rt, "panel-tab-chat");
    click(&mut rt, "panel-tab-context");
    assert!(has(&rt, "context-workspace"), "Details stay open");
    click(&mut rt, "context-open-documents");
    assert!(
        has(&rt, "panel-documents"),
        "the press opens the Documents tab"
    );
}

#[test]
fn the_goal_clamps_to_two_lines_until_the_operator_asks_for_the_whole_text() {
    let mut rt = runtime_at(context_full, TALL);
    let height = |rt: &Runtime<State>| rect(rt, "context-goal-text")[3];
    assert!(
        height(&rt) <= 2.0 * 18.0 + 1.0,
        "two lines: {}",
        height(&rt)
    );
    assert_eq!(words(&rt, "context-more-goal"), "Show the whole goal");
    click(&mut rt, "context-more-goal");
    assert!(height(&rt) > 2.0 * 18.0 + 1.0, "whole: {}", height(&rt));
    assert_eq!(words(&rt, "context-more-goal"), "Show less");
    let short = runtime_at(panel_context, TALL);
    assert!(
        !has(&short, "context-more-goal"),
        "a goal of one line has no press"
    );
}

#[test]
fn the_long_context_stays_inside_the_panel_at_both_window_sizes() {
    fn opened(s: &mut State) {
        context_full(s);
        for section in [
            Section::Goal,
            Section::Plan,
            Section::Open,
            Section::YourWords,
            Section::Details,
        ] {
            s.toggle_context(section);
        }
    }
    for size in [(720.0, 520.0), (1040.0, 680.0), TALL] {
        let rt = runtime_at(opened, size);
        let panel = rect(&rt, "side-panel");
        let edge = panel[0] + panel[2];
        let mut checked = 0;
        for e in rt.elements() {
            let Some(key) = e.key.as_deref() else {
                continue;
            };
            if !key.starts_with("context") {
                continue;
            }
            checked += 1;
            assert!(
                e.rect[0] >= panel[0] - 0.5 && e.rect[0] + e.rect[2] <= edge + 0.5,
                "{key} at {:?} runs past the panel {panel:?} in {size:?}",
                e.rect
            );
        }
        assert!(
            checked > 60 && has(&rt, "context-plan-6") && has(&rt, "context-workspace"),
            "every row and Details are drawn: {checked} elements checked"
        );
    }
}

/// The operator, 2026-11-10: "the thought bar doesn't have the logo", then "put the logo on the
/// left where it was before in the chatbar". The run indicator sits inside the capsule at its
/// leading end, before the text, as in the Swift app's `ComposerSection`; live page only.
#[test]
fn the_mark_sits_beside_the_thought_bar_and_opens_the_run_controls() {
    let mut rt = runtime(live);
    assert!(has(&rt, "run-indicator"), "the thought bar has no mark");
    let (mark, capsule, field) = (
        rect(&rt, "run-indicator"),
        rect(&rt, "think-row"),
        rect(&rt, "composer"),
    );
    assert!(
        mark[0] >= capsule[0] && mark[0] + mark[2] <= field[0],
        "the mark is inside the capsule, before the text: {mark:?} {capsule:?} {field:?}"
    );
    let send = rect(&rt, "press-send");
    assert!(field[0] + field[2] <= send[0], "the send stays at the end");
    assert!(!has(&rt, "run-menu-menu"));
    click(&mut rt, "run-indicator");
    // A brain that takes no files shows no file item (S67).
    assert_eq!(
        super::tests::run_menu(&rt),
        ["Pause", "Stop…", "Restart…", "—", "End session…"]
    );
    // The menu opens above the mark, at its leading edge, as the popover did.
    let (menu, mark) = (rect(&rt, "run-menu-menu"), rect(&rt, "run-indicator"));
    assert!(
        menu[1] + menu[3] <= mark[1] && (menu[0] - mark[0]).abs() < 0.5,
        "the menu is above the mark at its leading edge: {menu:?} {mark:?}"
    );
    // End session… is last, in the danger ink (S66).
    let end = rect(&rt, &super::tests::run_item(&rt, "End session…"));
    let ink = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.text.as_deref() == Some("End session…")
                && e.rect[1] >= end[1]
                && e.rect[1] + e.rect[3] <= end[1] + end[3]
        })
        .and_then(|e| e.text_color);
    assert_eq!(ink, Some(crate::views::kit(&rt.state, true).c.danger.fg));
    // A second press closes the menu, and so does a press outside it.
    click(&mut rt, "run-indicator");
    assert!(!has(&rt, "run-menu-menu"));
    assert_eq!(rt.state.page.tool, None);
    click(&mut rt, "run-indicator");
    assert!(has(&rt, "run-menu-menu"));
    let flow = rect(&rt, "flow");
    let (x, y) = (flow[0] + flow[2] / 2.0, flow[1] + 40.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(
        !has(&rt, "run-menu-menu"),
        "a press outside closes the menu"
    );
    assert_eq!(rt.state.page.tool, None);
    click(&mut rt, "run-indicator");
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(!has(&rt, "run-menu-menu"), "Escape closes the menu");
    assert_eq!(rt.state.page.tool, None);
    // A record has no composer and no indicator.
    let record = runtime(record);
    assert!(!has(&record, "run-indicator"));
}

#[test]
fn a_panel_beside_the_flow_reaches_the_bottom_of_the_pane_and_the_foot_stays_under_the_flow() {
    // The operator, 2026-12-01: a document in the panel stopped above the window's bottom, with an
    // empty band under it, because the foot's band ran under the panel.
    let mut rt = documents_with_a_viewer();
    read_the_first_document(&mut rt);
    let rect = |key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element keyed {key}"))
            .rect
    };
    let (pane, panel, body) = (rect("page-pane"), rect("side-panel"), rect("reader-body"));
    let (band, flow) = (rect("foot-band"), rect("flow-area"));
    let bottom = |r: [f32; 4]| r[1] + r[3];
    assert_eq!(
        bottom(panel),
        bottom(pane),
        "the panel ends where the pane ends"
    );
    assert_eq!(
        bottom(body),
        bottom(pane),
        "the reader ends where the pane ends"
    );
    // The foot keeps its place at the pane's bottom, under the flow and beside the panel.
    assert_eq!(bottom(band), bottom(pane));
    assert_eq!(
        (band[0], band[2]),
        (flow[0], flow[2]),
        "the foot has the flow's width"
    );
    assert!(
        band[0] + band[2] <= panel[0],
        "no part of the foot is under the panel"
    );
}
