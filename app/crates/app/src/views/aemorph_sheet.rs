//! The sheet of New aemorph (rules A7 to A9; F2.9: a sheet asks
//! for a simple task, and its Done press has a Cancel beside it): two fields, `Name` and `What is
//! this aemorph about?`, then Cancel and `Create aemorph`. From a chat (A8) the name holds the
//! chat's title, one line says that the chat moves into the new aemorph, and the confirm press
//! says `Create and move`. A refusal before the send, and the create on its way, turn the confirm
//! press off and say why in its tooltip; the lobby's refusal, or a move that failed, shows in the sheet in the lobby's
//! words, and the sheet stays open. The sheet's phase is the library's (`Lobby::start_sheet`);
//! every press goes through the state.

use crate::state::State;
use crate::theme;
use console::lobby::StartFrom;
use console::record::aemorph::{
    ABOUT_FIELD, ABOUT_HELP, CREATE, CREATE_AND_MOVE, MOVES, NAME_FIELD, SHEET_FROM_TITLE,
    SHEET_TITLE,
};
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, TextArea, TextInput};

/// The sheet's width: room for a name of fifty characters and a few lines of text.
const WIDTH: f32 = 460.0;

/// A field's label over it.
fn label(k: &Kit, words: &str) -> El {
    text(words.to_string())
        .font(k.ty.small_medium)
        .color(k.c.text_muted)
        .a11y_hidden()
}

/// Pushes the sheet into the layer while the library keeps one open.
pub fn sheet(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let Some(sheet) = s.lobby.start_sheet() else {
        return;
    };
    let from_chat = matches!(sheet.from, StartFrom::Chat(_));
    let page = &s.aemorphs.page;
    let refusal = s.lobby.sheet_refusal(&page.name.text, &page.about.text);
    let name = TextInput::new(&page.name)
        .placeholder(NAME_FIELD)
        .label(NAME_FIELD)
        .width(None)
        .on_edit(|s: &mut State| &mut s.aemorphs.page.name)
        .on_submit(|s: &mut State, tx| s.submit_start_aemorph(tx))
        .build(k)
        .key("aemorph-sheet-name");
    let about = TextArea::new(&page.about)
        .placeholder(ABOUT_HELP)
        .label(ABOUT_FIELD)
        .width(None)
        .auto_grow(3, 8)
        .on_edit(|s: &mut State| &mut s.aemorphs.page.about)
        .build(k)
        .key("aemorph-sheet-about");
    let go = Button::new(if from_chat { CREATE_AND_MOVE } else { CREATE })
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Regular)
        .disabled(refusal.is_some())
        .help(refusal.unwrap_or_else(|| {
            if from_chat {
                "Make the aemorph, and move this chat into it".to_string()
            } else {
                "Make the aemorph. Its keeper writes the first instructions".to_string()
            }
        }))
        .on_press_tx(|s: &mut State, tx| s.submit_start_aemorph(tx))
        .build(k)
        .key("aemorph-sheet-create");
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .on_press(State::cancel)
        .build(k)
        .key("dialog-cancel");
    let mut body = col()
        .key("aemorph-sheet-body")
        .w_full()
        .px(16.0)
        .pb(16.0)
        .gap(theme::S2);
    if from_chat {
        body = body.child(
            text(MOVES)
                .key("aemorph-sheet-move")
                .role("note")
                .font(k.ty.ui)
                .color(k.c.text_base)
                .wrap()
                .pb(theme::S1),
        );
    }
    body = body
        .child(label(k, NAME_FIELD))
        .child(name)
        .child(label(k, ABOUT_FIELD).pt(theme::S1))
        .child(about);
    if let Some(why) = &sheet.refusal {
        body = body.child(
            text(why.clone())
                .key("aemorph-sheet-refusal")
                .role("alert")
                .font(k.ty.small)
                .color(k.c.danger.fg)
                .wrap(),
        );
    }
    let buttons = row()
        .key("dialog-buttons")
        .w_full()
        .pt(theme::S2)
        .gap(8.0)
        .justify_end()
        .child(cancel)
        .child(go);
    let title = if from_chat {
        SHEET_FROM_TITLE
    } else {
        SHEET_TITLE
    };
    rune_kit::Dialog::new("aemorph-sheet", title)
        .open(true)
        .fit()
        .width(WIDTH)
        .on_close(State::cancel)
        .child(body.child(buttons))
        .build(k, layer);
}
