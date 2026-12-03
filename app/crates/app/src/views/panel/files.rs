//! The Documents tab's two groups (S81 to S83, S85):
//! "Added", the operator's files, with an add button in its head and the capacity line under
//! it; then "Made by the agent" over the list by branch that the tab had before. A row shows the
//! kind icon, the name, the size and the date, and its press opens the file in the reader; its
//! remove press confirms first, because it deletes the lobby's copy. The groups show only where
//! the lobby lists `files`; the words and the level are the library's.

use super::super::session_page::Page;
use super::super::{PLUS, TRASH, attach, heading, press_row, quiet};
use crate::state::State;
use crate::theme;
use console::attach::Composer;
use console::chat_key::FileStore;
use console::models::FileEntry;
use console::record::files::{self as words, ADDED, MADE_BY_AGENT};
use rune::{El, col, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit};

/// The "Added" group: its head with the add button, the capacity line, the add's chips, and one
/// row for each file of the session's list.
pub(super) fn added(s: &State, p: &Page, k: &Kit) -> El {
    let task = p.task.clone();
    let store = FileStore::session(&task);
    let composer = Composer::Documents(task.clone());
    let refusal = s.attach_refusal(&composer);
    let help = refusal
        .clone()
        .unwrap_or_else(|| words::tooltip(s.lobby.file_limits()));
    let target = composer.clone();
    let add = IconButton::new(&PLUS)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .label(words::ADD_FILE)
        .help(help)
        .disabled(refusal.is_some())
        .on_press_tx(move |s: &mut State, tx| s.add_file(target.clone(), tx))
        .build(k)
        .key("added-add");
    let head = row()
        .key("added-head")
        .w_full()
        .gap(theme::S2)
        .center_y()
        .child(heading(k, ADDED).role("heading"))
        .child(rune::el().grow(1.0).a11y_hidden())
        .child(add);
    let t = theme::tokens(k.dark);
    let mut group = col().key("added-group").w_full().gap(2.0).child(head);
    if let Some(capacity) = s.lobby.file_capacity(&store) {
        let ink = if capacity.warns() {
            theme::readable(t.warning, k.dark)
        } else {
            k.c.text_muted
        };
        group = group.child(
            text(capacity.text)
                .key("added-capacity")
                .font(theme::mono_small())
                .color(ink)
                .pb(theme::S1)
                .help("The session's files, of the limits that the lobby gives"),
        );
    }
    group = group
        .children(attach::drop_words(s, &composer, k))
        .children(attach::chips(s, &composer, k));
    let error = s.lobby.file_list_error(&store);
    match s.lobby.file_list(&store) {
        None => {
            let words = match error {
                Some(why) => format!("The files could not be read: {why}"),
                None => "Reading the files…".to_string(),
            };
            group = group.child(quiet(k, "added-none", words));
        }
        Some(list) if list.files.is_empty() => {
            group = group.child(quiet(
                k,
                "added-empty",
                "No files added yet. Add one, or drop it here.",
            ));
        }
        Some(list) => {
            let off = refusal.is_some();
            for (index, file) in list.files.iter().enumerate() {
                let removing = s.lobby.is_removing(&store, &file.id);
                group = group.child(file_row(s, index, file, off || removing, k));
            }
            if let Some(why) = error {
                group = group.child(quiet(
                    k,
                    "added-error",
                    format!("The last read failed: {why}"),
                ));
            }
        }
    }
    group
}

/// One file: its kind icon, name, size and date; a press reads it, the trash asks to remove it.
fn file_row(s: &State, index: usize, file: &FileEntry, off: bool, k: &Kit) -> El {
    let (_, offset) = s.now();
    let content = row()
        .w_full()
        .min_h(26.0)
        .px(theme::S1)
        .gap(theme::S2)
        .center_y()
        .child(
            rune::icon(attach::kind_icon(Some(file.kind())), 12.0)
                .color(k.c.text_muted)
                .a11y_hidden(),
        )
        .child(
            text(file.name.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .child(rune::el().grow(1.0).a11y_hidden())
        .child(
            text(words::size_text(file.bytes))
                .font(theme::mono_small())
                .color(k.c.text_muted),
        )
        .child(
            text(words::added_when(&file.when, offset))
                .font(k.ty.small)
                .color(k.c.text_muted),
        );
    let (opened, asked) = (file.clone(), file.clone());
    let open = press_row(
        k,
        format!("added-row-{index}"),
        format!("{}, {}", file.name, file.kind().label()),
        content,
        move |s, _| s.open_added(&opened),
    )
    .help(format!("Read {} in the panel", file.name))
    .grow(1.0)
    .shrink()
    .min_w(0.0);
    let remove = IconButton::new(&TRASH)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .label(format!("{}…", words::remove_label(&file.name)))
        .help("Remove the file from the session. It asks first.")
        .disabled(off)
        .on_press_tx(move |s: &mut State, tx| s.ask_remove_file(&asked, tx))
        .build(k)
        .key(format!("added-remove-{index}"));
    row()
        .key(format!("added-{index}"))
        .w_full()
        .gap(theme::S1)
        .center_y()
        .child(open)
        .child(remove)
}

/// The head of the documents that the session's branches committed (S81).
pub(super) fn made_head(k: &Kit) -> El {
    row()
        .key("made-head")
        .w_full()
        .pt(theme::S2)
        .child(heading(k, MADE_BY_AGENT).role("heading"))
}
