//! The views: one file per surface. Each is a pure function of the state; a handler changes
//! the state and the view runs again. The look is the Protean theme (`crate::theme`), dark and
//! light with the system.

pub mod aemorph_documents;
pub mod aemorph_log;
pub mod aemorph_page;
pub mod aemorph_sheet;
pub mod aemorph_steer;
pub mod aemorph_texts;
pub mod aemorphs;
pub mod attach;
pub mod chat_about;
pub mod chat_page;
pub mod chat_sidebar;
pub mod controls;
pub mod current;
pub mod dialogs;
pub mod events;
pub mod flow;
pub mod foot;
pub mod graph;
pub mod home;
pub mod logs;
pub mod modes;
pub mod panel;
pub mod questions;
pub mod record;
pub mod reply;
pub mod run;
pub mod search;
pub mod session_page;
pub mod settings;
pub mod shell;
pub mod sidebar;
pub mod sidebar_meta;
pub mod tools;

use crate::state::State;
use crate::theme;
use console::status::Tint;
use rune::{Color, Cx, El, Icon, el, row, text};
use rune_kit::Kit;

/// The window's view.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    // Formulas are drawn for the window's scale.
    crate::math::set_scale(cx.env().scale);
    let k = kit(s, cx.system_dark());
    shell::shell(s, cx, &k)
}

/// The kit the view builds: dark or light by the appearance setting, `System` by the system's.
pub fn kit(s: &State, system_dark: bool) -> Kit {
    theme::kit(s.dark(system_dark))
}

pub static PLUS: Icon = Icon {
    name: "protean-plus",
    view: 16.0,
    body: r#"<path d="M8 3.5V12.5M3.5 8H12.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"/>"#,
};

pub static HOME: Icon = Icon {
    name: "protean-home",
    view: 16.0,
    body: r#"<path d="M3 7L8 3L13 7V12.5H9.5V9.5H6.5V12.5H3Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

pub static SEARCH: Icon = Icon {
    name: "protean-search",
    view: 16.0,
    body: r#"<circle cx="7" cy="7" r="4.25" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M10.2 10.2L13 13" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"/>"#,
};

pub static FOLDER: Icon = Icon {
    name: "protean-folder",
    view: 16.0,
    body: r#"<path d="M2.5 4.5V12H13.5V5.5H7.5L6 4H3Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

pub static GEAR: Icon = Icon {
    name: "protean-gear",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="4.2" stroke="currentColor" stroke-width="1.2" fill="none"/><circle cx="8" cy="8" r="1.6" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M8 1.9V3.8M8 12.2V14.1M1.9 8H3.8M12.2 8H14.1M3.7 3.7L5 5M11 11L12.3 12.3M3.7 12.3L5 11M11 5L12.3 3.7" stroke="currentColor" stroke-width="2"/>"#,
};

pub static GUIDE: Icon = Icon {
    name: "protean-guide",
    view: 16.0,
    body: r#"<path d="M8 4.5C6.5 3.5 4.5 3.3 2.5 3.8V12C4.5 11.5 6.5 11.7 8 12.7C9.5 11.7 11.5 11.5 13.5 12V3.8C11.5 3.3 9.5 3.5 8 4.5ZM8 4.5V12.7" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

pub static ARROW_UP: Icon = Icon {
    name: "protean-arrow-up",
    view: 16.0,
    body: r#"<path d="M8 13V3.5M3.5 8L8 3.5L12.5 8" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static PAUSE: Icon = Icon {
    name: "protean-pause",
    view: 16.0,
    body: r#"<path d="M5.5 3.5V12.5M10.5 3.5V12.5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>"#,
};

pub static PLAY: Icon = Icon {
    name: "protean-play",
    view: 16.0,
    body: r#"<path d="M5 3.5L12 8L5 12.5Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="currentColor"/>"#,
};

pub static DOCUMENTS: Icon = Icon {
    name: "protean-documents",
    view: 16.0,
    body: r#"<path d="M5.5 2.5H10.5L12.5 4.5V11.5H5.5Z M3.5 4.5V13.5H10.5" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

pub static CONTEXT: Icon = Icon {
    name: "protean-context",
    view: 16.0,
    body: r#"<path d="M3 4H13M3 7H11M3 10H13M3 13H9" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"/>"#,
};

pub static CHAT: Icon = Icon {
    name: "protean-chat",
    view: 16.0,
    body: r#"<path d="M2.5 3.5H10.5V9H6L3.5 11V9H2.5Z M10.5 6H13.5V11.5H12.5V13.5L10 11.5H6.5V9" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

pub static MORE: Icon = Icon {
    name: "protean-more",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="5.6" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M5.6 8H5.7M8 8H8.1M10.3 8H10.4" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>"#,
};

pub static BACK: Icon = Icon {
    name: "protean-back",
    view: 16.0,
    body: r#"<path d="M10 3.5L5.5 8L10 12.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static POP_OUT: Icon = Icon {
    name: "protean-pop-out",
    view: 16.0,
    body: r#"<path d="M9 3H13V7M13 3L7.5 8.5M11.5 9.5V13H3V4.5H6.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static EXPAND: Icon = Icon {
    name: "protean-expand",
    view: 16.0,
    body: r#"<path d="M9.5 3H13V6.5M13 3L9 7M6.5 13H3V9.5M3 13L7 9" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static CHEVRON_RIGHT: Icon = Icon {
    name: "protean-chevron-right",
    view: 16.0,
    body: r#"<path d="M6 3.5L10.5 8L6 12.5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static PAPERCLIP: Icon = Icon {
    name: "protean-paperclip",
    view: 16.0,
    body: r#"<path d="M10.5 5.5L6.2 9.8C5.7 10.3 5.7 11 6.2 11.5C6.7 12 7.4 12 7.9 11.5L12.3 7.1C13.3 6.1 13.3 4.6 12.3 3.6C11.3 2.6 9.8 2.6 8.8 3.6L4.4 8C2.9 9.5 2.9 11.8 4.4 13.2C5.8 14.6 8.1 14.6 9.5 13.2L12.5 10.2" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static FILE: Icon = Icon {
    name: "protean-file",
    view: 16.0,
    body: r#"<path d="M4 2.5H9.5L12.5 5.5V13.5H4Z M9.5 2.5V5.5H12.5" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

pub static FILE_TEXT: Icon = Icon {
    name: "protean-file-text",
    view: 16.0,
    body: r#"<path d="M4 2.5H9.5L12.5 5.5V13.5H4Z M9.5 2.5V5.5H12.5 M6 8H10.5M6 10.5H10.5" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

pub static FILE_PDF: Icon = Icon {
    name: "protean-file-pdf",
    view: 16.0,
    body: r#"<path d="M4 2.5H9.5L12.5 5.5V13.5H4Z M9.5 2.5V5.5H12.5" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><path d="M5.8 8.2H10.7V11.2H5.8Z" fill="currentColor"/>"#,
};

pub static IMAGE: Icon = Icon {
    name: "protean-image",
    view: 16.0,
    body: r#"<path d="M2.5 3.5H13.5V12.5H2.5Z M2.5 11L6 7.5L9 10.5L10.5 9L13.5 12" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><circle cx="10.5" cy="6" r="1" fill="currentColor"/>"#,
};

pub static ALERT: Icon = Icon {
    name: "protean-alert",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="5.6" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M8 5V8.6M8 10.8V10.9" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#,
};

pub static TRASH: Icon = Icon {
    name: "protean-trash",
    view: 16.0,
    body: r#"<path d="M3 4.5H13M6.5 4.5V3H9.5V4.5M4.5 4.5L5.2 13.5H10.8L11.5 4.5M7 7V11M9 7V11" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static SAVE: Icon = Icon {
    name: "protean-save",
    view: 16.0,
    body: r#"<path d="M8 2.5V9.5M5 6.8L8 9.8L11 6.8M3 11V13.5H13V11" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static CHEVRON_DOWN: Icon = Icon {
    name: "protean-chevron-down",
    view: 16.0,
    body: r#"<path d="M3.5 6L8 10.5L12.5 6" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A disclosure's chevron: down while open, right while closed, in the tertiary ink.
pub fn chevron(k: &Kit, open: bool) -> El {
    rune::icon(if open { &CHEVRON_DOWN } else { &CHEVRON_RIGHT }, 9.0)
        .color(k.c.text_faint)
        .a11y_hidden()
}

/// A plain press target over its own content: the kit's hover and press look, a button role,
/// a label for assistive technology, and the press.
pub fn press_row(
    k: &Kit,
    key: impl Into<String>,
    label: impl Into<String>,
    content: El,
    on_press: impl Fn(&mut State, &mut rune::Tx) + 'static,
) -> El {
    k.interactive(
        content
            .key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .radius(theme::BADGE_RADIUS)
            .on_press_tx(on_press),
    )
}

/// One muted line in the navigation size that wraps.
pub fn note(k: &Kit, key: &str, words: impl Into<String>) -> El {
    text(words.into())
        .key(key)
        .font(k.ty.text_xsmall)
        .color(k.c.text_faint)
        .wrap()
}

/// The ink of a status tint. Grey is the supporting ink.
pub fn tint_color(k: &Kit, tint: Tint) -> Color {
    match tint {
        Tint::Live => k.c.success.icon,
        Tint::Warning => k.c.warning.icon,
        Tint::Critical => k.c.danger.icon,
        Tint::Grey => k.c.text_muted,
    }
}

/// A 7 point dot in a status tint.
pub fn dot(k: &Kit, tint: Tint) -> El {
    el().size(7.0, 7.0)
        .radius(3.5)
        .fill(tint_color(k, tint))
        .a11y_hidden()
}

/// A section's title: 10 semibold, sentence case, in the supporting ink.
pub fn heading(k: &Kit, words: &str) -> El {
    text(words.to_string())
        .font(theme::title())
        .color(k.c.text_muted)
}

/// One muted line that wraps.
pub fn quiet(k: &Kit, key: &str, words: impl Into<String>) -> El {
    text(words.into())
        .key(key)
        .font(k.ty.ui)
        .color(k.c.text_muted)
        .wrap()
}

/// The left padding of a capsule's field beside its leading mark (the run indicator, the attach
/// press), in place of the field's own 8 points. The mark then sits as far from the text as from
/// the capsule's edge, 10 points: the row's 6 and the face's 4 at the edge, and the face's 4, the
/// row's gap of 2 and these 4 at the text.
pub const BY_MARK: f32 = 4.0;

/// A command the operator can select and copy, in the mono face on a raised chip.
pub fn command(k: &Kit, key: &str, words: &str) -> El {
    let t = theme::tokens(k.dark);
    row()
        .key(key)
        .px(theme::S2)
        .py(theme::S1)
        .radius(theme::BADGE_RADIUS)
        .fill(t.raised)
        .border(1.0, t.hair)
        .child(
            text(words.to_string())
                .font(k.ty.mono)
                .color(k.c.text_base)
                .selectable(true)
                .selection_color(k.selection()),
        )
}

/// The one hairline at a region's seam, across the region.
pub fn seam(k: &Kit) -> El {
    el().w_full().h(1.0).fill(k.c.border_muted).a11y_hidden()
}

/// The hairline between two regions that sit side by side.
pub fn seam_beside(k: &Kit) -> El {
    el().w(1.0).h_full().fill(k.c.border_muted).a11y_hidden()
}

/// The hairline on the top edge of a panel that a `seam_beside` starts: the seam turns the corner
/// under the toolbar, which has no line of its own. It is pinned, so it takes no room.
pub fn seam_top(k: &Kit) -> El {
    el().h(1.0)
        .fill(k.c.border_muted)
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .a11y_hidden()
}

/// A composer's capsule: the raised ground, a hairline, and the accent ring while a field
/// inside it has the focus. The text area inside is built with `theme::bare`.
pub fn capsule(k: &Kit, e: El) -> El {
    let t = theme::tokens(k.dark);
    e.radius(theme::COMPOSER_RADIUS)
        .fill(t.raised)
        .border(1.0, t.hair)
        .focus_within_ring(1.0, -1.0, t.accent)
}

/// Dollars with two decimals.
pub fn money(usd: f64) -> String {
    format!("${usd:.2}")
}
