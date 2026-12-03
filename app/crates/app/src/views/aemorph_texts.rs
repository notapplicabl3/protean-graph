//! The two texts of an aemorph on its page (rules A9, A11 and
//! A12): the sections `Instructions` and `Memory`, each the text itself and an Edit press. The
//! instructions are plain text in paragraphs, with the memory's gap between two of them, and keep
//! the line breaks inside a paragraph; the memory is markdown, and each of its
//! pointers `[[<chat>#<line>]]` that names a chat of the aemorph is a link with that chat's title,
//! which opens the chat at that message. Edit turns a text into a field with a count against its
//! bound (`4,210 / 6,000`), Save and Cancel; over the bound Save is off with the reason under the
//! field. While the aemorph updates, Edit and Save are off with the words `The aemorph is
//! updating.`, and while a new aemorph waits for its first instructions the section says
//! `Writing the instructions…`. With `aemorph_steer`, the head of the Instructions also has Steer
//! beside Edit, and its field opens under the head (`aemorph_steer.rs`); words in that field hold
//! Edit back. The values are the library's (`Lobby::edit_phase`,
//! `Lobby::memory_markdown`, `console::record::aemorph_keeper`); every press goes through the
//! state.

use super::heading;
use crate::state::{State, text_key};
use crate::theme;
use console::lobby::EditPhase;
use console::models::aemorph::{Aemorph, AemorphText};
use console::record::aemorph_keeper::{
    self as words, CANCEL, EDIT, NO_INSTRUCTIONS, NO_MEMORY, SAVE, WRITING,
};
use console::record::math_copy::Selected;
use console::record::paragraphs;
use rune::{El, TextSelection, col, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Kit, Markdown, MarkdownStyle, Spinner, TextArea,
};

/// The two sections, in the order of A10.
pub fn texts(s: &State, page: &Aemorph, k: &Kit) -> Vec<El> {
    AemorphText::BOTH
        .into_iter()
        .map(|which| section(s, page, which, k))
        .collect()
}

/// One text's section: its head, then the text or its field.
fn section(s: &State, page: &Aemorph, which: AemorphText, k: &Kit) -> El {
    let id = page.id.as_str();
    let slug = which.wire();
    let phase = s.lobby.edit_phase(id, which);
    let editing = phase != EditPhase::Shown;
    // Edit beside the field of Steer: words in that field hold Edit back.
    let steer = s.aemorphs.page.steer_words(id);
    let refusal = s.lobby.edit_steer_refusal(id, &steer);
    let updating = s.lobby.aemorph_updating(id);
    let mut head = row()
        .w_full()
        .gap(theme::S2)
        .center_y()
        .child(heading(k, words::text_name(which)).grow(1.0));
    if !editing && updating {
        head = head.child(
            text(words::UPDATING)
                .key(format!("aemorph-{slug}-updating"))
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted),
        );
    }
    // With `aemorph_steer`: Steer beside Edit, and its field under the head.
    let steering = which == AemorphText::Instructions;
    let mut presses: Vec<El> = Vec::new();
    if steering {
        presses.extend(super::aemorph_steer::press(s, page, k));
    }
    if !editing {
        let edited = page.id.clone();
        presses.push(
            Button::new(EDIT)
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .disabled(refusal.is_some())
                .help(refusal.clone().unwrap_or_else(|| {
                    format!("Edit the {}. Your edit wins over the keeper's.", slug)
                }))
                .on_press_tx(move |s: &mut State, tx| s.start_text_edit(&edited, which, tx))
                .build(k)
                .key(format!("aemorph-{slug}-edit")),
        );
    }
    // The last press of the head ends its label at the column's edge.
    if let Some(last) = presses.pop() {
        presses.push(super::aemorph_page::head_end(last));
    }
    head = head.children(presses);
    let body = if editing {
        field(s, page, which, &phase, k)
    } else {
        shown(s, page, which, k)
    };
    col()
        .key(text_key(which))
        .role("group")
        .label(words::text_name(which))
        .w_full()
        .gap(theme::S2)
        .child(head)
        .children(
            steering
                .then(|| super::aemorph_steer::field(s, page, k))
                .flatten(),
        )
        .child(body)
}

/// The text as text: the instructions in plain lines, the memory as markdown with its links.
fn shown(s: &State, page: &Aemorph, which: AemorphText, k: &Kit) -> El {
    let slug = which.wire();
    let key = format!("aemorph-{slug}-text");
    if which == AemorphText::Instructions && s.lobby.writing_first(&page.id) {
        return row()
            .key(key)
            .role("status")
            .gap(theme::S2)
            .center_y()
            .child(Spinner::new().size(12.0).build(k).a11y_hidden())
            .child(text(WRITING).font(k.ty.ui).color(k.c.text_muted));
    }
    let value = page.text(which);
    if value.trim().is_empty() {
        let empty = match which {
            AemorphText::Instructions => NO_INSTRUCTIONS,
            AemorphText::Memory => NO_MEMORY,
        };
        return super::quiet(k, &key, empty);
    }
    match which {
        AemorphText::Instructions => instructions(value, k).key(key),
        AemorphText::Memory => memory(s, &page.id, k).key(key),
    }
}

/// The gap that the kit's `Markdown` puts between two paragraphs (a paragraph's bottom margin):
/// the memory's.
const PARAGRAPH_GAP: f32 = 12.0;

/// The instructions as plain paragraphs (`console::record::paragraphs`), with the memory's gap
/// between two of them; a line break inside one stays. One selection over them, and a copy gives
/// the text as it is stored.
fn instructions(value: &str, k: &Kit) -> El {
    let parts = paragraphs::paragraphs(value);
    let shown = parts.iter().map(|part| {
        text(value[part.clone()].to_string())
            .font(k.ty.ui)
            .color(k.c.text_base)
            .selectable(true)
            .selection_color(k.selection())
            .wrap()
            .w_full()
    });
    let column = col().w_full().gap(PARAGRAPH_GAP).children(shown);
    let stored = value.to_string();
    column
        .selection_group(true)
        .selection_copy(move |sel: &TextSelection| {
            let selected: Vec<Selected> = sel
                .texts()
                .iter()
                .map(|t| Selected {
                    len: t.len(),
                    range: t.range(),
                    text: t.text(),
                })
                .collect();
            paragraphs::selection_copy(&stored, &parts, &selected)
        })
}

/// The memory as markdown: a pointer that the library makes a link opens its chat at its message
/// on a press; any other link opens nothing.
fn memory(s: &State, id: &str, k: &Kit) -> El {
    let style = MarkdownStyle::from_kit(k)
        .body_font(k.ty.ui)
        .heading_font(1, k.ty.body_medium)
        .heading_font(2, k.ty.body_medium)
        .heading_font(3, k.ty.ui_medium)
        .code_block_font(k.ty.mono);
    let opened = id.to_string();
    let view = Markdown::new(s.lobby.memory_markdown(id))
        .style(style)
        .selectable(true)
        .on_link_tx(move |s: &mut State, url: &str, tx: &mut rune::Tx| {
            s.open_pointer(&opened, url, tx)
        })
        .link_help(|url| {
            console::record::pointers::parse_url(url)
                .map(|_| "Open this chat at this message".to_string())
        })
        .build(k);
    col().w_full().child(view)
}

/// The field: the text's words, the note and the count under it, then Cancel and Save.
fn field(s: &State, page: &Aemorph, which: AemorphText, phase: &EditPhase, k: &Kit) -> El {
    let id = page.id.clone();
    let slug = which.wire();
    let draft = s.aemorphs.page.field(&id, which);
    let bound = page.bound(which);
    let over = bound.is_some_and(|b| words::over(&draft.text, b));
    let refusal = s.lobby.save_refusal(&id, which, &draft.text);
    let note = match phase {
        EditPhase::Editing { refusal: Some(why) } => Some(why.clone()),
        _ => refusal
            .clone()
            .filter(|_| over || s.lobby.aemorph_updating(&id)),
    };
    let edited = id.clone();
    let area = TextArea::new(&draft)
        .label(words::text_name(which))
        .width(None)
        .auto_grow(4, 16)
        .invalid(over)
        .on_edit(move |s: &mut State| s.aemorphs.page.field_mut(&edited, which))
        .build(k)
        .key(format!("aemorph-{slug}-field"));
    let t = theme::tokens(k.dark);
    let count = bound.map(|b| {
        let ink = if over {
            theme::readable(t.critical, k.dark)
        } else {
            k.c.text_muted
        };
        text(words::count(&draft.text, b))
            .key(format!("aemorph-{slug}-count"))
            .font(theme::mono_small())
            .color(ink)
    });
    let under = row()
        .w_full()
        .gap(theme::S2)
        .items_start()
        .child(col().grow(1.0).shrink().children(note.map(|why| {
            text(why)
                .key(format!("aemorph-{slug}-note"))
                .role("status")
                .font(k.ty.text_xsmall)
                .color(if over {
                    theme::readable(t.critical, k.dark)
                } else {
                    k.c.text_muted
                })
                .wrap()
        })))
        .children(count);
    let (cancelled, saved) = (id.clone(), id.clone());
    let cancel = Button::new(CANCEL)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(move |s: &mut State| s.cancel_text_edit(&cancelled, which))
        .build(k)
        .key(format!("aemorph-{slug}-cancel"));
    let save = Button::new(SAVE)
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Small)
        .disabled(refusal.is_some())
        .help(refusal.unwrap_or_else(|| format!("Save the {slug}. The change goes into the log.")))
        .on_press_tx(move |s: &mut State, tx| s.save_text_edit(&saved, which, tx))
        .build(k)
        .key(format!("aemorph-{slug}-save"));
    col()
        .w_full()
        .gap(theme::S1)
        .child(area)
        .child(under)
        .child(
            row()
                .w_full()
                .gap(theme::S2)
                .justify_end()
                .child(cancel)
                .child(save),
        )
}
