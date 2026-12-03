//! The scenes of the conversation: the thinker's reply under each group of the flow, its earlier
//! replies, the operator's answer to a question as a bubble, and the Chat
//! tab's markdown, its stream, a stream that broke, the action rows and the seat's web search
//! in the waiting row. Each comes from fixtures
//! (`snapshot-replies.json` with its log `stream-replies.ndjson`, the chat transcript) and the
//! library's own events applied in place: no lobby, no brain, no request. As every scene, each
//! sets the phase and its drivers never start.

use super::{
    SCENE_NOW, attach, chat_log, fresh, index_with_live, live, lobby_with, read_chat, serve_chat,
    snapshot,
};
use crate::route::Route;
use crate::state::State;
use console::chat_key::ChatKey;
use console::lobby::{
    CHAT_STREAM_CAPABILITY, CHAT_WEB_CAPABILITY, ChatStreamEvent, LobbyEffect, LobbyEvent,
    LobbyStep, StreamEnd,
};
use console::models::chat::{ToolCall, WEB_SEARCH};
use console::models::{ChatLog, ChatTurn, HistoryEntry, HistoryPage, HistorySource};
use console::record::panel::SidePanelTab;
use console::{Effect, SessionEvent};
use std::time::Instant;

pub(crate) const REPLIES: &str = include_str!("../../console/fixtures/snapshot-replies.json");
pub(crate) const REPLIES_LOG: &str = include_str!("../../console/fixtures/stream-replies.ndjson");

/// A reply with a heading, a list, a code block, a wide table and two links (one that opens,
/// one that stays text): what the Chat tab draws as markdown.
pub const MARKDOWN_REPLY: &str = "## What the record holds\n\nTwo units:\n\n- `u-1` passed\n\
- `u-2` waits on **your** choice\n\n```rust\nfn greet(name: &str) -> String {\n    \
format!(\"Hello, {name}. This workspace greets you, in a line long enough to scroll.\")\n}\n```\n\n\
| unit | status | attempts | integrated | branch | summary |\n|---|---|---|---|---|---|\n\
| u-1 | passed | 1 | yes | task/task-20261018T090000 | Adds a hello.txt that greets a newcomer. |\n\
| u-2 | pending | 0 | no | none | Names the project in the greeting. |\n\n\
See [the brief](https://example.com/protean/brief); a [local note](file:///tmp/notes.md) stays text.";

/// What a reply may hold that the kit must not act on: an image (never loaded: its alt text
/// shows), math (the app draws it in its line), raw HTML (as text).
pub const GUARDED_REPLY: &str = "![x](https://example.com/a.png)\n\nThe cost is $c = n \\cdot p$, \
and raw <b>HTML</b> shows as text.\n\n<div>a block</div>";

/// The fixture's session live, and the log page that places its thought among the moves. The
/// lobby does not list `files` (an attach press belongs to the `attach-` scenes), so the seed's
/// chip names its id, as a chip does before the session's files are read.
pub(crate) fn live_replies(s: &mut State, json: &str) {
    fresh(s);
    let snapshot = snapshot(json);
    s.lobby = lobby_with(index_with_live(&snapshot));
    attach(s, snapshot, &[]);
    s.route = Route::Live;
    place(s);
}

/// The page asks for the newest page of its log, and the fixture's log lands as that page.
fn place(s: &mut State) {
    let Some(task) = s.page_task() else { return };
    s.queued.clear();
    s.ask_history(HistorySource::Log);
    let asked = s.queued.iter().find_map(|e| match e {
        Effect::FetchHistory { ticket, .. } => Some(*ticket),
        _ => None,
    });
    let Some(ticket) = asked else { return };
    let mut offset = 0;
    let lines: Vec<HistoryEntry> = REPLIES_LOG
        .lines()
        .map(|line| {
            let entry = HistoryEntry {
                offset,
                bytes: line.len() as u64 + 1,
                line: serde_json::from_str(line).ok(),
                raw: None,
                omitted: None,
            };
            offset += entry.bytes;
            entry
        })
        .collect();
    s.apply_session(SessionEvent::History {
        ticket,
        source: HistorySource::Log,
        result: Ok(HistoryPage {
            task,
            source: "log".to_string(),
            size: offset,
            from: 0,
            to: offset,
            lines,
            ..HistoryPage::default()
        }),
    });
    s.queued.clear();
}

/// Two groups, each closed with the thinker's reply under it: the first reply has a list and a
/// code block; the last move of the second group is an ask, so its reply ends with the pointer
/// to the current card. The seed's bubble has the chip of its file (`thought.files`).
pub fn flow_replies(s: &mut State) {
    live_replies(s, REPLIES);
}

/// The newest group's work runs: a worker call on `u-2` after the operator's answer. Its steps
/// show, and it has no reply yet; the older group keeps its reply.
pub fn flow_running(s: &mut State) {
    let mut value: serde_json::Value = serde_json::from_str(REPLIES).unwrap_or_default();
    value["questions"][0]["status"] = "answered".into();
    value["questions"][0]["answer"] = "Yes: name the project.".into();
    value["moves"][3]["outcome"] = "answered".into();
    value["thought"]["open"] = serde_json::json!([]);
    if let Some(moves) = value["moves"].as_array_mut() {
        moves.push(serde_json::json!({
            "id": "m5", "kind": "task", "line": "u-2: Names the project in the greeting.",
            "cost_usd": 0.3, "outcome": "u-2 running", "units": ["u-2"],
            "standing": "A task names the project in the greeting."
        }));
    }
    if let Some(units) = value["units"].as_array_mut() {
        units.push(serde_json::json!({
            "id": "u-2", "intent": "Name the project in hello.txt.",
            "summary": "Names the project in the greeting.", "status": "running", "attempts": 1,
            "needs": ["u-1"], "integrated": false, "predicates": []
        }));
    }
    value["tick"] = 5.into();
    value["doing"] = serde_json::json!({
        "call": "c6", "seat": "worker", "unit": "u-2", "attempt": 1, "tick": 5,
        "since": "2026-10-18T09:04:30+00:00"
    });
    live_replies(s, &value.to_string());
}

/// The fixture's record with a short first reply, so that the second group shows whole in the
/// window, and `change` made to it.
fn short_first(change: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut value: serde_json::Value = serde_json::from_str(REPLIES).unwrap_or_default();
    value["moves"][1]["standing"] =
        "The explore drafted the greeting in `notes/hello-draft.md`. A task can write it next."
            .into();
    change(&mut value);
    value.to_string()
}

/// A group of three moves whose reply has two earlier replies: the task, an explore of the README
/// and the ask. The line `Earlier replies (2)` over the reply is closed. The first group has one
/// earlier reply, and its line is closed too.
pub fn flow_earlier(s: &mut State) {
    let record = short_first(|value| {
        value["moves"][3]["id"] = "m5".into();
        if let Some(moves) = value["moves"].as_array_mut() {
            moves.insert(
                3,
                serde_json::json!({
                    "id": "m4", "kind": "explore",
                    "line": "Check whether the README names the project",
                    "cost_usd": 0.3, "outcome": "landed",
                    "brief": "Read the README and say whether it names the project.",
                    "report": "The README names the project in its first line.\nexit_code: 0",
                    "branch": "explore/task-20261018T090000/2", "unverified": true,
                    "standing": "The README names the project **Greeter** in its first line, \
                                 so the greeting can name it too."
                }),
            );
        }
    });
    live_replies(s, &record);
}

/// The same, with the second group's earlier replies open: each one, oldest first, with its
/// move's headline as a label.
pub fn flow_earlier_open(s: &mut State) {
    flow_earlier(s);
    s.toggle_earlier_replies("g1");
}

/// The operator answered the thinker's question. The group that ends with the ask has the
/// question as its reply, the answer follows as the operator's bubble, and the moves after it are
/// the next group, with its own reply: a task that passed, then a rest that left the standing as
/// it was, so that group has no earlier reply. The session waits for a thought.
pub fn flow_answer(s: &mut State) {
    let record = short_first(|value| {
        let standing = "A task named the project in the greeting, and the grader passed **u-2**. \
                        Nothing is open.";
        value["questions"][0]["status"] = "answered".into();
        value["questions"][0]["answer"] = "Yes: name the project, as the README does.".into();
        value["questions"][0]["actor"] = "console".into();
        value["moves"][3]["outcome"] = "answered".into();
        value["thought"]["open"] = serde_json::json!([]);
        value["thought"]["standing"] = standing.into();
        value["awaiting_thought"] = true.into();
        value["tick"] = 6.into();
        if let Some(moves) = value["moves"].as_array_mut() {
            moves.push(serde_json::json!({
                "id": "m5", "kind": "task", "line": "u-2: Names the project in the greeting.",
                "cost_usd": 0.3, "outcome": "u-2 passed", "units": ["u-2"],
                "branch": "task/task-20261018T090000", "standing": standing
            }));
            moves.push(serde_json::json!({
                "id": "m6", "kind": "rest", "line": "The greeting is done.",
                "cost_usd": 0.05, "outcome": "rested", "standing": standing
            }));
        }
        if let Some(units) = value["units"].as_array_mut() {
            units.push(serde_json::json!({
                "id": "u-2", "intent": "Name the project in hello.txt.",
                "summary": "Names the project in the greeting.", "status": "passed",
                "attempts": 1, "needs": ["u-1"], "integrated": true, "predicates": []
            }));
        }
    });
    live_replies(s, &record);
}

/// The Chat tab served with `chat_stream` too, over `log`.
pub(crate) fn chat_over(s: &mut State, log: ChatLog) {
    live(s);
    serve_chat(s);
    let mut index = s.lobby.index().cloned().unwrap_or_default();
    index.capabilities.push(CHAT_STREAM_CAPABILITY.to_string());
    s.lobby.apply(LobbyEvent::Index {
        index,
        now: Instant::now(),
    });
    s.toggle_panel(SidePanelTab::Chat);
    read_chat(s, log);
}

/// The fixture's transcript with its failed call answered: the newest reply has words.
pub(crate) fn answered_log() -> ChatLog {
    let mut log = chat_log();
    if let Some(last) = log.turns.last_mut() {
        last.text = Some(
            "Two items are open: whether the greeting names the project, and the badge count."
                .to_string(),
        );
        last.error = None;
        last.cost_usd = Some(0.05);
    }
    log
}

/// A reply in markdown: a heading, a list, a code block with its header and Copy, a wide table
/// in its own sideways region, a link that opens and one that stays text, an image that never
/// loads, math as its source and raw HTML as text.
pub fn chat_markdown(s: &mut State) {
    let log = ChatLog {
        turns: vec![
            ChatTurn {
                when: "2026-10-18T09:03:10+00:00".to_string(),
                ..ChatTurn::operator("What does the record hold, in a table?")
            },
            ChatTurn {
                when: "2026-10-18T09:03:31+00:00".to_string(),
                who: "seat".to_string(),
                text: Some(MARKDOWN_REPLY.to_string()),
                cost_usd: Some(0.06),
                ..ChatTurn::default()
            },
        ],
        chat_usd: 0.06,
        chat_max_usd: Some(3.0),
        ..Default::default()
    };
    chat_over(s, log);
}

/// A question on its way with `chat_stream`: its press and its streamed request.
pub(crate) fn ask_streamed(s: &mut State, text: &str) -> Option<(ChatKey, console::PressId)> {
    let key = s.chat_key()?;
    let LobbyStep::Sent { id, .. } = s.lobby.chat(&key, text, SCENE_NOW.0 - 3.0) else {
        return None;
    };
    s.lobby_queued.clear();
    Some((key, id))
}

pub(crate) fn delta(s: &mut State, key: &ChatKey, id: console::PressId, text: &str) {
    s.lobby
        .apply(LobbyEvent::ChatStream(ChatStreamEvent::Delta {
            id,
            key: key.clone(),
            text: text.to_string(),
        }));
}

/// A reply that streams: its text so far under the running mark, a code block still arriving as
/// a plain bar, and the composer's Send refused while it streams.
pub fn chat_streaming(s: &mut State) {
    chat_over(s, answered_log());
    let Some((task, id)) = ask_streamed(s, "Which unit failed first, and why?") else {
        return;
    };
    delta(s, &task, id, "**u-2** failed first. Its check ran ");
    delta(
        s,
        &task,
        id,
        "in the grading clone:\n\n```sh\ncargo test -p console\n",
    );
    *s.chat.draft_mut(&task) = rune::TextEdit::new("And the badge?");
}

/// A stream that broke after two deltas: its text stays with the cut words and Try again. The
/// transcript read after it holds only the question, because the call runs on.
pub fn chat_cut(s: &mut State) {
    chat_over(s, answered_log());
    let question = "Which unit failed first, and why?";
    let Some((task, id)) = ask_streamed(s, question) else {
        return;
    };
    delta(s, &task, id, "**u-2** failed first. ");
    delta(s, &task, id, "Its check ran in the grading clone, and");
    let read = s
        .lobby
        .apply(LobbyEvent::ChatStream(ChatStreamEvent::Ended {
            id,
            key: task.clone(),
            end: Ok(StreamEnd::Cut("connection reset by peer".to_string())),
        }));
    let mut log = answered_log();
    log.turns.push(ChatTurn {
        when: "2026-10-18T09:04:57+00:00".to_string(),
        ..ChatTurn::operator(question)
    });
    for effect in read {
        if let LobbyEffect::FetchChat { key, ticket } = effect {
            s.lobby.apply(LobbyEvent::ChatRead {
                key,
                ticket,
                result: Ok(log.clone()),
            });
        }
    }
    s.lobby_queued.clear();
}

/// The action rows: Copy under each reply, Ask again only on the newest reply, Edit only on the
/// newest question.
pub fn chat_actions(s: &mut State) {
    chat_over(s, answered_log());
}

/// The lobby's index lists `chat_web` too: the seat can search the web and read a page.
pub(crate) fn serve_web(s: &mut State) {
    let mut index = s.lobby.index().cloned().unwrap_or_default();
    index.capabilities.push(CHAT_WEB_CAPABILITY.to_string());
    s.lobby.apply(LobbyEvent::Index {
        index,
        now: Instant::now(),
    });
}

/// One `tool` line of the question `id`.
pub(crate) fn tool(s: &mut State, key: &ChatKey, id: console::PressId, call: ToolCall) {
    s.lobby.apply(LobbyEvent::ChatStream(ChatStreamEvent::Tool {
        id,
        key: key.clone(),
        call,
    }));
}

/// A question on its way to a seat that can search the web: the waiting row says what the seat
/// does, `Searching the web: …`, in place of its words.
pub fn chat_web_searching(s: &mut State) {
    chat_over(s, answered_log());
    serve_web(s);
    let question = "What is the newest Rust release, and what changed in it?";
    let Some((key, id)) = ask_streamed(s, question) else {
        return;
    };
    let call = ToolCall {
        name: WEB_SEARCH.to_string(),
        query: Some("newest Rust release changes".to_string()),
        url: None,
    };
    tool(s, &key, id, call);
}
