//! The mode switch at the head of the sidebar: two equal text segments, Build and Chat, each with
//! a tooltip that names the mode and its key, the selected one raised. It shows in every state of
//! the app. And the sidebar's heading over its list, "Sessions" or "Chats" with the count: the
//! mode's second sign (rule 1). The words are the library's (`console::record::modes`); a press
//! goes through `State::set_mode`.

use crate::state::State;
use crate::theme;
use console::modes::AppMode;
use console::record::modes::{SWITCH_LABEL, heading, heading_label, label, tooltip};
use rune::{El, Shadow, row, text};
use rune_kit::Kit;

/// The element keys of the modes' controls, each with a `\covers{control}{…}` home in the guide.
pub const CONTROLS: &[&str] = &[
    "mode-switch",
    "mode-build",
    "mode-chat",
    "sidebar-heading",
    "chat-home-new",
    "chat-search",
    "chat-home-list",
    "chat-home-archived",
    "chat-page-title",
    "chat-page-menu",
];

/// The switch's height and its segments', as the kit's segmented control draws them.
const HEIGHT: f32 = 28.0;
const SEGMENT: f32 = 24.0;

/// The two segments, equal, text only; a press or Return on one selects its mode.
pub fn switch(s: &State, k: &Kit) -> El {
    let c = &k.c;
    let mut control = row()
        .key("mode-switch")
        .role("radiogroup")
        .label(SWITCH_LABEL)
        .focus_group()
        .w_full()
        .h(HEIGHT)
        .padding(2.0)
        .gap(2.0)
        .center_y()
        .radius(theme::CONTROL_RADIUS)
        .fill(c.layer_01)
        .box_shadow(Shadow {
            spread: 0.5,
            color: c.border_base,
            ..Default::default()
        });
    for (i, mode) in AppMode::ALL.into_iter().enumerate() {
        let on = s.mode() == mode;
        let face = row()
            .w_full()
            .h(SEGMENT)
            .center()
            .radius(theme::CONTROL_RADIUS - 2.0)
            .child(
                text(label(mode))
                    .font(if on { k.ty.ui_medium } else { k.ty.ui })
                    .color(if on { c.text_base } else { c.text_muted })
                    .a11y_hidden(),
            );
        let face = if on {
            face.fill(c.bg_base).box_shadow(Shadow {
                spread: 0.5,
                color: c.border_strong,
                ..Default::default()
            })
        } else {
            face.hover(c.hover)
        };
        let segment = k
            .interactive(
                face.key(format!("mode-{}", mode.name()))
                    .role("radio")
                    .label(label(mode))
                    .help(tooltip(mode))
                    .focusable(true)
                    .focus_selected(on)
                    .checked(on)
                    .position_in_set(i + 1, AppMode::ALL.len())
                    .on_press_tx(move |s: &mut State, tx| s.set_mode(mode, tx)),
            )
            .grow(1.0)
            .shrink();
        control = control.child(segment);
    }
    row().w_full().pb(theme::S2).child(control)
}

/// The heading over the sidebar's list: its words and the count of what the list shows.
pub fn list_heading(mode: AppMode, count: usize, k: &Kit) -> El {
    row()
        .key("sidebar-heading")
        .role("heading")
        .label(heading_label(mode, count))
        .w_full()
        .px(8.0)
        .pt(theme::S3)
        .gap(theme::S2)
        .center_y()
        .child(
            text(heading(mode))
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .grow(1.0)
                .a11y_hidden(),
        )
        .child(
            text(count.to_string())
                .key("sidebar-heading-count")
                .font(theme::mono_small())
                .color(k.c.text_muted)
                .a11y_hidden(),
        )
}
