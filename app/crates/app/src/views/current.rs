//! The current card (`Session/CurrentCard.swift`): where the status row leads. It answers the
//! selected request in place (`record::current::Destination`): a question's card with its
//! answer, the pick with its ideas and Pick, held work with what Approve releases and Approve
//! (a held order: its rows, its limits and the words above Approve), the spending limit with
//! Extend…, paused with Resume. A chooser leads when more than one request needs a response.
//! Without a request it names the work under way in the record's words, or what a record is;
//! Ready is one muted line. Above the card, the order in flight is one block
//! (`record::order::OrderBlock`). Every press goes through the session.

use super::controls::extend_probe;
use super::session_page::Page;
use super::{flow, questions, tint_color};
use crate::state::State;
use crate::theme;
use console::Press;
use console::models::HeldUnit;
use console::models::beat::OrderRow;
use console::models::{Idea, Move};
use console::record::current::{ActivityWords, CurrentRequest, Destination, PageMode};
use console::record::flow::{HeldBody, HeldProposal, pick_text};
use console::record::order::{HeldOrderCard, OrderBlock};
use console::record::readouts::SpendLevel;
use console::record::unit_headline;
use console::status::Kind;
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

pub fn card(s: &State, p: &Page, k: &Kit) -> El {
    let d = &p.destination;
    if d.ready {
        return col().key("current").w_full().child(
            text(Destination::READY_TEXT)
                .key("current-ready")
                .font(k.ty.text_xsmall)
                .color(k.c.text_faint)
                .wrap(),
        );
    }
    let border = if d.needed > 0 {
        tint_color(k, p.status.tint).alpha(0.6)
    } else {
        k.c.border_muted
    };
    let mut card = col()
        .key("current")
        .role("group")
        .label("Current")
        .w_full()
        .padding(theme::INSET)
        .gap(theme::S1)
        .radius(theme::PANEL_RADIUS)
        .border(1.0, border);
    if d.needed > 1 {
        card = card.child(chooser(p, k));
    }
    if p.mode == PageMode::Recovering {
        card = card.child(
            text("Sending is unavailable while the connection recovers. Your drafts stay.")
                .key("current-recovering")
                .font(k.ty.small_medium)
                .color(k.c.warning.fg)
                .wrap(),
        );
    }
    card.children(subject(s, p, k))
}

/// The requests side by side, the selected one marked; a press selects it for this session.
fn chooser(p: &Page, k: &Kit) -> El {
    let d = &p.destination;
    let requests: Vec<&CurrentRequest> = d
        .requests
        .iter()
        .filter(|r| **r != CurrentRequest::Thought)
        .collect();
    row()
        .key("chooser")
        .role("group")
        .label(format!(
            "{} responses needed; choose one to answer",
            d.needed
        ))
        .w_full()
        .gap(theme::S1)
        .flex_wrap()
        .pb(theme::S1)
        .children(requests.into_iter().enumerate().map(|(i, r)| {
            let on = d.selected.as_ref() == Some(r);
            let id = r.id();
            Button::new(format!("{} · {}", i + 1, r.short()))
                .variant(if on {
                    ButtonVariant::Neutral
                } else {
                    ButtonVariant::Ghost
                })
                .control_size(ControlSize::Regular)
                .on_press(move |s: &mut State| s.select_request(&id))
                .build(k)
                .key(format!("request-{}", r.id()))
        }))
}

/// The card's first line: the state, a note, and the action at the trailing end.
fn head(k: &Kit, title: String, note: Option<String>, action: Option<El>) -> El {
    row()
        .key("current-head")
        .w_full()
        .min_h(24.0)
        .gap(theme::S2)
        .center_y()
        .child(
            text(title)
                .key("current-title")
                .role("heading")
                .font(theme::section())
                .color(k.c.text_base),
        )
        .children(note.map(|n| {
            text(n)
                .key("current-note")
                .font(k.ty.small_medium)
                .color(k.c.text_faint)
                .truncate()
                .shrink()
        }))
        .child(rune::el().grow(1.0).a11y_hidden())
        .children(action)
}

/// The card's one sentence.
fn sentence(k: &Kit, words: Option<String>) -> Option<El> {
    words.filter(|w| !w.is_empty()).map(|w| {
        text(w)
            .key("current-sentence")
            .font(k.ty.text_xsmall)
            .color(k.c.text_muted)
            .selectable(true)
            .selection_color(k.selection())
            .wrap()
    })
}

/// A small action for `press`: off with the session's reason as its help when it cannot go.
fn action(
    s: &State,
    key: &str,
    label: &str,
    press: Press,
    on_press: impl Fn(&mut State, &mut rune::Tx) + 'static,
    k: &Kit,
) -> El {
    let refusal = s.session.press_refusal(&press);
    let mut button = Button::new(label)
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Regular)
        .disabled(refusal.is_some())
        .on_press_tx(on_press);
    if let Some(why) = refusal {
        button = button.help(why);
    }
    button.build(k).key(key)
}

fn subject(s: &State, p: &Page, k: &Kit) -> Vec<El> {
    let snapshot = p.snapshot;
    let mut out = Vec::new();
    match &p.destination.selected {
        Some(CurrentRequest::Question { id, move_id }) => {
            out.push(head(
                k,
                format!("Question {id}"),
                move_id.as_ref().map(|m| format!("Asked in {m}")),
                None,
            ));
            match snapshot.open_question(id) {
                Some(q) => out.push(questions::card(s, q, false, k)),
                None => out.extend(sentence(
                    k,
                    Some(format!("Question {id} is not in the record yet.")),
                )),
            }
        }
        Some(CurrentRequest::Pick { move_id }) => {
            out.push(head(
                k,
                "Choose an idea".to_string(),
                Some(format!("From {move_id}")),
                None,
            ));
            if let Some(m) = snapshot.moves.iter().find(|m| &m.id == move_id) {
                out.extend(sentence(
                    k,
                    Some("Pick one, or redirect with a thought below.".to_string()),
                ));
                out.push(
                    col()
                        .key("current-ideas")
                        .w_full()
                        .children(m.ideas.iter().map(|idea| pick_row(s, m, idea, k))),
                );
            }
        }
        Some(CurrentRequest::Approval { .. }) => {
            if let Some(held) = snapshot.held.as_ref().filter(|h| !h.approved) {
                let proposal = HeldProposal::on(held, snapshot);
                let approve = action(
                    s,
                    "press-approve",
                    &proposal.approve_label,
                    Press::Approve,
                    |s: &mut State, tx| s.press(Press::Approve, tx),
                    k,
                );
                // A held order's words sit above Approve, at the card's foot.
                let (in_head, at_foot) = match &proposal.body {
                    HeldBody::Order(card) => (None, Some((card, approve))),
                    _ => (Some(approve), None),
                };
                out.push(head(
                    k,
                    "Held for approval".to_string(),
                    Some(proposal.releases.clone()),
                    in_head,
                ));
                out.push(held_body(&proposal.body, k));
                if let Some((card, approve)) = at_foot {
                    out.push(order_foot(card, approve, k));
                }
            }
        }
        Some(CurrentRequest::Extend { reason }) => {
            let extend = action(
                s,
                "card-extend",
                "Extend…",
                extend_probe(),
                |s: &mut State, _| s.open_extend(),
                k,
            );
            out.push(head(k, "Spending limit".to_string(), None, Some(extend)));
            let reason = if reason.is_empty() {
                "The brain supplied no reason".to_string()
            } else {
                reason.clone()
            };
            out.extend(sentence(k, Some(format!("{reason}. Extend to continue."))));
        }
        Some(CurrentRequest::Resume) => {
            let resume = action(
                s,
                "card-resume",
                "Resume",
                Press::Resume,
                |s: &mut State, tx| s.press(Press::Resume, tx),
                k,
            );
            out.push(head(k, "Paused".to_string(), None, Some(resume)));
            out.extend(sentence(
                k,
                Some(if p.status.kind == Kind::Paused {
                    p.status.explanation.clone()
                } else {
                    "Resume to let the session continue.".to_string()
                }),
            ));
        }
        Some(CurrentRequest::Thought) => {
            out.push(head(k, p.status.label.clone(), None, None));
            out.extend(sentence(k, Some(p.status.explanation.clone())));
        }
        None if p.mode == PageMode::Record => {
            out.push(head(k, p.status.label.clone(), None, None));
            out.extend(sentence(k, Some(p.status.explanation.clone())));
        }
        None => {
            let words = ActivityWords::new(&p.status, Some(snapshot));
            out.push(head(k, words.title, None, None));
            out.extend(sentence(k, words.detail));
        }
    }
    out
}

/// One idea with its Pick: a plain thought `Go with <move>/<idea>: <case>` through the session.
fn pick_row(s: &State, m: &Move, idea: &Idea, k: &Kit) -> El {
    let press = Press::Think {
        text: pick_text(m, idea),
        decide: false,
        files: Vec::new(),
    };
    let sent = press.clone();
    let pick = action(
        s,
        &format!("pick-{}-{}", m.id, idea.id),
        "Pick",
        press,
        move |s: &mut State, tx| s.press(sent.clone(), tx),
        k,
    );
    row()
        .w_full()
        .gap(theme::S3)
        .items_start()
        .child(flow::idea_line(idea, k).grow(1.0).shrink())
        .child(row().pt(theme::S1).child(pick))
}

/// What Approve releases, by its kind.
fn held_body(body: &HeldBody, k: &Kit) -> El {
    let line = |words: String| {
        text(words)
            .font(k.ty.text_xsmall)
            .color(k.c.text_muted)
            .selectable(true)
            .selection_color(k.selection())
            .wrap()
    };
    let mut out = col().key("held-body").w_full().gap(theme::S1);
    match body {
        HeldBody::Plan(units) => {
            for unit in units {
                out = out.child(held_unit(unit, k));
            }
        }
        HeldBody::Retry { unit, attempt } => {
            out = out.child(line(format!(
                "A retry of {unit}, attempt {}.",
                attempt.map_or("?".to_string(), |a| a.to_string())
            )));
        }
        HeldBody::Explore { move_id, brief } => {
            out = out.child(line(format!("Explore {move_id}: {brief}")));
            out = out.child(line(
                "Held: Approve runs it; a thought returns it to the thinker.".to_string(),
            ));
        }
        HeldBody::Order(card) => {
            out = out.children(
                card.rows
                    .iter()
                    .enumerate()
                    .map(|(i, r)| order_row(i, r, k)),
            );
            if let Some(limits) = &card.limits {
                out = out.child(
                    text(limits.clone())
                        .key("held-order-limits")
                        .font(theme::mono_small())
                        .color(k.c.text_muted)
                        .pt(theme::S1),
                );
            }
            if let Some(unit) = &card.unit {
                out = out.child(held_unit(unit, k));
            }
        }
        HeldBody::Other(kind) => out = out.child(line(format!("Held work of kind {kind}."))),
    }
    out
}

/// A held unit as a plan shows it: its id, its sentence, and what it waits for.
fn held_unit(unit: &HeldUnit, k: &Kit) -> El {
    let after = if unit.needs.is_empty() {
        String::new()
    } else {
        format!(" · after {}", unit.needs.join(", "))
    };
    row()
        .key(format!("held-{}", unit.id))
        .w_full()
        .gap(theme::S2)
        .items_start()
        .child(
            text(unit.id.clone())
                .font(theme::mono_small())
                .color(k.c.text_muted)
                .w(40.0),
        )
        .child(
            text(format!(
                "{}{after}",
                unit_headline(&unit.summary, &unit.intent)
            ))
            .font(k.ty.text_xsmall)
            .color(k.c.text_muted)
            .selectable(true)
            .selection_color(k.selection())
            .wrap()
            .grow(1.0)
            .shrink(),
        )
}

/// One row of a held order, as its connector built it: its label, and its text whole.
fn order_row(i: usize, line: &OrderRow, k: &Kit) -> El {
    row()
        .key(format!("held-row-{i}"))
        .w_full()
        .gap(theme::S2)
        .items_start()
        .child(
            text(line.label.clone())
                .font(k.ty.small_medium)
                .color(k.c.text_muted)
                .w(96.0)
                .pt(1.0),
        )
        .child(
            text(line.text.clone())
                .font(k.ty.text_xsmall)
                .color(k.c.text_base)
                .selectable(true)
                .selection_color(k.selection())
                .wrap()
                .grow(1.0)
                .shrink(),
        )
}

/// A held order's foot: the words that no request reaches the connector before the approve,
/// then Approve.
fn order_foot(card: &HeldOrderCard, approve: El, k: &Kit) -> El {
    col()
        .key("held-order-foot")
        .w_full()
        .pt(theme::S1)
        .gap(theme::S2)
        .child(
            text(card.note.clone())
                .key("held-order-note")
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted)
                .wrap(),
        )
        .child(row().w_full().justify_end().child(approve))
}

/// The order in flight as one block above the current card; `None` without an order or without
/// the `connectors` capability.
pub fn order(p: &Page, k: &Kit) -> Option<El> {
    let block = OrderBlock::of(p.snapshot)?;
    let t = theme::tokens(k.dark);
    let line = |key: &str, words: String, ink| {
        text(words)
            .key(key)
            .font(k.ty.text_xsmall)
            .color(ink)
            .selectable(true)
            .selection_color(k.selection())
            .wrap()
    };
    let spend_ink = match block.spend.level {
        SpendLevel::Normal => k.c.text_muted,
        SpendLevel::Near => theme::readable(t.warning, k.dark),
        SpendLevel::Over => theme::readable(t.critical, k.dark),
    };
    let mut out = col()
        .key("order-block")
        .role("group")
        .label(block.title.clone())
        .w_full()
        .padding(theme::INSET)
        .gap(theme::S1)
        .radius(theme::PANEL_RADIUS)
        .border(1.0, k.c.border_muted)
        .child(head(k, block.title.clone(), block.returns.clone(), None))
        .child(line("order-state", block.state.clone(), k.c.text_base));
    if let Some(words) = &block.unreachable {
        out = out.child(
            text(words.clone())
                .key("order-unreachable")
                .font(k.ty.small_medium)
                .color(theme::readable(t.critical, k.dark))
                .wrap(),
        );
    }
    // The order's rows, as its connector built them, on one line.
    if !block.rows.is_empty() {
        out = out.child(line("order-facts", block.rows.join(" · "), k.c.text_muted));
    }
    out = out.child(
        text(block.spend.text.clone())
            .key("order-spend")
            .font(theme::mono_small())
            .color(spend_ink)
            .wrap()
            .help("What the order spent, of its limits. The connector's figure is booked apart from the session's allowance."),
    );
    for (i, q) in block.questions.iter().enumerate() {
        let mut ask = col()
            .key(format!("order-question-{i}"))
            .w_full()
            .gap(2.0)
            .pt(theme::S1)
            .child(
                row()
                    .w_full()
                    .gap(theme::S2)
                    .items_start()
                    .child(
                        text(q.id.clone())
                            .font(theme::mono_small())
                            .color(k.c.text_muted)
                            .pt(2.0),
                    )
                    .child(
                        text(q.question.clone())
                            .font(k.ty.ui)
                            .color(k.c.text_base)
                            .selectable(true)
                            .selection_color(k.selection())
                            .wrap()
                            .grow(1.0)
                            .shrink(),
                    ),
            );
        if let Some(options) = &q.options {
            ask = ask.child(line(
                "order-question-options",
                options.clone(),
                k.c.text_faint,
            ));
        }
        ask = ask.child(line(
            "order-question-status",
            q.status.clone(),
            k.c.text_muted,
        ));
        out = out.child(ask);
    }
    if let Some(summary) = block.summary {
        out = out.child(line("order-summary", summary, k.c.text_faint));
    }
    Some(col().w_full().pt(theme::S3).child(out))
}
