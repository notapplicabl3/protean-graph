//! The sidebar of Chat mode: the mode switch at its head, New chat, the search field in Search's
//! place, the heading "Chats" with its count, then the chats of the chat home: a Pinned group, the
//! group of the aemorphs with their chats when the lobby lists `aemorphs` (`views/aemorphs.rs`),
//! the others by their last activity, newest first, and an Archived row at the foot that shows the
//! archived chats and aemorphs under it. The rows, their state marks, their menus and Rename in place are the
//! Chat tab's (`panel/threads.rs`): one component, two places. The foot is Build's. No second
//! level and no tab strip. The list and its filter are the library's (`Lobby::thread_list`,
//! `ThreadList::filtered`); every press goes through the state.

use super::panel::threads::{archived_row, group, thread_row};
use super::{PLUS, modes, quiet};
use crate::route::Route;
use crate::state::State;
use crate::theme;
use console::chat_key::ChatHome;
use console::lobby::HomePage;
use console::modes::AppMode;
use console::record::modes::{
    LIST, NEW_CHAT_HELP, NEW_CHAT_OFF, NO_CHATS, NO_MATCH, SEARCH, SEARCH_HELP,
};
use console::record::threads::{ARCHIVED_CHATS, LOADING, NEW_CHAT, PINNED, RECENT};
use rune::{El, Key, col};
use rune_kit::shell::SidebarRow;
use rune_kit::{Kit, TextInput};

/// The sidebar's header and its list, in Chat mode; the caller adds the foot.
pub fn sidebar(s: &State, k: &Kit, layer: &mut Vec<El>) -> rune_kit::shell::Sidebar {
    let nav = theme::nav(k);
    let page = s.lobby.home_page();
    let served = !matches!(page, HomePage::NoLobby | HomePage::Unserved);
    // New chat shows selected while the page shows a new chat of the chat home (frame D).
    let drafting =
        s.route == Route::Chat && matches!(&page, HomePage::Draft(k) if k.home == ChatHome::Home);
    let new = SidebarRow::new(NEW_CHAT)
        .icon(&PLUS)
        .detail("⌘N")
        .height(super::sidebar::ROW)
        .selected(drafting)
        .on_select(|s: &mut State, tx| s.new_home_chat(tx))
        .build(&nav)
        .key("chat-home-new")
        .help(if served { NEW_CHAT_HELP } else { NEW_CHAT_OFF });
    let search = TextInput::new(&s.modes.search)
        .leading_icon(k.glyph.search)
        .placeholder(SEARCH)
        .label(SEARCH)
        .clear_button()
        .width(None)
        .on_edit(|s: &mut State| &mut s.modes.search)
        .on_key(|s: &mut State, ev, _| {
            if ev.key == Key::Escape && !s.modes.search.text.is_empty() {
                s.modes.search = rune::TextEdit::new("");
                return true;
            }
            false
        })
        .build(k)
        .key("chat-search")
        .help(SEARCH_HELP);
    let mut bar = super::sidebar::frame()
        .label(LIST)
        .header(modes::switch(s, k))
        .header(new)
        .header(col().w_full().pt(2.0).pb(4.0).child(search));
    let home = ChatHome::Home;
    let query = s.modes.search.text.clone();
    let list = s.lobby.thread_list(&home).filtered(&query);
    let shown = list.pinned.len() + list.recent.len();
    let aemorphs = s.lobby.aemorph_group(&query);
    bar = bar.child(modes::list_heading(AppMode::Chat, shown, k));
    let mut rows = col()
        .key("chat-home-list")
        .role("listbox")
        .label(LIST)
        .focus_group()
        .w_full()
        .gap(2.0);
    if matches!(page, HomePage::Loading) {
        rows = rows.child(quiet(k, "chat-home-loading", LOADING).px(theme::S2));
    } else if served && shown == 0 && !aemorphs.has_rows() {
        let words = if query.trim().is_empty() {
            NO_CHATS
        } else {
            NO_MATCH
        };
        rows = rows.child(quiet(k, "chat-home-empty", words).px(theme::S2));
    }
    if !list.pinned.is_empty() {
        rows = rows.child(group(PINNED, list.pinned.len(), k));
        for r in &list.pinned {
            rows = rows.child(thread_row(s, r, k, layer));
        }
    }
    // The aemorphs sit between Pinned and the loose chats (A1).
    if aemorphs.shows() {
        rows = rows.children(super::aemorphs::group(s, &aemorphs, k, layer));
    }
    let grouped = !list.pinned.is_empty() || aemorphs.shows();
    if grouped && !list.recent.is_empty() {
        rows = rows.child(group(RECENT, list.recent.len(), k));
    }
    for r in &list.recent {
        rows = rows.child(thread_row(s, r, k, layer));
    }
    if let Some(why) = &list.read_error {
        rows = rows.child(
            quiet(
                k,
                "chat-home-error",
                format!("The list could not be read: {why}"),
            )
            .px(theme::S2),
        );
    }
    bar = bar.child(rows);
    let archived = list.archived.len() + aemorphs.archived_count();
    if archived > 0 {
        bar = bar.child(
            col()
                .w_full()
                .pt(theme::S3)
                .child(archived_row(s, &home, archived, k)),
        );
        if s.chat.threads.archived_shown(&home) {
            let archived = col()
                .key("chat-home-archived-list")
                .role("listbox")
                .label(ARCHIVED_CHATS)
                .focus_group()
                .w_full()
                .gap(2.0)
                .children(super::aemorphs::archived(s, &aemorphs, k, layer))
                .children(list.archived.iter().map(|r| thread_row(s, r, k, layer)));
            bar = bar.child(archived);
        }
    }
    bar
}
