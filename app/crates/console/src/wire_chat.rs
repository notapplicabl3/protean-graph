//! The chat routes on the wire (`~/protean/docs/console-api.md` § Chat): `POST /chat`, plain or
//! with `"stream": true` (the capability `chat_stream`), read line by line with the reader that
//! `/stream` uses; `GET /chat`; and with the capability `chat_threads` `GET /chat/threads` and
//! `POST /chat/thread/meta`. A call names its conversation by its `ChatKey`: the session as
//! `task`, a question chat's chat as `about` (the capability `chat_about`), and the thread as
//! `thread` unless it is the session's `main`. A refusal before the call
//! is a plain JSON answer with its status. Once a streamed call starts, the lobby answers `200`
//! NDJSON: `delta` lines, then one `done` or `failed` line, and the connection closes. Each call
//! spends: only the operator's press calls it.

use super::{
    BrainError, CHAT_TIMEOUT, LobbyClient, MetaChange, REQUEST_TIMEOUT, StreamLines, object,
    query_value, refused, transport,
};
use crate::chat_key::{ChatHome, ChatKey};
use crate::models::chat::{ChatAnswer, ChatLine, ChatLog, ThreadIndex, ThreadMeta};
use serde_json::{Value, json};
use std::fmt;
use std::io::BufReader;

/// The lines of one streamed answer, as they arrive. A blank line is skipped; after the last
/// line, or an error, the iterator ends.
pub struct ChatStream {
    lines: Option<StreamLines>,
    /// A lobby that answered the stream with one plain JSON body: its answer, as one last line.
    whole: Option<ChatAnswer>,
}

impl fmt::Debug for ChatStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChatStream")
            .field("open", &self.lines.is_some())
            .finish()
    }
}

impl Iterator for ChatStream {
    type Item = Result<ChatLine, BrainError>;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(answer) = self.whole.take() {
            self.lines = None;
            return Some(Ok(ChatLine::Done(answer)));
        }
        let lines = self.lines.as_mut()?;
        loop {
            match lines.next_line() {
                Ok(Some(bytes)) => {
                    let text = String::from_utf8_lossy(&bytes);
                    let text = text.trim();
                    if text.is_empty() {
                        continue;
                    }
                    let line = ChatLine::decode(text);
                    if line.is_last() {
                        self.lines = None;
                    }
                    return Some(Ok(line));
                }
                Ok(None) => {
                    self.lines = None;
                    return None;
                }
                Err(error) => {
                    self.lines = None;
                    return Some(Err(error));
                }
            }
        }
    }
}

/// The body of a chat call: the keys of the home (`task` for a session, `about` for a question
/// chat), and `thread` unless it is a session's `main`.
fn chat_body(key: &ChatKey, text: &str) -> Value {
    let mut body = json!({ "text": text });
    for (name, value) in key.home.wire() {
        body[name] = json!(value);
    }
    if let Some(thread) = key.wire_thread() {
        body["thread"] = json!(thread);
    }
    body
}

/// The query that names a home: `task=` for a session, `about=` for a question chat.
fn home_query(home: &ChatHome) -> Vec<String> {
    let wire = home.wire().into_iter();
    wire.map(|(name, value)| format!("{name}={}", query_value(&value)))
        .collect()
}

/// The query of a chat read: the home's, and `&thread=` unless it is a session's `main`.
fn chat_query(key: &ChatKey) -> String {
    let mut parts = home_query(&key.home);
    if let Some(thread) = key.wire_thread() {
        parts.push(format!("thread={}", query_value(thread)));
    }
    parts.join("&")
}

impl LobbyClient {
    /// `POST /chat` in the session's `main`: one question to its chat seat (the capability
    /// `chat`), live or ended. Each call spends: only the operator's press calls it. It waits up
    /// to 270 s.
    pub fn chat(&self, task: &str, text: &str) -> Result<ChatAnswer, BrainError> {
        self.chat_with(&ChatKey::main(task), text, &[])
    }

    /// `POST /chat` in one conversation, with the ids of the session's files that the question
    /// names. The body has `files` only when the list is not empty.
    pub fn chat_with(
        &self,
        key: &ChatKey,
        text: &str,
        files: &[String],
    ) -> Result<ChatAnswer, BrainError> {
        let mut body = chat_body(key, text);
        if !files.is_empty() {
            body["files"] = json!(files);
        }
        object(self.http.post_json("/chat", &body, CHAT_TIMEOUT)?)
    }

    /// `GET /chat?task=&thread=`: one conversation, the last 200 turns, oldest first.
    pub fn fetch_chat(&self, key: &ChatKey) -> Result<ChatLog, BrainError> {
        object(
            self.http
                .get_json(&format!("/chat?{}", chat_query(key)), REQUEST_TIMEOUT)?,
        )
    }

    /// `GET /chat/threads?task=` (the capability `chat_threads`): each thread of the session that
    /// has a turn, the last activity first. With no session, the chat home's; with `about=`, the
    /// question chats of one chat (the capability `chat_about`).
    pub fn fetch_threads(&self, home: &ChatHome) -> Result<ThreadIndex, BrainError> {
        let query = home_query(home).join("&");
        let path = if query.is_empty() {
            "/chat/threads".to_string()
        } else {
            format!("/chat/threads?{query}")
        };
        object(self.http.get_json(&path, REQUEST_TIMEOUT)?)
    }

    /// `POST /chat/thread/meta` (the capability `chat_threads`): the keys that change, and the
    /// four values after the write. A `4xx` or a `5xx` is the lobby's own words.
    pub fn set_thread_meta(
        &self,
        key: &ChatKey,
        change: &MetaChange,
    ) -> Result<ThreadMeta, BrainError> {
        let mut body = change.body("");
        if let Some(fields) = body.as_object_mut() {
            fields.remove("task");
        }
        for (name, value) in key.home.wire() {
            body[name] = json!(value);
        }
        body["thread"] = json!(key.thread.as_str());
        let answer: Value = self
            .http
            .post_json("/chat/thread/meta", &body, REQUEST_TIMEOUT)?;
        match answer.get("meta") {
            Some(meta @ Value::Object(_)) => serde_json::from_value(meta.clone())
                .map_err(|e| BrainError::Malformed(e.to_string())),
            _ => Err(BrainError::Malformed("a 200 without meta".to_string())),
        }
    }

    /// `POST /chat` with `"stream": true`: one question to the conversation's chat seat, its
    /// reply line by line. The body has `files` only when the list is not empty. A `4xx` or a
    /// `5xx` before the call is its `Err`, in the lobby's own words. The whole answer waits up to
    /// 270 s: the seat's wall is 240 s.
    pub fn chat_stream(
        &self,
        key: &ChatKey,
        text: &str,
        files: &[String],
    ) -> Result<ChatStream, BrainError> {
        let mut body = chat_body(key, text);
        body["stream"] = json!(true);
        if !files.is_empty() {
            body["files"] = json!(files);
        }
        let bytes = serde_json::to_vec(&body).map_err(|e| BrainError::Malformed(e.to_string()))?;
        let request = self
            .http
            .agent
            .post(self.http.url("/chat"))
            .header("Authorization", self.http.token.bearer())
            .header("Content-Type", "application/json");
        let response = request
            .config()
            .timeout_global(Some(CHAT_TIMEOUT))
            .build()
            .send(&bytes[..])
            .map_err(transport)?;
        let status = response.status().as_u16();
        let ndjson = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("ndjson"));
        if status != 200 || !ndjson {
            let body = response
                .into_body()
                .into_with_config()
                .limit(65536)
                .read_to_vec()
                .map_err(transport)?;
            if status != 200 {
                return Err(refused(status, &body));
            }
            // A `200` that is not a stream: the plain call's body, as one last line.
            let answer = serde_json::from_slice::<serde_json::Value>(&body)
                .ok()
                .filter(serde_json::Value::is_object)
                .and_then(|v| serde_json::from_value(v).ok())
                .ok_or_else(|| BrainError::Malformed("a 200 that is not a stream".to_string()))?;
            return Ok(ChatStream {
                lines: None,
                whole: Some(answer),
            });
        }
        Ok(ChatStream {
            lines: Some(StreamLines {
                reader: BufReader::new(Box::new(response.into_body().into_reader())),
                done: false,
            }),
            whole: None,
        })
    }
}

#[cfg(test)]
#[path = "wire_chat_tests.rs"]
mod tests;
