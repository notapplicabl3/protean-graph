//! The aemorph page (rules A9 to A18), with the capability `aemorph_keeper`: the
//! words of the two texts and their edit, the change log and its rows, the opened change and its
//! restore, the line under a reply that the keeper changed, the keeper's spend and the updating
//! mark; and the pure rules: the count against a bound, which rows the log shows, the words of a
//! row. Pure: the rows, the texts and the times are arguments.

use super::clock;
use super::threads::row_time;
use super::usd;
use crate::models::aemorph::{Aemorph, AemorphLogRow, AemorphText, KEEPER, REFRESH, START};

/// The sections of the page (A10), in their order after the composer.
pub const INSTRUCTIONS: &str = "Instructions";
pub const MEMORY: &str = "Memory";
pub const CHANGES: &str = "Changes";
/// The presses of a text (A11).
pub const EDIT: &str = "Edit";
pub const SAVE: &str = "Save";
pub const CANCEL: &str = "Cancel";
/// Why Edit and Save are off while a keeper runs or waits, and the lobby's `409` in words (A11).
pub const UPDATING: &str = "The aemorph is updating.";
/// The quiet mark of an aemorph whose keeper runs or waits: its words and its tooltip.
pub const UPDATING_MARK: &str = "Updating";
pub const UPDATING_HELP: &str =
    "The keeper checks the instructions and the memory after a chat. Edit waits until it ends.";
/// The Instructions section while a new aemorph has only its start entries and updates (A9).
pub const WRITING: &str = "Writing the instructions…";
/// The empty texts.
pub const NO_INSTRUCTIONS: &str = "No instructions yet.";
pub const NO_MEMORY: &str = "No memory yet. The keeper writes it after a chat.";
/// Why Edit is off before the page's read lands.
pub const NOT_LOADED: &str = "The texts are not loaded yet.";

/// The one quiet line over the sections of the page when a read failed and the page shows what
/// an earlier read gave: `why` is the lobby's words.
pub fn read_again_failed(why: &str) -> String {
    format!("The aemorph could not be read again: {why}")
}
/// The filter of the log (A14), and the log with no row to show.
pub const SHOW_ALL: &str = "Show all runs";
pub const SHOW_CHANGES: &str = "Show only changes";
pub const NO_CHANGES: &str = "No change yet.";
/// The press under a reply that the keeper changed (A13), and the line of a keeper that failed.
pub const SHOW_CHANGE: &str = "Show change";
pub const SHOW_CHANGE_HELP: &str = "Open this change on the page of the aemorph";
pub const DID_NOT_UPDATE: &str = "The aemorph did not update";
/// The opened change (A15) while its read is on its way.
pub const CHANGE_LOADING: &str = "Loading the change…";
/// The two sides of a text in the opened change.
pub const BEFORE: &str = "Before";
pub const AFTER: &str = "After";
/// What a row says of an entry that changed no text.
pub const NO_CHANGE: &str = "No change";
/// The tooltip of a row: a press opens or closes its change.
pub const ROW_HELP: &str = "Show what this change removed and added";

/// The section's name of `text`.
pub fn text_name(text: AemorphText) -> &'static str {
    match text {
        AemorphText::Instructions => INSTRUCTIONS,
        AemorphText::Memory => MEMORY,
    }
}

/// `text` in lower case, as a sentence names it.
fn lower(text: AemorphText) -> &'static str {
    text.wire()
}

/// `12,000`: a count with a comma in each group of three digits.
pub fn thousands(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (at, c) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// The characters of `value`, as the lobby counts them.
pub fn chars(value: &str) -> i64 {
    value.chars().count() as i64
}

/// The count of a field against its bound (A11): `4,210 / 6,000`.
pub fn count(value: &str, bound: i64) -> String {
    format!("{} / {}", thousands(chars(value)), thousands(bound))
}

/// Whether `value` is over the bound of its text.
pub fn over(value: &str, bound: i64) -> bool {
    chars(value) > bound
}

/// Why Save is off over the bound (A11).
pub fn over_bound(text: AemorphText, bound: i64) -> String {
    let name = match text {
        AemorphText::Instructions => "The instructions are",
        AemorphText::Memory => "The memory is",
    };
    format!(
        "{name} longer than {} characters. Make the text shorter to save it.",
        thousands(bound)
    )
}

/// The texts in words, for a row and for the line under a reply: `instructions`, `memory`, or
/// `instructions and memory`.
fn names(changes: &[AemorphText]) -> String {
    let words: Vec<&str> = changes.iter().map(|t| lower(*t)).collect();
    words.join(" and ")
}

/// The line under a reply whose keeper changed a text (A13): `Aemorph updated: memory`.
pub fn updated_line(changes: &[AemorphText]) -> String {
    format!("Aemorph updated: {}", names(changes))
}

/// What a row changed: `Instructions`, `Memory`, `Instructions and memory`, or `No change`.
pub fn what(row: &AemorphLogRow) -> String {
    let changes = row.changes();
    if changes.is_empty() {
        return NO_CHANGE.to_string();
    }
    let words = names(&changes);
    let mut chars = words.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Who wrote a row (A14, A17): `Keeper`, or `You` for the operator.
pub fn who(row: &AemorphLogRow) -> &'static str {
    if row.who == KEEPER { "Keeper" } else { "You" }
}

/// Why a keeper call changed nothing, in words.
fn failure(error: &str) -> String {
    match error {
        "timed_out" => "The keeper did not answer in time.".to_string(),
        "no_receipt" => "The keeper gave no answer.".to_string(),
        "cap_hit" => "The keeper reached its cap for one call.".to_string(),
        "refused" => "The keeper refused the call.".to_string(),
        "shape" => "The keeper's answer did not have the expected shape.".to_string(),
        "interrupted" => "The lobby closed while the keeper worked.".to_string(),
        other => format!("The keeper failed: {other}."),
    }
}

/// A row's one line (A14): the keeper's why, else what the operator did, else why a keeper call
/// failed. Only its first line.
pub fn why_line(row: &AemorphLogRow) -> String {
    let first = |text: &str| text.lines().next().unwrap_or_default().trim().to_string();
    if let Some(why) = row.why.as_deref().filter(|w| !w.trim().is_empty()) {
        return first(why);
    }
    if let Some(error) = &row.error {
        return failure(error);
    }
    let texts = names(&row.changes());
    match (row.who == KEEPER, row.kind.as_str()) {
        (false, START) => "You started the aemorph with what it is about.".to_string(),
        (false, "edit") if !texts.is_empty() => format!("You edited the {texts}."),
        (false, "restore") if !texts.is_empty() => format!("You put back the {texts}."),
        _ => String::new(),
    }
}

/// The time of a row: as the sidebar writes a row's time.
pub fn when(row: &AemorphLogRow, now: f64, offset: i32) -> String {
    row_time(clock::unix(&row.when), now, offset)
}

/// The cost of a row; nothing for the operator's.
pub fn cost(row: &AemorphLogRow) -> Option<String> {
    row.cost_usd.map(usd)
}

/// The row's accessible label: each of its parts in words.
pub fn row_label(row: &AemorphLogRow, now: f64, offset: i32) -> String {
    let mut parts = vec![when(row, now, offset), who(row).to_string(), what(row)];
    parts.push(why_line(row));
    if let Some(cost) = cost(row) {
        parts.push(cost);
    }
    parts.retain(|p| !p.is_empty());
    parts.join(", ")
}

/// The keeper's spend under the log (A18): one sum.
pub fn spend(keeper_usd: f64) -> String {
    format!("The keeper spent {} on this aemorph.", usd(keeper_usd))
}

/// The press at the top of an opened change (A16): it names its result.
pub fn restore_label(text: AemorphText) -> String {
    format!("Restore the {} of before this change", lower(text))
}

/// Its tooltip.
pub fn restore_help(text: AemorphText) -> String {
    format!(
        "Put back the {} as it was before this change. The put-back is a new change that you can restore too.",
        lower(text)
    )
}

/// The result of a restore, as a toast.
pub fn restored(text: AemorphText) -> String {
    format!("{} restored", text_name(text))
}

/// The rows that the log shows (A14), newest first, as the lobby gives them: by default each row
/// that changed a text, and with `all` each row; the row of the opened change shows always.
pub fn shown_rows(rows: &[AemorphLogRow], all: bool, opened: Option<i64>) -> Vec<&AemorphLogRow> {
    rows.iter()
        .filter(|r| all || !r.changed.is_empty() || opened == Some(r.n))
        .collect()
}

/// How many rows the default list leaves out: the runs that changed no text.
pub fn hidden(rows: &[AemorphLogRow]) -> usize {
    rows.iter().filter(|r| r.changed.is_empty()).count()
}

/// A new aemorph whose keeper writes its first texts (A9): it updates, and each row of its log
/// is a start.
pub fn writing_first(aemorph: &Aemorph) -> bool {
    aemorph.is_updating() && aemorph.log.iter().all(|r| r.kind == START)
}

/// The keeper's row for the seat's turn at `line` of `chat`, in `rows`.
pub fn keeper_row<'a>(
    rows: &'a [AemorphLogRow],
    chat: &str,
    line: i64,
) -> Option<&'a AemorphLogRow> {
    rows.iter().find(|r| {
        r.who == KEEPER
            && r.kind == REFRESH
            && r.chat.as_deref() == Some(chat)
            && r.turn == Some(line)
    })
}

/// The line under a reply of a chat in an aemorph (A13): what the keeper changed after it, and
/// the entry that `Show change` opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeLine {
    pub words: String,
    pub entry: i64,
    /// The keeper failed: the line says that the aemorph did not update.
    pub failed: bool,
}

/// The line for the keeper's row `row`: none when it changed nothing and did not fail.
pub fn change_line(row: &AemorphLogRow) -> Option<ChangeLine> {
    if row.error.is_some() {
        return Some(ChangeLine {
            words: DID_NOT_UPDATE.to_string(),
            entry: row.n,
            failed: true,
        });
    }
    let changes = row.changes();
    (!changes.is_empty()).then(|| ChangeLine {
        words: updated_line(&changes),
        entry: row.n,
        failed: false,
    })
}

#[cfg(test)]
#[path = "aemorph_keeper_tests.rs"]
mod tests;
