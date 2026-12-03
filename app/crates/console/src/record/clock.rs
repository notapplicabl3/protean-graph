//! Wire times and durations in the session page's words, ported from the Swift app's
//! `WireClock`, `WireTime` and `AllowanceText.duration`. There is no clock here: every function
//! takes `now` as seconds since the Unix epoch, and a zone as its offset from UTC in seconds.

use std::time::{SystemTime, UNIX_EPOCH};

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `time` as seconds since the Unix epoch; negative before it.
pub fn seconds(time: SystemTime) -> f64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => after.as_secs_f64(),
        Err(before) => -before.duration().as_secs_f64(),
    }
}

/// One wire time (`2026-10-18T09:01:00+00:00`; a fraction and `Z` allowed), read in the zone the
/// wire wrote.
#[derive(Clone, Debug, PartialEq)]
pub struct Stamp {
    /// `2026-10-18`, as written.
    pub date: String,
    /// `09:01:00`, as written.
    pub clock: String,
    /// `+00:00` (`Z` reads as `+00:00`), `-04:00`.
    pub zone: String,
    /// The zone's offset from UTC, in seconds.
    pub offset: i32,
    /// The instant, in seconds since the Unix epoch.
    pub unix: f64,
}

/// The wire time in `ts`; `None` for any other text.
pub fn stamp(ts: &str) -> Option<Stamp> {
    let b = ts.as_bytes();
    if b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let num = |range: std::ops::Range<usize>| -> Option<i64> {
        let part = ts.get(range)?;
        if part.bytes().all(|c| c.is_ascii_digit()) {
            part.parse().ok()
        } else {
            None
        }
    };
    let (year, month, day) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hour, minute, second) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&month)
        || day < 1
        || day > days_in_month(year, month)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    let mut tail = &ts[19..];
    let mut fraction = 0.0;
    if let Some(rest) = tail.strip_prefix('.') {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        fraction = format!("0.{}", &rest[..digits]).parse().ok()?;
        tail = &rest[digits..];
    }
    let (zone, offset) = zone(tail)?;
    let days = days_from_civil(year, month, day);
    let local = days * 86_400 + hour * 3_600 + minute * 60 + second;
    Some(Stamp {
        date: ts[0..10].to_string(),
        clock: ts[11..19].to_string(),
        zone,
        offset,
        unix: (local - i64::from(offset)) as f64 + fraction,
    })
}

/// The instant of a wire time, in seconds since the Unix epoch; `None` for any other text.
pub fn unix(ts: &str) -> Option<f64> {
    stamp(ts).map(|s| s.unix)
}

/// `Z` or `±hh:mm`, as its name and its offset in seconds.
fn zone(tail: &str) -> Option<(String, i32)> {
    if tail == "Z" {
        return Some(("+00:00".to_string(), 0));
    }
    let sign = match tail.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let (hours, minutes) = tail[1..].split_once(':')?;
    let digits = |s: &str| s.len() == 2 && s.bytes().all(|c| c.is_ascii_digit());
    if !digits(hours) || !digits(minutes) {
        return None;
    }
    let (h, m): (i32, i32) = (hours.parse().ok()?, minutes.parse().ok()?);
    Some((tail.to_string(), sign * (h * 3_600 + m * 60)))
}

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 of a civil date (the proleptic Gregorian calendar).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date of a day count since 1970-01-01.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// The local date of `unix` at `offset` seconds from UTC: `2026-10-26`.
pub fn day_at(unix: f64, offset: i32) -> String {
    let local = (unix + f64::from(offset)).floor() as i64;
    let (year, month, day) = civil_from_days(local.div_euclid(86_400));
    format!("{year:04}-{month:02}-{day:02}")
}

/// The local clock of `unix` at `offset` seconds from UTC: `14:03:07`.
pub fn clock_at(unix: f64, offset: i32) -> String {
    let local = (unix + f64::from(offset)).floor() as i64;
    let second = local.rem_euclid(86_400);
    format!(
        "{:02}:{:02}:{:02}",
        second / 3_600,
        (second % 3_600) / 60,
        second % 60
    )
}

/// `45s`, `2m 24s`, `1h 05m`: a span of time, rounded to the second, never below zero.
pub fn duration(seconds: f64) -> String {
    let total = seconds.round().max(0.0) as i64;
    if total < 60 {
        format!("{total}s")
    } else if total < 3_600 {
        format!("{}m {:02}s", total / 60, total % 60)
    } else {
        format!("{}h {:02}m", total / 3_600, (total % 3_600) / 60)
    }
}

/// `3m 00s ago`: how long before `now` the instant `then` was.
pub fn ago(then: f64, now: f64) -> String {
    format!("{} ago", duration((now - then).max(0.0)))
}

/// A wire time as a thought or a memory line shows it, read in the zone the wire wrote and never
/// converted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WireTime {
    /// `09:01:00`; `Oct 17 09:01:00` for an earlier day; `2025-10-17 09:01:00` for an earlier
    /// year; the text itself when it is not a wire time; `--:--:--` when it is empty.
    pub compact: String,
    /// `2026-10-18 09:01:00 UTC+00:00`; `No time recorded` when the text is empty.
    pub full: String,
}

impl WireTime {
    pub fn new(ts: &str, now: f64) -> WireTime {
        let Some(s) = stamp(ts) else {
            return WireTime {
                compact: if ts.is_empty() { "--:--:--" } else { ts }.to_string(),
                full: if ts.is_empty() {
                    "No time recorded"
                } else {
                    ts
                }
                .to_string(),
            };
        };
        let full = format!("{} {} UTC{}", s.date, s.clock, s.zone);
        let today = day_at(now, s.offset);
        let compact = if s.date >= today {
            s.clock.clone()
        } else if s.date[..4] == today[..4] {
            let month: usize = s.date[5..7].parse().unwrap_or(1);
            let day: u32 = s.date[8..10].parse().unwrap_or(1);
            format!("{} {day} {}", MONTHS[month - 1], s.clock)
        } else {
            format!("{} {}", s.date, s.clock)
        };
        WireTime { compact, full }
    }
}

#[cfg(test)]
#[path = "clock_tests.rs"]
mod tests;
