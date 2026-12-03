//! The engine: the ten formulas of the math spike are set, a broken formula is refused and nothing
//! panics, no glyph needs a system font, the ink is the theme's, the cache gives the same raster
//! for the same key, and a wide raster is cut into tiles under 1,024 pixels a side. The timing
//! runs by hand, in a release build:
//! `cargo test --release -p protean-rune math_timing -- --ignored --nocapture`.

use super::*;
use crate::scenes::math::{BROKEN, FORMULAS, WIDE};

const EM: f32 = 14.52;

fn ink(dark: bool) -> Ink {
    Ink::of(theme::tokens(dark).ink)
}

fn set_or_why(source: &str) -> Formula {
    match draw(source, EM, ink(true), 2.0) {
        Drawn::Set(f) => f,
        Drawn::Refused(why) => panic!("{source}: refused: {why}"),
    }
}

#[test]
fn the_ten_formulas_of_the_record_are_set() {
    for source in FORMULAS {
        let f = set_or_why(source);
        assert!(
            f.width > 4.0 && f.height > 4.0,
            "{source}: {} by {}",
            f.width,
            f.height
        );
        // The size in points is the raster at the scale: one pixel of the raster to one of the
        // screen.
        assert_eq!(f.size[0] as f32, f.width * 2.0);
        assert_eq!(f.size[1] as f32, f.height * 2.0);
        assert!(f.baseline > 0.0 && f.baseline < f.height, "{source}");
        // Each fits the chat panel's column at twice the scale, so each is one tile.
        assert!(f.width < 392.0, "{source}: {} points wide", f.width);
        assert_eq!(f.tiles.len(), 1, "{source}");
        assert_eq!(f.tiles[0].pixels.size(), (f.size[0], f.size[1]));
    }
}

#[test]
fn a_formula_is_in_the_themes_ink_and_an_overlap_never_shows_darker() {
    for dark in [true, false] {
        let ink = ink(dark);
        // The root's sign and its bar overlap in the integral's right side.
        let raster = rasterize(FORMULAS[2], EM, ink, 2.0).expect("the integral is set");
        let inked: Vec<&[u8; 4]> = raster
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] > 0)
            .collect();
        assert!(inked.len() > 100, "the formula has ink");
        let most = inked.iter().map(|p| p[3]).max().unwrap_or(0);
        assert_eq!(
            most,
            (ink.alpha * 255.0).round() as u8,
            "the ink's own opacity at most"
        );
        let pole = if dark { 255 } else { 0 };
        assert!(
            inked
                .iter()
                .filter(|p| p[3] == most)
                .all(|p| p[..3] == [pole, pole, pole]),
            "a solid pixel is the theme's ink"
        );
    }
}

#[test]
fn a_formula_that_does_not_parse_is_refused_and_nothing_panics() {
    let Drawn::Refused(why) = draw(BROKEN, EM, ink(true), 2.0) else {
        panic!("{BROKEN} is refused");
    };
    assert!(!why.is_empty());
    let bad = [
        "",
        "{",
        "}",
        r"\left(",
        r"\right)",
        r"\begin{pmatrix} a",
        r"\end{aligned}",
        r"\notacommand{x}",
        "x^^",
        r"\frac",
        r"\sqrt[",
        "&&&",
        r"\\\\\\",
        r"\text{",
        "\u{0}",
        r"\hspace{-1000em}",
        r"\color{",
        r"\def\a{\a}\a",
        r"\newcommand{\x}{\x\x}\x",
    ];
    for source in bad {
        let _ = draw(source, EM, ink(true), 2.0);
    }
    // Deep nesting and a long source come back too.
    let deep = format!("{}x{}", "{".repeat(400), "}".repeat(400));
    let _ = draw(&deep, EM, ink(true), 2.0);
    let long = "x+".repeat(MAX_SOURCE);
    assert!(matches!(draw(&long, EM, ink(true), 2.0), Drawn::Refused(_)));
    // A raster past the bounds is refused, not made.
    assert!(matches!(
        draw(r"\rule{100000em}{1em}", EM, ink(true), 2.0),
        Drawn::Refused(_)
    ));
    // No size, no formula.
    assert!(matches!(draw("x", 0.0, ink(true), 2.0), Drawn::Refused(_)));
    assert!(matches!(
        draw("x", EM, ink(true), f32::NAN),
        Drawn::Refused(_)
    ));
}

#[test]
fn a_glyph_outside_the_math_fonts_is_refused_so_no_system_font_is_read() {
    for source in [r"\text{日本}", r"\text{😀}", "日"] {
        assert!(
            matches!(draw(source, EM, ink(true), 2.0), Drawn::Refused(_)),
            "{source} would need a system font"
        );
    }
    // Latin text and the blackboard letters are in the faces.
    assert!(matches!(
        draw(r"\text{for all } x \in \mathbb{R}", EM, ink(true), 2.0),
        Drawn::Set(_)
    ));
}

#[test]
fn the_cache_gives_the_same_raster_for_the_same_key() {
    let a = drawn(FORMULAS[1], EM, true);
    let b = drawn(FORMULAS[1], EM, true);
    assert!(Rc::ptr_eq(&a, &b), "the same key: the same raster");
    if let (Drawn::Set(a), Drawn::Set(b)) = (&*a, &*b) {
        assert_eq!(
            a.tiles[0].pixels.size(),
            b.tiles[0].pixels.size(),
            "one raster"
        );
    }
    // Another theme, size or scale is another raster.
    assert!(!Rc::ptr_eq(&a, &drawn(FORMULAS[1], EM, false)));
    assert!(!Rc::ptr_eq(&a, &drawn(FORMULAS[1], EM + 1.0, true)));
    let before = scale();
    set_scale(1.0);
    let one = drawn(FORMULAS[1], EM, true);
    set_scale(before);
    assert!(!Rc::ptr_eq(&a, &one));
    let (Drawn::Set(two), Drawn::Set(one)) = (&*a, &*one) else {
        panic!("both are set");
    };
    assert!(two.size[0] > one.size[0], "more pixels at the higher scale");
    assert!(
        (two.width - one.width).abs() <= 1.0,
        "the same size in points"
    );
    // A refused formula is kept too.
    let refused = drawn(BROKEN, EM, true);
    assert!(Rc::ptr_eq(&refused, &drawn(BROKEN, EM, true)));
    // The bounds hold: more formulas than the entry bound keep the cache inside it.
    for k in 0..(CACHE_ENTRIES + 8) {
        let _ = drawn(&format!("x_{{{k}}}"), EM, true);
    }
    CACHE.with_borrow(|c| {
        assert!(c.entries.len() <= CACHE_ENTRIES);
        assert!(c.bytes <= CACHE_BYTES);
        let counted: usize = c.entries.values().map(|(d, _)| d.bytes()).sum();
        assert_eq!(c.bytes, counted, "the byte count follows the entries");
    });
}

#[test]
fn a_wide_raster_is_cut_into_tiles_under_1024_pixels_a_side() {
    let f = set_or_why(WIDE);
    assert!(
        f.size[0] > ATLAS_SIDE,
        "wider than an atlas page: {:?}",
        f.size
    );
    assert!(f.tiles.len() > 1);
    let mut area = 0u64;
    for t in &f.tiles {
        assert!(t.size[0] <= 720 && t.size[1] <= 256, "{:?}", t.size);
        assert!(t.size[0] < ATLAS_SIDE && t.size[1] < ATLAS_SIDE);
        assert_eq!(t.pixels.size(), (t.size[0], t.size[1]));
        area += u64::from(t.size[0]) * u64::from(t.size[1]);
    }
    assert_eq!(
        area,
        u64::from(f.size[0]) * u64::from(f.size[1]),
        "covered once"
    );
    // The places reach from the formula's left edge to its right edge.
    assert!(f.tiles.iter().any(|t| t.place[0] == 0.0));
    assert!(
        f.tiles
            .iter()
            .any(|t| (t.place[0] + t.place[2] - 1.0).abs() < 1e-6)
    );
}

#[test]
fn the_cache_key_separates_a_formula_in_a_line_from_one_on_its_own_line() {
    let source = r"\frac{a+b}{2}";
    let display = drawn(source, EM, true);
    let inline = drawn_inline(source, EM, true);
    assert!(!Rc::ptr_eq(&display, &inline), "two styles: two rasters");
    assert!(Rc::ptr_eq(&inline, &drawn_inline(source, EM, true)));
    let (Drawn::Set(display), Drawn::Set(inline)) = (&*display, &*inline) else {
        panic!("both are set");
    };
    // The text style sets the fraction smaller, to sit in a line.
    assert!(
        inline.height < display.height,
        "{} against {}",
        inline.height,
        display.height
    );
}

#[test]
fn an_inline_formula_is_one_picture_of_its_pixels_at_the_scale_with_its_baseline_inside() {
    for source in [
        r"\frac{a+b}{2}",
        "x^2",
        r"\alpha_i",
        "x",
        r"\sum_{k=1}^{n} k",
    ] {
        for scale in [1.0, 2.0] {
            let Drawn::Set(f) = draw_as(Style::Text, source, EM, ink(true), scale) else {
                panic!("{source} is set");
            };
            assert_eq!(f.width, f.size[0] as f32 / scale, "{source}");
            assert_eq!(f.height, f.size[1] as f32 / scale, "{source}");
            assert!(f.baseline > 0.0 && f.baseline < f.height, "{source}");
            assert_eq!(f.tiles.len(), 1);
            assert!(f.in_line().is_some(), "{source}: a picture for a line");
        }
    }
    // The bottom ink of an x sits on its baseline: within one point, at twice the scale.
    let x = rasterize_as(Style::Text, "x", EM, ink(true), 2.0).expect("x is set");
    let width = x.size[0] as usize;
    let rows: Vec<&[u8]> = x.rgba.chunks(width * 4).collect();
    let bottom = rows
        .iter()
        .rposition(|row| row.chunks(4).any(|p| p[3] >= 128))
        .expect("x has ink");
    let ink_bottom = (bottom + 1) as f32 / 2.0;
    assert!(
        (ink_bottom - x.baseline).abs() <= 1.0,
        "ink to {ink_bottom} points, baseline {}",
        x.baseline
    );
    // A raster in tiles is no picture for a line.
    let Drawn::Set(wide) = draw_as(Style::Text, WIDE, EM, ink(true), 3.0) else {
        panic!("the wide formula is set");
    };
    assert!(wide.tiles.len() > 1);
    assert!(wide.in_line().is_none());
}

#[test]
#[ignore = "a timing: run by hand in a release build"]
fn math_timing() {
    let ink = ink(true);
    // The first pass reads the fonts.
    for source in FORMULAS {
        let _ = draw(source, EM, ink, 2.0);
    }
    let mut runs = Vec::new();
    for _ in 0..5 {
        let start = std::time::Instant::now();
        for _ in 0..5 {
            for source in FORMULAS {
                assert!(matches!(draw(source, EM, ink, 2.0), Drawn::Set(_)));
            }
        }
        runs.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    let mut sorted = runs.clone();
    sorted.sort_by(f64::total_cmp);
    let median = sorted[sorted.len() / 2];
    println!(
        "MATH_TIMING 10 formulas x 5, laid out and rasterized at 2x: runs {runs:.2?} ms, median {median:.2} ms"
    );
    if cfg!(debug_assertions) {
        panic!("run the timing in a release build");
    }
    assert!(median < 50.0, "50 formulas in {median:.2} ms");
}
