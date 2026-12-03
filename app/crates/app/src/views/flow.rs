//! The session flow in the Swift app's chain-of-thought shape (`ThoughtPageView.swift`): one
//! centred column at most 720 points wide that scrolls. The seed and each of the operator's
//! thoughts are right-aligned bubbles; the moves between two thoughts are one group row
//! (`MoveGroup::summary`) that opens to one row per move (`MoveLine`), and a move opens its body
//! in place (`MoveBody`). Under each group, once its work stops, is the thinker's reply in
//! markdown (`GroupReply`), with its earlier replies behind one closed line over it; the seed's
//! bubble has the chips of its files. An ask move that the operator answered ends its group, and
//! the answer follows as a bubble of the operator (`Answer`). The order in flight, when there is
//! one, and the current card close the column. The rules are the library's
//! (`console::record::flow` and `console::record::reply`); this file draws them.

use super::session_page::Page;
use super::{attach, chevron, current, press_row, reply};
use crate::state::State;
use crate::theme;
use console::chat_key::FileStore;
use console::models::{Idea, Move, Snapshot, Thought};
use console::record::beat::{ReplyTo, unit_question};
use console::record::flow::{
    self, MoveBody, MoveGroup, MoveLine, NO_MOVES, UNPLACED, group_default_open,
};
use console::record::order::{self as order_rules, ConnectBody, answer_line};
use console::record::panel::Placement;
use console::record::reply::{
    ANSWER_IN_CARD, Answer, EARLIER_HIDE, EARLIER_LIST, EARLIER_SHOW, EarlierReply, GroupReply,
    ReplyPointer, YOU_ANSWERED, earlier_line, flow_groups, seed_files,
};
use console::record::unit_headline;
use rune::{Cx, El, ScrollSpec, col, row, text};
use rune_kit::Kit;

/// A bubble is at most this share of the column (`ThoughtColumn.bubbleShare`).
pub const BUBBLE_SHARE: f32 = 0.78;

/// The element keys of the flow's own controls that a guide section is the home of
/// (`\covers{control}{…}`): the line over a reply that shows its earlier replies.
pub const CONTROLS: &[&str] = &["reply-earlier"];

pub fn flow(s: &State, p: &Page, placement: Placement, cx: &mut Cx<State>, k: &Kit) -> El {
    let snapshot = p.snapshot;
    let width = cx
        .layout_with("flow-column", |r| r[2])
        .unwrap_or(theme::READING_WIDTH);
    let bubble = (width * BUBBLE_SHARE).max(120.0);
    let groups = flow_groups(snapshot, p.placement.as_ref());
    let newest = groups.last().map(|g| g.id.clone());
    let waiting = !p.destination.requests.is_empty();
    let mut column = col()
        .key("flow-column")
        .w_full()
        .max_w(theme::READING_WIDTH)
        .child(seed(snapshot, bubble, k))
        .children(attach::sent(
            s,
            &FileStore::session(&p.task),
            seed_files(snapshot),
            "seed",
            k,
        ));
    for after in 0..=snapshot.thoughts.len() {
        if after > 0 {
            let thought = &snapshot.thoughts[after - 1];
            let gap = if groups.iter().any(|g| g.after == after - 1) {
                theme::INSET
            } else {
                theme::S2
            };
            let key = format!("thought-{after}");
            column = column
                .child(bubble_row(
                    key.clone(),
                    thought_words(thought),
                    bubble,
                    gap,
                    k,
                ))
                .children(attach::sent(
                    s,
                    &FileStore::session(&p.task),
                    &thought.files,
                    &key,
                    k,
                ));
        }
        if after == snapshot.thoughts.len()
            && p.placement.is_none()
            && after > 0
            && !snapshot.moves.is_empty()
        {
            column = column.child(
                row().w_full().justify_end().pt(theme::S1).child(
                    text(UNPLACED)
                        .key("flow-unplaced")
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_faint)
                        .wrap(),
                ),
            );
        }
        // The groups after this thought: one, or its parts when an answered ask cut it, each
        // followed by its answer.
        for group in groups.iter().filter(|g| g.after == after) {
            let is_newest = newest.as_ref() == Some(&group.id);
            let fallback = group_default_open(is_newest, p.running, waiting);
            let open = s.page.group_open(&p.task, &group.id, fallback);
            column = column.child(group_row(s, p, group, open, placement, k));
            let said = GroupReply::of(group, snapshot, is_newest, p.running, waiting, p.controls());
            let room = width - 2.0 * theme::S1;
            let earlier = s.page.earlier_replies_open(&p.task, &group.id);
            column = column.children(said.map(|r| group_reply(&r, earlier, placement, room, k)));
            column = column.children(
                Answer::after(group, snapshot).map(|answer| answer_row(&answer, bubble, k)),
            );
        }
    }
    if snapshot.moves.is_empty() {
        column = column.child(
            text(NO_MOVES)
                .key("flow-empty")
                .font(k.ty.text_xsmall)
                .color(k.c.text_faint)
                .wrap()
                .pt(theme::INSET),
        );
    }
    column = column.children(current::order(p, k));
    column = column.child(col().w_full().pt(theme::S3).child(current::card(s, p, k)));
    // Where the flow was scrolled: Build comes back to it after Chat (rule 7).
    let place = s.modes.flow_place().clone();
    col()
        .key(crate::state::FLOW)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .on_scroll_offset(move |at| {
            place.set(at.offset[1]);
        })
        .child(
            col()
                .w_full()
                .items_center()
                .px(theme::S3)
                .py(theme::S3)
                .child(column),
        )
}

fn thought_words(thought: &Thought) -> String {
    if thought.text.is_empty() {
        "(empty)".to_string()
    } else {
        thought.text.clone()
    }
}

/// The opening thought, verbatim, as the first bubble.
fn seed(snapshot: &Snapshot, bubble: f32, k: &Kit) -> El {
    let words = snapshot
        .thought
        .as_ref()
        .map(|t| t.thought.clone())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "No opening thought is recorded.".to_string());
    bubble_row("seed".to_string(), words, bubble, 0.0, k)
}

/// The operator's words as a right-aligned bubble on the raised ground, at most `bubble` wide.
/// The Chat tab draws the operator's turns with it too.
pub(crate) fn bubble_row(key: String, words: String, bubble: f32, top: f32, k: &Kit) -> El {
    let t = theme::tokens(k.dark);
    row().w_full().justify_end().pt(top).child(
        col()
            .key(key)
            .max_w(bubble)
            .px(theme::INSET)
            .py(theme::S2)
            .radius(theme::PANEL_RADIUS)
            .fill(t.raised)
            .child(
                text(words)
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .selectable(true)
                    .selection_color(k.selection())
                    .wrap(),
            ),
    )
}

/// One group: `Worked N ticks · M moves · $x`, a chevron, and while closed the newest move's
/// line; open, one row per move.
fn group_row(
    s: &State,
    p: &Page,
    group: &MoveGroup,
    open: bool,
    placement: Placement,
    k: &Kit,
) -> El {
    let summary = group.summary();
    let mut line = row()
        .w_full()
        .min_h(24.0)
        .px(theme::S1)
        .gap(theme::S1)
        .center_y()
        .child(
            text(summary.clone())
                .key("group-summary")
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted),
        )
        .child(chevron(k, open));
    let headline = group.headline_on(p.snapshot);
    if !open && !headline.is_empty() {
        line = line.child(
            text(headline)
                .key("group-headline")
                .font(k.ty.text_xsmall)
                .color(k.c.text_faint)
                .truncate()
                .pl(theme::S1)
                .grow(1.0)
                .shrink(),
        );
    }
    let id = group.id.clone();
    let mut block = col()
        .key(format!("group-{}", group.id))
        .w_full()
        .pt(theme::INSET)
        .child(
            press_row(
                k,
                format!("group-row-{}", group.id),
                summary,
                line,
                move |s: &mut State, _| s.toggle_group(&id, open),
            )
            .help(if open {
                "Hide these moves"
            } else {
                "Show these moves, one line each"
            }),
        );
    if open {
        block = block.child(
            col()
                .key("group-moves")
                .w_full()
                .pl(theme::S2)
                .children(group.moves.iter().map(|m| move_row(s, p, m, placement, k))),
        );
    }
    block
}

/// The operator's answer to the thinker's question (R1, R4): a bubble at the right
/// in the form of a thought's, selectable, with the label `You answered` and no press.
fn answer_row(answer: &Answer, bubble: f32, k: &Kit) -> El {
    let key = format!("answer-{}", answer.move_id);
    col()
        .key(key.clone())
        .role("group")
        .label(YOU_ANSWERED)
        .w_full()
        .child(bubble_row(
            format!("{key}-text"),
            answer.text.clone(),
            bubble,
            theme::INSET,
            k,
        ))
}

/// The thinker's reply under its group: a flat row the width of the
/// column, as a seat turn is (R2), in markdown and selectable, with the pointer of
/// an open ask or a current choice, and Copy, which copies the markdown source. Its earlier
/// replies sit behind one line over its text (`earlier`); `earlier_open`: the operator opened
/// them. `width`: the reply's column.
fn group_reply(
    said: &GroupReply,
    earlier_open: bool,
    placement: Placement,
    width: f32,
    k: &Kit,
) -> El {
    let key = format!("reply-{}", said.group);
    let pointer = said.pointer.as_ref().map(|pointer| match pointer {
        ReplyPointer::Answer => small(k, pointer.words()).key("reply-pointer"),
        ReplyPointer::Choice { move_id } => {
            let request = format!("pick:{move_id}");
            row().key("reply-pointer").child(
                rune_kit::Button::new(pointer.words())
                    .variant(rune_kit::ButtonVariant::Ghost)
                    .on_press_tx(move |s: &mut State, tx| {
                        s.go_to_current(Some(request.clone()), placement, tx)
                    })
                    .help("Its ideas and Pick are in the current card at the foot of the session")
                    .build(k)
                    .key(format!("reply-choice-{move_id}")),
            )
        }
    });
    col()
        .key(key.clone())
        .role("group")
        .label("The thinker said")
        .w_full()
        .gap(theme::S1)
        .pt(theme::S2)
        .px(theme::S1)
        .children(earlier(said, earlier_open, width, k))
        .child(reply::markdown(
            &format!("{key}-text"),
            &said.text,
            false,
            width,
            k,
        ))
        .children(pointer)
        .child(reply::actions(
            format!("{key}-actions"),
            vec![reply::copy(
                format!("{key}-copy"),
                said.copy_text().to_string(),
                k,
            )],
        ))
}

/// A reply's earlier replies (S86, S87): with none, nothing. Else one
/// line, `Earlier replies (n)` with its chevron, a press with the expanded state, closed until
/// the operator opens it; open, each earlier reply, oldest first, beside the bar of a quote.
fn earlier(said: &GroupReply, open: bool, width: f32, k: &Kit) -> Vec<El> {
    if said.earlier.is_empty() {
        return Vec::new();
    }
    let words = earlier_line(said.earlier.len());
    let group = said.group.clone();
    let line = row()
        .gap(theme::S1)
        .center_y()
        .min_h(22.0)
        .child(chevron(k, open))
        .child(
            text(words.clone())
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted),
        );
    let press = press_row(k, "reply-earlier", words, line, move |s: &mut State, _| {
        s.toggle_earlier_replies(&group)
    })
    .expanded(open)
    .help(if open { EARLIER_HIDE } else { EARLIER_SHOW });
    let mut out = vec![row().w_full().child(press)];
    if open {
        let bar = 2.0;
        let room = width - bar - theme::S2;
        out.push(
            row()
                .key("reply-earlier-list")
                .role("group")
                .label(EARLIER_LIST)
                .w_full()
                .gap(theme::S2)
                .pb(theme::S1)
                .child(
                    rune::el()
                        .w(bar)
                        .h_full()
                        .fill(k.c.border_muted)
                        .a11y_hidden(),
                )
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(theme::S2)
                        .children(said.earlier.iter().map(|e| earlier_reply(e, room, k))),
                ),
        );
    }
    out
}

/// One earlier reply: its move's headline as a small label, and its text in markdown as the reply
/// draws it, selectable.
fn earlier_reply(said: &EarlierReply, width: f32, k: &Kit) -> El {
    let key = format!("earlier-{}", said.move_id);
    col()
        .key(key.clone())
        .w_full()
        .gap(2.0)
        .child(
            text(said.headline.clone())
                .key(format!("{key}-label"))
                .font(k.ty.text_xsmall)
                .color(k.c.text_faint)
                .wrap(),
        )
        .child(reply::markdown(
            &format!("{key}-text"),
            &said.text,
            false,
            width,
            k,
        ))
}

/// One move: its glyph, its headline, UNVERIFIED on an explore, a chevron where a body exists,
/// and its cost; open, its body under it.
fn move_row(s: &State, p: &Page, m: &Move, placement: Placement, k: &Kit) -> El {
    let line = MoveLine::of(m, p.snapshot, p.controls());
    let open = line.has_body && s.page.move_open(&p.task, &m.id);
    let mut content = row()
        .w_full()
        .min_h(24.0)
        .px(theme::S1)
        .gap(theme::S2)
        .center_y()
        .child(
            text(line.glyph)
                .font(theme::glyph())
                .color(k.c.text_faint)
                .w(14.0)
                .a11y_hidden(),
        )
        .child(
            text(line.headline.clone())
                .key("move-headline")
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .shrink(),
        );
    if let Some(label) = line.unverified {
        content = content.child(
            text(label)
                .key("move-unverified")
                .font(theme::mono_small())
                .color(k.c.text_muted)
                .help(if m.kind == "connect" {
                    order_rules::REPORT_UNVERIFIED
                } else {
                    "Nothing grades an explore: its finding is unverified and never integrated"
                }),
        );
    }
    if line.has_body {
        content = content.child(chevron(k, open));
    }
    content = content.child(rune::el().grow(1.0).a11y_hidden()).child(
        text(line.cost.clone())
            .key("move-cost")
            .font(theme::mono_small())
            .color(k.c.text_muted)
            .help("This move's cost as the brain booked it"),
    );
    let key = format!("move-{}", m.id);
    let head = if line.has_body {
        let id = m.id.clone();
        press_row(
            k,
            key.clone(),
            format!("{}, {}", line.headline, m.id),
            content,
            move |s: &mut State, _| s.toggle_move(&id),
        )
    } else {
        content.key(key.clone())
    };
    let mut block = col().w_full().child(head);
    if open && let Some(body) = &line.body {
        block = block.child(
            col()
                .key(format!("move-body-{}", m.id))
                .w_full()
                .pl(20.0)
                .pb(theme::S2)
                .gap(theme::S2)
                .child(move_body(m, body, placement, k)),
        );
    }
    block
}

fn small(k: &Kit, words: impl Into<String>) -> El {
    text(words.into())
        .font(k.ty.text_xsmall)
        .color(k.c.text_muted)
        .selectable(true)
        .selection_color(k.selection())
        .wrap()
}

/// A label and its value on one line, the label in the small mono face.
fn labelled(k: &Kit, label: &str, value: String) -> El {
    row()
        .w_full()
        .gap(theme::S2)
        .items_start()
        .child(
            text(label.to_uppercase())
                .font(theme::micro())
                .color(k.c.text_faint)
                .w(64.0),
        )
        .child(small(k, value).grow(1.0).shrink())
}

fn move_body(m: &Move, body: &MoveBody, placement: Placement, k: &Kit) -> El {
    let mut out = col().w_full().gap(theme::S1);
    match body {
        MoveBody::Ideas {
            current,
            note,
            ideas,
            picks,
        } => {
            if *current {
                let request = format!("pick:{}", m.id);
                out = out.child(
                    rune_kit::Button::new(flow::CURRENT_CHOICE)
                        .variant(rune_kit::ButtonVariant::Ghost)
                        .on_press_tx(move |s: &mut State, tx| {
                            s.go_to_current(Some(request.clone()), placement, tx)
                        })
                        .help(
                            "Its ideas and Pick are in the current card at the foot of the session",
                        )
                        .build(k)
                        .key(format!("go-choice-{}", m.id)),
                );
            }
            if let Some(note) = note {
                out = out.child(small(k, *note));
            }
            for pick in picks {
                out = out.child(
                    text(pick.line())
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_base)
                        .wrap(),
                );
            }
            out = out.children(ideas.iter().map(|idea| idea_line(idea, k)));
        }
        MoveBody::Explore {
            outcome,
            brief,
            branch,
            report,
        } => {
            out = out.child(labelled(k, "Outcome", outcome.clone()));
            if let Some(brief) = brief {
                out = out.child(labelled(k, "Brief", brief.clone()));
            }
            if let Some(branch) = branch {
                out = out.child(labelled(k, "Branch", branch.clone()));
            }
            if let Some(report) = report {
                out = out.child(labelled(k, "Report", report.clone()));
            }
        }
        MoveBody::Task {
            line,
            units,
            held,
            dropped,
        } => {
            if !line.is_empty() {
                out = out.child(small(k, line.clone()));
            }
            for unit in units {
                out = out.child(labelled(
                    k,
                    &unit.id,
                    format!(
                        "{} · {}",
                        unit.status,
                        unit_headline(&unit.summary, &unit.intent)
                    ),
                ));
                if let Some(question) = unit_question(unit) {
                    out = out.child(question_line(&unit.id, question, k));
                }
            }
            if !held.is_empty() {
                out = out.child(small(k, "Held proposal: not admitted until Approve."));
                for unit in held {
                    out = out.child(labelled(
                        k,
                        &unit.id,
                        unit_headline(&unit.summary, &unit.intent),
                    ));
                }
            }
            if *dropped {
                out = out.child(small(
                    k,
                    "No unit entered: the plan went back or the reader refused it.",
                ));
            }
        }
        MoveBody::Ask { line, question } => {
            out = out.child(small(k, line.clone()));
            if let Some(q) = question {
                out = out.child(labelled(k, "Asked", q.text.clone()));
                if let Some(answer) = &q.answer {
                    out = out.child(labelled(k, "Answer", answer.clone()));
                } else if q.status == "open" {
                    out = out.child(small(k, ANSWER_IN_CARD));
                }
            }
        }
        MoveBody::Reply(reply) => {
            match &reply.to {
                ReplyTo::Unit(unit) => {
                    let line = match &reply.unit_line {
                        Some(words) => format!("{unit} · {words}"),
                        None => unit.clone(),
                    };
                    out = out.child(labelled(k, "Unit", line));
                }
                ReplyTo::Question(q) => {
                    out = out.child(labelled(k, "Question", format!("{q} of the order")));
                }
                ReplyTo::Unknown => {}
            }
            out = out.child(labelled(k, "Answer", reply.answer.clone()));
            if let Some(why) = &reply.why {
                out = out.child(labelled(k, "Why", why.clone()));
            }
        }
        MoveBody::Connect(order) => out = connect_body(out, order, k),
    }
    out
}

/// An order's body: the task, what it returns, the outcome, the order and its branch, the
/// thinker's own answers, and the report.
fn connect_body(mut out: El, order: &ConnectBody, k: &Kit) -> El {
    out = out.child(labelled(k, "Task", order.task.clone()));
    if let Some(returns) = &order.returns {
        out = out.child(labelled(k, "Returns", returns.clone()));
    }
    out = out.child(labelled(k, "Outcome", order.outcome.clone()));
    if let Some(id) = &order.order {
        out = out.child(labelled(k, "Order", id.clone()));
    }
    if let Some(branch) = &order.branch {
        out = out.child(labelled(k, "Branch", branch.clone()));
    }
    for answer in &order.answers {
        out = out.child(labelled(k, "Answered", answer_line(answer)));
    }
    if let Some(report) = &order.report {
        out = out.child(labelled(k, "Report", report.clone()));
    }
    out
}

/// A unit's open question under its row, aligned with the row's value.
fn question_line(id: &str, words: String, k: &Kit) -> El {
    row().w_full().pl(64.0 + theme::S2).child(
        text(words)
            .key(format!("unit-question-{id}"))
            .font(k.ty.text_xsmall)
            .color(k.c.text_muted)
            .selectable(true)
            .selection_color(k.selection())
            .wrap()
            .grow(1.0)
            .shrink(),
    )
}

/// One idea as the flow records it: its id, its case, what exploring it costs and what it
/// serves. The flow's copy takes no Pick.
pub fn idea_line(idea: &Idea, k: &Kit) -> El {
    col()
        .key(format!("idea-{}", idea.id))
        .w_full()
        .gap(2.0)
        .py(theme::S1)
        .child(
            row()
                .w_full()
                .gap(theme::S2)
                .items_start()
                .child(
                    text(idea.id.clone())
                        .font(theme::mono_small())
                        .color(k.c.text_muted),
                )
                .child(
                    text(if idea.case_line.is_empty() {
                        "(no case)".to_string()
                    } else {
                        idea.case_line.clone()
                    })
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_base)
                    .wrap()
                    .grow(1.0)
                    .shrink(),
                ),
        )
        .child(
            text(format!(
                "Cost: {} · serves {}",
                or_dash(&idea.cost),
                or_dash(&idea.serves)
            ))
            .font(k.ty.small)
            .color(k.c.text_faint)
            .wrap(),
        )
}

fn or_dash(value: &str) -> &str {
    if value.is_empty() { "–" } else { value }
}
