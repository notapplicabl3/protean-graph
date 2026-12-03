//! The Chat page of Chat mode: one chat of the lobby's chat home at the reading width, centred,
//! under a toolbar with the chat's title (a press never renames) and its menu (Rename, Pin,
//! Archive). The turns, the composer with its attach press and chips, and the spend line are the
//! Chat tab's (`panel/chat.rs`). No session control shows: no Mode, ticks, Spend, Stop, Land,
//! Think press or session panel. With a lobby that lists `chat_about`, a chat that is not a draft
//! has a press in the toolbar that opens its question chats beside the column
//! (`views/chat_about.rs`). A new chat is a draft: its one line and the composer, no menu. A
//! lobby that does not serve chats gets two sentences and no composer (rule 9). With a lobby that
//! lists `aemorphs`, the page can show a chat of an aemorph, whose title bar names its aemorph,
//! a new chat of an aemorph with the aemorph's name over its composer, or the page of an aemorph
//! (`views/aemorph_page.rs`). The page and its states are the library's (`Lobby::home_page`).

use super::panel::chat;
use super::panel::threads::menu;
use super::{aemorph_page, chat_about, quiet};
use crate::state::{MenuPlace, State};
use crate::theme;
use console::lobby::HomePage;
use console::record::modes::{NO_LOBBY, TITLE_HELP, UNSERVED, label};
use console::record::threads::LOADING;
use rune::{El, col, row, text};
use rune_kit::Kit;
use rune_kit::shell::Toolbar;

/// The page in the main pane, `pane` points wide: with the side panel of question chats beside
/// the column while it is open.
pub fn page(s: &State, pane: f32, k: &Kit, layer: &mut Vec<El>) -> El {
    match s.lobby.home_page() {
        HomePage::NoLobby => message(k, "chat-page-no-lobby", NO_LOBBY),
        HomePage::Unserved => message(k, "chat-page-unserved", UNSERVED),
        HomePage::Loading => message(k, "chat-page-loading", LOADING),
        HomePage::Aemorph(id) => aemorph_page::page(s, &id, k),
        HomePage::Draft(key) | HomePage::Conversation(key) => {
            let above = aemorph_page::draft_name(s, &key, k);
            let column = chat::page(s, &key, above, k, layer);
            match s.about_shown() {
                Some(_) => chat_about::beside(s, &key, column, pane, k, layer),
                None => column,
            }
        }
    }
}

/// The page's words in the middle of the pane, at the reading width.
fn message(k: &Kit, key: &str, words: &str) -> El {
    col()
        .key("chat-page")
        .w_full()
        .h_full()
        .center()
        .padding(theme::S4)
        .child(
            quiet(k, key, words)
                .role("status")
                .max_w(theme::READING_WIDTH / 1.5),
        )
}

/// The toolbar: the chat's title at its leading end, which takes no press, and at its trailing end
/// the press of the question chats, where the chat can have them, and the chat's menu. A draft
/// has the title "New chat" in the supporting ink, no press and no menu yet.
pub fn toolbar(s: &State, k: &Kit, layer: &mut Vec<El>) -> Toolbar {
    let page = s.lobby.home_page();
    if let HomePage::Aemorph(id) = &page {
        return aemorph_page::toolbar(s, id, k, layer);
    }
    let Some(key) = page.key() else {
        return Toolbar::new().title(label(console::modes::AppMode::Chat));
    };
    let draft = matches!(page, HomePage::Draft(_));
    let title = text(s.route.title(s))
        .key("chat-page-title")
        .role("heading")
        .font(k.ty.ui_medium)
        .color(if draft { k.c.text_muted } else { k.c.text_base })
        .truncate()
        .help(TITLE_HELP);
    let toolbar = Toolbar::new().leading(aemorph_page::crumb(s, key, title, k));
    if draft {
        return toolbar;
    }
    let menu = menu(s, key, MenuPlace::Header, "chat-page-menu", k, layer);
    let trailing = row()
        .key("chat-page-tools")
        .gap(theme::S1)
        .center_y()
        .children(chat_about::press(s, k))
        .child(menu);
    toolbar.trailing(trailing)
}
