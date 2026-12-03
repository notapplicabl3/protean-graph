//! The live order: the app against the
//! brain's scripted order scenario (`protean dry factory --serve`) and its lobby, with no window.
//! Start the fixture first: `scripts/dry-brain.sh factory` writes the root to
//! `reports/dry-root.txt`. The test builds a `Runtime` over `State` on that root, pumps the
//! drivers in real time, presses Resume, waits for the held order, presses Approve, follows the
//! order in flight and its question, and waits until the `connect` move ships its report. It
//! writes what it saw to `reports/live-order.md`. Each press goes through `Session::press` (a
//! click on the press's key); each name of a connector comes from the wire, never from here.

use console::BrainRoot;
use console::controls::{Press, PressOutcome};
use console::models::Snapshot;
use protean_rune::{SIZE, State, views};
use rune::{Env, Runtime};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The attach, the Resume and the Approve.
const LIMIT: Duration = Duration::from_secs(30);
/// The order, from the Approve to its return: the brain looks at the service every few seconds.
const ORDER_LIMIT: Duration = Duration::from_secs(120);
const STEP: Duration = Duration::from_millis(50);

fn reports() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reports")
}

/// One frame: the drivers pumped, then a frame of 50 ms.
fn tick(rt: &mut Runtime<State>) {
    rt.update_if(|s, tx| s.pump(tx));
    rt.frame(STEP.as_secs_f64());
}

/// Pumps the drivers and draws a frame every 50 ms until `done`, for `limit` at most; `watch`
/// sees each frame.
fn pump_watching(
    rt: &mut Runtime<State>,
    limit: Duration,
    mut watch: impl FnMut(&Runtime<State>),
    done: impl Fn(&Runtime<State>) -> bool,
) -> Option<Duration> {
    let start = Instant::now();
    while start.elapsed() < limit {
        tick(rt);
        watch(rt);
        if done(rt) {
            return Some(start.elapsed());
        }
        std::thread::sleep(STEP);
    }
    None
}

fn pump_until(rt: &mut Runtime<State>, done: impl Fn(&Runtime<State>) -> bool) -> Option<Duration> {
    pump_watching(rt, LIMIT, |_| {}, done)
}

fn snapshot(rt: &Runtime<State>) -> Option<&Snapshot> {
    rt.state.session.snapshot()
}

fn has_key(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

/// The text of the element keyed `key`, or its label.
fn words(rt: &Runtime<State>, key: &str) -> Option<String> {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))?;
    e.text.or(e.label)
}

/// Every text of the tree, with its key and whether it sits in the events drawer.
fn texts(rt: &Runtime<State>) -> Vec<(String, String, bool)> {
    rt.elements()
        .into_iter()
        .filter_map(|e| {
            let text = e.text?;
            Some((e.key.unwrap_or_default(), text, e.path.contains("/events")))
        })
        .collect()
}

/// Every text under the element keyed `key`, in tree order.
fn texts_under(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let marker = format!("/{key}");
    rt.elements()
        .into_iter()
        .filter(|e| e.key.as_deref() == Some(key) || e.path.contains(&format!("{marker}/")))
        .filter_map(|e| e.text)
        .collect()
}

fn says_paused(rt: &Runtime<State>) -> bool {
    texts(rt)
        .iter()
        .any(|(_, t, drawer)| !drawer && t.to_lowercase().contains("paused"))
}

/// The keyed texts outside the drawer, and the newest drawer rows, as report lines.
fn excerpt(rt: &Runtime<State>) -> String {
    let mut lines = Vec::new();
    let all = texts(rt);
    for (key, text, drawer) in &all {
        if !drawer && !key.is_empty() {
            lines.push(format!("    {key}: {text}"));
        }
    }
    let rows: Vec<&(String, String, bool)> = all.iter().filter(|(_, _, d)| *d).collect();
    let skip = rows.len().saturating_sub(16);
    for (key, text, _) in rows.into_iter().skip(skip) {
        lines.push(format!("    drawer {key}: {text}"));
    }
    lines.join("\n")
}

/// The toolbar's trailing slot animates to its width after the attach, and a click during that
/// motion misses its target: each click waits until More is inside the window.
fn at_rest(rt: &mut Runtime<State>) {
    let settled = pump_until(rt, |rt| rt.find("more").is_some_and(|(x, _)| x < SIZE.0));
    assert!(
        settled.is_some(),
        "the toolbar did not come to rest in 30 s"
    );
}

/// Whether the centre of the element keyed `key` is inside the flow's view.
fn in_flow_view(rt: &Runtime<State>, key: &str) -> bool {
    let Some((x, y)) = rt.find(key) else {
        return false;
    };
    rt.presented("flow")
        .is_some_and(|([fx, fy, fw, fh], _)| x >= fx && x <= fx + fw && y >= fy && y <= fy + fh)
}

fn click(rt: &mut Runtime<State>, key: &str) {
    at_rest(rt);
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    tick(rt);
}

/// Turns the wheel over the flow, one step a frame, until `done`; `dy` above zero scrolls up.
fn scroll_flow_until(rt: &mut Runtime<State>, dy: f32, done: impl Fn(&Runtime<State>) -> bool) {
    for _ in 0..120 {
        if done(rt) {
            return;
        }
        let Some(([fx, fy, fw, fh], _)) = rt.presented("flow") else {
            return;
        };
        rt.wheel(fx + fw * 0.5, fy + fh * 0.5, dy);
        tick(rt);
    }
}

/// The text of the element keyed `key` inside the element keyed `parent`.
fn keyed_under(rt: &Runtime<State>, parent: &str, key: &str) -> Option<String> {
    let inside = format!("/{parent}/");
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && e.path.contains(&inside))
        .and_then(|e| e.text)
}

/// A press in the current card: the status row first brings the card into the flow's view.
fn click_in_card(rt: &mut Runtime<State>, key: &str) {
    if !in_flow_view(rt, key) {
        click(rt, "status-row");
        pump_until(rt, |rt| in_flow_view(rt, key));
    }
    click(rt, key);
}

/// The brain's answer to the latest press is `press`, and it landed.
fn landed(rt: &Runtime<State>, press: &Press) -> bool {
    rt.state
        .session
        .last_answer()
        .is_some_and(|a| &a.press == press && matches!(a.outcome, PressOutcome::Landed(_)))
}

/// A name of the wire at the start of a title: its first letter in upper case.
fn title_case(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map_or(String::new(), |first| {
        format!("{}{}", first.to_uppercase(), chars.as_str())
    })
}

/// The `connect` move of the snapshot, when it has one.
fn connect_move(rt: &Runtime<State>) -> Option<console::models::Move> {
    snapshot(rt)?
        .moves
        .iter()
        .find(|m| m.kind == "connect")
        .cloned()
}

/// What the order block showed while the order was in flight.
#[derive(Default)]
struct Seen {
    titles: Vec<String>,
    states: Vec<String>,
    spends: Vec<String>,
    questions: Vec<String>,
    /// The block's title, and its spend, as `OrderBlock` gives them from the same snapshot.
    block_matches: bool,
}

impl Seen {
    fn note(&mut self, rt: &Runtime<State>) {
        if !has_key(rt, "order-block") {
            return;
        }
        let add = |list: &mut Vec<String>, text: Option<String>| {
            if let Some(text) = text.filter(|t| !list.contains(t)) {
                list.push(text);
            }
        };
        add(&mut self.titles, words(rt, "order-block"));
        add(&mut self.states, words(rt, "order-state"));
        add(&mut self.spends, words(rt, "order-spend"));
        if has_key(rt, "order-question-0") {
            add(
                &mut self.questions,
                Some(texts_under(rt, "order-question-0").join(" | ")),
            );
        }
        if let Some(block) = snapshot(rt).and_then(console::record::order::OrderBlock::of) {
            self.block_matches |= words(rt, "order-block").as_deref() == Some(&block.title)
                && words(rt, "order-spend").as_deref() == Some(&block.spend.text);
        }
    }
}

#[test]
#[ignore = "needs the dry brain: scripts/dry-brain.sh factory"]
fn the_app_approves_an_order_and_follows_it_to_its_report() {
    let root_file = reports().join("dry-root.txt");
    let root = std::fs::read_to_string(&root_file).unwrap_or_else(|e| {
        panic!(
            "{}: {e}; start scripts/dry-brain.sh factory",
            root_file.display()
        )
    });
    let root = root.trim().to_string();
    let mut state = State::new(BrainRoot::at(&root));
    state.start(Arc::new(|| {}));
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, views::view, SIZE, env);
    rt.frame(0.0);
    let began = Instant::now();

    // 1. The attach: the session starts paused, on a brain with a connector on.
    let attached = pump_until(&mut rt, |rt| {
        snapshot(rt).is_some_and(|s| s.supports("connectors"))
            && says_paused(rt)
            && has_key(rt, "press-resume")
    });
    let task = snapshot(&rt).map(|s| s.task.clone()).unwrap_or_default();
    assert!(
        attached.is_some() && !task.is_empty(),
        "no attach to a paused session with the connectors capability in 30 s:\n{}",
        excerpt(&rt)
    );

    // 2. Resume, through `Session::press`: the thinker's scripted move is an order, held.
    click_in_card(&mut rt, "press-resume");
    let resumed = pump_until(&mut rt, |rt| landed(rt, &Press::Resume));
    let held = pump_until(&mut rt, |rt| {
        has_key(rt, "held-order-note")
            && has_key(rt, "held-row-0")
            && has_key(rt, "held-order-limits")
            && has_key(rt, "press-approve")
    });
    let held_tree = excerpt(&rt);
    let wire = snapshot(&rt)
        .and_then(|s| s.held.clone())
        .unwrap_or_default();
    let connector = wire.order.connector.clone();
    let note = words(&rt, "held-order-note").unwrap_or_default();
    let rows_shown = (0..)
        .take_while(|i| has_key(&rt, &format!("held-row-{i}")))
        .count();
    let limits = words(&rt, "held-order-limits").unwrap_or_default();
    let approve_label = words(&rt, "press-approve").unwrap_or_default();
    assert!(
        resumed.is_some() && held.is_some(),
        "no held order after Resume in 30 s:\n{held_tree}"
    );
    assert!(
        wire.kind == "order" && !connector.is_empty(),
        "the wire holds an order of a named connector: {wire:?}"
    );
    assert!(
        note.contains(&format!("the {connector} connector")),
        "the held card names the wire's connector: {note}"
    );
    assert!(
        !wire.order.rows.is_empty() && rows_shown == wire.order.rows.len(),
        "one line for each row of the wire: {rows_shown} of {}",
        wire.order.rows.len()
    );
    assert!(limits.starts_with("Limits: "), "the limits line: {limits}");

    // 3. Approve, through `Session::press`; the brain takes it.
    click_in_card(&mut rt, "press-approve");
    let approved = pump_until(&mut rt, |rt| landed(rt, &Press::Approve));
    let approve_event = rt
        .state
        .session
        .last_answer()
        .and_then(|a| match &a.outcome {
            PressOutcome::Landed(event) => Some(event.event.clone()),
            _ => None,
        })
        .unwrap_or_default();
    assert!(
        approved.is_some(),
        "the brain did not take Approve in 30 s: {:?}",
        rt.state.session.last_answer()
    );

    // 4. The order in flight, its question, and the return: the `connect` move ships.
    let mut seen = Seen::default();
    let shipped = pump_watching(
        &mut rt,
        ORDER_LIMIT,
        |rt| seen.note(rt),
        |rt| {
            snapshot(rt).is_some_and(|s| s.order.is_none() && s.awaiting_thought)
                && connect_move(rt).is_some_and(|m| m.outcome.contains("shipped"))
        },
    );
    let flight_tree = excerpt(&rt);
    let name = title_case(&connector);
    assert!(
        shipped.is_some(),
        "the order did not ship and the session did not rest in 120 s:\n{flight_tree}"
    );
    assert!(
        seen.titles
            .iter()
            .any(|t| t.starts_with(&format!("{name} order "))),
        "the block's title names the connector: {:?}",
        seen.titles
    );
    assert!(
        seen.spends.iter().any(|s| s.contains(" of ")),
        "the spend against the limits: {:?}",
        seen.spends
    );
    assert!(
        seen.block_matches,
        "the tree drew the block's title and spend from the same snapshot"
    );
    let reply = snapshot(&rt)
        .and_then(|s| s.moves.iter().find(|m| m.kind == "reply").cloned())
        .expect("the thinker's reply to the order's question");
    let qid = reply.question.clone().unwrap_or_default();
    assert!(
        seen.questions.iter().any(|q| q.contains(&qid)),
        "the order's question {qid} shows in the block: {:?}",
        seen.questions
    );

    // 5. The `connect` move, shipped, with its report. The flow stands at its end: the wheel
    // scrolls it up to the seed thought, under which the order's group is; open the group if it
    // is closed, then the move's body.
    let m = connect_move(&rt).expect("the connect move");
    let move_key = format!("move-{}", m.id);
    at_rest(&mut rt);
    scroll_flow_until(&mut rt, 240.0, |rt| {
        in_flow_view(rt, "seed") || in_flow_view(rt, &move_key)
    });
    if !in_flow_view(&rt, &move_key) {
        let group = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .find(|k| k.starts_with("group-row-") && in_flow_view(&rt, k))
            .unwrap_or_else(|| panic!("no group row in the flow's view:\n{}", excerpt(&rt)));
        click(&mut rt, &group);
        pump_until(&mut rt, |rt| has_key(rt, &move_key));
        scroll_flow_until(&mut rt, -120.0, |rt| in_flow_view(rt, &move_key));
    }
    let body_key = format!("move-body-{}", m.id);
    click(&mut rt, &move_key);
    let opened = pump_until(&mut rt, |rt| has_key(rt, &body_key));
    let body = texts_under(&rt, &body_key);
    let headline = keyed_under(&rt, &move_key, "move-headline").unwrap_or_default();
    let report = m.report.clone().unwrap_or_default();
    let first_line = report.lines().next().unwrap_or_default().to_string();
    let unverified = words(&rt, "move-unverified").unwrap_or_default();
    let body_tree = excerpt(&rt);
    assert!(
        opened.is_some(),
        "the connect move's body did not open:\n{body_tree}"
    );
    assert!(
        headline.contains("shipped"),
        "the move shows as shipped: {headline}"
    );
    assert!(
        !first_line.is_empty() && body.iter().any(|t| t.contains(&first_line)),
        "the body holds the report ({first_line}): {body:?}"
    );
    assert_eq!(unverified, "UNVERIFIED", "nothing grades the report");

    // 6. Logs ▸ Events: the order's question and the stages in words.
    click(&mut rt, "more");
    click(&mut rt, "more-logs");
    pump_until(&mut rt, |rt| texts(rt).iter().any(|(_, _, drawer)| *drawer));
    let events: Vec<String> = texts(&rt)
        .into_iter()
        .filter(|(_, _, drawer)| *drawer)
        .map(|(_, t, _)| t)
        .collect();
    let asked = events
        .iter()
        .any(|t| t.contains(&format!("connector asks {qid}:")));

    let ms = |d: Option<Duration>| {
        d.map_or("not reached".to_string(), |d| {
            format!("{} ms", d.as_millis())
        })
    };
    let list = |items: &[String]| {
        items
            .iter()
            .map(|i| format!("    {i}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let report_md = format!(
        "# Live order\n\n\
         Written by `cargo test -p protean-rune --test live_order -- --ignored` against `scripts/dry-brain.sh factory`.\n\n\
         - root: `{root}`\n- task: `{task}`\n\
         - attached, paused, with the `connectors` capability: {}\n\
         - Resume pressed (`press-resume`), the brain's answer landed: {}\n\
         - the held order shows: {}; the connector of the wire: `{connector}`; rows shown {rows_shown} of {}; \
         limits: `{limits}`; the press: `{approve_label}`\n\
         - the note above Approve: {note}\n\
         - Approve pressed (`press-approve`), the brain's answer landed: {} (event `{approve_event}`)\n\
         - the order shipped and the session rested: {}\n\
         - the order's question `{qid}` in the block: {}; in Logs ▸ Events: {asked}\n\
         - the `connect` move `{}`: headline `{headline}`; `{unverified}`; the body opened: {}\n\
         - the whole run: {} ms\n\n\
         ## The order block, each distinct value seen\n\n```text\ntitles:\n{}\nstates:\n{}\nspends:\n{}\nquestions:\n{}\n```\n\n\
         ## The held order (keyed texts)\n\n```text\n{held_tree}\n```\n\n\
         ## The connect move's body\n\n```text\n{}\n```\n\n\
         ## Logs ▸ Events (the drawer's rows)\n\n```text\n{}\n```\n",
        ms(attached),
        ms(resumed),
        ms(held),
        wire.order.rows.len(),
        ms(approved),
        ms(shipped),
        !seen.questions.is_empty(),
        m.id,
        ms(opened),
        began.elapsed().as_millis(),
        list(&seen.titles),
        list(&seen.states),
        list(&seen.spends),
        list(&seen.questions),
        list(&body),
        list(&events),
    );
    std::fs::write(reports().join("live-order.md"), &report_md)
        .expect("write reports/live-order.md");
    println!("{report_md}");
    assert!(asked, "Logs ▸ Events say the order's question {qid}");
}
