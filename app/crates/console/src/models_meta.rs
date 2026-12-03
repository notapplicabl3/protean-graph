//! A session's title, pin and archive mark on the wire (`~/protean/docs/console-api.md` § The
//! lobby, `POST /session/meta`, the capability `meta`): the three values that the lobby answers
//! after a write. Read leniently, as `models.rs` reads the others: a field that is absent, null
//! or of another type reads as its default. The three keys of a `/sessions` summary are on
//! `SessionSummary`.

use super::lenient;
use serde::Deserialize;

/// `POST /session/meta`'s `200`: the `meta` object, the three values after the write.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct SessionMeta {
    /// The title; `None` with none.
    #[serde(deserialize_with = "lenient")]
    pub title: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub pinned: bool,
    #[serde(deserialize_with = "lenient")]
    pub archived: bool,
}

#[cfg(test)]
#[path = "models_meta_tests.rs"]
mod tests;
