//! The open dialog: a confirmation of a press in words, with Confirm and Cancel, the Extend
//! form with dollars and ticks, Land's confirmation, or Session details. Confirm calls
//! `Session::confirm` (Land: `Lobby::confirm_land`); Cancel calls `cancel_confirmation` (Land:
//! `cancel_land`). Nothing goes out before Confirm.

use crate::route::{Route, thought_of};
use crate::state::{Dialog, State};
use console::lobby::{DocumentRemoval, LandConfirmation, RemoveConfirmation, SCRATCH_PROJECT};
use console::{Confirmation, Press, Session};
use rune::{El, TextEdit, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, TextInput};

/// The words of a confirmation: the library's message, and for an answer the question itself.
pub fn words(session: &Session, confirmation: &Confirmation) -> String {
    let question = match confirmation.press() {
        Press::Answer { id, .. } => session
            .snapshot()
            .and_then(|s| s.open_question(id))
            .map(|q| format!(" The question: {}", q.text)),
        _ => None,
    };
    format!("{}{}", confirmation.message, question.unwrap_or_default())
}

/// A dialog's words, wrapped inside its panel.
fn said(k: &Kit, key: &str, words: String) -> El {
    text(words)
        .key(key)
        .font(k.ty.ui)
        .color(k.c.text_muted)
        .wrap()
        .w_full()
}

/// Cancel, then the dialog's own button.
fn buttons(k: &Kit, go: El) -> El {
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .on_press(State::cancel)
        .build(k)
        .key("dialog-cancel");
    row()
        .key("dialog-buttons")
        .w_full()
        .gap(8.0)
        .justify_end()
        .child(cancel)
        .child(go)
}

pub fn dialog(s: &State, k: &Kit, layer: &mut Vec<El>) {
    match &s.dialog {
        Dialog::Closed => {}
        Dialog::Confirm(confirmation) => confirm(s, confirmation, k, layer),
        Dialog::Extend { problem } => extend(s, problem.as_deref(), k, layer),
        Dialog::Land(confirmation) => land(confirmation, k, layer),
        Dialog::RemoveFile(confirmation) => remove_file(confirmation, k, layer),
        Dialog::RemoveDocument(removal) => remove_document(removal, k, layer),
        Dialog::Details => details(s, k, layer),
        Dialog::StartAemorph => super::aemorph_sheet::sheet(s, k, layer),
    }
}

/// Land's confirmation: the lobby's question and note, Cancel and Land. The push cannot be
/// undone, so Land is never the default.
fn land(confirmation: &LandConfirmation, k: &Kit, layer: &mut Vec<El>) {
    let go = Button::new(confirmation.confirm_label.clone())
        .variant(ButtonVariant::Danger)
        .control_size(ControlSize::Regular)
        .on_press_tx(|s: &mut State, tx| s.confirm(tx))
        .build(k)
        .key("dialog-confirm");
    rune_kit::Dialog::new("land", confirmation.title.clone())
        .open(true)
        .fit()
        .on_close(State::cancel)
        .child(
            col()
                .key("land-body")
                .w_full()
                .px(16.0)
                .pb(16.0)
                .gap(16.0)
                .child(said(k, "land-words", confirmation.message.clone()))
                .child(buttons(k, go)),
        )
        .build(k, layer);
}

/// A file's removal: the lobby deletes its copy, so Remove is never the default.
fn remove_file(confirmation: &RemoveConfirmation, k: &Kit, layer: &mut Vec<El>) {
    let go = Button::new(confirmation.confirm_label.clone())
        .variant(ButtonVariant::Danger)
        .control_size(ControlSize::Regular)
        .on_press_tx(|s: &mut State, tx| s.confirm(tx))
        .build(k)
        .key("dialog-confirm");
    rune_kit::Dialog::new("remove-file", confirmation.title.clone())
        .open(true)
        .fit()
        .on_close(State::cancel)
        .child(
            col()
                .key("remove-file-body")
                .w_full()
                .px(16.0)
                .pb(16.0)
                .gap(16.0)
                .child(said(k, "remove-file-words", confirmation.message.clone()))
                .child(buttons(k, go)),
        )
        .build(k, layer);
}

/// A document's removal from an aemorph: it names the document, says that each chat of the
/// aemorph loses it and that the file on the disk stays. The lobby deletes its copy and nothing
/// puts it back, so Remove is never the default.
fn remove_document(removal: &DocumentRemoval, k: &Kit, layer: &mut Vec<El>) {
    let go = Button::new(removal.confirm_label.clone())
        .variant(ButtonVariant::Danger)
        .control_size(ControlSize::Regular)
        .on_press_tx(|s: &mut State, tx| s.confirm(tx))
        .build(k)
        .key("dialog-confirm");
    rune_kit::Dialog::new("remove-document", removal.title.clone())
        .open(true)
        .fit()
        .on_close(State::cancel)
        .child(
            col()
                .key("remove-document-body")
                .w_full()
                .px(16.0)
                .pb(16.0)
                .gap(16.0)
                .child(said(k, "remove-document-words", removal.message.clone()))
                .child(buttons(k, go)),
        )
        .build(k, layer);
}

/// Session details: the whole seed, the session id and the workspace, selectable.
fn details(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let snapshot = match &s.route {
        Route::Record(task) => match s.lobby.record(task) {
            Some(Ok(snapshot)) => Some(snapshot),
            _ => None,
        },
        _ => s.session.snapshot(),
    };
    let Some(snapshot) = snapshot else { return };
    let line = |key: &str, label: &str, value: String, mono: bool| {
        row()
            .key(key)
            .w_full()
            .gap(8.0)
            .items_start()
            .child(
                text(label.to_string())
                    .font(k.ty.small_medium)
                    .color(k.c.text_muted)
                    .w(84.0),
            )
            .child(
                text(value)
                    .font(if mono { k.ty.mono } else { k.ty.ui })
                    .color(k.c.text_base)
                    .selectable(true)
                    .selection_color(k.selection())
                    .wrap()
                    .grow(1.0)
                    .shrink(),
            )
    };
    let project = if snapshot.project.is_empty() || snapshot.project == SCRATCH_PROJECT {
        "Scratch".to_string()
    } else {
        snapshot.project.clone()
    };
    let close = Button::new("Close")
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .on_press(State::cancel)
        .build(k)
        .key("dialog-cancel");
    rune_kit::Dialog::new("details", "Session details")
        .open(true)
        .fit()
        .on_close(State::cancel)
        .child(
            col()
                .key("details-body")
                .w_full()
                .px(16.0)
                .pb(16.0)
                .gap(10.0)
                .child(line("details-seed", "Seed", thought_of(snapshot), false))
                .child(line("details-task", "Session", snapshot.task.clone(), true))
                .child(line("details-project", "Project", project, false))
                .child(line(
                    "details-workspace",
                    "Workspace",
                    snapshot.workspace.clone(),
                    true,
                ))
                .child(row().w_full().justify_end().child(close)),
        )
        .build(k, layer);
}

fn confirm(s: &State, confirmation: &Confirmation, k: &Kit, layer: &mut Vec<El>) {
    let variant = match confirmation.press() {
        Press::Stop | Press::Restart | Press::Close => ButtonVariant::Danger,
        _ => ButtonVariant::Contrast,
    };
    let go = Button::new(confirmation.confirm_label.clone())
        .variant(variant)
        .control_size(ControlSize::Regular)
        .on_press_tx(|s: &mut State, tx| s.confirm(tx))
        .build(k)
        .key("dialog-confirm");
    rune_kit::Dialog::new("confirm", confirmation.title.clone())
        .open(true)
        .fit()
        .on_close(State::cancel)
        .child(
            col()
                .key("confirm-body")
                .w_full()
                .px(16.0)
                .pb(16.0)
                .gap(16.0)
                .child(said(k, "confirm-words", words(&s.session, confirmation)))
                .child(buttons(k, go)),
        )
        .build(k, layer);
}

fn field(
    edit: &TextEdit,
    key: &str,
    name: &str,
    access: fn(&mut State) -> &mut TextEdit,
    k: &Kit,
) -> El {
    TextInput::new(edit)
        .placeholder(name)
        .label(name)
        .width(Some(96.0))
        .on_edit(access)
        .on_submit(|s: &mut State, tx| s.submit_extend(tx))
        .build(k)
        .key(key)
}

fn extend(s: &State, problem: Option<&str>, k: &Kit, layer: &mut Vec<El>) {
    let now = s
        .session
        .snapshot()
        .and_then(|snap| snap.ceilings.as_ref().map(|c| (snap, c)))
        .map(|(snap, c)| {
            format!(
                "The session may spend ${:.2} now and has spent ${:.2} of it. The tick ceiling is {}.",
                c.dollar_ceiling(),
                c.counted_usd.unwrap_or(snap.cost_usd),
                c.max_ticks
            )
        })
        .unwrap_or_else(|| "The snapshot names no ceilings.".to_string());
    let label = |words: &str| text(words.to_string()).font(k.ty.ui).color(k.c.text_muted);
    let fields = row()
        .key("extend-fields")
        .gap(8.0)
        .center_y()
        .child(label("$"))
        .child(field(
            &s.extend.dollars,
            "extend-dollars",
            "dollars",
            |s| &mut s.extend.dollars,
            k,
        ))
        .child(label("and/or"))
        .child(field(
            &s.extend.ticks,
            "extend-ticks",
            "ticks",
            |s| &mut s.extend.ticks,
            k,
        ))
        .child(label("ticks"));
    let go = Button::new("Extend…")
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Regular)
        .on_press_tx(|s: &mut State, tx| s.submit_extend(tx))
        .build(k)
        .key("dialog-extend");
    let mut body = col()
        .key("extend-body")
        .w_full()
        .px(16.0)
        .pb(16.0)
        .gap(12.0)
        .child(said(k, "extend-words", now))
        .child(fields);
    if let Some(why) = problem {
        body = body.child(
            text(why.to_string())
                .key("extend-problem")
                .font(k.ty.small)
                .color(k.c.danger.fg)
                .wrap(),
        );
    }
    rune_kit::Dialog::new("extend", "Extend the ceiling")
        .open(true)
        .fit()
        .on_close(State::cancel)
        .child(body.child(buttons(k, go)))
        .build(k, layer);
}
