//! The documents of an aemorph on its page (the capability `aemorph_documents`): the words of the
//! section `Documents`, its head's press, its rows, a row on its way, the empty line, and the
//! confirmation of a removal. A refusal of the lobby shows in the lobby's own words, and a file
//! over a limit in the composers' words (`record::files`), with the lobby's numbers. Pure: the
//! names, the sizes and the kinds are arguments.

use super::files::{NO_LIMITS, size_text};
use crate::models::files::{FileKind, FileLimits};

/// The heading of the section.
pub const SECTION: &str = "Documents";
/// The press in the head of the section: the file dialog.
pub const ADD: &str = "Add document…";
/// The one quiet line of a section with no document.
pub const EMPTY: &str = "No documents. A document here is given to each chat of this aemorph.";
/// The line before the first read of the list lands.
pub const READING: &str = "Reading the documents…";
/// The visible words of a row's remove press.
pub const REMOVE: &str = "Remove";
/// The visible words of a row while its file is on its way to the lobby.
pub const ADDING: &str = "Adding…";
/// The visible words of a row while its removal is on its way.
pub const REMOVING: &str = "Removing…";
/// The confirm press of the removal.
pub const CONFIRM: &str = "Remove";
/// Why the presses are off when the lobby does not keep documents for an aemorph.
pub const NOT_SERVED: &str = "This lobby does not keep documents for an aemorph.";

/// The tooltip of the add press: what a document is for, and the limits that the lobby gave.
pub fn add_help(limits: Option<FileLimits>) -> String {
    let lead = "Add a file. Each chat of this aemorph can read it.";
    match limits {
        Some(l) => format!(
            "{lead} Up to {} documents · {} each · {} together",
            l.max_files,
            size_text(l.file_max_bytes),
            size_text(l.max_bytes)
        ),
        None => format!("{lead} {NO_LIMITS}"),
    }
}

/// A row's kind and size: `PDF · 482.1 KB`.
pub fn facts(kind: FileKind, bytes: u64) -> String {
    format!("{} · {}", kind.label(), size_text(bytes))
}

/// The accessible label of a row: `<name>, PDF · 482.1 KB`.
pub fn row_label(name: &str, kind: FileKind, bytes: u64) -> String {
    format!("{name}, {}", facts(kind, bytes))
}

/// The accessible label of a row whose file is on its way: `Adding <name>`.
pub fn adding_label(name: &str) -> String {
    format!("Adding {name}")
}

/// The accessible label of a row whose removal is on its way: `Removing <name>`.
pub fn removing_label(name: &str) -> String {
    format!("Removing {name}")
}

/// The accessible label of a row's remove press: `Remove <name>…`; it asks first.
pub fn remove_label(name: &str) -> String {
    format!("Remove {name}…")
}

/// The tooltip of a row's remove press.
pub fn remove_help(name: &str) -> String {
    format!("Remove {name} from this aemorph. It asks first.")
}

/// The title of the confirmation: `Remove <name>?`
pub fn confirm_title(name: &str) -> String {
    format!("Remove {name}?")
}

/// The words of the confirmation: each chat of the aemorph loses the document, the file on the
/// disk stays, and nothing puts the lobby's copy back.
pub fn confirm_message(name: &str, aemorph: &str) -> String {
    format!(
        "Each chat of {aemorph} loses {name}. The lobby deletes its copy, and you cannot undo \
         this. The file on your disk stays."
    )
}

/// Why the remove press is off while that removal is on its way.
pub fn already_removing(name: &str) -> String {
    format!("{name} is already being removed.")
}

/// The line of a read of the list that failed and has no list before it.
pub fn read_failed(why: &str) -> String {
    format!("The documents could not be read: {why}")
}

/// The line of a later read that failed: the list of the last read stays.
pub fn read_again_failed(why: &str) -> String {
    format!("The documents could not be read again: {why}")
}

#[cfg(test)]
#[path = "aemorph_documents_tests.rs"]
mod tests;
