//! The documents of an aemorph on its page (F2.5, F3.1 to F3.3 and A10: each
//! vendor puts the files of a project on the project's page, in a section of their own, with a
//! press that adds one). With the capability `aemorph_documents`: the section `Documents` after
//! `Memory` and before `Chats` (the place is a choice; no evidence orders the sections). Its head
//! has the count and `Add document…`; each document is one row with its kind icon, its name, its
//! kind and size, and `Remove`, which asks first; a file on its way is a row with a spinner and
//! `Adding…`; a refusal of an add or a removal is one line in the lobby's words, or in the
//! composers' words with the lobby's numbers. A name is plain text: the reader of the app opens a
//! file of a session's side panel only. The values and the rules are the library's
//! (`Lobby::documents_section`, `console::record::aemorph_documents`); every press goes through
//! the state.

use super::{heading, quiet};
use crate::state::State;
use crate::theme;
use console::lobby::{DocumentRow, DocumentsSection};
use console::models::FileEntry;
use console::record::aemorph_documents::{self as words, ADD, ADDING, REMOVE, REMOVING, SECTION};
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Spinner};

/// The element keys of the controls of the documents, each with a `\covers{control}{…}` home in
/// the guide. A row and its press have the file's id after their name.
pub const CONTROLS: &[&str] = &[
    "aemorph-documents",
    "aemorph-documents-count",
    "aemorph-documents-add",
    "aemorph-document-row",
    "aemorph-document-remove",
    "aemorph-document-adding",
    "aemorph-documents-refusal",
    "aemorph-documents-empty",
    "remove-document-dialog",
];

/// The section `Documents` of the aemorph `id`; none without `aemorph_documents`.
pub fn section(s: &State, id: &str, k: &Kit) -> Option<El> {
    let shown = s.lobby.documents_section(id)?;
    let mut head = row()
        .w_full()
        .gap(theme::S2)
        .center_y()
        .child(heading(k, SECTION));
    if let Some(count) = shown.count {
        head = head.child(
            text(count.to_string())
                .key("aemorph-documents-count")
                .font(theme::mono_small())
                .color(k.c.text_muted)
                .a11y_hidden(),
        );
    }
    let help = shown
        .add_refusal
        .clone()
        .unwrap_or_else(|| words::add_help(s.lobby.file_limits()));
    let added = id.to_string();
    let add = Button::new(ADD)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .disabled(shown.add_refusal.is_some())
        .help(help)
        .on_press_tx(move |s: &mut State, tx| s.add_document(&added, tx))
        .build(k)
        .key("aemorph-documents-add");
    head = head
        .child(rune::el().grow(1.0).a11y_hidden())
        .child(super::aemorph_page::head_end(add));
    let refusal = shown.refusal.clone().map(|why| {
        text(why)
            .key("aemorph-documents-refusal")
            .role("status")
            .font(k.ty.text_xsmall)
            .color(k.c.danger.fg)
            .wrap()
            .w_full()
    });
    Some(
        col()
            .key("aemorph-documents")
            .role("group")
            .label(SECTION)
            .w_full()
            .gap(theme::S2)
            .child(head)
            .children(refusal)
            .child(list(id, &shown, k)),
    )
}

/// The rows, or the one quiet line in their place, and the line of a later read that failed.
fn list(id: &str, shown: &DocumentsSection, k: &Kit) -> El {
    let off = shown.remove_refusal.as_deref();
    let mut body = col()
        .key("aemorph-documents-list")
        .role("list")
        .label(SECTION)
        .w_full()
        .gap(2.0);
    if let Some(line) = &shown.quiet {
        let key = if shown.count == Some(0) {
            "aemorph-documents-empty"
        } else {
            "aemorph-documents-reading"
        };
        body = body.child(quiet(k, key, line.clone()));
    }
    for r in &shown.rows {
        body = body.child(match r {
            DocumentRow::Kept { file, removing } => kept(id, file, *removing, off, k),
            DocumentRow::Adding { local, name } => adding(*local, name, k),
        });
    }
    if let Some(why) = &shown.read_error {
        body = body.child(quiet(k, "aemorph-documents-read-error", why.clone()));
    }
    body
}

/// The face of a row: the kind icon or a spinner, the name, then the end of the row.
fn face(lead: El, name: &str, end: Vec<El>, k: &Kit) -> El {
    row()
        .w_full()
        .h(32.0)
        .px(theme::S2)
        .gap(theme::S2)
        .center_y()
        .child(lead)
        .child(
            text(name.to_string())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .a11y_hidden(),
        )
        .children(end)
}

/// One document that the lobby keeps: its kind and size, then `Remove`, off with `off` as its
/// tooltip; while its removal is on its way, `Removing…` in the place of the press.
fn kept(id: &str, file: &FileEntry, removing: bool, off: Option<&str>, k: &Kit) -> El {
    let kind = file.kind();
    let icon = rune::icon(super::attach::kind_icon(Some(kind)), 12.0)
        .color(k.c.text_muted)
        .a11y_hidden();
    let mut end = vec![
        text(words::facts(kind, file.bytes))
            .font(theme::mono_small())
            .color(k.c.text_muted)
            .a11y_hidden(),
    ];
    let label = if removing {
        end.push(waiting(REMOVING, k));
        words::removing_label(&file.name)
    } else {
        let (aemorph, asked) = (id.to_string(), file.clone());
        end.push(super::aemorph_page::head_end(
            Button::new(words::remove_label(&file.name))
                .label_with(|font, ink| text(REMOVE).font(font).color(ink))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .disabled(off.is_some())
                .help(off.map_or_else(|| words::remove_help(&file.name), str::to_string))
                .on_press_tx(move |s: &mut State, tx| s.ask_remove_document(&aemorph, &asked, tx))
                .build(k)
                .key(format!("aemorph-document-remove-{}", file.id)),
        ));
        words::row_label(&file.name, kind, file.bytes)
    };
    face(icon, &file.name, end, k)
        .key(format!("aemorph-document-{}", file.id))
        .role("listitem")
        .label(label)
}

/// A file on its way to the lobby: a spinner, its name and `Adding…`.
fn adding(local: u64, name: &str, k: &Kit) -> El {
    let spinner = Spinner::new().size(12.0).build(k).a11y_hidden();
    face(spinner, name, vec![waiting(ADDING, k)], k)
        .key(format!("aemorph-document-adding-{local}"))
        .role("listitem")
        .label(words::adding_label(name))
}

/// The quiet words at a row's end while its call is on its way.
fn waiting(words: &str, k: &Kit) -> El {
    text(words.to_string())
        .font(k.ty.text_xsmall)
        .color(k.c.text_muted)
        .a11y_hidden()
}
