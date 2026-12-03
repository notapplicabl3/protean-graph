//! The Chat tab driven through `rune::Runtime`: the turns from the fixture's transcript, Return
//! and its one question, the closed composer's three reasons, Send as a thought on a live
//! session and on an ended one, a lobby without `chat`, a tall reply that shows its top, and the
//! once-a-second redraw of a wait.

use super::tests::{click, find, keys, runtime, runtime_at, settle};
use super::*;
use crate::state::TRANSCRIPT;
use crate::theme;
use console::chat_key::ChatKey;
use console::lobby::{ChatPhase, LobbyEffect};
use console::models::{ChatAnswer, ChatTurn};
use console::{Effect, Press};
use rune::{Key, KeyEvent, Mods, Runtime};

fn has(rt: &Runtime<State>, key: &str) -> bool {
    keys(rt).iter().any(|k| k == key)
}

/// The text, else the label, of the element keyed `key`.
fn words(rt: &Runtime<State>, key: &str) -> String {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    e.text.or(e.label).unwrap_or_default()
}

/// The text that a markdown element keyed `key` draws: each text element inside it, in order.
fn drawn(rt: &Runtime<State>, key: &str) -> String {
    let inside = format!("/{key}/");
    rt.elements()
        .into_iter()
        .filter(|e| e.path.contains(&inside))
        .filter_map(|e| e.text)
        .collect::<Vec<_>>()
        .join("\n")
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .rect
}

/// The chat requests the state asked the lobby for: questions, then transcript reads.
fn asked(rt: &Runtime<State>) -> (Vec<String>, usize) {
    let mut questions = Vec::new();
    let mut reads = 0;
    for effect in &rt.state.lobby_queued {
        match effect {
            LobbyEffect::Chat { text, .. } => questions.push(text.clone()),
            LobbyEffect::FetchChat { .. } => reads += 1,
            _ => {}
        }
    }
    (questions, reads)
}

/// The thoughts the session asked to send.
fn thinks(rt: &Runtime<State>) -> Vec<String> {
    rt.state
        .queued
        .iter()
        .filter_map(|e| match e {
            Effect::Send { press, .. } => match press.press() {
                Press::Think { text, .. } => Some(text.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn type_in(rt: &mut Runtime<State>, text: &str) {
    for c in text.chars() {
        rt.key(KeyEvent {
            key: Key::Text(c.to_string()),
            mods: Mods::default(),
        });
    }
    settle(rt);
}

fn press_return(rt: &mut Runtime<State>) {
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(rt);
}

/// Whether the node keyed `key`, or one inside it, is disabled for assistive technology.
fn off(rt: &Runtime<State>, key: &str) -> bool {
    fn any_disabled(v: &serde_json::Value) -> bool {
        v["states"]
            .as_array()
            .is_some_and(|s| s.iter().any(|x| x == "disabled"))
            || v["children"]
                .as_array()
                .is_some_and(|c| c.iter().any(any_disabled))
    }
    let tree = rt.accessibility_json();
    any_disabled(find(&tree, key).unwrap_or_else(|| panic!("no node keyed {key}")))
}

fn task(rt: &Runtime<State>) -> ChatKey {
    rt.state.chat_key().expect("the Chat tab shows")
}

#[test]
fn the_tab_draws_the_turns_of_the_fixtures_transcript() {
    let rt = runtime(chat_turns);
    for i in 0..8 {
        assert!(has(&rt, &format!("chat-turn-{i}")), "turn {i}");
    }
    assert_eq!(words(&rt, "chat-turn-0"), "You said");
    assert_eq!(words(&rt, "chat-turn-1"), "Seat said");
    assert_eq!(words(&rt, "chat-turn-1-meta"), "Seat · 08:52 · $0.04");
    // The reply is markdown now: its words are in the blocks inside the text element.
    assert!(drawn(&rt, "chat-turn-1-text").starts_with("It found that turn.sh reads the tick"));
    // A reply with a proposed thought and its press; one the brain took.
    assert!(has(&rt, "chat-think-3"));
    assert_eq!(words(&rt, "chat-send-thought-3"), "Send as a thought");
    assert!(
        !off(&rt, "chat-send-thought-3"),
        "the live session takes it"
    );
    assert!(!has(&rt, "chat-send-thought-5"));
    assert_eq!(words(&rt, "chat-sent-5"), "Sent as a thought · 09:00");
    // The failed call: its meta line with its cost, its reason, and Try again.
    assert_eq!(words(&rt, "chat-turn-7-meta"), "Seat · 09:04 · $0.50");
    assert_eq!(
        words(&rt, "chat-turn-7-text"),
        "No answer: the seat ran out of time."
    );
    assert!(has(&rt, "chat-retry") && !off(&rt, "chat-retry"));
    assert_eq!(words(&rt, "chat-spend"), "$0.64 of $3 chat");
    assert!(!has(&rt, "chat-reason"), "nothing closes the composer");
    assert!(
        !has(&rt, "chat-scope"),
        "the scope line is the empty state's"
    );
    // The transcript is a polite log; it opens at its newest turn.
    let tree = rt.accessibility_json();
    let log = find(&tree, TRANSCRIPT).expect("the transcript");
    assert_eq!(log["role"], "log");
    assert!(
        log["states"]
            .as_array()
            .is_some_and(|s| s.iter().any(|x| x == "live-polite")),
        "{log}"
    );
    let view = rect(&rt, TRANSCRIPT);
    let last = rect(&rt, "chat-retry");
    assert!(
        last[1] + last[3] <= view[1] + view[3] + 1.0,
        "the newest turn shows"
    );
}

#[test]
fn the_served_empty_state_is_the_scope_line_and_the_composer() {
    let rt = runtime(panel_chat);
    assert!(has(&rt, "panel-chat") && has(&rt, "chat-scope"));
    assert_eq!(
        words(&rt, "chat-scope"),
        console::record::chat::SCOPE.to_string()
    );
    assert!(has(&rt, "chat-composer") && has(&rt, "chat-send"));
    assert!(!off(&rt, "chat-composer"), "the field is open");
    assert!(off(&rt, "chat-send"), "Send waits for text");
    assert_eq!(words(&rt, "chat-spend"), "$0.00 of $3 chat");
    assert!(!has(&rt, "chat-turn-0"));
}

#[test]
fn return_queues_exactly_one_question_and_shows_it_with_the_waiting_row() {
    let mut rt = runtime(panel_chat);
    assert_eq!(asked(&rt), (Vec::new(), 0), "the scene sends nothing");
    click(&mut rt, "chat-composer");
    type_in(&mut rt, "Why u-3?");
    assert!(!off(&rt, "chat-send"), "Send is on with text");
    press_return(&mut rt);
    assert_eq!(asked(&rt), (vec!["Why u-3?".to_string()], 0));
    assert!(has(&rt, "chat-turn-0") && has(&rt, "chat-waiting"));
    assert_eq!(words(&rt, "chat-turn-0"), "You said");
    assert_eq!(words(&rt, "chat-waiting-words"), "The seat is answering");
    let task = task(&rt);
    assert_eq!(rt.state.chat.draft(&task).text, "", "the text went");
    assert!(
        rt.state.chat.draft(&task).focused,
        "the focus stays in the field"
    );
    // During the wait the field stays open and Send is refused: a second Return sends nothing.
    assert!(!off(&rt, "chat-composer"));
    type_in(&mut rt, "And u-4?");
    assert!(off(&rt, "chat-send"));
    press_return(&mut rt);
    assert_eq!(asked(&rt).0.len(), 1, "one question in flight");
    assert_eq!(
        rt.state.chat.draft(&task).text,
        "And u-4?",
        "kept for later"
    );
    assert!(
        rt.state
            .toasts
            .items()
            .iter()
            .any(|t| t.line.as_deref() == Some("The seat is answering"))
    );
}

/// The live scene on Chat over the fixture's transcript, and then no lobby answers.
fn chat_gone(s: &mut State) {
    chat_turns(s);
    s.lobby.apply(LobbyEvent::Absent {
        reason: "the lobby (pid 9) is gone".to_string(),
        now: Instant::now(),
    });
}

#[test]
fn the_composer_closes_with_each_reason_above_the_field() {
    let cases: [(super::Scene, &str); 3] = [
        (
            ("chat-unserved", chat_unserved),
            "This brain does not serve chat.",
        ),
        (
            ("chat-spent", chat_spent),
            "This session's chat budget is spent ($3.00 of $3).",
        ),
        (
            ("chat-gone", chat_gone),
            "The lobby is gone. Chat returns when it answers.",
        ),
    ];
    for ((name, scene), reason) in cases {
        let rt = runtime(scene);
        assert!(has(&rt, "chat-composer"), "{name} shows the composer");
        assert_eq!(words(&rt, "chat-reason"), reason);
        assert!(off(&rt, "chat-composer"), "the field is off: {reason}");
        assert!(off(&rt, "chat-send"), "Send is off: {reason}");
        let above = rect(&rt, "chat-reason");
        let field = rect(&rt, "chat-composer");
        assert!(
            above[1] + above[3] <= field[1] + 0.5,
            "the reason sits above the field"
        );
    }
    // The transcript stays readable under a closed composer, and the spend line warns.
    let rt = runtime(chat_spent);
    assert!(has(&rt, "chat-turn-7"));
    assert_eq!(words(&rt, "chat-spend"), "$3.00 of $3 chat · $0.00 left");
    assert!(
        off(&rt, "chat-retry"),
        "Try again is off with Send's reason"
    );
}

#[test]
fn send_as_a_thought_on_a_live_session_queues_one_think_then_shows_it_sent() {
    let mut rt = runtime(chat_turns);
    rt.state.queued.clear();
    click(&mut rt, "chat-send-thought-3");
    assert_eq!(
        thinks(&rt),
        ["Keep option three, and add a test for an empty workspace first."]
    );
    assert_eq!(words(&rt, "chat-send-thought-3"), "Sending…");
    assert!(off(&rt, "chat-send-thought-3"));
    click(&mut rt, "chat-send-thought-3");
    assert_eq!(thinks(&rt).len(), 1, "a second press sends nothing");
    let id = rt
        .state
        .session
        .pending()
        .iter()
        .find(|p| matches!(p.press, Press::Think { .. }))
        .map(|p| p.id)
        .expect("the think on its way");
    rt.update_if(move |s, tx| {
        s.apply_session(SessionEvent::PressAnswered {
            id,
            result: Ok(console::Event {
                event: "think".to_string(),
                ..console::Event::default()
            }),
        });
        s.settle(tx);
        true
    });
    settle(&mut rt);
    assert!(!has(&rt, "chat-send-thought-3"));
    assert_eq!(words(&rt, "chat-sent-3"), "Sent as a thought · 09:05");
}

#[test]
fn on_an_ended_session_the_thought_press_is_off_with_its_reason() {
    let mut rt = runtime(chat_record);
    assert!(has(&rt, "record") && has(&rt, "chat-turn-3"));
    assert!(off(&rt, "chat-send-thought-3"));
    assert_eq!(
        words(&rt, "chat-thought-why-3"),
        "Unavailable: the session is closed (closed)"
    );
    click(&mut rt, "chat-send-thought-3");
    assert!(thinks(&rt).is_empty(), "nothing goes to any session");
    assert!(rt.state.session.pending().is_empty());
    // The chat itself works on an ended session.
    assert!(!off(&rt, "chat-composer"));
}

#[test]
fn a_lobby_without_chat_gets_no_chat_request() {
    let mut rt = runtime(chat_unserved);
    assert_eq!(asked(&rt), (Vec::new(), 0), "no read when the tab opened");
    assert!(has(&rt, "chat-scope"));
    rt.state.chat.draft_mut(&task(&rt)).text = "Why?".to_string();
    rt.state.chat.draft_mut(&task(&rt)).focused = true;
    rt.update_if(|s, tx| {
        let task = s.chat_key().expect("the tab");
        s.send_chat(&task, tx);
        s.settle(tx);
        true
    });
    settle(&mut rt);
    assert_eq!(asked(&rt), (Vec::new(), 0), "no question, no read");
    assert!(off(&rt, "chat-send"));
}

/// A reply many lines long: taller than the panel at 720 by 520.
fn long_reply() -> String {
    (1..=40)
        .map(|i| format!("Line {i} of the reply says what the record holds about unit u-{i}."))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Asks one question from the empty tab, then lands its answer and the transcript read after
/// it, as the pump does.
fn ask_and_answer(rt: &mut Runtime<State>, reply: String) {
    click(rt, "chat-composer");
    type_in(rt, "What does the record hold?");
    press_return(rt);
    let id = rt
        .state
        .lobby_queued
        .iter()
        .find_map(|e| match e {
            LobbyEffect::Chat { id, .. } => Some(*id),
            _ => None,
        })
        .expect("the question");
    let task = task(rt);
    rt.update_if(move |s, tx| {
        s.apply_lobby(LobbyEvent::Chatted {
            id,
            key: task,
            result: Ok(ChatAnswer {
                reply,
                think: Some("Ask me before u-3.".to_string()),
                cost_usd: Some(0.05),
                chat_usd: 0.05,
                chat_max_usd: Some(3.0),
                title: None,
                tools: Vec::new(),
            }),
        });
        s.settle(tx);
        true
    });
    settle(rt);
}

#[test]
fn a_reply_taller_than_the_panel_shows_its_top() {
    let mut rt = runtime_at(panel_chat, (720.0, 520.0));
    ask_and_answer(&mut rt, long_reply());
    let state = rt.state.lobby.chat_state(&task(&rt)).expect("the chat");
    assert!(matches!(state.phase(), ChatPhase::Reading { .. }));
    let view = rect(&rt, TRANSCRIPT);
    let reply = rect(&rt, "chat-turn-1");
    assert!(
        reply[3] > view[3],
        "the reply is taller than the transcript"
    );
    assert!(
        reply[1] >= view[1] - 1.0 && reply[1] <= view[1] + theme::S3 + 1.0,
        "the reply's top is in view: reply {reply:?}, view {view:?}"
    );
    assert!(
        has(&rt, "chat-jump"),
        "its end is below: Jump to latest shows"
    );
    // The transcript read lands: the turns are the lobby's, and the view does not move.
    let before = rect(&rt, "chat-turn-1");
    let task = task(&rt);
    let ticket = rt
        .state
        .lobby_queued
        .iter()
        .find_map(|e| match e {
            LobbyEffect::FetchChat { ticket, .. } => Some(*ticket),
            _ => None,
        })
        .expect("a read after the answer");
    let reply = long_reply();
    rt.update_if(move |s, tx| {
        s.apply_lobby(LobbyEvent::ChatRead {
            key: task,
            ticket,
            result: Ok(console::models::ChatLog {
                turns: vec![
                    ChatTurn {
                        when: "2026-10-18T09:04:40+00:00".to_string(),
                        ..ChatTurn::operator("What does the record hold?")
                    },
                    ChatTurn {
                        when: "2026-10-18T09:04:58+00:00".to_string(),
                        who: "seat".to_string(),
                        text: Some(reply),
                        think: Some("Ask me before u-3.".to_string()),
                        cost_usd: Some(0.05),
                        error: None,
                        files: Vec::new(),
                        tools: Vec::new(),
                    },
                ],
                chat_usd: 0.05,
                chat_max_usd: Some(3.0),
                ..Default::default()
            }),
        });
        s.settle(tx);
        true
    });
    settle(&mut rt);
    assert_eq!(rect(&rt, "chat-turn-1")[1], before[1], "the view stays");
    // Jump to latest reaches the end and goes.
    click(&mut rt, "chat-jump");
    settle(&mut rt);
    assert!(!has(&rt, "chat-jump"));
    let view = rect(&rt, TRANSCRIPT);
    let end = rect(&rt, "chat-send-thought-1");
    assert!(
        end[1] + end[3] <= view[1] + view[3] + 1.0,
        "the newest press shows"
    );
}

#[test]
fn a_reader_who_scrolled_up_is_not_moved_by_a_reply() {
    let mut rt = runtime_at(chat_turns, (720.0, 520.0));
    let task = task(&rt);
    // The reader leaves the end.
    rt.update_if(|_, tx| {
        tx.scroll_to_y(TRANSCRIPT, 0.0);
        true
    });
    settle(&mut rt);
    assert!(!rt.state.chat.at_bottom(&task));
    assert!(has(&rt, "chat-jump"));
    let first = rect(&rt, "chat-turn-0");
    rt.update_if(|s, tx| {
        let task = s.chat_key().expect("the tab");
        let (now, _) = s.now();
        let effects = match s.lobby.chat(&task, "One more?", now) {
            console::lobby::LobbyStep::Sent { effects, .. } => effects,
            other => panic!("{other:?}"),
        };
        let LobbyEffect::Chat { id, .. } = effects[0].clone() else {
            panic!("a question")
        };
        s.apply_lobby(LobbyEvent::Chatted {
            id,
            key: task,
            result: Ok(ChatAnswer {
                reply: long_reply(),
                ..ChatAnswer::default()
            }),
        });
        s.settle(tx);
        true
    });
    settle(&mut rt);
    assert_eq!(
        rect(&rt, "chat-turn-0")[1],
        first[1],
        "the view did not move"
    );
}

#[test]
fn a_wait_asks_one_frame_a_second_and_a_resting_tab_asks_none() {
    let mut rt = runtime(panel_chat);
    rt.poll = Some(|s, clock, tx| s.tick(clock, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.wake_deadline(), None, "a resting window draws nothing");
    let mut rt = runtime(chat_waiting);
    assert_eq!(
        words(&rt, "chat-waiting-time"),
        " · 14 s",
        "the scene's question waits 14 s"
    );
    rt.poll = Some(|s, clock, tx| s.tick(clock, tx));
    rt.frame(1.0 / 60.0);
    let due = rt.wake_deadline().expect("a wake while the question waits");
    assert!(due > 0.0);
    // The words change once a second, from the tenth.
    let mut tx = rune::Tx::default();
    let changed = rt.state.tick_chat(100.0, &mut tx);
    assert!(!changed, "the same second draws nothing new");
    rt.state.pinned = Some((SCENE_NOW.0 + 1.0, 0));
    assert!(
        rt.state.tick_chat(101.0, &mut tx),
        "the next second redraws"
    );
}

#[test]
fn the_tab_order_is_the_turns_their_presses_jump_to_latest_the_field_then_send() {
    let mut rt = runtime_at(chat_turns, (720.0, 520.0));
    rt.update_if(|_, tx| {
        tx.scroll_to_y(TRANSCRIPT, 0.0);
        true
    });
    settle(&mut rt);
    assert!(has(&rt, "chat-jump"));
    let order: Vec<String> = keys(&rt)
        .into_iter()
        .filter(|k| {
            k.starts_with("chat-send-thought-")
                || [
                    "chat-turn-0",
                    "chat-retry",
                    "chat-jump",
                    "chat-composer",
                    "chat-send",
                ]
                .contains(&k.as_str())
        })
        .collect();
    assert_eq!(
        order,
        [
            "chat-turn-0",
            "chat-send-thought-3",
            "chat-retry",
            "chat-jump",
            "chat-composer",
            "chat-send"
        ]
    );
}

#[test]
fn return_brings_the_question_and_the_waiting_row_into_view() {
    let mut rt = runtime_at(chat_turns, (720.0, 520.0));
    rt.update_if(|_, tx| {
        tx.scroll_to_y(TRANSCRIPT, 0.0);
        true
    });
    settle(&mut rt);
    assert!(
        !rt.state.chat.at_bottom(&task(&rt)),
        "the reader is at the top"
    );
    click(&mut rt, "chat-composer");
    type_in(&mut rt, "Why u-3?");
    press_return(&mut rt);
    let view = rect(&rt, TRANSCRIPT);
    let row = rect(&rt, "chat-waiting");
    assert!(
        row[1] >= view[1] - 1.0 && row[1] + row[3] <= view[1] + view[3] + 1.0,
        "the waiting row shows: row {row:?}, view {view:?}"
    );
}

/// The transcript at the lobby's bound: 200 turns.
fn chat_full(s: &mut State) {
    live(s);
    serve_chat(s);
    s.toggle_panel(SidePanelTab::Chat);
    let turns = (0..200)
        .map(|i| ChatTurn {
            when: "2026-10-18T09:00:00+00:00".to_string(),
            ..ChatTurn::operator(&format!("Question {i}"))
        })
        .collect();
    read_chat(
        s,
        console::models::ChatLog {
            turns,
            chat_usd: 1.0,
            chat_max_usd: Some(3.0),
            ..Default::default()
        },
    );
}

#[test]
fn a_transcript_at_its_bound_says_that_older_turns_are_not_kept() {
    let rt = runtime(chat_full);
    assert_eq!(words(&rt, "chat-older"), "Older turns are not kept.");
    let rt = runtime(chat_turns);
    assert!(!has(&rt, "chat-older"), "eight turns are all the turns");
}

/// The live session after a relaunch: the brain holds the thought of turn 3 from 08:56, and no
/// press went in this launch.
fn chat_relaunched(s: &mut State) {
    fresh(s);
    let mut snapshot = thinking();
    snapshot.thoughts.push(console::models::Thought {
        text: "Keep option three, and add a test for an empty workspace first.".to_string(),
        created: "2026-10-18T08:56:00+00:00".to_string(),
        actor: "console".to_string(),
        request_id: None,
        files: Vec::new(),
    });
    s.lobby = lobby_with(index_with_live(&snapshot));
    attach(s, snapshot, &stream_lines());
    s.route = Route::Live;
    serve_chat(s);
    s.toggle_panel(SidePanelTab::Chat);
    read_chat(s, chat_log());
}

#[test]
fn after_a_relaunch_a_thought_that_the_brain_holds_shows_sent() {
    let mut rt = runtime(chat_relaunched);
    assert!(rt.state.session.pending().is_empty(), "no press went");
    assert!(
        !has(&rt, "chat-send-thought-3"),
        "no press to send it again"
    );
    assert_eq!(words(&rt, "chat-sent-3"), "Sent as a thought · 08:56");
    // The other proposed thought is not in the brain: its press is on.
    assert!(!off(&rt, "chat-send-thought-5"));
    click(&mut rt, "chat-sent-3");
    assert!(thinks(&rt).is_empty());
}

/// Send as a thought on turn 3, then another session attaches before the brain answers, and the
/// page goes to the first session's record.
fn chat_unanswered(s: &mut State) {
    chat_turns(s);
    let Some(task) = s.page_task() else { return };
    let chat = ChatKey::main(&task);
    let turn = s
        .lobby
        .chat_state(&chat)
        .and_then(|c| c.turns().get(3).cloned());
    let Some(turn) = turn else { return };
    if console::lobby::send_thought(&mut s.lobby, &mut s.session, &chat, &turn).is_err() {
        return;
    }
    let Some(id) = s.session.pending().last().map(|p| p.id) else {
        return;
    };
    let console::session::Phase::Attached { stream, .. } = s.session.phase().clone() else {
        return;
    };
    s.apply_session(SessionEvent::Line {
        stream,
        line: StreamLine::Snapshot(Box::new(Snapshot {
            task: "task-2".to_string(),
            live: true,
            ..Snapshot::default()
        })),
    });
    s.apply_session(SessionEvent::PressAnswered {
        id,
        result: Ok(console::Event::default()),
    });
    let mut record = thinking();
    record.live = false;
    record.terminal = Some("interrupted".to_string());
    s.lobby.apply(LobbyEvent::Record {
        task: task.clone(),
        result: Ok(Box::new(record)),
    });
    s.route = Route::Record(task);
    s.queued.clear();
}

#[test]
fn a_thought_with_no_answer_yet_shows_its_press_off_with_the_words() {
    let mut rt = runtime(chat_unanswered);
    assert!(has(&rt, "record") && has(&rt, "chat-turn-3"));
    assert!(off(&rt, "chat-send-thought-3"));
    assert_eq!(
        words(&rt, "chat-thought-why-3"),
        "No answer yet: the thought may have landed."
    );
    click(&mut rt, "chat-send-thought-3");
    assert!(thinks(&rt).is_empty(), "a press sends nothing");
    // The thought that the brain took before stays sent.
    assert_eq!(words(&rt, "chat-sent-5"), "Sent as a thought · 09:00");
}
