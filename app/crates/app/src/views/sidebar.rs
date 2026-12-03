//! The sidebar (`Sidebar.swift`), in Build: the mode switch at its head (`views/modes.rs`), then
//! New session, Search (the session search in the app's own panel) and Home; then Projects (a
//! disclosure, open by default: one row per project with its newest session's status, a press
//! sets Home's project), Documents (a local file in the Document window), the heading "Sessions"
//! with its count, and the lobby's sessions grouped by project (one group per project, Scratch
//! last). A group's head is its name in the uppercase mono micro-label with its count at the
//! trailing end; a session's row is one dot in its status tint, then its title in one line. A
//! lobby that lists `meta` adds the Pinned group first, the Archived row last, and each row's
//! menu (`sidebar_meta`). In Chat mode the list is the chats (`views/chat_sidebar.rs`) over the
//! same foot. The foot shows the operator's name and whether a lobby answers; the name and the
//! gear open Settings, and the book beside the gear opens the guide.

use super::sidebar_meta;
use super::{DOCUMENTS, FOLDER, GEAR, GUIDE, HOME, PLUS, SEARCH, chevron, dot, press_row};
use crate::route::Route;
use crate::state::State;
use crate::theme;
use console::lobby::meta::PINNED;
use console::modes::AppMode;
use console::record::search::{self, ProjectRow};
use console::status::{Status, Tint};
use console::{LobbyPhase, Phase, SessionSummary};
use rune::{El, col, el, row, text};
use rune_kit::shell::{Sidebar, SidebarRow};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit};

/// A row's height: the 12 point line with 7 above and under it, rounded up.
pub(super) const ROW: f32 = 30.0;

/// The sidebar of the mode that shows, over the one foot of both modes (rule 8).
pub fn sidebar(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let bar = match s.mode() {
        AppMode::Build => build(s, k, layer),
        AppMode::Chat => super::chat_sidebar::sidebar(s, k, layer),
    };
    bar.footer(foot(s, k)).build(k)
}

/// The kit's sidebar with the spacing of both modes.
pub(super) fn frame() -> Sidebar {
    Sidebar::new()
        .header_gap(2.0)
        .header_padding(6.0, 0.0)
        .row_gap(2.0)
}

/// Build's sidebar: the switch, then the sidebar of before, with the heading "Sessions" and its
/// count over the sessions.
fn build(s: &State, k: &Kit, layer: &mut Vec<El>) -> Sidebar {
    let nav = theme::nav(k);
    let mut bar = frame()
        .label("Sessions")
        .header(super::modes::switch(s, k))
        .header(
            SidebarRow::new("New session")
                .icon(&PLUS)
                .detail("⌘N")
                .height(ROW)
                .on_select(|s: &mut State, _| s.new_session())
                .build(&nav)
                .key("new-session")
                .help("Start a new session: Home, with the cursor in the composer (⌘N)"),
        )
        .header(
            SidebarRow::new("Search")
                .icon(&SEARCH)
                .height(ROW)
                .selected(s.shell.search_open)
                .on_select(|s: &mut State, _| s.toggle_search())
                .build(&nav)
                .key("search-row")
                .label("Search sessions")
                .help("Search the sessions"),
        )
        .header(
            SidebarRow::new("Home")
                .icon(&HOME)
                .height(ROW)
                .selected(s.route == Route::Home)
                .on_select(|s: &mut State, _| s.open(Route::Home))
                .build(&nav)
                .key("home-row"),
        );
    bar = bar.child(projects_row(s, &nav));
    if s.shell.projects_open {
        // With `meta`, an archived session gives no status words.
        let projects = s.lobby.project_rows();
        if projects.is_empty() {
            bar = bar.child(
                text(search::NO_PROJECTS)
                    .key("projects-empty")
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted)
                    .pl(34.0)
                    .py(theme::S1),
            );
        }
        for project in &projects {
            bar = bar.child(project_row(s, project, &nav, k));
        }
    }
    bar = bar.child(
        SidebarRow::new("Documents")
            .icon(&DOCUMENTS)
            .height(ROW)
            .on_select(|s: &mut State, tx| s.choose_document(tx))
            .build(&nav)
            .key("documents-row")
            .help("Open a local document in the Document window (⌘O)"),
    );
    if s.lobby.index().is_some() {
        let rows = theme::sidebar(k);
        // With `meta`: the Pinned group first, then the groups by project, then Archived.
        let list = s.lobby.sidebar_list();
        bar = bar.child(super::modes::list_heading(AppMode::Build, list.shown(), k));
        if !list.pinned.is_empty() {
            let pinned = group(s, k, &rows, "pinned-group", PINNED, &list.pinned, layer);
            bar = bar.child(pinned);
        }
        for group in &list.groups {
            let key = if group.is_scratch() {
                "project-scratch".to_string()
            } else {
                format!("project-{}", group.project)
            };
            let built = self::group(s, k, &rows, &key, group.title(), &group.rows, layer);
            bar = bar.child(built);
        }
        if !list.archived.is_empty() {
            bar = bar.child(sidebar_meta::archived_row(s, list.archived.len(), &nav));
        }
    }
    super::search::panel(s, k, layer);
    sidebar_meta::archived_panel(s, k, layer);
    bar
}

/// One group of sessions: its head, then its rows.
fn group(
    s: &State,
    k: &Kit,
    rows: &Kit,
    key: &str,
    title: &str,
    sessions: &[SessionSummary],
    layer: &mut Vec<El>,
) -> El {
    col()
        .key(key.to_string())
        .role("group")
        .label(title.to_string())
        .w_full()
        .gap(2.0)
        .child(group_head(k, title, sessions.len()))
        .children(sessions.iter().map(|r| session_row(s, r, rows, layer)))
}

/// Projects: the disclosure over the project rows, open by default.
fn projects_row(s: &State, nav: &Kit) -> El {
    let open = s.shell.projects_open;
    SidebarRow::new("Projects")
        .icon(&FOLDER)
        .height(ROW)
        .trailing(chevron(nav, open))
        .on_select(|s: &mut State, _| s.toggle_projects())
        .build(nav)
        .key("projects-row")
        .expanded(open)
        .help(if open {
            "Collapse the projects"
        } else {
            "Expand the projects"
        })
}

/// The most of the sidebar's width that a project row's status words take: past it the status
/// is cut, not the project's name.
const STATUS_SHARE: f32 = 0.45;

/// One project: its name, then its newest session's status words. A press puts it in Home's
/// draft and shows Home.
fn project_row(s: &State, project: &ProjectRow, nav: &Kit, k: &Kit) -> El {
    let status = project.newest.as_ref().map(|row| row_status(s, row));
    let key = if project.is_scratch {
        "project-row-scratch".to_string()
    } else {
        format!("project-row-{}", project.project)
    };
    let name = project.project.clone();
    let mut r = SidebarRow::new(project.title.clone())
        .avatar(el().size(16.0, 16.0))
        .title_style(k.ty.ui)
        .height(ROW)
        .on_select(move |s: &mut State, _| s.pick_project(&name));
    if let Some(status) = &status {
        r = r.trailing(
            text(status.label.clone())
                .key("project-status")
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted)
                .truncate()
                .shrink()
                .max_w(s.sidebar.width() * STATUS_SHARE)
                .a11y_hidden(),
        );
    }
    r.build(nav)
        .key(key)
        .label(if project.is_scratch {
            "Scratch".to_string()
        } else {
            format!("Project {}", project.title)
        })
        .help(if project.is_scratch {
            "Draft a scratch session on Home".to_string()
        } else {
            format!("Draft a session in {} on Home", project.title)
        })
}

/// A project's head over its sessions: the name in uppercase, the count at the trailing end.
fn group_head(k: &Kit, title: &str, count: usize) -> El {
    row()
        .key("section-header")
        .role("heading")
        .label(title.to_string())
        .description(format!("{count} items"))
        .w_full()
        .px(8.0)
        .pt(20.0)
        .pb(6.0)
        .gap(theme::S2)
        .center_y()
        .child(
            text(title.to_uppercase())
                .key("section-title")
                .font(theme::micro())
                .color(k.c.text_muted)
                .truncate()
                .grow(1.0)
                .shrink()
                .a11y_hidden(),
        )
        .child(
            text(count.to_string())
                .key("count")
                .font(theme::mono_small())
                .color(k.c.text_muted)
                .a11y_hidden(),
        )
}

/// A lobby row's status: the console's own while it holds that session (attached, or winning it
/// back), else the lobby summary's. The lobby's index is as old as its last poll, so a press on
/// the live session shows in its row at once only through the console's snapshot.
fn row_status(s: &State, summary: &SessionSummary) -> Status {
    let holds = matches!(
        s.session.phase(),
        Phase::Attached { .. } | Phase::Reconnecting { .. }
    );
    match s.session.snapshot() {
        Some(snapshot) if holds && snapshot.task == summary.task => {
            Status::of_snapshot(Some(snapshot), s.session.phase())
        }
        _ => Status::of_summary(summary),
    }
}

/// One session: its status dot and its title (S61). With `meta`, the More button and its menu
/// at the trailing end, the menu on a secondary press, and the title as a field during Rename.
fn session_row(s: &State, summary: &SessionSummary, k: &Kit, layer: &mut Vec<El>) -> El {
    let status = row_status(s, summary);
    let selected = match &s.route {
        Route::Live => summary.live,
        Route::Record(task) => *task == summary.task,
        Route::Home | Route::Settings | Route::Chat => false,
    };
    let (task, live) = (summary.task.clone(), summary.live);
    let meta = s.lobby.serves_meta();
    let mut r = SidebarRow::new(s.lobby.title_of(summary))
        .avatar(dot(k, status.tint))
        .height(ROW)
        .selected(selected)
        .on_select(move |s: &mut State, _| s.open_row(&task, live));
    if meta && s.shell.rows.renaming.as_deref() == Some(summary.task.as_str()) {
        r = r.renaming(
            &s.shell.rows.rename,
            |s: &mut State| &mut s.shell.rows.rename,
            |s: &mut State, tx| s.commit_rename(tx),
            |s: &mut State, _| s.cancel_rename(),
        );
    } else if meta {
        r = r.trailing(sidebar_meta::row_more(s, summary, selected, k, layer));
    }
    let built = r
        .build(k)
        .key(format!("session-{}", summary.task))
        .help(status.label);
    if !meta {
        return built;
    }
    let task = summary.task.clone();
    built.on_secondary_press(move |s: &mut State, at, _| s.open_row_menu(&task, at))
}

/// The lobby's phase in the foot's words, its tint, and why.
pub(crate) fn lobby_words(s: &State) -> (&'static str, Tint, String) {
    match s.lobby.phase() {
        LobbyPhase::Attached => (
            "lobby connected",
            Tint::Live,
            "The lobby answers.".to_string(),
        ),
        LobbyPhase::Searching => (
            "no lobby",
            Tint::Grey,
            "No lobby has answered yet.".to_string(),
        ),
        LobbyPhase::Absent(reason) => ("no lobby", Tint::Grey, reason.clone()),
    }
}

/// The foot: a dot in the live colour while the lobby answers, the operator's name from
/// Settings' Profile, the lobby's phase in words, the Guide book and the Settings gear. A press
/// on the name and its line opens Settings, as the gear does (B8); the gear shows selected while
/// it shows. The book opens the guide's PDF outside the app.
fn foot(s: &State, k: &Kit) -> El {
    let (words, tint, why) = lobby_words(s);
    let shown = s.route == Route::Settings;
    let gear = IconButton::new(&GEAR)
        .variant(if shown {
            IconButtonVariant::Neutral
        } else {
            IconButtonVariant::Ghost
        })
        .control_size(ControlSize::Regular)
        .label("Settings")
        .help("Settings and profile (⌘,)")
        .on_press(|s: &mut State| s.open_settings())
        .build(k)
        .key("settings-gear");
    let guide = IconButton::new(&GUIDE)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .label("Guide")
        .help("Open the Protean guide: what Protean does, as a PDF to search")
        .on_press_tx(|s: &mut State, tx| s.open_guide(tx))
        .build(k)
        .key("guide-button");
    let name = s.operator_name();
    let identity = row()
        .gap(10.0)
        .grow(1.0)
        .shrink()
        .px(theme::S1)
        .py(2.0)
        .center_y()
        .child(dot(k, tint))
        .child(
            col()
                .gap(1.0)
                .shrink()
                .child(
                    text(name.clone())
                        .key("operator-name")
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(
                    text(words)
                        .key("lobby-words")
                        .font(theme::mono_small())
                        .color(k.c.text_faint),
                ),
        );
    row()
        .key("sidebar-foot")
        .w_full()
        .pl(theme::S1)
        .py(theme::S1)
        .gap(theme::S2)
        .center_y()
        .child(
            press_row(
                k,
                "lobby-phase",
                format!("{name}: Settings and profile"),
                identity,
                |s, _| s.open_settings(),
            )
            .help(why),
        )
        .child(guide)
        .child(gear)
}
