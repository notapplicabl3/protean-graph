//! The sidebar's order: the sessions grouped by project (`group_by_project`), and a wire time
//! read as seconds since the epoch (`wire_time`), which the chat's thread list sorts by too. Pure.

use crate::models::SessionSummary;

/// The project name of a session with no project.
pub const SCRATCH_PROJECT: &str = "_root";

/// The sidebar's sessions of one project.
#[derive(Clone, Debug, PartialEq)]
pub struct SidebarGroup {
    /// The project name; empty for the scratch group.
    pub project: String,
    /// Newest first.
    pub rows: Vec<SessionSummary>,
}

impl SidebarGroup {
    pub const SCRATCH_TITLE: &'static str = "Scratch";

    pub fn is_scratch(&self) -> bool {
        self.project.is_empty()
    }

    /// The project, or `Scratch`.
    pub fn title(&self) -> &str {
        if self.is_scratch() {
            Self::SCRATCH_TITLE
        } else {
            &self.project
        }
    }
}

/// The project a session is grouped under: its project, or empty for a scratch session (no
/// project, or `_root`).
pub fn project_of(session: &SessionSummary) -> &str {
    let name = session.project.as_str();
    if name == SCRATCH_PROJECT { "" } else { name }
}

/// The sessions grouped by project. In a group, the newest `created` first. The groups in the
/// order of their newest session, newest first, and the scratch group always last. A `created`
/// that is not a wire time sorts after every dated session; equal times keep the given order.
pub fn group_by_project(sessions: &[SessionSummary]) -> Vec<SidebarGroup> {
    let mut ordered: Vec<_> = sessions
        .iter()
        .enumerate()
        .map(|(i, s)| (i, wire_time(&s.created), s))
        .collect();
    // Newest first; undated last; ties keep the lobby's order.
    ordered.sort_by(|a, b| match (a.1, b.1) {
        (Some(x), Some(y)) if x != y => y.cmp(&x),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        _ => a.0.cmp(&b.0),
    });
    let mut groups: Vec<SidebarGroup> = Vec::new();
    for (_, _, session) in ordered {
        let key = project_of(session);
        match groups.iter_mut().find(|g| g.project == key) {
            Some(group) => group.rows.push(session.clone()),
            None => groups.push(SidebarGroup {
                project: key.to_string(),
                rows: vec![session.clone()],
            }),
        }
    }
    // The first appearance of each key is its newest session, so the named groups are in order.
    let (named, scratch): (Vec<_>, Vec<_>) = groups.into_iter().partition(|g| !g.is_scratch());
    named.into_iter().chain(scratch).collect()
}

/// A wire time (`2026-10-26T12:00:00+00:00`, a fraction and `Z` allowed) as seconds and
/// nanoseconds since the epoch, UTC; `None` for anything else.
pub fn wire_time(ts: &str) -> Option<(i64, u32)> {
    let b = ts.as_bytes();
    if b.len() < 20
        || b[10] != b'T'
        || b[4] != b'-'
        || b[7] != b'-'
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let num = |range: std::ops::Range<usize>| -> Option<i64> {
        let part = ts.get(range)?;
        part.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| part.parse().ok())
            .flatten()
    };
    let (year, month, day) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hour, minute, second) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let mut rest = &ts[19..];
    let mut nanos: u32 = 0;
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits = fraction.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        let kept = &fraction[..digits.min(9)];
        nanos = kept.parse::<u32>().ok()? * 10u32.pow(9 - kept.len() as u32);
        rest = &fraction[digits..];
    }
    let offset = match rest {
        "Z" => 0,
        zone if zone.is_ascii() => {
            let sign = match zone.as_bytes().first()? {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let (h, m) = match zone.len() {
                6 if zone.as_bytes()[3] == b':' => (&zone[1..3], &zone[4..6]),
                5 => (&zone[1..3], &zone[3..5]),
                _ => return None,
            };
            let digits = |part: &str| {
                part.bytes()
                    .all(|c| c.is_ascii_digit())
                    .then(|| part.parse::<i64>().ok())
            };
            let (h, m) = (digits(h)??, digits(m)??);
            if h > 23 || m > 59 {
                return None;
            }
            sign * (h * 3600 + m * 60)
        }
        _ => return None,
    };
    let days = days_from_civil(year, month, day);
    Some((
        days * 86_400 + hour * 3600 + minute * 60 + second - offset,
        nanos,
    ))
}

/// Days since 1970-01-01 for a proleptic Gregorian date.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
