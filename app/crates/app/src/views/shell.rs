//! The window's frame: the kit's split view with the sidebar of the mode, a toolbar titled by the
//! route (with the session tools at its trailing end on a session page, the chat's menu on the
//! Chat page), the main pane, and the layer above it (the open dialog, an open popover or
//! select's list, the toasts). The main pane is the page's ground, flat against the sidebar's
//! seam.

use super::{chat_page, dialogs, home, record, session_page, settings, sidebar, tools};
use crate::route::Route;
use crate::state::State;
use crate::theme;
use rune::{Cx, El, text};
use rune_kit::shell::{SidebarToggle, SplitView, TOOLBAR_HEIGHT, Toolbar};
use rune_kit::{ControlSize, Kit, Toast, ToastRegion};

/// The least gap between the traffic lights and the wordmark.
const WORDMARK_GAP: f32 = 8.0;
/// The wordmark's leading edge where the window has no traffic lights.
const WORDMARK_EDGE: f32 = 18.0;

pub fn shell(s: &State, cx: &mut Cx<State>, k: &Kit) -> El {
    let mut layer = Vec::new();
    let pane = session_page::pane_width(cx);
    // The Chat page reads the main pane's width only while its side panel shows.
    let chat_pane = match s.about_shown() {
        Some(_) => cx.layout_with("main-pane", |r| r[2]).unwrap_or(pane),
        None => pane,
    };
    let main = match &s.route {
        Route::Home => home::page(s, cx, k, &mut layer),
        Route::Live => session_page::page(s, cx, k, &mut layer),
        Route::Record(task) => record::page(s, task, cx, k, &mut layer),
        Route::Settings => settings::page(s, k),
        Route::Chat => chat_page::page(s, chat_pane, k, &mut layer),
    };
    // A session page's toolbar: the title at the leading end, so it gives way to the tools at
    // the trailing end; Home keeps its centred title. The Chat page has the chat's title, the
    // press of its question chats and its menu, and no session tool.
    let tools = match s.route {
        Route::Chat => None,
        _ => tools::tools(s, pane, k, &mut layer),
    };
    let toolbar = match tools {
        _ if s.route == Route::Chat => chat_page::toolbar(s, k, &mut layer),
        Some(group) => Toolbar::new()
            .leading(
                text(s.route.title(s))
                    .key("title")
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .truncate(),
            )
            .trailing(group),
        None => Toolbar::new().title(s.route.title(s)),
    };
    // The sidebar's panels sit under a dialog and the toasts.
    let bar = sidebar::sidebar(s, k, &mut layer);
    dialogs::dialog(s, k, &mut layer);
    if !s.toasts.items().is_empty() {
        let mut region = ToastRegion::new();
        for t in s.toasts.items() {
            let id = t.id;
            let mut toast = Toast::new(format!("toast-{id}"), t.title.clone())
                .on_close(move |s: &mut State| s.toasts.dismiss(id));
            if let Some(line) = &t.line {
                toast = toast.description(line.clone());
            }
            region = region.toast(toast.build(k));
        }
        layer.push(region.build(k));
    }
    super::sidebar_meta::archived_notice(s, k, &mut layer);
    super::panel::thread_notice(s, k, &mut layer);
    super::aemorphs::notice(s, k, &mut layer);
    let inset = cx.titlebar_inset();
    let split = SplitView::new(main)
        .sidebar(&s.sidebar, |s: &mut State| &mut s.sidebar, bar)
        .toolbar(toolbar)
        .titlebar_inset(inset)
        .frame_inset(0.0)
        .toolbar_in_panel()
        .sidebar_padding(4.0, 4.0)
        .sidebar_toggle(
            SidebarToggle::new()
                .size(ControlSize::Large)
                .past_lights(16.0)
                .edge(18.0)
                .gap(4.0)
                .in_header(),
        )
        .reduced_motion(cx.is_reduced_motion())
        .build(&theme::shell(k));
    // The wordmark sits on the title bar right after the traffic lights while the sidebar is
    // open. It is drawn over the band, takes no press, and moves the window as the band does.
    if s.sidebar.is_open() {
        let x = if inset > 0.0 {
            inset + WORDMARK_GAP
        } else {
            WORDMARK_EDGE
        };
        let style = theme::wordmark();
        layer.insert(
            0,
            text("protean")
                .key("wordmark")
                .font(style)
                .color(k.c.text_base)
                .absolute(x, (TOOLBAR_HEIGHT - style.line_height) / 2.0)
                .window_drag()
                .a11y_hidden(),
        );
    }
    if s.frame_hold.on() {
        layer.push(crate::framehold::keeper());
    }
    rune_kit::root(split, layer)
}
