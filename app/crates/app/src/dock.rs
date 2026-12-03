//! The Dock badge (`Attention.swift`): the count of open questions on the attached session as
//! the Dock tile's badge label, empty when there are none or nothing is attached. The count is
//! `attention::badge`. AppKit's calls here are safe in `objc2-app-kit` 0.3.2 and need the main
//! thread, which `MainThreadMarker` proves; a bare binary and every scene never call them.

use crate::state::State;
use objc2_app_kit::NSApplication;
use objc2_foundation::{MainThreadMarker, NSString};

/// Sets the Dock tile's badge label; an empty label clears it. False off the main thread, where
/// nothing is set.
pub fn set_badge(label: &str) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let tile = NSApplication::sharedApplication(mtm).dockTile();
    let text = (!label.is_empty()).then(|| NSString::from_str(label));
    tile.setBadgeLabel(text.as_deref());
    true
}

impl State {
    /// After an apply: the badge follows the open questions, set again only when its label
    /// changes, and only inside the bundle.
    pub(crate) fn sync_dock(&mut self) {
        if self.scene || !rune_notify::available() {
            return;
        }
        let label = crate::attention::badge(self.session.snapshot(), self.session.phase());
        if self.dock_badge.as_deref() == Some(label.as_str()) {
            return;
        }
        if set_badge(&label) {
            self.dock_badge = Some(label);
        }
    }
}

#[cfg(test)]
#[path = "dock_tests.rs"]
mod tests;
