//! Steer of an aemorph on its page (rules A10, A11, A13 and A14: the texts are on the page, each
//! with its own press, and each change shows in the log). With the capability `aemorph_steer`:
//! the press `Steer` beside Edit in the head of the Instructions section; the field that it opens
//! under the head, in the form of the edit field (the label, the field with its count against the
//! bound, the reason when the send press is off, one quiet line, then Cancel and `Steer`); a row
//! of kind `steer` in Changes (`Steer`, what it changed, the operator's words on one line, then
//! the keeper's why, or `No change.`, or `The aemorph did not update.`); and the operator's words
//! whole in its opened change. An archived aemorph has none of these. The values and the rules are
//! the library's (`Lobby::steer_phase`, `console::record::aemorph_steer`); every press goes
//! through the state.

use super::heading;
use crate::state::State;
use crate::theme;
use console::lobby::SteerPhase;
use console::models::aemorph::{Aemorph, AemorphLogRow};
use console::record::aemorph_keeper::{CANCEL, UPDATING};
use console::record::aemorph_steer::{
    self as words, FIELD_LABEL, LINE, PLACEHOLDER, SEND_HELP, STEER, STEER_HELP, YOUR_WORDS,
};
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, TextArea};

/// The element keys of the controls of Steer, each with a `\covers{control}{…}` home in the
/// guide.
pub const CONTROLS: &[&str] = &[
    "aemorph-steer",
    "aemorph-steer-field",
    "aemorph-steer-count",
    "aemorph-steer-send",
    "aemorph-steer-cancel",
    "aemorph-change-steer",
    "aemorph-change-words",
];

/// The id of `Steer…` in the aemorph's menu, for its `\covers{menu}{…}` home in the guide.
pub const STEER_MENU_ITEM: &str = "aemorph-menu-steer";

/// The press `Steer` in the head of the Instructions section of `page`, while its field is
/// closed; none without `aemorph_steer` and for an archived aemorph. It is off with the reason
/// while a field of a text holds a change.
pub fn press(s: &State, page: &Aemorph, k: &Kit) -> Option<El> {
    let id = page.id.as_str();
    if !s.lobby.steer_offered(id) || s.lobby.steer_phase(id) != SteerPhase::Closed {
        return None;
    }
    let refusal = s.steer_open_refusal(id);
    let opened = page.id.clone();
    Some(
        Button::new(STEER)
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .disabled(refusal.is_some())
            .help(refusal.unwrap_or_else(|| STEER_HELP.to_string()))
            .on_press_tx(move |s: &mut State, tx| s.open_steer(&opened, tx))
            .build(k)
            .key("aemorph-steer"),
    )
}

/// The field of Steer of `page` under the head of the Instructions section, while it is open:
/// its label, the field, the reason and the count under it, the quiet line, then Cancel and
/// `Steer`. None while it is closed.
pub fn field(s: &State, page: &Aemorph, k: &Kit) -> Option<El> {
    let id = page.id.clone();
    let phase = s.lobby.steer_phase(&id);
    if phase == SteerPhase::Closed {
        return None;
    }
    let draft = s.aemorphs.page.steer_field(&id);
    let over = words::over(&draft.text);
    let refusal = s.lobby.steer_refusal(&id, &draft.text);
    let sending = matches!(phase, SteerPhase::Sending { .. });
    // Under the field: the lobby's words of the last refusal, else why the press is off when the
    // words are too long or the aemorph updates; an empty field says it in the tooltip.
    let note = match phase {
        SteerPhase::Open { refusal: Some(why) } => Some(why),
        _ => refusal
            .clone()
            .filter(|why| over || why.as_str() == UPDATING || sending),
    };
    let t = theme::tokens(k.dark);
    let alert = theme::readable(t.critical, k.dark);
    let edited = id.clone();
    let area = TextArea::new(&draft)
        .label(FIELD_LABEL)
        .placeholder(PLACEHOLDER)
        .width(None)
        .auto_grow(3, 10)
        .invalid(over)
        .on_edit(move |s: &mut State| s.aemorphs.page.steer_field_mut(&edited))
        .build(k)
        .key("aemorph-steer-field");
    let count = text(words::count(&draft.text))
        .key("aemorph-steer-count")
        .font(theme::mono_small())
        .color(if over { alert } else { k.c.text_muted });
    let under = row()
        .w_full()
        .gap(theme::S2)
        .items_start()
        .child(col().grow(1.0).shrink().children(note.map(|why| {
            text(why)
                .key("aemorph-steer-note")
                .role("status")
                .font(k.ty.text_xsmall)
                .color(if over { alert } else { k.c.text_muted })
                .wrap()
        })))
        .child(count);
    let (cancelled, sent) = (id.clone(), id.clone());
    let cancel = Button::new(CANCEL)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .disabled(sending)
        .help(if sending {
            words::SENDING.to_string()
        } else {
            "Close the field. Nothing is sent.".to_string()
        })
        .on_press(move |s: &mut State| s.cancel_steer(&cancelled))
        .build(k)
        .key("aemorph-steer-cancel");
    let send = Button::new(STEER)
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Small)
        .disabled(refusal.is_some())
        .help(refusal.unwrap_or_else(|| SEND_HELP.to_string()))
        .on_press_tx(move |s: &mut State, tx| s.send_steer(&sent, tx))
        .build(k)
        .key("aemorph-steer-send");
    Some(
        col()
            .key("aemorph-steer-box")
            .role("group")
            .label(FIELD_LABEL)
            .w_full()
            .gap(theme::S1)
            .child(
                text(FIELD_LABEL)
                    .key("aemorph-steer-label")
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .a11y_hidden(),
            )
            .child(area)
            .child(under)
            .child(
                text(LINE)
                    .key("aemorph-steer-line")
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted)
                    .wrap(),
            )
            .child(
                row()
                    .w_full()
                    .gap(theme::S2)
                    .justify_end()
                    .child(cancel)
                    .child(send),
            ),
    )
}

/// The parts of a row of kind `steer` after its time, when the lobby steers: `Steer`, what it
/// changed, the operator's words on one line (cut with an ellipsis), then the keeper's why, or
/// what the row says when the keeper changed nothing or failed. None for any other row.
pub fn row_parts(s: &State, r: &AemorphLogRow, k: &Kit) -> Option<Vec<El>> {
    if !(s.lobby.serves_steer() && r.is_steer()) {
        return None;
    }
    let mut parts = vec![
        text(STEER)
            .font(k.ty.ui_medium)
            .color(k.c.text_base)
            .a11y_hidden(),
    ];
    parts.extend(
        words::what(r).map(|what| text(what).font(k.ty.ui).color(k.c.text_base).a11y_hidden()),
    );
    let failed = r.error.is_some();
    let ink = if failed {
        theme::readable(theme::tokens(k.dark).warning, k.dark)
    } else {
        k.c.text_muted
    };
    parts.push(
        text(words::quoted(r))
            .key("aemorph-change-steer")
            .font(k.ty.ui)
            .color(k.c.text_base)
            .truncate()
            .shrink()
            .min_w(0.0)
            .max_w(280.0)
            .a11y_hidden(),
    );
    parts.push(
        text(words::outcome(r))
            .font(k.ty.ui)
            .color(ink)
            .truncate()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .a11y_hidden(),
    );
    Some(parts)
}

/// The operator's words whole in the opened change of a steer, under `Your words`; none for any
/// other change.
pub fn your_words(s: &State, r: &AemorphLogRow, k: &Kit) -> Option<El> {
    if !(s.lobby.serves_steer() && r.is_steer()) {
        return None;
    }
    let said = r.steer.clone().unwrap_or_default();
    Some(
        col()
            .key("aemorph-change-words")
            .role("group")
            .label(YOUR_WORDS)
            .w_full()
            .gap(theme::S2)
            .child(heading(k, YOUR_WORDS))
            .child(
                text(said)
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .selectable(true)
                    .selection_color(k.selection())
                    .wrap()
                    .w_full(),
            ),
    )
}
