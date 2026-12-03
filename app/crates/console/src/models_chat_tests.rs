use super::*;
use crate::test_support::fixture;

#[test]
fn the_log_reads_each_turn_of_the_wire() {
    let log: ChatLog = serde_json::from_str(&fixture("chat-log.json")).expect("a log");
    assert_eq!(log.turns.len(), 8);
    assert_eq!((log.chat_usd, log.chat_max_usd), (0.64, Some(3.0)));
    // An operator turn: `think` and `cost_usd` null.
    let asked = &log.turns[0];
    assert!(asked.is_operator() && !asked.failed());
    assert_eq!(asked.when, "2026-10-18T08:52:10+00:00");
    assert_eq!(
        (asked.think.as_deref(), asked.cost_usd, asked.proposed()),
        (None, None, None)
    );
    // A reply with no thought, and a reply that proposes one.
    assert_eq!(log.turns[1].cost_usd, Some(0.04));
    assert_eq!(log.turns[1].proposed(), None);
    assert_eq!(
        log.turns[3].proposed(),
        Some("Keep option three, and add a test for an empty workspace first.")
    );
    // A failed seat turn: `text` null, the reason in the added key `error`, the cost it spent.
    let failed = &log.turns[7];
    assert!(failed.failed() && !failed.is_operator());
    assert_eq!(failed.text, None);
    assert_eq!(failed.error.as_deref(), Some("timed_out"));
    assert_eq!(failed.cost_usd, Some(0.5));
    assert_eq!(failed.proposed(), None);
}

#[test]
fn an_empty_log_and_the_answer_read_as_the_wire_gives_them() {
    let empty: ChatLog =
        serde_json::from_str(r#"{"turns": [], "chat_usd": 0.0, "chat_max_usd": 3.0}"#)
            .expect("an empty log");
    assert!(empty.turns.is_empty());
    assert_eq!((empty.chat_usd, empty.chat_max_usd), (0.0, Some(3.0)));
    let answer: ChatAnswer = serde_json::from_str(
        r#"{"reply": "It reads the tick.", "think": "Ask before u-3.", "cost_usd": 0.04,
            "chat_usd": 0.68, "chat_max_usd": 3.0}"#,
    )
    .expect("an answer");
    assert_eq!(answer.reply, "It reads the tick.");
    assert_eq!(answer.think.as_deref(), Some("Ask before u-3."));
    assert_eq!(
        (answer.cost_usd, answer.chat_usd, answer.chat_max_usd),
        (Some(0.04), 0.68, Some(3.0))
    );
    let turn = answer.turn();
    assert!(!turn.is_operator() && !turn.failed());
    assert_eq!(turn.when, "", "the reply has no time until the log is read");
    assert_eq!(turn.proposed(), Some("Ask before u-3."));
    let none: ChatAnswer = serde_json::from_str(
        r#"{"reply": "No.", "think": null, "cost_usd": 0.01, "chat_usd": 0.01, "chat_max_usd": 3.0}"#,
    )
    .expect("an answer with no thought");
    assert_eq!(none.think, None);
    assert_eq!(none.turn().proposed(), None);
}

#[test]
fn every_chat_read_is_lenient() {
    // Wrong types, nulls, unknown keys and a missing cap read as their defaults.
    let log: ChatLog =
        serde_json::from_str(r#"{"turns": "not a list", "chat_usd": null, "extra": 1}"#)
            .expect("a lenient log");
    assert_eq!(log, ChatLog::default());
    let turn: ChatTurn = serde_json::from_str(
        r#"{"when": 3, "who": "seat", "text": "x", "think": "  ", "cost_usd": "a", "new": true}"#,
    )
    .expect("a lenient turn");
    assert_eq!((turn.when.as_str(), turn.cost_usd), ("", None));
    assert_eq!(turn.proposed(), None, "a blank thought proposes nothing");
    // A seat turn with a null text is a failed one, even with no `error`.
    let bare: ChatTurn =
        serde_json::from_str(r#"{"who": "seat", "text": null}"#).expect("a bare turn");
    assert!(bare.failed());
    let answer: ChatAnswer = serde_json::from_str(r#"{"reply": 7}"#).expect("a lenient answer");
    assert_eq!(answer, ChatAnswer::default());
    let asked = ChatTurn::operator("Why?");
    assert!(asked.is_operator() && !asked.failed());
    assert_eq!(asked.text.as_deref(), Some("Why?"));
}

#[test]
fn a_streamed_line_reads_as_a_delta_done_failed_or_other() {
    assert_eq!(
        ChatLine::decode(r#"{"delta": "It \"waits\"."}"#),
        ChatLine::Delta("It \"waits\".".into())
    );
    let done = ChatLine::decode(
        r#"{"done": {"reply": "Whole.", "think": "Go on.", "cost_usd": 0.01, "chat_usd": 0.65, "chat_max_usd": 3.0}}"#,
    );
    assert_eq!(
        done,
        ChatLine::Done(ChatAnswer {
            reply: "Whole.".into(),
            think: Some("Go on.".into()),
            cost_usd: Some(0.01),
            chat_usd: 0.65,
            chat_max_usd: Some(3.0),
            title: None,
            tools: Vec::new(),
        })
    );
    assert!(done.is_last());
    let failed = ChatLine::decode(
        r#"{"failed": {"error": "chat transcript: unreadable", "cost_usd": 0.5, "chat_usd": null, "chat_max_usd": 3.0}}"#,
    );
    assert_eq!(
        failed,
        ChatLine::Failed(ChatFailed {
            error: "chat transcript: unreadable".into(),
            cost_usd: Some(0.5),
            chat_usd: None,
            chat_max_usd: Some(3.0),
        })
    );
    assert!(failed.is_last());
    // Leniently: a delta that is not a string, a last line that is not an object, other JSON.
    for other in [
        r#"{"delta": 3}"#,
        r#"{"done": "yes"}"#,
        r#"["delta"]"#,
        "not json",
    ] {
        let line = ChatLine::decode(other);
        assert_eq!(line, ChatLine::Other(other.into()), "{other}");
        assert!(!line.is_last());
    }
    assert!(!ChatLine::decode(r#"{"delta": "a"}"#).is_last());
}

#[test]
fn the_thread_list_and_the_thread_meta_read_the_contracts_keys() {
    let index: ThreadIndex =
        serde_json::from_str(&fixture("chat-threads.json")).expect("a thread list");
    assert_eq!(index.threads.len(), 7);
    let first = &index.threads[0];
    assert_eq!(first.id, "9a8b7c6d5e4f3a21");
    assert_eq!(first.title, "Compare two retry rules");
    assert_eq!(
        (first.turns, first.is_asking(), first.is_failed()),
        (1, true, false)
    );
    assert!(index.threads[3].is_failed());
    assert!(index.threads[4].pinned && !index.threads[4].archived);
    assert!(index.threads[5].archived);
    assert_eq!(index.threads[1].chat_usd, 0.64);
    // Leniently: a list that is not a list, a key of another type.
    let odd: ThreadIndex = serde_json::from_str(r#"{"threads": {"id": "main"}}"#).unwrap();
    assert!(odd.threads.is_empty());
    let odd: ThreadSummary = serde_json::from_str(r#"{"id": 3, "turns": "8"}"#).unwrap();
    assert_eq!((odd.id.as_str(), odd.turns), ("", 0));
    let meta: ThreadMeta = serde_json::from_str(
        r#"{"title": "Retry rules", "title_source": "operator", "pinned": true, "archived": false}"#,
    )
    .unwrap();
    assert_eq!(meta.title_source, "operator");
    assert!(meta.pinned && !meta.archived);
    // An answer in a thread names it, and its title when the seat wrote one.
    let answer: ChatAnswer = serde_json::from_str(
        r#"{"reply": "Yes.", "think": null, "cost_usd": 0.02, "chat_usd": 0.02, "chat_max_usd": 3.0, "thread": "abcdefgh", "title": "Retry rules"}"#,
    )
    .unwrap();
    assert_eq!(answer.title.as_deref(), Some("Retry rules"));
}

#[test]
fn a_tool_line_reads_as_a_search_a_page_read_or_a_call_with_no_detail() {
    let call = |name: &str, query: Option<&str>, url: Option<&str>| {
        ChatLine::Tool(ToolCall {
            name: name.into(),
            query: query.map(str::to_string),
            url: url.map(str::to_string),
        })
    };
    let search =
        ChatLine::decode(r#"{"tool": {"name": "WebSearch", "query": "the newest Rust release"}}"#);
    assert_eq!(
        search,
        call(WEB_SEARCH, Some("the newest Rust release"), None)
    );
    assert!(!search.is_last());
    assert_eq!(
        ChatLine::decode(r#"{"tool": {"name": "WebFetch", "url": "https://example.com/"}}"#),
        call(WEB_FETCH, None, Some("https://example.com/"))
    );
    // Another name, a call without its detail, a detail of another type: a call with no detail.
    assert_eq!(
        ChatLine::decode(r#"{"tool": {"name": "Read", "file": "notes.md"}}"#),
        call("Read", None, None)
    );
    assert_eq!(
        ChatLine::decode(r#"{"tool": {"name": "WebSearch"}}"#),
        call(WEB_SEARCH, None, None)
    );
    assert_eq!(
        ChatLine::decode(r#"{"tool": {"name": "WebFetch", "url": 7}}"#),
        call(WEB_FETCH, None, None)
    );
    assert_eq!(ChatLine::decode(r#"{"tool": {}}"#), call("", None, None));
    // A near shape stays `Other`: a `tool` that is not an object, or another key.
    for other in [
        r#"{"tool": "WebSearch"}"#,
        r#"{"tool": ["WebSearch", "x"]}"#,
        r#"{"tool": null}"#,
        r#"{"tools": {"name": "WebSearch", "query": "x"}}"#,
        r#"{"Tool": {"name": "WebSearch", "query": "x"}}"#,
    ] {
        let line = ChatLine::decode(other);
        assert_eq!(line, ChatLine::Other(other.into()), "{other}");
        assert!(!line.is_last());
    }
}

#[test]
fn a_seat_turn_reads_its_tools_and_a_turn_without_them_reads_as_before() {
    let turn: ChatTurn = serde_json::from_str(
        r#"{"when": "2026-10-18T09:04:58+00:00", "who": "seat", "text": "Rust 1.91 is the newest.",
            "think": null, "cost_usd": 0.07, "error": null,
            "tools": [{"name": "WebSearch", "query": "the newest Rust release"},
                      {"name": "WebFetch", "url": "https://example.com/"}]}"#,
    )
    .expect("a turn with tools");
    assert_eq!(
        turn.tools,
        [
            ToolCall {
                name: WEB_SEARCH.into(),
                query: Some("the newest Rust release".into()),
                url: None,
            },
            ToolCall {
                name: WEB_FETCH.into(),
                query: None,
                url: Some("https://example.com/".into()),
            },
        ]
    );
    assert_eq!(turn.text.as_deref(), Some("Rust 1.91 is the newest."));
    assert!(!turn.failed());
    // Without `tools`, the turn reads as before: the same fields, and no tool call.
    let plain: ChatTurn = serde_json::from_str(
        r#"{"when": "2026-10-18T09:04:58+00:00", "who": "seat", "text": "Rust 1.91 is the newest.",
            "think": null, "cost_usd": 0.07, "error": null}"#,
    )
    .expect("a turn without tools");
    assert_eq!(
        plain,
        ChatTurn {
            when: "2026-10-18T09:04:58+00:00".into(),
            who: SEAT.into(),
            text: Some("Rust 1.91 is the newest.".into()),
            cost_usd: Some(0.07),
            ..ChatTurn::default()
        }
    );
    assert!(plain.tools.is_empty());
    let log: ChatLog = serde_json::from_str(&fixture("chat-log.json")).expect("a log");
    assert!(log.turns.iter().all(|t| t.tools.is_empty()));
    // Leniently: a list that is not a list reads as none.
    let odd: ChatTurn =
        serde_json::from_str(r#"{"who": "seat", "text": "x", "tools": "WebSearch"}"#)
            .expect("a lenient turn");
    assert!(odd.tools.is_empty());
    // The `done` line's body carries them to the reply's turn.
    let done = ChatLine::decode(
        r#"{"done": {"reply": "Rust 1.91.", "think": null, "cost_usd": 0.07, "chat_usd": 0.07,
            "chat_max_usd": 3.0, "tools": [{"name": "WebSearch", "query": "Rust"}]}}"#,
    );
    let ChatLine::Done(answer) = done else {
        panic!("a done line")
    };
    assert_eq!(answer.tools.len(), 1);
    assert_eq!(answer.turn().tools, answer.tools);
}

#[test]
fn the_log_reads_the_three_counts_of_the_seats_context_and_none_from_an_older_lobby() {
    let log: ChatLog = serde_json::from_str(
        r#"{"turns": [], "chat_usd": 0.0, "chat_max_usd": 3.0, "context_turns": 50,
            "context_left": 8, "context_cut": 0}"#,
    )
    .expect("a log");
    assert_eq!(
        (log.context_turns, log.context_left, log.context_cut),
        (Some(50), Some(8), Some(0))
    );
    // A lobby from before the counts, and a count of another type: no count, never 0.
    let older: ChatLog =
        serde_json::from_str(r#"{"turns": [], "chat_usd": 0.0, "chat_max_usd": 3.0}"#)
            .expect("a log");
    assert_eq!(
        (older.context_turns, older.context_left, older.context_cut),
        (None, None, None)
    );
    let odd: ChatLog = serde_json::from_str(
        r#"{"context_turns": "fifty", "context_left": null, "context_cut": [1]}"#,
    )
    .expect("a log");
    assert_eq!(
        (odd.context_turns, odd.context_left, odd.context_cut),
        (None, None, None)
    );
}

#[test]
fn the_log_of_a_chat_in_an_aemorph_reads_its_first_line_and_another_has_none() {
    let log: ChatLog =
        serde_json::from_str(r#"{"turns": [], "chat_usd": 0.0, "first_line": 151}"#).unwrap();
    assert_eq!(log.first_line, Some(151));
    let older: ChatLog = serde_json::from_str(r#"{"turns": []}"#).unwrap();
    assert_eq!(older.first_line, None);
    let odd: ChatLog = serde_json::from_str(r#"{"first_line": "one"}"#).unwrap();
    assert_eq!(odd.first_line, None);
}

#[test]
fn a_thread_list_reads_the_cap_of_one_chat_of_its_home_leniently() {
    let index: ThreadIndex =
        serde_json::from_str(r#"{"threads": [], "chat_max_usd": 10}"#).expect("a list");
    assert_eq!(index.chat_max_usd, Some(10.0));
    let index: ThreadIndex =
        serde_json::from_str(r#"{"threads": [], "chat_max_usd": 2.5}"#).expect("a list");
    assert_eq!(index.chat_max_usd, Some(2.5));
    // A lobby from before the key, a null, and a value of another type: no cap, never 0.
    for odd in [
        r#"{"threads": []}"#,
        r#"{"threads": [], "chat_max_usd": null}"#,
        r#"{"threads": [], "chat_max_usd": "10"}"#,
        r#"{"threads": [], "chat_max_usd": [10]}"#,
        r#"{"threads": [], "chat_max_usd": true}"#,
    ] {
        let index: ThreadIndex = serde_json::from_str(odd).expect("a list");
        assert_eq!(index.chat_max_usd, None, "{odd}");
    }
    // The session's fixture is from before the key: its threads read, with no cap.
    let older: ThreadIndex =
        serde_json::from_str(&fixture("chat-threads.json")).expect("a thread list");
    assert_eq!((older.threads.len(), older.chat_max_usd), (7, None));
}
