//! The side panel of question chats on the Chat page (rules Q1 to Q9): at the trailing edge of the
//! page, beside the reading column, which gets narrower and is never covered (Q1). It has the
//! parts of the Build Chat tab, drawn by the Chat tab's own views (`panel/threads.rs` and
//! `panel/chat.rs`): the header with the question chat's title, New chat, the chat menu and the
//! list as a popover; the turns; the composer; the spend line and the cutoff line (Q3). Under the
//! header, one line says what the panel reads (Q4). Its ground differs from the page, and its
//! composer's placeholder says "Ask about this chat…", so the two composers do not look the same
//! (Q5). Its composer has no attach press and takes no drop. The divider at its leading edge
//! drags its width. The press in the title bar opens and closes it, and shows a dot while the
//! panel is closed and a question chat has an unread reply (Q2, Q8).

use super::panel::{chat, threads};
use super::{CHAT, quiet, seam_beside, seam_top};
use crate::state::State;
use crate::theme;
use console::chat_key::{ChatHome, ChatKey};
use console::record::about::{self as words, DIVIDER, DIVIDER_HELP, PANEL};
use console::record::panel::SidePanel;
use console::record::threads::LOADING;
use rune::{Cursor, Drag, El, Tx, col, el, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit};
use std::path::PathBuf;

/// The element keys of the question chats' own controls, each with a `\covers{control}{…}` home
/// in the guide. The header, the list, the turns and the composer are the Chat tab's.
pub const CONTROLS: &[&str] = &[
    "chat-page-about",
    "chat-about",
    "chat-about-divider",
    "about-subject",
];

/// The divider's grip: as wide as the kit's, at the panel's leading edge.
const GRIP: f32 = 6.0;
/// The press's side in the title bar, for the place of its dot.
const PRESS: f32 = 24.0;

/// The press in the title bar: the chat bubble, in the neutral face while the panel is open,
/// with a dot while it is closed and a question chat has an unread reply. `None` where the page's
/// chat can have no question chats: a lobby without `chat_about`, or a draft.
pub fn press(s: &State, k: &Kit) -> Option<El> {
    let chat = s.about_chat()?;
    let open = s.chat.about.is_open(&chat);
    let unread = !open && s.lobby.about_unread(&chat);
    let label = if unread {
        format!("{PANEL}. {}", words::UNREAD)
    } else {
        PANEL.to_string()
    };
    let mut button = IconButton::new(&CHAT)
        .variant(if open {
            IconButtonVariant::Neutral
        } else {
            IconButtonVariant::Ghost
        })
        .control_size(ControlSize::Regular)
        .label(label)
        .help(words::press_help(open, unread))
        .expanded(open)
        .on_press_tx(|s: &mut State, tx| {
            s.toggle_about(tx);
        })
        .build(k)
        .key("chat-page-about");
    if unread {
        let dot = el()
            .key("chat-page-about-dot")
            .size(7.0, 7.0)
            .radius(3.5)
            .fill(theme::tokens(k.dark).accent)
            .a11y_hidden();
        button = button.child(dot.absolute(PRESS - 6.0, -1.0));
    }
    Some(button)
}

/// The Chat page with the panel of `chat` beside its reading column, in a pane `pane` points wide:
/// the column, the seam, the panel at its drawn width.
pub fn beside(
    s: &State,
    chat: &ChatKey,
    column: El,
    pane: f32,
    k: &Kit,
    layer: &mut Vec<El>,
) -> El {
    let width = s.chat.about.shown_width(f64::from(pane)) as f32;
    row()
        .key("chat-page-split")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(col().grow(1.0).min_w(0.0).h_full().child(column))
        .child(seam_beside(k))
        .child(panel(s, chat, width, k, layer))
}

/// The panel of the question chats about `chat`, `width` points wide.
fn panel(s: &State, chat: &ChatKey, width: f32, k: &Kit, layer: &mut Vec<El>) -> El {
    let home = ChatHome::about(chat);
    let key = s.lobby.open_key(&home);
    let area = if s.lobby.threads_loading(&home) {
        col()
            .key("about-area")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .child(quiet(k, "about-threads-loading", LOADING))
    } else {
        chat::area(s, &key, false, k)
    };
    let title = s.lobby.thread_title(chat);
    let subject = text(words::subject(&title))
        .key("about-subject")
        .font(k.ty.text_xsmall)
        .color(k.c.text_muted)
        .truncate()
        .help(words::subject(&title))
        .w_full()
        .px(theme::S3)
        .py(theme::S1);
    col()
        .key("chat-about")
        .role("group")
        .label(PANEL)
        .w(width)
        .h_full()
        .min_h(0.0)
        .fill(theme::tokens(k.dark).surface)
        .child(threads::header(s, &home, k, layer))
        .child(subject)
        .child(area)
        // The foot stands as the page's foot stands (`chat::page`): its composer's foot on the
        // same line as the composer of the page beside it.
        .child(col().w_full().pb(theme::S1).child(chat::foot(
            s,
            &key,
            s.lobby.chat_state(&key),
            k,
            layer,
        )))
        .child(divider(s))
        // The seam beside the panel turns the corner along its top edge.
        .child(seam_top(k).key("chat-about-top"))
        // A question chat takes no file: a drop over the panel goes nowhere, and does not pass
        // to the page.
        .on_drop_files(|_: &mut State, _: &[PathBuf], _: &mut Tx| {})
        .accepts_files(|_| false)
        .on_drop_rejected(|_: &mut State, _: &[PathBuf], _: &mut Tx| {})
}

/// The divider's grip at the panel's leading edge: a drag sets the width between the least and
/// the most width of the session's side panel; assistive technology steps it by 8 points.
fn divider(s: &State) -> El {
    el().key("chat-about-divider")
        .role("separator")
        .label(DIVIDER)
        .help(DIVIDER_HELP)
        .range_value(
            s.chat.about.width(),
            SidePanel::MIN_WIDTH,
            SidePanel::MAX_WIDTH,
        )
        .range_step(8.0)
        .w(GRIP)
        .cursor(Cursor::ResizeColumn)
        .pin(Some(0.0), Some(0.0), None, Some(0.0))
        .on_drag(|s: &mut State, d: &mut Drag, tx: &mut Tx| s.drag_about(d, tx))
        .on_step(|s: &mut State, steps, _| s.chat.about.step(steps))
        .focusable(false)
}
