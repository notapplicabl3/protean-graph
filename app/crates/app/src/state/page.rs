//! The session page's own choices, kept by session as the Swift app's `WindowChrome` keeps them:
//! the side panel (`record::panel::SidePanels`), the request the operator chose to answer first
//! (`record::current::RequestSelection`), each move group and move the operator opened or
//! closed, each group whose earlier replies the operator opened (a part that an answer cuts from
//! a group takes the group's choice: `record::reply::cut_choices`), whether the Graph shows, the
//! document the panel reads, the open tick bands, and the Context tab's sections the operator
//! opened (every row of a list, the whole goal, Details).
//! Logs and the open popover are the window's. None of it is sent anywhere; none of it is truth.

use crate::route::Route;
use crate::state::State;
use console::ArtifactDocument;
use console::models::{HistoryCursor, HistorySource};
use console::record::context::Section;
use console::record::current::{PageMode, RequestSelection};
use console::record::flow::{FlowPlacement, MoveGroup};
use console::record::panel::{Placement, SidePanel, SidePanelTab, SidePanels};
use console::record::reply::{cut_choices, flow_groups};
use std::collections::{HashMap, HashSet};

/// The popover open over the page: More from the toolbar, Spend from the foot, and the run
/// indicator's menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    More,
    Spend,
    Run,
}

/// The four segments of Logs, in the Swift app's order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LogSegment {
    #[default]
    Events,
    Transcript,
    Ticks,
    Connection,
}

impl LogSegment {
    pub const ALL: [LogSegment; 4] = [
        LogSegment::Events,
        LogSegment::Transcript,
        LogSegment::Ticks,
        LogSegment::Connection,
    ];

    pub fn title(self) -> &'static str {
        match self {
            LogSegment::Events => "Events",
            LogSegment::Transcript => "Transcript",
            LogSegment::Ticks => "Ticks",
            LogSegment::Connection => "Connection",
        }
    }

    pub fn index(self) -> usize {
        LogSegment::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }
}

/// The page's choices. A key is a session's task, then a group's, a move's or a band's id.
#[derive(Default)]
pub struct PageState {
    pub panels: SidePanels,
    pub requests: RequestSelection,
    groups: HashMap<(String, String), bool>,
    moves: HashSet<(String, String)>,
    /// The groups whose earlier replies show, by session and group id.
    earlier_replies: HashSet<(String, String)>,
    /// The groups and the parts of cut groups that the flow showed, by session and id: a part that
    /// is not here yet is new, and takes the choices of the part that it was cut from.
    parts_seen: HashSet<(String, String)>,
    graph: HashSet<String>,
    bands: HashSet<(String, String)>,
    /// The document the panel's reader shows, by session; none shows the list.
    documents: HashMap<String, ArtifactDocument>,
    /// The history pages asked for once on their own, by session and source.
    asked: HashSet<(String, HistorySource)>,
    /// The sessions whose live Events show the log's page above the rows since attach.
    earlier: HashSet<String>,
    /// The Context tab's sections the operator opened past their default, by session: a list
    /// shows every row, the goal shows whole, Details shows its facts.
    context: HashSet<(String, Section)>,
    pub logs_open: bool,
    pub log_segment: LogSegment,
    pub tool: Option<Tool>,
}

impl PageState {
    /// Whether a group shows its moves: the operator's choice, else `fallback`
    /// (`record::flow::group_default_open`).
    pub fn group_open(&self, task: &str, group: &str, fallback: bool) -> bool {
        self.groups
            .get(&(task.to_string(), group.to_string()))
            .copied()
            .unwrap_or(fallback)
    }

    pub fn set_group(&mut self, task: &str, group: &str, open: bool) {
        self.groups
            .insert((task.to_string(), group.to_string()), open);
    }

    /// Whether a move shows its body; closed until the operator opens it.
    pub fn move_open(&self, task: &str, id: &str) -> bool {
        self.moves.contains(&(task.to_string(), id.to_string()))
    }

    pub fn toggle_move(&mut self, task: &str, id: &str) {
        let key = (task.to_string(), id.to_string());
        if !self.moves.remove(&key) {
            self.moves.insert(key);
        }
    }

    /// Whether a group's earlier replies show: closed until the operator opens them, and kept
    /// while the app runs, as a group's own choice is.
    pub fn earlier_replies_open(&self, task: &str, group: &str) -> bool {
        self.earlier_replies
            .contains(&(task.to_string(), group.to_string()))
    }

    pub fn toggle_earlier_replies(&mut self, task: &str, group: &str) {
        let key = (task.to_string(), group.to_string());
        if !self.earlier_replies.remove(&key) {
            self.earlier_replies.insert(key);
        }
    }

    pub fn graph_shown(&self, task: &str) -> bool {
        self.graph.contains(task)
    }

    pub fn band_open(&self, task: &str, band: &str) -> bool {
        self.bands.contains(&(task.to_string(), band.to_string()))
    }

    pub fn toggle_band(&mut self, task: &str, band: &str) {
        let key = (task.to_string(), band.to_string());
        if !self.bands.remove(&key) {
            self.bands.insert(key);
        }
    }

    /// Whether the live Events show the log's page above the rows since attach.
    pub fn earlier_shown(&self, task: &str) -> bool {
        self.earlier.contains(task)
    }

    pub fn show_earlier(&mut self, task: &str) {
        self.earlier.insert(task.to_string());
    }

    /// Whether the operator opened this Context section past its default; closed until then,
    /// and kept while the app runs (A16).
    pub fn context_open(&self, task: &str, section: Section) -> bool {
        self.context.contains(&(task.to_string(), section))
    }

    pub fn toggle_context(&mut self, task: &str, section: Section) {
        let key = (task.to_string(), section);
        if !self.context.remove(&key) {
            self.context.insert(key);
        }
    }

    /// The document the panel's reader shows for `task`.
    pub fn document(&self, task: &str) -> Option<&ArtifactDocument> {
        self.documents.get(task)
    }

    pub(crate) fn set_document(&mut self, task: &str, document: Option<ArtifactDocument>) {
        match document {
            Some(d) => self.documents.insert(task.to_string(), d),
            None => self.documents.remove(task),
        };
    }

    /// The session's panel, closed until a toggle opens it.
    pub fn panel(&self, task: &str) -> SidePanel {
        self.panels.state(task)
    }
}

impl State {
    /// The session the page shows: the console's on the live page, the record's on a record
    /// page; `None` on Home, Settings and the Chat page, and before the console holds a snapshot.
    pub fn page_task(&self) -> Option<String> {
        match &self.route {
            Route::Home | Route::Settings | Route::Chat => None,
            Route::Live => self.session.snapshot().map(|s| s.task.clone()),
            Route::Record(task) => Some(task.clone()),
        }
    }

    /// What the page offers: live, recovering (sends off), or a read-only record.
    pub fn page_mode(&self, task: &str) -> PageMode {
        match self.route {
            Route::Live => PageMode::of(task, self.session.snapshot(), self.session.phase()),
            _ => PageMode::Record,
        }
    }

    /// A toolbar toggle: the open tab closes, another replaces it, a closed panel opens. From
    /// the Graph, the session comes back with the tab open.
    pub fn toggle_panel(&mut self, tab: SidePanelTab) {
        let Some(task) = self.page_task() else { return };
        if self.page.graph.remove(&task) {
            self.page.panels.update(&task, |p| p.show(tab));
        } else {
            self.page.panels.toggle(tab, &task);
        }
        self.page.tool = None;
        self.open_chat();
        self.open_documents();
    }

    /// A tab in the panel's head.
    pub fn show_tab(&mut self, tab: SidePanelTab) {
        if let Some(task) = self.page_task() {
            self.page.panels.update(&task, |p| p.show(tab));
        }
        self.open_chat();
        self.open_documents();
    }

    /// The panel's Close and Escape. True when a panel was open.
    pub fn close_panel(&mut self) -> bool {
        let Some(task) = self.page_task() else {
            return false;
        };
        let open = self.page.panels.state(&task).open().is_some();
        self.page.panels.update(&task, |p| p.close());
        open
    }

    pub fn toggle_expanded(&mut self) {
        if let Some(task) = self.page_task() {
            self.page.panels.update(&task, |p| p.toggle_expanded());
        }
    }

    /// A group row: its moves show or hide; `shown` is what the row shows now. The choice holds
    /// for this group alone: each part that shows took its choices before (`follow_flow_parts`).
    pub fn toggle_group(&mut self, group: &str, shown: bool) {
        self.follow_flow_parts();
        if let Some(task) = self.page_task() {
            self.page.set_group(&task, group, !shown);
        }
    }

    pub fn toggle_move(&mut self, id: &str) {
        if let Some(task) = self.page_task() {
            self.page.toggle_move(&task, id);
        }
    }

    /// The line `Earlier replies (n)` over a group's reply: its earlier replies show or hide.
    pub fn toggle_earlier_replies(&mut self, group: &str) {
        self.follow_flow_parts();
        if let Some(task) = self.page_task() {
            self.page.toggle_earlier_replies(&task, group);
        }
    }

    /// The flow's groups of the page that shows, as the flow draws them (`views::session_page`):
    /// the live page's from the console and its log, a record's from the lobby.
    fn flow_parts(&self) -> Option<(String, Vec<MoveGroup>)> {
        let (task, snapshot, rows) = match &self.route {
            Route::Live => {
                let snapshot = self.session.snapshot()?;
                let rows = match self.session.history_page(HistorySource::Log) {
                    Some(Ok(page)) if page.task == snapshot.task || page.task.is_empty() => {
                        Some(&page.lines)
                    }
                    _ => None,
                };
                (snapshot.task.clone(), snapshot, rows)
            }
            Route::Record(task) => {
                let Some(Ok(snapshot)) = self.lobby.record(task) else {
                    return None;
                };
                let rows = match self.lobby.page(task) {
                    Some(Ok(page)) => Some(&page.lines),
                    _ => None,
                };
                (task.clone(), snapshot, rows)
            }
            _ => return None,
        };
        let placement = rows.and_then(|r| FlowPlacement::from_log(r, &snapshot.moves));
        Some((task, flow_groups(snapshot, placement.as_ref())))
    }

    /// After an apply, and before a choice on a group: each part of the flow that the page did not
    /// show before takes the choices of the part that it was cut from, for its open state and for
    /// its earlier replies (`record::reply::cut_choices`); then the page has shown each part.
    pub(crate) fn follow_flow_parts(&mut self) {
        let Some((task, groups)) = self.flow_parts() else {
            return;
        };
        let page = &mut self.page;
        let key = |id: &str| (task.clone(), id.to_string());
        let seen = |id: &str| page.parts_seen.contains(&key(id));
        let opened = cut_choices(&groups, seen, |id| page.groups.get(&key(id)).copied());
        let earlier = cut_choices(&groups, seen, |id| {
            page.earlier_replies.contains(&key(id)).then_some(true)
        });
        for (id, open) in opened {
            page.set_group(&task, &id, open);
        }
        for (id, _) in earlier {
            page.earlier_replies.insert(key(&id));
        }
        for group in &groups {
            page.parts_seen.insert(key(&group.id));
        }
    }

    /// A Context section's press: "Show all N" and "Show fewer", the goal's "Show the whole
    /// goal" and "Show less", and the Details row. It changes only what the panel shows.
    pub fn toggle_context(&mut self, section: Section) {
        if let Some(task) = self.page_task() {
            self.page.toggle_context(&task, section);
        }
    }

    /// More ▸ Graph shows the graph in the whole pane; its Session returns.
    pub fn show_graph(&mut self, on: bool) {
        self.page.tool = None;
        let Some(task) = self.page_task() else { return };
        if on {
            self.page.graph.insert(task);
        } else {
            self.page.graph.remove(&task);
        }
    }

    /// More ▸ Show logs, its head's close, and ⇧⌘Y.
    pub fn toggle_logs(&mut self) {
        self.page.tool = None;
        self.page.logs_open = !self.page.logs_open;
        if self.page.logs_open {
            self.ask_segment();
        }
    }

    /// A segment of Logs. Transcript asks for its first page once.
    pub fn pick_segment(&mut self, segment: LogSegment) {
        self.page.log_segment = segment;
        self.ask_segment();
    }

    fn ask_segment(&mut self) {
        if self.page.log_segment == LogSegment::Transcript {
            self.ask_history(HistorySource::Transcript);
        }
    }

    /// Asks once for the newest page of `source` of the page's session, where the brain or the
    /// lobby lists `history`; the answer lands through the pump.
    pub(crate) fn ask_history(&mut self, source: HistorySource) {
        let Some(task) = self.page_task() else { return };
        if !self.page.asked.insert((task.clone(), source)) {
            return;
        }
        self.load_history(&task, source, HistoryCursor::Newest);
    }

    /// Load earlier (and Newest): one page of `source` at `cursor`, through the console while it
    /// serves the session, else through the lobby. It replaces the page shown.
    pub fn load_history(&mut self, task: &str, source: HistorySource, cursor: HistoryCursor) {
        if self.console_serves(task) {
            let effects = self.session.request_history(source, cursor, None);
            self.run(effects);
        } else {
            let effects = self.lobby.request_history(task, source, cursor, None);
            self.run_lobby(effects);
        }
    }

    /// The popover's trigger: the open one closes, another replaces it.
    pub fn toggle_tool(&mut self, tool: Tool) {
        self.page.tool = if self.page.tool == Some(tool) {
            None
        } else {
            Some(tool)
        };
        self.open_select = None;
    }

    /// The chooser: the request the current card answers, for this session only.
    pub fn select_request(&mut self, id: &str) {
        if let Some(task) = self.page_task() {
            self.page.requests.select(id, &task);
        }
    }

    /// The status row's press and every Go to: a panel that hides the flow gives way (an
    /// overlaid one closes with its reader), the named request becomes the session's choice, the
    /// Graph gives way to the flow, and the flow scrolls to the current card.
    pub fn go_to_current(
        &mut self,
        request: Option<String>,
        placement: Placement,
        tx: &mut rune::Tx,
    ) {
        let Some(task) = self.page_task() else { return };
        self.page.tool = None;
        self.page.graph.remove(&task);
        let close_reader = self.page.panels.jump(
            &task,
            request.as_deref(),
            placement,
            &mut self.page.requests,
        );
        if close_reader {
            self.page.set_document(&task, None);
        }
        tx.scroll_into_view("current");
    }
}
