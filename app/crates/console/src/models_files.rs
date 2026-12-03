//! The operator's files on the wire: one
//! file of a session's store, the answer of `GET /files` with its three limits, the answer of an
//! upload, and a thought with the ids of its files. Read leniently, as `models.rs` reads the
//! others: a field that is absent, null or of another type reads as its default. A thought's
//! `files` and a chat turn's `files` (`models_chat.rs`) are the ids of the files that it names.

use super::{lenient, lenient_object};
use serde::Deserialize;

/// The capability string of the `/files` routes on the lobby, and of a thought's `files` on a
/// session's console.
pub const FILES_CAPABILITY: &str = "files";

/// What a file is, as the lobby labels it by its bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileKind {
    Pdf,
    Image,
    Text,
    /// Any other bytes, and a label that this client does not know.
    Other,
}

impl FileKind {
    pub fn parse(text: &str) -> FileKind {
        match text {
            "pdf" => FileKind::Pdf,
            "image" => FileKind::Image,
            "text" => FileKind::Text,
            _ => FileKind::Other,
        }
    }

    /// One word for a chip or a row.
    pub fn label(self) -> &'static str {
        match self {
            FileKind::Pdf => "PDF",
            FileKind::Image => "Image",
            FileKind::Text => "Text",
            FileKind::Other => "File",
        }
    }
}

/// One file of a session's store, or a staged file, as the lobby lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct FileEntry {
    /// `f1`, `f2`, … in a session; `s1`, `s2`, … when staged.
    #[serde(deserialize_with = "lenient")]
    pub id: String,
    /// The name as the operator gave it.
    #[serde(deserialize_with = "lenient")]
    pub name: String,
    #[serde(deserialize_with = "lenient")]
    pub bytes: u64,
    /// `pdf`, `image`, `text` or `other`. `FileEntry::kind` reads it.
    #[serde(rename = "kind", deserialize_with = "lenient")]
    pub kind_text: String,
    #[serde(deserialize_with = "lenient")]
    pub sha256: String,
    /// UTC, ISO seconds.
    #[serde(deserialize_with = "lenient")]
    pub when: String,
}

impl FileEntry {
    pub fn kind(&self) -> FileKind {
        FileKind::parse(&self.kind_text)
    }
}

/// The three limits of the lobby's config: files of a session, their bytes together, the bytes
/// of one file. The staging area has the same three.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileLimits {
    pub max_files: u64,
    pub max_bytes: u64,
    pub file_max_bytes: u64,
}

/// `GET /files?task=`: the files that are not removed, oldest first, their bytes together, and
/// the limits. With no task, an empty list and the limits.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct FileIndex {
    #[serde(deserialize_with = "lenient")]
    pub files: Vec<FileEntry>,
    #[serde(deserialize_with = "lenient")]
    pub bytes: u64,
    #[serde(deserialize_with = "lenient")]
    pub max_files: u64,
    #[serde(deserialize_with = "lenient")]
    pub max_bytes: u64,
    #[serde(deserialize_with = "lenient")]
    pub file_max_bytes: u64,
}

impl FileIndex {
    /// The limits, when the answer names all three; `None` when one is absent or zero.
    pub fn limits(&self) -> Option<FileLimits> {
        let limits = FileLimits {
            max_files: self.max_files,
            max_bytes: self.max_bytes,
            file_max_bytes: self.file_max_bytes,
        };
        (limits.max_files > 0 && limits.max_bytes > 0 && limits.file_max_bytes > 0)
            .then_some(limits)
    }

    /// The listed file with this id.
    pub fn file(&self, id: &str) -> Option<&FileEntry> {
        self.files.iter().find(|f| f.id == id)
    }
}

/// `POST /files`'s `200`: the file as the lobby keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Uploaded {
    #[serde(deserialize_with = "lenient_object")]
    pub file: Option<FileEntry>,
}

/// One of the operator's thoughts.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Thought {
    #[serde(deserialize_with = "lenient")]
    pub text: String,
    #[serde(deserialize_with = "lenient")]
    pub created: String,
    #[serde(deserialize_with = "lenient")]
    pub actor: String,
    #[serde(deserialize_with = "lenient")]
    pub request_id: Option<String>,
    /// The ids of the files that the thought names; empty when it names none, and on a record
    /// from before files.
    #[serde(deserialize_with = "lenient")]
    pub files: Vec<String>,
}

#[cfg(test)]
#[path = "models_files_tests.rs"]
mod tests;
