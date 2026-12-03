//! Steer of an aemorph (the capability `aemorph_steer`): the operator writes in plain words how the
//! aemorph must change, and one keeper call rewrites the instructions from them. Here are the
//! words of its press, its field and its row of the log, and the pure rules: the bound of the
//! words, which rows the log shows when the lobby steers, and what a steer row says in its three
//! cases (a change, no change, a failure). Pure: the rows and the words are arguments.

use super::aemorph_keeper::{self as keeper, row_label as keeper_label, when};
use crate::models::aemorph::{AemorphLogRow, AemorphText};

/// The press in the head of the Instructions section, and the send press of its field.
pub const STEER: &str = "Steer";
/// The item of the aemorph's menu: it opens the page with the field open.
pub const STEER_ITEM: &str = "Steer…";
/// The tooltip of the aemorph's menu press when the menu has `Steer…`.
pub const MENU_STEER_HELP: &str = "Rename, pin, archive or steer this aemorph";
/// The tooltip of the press in the head.
pub const STEER_HELP: &str =
    "Write in your words how this aemorph must change. The keeper rewrites the instructions.";
/// The tooltip of the send press when it is on.
pub const SEND_HELP: &str = "Send your words to the keeper. It is one keeper call.";
/// The label of the field, over it.
pub const FIELD_LABEL: &str = "How should this aemorph change?";
/// The field's placeholder.
pub const PLACEHOLDER: &str = "For example: Answer with Socratic questions.";
/// The one quiet line under the field.
pub const LINE: &str =
    "The keeper rewrites the instructions from your words. It is one keeper call.";
/// The most characters that the words can have: the wire's bound.
pub const BOUND: i64 = 8000;
/// Why the send press is off with an empty field.
pub const EMPTY: &str = "Write how the aemorph should change.";
/// Why the send press and Edit are off while the steer is on its way.
pub const SENDING: &str = "The steer is on its way.";
/// Why Edit is off while the field of Steer holds words.
pub const EDIT_WAITS: &str = "Send or cancel the steer first.";
/// The heading of the operator's words in an opened change of a steer.
pub const YOUR_WORDS: &str = "Your words";
/// What a steer row says when its keeper changed nothing, and when its keeper failed.
pub const NO_CHANGE: &str = "No change.";
pub const DID_NOT_UPDATE: &str = "The aemorph did not update.";

/// Why the send press is off over the bound.
pub fn over_bound() -> String {
    format!(
        "The words are longer than {} characters. Make them shorter to send them.",
        keeper::thousands(BOUND)
    )
}

/// The count of the words against the bound: `120 / 8,000`.
pub fn count(words: &str) -> String {
    keeper::count(words, BOUND)
}

/// Whether the words are over the bound.
pub fn over(words: &str) -> bool {
    keeper::over(words, BOUND)
}

/// Whether the words hold no change: nothing but white space.
pub fn empty(words: &str) -> bool {
    words.trim().is_empty()
}

/// Why Steer cannot open while the field of the text `text` is open with a change.
pub fn edit_open(text: AemorphText) -> String {
    format!("Save or cancel your edit of the {} first.", text.wire())
}

/// Why Steer cannot open while the edit of the text `text` is on its way.
pub fn edit_on_its_way(text: AemorphText) -> String {
    format!("Your edit of the {} is on its way.", text.wire())
}

/// The rows that the log shows, newest first. As `aemorph_keeper::shown_rows`, and when the lobby
/// steers (`steer`), each steer row also, because the operator pressed for it.
pub fn shown_rows(
    rows: &[AemorphLogRow],
    all: bool,
    opened: Option<i64>,
    steer: bool,
) -> Vec<&AemorphLogRow> {
    rows.iter()
        .filter(|r| all || !r.changed.is_empty() || opened == Some(r.n) || shows(r, steer))
        .collect()
}

/// How many rows the default list leaves out: the runs that changed no text, and not a steer
/// when the lobby steers.
pub fn hidden(rows: &[AemorphLogRow], steer: bool) -> usize {
    rows.iter()
        .filter(|r| r.changed.is_empty() && !shows(r, steer))
        .count()
}

/// A steer row that shows as one, when the lobby steers.
fn shows(row: &AemorphLogRow, steer: bool) -> bool {
    steer && row.is_steer()
}

/// The operator's words of a steer row on one line, each run of white space one space.
pub fn one_line(words: &str) -> String {
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words of a steer row as the row shows them: on one line, in quotes. The view cuts them
/// with an ellipsis.
pub fn quoted(row: &AemorphLogRow) -> String {
    format!("“{}”", one_line(row.steer.as_deref().unwrap_or_default()))
}

/// What a steer row says after the words: the keeper's why for a change; `No change.` with the
/// keeper's why; or `The aemorph did not update.` with why it failed.
pub fn outcome(row: &AemorphLogRow) -> String {
    let why = keeper::why_line(row);
    let lead = if row.error.is_some() {
        DID_NOT_UPDATE
    } else if row.changed.is_empty() {
        NO_CHANGE
    } else {
        return why;
    };
    if why.is_empty() {
        lead.to_string()
    } else {
        format!("{lead} {why}")
    }
}

/// What a steer row changed, for its column: `Instructions`, `Memory` or both; `None` when it
/// changed nothing (its outcome says so).
pub fn what(row: &AemorphLogRow) -> Option<String> {
    (!row.changed.is_empty()).then(|| keeper::what(row))
}

/// The accessible label of a steer row: the time, `Steer`, what changed, the words, the outcome
/// and the cost. Any other row has the label of before.
pub fn row_label(row: &AemorphLogRow, now: f64, offset: i32) -> String {
    if !row.is_steer() {
        return keeper_label(row, now, offset);
    }
    let mut parts = vec![when(row, now, offset), STEER.to_string()];
    parts.extend(what(row));
    parts.push(quoted(row));
    parts.push(outcome(row));
    parts.extend(keeper::cost(row));
    parts.retain(|p| !p.is_empty());
    parts.join(", ")
}

#[cfg(test)]
#[path = "aemorph_steer_tests.rs"]
mod tests;
