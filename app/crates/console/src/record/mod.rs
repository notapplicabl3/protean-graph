//! The session page's presentation policy, with no UI: what the flow, the side panel, the logs
//! and the notices show, decided from snapshots and log rows. The app's views draw these values.
//!
//! Each module is a port of one library file of the earlier Swift app:
//!
//! - `flow`: the moves between two thoughts as groups, and one line per move (`FlowGroups`).
//! - `current`: the current request, the status row's destination, the Ready line (`SessionFlow`).
//! - `readouts`: Spend's lines, the ticks text, the Connection segment (`RecordReadouts`).
//! - `context`: the Context tab's delivered summary (`Delivered`, `ContextSummary`).
//! - `walks`: the Ticks segment's bands and the firing set (`Walks`, `Firing`).
//! - `beat`: a unit's question, the `reply` move, the triggers and a walk's phases (new here).
//! - `order`: an order of any connector: the held order's card, the order in flight, the
//!   `connect` move, from the rows that the connector built (new here).
//! - `files`: the operator's files in words: sizes, refusals, the capacity line (new here).
//! - `notices`: what two snapshots of one session earn as notices (`Notices`, `NoticeKind`).
//! - `last_session`: Home's "Last session on <project>" (`LastSession`).
//! - `search`: the session search filter and the sidebar's projects (`SearchPanel`).
//! - `panel`: the side panel's tab, placement and width (`SidePanelState`).
//! - `chat`: the Chat tab's words and levels: the scope line, the meta line, the wait, the
//!   spend line (new here; the Swift app has no chat).
//! - `threads`: the words of the chat threads: the draft's title, the row's time, the state
//!   marks, the notice "Chat archived" (new here).
//! - `modes`: the words of the Build and Chat modes: the switch, the sidebar's heading, the
//!   Chat page's lines (new here).
//! - `aemorph`: the words of the aemorphs in Chat mode, and which of them show their chats in the
//!   sidebar (new here).
//! - `aemorph_keeper`: the aemorph page's texts, change log, opened change and keeper's spend,
//!   and the line under a reply that the keeper changed (new here).
//! - `aemorph_steer`: Steer of an aemorph: the words of its press, its field and its row of the
//!   log, the bound of the words, and which rows the log shows with a steer (new here).
//! - `aemorph_documents`: the words of the documents of an aemorph on its page: the section, its
//!   rows, the empty line and the confirmation of a removal (new here).
//! - `diff`: the parts that a change of a text removed and added, by lines then by words (new
//!   here).
//! - `pointers`: the pointers `[[<chat>#<line>]]` of an aemorph's memory as links (new here).
//! - `paragraphs`: an aemorph's instructions as plain paragraphs, and the copy of a selection
//!   over them as the text is stored (new here).
//! - `reply`: the thinker's reply under each group of moves, from `moves[].standing` (new here).
//! - `rendered`: a reply as rendered markdown: raw HTML as text, a stream's unfinished code block
//!   or table, the links that open, a code block's header and label, the copy words (new here).
//! - `math`: the math pass before markdown: display formulas as images of their own, inline
//!   formulas as code spans, a formula that a stream has not closed yet (new here).
//! - `graph`: the graph's nodes, what an event lights, each node's status (`GraphNode`).
//! - `clock` and `markdown`: wire times and summary blocks, shared by the modules above.
//!
//! Nothing here reads a file, opens a socket or keeps a clock: `now` is always an argument.

use serde_json::Value;

pub mod about;
pub mod aemorph;
pub mod aemorph_documents;
pub mod aemorph_keeper;
pub mod aemorph_steer;
pub mod beat;
pub mod chat;
pub mod clock;
pub mod context;
pub mod current;
pub mod diff;
pub mod files;
pub mod flow;
pub mod graph;
pub mod last_session;
pub mod markdown;
pub mod math;
pub mod math_copy;
pub mod modes;
pub mod notices;
pub mod order;
pub mod panel;
pub mod paragraphs;
pub mod pointers;
pub mod readouts;
pub mod rendered;
pub mod reply;
pub mod search;
pub mod threads;
pub mod walks;

/// `$0.44`: dollars to two decimals, as the Swift app writes every amount.
pub fn usd(value: f64) -> String {
    format!("${value:.2}")
}

/// A unit's one line: its summary, or the first sentence of its intent when the brain gave none.
pub fn unit_headline(summary: &str, intent: &str) -> String {
    let plain = summary.trim();
    if plain.is_empty() {
        first_sentence(intent)
    } else {
        plain.to_string()
    }
}

/// The intent's first sentence: cut after the first `. ` or `? `, or at the first newline. With
/// none in the first 160 characters, those 160 and an ellipsis.
pub fn first_sentence(intent: &str) -> String {
    const LIMIT: usize = 160;
    let ends = [intent.find(". "), intent.find("? ")]
        .into_iter()
        .flatten()
        .map(|at| at + 1)
        .chain(intent.find('\n'));
    if let Some(cut) = ends.min()
        && intent[..cut].chars().count() <= LIMIT
    {
        return intent[..cut].trim_matches([' ', '\t']).to_string();
    }
    if intent.chars().count() > LIMIT {
        let head: String = intent.chars().take(LIMIT).collect();
        format!("{head}…")
    } else {
        intent.to_string()
    }
}

/// A JSON number that an `i64` holds exactly; `None` for any other value.
pub(crate) fn int(value: &Value) -> Option<i64> {
    if let Some(n) = value.as_i64() {
        return Some(n);
    }
    let f = value.as_f64()?;
    (f.fract() == 0.0 && f >= i64::MIN as f64 && f < i64::MAX as f64).then_some(f as i64)
}

/// A string field of a JSON object; `None` when absent or of another type.
pub(crate) fn text<'a>(fields: &'a serde_json::Map<String, Value>, key: &str) -> Option<&'a str> {
    fields.get(key).and_then(Value::as_str)
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
