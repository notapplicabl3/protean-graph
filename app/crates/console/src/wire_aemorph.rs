//! The aemorph routes on the wire (`~/protean/docs/console-api.md` § Aemorphs, the capability
//! `aemorphs`): `GET /aemorphs`, `GET /aemorph?id=`, `POST /aemorphs` and `POST /aemorph/meta`.
//! With `aemorph_keeper`: `GET /aemorph/log`, `POST /aemorph/text` and `POST /aemorph/restore`;
//! with `aemorph_from`, `from` on `POST /aemorphs`; with `aemorph_steer`, `POST /aemorph/steer`.
//! A chat of an aemorph uses the chat routes
//! and the `/files` routes with `aemorph` and `thread` (`wire_chat.rs`, `ChatHome::wire` and
//! `FileStore::wire`). No route deletes an aemorph.

use super::{BrainError, LobbyClient, REQUEST_TIMEOUT, object, query_value};
use crate::models::aemorph::{Aemorph, AemorphEntry, AemorphIndex, AemorphMeta, AemorphText};
use serde_json::{Map, Value, json};

/// What a meta write of an aemorph sends (`POST /aemorph/meta`): only the keys that change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AemorphChange {
    pub name: Option<String>,
    pub pinned: Option<bool>,
    pub archived: Option<bool>,
}

impl AemorphChange {
    /// The body: the aemorph's `id`, then each key that changes.
    pub fn body(&self, id: &str) -> Value {
        let mut body = Map::new();
        body.insert("id".into(), json!(id));
        if let Some(name) = &self.name {
            body.insert("name".into(), json!(name));
        }
        if let Some(pinned) = self.pinned {
            body.insert("pinned".into(), json!(pinned));
        }
        if let Some(archived) = self.archived {
            body.insert("archived".into(), json!(archived));
        }
        Value::Object(body)
    }
}

impl LobbyClient {
    /// `GET /aemorphs`: each aemorph, the last activity first.
    pub fn aemorphs(&self) -> Result<AemorphIndex, BrainError> {
        object(self.http.get_json("/aemorphs", REQUEST_TIMEOUT)?)
    }

    /// `GET /aemorph?id=`: one aemorph with its two texts and their bounds.
    pub fn aemorph(&self, id: &str) -> Result<Aemorph, BrainError> {
        let path = format!("/aemorph?id={}", query_value(id));
        object(self.http.get_json(&path, REQUEST_TIMEOUT)?)
    }

    /// `POST /aemorphs`, `{"name", "about"}`: makes one aemorph, and gives it as `GET /aemorph`
    /// does. Only the operator's press calls it.
    pub fn create_aemorph(&self, name: &str, about: &str) -> Result<Aemorph, BrainError> {
        let body = json!({ "name": name, "about": about });
        object(self.http.post_json("/aemorphs", &body, REQUEST_TIMEOUT)?)
    }

    /// `POST /aemorphs`, `{"name", "about", "from"}` (capability `aemorph_from`): makes one
    /// aemorph, and the chat `from` of the chat home moves into it. The answer is the aemorph as
    /// `GET /aemorph` gives it, with `moved`. A move that did not count is a `500` in the lobby's
    /// words. Only the operator's press calls it.
    pub fn create_aemorph_from(
        &self,
        name: &str,
        about: &str,
        from: &str,
    ) -> Result<Aemorph, BrainError> {
        let body = json!({ "name": name, "about": about, "from": from });
        object(self.http.post_json("/aemorphs", &body, REQUEST_TIMEOUT)?)
    }

    /// `GET /aemorph/log?id=&entry=`: entry `entry` of the log whole, with its texts of before
    /// and of after.
    pub fn aemorph_entry(&self, id: &str, entry: i64) -> Result<AemorphEntry, BrainError> {
        let path = format!("/aemorph/log?id={}&entry={entry}", query_value(id));
        let answer: Value = self.http.get_json(&path, REQUEST_TIMEOUT)?;
        match answer.get("entry") {
            Some(entry @ Value::Object(_)) => serde_json::from_value(entry.clone())
                .map_err(|e| BrainError::Malformed(e.to_string())),
            _ => Err(BrainError::Malformed("a 200 without entry".to_string())),
        }
    }

    /// `POST /aemorph/text`, `{"id", "text", "value"}`: the operator's edit of one text. The
    /// answer is the aemorph as `GET /aemorph` gives it.
    pub fn set_aemorph_text(
        &self,
        id: &str,
        text: AemorphText,
        value: &str,
    ) -> Result<Aemorph, BrainError> {
        let body = json!({ "id": id, "text": text.wire(), "value": value });
        object(
            self.http
                .post_json("/aemorph/text", &body, REQUEST_TIMEOUT)?,
        )
    }

    /// `POST /aemorph/restore`, `{"id", "entry", "text"}`: the text of before entry `entry` goes
    /// back, as a new entry. The answer is the aemorph as `GET /aemorph` gives it.
    pub fn restore_aemorph_text(
        &self,
        id: &str,
        entry: i64,
        text: AemorphText,
    ) -> Result<Aemorph, BrainError> {
        let body = json!({ "id": id, "entry": entry, "text": text.wire() });
        object(
            self.http
                .post_json("/aemorph/restore", &body, REQUEST_TIMEOUT)?,
        )
    }

    /// `POST /aemorph/steer`, `{"id", "text"}` (capability `aemorph_steer`): the operator's words
    /// start one keeper call in the background, which rewrites the instructions from them. The
    /// answer is the aemorph as `GET /aemorph` gives it, with `state` `updating`. It spends: only
    /// the operator's press calls it.
    pub fn steer_aemorph(&self, id: &str, text: &str) -> Result<Aemorph, BrainError> {
        let body = json!({ "id": id, "text": text });
        object(
            self.http
                .post_json("/aemorph/steer", &body, REQUEST_TIMEOUT)?,
        )
    }

    /// `POST /aemorph/meta`: the keys that change, and the three values after the write. A `4xx`
    /// or a `5xx` is the lobby's own words.
    pub fn set_aemorph_meta(
        &self,
        id: &str,
        change: &AemorphChange,
    ) -> Result<AemorphMeta, BrainError> {
        let answer: Value =
            self.http
                .post_json("/aemorph/meta", &change.body(id), REQUEST_TIMEOUT)?;
        match answer.get("meta") {
            Some(meta @ Value::Object(_)) => serde_json::from_value(meta.clone())
                .map_err(|e| BrainError::Malformed(e.to_string())),
            _ => Err(BrainError::Malformed("a 200 without meta".to_string())),
        }
    }
}

#[cfg(test)]
#[path = "wire_aemorph_tests.rs"]
mod tests;
