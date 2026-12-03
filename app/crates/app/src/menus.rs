//! The app menu's Settings… and the menu bar's File, Run and View items
//! (`ProteanApplication.swift`, `Viewer.swift`), as Rune's native `MenuItem`s. Each item calls
//! the same state method as its control on the page: Settings… as the sidebar's gear (B1),
//! New Session (New Chat in Chat mode) and Open Document… as the sidebar's rows, Build and Chat
//! as the switch's segments, Add a File… and Paste from Clipboard as
//! the attach menu of the page's composer, Rename Session…, Pin or Unpin Session and Archive or
//! Unarchive Session as the menu of the page's row in the sidebar, the Run presses through
//! `State::press`
//! (enabled exactly as the control is, and only on the attached session's own page), the View
//! items as the toolbar's toggles, More and ⇧⌘Y, Show Question Chats as the Chat page's press
//! (only with a lobby that lists `chat_about`), New Aemorph… as the press at the head of the
//! sidebar's Aemorphs group (only with a lobby that lists `aemorph_keeper`), and Help's Protean
//! Guide as the sidebar's book.
//!
//! `entries` is a pure function of the state. The app registers them at launch and sets them
//! again through `AppHandle::set_menu` only when their face (a title, enabled, checked) changes:
//! a new set drops a pick still on its way from the old one.

use crate::route::Route;
use crate::state::State;
use console::attach::Composer;
use console::lobby::MetaItem;
use console::modes::AppMode;
use console::record::panel::SidePanelTab;
use console::record::{about, modes};
use console::{Phase, Press};
use rune::{AppHandle, MenuItem, Shortcut, Tx};

/// One item of a menu.
#[derive(Clone)]
pub struct Item {
    pub id: &'static str,
    pub title: String,
    /// The top-level menu: `File`, `Run`, `View` or `Help`; `APP_MENU` is the app's own menu.
    pub menu: &'static str,
    /// The key equivalent, as Rune's accelerator text (`cmd+shift+g`).
    pub key: Option<&'static str>,
    pub enabled: bool,
    pub checked: bool,
    pub action: fn(&mut State, &mut Tx),
}

/// An item or a separator line in a menu.
#[derive(Clone)]
pub enum Entry {
    Item(Item),
    Separator(&'static str),
}

/// The app's own menu (after its About item), where Settings… goes.
pub const APP_MENU: &str = "App";

/// The View item of the Chat page's question chats, and its key (rule Q2): no other item or key
/// of the app or of Rune's menus uses ⌥⌘0.
pub const ABOUT_ITEM: &str = "view-question-chats";
pub const ABOUT_KEY: &str = "cmd+alt+0";

/// What the menu shows of one entry: a set is sent again only when this changes.
pub type Face = (&'static str, String, bool, bool);

/// The handle that sets the menus, and the face they show now.
pub struct MenuSync {
    handle: AppHandle<State>,
    shown: Vec<Face>,
}

impl MenuSync {
    pub fn new(handle: AppHandle<State>) -> MenuSync {
        MenuSync {
            handle,
            shown: Vec::new(),
        }
    }
}

fn item(
    menu: &'static str,
    id: &'static str,
    title: impl Into<String>,
    key: Option<&'static str>,
    enabled: bool,
    action: fn(&mut State, &mut Tx),
) -> Item {
    Item {
        id,
        title: title.into(),
        menu,
        key,
        enabled,
        checked: false,
        action,
    }
}

/// Whether the Run items may act: the route shows the attached session's own page.
pub fn on_live_page(s: &State) -> bool {
    s.route == Route::Live
        && matches!(s.session.phase(), Phase::Attached { .. })
        && s.session.snapshot().is_some()
}

/// Pause or Resume, as the toolbar shows it.
fn pause_or_resume(s: &State) -> Press {
    match s.session.snapshot() {
        Some(snapshot) if snapshot.paused => Press::Resume,
        _ => Press::Pause,
    }
}

/// A Run item's action: the press goes as its control's does, from the live page only.
fn run(s: &mut State, press: Press, tx: &mut Tx) {
    if on_live_page(s) {
        s.page.tool = None;
        s.press(press, tx);
    } else {
        s.toast(
            format!("{} not sent", crate::state::press_words(&press)),
            Some("the Run menu acts on the live session from its own page".to_string()),
            tx,
        );
    }
}

/// Whether the page's composer takes files now: the File menu's two attach items.
fn attach_on(s: &State) -> bool {
    s.page_composer()
        .is_some_and(|c| s.attach_shown(&c) && s.attach_refusal(&c).is_none())
}

/// An attach item's action: to the page's composer, as its attach menu does.
fn page_attach(s: &mut State, tx: &mut Tx, act: fn(&mut State, Composer, &mut Tx)) {
    match s.page_composer().filter(|c| s.attach_shown(c)) {
        Some(composer) => act(s, composer, tx),
        None => s.toast(
            "Files not attached".to_string(),
            Some("This page has no composer that takes files".to_string()),
            tx,
        ),
    }
}

/// The title, pin and archive items of the page's session, as its row's menu shows them; none
/// without the lobby's `meta`, off a session page, or while a change of it waits for its answer.
fn page_items(s: &State) -> Vec<MetaItem> {
    match s.page_task() {
        Some(task) if !s.lobby.is_meta_pending(&task) => s.lobby.meta_items(&task),
        _ => Vec::new(),
    }
}

/// A File item of the page's session: the item of `pair` that its row's menu shows goes as it
/// goes there. Rename shows the sidebar for its field.
fn page_meta(s: &mut State, tx: &mut Tx, pair: [MetaItem; 2]) {
    let item = s.page_task().and_then(|task| {
        s.lobby
            .meta_items(&task)
            .into_iter()
            .find(|i| pair.contains(i))
    });
    let (Some(task), Some(item)) = (s.page_task(), item) else {
        return s.toast(
            "Not changed".to_string(),
            Some("This page shows no session that the lobby can rename, pin or archive".into()),
            tx,
        );
    };
    if item == MetaItem::Rename && !s.sidebar.is_open() {
        s.sidebar.toggle();
    }
    s.meta_item(&task, item, tx);
}

/// The File item of `pair`: its title as the page's session needs it, on when it applies.
fn meta_entry(
    s: &State,
    id: &'static str,
    pair: [MetaItem; 2],
    action: fn(&mut State, &mut Tx),
) -> Entry {
    let items = page_items(s);
    let shown = items.iter().copied().find(|i| pair.contains(i));
    let title = shown.unwrap_or(pair[0]).menu_title();
    Entry::Item(item("File", id, title, None, shown.is_some(), action))
}

/// A View item of a mode: its name, its key, checked while it shows (rule 10).
fn mode_entry(
    s: &State,
    mode: AppMode,
    id: &'static str,
    key: &'static str,
    action: fn(&mut State, &mut Tx),
) -> Entry {
    let mut shown = item("View", id, modes::label(mode), Some(key), true, action);
    shown.checked = s.mode() == mode;
    Entry::Item(shown)
}

/// The View item of the question chats: only with a lobby that serves them, on where the Chat
/// page's chat can have them, and named by what it does now.
fn about_entry(s: &State) -> Option<Entry> {
    if !s.lobby.serves_about() {
        return None;
    }
    let chat = s.about_chat();
    let open = chat.as_ref().is_some_and(|c| s.chat.about.is_open(c));
    let title = about::menu_title(open);
    Some(Entry::Item(item(
        "View",
        ABOUT_ITEM,
        title,
        Some(ABOUT_KEY),
        chat.is_some(),
        |s, tx| {
            s.toggle_about(tx);
        },
    )))
}

/// The File item of New aemorph (leg C3): only with a lobby that serves the keeper.
pub const NEW_AEMORPH_ITEM: &str = "file-new-aemorph";

/// The File item New Aemorph…: only with a lobby that lists `aemorph_keeper`, on while it answers.
fn new_aemorph_entry(s: &State) -> Option<Entry> {
    if !s.lobby.serves_keeper() {
        return None;
    }
    let on = matches!(s.lobby.phase(), console::lobby::LobbyPhase::Attached);
    Some(Entry::Item(item(
        "File",
        NEW_AEMORPH_ITEM,
        console::record::aemorph::NEW_AEMORPH_MENU,
        None,
        on,
        |s, tx| s.open_new_aemorph(tx),
    )))
}

/// The items, menu by menu, in their order.
pub fn entries(s: &State) -> Vec<Entry> {
    let live = on_live_page(s);
    let run_on = |press: &Press| live && s.session.press_refusal(press).is_none();
    let pause = pause_or_resume(s);
    let page = s.page_task();
    let graph = page.as_ref().is_some_and(|t| s.page.graph_shown(t));
    let open_tab = page
        .as_ref()
        .and_then(|t| s.page.panel(t).open())
        .filter(|_| !graph);
    let show_hide =
        |shown: bool, what: &str| format!("{} {what}", if shown { "Hide" } else { "Show" });
    let tab = |tab: SidePanelTab,
               id: &'static str,
               key: &'static str,
               action: fn(&mut State, &mut Tx)| {
        Entry::Item(item(
            "View",
            id,
            show_hide(open_tab == Some(tab), tab.title()),
            Some(key),
            page.is_some(),
            action,
        ))
    };
    let mut session = item(
        "View",
        "view-session",
        "Show Session",
        Some("cmd+shift+r"),
        page.is_some(),
        |s, _| s.show_graph(false),
    );
    session.checked = page.is_some() && !graph;
    let mut graph_item = item(
        "View",
        "view-graph",
        "Show Graph",
        Some("cmd+shift+g"),
        page.is_some(),
        |s, _| s.show_graph(true),
    );
    graph_item.checked = graph;
    let mut entries = vec![
        Entry::Item(item(
            APP_MENU,
            "app-settings",
            "Settings…",
            Some("cmd+,"),
            true,
            |s, _| s.open_settings(),
        )),
        Entry::Item(item(
            "File",
            "file-new-session",
            match s.mode() {
                AppMode::Build => "New Session",
                AppMode::Chat => "New Chat",
            },
            Some("cmd+n"),
            true,
            |s, tx| s.new_item(tx),
        )),
        Entry::Item(item(
            "File",
            "file-open-document",
            "Open Document…",
            Some("cmd+o"),
            true,
            |s, tx| s.choose_document(tx),
        )),
        Entry::Item(item(
            "File",
            "file-add-file",
            "Add a File…",
            None,
            attach_on(s),
            |s, tx| page_attach(s, tx, State::add_file),
        )),
        Entry::Item(item(
            "File",
            "file-paste-files",
            "Paste from Clipboard",
            Some("cmd+shift+v"),
            attach_on(s),
            |s, tx| page_attach(s, tx, State::paste_files),
        )),
        Entry::Separator("File"),
        meta_entry(s, "file-rename-session", [MetaItem::Rename; 2], |s, tx| {
            page_meta(s, tx, [MetaItem::Rename; 2])
        }),
        meta_entry(
            s,
            "file-pin-session",
            [MetaItem::Pin, MetaItem::Unpin],
            |s, tx| page_meta(s, tx, [MetaItem::Pin, MetaItem::Unpin]),
        ),
        meta_entry(
            s,
            "file-archive-session",
            [MetaItem::Archive, MetaItem::Unarchive],
            |s, tx| page_meta(s, tx, [MetaItem::Archive, MetaItem::Unarchive]),
        ),
        Entry::Item(item(
            "Run",
            "run-pause-resume",
            crate::state::press_words(&pause),
            Some("cmd+shift+p"),
            run_on(&pause),
            |s, tx| {
                let press = pause_or_resume(s);
                run(s, press, tx)
            },
        )),
        Entry::Item(item(
            "Run",
            "run-approve",
            "Approve",
            Some("cmd+shift+a"),
            run_on(&Press::Approve),
            |s, tx| run(s, Press::Approve, tx),
        )),
        Entry::Separator("Run"),
        Entry::Item(item(
            "Run",
            "run-stop",
            "Stop…",
            None,
            run_on(&Press::Stop),
            |s, tx| run(s, Press::Stop, tx),
        )),
        Entry::Item(item(
            "Run",
            "run-close",
            "End session…",
            None,
            run_on(&Press::Close),
            |s, tx| run(s, Press::Close, tx),
        )),
        mode_entry(s, AppMode::Build, "view-mode-build", "cmd+1", |s, tx| {
            s.set_mode(AppMode::Build, tx)
        }),
        mode_entry(s, AppMode::Chat, "view-mode-chat", "cmd+2", |s, tx| {
            s.set_mode(AppMode::Chat, tx)
        }),
        Entry::Separator("View"),
        Entry::Item(item(
            "View",
            "view-sidebar",
            show_hide(s.sidebar.is_open(), "Sidebar"),
            Some("cmd+ctrl+s"),
            true,
            |s, _| s.sidebar.toggle(),
        )),
        Entry::Separator("View"),
        tab(
            SidePanelTab::Documents,
            "view-documents",
            "cmd+alt+1",
            |s, _| s.toggle_panel(SidePanelTab::Documents),
        ),
        tab(
            SidePanelTab::Context,
            "view-context",
            "cmd+alt+2",
            |s, _| s.toggle_panel(SidePanelTab::Context),
        ),
        tab(SidePanelTab::Chat, "view-chat", "cmd+alt+3", |s, _| {
            s.toggle_panel(SidePanelTab::Chat)
        }),
        Entry::Separator("View"),
        Entry::Item(session),
        Entry::Item(graph_item),
        Entry::Item(item(
            "View",
            "view-logs",
            show_hide(s.page.logs_open, "Logs"),
            Some("cmd+shift+y"),
            page.is_some(),
            |s, _| s.toggle_logs(),
        )),
        Entry::Item(item(
            "Help",
            "help-guide",
            "Protean Guide",
            None,
            true,
            |s, tx| s.open_guide(tx),
        )),
    ];
    // New aemorph sits after New Chat.
    if let Some(entry) = new_aemorph_entry(s) {
        let new = entries
            .iter()
            .position(|e| matches!(e, Entry::Item(i) if i.id == "file-new-session"));
        entries.insert(new.map_or(entries.len(), |at| at + 1), entry);
    }
    // The question chats' item sits after the session panel's tabs.
    if let Some(entry) = about_entry(s) {
        let tabs = entries
            .iter()
            .position(|e| matches!(e, Entry::Item(i) if i.id == "view-chat"));
        entries.insert(tabs.map_or(entries.len(), |at| at + 1), entry);
    }
    entries
}

/// The item keyed `id`, for a test or a script.
pub fn find(entries: &[Entry], id: &str) -> Option<Item> {
    entries.iter().find_map(|e| match e {
        Entry::Item(item) if item.id == id => Some(item.clone()),
        _ => None,
    })
}

/// What the menus show, for the change check.
pub fn face(entries: &[Entry]) -> Vec<Face> {
    entries
        .iter()
        .map(|e| match e {
            Entry::Item(i) => (i.id, i.title.clone(), i.enabled, i.checked),
            Entry::Separator(menu) => (*menu, String::new(), false, false),
        })
        .collect()
}

/// The entries as Rune's native items.
pub fn native(entries: &[Entry]) -> Vec<MenuItem<State>> {
    entries
        .iter()
        .map(|e| match e {
            Entry::Separator(menu) => MenuItem::separator().menu(*menu),
            Entry::Item(i) => {
                let mut native = MenuItem::new(i.title.clone(), i.action)
                    .id(i.id)
                    .enabled(i.enabled)
                    .checked(i.checked);
                // A new item is in the app's menu until `menu` names another.
                if i.menu != APP_MENU {
                    native = native.menu(i.menu);
                }
                if let Some(shortcut) = i.key.and_then(|k| k.parse::<Shortcut>().ok()) {
                    native = native.key_equivalent(shortcut);
                }
                native
            }
        })
        .collect()
}

impl State {
    /// The handle that sets the menus, once the app runs.
    pub fn set_menu_handle(&mut self, sync: MenuSync) {
        self.menus = Some(sync);
        self.sync_menus();
    }

    /// Sets the menus again when what they show changed. Nothing without a handle (a test, a
    /// scene, before the window is ready).
    pub(crate) fn sync_menus(&mut self) {
        let Some(sync) = &self.menus else { return };
        let entries = entries(self);
        let face = face(&entries);
        if face == sync.shown {
            return;
        }
        let result = sync.handle.set_menu(native(&entries));
        if let Some(sync) = &mut self.menus
            && result.is_ok()
        {
            sync.shown = face;
        }
    }
}

#[cfg(test)]
#[path = "menus_tests.rs"]
mod tests;
