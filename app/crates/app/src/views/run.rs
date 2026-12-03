//! The run indicator (`RunIndicator` in the Swift app): the Protean mark inside the composer's
//! capsule at its leading end, before the text, on the live page only. The mark shows its colours while the
//! session is live and the supporting ink otherwise (`RunFace`). It breathes only while the
//! brain names a call (`WorkMotion::working`), so the motion means "Protean works" and never
//! "your turn"; a small dot says the same with motion off. A press opens the run menu, in the
//! form of the app's other menus (G2, G41, S66, S67;
//! the operator, 2026-11-27: "fix how this looks"). Where the session takes files, Add a file…
//! and Paste from clipboard come first: the thought composer has no attach press (the operator,
//! 2026-11-22: "remove the attachment button and just have it appear when you click on the
//! logo"). Then Pause or Resume, Stop… and Restart…, and End session… last, in the danger ink.
//! Each item goes through the session's press path; an item that cannot go now is off, with its
//! reason as its description. The chat composer's attach press draws the still mark (`still`).

use super::press_row;
use super::session_page::Page;
use crate::state::{State, Tool};
use crate::theme;
use console::attach::Composer;
use console::controls::Press;
use console::record::current::RunFace;
use console::record::files as words;
use rune::{Cycle, El, el, row};
use rune_kit::{Kit, Menu, MenuItem, Placement};

/// The circle's side and the mark's side inside it, at the zoom (28 and 20 before it).
pub(super) const FACE: f32 = 26.0;
const MARK: f32 = 18.0;
/// The supporting ink's share of white or black (`Tokens::ink2`).
const INK2: f32 = 0.62;
/// The run menu's width: the kit cuts a label or a description that is wider. It holds "Paste
/// from clipboard ⇧⌘V" and the longest reason of an item that is off, "The lobby is gone. Files
/// return when it answers.", beside a shortcut, on one line each.
const MENU_WIDTH: f32 = 290.0;

/// The colour layer's breath: from full colour down to the floor and back. Reduced motion holds
/// full colour.
const BREATH: Cycle = Cycle {
    period: RunFace::BREATH_PERIOD,
    phase: 0.0,
    stops: &[(0.0, 1.0), (0.5, RunFace::BREATH_FLOOR), (1.0, 1.0)],
    still: 1.0,
    fps: 30.0,
};

pub fn indicator(s: &State, p: &Page, k: &Kit, layer: &mut Vec<El>) -> El {
    let open = s.page.tool == Some(Tool::Run);
    let thought = Composer::Thought(p.task.clone());
    let files = s.attach_shown(&thought);
    let holds = if files {
        "Add a file, Paste from clipboard, Pause or Resume, Stop, Restart and End session"
    } else {
        "Pause or Resume, Stop, Restart and End session"
    };
    // A menu item has no tooltip of its own: the mark's help gives the limits (S16 as ruled).
    let limits = if files {
        format!(" {}.", words::tooltip(s.lobby.file_limits()))
    } else {
        String::new()
    };
    let trigger = press_row(
        k,
        "run-indicator",
        "Run",
        face(s, p, k),
        |s: &mut State, _| s.toggle_tool(Tool::Run),
    )
    .radius(FACE / 2.0)
    .expanded(open)
    .a11y_value(p.status.label.clone())
    .help(format!(
        "{}. {} Press for {holds}.{limits}",
        p.status.label, p.status.explanation
    ));
    let mut menu = Menu::new("run-menu")
        .trigger(trigger)
        .open(open)
        .placement(Placement::TopStart)
        .min_width(MENU_WIDTH)
        .on_close(|s: &mut State| s.page.tool = None);
    if files {
        menu = file_items(s, menu, &thought).separator();
    }
    run_items(s, p, menu).build(k, layer)
}

/// Add a file… and Paste from clipboard for the thought composer: off, with the reason, where it
/// takes no file now (S23). A pick closes the menu first.
fn file_items(s: &State, menu: Menu, composer: &Composer) -> Menu {
    let refusal = s.attach_refusal(composer);
    let (add, paste) = (composer.clone(), composer.clone());
    menu.item(
        item(words::ADD_FILE, refusal.clone()).on_select_tx(move |s: &mut State, tx| {
            s.page.tool = None;
            s.add_file(add.clone(), tx)
        }),
    )
    .item(
        item(words::PASTE, refusal)
            .shortcut("⇧⌘V")
            .on_select_tx(move |s: &mut State, tx| {
                s.page.tool = None;
                s.paste_files(paste.clone(), tx)
            }),
    )
}

/// Pause or Resume, Stop… and Restart…: the presses that More holds; a separator; then End
/// session…, the destructive item, last (S66). Restart… is on only when the session allows a
/// Stop and a lobby answers to take the resume (`restart::refusal`).
fn run_items(s: &State, p: &Page, menu: Menu) -> Menu {
    let (pause, label) = if p.snapshot.paused {
        (Press::Resume, "Resume")
    } else {
        (Press::Pause, "Pause")
    };
    let restart = console::restart::refusal(&s.session, &s.lobby);
    menu.item(press_item(s, label, pause).shortcut("⇧⌘P"))
        .item(press_item(s, "Stop…", Press::Stop))
        .item(item("Restart…", restart).on_select_tx(|s: &mut State, tx| {
            s.page.tool = None;
            s.press(Press::Restart, tx)
        }))
        .separator()
        .item(press_item(s, "End session…", Press::Close).danger(true))
}

/// The item of `press`: off, with the session's reason, when it cannot go. A pick closes the
/// menu, then goes as it is: `Session::press` decides on a confirmation.
fn press_item(s: &State, label: &str, press: Press) -> MenuItem {
    let refusal = s.session.press_refusal(&press);
    item(label, refusal).on_select_tx(move |s: &mut State, tx| {
        s.page.tool = None;
        s.press(press.clone(), tx)
    })
}

/// An item that is off, with `refusal` as its description, when it cannot go. An item that can
/// go has no description.
fn item(label: &str, refusal: Option<String>) -> MenuItem {
    let item = MenuItem::new(label).disabled(refusal.is_some());
    match refusal {
        Some(why) => item.description(why),
        None => item,
    }
}

/// The face: the mark in the supporting ink, its colours over it while the session is live, and
/// a dot while work runs.
fn face(s: &State, p: &Page, k: &Kit) -> El {
    let colours = p.face.coloured().then_some("run-mark");
    let mut stack = stack(s, colours, p.working, k);
    if p.working {
        stack = stack.child(
            el().key("run-working")
                .absolute(MARK - 5.0, MARK - 5.0)
                .size(6.0, 6.0)
                .radius(3.0)
                .fill(theme::tokens(k.dark).live)
                .border(1.0, theme::tokens(k.dark).surface)
                .a11y_hidden(),
        );
    }
    row().size(FACE, FACE).center().child(stack)
}

/// The still mark in the face's circle: the supporting ink, and over it the colours, keyed
/// `key`, when `coloured`. It never moves. The chat composer's attach press draws it
/// (`views::attach::mark_press`).
pub fn still(s: &State, coloured: bool, key: &str, k: &Kit) -> El {
    let colours = coloured.then_some(key);
    row()
        .size(FACE, FACE)
        .center()
        .child(stack(s, colours, false, k))
}

/// The mark at `MARK` points: the supporting ink, with the colours over it, keyed `colours`,
/// when that is `Some`. The colours breathe when `breath`.
fn stack(s: &State, colours: Option<&str>, breath: bool, k: &Kit) -> El {
    let brand = s.brand.as_ref();
    let plain = brand
        .and_then(|b| b.plain(MARK, k.dark))
        .map(|m| m.absolute(0.0, 0.0).opacity(INK2));
    let colours = colours.and_then(|key| {
        brand.and_then(|b| b.mark(MARK)).map(|m| {
            let m = m.key(key).absolute(0.0, 0.0);
            if breath { m.cycle(BREATH) } else { m }
        })
    });
    el().size(MARK, MARK).children(plain).children(colours)
}
