//! The operator's files on a composer and on a sent turn (S1, S3 to S5, S10 to S13, S16, S19,
//! S21 to S23, as later rulings change them): the
//! attach press with its menu (Home's paperclip, and the chat's Protean mark by the operator's
//! ruling of 2026-11-27; the thought composer's two items are in the run menu, `views::run`), the
//! chips above the field with the one refusal line and the polite batch status, the drop target
//! with its words, and the chips of a sent thought or chat turn. Every value is the library's (`console::attach`, `console::record::files`); every press
//! goes through the state, which goes through the library. A composer that does not show its
//! attach press (no `files` capability) draws exactly what it drew before.

use super::{ALERT, FILE, FILE_PDF, FILE_TEXT, IMAGE, PAPERCLIP, press_row, run};
use crate::state::State;
use crate::theme;
use console::attach::{Composer, DraftFile, FilePhase};
use console::chat_key::FileStore;
use console::models::files::FileKind;
use console::record::files::{self as words, SentChip};
use rune::{El, Icon, LiveRegion, Tx, col, row, text};
use rune_kit::{
    ControlSize, IconButton, IconButtonVariant, Kit, Menu, MenuItem, Placement, Spinner,
};
use std::path::PathBuf;

/// The widest a chip draws; a longer name is cut with an ellipsis.
const CHIP_WIDTH: f32 = 240.0;
/// The attach menu's width: the kit cuts a label that is wider than the menu, and the default
/// width cut "Paste from clipboard" beside its key.
const MENU_WIDTH: f32 = 240.0;

/// The key prefix of a composer's parts.
pub fn prefix(composer: &Composer) -> &'static str {
    match composer {
        Composer::Home => "home",
        Composer::Thought(_) => "think",
        Composer::Chat(_) => "chat",
        Composer::Documents(_) => "docs",
        Composer::AemorphDocuments(_) => "aemorph-docs",
    }
}

/// The icon of a file's kind; a file that the lobby has not labelled yet is a plain file.
pub fn kind_icon(kind: Option<FileKind>) -> &'static Icon {
    match kind {
        Some(FileKind::Pdf) => &FILE_PDF,
        Some(FileKind::Image) => &IMAGE,
        Some(FileKind::Text) => &FILE_TEXT,
        _ => &FILE,
    }
}

/// The attach press at the leading end of the action row (S1): Home's paperclip, with its menu.
/// `None` where the composer does not show it.
pub fn press(s: &State, composer: &Composer, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let (refusal, open, help) = shown(s, composer)?;
    let toggled = composer.clone();
    let trigger = IconButton::new(&PAPERCLIP)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .label(words::ATTACH_LABEL)
        .help(help)
        .disabled(refusal.is_some())
        .expanded(open)
        .on_press(move |s: &mut State| s.toggle_attach_menu(toggled.clone()))
        .build(k)
        .key(format!("{}-attach", prefix(composer)));
    Some(menu(composer, trigger, open, k, layer))
}

/// The chat composer's attach press: the Protean mark at the composer's leading end, as the run
/// indicator's face draws it, in its colours and with no motion (the operator, 2026-11-27:
/// "replace the paperclip icon with the protean icon on chat as well"). Where the composer takes
/// no file now, the mark is in the plain ink and the press is off. Its label, its help and its
/// menu are those of `press`. `None` where the composer does not show it.
pub fn mark_press(s: &State, composer: &Composer, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let (refusal, open, help) = shown(s, composer)?;
    let key = format!("{}-attach", prefix(composer));
    let face = run::still(s, refusal.is_none(), &format!("{key}-mark"), k);
    let trigger = if refusal.is_some() {
        face.key(key)
            .role("button")
            .label(words::ATTACH_LABEL)
            .disabled(true)
    } else {
        let toggled = composer.clone();
        press_row(k, key, words::ATTACH_LABEL, face, move |s, _| {
            s.toggle_attach_menu(toggled.clone())
        })
        .expanded(open)
    };
    // As the kit's icon button does: the help is also the accessible description.
    let trigger = trigger
        .radius(run::FACE / 2.0)
        .description(help.clone())
        .help(help);
    Some(menu(composer, trigger, open, k, layer))
}

/// Whether `composer` shows its attach press; then why it is off (S23), whether its menu is
/// open, and its help: the limits (S16 as ruled), or the reason.
fn shown(s: &State, composer: &Composer) -> Option<(Option<String>, bool, String)> {
    if !s.attach_shown(composer) {
        return None;
    }
    let refusal = s.attach_refusal(composer);
    let open = refusal.is_none() && s.attach.menu.as_ref() == Some(composer);
    let help = refusal
        .clone()
        .unwrap_or_else(|| words::tooltip(s.lobby.file_limits()));
    Some((refusal, open, help))
}

/// The attach menu under `trigger`: Add a file… and Paste from clipboard (G2).
fn menu(composer: &Composer, trigger: El, open: bool, k: &Kit, layer: &mut Vec<El>) -> El {
    let (add, paste) = (composer.clone(), composer.clone());
    Menu::new(format!("{}-attach-menu", prefix(composer)))
        .trigger(trigger)
        .item(
            MenuItem::new(words::ADD_FILE)
                .on_select_tx(move |s: &mut State, tx| s.add_file(add.clone(), tx)),
        )
        .item(
            MenuItem::new(words::PASTE)
                .shortcut("⇧⌘V")
                .on_select_tx(move |s: &mut State, tx| s.paste_files(paste.clone(), tx)),
        )
        .open(open)
        .placement(Placement::TopStart)
        .min_width(MENU_WIDTH)
        .on_close(|s: &mut State| s.attach.menu = None)
        .build(k, layer)
}

/// The chips in one row above the field (S10), the batch status at its end through the polite
/// live region (S13), then one line: the newest refusal (S19), else the note of a file of the
/// kind `other`. `None` while the draft is empty.
pub fn chips(s: &State, composer: &Composer, k: &Kit) -> Option<El> {
    if !s.attach_shown(composer) {
        return None;
    }
    let draft = s.lobby.draft(composer).filter(|d| !d.is_empty())?;
    let off = s.attach_refusal(composer).is_some();
    let p = prefix(composer);
    let mut list = row()
        .key(format!("{p}-chips"))
        .w_full()
        .flex_wrap()
        .gap(theme::S1)
        .center_y();
    for file in draft.files() {
        list = list.child(chip(composer, file, off, k));
    }
    let status = draft.status().map(|words| {
        text(words)
            .key(format!("{p}-chip-status"))
            .role("status")
            .live_region(LiveRegion::Polite)
            .font(k.ty.text_xsmall)
            .color(k.c.text_faint)
            .px(theme::S1)
    });
    let line = match (draft.refusal(), draft.other_note()) {
        (Some(why), _) => Some((why.to_string(), k.c.danger.fg)),
        (None, Some(note)) => Some((note.to_string(), k.c.text_muted)),
        _ => None,
    };
    Some(
        col()
            .key(format!("{p}-attachments"))
            .w_full()
            .gap(theme::S1)
            .px(theme::S1)
            .pt(theme::S1)
            .child(list.children(status))
            .children(line.map(|(words, ink)| {
                text(words)
                    .key(format!("{p}-chip-line"))
                    .font(k.ty.text_xsmall)
                    .color(ink)
                    .wrap()
            })),
    )
}

/// One chip: a kind icon (a spinner while it loads, the alert mark when refused), the name, the
/// size and the remove button "Remove <name>" (S10 to S12, S19). Off where the composer is off.
fn chip(composer: &Composer, file: &DraftFile, off: bool, k: &Kit) -> El {
    let p = prefix(composer);
    let t = theme::tokens(k.dark);
    let refused = matches!(file.phase, FilePhase::Refused(_));
    let lead = if file.is_loading() {
        Spinner::new().size(12.0).build(k).a11y_hidden()
    } else if refused {
        rune::icon(&ALERT, 12.0).color(k.c.danger.fg).a11y_hidden()
    } else {
        rune::icon(kind_icon(file.kind()), 12.0)
            .color(k.c.text_muted)
            .a11y_hidden()
    };
    let state = match &file.phase {
        FilePhase::Reading | FilePhase::Sending { .. } => "loading".to_string(),
        FilePhase::Attached(entry) => entry.kind().label().to_string(),
        FilePhase::Refused(why) => why.clone(),
    };
    let (owner, local) = (composer.clone(), file.local);
    let remove = IconButton::new(k.glyph.close)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .label(words::remove_label(&file.name))
        .help(words::remove_label(&file.name))
        .disabled(off)
        .on_press(move |s: &mut State| s.remove_chip(&owner, local))
        .build(k)
        .key(format!("{p}-chip-remove-{local}"));
    row()
        .key(format!("{p}-chip-{local}"))
        .role("group")
        .label(format!("{}, {state}", file.name))
        .invalid(refused)
        .max_w(CHIP_WIDTH)
        .h(26.0)
        .pl(theme::S2)
        .pr(2.0)
        .gap(theme::S1)
        .center_y()
        .radius(theme::CONTROL_RADIUS)
        .fill(t.elevated)
        .border(1.0, if refused { k.c.danger.fg } else { t.hair })
        .child(lead)
        .child(
            text(file.name.clone())
                .font(k.ty.small_medium)
                .color(k.c.text_base)
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .children(file.bytes().map(|b| {
            text(words::size_text(b))
                .font(theme::mono_small())
                .color(k.c.text_muted)
        }))
        .child(remove)
}

/// "Drop files here" while a drag with files is over the composer's target (S4, S5): the words
/// stay the same for the whole drag.
pub fn drop_words(s: &State, composer: &Composer, k: &Kit) -> Option<El> {
    (s.attach.drop_over.as_ref() == Some(composer)).then(|| {
        row()
            .key(format!("{}-drop", prefix(composer)))
            .w_full()
            .px(theme::S2)
            .pt(theme::S1)
            .gap(theme::S1)
            .center_y()
            .child(
                rune::icon(&PAPERCLIP, 12.0)
                    .color(theme::tokens(k.dark).accent)
                    .a11y_hidden(),
            )
            .child(
                text(words::DROP_HERE)
                    .key(format!("{}-drop-words", prefix(composer)))
                    .font(k.ty.small_medium)
                    .color(k.c.text_base),
            )
    })
}

/// The composer's capsule while a drag with files is over its target: the accent outline.
pub fn highlight(e: El, s: &State, composer: &Composer, k: &Kit) -> El {
    if s.attach.drop_over.as_ref() == Some(composer) {
        e.border(2.0, theme::tokens(k.dark).accent)
    } else {
        e
    }
}

/// A drop target over `e` for `composer` (S3, S4, S7). An off composer takes no drop, and a drag
/// over it does not pass to the page around it (S23). Where the composer does not show its
/// attach press, `e` is as it was.
pub fn drop_target(e: El, s: &State, composer: &Composer) -> El {
    if !s.attach_shown(composer) {
        return e;
    }
    if s.attach_refusal(composer).is_some() {
        return e
            .on_drop_files(|_: &mut State, _: &[PathBuf], _: &mut Tx| {})
            .accepts_files(|_| false)
            .on_drop_rejected(|_: &mut State, _: &[PathBuf], _: &mut Tx| {});
    }
    let (dropped, hovered) = (composer.clone(), composer.clone());
    e.on_drop_files(move |s: &mut State, files: &[PathBuf], tx: &mut Tx| {
        s.drop_files(&dropped, files, tx)
    })
    .on_drop_hover(move |s: &mut State, over: bool, _: &mut Tx| s.drop_hover(&hovered, over))
}

/// The chips of a sent thought or chat turn (S21): the name, the kind and the size, no remove
/// button, at the bubble's side. A press opens the file in the panel's reader (S22). A file that
/// the session no longer has shows as removed, and does not press. A file of a chat of the chat
/// home has no reader in the app: its chip shows the same facts and does not press. `None` with
/// no file.
pub fn sent(s: &State, store: &FileStore, ids: &[String], key: &str, k: &Kit) -> Option<El> {
    if ids.is_empty() {
        return None;
    }
    let mut out = row()
        .key(format!("{key}-files"))
        .w_full()
        .justify_end()
        .flex_wrap()
        .gap(theme::S1)
        .pt(theme::S1);
    let opens = store.task().is_some();
    for (index, chip) in s.lobby.sent_chips(store, ids).into_iter().enumerate() {
        out = out.child(sent_chip(chip, format!("{key}-file-{index}"), opens, k));
    }
    Some(out)
}

fn sent_chip(chip: SentChip, key: String, opens: bool, k: &Kit) -> El {
    let t = theme::tokens(k.dark);
    let (icon, removed) = match &chip {
        SentChip::Listed(file) => (kind_icon(Some(file.kind())), false),
        SentChip::Removed { .. } => (&FILE, true),
        SentChip::Unknown { .. } => (&FILE, false),
    };
    let name = chip.name();
    let facts = chip.facts();
    let content = row()
        .max_w(CHIP_WIDTH)
        .h(24.0)
        .px(theme::S2)
        .gap(theme::S1)
        .center_y()
        .radius(theme::CONTROL_RADIUS)
        .fill(t.elevated)
        .border(1.0, t.hair)
        .child(rune::icon(icon, 12.0).color(k.c.text_muted).a11y_hidden())
        .child(
            text(name.clone())
                .font(k.ty.small_medium)
                .color(if removed {
                    k.c.text_muted
                } else {
                    k.c.text_base
                })
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .children((!facts.is_empty()).then(|| {
            text(facts.clone())
                .font(theme::mono_small())
                .color(k.c.text_muted)
        }));
    match chip {
        SentChip::Listed(file) if opens => {
            press_row(k, key, format!("{name}, {facts}"), content, move |s, _| {
                s.open_added(&file)
            })
            .help(format!("Open {name} in the panel's reader"))
        }
        SentChip::Listed(_) => content
            .key(key)
            .role("group")
            .label(format!("{name}, {facts}"))
            .help(console::record::modes::SENT_CHIP_HELP),
        _ => content
            .key(key)
            .role("group")
            .label(if removed {
                format!("{name}, {}", words::REMOVED)
            } else {
                name.clone()
            })
            .help(if removed {
                "The file was removed from the session".to_string()
            } else {
                "The session's files are not read yet".to_string()
            }),
    }
}
