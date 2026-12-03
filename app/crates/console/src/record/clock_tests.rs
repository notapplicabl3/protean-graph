use super::*;

/// 2026-11-08 12:00:00 UTC.
const NOW: f64 = 1_794_139_200.0;

#[test]
fn a_wire_time_reads_its_instant_in_the_zone_it_names() {
    let utc = stamp("2026-11-08T12:00:00+00:00").expect("a wire time");
    assert_eq!(utc.unix, NOW);
    assert_eq!(
        (utc.date.as_str(), utc.clock.as_str()),
        ("2026-11-08", "12:00:00")
    );
    assert_eq!((utc.zone.as_str(), utc.offset), ("+00:00", 0));
    let east = stamp("2026-11-08T08:00:00-04:00").expect("a zone west of UTC");
    assert_eq!((east.unix, east.offset), (NOW, -4 * 3_600));
    let zulu = stamp("2026-11-08T12:00:00.250Z").expect("a fraction and Z");
    assert_eq!((zulu.unix, zulu.zone.as_str()), (NOW + 0.25, "+00:00"));
    for odd in [
        "",
        "yesterday",
        "2026-11-08T12:00:00",
        "2026-11-08 12:00:00+00:00",
        "2026-13-08T12:00:00+00:00",
        "2026-02-30T12:00:00+00:00",
        "2026-11-08T12:00:00+0000",
    ] {
        assert_eq!(unix(odd), None, "{odd:?} is not a wire time");
    }
}

#[test]
fn a_duration_reads_in_seconds_minutes_or_hours() {
    assert_eq!(duration(0.0), "0s");
    assert_eq!(duration(-5.0), "0s");
    assert_eq!(duration(42.0), "42s");
    assert_eq!(duration(59.6), "1m 00s");
    assert_eq!(duration(144.0), "2m 24s");
    assert_eq!(duration(180.0), "3m 00s");
    assert_eq!(duration(3_900.0), "1h 05m");
    assert_eq!(ago(NOW - 180.0, NOW), "3m 00s ago");
}

#[test]
fn the_local_clock_and_day_follow_the_offset() {
    assert_eq!(clock_at(NOW, 0), "12:00:00");
    assert_eq!(clock_at(NOW, -7 * 3_600), "05:00:00");
    assert_eq!(day_at(NOW, 0), "2026-11-08");
    assert_eq!(day_at(NOW, 13 * 3_600), "2026-11-09");
    assert_eq!(day_at(0.0, 0), "1970-01-01");
    assert_eq!(day_at(951_782_400.0, 0), "2000-02-29");
}

#[test]
fn a_wire_time_is_compact_today_and_dated_before() {
    let today = WireTime::new("2026-11-08T11:00:00+00:00", NOW);
    assert_eq!(today.compact, "11:00:00");
    assert_eq!(today.full, "2026-11-08 11:00:00 UTC+00:00");
    assert_eq!(
        WireTime::new("2026-11-07T15:42:10+00:00", NOW).compact,
        "Nov 7 15:42:10"
    );
    assert_eq!(
        WireTime::new("2025-10-17T09:01:00+00:00", NOW).compact,
        "2025-10-17 09:01:00"
    );
    let empty = WireTime::new("", NOW);
    assert_eq!(
        (empty.compact.as_str(), empty.full.as_str()),
        ("--:--:--", "No time recorded")
    );
    assert_eq!(WireTime::new("later", NOW).compact, "later");
}
