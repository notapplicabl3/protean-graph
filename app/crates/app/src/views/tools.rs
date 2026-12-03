//! The toolbar's trailing group on a session page (`Session/SessionTools.swift`): Pause or
//! Resume on the live page, the side panel's toggles Documents, Context and Chat (the open one
//! in the neutral face), and More. Below 760 points of pane width the tools show their icons
//! alone. More holds the Graph (or Session from the Graph), the run details, Logs, Session
//! details, and on the live page Mode, Stop… and End session…, each through the session's
//! press path with its confirmation.

use super::controls::press_control;
use super::{CHAT, CONTEXT, DOCUMENTS, MORE, PAUSE, PLAY, heading};
use crate::route::Route;
use crate::state::{Dialog, State, Tool};
use crate::theme;
use console::record::current::ActivityWords;
use console::record::panel::SidePanelTab;
use console::record::readouts::{ConnectionFacts, ConnectionText, snapshot_ticks};
use console::status::{Facts, Link, Status};
use console::{Mode, Press, Snapshot};
use rune::{El, Icon, col, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Placement, Popover,
};

/// Below this pane width the tools show their icons alone (`FloatingTools.compactWidth`).
pub const COMPACT_WIDTH: f32 = 760.0;
/// A popover's body at the kit's widest popover less its padding: a set width lets its lines
/// wrap before the popover takes its height.
pub const POPOVER_BODY: f32 = 296.0;

/// One tool: its icon and title, or the icon alone in the compact toolbar.
#[allow(clippy::too_many_arguments)]
fn tool(
    k: &Kit,
    key: &str,
    title: &str,
    icon: &'static Icon,
    on: bool,
    compact: bool,
    refusal: Option<String>,
    help: String,
    on_press: impl Fn(&mut State, &mut rune::Tx) + 'static,
) -> El {
    let help = refusal.clone().unwrap_or(help);
    if compact {
        return IconButton::new(icon)
            .variant(if on {
                IconButtonVariant::Neutral
            } else {
                IconButtonVariant::Ghost
            })
            .control_size(ControlSize::Regular)
            .label(title)
            .disabled(refusal.is_some())
            .help(help)
            .expanded(on)
            .on_press_tx(on_press)
            .build(k)
            .key(key);
    }
    Button::new(title)
        .icon(icon)
        .variant(if on {
            ButtonVariant::Neutral
        } else {
            ButtonVariant::Ghost
        })
        .control_size(ControlSize::Regular)
        .disabled(refusal.is_some())
        .help(help)
        .on_press_tx(on_press)
        .build(k)
        .key(key)
}

/// The group, on a session page with a snapshot; `None` elsewhere.
pub fn tools(s: &State, pane: f32, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let task = s.page_task()?;
    let compact = pane < COMPACT_WIDTH;
    let mut group = row().key("page-tools").gap(theme::S1).center_y();
    if s.route == Route::Live
        && let Some(snapshot) = s.session.snapshot()
    {
        let (press, key, title, icon) = if snapshot.paused {
            (Press::Resume, "press-resume", "Resume", &PLAY)
        } else {
            (Press::Pause, "press-pause", "Pause", &PAUSE)
        };
        let refusal = s.session.press_refusal(&press);
        let help = format!("{title} the session");
        group = group.child(tool(
            k,
            key,
            title,
            icon,
            false,
            compact,
            refusal,
            help,
            move |s, tx| s.press(press.clone(), tx),
        ));
    }
    let panel = s.page.panel(&task);
    let graph = s.page.graph_shown(&task);
    for tab in SidePanelTab::ALL {
        let (key, icon, help) = match tab {
            SidePanelTab::Documents => (
                "tool-documents",
                &DOCUMENTS,
                "The documents this session committed, in the side panel",
            ),
            SidePanelTab::Context => (
                "tool-context",
                &CONTEXT,
                "What the session delivered so far, in the side panel",
            ),
            SidePanelTab::Chat => (
                "tool-chat",
                &CHAT,
                "Ask the session's chat seat about it, in the side panel",
            ),
        };
        let on = !graph && panel.open() == Some(tab);
        group = group.child(tool(
            k,
            key,
            tab.title(),
            icon,
            on,
            compact,
            None,
            help.to_string(),
            move |s, _| s.toggle_panel(tab),
        ));
    }
    let open = s.page.tool == Some(Tool::More);
    let trigger = tool(
        k,
        "more",
        "More",
        &MORE,
        open,
        compact,
        None,
        "The Graph, run details, the logs, Mode, Stop and End session".to_string(),
        |s, _| s.toggle_tool(Tool::More),
    );
    let more = Popover::new("more-popover")
        .trigger(trigger)
        .label("More session controls")
        .open(open)
        .placement(Placement::BottomEnd)
        .on_close(|s: &mut State| s.page.tool = None)
        .child(more(s, &task, graph, k))
        .build(k, layer);
    Some(group.child(more))
}

/// One line of the run details: its label, then its value.
fn detail(k: &Kit, key: &str, label: &str, value: String, mono: bool) -> El {
    row()
        .key(key)
        .w_full()
        .gap(theme::S2)
        .items_start()
        .child(
            text(label.to_string())
                .font(k.ty.small_medium)
                .color(k.c.text_muted)
                .w(72.0),
        )
        .child(
            text(value)
                .font(if mono {
                    theme::mono_small()
                } else {
                    k.ty.text_xsmall
                })
                .color(k.c.text_base)
                .selectable(true)
                .selection_color(k.selection())
                .wrap()
                .grow(1.0)
                .shrink(),
        )
}

fn ghost(k: &Kit, key: &str, label: &str, on_press: impl Fn(&mut State) + 'static) -> El {
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .on_press(on_press)
        .build(k)
        .key(key)
}

/// The page's snapshot and status, as the page reads them.
fn shown<'a>(s: &'a State, task: &str) -> Option<(&'a Snapshot, Status)> {
    match &s.route {
        Route::Live => s
            .session
            .snapshot()
            .map(|snap| (snap, Status::of_snapshot(Some(snap), s.session.phase()))),
        _ => match s.lobby.record(task) {
            Some(Ok(snap)) => Some((
                snap,
                Status::of(&Facts::of_snapshot(Some(snap), Link::Idle)),
            )),
            _ => None,
        },
    }
}

fn more(s: &State, task: &str, graph: bool, k: &Kit) -> El {
    let live = s.route == Route::Live;
    let mut body = col().key("more").w(POPOVER_BODY).gap(theme::S3);
    body = body.child(
        Button::new(if graph { "Session" } else { "Graph" })
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Regular)
            .help(if graph {
                "Back to the session"
            } else {
                "Show the Graph in the pane in place of the session; Session returns"
            })
            .on_press(move |s: &mut State| s.show_graph(!graph))
            .build(k)
            .key("more-graph"),
    );
    if let Some((snapshot, status)) = shown(s, task) {
        let (now, offset) = s.now();
        let connection = if live {
            let facts = s.times.facts(&s.session, now);
            ConnectionText::new(&facts, s.times.last_line_at, false, now, offset)
        } else {
            ConnectionText::new(&ConnectionFacts::default(), None, true, now, offset)
        };
        let words = ActivityWords::new(&status, Some(snapshot));
        let mode = snapshot.mode().unwrap_or(Mode::Auto);
        body = body.child(
            col()
                .key("run-details")
                .w_full()
                .gap(theme::S1)
                .child(heading(k, "Run details"))
                .child(detail(
                    k,
                    "detail-state",
                    "State",
                    status.label.clone(),
                    false,
                ))
                .children(
                    words
                        .detail
                        .map(|d| detail(k, "detail-now", "Now", d, false)),
                )
                .child(detail(
                    k,
                    "detail-ticks",
                    "Ticks",
                    snapshot_ticks(snapshot),
                    false,
                ))
                .child(detail(
                    k,
                    "detail-mode",
                    "Mode",
                    mode.as_str().to_string(),
                    false,
                ))
                .child(detail(
                    k,
                    "detail-task",
                    "Session",
                    snapshot.task.clone(),
                    true,
                ))
                .child(detail(
                    k,
                    "detail-connection",
                    "Connection",
                    connection.headline,
                    false,
                )),
        );
    }
    body = body.child(
        col()
            .key("diagnostics")
            .w_full()
            .gap(theme::S1)
            .child(heading(k, "Diagnostics"))
            .child(
                row()
                    .gap(theme::S1)
                    .child(ghost(
                        k,
                        "more-logs",
                        if s.page.logs_open {
                            "Hide logs"
                        } else {
                            "Show logs"
                        },
                        |s| s.toggle_logs(),
                    ))
                    .child(ghost(k, "more-details", "Session details…", |s| {
                        s.page.tool = None;
                        s.dialog = Dialog::Details;
                    })),
            ),
    );
    if live && let Some(snapshot) = s.session.snapshot() {
        let other = match snapshot.mode().unwrap_or(Mode::Auto) {
            Mode::Auto => Mode::Hold,
            Mode::Hold => Mode::Auto,
        };
        let session = &s.session;
        body = body.child(
            col()
                .key("more-controls")
                .w_full()
                .gap(theme::S2)
                .child(heading(k, "Controls"))
                .child(press_control(
                    session,
                    "more-mode",
                    &format!("Switch to {}", other.as_str()),
                    Press::Mode(other),
                    ButtonVariant::Neutral,
                    k,
                ))
                .child(
                    row()
                        .gap(theme::S2)
                        .child(press_control(
                            session,
                            "press-stop",
                            "Stop…",
                            Press::Stop,
                            ButtonVariant::Warning,
                            k,
                        ))
                        .child(super::controls::restart_control(s, "press-restart", k))
                        .child(press_control(
                            session,
                            "press-close",
                            "End session…",
                            Press::Close,
                            ButtonVariant::Danger,
                            k,
                        )),
                ),
        );
    }
    body
}
