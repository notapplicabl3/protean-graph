//! The thinker's reply in the flow (S88 to S90): under each group of moves between two
//! thoughts of the operator, one reply in markdown, made from what the record has. Its text is
//! the standing as the group's last move left it (`moves[].standing`). While the group's work
//! runs, the group has no reply: its steps show (S89), and the reply comes when the work stops.
//! The standings that the group's earlier moves left are its earlier replies, which the flow
//! shows only in a section that the operator opens (S86, S87). An ask move whose question the
//! operator answered ends its group, as a thought does, and the answer follows it as the
//! operator's own turn (R1, R4).
//! Pure: the snapshot and the page's facts are arguments.

use crate::models::{Move, Snapshot};
use crate::record::current::PickGate;
use crate::record::flow::{
    CURRENT_CHOICE, FlowPlacement, MoveGroup, group_default_open, headline, move_groups,
};

/// The words in an open ask's body, and at the end of a reply whose last move asked.
pub const ANSWER_IN_CARD: &str = "Open: answer it in the current card.";

/// Where a reply points at its end: the pointer that its group's body has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplyPointer {
    /// The last move asked a question that is still open: `ANSWER_IN_CARD`.
    Answer,
    /// The last move offered ideas that take a pick now: `CURRENT_CHOICE`, a press that goes to
    /// the choice of this move.
    Choice { move_id: String },
}

impl ReplyPointer {
    /// The pointer's words.
    pub fn words(&self) -> &'static str {
        match self {
            ReplyPointer::Answer => ANSWER_IN_CARD,
            ReplyPointer::Choice { .. } => CURRENT_CHOICE,
        }
    }
}

/// One reply of the thinker under a group of moves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupReply {
    /// The group's id (`g0`, `g1`, …).
    pub group: String,
    /// The reply's markdown source: the standing as the group's last move left it.
    pub text: String,
    /// The pointer at its end, when the last move is an open ask or a current ideas move.
    pub pointer: Option<ReplyPointer>,
    /// The standings that the group's earlier moves left, oldest first.
    pub earlier: Vec<EarlierReply>,
}

/// One earlier reply of a group: the standing that one of its moves left, before the move whose
/// standing is the group's reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EarlierReply {
    /// The move's id (`m3`).
    pub move_id: String,
    /// The move's headline as the flow writes it (`flow::headline`).
    pub headline: String,
    /// The standing, a markdown source.
    pub text: String,
}

/// The closed line over a reply with earlier replies: `Earlier replies (2)`.
pub fn earlier_line(count: usize) -> String {
    format!("Earlier replies ({count})")
}

/// The tooltip of the closed line.
pub const EARLIER_SHOW: &str = "Show the thinker's earlier replies in this group, oldest first";
/// The tooltip of the open line.
pub const EARLIER_HIDE: &str = "Hide the earlier replies";
/// The accessible label of the open section.
pub const EARLIER_LIST: &str = "Earlier replies";
/// The accessible label of the operator's answer in the flow.
pub const YOU_ANSWERED: &str = "You answered";

/// The operator's answer to the question of an ask move, as the flow shows it after that move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// The ask move whose question it answers.
    pub move_id: String,
    /// The question's id (`q1`).
    pub question: String,
    /// The answer as the operator wrote it.
    pub text: String,
}

impl Answer {
    /// The answer of `m`: only for an `ask` move whose question (`moves[].question`, found in
    /// `questions[]`) has the status `answered` and an answer with words. An open question, a
    /// question that a thought superseded, and a question that no move names give none.
    pub fn of(m: &Move, snapshot: &Snapshot) -> Option<Answer> {
        if m.kind != "ask" {
            return None;
        }
        let id = m.question.as_deref()?;
        let question = snapshot.questions.iter().find(|q| q.id == id)?;
        let text = question.answer.as_deref()?;
        (question.status == "answered" && !text.trim().is_empty()).then(|| Answer {
            move_id: m.id.clone(),
            question: question.id.clone(),
            text: text.to_string(),
        })
    }

    /// The answer that follows `group` in the flow: its last move's. An answered ask move always
    /// ends its group (`flow_groups`), so each answer follows the group of its move.
    pub fn after(group: &MoveGroup, snapshot: &Snapshot) -> Option<Answer> {
        Answer::of(group.moves.last()?, snapshot)
    }
}

/// The flow's groups: the groups of `move_groups`, each cut after each ask move that the operator
/// answered (`Answer::of`), as a thought cuts the moves. The part up to the first such move keeps
/// the group's id (`g1`); each later part has the group's id and the id of the ask move before it
/// (`g1-m4`), so no id changes as moves join a part. A group with no answered ask move is the
/// group of `move_groups`, whole. An answered ask move that is the group's last move cuts nothing:
/// no part is empty. A part of a cut group has no tick count, because the log counts ticks for
/// the whole group only.
pub fn flow_groups(snapshot: &Snapshot, placement: Option<&FlowPlacement>) -> Vec<MoveGroup> {
    let mut parts = Vec::new();
    for group in move_groups(&snapshot.thoughts, &snapshot.moves, placement) {
        let ends: Vec<usize> = group
            .moves
            .iter()
            .enumerate()
            .filter(|(i, m)| *i + 1 < group.moves.len() && Answer::of(m, snapshot).is_some())
            .map(|(i, _)| i + 1)
            .collect();
        if ends.is_empty() {
            parts.push(group);
            continue;
        }
        let mut start = 0;
        let mut id = group.id.clone();
        for end in ends.into_iter().chain([group.moves.len()]) {
            let mut part = MoveGroup::new(group.after, group.moves[start..end].to_vec(), None);
            part.id = id;
            id = format!("{}-{}", group.id, group.moves[end - 1].id);
            parts.push(part);
            start = end;
        }
    }
    parts
}

/// The choices that new parts of the flow take: for the operator's open state of a group, or for
/// its earlier replies. `groups` are the flow's groups (`flow_groups`), `seen` says whether the
/// page showed a part before, and `own` is the operator's choice on a part. Each part that the
/// page did not show before and that has no choice of its own takes the choice of the part that
/// it was cut from: the part before it of the same group, which held its moves until an answer
/// cut them. A part whose source has no choice keeps its default. A choice that the operator
/// makes on a part afterwards is its own, and holds for that part alone.
pub fn cut_choices(
    groups: &[MoveGroup],
    seen: impl Fn(&str) -> bool,
    own: impl Fn(&str) -> Option<bool>,
) -> Vec<(String, bool)> {
    let mut taken: Vec<(String, bool)> = Vec::new();
    for pair in groups.windows(2) {
        let (from, part) = (&pair[0], &pair[1]);
        if from.after != part.after || seen(&part.id) || own(&part.id).is_some() {
            continue;
        }
        let earlier = taken.iter().find(|(id, _)| *id == from.id).map(|(_, c)| *c);
        if let Some(choice) = earlier.or_else(|| own(&from.id)) {
            taken.push((part.id.clone(), choice));
        }
    }
    taken
}

impl GroupReply {
    /// What Copy copies: the markdown source.
    pub fn copy_text(&self) -> &str {
        &self.text
    }

    /// The reply under `group` on `snapshot`'s page; `None` while the group's work runs, and
    /// when the record has no words for it. `newest`: the group is the flow's newest. `running`
    /// and `waiting`: the session runs, and it waits on the operator (the rule that holds a group
    /// open, `group_default_open`). `live`: the page has live controls.
    ///
    /// The text is the `standing` of the group's last move. For the newest group, when that field
    /// is empty, it is the snapshot's `thought.standing`. An older group whose last move has no
    /// `standing` (a record from before the field) has no reply. The earlier replies are the
    /// standings of the moves before the last (`earlier`).
    pub fn of(
        group: &MoveGroup,
        snapshot: &Snapshot,
        newest: bool,
        running: bool,
        waiting: bool,
        live: bool,
    ) -> Option<GroupReply> {
        if group_default_open(newest, running, waiting) {
            return None;
        }
        let last = group.moves.last()?;
        let mut text = last.carries.standing.trim();
        if text.is_empty() && newest {
            text = snapshot.thought.as_ref().map_or("", |t| t.standing.trim());
        }
        if text.is_empty() {
            return None;
        }
        Some(GroupReply {
            group: group.id.clone(),
            text: text.to_string(),
            pointer: pointer(last, snapshot, live),
            earlier: earlier(&group.moves, text),
        })
    }
}

/// The earlier replies of `moves`, whose reply is `reply`: for each move before the last, in
/// order, its standing when it has words and when it differs from the standing of the move after
/// it. For the move before the last, the standing after it is `reply`. So a move that left the
/// standing as it was adds no entry, and the reply never shows twice.
fn earlier(moves: &[Move], reply: &str) -> Vec<EarlierReply> {
    let standing = |i: usize| {
        if i + 1 == moves.len() {
            reply
        } else {
            moves[i].carries.standing.trim()
        }
    };
    (0..moves.len().saturating_sub(1))
        .filter(|&i| !standing(i).is_empty() && standing(i) != standing(i + 1))
        .map(|i| EarlierReply {
            move_id: moves[i].id.clone(),
            headline: headline(&moves[i]),
            text: standing(i).to_string(),
        })
        .collect()
}

/// The pointer of the last move, by the rules of its body: an ask whose question is still open,
/// or an ideas move that takes a pick now on a page with live controls.
fn pointer(last: &Move, snapshot: &Snapshot, live: bool) -> Option<ReplyPointer> {
    match last.kind.as_str() {
        "ask" => {
            let id = last.question.as_deref()?;
            let question = snapshot.questions.iter().find(|q| q.id == id)?;
            (question.answer.is_none() && question.status == "open").then_some(ReplyPointer::Answer)
        }
        "ideas" => (live && PickGate::is_current(last, snapshot)).then(|| ReplyPointer::Choice {
            move_id: last.id.clone(),
        }),
        _ => None,
    }
}

/// The ids of the files that the seed named (`thought.files`): its bubble shows them as sent chips.
pub fn seed_files(snapshot: &Snapshot) -> &[String] {
    snapshot.thought.as_ref().map_or(&[], |t| &t.files[..])
}

#[cfg(test)]
#[path = "reply_tests.rs"]
mod tests;
