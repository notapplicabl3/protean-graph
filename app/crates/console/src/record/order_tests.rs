use super::*;
use crate::record::flow::{HeldBody, HeldProposal, MoveBody, MoveLine, UNVERIFIED, group_headline};
use crate::test_support::fixture;
use serde_json::json;

fn snapshot(name: &str) -> Snapshot {
    serde_json::from_str(&fixture(name)).expect("a snapshot fixture")
}

fn without_connectors(mut s: Snapshot) -> Snapshot {
    s.capabilities.retain(|c| c != CONNECTORS);
    s
}

fn figures(pairs: &[(&str, f64)]) -> Figures {
    pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
}

fn fields(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

#[test]
fn the_held_order_shows_its_rows_in_the_connectors_order_and_its_limits() {
    let s = snapshot("snapshot-order-held.json");
    let held = s.held.as_ref().expect("a held order");
    let proposal = HeldProposal::on(held, &s);
    assert_eq!(proposal.releases, "order (m1)");
    assert_eq!(proposal.approve_label, "Approve order (m1)");
    let HeldBody::Order(card) = proposal.body else {
        panic!("a held order's card")
    };
    assert_eq!(
        (card.move_id.as_str(), card.connector.as_str()),
        ("m1", "factory")
    );
    assert_eq!(
        card.rows
            .iter()
            .map(|r| (r.label.as_str(), r.text.as_str()))
            .collect::<Vec<_>>(),
        [
            (
                "Goal",
                "Read every file of the workspace and report each note that is out of date, \
                 with its file and line."
            ),
            (
                "Done test",
                "Each finding names a file, a line and the reason it is out of date, and every \
                 file is read."
            ),
            ("Returns", "report"),
            (
                "Decide alone",
                "The order of the findings and the words of the report."
            ),
            (
                "Notes",
                "The workspace is a small dry repository with one README."
            ),
        ],
        "the rows as the connector built them, in its order"
    );
    assert_eq!(
        card.limits.as_deref(),
        Some("Limits: $100 · 150 agents · 480 minutes")
    );
    assert_eq!(card.unit, None, "a report order has no unit");
    assert_eq!(
        card.note,
        "No request reaches the factory connector before you approve. The auto mode does not \
         release an order."
    );
    assert_eq!(
        hold_words(""),
        "No request reaches the connector before you approve. The auto mode does not release an \
         order."
    );
}

#[test]
fn the_held_fix_order_shows_its_one_unit_and_any_limit_names_its_count() {
    let s = snapshot("snapshot-fix-held.json");
    let held = s.held.as_ref().expect("a held order");
    let HeldBody::Order(card) = HeldProposal::on(held, &s).body else {
        panic!("a held order's card")
    };
    let unit = card.unit.expect("the fix order's unit");
    assert_eq!(unit.id, "u-1");
    assert!(unit.intent.starts_with("Add calc.py"));
    assert_eq!(card.rows[2].text, "fix");
    assert_eq!(
        (card.rows[3].label.as_str(), card.rows[3].text.as_str()),
        (
            "Check command",
            "PYTHONPATH=. python3 -B tests/test_calc.py"
        )
    );
    // A limit of another connector: the dollars first, then each other limit in name order.
    assert_eq!(
        limits_line(&figures(&[
            ("max_pages", 40.0),
            ("max_usd", 2.5),
            ("max_gpu_hours", 1.5)
        ])),
        Some("$2.50 · 1.5 gpu hours · 40 pages".to_string())
    );
    assert_eq!(limits_line(&Figures::new()), None);
}

#[test]
fn the_order_block_says_each_state_in_words() {
    let intake = OrderBlock::of(&snapshot("snapshot-order-intake.json")).expect("a block");
    assert_eq!(intake.title, "Factory order ord-20261117-120000-dry1");
    assert_eq!(intake.returns.as_deref(), Some("Returns a document"));
    assert_eq!(
        intake.state,
        "The factory connector gives the state intake."
    );
    assert_eq!(intake.rows, ["Step: intake"]);
    assert_eq!(
        intake.spend.text,
        "$0.00 of $100 · 0 of 150 agents · 0 of 480 minutes"
    );
    assert_eq!(intake.summary.as_deref(), Some("The order is intake."));
    assert_eq!(intake.unreachable, None);

    let work = OrderBlock::of(&snapshot("snapshot-order-question.json")).expect("a block");
    assert_eq!(work.state, "The factory connector gives the state work.");
    assert_eq!(
        work.rows,
        ["Step: work", "Units: 2 done, 1 running, 1 waiting"]
    );
    assert_eq!(
        work.spend.text,
        "$2.40 of $100 · 5 of 150 agents · 11 of 480 minutes"
    );
    assert!(!work.spend.warns());
    let q = &work.questions[0];
    assert_eq!(
        (q.id.as_str(), q.question.as_str()),
        ("q1", "Does the scan cover the tests folder too?")
    );
    assert_eq!(
        q.options.as_deref(),
        Some("Options: yes, no · suggested: no")
    );
    assert_eq!(q.status, THINKER_ANSWERS);
    assert!(THINKER_ANSWERS.contains("The thinker answers it, not you"));
    assert!(!q.replied);
    let replied = OrderBlock::of(&snapshot("snapshot-order-reply.json")).expect("a block");
    assert_eq!(
        replied.questions[0].status,
        "The thinker replied: No. Leave the tests folder out of the scan."
    );

    let pending = OrderBlock::of(&snapshot("snapshot-fix-pending.json")).expect("a block");
    assert_eq!(pending.title, "Factory order of m1");
    assert_eq!(pending.returns.as_deref(), Some("Returns a branch for u-1"));
    assert_eq!(
        pending.state,
        "Approved. The factory connector has not confirmed the submit yet."
    );
    assert!(pending.rows.is_empty() && pending.summary.is_none());
    assert_eq!(
        pending.spend.text,
        "Nothing spent yet · limits $100 · 150 agents · 480 minutes"
    );

    let shipped = OrderBlock::of(&snapshot("snapshot-fix-shipped.json")).expect("a block");
    assert_eq!(
        shipped.state, "The factory connector gives the state shipped.",
        "the service's own word, as every state word"
    );
    assert_eq!(shipped.rows, ["Step: shipped", "Units: 4 done"]);

    let mut gone = snapshot("snapshot-order-question.json");
    if let Some(order) = gone.order.as_mut() {
        order.reachable = Some(false);
    }
    let gone = OrderBlock::of(&gone).expect("a block");
    assert_eq!(
        gone.unreachable.as_deref(),
        Some("The factory connector does not answer.")
    );
    assert_eq!(unreachable_words(""), "The connector does not answer.");
    assert!(OrderBlock::of(&snapshot("snapshot-fix-passed.json")).is_none());
    // An order whose wire names no connector: the words say "the connector".
    let mut nameless = snapshot("snapshot-order-intake.json");
    if let Some(order) = nameless.order.as_mut() {
        order.connector.clear();
    }
    let nameless = OrderBlock::of(&nameless).expect("a block");
    assert_eq!(nameless.title, "Order ord-20261117-120000-dry1");
    assert_eq!(nameless.state, "The connector gives the state intake.");
}

#[test]
fn the_spend_line_warns_from_80_percent_of_a_limit_and_says_what_is_left() {
    let limits = figures(&[
        ("max_usd", 100.0),
        ("max_agents", 150.0),
        ("max_minutes", 480.0),
    ]);
    let near = LimitSpend::new(
        &figures(&[("cost_usd", 82.0), ("agents", 10.0), ("minutes", 400.0)]),
        &limits,
    );
    assert_eq!(
        near.text,
        "$82.00 of $100 · $18.00 left · 10 of 150 agents · 400 of 480 minutes · 80 minutes left"
    );
    assert_eq!(near.level, SpendLevel::Near);
    assert!(near.warns());
    let stopped = OrderBlock::of(&snapshot("snapshot-order-stopped.json")).expect("a block");
    assert_eq!(stopped.spend.level, SpendLevel::Over);
    assert!(
        stopped
            .spend
            .text
            .starts_with("$100.00 of $100 · $0.00 left")
    );
    assert_eq!(
        stopped.state,
        "The factory connector gives the state stopped."
    );
    let other = Order {
        id: Some("ord-1".into()),
        state: "review".into(),
        ..Order::default()
    };
    assert_eq!(state_words(&other), "The connector gives the state review.");
    // A spend figure that no limit names follows as an amount.
    let extra = LimitSpend::new(
        &figures(&[("cost_usd", 1.0), ("pages", 12.0)]),
        &figures(&[("max_usd", 10.0)]),
    );
    assert_eq!(extra.text, "$1.00 of $10 · 12 pages");
}

#[test]
fn the_connect_move_gives_its_task_returns_outcome_answers_and_report() {
    let held = snapshot("snapshot-order-held.json");
    let line = MoveLine::of(&held.moves[0], &held, true);
    assert_eq!(
        (line.glyph, line.headline.as_str()),
        ("□", "order held for your approve")
    );
    assert!(line.has_body && line.unverified.is_none());
    let Some(MoveBody::Connect(body)) = line.body else {
        panic!("a connect body")
    };
    assert!(body.task.starts_with("Read every file of the workspace"));
    assert_eq!(body.returns.as_deref(), Some("a document"));

    let replied = snapshot("snapshot-order-reply.json");
    let Some(MoveBody::Connect(body)) = MoveLine::of(&replied.moves[0], &replied, true).body else {
        panic!("a connect body")
    };
    assert_eq!(
        body.task,
        "Read every file of the workspace and report each note that is out of date, with its \
         file and line.",
        "the line after `connect <name> order: `"
    );
    assert_eq!(
        body.outcome,
        "ord-20261117-120000-dry1: work, 2 of 4 units done, 1 question open, $2.40"
    );
    assert_eq!(
        body.answers.iter().map(answer_line).collect::<Vec<_>>(),
        [
            "q1: No. Leave the tests folder out of the scan. Why: The thought asks about the notes \
          of the project, not about its tests."
        ]
    );
    assert_eq!(body.report, None);

    let shipped = snapshot("snapshot-order-shipped.json");
    let line = MoveLine::of(&shipped.moves[0], &shipped, true);
    assert_eq!(line.unverified, Some(UNVERIFIED), "the explore's form");
    assert_eq!(line.headline, "ord-20261117-120000-dry1: shipped");
    assert_eq!(
        group_headline(&shipped.moves[0]),
        "Factory · ord-20261117-120000-dry1: shipped",
        "the connector's name from the wire"
    );
    let Some(MoveBody::Connect(body)) = line.body else {
        panic!("a connect body")
    };
    assert_eq!(body.order.as_deref(), Some("ord-20261117-120000-dry1"));
    assert_eq!(body.branch.as_deref(), Some("order/task-20261122T194619/1"));
    assert!(
        body.report
            .is_some_and(|r| r.starts_with("# Report of order ord-20261117-120000-dry1"))
    );
}

#[test]
fn no_order_part_shows_without_the_connectors_capability() {
    let held = without_connectors(snapshot("snapshot-order-held.json"));
    let proposal = HeldProposal::on(held.held.as_ref().expect("held"), &held);
    assert_eq!(
        proposal.body,
        HeldBody::Other("order".into()),
        "the fallback"
    );
    let line = MoveLine::of(&held.moves[0], &held, true);
    assert_eq!((line.glyph, line.headline.as_str()), ("·", "held"));
    let group = crate::record::flow::MoveGroup::new(0, held.moves.clone(), None);
    assert_eq!(
        group.headline_on(&held),
        "held",
        "the closed group's line too"
    );
    let served = snapshot("snapshot-order-held.json");
    assert_eq!(
        group.headline_on(&served),
        "Factory · order held for your approve"
    );
    assert!(!line.has_body && line.body.is_none());
    let shipped = without_connectors(snapshot("snapshot-order-shipped.json"));
    assert_eq!(
        MoveLine::of(&shipped.moves[0], &shipped, true).unverified,
        None
    );
    let flight = without_connectors(snapshot("snapshot-order-question.json"));
    assert!(OrderBlock::of(&flight).is_none());
}

#[test]
fn an_older_brain_shows_its_factory_parts_as_plain_text() {
    // C7: an older brain lists `factory`, not `connectors`; its move kind `factory` takes the
    // fallback line of a kind that this app does not know, and its order shows no block.
    let old = snapshot("snapshot-older-brain.json");
    let line = MoveLine::of(&old.moves[0], &old, true);
    assert_eq!(line.glyph, "·");
    assert_eq!(
        line.headline, "ord-20261117-120000-dry1: work, 2 of 4 units done, 1 question open, $2.40",
        "the brain's outcome, as plain text"
    );
    assert!(!line.has_body && line.body.is_none());
    assert!(OrderBlock::of(&old).is_none());
}

#[test]
fn each_order_event_says_its_stage_in_words() {
    let words = |v: Value| order_event_words(&fields(v));
    let base = json!({"event": "order", "connector": "factory", "move": "m1", "order": "ord-1"});
    let with = |extra: Value| {
        let mut v = base.clone();
        for (k, x) in extra.as_object().expect("an object") {
            v[k] = x.clone();
        }
        v
    };
    assert_eq!(
        words(json!({"event": "order", "stage": "held", "move": "m1", "order": null})),
        "The order of m1 is held. It waits for your approve."
    );
    assert_eq!(
        words(with(json!({"stage": "submitted", "adopted": false}))),
        "Order ord-1 went to the factory connector."
    );
    assert_eq!(
        words(with(json!({"stage": "submitted", "adopted": true}))),
        "Order ord-1 is at the factory connector. The brain found it there again."
    );
    assert_eq!(
        words(with(json!({"stage": "step", "state": "work"}))),
        "Order ord-1 is at the state work."
    );
    assert_eq!(
        words(with(
            json!({"stage": "question", "question": "q1", "text": "Tests too?"})
        )),
        "The factory connector asks q1: Tests too?"
    );
    assert_eq!(
        words(with(
            json!({"stage": "answered", "question": "q1", "by": "thinker", "text": "No."})
        )),
        "q1 has an answer from thinker: No."
    );
    assert_eq!(
        words(with(
            json!({"stage": "alarm", "alarm": "budget", "detail": "80% spent"})
        )),
        "The factory connector raised the alarm budget: 80% spent"
    );
    assert_eq!(
        words(with(json!({"stage": "stopped", "reason": "max_usd"}))),
        "Order ord-1 stopped at a limit: max_usd"
    );
    assert_eq!(
        words(with(
            json!({"stage": "extended", "seq": 9, "max_usd": 200.0, "max_agents": 300, "max_minutes": 960})
        )),
        "Order ord-1 has new limits: $200 · 300 agents · 960 minutes."
    );
    assert_eq!(
        words(with(json!({"stage": "shipped"}))),
        "Order ord-1 shipped."
    );
    assert_eq!(
        words(with(
            json!({"stage": "ended", "end": "shipped", "branch": "order/t/1"})
        )),
        "Order ord-1 ended: shipped · order/t/1"
    );
    assert_eq!(
        words(with(
            json!({"stage": "ended", "end": "failed", "reason": "the service has no such order"})
        )),
        "Order ord-1 ended: failed, the service has no such order"
    );
    assert_eq!(
        words(with(
            json!({"stage": "unreachable", "error": "connection refused"})
        )),
        "The factory connector does not answer: connection refused"
    );
    assert_eq!(
        words(json!({"event": "order", "stage": "question", "question": "q2", "text": "Why?"})),
        "The connector asks q2: Why?",
        "an event that names no connector"
    );
    assert_eq!(
        words(with(json!({"stage": "brand_new"}))),
        "Order ord-1: brand_new"
    );
}

/// An order of the brain's second connector, which lives only in its test tree
/// (`~/protean/tests/protean/plugged/oneshot/`): limits `max_usd` and `max_words`, a spend with
/// `cost_usd` alone, no unit, and the service's state `shipped` at the first exchange.
fn second_connector() -> Snapshot {
    let mut s = snapshot("snapshot-order-intake.json");
    let order = s.order.as_mut().expect("an order");
    order.connector = "oneshot".into();
    order.id = Some("one-1".into());
    order.state = "shipped".into();
    order.rows = vec![OrderRow {
        label: "State".into(),
        text: "shipped".into(),
    }];
    order.spend = figures(&[("cost_usd", 0.05)]);
    order.limits = figures(&[("max_usd", 1.5), ("max_words", 400.0)]);
    order.summary = "The answer is ready.".into();
    let m = &mut s.moves[0];
    m.line = "connect oneshot order: Is the README up to date?".into();
    m.outcome = "one-1: shipped; the return waits, $0.05".into();
    m.carries.connector = Some("oneshot".into());
    m.carries.order = Some("one-1".into());
    m.carries.unit = None;
    s
}

#[test]
fn a_limit_shows_alone_when_the_spend_has_no_figure_for_it_and_each_usd_limit_pairs_by_name() {
    // Finding 1: no "0 of 400 words" that the service never gave.
    let block = OrderBlock::of(&second_connector()).expect("a block");
    assert_eq!(block.spend.text, "$0.05 of $1.50 · limit 400 words");
    assert_eq!(block.spend.level, SpendLevel::Normal);
    // `max_usd` pairs with `cost_usd`; any other `max_<x>`, a dollar one too, with `<x>`.
    let gpu = LimitSpend::new(
        &figures(&[("cost_usd", 1.0), ("gpu_usd", 3.5)]),
        &figures(&[("max_usd", 10.0), ("max_gpu_usd", 4.0)]),
    );
    assert_eq!(gpu.text, "$3.50 of $4 · $0.50 left · $1.00 of $10");
    assert_eq!(gpu.level, SpendLevel::Near, "3.50 of 4 is past 80%");
    let unpaired = LimitSpend::new(
        &figures(&[("cost_usd", 1.0)]),
        &figures(&[("max_usd", 10.0), ("max_gpu_usd", 4.0), ("max_pages", 40.0)]),
    );
    assert_eq!(
        unpaired.text, "limit $4 · $1.00 of $10 · limit 40 pages",
        "a limit with no figure is the limit alone, in its place"
    );
    let none = LimitSpend::new(&figures(&[("pages", 12.0)]), &figures(&[("max_usd", 2.5)]));
    assert_eq!(none.text, "limit $2.50 · 12 pages");
    assert_eq!(none.level, SpendLevel::Normal, "no figure, no level");
}

#[test]
fn the_submit_is_unconfirmed_only_while_the_order_has_no_id_and_each_state_is_the_services_word() {
    // Finding 2: the wire's signal for "not confirmed yet" is `order.id` null.
    let with = |change: fn(&mut Order)| {
        let mut s = second_connector();
        change(s.order.as_mut().expect("an order"));
        OrderBlock::of(&s).expect("a block").state
    };
    assert_eq!(
        with(|o| o.state = "pending".into()),
        "The oneshot connector gives the state pending.",
        "a service whose own word is pending: the order has its id"
    );
    assert_eq!(
        with(|o| {
            o.id = None;
            o.state = "queued".into();
        }),
        "Approved. The oneshot connector has not confirmed the submit yet."
    );
    assert_eq!(
        with(|_| {}),
        "The oneshot connector gives the state shipped.",
        "shipped is the service's word too"
    );
    assert_eq!(
        with(|o| o.state.clear()),
        "The oneshot connector gives no state."
    );
}

#[test]
fn an_order_with_no_unit_and_no_returns_word_returns_a_document() {
    // Finding 4: the order block and the move's body say what the order returns.
    let s = second_connector();
    let block = OrderBlock::of(&s).expect("a block");
    assert_eq!(block.title, "Oneshot order one-1");
    assert_eq!(block.returns.as_deref(), Some("Returns a document"));
    let Some(MoveBody::Connect(body)) = MoveLine::of(&s.moves[0], &s, true).body else {
        panic!("a connect body")
    };
    assert_eq!(body.task, "Is the README up to date?");
    assert_eq!(body.returns.as_deref(), Some("a document"));
    // A cancel returns nothing: its body has no line for it.
    let mut cancel = s.moves[0].clone();
    cancel.id = "m2".into();
    cancel.line = "connect oneshot cancel".into();
    cancel.outcome = "queued".into();
    let body = ConnectBody::of(&cancel);
    assert_eq!(
        (body.task.as_str(), body.returns),
        ("connect oneshot cancel", None)
    );
}

#[test]
fn an_extension_that_the_connector_refused_says_so_with_the_reason() {
    // Finding 7: the brain logs `extended` with `refused` when the service refuses.
    let refused = json!({"event": "order", "stage": "extended", "connector": "oneshot",
        "move": "m1", "order": "one-1", "refused": "the service answered HTTP 409: it is over",
        "max_usd": 1.5, "max_words": 400});
    assert_eq!(
        order_event_words(&fields(refused)),
        "Order one-1 has no new limits. The oneshot connector refused the extension: the service \
         answered HTTP 409: it is over"
    );
    let taken = json!({"event": "order", "stage": "extended", "connector": "oneshot",
        "move": "m1", "order": "one-1", "max_usd": 1.5, "max_words": 400});
    assert_eq!(
        order_event_words(&fields(taken)),
        "Order one-1 has new limits: $1.50 · 400 words."
    );
}

/// The names of the connectors that the brain has: each one is data of one connector, never a
/// word of the app's code.
const CONNECTOR_NAMES: [&str; 1] = ["factory"];

/// Each `.rs` file under `dir`, in name order.
fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let mut entries: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .expect("a source folder reads")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn no_source_file_of_the_app_names_a_connector() {
    // `crates/**/src/**/*.rs` but the tests (`*_tests.rs`); the fixtures are data, not source.
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&crates).expect("crates/ reads").flatten() {
        let src = entry.path().join("src");
        if src.is_dir() {
            rust_files(&src, &mut files);
        }
    }
    let sources: Vec<_> = files
        .iter()
        .filter(|p| {
            !p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with("_tests.rs"))
        })
        .collect();
    assert!(
        sources.len() > 50,
        "the walk found the app's sources: {}",
        sources.len()
    );
    let mut hits = Vec::new();
    for path in sources {
        let body = std::fs::read_to_string(path).expect("a source file reads");
        for (n, line) in body.lines().enumerate() {
            let lower = line.to_lowercase();
            for name in CONNECTOR_NAMES {
                if lower.contains(name) {
                    hits.push(format!("{}:{}: {}", path.display(), n + 1, line.trim()));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "a source file names a connector; draw it from the wire's rows and names:\n{}",
        hits.join("\n")
    );
}
