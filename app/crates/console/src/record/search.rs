//! The session search and the sidebar's projects, ported from the filter rule of the Swift app's
//! `SearchPanel.swift` and the projects section over `SidebarGrouping.swift`. The grouping itself
//! is the crate's (`crate::group_by_project`); this module only filters and lists.

use crate::lobby::SidebarGroup;
use crate::models::SessionSummary;
use crate::record::last_session::SCRATCH_PROJECT;

/// Whether a session matches the search: an empty query matches all; else the query, trimmed,
/// is in the thought, the project (`scratch` for a session without one) or the task id, in any
/// case.
pub fn matches(query: &str, thought: &str, project: &str, task: &str) -> bool {
    let term = query.trim().to_lowercase();
    if term.is_empty() {
        return true;
    }
    let project = if project.is_empty() || project == SCRATCH_PROJECT {
        "scratch"
    } else {
        project
    };
    [thought, project, task]
        .iter()
        .any(|field| field.to_lowercase().contains(&term))
}

/// The sessions that match `query`, in the lobby's order.
pub fn filter<'a>(sessions: &'a [SessionSummary], query: &str) -> Vec<&'a SessionSummary> {
    sessions
        .iter()
        .filter(|s| matches(query, &s.thought, &s.project, &s.task))
        .collect()
}

/// The sessions that match `query`, in the lobby's order. With the lobby's `meta` (S72) the
/// query is also in the title or the standing, and an archived session is a result too; without
/// it, `filter`.
pub fn found<'a>(
    sessions: &'a [SessionSummary],
    query: &str,
    meta: bool,
) -> Vec<&'a SessionSummary> {
    if !meta {
        return filter(sessions, query);
    }
    let term = query.trim().to_lowercase();
    let holds = |field: &str| field.to_lowercase().contains(&term);
    sessions
        .iter()
        .filter(|s| {
            matches(query, &s.thought, &s.project, &s.task)
                || holds(s.title.as_deref().unwrap_or_default())
                || holds(&s.standing)
        })
        .collect()
}

/// The Search panel's line when the lobby lists no session.
pub const NO_SESSIONS: &str = "No sessions yet. Start with a thought.";

/// One row of the sidebar's Projects section.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectRow {
    /// The project as the lobby lists it; empty for Scratch. A click puts it in Home's draft.
    pub project: String,
    /// The project, or `Scratch`.
    pub title: String,
    pub is_scratch: bool,
    /// The group's newest session: the row shows its status label.
    pub newest: Option<SessionSummary>,
}

/// The projects of the lobby's sessions, newest first, Scratch last.
pub fn projects(sessions: &[SessionSummary]) -> Vec<ProjectRow> {
    projects_of(sessions, false)
}

/// `projects`, and with the lobby's `meta` an archived session does not count: a row's status
/// words are its newest session that is not archived, and none when each one is.
pub fn projects_of(sessions: &[SessionSummary], meta: bool) -> Vec<ProjectRow> {
    crate::group_by_project(sessions)
        .into_iter()
        .map(|g: SidebarGroup| ProjectRow {
            title: g.title().to_string(),
            is_scratch: g.is_scratch(),
            newest: g.rows.into_iter().find(|s| !(meta && s.archived)),
            project: g.project,
        })
        .collect()
}

/// The Projects section's line when the lobby lists none.
pub const NO_PROJECTS: &str = "No projects yet.";

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
