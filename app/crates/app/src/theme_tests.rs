//! The theme's tokens against the Swift app's `Theme.swift`: each value below is copied from
//! that file (the hex, the opacity, the size at the 0.9 zoom), not from `theme.rs`.

use super::*;

/// A colour as `#rrggbbaa`.
fn hex(c: Color) -> String {
    c.hex()
}

#[test]
fn the_dark_tokens_are_the_swift_themes() {
    let t = tokens(true);
    assert_eq!(hex(t.page), "#101119ff");
    assert_eq!(hex(t.surface), "#141620ff");
    assert_eq!(hex(t.panel), "#1a1c28ff");
    assert_eq!(hex(t.raised), "#202331ff");
    assert_eq!(hex(t.elevated), "#292c3dff");
    assert_eq!(hex(t.accent), "#b7a7f7ff");
    assert_eq!(hex(t.primary_ink), "#1b1630ff");
    assert_eq!(hex(t.live), "#2f9d6bff");
    assert_eq!(hex(t.warning), "#f2b43aff");
    assert_eq!(hex(t.critical), "#e04b4bff");
    // White at 0.92, 0.62, 0.40; the hairlines at 0.08 and 0.04; the fills at 0.05 and 0.07.
    assert_eq!(hex(t.ink), "#ffffffeb");
    assert_eq!(hex(t.ink2), "#ffffff9e");
    assert_eq!(hex(t.muted), "#ffffff66");
    assert_eq!(hex(t.hair), "#ffffff14");
    assert_eq!(hex(t.hair2), "#ffffff0a");
    assert_eq!(hex(t.selection), "#ffffff0d");
    assert_eq!(hex(t.selection_hover), "#ffffff12");
}

#[test]
fn the_light_tokens_are_the_swift_themes() {
    let t = tokens(false);
    assert_eq!(hex(t.page), "#f4f3f8ff");
    assert_eq!(hex(t.surface), "#faf9fcff");
    assert_eq!(hex(t.panel), "#ffffffff");
    assert_eq!(hex(t.raised), "#ffffffff");
    assert_eq!(hex(t.elevated), "#ebe9f3ff");
    assert_eq!(hex(t.accent), "#6250a8ff");
    assert_eq!(hex(t.primary_ink), "#ffffffff");
    assert_eq!(hex(t.live), "#0f6e57ff");
    assert_eq!(hex(t.warning), "#fab219ff");
    assert_eq!(hex(t.critical), "#d03b3bff");
    assert_eq!(hex(t.ink), "#000000eb");
    assert_eq!(hex(t.ink2), "#0000009e");
    assert_eq!(hex(t.hair), "#00000014");
}

#[test]
fn the_kit_draws_in_the_theme() {
    for dark in [true, false] {
        let (k, t) = (kit(dark), tokens(dark));
        assert_eq!(k.dark, dark);
        // The grounds: the sidebar's region, a field, a popup.
        assert_eq!(k.c.bg_deep, t.surface);
        assert_eq!(k.c.bg_base, t.raised);
        assert_eq!(k.c.layer_01, t.raised);
        // The inks and the hairline.
        assert_eq!(k.c.text_base, t.ink);
        assert_eq!(k.c.text_muted, t.ink2);
        assert_eq!(k.c.text_faint, t.muted);
        assert_eq!(k.c.border_muted, t.hair);
        // The primary button is the accent with its own ink; focus is the accent.
        assert_eq!(k.c.bg_icon_button_contrast, t.accent);
        assert_eq!(k.c.bg_contrast, t.accent);
        assert_eq!(k.c.submit_fg, t.primary_ink);
        assert_eq!(k.c.border_focus, t.accent);
        // Hover is the grey fill, never the accent.
        assert_eq!(k.c.hover, t.selection_hover);
        // The status set.
        assert_eq!(k.c.success.icon, t.live);
        assert_eq!(k.c.warning.icon, t.warning);
        assert_eq!(k.c.danger.icon, t.critical);
    }
}

#[test]
fn the_type_and_the_radii_are_at_the_zoom() {
    let k = kit(true);
    // 13 → 12, 11 → 10, 14 → 13, 12 → 11 at the 0.9 zoom.
    assert_eq!(k.ty.ui.size, 12.0);
    assert_eq!(k.ty.ui_medium.weight, 500.0);
    assert_eq!(k.ty.small.size, 10.0);
    assert_eq!(k.ty.body.size, 13.0);
    assert_eq!(k.ty.text_xsmall.size, 11.0);
    assert_eq!(k.ty.mono.size, 11.0);
    assert_eq!(heading().size, 18.0);
    assert_eq!(standing().size, 15.0);
    assert_eq!(micro().size, 9.0);
    assert_eq!(micro().tracking, 1.1);
    // sectionHeading 13 semibold → 12; bodyLarge 14 → 13.
    assert_eq!((section().size, section().weight), (12.0, 600.0));
    assert_eq!(glyph().size, 13.0);
    // The column and the panel's head keep their Swift widths; the status row 28 → 25, the head
    // 40 → 36.
    assert_eq!((READING_WIDTH, STATUS_ROW, PANEL_HEAD), (792.0, 25.0, 36.0));
    assert_eq!(
        (REPLY_LINE, reply(kit(true).ty.ui).line_height),
        (20.0, 20.0)
    );
    // 8 → 7 and 12 → 11; the badge stays 4.
    assert_eq!(k.radius.md, 7.0);
    assert_eq!(k.radius.xl, 11.0);
    assert_eq!(k.radius.sm, 4.0);
    assert_eq!(
        (S1, S2, S3, S4, S5, INSET),
        (4.0, 7.0, 14.0, 22.0, 29.0, 11.0)
    );
    // Display math at KaTeX's 1.21 em beside a reply's 12 (the Swift app has no math).
    assert_eq!(MATH_SCALE, 1.21);
    assert!((math_size(k.ty.ui) - 14.52).abs() < 1e-4);
}

#[test]
fn each_changed_kit_changes_only_its_own_slots() {
    let k = kit(true);
    let t = tokens(true);
    let frame = shell(&k);
    assert_eq!(frame.c.bg_base, t.page);
    assert_eq!(frame.radius.lg, 0.0);
    assert_eq!(frame.c.text_base, k.c.text_base);
    assert_eq!(sidebar(&k).c.pressed, t.accent.alpha(0.10));
    assert_eq!(sidebar(&k).c.hover, k.c.hover);
    assert_eq!(nav(&k).c.text_muted, t.ink);
    assert_eq!(nav(&k).c.icon_muted, t.ink2);
    let inside = bare(&k);
    assert_eq!(inside.c.bg_base, Color::TRANSPARENT);
    assert_eq!(inside.c.border_focus, Color::TRANSPARENT);
    assert_eq!(inside.ty.ui.size, 13.0);
    assert_eq!(inside.c.text_base, k.c.text_base);
    assert_eq!(round(&k).radius.md, 14.0);
}

#[test]
fn the_fonts_are_the_six_registered_files() {
    assert_eq!(FONTS.len(), 6);
    // A TrueType file starts with the version 1.0 tag.
    for font in FONTS {
        assert_eq!(&font[..4], &[0, 1, 0, 0]);
    }
    assert_eq!(FAMILIES.0, "Inter");
    assert!(FAMILIES.1.starts_with("Geist Mono"));
}

/// The WCAG contrast of two colours.
fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (a.luminance(), b.luminance());
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn the_remaining_tokens_are_the_swift_themes() {
    let (d, l) = (tokens(true), tokens(false));
    assert_eq!(hex(d.good), "#22b35aff");
    assert_eq!(hex(l.good), "#0ca30cff");
    assert_eq!(hex(d.serious), "#ec835aff");
    assert_eq!(hex(l.serious), "#ec835aff");
    assert_eq!(hex(l.muted), "#00000066");
    assert_eq!(hex(l.hair2), "#0000000a");
    assert_eq!(hex(l.selection), "#0000000d");
    assert_eq!(hex(l.selection_hover), "#00000012");
}

#[test]
fn a_status_hue_as_text_reads_on_the_page_and_on_a_raised_face() {
    for dark in [true, false] {
        let (k, t) = (kit(dark), tokens(dark));
        let inks = [
            ("success", k.c.success.fg),
            ("warning", k.c.warning.fg),
            ("danger", k.c.danger.fg),
            ("serious", readable(t.serious, dark)),
        ];
        for (name, ink) in inks {
            for (ground, face) in [("page", t.page), ("raised", t.raised)] {
                let ratio = contrast(ink, face);
                assert!(
                    ratio >= 4.5,
                    "{name} text on the {ground} ground reads at {ratio:.2}:1 (dark: {dark})"
                );
            }
        }
        // The dot and the border keep the hue itself.
        assert_eq!(k.c.warning.icon, t.warning);
        assert_eq!(k.c.danger.icon, t.critical);
        assert_eq!(k.c.success.icon, t.live);
    }
}

#[test]
fn a_hue_that_reads_is_left_as_it_is() {
    let t = tokens(true);
    assert_eq!(readable(t.warning, true), t.warning);
}

/// `ink` as it shows over the opaque `ground`: the window blends in sRGB (gamma) space, as Rune's
/// apps do by default (`App::srgb_blend`).
fn over(ink: Color, ground: Color) -> Color {
    let encode = |c: f32| {
        if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    };
    let decode = |c: f32| {
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let mix = |i: f32, g: f32| decode(encode(g) + (encode(i) - encode(g)) * ink.a);
    Color {
        r: mix(ink.r, ground.r),
        g: mix(ink.g, ground.g),
        b: mix(ink.b, ground.b),
        a: 1.0,
    }
}

#[test]
fn the_chats_supporting_ink_reads_on_the_composer_and_the_panel() {
    // The chat field is the thought bar's own (`bare`): the operator's fix of 2026-11-11 took out
    // a brighter placeholder, which read as typed text under the caret. The meta line, the
    // reason and the bound line keep the supporting ink, which reads at 4.5:1. The panel is on the
    // page's ground; the sidebar keeps the surface.
    for dark in [true, false] {
        let (k, t) = (kit(dark), tokens(dark));
        for face in [t.raised, t.page, t.surface] {
            let ratio = contrast(over(k.c.text_muted, face), face);
            assert!(ratio >= 4.5, "muted reads at {ratio:.2}:1 (dark: {dark})");
        }
    }
}

#[test]
fn the_session_pages_inks_read_on_the_page_ground() {
    // The toolbar, the flow, the foot and the side panel share the page's ground. Each ink that
    // their text takes reads at 4.5:1 on it, in both themes.
    for dark in [true, false] {
        let (k, t) = (kit(dark), tokens(dark));
        let inks = [
            ("primary", k.c.text_base),
            ("supporting", k.c.text_muted),
            ("accent", k.c.text_accent),
            ("success", k.c.success.fg),
            ("warning", k.c.warning.fg),
            ("danger", k.c.danger.fg),
            ("info", k.c.info.fg),
        ];
        for (name, ink) in inks {
            let ratio = contrast(over(ink, t.page), t.page);
            assert!(
                ratio >= 4.5,
                "{name} text on the page reads at {ratio:.2}:1 (dark: {dark})"
            );
        }
    }
}
