//! The sidebar's parts of the capability `meta` (`console::lobby::meta`; S63 to S69, as
//! later rulings change them): a session row's More
//! button with the row's menu (Rename, Pin or Unpin, Archive or Unarchive; an item that does not
//! apply is not shown), the Archived row and its panel, and the notice "Session archived" with
//! Undo. The More button shows on the selected row, and on the row under the pointer through the
//! row's hover group. With no `meta` nothing here is built.

use super::{MORE, press_row};
use crate::state::State;
use crate::theme;
use console::SessionSummary;
use console::lobby::meta::{ARCHIVED, ARCHIVED_SESSIONS, SESSION_ARCHIVED, UNDO};
use console::lobby::{MetaItem, MetaPress};
use rune::{El, Icon, col, row, text};
use rune_kit::shell::{SidebarRow, TOOLBAR_HEIGHT};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Menu, MenuItem,
    Placement, Toast, context_menu, popover, scrim,
};

pub static ARCHIVE: Icon = Icon {
    name: "protean-archive",
    view: 16.0,
    body: r#"<path d="M2.5 3.5H13.5V6H2.5Z M3.5 6V12.5H12.5V6 M6.5 8.5H9.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// The notice sits this far under the window's top: under the toolbar, clear of every composer.
const NOTICE_TOP: f32 = TOOLBAR_HEIGHT + theme::S3;
/// The notice's distance from the window's right edge, as the kit's toast region.
const NOTICE_RIGHT: f32 = 32.0;

/// The More button at a session row's trailing end, with the row's menu. The menu opens under
/// the button, or at the point of a secondary press on the row. Off the selected row and with
/// its menu closed, the button shows only while the pointer is on the row. It is a pointer
/// control: the list's arrows step the rows, and the Menu key or Shift-F10 opens the menu.
pub fn row_more(
    s: &State,
    summary: &SessionSummary,
    selected: bool,
    k: &Kit,
    layer: &mut Vec<El>,
) -> El {
    let task = summary.task.clone();
    let open = s.shell.rows.menu.as_ref().filter(|m| m.task == task);
    let pending = s.lobby.is_meta_pending(&task);
    let title = s.lobby.title_of(summary);
    let toggled = task.clone();
    let button = IconButton::new(&MORE)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(format!("More for {title}"))
        .help("Rename, pin or archive this session")
        .on_press(move |s: &mut State| s.toggle_row_menu(&toggled))
        .build(k)
        .key(format!("row-more-{task}"))
        .focusable(false);
    let key = format!("row-menu-{task}");
    let mut menu = match open.and_then(|m| m.at) {
        Some(point) => context_menu(key, button, Some(point)),
        None => Menu::new(key).trigger(button).open(open.is_some()),
    };
    menu = menu.on_close(|s: &mut State| s.close_row_menu());
    for item in s.lobby.meta_items(&task) {
        let task = task.clone();
        menu = menu.item(
            MenuItem::new(item.label())
                .disabled(pending)
                .on_select_tx(move |s: &mut State, tx| s.meta_item(&task, item, tx)),
        );
    }
    let built = menu.build(k, layer);
    if selected || open.is_some() {
        built
    } else {
        built.group_opacity(0.0, 1.0)
    }
}

/// The Archived row under the groups, with its count: it opens the archived sessions in the
/// sidebar's panel, as Search opens its results.
pub fn archived_row(s: &State, count: usize, nav: &Kit) -> El {
    SidebarRow::new(ARCHIVED)
        .icon(&ARCHIVE)
        .height(super::sidebar::ROW)
        .detail(count.to_string())
        .selected(s.shell.rows.archived_open)
        .on_select(|s: &mut State, _| s.toggle_archived())
        .build(nav)
        .key("archived-row")
        .help("Show the archived sessions")
        .mt(theme::S3)
}

/// Pushes the Archived panel into the layer while it is open: each archived session, newest
/// first, with Unarchive. A press on a session opens it, and the panel closes.
pub fn archived_panel(s: &State, k: &Kit, layer: &mut Vec<El>) {
    if !s.shell.rows.archived_open {
        return;
    }
    let archived = s.lobby.sidebar_list().archived;
    let (now, offset) = s.now();
    let today = console::record::clock::day_at(now, offset);
    let year = today.get(0..4).unwrap_or_default();
    let head = row()
        .key("archived-head")
        .w_full()
        .gap(theme::S2)
        .center_y()
        .child(
            text(ARCHIVED_SESSIONS)
                .role("heading")
                .font(theme::section())
                .color(k.c.text_base),
        )
        .child(
            text(archived.len().to_string())
                .key("archived-count")
                .font(k.ty.ui)
                .color(k.c.text_muted),
        );
    let list = col()
        .key("archived-results")
        .w_full()
        .gap(theme::S1)
        .children(
            archived
                .iter()
                .map(|summary| archived_result(s, summary, year, k)),
        );
    let body = col()
        .key("archived-panel")
        .role("dialog")
        .label(ARCHIVED_SESSIONS)
        .focus_return("archived-row")
        .w(super::search::WIDTH)
        .max_h(super::search::MAX_HEIGHT)
        .padding(theme::S3)
        .gap(theme::S3)
        .child(head)
        .child(
            col()
                .w_full()
                .shrink()
                .min_h(0.0)
                .child(popover::fit_scroll(list)),
        );
    layer.push(scrim("archived-scrim", |s: &mut State| {
        s.close_shell_panels();
    }));
    layer.push(popover::anchored(
        k,
        popover::raised(k, body, theme::PANEL_RADIUS),
        "archived-row",
        Placement::BottomStart,
        4.0,
    ));
}

/// One archived session: its title to two lines and `project · day · $total`, which open it,
/// and Unarchive at the trailing end.
fn archived_result(s: &State, summary: &SessionSummary, year: &str, k: &Kit) -> El {
    let title = s.lobby.title_of(summary);
    let line = super::search::meta(summary, year);
    let (task, live) = (summary.task.clone(), summary.live);
    let pending = s.lobby.is_meta_pending(&task);
    let face = col()
        .grow(1.0)
        .shrink()
        .px(theme::INSET)
        .py(theme::S2)
        .gap(3.0)
        .child(
            text(title.clone())
                .font(k.ty.body)
                .color(k.c.text_base)
                .wrap()
                .max_lines(2),
        )
        .child(
            text(line.clone())
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted)
                .truncate(),
        );
    let opened = task.clone();
    let open = press_row(
        k,
        format!("archived-open-{task}"),
        format!("{title}: {line}"),
        face,
        move |s, _| s.open_archived(&opened, live),
    )
    .grow(1.0)
    .shrink();
    let unarchived = task.clone();
    let unarchive = Button::new(MetaItem::Unarchive.label())
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .disabled(pending)
        .help(if pending {
            "A change to this session waits for the lobby's answer".to_string()
        } else {
            format!("Put {title} back in its group")
        })
        .on_press_tx(move |s: &mut State, tx| s.meta_press(&unarchived, MetaPress::Unarchive, tx))
        .build(k)
        .key(format!("archived-unarchive-{task}"));
    row()
        .key(format!("archived-result-{task}"))
        .w_full()
        .gap(theme::S2)
        .center_y()
        .child(open)
        .child(unarchive)
}

/// Pushes the notice "Session archived" with Undo while the library keeps an archived session
/// to undo (S69): the kit's toast, under the toolbar at the right, where it covers no composer.
/// It stays until Undo, its close, or another archive.
pub fn archived_notice(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let Some(summary) = s.lobby.archived_notice() else {
        return;
    };
    let toast = Toast::new("archived-notice", SESSION_ARCHIVED)
        .description(s.lobby.title_of(summary))
        .action(k, UNDO, true, |s: &mut State, tx| s.undo_archive(tx))
        .on_close(|s: &mut State| s.dismiss_archived())
        .build(k);
    layer.push(
        col()
            .key("archived-notice-region")
            .role("region")
            .label(SESSION_ARCHIVED)
            .pin(None, Some(NOTICE_TOP), Some(NOTICE_RIGHT), None)
            .child(toast),
    );
}
