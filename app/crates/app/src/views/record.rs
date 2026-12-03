//! The record of one session, as the lobby gives it, in the session page's shape: the same flow,
//! side panel and Logs over the lobby's record (its log page places the thoughts among the
//! moves), with the record's foot in the composer's place (`RecordFoot`): what the record is,
//! Resume session where the lobby allows it, and Land. A spinner shows while the lobby has not
//! answered; an error shows in the lobby's words.

use super::quiet;
use super::session_page::{Page, frame};
use crate::state::State;
use crate::theme;
use console::LobbyPhase;
use rune::{Cx, El, col, row};
use rune_kit::{Kit, Spinner};

pub fn page(s: &State, task: &str, cx: &mut Cx<State>, k: &Kit, layer: &mut Vec<El>) -> El {
    match s.lobby.record(task) {
        Some(Ok(snapshot)) => {
            let p = Page::record(s, task, snapshot);
            col()
                .key("record")
                .w_full()
                .h_full()
                .min_h(0.0)
                .child(frame(s, &p, Vec::new(), cx, k, layer))
        }
        Some(Err(error)) => waiting(quiet(
            k,
            "record-error",
            format!("The lobby could not read {task}: {error}"),
        )),
        None => waiting(pending(s, task, k)),
    }
}

fn waiting(body: El) -> El {
    col()
        .key("record")
        .w_full()
        .h_full()
        .min_h(0.0)
        .px(theme::S4)
        .pt(theme::S1)
        .pb(theme::S3)
        .child(body)
}

/// A spinner while the lobby answers, or why no lobby answers.
fn pending(s: &State, task: &str, k: &Kit) -> El {
    match s.lobby.phase() {
        LobbyPhase::Attached => row()
            .key("record-pending")
            .gap(10.0)
            .center_y()
            .child(Spinner::new().size(16.0).build(k))
            .child(quiet(
                k,
                "record-pending-words",
                format!("Reading the record of {task}…"),
            )),
        LobbyPhase::Absent(reason) => quiet(
            k,
            "record-pending-words",
            format!("No lobby answers for {task}: {reason}. Run `protean lobby` in a terminal."),
        ),
        LobbyPhase::Searching => quiet(
            k,
            "record-pending-words",
            format!("No lobby answers for {task} yet."),
        ),
    }
}
