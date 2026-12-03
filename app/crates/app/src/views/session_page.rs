//! The page of the session that `state/current` names, in the Swift app's shape
//! (`SessionPage.swift`): the flow in one centred column with the side panel at its right (beside
//! it from 780 points of pane width, over the flow under that), Logs under the flow when open,
//! then the foot (the status row, the composer, Mode, the ticks and Spend), which the panel never
//! covers. More ▸ Graph puts the graph in the whole pane. An ended run keeps its last snapshot on
//! the page under a notice with the resume command; with no snapshot at all, the page names the
//! task, the phase in words and the resume command.

use super::{command, flow, foot, graph, logs, panel, quiet, seam, seam_beside};
use crate::state::State;
use crate::theme;
use console::attach::Composer;
use console::models::HistorySource;
use console::record::current::{Destination, PageMode, RunFace, WorkMotion};
use console::record::flow::FlowPlacement;
use console::record::panel::{Placement, SidePanel};
use console::status::{Facts, Link, Status};
use console::{Phase, Snapshot};
use rune::{Cx, El, col, row, text};
use rune_kit::{Kit, Spinner};

/// What one session page draws from: the snapshot shown, its one status, the page's mode, where
/// the status row leads, and where the thoughts sit among the moves.
pub struct Page<'a> {
    pub task: String,
    pub snapshot: &'a Snapshot,
    pub status: Status,
    pub mode: PageMode,
    pub destination: Destination,
    /// From the log's rows; `None` when the log does not say.
    pub placement: Option<FlowPlacement>,
    /// The console holds the snapshot (the live route), so its controls show.
    pub live: bool,
    /// A named call runs on the attached page (`WorkMotion::working`).
    pub working: bool,
    /// The session runs, the gap between two calls included (`WorkMotion::running`).
    pub running: bool,
    /// The run indicator's face (`RunFace::of`).
    pub face: RunFace,
}

impl<'a> Page<'a> {
    /// The live route: the console's snapshot under its phase.
    pub fn live(s: &'a State, snapshot: &'a Snapshot) -> Page<'a> {
        let task = snapshot.task.clone();
        let status = Status::of_snapshot(Some(snapshot), s.session.phase());
        let mode = s.page_mode(&task);
        let rows = match s.session.history_page(HistorySource::Log) {
            Some(Ok(page)) if page.task == task || page.task.is_empty() => Some(&page.lines),
            _ => None,
        };
        let attached = matches!(s.session.phase(), Phase::Attached { .. });
        Page::new(s, task, snapshot, status, mode, rows, true, attached)
    }

    /// A record route: the lobby's record, read without a stream.
    pub fn record(s: &'a State, task: &str, snapshot: &'a Snapshot) -> Page<'a> {
        let status = Status::of(&Facts::of_snapshot(Some(snapshot), Link::Idle));
        let rows = match s.lobby.page(task) {
            Some(Ok(page)) => Some(&page.lines),
            _ => None,
        };
        Page::new(
            s,
            task.to_string(),
            snapshot,
            status,
            PageMode::Record,
            rows,
            false,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn new(
        s: &State,
        task: String,
        snapshot: &'a Snapshot,
        status: Status,
        mode: PageMode,
        rows: Option<&Vec<console::models::HistoryEntry>>,
        live: bool,
        attached: bool,
    ) -> Page<'a> {
        let destination = Destination::new(
            Some(snapshot),
            &status,
            mode,
            s.page.requests.selected(&task),
        );
        let placement = rows.and_then(|r| FlowPlacement::from_log(r, &snapshot.moves));
        let working = WorkMotion::working(&status, Some(snapshot), attached, false);
        let running = WorkMotion::running(&status, attached);
        let face = RunFace::of(Some(snapshot), attached);
        Page {
            task,
            snapshot,
            status,
            mode,
            destination,
            placement,
            live,
            working,
            running,
            face,
        }
    }

    /// The page has live controls: an ideas move takes a Pick, the card's buttons press.
    pub fn controls(&self) -> bool {
        self.mode != PageMode::Record
    }
}

pub fn page(s: &State, cx: &mut Cx<State>, k: &Kit, layer: &mut Vec<El>) -> El {
    match (s.session.phase(), s.session.snapshot()) {
        (Phase::NoBrain { .. }, _) | (Phase::Ended { .. }, None) => no_brain(s, k),
        (_, None) => connecting(s, k),
        (_, Some(snapshot)) => {
            let p = Page::live(s, snapshot);
            col()
                .key("session")
                .w_full()
                .h_full()
                .min_h(0.0)
                .child(frame(s, &p, notices(s, k), cx, k, layer))
        }
    }
}

/// The pane's width from the last layout; the window's first width less the sidebar before one.
pub fn pane_width(cx: &mut Cx<State>) -> f32 {
    cx.layout_with("page-pane", |r| r[2])
        .unwrap_or(crate::SIZE.0 - theme::SIDEBAR_WIDTH)
}

/// The page's frame, for the live page and a record alike: the notices, then the flow with the
/// side panel and Logs, then the foot; or the Graph in the whole pane. A panel beside the flow
/// takes the pane's whole height, to its bottom: the foot is then under the flow only (the
/// operator, 2026-12-01: "fix this to go all the way to the bottom"). The frame has no ground of
/// its own. It shows the main pane's ground, the page, so the toolbar, the flow and the foot are
/// one ground, and the pane's hairline at the sidebar shows.
pub fn frame(
    s: &State,
    p: &Page,
    notes: Vec<El>,
    cx: &mut Cx<State>,
    k: &Kit,
    layer: &mut Vec<El>,
) -> El {
    let pane = pane_width(cx);
    let noted = !notes.is_empty();
    let shell = col()
        .key("page-pane")
        .w_full()
        .h_full()
        .min_h(0.0)
        .children(notes)
        .children(noted.then(|| seam(k)));
    if s.page.graph_shown(&p.task) {
        return shell
            .child(graph::pane(s, p, cx, k))
            .children(s.page.logs_open.then(|| logs::drawer(s, p, k)));
    }
    let state = s.page.panel(&p.task);
    let placement = SidePanel::placement(f64::from(pane));
    let shown = state.shown_width(f64::from(pane)) as f32;
    let area = col()
        .key("flow-area")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(flow::flow(s, p, placement, cx, k))
        .children(s.page.logs_open.then(|| logs::drawer(s, p, k)));
    let host = col().key("host").w_full().grow(1.0).min_h(0.0);
    let page = match state.open() {
        Some(_) if !state.expanded() && placement == Placement::Beside => {
            let side = panel::panel(s, p, placement, k, layer).w(shown).h_full();
            let column = col()
                .key("flow-column")
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .min_h(0.0)
                .child(host.child(area))
                .child(foot::foot(s, p, placement, k, layer));
            shell.child(
                row()
                    .key("beside")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .child(column)
                    .child(seam_beside(k))
                    .child(side),
            )
        }
        open => {
            let host = match open {
                None => host.child(area),
                Some(_) if state.expanded() => {
                    host.child(panel::panel(s, p, placement, k, layer).w_full().h_full())
                }
                Some(_) => {
                    host.child(area)
                        .child(panel::panel(s, p, placement, k, layer).w(shown).pin(
                            None,
                            Some(0.0),
                            Some(0.0),
                            Some(0.0),
                        ))
                }
            };
            shell
                .child(host)
                .child(foot::foot(s, p, placement, k, layer))
        }
    };
    // A drop on the live page attaches to its thought composer; the chat panel takes its own.
    if p.live {
        super::attach::drop_target(page, s, &Composer::Thought(p.task.clone()))
    } else {
        page
    }
}

/// The task, the phase in words, and the command that continues the session.
fn no_brain(s: &State, k: &Kit) -> El {
    let (task, words, command_line) = match s.session.phase() {
        Phase::NoBrain {
            task,
            reason,
            resume_command,
            ..
        } => (
            task.clone(),
            format!("No brain serves the session: {reason}."),
            resume_command.clone(),
        ),
        Phase::Ended {
            task,
            resume_command,
            ..
        } => {
            let status = Status::of_snapshot(s.session.snapshot(), s.session.phase());
            (
                task.clone(),
                format!(
                    "The run ended: no live brain serves it. {}: {}",
                    status.label, status.explanation
                ),
                resume_command.clone(),
            )
        }
        _ => (None, String::new(), s.root.resume_command()),
    };
    col()
        .key("no-brain")
        .w_full()
        .h_full()
        .padding(theme::S5)
        .gap(theme::INSET)
        .child(
            text(task.unwrap_or_else(|| "No session".to_string()))
                .key("no-brain-task")
                .font(theme::heading())
                .color(k.c.text_base)
                .selectable(true),
        )
        .child(quiet(k, "no-brain-words", words))
        .child(quiet(
            k,
            "no-brain-hint",
            "To continue it, run this in a terminal:",
        ))
        .child(command(k, "resume-command", &command_line))
}

fn connecting(s: &State, k: &Kit) -> El {
    let again = matches!(
        s.session.phase(),
        Phase::Reconnecting { .. } | Phase::Connecting { attempt: 1.., .. }
    );
    let words = if again {
        "Reconnecting to the brain…"
    } else {
        "Connecting to the brain…"
    };
    col()
        .key("connecting")
        .w_full()
        .padding(theme::S5)
        .gap(10.0)
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(Spinner::new().size(16.0).build(k))
                .child(quiet(k, "connecting-words", words)),
        )
        .children(s.session.connection_error().map(|why| {
            text(format!("The last attempt failed: {why}"))
                .key("connection-error")
                .font(k.ty.text_xsmall)
                .color(k.c.warning.fg)
                .wrap()
        }))
}

/// What sits above the flow when the page is not a plain live view: the end of the run with
/// its resume command, a reconnect in progress with its last failure, and a failed refresh.
/// Each one shows only while it holds.
fn notices(s: &State, k: &Kit) -> Vec<El> {
    let mut out = Vec::new();
    let warn = |key: &str, words: String| {
        text(words)
            .key(key)
            .font(k.ty.text_xsmall)
            .color(k.c.warning.fg)
            .wrap()
    };
    match s.session.phase() {
        Phase::Ended { resume_command, .. } => {
            let status = Status::of_snapshot(s.session.snapshot(), s.session.phase());
            out.push(
                col()
                    .key("ended-notice")
                    .w_full()
                    .px(theme::S3)
                    .py(theme::S2)
                    .gap(6.0)
                    .fill(theme::tokens(k.dark).page)
                    .child(quiet(
                        k,
                        "ended-words",
                        format!(
                            "The run ended: {}. {} To continue it, run this in a terminal:",
                            status.label, status.explanation
                        ),
                    ))
                    .child(command(k, "resume-command", resume_command)),
            );
        }
        Phase::Reconnecting { .. } | Phase::Connecting { attempt: 1.., .. } => {
            let why = s
                .session
                .connection_error()
                .map(|w| format!(" The last attempt failed: {w}"))
                .unwrap_or_default();
            out.push(
                row()
                    .key("reconnect-notice")
                    .w_full()
                    .px(theme::S3)
                    .py(6.0)
                    .gap(8.0)
                    .center_y()
                    .child(Spinner::new().size(12.0).build(k))
                    .child(warn(
                        "reconnect-words",
                        format!("Reconnecting to the brain… Every control waits.{why}"),
                    )),
            );
        }
        _ => {}
    }
    if let Some(why) = s.session.refresh_error() {
        out.push(
            row().key("refresh-notice").w_full().px(theme::S3).py(6.0).child(warn(
                "refresh-words",
                format!(
                    "The latest refresh failed ({why}). The snapshot shown can be older than the brain's state."
                ),
            )),
        );
    }
    out
}
