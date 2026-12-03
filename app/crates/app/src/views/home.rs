//! Home is the composer that starts a session: a greeting by the hour, the composer's capsule
//! with its hint and the Start circle inside it, Project, Workspace and Mode under it, the Last
//! session card of the chosen project, the start's state, and one line about the lobby's current
//! session. The composition is 640 points wide and sits 40% down the pane, 28% while the Last
//! session card is open; the page scrolls when the window is short.

use super::panel::block;
use super::{ARROW_UP, attach, capsule, chevron, command, dot, heading};
use crate::state::{CHOOSE_FOLDER, DEFAULT_WORKSPACE, SelectId, State};
use crate::theme;
use console::attach::Composer;
use console::lobby::{Launching, LobbyOutcome, SCRATCH_PROJECT};
use console::record::last_session::LastSession;
use console::status::Status;
use console::{LobbyPhase, Mode};
use rune::{Cx, El, ScrollSpec, col, row, text};
use rune_kit::{
    ControlSize, IconButton, IconButtonVariant, Kit, Select, SelectAppearance, Spinner, TextArea,
};

/// How far down the pane the composition starts, as a part of the pane's height.
pub const TOP_INSET: f32 = 0.4;
/// The same while the Last session card is open (`HomeLayout.topInset`).
pub const TOP_INSET_CARD: f32 = 0.28;

/// The greeting by the local hour: morning from 05:00, afternoon from 12:00, evening from 18:00.
pub fn greeting(hour: u32) -> &'static str {
    match hour {
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        _ => "Good evening",
    }
}

/// The projects of the Project select: the lobby's registry where it lists `projects`, else the
/// sessions' projects, then Scratch.
pub fn projects(s: &State) -> Vec<String> {
    State::known_projects(s)
}

fn project_label(name: &str) -> String {
    if name == SCRATCH_PROJECT {
        "Scratch".to_string()
    } else {
        name.to_string()
    }
}

pub fn page(s: &State, cx: &mut Cx<State>, k: &Kit, layer: &mut Vec<El>) -> El {
    // The pane's height from the last layout; the window's first height before one exists.
    let pane = cx
        .layout_with("home", |r| r[3])
        .unwrap_or(crate::SIZE.1 - 52.0);
    let card = s.last_session();
    let card_open = card
        .as_ref()
        .is_some_and(|(project, _)| s.last_session_open(project));
    let inset = if card_open { TOP_INSET_CARD } else { TOP_INSET };
    let column = col()
        .key("home-column")
        .w_full()
        .max_w(theme::HOME_WIDTH)
        .gap(16.0)
        .child(
            row()
                .key("greeting-row")
                .w_full()
                .center()
                .gap(12.0)
                .pb(theme::S1)
                .children(
                    s.brand
                        .as_ref()
                        .and_then(|b| b.mark(crate::brand::MARK_SIZE)),
                )
                .child(
                    text(greeting(s.hour.value()))
                        .key("greeting")
                        .role("heading")
                        .font(theme::heading())
                        .color(k.c.text_base),
                ),
        )
        .child(composer(s, k, layer))
        .child(seed_row(s, k, layer))
        .children(card.map(|(project, reading)| last_session(s, &project, &reading, k)))
        .children(start_line(s, k))
        .child(current_line(s, k));
    // The page scrolls, so a long draft or a short window hides nothing under the composer. A
    // drop of files anywhere on Home attaches them to its composer.
    let home = col()
        .key("home")
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(
            col()
                .key("home-inset")
                .w_full()
                .items_center()
                .pt((pane * inset).round().max(72.0))
                .px(32.0)
                .pb(40.0)
                .child(column),
        );
    attach::drop_target(home, s, &Composer::Home)
}

/// The hint in the composer's foot: how a start goes, or why it cannot.
fn hint(s: &State) -> &'static str {
    match s.lobby.phase() {
        LobbyPhase::Attached => "Return to start · Shift-Return adds a line",
        _ => "Connect the lobby to start a session",
    }
}

fn composer(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let refusal = s.lobby.start_refusal(&s.home.draft.text);
    let staged = Composer::Home;
    let field = TextArea::new(&s.home.draft)
        .placeholder("What should we think through?")
        .label("New thought")
        .width(None)
        .auto_grow(3, 10)
        .on_edit(|s: &mut State| &mut s.home.draft)
        .on_submit(|s: &mut State, tx| s.start_session(tx))
        .build(&theme::bare(k))
        .key("composer");
    let mut start = IconButton::new(&ARROW_UP)
        .variant(IconButtonVariant::Submit)
        .control_size(ControlSize::Large)
        .label("Start session")
        .disabled(refusal.is_some())
        .on_press_tx(|s: &mut State, tx| s.start_session(tx));
    start = start.help(
        refusal.unwrap_or_else(|| "Seed a new session with this thought (Return)".to_string()),
    );
    let foot = row()
        .key("composer-foot")
        .w_full()
        .pl(8.0)
        .pr(theme::S1)
        .gap(theme::S2)
        .center_y()
        .children(attach::press(s, &staged, k, layer))
        .child(
            text(hint(s))
                .key("composer-hint")
                .font(k.ty.text_xsmall)
                .color(k.c.text_faint)
                .truncate()
                .grow(1.0)
                .shrink(),
        )
        .child(start.build(&theme::round(k)).key("start"));
    // The text area keeps its own 8 points inside; the capsule adds the rest of the inset.
    let body = col()
        .key("composer-row")
        .w_full()
        .px(theme::S1)
        .pt(theme::S1)
        .pb(theme::S2)
        .gap(2.0)
        .children(attach::drop_words(s, &staged, k))
        .children(attach::chips(s, &staged, k))
        .child(field)
        .child(foot);
    attach::highlight(capsule(k, body), s, &staged, k)
}

fn seed_row(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let names = projects(s);
    let labels: Vec<String> = names.iter().map(|n| project_label(n)).collect();
    let current = project_label(s.home.project.as_deref().unwrap_or(SCRATCH_PROJECT));
    let project = Select::new("home-project", &labels)
        .label("Project")
        .appearance(SelectAppearance::Inline)
        .width(170.0)
        .current(Some(&current))
        .open(s.open_select == Some(SelectId::Project))
        .on_toggle(|s: &mut State| s.toggle_select(SelectId::Project))
        .on_close(|s: &mut State| s.open_select = None)
        .on_choose(|s: &mut State, label: &str, _| {
            // Scratch sends no project: the lobby records `_root`.
            s.set_project((label != "Scratch").then(|| label.to_string()));
        })
        .build(k, layer)
        .help("The project name the session is recorded under (optional)");
    let chosen = s.workspace_label();
    let mut places = vec![DEFAULT_WORKSPACE.to_string()];
    if s.home.workspace.is_some() {
        places.push(chosen.clone());
    }
    places.push(CHOOSE_FOLDER.to_string());
    let workspace = Select::new("home-workspace", &places)
        .label("Workspace")
        .appearance(SelectAppearance::Inline)
        .width(162.0)
        .current(Some(&chosen))
        .open(s.open_select == Some(SelectId::Workspace))
        .on_toggle(|s: &mut State| s.toggle_select(SelectId::Workspace))
        .on_close(|s: &mut State| s.open_select = None)
        .on_choose(|s: &mut State, choice: &str, tx| s.pick_workspace(choice, tx))
        .build(k, layer)
        .help(match &s.home.workspace {
            Some(path) => path.display().to_string(),
            None => "Uses your configured workspace, or a new scratch repository if no default is configured".to_string(),
        });
    let mode = Select::new("home-mode", &["auto", "hold"])
        .label("Mode")
        .appearance(SelectAppearance::Inline)
        .width(124.0)
        .current(Some(s.home.mode.as_str()))
        .open(s.open_select == Some(SelectId::HomeMode))
        .on_toggle(|s: &mut State| s.toggle_select(SelectId::HomeMode))
        .on_close(|s: &mut State| s.open_select = None)
        .on_choose(|s: &mut State, choice: &str, _| {
            s.home.mode = Mode::parse(choice).unwrap_or(Mode::Auto);
            s.open_select = None;
        })
        .build(k, layer);
    // Mode wraps under Project and Workspace where the column is too narrow for one row.
    row()
        .key("seed-row")
        .w_full()
        .flex_wrap()
        .gap(10.0)
        .center_y()
        .child(
            row()
                .key("seed-place")
                .gap(10.0)
                .center_y()
                .child(seed_label(k, "Project"))
                .child(project)
                .child(workspace),
        )
        .child(el_spacer())
        .child(
            row()
                .key("seed-mode")
                .gap(10.0)
                .center_y()
                .child(seed_label(k, "Mode"))
                .child(mode),
        )
}

/// "Last session on <project>": a disclosure, open by default, over the newest memory line's
/// summary (its standing when it has none) and how it ended, when, its spend and its ticks.
fn last_session(s: &State, project: &str, reading: &LastSession, k: &Kit) -> El {
    let open = s.last_session_open(project);
    let title = LastSession::title(project);
    let name = project.to_string();
    let head = super::press_row(
        k,
        "last-session-head",
        title.clone(),
        row()
            .gap(theme::S1)
            .center_y()
            .min_h(22.0)
            .child(chevron(k, open))
            .child(heading(k, &title).key("last-session-title")),
        move |s, _| s.toggle_last_session(&name),
    )
    .expanded(open)
    .help(format!(
        "{} the last session on {project}",
        if open { "Collapse" } else { "Expand" }
    ));
    let mut card = col()
        .key("last-session")
        .role("group")
        .label(title)
        .w_full()
        .px(theme::S1)
        .gap(theme::S2)
        .child(head);
    // The session that the memory line names, by its title, while the index lists it.
    let named = s.lobby.listed_title(&reading.line.session);
    if open {
        card = card
            .children(named.map(|name| {
                text(name)
                    .key("last-session-name")
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .wrap()
            }))
            .child(
                col()
                    .key("last-session-blocks")
                    .w_full()
                    .gap(theme::S1)
                    .children(
                        reading
                            .blocks
                            .iter()
                            .enumerate()
                            .map(|(i, b)| block(i, b, k)),
                    ),
            )
            .child(
                text(reading.meta.clone())
                    .key("last-session-meta")
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap()
                    .help(reading.when.full.clone()),
            );
    }
    card
}

/// The small label beside a seed select.
fn seed_label(k: &Kit, words: &'static str) -> El {
    text(words).font(k.ty.small_medium).color(k.c.text_muted)
}

fn el_spacer() -> El {
    rune::el().grow(1.0).a11y_hidden()
}

/// One supporting line under the composer, in the navigation size.
fn note(k: &Kit, key: &str, words: impl Into<String>) -> El {
    text(words.into())
        .key(key)
        .font(k.ty.text_xsmall)
        .color(k.c.text_muted)
        .wrap()
}

/// Starting while a launch is on its way; the lobby's words when the last start failed.
fn start_line(s: &State, k: &Kit) -> Option<El> {
    if s.lobby.is_starting() {
        let starting = Status::starting();
        let words = match s.lobby.launching() {
            Launching::Coming { task, .. } => format!(
                "{} · the brain is up{}; waiting for its console.",
                starting.label,
                task.as_ref().map(|t| format!(" ({t})")).unwrap_or_default()
            ),
            _ => format!("{} · {}", starting.label, starting.explanation),
        };
        return Some(
            row()
                .key("start-line")
                .gap(8.0)
                .center_y()
                .child(Spinner::new().size(14.0).build(k))
                .child(note(k, "start-words", words)),
        );
    }
    let serious = theme::readable(theme::tokens(k.dark).serious, k.dark);
    let (words, ink) = match s.lobby.last_outcome()? {
        LobbyOutcome::Refused(error) => (format!("Not started: {error}"), k.c.danger.fg),
        LobbyOutcome::NoAnswer(why) => (format!("Not started · no answer: {why}"), serious),
        LobbyOutcome::NoLobby(why) => (format!("Not started · no lobby: {why}"), serious),
        LobbyOutcome::NoConsole { log, .. } => (
            format!(
                "Not started: no session console came up in time.{}",
                log.as_ref()
                    .map(|l| format!(" The launch log is {l}."))
                    .unwrap_or_default()
            ),
            serious,
        ),
        LobbyOutcome::Launched { .. } => return None,
    };
    Some(
        text(words)
            .key("start-line")
            .font(k.ty.text_xsmall)
            .color(ink)
            .wrap()
            .selectable(true),
    )
}

/// The lobby's current session with its status, or why no lobby answers.
fn current_line(s: &State, k: &Kit) -> El {
    let line = col().key("current-line").w_full().gap(6.0);
    match s.lobby.phase() {
        LobbyPhase::Attached => {
            // The session's title by the rule of `lobby_meta.rs`, where the seed was before.
            match s.lobby.current_titled() {
                Some((summary, title)) => {
                    let status = Status::of_summary(summary);
                    line.child(
                        row()
                            .gap(8.0)
                            .center_y()
                            .child(dot(k, status.tint))
                            .child(note(
                                k,
                                "current-words",
                                format!("Current session: {title} · {}", status.label),
                            )),
                    )
                }
                None => line.child(note(k, "current-words", "No current session.")),
            }
        }
        phase => {
            let why = match phase {
                LobbyPhase::Absent(reason) => reason.clone(),
                _ => "no lobby has answered yet".to_string(),
            };
            line.child(note(
                k,
                "current-words",
                format!("No lobby answers: {why}. To continue the last session, run:"),
            ))
            .child(command(k, "resume-command", &s.root.resume_command()))
        }
    }
}
