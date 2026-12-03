//! The words of the operator's files (S1, S5, S11 to
//! S13, S16 to S19, S21, S22, S81, S85, as later rulings change S16 and S18): the
//! chip's size, the refusals, the tooltip of the attach press with the limits, the batch status,
//! the capacity line at the 80% level of `SpendLevel`, and the sent chips joined with the
//! session's list. Pure: the limits, the list and the time are arguments.

use crate::document::byte_text;
use crate::models::files::{FileEntry, FileIndex, FileKind, FileLimits};
use crate::record::clock;
use crate::record::readouts::SpendLevel;

/// The attach press's accessible label (S1).
pub const ATTACH_LABEL: &str = "Attach files";
/// The two commands of the attach menu and of the File menu.
pub const ADD_FILE: &str = "Add a file…";
pub const PASTE: &str = "Paste from clipboard";
/// The words while a drag with files is over the window (S5).
pub const DROP_HERE: &str = "Drop files here";
/// Why Send is refused while a file of the draft is read or sent (S12).
pub const FILES_LOADING: &str = "Files are still loading";
/// The note of a file of the kind `other` (the session's ruling on S16 and S18).
pub const OTHER_NOTE: &str = "The chat seat cannot read this kind of file.";
/// The two groups of the Documents tab (S81).
pub const ADDED: &str = "Added";
pub const MADE_BY_AGENT: &str = "Made by the agent";
/// A sent chip whose file the session no longer has (S21).
pub const REMOVED: &str = "Removed";
/// Under a file that the reader cannot show (S22).
pub const NO_PREVIEW: &str = "No preview for this kind of file";
/// The clipboard holds no image and no file.
pub const NOTHING_TO_PASTE: &str = "The clipboard holds no image and no file.";
/// The attach press before the lobby gave its limits.
pub const NO_LIMITS: &str = "The lobby has not given its file limits yet.";

/// A size for a chip, a row or a limit, in the reader's units: `12.4 KB`, `25.2 MB`.
pub fn size_text(bytes: u64) -> String {
    byte_text(usize::try_from(bytes).unwrap_or(usize::MAX))
}

/// `<name> is larger than <limit>.` (S18)
pub fn larger(name: &str, limit: u64) -> String {
    format!("{name} is larger than {}.", size_text(limit))
}

/// `<name> is empty.` (S18)
pub fn empty(name: &str) -> String {
    format!("{name} is empty.")
}

/// `<name> could not be read. Try again.` (S18)
pub fn unreadable(name: &str) -> String {
    format!("{name} could not be read. Try again.")
}

/// `You can attach up to <n> files.` (S18)
pub fn too_many(max_files: u64) -> String {
    format!("You can attach up to {max_files} files.")
}

/// A file that would take the files together past `max_bytes`. S18 has no words for this
/// limit; these follow its form.
pub fn too_large_together(name: &str, max_bytes: u64) -> String {
    format!(
        "{name} does not fit. The files can be up to {} together.",
        size_text(max_bytes)
    )
}

/// An upload that got no answer, or a refusal with no words of the lobby's.
pub fn not_sent(name: &str, why: &str) -> String {
    format!("{name} was not sent: {why}")
}

/// The attach press's tooltip: the limits only, as the session ruled on S16.
pub fn tooltip(limits: Option<FileLimits>) -> String {
    match limits {
        Some(l) => format!(
            "Attach files · up to {} files · {} each · {} together",
            l.max_files,
            size_text(l.file_max_bytes),
            size_text(l.max_bytes)
        ),
        None => format!("Attach files · {NO_LIMITS}"),
    }
}

/// The remove button's accessible label (S11).
pub fn remove_label(name: &str) -> String {
    format!("Remove {name}")
}

fn files(n: usize) -> String {
    if n == 1 {
        "1 file".to_string()
    } else {
        format!("{n} files")
    }
}

/// One polite status for a batch (S13): `Loading 2 files` while one loads, then `2 files
/// attached`, and the refused ones after. `None` for an empty batch.
pub fn batch(loading: usize, attached: usize, refused: usize) -> Option<String> {
    if loading > 0 {
        return Some(format!("Loading {}", files(loading)));
    }
    match (attached, refused) {
        (0, 0) => None,
        (0, r) => Some(format!("{} not attached", files(r))),
        (a, 0) => Some(format!("{} attached", files(a))),
        (a, r) => Some(format!("{} attached. {} not attached", files(a), files(r))),
    }
}

/// The capacity line of the Documents tab (S85) and its level: the larger of the two parts, by
/// the 80% rule of `SpendLevel` (R35, R37).
#[derive(Clone, Debug, PartialEq)]
pub struct Capacity {
    /// `3 of 20 files · 41.0 MB of 104.9 MB`.
    pub text: String,
    pub level: SpendLevel,
}

impl Capacity {
    pub fn of(index: &FileIndex, limits: FileLimits) -> Capacity {
        let count = index.files.len() as u64;
        let part = |used: u64, max: u64| used as f64 / max.max(1) as f64;
        let fraction = part(count, limits.max_files).max(part(index.bytes, limits.max_bytes));
        Capacity {
            text: format!(
                "{count} of {} files · {} of {}",
                limits.max_files,
                size_text(index.bytes),
                size_text(limits.max_bytes)
            ),
            level: SpendLevel::of(Some(fraction)),
        }
    }

    /// At or past 80%: the line draws in the warning hue.
    pub fn warns(&self) -> bool {
        self.level != SpendLevel::Normal
    }
}

/// One chip of a sent thought or chat turn (S21).
#[derive(Clone, Debug, PartialEq)]
pub enum SentChip {
    /// The session's list has it: its name, kind and size.
    Listed(FileEntry),
    /// The session's list no longer has it: the operator removed it.
    Removed { id: String },
    /// The list is not read yet: only the id is known.
    Unknown { id: String },
}

impl SentChip {
    pub fn id(&self) -> &str {
        match self {
            SentChip::Listed(file) => &file.id,
            SentChip::Removed { id } | SentChip::Unknown { id } => id,
        }
    }

    /// The name, or the id while the list does not name it.
    pub fn name(&self) -> String {
        match self {
            SentChip::Listed(file) => file.name.clone(),
            SentChip::Removed { id } | SentChip::Unknown { id } => id.clone(),
        }
    }

    /// `PDF · 12.4 KB`, `Removed`, or nothing while the list is not read.
    pub fn facts(&self) -> String {
        match self {
            SentChip::Listed(file) => {
                format!("{} · {}", file.kind().label(), size_text(file.bytes))
            }
            SentChip::Removed { .. } => REMOVED.to_string(),
            SentChip::Unknown { .. } => String::new(),
        }
    }
}

/// Each id of a sent thought or chat turn, joined with the session's list: an id that the list
/// no longer has is removed.
pub fn sent_chips(ids: &[String], list: Option<&FileIndex>) -> Vec<SentChip> {
    ids.iter()
        .map(|id| match list {
            None => SentChip::Unknown { id: id.clone() },
            Some(list) => match list.file(id) {
                Some(file) => SentChip::Listed(file.clone()),
                None => SentChip::Removed { id: id.clone() },
            },
        })
        .collect()
}

/// A chip's kind word before the lobby labels the bytes: `File`.
pub fn kind_word(kind: Option<FileKind>) -> &'static str {
    kind.unwrap_or(FileKind::Other).label()
}

/// The name of an image pasted from the clipboard: `Pasted image 14.03.07.png`, at the local
/// clock of `unix` at `offset` seconds from UTC.
pub fn pasted_name(unix: f64, offset: i32) -> String {
    format!(
        "Pasted image {}.png",
        clock::clock_at(unix, offset).replace(':', ".")
    )
}

/// A file row's date: the local day and time of its `when`, `2026-10-18 09:04`; the wire's
/// text when it is not a wire time.
pub fn added_when(when: &str, offset: i32) -> String {
    match clock::unix(when) {
        Some(unix) => format!(
            "{} {}",
            clock::day_at(unix, offset),
            &clock::clock_at(unix, offset)[..5]
        ),
        None => when.to_string(),
    }
}

#[cfg(test)]
#[path = "files_tests.rs"]
mod tests;
