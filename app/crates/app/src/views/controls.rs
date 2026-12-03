//! The session page's controls: the think composer's capsule with its Send circle, the Mode
//! select, and the press buttons that the toolbar, More, the current card and Spend place. Each
//! control is on only when `Session::can_press` says so, with `press_refusal` as its tooltip. A
//! money press opens its confirmation first; the session sends nothing until the operator
//! confirms.

use super::{ARROW_UP, attach, capsule};
use crate::state::{SelectId, State};
use crate::theme;
use console::attach::Composer;
use console::{Mode, Press, Session, Snapshot};
use rune::{El, col, row};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Select,
    SelectAppearance, TextArea,
};

/// The probe that says whether Extend can open: one tick, which the session allows whenever
/// the snapshot names ceilings.
pub fn extend_probe() -> Press {
    Press::Extend { usd: 0.0, ticks: 1 }
}

/// A control for `press`: off, with the session's reason as its tooltip, when it cannot go.
#[allow(clippy::too_many_arguments)]
pub fn control(
    session: &Session,
    key: &str,
    label: &str,
    press: Press,
    variant: ButtonVariant,
    size: ControlSize,
    k: &Kit,
    on_press: impl Fn(&mut State, &mut rune::Tx) + 'static,
) -> El {
    let refusal = session.press_refusal(&press);
    let mut button = Button::new(label)
        .variant(variant)
        .control_size(size)
        .disabled(refusal.is_some())
        .on_press_tx(on_press);
    if let Some(why) = refusal {
        button = button.help(why);
    }
    button.build(k).key(key)
}

/// Restart session, beside Stop: on only when the session allows a Stop and a lobby
/// answers to take the resume (`restart::refusal`). Its press confirms first, as Stop does.
pub fn restart_control(s: &State, key: &str, k: &Kit) -> El {
    let refusal = console::restart::refusal(&s.session, &s.lobby);
    let help = refusal
        .clone()
        .unwrap_or_else(|| "Stop the run, then resume it through the lobby".to_string());
    Button::new("Restart…")
        .variant(ButtonVariant::Warning)
        .control_size(ControlSize::Regular)
        .disabled(refusal.is_some())
        .help(help)
        .on_press_tx(|s: &mut State, tx| {
            s.page.tool = None;
            s.press(Press::Restart, tx)
        })
        .build(k)
        .key(key)
}

/// A control whose press goes as it is: `Session::press` decides on a confirmation. An open
/// popover closes first.
pub fn press_control(
    session: &Session,
    key: &str,
    label: &str,
    press: Press,
    variant: ButtonVariant,
    k: &Kit,
) -> El {
    let sent = press.clone();
    let size = ControlSize::Regular;
    control(
        session,
        key,
        label,
        press,
        variant,
        size,
        k,
        move |s, tx| {
            s.page.tool = None;
            s.press(sent.clone(), tx)
        },
    )
}

/// Mode: the select is on when the other mode can go.
pub fn mode(s: &State, snapshot: &Snapshot, k: &Kit, layer: &mut Vec<El>) -> El {
    let current = snapshot.mode().unwrap_or(Mode::Auto);
    let other = match current {
        Mode::Auto => Mode::Hold,
        Mode::Hold => Mode::Auto,
    };
    let refusal = s.session.press_refusal(&Press::Mode(other));
    let select = Select::new("press-mode", &["auto", "hold"])
        .label("Mode")
        .appearance(SelectAppearance::Inline)
        .width(104.0)
        .current(Some(current.as_str()))
        .disabled(refusal.is_some())
        .open(s.open_select == Some(SelectId::Mode))
        .on_toggle(|s: &mut State| s.toggle_select(SelectId::Mode))
        .on_close(|s: &mut State| s.open_select = None)
        .on_choose(|s: &mut State, choice: &str, tx| {
            s.open_select = None;
            if let Some(mode) = Mode::parse(choice) {
                s.press(Press::Mode(mode), tx);
            }
        })
        .build(k, layer);
    match refusal {
        Some(why) => select.help(why),
        None => select,
    }
}

/// The think composer: a capsule that grows from one to three lines, with `leading` (the run
/// indicator on the session page) at its leading end and the Send circle at its trailing end. Return or Send sends the thought; the text clears only when the brain takes
/// exactly that text. Where the lobby and the session list `files`, the chips sit above the
/// field, and Send waits for the files (`views::attach`). The composer has no attach press: the
/// run indicator's menu holds Add a file… and Paste from clipboard (`views::run`).
pub fn think(s: &State, leading: Option<El>, k: &Kit) -> El {
    let composer = s
        .session
        .snapshot()
        .map(|snap| Composer::Thought(snap.task.clone()));
    let press = Press::Think {
        text: s.think.text.clone(),
        decide: false,
        files: Vec::new(),
    };
    let field = TextArea::new(&s.think)
        .placeholder("Add a thought…")
        .label("Thought")
        .width(None)
        .auto_grow(1, 3)
        .on_edit(|s: &mut State| &mut s.think)
        .on_change(|s: &mut State, _| s.session.draft = s.think.text.clone())
        .on_submit(|s: &mut State, tx| s.send_think(tx))
        .build(&theme::bare(k))
        .key("composer")
        .grow(1.0);
    let refusal = s.session.press_refusal(&press).or_else(|| {
        let files = composer.as_ref().and_then(|c| s.lobby.draft_refusal(c));
        files.map(str::to_string)
    });
    let mut send = IconButton::new(&ARROW_UP)
        .variant(IconButtonVariant::Submit)
        .control_size(ControlSize::Large)
        .label("Send")
        .disabled(refusal.is_some())
        .on_press_tx(|s: &mut State, tx| s.send_think(tx));
    if let Some(why) = refusal {
        send = send.help(why);
    }
    let marked = leading.is_some();
    let main = row()
        .key("think-row")
        .w_full()
        .pl(if marked { 6.0 } else { theme::S1 })
        .pr(6.0)
        .py(2.0)
        .gap(if marked { 2.0 } else { theme::S2 })
        .items_end()
        // The leading accessory keeps its place at the foot while the field grows.
        .children(leading.map(|l| row().pb(theme::S1).child(l)))
        .child(if marked {
            field.pl(super::BY_MARK)
        } else {
            field
        })
        .child(
            row()
                .pb(theme::S1)
                .child(send.build(&theme::round(k)).key("press-send")),
        );
    let Some(composer) = composer else {
        return capsule(k, main);
    };
    let above: Vec<El> = attach::drop_words(s, &composer, k)
        .into_iter()
        .chain(attach::chips(s, &composer, k))
        .collect();
    let body = if above.is_empty() {
        main
    } else {
        col()
            .key("think-capsule")
            .w_full()
            .children(above)
            .child(main)
    };
    attach::highlight(capsule(k, body), s, &composer, k)
}
