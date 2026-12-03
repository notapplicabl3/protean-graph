//! The notices (`Attention.swift`, `NotificationRouting.swift`), derived from snapshot
//! transitions only. After each applied snapshot, `Notice::between` and `Notice::documents` give
//! the library's notices; beside them a question not seen before, a ceiling stop that starts to
//! wait, work newly held for approve, and the brain gone while attached (once per attach). What
//! already waits in the first snapshot of a session was there before the app watched: it posts
//! nothing. Each notice posts once, and not at all while its kind or the master switch is off
//! (`NoticeSettings`) or the process cannot post (`rune_notify::available`, false for a bare
//! binary and every scene). A click brings the window forward on the page of the session the
//! notice was about, and follows its `NoticeRoute`: the flow at its move, the current card at its
//! question, or the page as it is.

use crate::route::Route;
use crate::state::State;
use console::models::Question;
use console::record::current::RequestSelection;
use console::record::flow::FlowPlacement;
use console::record::notices::{CommittedDocument, Notice, NoticeRoute, NoticeSettings};
use console::record::panel::Placement;
use console::record::reply::flow_groups;
use console::{Phase, Snapshot};
use std::collections::HashSet;

/// Where the console stands, as the notices read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// The stream is open on a live brain.
    Attached,
    /// No live brain serves the session any more.
    Gone,
    /// Connecting or reconnecting: nothing to tell.
    Between,
}

impl Link {
    pub fn of(phase: &Phase) -> Link {
        match phase {
            Phase::Attached { .. } => Link::Attached,
            Phase::NoBrain { .. } | Phase::Ended { .. } => Link::Gone,
            Phase::Connecting { .. } | Phase::Reconnecting { .. } => Link::Between,
        }
    }
}

/// What the notices remember between two snapshots.
#[derive(Default)]
pub struct Attention {
    task: Option<String>,
    previous: Option<Snapshot>,
    seen_questions: HashSet<String>,
    ceiling_wait: Option<String>,
    held_wait: Option<String>,
    /// The ids posted for this session: the same transition seen twice posts once.
    posted: HashSet<String>,
    holds: u64,
    ceilings: u64,
    gone: u64,
    /// Set on attach, spent by one brain-gone notice.
    armed: bool,
}

/// A ceiling stop that waits for `extend`: stopped, not closed, on a live brain.
pub fn ceiling_wait(snapshot: &Snapshot) -> Option<String> {
    let stopped = snapshot.live && snapshot.terminal.as_deref() == Some("stopped");
    if !stopped || snapshot.is_closed() {
        return None;
    }
    let reason = snapshot.stop_reason.clone().unwrap_or_default();
    Some(if reason.is_empty() {
        "a ceiling".to_string()
    } else {
        reason
    })
}

/// Work that waits for `approve`, keyed with the thought count, so a move proposed again after a
/// thought counts as newly held.
pub fn held_wait(snapshot: &Snapshot) -> Option<String> {
    let held = snapshot.held.as_ref().filter(|h| !h.approved)?;
    Some(format!("{}#{}", held.label(), held.thoughts))
}

/// The documents each branch committed, as the document notices read them; `None` without
/// artifacts.
pub fn committed(snapshot: &Snapshot) -> Option<Vec<CommittedDocument>> {
    let artifacts = snapshot.artifacts.as_ref()?;
    Some(
        artifacts
            .documents()
            .into_iter()
            .map(|d| CommittedDocument {
                branch: d.branch,
                path: d.path,
                tip: d.tip,
            })
            .collect(),
    )
}

/// The open questions of a snapshot.
fn open_questions(snapshot: &Snapshot) -> Vec<&Question> {
    snapshot
        .questions
        .iter()
        .filter(|q| q.status == "open")
        .collect()
}

/// The Dock badge: the count of open questions on the attached session, empty when there are
/// none or nothing is attached.
pub fn badge(snapshot: Option<&Snapshot>, phase: &Phase) -> String {
    let holds = matches!(phase, Phase::Attached { .. } | Phase::Reconnecting { .. });
    match snapshot.filter(|_| holds).map(|s| open_questions(s).len()) {
        Some(n) if n > 0 => n.to_string(),
        _ => String::new(),
    }
}

impl Attention {
    /// The notices to post after an apply, each once, without the kinds switched off. `why` says
    /// why the brain is gone, for that notice.
    pub fn observe(
        &mut self,
        snapshot: Option<&Snapshot>,
        link: Link,
        why: &str,
        settings: &NoticeSettings,
    ) -> Vec<Notice> {
        let mut out = Vec::new();
        match link {
            Link::Attached => self.armed = true,
            Link::Gone if self.armed => {
                self.armed = false;
                // A run that ended on its own left its terminal snapshot: that is no loss.
                if let Some(s) = snapshot.filter(|s| s.terminal.is_none()) {
                    self.gone += 1;
                    out.push(Notice::brain_gone(&s.task, why, self.gone));
                }
            }
            _ => {}
        }
        if let Some(snapshot) = snapshot
            && self.previous.as_ref() != Some(snapshot)
        {
            out.extend(self.changes(snapshot));
        }
        out.retain(|n| settings.enabled(n.kind) && self.posted.insert(n.id.clone()));
        out
    }

    fn changes(&mut self, snapshot: &Snapshot) -> Vec<Notice> {
        let task = snapshot.task.clone();
        let open = open_questions(snapshot);
        let ceiling = ceiling_wait(snapshot);
        let held = held_wait(snapshot);
        if self.task.as_deref() != Some(task.as_str()) {
            // First sight of a session: what stands now was there before the app watched.
            self.task = Some(task);
            self.seen_questions = open.iter().map(|q| q.id.clone()).collect();
            self.ceiling_wait = ceiling;
            self.held_wait = held;
            self.posted.clear();
            self.previous = Some(snapshot.clone());
            return Vec::new();
        }
        let old = self.previous.as_ref();
        let mut out = Notice::between(old, snapshot);
        let before = old.and_then(committed);
        out.extend(Notice::documents(
            &task,
            before.as_deref(),
            committed(snapshot).as_deref(),
            &snapshot.moves,
        ));
        for question in open {
            if self.seen_questions.insert(question.id.clone()) {
                out.push(Notice::question(question, &task));
            }
        }
        if ceiling.is_some() && ceiling != self.ceiling_wait {
            self.ceilings += 1;
            out.push(Notice::ceiling(snapshot, self.ceilings));
        }
        self.ceiling_wait = ceiling;
        if let (Some(_), Some(work)) = (&held, &snapshot.held)
            && held != self.held_wait
        {
            self.holds += 1;
            out.push(Notice::held(work, &task, self.holds));
        }
        self.held_wait = held;
        self.previous = Some(snapshot.clone());
        out
    }
}

/// A notice as the system's notification: its session and its route as string info, for the
/// click.
pub fn notification(notice: &Notice, task: &str) -> rune_notify::Notification {
    let mut n = rune_notify::Notification::new(notice.id.clone(), notice.title.clone())
        .body(notice.body.clone())
        .info("task", task);
    n = match &notice.route {
        NoticeRoute::Flow { move_id } => {
            let n = n.info("route", "flow");
            match move_id {
                Some(id) => n.info("move", id.clone()),
                None => n,
            }
        }
        NoticeRoute::Session { question } => {
            let n = n.info("route", "session");
            match question {
                Some(id) => n.info("question", id.clone()),
                None => n,
            }
        }
        NoticeRoute::Window => n.info("route", "window"),
    };
    n
}

/// A click's session and route, from the notification's info; `None` for a route this app did
/// not post.
pub fn route_of(click: &rune_notify::Click) -> Option<(Option<String>, NoticeRoute)> {
    let task = click.get("task").map(str::to_string);
    let route = match click.get("route")? {
        "flow" => NoticeRoute::Flow {
            move_id: click.get("move").map(str::to_string),
        },
        "session" => NoticeRoute::Session {
            question: click.get("question").map(str::to_string),
        },
        "window" => NoticeRoute::Window,
        _ => return None,
    };
    Some((task, route))
}

impl State {
    /// After an apply: the notices the change earns, posted once each where the process can post.
    pub(crate) fn follow_attention(&mut self) {
        let why = self
            .session
            .connection_error()
            .unwrap_or("the brain's console is gone")
            .to_string();
        let notices = self.attention.observe(
            self.session.snapshot(),
            Link::of(self.session.phase()),
            &why,
            &self.shell.prefs.notices,
        );
        if self.scene || !rune_notify::available() {
            return;
        }
        let task = self
            .session
            .snapshot()
            .map(|s| s.task.clone())
            .unwrap_or_default();
        for notice in &notices {
            rune_notify::post(&notification(notice, &task));
        }
    }

    /// A click on a notice: the window comes forward on the page of the session it was about,
    /// at its move or its question.
    pub fn follow_click(&mut self, click: &rune_notify::Click, tx: &mut rune::Tx) {
        if !self.scene && rune_notify::available() {
            rune_notify::bring_to_front();
        }
        let Some((task, route)) = route_of(click) else {
            return;
        };
        let console_task = self.session.snapshot().map(|s| s.task.clone());
        let page = match task {
            Some(task) if Some(&task) != console_task.as_ref() => Route::Record(task),
            _ => Route::Live,
        };
        self.close_shell_panels();
        self.open(page);
        match route {
            NoticeRoute::Window => {}
            NoticeRoute::Session { question } => {
                let request = question.map(|q| format!("question:{q}"));
                self.go_to_current(request, Placement::Overlay, tx);
            }
            NoticeRoute::Flow { move_id } => self.go_to_move(move_id.as_deref(), tx),
        }
    }

    /// The flow at one move: an overlaid panel gives way, the Graph and More close, the move's
    /// group opens and the move's body with it, and the flow scrolls to it.
    pub fn go_to_move(&mut self, move_id: Option<&str>, tx: &mut rune::Tx) {
        let Some(task) = self.page_task() else { return };
        self.page.tool = None;
        self.show_graph(false);
        let mut none = RequestSelection::default();
        if self
            .page
            .panels
            .jump(&task, None, Placement::Overlay, &mut none)
        {
            self.page.set_document(&task, None);
        }
        let Some(id) = move_id else { return };
        let snapshot = match &self.route {
            Route::Live => self.session.snapshot().cloned(),
            _ => match self.lobby.record(&task) {
                Some(Ok(s)) => Some(s.clone()),
                _ => None,
            },
        };
        let Some(snapshot) = snapshot else { return };
        let page = if self.console_serves(&task) {
            self.session
                .history_page(console::models::HistorySource::Log)
        } else {
            self.lobby.page(&task)
        };
        let placement = match page {
            Some(Ok(p)) => FlowPlacement::from_log(&p.lines, &snapshot.moves),
            _ => None,
        };
        let groups = flow_groups(&snapshot, placement.as_ref());
        if let Some(group) = groups.iter().find(|g| g.moves.iter().any(|m| m.id == id)) {
            // Each part that shows takes its choices first, so this one holds for its group alone.
            self.follow_flow_parts();
            self.page.set_group(&task, &group.id, true);
        }
        let has_body = snapshot
            .moves
            .iter()
            .any(|m| m.id == id && console::record::flow::has_body(m));
        if has_body && !self.page.move_open(&task, id) {
            self.page.toggle_move(&task, id);
        }
        tx.scroll_into_view(format!("move-{id}"));
    }
}

#[cfg(test)]
#[path = "attention_tests.rs"]
mod tests;
