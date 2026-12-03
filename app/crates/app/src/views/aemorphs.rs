//! The aemorphs in the Chat sidebar (rules A1 to A6, A19 and A20): one group, `Aemorphs`, between
//! Pinned and the loose chats. An aemorph is a parent row with a disclosure mark and the aemorph
//! symbol, which a chat row does not have (A5); its chats are child rows in the form of a chat row
//! (`panel/threads.rs`), one level in, and never a third level (A2). The mark opens and closes the
//! chats; a press on the name opens the aemorph's page (A3). A press that shows on hover starts a
//! new chat in the aemorph (A6), and its More press opens its menu. In the sidebar's list, Right
//! arrow opens an aemorph and then moves to its first chat, Left arrow closes it or moves from a
//! chat to its aemorph, and Return opens the row (A20). During a search, the found chats of the
//! aemorphs show as rows that name their aemorph (A4). The archived aemorphs and the archived
//! chats of an aemorph are under the Archived row (A19), with the notice "Aemorph archived" and
//! Undo. With the keeper (leg C3), a press at the group's head opens the sheet of New aemorph,
//! an empty group shows one quiet row that opens it too, and an aemorph that updates has a quiet
//! mark at its row's end. The rows and their order are the library's (`Lobby::aemorph_group`);
//! every press goes through the state.

use super::panel::threads::{NOTICE_RIGHT, NOTICE_STEP, NOTICE_TOP};
use super::panel::threads::{group as group_head, group_with, mark, menu as chat_menu, thread_row};
use super::{MORE, PLUS, chevron};
use crate::state::{MenuPlace, State};
use crate::theme;
use console::lobby::meta::UNDO;
use console::lobby::{AemorphGroup, AemorphRow, FoundChat};
use console::record::aemorph::{
    self as words, AEMORPH_ARCHIVED, GROUP, MENU, MENU_HELP, NEW_AEMORPH, NEW_AEMORPH_HELP,
    RENAME_LABEL,
};
use console::record::aemorph_keeper::{UPDATING_HELP, UPDATING_MARK};
use console::record::aemorph_steer::{MENU_STEER_HELP, STEER_ITEM};
use console::record::threads::row_time;
use rune::{El, Icon, Key, col, el, row, text, text_input};
use rune_kit::{
    ControlSize, IconButton, IconButtonVariant, Kit, Menu, MenuItem, Spinner, Toast, context_menu,
};

/// The element keys of the aemorphs' controls, each with a `\covers{control}{…}` home in the
/// guide.
pub const CONTROLS: &[&str] = &[
    "aemorph-row",
    "aemorph-disclosure",
    "aemorph-new-chat",
    "aemorph-row-more",
    "aemorph-rename",
    "aemorph-found",
    "aemorph-notice",
    "aemorph-draft-name",
    "chat-page-aemorph",
    "aemorph-page-title",
    "aemorph-page-menu",
    "aemorph-page-composer",
    "aemorph-page-chats",
];

/// The aemorph symbol: a folder with a spark in it, a shape that no chat row has (A5).
pub static AEMORPH: Icon = Icon {
    name: "protean-aemorph",
    view: 16.0,
    body: r#"<path d="M2.5 4.5V12.5H13.5V5.5H7.5L6 4H3Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><path d="M8 7.2V10.8M6.2 9H9.8" stroke="currentColor" stroke-width="1.1" stroke-linecap="round"/>"#,
};

/// A row's height, as a chat row's (28 points), and the height of a row that names its aemorph
/// on a second line.
const ROW: f32 = 28.0;
const FOUND_ROW: f32 = 40.0;
/// How far a chat row of an aemorph sits in from its aemorph's row: the disclosure mark's width.
const INDENT: f32 = 18.0;

/// The group in the sidebar's list: its head, then each aemorph with its open chats; during a
/// search the found chats, each with its aemorph's name.
pub fn group(s: &State, group: &AemorphGroup, k: &Kit, layer: &mut Vec<El>) -> Vec<El> {
    let count = group.rows.len() + group.found.len();
    let mut rows = vec![head_of_group(s, count, k)];
    if group.offers_new {
        rows.push(new_row(k));
    }
    for r in &group.rows {
        rows.push(parent(s, r, k, layer));
    }
    for f in &group.found {
        rows.push(found(s, f, k, layer));
    }
    rows
}

/// The group's head, as the head of each chat group. With the keeper (leg C3), New aemorph sits
/// over the count's place and shows under the pointer and with the keyboard focus in the head
/// (A1); the count gives way there. The one row of an empty group always shows.
fn head_of_group(s: &State, count: usize, k: &Kit) -> El {
    if !s.lobby.serves_keeper() {
        return group_head(GROUP, count, k);
    }
    let new = IconButton::new(&PLUS)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(NEW_AEMORPH)
        .help(NEW_AEMORPH_HELP)
        .on_press_tx(|s: &mut State, tx| s.open_new_aemorph(tx))
        .build(k)
        .key("aemorph-group-new");
    group_with(GROUP, count, k, |count| count.group_opacity(1.0, 0.0))
        .hover_group_focus()
        .child(
            // Out of the head's flow, inside its padding: its end where the count's end is.
            row()
                .pin(None, Some(theme::S1), Some(theme::S2), Some(0.0))
                .center_y()
                .child(new.group_opacity(0.0, 1.0)),
        )
}

/// The one quiet row of an empty group: a press opens the sheet of New aemorph.
fn new_row(k: &Kit) -> El {
    let face = row()
        .w_full()
        .h(ROW)
        .pl(12.0)
        .pr(theme::S1)
        .gap(theme::S2)
        .center_y()
        .child(rune::icon(&PLUS, 12.0).color(k.c.text_muted).a11y_hidden())
        .child(
            text(NEW_AEMORPH)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .truncate()
                .a11y_hidden(),
        );
    k.interactive(
        face.key("aemorph-empty-new")
            .role("option")
            .label(NEW_AEMORPH)
            .help(NEW_AEMORPH_HELP)
            .radius(theme::BADGE_RADIUS)
            .on_press_tx(|s: &mut State, tx| s.open_new_aemorph(tx)),
    )
}

/// The aemorphs' part of the Archived row's list: the archived aemorphs, then the archived chats
/// of the aemorphs, each with its aemorph's name.
pub fn archived(s: &State, group: &AemorphGroup, k: &Kit, layer: &mut Vec<El>) -> Vec<El> {
    let parents = group.archived.iter().map(|r| parent(s, r, k, layer));
    let mut rows: Vec<El> = parents.collect();
    for f in &group.archived_chats {
        rows.push(found(s, f, k, layer));
    }
    rows
}

/// One aemorph: its row, and under it its chats while it is open.
fn parent(s: &State, r: &AemorphRow, k: &Kit, layer: &mut Vec<El>) -> El {
    let open = s.aemorphs.open.is_open(&r.id);
    let mut body = col()
        .key(format!("aemorph-{}", r.id))
        .w_full()
        .gap(2.0)
        .child(head(s, r, open, k, layer));
    if open {
        for (index, chat) in r.chats.iter().enumerate() {
            let child = row()
                .w_full()
                .pl(INDENT)
                .child(thread_row(s, chat, k, layer))
                .on_key(move |s: &mut State, ev, tx| match ev.key {
                    Key::Left => s.chat_left(index, tx),
                    _ => false,
                });
            body = body.child(child);
        }
    }
    body
}

/// An aemorph's own row: the selection bar, the disclosure mark, the symbol, the name and the
/// time of the last activity; New chat and More at its trailing end, over the time, under the
/// pointer, with the keyboard focus in the row, and while its menu is open (A6). A selected row
/// keeps no room for them: its face and its time end where those of each other row end.
fn head(s: &State, r: &AemorphRow, open: bool, k: &Kit, layer: &mut Vec<El>) -> El {
    let t = theme::tokens(k.dark);
    let (now, offset) = s.now();
    let when = row_time(r.last, now, offset);
    let renaming = s.aemorphs.renaming.as_deref() == Some(r.id.as_str());
    let menu_open = s.aemorphs.menu.as_ref().is_some_and(|m| m.id == r.id);
    let toggled = r.id.clone();
    let disclosure = k
        .interactive(
            row()
                .key("aemorph-disclosure")
                .role("button")
                .label(words::disclosure(open, &r.name))
                .help(words::disclosure(open, &r.name))
                .expanded(open)
                .size(INDENT, ROW)
                .center()
                .radius(theme::BADGE_RADIUS)
                .child(chevron(k, open))
                .on_press_tx(move |s: &mut State, tx| s.toggle_aemorph(&toggled, tx)),
        )
        // A pointer control: the arrows open and close an aemorph from its row.
        .focusable(false);
    let name: El = if renaming {
        rename_field(s, k).grow(1.0).shrink()
    } else {
        text(r.name.clone())
            .font(if r.selected { k.ty.ui_medium } else { k.ty.ui })
            .color(k.c.text_base)
            .truncate()
            .grow(1.0)
            .shrink()
            .a11y_hidden()
    };
    let face = row()
        .w_full()
        .h(ROW)
        .pl(2.0)
        .pr(theme::S1)
        .gap(theme::S2)
        .center_y()
        .child(
            rune::icon(&AEMORPH, 14.0)
                .color(k.c.text_muted)
                .a11y_hidden(),
        )
        .child(name)
        .child(under_tools(
            text(when.clone())
                .font(theme::mono_small())
                .color(k.c.text_muted)
                .a11y_hidden(),
            menu_open,
        ))
        // The place of a chat row's state mark: the times of both kinds of row line up. With the
        // keeper, the mark of an aemorph that updates sits there, and the label says it.
        .child(under_tools(updating_mark(s, r, k), menu_open));
    let mut label = format!("{}, aemorph", r.name);
    if !when.is_empty() {
        label.push_str(&format!(", {when}"));
    }
    if s.lobby.serves_keeper() && r.updating {
        label.push_str(&format!(", {}", UPDATING_MARK.to_lowercase()));
    }
    let opened = r.id.clone();
    let mut option = k
        .interactive(
            face.key("aemorph-row")
                .role("option")
                .label(label)
                .help(words::row_help(&r.name))
                .expanded(open)
                .focusable(!renaming)
                .radius(theme::BADGE_RADIUS)
                .on_press_tx(move |s: &mut State, tx| s.open_aemorph(&opened, tx)),
        )
        // The face is the nearest hover group of the time and the mark: with the keyboard focus
        // in it, they give way to the presses as under the pointer.
        .hover_group_focus()
        .focus_selected(r.selected)
        .grow(1.0)
        .shrink();
    let mut bar = el().w(3.0).h(16.0).radius(1.5).a11y_hidden();
    if r.selected {
        option = option.fill(t.accent.alpha(0.10));
        bar = bar.fill(t.accent);
    }
    let made = r.id.clone();
    let new = IconButton::new(&PLUS)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(words::new_chat(&r.name))
        .help(words::new_chat_help(&r.name))
        .disabled(r.archived)
        .on_press_tx(move |s: &mut State, tx| s.new_aemorph_chat(&made, tx))
        .build(k)
        .key("aemorph-new-chat")
        .focusable(false);
    let more = menu(s, &r.id, MenuPlace::Row(None), "aemorph-row-more", k, layer);
    let tools = row().gap(2.0).center_y().child(new).child(more);
    // Out of the row's flow, at its end, over the time: they show while the row is hovered (the
    // pointer, or the keyboard focus in it), and always while the row's menu is open.
    let tools = row()
        .pin(None, Some(0.0), Some(0.0), Some(0.0))
        .center_y()
        .child(if menu_open {
            tools
        } else {
            tools.group_opacity(0.0, 1.0)
        });
    let (id, keyed, secondary) = (r.id.clone(), r.id.clone(), r.id.clone());
    let chats = r.chats.len();
    row()
        .key(format!("aemorph-{id}-row"))
        .w_full()
        .center_y()
        .hover_group_focus()
        .child(bar)
        .child(disclosure)
        .child(option)
        .child(tools)
        .on_key(move |s: &mut State, ev, tx| match ev.key {
            Key::Right => s.aemorph_right(&keyed, chats, tx),
            Key::Left => s.aemorph_left(&keyed, tx),
            _ => false,
        })
        .on_secondary_press(move |s: &mut State, at, _| {
            s.toggle_aemorph_menu(&secondary, MenuPlace::Row(Some(at)))
        })
}

/// A part at the end of an aemorph's row that New chat and More cover: the time and the mark's
/// place. It gives way while the row is hovered, as the mark of a chat row gives way to its More,
/// and while the row's menu is open (`menu_open`), when the two presses show at rest.
fn under_tools(part: El, menu_open: bool) -> El {
    let rest = if menu_open { 0.0 } else { 1.0 };
    part.group_opacity(rest, 0.0)
}

/// The 12 point place at the end of an aemorph's row: empty, or with the keeper the spinner of an
/// aemorph that updates, with its words as its tooltip.
fn updating_mark(s: &State, r: &AemorphRow, k: &Kit) -> El {
    if !(s.lobby.serves_keeper() && r.updating) {
        return el().size(12.0, 12.0).a11y_hidden();
    }
    row()
        .key("aemorph-updating")
        .size(12.0, 12.0)
        .center()
        .help(UPDATING_HELP)
        .child(Spinner::new().size(10.0).build(k).a11y_hidden())
}

/// A chat of an aemorph as a row that names its aemorph: a search result, or an archived chat.
/// The title over the aemorph's name, the time and the one state mark; a press opens the chat;
/// its More press opens the chat's menu.
fn found(s: &State, f: &FoundChat, k: &Kit, layer: &mut Vec<El>) -> El {
    let (now, offset) = s.now();
    let r = &f.row;
    let when = row_time(r.last, now, offset);
    let slug = format!("aemorph-found-{}", r.key.thread);
    let menu_open = s.chat.threads.menu.as_ref().is_some_and(|m| m.key == r.key);
    let shown = r.open || menu_open;
    let state_mark = mark(r.mark, &slug, k);
    let state_mark = if shown {
        state_mark
    } else {
        state_mark.group_opacity(1.0, 0.0)
    };
    let lines = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(1.0)
        .child(
            text(r.title.clone())
                .font(if r.open { k.ty.ui_medium } else { k.ty.ui })
                .color(k.c.text_base)
                .truncate()
                .a11y_hidden(),
        )
        .child(
            row()
                .w_full()
                .gap(theme::S1)
                .center_y()
                .child(
                    rune::icon(&AEMORPH, 11.0)
                        .color(k.c.text_muted)
                        .a11y_hidden(),
                )
                .child(
                    text(words::in_aemorph(&f.name))
                        .key("aemorph-found-name")
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_muted)
                        .truncate()
                        .shrink()
                        .a11y_hidden(),
                ),
        );
    let face = row()
        .w_full()
        .h(FOUND_ROW)
        .pl(12.0)
        .pr(theme::S1)
        .gap(theme::S2)
        .center_y()
        .child(lines)
        .child(
            text(when.clone())
                .font(theme::mono_small())
                .color(k.c.text_muted)
                .a11y_hidden(),
        )
        .child(state_mark);
    let mut label = format!("{}, {}", r.title, words::in_aemorph(&f.name));
    if !when.is_empty() {
        label.push_str(&format!(", {when}"));
    }
    if let Some(m) = r.mark {
        label.push_str(&format!(", {}", m.words()));
    }
    let opened = r.key.clone();
    let t = theme::tokens(k.dark);
    let mut option = k
        .interactive(
            face.key("aemorph-found")
                .role("option")
                .label(label)
                .radius(theme::BADGE_RADIUS)
                .on_press_tx(move |s: &mut State, tx| s.open_thread(&opened, tx)),
        )
        .focus_selected(r.open)
        .grow(1.0)
        .shrink();
    let mut bar = el().w(3.0).h(16.0).radius(1.5).a11y_hidden();
    if r.open {
        option = option.fill(t.accent.alpha(0.10));
        bar = bar.fill(t.accent);
    }
    let more = chat_menu(
        s,
        &r.key,
        MenuPlace::Row(None),
        "aemorph-found-more",
        k,
        layer,
    );
    let more = if shown {
        more
    } else {
        row()
            .pin(None, Some(0.0), Some(0.0), Some(0.0))
            .center_y()
            .child(more.group_opacity(0.0, 1.0))
    };
    row()
        .key(slug)
        .w_full()
        .center_y()
        .hover_group_focus()
        .child(bar)
        .child(option)
        .child(more)
}

/// An aemorph's menu under its press: Rename, Pin or Unpin, Archive (Unarchive for an archived
/// one), and with `aemorph_steer` Steer…, on its row and in the title bar of its page.
pub fn menu(s: &State, id: &str, place: MenuPlace, key: &str, k: &Kit, layer: &mut Vec<El>) -> El {
    let items = s.lobby.aemorph_items(id);
    let name = s.lobby.aemorph_name(id);
    let open = s.aemorphs.menu.as_ref().filter(|m| {
        m.id == id && matches!(place, MenuPlace::Row(_)) == matches!(m.place, MenuPlace::Row(_))
    });
    let row_menu = matches!(place, MenuPlace::Row(_));
    let pressed = if row_menu {
        MenuPlace::Row(None)
    } else {
        MenuPlace::Header
    };
    let toggled = id.to_string();
    let button = IconButton::new(&MORE)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(if row_menu {
            format!("More for {name}")
        } else {
            MENU.to_string()
        })
        .help(if s.lobby.steer_offered(id) {
            MENU_STEER_HELP
        } else {
            MENU_HELP
        })
        .disabled(items.is_empty())
        .on_press(move |s: &mut State| s.toggle_aemorph_menu(&toggled, pressed))
        .build(k)
        .key(key.to_string());
    let button = if row_menu {
        button.focusable(false)
    } else {
        button
    };
    let menu_key = format!("{key}-items-{id}");
    let at = open.and_then(|m| match m.place {
        MenuPlace::Row(at) => at,
        MenuPlace::Header => None,
    });
    let mut menu = match at {
        Some(point) => context_menu(menu_key, button, Some(point)),
        None => Menu::new(menu_key).trigger(button).open(open.is_some()),
    };
    menu = menu.on_close(|s: &mut State| s.close_aemorph_menu());
    let pending = s.lobby.is_aemorph_pending(id);
    for item in items {
        let id = id.to_string();
        menu = menu.item(
            MenuItem::new(item.label())
                .disabled(pending)
                .on_select_tx(move |s: &mut State, tx| s.aemorph_item(&id, item, tx)),
        );
    }
    // With `aemorph_steer`: Steer… opens the page with the field of Steer open.
    if s.lobby.steer_offered(id) {
        let id = id.to_string();
        menu = menu.item(
            MenuItem::new(STEER_ITEM)
                .on_select_tx(move |s: &mut State, tx| s.steer_from_menu(&id, tx)),
        );
    }
    menu.build(k, layer)
}

/// The name as a field in its row: the name selected, Return renames, Escape keeps it.
fn rename_field(s: &State, k: &Kit) -> El {
    text_input(&s.aemorphs.rename, k.ty.ui)
        .single_line()
        .key("aemorph-rename")
        .label(RENAME_LABEL)
        .focus_selected(true)
        .on_edit(|s: &mut State| &mut s.aemorphs.rename)
        .on_submit(|s: &mut State, tx| s.commit_aemorph_rename(tx))
        .on_input_key(|s: &mut State, ev, _| {
            if ev.key == Key::Escape {
                s.cancel_aemorph_rename();
                return true;
            }
            false
        })
        .px(theme::S1)
        .py(2.0)
        .radius(theme::BADGE_RADIUS)
        .fill(theme::tokens(k.dark).raised)
        .border(1.0, theme::tokens(k.dark).hair)
        .color(k.c.text_base)
        .caret(k.c.text_base, k.selection())
}

/// Pushes the notice "Aemorph archived" with Undo while the library keeps an archived aemorph to
/// undo: under the toolbar at the right, below the notices of a session and of a chat when they
/// show.
pub fn notice(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let Some(id) = s.lobby.archived_aemorph() else {
        return;
    };
    let above = [
        s.lobby.archived_notice().is_some(),
        s.lobby.archived_thread().is_some(),
    ];
    let below = NOTICE_STEP * above.iter().filter(|shown| **shown).count() as f32;
    let toast = Toast::new("aemorph-notice", AEMORPH_ARCHIVED)
        .description(s.lobby.aemorph_name(id))
        .action(k, UNDO, true, |s: &mut State, tx| {
            s.undo_aemorph_archive(tx)
        })
        .on_close(|s: &mut State| s.dismiss_aemorph_archived())
        .build(k);
    layer.push(
        col()
            .key("aemorph-notice-region")
            .role("region")
            .label(AEMORPH_ARCHIVED)
            .pin(None, Some(NOTICE_TOP + below), Some(NOTICE_RIGHT), None)
            .child(toast),
    );
}
