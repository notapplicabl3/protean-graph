use super::*;

#[test]
fn one_tab_at_a_time_and_a_toggle_on_the_open_tab_closes_it() {
    let mut panel = SidePanel::default();
    assert_eq!(
        (panel.open(), panel.expanded(), panel.width()),
        (None, false, 420.0)
    );
    panel.toggle(SidePanelTab::Documents);
    assert_eq!(panel.open(), Some(SidePanelTab::Documents));
    panel.toggle(SidePanelTab::Context);
    assert_eq!(
        panel.open(),
        Some(SidePanelTab::Context),
        "a second tab opened beside the first"
    );
    panel.toggle(SidePanelTab::Chat);
    panel.toggle(SidePanelTab::Chat);
    assert_eq!(
        panel.open(),
        None,
        "a toggle on the open tab did not close it"
    );
    panel.show(SidePanelTab::Context);
    panel.show(SidePanelTab::Context);
    assert_eq!(
        panel.open(),
        Some(SidePanelTab::Context),
        "show closed the tab"
    );
    assert_eq!(
        SidePanelTab::ALL.map(SidePanelTab::title),
        ["Documents", "Context", "Chat"]
    );
}

#[test]
fn expand_fills_the_pane_and_a_close_ends_it() {
    let mut panel = SidePanel::default();
    panel.toggle_expanded();
    assert!(!panel.expanded(), "a closed panel expanded");
    panel.toggle(SidePanelTab::Documents);
    panel.toggle_expanded();
    assert!(panel.expanded());
    assert_eq!(
        (panel.shown_width(1400.0), panel.shown_width(700.0)),
        (1400.0, 700.0)
    );
    panel.toggle_expanded();
    assert_eq!(panel.shown_width(1400.0), 420.0);
    panel.toggle_expanded();
    panel.toggle(SidePanelTab::Documents);
    assert!(
        panel.open().is_none() && !panel.expanded(),
        "Expand outlived the close"
    );
    panel.toggle(SidePanelTab::Context);
    assert!(!panel.expanded(), "the next open came back expanded");
}

#[test]
fn the_width_is_kept_between_420_and_720() {
    let mut panel = SidePanel::new(Some(SidePanelTab::Context), false, 420.0);
    panel.set_width(200.0);
    assert_eq!(panel.width(), 420.0);
    panel.set_width(1000.0);
    assert_eq!(panel.width(), 720.0);
    panel.set_width(500.0);
    assert_eq!(panel.width(), 500.0);
    panel.set_width(419.0);
    assert_eq!(panel.width(), 420.0);
    assert_eq!(SidePanel::new(None, true, 10.0), SidePanel::default());
}

#[test]
fn the_panel_is_beside_the_column_from_780_points_and_over_the_flow_under_that() {
    assert_eq!(SidePanel::BESIDE_FROM, 780.0);
    assert_eq!(SidePanel::placement(779.0), Placement::Overlay);
    assert_eq!(SidePanel::placement(779.5), Placement::Overlay);
    assert_eq!(SidePanel::placement(780.0), Placement::Beside);
    assert_eq!(SidePanel::placement(960.0), Placement::Beside);
    let open = SidePanel::new(Some(SidePanelTab::Documents), false, 420.0);
    assert_eq!(
        (open.shown_width(960.0), open.shown_width(780.0)),
        (420.0, 420.0)
    );
    assert_eq!((open.reserve(780.0), open.reserve(779.0)), (420.0, 0.0));
    let mut wide = open;
    wide.set_width(720.0);
    assert_eq!(
        wide.shown_width(980.0),
        620.0,
        "the column keeps 360 beside the panel"
    );
    assert_eq!(wide.shown_width(1600.0), 720.0);
    assert_eq!(wide.shown_width(900.0), 540.0);
    assert_eq!(
        wide.shown_width(780.0),
        420.0,
        "never under the panel's 420"
    );
    assert_eq!(
        (wide.shown_width(779.0), wide.shown_width(560.0)),
        (720.0, 560.0)
    );
    assert!(wide.covers(Placement::Overlay) && !wide.covers(Placement::Beside));
    wide.toggle_expanded();
    assert!(
        wide.covers(Placement::Beside),
        "an expanded panel did not hide the column"
    );
    assert_eq!(wide.reserve(1600.0), 0.0);
    assert!(!SidePanel::default().covers(Placement::Overlay));
}

#[test]
fn each_session_keeps_its_own_panel() {
    let mut panels = SidePanels::default();
    panels.toggle(SidePanelTab::Documents, "A");
    panels.update("A", |p| {
        p.set_width(600.0);
        p.toggle_expanded();
    });
    assert_eq!(
        panels.state("B"),
        SidePanel::default(),
        "A's panel showed on B"
    );
    panels.toggle(SidePanelTab::Chat, "B");
    let a = panels.state("A");
    assert_eq!(
        (a.open(), a.width(), a.expanded()),
        (Some(SidePanelTab::Documents), 600.0, true)
    );
    assert_eq!(panels.state("B").open(), Some(SidePanelTab::Chat));
}

#[test]
fn a_jump_closes_a_panel_over_the_flow_and_keeps_one_beside_it() {
    let mut panels = SidePanels::default();
    let mut requests = RequestSelection::default();
    panels.toggle(SidePanelTab::Documents, "A");
    panels.toggle(SidePanelTab::Documents, "B");
    let close = panels.jump("A", Some("question:q2"), Placement::Beside, &mut requests);
    assert!(!close && panels.state("A").open() == Some(SidePanelTab::Documents));
    assert_eq!(requests.selected("A"), Some("question:q2"));
    panels.update("A", SidePanel::toggle_expanded);
    assert!(
        !panels.jump("A", None, Placement::Beside, &mut requests),
        "beside, the reader stays"
    );
    assert!(!panels.state("A").expanded() && panels.state("A").open().is_some());
    assert!(
        panels.jump("A", None, Placement::Overlay, &mut requests),
        "the reader closes too"
    );
    assert_eq!(panels.state("A").open(), None);
    assert_eq!(
        requests.selected("A"),
        Some("question:q2"),
        "the selection stays"
    );
    assert_eq!(
        panels.state("B").open(),
        Some(SidePanelTab::Documents),
        "another session moved"
    );
    assert!(
        !panels.jump("A", None, Placement::Overlay, &mut requests),
        "a closed panel covers nothing"
    );
    // The Chat tab's empty state: `ChatSlot`'s two lines became the one scope line (R42).
    assert_eq!(
        crate::record::chat::SCOPE,
        "The seat reads this session's record and the project's memory. It changes nothing: it \
         acts only through a thought that you send."
    );
}
