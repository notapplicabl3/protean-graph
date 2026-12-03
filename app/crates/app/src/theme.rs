//! The Protean theme: the tokens of the Swift app's `Theme.swift` (colour, type, spacing, radii,
//! control faces) put onto the kit, dark and light. `kit` fills the kit's own slots, so every
//! kit component draws in the theme; `tokens` gives the views the grounds and inks that the kit
//! has no slot for. The values are the Swift app's at its 0.9 zoom.
//!
//! One part of a surface sometimes needs the kit's components with one slot changed (a flat
//! main pane, a text area inside a capsule). Each such case is one function here that returns
//! a changed copy of the kit: `shell`, `sidebar`, `nav`, `bare`, `round`.

use rune::{Color, Family, Shadow, TextStyle};
use rune_kit::{Kit, Palette, Radius, StateColors, Type};

/// The fonts the app registers: Inter for prose and controls, Geist Mono for compact labels and
/// machine values, Inter Display for the wordmark (`assets/fonts/FONTS.md`).
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/GeistMono-Regular.ttf"),
    include_bytes!("../assets/fonts/GeistMono-Medium.ttf"),
    include_bytes!("../assets/fonts/InterDisplay-SemiBold.ttf"),
];
/// The sans and mono families, as CSS lists.
pub const FAMILIES: (&str, &str) = ("Inter", "Geist Mono, ui-monospace");

/// The spacing scale at the zoom: 4 / 8 / 16 / 24 / 32 before it.
pub const S1: f32 = 4.0;
pub const S2: f32 = 7.0;
pub const S3: f32 = 14.0;
pub const S4: f32 = 22.0;
pub const S5: f32 = 29.0;
/// A panel's padding, between `S2` and `S3`.
pub const INSET: f32 = 11.0;

pub const BADGE_RADIUS: f32 = 4.0;
pub const CONTROL_RADIUS: f32 = 7.0;
pub const PANEL_RADIUS: f32 = 11.0;
/// The composer's capsule.
pub const COMPOSER_RADIUS: f32 = 14.0;

/// Widths the zoom leaves alone.
pub const SIDEBAR_WIDTH: f32 = 216.0;
pub const HOME_WIDTH: f32 = 640.0;
/// The reading column of the session page, the Chat page, the aemorph page and Settings:
/// `SessionPage.readingWidth` (720) and a tenth more.
pub const READING_WIDTH: f32 = 792.0;
/// The status row (`StatusRow.height`, 28 at the zoom) and the side panel's head
/// (`SidePanel.headHeight`, 40 at the zoom).
pub const STATUS_ROW: f32 = 25.0;
pub const PANEL_HEAD: f32 = 36.0;

/// The theme's colours for one appearance.
#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    /// The main pane's ground: the toolbar, the session page and its side panel are one ground.
    pub page: Color,
    /// A region's ground, one step above `page`: the sidebar, the events drawer.
    pub surface: Color,
    /// A card's ground.
    pub panel: Color,
    /// One step above `surface`: fields, secondary buttons, popups, the composer.
    pub raised: Color,
    /// One step above `raised`.
    pub elevated: Color,
    /// A grey fill for a hovered or pressed row or button.
    pub selection: Color,
    pub selection_hover: Color,
    /// Primary, supporting and tertiary text.
    pub ink: Color,
    pub ink2: Color,
    pub muted: Color,
    /// The primary and the secondary hairline.
    pub hair: Color,
    pub hair2: Color,
    /// The violet accent: the primary button, the focus ring, the selected row's tint.
    pub accent: Color,
    /// The label on an accent fill.
    pub primary_ink: Color,
    /// Attached and working.
    pub live: Color,
    pub good: Color,
    pub warning: Color,
    pub serious: Color,
    pub critical: Color,
}

/// An sRGB channel in linear light.
fn linear(channel: u32) -> f32 {
    let c = channel as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// `0xrrggbb` at an opacity.
fn rgba(hex: u32, a: f32) -> Color {
    Color {
        r: linear((hex >> 16) & 0xff),
        g: linear((hex >> 8) & 0xff),
        b: linear(hex & 0xff),
        a,
    }
}

fn rgb(hex: u32) -> Color {
    rgba(hex, 1.0)
}

pub fn tokens(dark: bool) -> Tokens {
    // White on dark, black on light, at an opacity.
    let ink = |a: f32| rgba(if dark { 0xffffff } else { 0x000000 }, a);
    let pick = |d: u32, l: u32| rgb(if dark { d } else { l });
    Tokens {
        page: pick(0x101119, 0xf4f3f8),
        surface: pick(0x141620, 0xfaf9fc),
        panel: pick(0x1a1c28, 0xffffff),
        raised: pick(0x202331, 0xffffff),
        elevated: pick(0x292c3d, 0xebe9f3),
        selection: ink(0.05),
        selection_hover: ink(0.07),
        ink: ink(0.92),
        ink2: ink(0.62),
        muted: ink(0.40),
        hair: ink(0.08),
        hair2: ink(0.04),
        accent: pick(0xb7a7f7, 0x6250a8),
        primary_ink: pick(0x1b1630, 0xffffff),
        live: pick(0x2f9d6b, 0x0f6e57),
        good: pick(0x22b35a, 0x0ca30c),
        warning: pick(0xf2b43a, 0xfab219),
        serious: pick(0xec835a, 0xec835a),
        critical: pick(0xe04b4b, 0xd03b3b),
    }
}

/// The WCAG contrast of two opaque colours.
fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (a.luminance(), b.luminance());
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// A status hue as text. The hue stays as it is where it reads at 4.5:1 on the page and on a
/// raised face (WCAG 1.4.3). Where it does not, it moves toward the ink's pole (white on dark,
/// black on light) in steps of 5% until it does. A dot, a border and a tint keep the hue.
pub fn readable(hue: Color, dark: bool) -> Color {
    let t = tokens(dark);
    let pole = if dark { Color::WHITE } else { Color::BLACK };
    let reads = |c: Color| contrast(c, t.page) >= 4.5 && contrast(c, t.raised) >= 4.5;
    (0..=20)
        .map(|step| hue.mix(pole, step as f32 * 0.05))
        .find(|c| reads(*c))
        .unwrap_or(pole)
}

/// A status role: the hue as text where it reads (`readable`), a 10% tint as ground, an 18%
/// tint as border, and the hue itself for the dot.
fn state(hue: Color, icon: Color, dark: bool) -> StateColors {
    StateColors {
        bg: hue.alpha(0.10),
        fg: readable(hue, dark),
        border: hue.alpha(0.18),
        icon,
    }
}

/// A 1 point hairline inside the box.
fn hairline(color: Color) -> Shadow {
    Shadow {
        spread: 1.0,
        color,
        inset: true,
        ..Shadow::default()
    }
}

fn drop(y: f32, blur: f32, a: f32) -> Shadow {
    Shadow {
        y,
        blur,
        color: Color::BLACK.alpha(a),
        ..Shadow::default()
    }
}

/// The type scale at the zoom: body and controls 12, labels 10, writing 13, navigation 11.
fn type_scale() -> Type {
    let ui = TextStyle::new(12.0, 400.0).lh(18.0);
    let small = TextStyle::new(10.0, 400.0).lh(14.0);
    let body = TextStyle::new(13.0, 400.0).lh(19.0);
    let nav = TextStyle::new(11.0, 400.0).lh(16.0);
    let medium = |s: TextStyle| TextStyle { weight: 500.0, ..s };
    Type {
        ui,
        ui_medium: medium(ui),
        ui_compact: ui.lh(16.0),
        small,
        small_medium: medium(small),
        body,
        body_medium: medium(body),
        text_small: ui,
        text_small_medium: medium(ui),
        text_xsmall: nav,
        text_xsmall_medium: medium(nav),
        mono: TextStyle::new(11.0, 400.0).mono().lh(16.0),
    }
}

/// A section's title: 10 semibold, sentence case.
pub fn title() -> TextStyle {
    TextStyle::new(10.0, 600.0).lh(14.0)
}

/// A page's heading: 18 medium.
pub fn heading() -> TextStyle {
    TextStyle::new(18.0, 500.0).lh(24.0)
}

/// A card's or a panel's heading (`Theme.sectionHeading`): 13 semibold before the zoom, 12.
pub fn section() -> TextStyle {
    TextStyle::new(12.0, 600.0).lh(18.0)
}

/// A move's kind glyph (`Theme.bodyLarge`): 14 before the zoom, 13.
pub fn glyph() -> TextStyle {
    TextStyle::new(13.0, 400.0).lh(18.0)
}

/// The thinker's standing: 15.
pub fn standing() -> TextStyle {
    TextStyle::new(15.0, 400.0).lh(22.0)
}

/// The `protean` wordmark on the title bar: Inter Display semibold, 18.
pub fn wordmark() -> TextStyle {
    TextStyle::new(18.0, 600.0)
        .family(Family::Named("Inter Display"))
        .lh(22.0)
}

/// The line of a reply's text, in points: the 12-point text of the page with room in each line
/// for the inline formulas that are common (a fraction, a sum, a root, a bar), so a line with
/// one is as tall as a line of words. An accent on a tall letter, an integral sign and a power
/// of a power still make their line taller, by less than a point.
pub const REPLY_LINE: f32 = 20.0;

/// The text of a reply: the page's text `ui` on the line of a reply.
pub fn reply(ui: TextStyle) -> TextStyle {
    ui.lh(REPLY_LINE)
}

/// KaTeX's math size over the text around it (`.katex { font-size: 1.21em }`).
pub const MATH_SCALE: f32 = 1.21;

/// The em of display math, in points, beside text in `body`: 14.52 beside a reply's 12.
pub fn math_size(body: TextStyle) -> f32 {
    body.size * MATH_SCALE
}

/// Machine values in the small mono: 10.
pub fn mono_small() -> TextStyle {
    TextStyle::new(10.0, 400.0).mono().lh(14.0)
}

/// The uppercase mono micro-label over a group: 9, letter-spaced.
pub fn micro() -> TextStyle {
    TextStyle::new(9.0, 400.0).mono().lh(12.0).tracking(1.1)
}

/// The kit in the Protean theme.
pub fn kit(dark: bool) -> Kit {
    let t = tokens(dark);
    let mut k = Kit::neutral(dark);
    // A press on an accent fill shows the ground through it, as the Swift primary button does.
    let through = |a: f32| t.page.alpha(a);
    k.c = Palette {
        page: t.page,
        bg_base: t.raised,
        bg_deep: t.surface,
        layer_01: t.raised,
        layer_02: t.elevated,
        layer_03: t.elevated,
        layer_04: t.elevated,
        bg_inverse: t.ink.alpha(1.0),
        bg_contrast: t.accent,
        bg_button_neutral: t.raised,
        bg_icon_button_contrast: t.accent,
        bg_accent: t.accent,
        submit_highlight: Color::TRANSPARENT,
        submit_hover: through(0.10),
        submit_fg: t.primary_ink,
        submit_icon: t.primary_ink,
        text_base: t.ink,
        text_muted: t.ink2,
        text_faint: t.muted,
        text_inverse: t.page,
        text_contrast: t.primary_ink,
        text_accent: t.accent,
        icon_base: t.ink,
        icon_muted: t.ink2,
        icon_faint: t.muted,
        icon_inverse: t.page,
        icon_contrast: t.primary_ink,
        icon_accent: t.accent,
        border_muted: t.hair,
        border_base: t.hair,
        border_strong: t.hair,
        border_focus: t.accent,
        hover: t.selection_hover,
        pressed: t.ink.alpha(0.10),
        contrast_hover: through(0.10),
        contrast_pressed: through(0.25),
        success: state(t.good, t.live, dark),
        warning: state(t.warning, t.warning, dark),
        danger: state(t.critical, t.critical, dark),
        info: state(t.accent, t.accent, dark),
        surface_base: t.raised,
        surface_weak: t.surface,
        surface_hover: t.selection_hover,
        surface_raised: t.raised,
        surface_raised_base: t.raised,
        surface_raised_hover: t.selection_hover,
        surface_float: t.elevated,
        surface_disabled: t.surface,
        border_weak: t.hair,
        border_hover: t.hair,
        border_active: t.accent,
        border_disabled: t.hair2,
        text_strong: t.ink,
        text_weak: t.ink2,
        text_invert_strong: t.primary_ink,
        icon_weaker: t.muted,
        std_border: t.hair,
        std_icon: t.ink2,
        std_icon_invert: t.primary_ink,
        std_icon_strong: t.ink,
        std_text: t.ink,
        ..k.c
    };
    // Flat faces: a hairline where the kit draws a ring and a drop.
    let line = hairline(t.hair);
    k.elevation.button_neutral = vec![line];
    k.elevation.button_contrast = Vec::new();
    k.elevation.raised = vec![drop(1.0, 3.0, 0.18), line];
    k.elevation.floating = vec![drop(6.0, 18.0, 0.28), line];
    k.elevation.overlay = vec![drop(12.0, 32.0, 0.36), line];
    k.elevation.md = vec![drop(6.0, 18.0, 0.28)];
    k.elevation = k.elevation.with_input(vec![line]);
    k.ty = type_scale();
    k.radius = Radius {
        xs: 2.0,
        sm: BADGE_RADIUS,
        md: CONTROL_RADIUS,
        lg: CONTROL_RADIUS,
        xl: PANEL_RADIUS,
    };
    k
}

/// The kit for the window's frame: the main pane is the page's ground, flat against the
/// sidebar's seam, with no card.
pub fn shell(k: &Kit) -> Kit {
    let t = tokens(k.dark);
    Kit {
        c: Palette {
            bg_base: t.page,
            ..k.c
        },
        radius: Radius {
            lg: 0.0,
            ..k.radius
        },
        ..k.clone()
    }
}

/// The kit for a session's row: the selected row takes the accent's 10% tint. The kit's rows use
/// one slot for the selected fill and for the press, so a press on a row shows the same tint.
pub fn sidebar(k: &Kit) -> Kit {
    let t = tokens(k.dark);
    Kit {
        c: Palette {
            pressed: t.accent.alpha(0.10),
            ..k.c
        },
        ..k.clone()
    }
}

/// The kit for a navigation row: `sidebar`'s kit with the title in the primary ink at the medium
/// weight, the symbol in the supporting ink, and the trailing detail (a shortcut) in the small
/// mono face.
pub fn nav(k: &Kit) -> Kit {
    let t = tokens(k.dark);
    Kit {
        c: Palette {
            text_muted: t.ink,
            ..sidebar(k).c
        },
        ty: Type {
            ui: k.ty.ui_medium,
            small: mono_small(),
            ..k.ty
        },
        ..k.clone()
    }
}

/// The kit for a text area inside a capsule: no ground, no hairline and no ring of its own, and
/// the writing size. The capsule draws them.
pub fn bare(k: &Kit) -> Kit {
    let clear = Color::TRANSPARENT;
    let mut bare = Kit {
        c: Palette {
            bg_base: clear,
            hover: clear,
            border_focus: clear,
            ..k.c
        },
        ty: Type {
            ui: k.ty.body,
            ..k.ty
        },
        ..k.clone()
    };
    bare.elevation = bare.elevation.with_input(vec![hairline(clear)]);
    bare
}

/// The kit for the send circle: a 28 point icon button takes a full radius.
pub fn round(k: &Kit) -> Kit {
    Kit {
        radius: Radius {
            md: 14.0,
            ..k.radius
        },
        ..k.clone()
    }
}

#[cfg(test)]
#[path = "theme_tests.rs"]
mod tests;
