//! Home's "Last session on <project>", ported from the Swift app's `LastSession.swift`: the newest
//! line of the brain's memory of a project, as the disclosure above the composer shows it. The
//! lines come as raw `serde_json::Value`s (`GET /memory`'s `sessions`, oldest first) and are read
//! leniently here: a value of another type reads as absent.

use serde_json::Value;

use crate::record::clock::WireTime;
use crate::record::markdown::{self, Block};
use crate::record::{int, text, usd};

/// The project of a session started without one: the brain remembers nothing for it.
pub const SCRATCH_PROJECT: &str = "_root";

/// The parts of one memory line that the reading uses.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemoryLine {
    pub session: String,
    /// When the brain wrote the line (UTC, ISO seconds).
    pub when: String,
    /// `rest`, `close` or `park`.
    pub event: String,
    /// What a park parked on: `question`, `held`, `thought`, `ceiling`, `stop`.
    pub hold: Option<String>,
    pub standing: String,
    /// The session's last summary of what it delivered (markdown).
    pub delivered: Option<String>,
    pub tick: Option<i64>,
    pub cost_usd: Option<f64>,
}

impl MemoryLine {
    /// One line from its JSON; any value that is not an object reads as an empty line.
    pub fn from_value(value: &Value) -> MemoryLine {
        let Some(f) = value.as_object() else {
            return MemoryLine::default();
        };
        let string = |key: &str| text(f, key).unwrap_or_default().to_string();
        MemoryLine {
            session: string("session"),
            when: string("when"),
            event: string("event"),
            hold: text(f, "hold").map(str::to_string),
            standing: string("standing"),
            delivered: text(f, "delivered").map(str::to_string),
            tick: f.get("tick").and_then(int),
            cost_usd: f.get("cost_usd").and_then(Value::as_f64),
        }
    }
}

/// Home's reading of the newest memory line of a project.
#[derive(Clone, Debug, PartialEq)]
pub struct LastSession {
    /// The newest line.
    pub line: MemoryLine,
    /// The session's last delivered summary, or its standing when it has none (a blank summary
    /// is none).
    pub text: String,
    /// True when `text` is the delivered summary.
    pub text_is_delivered: bool,
    /// The summary's markdown blocks, or the standing as one plain paragraph; empty when the text
    /// is blank.
    pub blocks: Vec<Block>,
    /// How the session ended, in words (`ending`).
    pub ending: String,
    /// When the brain wrote the line.
    pub when: WireTime,
    /// `Parked on a question · Oct 17 09:01:00 · $1.25 · 7 ticks`: the ending, the time, then the
    /// spend and the ticks when the line has them.
    pub meta: String,
}

impl LastSession {
    /// The reading of `lines` (oldest first); `None` for no lines. `now` is in seconds since the
    /// Unix epoch.
    pub fn new(lines: &[Value], now: f64) -> Option<LastSession> {
        let line = MemoryLine::from_value(lines.last()?);
        let delivered = line.delivered.clone().filter(|d| !d.trim().is_empty());
        let (text, text_is_delivered, blocks) = match delivered {
            Some(summary) => {
                let mut blocks = markdown::blocks(&summary);
                if blocks.is_empty() {
                    blocks.push(Block::paragraph(&summary));
                }
                (summary, true, blocks)
            }
            None => {
                let blocks = if line.standing.trim().is_empty() {
                    Vec::new()
                } else {
                    vec![Block::paragraph(&line.standing)]
                };
                (line.standing.clone(), false, blocks)
            }
        };
        let ending = ending(&line.event, line.hold.as_deref()).to_string();
        let when = WireTime::new(&line.when, now);
        let mut parts = vec![ending.clone(), when.compact.clone()];
        parts.extend(line.cost_usd.map(usd));
        parts.extend(line.tick.map(|t| {
            if t == 1 {
                "1 tick".to_string()
            } else {
                format!("{t} ticks")
            }
        }));
        Some(LastSession {
            meta: parts.join(" · "),
            line,
            text,
            text_is_delivered,
            blocks,
            ending,
            when,
        })
    }

    /// The disclosure's title.
    pub fn title(project: &str) -> String {
        format!("Last session on {project}")
    }
}

/// How a session ended, from its memory line's `event` and `hold`: a rest, a close, or a park
/// and what it parked on. A park on a hold this app does not know is "Parked"; an event it does
/// not know is "Ended".
pub fn ending(event: &str, hold: Option<&str>) -> &'static str {
    match event {
        "rest" => "Rested",
        "close" => "Closed",
        "park" => match hold {
            Some("question") => "Parked on a question",
            Some("stop") => "Parked, stopped by you",
            Some("held") => "Parked, waiting for approval",
            Some("thought") => "Parked, waiting for your thought",
            Some("ceiling") => "Parked at the spending limit",
            _ => "Parked",
        },
        _ => "Ended",
    }
}

/// The project a composer's draft names, trimmed as a start sends it; `None` for a scratch
/// session (empty, or `_root`), which the brain never remembers.
pub fn project_name(draft: &str) -> Option<&str> {
    let name = draft.trim_matches([' ', '\t']);
    (!name.is_empty() && name != SCRATCH_PROJECT).then_some(name)
}

#[cfg(test)]
#[path = "last_session_tests.rs"]
mod tests;
