use super::*;
use crate::record::clock;

/// 2026-10-18 09:05:00 UTC, a Sunday: the scenes' clock.
const NOW: f64 = 1_792_314_300.0;

#[test]
fn a_rows_time_is_now_the_hour_the_weekday_the_date() {
    assert_eq!(
        row_time(clock::unix("2026-10-18T09:04:40+00:00"), NOW, 0),
        "now"
    );
    assert_eq!(
        row_time(clock::unix("2026-10-18T09:04:00+00:00"), NOW, 0),
        "09:04"
    );
    assert_eq!(
        row_time(clock::unix("2026-10-18T00:00:00+00:00"), NOW, 0),
        "00:00"
    );
    assert_eq!(
        row_time(clock::unix("2026-10-17T23:59:00+00:00"), NOW, 0),
        "Sat"
    );
    assert_eq!(
        row_time(clock::unix("2026-10-15T16:20:00+00:00"), NOW, 0),
        "Thu"
    );
    assert_eq!(
        row_time(clock::unix("2026-10-12T10:05:00+00:00"), NOW, 0),
        "Mon"
    );
    assert_eq!(
        row_time(clock::unix("2026-10-11T10:05:00+00:00"), NOW, 0),
        "Oct 11"
    );
    assert_eq!(
        row_time(clock::unix("2025-12-31T10:05:00+00:00"), NOW, 0),
        "2025-12-31"
    );
    assert_eq!(row_time(clock::unix("not a time"), NOW, 0), "");
    // The zone moves the day: at UTC+10 the morning of the 18th is its evening.
    assert_eq!(
        row_time(clock::unix("2026-10-17T20:00:00+00:00"), NOW, 36_000),
        "06:00"
    );
}

#[test]
fn the_fallback_title_is_the_first_line_cut_after_a_word() {
    assert_eq!(
        first_line_title("\n  Why did unit 3 fail?\nmore"),
        "Why did unit 3 fail?"
    );
    assert_eq!(first_line_title("   "), NEW_CHAT);
    let long = "word ".repeat(20);
    let cut = first_line_title(&long);
    assert!(cut.chars().count() <= 60 && cut.ends_with("word"), "{cut}");
    let one = "x".repeat(80);
    assert_eq!(first_line_title(&one).chars().count(), 60);
}

#[test]
fn each_mark_has_its_own_words() {
    let words = [MarkKind::Streaming, MarkKind::Unread, MarkKind::Failed].map(MarkKind::words);
    assert_eq!(words, ["A reply streams", "Unread reply", "Error"]);
}
