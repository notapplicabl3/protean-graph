//! The window's own keys, for the keys that no focused control took: ⇧⌘B shows and hides the
//! sidebar, ⌘1 selects Build and ⌘2 selects Chat, ⌘N opens Home with the composer focused in
//! Build and a new chat in Chat, ⌘, opens Settings, ⇧⌘Y shows and hides Logs on a session page,
//! ⌥⌘0 shows and hides the question chats on the Chat page (where its chat can have them), and
//! Escape closes the sidebar's Search panel, else the Chat tab's list of chats, else the open
//! popover, else the side panel.

use crate::route::Route;
use crate::state::State;
use console::modes::AppMode;
use rune::{Key, KeyEvent, Tx};
use rune_kit::shell;

/// The mode of ⌘1 or ⌘2 with no other modifier.
pub fn mode_key(ev: &KeyEvent) -> Option<AppMode> {
    let plain = !ev.mods.shift && !ev.mods.alt && !ev.mods.ctrl;
    match () {
        _ if plain && ev.is_command('1') => Some(AppMode::Build),
        _ if plain && ev.is_command('2') => Some(AppMode::Chat),
        _ => None,
    }
}

/// ⌥⌘0 with no other modifier: the question chats of the Chat page (rule Q2).
pub fn about_key(ev: &KeyEvent) -> bool {
    !ev.mods.shift && !ev.mods.ctrl && ev.mods.alt && ev.is_command('0')
}

pub fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if shell::is_sidebar_toggle(ev) {
        s.sidebar.toggle();
        return true;
    }
    if let Some(mode) = mode_key(ev) {
        s.set_mode(mode, tx);
        return true;
    }
    if ev.is_command('n') && !ev.mods.shift {
        s.new_item(tx);
        return true;
    }
    if ev.is_command(',') && !ev.mods.shift {
        s.open_settings();
        return true;
    }
    if about_key(ev) && s.toggle_about(tx) {
        return true;
    }
    if matches!(ev.key, Key::Escape) && s.close_shell_panels() {
        return true;
    }
    let page = !matches!(s.route, Route::Home | Route::Settings | Route::Chat);
    if page && ev.is_command('y') && ev.mods.shift {
        s.toggle_logs();
        return true;
    }
    if page && matches!(ev.key, Key::Escape) {
        if s.close_thread_list() {
            return true;
        }
        if s.page.tool.take().is_some() {
            return true;
        }
        return s.close_panel();
    }
    false
}
