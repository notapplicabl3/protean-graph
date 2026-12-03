use super::*;
use crate::session::Wait;
use crate::test_support::fixture;
use serde_json::{Value, json};
use std::time::Instant;

fn thinking_with(change: impl FnOnce(&mut Value)) -> Snapshot {
    let mut object: Value = serde_json::from_str(&fixture("snapshot-thinking.json")).expect("json");
    change(&mut object);
    serde_json::from_value(object).expect("a snapshot")
}

/// 2026-10-26 12:02:14 UTC.
const NOW: f64 = 1_793_016_134.0;

#[test]
fn spend_compares_the_counted_figure_and_labels_the_total_and_the_reader_apart() {
    let s = thinking_with(|o| {
        o["cost_usd"] = json!(22.0);
        let c = &mut o["ceilings"];
        c["counted_usd"] = json!(10.0);
        c["reader_usd"] = json!(12.0);
        c["reader_max_usd"] = json!(14.0);
        c["allowance_usd"] = json!(20.0);
    });
    let details = SpendDetails::of(&s);
    assert_eq!(details.headline, "$10.00 of $20.00");
    assert_eq!(details.counted, "Counted $10.00 of the $20.00 allowance");
    assert_eq!(details.fraction, Some(0.5));
    assert_eq!(
        details.level,
        SpendLevel::Normal,
        "the total was compared with the allowance"
    );
    assert_eq!(details.total, "Total $22.00 · the reader included");
    assert_eq!(
        details.reader.as_deref(),
        Some("Reader $12.00 of $14.00 · booked, not counted")
    );
    assert_eq!(
        details.parts.as_deref(),
        Some("Base $25.00 · Extensions $0.00 · Accrued $0.80 · Allowance $20.00")
    );
    assert!(!details.estimated);
    assert_eq!(SpendLevel::of(Some(0.8)), SpendLevel::Near);
    assert_eq!(SpendLevel::of(Some(1.0)), SpendLevel::Over);
    assert_eq!(SpendLevel::of(None), SpendLevel::Normal);
}

#[test]
fn the_connectors_figure_is_its_own_line_booked_and_not_counted() {
    // Finding 5: `ceilings.connectors_usd` is in the total and never in the counted spend.
    let s: Snapshot =
        serde_json::from_str(&fixture("snapshot-order-question.json")).expect("a snapshot");
    let details = SpendDetails::of(&s);
    assert_eq!(details.total, "Total $2.70 · the reader included");
    assert_eq!(
        details.connectors.as_deref(),
        Some("Connector orders $2.40 · booked, not counted")
    );
    // Read leniently; at zero, absent or not a number: no line.
    for value in [json!(0.0), json!(null), json!("2.40"), json!([2.4])] {
        let s = thinking_with(|o| o["ceilings"]["connectors_usd"] = value.clone());
        assert_eq!(SpendDetails::of(&s).connectors, None, "{value}");
        assert_eq!(
            s.ceilings.expect("ceilings").max_usd,
            25.0,
            "the rest reads"
        );
    }
    assert_eq!(SpendDetails::of(&thinking_with(|_| {})).connectors, None);
}

#[test]
fn without_a_reader_budget_there_is_no_reader_line_and_the_booked_total_counts() {
    let s = thinking_with(|_| {});
    let details = SpendDetails::of(&s);
    assert_eq!(details.reader, None);
    assert_eq!(
        details.headline, "$1.60 of $25.80",
        "the booked total, as an older brain counts"
    );
    assert_eq!(details.total, "Total $1.60 · the reader included");
    let allowance =
        AllowanceText::of(s.ceilings.as_ref().expect("ceilings")).expect("an allowance");
    assert_eq!(allowance.reader, None);
    assert_eq!(
        allowance.parts,
        "Base $25.00 · Extensions $0.00 · Accrued $0.80 · Allowance $25.80"
    );
    assert_eq!(
        allowance.active,
        "Active time 2m 24s · thinking, working and checking accrue; waiting for you never does"
    );
    // With the reader's budget, the allowance's own reader line.
    let with = thinking_with(|o| {
        o["ceilings"]["reader_max_usd"] = json!(7.0);
        o["ceilings"]["reader_usd"] = json!(0.5);
        o["ceilings"]["counted_usd"] = json!(1.1);
    });
    let text = AllowanceText::of(with.ceilings.as_ref().expect("ceilings")).expect("an allowance");
    assert_eq!(
        text.reader.as_deref(),
        Some("Reader $0.50 of $7.00 · booked, never counted toward the allowance")
    );
    assert_eq!(counted_spend(&with), 1.1);
    assert_eq!(SpendFigures::of(&with).text().spent, "$1.10");
    // No allowance at all: the counted line says so, and there are no parts.
    let held: Snapshot = serde_json::from_str(&fixture("snapshot-held.json")).expect("a snapshot");
    let bare = SpendDetails::of(&held);
    assert_eq!(
        (bare.headline.as_str(), bare.parts.clone()),
        ("$0.20", None)
    );
    assert_eq!(bare.counted, "Counted $0.20 · allowance unavailable");
    assert_eq!(
        SpendFigures::of(&held).text().text(),
        "Allowance unavailable"
    );
}

#[test]
fn an_estimate_stars_the_figures_and_a_reader_call_does_not_count() {
    let s = thinking_with(|_| {});
    let mut figures = SpendFigures::of(&s);
    figures.estimate_usd = Some(0.4);
    figures.estimate_seat = Some("worker".into());
    let details = SpendDetails::new(&figures, s.ceilings.as_ref());
    assert_eq!(details.headline, "$2.00* of $25.80");
    assert_eq!(details.total, "Total $2.00* · the reader included");
    assert!(details.estimated);
    figures.estimate_seat = Some("reader".into());
    assert_eq!(figures.text().spent, "$1.60");
    assert_eq!(figures.total_text(), "$2.00* total");
}

#[test]
fn the_ticks_read_completed_against_the_limit() {
    assert_eq!(ticks_text(1, Some(30)), "1 tick completed / 30 limit");
    assert_eq!(ticks_text(3, None), "3 ticks completed");
    let s = thinking_with(|_| {});
    assert_eq!(snapshot_ticks(&s), "4 ticks completed / 100 limit");
}

#[test]
fn the_call_time_comes_from_since_and_an_invalid_clock_shows_none() {
    assert_eq!(
        call_text(Some("2026-10-26T12:00:00+00:00"), NOW).as_deref(),
        Some("2m 14s")
    );
    assert_eq!(call_text(Some("not a time"), NOW), None);
    assert_eq!(call_text(None, NOW), None);
    assert_eq!(
        call_text(Some("2026-10-26T13:00:00+00:00"), NOW),
        None,
        "a start in the future"
    );
    assert_eq!(
        call_elapsed(Some("2026-10-26T12:02:16+00:00"), NOW),
        Some(0.0),
        "within the skew"
    );
}

#[test]
fn the_connection_reads_its_health_and_its_facts() {
    let attached = 1_000.0;
    let facts = ConnectionFacts {
        health: Health::Reconnecting {
            attempt: 2,
            reason: "401 bad token".into(),
        },
        last_snapshot_at: Some(attached + 588.0),
        attached_at: Some(attached),
        reattached_at: None,
        last_failure: Some(Failure {
            source: FailureSource::Stream,
            reason: "401 bad token".into(),
            at: attached + 590.0,
        }),
        next_retry_at: Some(attached + 603.0),
    };
    let text = ConnectionText::new(&facts, None, false, attached + 600.0, 0);
    assert_eq!(text.headline, "Reconnecting, attempt 2: 401 bad token.");
    assert_eq!(text.coverage, "Since attach at 00:16:40");
    let lines: Vec<(&str, &str)> = text
        .lines
        .iter()
        .map(|l| (l.label, l.value.as_str()))
        .collect();
    assert_eq!(
        lines,
        [
            ("Last snapshot", "00:26:28 · 12s ago"),
            ("Attached", "00:16:40"),
            ("Last failure", "stream at 00:26:30: 401 bad token"),
            ("Next retry", "in 3s"),
            ("Recovery", "Automatic: the client retries by itself"),
        ]
    );
    let quiet = ConnectionText::new(&ConnectionFacts::default(), None, false, 0.0, 0);
    assert_eq!(quiet.headline, "Not attached.");
    assert_eq!(quiet.coverage, "Not attached");
    assert_eq!(quiet.lines[0].value, "None yet");
    let record = ConnectionText::new(&facts, None, true, 0.0, 0);
    assert!(record.lines.is_empty());
    assert_eq!(
        record.headline,
        "Read-only record from the lobby: no stream is attached."
    );
}

#[test]
fn the_health_follows_the_phase_and_its_errors() {
    let now = Instant::now();
    let ended = Phase::Ended {
        task: Some("t".into()),
        resume_command: "protean resume".into(),
        wait: Wait::Due(now),
    };
    let gone = Health::of(&ended, None, None);
    assert_eq!(
        gone,
        Health::Disconnected {
            reason: "the run ended".into()
        }
    );
    let facts = ConnectionFacts {
        health: gone,
        ..ConnectionFacts::default()
    };
    assert_eq!(facts.recovery(), Recovery::WaitingForBrain);
    let reconnecting = Phase::Reconnecting {
        attempt: 3,
        due: now,
    };
    assert_eq!(
        Health::of(&reconnecting, None, Some("EOF")),
        Health::Reconnecting {
            attempt: 3,
            reason: "EOF".into()
        }
    );
    let no_brain = Phase::NoBrain {
        task: None,
        resume_command: "protean resume".into(),
        reason: "state/current names no session".into(),
        wait: Wait::Due(now),
    };
    assert_eq!(
        Health::of(&no_brain, None, None),
        Health::Disconnected {
            reason: "state/current names no session".into()
        }
    );
}
