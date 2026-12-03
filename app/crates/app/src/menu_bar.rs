//! The menu-bar extra (`MenuBar.swift`): one status item whose title is the tick and the counted
//! spend while attached (the phase otherwise), with a menu of the session's title (where the
//! lobby lists `meta`), the status words, the open questions' count, Open and Quit with the
//! app's name. `face` is a pure function of the
//! state; `MenuBar` shows it through AppKit and is set again after each apply, only when the face
//! changed. Rune has no status item on macOS, so this module holds the app's one AppKit class
//! (the menu's target) and every `unsafe` of it. It runs on the main thread only (a
//! `MainThreadMarker` proves it) and only inside the bundle: a bare binary and every scene make
//! none.

use crate::state::State;
use console::record::readouts::counted_spend;
use console::record::usd;
use console::status::Status;
use console::{Phase, Snapshot};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength};
use objc2_foundation::{MainThreadMarker, NSString};
use rune::AppHandle;

/// What the status item shows: its title and the menu's information lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BarFace {
    pub title: String,
    pub lines: Vec<String>,
}

/// The console's phase in short words (`PhaseText.short`).
pub fn phase_words(phase: &Phase) -> String {
    match phase {
        Phase::Connecting { attempt: 0, .. } => "attaching".to_string(),
        Phase::Connecting { attempt, .. } | Phase::Reconnecting { attempt, .. } => {
            format!("reconnecting ({attempt})")
        }
        Phase::Attached { .. } => "attached".to_string(),
        Phase::NoBrain { .. } | Phase::Ended { .. } => "no brain live".to_string(),
    }
}

/// The face for a snapshot under a phase: `Tick 4 · $1.60` (the counted spend) while attached,
/// `Protean: <phase>` otherwise; then the status words and, when any wait, the open questions.
pub fn face(snapshot: Option<&Snapshot>, phase: &Phase) -> BarFace {
    let attached = matches!(phase, Phase::Attached { .. });
    let title = match snapshot.filter(|_| attached) {
        Some(s) => format!("Tick {} · {}", s.tick, usd(counted_spend(s))),
        None => format!("Protean: {}", phase_words(phase)),
    };
    let status = Status::of_snapshot(snapshot, phase);
    let mut lines = vec![format!("{} · {}", status.label, status.explanation)];
    let open = snapshot.map_or(0, |s| {
        s.questions.iter().filter(|q| q.status == "open").count()
    });
    if open > 0 {
        lines.push(format!("{open} open question(s)"));
    }
    BarFace { title, lines }
}

/// What the menu's two actions do: called on the main thread by AppKit.
struct Actions {
    open: Box<dyn Fn()>,
    quit: Box<dyn Fn()>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this class does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ProteanRuneStatusTarget"]
    #[ivars = Actions]
    struct Target;

    impl Target {
        // SAFETY: the signature is a menu action's: one object argument, no return value.
        #[unsafe(method(openWindow:))]
        fn open_window(&self, _sender: Option<&AnyObject>) {
            (self.ivars().open)();
        }

        // SAFETY: the signature is a menu action's: one object argument, no return value.
        #[unsafe(method(quitApp:))]
        fn quit_app(&self, _sender: Option<&AnyObject>) {
            (self.ivars().quit)();
        }
    }
);

impl Target {
    fn new(mtm: MainThreadMarker, actions: Actions) -> Retained<Target> {
        let this = Self::alloc(mtm).set_ivars(actions);
        // SAFETY: NSObject's `init` takes no argument and returns the object it was given.
        unsafe { msg_send![super(this), init] }
    }
}

/// The status item, its menu and the menu's target, kept for the app's life.
pub struct MenuBar {
    item: Retained<NSStatusItem>,
    menu: Retained<NSMenu>,
    target: Retained<Target>,
    shown: Option<BarFace>,
}

impl MenuBar {
    /// The status item in the system's status bar; `None` off the main thread.
    pub fn new(handle: AppHandle<State>) -> Option<MenuBar> {
        let mtm = MainThreadMarker::new()?;
        let (show, quit) = (handle.clone(), handle);
        let target = Target::new(
            mtm,
            Actions {
                open: Box::new(move || {
                    show.open();
                    rune_notify::bring_to_front();
                }),
                quit: Box::new(move || quit.quit()),
            },
        );
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        item.setMenu(Some(&menu));
        Some(MenuBar {
            item,
            menu,
            target,
            shown: None,
        })
    }

    /// Shows `face`: the title, then the menu built again. Nothing when it is already shown.
    pub fn show(&mut self, face: &BarFace) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        if self.shown.as_ref() == Some(face) {
            return;
        }
        if let Some(button) = self.item.button(mtm) {
            button.setTitle(&NSString::from_str(&face.title));
        }
        self.menu.removeAllItems();
        for line in &face.lines {
            let item = NSMenuItem::new(mtm);
            item.setTitle(&NSString::from_str(line));
            item.setEnabled(false);
            self.menu.addItem(&item);
        }
        self.menu.addItem(&NSMenuItem::separatorItem(mtm));
        self.menu.addItem(&self.action(
            mtm,
            &format!("Open {}", crate::title()),
            sel!(openWindow:),
        ));
        self.menu.addItem(&NSMenuItem::separatorItem(mtm));
        self.menu
            .addItem(&self.action(mtm, &format!("Quit {}", crate::title()), sel!(quitApp:)));
        self.shown = Some(face.clone());
    }

    /// An enabled item whose press calls `action` on the target.
    fn action(
        &self,
        mtm: MainThreadMarker,
        title: &str,
        action: objc2::runtime::Sel,
    ) -> Retained<NSMenuItem> {
        let item = NSMenuItem::new(mtm);
        item.setTitle(&NSString::from_str(title));
        let target: &AnyObject = &self.target;
        // SAFETY: `action` is one of the target's two methods, and the target lives as long as
        // the menu bar that owns both it and the menu (AppKit keeps the target unretained).
        unsafe {
            item.setAction(Some(action));
            item.setTarget(Some(target));
        }
        item.setEnabled(true);
        item
    }
}

impl State {
    /// Makes the status item once the app runs: only inside the bundle, never in a scene.
    pub fn start_menu_bar(&mut self, handle: AppHandle<State>) {
        if self.scene || !rune_notify::available() || self.menu_bar.is_some() {
            return;
        }
        self.menu_bar = MenuBar::new(handle);
        self.sync_menu_bar();
    }

    /// After an apply: the status item shows the latest face.
    pub(crate) fn sync_menu_bar(&mut self) {
        let face = self.bar_face();
        if let Some(bar) = &mut self.menu_bar {
            bar.show(&face);
        }
    }

    /// The face of the state: with the lobby's `meta`, the session's title by the lobby's rule
    /// is the menu's first line.
    pub fn bar_face(&self) -> BarFace {
        let mut bar = face(self.session.snapshot(), self.session.phase());
        let titled = self.session.snapshot().filter(|_| self.lobby.serves_meta());
        if let Some(snapshot) = titled {
            let seed = crate::route::thought_of(snapshot);
            bar.lines
                .insert(0, self.lobby.title_for(&snapshot.task, &seed));
        }
        bar
    }
}

#[cfg(test)]
#[path = "menu_bar_tests.rs"]
mod tests;
