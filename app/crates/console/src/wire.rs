//! The wire: the session console and the lobby, over blocking `ureq`. Every request goes to
//! `127.0.0.1` and the port its file names, with the token in the `Authorization` header and
//! nowhere else. No type here prints the token, and no error carries it.

use crate::brain::{ConsoleEndpoint, EndpointError, LOOPBACK, LobbyEndpoint, Token};
use crate::chat_key::FileStore;
use crate::controls::Cleared;
use crate::models::files::Uploaded;
use crate::models::meta::SessionMeta;
use crate::models::{
    Event, FileEntry, FileIndex, HistoryCursor, HistoryPage, HistorySource, Landed, Launched,
    MemoryIndex, Mode, ProjectIndex, SessionIndex, Snapshot,
};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use std::fmt;
use std::io::{BufRead, BufReader};
use std::time::Duration;

/// The chat routes: `LobbyClient::chat_with`, `chat_stream` and its lines, `fetch_chat`, and the
/// routes of the threads.
#[path = "wire_chat.rs"]
mod chat;
pub use chat::ChatStream;

/// The aemorph routes: `GET /aemorphs`, `GET /aemorph`, `POST /aemorphs`, `POST /aemorph/meta`.
#[path = "wire_aemorph.rs"]
mod aemorph;
pub use aemorph::AemorphChange;

/// The longest a read or an operation waits for its whole answer.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// The longest a start or a resume waits: the lobby waits up to 15 s for the brain first.
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(30);
/// The longest a chat waits for its answer: the seat's wall time is 240 s in the brain's
/// tracked `config.json` (`chat_wall_seconds`), and the lobby answers after it.
const CHAT_TIMEOUT: Duration = Duration::from_secs(270);
/// The longest an upload or a file's bytes wait: a file is 24 MiB at most, on the loopback.
const FILE_TIMEOUT: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// The largest answer read whole.
const RESPONSE_LIMIT: u64 = 32 * 1024 * 1024;
/// The longest stream line kept.
const LINE_LIMIT: usize = 16 * 1024 * 1024;

/// A failure on the wire. No variant carries the token or a request's bytes.
#[derive(Clone, Debug, PartialEq)]
pub enum BrainError {
    /// The brain answered with a `4xx` or a `5xx`: its status and its own `error` text.
    Refused { status: u16, error: String },
    /// No answer: the connection failed, closed or timed out. Never an answer.
    Transport(String),
    /// A `200` whose body is not the contract's object.
    Malformed(String),
    /// The endpoint file could not be used, so no request was formed.
    Endpoint(EndpointError),
}

impl fmt::Display for BrainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BrainError::Refused { status, error } => write!(f, "{status}: {error}"),
            BrainError::Transport(why) => write!(f, "no answer: {why}"),
            BrainError::Malformed(why) => write!(f, "the answer is not the contract's: {why}"),
            BrainError::Endpoint(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for BrainError {}

impl From<EndpointError> for BrainError {
    fn from(error: EndpointError) -> BrainError {
        BrainError::Endpoint(error)
    }
}

/// One port with one token: the shared half of the two clients.
#[derive(Clone)]
struct Http {
    port: u16,
    token: Token,
    agent: ureq::Agent,
}

impl fmt::Debug for Http {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Http")
            .field("port", &self.port)
            .field("token", &self.token)
            .finish()
    }
}

impl Http {
    fn new(port: u16, token: Token) -> Http {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .proxy(None)
            .max_redirects(0)
            .max_idle_connections(0)
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .user_agent("protean-rune")
            .build();
        Http {
            port,
            token,
            agent: config.into(),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://{LOOPBACK}:{}{path}", self.port)
    }

    fn get(&self, path: &str, timeout: Duration) -> Result<(u16, Vec<u8>), BrainError> {
        let request = self
            .agent
            .get(self.url(path))
            .header("Authorization", self.token.bearer());
        let response = request
            .config()
            .timeout_global(Some(timeout))
            .build()
            .call()
            .map_err(transport)?;
        read_whole(response)
    }

    fn post(
        &self,
        path: &str,
        body: &Value,
        timeout: Duration,
    ) -> Result<(u16, Vec<u8>), BrainError> {
        let bytes = serde_json::to_vec(body).map_err(|e| BrainError::Malformed(e.to_string()))?;
        let request = self
            .agent
            .post(self.url(path))
            .header("Authorization", self.token.bearer())
            .header("Content-Type", "application/json");
        let response = request
            .config()
            .timeout_global(Some(timeout))
            .build()
            .send(&bytes[..])
            .map_err(transport)?;
        read_whole(response)
    }

    /// A `POST` whose body is `bytes` as they are. The body is a slice, so its `Content-Length`
    /// goes with it.
    fn post_bytes(
        &self,
        path: &str,
        bytes: &[u8],
        timeout: Duration,
    ) -> Result<(u16, Vec<u8>), BrainError> {
        let request = self
            .agent
            .post(self.url(path))
            .header("Authorization", self.token.bearer())
            .header("Content-Type", "application/octet-stream");
        let response = request
            .config()
            .timeout_global(Some(timeout))
            .build()
            .send(bytes)
            .map_err(transport)?;
        read_whole(response)
    }

    /// A `GET` whose `200` body is one JSON object of type `T`.
    fn get_json<T: DeserializeOwned>(
        &self,
        path: &str,
        timeout: Duration,
    ) -> Result<T, BrainError> {
        let (status, body) = self.get(path, timeout)?;
        decode(status, &body)
    }

    fn post_json<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &Value,
        timeout: Duration,
    ) -> Result<T, BrainError> {
        let (status, answer) = self.post(path, body, timeout)?;
        decode(status, &answer)
    }

    /// A `GET` whose `200` body is the bytes as sent.
    fn get_bytes(&self, path: &str, timeout: Duration) -> Result<Vec<u8>, BrainError> {
        match self.get(path, timeout)? {
            (200, body) => Ok(body),
            (status, body) => Err(refused(status, &body)),
        }
    }
}

fn transport(error: ureq::Error) -> BrainError {
    BrainError::Transport(error.to_string())
}

fn read_whole(response: ureq::http::Response<ureq::Body>) -> Result<(u16, Vec<u8>), BrainError> {
    let status = response.status().as_u16();
    let body = response
        .into_body()
        .into_with_config()
        .limit(RESPONSE_LIMIT)
        .read_to_vec()
        .map_err(transport)?;
    Ok((status, body))
}

fn decode<T: DeserializeOwned>(status: u16, body: &[u8]) -> Result<T, BrainError> {
    if status != 200 {
        return Err(refused(status, body));
    }
    serde_json::from_slice(body).map_err(|e| BrainError::Malformed(e.to_string()))
}

/// The brain's `error` text, verbatim; the start of the raw body when it carries none.
fn refused(status: u16, body: &[u8]) -> BrainError {
    let from_json = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string));
    let error = from_json.unwrap_or_else(|| {
        let text = String::from_utf8_lossy(&body[..body.len().min(512)])
            .trim()
            .to_string();
        if text.is_empty() {
            format!("HTTP {status}")
        } else {
            text
        }
    });
    BrainError::Refused { status, error }
}

/// RFC 3986's unreserved characters pass; every other byte is percent-encoded, so a value can
/// never split the query.
fn query_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The query of a file store: `task=` for a session's, with no `thread` (a session's threads
/// share its files); `thread=` with no `task` for a thread of the chat home; `aemorph=` and
/// `thread=` for a chat of an aemorph; `aemorph=` alone for the documents of an aemorph.
fn store_query(store: &FileStore) -> String {
    let keys = store.wire().into_iter();
    let parts: Vec<String> = keys
        .map(|(name, value)| format!("{name}={}", query_value(&value)))
        .collect();
    parts.join("&")
}

/// `source=…`, then the cursor and the limit, as `/history` takes them.
fn history_query(source: HistorySource, cursor: HistoryCursor, limit: Option<u16>) -> String {
    let mut query = format!("source={}", source.as_str());
    match cursor {
        HistoryCursor::Newest => {}
        HistoryCursor::Before(offset) => query.push_str(&format!("&before={offset}")),
        HistoryCursor::After(offset) => query.push_str(&format!("&after={offset}")),
    }
    if let Some(limit) = limit {
        query.push_str(&format!("&limit={limit}"));
    }
    query
}

/// `/file?…branch=&path=`: the two values percent-encoded, so a path never splits the query.
fn file_query(branch: &str, path: &str) -> String {
    format!("branch={}&path={}", query_value(branch), query_value(path))
}

/// One session's console.
#[derive(Clone)]
pub struct ConsoleClient {
    endpoint: ConsoleEndpoint,
    http: Http,
}

impl fmt::Debug for ConsoleClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConsoleClient")
            .field("endpoint", &self.endpoint)
            .finish()
    }
}

impl ConsoleClient {
    pub fn new(endpoint: ConsoleEndpoint) -> ConsoleClient {
        let http = Http::new(endpoint.port, endpoint.token.clone());
        ConsoleClient { endpoint, http }
    }

    pub fn endpoint(&self) -> &ConsoleEndpoint {
        &self.endpoint
    }

    /// `GET /snapshot`.
    pub fn snapshot(&self) -> Result<Snapshot, BrainError> {
        self.http.get_json("/snapshot", REQUEST_TIMEOUT)
    }

    /// `GET /stream`: the lines as they arrive. The first line is a snapshot.
    pub fn stream(&self) -> Result<StreamLines, BrainError> {
        let request = self
            .http
            .agent
            .get(self.http.url("/stream"))
            .header("Authorization", self.http.token.bearer());
        let response = request
            .config()
            .timeout_global(None)
            .timeout_recv_response(Some(REQUEST_TIMEOUT))
            .build()
            .call()
            .map_err(transport)?;
        let status = response.status().as_u16();
        if status != 200 {
            let body = response
                .into_body()
                .into_with_config()
                .limit(65536)
                .read_to_vec()
                .unwrap_or_default();
            return Err(refused(status, &body));
        }
        Ok(StreamLines {
            reader: BufReader::new(Box::new(response.into_body().into_reader())),
            done: false,
        })
    }

    /// `GET /file?branch=&path=`: one document of the snapshot's `artifacts`, byte-identical. A
    /// document over the brain's bound is its `413`.
    pub fn file(&self, branch: &str, path: &str) -> Result<Vec<u8>, BrainError> {
        self.http.get_bytes(
            &format!("/file?{}", file_query(branch, path)),
            REQUEST_TIMEOUT,
        )
    }

    /// `GET /history?source=`: one bounded page of the live session's log or transcript (the
    /// capability `history`). `limit` is 1 to 500; `None` takes the brain's default.
    pub fn history(
        &self,
        source: HistorySource,
        cursor: HistoryCursor,
        limit: Option<u16>,
    ) -> Result<HistoryPage, BrainError> {
        self.http.get_json(
            &format!("/history?{}", history_query(source, cursor, limit)),
            REQUEST_TIMEOUT,
        )
    }

    /// Sends one press that passed the control rules. A `200` gives the event the brain logged.
    pub fn send(&self, press: &Cleared) -> Result<Event, BrainError> {
        let answer: Value =
            self.http
                .post_json(&press.press().path(), press.body(), REQUEST_TIMEOUT)?;
        match answer.get("event") {
            Some(Value::Object(_)) => serde_json::from_value(answer["event"].clone())
                .map_err(|e| BrainError::Malformed(e.to_string())),
            _ => Err(BrainError::Malformed("a 200 without an event".to_string())),
        }
    }
}

/// One line of `/stream`.
#[derive(Clone, Debug, PartialEq)]
pub enum StreamLine {
    /// `{"snapshot": {...}}`: the state, whole.
    Snapshot(Box<Snapshot>),
    /// One `log.jsonl` line.
    Log(Event),
    /// One `transcript.jsonl` line, whole.
    Transcript(Value),
    /// A line that is not one of the three, kept as its text.
    Raw(String),
}

impl StreamLine {
    pub fn decode(line: &str) -> StreamLine {
        let Ok(Value::Object(object)) = serde_json::from_str::<Value>(line) else {
            return StreamLine::Raw(line.to_string());
        };
        match (object.get("event"), object.get("snapshot")) {
            (None, Some(Value::Object(_))) => {
                match serde_json::from_value(object["snapshot"].clone()) {
                    Ok(snapshot) => StreamLine::Snapshot(Box::new(snapshot)),
                    Err(_) => StreamLine::Raw(line.to_string()),
                }
            }
            (Some(Value::String(name)), _) if name == "transcript" => {
                StreamLine::Transcript(Value::Object(object))
            }
            (Some(Value::String(_)), _) => match serde_json::from_value(Value::Object(object)) {
                Ok(event) => StreamLine::Log(event),
                Err(_) => StreamLine::Raw(line.to_string()),
            },
            _ => StreamLine::Raw(line.to_string()),
        }
    }
}

/// The open stream: one line at a time, as the body arrives. A blank line is skipped. After an
/// error the iterator ends.
pub struct StreamLines {
    reader: BufReader<Box<dyn std::io::Read + Send>>,
    done: bool,
}

impl fmt::Debug for StreamLines {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamLines")
            .field("done", &self.done)
            .finish()
    }
}

impl StreamLines {
    /// The next line without its newline; `None` at the end of the body.
    fn next_line(&mut self) -> Result<Option<Vec<u8>>, BrainError> {
        let mut line = Vec::new();
        loop {
            let available = self
                .reader
                .fill_buf()
                .map_err(|e| BrainError::Transport(e.to_string()))?;
            if available.is_empty() {
                return Ok((!line.is_empty()).then_some(line));
            }
            if let Some(end) = available.iter().position(|b| *b == b'\n') {
                line.extend_from_slice(&available[..end]);
                self.reader.consume(end + 1);
                return Ok(Some(line));
            }
            let taken = available.len();
            line.extend_from_slice(available);
            self.reader.consume(taken);
            if line.len() > LINE_LIMIT {
                return Err(BrainError::Transport(format!(
                    "a stream line over {LINE_LIMIT} bytes"
                )));
            }
        }
    }
}

impl Iterator for StreamLines {
    type Item = Result<StreamLine, BrainError>;

    fn next(&mut self) -> Option<Self::Item> {
        while !self.done {
            match self.next_line() {
                Ok(Some(bytes)) => {
                    let text = String::from_utf8_lossy(&bytes);
                    let text = text.trim();
                    if !text.is_empty() {
                        return Some(Ok(StreamLine::decode(text)));
                    }
                }
                Ok(None) => self.done = true,
                Err(error) => {
                    self.done = true;
                    return Some(Err(error));
                }
            }
        }
        None
    }
}

/// What a start sends. Every part but `thought` may be left out: the lobby then picks it.
/// `files` are the ids of staged files; the body has `files` only when the list is not empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartRequest {
    pub thought: String,
    pub workspace: Option<String>,
    pub project: Option<String>,
    pub mode: Option<Mode>,
    pub files: Vec<String>,
}

impl StartRequest {
    fn body(&self) -> Value {
        let mut body = Map::new();
        body.insert("thought".into(), json!(self.thought));
        if let Some(workspace) = &self.workspace {
            body.insert("workspace".into(), json!(workspace));
        }
        if let Some(project) = &self.project {
            body.insert("project".into(), json!(project));
        }
        if let Some(mode) = self.mode {
            body.insert("mode".into(), json!(mode.as_str()));
        }
        if !self.files.is_empty() {
            body.insert("files".into(), json!(self.files));
        }
        Value::Object(body)
    }
}

/// What a meta write sends (`POST /session/meta`): only the keys that change. An empty `title`
/// removes the title.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MetaChange {
    pub title: Option<String>,
    pub pinned: Option<bool>,
    pub archived: Option<bool>,
}

impl MetaChange {
    fn body(&self, task: &str) -> Value {
        let mut body = Map::new();
        body.insert("task".into(), json!(task));
        if let Some(title) = &self.title {
            body.insert("title".into(), json!(title));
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

/// The root's lobby.
#[derive(Clone)]
pub struct LobbyClient {
    endpoint: LobbyEndpoint,
    http: Http,
}

impl fmt::Debug for LobbyClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LobbyClient")
            .field("endpoint", &self.endpoint)
            .finish()
    }
}

impl LobbyClient {
    pub fn new(endpoint: LobbyEndpoint) -> LobbyClient {
        let http = Http::new(endpoint.port, endpoint.token.clone());
        LobbyClient { endpoint, http }
    }

    pub fn endpoint(&self) -> &LobbyEndpoint {
        &self.endpoint
    }

    /// `GET /sessions`.
    pub fn sessions(&self) -> Result<SessionIndex, BrainError> {
        self.http.get_json("/sessions", REQUEST_TIMEOUT)
    }

    /// `GET /session?task=`: one session's record, live or not.
    pub fn session(&self, task: &str) -> Result<Snapshot, BrainError> {
        self.http.get_json(
            &format!("/session?task={}", query_value(task)),
            REQUEST_TIMEOUT,
        )
    }

    /// `GET /history?task=&source=`: one bounded page of a session's log or transcript. `limit`
    /// is 1 to 500; `None` takes the lobby's default.
    pub fn history(
        &self,
        task: &str,
        source: HistorySource,
        cursor: HistoryCursor,
        limit: Option<u16>,
    ) -> Result<HistoryPage, BrainError> {
        let path = format!(
            "/history?task={}&{}",
            query_value(task),
            history_query(source, cursor, limit)
        );
        self.http.get_json(&path, REQUEST_TIMEOUT)
    }

    /// `GET /file?task=&branch=&path=`: one document of any session whose record loads.
    pub fn file(&self, task: &str, branch: &str, path: &str) -> Result<Vec<u8>, BrainError> {
        let path = format!(
            "/file?task={}&{}",
            query_value(task),
            file_query(branch, path)
        );
        self.http.get_bytes(&path, REQUEST_TIMEOUT)
    }

    /// `GET /memory?project=`: the brain's memory of the project (the capability `memory`).
    pub fn memory(&self, project: &str) -> Result<MemoryIndex, BrainError> {
        self.http.get_json(
            &format!("/memory?project={}", query_value(project)),
            REQUEST_TIMEOUT,
        )
    }

    /// `GET /projects`: the operator profile's project registry (the capability `projects`).
    pub fn projects(&self) -> Result<ProjectIndex, BrainError> {
        self.http.get_json("/projects", REQUEST_TIMEOUT)
    }

    /// `POST /land`: pushes the session's accepted work into its project's repository as
    /// `protean/<task>` (the capability `land`). Only a confirmed press calls it. A `200` means
    /// the push landed, so it is `Ok` even when its body names no landing (`None`).
    pub fn land(&self, task: &str) -> Result<Option<Landed>, BrainError> {
        let (status, body) = self
            .http
            .post("/land", &json!({ "task": task }), LAUNCH_TIMEOUT)?;
        if status != 200 {
            return Err(refused(status, &body));
        }
        let answer = serde_json::from_slice::<Value>(&body).ok();
        Ok(answer
            .and_then(|mut a| a.get_mut("landed").map(Value::take))
            .filter(Value::is_object)
            .and_then(|landed| serde_json::from_value(landed).ok()))
    }

    /// `POST /start`: a new session seeded with the thought. The operator's press is the go.
    pub fn start(&self, request: &StartRequest) -> Result<Launched, BrainError> {
        self.http
            .post_json("/start", &request.body(), LAUNCH_TIMEOUT)
    }

    /// `POST /resume`: wakes a parked session.
    pub fn resume(&self, task: &str) -> Result<Launched, BrainError> {
        self.http
            .post_json("/resume", &json!({ "task": task }), LAUNCH_TIMEOUT)
    }

    /// `POST /files?task=&name=` (the capability `files`), or `?thread=&name=` for a thread of
    /// the chat home: the bytes as the body, with their `Content-Length`. With no store the lobby
    /// stages the file for the next start.
    pub fn upload(
        &self,
        store: Option<&FileStore>,
        name: &str,
        bytes: &[u8],
    ) -> Result<FileEntry, BrainError> {
        let path = match store {
            Some(store) => format!("/files?{}&name={}", store_query(store), query_value(name)),
            None => format!("/files?name={}", query_value(name)),
        };
        let (status, body) = self.http.post_bytes(&path, bytes, FILE_TIMEOUT)?;
        let uploaded: Uploaded = object(decode(status, &body)?)?;
        uploaded
            .file
            .ok_or_else(|| BrainError::Malformed("a 200 without a file".to_string()))
    }

    /// `GET /files?task=` (or `?thread=`): the store's files and the limits. With no store, an
    /// empty list and the limits, so the limits are known before a session exists.
    pub fn files(&self, store: Option<&FileStore>) -> Result<FileIndex, BrainError> {
        let path = match store {
            Some(store) => format!("/files?{}", store_query(store)),
            None => "/files".to_string(),
        };
        object(self.http.get_json(&path, REQUEST_TIMEOUT)?)
    }

    /// `GET /files/content?task=&id=` (or `?thread=&id=`): one file's bytes, as `/file` sends a
    /// document.
    pub fn file_content(&self, store: &FileStore, id: &str) -> Result<Vec<u8>, BrainError> {
        let path = format!(
            "/files/content?{}&id={}",
            store_query(store),
            query_value(id)
        );
        self.http.get_bytes(&path, FILE_TIMEOUT)
    }

    /// `POST /files/remove`, `{"task", "id"}`, `{"thread", "id"}`, `{"aemorph", "thread",
    /// "id"}` or `{"aemorph", "id"}` for a document of an aemorph: the lobby deletes the file's
    /// bytes. Only a confirmed press, or a draft for its own copy, calls it.
    pub fn remove_file(&self, store: &FileStore, id: &str) -> Result<(), BrainError> {
        let mut body = json!({ "id": id });
        for (name, value) in store.wire() {
            body[name] = json!(value);
        }
        let (status, answer) = self.http.post("/files/remove", &body, REQUEST_TIMEOUT)?;
        if status != 200 {
            return Err(refused(status, &answer));
        }
        Ok(())
    }

    /// `POST /session/meta` (the capability `meta`): the keys that change, and the three values
    /// after the write. A `4xx` or a `5xx` is the lobby's own words.
    pub fn set_meta(&self, task: &str, change: &MetaChange) -> Result<SessionMeta, BrainError> {
        let answer: Value =
            self.http
                .post_json("/session/meta", &change.body(task), REQUEST_TIMEOUT)?;
        match answer.get("meta") {
            Some(meta @ Value::Object(_)) => serde_json::from_value(meta.clone())
                .map_err(|e| BrainError::Malformed(e.to_string())),
            _ => Err(BrainError::Malformed("a 200 without meta".to_string())),
        }
    }
}

/// A `200` body that must be one JSON object: serde would read a list into a struct too.
fn object<T: DeserializeOwned>(answer: Value) -> Result<T, BrainError> {
    if !answer.is_object() {
        return Err(BrainError::Malformed(
            "a 200 that is not an object".to_string(),
        ));
    }
    serde_json::from_value(answer).map_err(|e| BrainError::Malformed(e.to_string()))
}

#[cfg(test)]
#[path = "wire_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "wire_files_tests.rs"]
mod files_tests;

#[cfg(test)]
#[path = "wire_meta_tests.rs"]
mod meta_tests;

#[cfg(test)]
#[path = "wire_home_tests.rs"]
mod home_tests;
