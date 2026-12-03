//! The Chat tab (R1 to R42, R45 to R50): a top-down transcript
//! over a composer pinned at the panel's foot. The operator's turns are the flow's bubbles at
//! the right; the seat's are flat rows with a meta line, the proposed thought as a quote with
//! one press, and a failed call's reason with Try again. A question shows at once, with a
//! waiting row under it. A seat reply is markdown (`views/reply.rs`); with `chat_stream` it grows
//! in place under a running mark, and a stream that breaks keeps its text with the cut words
//! (S24 to S30, S35 to S37). Each reply has an action row: Copy, and Ask
//! again on the newest; the newest question has Edit (S38 to S43). The turns are virtual rows.
//! With `chat_threads` the tab shows one thread of the session at a time, under the header of
//! `panel/threads.rs`; each thread keys its own transcript. The Chat page of Chat mode draws one
//! chat of the chat home with the same parts at the reading width (`page`), and its side panel
//! draws one question chat with them (`views/chat_about.rs`), each key under its own `place`. The
//! words, the refusals and the levels are the library's
//! (`console::lobby` and `console::record::chat`); every press goes through the state, which goes
//! through the library.

use super::super::session_page::Page;
use super::super::{ARROW_UP, BY_MARK, attach, capsule, flow, quiet, reply};
use super::{block, threads};
use crate::state::{State, place, transcript_of, turn_key_of};
use crate::theme;
use console::attach::Composer;
use console::chat_key::{ChatHome, ChatKey, FileStore};
use console::lobby::{Chat, ChatPhase, ThoughtSend, proposed_thought, thought_refusal};
use console::models::ChatTurn;
use console::record::chat::{
    self as words, ASK_AGAIN, ASK_AGAIN_HELP, EDIT, EDIT_HELP, FIELD_LABEL, JUMP, NO_ANSWER_YET,
    OLDER, PLACEHOLDER, SCOPE, SEAT_SAID, SEND_THOUGHT, SENDING, TRY_AGAIN, YOU_SAID, copy_text,
};
use console::record::markdown::{Block, BlockKind};
use console::record::panel::SidePanel;
use console::record::threads::LOADING;
use console::record::{about, aemorph, modes};
use rune::{El, GrowthSpec, LiveRegion, ScrollSpec, Spring, col, edge, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Spinner, TextArea,
};
use std::borrow::Cow;

pub(super) fn chat(s: &State, p: &Page, k: &Kit, layer: &mut Vec<El>) -> El {
    let home = ChatHome::Session(p.task.clone());
    let chat = s.lobby.open_key(&home);
    let state = s.lobby.chat_state(&chat);
    let area = if s.lobby.threads_loading(&home) {
        col()
            .key("chat-area")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .child(quiet(k, "chat-threads-loading", LOADING))
    } else {
        area(s, &chat, false, k)
    };
    let panel = col()
        .key("panel-chat")
        .w_full()
        .h_full()
        .min_h(0.0)
        .children(
            s.lobby
                .serves_threads()
                .then(|| threads::header(s, &home, k, layer)),
        )
        .child(area)
        .child(foot(s, &chat, state, k, layer));
    // A drop over the chat panel attaches to the chat's composer, not to the thought's.
    attach::drop_target(panel, s, &Composer::Chat(chat))
}

/// The transcript of `chat` with the line over it and Jump to latest. The conversation keys its
/// own part of the tree: a thread that comes into view is a new transcript, which takes its place
/// from the state (`State::follow_place`). `reading`: the turns sit at the reading width, centred
/// (the Chat page); else they fill the panel.
pub(crate) fn area(s: &State, chat: &ChatKey, reading: bool, k: &Kit) -> El {
    let state = s.lobby.chat_state(chat);
    col()
        .key(part(chat, "area"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .children(older(chat, state, k))
        .child(
            col()
                .key(part(chat, &format!("thread-{}", chat.thread)))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(transcript(s, chat, reading, k)),
        )
        .children((!s.chat.at_bottom(chat)).then(|| jump(chat, k)))
}

/// The Chat page of Chat mode: one conversation of the chat home or of an aemorph at the reading
/// width, centred (`theme::READING_WIDTH`), the composer and its spend line at its foot, and
/// `above` over the foot (the name line of a new chat of an aemorph). The turns, the composer and
/// the actions are the Chat tab's; a reply of the chat home has no proposed thought.
pub(crate) fn page(
    s: &State,
    chat: &ChatKey,
    above: Option<El>,
    k: &Kit,
    layer: &mut Vec<El>,
) -> El {
    let state = s.lobby.chat_state(chat);
    let foot = foot(s, chat, state, k, layer).max_w(theme::READING_WIDTH);
    let page = col()
        .key("chat-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(area(s, chat, true, k))
        .child(
            col()
                .w_full()
                .items_center()
                .pb(theme::S1)
                .children(above)
                .child(foot),
        );
    attach::drop_target(page, s, &Composer::Chat(chat.clone()))
}

/// The key of `name` in the views of `chat`: `chat-<name>`, or `about-<name>` in the side panel.
fn part(chat: &ChatKey, name: &str) -> String {
    format!("{}-{name}", place(&chat.home))
}

/// The faint first line when the transcript holds the bound (R50). It stays over the turns,
/// outside the virtual rows, so it shows whatever turns are built.
fn older(chat: &ChatKey, state: Option<&Chat>, k: &Kit) -> Option<El> {
    let full = words::older_shown(state.and_then(Chat::log).map_or(0, |l| l.turns.len()));
    full.then(|| {
        text(OLDER)
            .key(part(chat, "older"))
            .font(k.ty.text_xsmall)
            .color(k.c.text_muted)
            .px(theme::S3)
            .pt(theme::S2)
    })
}

/// One row of the transcript, in its order: the empty state, or the turns; then the waiting row
/// and a failed read.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Row {
    Empty,
    Turn(usize),
    /// The waiting row, keyed as the turn that its reply becomes: the reply lands in the row
    /// that the window holds, so its top can be placed in the same commit (R14).
    Waiting(usize),
    ReadError,
}

impl Row {
    /// The rows of `chat`'s transcript now.
    fn all(s: &State, chat: &ChatKey) -> Vec<Row> {
        let state = s.lobby.chat_state(chat);
        let turns = state.map_or(0, Chat::turn_count);
        let mut rows = Vec::with_capacity(turns + 3);
        if turns == 0 {
            rows.push(Row::Empty);
        } else {
            rows.extend((0..turns).map(Row::Turn));
        }
        if state.and_then(Chat::waiting_since).is_some() {
            rows.push(Row::Waiting(turns));
        }
        if state.and_then(Chat::read_error).is_some() {
            rows.push(Row::ReadError);
        }
        rows
    }

    fn key(self, chat: &ChatKey) -> String {
        match self {
            Row::Empty => part(chat, "empty"),
            Row::Turn(index) | Row::Waiting(index) => turn_key_of(chat, index),
            Row::ReadError => part(chat, "read-error"),
        }
    }
}

/// A row's height before it mounts.
const ROW_ESTIMATE: f32 = 72.0;

/// The scroll view of the turns: a log that announces what it gains, opened at its newest turn,
/// still for a reader who scrolled up (R12, R15, R17, R45, R46). The rows are virtual rows, as
/// the reader's sections are: a long transcript builds only the turns near the screen.
fn transcript(s: &State, chat: &ChatKey, reading: bool, k: &Kit) -> El {
    let chat = chat.clone();
    let count = Row::all(s, &chat).len();
    let (first, widest) = if reading {
        (theme::READING_WIDTH, theme::READING_WIDTH)
    } else {
        (SidePanel::DEFAULT_WIDTH as f32, f32::INFINITY)
    };
    let turns = part(&chat, "turns");
    let width = rune::memo::layout_with(&turns, |r| r[2])
        .unwrap_or(first)
        .min(widest)
        - 2.0 * theme::S3;
    let bubble = (width * flow::BUBBLE_SHARE).max(120.0);
    let (keyed, built, kit) = (chat.clone(), chat.clone(), k.clone());
    let rows = col()
        .key(turns)
        .w_full()
        // A turn takes its height at once: a reply's top lands where `follow_chat` puts it.
        .growth(GrowthSpec {
            spring: Spring::NONE,
            edge: edge::NO_MASK,
        })
        .virtual_rows(
            count,
            ROW_ESTIMATE,
            move |s: &State, i| {
                let rows = Row::all(s, &keyed);
                Cow::Owned(
                    rows.get(i)
                        .map_or_else(|| part(&keyed, &format!("row-{i}")), |r| r.key(&keyed)),
                )
            },
            move |s: &State, i| {
                let rows = Row::all(s, &built);
                let row = rows.get(i).copied().unwrap_or(Row::Empty);
                let el = draw(s, &built, row, bubble, width, &kit)
                    .px(theme::S3)
                    .arrives_whole();
                let el = if i == 0 { el.pt(theme::S3) } else { el };
                let el = if i + 1 == rows.len() {
                    el.pb(theme::S3)
                } else {
                    el
                };
                // On the Chat page each row sits in the middle, at the reading width.
                if reading {
                    col()
                        .w_full()
                        .items_center()
                        .child(el.max_w(theme::READING_WIDTH))
                } else {
                    el
                }
            },
        );
    let watched = chat.clone();
    let place = s.chat.place(&chat).cloned();
    col()
        .key(transcript_of(&chat))
        .role("log")
        .label("Chat transcript")
        .live_region(LiveRegion::Polite)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: true })
        .scroll_anchor()
        .on_at_bottom(move |s: &mut State, at| s.transcript_at_bottom(&watched, at))
        .on_scroll_offset(move |at| {
            if let Some(place) = &place {
                place.set(at.offset[1]);
            }
        })
        .child(rows)
}

/// One row of the transcript, in a column `width` points wide.
fn draw(s: &State, chat: &ChatKey, row: Row, bubble: f32, width: f32, k: &Kit) -> El {
    let state = s.lobby.chat_state(chat);
    match row {
        Row::Empty => empty(s, chat, k),
        Row::Turn(index) => match state.and_then(|c| c.turn(index)) {
            Some(turn) if turn.is_operator() => operator(s, chat, index, &turn, bubble, k),
            Some(turn) => seat(s, chat, index, &turn, width, k),
            None => col().key(turn_key_of(chat, index)),
        },
        Row::Waiting(_) => {
            let since = state.and_then(Chat::waiting_since).unwrap_or(s.now().0);
            let status = state.and_then(Chat::status);
            col()
                .w_full()
                .child(waiting(chat, s.now().0 - since, status, k))
        }
        Row::ReadError => text(format!(
            "The transcript could not be read: {}",
            state.and_then(Chat::read_error).unwrap_or_default()
        ))
        .key(part(chat, "read-error"))
        .font(k.ty.text_xsmall)
        .color(k.c.text_muted)
        .wrap()
        .pt(theme::S2),
    }
}

/// Before the first turn: the mark and the scope line, in the middle of the transcript (R42). A
/// chat of the chat home reads no record: its one line says that it keeps its own context. A
/// chat of an aemorph's says that it starts with the aemorph's instructions and memory. A
/// question chat's says that it reads the chat and does not add to it (Q4).
fn empty(s: &State, chat: &ChatKey, k: &Kit) -> El {
    let tall = rune::memo::layout_with(&transcript_of(chat), |r| r[3] - 2.0 * theme::S3);
    let (key, words) = match chat.home {
        ChatHome::Home => ("chat-draft-line", modes::DRAFT_LINE),
        ChatHome::Aemorph(_) => ("aemorph-draft-line", aemorph::DRAFT_LINE),
        ChatHome::Session(_) => ("chat-scope", SCOPE),
        ChatHome::About(_) => ("about-empty-line", about::EMPTY),
    };
    col()
        .key(part(chat, "empty"))
        .w_full()
        .min_h(tall.unwrap_or(0.0).max(0.0))
        .center()
        .gap(theme::S2)
        .px(theme::S2)
        .children(s.brand.as_ref().and_then(|b| b.mark(28.0)))
        .child(
            text(words)
                .key(key)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap(),
        )
}

/// The space above a turn: `S2` between a question and its reply, `S3` between two exchanges
/// (R5).
fn above(index: usize, operator: bool) -> f32 {
    match (index, operator) {
        (0, _) => 0.0,
        (_, true) => theme::S3,
        (_, false) => theme::S2,
    }
}

/// The operator's turn: the flow's bubble at the right, no visible label (R1, R4), the chips of
/// the files that it named under it (S21), and on the newest question
/// Edit (S43).
fn operator(s: &State, chat: &ChatKey, index: usize, turn: &ChatTurn, bubble: f32, k: &Kit) -> El {
    let key = turn_key_of(chat, index);
    let edit = s.lobby.chat_state(chat).and_then(Chat::edit);
    let edit = edit.filter(|(at, _)| *at == index).map(|_| {
        let chat = chat.clone();
        let press = reply::action(
            part(&chat, "edit"),
            &reply::EDIT,
            EDIT,
            EDIT_HELP.to_string(),
            false,
            move |s: &mut State, _| s.edit_chat(&chat),
            k,
        );
        row()
            .w_full()
            .justify_end()
            .child(reply::actions(format!("{key}-actions"), vec![press]))
    });
    col()
        .key(key.clone())
        .role("group")
        .label(YOU_SAID)
        .w_full()
        .child(flow::bubble_row(
            format!("{key}-text"),
            turn.text.clone().unwrap_or_default(),
            bubble,
            above(index, true),
            k,
        ))
        .children(attach::sent(s, &FileStore::of(chat), &turn.files, &key, k))
        .children(edit)
}

/// The seat's turn: a flat row the width of the panel with its meta line; the reply in
/// markdown, or a failed call's reason; the cut words of a stream that broke; the proposed
/// thought and its press; Try again when it is the last seat turn and it failed or was cut; the
/// action row. One group with one label (R2, R3, R6, R18 to R25, R38 to R40, R47; S28, S35, S36,
/// S38 to S42, S47). While the reply streams, the meta line has the running mark, and only the
/// group's label reaches assistive technology: the whole reply is announced once, at its end.
/// `width`: the column, which an inline formula must fit to sit in its line.
fn seat(s: &State, chat: &ChatKey, index: usize, turn: &ChatTurn, width: f32, k: &Kit) -> El {
    let (_, offset) = s.now();
    let key = turn_key_of(chat, index);
    let state = s.lobby.chat_state(chat);
    let streaming = state
        .and_then(Chat::streaming)
        .is_some_and(|(at, _)| at == index);
    let cut = state.and_then(Chat::cut).filter(|(at, _)| *at == index);
    let retry = state
        .and_then(Chat::retry)
        .is_some_and(|(at, _)| at == index);
    let mut meta = row()
        .key(format!("{key}-head"))
        .gap(theme::S1)
        .center_y()
        .child(
            text(words::meta(turn, offset))
                .key(format!("{key}-meta"))
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted),
        );
    if streaming {
        meta = meta.child(
            Spinner::new()
                .size(10.0)
                .build(k)
                .key(part(chat, "running")),
        );
    }
    let body = if turn.failed() {
        text(words::failed(turn.error.as_deref()))
            .font(k.ty.ui)
            .color(k.c.warning.fg)
            .key(format!("{key}-text"))
            .selectable(true)
            .selection_color(k.selection())
            .wrap()
    } else {
        let source = turn.text.clone().unwrap_or_default();
        reply::markdown(&format!("{key}-text"), &source, streaming, width, k)
    };
    let (meta, body) = if streaming {
        (meta.a11y_hidden(), body.a11y_hidden())
    } else {
        (meta, body)
    };
    col()
        .key(key.clone())
        .role("group")
        .label(if streaming {
            words::ANSWERING
        } else {
            SEAT_SAID
        })
        .w_full()
        .gap(theme::S1)
        .pt(above(index, false))
        .child(meta)
        .child(body)
        .children(cut.map(|(_, words)| {
            text(words)
                .key(part(chat, "cut"))
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted)
                .wrap()
        }))
        .children(proposed_thought(chat, turn).map(|think| thought(s, chat, index, turn, think, k)))
        .children(retry.then(|| try_again(s, chat, k)))
        .children(
            (!streaming)
                .then(|| seat_actions(s, chat, index, turn, k))
                .flatten(),
        )
        // A chat of an aemorph with the keeper: what the keeper changed after this reply (A13).
        .children(super::super::aemorph_log::chat_line(s, chat, index, k))
}

/// The action row under a seat reply (S38 to S42): Copy on each reply with words, and Ask again
/// on the newest reply, off with Send's reason when Send is refused.
fn seat_actions(s: &State, chat: &ChatKey, index: usize, turn: &ChatTurn, k: &Kit) -> Option<El> {
    let key = turn_key_of(chat, index);
    let mut presses: Vec<El> = copy_text(turn)
        .map(|text| reply::copy(part(chat, &format!("copy-{index}")), text.to_string(), k))
        .into_iter()
        .collect();
    let newest = s.lobby.chat_state(chat).and_then(Chat::ask_again);
    if newest.is_some_and(|(at, _, _)| at == index) {
        let refusal = s.lobby.ask_again_refusal(chat).map(|r| r.words());
        let chat = chat.clone();
        presses.push(reply::action(
            part(&chat, "ask-again"),
            &reply::ASK_AGAIN,
            ASK_AGAIN,
            refusal
                .clone()
                .unwrap_or_else(|| ASK_AGAIN_HELP.to_string()),
            refusal.is_some(),
            move |s: &mut State, tx| s.ask_again(&chat, tx),
            k,
        ));
    }
    (!presses.is_empty()).then(|| reply::actions(format!("{key}-actions"), presses))
}

/// The proposed thought: the quote shape of the panel's blocks, then one press that is always
/// there, or the line that says it went.
fn thought(s: &State, chat: &ChatKey, index: usize, turn: &ChatTurn, think: &str, k: &Kit) -> El {
    let quote = Block {
        kind: BlockKind::Quote,
        text: think.to_string(),
        plain: think.to_string(),
    };
    let (_, offset) = s.now();
    let action = match s.lobby.thought_state(&s.session, chat, turn) {
        Some(ThoughtSend::Sent { when }) => text(words::sent(when, offset))
            .key(format!("chat-sent-{index}"))
            .font(k.ty.text_xsmall)
            .color(k.c.text_muted),
        Some(ThoughtSend::Sending { .. }) => sending(index, k),
        other => {
            let refusal = thought_refusal(&s.lobby, &s.session, chat, turn);
            let (chat, turn) = (chat.clone(), turn.clone());
            let button = Button::new(SEND_THOUGHT)
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .disabled(refusal.is_some())
                .help(refusal.clone().unwrap_or_else(|| {
                    "Send it to the session as your thought: the thinker reads it".to_string()
                }))
                .on_press_tx(move |s: &mut State, tx| s.send_chat_thought(&chat, &turn, tx))
                .build(k)
                .key(format!("chat-send-thought-{index}"));
            let why = match (other, refusal) {
                (Some(ThoughtSend::Failed { reason }), _) => Some(words::not_sent(&reason)),
                (Some(ThoughtSend::Unconfirmed), _) => Some(NO_ANSWER_YET.to_string()),
                (_, Some(why)) => Some(words::unavailable(&why)),
                _ => None,
            };
            col()
                .w_full()
                .gap(theme::S1)
                .child(row().child(button))
                .children(why.map(|why| {
                    text(why)
                        .key(format!("chat-thought-why-{index}"))
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_muted)
                        .wrap()
                }))
        }
    };
    col()
        .key(format!("chat-thought-{index}"))
        .w_full()
        .gap(theme::S1)
        .pt(theme::S1)
        .child(block(index, &quote, k).key(format!("chat-think-{index}")))
        .child(action)
}

/// The thought's press while it is on its way: off at once, so it never sends twice (R22).
fn sending(index: usize, k: &Kit) -> El {
    row().child(
        Button::new(SENDING)
            .variant(ButtonVariant::Neutral)
            .control_size(ControlSize::Small)
            .disabled(true)
            .help("The thought is on its way to the brain")
            .build(k)
            .key(format!("chat-send-thought-{index}")),
    )
}

/// Try again on the last seat turn when it failed: off, with Send's reason, whenever Send is
/// refused (R39, R40).
fn try_again(s: &State, chat: &ChatKey, k: &Kit) -> El {
    let refusal = s.lobby.retry_refusal(chat).map(|r| r.words());
    let key = part(chat, "retry");
    let chat = chat.clone();
    row().pt(theme::S1).child(
        Button::new(TRY_AGAIN)
            .variant(ButtonVariant::Neutral)
            .control_size(ControlSize::Small)
            .disabled(refusal.is_some())
            .help(refusal.unwrap_or_else(|| "Ask the same question again: it spends".to_string()))
            .on_press_tx(move |s: &mut State, tx| s.retry_chat(&chat, tx))
            .build(k)
            .key(key),
    )
}

/// The seat's place while it answers: the indeterminate mark and the words, then the elapsed
/// time from the tenth second (R8, R9). With `chat_web`, the words of what the seat does take the
/// place of the words, on one line. Only the words go to assistive technology (R46): the log
/// announces a new status once.
fn waiting(chat: &ChatKey, elapsed: f64, status: Option<String>, k: &Kit) -> El {
    let shown = words::waiting(elapsed);
    let time = shown
        .strip_prefix(words::ANSWERING)
        .unwrap_or("")
        .to_string();
    row()
        .key(part(chat, "waiting"))
        .w_full()
        .gap(theme::S2)
        .pt(theme::S2)
        .center_y()
        .child(Spinner::new().size(12.0).build(k).a11y_hidden())
        .child(
            row()
                .grow(1.0)
                .shrink()
                .child(
                    text(status.unwrap_or_else(|| words::ANSWERING.to_string()))
                        .key(part(chat, "waiting-words"))
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .truncate()
                        .shrink(),
                )
                .children((!time.is_empty()).then(|| {
                    text(time)
                        .key(part(chat, "waiting-time"))
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .a11y_hidden()
                })),
        )
}

/// Jump to latest, over the transcript's foot, while the reader is not at the newest turn (R15,
/// R16).
fn jump(chat: &ChatKey, k: &Kit) -> El {
    let key = part(chat, "jump");
    let chat = chat.clone();
    row()
        .key(format!("{key}-row"))
        .w_full()
        .justify_center()
        .pin(Some(0.0), None, Some(0.0), Some(theme::S2))
        .child(
            Button::new(JUMP)
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .help("Show the newest turn")
                .on_press_tx(move |s: &mut State, tx| s.jump_to_latest(&chat, tx))
                .build(k)
                .key(key),
        )
}

/// The foot: one reason above the field when the composer is closed, or the last question's
/// refusal (R31, R41); the line of the seat's context, in the warning hue, when the chat is near
/// the cutoff or past it (`words::context_line`); the composer (R26 to R30, R33); the spend line
/// (R34 to R37), also `$0.00` of its home's cap for a chat that spent nothing yet
/// (`Lobby::spend_line`).
pub(crate) fn foot(
    s: &State,
    chat: &ChatKey,
    state: Option<&Chat>,
    k: &Kit,
    layer: &mut Vec<El>,
) -> El {
    let closed = s.lobby.composer_refusal(chat);
    let idle = state.is_none_or(|c| c.phase() == &ChatPhase::Idle);
    let line = match &closed {
        Some(why) => Some(why.words()),
        None if idle => state
            .and_then(Chat::last_outcome)
            .and_then(|(_, outcome)| outcome.words()),
        None => None,
    };
    let spend = s.lobby.spend_line(chat);
    let context = state
        .and_then(Chat::log)
        .and_then(|l| words::context_line(l.context_turns, l.context_left, l.context_cut));
    let t = theme::tokens(k.dark);
    col()
        .key(part(chat, "foot"))
        .w_full()
        .px(theme::S3)
        .pt(theme::S2)
        .pb(theme::S2)
        .gap(theme::S1)
        .children(line.map(|why| quiet(k, &part(chat, "reason"), why)))
        .children(context.map(|words| {
            quiet(k, &part(chat, "context"), words).color(theme::readable(t.warning, k.dark))
        }))
        .child(composer(s, chat, closed.is_some(), k, layer))
        .children(spend.map(|line| {
            let ink = if line.warns() {
                theme::readable(t.warning, k.dark)
            } else {
                k.c.text_muted
            };
            row().w_full().justify_end().child(
                text(line.text)
                    .key(part(chat, "spend"))
                    .font(theme::mono_small())
                    .color(ink)
                    .help(if chat.task().is_none() {
                        modes::SPEND_HELP
                    } else if s.lobby.serves_threads() {
                        "What this chat spent, of its own cap. It is booked apart from the session's ceiling."
                    } else {
                        "What this session's chat spent, of its cap. It is booked apart from the session's ceiling."
                    }),
            )
        }))
}

/// The `controls::think` shape: the capsule, the attach press as the Protean mark at its leading
/// end where the composer takes files, the field that grows from one to five lines, and the Send
/// circle. Return sends; Shift-Return and Option-Return make a new line (R28). A closed composer
/// turns off the field and Send both (R33).
fn composer(s: &State, chat: &ChatKey, closed: bool, k: &Kit, layer: &mut Vec<El>) -> El {
    let draft = s.chat.draft(chat);
    let asked = Composer::Chat(chat.clone());
    let refusal = s.lobby.chat_refusal(chat, &draft.text).map(|r| r.words());
    let (edit, submit, press) = (chat.clone(), chat.clone(), chat.clone());
    let field = TextArea::new(&draft)
        .placeholder(match chat.home {
            ChatHome::Home | ChatHome::Aemorph(_) => modes::PLACEHOLDER,
            ChatHome::Session(_) => PLACEHOLDER,
            ChatHome::About(_) => about::PLACEHOLDER,
        })
        .label(FIELD_LABEL)
        .width(None)
        .auto_grow(1, 5)
        .disabled(closed)
        .on_edit(move |s: &mut State| s.chat.draft_mut(&edit))
        .on_submit(move |s: &mut State, tx| s.send_chat(&submit, tx))
        .build(&theme::bare(k))
        .key(part(chat, "composer"))
        .grow(1.0);
    let mut send = IconButton::new(&ARROW_UP)
        .variant(IconButtonVariant::Submit)
        .control_size(ControlSize::Large)
        .label("Send")
        .disabled(refusal.is_some())
        .on_press_tx(move |s: &mut State, tx| s.send_chat(&press, tx));
    if let Some(why) = refusal {
        send = send.help(why);
    }
    // The attach press is the Protean mark, placed as the run indicator in the thought composer.
    let attach_press = attach::mark_press(s, &asked, k, layer);
    let marked = attach_press.is_some();
    let main = row()
        .key(part(chat, "composer-row"))
        .w_full()
        .pl(if marked { 6.0 } else { theme::S1 })
        .pr(6.0)
        .py(2.0)
        .gap(if marked { 2.0 } else { theme::S2 })
        .items_end()
        .children(attach_press.map(|a| row().pb(theme::S1).child(a)))
        .child(if marked { field.pl(BY_MARK) } else { field })
        .child(
            row()
                .pb(theme::S1)
                .child(send.build(&theme::round(k)).key(part(chat, "send"))),
        );
    let above: Vec<El> = attach::drop_words(s, &asked, k)
        .into_iter()
        .chain(attach::chips(s, &asked, k))
        .collect();
    let body = if above.is_empty() {
        main
    } else {
        col()
            .key(part(chat, "capsule"))
            .w_full()
            .children(above)
            .child(main)
    };
    attach::highlight(capsule(k, body), s, &asked, k)
}
