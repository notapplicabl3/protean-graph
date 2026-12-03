//! One card per open question, on the card's ground inside a hairline: who asks and why, the
//! text, and the answer. An `unknown_spend`, a `reader_cap` or an `order_stopped` question takes
//! its two presses (`controls::yes_no`, whose words say the effect); any other takes text and
//! Send. Every answer goes through `Press::Answer`, and the session says when it can go.

use super::heading;
use crate::state::State;
use crate::theme;
use console::Press;
use console::controls::{YesNo, yes_no as yes_no_words};
use console::models::Question;
use console::{Session, Snapshot};
use rune::{El, TextEdit, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, TextInput};

/// The asker as the operator reads it: the `director` seat is the thinker.
pub fn asker(name: &str) -> String {
    if name == "director" {
        return "Thinker".to_string();
    }
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Unknown".to_string(),
    }
}

/// Whether a question takes Yes or No buttons instead of text.
pub fn takes_yes_no(question: &Question) -> bool {
    yes_no_words(question).is_some()
}

pub fn cards(s: &State, snapshot: &Snapshot, k: &Kit) -> Option<El> {
    let open: Vec<&Question> = snapshot
        .questions
        .iter()
        .filter(|q| q.status == "open")
        .collect();
    if open.is_empty() {
        return None;
    }
    Some(
        col()
            .key("questions")
            .w_full()
            .gap(theme::S2)
            .child(heading(k, "Questions"))
            .children(open.into_iter().map(|q| card(s, q, true, k))),
    )
}

/// One question's card with its answer. `framed` gives it its own ground and hairline; inside
/// the current card, which draws both, it has neither.
pub fn card(s: &State, q: &Question, framed: bool, k: &Kit) -> El {
    let answer = match yes_no_words(q) {
        Some(words) => yes_no(&s.session, q, &words, k),
        None => text_answer(s, q, k),
    };
    let mut card = col()
        .key(format!("question-{}", q.id))
        .role("group")
        .label(format!("Question {}", q.id))
        .w_full()
        .gap(theme::S2);
    if framed {
        card = card
            .padding(theme::INSET)
            .radius(theme::PANEL_RADIUS)
            .fill(theme::tokens(k.dark).panel)
            .border(1.0, k.c.border_muted);
    }
    card.child(
        text(format!(
            "{} · {} · {}",
            asker(&q.asker),
            q.reason.replace('_', " "),
            q.id
        ))
        .key("question-asker")
        .font(k.ty.small_medium)
        .color(k.c.text_muted),
    )
    .child(
        text(q.text.clone())
            .key("question-text")
            .font(k.ty.body)
            .color(k.c.text_base)
            .wrap(),
    )
    .child(answer)
}

/// A button that answers with `words` under `label`, off with the session's reason when it
/// cannot go.
fn answer_button(session: &Session, q: &Question, words: &str, label: &str, k: &Kit) -> El {
    let press = Press::Answer {
        id: q.id.clone(),
        text: words.to_string(),
    };
    let refusal = session.press_refusal(&press);
    let id = q.id.clone();
    let reply = words.to_string();
    let mut button = Button::new(label)
        .variant(if words == "yes" {
            ButtonVariant::Neutral
        } else {
            ButtonVariant::GhostMuted
        })
        .control_size(ControlSize::Large)
        .disabled(refusal.is_some())
        .on_press_tx(move |s: &mut State, tx| s.answer(&id, reply.clone(), tx));
    if let Some(why) = refusal {
        button = button.help(why);
    }
    button.build(k).key(format!("answer-{}-{words}", q.id))
}

fn yes_no(session: &Session, q: &Question, words: &YesNo, k: &Kit) -> El {
    let buttons = row()
        .key("answer-buttons")
        .gap(8.0)
        .child(answer_button(session, q, "yes", words.yes, k))
        .child(answer_button(session, q, "no", words.no, k));
    let Some(effect) = words.effect else {
        return buttons;
    };
    col()
        .key("answer-effect-group")
        .w_full()
        .gap(theme::S2)
        .child(
            text(effect)
                .key("answer-effect")
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted)
                .wrap(),
        )
        .child(buttons)
}

fn text_answer(s: &State, q: &Question, k: &Kit) -> El {
    let empty = TextEdit::new("");
    let edit = s.answers.get(&q.id).unwrap_or(&empty);
    let press = Press::Answer {
        id: q.id.clone(),
        text: edit.text.clone(),
    };
    let refusal = s.session.press_refusal(&press);
    let (id, field_id, send_id) = (q.id.clone(), q.id.clone(), q.id.clone());
    let field = TextInput::new(edit)
        .placeholder("Answer this question…")
        .label(format!("Answer to {}", q.id))
        .on_edit(move |s: &mut State| {
            s.answers
                .entry(id.clone())
                .or_insert_with(|| TextEdit::new(""))
        })
        .on_submit(move |s: &mut State, tx| {
            let text = s.answer_text(&field_id);
            s.answer(&field_id, text, tx);
        })
        .build(k)
        .key(format!("answer-{}-input", q.id))
        .grow(1.0);
    let mut send = Button::new("Send")
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Large)
        .disabled(refusal.is_some())
        .on_press_tx(move |s: &mut State, tx| {
            let text = s.answer_text(&send_id);
            s.answer(&send_id, text, tx);
        });
    if let Some(why) = refusal {
        send = send.help(why);
    }
    row()
        .key("answer-row")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(field)
        .child(send.build(k).key(format!("answer-{}-send", q.id)))
}
