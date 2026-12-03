//! The page of an aemorph on the Chat page's place, its frame (rule A10): from the top, the name
//! with its menu (Rename, Pin or Unpin,
//! Archive) in the title bar, a composer that starts a new chat in the aemorph (A6), and the
//! section `Chats`, which lists its chats; a press opens one. With the keeper (leg C3), in the
//! order of A10, the sections Instructions and Memory between the composer and `Chats`
//! (`aemorph_texts.rs`), Changes and the keeper's spend after it (`aemorph_log.rs`), and a quiet
//! mark beside the name while the aemorph updates. With `aemorph_documents`, the section Documents
//! between Memory and `Chats` (`aemorph_documents.rs`). Also here: the press in the title bar of a chat of an
//! aemorph that names its aemorph, and the line over the composer of a new chat of an aemorph
//! that names it. The words are the library's (`console::record::aemorph`); every press goes
//! through the state.

use super::aemorphs::{AEMORPH, menu};
use super::{ARROW_UP, CHEVRON_RIGHT, capsule, heading, quiet};
use crate::state::{MenuPlace, State};
use crate::theme;
use console::chat_key::{ChatHome, ChatKey};
use console::lobby::ThreadRow;
use console::record::aemorph::{self as words, CHATS, GONE, LOADING, NO_CHATS};
use console::record::aemorph_keeper::{UPDATING_HELP, UPDATING_MARK, read_again_failed};
use console::record::chat::FIELD_LABEL;
use console::record::threads::row_time;
use rune::{El, ScrollSpec, col, el, row, text};
use rune_kit::shell::Toolbar;
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit, Spinner, TextArea};

/// The kit's padding at each side of a small press (`ControlSize::Small`).
const SMALL_PRESS_PAD: f32 = 10.0;

/// The last press of a section's head on this page: its label ends at the column's right edge,
/// as the count of `Chats` and the texts do. Its ground and its hit area reach past the column
/// by its padding.
pub(super) fn head_end(press: El) -> El {
    press.mr(-SMALL_PRESS_PAD)
}

/// The page of the aemorph `id` in the main pane.
pub fn page(s: &State, id: &str, k: &Kit) -> El {
    if s.lobby.aemorph_summary(id).is_none() {
        let words = if s.lobby.aemorphs_loading() {
            LOADING
        } else {
            GONE
        };
        return col()
            .key("aemorph-page")
            .w_full()
            .h_full()
            .center()
            .child(quiet(k, "aemorph-page-words", words).role("status"));
    }
    // With the keeper (leg C3), the texts and the log of its read, in the order of A10: the
    // composer, Instructions and Memory, Chats, then Changes and the keeper's spend.
    let read = s.lobby.aemorph_read(id).filter(|_| s.lobby.serves_keeper());
    let page = match read {
        Some(Ok(page)) => Some(page),
        _ => None,
    };
    let mut column = col()
        .key("aemorph-column")
        .w_full()
        .max_w(theme::READING_WIDTH)
        .gap(theme::S4)
        .child(composer(s, id, k));
    if let Some(Err(why)) = read {
        let words = format!("The texts could not be read: {why}");
        column = column.child(quiet(k, "aemorph-page-read-error", words));
    }
    // A later read failed: the page shows what the last read gave, and one line says why.
    if let Some(why) = s.lobby.aemorph_read_error(id).filter(|_| page.is_some()) {
        let words = read_again_failed(why);
        column = column.child(quiet(k, "aemorph-page-read-error", words));
    }
    if let Some(page) = page {
        column = column.children(super::aemorph_texts::texts(s, page, k));
    }
    // With `aemorph_documents`: the section Documents, after Memory and before Chats.
    column = column.children(super::aemorph_documents::section(s, id, k));
    column = column.child(chats(s, id, k));
    if let Some(page) = page {
        column = column.child(super::aemorph_log::changes(s, page, k));
    }
    col()
        .key("aemorph-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(
            col()
                .key("aemorph-inset")
                .w_full()
                .items_center()
                .pt(theme::S5)
                .px(32.0)
                .pb(40.0)
                .child(column),
        )
}

/// The title bar of the page: the symbol and the name at its leading end, which takes no press,
/// and the aemorph's menu at its trailing end.
pub fn toolbar(s: &State, id: &str, k: &Kit, layer: &mut Vec<El>) -> Toolbar {
    let name = s.lobby.aemorph_name(id);
    let title = row()
        .gap(theme::S1)
        .center_y()
        .child(
            rune::icon(&AEMORPH, 14.0)
                .color(k.c.text_muted)
                .a11y_hidden(),
        )
        .child(
            text(name)
                .key("aemorph-page-title")
                .role("heading")
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .truncate(),
        )
        .children(updating(s, id, k));
    let menu = menu(s, id, MenuPlace::Header, "aemorph-page-menu", k, layer);
    Toolbar::new().leading(title).trailing(menu)
}

/// The quiet mark of an aemorph whose keeper runs or waits, beside its name: a spinner and the
/// word, not colour alone. Only with the keeper.
fn updating(s: &State, id: &str, k: &Kit) -> Option<El> {
    if !s.lobby.serves_keeper() || !s.lobby.aemorph_updating(id) {
        return None;
    }
    Some(
        row()
            .key("aemorph-page-updating")
            .role("status")
            .label(UPDATING_MARK)
            .help(UPDATING_HELP)
            .gap(theme::S1)
            .pl(theme::S2)
            .center_y()
            .child(Spinner::new().size(10.0).build(k).a11y_hidden())
            .child(
                text(UPDATING_MARK)
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted)
                    .a11y_hidden(),
            ),
    )
}

/// The composer that starts a new chat in the aemorph: the reason above it when it is closed,
/// the field and Send. Return sends; Shift-Return and Option-Return make a new line. It takes no
/// file: a file goes with a question in the chat that it makes.
fn composer(s: &State, id: &str, k: &Kit) -> El {
    let name = s.lobby.aemorph_name(id);
    let draft = s.aemorphs.draft(id);
    let closed = s.lobby.page_closed(id);
    let refusal = s.lobby.page_refusal(id, &draft.text);
    let (edit, submit, press) = (id.to_string(), id.to_string(), id.to_string());
    let field = TextArea::new(&draft)
        .placeholder(words::page_placeholder(&name))
        .label(FIELD_LABEL)
        .width(None)
        .auto_grow(1, 5)
        .disabled(closed.is_some())
        .on_edit(move |s: &mut State| s.aemorphs.draft_mut(&edit))
        .on_submit(move |s: &mut State, tx| s.send_page_chat(&submit, tx))
        .build(&theme::bare(k))
        .key("aemorph-page-composer")
        .grow(1.0);
    let mut send = IconButton::new(&ARROW_UP)
        .variant(IconButtonVariant::Submit)
        .control_size(ControlSize::Large)
        .label("Send")
        .disabled(refusal.is_some())
        .on_press_tx(move |s: &mut State, tx| s.send_page_chat(&press, tx));
    if let Some(why) = &refusal {
        send = send.help(why.clone());
    }
    let body = row()
        .w_full()
        .pl(theme::S1)
        .pr(6.0)
        .py(2.0)
        .gap(theme::S2)
        .items_end()
        .child(field)
        .child(
            row()
                .pb(theme::S1)
                .child(send.build(&theme::round(k)).key("aemorph-page-send")),
        );
    col()
        .w_full()
        .gap(theme::S1)
        .children(closed.map(|why| quiet(k, "aemorph-page-reason", why)))
        .child(capsule(k, body))
}

/// The section `Chats`: its heading with the count, then one row for each chat of the aemorph,
/// in the sidebar's order. A press on a row opens the chat.
fn chats(s: &State, id: &str, k: &Kit) -> El {
    let list = s.lobby.thread_list(&ChatHome::Aemorph(id.to_string()));
    let rows: Vec<&ThreadRow> = list.shown().collect();
    let head = row()
        .w_full()
        .gap(theme::S2)
        .center_y()
        .child(heading(k, CHATS).grow(1.0))
        .child(
            text(rows.len().to_string())
                .font(theme::mono_small())
                .color(k.c.text_muted)
                .a11y_hidden(),
        );
    let mut body = col()
        .key("aemorph-page-chats")
        .role("listbox")
        .label(CHATS)
        .focus_group()
        .w_full()
        .gap(2.0);
    if rows.is_empty() {
        body = body.child(quiet(k, "aemorph-page-empty", NO_CHATS));
    }
    for r in rows {
        body = body.child(chat_row(s, r, k));
    }
    col().w_full().gap(theme::S2).child(head).child(body)
}

/// One chat on the page: its title, the time of its last activity; a press opens it.
fn chat_row(s: &State, r: &ThreadRow, k: &Kit) -> El {
    let (now, offset) = s.now();
    let when = row_time(r.last, now, offset);
    let face = row()
        .w_full()
        .h(32.0)
        .px(theme::S2)
        .gap(theme::S2)
        .center_y()
        .child(
            text(r.title.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .grow(1.0)
                .shrink()
                .a11y_hidden(),
        )
        .child(
            text(when.clone())
                .font(theme::mono_small())
                .color(k.c.text_muted)
                .a11y_hidden(),
        );
    let label = if when.is_empty() {
        r.title.clone()
    } else {
        format!("{}, {when}", r.title)
    };
    let opened = r.key.clone();
    k.interactive(
        face.key(format!("aemorph-page-chat-{}", r.key.thread))
            .role("option")
            .label(label)
            .radius(theme::BADGE_RADIUS)
            .on_press_tx(move |s: &mut State, tx| s.open_thread(&opened, tx)),
    )
}

/// The title bar's leading end for a chat of an aemorph: a press with the aemorph's symbol and
/// name, which opens its page, a chevron, then the chat's `title`. Any other chat keeps its
/// title alone.
pub fn crumb(s: &State, key: &ChatKey, title: El, k: &Kit) -> El {
    let ChatHome::Aemorph(id) = &key.home else {
        return title;
    };
    let name = s.lobby.aemorph_name(id);
    let face = row()
        .gap(theme::S1)
        .center_y()
        .max_w(200.0)
        .px(theme::S1)
        .py(2.0)
        .child(
            rune::icon(&AEMORPH, 14.0)
                .color(k.c.text_muted)
                .a11y_hidden(),
        )
        .child(
            text(name.clone())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .truncate()
                .shrink(),
        );
    let opened = id.clone();
    let press = super::press_row(
        k,
        "chat-page-aemorph",
        words::crumb(&name),
        face,
        move |s, tx| s.open_aemorph(&opened, tx),
    )
    .help(words::row_help(&name))
    .shrink();
    row()
        .gap(2.0)
        .center_y()
        .shrink()
        .child(press)
        .child(
            rune::icon(&CHEVRON_RIGHT, 10.0)
                .color(k.c.text_faint)
                .a11y_hidden(),
        )
        .child(title.shrink())
}

/// The line over the composer of a new chat of an aemorph, before its first send: the symbol and
/// the aemorph's name. `None` for any other chat.
pub fn draft_name(s: &State, key: &ChatKey, k: &Kit) -> Option<El> {
    let ChatHome::Aemorph(id) = &key.home else {
        return None;
    };
    if !s.lobby.is_draft(key) {
        return None;
    }
    let name = s.lobby.aemorph_name(id);
    let line = row()
        .key("aemorph-draft-name")
        .role("note")
        .label(words::draft_name_help(&name))
        .help(words::draft_name_help(&name))
        .w_full()
        .max_w(theme::READING_WIDTH)
        .px(theme::S3 + theme::S1)
        .gap(theme::S1)
        .center_y()
        .child(
            rune::icon(&AEMORPH, 14.0)
                .color(k.c.text_muted)
                .a11y_hidden(),
        )
        .child(
            text(words::draft_name(&name))
                .font(k.ty.ui_medium)
                .color(k.c.text_muted)
                .truncate()
                .a11y_hidden(),
        )
        .child(el().grow(1.0).a11y_hidden());
    Some(line)
}
