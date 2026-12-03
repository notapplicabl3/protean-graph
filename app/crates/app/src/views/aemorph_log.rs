//! The change log of an aemorph on its page, and the line under a reply that the keeper changed
//! (rules A13 to A18). The section `Changes` lists the log's
//! rows, newest first: the time, who (`Keeper` or `You`), what changed, the keeper's why in one
//! line, the chat as a link and the cost. A row with no change shows only on `Show all runs`. A
//! press on a row opens its change: the text of before with each removed part in the danger hue
//! and struck through, and the text of after with each added part in the success hue and
//! underlined, so no part is marked by colour alone; at its top, one press for each text that it
//! changed puts the text of before back, as a new row, with no dialog. Under the list, the
//! keeper's spend as one sum. With `aemorph_steer`, a row of kind `steer` has its own parts and
//! shows also when it changed nothing, and its opened change has the operator's words
//! (`aemorph_steer.rs`). The rows, the words and the parts are the library's
//! (`console::record::aemorph_keeper`, `console::record::aemorph_steer`, `console::record::diff`);
//! every press goes through the state.

use super::aemorphs::AEMORPH;
use super::{chevron, heading, quiet};
use crate::state::{State, change_key};
use crate::theme;
use console::chat_key::{ChatHome, ChatKey, ThreadId};
use console::models::aemorph::{Aemorph, AemorphEntry, AemorphLogRow, AemorphText};
use console::record::aemorph_keeper::{
    self as words, AFTER, BEFORE, CHANGE_LOADING, CHANGES, NO_CHANGES, ROW_HELP, SHOW_ALL,
    SHOW_CHANGE, SHOW_CHANGE_HELP, SHOW_CHANGES,
};
use console::record::aemorph_steer as steering;
use console::record::diff::{self, Line};
use console::record::pointers;
use rune::{El, Span, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

/// The element keys of the controls of leg C3 (the sheet, the head's press and the empty row,
/// the texts, the log, the line under a reply, the updating marks), each with a
/// `\covers{control}{…}` home in the guide.
pub const CONTROLS: &[&str] = &[
    "aemorph-group-new",
    "aemorph-empty-new",
    "aemorph-sheet-name",
    "aemorph-sheet-about",
    "aemorph-sheet-move",
    "aemorph-sheet-create",
    "aemorph-updating",
    "aemorph-page-updating",
    "aemorph-instructions",
    "aemorph-memory",
    "aemorph-instructions-edit",
    "aemorph-memory-edit",
    "aemorph-memory-field",
    "aemorph-memory-count",
    "aemorph-memory-save",
    "aemorph-memory-cancel",
    "aemorph-changes",
    "aemorph-changes-all",
    "aemorph-change-row",
    "aemorph-change-chat",
    "aemorph-change-open",
    "aemorph-change-restore-memory",
    "aemorph-keeper-spend",
    "aemorph-chat-change",
    "aemorph-chat-show-change",
];

/// The section `Changes` and the keeper's spend under it.
pub fn changes(s: &State, page: &Aemorph, k: &Kit) -> El {
    let id = page.id.as_str();
    let all = s.aemorphs.page.all_runs.contains(id);
    let opened = s.lobby.opened_change(id);
    // With `aemorph_steer`, a steer row shows also when it changed nothing or failed.
    let steer = s.lobby.serves_steer();
    let rows = steering::shown_rows(&page.log, all, opened, steer);
    let hidden = steering::hidden(&page.log, steer);
    let mut head = row()
        .w_full()
        .gap(theme::S2)
        .center_y()
        .child(heading(k, CHANGES).grow(1.0));
    if hidden > 0 || all {
        let toggled = id.to_string();
        head = head.child(super::aemorph_page::head_end(
            Button::new(if all { SHOW_CHANGES } else { SHOW_ALL })
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .help(if all {
                    "Hide the runs of the keeper that changed no text".to_string()
                } else {
                    format!("Also show the {hidden} runs of the keeper that changed no text")
                })
                .on_press(move |s: &mut State| s.toggle_all_runs(&toggled))
                .build(k)
                .key("aemorph-changes-all"),
        ));
    }
    let mut list = col()
        .key("aemorph-changes")
        .role("list")
        .label(CHANGES)
        .w_full()
        .gap(2.0);
    if rows.is_empty() {
        list = list.child(quiet(k, "aemorph-changes-empty", NO_CHANGES));
    }
    for r in rows {
        list = list.child(log_row(s, page, r, opened == Some(r.n), k));
    }
    let spend = page.keeper_usd.map(|usd| {
        text(words::spend(usd))
            .key("aemorph-keeper-spend")
            .font(k.ty.text_xsmall)
            .color(k.c.text_muted)
            .help("Each call of the keeper spends. Its cost is in its row, and never in a chat's spend.")
    });
    col()
        .w_full()
        .gap(theme::S2)
        .child(head)
        .child(list)
        .children(spend)
}

/// One row of the log, on one line: a press that opens its change (the time, who, what changed,
/// the keeper's why), then the chat as a link and the cost at its end; under it, its change while
/// it is open.
fn log_row(s: &State, page: &Aemorph, r: &AemorphLogRow, open: bool, k: &Kit) -> El {
    let (now, offset) = s.now();
    let t = theme::tokens(k.dark);
    let face = row()
        .w_full()
        .h(30.0)
        .px(theme::S2)
        .gap(theme::S2)
        .center_y()
        .child(chevron(k, open))
        .child(
            text(words::when(r, now, offset))
                .font(theme::mono_small())
                .color(k.c.text_muted)
                .a11y_hidden(),
        );
    // A row of kind `steer` has its own parts (`aemorph_steer.rs`).
    let (face, label) = match super::aemorph_steer::row_parts(s, r, k) {
        Some(parts) => (face.children(parts), steering::row_label(r, now, offset)),
        None => (keeper_parts(face, r, k), words::row_label(r, now, offset)),
    };
    let (opened, n) = (page.id.clone(), r.n);
    let mut option = k
        .interactive(
            face.key("aemorph-change-row")
                .role("button")
                .label(label)
                .help(ROW_HELP)
                .expanded(open)
                .radius(theme::BADGE_RADIUS)
                .on_press(move |s: &mut State| s.toggle_change(&opened, n)),
        )
        .grow(1.0)
        .shrink()
        .min_w(0.0);
    if open {
        option = option.fill(t.selection);
    }
    // The costs line up at the end, and a row of the operator keeps the place empty.
    let cost = row().w(44.0).justify_end().child(
        text(words::cost(r).unwrap_or_default())
            .font(theme::mono_small())
            .color(k.c.text_muted)
            .a11y_hidden(),
    );
    let line = row()
        .w_full()
        .gap(theme::S2)
        .center_y()
        .child(option)
        .children(chat_link(s, &page.id, r, k))
        .child(cost);
    let mut body = col().key(change_key(r.n)).w_full().gap(2.0).child(line);
    if open {
        body = body.child(opened_change(s, &page.id, r, k));
    }
    body
}

/// The parts of a row after its time: who, what changed, and the keeper's why in one line.
fn keeper_parts(face: El, r: &AemorphLogRow, k: &Kit) -> El {
    face.child(
        text(words::who(r))
            .font(k.ty.ui_medium)
            .color(k.c.text_base)
            .a11y_hidden(),
    )
    .child(
        text(words::what(r))
            .font(k.ty.ui)
            .color(k.c.text_base)
            .a11y_hidden(),
    )
    .child(
        text(words::why_line(r))
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .truncate()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .a11y_hidden(),
    )
}

/// The chat of a row, as a link with its title: a press opens it at the exchange's message.
fn chat_link(s: &State, id: &str, r: &AemorphLogRow, k: &Kit) -> Option<El> {
    let chat = r.chat.clone()?;
    let key = ChatKey::aemorph(id, ThreadId::parse(&chat)?);
    let title = s.lobby.thread_title(&key);
    let url = pointers::url(&chat, r.turn.unwrap_or(1));
    let opened = id.to_string();
    let face = text(title.clone())
        .font(k.ty.text_xsmall)
        .color(theme::tokens(k.dark).accent)
        .truncate()
        .px(2.0);
    Some(
        super::press_row(
            k,
            "aemorph-change-chat",
            format!("Open the chat {title}"),
            face,
            move |s, tx| s.open_pointer(&opened, &url, tx),
        )
        .help(format!("Open {title} at this exchange"))
        .max_w(180.0)
        .shrink(),
    )
}

/// An opened change (A15, A16): the restore press of each text that it changed at its top, then
/// each text's two sides with their marks.
fn opened_change(s: &State, id: &str, r: &AemorphLogRow, k: &Kit) -> El {
    let t = theme::tokens(k.dark);
    let changes = r.changes();
    let refusal = s.lobby.restore_refusal(id);
    let presses = changes.iter().map(|which| {
        let (restored, which, n) = (id.to_string(), *which, r.n);
        Button::new(words::restore_label(which))
            .variant(ButtonVariant::Neutral)
            .control_size(ControlSize::Small)
            .disabled(refusal.is_some())
            .help(
                refusal
                    .clone()
                    .unwrap_or_else(|| words::restore_help(which)),
            )
            .on_press_tx(move |s: &mut State, tx| s.restore_text(&restored, n, which, tx))
            .build(k)
            .key(format!("aemorph-change-restore-{}", which.wire()))
    });
    let body: Vec<El> = match s.lobby.change_entry(id, r.n) {
        None => vec![quiet(k, "aemorph-change-loading", CHANGE_LOADING)],
        Some(Err(why)) => vec![quiet(
            k,
            "aemorph-change-error",
            format!("The change could not be read: {why}"),
        )],
        Some(Ok(entry)) => changes.iter().map(|w| sides(entry, *w, k)).collect(),
    };
    col()
        .key("aemorph-change-open")
        .role("region")
        .label(format!("The change of {}", words::what(r).to_lowercase()))
        .w_full()
        .padding(theme::S3)
        .gap(theme::S3)
        .radius(theme::BADGE_RADIUS)
        .fill(t.raised)
        .border(1.0, t.hair)
        .child(row().w_full().gap(theme::S2).wrap().children(presses))
        .children(super::aemorph_steer::your_words(s, r, k))
        .children(body)
}

/// One text of an entry: its name, then the text of before and the text of after.
fn sides(entry: &AemorphEntry, which: AemorphText, k: &Kit) -> El {
    let before = entry.before.get(which).unwrap_or_default();
    let after = entry.after.get(which).unwrap_or_default();
    let found = diff::diff(before, after);
    let slug = which.wire();
    col()
        .key(format!("aemorph-change-{slug}"))
        .w_full()
        .gap(theme::S2)
        .child(heading(k, words::text_name(which)))
        .child(side(
            &found.before,
            BEFORE,
            true,
            &format!("{slug}-before"),
            k,
        ))
        .child(side(
            &found.after,
            AFTER,
            false,
            &format!("{slug}-after"),
            k,
        ))
}

/// One side of a text: its label, then its lines, each marked part in its hue and struck through
/// (removed) or underlined (added).
fn side(lines: &[Line], label: &str, removed: bool, slug: &str, k: &Kit) -> El {
    let (content, marks) = diff::joined(lines);
    let ink = if removed {
        k.c.danger.fg
    } else {
        k.c.success.fg
    };
    let spans: Vec<Span> = marks
        .iter()
        .map(|(start, end)| Span {
            color: Some(ink),
            underline: (!removed).then_some(ink),
            ..Span::new(*start, *end)
        })
        .collect();
    let mut shown = text(if content.is_empty() {
        "(empty)".to_string()
    } else {
        content
    })
    .key(format!("aemorph-change-{slug}"))
    .font(k.ty.ui)
    .color(k.c.text_base)
    .selectable(true)
    .selection_color(k.selection())
    .wrap()
    .w_full();
    if !marks.is_empty() {
        shown = shown.spans(spans);
    }
    if removed {
        shown = shown.strikes(marks.iter().map(|(a, b)| (*a, *b, Some(ink))));
    }
    let what = if removed { "removed" } else { "added" };
    col()
        .w_full()
        .gap(2.0)
        .child(
            text(label.to_string())
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted)
                .help(format!(
                    "The {what} parts are in colour and {}",
                    if removed {
                        "struck through"
                    } else {
                        "underlined"
                    }
                )),
        )
        .child(shown)
}

/// The line under the reply at `index` of a chat of an aemorph (A13): what the keeper changed
/// after it, or that it did not update, with `Show change`. None while its keeper waits, and none
/// when the keeper changed nothing.
pub fn chat_line(s: &State, chat: &ChatKey, index: usize, k: &Kit) -> Option<El> {
    let ChatHome::Aemorph(id) = &chat.home else {
        return None;
    };
    let line = s.lobby.change_line(chat, index)?;
    let (opened, entry) = (id.clone(), line.entry);
    let ink = if line.failed {
        theme::readable(theme::tokens(k.dark).warning, k.dark)
    } else {
        k.c.text_muted
    };
    let show = Button::new(SHOW_CHANGE)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .help(SHOW_CHANGE_HELP)
        .on_press_tx(move |s: &mut State, tx| s.show_change(&opened, entry, tx))
        .build(k)
        .key("aemorph-chat-show-change");
    Some(
        row()
            .key("aemorph-chat-change")
            .role("note")
            .w_full()
            .gap(theme::S1)
            .center_y()
            .child(rune::icon(&AEMORPH, 12.0).color(ink).a11y_hidden())
            .child(
                text(line.words)
                    .font(k.ty.text_xsmall)
                    .color(ink)
                    .truncate()
                    .shrink(),
            )
            .child(show),
    )
}
