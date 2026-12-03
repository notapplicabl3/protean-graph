//! The sidebar's Search panel (`SearchPanel.swift`): the session search and the sessions that
//! match it, in the app's own panel under the Search row. The lobby's order; each row the
//! thought to two lines, `project · day · $total`, and the status with its glyph; the live one
//! marked. A lobby that lists `meta` makes it the search of `Lobby::search`: a row shows the
//! title, and an archived one the mark "Archived". A row opens the session's page and closes the
//! panel. With no lobby, the last list
//! received stays, labelled; with none ever, the attached session alone. Nothing here is a
//! control over a session.

use super::{press_row, quiet, tint_color};
use crate::route::{one_line, thought_of};
use crate::state::State;
use crate::theme;
use console::lobby::SCRATCH_PROJECT;
use console::record::graph::glyph;
use console::record::search;
use console::record::usd;
use console::status::{Kind, Status};
use console::{LobbyPhase, SessionSummary};
use rune::{El, Key, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Placement, TextInput, popover, scrim};

/// The panel's width and its tallest, at the zoom (440 and 520 before it).
pub const WIDTH: f32 = 396.0;
pub const MAX_HEIGHT: f32 = 468.0;

/// The words when the query matches no session.
pub const NO_MATCH: &str = "No sessions match this search.";

/// Pushes the panel into the layer while it is open.
pub fn panel(s: &State, k: &Kit, layer: &mut Vec<El>) {
    if !s.shell.search_open {
        return;
    }
    let attached = *s.lobby.phase() == LobbyPhase::Attached;
    let rows: &[SessionSummary] = s
        .lobby
        .index()
        .map(|i| i.sessions.as_slice())
        .unwrap_or(&[]);
    let query = s.shell.query.text.as_str();
    // With the lobby's `meta`, the title and the standing match too, and archived sessions show.
    let found = s.lobby.search(query);
    let mut head = row()
        .key("search-head")
        .w_full()
        .gap(theme::S2)
        .center_y()
        .child(
            text("Search sessions")
                .role("heading")
                .font(theme::section())
                .color(k.c.text_base),
        );
    if !rows.is_empty() {
        head = head.child(
            text(rows.len().to_string())
                .key("search-count")
                .font(k.ty.ui)
                .color(k.c.text_muted),
        );
    }
    if !attached && !rows.is_empty() {
        head = head.child(
            text("LAST RECEIVED")
                .key("search-stale")
                .font(theme::micro())
                .color(k.c.text_muted),
        );
    }
    let field = TextInput::new(&s.shell.query)
        .leading_icon(k.glyph.search)
        .placeholder("Search sessions")
        .label("Search sessions")
        .clear_button()
        .width(None)
        .on_edit(|s: &mut State| &mut s.shell.query)
        .on_key(|s: &mut State, ev, _| {
            if ev.key == Key::Escape {
                s.close_shell_panels();
                return true;
            }
            false
        })
        .build(k)
        .key("search-field");
    let mut list = col().key("search-results").w_full().gap(theme::S1);
    if rows.is_empty() {
        list = list.child(empty(s, attached, query, k));
    } else if found.is_empty() {
        list = list.child(quiet(k, "search-none", NO_MATCH));
    }
    for summary in found {
        list = list.child(result(s, summary, k));
    }
    let mut body = col()
        .key("search-panel")
        .role("dialog")
        .label("Search sessions")
        .focus_return("search-row")
        .w(WIDTH)
        .max_h(MAX_HEIGHT)
        .padding(theme::S3)
        .gap(theme::S3)
        .child(head)
        .child(field)
        .child(
            col()
                .w_full()
                .shrink()
                .min_h(0.0)
                .child(popover::fit_scroll(list)),
        );
    if !attached {
        let words = if rows.is_empty() && s.session.snapshot().is_none() {
            "Reconnect"
        } else {
            "Reconnect to update sessions"
        };
        let why = match s.lobby.phase() {
            LobbyPhase::Absent(reason) => reason.clone(),
            _ => "Reach the lobby again".to_string(),
        };
        body = body.child(
            Button::new(words)
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Regular)
                .help(why)
                .on_press(|s: &mut State| s.reconnect_lobby())
                .build(k)
                .key("search-reconnect"),
        );
    }
    layer.push(scrim("search-scrim", |s: &mut State| {
        s.close_shell_panels();
    }));
    layer.push(popover::anchored(
        k,
        popover::raised(k, body, theme::PANEL_RADIUS),
        "search-row",
        Placement::BottomStart,
        4.0,
    ));
}

/// The list without lobby rows: the lobby's empty words, else the attached session alone when
/// it matches, else the wait for a lobby.
fn empty(s: &State, attached: bool, query: &str, k: &Kit) -> El {
    if attached {
        return quiet(k, "search-empty", search::NO_SESSIONS);
    }
    if let Some(snapshot) = s.session.snapshot() {
        let thought = thought_of(snapshot);
        if !search::matches(query, &thought, &snapshot.project, &snapshot.task) {
            return quiet(k, "search-none", NO_MATCH);
        }
        let status = Status::of_snapshot(Some(snapshot), s.session.phase());
        let meta = [
            project_name(&snapshot.project),
            format!("{} total", usd(snapshot.cost_usd)),
        ]
        .join(" · ");
        let title = one_line(&thought, &snapshot.task);
        let live = matches!(s.session.phase(), console::Phase::Attached { .. });
        let content = face(k, &title, &meta, &status, live, None);
        return press_row(
            k,
            format!("search-result-{}", snapshot.task),
            format!("{title}: {}. {meta}", status.label),
            content,
            |s, _| s.open_found("", true),
        );
    }
    col()
        .key("search-waiting")
        .w_full()
        .gap(theme::S2)
        .child(
            text("Waiting for your lobby")
                .font(theme::section())
                .color(k.c.text_base),
        )
        .child(quiet(
            k,
            "search-waiting-words",
            "Your sessions appear here when Protean is connected.",
        ))
        .child(
            text("protean lobby")
                .font(theme::mono_small())
                .color(k.c.text_muted)
                .selectable(true)
                .selection_color(k.selection()),
        )
}

/// `protean`, or `scratch` for a session without a project.
fn project_name(project: &str) -> String {
    if project.is_empty() || project == SCRATCH_PROJECT {
        "scratch".to_string()
    } else {
        project.to_string()
    }
}

/// `Oct 23` of a wire time, `Oct 23 2025` in another year than `year`; the text itself when it
/// is not one.
pub fn day(ts: &str, year: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = ts.get(5..7).and_then(|m| m.parse::<usize>().ok());
    let date = ts.get(8..10).and_then(|d| d.parse::<u32>().ok());
    match (ts.get(0..4), month, date) {
        (Some(y), Some(m @ 1..=12), Some(d)) if y.chars().all(|c| c.is_ascii_digit()) => {
            let name = format!("{} {d}", MONTHS[m - 1]);
            if y == year {
                name
            } else {
                format!("{name} {y}")
            }
        }
        _ => ts.to_string(),
    }
}

/// `protean · Oct 23 · $6.42 total`.
pub fn meta(summary: &SessionSummary, year: &str) -> String {
    [
        project_name(&summary.project),
        day(&summary.created, year),
        format!("{} total", usd(summary.cost_usd)),
    ]
    .join(" · ")
}

fn result(s: &State, summary: &SessionSummary, k: &Kit) -> El {
    let (now, offset) = s.now();
    let today = console::record::clock::day_at(now, offset);
    let year = today.get(0..4).unwrap_or_default();
    let status = Status::of_summary(summary);
    // With `meta`, the title by the rule (S61), and the mark of an archived session (S72).
    let served = s.lobby.serves_meta();
    let title = if served {
        s.lobby.title_of(summary)
    } else if summary.thought.trim().is_empty() {
        summary.task.clone()
    } else {
        summary.thought.clone()
    };
    let mark = console::lobby::meta::mark(summary, served);
    let (task, live) = (summary.task.clone(), summary.live);
    let content = face(k, &title, &meta(summary, year), &status, live, mark);
    let help = format!("{title} · {}: {}", status.label, status.explanation);
    let named = match mark {
        Some(mark) => format!("{title}, {mark}"),
        None => title.clone(),
    };
    press_row(
        k,
        format!("search-result-{task}"),
        format!("{named}: {}. {}", status.label, meta(summary, year)),
        content,
        move |s, _| s.open_found(&task, live),
    )
    .help(help)
}

/// One row's face: the thought to two lines and the meta line, the status at the trailing end,
/// and the explanation under them while the session is live or waits. `mark` (`Archived`)
/// shows before the status.
fn face(k: &Kit, title: &str, meta: &str, status: &Status, live: bool, mark: Option<&str>) -> El {
    let explains = live || !matches!(status.kind, Kind::Ended | Kind::Abandoned | Kind::Parked);
    let mut state = row().key("result-status").gap(theme::S1).center_y();
    if live {
        state = state.child(
            text("LIVE")
                .font(theme::micro())
                .color(k.c.text_muted)
                .a11y_hidden(),
        );
    }
    if let Some(mark) = mark {
        state = state.child(
            text(mark.to_uppercase())
                .key("result-mark")
                .font(theme::micro())
                .color(k.c.text_muted)
                .a11y_hidden(),
        );
    }
    state = state
        .child(
            text(glyph(&status.kind))
                .font(k.ty.text_xsmall)
                .color(tint_color(k, status.tint))
                .a11y_hidden(),
        )
        .child(
            text(status.label.clone())
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted)
                .wrap()
                .shrink(),
        );
    let mut out = col()
        .w_full()
        .px(theme::INSET)
        .py(11.0)
        .gap(theme::S2)
        .child(
            row()
                .w_full()
                .gap(theme::S3)
                .items_start()
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .gap(3.0)
                        .child(
                            text(title.to_string())
                                .font(k.ty.body)
                                .color(k.c.text_base)
                                .wrap()
                                .max_lines(2),
                        )
                        .child(
                            text(meta.to_string())
                                .font(k.ty.text_xsmall)
                                .color(k.c.text_muted)
                                .truncate(),
                        ),
                )
                .child(state.max_w(135.0)),
        );
    if explains {
        out = out.child(
            text(status.explanation.clone())
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted)
                .wrap(),
        );
    }
    out
}
