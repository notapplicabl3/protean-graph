//! The session page's side panel, ported from the Swift app's `SidePanelState.swift`: which tab
//! is open (Documents, Context or Chat; one at a time), Expand, the width the operator dragged it
//! to, where it sits against the column, and how a jump into the flow makes it give way. The
//! Chat tab's words are `record::chat`. Widths are in points. Presentation only.

use std::collections::HashMap;

use crate::record::current::RequestSelection;

/// The side panel's tabs, in the order the toolbar and the panel's head show them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SidePanelTab {
    Documents,
    Context,
    Chat,
}

impl SidePanelTab {
    pub const ALL: [SidePanelTab; 3] = [
        SidePanelTab::Documents,
        SidePanelTab::Context,
        SidePanelTab::Chat,
    ];

    /// The tab's name in the toolbar and in the panel's head.
    pub fn title(self) -> &'static str {
        match self {
            SidePanelTab::Documents => "Documents",
            SidePanelTab::Context => "Context",
            SidePanelTab::Chat => "Chat",
        }
    }
}

/// Where the open panel sits: beside the column, or over the flow at its trailing edge when the
/// pane is too narrow for both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    Beside,
    Overlay,
}

/// One session's side panel: the open tab (`None` while closed), Expand (the panel fills the pane
/// and the column is hidden), and its width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SidePanel {
    open: Option<SidePanelTab>,
    expanded: bool,
    width: f64,
}

impl Default for SidePanel {
    fn default() -> SidePanel {
        SidePanel {
            open: None,
            expanded: false,
            width: SidePanel::DEFAULT_WIDTH,
        }
    }
}

impl SidePanel {
    pub const DEFAULT_WIDTH: f64 = 420.0;
    /// The least width: the default, so a drag never makes it narrower than it opens.
    pub const MIN_WIDTH: f64 = 420.0;
    pub const MAX_WIDTH: f64 = 720.0;
    /// The least width the column keeps beside the panel.
    pub const COLUMN_MIN: f64 = 360.0;
    /// The pane width from which the panel sits beside the column; under it the panel is over
    /// the flow.
    pub const BESIDE_FROM: f64 = SidePanel::COLUMN_MIN + SidePanel::MIN_WIDTH;

    pub fn new(open: Option<SidePanelTab>, expanded: bool, width: f64) -> SidePanel {
        SidePanel {
            open,
            expanded: open.is_some() && expanded,
            width: SidePanel::clamp(width),
        }
    }

    pub fn open(&self) -> Option<SidePanelTab> {
        self.open
    }

    pub fn expanded(&self) -> bool {
        self.expanded
    }

    pub fn width(&self) -> f64 {
        self.width
    }

    /// A toolbar toggle: the open tab closes; another tab replaces the open one; a closed panel
    /// opens on `tab`.
    pub fn toggle(&mut self, tab: SidePanelTab) {
        if self.open == Some(tab) {
            self.close();
        } else {
            self.open = Some(tab);
        }
    }

    /// Opens `tab` whatever is open now: a command that names the tab, never a close.
    pub fn show(&mut self, tab: SidePanelTab) {
        self.open = Some(tab);
    }

    /// Closes the panel. Expand ends with it, so the next open sits at the panel's width.
    pub fn close(&mut self) {
        self.open = None;
        self.expanded = false;
    }

    /// Expand, and back to the width. A closed panel does not expand.
    pub fn toggle_expanded(&mut self) {
        if self.open.is_some() {
            self.expanded = !self.expanded;
        }
    }

    /// The drag handle's result, kept between `MIN_WIDTH` and `MAX_WIDTH`.
    pub fn set_width(&mut self, width: f64) {
        self.width = SidePanel::clamp(width);
    }

    pub fn clamp(width: f64) -> f64 {
        width.clamp(SidePanel::MIN_WIDTH, SidePanel::MAX_WIDTH)
    }

    /// Beside the column at `BESIDE_FROM` points of pane width and wider; over it below.
    pub fn placement(pane: f64) -> Placement {
        if pane >= SidePanel::BESIDE_FROM {
            Placement::Beside
        } else {
            Placement::Overlay
        }
    }

    /// The panel's drawn width in a pane `pane` wide: the whole pane while expanded; beside the
    /// column, its width less what the column needs to keep `COLUMN_MIN` (never under
    /// `MIN_WIDTH`); over the flow, its width within the pane.
    pub fn shown_width(&self, pane: f64) -> f64 {
        if pane <= 0.0 {
            return self.width;
        }
        if self.expanded {
            return pane;
        }
        match SidePanel::placement(pane) {
            Placement::Beside => self
                .width
                .min(SidePanel::MIN_WIDTH.max(pane - SidePanel::COLUMN_MIN)),
            Placement::Overlay => self.width.min(pane),
        }
    }

    /// The width the column gives up to the panel: the drawn width while the panel is open
    /// beside the column and not expanded; zero over the flow, expanded or closed. Beside until
    /// the pane is measured.
    pub fn reserve(&self, pane: f64) -> f64 {
        if self.open.is_none() || self.expanded {
            return 0.0;
        }
        let placement = if pane > 0.0 {
            SidePanel::placement(pane)
        } else {
            Placement::Beside
        };
        match placement {
            Placement::Beside => self.shown_width(pane),
            Placement::Overlay => 0.0,
        }
    }

    /// Whether the open panel hides the flow under it: expanded, or over the flow.
    pub fn covers(&self, placement: Placement) -> bool {
        self.open.is_some() && (self.expanded || placement == Placement::Overlay)
    }
}

/// The side panel of every session the window showed: a toggle on one page never opens, closes
/// or resizes another's. Not kept across launches.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SidePanels {
    states: HashMap<String, SidePanel>,
}

impl SidePanels {
    pub fn state(&self, session: &str) -> SidePanel {
        self.states.get(session).copied().unwrap_or_default()
    }

    pub fn update(&mut self, session: &str, change: impl FnOnce(&mut SidePanel)) {
        let mut state = self.state(session);
        change(&mut state);
        self.states.insert(session.to_string(), state);
    }

    pub fn toggle(&mut self, tab: SidePanelTab, session: &str) {
        self.update(session, |p| p.toggle(tab));
    }

    /// A jump into the flow (a "Go to" into the current card, a topic's move): a panel that hides
    /// the flow gives way first. Over the flow it closes; expanded beside the column it returns
    /// to its width. A panel beside the column stays. The named request becomes the session's
    /// selection. True when the session's document reader must close too.
    pub fn jump(
        &mut self,
        session: &str,
        request: Option<&str>,
        placement: Placement,
        requests: &mut RequestSelection,
    ) -> bool {
        let state = self.state(session);
        let close_reader = state.covers(placement) && placement == Placement::Overlay;
        if state.covers(placement) {
            self.update(session, |p| {
                if placement == Placement::Overlay {
                    p.close();
                } else {
                    p.toggle_expanded();
                }
            });
        }
        if let Some(request) = request {
            requests.select(request, session);
        }
        close_reader
    }
}

#[cfg(test)]
#[path = "panel_tests.rs"]
mod tests;
