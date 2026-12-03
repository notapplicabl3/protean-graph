//! The Settings page (`Route::Settings`; findings B1 to B14):
//! one centred column, at most the session page's
//! reading width, that scrolls. Six sections, each under its header: Profile, Appearance,
//! Notifications, Brain, Connections, and About at the foot. Each section groups its rows on one
//! ground; in a row the label is at the leading edge and the control at the trailing edge. Every
//! change applies at once and its file in the app's folder keeps it: there is no Save button.
//! The Lobby row has Start, Stop and Restart under it, as the Root row has its two
//! buttons; each is on only when the lobby process allows it, and says why when it is off.

use super::sidebar::lobby_words;
use super::{dot, heading, note};
use crate::settings::{Appearance, DEFAULT_NAME};
use crate::state::State;
use crate::theme;
use console::lobby_process::ProcessPress;
use console::record::notices::{NoticeGroup, NoticeKind};
use console::record::readouts::ConnectionText;
use console::{LobbyPhase, ProcessPhase};
use rune::{Align, El, ScrollSpec, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, SegmentedControl, Switch, TextInput};

/// The headers of the six sections, in their order.
pub const SECTIONS: [&str; 6] = [
    "Profile",
    "Appearance",
    "Notifications",
    "Brain",
    "Connections",
    "About",
];

/// The name field's width.
const NAME_WIDTH: f32 = 240.0;
/// A row's least height: a mini switch or a regular control with room above and under it.
const ROW: f32 = 34.0;

pub fn page(s: &State, k: &Kit) -> El {
    let column = col()
        .key("settings-column")
        .w_full()
        .max_w(theme::READING_WIDTH)
        .gap(theme::S4)
        .child(profile(s, k))
        .child(appearance(s, k))
        .child(notifications(s, k))
        .child(brain(s, k))
        .child(connections(s, k))
        .child(about(k));
    col()
        .key("settings-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(
            col()
                .key("settings-inset")
                .w_full()
                .items_center()
                .pt(theme::S5)
                .px(32.0)
                .pb(40.0)
                .child(column),
        )
}

/// One section: its header over its groups.
fn section(k: &Kit, title: &str, groups: Vec<El>) -> El {
    col()
        .key(format!("section-{}", title.to_lowercase()))
        .role("group")
        .label(title.to_string())
        .w_full()
        .gap(theme::S2)
        .child(
            text(title.to_string())
                .key("settings-section-title")
                .role("heading")
                .font(theme::section())
                .color(k.c.text_base)
                .px(theme::S1),
        )
        .children(groups)
}

/// Rows on one ground with a hairline: the dividers fall between groups, never between rows.
fn group(k: &Kit, key: impl Into<String>, rows: Vec<El>) -> El {
    let t = theme::tokens(k.dark);
    col()
        .key(key)
        .w_full()
        .px(theme::S3)
        .py(theme::S1)
        .radius(theme::PANEL_RADIUS)
        .fill(t.panel)
        .border(1.0, t.hair)
        .children(rows)
}

/// A row: the label at the leading edge, the control at the trailing edge. The label is read
/// aloud with the control's own name only where the control has none.
fn line(k: &Kit, key: impl Into<String>, label: &str, control: El) -> El {
    labelled(k, key, label, control, false)
}

/// A row whose control names itself: its label is for the eye only.
fn control_line(k: &Kit, key: impl Into<String>, label: &str, control: El) -> El {
    labelled(k, key, label, control, true)
}

fn labelled(k: &Kit, key: impl Into<String>, label: &str, control: El, named: bool) -> El {
    let mut words = text(label.to_string()).font(k.ty.ui).color(k.c.text_base);
    if named {
        words = words.a11y_hidden();
    }
    row()
        .key(key)
        .w_full()
        .min_h(ROW)
        .gap(theme::S3)
        .center_y()
        .child(words)
        .child(rune::el().grow(1.0).a11y_hidden())
        .child(control)
}

/// A read-only fact at the trailing edge: it wraps and keeps to the end of the row.
fn value(k: &Kit, key: &str, words: impl Into<String>) -> El {
    text(words.into())
        .key(key)
        .font(k.ty.ui)
        .color(k.c.text_muted)
        .align(Align::End)
        .wrap()
        .selectable(true)
        .selection_color(k.selection())
        .shrink()
}

/// Profile (B7, B8): the display name the sidebar's foot shows; `Operator` while it is empty.
fn profile(s: &State, k: &Kit) -> El {
    let field = TextInput::new(&s.shell.name)
        .placeholder(DEFAULT_NAME)
        .label("Name")
        .width(Some(NAME_WIDTH))
        .on_edit(|s: &mut State| &mut s.shell.name)
        .on_change(|s: &mut State, tx| s.set_operator_name(tx))
        .build(k)
        .key("profile-name")
        .help("The name the sidebar shows");
    section(
        k,
        "Profile",
        vec![group(
            k,
            "profile",
            vec![control_line(k, "name-row", "Name", field)],
        )],
    )
}

/// Appearance (B6, B10): System, Dark or Light; System by default.
fn appearance(s: &State, k: &Kit) -> El {
    let labels: Vec<&str> = Appearance::ALL.iter().map(|a| a.label()).collect();
    let current = Appearance::ALL
        .iter()
        .position(|a| *a == s.shell.prefs.appearance);
    let control = SegmentedControl::new(&labels, current)
        .label("Appearance")
        .fit()
        .on_pick(|s: &mut State, i: usize, tx| {
            if let Some(a) = Appearance::ALL.get(i) {
                s.set_appearance(*a, tx);
            }
        })
        .build(k)
        .key("appearance");
    section(
        k,
        "Appearance",
        vec![group(
            k,
            "appearance-group",
            vec![control_line(k, "appearance-row", "Appearance", control)],
        )],
    )
}

/// Notifications (B5, B6, B12, B13, B14): the master switch in the regular size, then each
/// group's kinds as mini switches under the group's title. With the master off, each kind's
/// switch keeps its own choice and shows disabled, and one line says why.
fn notifications(s: &State, k: &Kit) -> El {
    let notices = &s.shell.prefs.notices;
    let master_on = notices.master;
    let master = Switch::new(master_on)
        .label("Allow notifications")
        .hide_label()
        .control_size(ControlSize::Regular)
        .on_toggle_tx(move |s: &mut State, tx| s.set_notices_master(!master_on, tx))
        .build(k)
        .key("notices-master");
    let mut top = vec![control_line(k, "master-row", "Allow notifications", master)];
    if !master_on {
        top.push(
            note(
                k,
                "notices-off",
                "No notice posts while this is off. Each kind below keeps its own switch.",
            )
            .pb(theme::S2),
        );
    }
    let mut groups = vec![group(k, "notices-master-group", top)];
    for g in NoticeGroup::ALL {
        let rows = g
            .kinds()
            .iter()
            .map(|kind| kind_row(k, *kind, notices.chosen(*kind), master_on))
            .collect();
        groups.push(
            col()
                .key(format!("notice-group-{}", g.name()))
                .role("group")
                .label(g.title())
                .w_full()
                .gap(theme::S1)
                .pt(theme::S1)
                .child(
                    heading(k, g.title())
                        .key("notice-group-title")
                        .px(theme::S1),
                )
                .child(group(k, format!("notice-rows-{}", g.name()), rows)),
        );
    }
    section(k, "Notifications", groups)
}

/// One kind's switch: its own choice, disabled while the master is off.
fn kind_row(k: &Kit, kind: NoticeKind, on: bool, master: bool) -> El {
    let mut switch = Switch::new(on)
        .label(kind.label())
        .hide_label()
        .disabled(!master);
    if master {
        switch = switch.on_toggle_tx(move |s: &mut State, tx| s.set_notice(kind, !on, tx));
    }
    control_line(
        k,
        format!("notice-{}", kind.name()),
        kind.label(),
        switch
            .build(k)
            .key(format!("notice-switch-{}", kind.name())),
    )
}

/// Brain (B3, B4, B14): the root of this launch, Reveal in Finder and Choose…. A chosen root is
/// saved and used from the next launch; the drivers keep this launch's root.
fn brain(s: &State, k: &Kit) -> El {
    let path = s.root.path().display().to_string();
    let root = text(path.clone())
        .key("brain-root")
        .font(theme::mono_small())
        .color(k.c.text_muted)
        .truncate_middle()
        .selectable(true)
        .selection_color(k.selection())
        .shrink()
        .help(path);
    let actions = row()
        .key("brain-actions")
        .w_full()
        .gap(theme::S2)
        .justify_end()
        .pb(theme::S2)
        .child(
            Button::new("Reveal in Finder")
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Regular)
                .help("Show the brain root in the Finder")
                .on_press_tx(|s: &mut State, tx| s.reveal_brain_root(tx))
                .build(k)
                .key("brain-reveal"),
        )
        .child(
            Button::new("Choose…")
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Regular)
                .help("Choose the brain root that the next launch uses")
                .on_press_tx(|s: &mut State, tx| s.choose_brain_root(tx))
                .build(k)
                .key("brain-choose"),
        );
    let mut rows = vec![line(k, "brain-row", "Root", root), actions];
    if let Some(next) = s.next_launch_root() {
        rows.push(
            note(
                k,
                "brain-next",
                format!("Used from the next launch: {}", next.display()),
            )
            .pb(theme::S2),
        );
    }
    section(k, "Brain", vec![group(k, "brain-group", rows)])
}

/// The Lobby row's presses (B3, B14): Start, Stop and Restart of the root's lobby, at
/// once and with no confirmation (a lobby spends nothing, and a live session survives its stop).
/// Each is off with the reason as its help when the lobby process does not allow it.
fn lobby_actions(s: &State, k: &Kit) -> El {
    let mut actions = row()
        .key("lobby-actions")
        .w_full()
        .gap(theme::S2)
        .justify_end()
        .pb(theme::S2);
    for press in ProcessPress::ALL {
        let refusal = s.process.refusal(press);
        let help = refusal.clone().unwrap_or_else(|| {
            match press {
                ProcessPress::Start => "Start the lobby of this root",
                ProcessPress::Stop => "Stop the lobby of this root. A live session goes on.",
                ProcessPress::Restart => "Stop the lobby of this root, then start it again",
            }
            .to_string()
        });
        actions = actions.child(
            Button::new(press.label())
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Regular)
                .disabled(refusal.is_some())
                .help(help)
                .on_press_tx(move |s: &mut State, tx| s.press_lobby(press, tx))
                .build(k)
                .key(format!("lobby-{}", press.label().to_lowercase())),
        );
    }
    actions
}

/// Connections (B9, B14): the lobby and the session's console, each in the words the sidebar's
/// foot and the Logs' Connection segment use, never an address or a token; and Reconnect. Under
/// the Lobby row: its presses, and the lobby process in words when it has something to say.
fn connections(s: &State, k: &Kit) -> El {
    let (words, tint, why) = lobby_words(s);
    let attached = matches!(s.lobby.phase(), LobbyPhase::Attached);
    let reconnect = Button::new("Reconnect")
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Regular)
        .disabled(attached)
        .help(if attached {
            "The lobby answers.".to_string()
        } else {
            format!("Reach the lobby again. {why}")
        })
        .on_press(|s: &mut State| s.reconnect_lobby())
        .build(k)
        .key("connections-reconnect");
    let lobby = row()
        .gap(theme::S2)
        .center_y()
        .shrink()
        .child(dot(k, tint))
        .child(value(k, "lobby-state", format!("{words} · {why}")))
        .child(reconnect);
    let (now, offset) = s.now();
    let facts = s.times.facts(&s.session, now);
    let console = ConnectionText::new(&facts, s.times.last_line_at, false, now, offset).headline;
    let mut rows = vec![line(k, "lobby-row", "Lobby", lobby), lobby_actions(s, k)];
    if let Some(words) = s.process.words() {
        let failed = matches!(s.process.phase(), ProcessPhase::Failed(_));
        let key = if failed {
            "lobby-failed"
        } else {
            "lobby-process"
        };
        rows.push(note(k, key, words).pb(theme::S2));
    }
    rows.push(line(
        k,
        "console-row",
        "Session console",
        value(k, "console-state", console),
    ));
    section(k, "Connections", vec![group(k, "connections-group", rows)])
}

/// About (B11): the app's name and its version, at the foot of the page.
fn about(k: &Kit) -> El {
    section(
        k,
        "About",
        vec![group(
            k,
            "about-group",
            vec![line(
                k,
                "about-row",
                crate::title(),
                value(
                    k,
                    "about-version",
                    format!("Version {}", env!("CARGO_PKG_VERSION")),
                ),
            )],
        )],
    )
}
