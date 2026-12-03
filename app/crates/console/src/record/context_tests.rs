use super::*;
use crate::record::current::{Destination, PageMode};
use crate::record::markdown::BlockKind;
use crate::status::{Facts, Link, Status};
use crate::test_support::fixture;
use serde_json::json;

const TEXT: &str = "**Delivered.** The parser reads the new flag.\n\n**Where.** `src/cli.py` adds the flag; `tests/test_cli.py` checks it.\n\n**Unplanned, landed.** The thinker renamed one helper alone.\n\n**Open.** q1 waits on the operator.";

/// 2026-11-08 10:00:00 UTC: the summary's `created`.
const CREATED: f64 = 1_794_132_000.0;

fn delivered(cut: bool, text: Value) -> Value {
    json!({"text": text, "created": "2026-11-08T10:00:00+00:00", "tick": 4, "base": "abc1234",
        "tips": [{"branch": "task/t", "tip": "def5678"}, {"branch": "explore/t/1", "tip": "0a1b2c3"}],
        "cost_usd": 0.12, "total_usd": 0.37, "cut": cut, "seen": {"moves": ["m1"]}})
}

fn snapshot(extra: Value) -> Snapshot {
    let mut object = json!({"task": "t", "tick": 5, "live": true, "moves": [], "units": []});
    for (key, value) in extra.as_object().expect("an object") {
        object[key] = value.clone();
    }
    serde_json::from_value(object).expect("a snapshot")
}

fn event(line: Value) -> Event {
    serde_json::from_value(line).expect("an event")
}

#[test]
fn the_summary_decodes_every_part_and_reads_each_leniently() {
    let d = Delivered::from_value(&delivered(false, json!(TEXT))).expect("a summary");
    assert_eq!(
        (d.text.as_str(), d.created.as_str(), d.tick),
        (TEXT, "2026-11-08T10:00:00+00:00", 4)
    );
    assert_eq!(d.base.as_deref(), Some("abc1234"));
    assert_eq!(
        d.tips
            .iter()
            .map(|t| (t.branch.as_str(), t.tip.as_str()))
            .collect::<Vec<_>>(),
        [("task/t", "def5678"), ("explore/t/1", "0a1b2c3")]
    );
    assert_eq!((d.cost_usd, d.total_usd, d.cut), (0.12, 0.37, false));
    let mut loose = delivered(true, json!(TEXT));
    loose["base"] = Value::Null;
    loose["tips"] = json!("task/t");
    loose.as_object_mut().expect("an object").remove("cost_usd");
    let lenient = Delivered::from_value(&loose).expect("a summary");
    assert!(
        lenient.base.is_none() && lenient.tips.is_empty() && lenient.cost_usd == 0.0 && lenient.cut
    );
    for odd in [
        Value::Null,
        json!("a summary"),
        json!({"tick": 4}),
        delivered(false, json!(7)),
    ] {
        assert_eq!(Delivered::from_value(&odd), None, "{odd}");
    }
}

#[test]
fn context_shows_the_first_tick_line_until_a_summary_lands() {
    let thinking: Snapshot =
        serde_json::from_str(&fixture("snapshot-thinking.json")).expect("a snapshot");
    for s in [
        snapshot(json!({})),
        snapshot(json!({"delivered": null})),
        thinking,
    ] {
        let first = ContextSummary::new(Some(&s), true);
        assert_eq!(
            first.quiet(),
            Some("The summary arrives after the first tick.")
        );
        assert!(
            first.delivered.is_none()
                && first.blocks.is_empty()
                && first.receipt(CREATED).is_none()
        );
        assert!(!first.describing);
    }
    assert_eq!(
        ContextSummary::new(None, true).quiet(),
        Some(ContextSummary::FIRST_TICK)
    );
    let blank = ContextSummary::new(
        Some(&snapshot(
            json!({"delivered": delivered(false, json!("  \n "))}),
        )),
        true,
    );
    assert_eq!(
        blank.quiet(),
        Some(ContextSummary::FIRST_TICK),
        "a blank text is no summary"
    );
}

#[test]
fn the_summary_shows_four_blocks_and_its_receipt() {
    let shown = ContextSummary::new(
        Some(&snapshot(
            json!({"delivered": delivered(false, json!(TEXT))}),
        )),
        true,
    );
    assert_eq!(shown.quiet(), None);
    assert_eq!(
        shown
            .blocks
            .iter()
            .map(|b| b.kind.clone())
            .collect::<Vec<_>>(),
        vec![BlockKind::Paragraph; 4]
    );
    for (block, head) in
        shown
            .blocks
            .iter()
            .zip(["Delivered.", "Where.", "Unplanned, landed.", "Open."])
    {
        assert!(block.plain.starts_with(head), "{}", block.plain);
        assert!(
            block.text.starts_with(&format!("**{head}**")),
            "{}",
            block.text
        );
    }
    assert_eq!(
        shown.receipt(CREATED + 180.0).as_deref(),
        Some("as of tick 4 · $0.37 this session · 3m 00s ago")
    );
    assert_eq!(
        shown.receipt(CREATED + 42.0).as_deref(),
        Some("as of tick 4 · $0.37 this session · 42s ago")
    );
    assert_eq!(
        shown.receipt(CREATED + 3_900.0).as_deref(),
        Some("as of tick 4 · $0.37 this session · 1h 05m ago")
    );
    let cut = ContextSummary::new(
        Some(&snapshot(
            json!({"delivered": delivered(true, json!(TEXT))}),
        )),
        true,
    );
    assert_eq!(
        cut.receipt(CREATED + 180.0).as_deref(),
        Some("as of tick 4 · $0.37 this session · 3m 00s ago · diff cut")
    );
    let mut undated = delivered(false, json!(TEXT));
    undated["created"] = json!("later");
    let receipt =
        ContextSummary::new(Some(&snapshot(json!({"delivered": undated}))), true).receipt(CREATED);
    assert_eq!(
        receipt.as_deref(),
        Some("as of tick 4 · $0.37 this session")
    );
}

#[test]
fn the_describer_seat_pulses_only_on_a_live_page() {
    let doing = json!({"call": "c9", "seat": "describer", "attempt": 1, "tick": 4});
    let running = snapshot(json!({"delivered": delivered(false, json!(TEXT)), "doing": doing}));
    assert!(ContextSummary::new(Some(&running), true).describing);
    assert!(!ContextSummary::new(Some(&running), false).describing);
    let thinker = snapshot(json!({"doing": {"call": "c9", "seat": "director"}}));
    assert!(!ContextSummary::new(Some(&thinker), true).describing);
}

#[test]
fn the_describer_events_read_as_the_event_pane_writes_them() {
    let landed = event(
        json!({"event": "described", "tick": 4, "cost_usd": 0.12, "total_usd": 0.37, "cut": true}),
    );
    let summary = DescriberEvent::of(&landed).expect("a describer event");
    assert_eq!(summary.outcome, DescriberOutcome::Landed);
    assert_eq!(
        summary.text(),
        "summary landed · tick 4 · $0.12 · $0.37 this session · diff cut"
    );
    let failed = event(
        json!({"event": "describe_failed", "tick": 5, "reason": "no_heads", "cost_usd": 0.05}),
    );
    assert_eq!(
        DescriberEvent::of(&failed).expect("a failure").text(),
        "summary failed · tick 5 · no_heads · $0.05"
    );
    let skipped = event(json!({"event": "describe_skipped", "tick": 6, "reason": "budget"}));
    assert_eq!(
        DescriberEvent::of(&skipped).expect("a skip").text(),
        "summary skipped · tick 6 · budget"
    );
    assert_eq!(
        DescriberEvent::of(&event(json!({"event": "delivered", "id": "q1"}))),
        None
    );
}

/// Ten minutes after the summary's `created`: the clock of the structure's tests.
const NOW: f64 = CREATED + 600.0;

fn unit(id: &str, status: &str, attempts: i64, summary: &str, intent: &str) -> Value {
    json!({"id": id, "status": status, "attempts": attempts, "summary": summary, "intent": intent})
}

/// A session with something in every section: seven units, seven open items, seven decisions,
/// a pause, one open question and a held plan.
fn full() -> Snapshot {
    let open: Vec<Value> = (1..=7)
        .map(|i| json!({"id": format!("o{i}"), "line": format!("open line {i}")}))
        .collect();
    let decided: Vec<Value> = (1..=7)
        .map(|i| {
            json!({"text": format!("Decision {i}."), "created": format!("2026-11-08T10:0{i}:00+00:00"), "think": i})
        })
        .collect();
    snapshot(json!({
        "project": "protean-mac",
        "workspace": "/home/operator/clones/protean-mac",
        "mode": "hold",
        "paused": true,
        "cost_usd": 1.6,
        "ceilings": {"max_usd": 25.0, "max_ticks": 100, "allowance_usd": 25.8},
        "thought": {
            "thought": "Make the greeting  friendly.\nKeep it to one line, and name the project in it.",
            "standing": "Three units passed. One failed twice and blocks another.",
            "open": open,
            "decided": decided
        },
        "units": [
            unit("u-1", "passed", 1, "Adds the greeting.", "Create hello.txt."),
            unit("u-2", "passed", 2, "Names the project.", "Edit hello.txt."),
            unit("u-3", "failed", 3, "", "Write the README section. Then link it."),
            unit("u-4", "blocked", 0, "blocked: needs u-3 (failed)", "Link the section."),
            unit("u-5", "pending", 0, "Adds a test.", "Test it."),
            unit("u-6", "passed", 1, "Checks the line length.", "Check it."),
            unit("u-7", "descoped", 1, "Drops the banner.", "Drop it.")
        ],
        "questions": [
            {"id": "q0", "text": "An old question.", "status": "answered", "answer": "yes"},
            {"id": "q1", "text": "Should the greeting name the project?", "status": "open"}
        ],
        "held": {"kind": "plan", "approved": false, "units": [{"id": "u-8"}, {"id": "u-9"}]},
        "delivered": delivered(false, json!(TEXT)),
        "artifacts": {"base": "abc1234", "branches": [
            {"branch": "task/t", "tip": "def5678", "paths": ["hello.txt"]},
            {"branch": "explore/t/1", "tip": "0a1b2c3", "paths": ["notes/draft.md"]}
        ]}
    }))
}

/// A session before anything: no thought record, no unit, no question, no summary.
fn bare() -> Snapshot {
    snapshot(json!({"project": "_root"}))
}

fn panel(s: &Snapshot, mode: PageMode) -> (ContextPanel, Destination, Status) {
    let status = Status::of(&Facts::of_snapshot(Some(s), Link::Attached));
    let destination = Destination::new(Some(s), &status, mode, None);
    let panel = ContextPanel::new(s, &status, &destination, mode == PageMode::Live, NOW);
    (panel, destination, status)
}

#[test]
fn the_nine_sections_keep_one_order_and_start_with_the_meaning_word() {
    assert_eq!(
        Section::ALL.map(Section::title),
        [
            "Status",
            "Goal",
            "Needs you",
            "Standing",
            "Summary",
            "Plan",
            "Open",
            "Your words",
            "Details"
        ]
    );
    assert_eq!(
        Section::ALL.map(Section::key),
        [
            "status",
            "goal",
            "needs-you",
            "standing",
            "delivered",
            "plan",
            "open",
            "your-words",
            "details"
        ]
    );
    for section in Section::ALL {
        let title = section.title();
        let first = title.chars().next().expect("a title");
        assert!(first.is_uppercase(), "{title}: sentence case");
        assert!(
            title.chars().skip(1).all(|c| !c.is_uppercase()),
            "{title}: sentence case"
        );
    }
    // Only Details collapses: Status, Goal, Needs you and Standing never do.
    let collapses: Vec<Section> = Section::ALL.into_iter().filter(|s| s.collapses()).collect();
    assert_eq!(collapses, [Section::Details]);
    let lists: Vec<Section> = Section::ALL.into_iter().filter(|s| s.truncates()).collect();
    assert_eq!(lists, [Section::Plan, Section::Open, Section::YourWords]);
}

#[test]
fn the_status_strip_is_two_key_value_lines_with_the_status_row_words() {
    let s = full();
    let (p, _, status) = panel(&s, PageMode::Live);
    let line = |i: usize| -> Vec<(&str, String)> {
        p.strip.lines[i]
            .iter()
            .map(|f| (f.key, f.value.clone()))
            .collect()
    };
    assert_eq!(
        line(0),
        [
            ("Project", "protean-mac".to_string()),
            ("State", status.label.clone())
        ]
    );
    assert_eq!(
        line(1),
        [
            ("Mode", "hold".to_string()),
            ("Spend", "$1.60 of $25.80".to_string()),
            ("Ticks", "5 of 100".to_string())
        ]
    );
    let (words, keys) = StatusStrip::text(&p.strip.lines[1]);
    assert_eq!(
        words,
        "Mode hold  ·  Spend $1.60 of $25.80  ·  Ticks 5 of 100"
    );
    assert_eq!(
        keys.iter().map(|&(a, b)| &words[a..b]).collect::<Vec<_>>(),
        ["Mode", "Spend", "Ticks"]
    );
    // A scratch session, no ceilings, an unknown mode word: each value is still there.
    let mut odd = bare();
    odd.mode_text = "later".to_string();
    let (p, _, _) = panel(&odd, PageMode::Live);
    assert_eq!(p.strip.lines[0][0].value, "Scratch");
    assert_eq!(
        p.strip.lines[1]
            .iter()
            .map(|f| f.value.as_str())
            .collect::<Vec<_>>(),
        ["later", "$0.00", "5"]
    );
    assert_eq!(ticks_against(1, Some(30)), "1 of 30");
    assert_eq!(ticks_against(3, None), "3");
}

#[test]
fn the_goal_is_the_seed_verbatim_and_clamps_to_two_lines() {
    let s = full();
    let (p, _, _) = panel(&s, PageMode::Live);
    assert_eq!(
        p.goal,
        "Make the greeting  friendly.\nKeep it to one line, and name the project in it."
    );
    assert_eq!(p.quiet(Section::Goal), None);
    assert_eq!(GOAL_LINES, 2);
    assert_eq!(goal_toggle(false), "Show the whole goal");
    assert_eq!(goal_toggle(true), "Show less");
    let (empty, _, _) = panel(&bare(), PageMode::Live);
    assert_eq!(
        empty.quiet(Section::Goal),
        Some("No seed thought is recorded.")
    );
}

#[test]
fn needs_you_names_each_wait_exactly_and_counts_what_the_status_row_counts() {
    let s = full();
    let (p, destination, _) = panel(&s, PageMode::Live);
    let named: Vec<(&str, &str, &str)> = p
        .needs
        .iter()
        .map(|w| (w.id.as_str(), w.name.as_str(), w.detail.as_str()))
        .collect();
    assert_eq!(
        named,
        [
            ("resume", "Paused", "Resume to let the session continue."),
            (
                "question:q1",
                "Question q1",
                "Should the greeting name the project?"
            ),
            (
                "approval:0:u-8,u-9",
                "Approval",
                "Approve releases plan (u-8, u-9)."
            ),
        ]
    );
    assert_eq!(p.needs.len(), destination.needed, "one rule for the count");
    assert_eq!(p.header(Section::NeedsYou).text(), "Needs you · 3");
    // A spending-limit stop names its reason.
    let stopped = snapshot(json!({"terminal": "stopped", "stop_reason": "max_usd: 25.0"}));
    let (p, _, _) = panel(&stopped, PageMode::Live);
    assert_eq!(p.needs.len(), 1);
    assert_eq!(
        (p.needs[0].name.as_str(), p.needs[0].detail.as_str()),
        ("Spending limit", "max_usd: 25.0. Extend to continue.")
    );
    // The plain thought wait is no response; a record lists no wait at all.
    let ready = snapshot(json!({"awaiting_thought": true}));
    for (s, mode) in [(ready, PageMode::Live), (full(), PageMode::Record)] {
        let (p, destination, _) = panel(&s, mode);
        assert!(p.needs.is_empty() && destination.needed == 0);
        assert_eq!(p.header(Section::NeedsYou).text(), "Needs you");
        assert_eq!(p.quiet(Section::NeedsYou), Some("Nothing waits on you."));
    }
}

#[test]
fn standing_is_the_record_prose_and_never_collapses() {
    let (p, _, _) = panel(&full(), PageMode::Live);
    assert_eq!(
        p.standing,
        "Three units passed. One failed twice and blocks another."
    );
    assert!(!Section::Standing.collapses() && !Section::Standing.truncates());
    let (empty, _, _) = panel(&bare(), PageMode::Live);
    assert_eq!(
        empty.quiet(Section::Standing),
        Some("The standing arrives with the thinker's first accepted move.")
    );
}

#[test]
fn delivered_keeps_all_four_blocks_of_the_summary_and_its_receipt() {
    let (p, _, _) = panel(&full(), PageMode::Live);
    let heads: Vec<&str> = p
        .summary
        .blocks
        .iter()
        .map(|b| b.plain.split(' ').next().unwrap_or(""))
        .collect();
    assert_eq!(heads, ["Delivered.", "Where.", "Unplanned,", "Open."]);
    assert_eq!(
        p.summary.receipt(CREATED + 180.0).as_deref(),
        Some("as of tick 4 · $0.37 this session · 3m 00s ago")
    );
    assert_eq!(p.quiet(Section::Delivered), None);
    let (empty, _, _) = panel(&bare(), PageMode::Live);
    assert_eq!(
        empty.quiet(Section::Delivered),
        Some(ContextSummary::FIRST_TICK)
    );
}

#[test]
fn the_plan_lists_the_units_in_plan_order_with_a_mark_and_the_attempts() {
    let (p, _, _) = panel(&full(), PageMode::Live);
    let rows: Vec<(&str, UnitMark, &str, Option<&str>)> = p
        .plan
        .iter()
        .map(|r| {
            (
                r.id.as_str(),
                r.mark,
                r.line.as_str(),
                r.attempts.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("u-1", UnitMark::Passed, "Adds the greeting.", None),
            (
                "u-2",
                UnitMark::Passed,
                "Names the project.",
                Some("2 attempts")
            ),
            (
                "u-3",
                UnitMark::Failed,
                "Write the README section.",
                Some("3 attempts")
            ),
            (
                "u-4",
                UnitMark::Blocked,
                "blocked: needs u-3 (failed)",
                None
            ),
            ("u-5", UnitMark::Pending, "Adds a test.", None),
            ("u-6", UnitMark::Passed, "Checks the line length.", None),
            ("u-7", UnitMark::Other, "Drops the banner.", None),
        ]
    );
    assert_eq!(p.plan[6].status, "descoped", "the brain's word is kept");
    assert_eq!(p.header(Section::Plan).text(), "Plan · 3 of 7 passed");
    let (empty, _, _) = panel(&bare(), PageMode::Live);
    assert_eq!(empty.header(Section::Plan).text(), "Plan");
    assert_eq!(
        empty.quiet(Section::Plan),
        Some("No units yet. The plan arrives with the first task move.")
    );
}

#[test]
fn a_long_list_shows_five_rows_then_show_all_with_the_count() {
    let seven: Vec<u32> = (1..=7).collect();
    let cut = Rows::of(&seven, false);
    assert_eq!(
        (cut.shown.as_slice(), cut.total, cut.toggle.as_deref()),
        (&[1, 2, 3, 4, 5][..], 7, Some("Show all 7"))
    );
    let all = Rows::of(&seven, true);
    assert_eq!(
        (all.shown.len(), all.toggle.as_deref()),
        (7, Some("Show fewer"))
    );
    for n in [0, 1, 5] {
        let few: Vec<u32> = (0..n).collect();
        for every in [false, true] {
            let rows = Rows::of(&few, every);
            assert_eq!((rows.shown.len(), rows.toggle), (n as usize, None), "{n}");
        }
    }
    assert_eq!(ROWS_SHOWN, 5);
}

#[test]
fn open_shows_one_line_per_item_with_its_id() {
    let (p, _, _) = panel(&full(), PageMode::Live);
    assert_eq!(p.open.len(), 7);
    assert_eq!(
        (p.open[0].id.as_str(), p.open[0].line.as_str()),
        ("o1", "open line 1")
    );
    assert_eq!(p.header(Section::Open).text(), "Open");
    let (empty, _, _) = panel(&bare(), PageMode::Live);
    assert_eq!(
        empty.quiet(Section::Open),
        Some("No open items. The thinker lists what is still live here.")
    );
}

#[test]
fn your_words_are_the_decisions_verbatim_newest_first_with_their_time() {
    let (p, _, _) = panel(&full(), PageMode::Live);
    let said: Vec<(&str, &str)> = p
        .words
        .iter()
        .map(|w| (w.text.as_str(), w.time.compact.as_str()))
        .collect();
    assert_eq!(said[0], ("Decision 7.", "10:07:00"));
    assert_eq!(said[6], ("Decision 1.", "10:01:00"));
    assert_eq!(said.len(), 7);
    assert_eq!(p.words[0].time.full, "2026-11-08 10:07:00 UTC+00:00");
    let (empty, _, _) = panel(&bare(), PageMode::Live);
    assert_eq!(
        empty.quiet(Section::YourWords),
        Some("No decisions yet. A thought marked as a decision shows here.")
    );
}

#[test]
fn details_name_the_workspace_and_the_branch_count() {
    let (p, _, _) = panel(&full(), PageMode::Live);
    let facts: Vec<(&str, &str)> = p
        .details
        .iter()
        .map(|f| (f.key, f.value.as_str()))
        .collect();
    assert_eq!(
        facts,
        [
            ("Workspace", "/home/operator/clones/protean-mac"),
            ("Branches", "2")
        ]
    );
    assert_eq!(DOCUMENTS_PRESS, "Open the Documents tab");
    let (empty, _, _) = panel(&bare(), PageMode::Live);
    let facts: Vec<&str> = empty.details.iter().map(|f| f.value.as_str()).collect();
    assert_eq!(
        facts,
        ["No workspace recorded", "Not published by this brain"]
    );
    assert_eq!(empty.quiet(Section::Details), None);
}

#[test]
fn every_empty_section_keeps_its_header_and_one_quiet_line() {
    let (p, _, _) = panel(&bare(), PageMode::Live);
    for section in Section::ALL {
        assert_eq!(p.header(section).text(), section.title(), "{section:?}");
        let quiet = p.quiet(section);
        match section {
            Section::Status | Section::Details => assert_eq!(quiet, None),
            _ => assert_eq!(quiet, section.empty_line(), "{section:?}"),
        }
    }
    let (full, _, _) = panel(&full(), PageMode::Live);
    for section in Section::ALL {
        assert_eq!(full.quiet(section), None, "{section:?} has content");
    }
}

#[test]
fn a_plan_row_shows_its_units_open_question_in_one_line() {
    let s: Snapshot =
        serde_json::from_str(&fixture("snapshot-unit-question.json")).expect("a snapshot");
    let (asked, _, _) = panel(&s, PageMode::Live);
    assert_eq!(
        asked.plan[0].question.as_deref(),
        Some(
            "Asks the thinker: Which port should the server listen on? It waits for the \
             thinker's reply."
        )
    );
    assert_eq!(asked.plan[1].question, None);
    let (older, _, _) = panel(&full(), PageMode::Live);
    assert!(older.plan.iter().all(|r| r.question.is_none()));
}
