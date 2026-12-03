//! The conversation driven through `rune::Runtime`: the thinker's reply under each group, the
//! chat's markdown with its code header, its table, its links, an image that never loads, raw
//! HTML as text; the stream with its running mark, the cut words, the action rows and their
//! presses; Home's line by the title rule.

use super::conversation::GUARDED_REPLY;
use super::tests::{click, disabled, find, keys, runtime, settle};
use super::*;
use console::lobby::LobbyEffect;
use console::models::ChatTurn;
use rune::Runtime;

fn has(rt: &Runtime<State>, key: &str) -> bool {
    keys(rt).iter().any(|k| k == key)
}

/// The text of each element inside the element keyed `key`, in order.
fn drawn(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let inside = format!("/{key}/");
    rt.elements()
        .into_iter()
        .filter(|e| e.path.contains(&inside) || e.key.as_deref() == Some(key))
        .filter_map(|e| e.text)
        .collect()
}

fn words(rt: &Runtime<State>, key: &str) -> String {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    e.text.or(e.label).unwrap_or_default()
}

/// The accessible label of the node keyed `key`.
fn label(rt: &Runtime<State>, key: &str) -> String {
    let tree = rt.accessibility_json();
    let node = find(&tree, key).unwrap_or_else(|| panic!("no node keyed {key}"));
    node["name"].as_str().unwrap_or_default().to_string()
}

/// The labels of the code blocks: the nodes of role `code`.
fn code_labels(v: &serde_json::Value, out: &mut Vec<String>) {
    if v["role"] == "code" {
        out.push(v["name"].as_str().unwrap_or_default().to_string());
    }
    for child in v["children"].as_array().into_iter().flatten() {
        code_labels(child, out);
    }
}

fn toasts(rt: &Runtime<State>) -> Vec<String> {
    rt.state
        .toasts
        .items()
        .iter()
        .map(|t| t.title.clone())
        .collect()
}

/// No markdown mark is drawn as text: no heading `#`, no `**`, no fence.
fn no_marks(texts: &[String]) {
    for text in texts {
        assert!(
            !text.starts_with('#') && !text.contains("**") && !text.contains("```"),
            "a mark is drawn: {text:?}"
        );
    }
}

#[test]
fn each_group_has_its_reply_in_markdown_with_its_pointer_and_copy() {
    let mut rt = runtime(flow_replies_scene());
    assert!(has(&rt, "group-row-g0") && has(&rt, "group-row-g1"));
    assert!(!has(&rt, "move-m1"), "each group is closed");
    assert!(has(&rt, "reply-g0") && has(&rt, "reply-g1"));
    assert_eq!(label(&rt, "reply-g0"), "The thinker said");
    let first = drawn(&rt, "reply-g0-text");
    no_marks(&first);
    assert!(
        first
            .iter()
            .any(|t| t == "only the README lives at the root"),
        "{first:?}"
    );
    assert!(has(&rt, "code-language") && has(&rt, "code-copy"));
    assert_eq!(words(&rt, "code-language"), "sh");
    let mut labels = Vec::new();
    code_labels(&rt.accessibility_json(), &mut labels);
    assert_eq!(labels, ["sh code, 1 line"]);
    // The second group's last move asked: its reply ends with the pointer to the current card.
    assert_eq!(
        words(&rt, "reply-pointer"),
        "Open: answer it in the current card."
    );
    // The seed's bubble has the chip of its file.
    assert!(has(&rt, "seed-files") && has(&rt, "seed-file-0"));
    // Copy copies the markdown source, and says so. The lines of the earlier replies (leg r1) put
    // the second reply's Copy under the fold: it comes into view first.
    rt.update(|_, tx| tx.scroll_into_view("reply-g1-copy"));
    settle(&mut rt);
    click(&mut rt, "reply-g1-copy");
    let copied = rt
        .copy_request
        .as_ref()
        .map(|w| w.content().text().to_string());
    assert_eq!(
        copied.as_deref(),
        Some(
            "A task wrote `hello.txt` and the grader passed **u-1**. One choice is open: should \
             the greeting name the project?"
        )
    );
    assert!(toasts(&rt).contains(&"Reply copied".to_string()));
    // The code block's Copy copies the code.
    click(&mut rt, "code-copy");
    let copied = rt
        .copy_request
        .as_ref()
        .map(|w| w.content().text().to_string());
    assert_eq!(
        copied.as_deref().map(str::trim_end),
        Some("echo \"Hello, newcomer. This workspace greets you.\" > hello.txt")
    );
    assert!(toasts(&rt).contains(&"Code copied".to_string()));
}

fn flow_replies_scene() -> fn(&mut State) {
    conversation::flow_replies
}

#[test]
fn a_group_whose_work_runs_shows_its_steps_and_no_reply_yet() {
    let rt = runtime(conversation::flow_running);
    assert!(has(&rt, "group-moves"), "the running group is open");
    assert!(has(&rt, "move-m5"), "its newest step shows");
    // The operator's answer to q1 ends the group of the ask (leg r1): the running group is the
    // part after the answer, `g1-m4`.
    assert!(!has(&rt, "reply-g1-m4"), "no reply while the work runs");
    assert!(has(&rt, "reply-g0"), "the older group keeps its reply");
    // The group of the ask is closed with its reply, and the answer follows it.
    assert!(has(&rt, "reply-g1") && has(&rt, "answer-m4"));
    assert!(!has_in(&rt, "group-g1", "group-moves"));
}

#[test]
fn a_chat_reply_is_markdown_with_its_code_header_its_table_and_its_links() {
    let mut rt = runtime(conversation::chat_markdown);
    let texts = drawn(&rt, "chat-turn-1-text");
    no_marks(&texts);
    assert!(
        texts.iter().any(|t| t == "What the record holds"),
        "{texts:?}"
    );
    assert_eq!(words(&rt, "code-language"), "rust");
    let mut labels = Vec::new();
    code_labels(&rt.accessibility_json(), &mut labels);
    assert_eq!(labels, ["rust code, 3 lines"]);
    assert!(
        texts.iter().any(|t| t == "task/task-20261018T090000"),
        "the table's cells"
    );
    // Only the http link opens, on a press, in the browser.
    let task = rt.state.chat_key().expect("the tab");
    rt.update_if(|s, tx| {
        s.open_link("https://example.com/protean/brief", tx);
        s.open_link("file:///tmp/notes.md", tx);
        s.open_link("javascript:alert(1)", tx);
        true
    });
    settle(&mut rt);
    assert_eq!(
        rt.take_url_requests(),
        ["https://example.com/protean/brief"]
    );
    assert!(has(&rt, "chat-copy-1"));
    assert!(rt.state.lobby.chat_state(&task).is_some());
}

/// A reply with an image, math and raw HTML.
fn chat_guarded(s: &mut State) {
    conversation::chat_markdown(s);
    let log = console::models::ChatLog {
        turns: vec![
            ChatTurn::operator("Show me the screen."),
            ChatTurn {
                who: "seat".to_string(),
                text: Some(GUARDED_REPLY.to_string()),
                ..ChatTurn::default()
            },
        ],
        chat_usd: 0.01,
        chat_max_usd: Some(3.0),
        ..Default::default()
    };
    let effects = s
        .chat_key()
        .map(|t| s.lobby.open_chat(&t))
        .unwrap_or_default();
    s.lobby_queued.extend(effects);
    read_chat(s, log);
}

#[test]
fn an_image_never_loads_and_shows_its_alt_text_and_html_and_math_show_as_text() {
    let mut rt = runtime(chat_guarded);
    let texts = drawn(&rt, "chat-turn-1-text");
    assert!(texts.iter().any(|t| t == "x"), "the alt text: {texts:?}");
    // The kit draws an image with no picture as its glyph and its alt text, one line tall; a
    // picture would be an element with no text. The app gives the kit no picture at all.
    let images: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.role == "image")
        .collect();
    assert_eq!(images.len(), 1, "one image");
    assert_eq!(images[0].label.as_deref(), Some("x"));
    assert!(
        images[0].rect[3] <= 24.0,
        "one line, no picture: {:?}",
        images[0].rect
    );
    let inside = format!("{}/", images[0].path);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.path.starts_with(&inside) && e.text.as_deref() == Some("x")),
        "the alt text is drawn in its place"
    );
    assert!(rt.take_url_requests().is_empty(), "nothing opens or loads");
    let all = texts.join("\n");
    // The app draws the formula in its line (leg C4): its source is out of the text.
    assert!(
        all.contains("The cost is , and raw") && !all.contains("\\cdot"),
        "math in its line: {all}"
    );
    assert!(all.contains("<b>HTML</b>"), "raw HTML as text: {all}");
    assert!(
        all.contains("<div>a block</div>"),
        "an HTML block as text: {all}"
    );
}

#[test]
fn a_streaming_reply_has_its_running_mark_and_send_is_refused() {
    let rt = runtime(conversation::chat_streaming);
    assert!(
        has(&rt, "chat-running"),
        "the running mark on the label line"
    );
    assert!(
        !has(&rt, "chat-waiting"),
        "the waiting row went at the first delta"
    );
    assert!(
        has(&rt, "reply-pending-code"),
        "the code block waits as a bar"
    );
    let texts = drawn(&rt, "chat-turn-9-text");
    no_marks(&texts);
    assert!(
        texts.iter().any(|t| t.starts_with("u-2 failed first.")),
        "{texts:?}"
    );
    assert_eq!(label(&rt, "chat-turn-9"), "The seat is answering");
    assert!(disabled(&rt, "chat-send"), "Send waits for the stream");
    assert!(
        !has(&rt, "chat-turn-9-actions"),
        "no action row while it streams"
    );
}

#[test]
fn a_cut_reply_keeps_its_text_with_the_cut_words_and_try_again() {
    let rt = runtime(conversation::chat_cut);
    assert_eq!(
        words(&rt, "chat-cut"),
        "The reply was cut off: connection reset by peer."
    );
    assert!(has(&rt, "chat-retry") && !disabled(&rt, "chat-retry"));
    let texts = drawn(&rt, "chat-turn-9-text");
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Its check ran in the grading clone, and"))
    );
    assert!(!has(&rt, "chat-running"));
}

#[test]
fn copy_is_on_each_reply_and_ask_again_and_edit_only_on_the_newest() {
    let mut rt = runtime(conversation::chat_actions);
    for index in [1, 3, 5, 7] {
        assert!(
            has(&rt, &format!("chat-copy-{index}")),
            "Copy on reply {index}"
        );
    }
    let count = |rt: &Runtime<State>, key: &str| keys(rt).iter().filter(|k| *k == key).count();
    assert_eq!(count(&rt, "chat-ask-again"), 1);
    assert_eq!(count(&rt, "chat-edit"), 1);
    assert!(
        keys(&rt).iter().any(|k| k == "chat-turn-7-actions")
            && drawn_keys(&rt, "chat-turn-7-actions").contains(&"chat-ask-again".to_string())
    );
    assert!(drawn_keys(&rt, "chat-turn-6").contains(&"chat-edit".to_string()));
    assert_eq!(label(&rt, "chat-ask-again"), "Ask again");
    assert_eq!(label(&rt, "chat-edit"), "Edit");
    assert_eq!(label(&rt, "chat-copy-1"), "Copy");
    // Edit gives the newest question to the composer and sends nothing.
    let task = rt.state.chat_key().expect("the tab");
    click(&mut rt, "chat-edit");
    assert_eq!(rt.state.chat.draft(&task).text, "What is still open?");
    assert!(rt.state.lobby_queued.is_empty(), "Edit sends nothing");
    // Ask again sends the same question once, as a stream.
    click(&mut rt, "chat-ask-again");
    let asked: Vec<&LobbyEffect> = rt
        .state
        .lobby_queued
        .iter()
        .filter(|e| matches!(e, LobbyEffect::ChatStream { .. } | LobbyEffect::Chat { .. }))
        .collect();
    assert!(
        matches!(&asked[..], [LobbyEffect::ChatStream { text, .. }] if text == "What is still open?"),
        "{asked:?}"
    );
    // While it waits, Ask again is not offered: the newest turn is the question.
    assert!(!has(&rt, "chat-ask-again"));
}

#[test]
fn copy_on_a_reply_copies_its_words_as_the_seat_wrote_them() {
    let mut rt = runtime(conversation::chat_actions);
    let task = rt.state.chat_key().expect("the tab");
    let newest = rt
        .state
        .lobby
        .chat_state(&task)
        .and_then(|c| c.turn(7))
        .and_then(|t| t.text);
    click(&mut rt, "chat-copy-7");
    let copied = rt
        .copy_request
        .as_ref()
        .map(|w| w.content().text().to_string());
    assert_eq!(copied, newest, "the seat's words, whole");
    assert!(toasts(&rt).contains(&"Reply copied".to_string()));
    // A press whose reply has no words says that the copy failed.
    rt.update_if(|s, tx| {
        s.copy_reply(None, tx);
        true
    });
    settle(&mut rt);
    assert!(toasts(&rt).contains(&"Reply failed to copy".to_string()));
}

/// The keys inside the element keyed `key`.
fn drawn_keys(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let inside = format!("/{key}/");
    rt.elements()
        .into_iter()
        .filter(|e| e.path.contains(&inside))
        .filter_map(|e| e.key)
        .collect()
}

#[test]
fn homes_current_line_names_the_session_by_its_title() {
    fn home_meta(s: &mut State) {
        sidebar::sidebar_pinned(s);
        s.route = crate::route::Route::Home;
    }
    let rt = runtime(home_meta);
    let line = words(&rt, "current-words");
    assert!(
        line.starts_with("Current session: Hello file in one line · "),
        "the title, not the seed: {line}"
    );
}

/// The Chat tab with a reply that streams and is taller than the transcript, its top in view:
/// the conversation, the question's id and the reply's turn.
fn a_tall_streaming_reply(
    rt: &mut Runtime<State>,
) -> (console::chat_key::ChatKey, console::PressId, usize) {
    use console::lobby::LobbyStep;
    let task = rt.state.chat_key().expect("the tab");
    let asked = task.clone();
    let mut id = None;
    rt.update_if(|s, tx| {
        let (now, _) = s.now();
        if let LobbyStep::Sent { id: sent, .. } = s.lobby.chat(&asked, "Tell me all of it.", now) {
            id = Some(sent);
        }
        s.settle(tx);
        true
    });
    settle(rt);
    let id = id.expect("the question went");
    for _ in 0..12 {
        one_more_delta(rt, &task, id, 3);
    }
    let index = rt
        .state
        .lobby
        .chat_state(&task)
        .and_then(|c| c.streaming())
        .map(|(at, _)| at)
        .expect("the reply streams");
    (task, id, index)
}

/// One more chunk of the streamed reply: `lines` lines of text.
fn one_more_delta(
    rt: &mut Runtime<State>,
    task: &console::chat_key::ChatKey,
    id: console::PressId,
    lines: usize,
) {
    use console::lobby::{ChatStreamEvent, LobbyEvent};
    let line = "Each line of the reply says what the record holds about one more unit. ";
    let key = task.clone();
    rt.update_if(move |s, tx| {
        s.apply_lobby(LobbyEvent::ChatStream(ChatStreamEvent::Delta {
            id,
            key,
            text: line.repeat(lines),
        }));
        s.settle(tx);
        true
    });
    settle(rt);
}

fn rect_of(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .map(|e| e.rect)
        .unwrap_or_else(|| panic!("no element keyed {key}"))
}

#[test]
fn a_reader_who_scrolls_while_a_reply_streams_is_not_moved_back() {
    let mut rt = super::tests::runtime_at(conversation::chat_actions, (720.0, 520.0));
    let (task, id, index) = a_tall_streaming_reply(&mut rt);
    let turn = crate::state::turn_key(index);
    let view = rect_of(&rt, crate::state::TRANSCRIPT);
    let at = (view[0] + view[2] / 2.0, view[1] + view[3] / 2.0);
    // The reader scrolls down a little to read on: the next chunk does not move the view.
    let top = rect_of(&rt, &turn)[1];
    rt.wheel(at.0, at.1, -60.0);
    settle(&mut rt);
    let read_on = rect_of(&rt, &turn)[1];
    assert!(
        read_on < top - 30.0,
        "the wheel moved the view: {top} to {read_on}"
    );
    one_more_delta(&mut rt, &task, id, 1);
    assert_eq!(
        rect_of(&rt, &turn)[1],
        read_on,
        "a chunk does not undo the reader's scroll"
    );
    // The reader scrolls to the end of the text so far: the next chunk does not send the view
    // back to the reply's top.
    rt.wheel(at.0, at.1, -50_000.0);
    settle(&mut rt);
    let at_end = rect_of(&rt, &turn)[1];
    assert!(
        at_end < read_on - 30.0,
        "the wheel reached the end: {read_on} to {at_end}"
    );
    one_more_delta(&mut rt, &task, id, 1);
    assert!(
        rect_of(&rt, &turn)[1] <= at_end + 1.0,
        "a chunk does not send the reader back to the reply's top: {at_end} to {}",
        rect_of(&rt, &turn)[1]
    );
    // The reply lands while the reader is at its end: the view does not go back to its top.
    let line = "Each line of the reply says what the record holds about one more unit. ";
    let key = task.clone();
    rt.update_if(move |s, tx| {
        use console::lobby::{ChatStreamEvent, LobbyEvent, StreamEnd};
        s.apply_lobby(LobbyEvent::ChatStream(ChatStreamEvent::Ended {
            id,
            key,
            end: Ok(StreamEnd::Done(console::models::ChatAnswer {
                reply: line.repeat(38),
                think: None,
                cost_usd: None,
                chat_usd: 0.0,
                chat_max_usd: None,
                title: None,
                tools: Vec::new(),
            })),
        }));
        s.settle(tx);
        true
    });
    settle(&mut rt);
    assert!(
        rect_of(&rt, &turn)[1] < 0.0,
        "the landed reply does not send the reader back to its top: {}",
        rect_of(&rt, &turn)[1]
    );
}

#[test]
fn a_streaming_reply_holds_its_top_in_view_and_never_follows_its_end() {
    use console::lobby::{ChatStreamEvent, LobbyEvent, LobbyStep};
    let mut rt = super::tests::runtime_at(conversation::chat_actions, (720.0, 520.0));
    let task = rt.state.chat_key().expect("the tab");
    let asked = task.clone();
    let mut id = None;
    rt.update_if(|s, tx| {
        let (now, _) = s.now();
        if let LobbyStep::Sent { id: sent, .. } = s.lobby.chat(&asked, "Tell me all of it.", now) {
            id = Some(sent);
        }
        s.settle(tx);
        true
    });
    settle(&mut rt);
    let id = id.expect("the question went");
    let rect = |rt: &Runtime<State>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .map(|e| e.rect)
            .unwrap_or_else(|| panic!("no element keyed {key}"))
    };
    let line = "Each line of the reply says what the record holds about one more unit. ";
    for _ in 0..12 {
        let task = task.clone();
        rt.update_if(move |s, tx| {
            s.apply_lobby(LobbyEvent::ChatStream(ChatStreamEvent::Delta {
                id,
                key: task,
                text: line.repeat(3),
            }));
            s.settle(tx);
            true
        });
        settle(&mut rt);
    }
    let index = rt
        .state
        .lobby
        .chat_state(&task)
        .and_then(|c| c.streaming())
        .map(|(at, _)| at)
        .expect("the reply streams");
    let view = rect(&rt, crate::state::TRANSCRIPT);
    let reply = rect(&rt, &crate::state::turn_key(index));
    assert!(
        reply[3] > view[3],
        "the reply is taller than the transcript"
    );
    assert!(
        reply[1] >= view[1] - 1.0 && reply[1] <= view[1] + crate::theme::S3 + 1.0,
        "the reply's top holds in view: reply {reply:?}, view {view:?}"
    );
    assert!(
        has(&rt, "chat-jump"),
        "its end is below: Jump to latest shows"
    );
    // One more delta: the view does not move.
    let before = rect(&rt, &crate::state::turn_key(index));
    let more = task.clone();
    rt.update_if(move |s, tx| {
        s.apply_lobby(LobbyEvent::ChatStream(ChatStreamEvent::Delta {
            id,
            key: more,
            text: line.to_string(),
        }));
        s.settle(tx);
        true
    });
    settle(&mut rt);
    assert_eq!(
        rect(&rt, &crate::state::turn_key(index))[1],
        before[1],
        "the view does not follow the end"
    );
}

/// The scene's question as the stream knows it: its press and its conversation.
fn asking(rt: &Runtime<State>) -> (console::PressId, console::chat_key::ChatKey) {
    let key = rt.state.chat_key().expect("a chat shows");
    match rt.state.lobby.chat_state(&key).map(|c| c.phase().clone()) {
        Some(console::lobby::ChatPhase::Asking { id, .. }) => (id, key),
        other => panic!("a question waits: {other:?}"),
    }
}

/// One event of the stream, applied as the pump applies it, and the frames after it.
fn stream(rt: &mut Runtime<State>, event: console::lobby::ChatStreamEvent) {
    rt.update_if(move |s, tx| {
        s.apply_lobby(console::lobby::LobbyEvent::ChatStream(event));
        s.settle(tx);
        true
    });
    settle(rt);
}

fn web(name: &str, query: Option<&str>, url: Option<&str>) -> console::models::chat::ToolCall {
    console::models::chat::ToolCall {
        name: name.to_string(),
        query: query.map(str::to_string),
        url: url.map(str::to_string),
    }
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .map(|e| e.rect)
        .unwrap_or_else(|| panic!("no element keyed {key}"))
}

#[test]
fn the_waiting_row_says_what_the_seat_does_and_goes_at_the_first_delta() {
    use console::lobby::ChatStreamEvent;
    let mut rt = runtime(conversation::chat_web_searching);
    let searching = "Searching the web: newest Rust release changes";
    assert!(has(&rt, "chat-waiting"));
    assert_eq!(words(&rt, "chat-waiting-words"), searching);
    assert_eq!(
        label(&rt, "chat-waiting-words"),
        searching,
        "assistive technology reads the status, in the transcript's polite log"
    );
    assert!(disabled(&rt, "chat-send"), "Send waits for the reply");
    // The page read: the row says the last call's words.
    let (id, key) = asking(&rt);
    let call = web("WebFetch", None, Some("https://example.com/"));
    stream(
        &mut rt,
        ChatStreamEvent::Tool {
            id,
            key: key.clone(),
            call,
        },
    );
    assert_eq!(words(&rt, "chat-waiting-words"), "Reading example.com");
    assert_eq!(label(&rt, "chat-waiting-words"), "Reading example.com");
    // The seconds pass: the words keep their name, and the time is hidden from assistive
    // technology, so the log announces nothing more than the new status.
    rt.state.pinned = Some((SCENE_NOW.0 + 20.0, 0));
    rt.update_if(|_, _| true);
    settle(&mut rt);
    assert_eq!(words(&rt, "chat-waiting-time"), " · 23 s");
    assert_eq!(label(&rt, "chat-waiting-words"), "Reading example.com");
    assert!(find(&rt.accessibility_json(), "chat-waiting-time").is_none());
    // The first delta removes the row with its status; the reply streams.
    stream(
        &mut rt,
        ChatStreamEvent::Delta {
            id,
            key: key.clone(),
            text: "Rust 1.91 is the newest release.".to_string(),
        },
    );
    assert!(!has(&rt, "chat-waiting") && !has(&rt, "chat-waiting-words"));
    assert!(has(&rt, "chat-running"));
    // A restart and a tool line: the row shows again with the status.
    stream(
        &mut rt,
        ChatStreamEvent::Restart {
            id,
            key: key.clone(),
        },
    );
    let call = web("WebSearch", Some("Rust 1.91 release notes"), None);
    stream(&mut rt, ChatStreamEvent::Tool { id, key, call });
    assert_eq!(
        words(&rt, "chat-waiting-words"),
        "Searching the web: Rust 1.91 release notes"
    );
    assert!(!has(&rt, "chat-running"), "the empty reply's row went");
}

/// The Chat tab over a lobby that streams and does not list `chat_web`, and a tool line.
fn chat_web_unserved(s: &mut State) {
    conversation::chat_over(s, conversation::answered_log());
    if let Some((key, id)) = conversation::ask_streamed(s, "What is the newest Rust release?") {
        conversation::tool(s, &key, id, web("WebSearch", Some("Rust"), None));
    }
}

#[test]
fn a_lobby_without_chat_web_draws_the_wait_of_before() {
    let rt = runtime(chat_web_unserved);
    assert!(!rt.state.lobby.supports(console::lobby::CHAT_WEB_CAPABILITY));
    assert_eq!(words(&rt, "chat-waiting-words"), "The seat is answering");
    assert_eq!(label(&rt, "chat-waiting-words"), "The seat is answering");
}

/// The Chat page of Chat mode over a lobby that lists `chat_web`: a question waits on a search.
fn chat_page_searching(s: &mut State) {
    modes::mode_chat(s);
    conversation::serve_web(s);
    let key = modes::home_key(modes::LECTURE);
    let asked = s
        .lobby
        .chat(&key, "What is the newest Rust release?", SCENE_NOW.0 - 3.0);
    if let console::lobby::LobbyStep::Sent { id, .. } = asked {
        conversation::tool(
            s,
            &key,
            id,
            web("WebSearch", Some("newest Rust release"), None),
        );
    }
    s.lobby_queued.clear();
}

#[test]
fn the_chat_page_shows_the_status_in_the_same_waiting_row() {
    let rt = runtime(chat_page_searching);
    assert_eq!(rt.state.route, crate::route::Route::Chat);
    assert!(has(&rt, "chat-page"));
    assert_eq!(
        rt.state.chat_key(),
        Some(modes::home_key(modes::LECTURE)),
        "the chat of the chat home shows"
    );
    assert!(has(&rt, "chat-waiting"));
    assert_eq!(
        words(&rt, "chat-waiting-words"),
        "Searching the web: newest Rust release"
    );
}

/// The scene with a query that the status cuts and that the panel cuts again.
fn chat_web_long(s: &mut State) {
    conversation::chat_over(s, conversation::answered_log());
    conversation::serve_web(s);
    if let Some((key, id)) = conversation::ask_streamed(s, "What changed in Rust?") {
        let query = "the newest Rust release and each change in the standard library since the \
                     last one";
        conversation::tool(s, &key, id, web("WebSearch", Some(query), None));
    }
}

#[test]
fn a_long_status_is_one_line_inside_its_row() {
    let rt = runtime(chat_web_long);
    let status = "Searching the web: the newest Rust release and each change in the standard…";
    assert_eq!(
        label(&rt, "chat-waiting-words"),
        status,
        "the name keeps it whole"
    );
    let short = runtime(conversation::chat_web_searching);
    let (line, long) = (
        rect(&short, "chat-waiting-words"),
        rect(&rt, "chat-waiting-words"),
    );
    assert_eq!(long[3], line[3], "one line, as tall as a short status");
    let row = rect(&rt, "chat-waiting");
    assert!(
        long[0] + long[2] <= row[0] + row[2] + 0.5,
        "the words end inside the row: words {long:?}, row {row:?}"
    );
    let panel = rect(&rt, "panel-chat");
    assert!(row[0] + row[2] <= panel[0] + panel[2] + 0.5);
}

/// The element keyed `inner` inside the element keyed `outer`.
fn has_in(rt: &Runtime<State>, outer: &str, inner: &str) -> bool {
    let inside = format!("/{outer}/");
    rt.elements()
        .into_iter()
        .any(|e| e.key.as_deref() == Some(inner) && e.path.contains(&inside))
}

/// The accessibility node keyed `inner` inside the node keyed `outer`.
fn node_in(rt: &Runtime<State>, outer: &str, inner: &str) -> serde_json::Value {
    let tree = rt.accessibility_json();
    let outer_node = find(&tree, outer).unwrap_or_else(|| panic!("no node keyed {outer}"));
    find(outer_node, inner)
        .cloned()
        .unwrap_or_else(|| panic!("no node keyed {inner} in {outer}"))
}

fn has_state(node: &serde_json::Value, state: &str) -> bool {
    node["states"]
        .as_array()
        .is_some_and(|s| s.iter().any(|x| x == state))
}

/// The top of the element at `key` (a key, or a path of keys).
fn top(rt: &Runtime<State>, key: &str) -> f32 {
    rt.find(key)
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .1
}

/// Selects the whole of the first text drawn inside `key`, then Command-C: what the copy puts on
/// the clipboard. Empty when the text cannot be selected.
fn copy_all(rt: &mut Runtime<State>, key: &str) -> String {
    let inside = format!("/{key}/");
    let (path, words) = rt
        .elements()
        .into_iter()
        .filter(|e| e.path.contains(&inside))
        .find_map(|e| Some((e.path, e.text?)))
        .unwrap_or_else(|| panic!("no text inside {key}"));
    rt.update(move |_, tx| tx.select_text(path.clone(), 0..words.len()));
    settle(rt);
    rt.copy_request = None;
    rt.key(rune::KeyEvent {
        key: rune::Key::Command('c'),
        mods: rune::Mods {
            cmd: true,
            ..rune::Mods::default()
        },
    });
    settle(rt);
    rt.copy_request
        .as_ref()
        .map(|w| w.content().text().to_string())
        .unwrap_or_default()
}

#[test]
fn the_earlier_replies_line_is_closed_by_default_and_shows_only_with_an_earlier_reply() {
    let rt = runtime(conversation::flow_earlier);
    // One closed line over each reply with earlier replies: a button with the expanded state.
    let line = node_in(&rt, "reply-g1", "reply-earlier");
    assert_eq!(line["name"], "Earlier replies (2)");
    assert_eq!(line["role"], "button");
    assert!(has_state(&line, "collapsed") && !has_state(&line, "expanded"));
    assert_eq!(
        node_in(&rt, "reply-g0", "reply-earlier")["name"],
        "Earlier replies (1)"
    );
    // Closed, the earlier replies' text shows nowhere.
    assert!(!has(&rt, "reply-earlier-list"));
    assert!(!has(&rt, "earlier-m3") && !has(&rt, "earlier-m4"));
    // The line sits over the reply's text.
    assert!(top(&rt, "reply-g1/reply-earlier") < top(&rt, "reply-g1-text"));
    // A reply with no earlier reply has no line: the next group of the answer's scene (its rest
    // left the standing as it was), and a record whose moves keep no standing.
    let answer = runtime(conversation::flow_answer);
    assert!(has(&answer, "reply-g1-m4"));
    assert!(!has_in(&answer, "reply-g1-m4", "reply-earlier"));
    let old = runtime(live);
    assert!(has(&old, "reply-g2") && !has(&old, "reply-earlier"));
    // The scene with the line open shows the same line, open.
    let open = runtime(conversation::flow_earlier_open);
    assert!(has_state(
        &node_in(&open, "reply-g1", "reply-earlier"),
        "expanded"
    ));
    assert!(has_in(&open, "reply-g1", "reply-earlier-list"));
}

#[test]
fn a_press_opens_the_earlier_replies_oldest_first_and_a_second_press_closes_them() {
    let mut rt = runtime(conversation::flow_earlier);
    click(&mut rt, "reply-g1/reply-earlier");
    assert!(has_state(
        &node_in(&rt, "reply-g1", "reply-earlier"),
        "expanded"
    ));
    let list = node_in(&rt, "reply-g1", "reply-earlier-list");
    assert_eq!(list["name"], "Earlier replies");
    // Each earlier reply in order, oldest first, with its move's headline as a label.
    assert!(top(&rt, "earlier-m3") < top(&rt, "earlier-m4"));
    assert!(top(&rt, "earlier-m4") < top(&rt, "reply-g1-text"));
    assert_eq!(words(&rt, "earlier-m3-label"), "u-1 passed");
    assert_eq!(
        words(&rt, "earlier-m4-label"),
        "explore: Read the README and say whether it names the project."
    );
    // Its text in markdown as the reply draws it: no mark is drawn.
    let first = drawn(&rt, "earlier-m3-text");
    no_marks(&first);
    assert!(
        first.concat().contains("and the grader passed u-1."),
        "{first:?}"
    );
    let second = drawn(&rt, "earlier-m4-text");
    no_marks(&second);
    assert!(
        second.concat().contains("names the project Greeter"),
        "{second:?}"
    );
    // Its text is selectable.
    assert!(copy_all(&mut rt, "earlier-m4-text").starts_with("The README names the project"));
    // The other group's line stays closed.
    assert!(!has_in(&rt, "reply-g0", "reply-earlier-list"));
    // A second press closes it.
    click(&mut rt, "reply-g1/reply-earlier");
    assert!(!has(&rt, "reply-earlier-list") && !has(&rt, "earlier-m3"));
    assert!(has_state(
        &node_in(&rt, "reply-g1", "reply-earlier"),
        "collapsed"
    ));
}

#[test]
fn the_earlier_replies_keep_their_state_for_each_group_while_the_app_runs() {
    let mut rt = runtime(conversation::flow_earlier);
    let task = rt.state.page_task().expect("the page's session");
    click(&mut rt, "reply-g0/reply-earlier");
    assert!(has_in(&rt, "reply-g0", "reply-earlier-list"));
    assert!(!has_in(&rt, "reply-g1", "reply-earlier-list"));
    click(&mut rt, "reply-g1/reply-earlier");
    assert!(has_in(&rt, "reply-g0", "reply-earlier-list"));
    assert!(has_in(&rt, "reply-g1", "reply-earlier-list"));
    // A group's own row opens and closes apart from its earlier replies.
    click(&mut rt, "group-row-g1");
    assert!(has(&rt, "move-m4"));
    assert!(has_in(&rt, "reply-g1", "reply-earlier-list"));
    // Home and back: each group keeps its state.
    rt.update(|s, _| s.route = crate::route::Route::Home);
    settle(&mut rt);
    assert!(!has(&rt, "reply-earlier-list"));
    rt.update(|s, _| s.route = crate::route::Route::Live);
    settle(&mut rt);
    assert!(has_in(&rt, "reply-g0", "reply-earlier-list"));
    assert!(has_in(&rt, "reply-g1", "reply-earlier-list"));
    // Closing one leaves the other open.
    click(&mut rt, "reply-g0/reply-earlier");
    assert!(!has_in(&rt, "reply-g0", "reply-earlier-list"));
    assert!(has_in(&rt, "reply-g1", "reply-earlier-list"));
    assert!(!rt.state.page.earlier_replies_open(&task, "g0"));
    assert!(rt.state.page.earlier_replies_open(&task, "g1"));
}

#[test]
fn an_answer_is_a_bubble_of_the_operator_between_the_group_of_the_ask_and_the_next_group() {
    let mut rt = runtime(conversation::flow_answer);
    for key in ["group-row-g0", "group-row-g1", "group-row-g1-m4"] {
        assert!(has(&rt, key), "{key}");
    }
    // In order: the group of the ask with its reply, the answer, the next group with its reply.
    let order = [
        "group-row-g1",
        "reply-g1-text",
        "answer-m4",
        "group-row-g1-m4",
        "reply-g1-m4-text",
    ];
    for pair in order.windows(2) {
        assert!(top(&rt, pair[0]) < top(&rt, pair[1]), "{pair:?}");
    }
    // The first group's reply is the thinker's question in its own words, with no pointer.
    assert!(
        drawn(&rt, "reply-g1-text")
            .concat()
            .ends_with("One choice is open: should the greeting name the project?")
    );
    assert!(!has(&rt, "reply-pointer"));
    // The answer: a bubble at the right in the form of a thought's, with its label.
    assert_eq!(label(&rt, "answer-m4"), "You answered");
    assert_eq!(
        drawn(&rt, "answer-m4-text"),
        ["Yes: name the project, as the README does."]
    );
    let bubble = |key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .map(|e| e.rect)
            .unwrap_or_else(|| panic!("no element keyed {key}"))
    };
    let (answer, thought) = (bubble("answer-m4-text"), bubble("thought-1"));
    assert!(
        (answer[0] + answer[2] - thought[0] - thought[2]).abs() < 0.5,
        "{answer:?} {thought:?}"
    );
    // No press: no action but scroll, and nothing inside it takes a click.
    let node = node_in(&rt, "answer-m4", "answer-m4-text");
    assert_eq!(node["role"], "group");
    let tree = rt.accessibility_json();
    let whole = find(&tree, "answer-m4").expect("the answer");
    assert!(
        !whole.to_string().contains("\"click\""),
        "the answer has no press: {whole}"
    );
    // It is selectable.
    assert_eq!(
        copy_all(&mut rt, "answer-m4-text"),
        "Yes: name the project, as the README does."
    );
    // Each part of the cut group has no tick count; the whole group before the thought keeps it.
    let summary = |group: &str| {
        let inside = format!("/group-row-{group}/");
        rt.elements()
            .into_iter()
            .find(|e| e.path.contains(&inside) && e.key.as_deref() == Some("group-summary"))
            .and_then(|e| e.text)
            .unwrap_or_default()
    };
    assert_eq!(summary("g0"), "Worked 2 ticks · 2 moves · $0.80");
    assert_eq!(summary("g1"), "2 moves · $0.80");
    assert_eq!(summary("g1-m4"), "2 moves · $0.35");
}

/// The answer's scene as the record of an ended session: the lobby serves its record and the
/// log that places its thought.
fn answer_record(s: &mut State) {
    conversation::flow_answer(s);
    let Some(mut snapshot) = s.session.snapshot().cloned() else {
        return;
    };
    fresh(s);
    snapshot.live = false;
    snapshot.terminal = Some("stopped".to_string());
    snapshot.stop_reason = Some("closed".to_string());
    let task = snapshot.task.clone();
    let mut offset = 0;
    let lines: Vec<console::models::HistoryEntry> = conversation::REPLIES_LOG
        .lines()
        .map(|line| {
            let entry = console::models::HistoryEntry {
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
    let mut lobby = lobby_with(home_index());
    lobby.apply(console::lobby::LobbyEvent::Record {
        task: task.clone(),
        result: Ok(Box::new(snapshot)),
    });
    lobby.apply(console::lobby::LobbyEvent::History {
        task: task.clone(),
        source: console::models::HistorySource::Log,
        result: Ok(console::models::HistoryPage {
            task: task.clone(),
            source: "log".to_string(),
            size: offset,
            from: 0,
            to: offset,
            lines,
            ..console::models::HistoryPage::default()
        }),
    });
    s.lobby = lobby;
    s.route = crate::route::Route::Record(task);
}

#[test]
fn the_record_page_of_an_ended_session_draws_the_answer_and_the_earlier_replies_too() {
    let mut rt = runtime(answer_record);
    assert!(matches!(rt.state.route, crate::route::Route::Record(_)));
    assert!(!has(&rt, "flow-unplaced"), "the log places the thought");
    for key in [
        "group-row-g0",
        "group-row-g1",
        "answer-m4",
        "group-row-g1-m4",
        "reply-g1-m4",
    ] {
        assert!(has(&rt, key), "{key}");
    }
    assert_eq!(label(&rt, "answer-m4"), "You answered");
    // The line of the earlier replies opens on the record page too.
    click(&mut rt, "reply-g1/reply-earlier");
    assert!(has_in(&rt, "reply-g1", "reply-earlier-list"));
    assert!(has(&rt, "earlier-m3"));
}

#[test]
fn each_control_of_the_flow_has_its_element() {
    let rt = runtime(conversation::flow_earlier);
    for control in crate::views::flow::CONTROLS {
        assert!(has(&rt, control), "{control} is in no scene of the flow");
    }
}

/// The replies' record with two more moves after the ask, each with its own standing; with
/// `answered`, the operator answered the ask and the session waits for a thought.
fn ask_then_work(answered: bool) -> String {
    let mut value: serde_json::Value =
        serde_json::from_str(conversation::REPLIES).unwrap_or_default();
    if answered {
        value["questions"][0]["status"] = "answered".into();
        value["questions"][0]["answer"] = "Yes: name the project.".into();
        value["moves"][3]["outcome"] = "answered".into();
        value["thought"]["open"] = serde_json::json!([]);
        value["awaiting_thought"] = true.into();
    }
    if let Some(moves) = value["moves"].as_array_mut() {
        moves.push(serde_json::json!({
            "id": "m5", "kind": "explore", "line": "Check whether the README names the project",
            "cost_usd": 0.2, "outcome": "landed", "unverified": true,
            "standing": "The README names the project **Greeter**."
        }));
        moves.push(serde_json::json!({
            "id": "m6", "kind": "rest", "line": "The greeting can wait for the answer.",
            "cost_usd": 0.05, "outcome": "rested",
            "standing": "The greeting can name **Greeter** once the answer comes."
        }));
    }
    value.to_string()
}

fn ask_open_then_work(s: &mut State) {
    conversation::live_replies(s, &ask_then_work(false));
}

/// A press on the element at `key` (a key, or a path of keys), brought into view first.
fn press_shown(rt: &mut Runtime<State>, key: &'static str) {
    rt.update(move |_, tx| tx.scroll_into_view(key));
    settle(rt);
    click(rt, key);
}

#[test]
fn a_part_that_an_answer_cuts_from_an_opened_group_opens_as_that_group_was() {
    let mut rt = runtime(ask_open_then_work);
    // While the question is open, the ask and the two moves after it are one group, closed.
    assert!(has(&rt, "group-row-g1") && !has(&rt, "group-row-g1-m4"));
    assert!(!has(&rt, "move-m3") && !has(&rt, "move-m6"));
    // The operator opens the group and its earlier replies.
    press_shown(&mut rt, "group-row-g1");
    press_shown(&mut rt, "reply-g1/reply-earlier");
    assert!(has(&rt, "move-m3") && has(&rt, "move-m6"));
    assert!(has_in(&rt, "reply-g1", "reply-earlier-list"));
    // The answer lands: the group is cut after the ask.
    let stream = match rt.state.session.phase() {
        console::session::Phase::Attached { stream, .. } => *stream,
        other => panic!("not attached: {other:?}"),
    };
    let answered = snapshot(&ask_then_work(true));
    rt.update_if(move |s, tx| {
        s.apply_session(SessionEvent::Line {
            stream,
            line: console::StreamLine::Snapshot(Box::new(answered)),
        });
        s.settle(tx);
        true
    });
    settle(&mut rt);
    assert!(has(&rt, "answer-m4") && has(&rt, "group-row-g1-m4"));
    // Both parts are open, and so are the earlier replies of both.
    assert!(has(&rt, "move-m3"), "the part that keeps the id stays open");
    assert!(
        has(&rt, "move-m5") && has(&rt, "move-m6"),
        "the part cut from it opens too"
    );
    assert!(has_in(&rt, "reply-g1", "reply-earlier-list"));
    assert!(has_in(&rt, "reply-g1-m4", "reply-earlier-list"));
    // A choice on a part then holds for that part alone.
    press_shown(&mut rt, "group-row-g1-m4");
    assert!(!has(&rt, "move-m5") && has(&rt, "move-m3"));
    press_shown(&mut rt, "group-row-g1");
    press_shown(&mut rt, "group-row-g1-m4");
    assert!(has(&rt, "move-m5") && !has(&rt, "move-m3"));
}
