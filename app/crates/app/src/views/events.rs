//! The events: the stream's last events, newest last, each a row with its time and its name in
//! the mono face and one line from its fields. A `worker_question`, a `reply` and an `order`
//! event say their line in words (`record::beat::event_words`). A gap or an end marker is its
//! own row in the muted ink. Logs' Events segment shows them; a history page's lines use the
//! same row.

use super::heading;
use crate::theme;
use console::EventItem;
use console::models::HistoryEntry;
use rune::{El, ScrollSpec, col, row, text};
use rune_kit::Kit;
use serde_json::{Map, Value};

/// How many items the drawer shows.
pub const DRAWER_ROWS: usize = 400;

/// The fields that say the most about an event, in the order a row looks for one.
const TELLING: [&str; 16] = [
    "text",
    "line",
    "to_director",
    "report",
    "brief",
    "standing",
    "reply",
    "stage",
    "verdict",
    "outcome",
    "reason",
    "kind",
    "move",
    "unit",
    "call",
    "seat",
];

/// The clock part of a wire time (`2026-10-18T09:00:02+00:00` gives `09:00:02`), as the wire
/// gives it.
pub fn clock(ts: Option<&str>) -> String {
    ts.and_then(|t| t.get(11..19)).unwrap_or("").to_string()
}

/// One line from an event's fields: its most telling field, else its first scalar fields.
pub fn summary(fields: &Map<String, Value>) -> String {
    let scalar = |v: &Value| match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    };
    if let Some(words) = TELLING
        .iter()
        .find_map(|name| fields.get(*name).and_then(scalar).filter(|s| !s.is_empty()))
    {
        return first_line(&words);
    }
    let parts: Vec<String> = fields
        .iter()
        .filter(|(k, _)| k.as_str() != "ts" && k.as_str() != "event")
        .filter_map(|(k, v)| scalar(v).map(|s| format!("{k} {s}")))
        .take(4)
        .collect();
    first_line(&parts.join(" · "))
}

/// An event's one line: its words when the library has them, else its summary.
pub fn line(name: &str, fields: &Map<String, Value>) -> String {
    match console::record::beat::event_words(name, fields) {
        Some(words) => first_line(&words),
        None => summary(fields),
    }
}

fn first_line(words: &str) -> String {
    words.lines().next().unwrap_or("").to_string()
}

/// One row: the time, the event name, one line. A marker row is muted.
pub fn row_el(k: &Kit, key: String, time: String, name: String, line: String, muted: bool) -> El {
    let ink = if muted { k.c.text_faint } else { k.c.text_base };
    row()
        .key(key)
        .w_full()
        .py(3.0)
        .gap(10.0)
        .center_y()
        .child(
            text(time)
                .key("event-time")
                .font(theme::mono_small())
                .color(k.c.text_faint)
                .w(52.0),
        )
        .child(
            text(name)
                .key("event-name")
                .font(theme::mono_small())
                .color(if muted {
                    k.c.text_faint
                } else {
                    k.c.text_muted
                })
                .w(86.0)
                .truncate(),
        )
        .child(
            text(line)
                .key("event-line")
                .font(k.ty.text_xsmall)
                .color(ink)
                .truncate()
                .grow(1.0)
                .shrink(),
        )
}

/// One drawer item, keyed by its place since the session attached.
pub fn item_row(k: &Kit, place: u64, item: &EventItem) -> El {
    let key = format!("event-{place}");
    match item {
        EventItem::Event(e) => row_el(
            k,
            key,
            clock(e.ts.as_deref()),
            e.event.clone(),
            line(&e.event, &e.fields),
            false,
        ),
        EventItem::Raw(raw) => row_el(k, key, String::new(), "line".into(), first_line(raw), false),
        EventItem::Gap(words) => row_el(k, key, String::new(), "gap".into(), words.clone(), true),
        EventItem::Ended(words) => {
            row_el(k, key, String::new(), "ended".into(), words.clone(), true)
        }
    }
}

/// One line of a history page, keyed by its byte offset.
pub fn entry_row(k: &Kit, entry: &HistoryEntry) -> El {
    let key = format!("line-{}", entry.offset);
    if let Some(line) = &entry.line {
        let ts = line.get("ts").and_then(Value::as_str);
        let name = line.get("event").and_then(Value::as_str).unwrap_or("");
        return row_el(
            k,
            key,
            clock(ts),
            name.to_string(),
            self::line(name, line),
            false,
        );
    }
    if let Some(why) = &entry.omitted {
        let words = format!("{} bytes left out: {why}", entry.bytes);
        return row_el(k, key, String::new(), "omitted".into(), words, true);
    }
    let raw = entry.raw.clone().unwrap_or_default();
    row_el(
        k,
        key,
        String::new(),
        "line".into(),
        first_line(&raw),
        false,
    )
}

/// The drawer: the newest `DRAWER_ROWS` items under the Events heading, scrolled to the end.
pub fn drawer(session: &console::Session, k: &Kit) -> El {
    col()
        .key("events-drawer")
        .w_full()
        .h_full()
        .min_h(0.0)
        .gap(theme::S2)
        .child(heading(k, "Events"))
        .child(rows(session, k))
}

/// The newest `DRAWER_ROWS` items, scrolled to the end.
pub fn rows(session: &console::Session, k: &Kit) -> El {
    let items = session.events();
    let skip = items.len().saturating_sub(DRAWER_ROWS);
    let first = session.events_dropped();
    let rows: Vec<El> = items
        .iter()
        .enumerate()
        .skip(skip)
        .map(|(i, item)| item_row(k, first + i as u64, item))
        .collect();
    let body = if rows.is_empty() {
        vec![
            text("No events since the app attached.")
                .key("events-empty")
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted),
        ]
    } else {
        rows
    };
    col().key("events").w_full().grow(1.0).min_h(0.0).child(
        col()
            .key("events-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec { stick_bottom: true })
            .scroll_anchor()
            .child(col().key("event-rows").w_full().children(body)),
    )
}

#[cfg(test)]
#[path = "events_tests.rs"]
mod tests;
