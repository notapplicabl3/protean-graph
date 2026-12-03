//! The threads of the Chat tab:
//! a header row under the panel's tabs with the open thread's title and its chevron, New chat
//! and the chat menu; the list as a popover under the title (a Pinned group, the others by their
//! last activity, an Archived row at the foot); and the notice "Chat archived" with Undo. A press
//! on the title opens the list, and never renames: Rename is in the menus. Each row has the
//! title on one line, the time of its last activity and one state mark, each mark with its own
//! shape. The rows are one list: the arrows move, Return opens. The words and the rules are the
//! library's (`console::lobby::threads`, `console::record::threads`); every press goes through the
//! state. Only a lobby that lists `chat_threads` shows any of it. The Chat sidebar of Chat mode
//! (`views/chat_sidebar.rs`) draws the same row, groups, Archived row, menus and notice for the
//! chats of the chat home, and the side panel of question chats on the Chat page
//! (`views/chat_about.rs`) draws the same header and list for the question chats of one chat, its
//! keys under `about-`: one component, three places.

use super::super::sidebar_meta::ARCHIVE;
use super::super::{CHEVRON_DOWN, MORE, PLUS, quiet, seam};
use crate::state::{MenuPlace, State, place};
use crate::theme;
use console::chat_key::{ChatHome, ChatKey};
use console::lobby::ThreadRow;
use console::lobby::meta::UNDO;
use console::record::about;
use console::record::threads::{
    self as words, ARCHIVED, ARCHIVED_CHATS, CHAT_ARCHIVED, DRAFT_MENU_HELP, EMPTY, HIDE_ARCHIVED,
    HIDE_LIST, LIST, LOADING, MENU, MENU_HELP, MarkKind, NEW_CHAT, NEW_CHAT_HELP, PINNED, RECENT,
    RENAME_LABEL, ROW_MENU_HELP, SHOW_ARCHIVED, SHOW_LIST,
};
use rune::{El, Icon, Key, col, el, row, text, text_input};
use rune_kit::shell::TOOLBAR_HEIGHT;
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Menu, MenuItem,
    Placement, Spinner, Toast, context_menu, popover,
};

/// The element keys of the thread controls, each with a `\covers{control}{…}` home in the guide.
pub const CONTROLS: &[&str] = &[
    "chat-thread-title",
    "chat-new",
    "chat-thread-menu",
    "chat-thread-list",
    "chat-thread-row-more",
    "chat-threads-archived",
    "chat-thread-rename",
    "chat-thread-notice",
];

pub static CHEVRON_UP: Icon = Icon {
    name: "protean-chevron-up",
    view: 16.0,
    body: r#"<path d="M3.5 10L8 5.5L12.5 10" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// The error mark: a triangle with a bar and a point, a shape of its own beside the dot and the
/// spinner.
pub static TRIANGLE: Icon = Icon {
    name: "protean-triangle",
    view: 12.0,
    body: r#"<path d="M6 1.2L11 10.2H1Z" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round" fill="none"/><path d="M6 4.6V6.9M6 8.5V8.6" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/>"#,
};

/// The header's height, as frame A draws it.
const HEAD: f32 = 36.0;
/// The list's width, and its height before it scrolls.
const LIST_WIDTH: f32 = 300.0;
const LIST_HEIGHT: f32 = 380.0;
/// A row's height: 28 points, the research's better minimum (Decision 8).
const ROW: f32 = 28.0;
/// The notice sits under the toolbar, below the notice "Session archived" when that shows.
pub(crate) const NOTICE_TOP: f32 = TOOLBAR_HEIGHT + theme::S3;
pub(crate) const NOTICE_RIGHT: f32 = 32.0;
pub(crate) const NOTICE_STEP: f32 = 72.0;

/// The words of the header and the list that name whose threads they are: `(show the list, hide
/// it, the list's name, New chat's tooltip)`.
fn names(home: &ChatHome) -> [&'static str; 4] {
    match home {
        ChatHome::About(_) => [
            about::SHOW_LIST,
            about::HIDE_LIST,
            about::LIST,
            about::NEW_CHAT_HELP,
        ],
        _ => [SHOW_LIST, HIDE_LIST, LIST, NEW_CHAT_HELP],
    }
}

/// The header row: the open thread's title and its chevron, which open the list; New chat; the
/// chat menu. During Rename of the open thread with the list closed, the title is a field.
pub fn header(s: &State, home: &ChatHome, k: &Kit, layer: &mut Vec<El>) -> El {
    let open = s.lobby.open_key(home);
    let ui = &s.chat.threads;
    let (p, [show, hide, _, new_help]) = (place(home), names(home));
    let list_open = ui.list_shown(home);
    let title = s.lobby.thread_title(&open);
    let renaming = ui.renaming.as_ref() == Some(&open) && !list_open;
    let shown = if renaming {
        rename_field(s, p, k)
    } else {
        let draft = s.lobby.is_draft(&open);
        let face = row()
            .gap(2.0)
            .center_y()
            .max_w(240.0)
            .px(theme::S1)
            .py(2.0)
            .child(
                text(title.clone())
                    .font(k.ty.ui_medium)
                    .color(if draft { k.c.text_muted } else { k.c.text_base })
                    .truncate()
                    .shrink(),
            )
            .child(
                rune::icon(
                    if list_open {
                        &CHEVRON_UP
                    } else {
                        &CHEVRON_DOWN
                    },
                    10.0,
                )
                .color(k.c.text_muted)
                .a11y_hidden(),
            );
        let toggled = home.clone();
        let key = format!("{p}-thread-title");
        super::super::press_row(k, key, title.clone(), face, move |s, _| {
            s.toggle_list_of(&toggled)
        })
        .help(if list_open { hide } else { show })
        .expanded(list_open)
        .shrink()
    };
    let made = home.clone();
    let new = Button::new(NEW_CHAT)
        .icon(&PLUS)
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Small)
        .help(new_help)
        .disabled(s.lobby.threads_loading(home))
        .on_press_tx(move |s: &mut State, tx| s.new_chat_in(&made, tx))
        .build(k)
        .key(format!("{p}-new"));
    let head = row()
        .key(format!("{p}-threads-head"))
        .w_full()
        .h(HEAD)
        .px(theme::S2)
        .gap(theme::S1)
        .center_y()
        .child(shown)
        .child(el().grow(1.0).a11y_hidden())
        .child(new)
        .child(menu(
            s,
            &open,
            MenuPlace::Header,
            &format!("{p}-thread-menu"),
            k,
            layer,
        ));
    if list_open {
        list(s, home, k, layer);
    }
    col().w_full().child(head).child(seam(k))
}

/// A thread's menu under its press: Rename, Pin or Unpin, Archive (Unarchive for an archived
/// one), and for a chat of the chat home "Make an aemorph from this chat…" where the lobby takes
/// it. A draft has no menu yet: its press is off and says why.
pub(crate) fn menu(
    s: &State,
    key: &ChatKey,
    place: MenuPlace,
    id: &str,
    k: &Kit,
    layer: &mut Vec<El>,
) -> El {
    let items = s.lobby.thread_items(key);
    let title = s.lobby.thread_title(key);
    let open = s
        .chat
        .threads
        .menu
        .as_ref()
        .filter(|m| m.key == *key && same_place(m.place, place));
    let (toggled, row_menu) = (key.clone(), matches!(place, MenuPlace::Row(_)));
    let pressed = if row_menu {
        MenuPlace::Row(None)
    } else {
        MenuPlace::Header
    };
    let button = IconButton::new(&MORE)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(if row_menu {
            format!("More for {title}")
        } else {
            MENU.to_string()
        })
        .help(match (items.is_empty(), row_menu) {
            (true, _) => DRAFT_MENU_HELP,
            (false, true) => ROW_MENU_HELP,
            (false, false) => MENU_HELP,
        })
        .disabled(items.is_empty())
        .on_press(move |s: &mut State| s.toggle_thread_menu(&toggled, pressed))
        .build(k)
        .key(id.to_string());
    // A row's More is a pointer control: the list's arrows step the rows, and the Menu key or
    // Shift-F10 opens its menu.
    let button = if row_menu {
        button.focusable(false)
    } else {
        button
    };
    let menu_key = format!("{id}-items-{}", key.thread);
    let at = open.and_then(|m| match m.place {
        MenuPlace::Row(at) => at,
        MenuPlace::Header => None,
    });
    let mut menu = match at {
        Some(point) => context_menu(menu_key, button, Some(point)),
        None => Menu::new(menu_key).trigger(button).open(open.is_some()),
    };
    menu = menu.on_close(|s: &mut State| s.close_thread_menu());
    let pending = s.lobby.is_thread_pending(key);
    for item in items {
        let key = key.clone();
        menu = menu.item(
            MenuItem::new(item.label())
                .disabled(pending)
                .on_select_tx(move |s: &mut State, tx| s.thread_item(&key, item, tx)),
        );
    }
    // A chat of the chat home, with `aemorph_from`: the sheet of New aemorph from this chat (A8).
    if s.lobby.can_start_from(key) {
        let key = key.clone();
        menu = menu.item(
            MenuItem::new(console::record::aemorph::FROM_CHAT)
                .on_select_tx(move |s: &mut State, tx| s.start_aemorph_from(&key, tx)),
        );
    }
    menu.build(k, layer)
}

fn same_place(a: MenuPlace, b: MenuPlace) -> bool {
    matches!(
        (a, b),
        (MenuPlace::Header, MenuPlace::Header) | (MenuPlace::Row(_), MenuPlace::Row(_))
    )
}

/// The title as a field: the title selected, Return renames, Escape keeps it. `p`: the place of
/// its keys.
fn rename_field(s: &State, p: &str, k: &Kit) -> El {
    text_input(&s.chat.threads.rename, k.ty.ui_medium)
        .single_line()
        .key(format!("{p}-thread-rename"))
        .label(RENAME_LABEL)
        .focus_selected(true)
        .on_edit(|s: &mut State| &mut s.chat.threads.rename)
        .on_submit(|s: &mut State, tx| s.commit_thread_rename(tx))
        .on_input_key(|s: &mut State, ev, _| {
            if ev.key == Key::Escape {
                s.cancel_thread_rename();
                return true;
            }
            false
        })
        .w(240.0)
        .px(theme::S1)
        .py(2.0)
        .radius(theme::BADGE_RADIUS)
        .fill(theme::tokens(k.dark).raised)
        .border(1.0, theme::tokens(k.dark).hair)
        .color(k.c.text_base)
        .caret(k.c.text_base, k.selection())
}

/// Pushes the list into the layer: a popover under the title, closed by a press outside it.
fn list(s: &State, home: &ChatHome, k: &Kit, layer: &mut Vec<El>) {
    let threads = s.lobby.thread_list(home);
    let (p, [_, _, named, _]) = (place(home), names(home));
    let title = format!("{p}-thread-title");
    let mut body = col()
        .key(format!("{p}-thread-list"))
        .role("listbox")
        .label(named)
        .focus_group()
        .w_full()
        .gap(2.0);
    if threads.loading {
        body = body.child(
            quiet(k, &format!("{p}-threads-list-loading"), LOADING)
                .px(theme::S2)
                .py(theme::S1),
        );
    } else if threads.pinned.is_empty() && threads.recent.is_empty() {
        body = body.child(
            quiet(k, &format!("{p}-threads-empty"), EMPTY)
                .px(theme::S2)
                .py(theme::S1),
        );
    }
    let mut rows: Vec<El> = Vec::new();
    if !threads.pinned.is_empty() {
        rows.push(group(PINNED, threads.pinned.len(), k));
        for r in &threads.pinned {
            rows.push(thread_row(s, r, k, layer));
        }
        if !threads.recent.is_empty() {
            rows.push(group(RECENT, threads.recent.len(), k));
        }
    }
    for r in &threads.recent {
        rows.push(thread_row(s, r, k, layer));
    }
    body = body.children(rows);
    if let Some(why) = &threads.read_error {
        body = body.child(
            quiet(
                k,
                &format!("{p}-threads-error"),
                format!("The list could not be read: {why}"),
            )
            .px(theme::S2),
        );
    }
    let mut panel = col()
        .key(format!("{p}-threads-popover"))
        .role("dialog")
        .label(named)
        .focus_return(title.clone())
        .w(LIST_WIDTH)
        .max_h(LIST_HEIGHT)
        .padding(6.0)
        .gap(2.0)
        // The list holds the focus while it is open: the arrows move in it, and Escape or a
        // press outside it closes it.
        .modal(true, |s: &mut State| {
            s.close_thread_list();
        })
        .child(
            col()
                .w_full()
                .shrink()
                .min_h(0.0)
                .child(popover::fit_scroll(body)),
        );
    if !threads.archived.is_empty() {
        panel =
            panel
                .child(seam(k).my(4.0))
                .child(archived_row(s, home, threads.archived.len(), k));
        if s.chat.threads.archived_shown(home) {
            let archived = col()
                .key(format!("{p}-threads-archived-list"))
                .role("listbox")
                .label(ARCHIVED_CHATS)
                .focus_group()
                .w_full()
                .gap(2.0)
                .children(threads.archived.iter().map(|r| thread_row(s, r, k, layer)));
            panel = panel.child(archived);
        }
    }
    layer.push(popover::anchored(
        k,
        popover::raised(k, panel, theme::PANEL_RADIUS),
        &title,
        Placement::BottomStart,
        4.0,
    ));
}

/// A group's head in the list: the name in the micro-label, the count at the trailing end.
pub(crate) fn group(title: &str, count: usize, k: &Kit) -> El {
    group_with(title, count, k, |count| count)
}

/// [`group`], with the count's text passed through `f`: the head of the Aemorphs group lets its
/// count give way to its plus.
pub(crate) fn group_with(title: &str, count: usize, k: &Kit, f: impl FnOnce(El) -> El) -> El {
    row()
        .key(format!("chat-threads-group-{}", title.to_lowercase()))
        .role("heading")
        .label(title.to_string())
        .w_full()
        .px(theme::S2)
        .pt(theme::S1)
        .gap(theme::S2)
        .center_y()
        .child(
            text(title.to_uppercase())
                .font(theme::micro())
                .color(k.c.text_muted)
                .grow(1.0)
                .a11y_hidden(),
        )
        .child(f(text(count.to_string())
            .font(theme::mono_small())
            .color(k.c.text_muted)
            .a11y_hidden()))
}

/// The Archived row at the list's foot, with its count: the archived threads of `home` show
/// under it.
pub(crate) fn archived_row(s: &State, home: &ChatHome, count: usize, k: &Kit) -> El {
    let open = s.chat.threads.archived_shown(home);
    let face = row()
        .w_full()
        .h(ROW)
        .px(theme::S2)
        .gap(theme::S2)
        .center_y()
        .child(
            rune::icon(&ARCHIVE, 14.0)
                .color(k.c.text_muted)
                .a11y_hidden(),
        )
        .child(
            text(ARCHIVED)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .grow(1.0),
        )
        .child(
            text(count.to_string())
                .font(theme::mono_small())
                .color(k.c.text_muted),
        );
    let (key, about) = match home {
        ChatHome::Home | ChatHome::Aemorph(_) => ("chat-home-archived", false),
        ChatHome::Session(_) => ("chat-threads-archived", false),
        ChatHome::About(_) => ("about-threads-archived", true),
    };
    super::super::press_row(k, key, ARCHIVED, face, move |s, _| {
        if about {
            s.toggle_about_archived()
        } else {
            s.toggle_thread_archived()
        }
    })
    .help(if open { HIDE_ARCHIVED } else { SHOW_ARCHIVED })
    .expanded(open)
}

/// One row: the title on one line, the time of the last activity, one state mark; the open row
/// with its two cues, the accent's tint and a bar at its leading edge with the medium weight. A
/// press or Return opens it; its More press and a secondary press open its menu. Off the open
/// row, More keeps no room: it shows under the pointer in the mark's place.
pub(crate) fn thread_row(s: &State, r: &ThreadRow, k: &Kit, layer: &mut Vec<El>) -> El {
    let t = theme::tokens(k.dark);
    let (now, offset) = s.now();
    let p = place(&r.key.home);
    let slug = format!("{p}-thread-{}", r.key.thread);
    let renaming = s.chat.threads.renaming.as_ref() == Some(&r.key);
    let when = words::row_time(r.last, now, offset);
    // The More press shows on the open row and while its menu is open: then it has its own place
    // at the row's end. Else it shows only under the pointer, over the state mark, which gives
    // way to it: so the title keeps the row's whole width, less the time and the mark.
    let more_shown = r.open || s.chat.threads.menu.as_ref().is_some_and(|m| m.key == r.key);
    let state_mark = mark(r.mark, &slug, k);
    let state_mark = if more_shown {
        state_mark
    } else {
        state_mark.group_opacity(1.0, 0.0)
    };
    let title: El = if renaming {
        rename_field(s, p, k).grow(1.0).shrink()
    } else {
        text(r.title.clone())
            .font(if r.open { k.ty.ui_medium } else { k.ty.ui })
            .color(k.c.text_base)
            .truncate()
            .grow(1.0)
            .shrink()
            .a11y_hidden()
    };
    let face = row()
        .w_full()
        .h(ROW)
        .pl(12.0)
        .pr(theme::S1)
        .gap(theme::S2)
        .center_y()
        .child(title)
        .child(
            text(when.clone())
                .font(theme::mono_small())
                .color(k.c.text_muted)
                .a11y_hidden(),
        )
        .child(state_mark);
    let mut label = r.title.clone();
    if !when.is_empty() {
        label.push_str(&format!(", {when}"));
    }
    if let Some(m) = r.mark {
        label.push_str(&format!(", {}", m.words()));
    }
    let opened = r.key.clone();
    let mut option = k
        .interactive(
            face.key(format!("{slug}-row"))
                .role("option")
                .label(label)
                .focusable(!renaming)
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
    let secondary = r.key.clone();
    let more = menu(
        s,
        &r.key,
        MenuPlace::Row(None),
        &format!("{p}-thread-row-more"),
        k,
        layer,
    );
    let more = if more_shown {
        more
    } else {
        // Out of the row's flow, at its end, centred on the mark.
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
        .on_secondary_press(move |s: &mut State, at, _| {
            s.close_thread_menu();
            if !s.lobby.thread_items(&secondary).is_empty() {
                s.chat.threads.menu = Some(crate::state::ThreadMenu {
                    key: secondary.clone(),
                    place: MenuPlace::Row(Some(at)),
                });
            }
        })
}

/// One state mark at a row's trailing edge, each with its own shape, as text for assistive
/// technology: a spinner, a dot, a triangle; nothing when idle. `slug`: the row's key.
pub(crate) fn mark(kind: Option<MarkKind>, slug: &str, k: &Kit) -> El {
    let t = theme::tokens(k.dark);
    let shape = match kind {
        None => el().size(12.0, 12.0).a11y_hidden(),
        Some(MarkKind::Streaming) => Spinner::new().size(12.0).build(k),
        Some(MarkKind::Unread) => el().size(7.0, 7.0).radius(3.5).fill(t.accent),
        Some(MarkKind::Failed) => rune::icon(&TRIANGLE, 12.0).color(t.critical),
    };
    let slot = row().size(12.0, 12.0).center();
    match kind {
        None => slot.child(shape),
        Some(kind) => slot
            .key(format!("{slug}-mark"))
            .role("img")
            .label(kind.words())
            .help(kind.words())
            .child(shape.a11y_hidden()),
    }
}

/// Pushes the notice "Chat archived" with Undo while the library keeps an archived thread to
/// undo: the kit's toast under the toolbar at the right, below the notice "Session archived".
pub fn notice(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let Some(key) = s.lobby.archived_thread() else {
        return;
    };
    let below = if s.lobby.archived_notice().is_some() {
        NOTICE_STEP
    } else {
        0.0
    };
    let toast = Toast::new("chat-thread-notice", CHAT_ARCHIVED)
        .description(s.lobby.thread_title(key))
        .action(k, UNDO, true, |s: &mut State, tx| s.undo_thread_archive(tx))
        .on_close(|s: &mut State| s.dismiss_thread_archived())
        .build(k);
    layer.push(
        col()
            .key("chat-thread-notice-region")
            .role("region")
            .label(CHAT_ARCHIVED)
            .pin(None, Some(NOTICE_TOP + below), Some(NOTICE_RIGHT), None)
            .child(toast),
    );
}
