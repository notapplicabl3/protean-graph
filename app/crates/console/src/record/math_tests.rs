//! The math pass: each delimiter form, the price rule, no math in code, the source as the reply
//! wrote it, a formula that a stream has not closed yet, and the image sources.

use super::*;

fn kinds(p: &Prepared) -> Vec<(Kind, Delimiter, &str)> {
    p.formulas
        .iter()
        .map(|f| (f.kind, f.delimiter, f.source.as_str()))
        .collect()
}

#[test]
fn each_delimiter_form_is_found() {
    let p = prepare(
        "Display:\n\n\\[ a^2 + b^2 = c^2 \\]\n\nand\n\n$$\\sum_k k$$\n\nInline \\(x_1\\) and $y^2$.",
        false,
    );
    assert_eq!(
        kinds(&p),
        [
            (Kind::Display, Delimiter::Brackets, " a^2 + b^2 = c^2 "),
            (Kind::Display, Delimiter::Dollars, "\\sum_k k"),
            (Kind::Inline, Delimiter::Parens, "x_1"),
            (Kind::Inline, Delimiter::Dollar, "y^2"),
        ]
    );
    // A display formula is an image of its own, its alt the formula as written; an inline one is
    // a code span of the formula as written.
    assert_eq!(
        p.markdown,
        "Display:\n\n![\\\\\\[ a\\^2 \\+ b\\^2 \\= c\\^2 \\\\\\]](protean-math-0:0)\n\nand\n\n\
         ![\\$\\$\\\\sum\\_k k\\$\\$](protean-math-0:1)\n\nInline `\\(x_1\\)` and `$y^2$`."
    );
    assert_eq!(p.formulas[0].written, "\\[ a^2 + b^2 = c^2 \\]");
    assert_eq!(p.formulas[3].written, "$y^2$");
    // The image sources name the display formulas only.
    assert_eq!(p.display("protean-math-0:1").map(|(n, _)| n), Some(1));
    assert_eq!(p.display("protean-math-0:2"), None, "an inline formula");
    assert_eq!(p.display("protean-math-0:9"), None);
    assert_eq!(p.display("https://example.com/a.png"), None);
}

#[test]
fn a_display_formula_over_lines_keeps_its_rows() {
    let text = "The steps:\n$$\n\\begin{aligned} f(x) &= (x+1)^2 \\\\\n&= x^2 + 2x + 1 \\end{aligned}\n$$\nso it holds.";
    let p = prepare(text, false);
    assert_eq!(p.formulas.len(), 1);
    assert_eq!(
        p.formulas[0].source,
        "\n\\begin{aligned} f(x) &= (x+1)^2 \\\\\n&= x^2 + 2x + 1 \\end{aligned}\n"
    );
    // One line in the markdown, between the text before it and after it.
    let lines: Vec<&str> = p.markdown.lines().collect();
    assert_eq!(lines.len(), 3, "{:?}", p.markdown);
    assert_eq!(lines[0], "The steps:");
    assert!(lines[1].starts_with("![\\$\\$ \\\\begin\\{aligned\\}"));
    assert_eq!(lines[2], "so it holds.");
    // In a block quote, a later line loses its quote mark.
    let quoted = prepare("> $$\n> x^2\n> $$\n", false);
    assert_eq!(quoted.formulas[0].source, "\nx^2\n");
    assert!(
        quoted
            .markdown
            .starts_with("> ![\\$\\$ x\\^2 \\$\\$](protean-math-0:0)")
    );
}

#[test]
fn the_source_is_the_replys_own_text() {
    // The markdown parser would take `\\`, `\{` and `\,` as escapes; the pass keeps them.
    let source = r"\begin{pmatrix} a & b \\ c & d \end{pmatrix} \{x\} \, dx";
    let p = prepare(&format!("\\[{source}\\]"), false);
    assert_eq!(p.formulas[0].source, source);
    let p = prepare(r"Euler: \(e^{i\pi}+1=0\).", false);
    assert_eq!(p.formulas[0].source, r"e^{i\pi}+1=0");
    assert_eq!(p.markdown, r"Euler: `\(e^{i\pi}+1=0\)`.");
    // A backtick in a formula widens its code span.
    let p = prepare("$a`b$ and \\(`x\\)", false);
    assert_eq!(p.markdown, "``$a`b$`` and ``\\(`x\\)``");
}

#[test]
fn a_price_is_text() {
    for text in [
        "It costs $5 and $10 today.",
        "From $5 to $10.",
        "Pick $5/$10 or $20.",
        "Two prices: $5$ and $12.50$.",
        "A tip of $ 5 $ is fine.",
        "$x$5 is not math: a digit follows the closer.",
        "An escaped \\$x\\$ is text.",
        "One $ alone.",
    ] {
        let p = prepare(text, false);
        assert!(p.formulas.is_empty(), "{text}: {:?}", p.formulas);
        assert_eq!(p.markdown, text);
    }
    // A single `$` pair does not cross a line.
    assert!(prepare("Costs $a\nand b$ here.", false).formulas.is_empty());
    // A body with a letter or a backslash is math.
    let p = prepare("Let $n = 5$ and $2\\pi$ and $3x$.", false);
    assert_eq!(p.formulas.len(), 3);
}

#[test]
fn math_inside_code_is_not_math() {
    let text = "Run `echo $HOME and $PATH` or ``a $x$ b``.\n\n```tex\n$$x^2$$ and \\(y\\)\n```\n\n    $$indented$$\n\nThen $z$.";
    let p = prepare(text, false);
    assert_eq!(kinds(&p), [(Kind::Inline, Delimiter::Dollar, "z")]);
    assert_eq!(
        p.markdown,
        "Run `echo $HOME and $PATH` or ``a $x$ b``.\n\n```tex\n$$x^2$$ and \\(y\\)\n```\n\n    $$indented$$\n\nThen `$z$`."
    );
    // An open fence at the end of a stream holds no math either.
    let p = prepare("Look:\n\n```\n$$x", true);
    assert!(p.formulas.is_empty());
}

#[test]
fn an_escaped_delimiter_opens_nothing() {
    // `\\(` is a backslash and a parenthesis, not math.
    let p = prepare(r"A path C:\\(dir\\) and \\[1\\].", false);
    assert!(p.formulas.is_empty(), "{:?}", p.formulas);
    // Three backslashes: a backslash, then an opener.
    let p = prepare(r"\\\(x\)", false);
    assert_eq!(kinds(&p), [(Kind::Inline, Delimiter::Parens, "x")]);
    // A closer after an escaped backslash is the closer.
    let p = prepare(r"\[ a \\\]", false);
    assert_eq!(p.formulas[0].source, r" a \\");
    // Empty math is text.
    assert!(prepare("$$ $$ and \\[\\]", false).formulas.is_empty());
}

#[test]
fn a_delimiter_that_is_not_part_of_a_formula_keeps_its_backslash() {
    // The markdown parser takes `\(` as an escaped parenthesis, so the pass doubles the
    // backslash: the screen shows the two characters as the reply wrote them.
    let text = "A lone \\(x + 1 here.\n\nA lone \\) there.\n\nThen \\[ y\n\nand \\] at last.";
    let p = prepare(text, false);
    assert!(p.formulas.is_empty(), "{:?}", p.formulas);
    assert_eq!(
        p.markdown,
        "A lone \\\\(x + 1 here.\n\nA lone \\\\) there.\n\nThen \\\\[ y\n\nand \\\\] at last."
    );
    // While a reply streams, an inline span with no closer yet shows as its source.
    assert_eq!(
        prepare(r"So \(\frac{2+6}", true).markdown,
        r"So \\(\frac{2+6}"
    );
    // Three backslashes: an escaped backslash, then an opener that keeps its own.
    assert_eq!(prepare(r"\\\( alone", false).markdown, r"\\\\( alone");
    // Empty math is text, with its backslashes.
    assert_eq!(
        prepare(r"\(\) and \[\]", false).markdown,
        r"\\(\\) and \\[\\]"
    );
    // A formula keeps its own delimiters; a lone opener after it is doubled.
    assert_eq!(prepare(r"\(x\) and \(", false).markdown, r"`\(x\)` and \\(");
    // A pair of backslashes is text as written, and code is literal already.
    for literal in [
        r"A path C:\\(dir\\) and \\[1\\].",
        "Run `\\(` here.\n\n```\n\\[ x\n```\n\n    \\)",
        r"An escaped \$x\$ is text.",
    ] {
        assert_eq!(prepare(literal, false).markdown, literal);
    }
    // A display opener at the end of a stream is a formula that is arriving, not text.
    let open = prepare("So \\[x +", true);
    assert_eq!(open.formulas[0].kind, Kind::Open);
    assert_eq!(open.markdown, "So ![\\\\\\[x \\+](protean-math-0:0)");
}

#[test]
fn a_display_formula_still_arriving_is_open_and_closes_whole() {
    let arriving = "The sum:\n\n$$\n\\sum_{k=1}^{n} k = \\frac{n(n+1)}";
    let p = prepare(arriving, true);
    assert_eq!(p.formulas.len(), 1);
    assert_eq!(p.formulas[0].kind, Kind::Open);
    assert_eq!(
        p.formulas[0].written,
        "$$\n\\sum_{k=1}^{n} k = \\frac{n(n+1)}"
    );
    assert!(p.markdown.starts_with("The sum:\n\n![\\$\\$ \\\\sum"));
    assert_eq!(p.display(&p.src(0)).map(|(_, f)| f.kind), Some(Kind::Open));
    // Its closer comes: it is set math.
    let closed = prepare(&format!("{arriving}{{2}}\n$$\n"), true);
    assert_eq!(closed.formulas[0].kind, Kind::Display);
    assert_eq!(
        closed.formulas[0].source,
        "\n\\sum_{k=1}^{n} k = \\frac{n(n+1)}{2}\n"
    );
    // `\[` arrives the same way.
    assert_eq!(prepare("So \\[x +", true).formulas[0].kind, Kind::Open);
    // A complete reply has no open formula: the opener is text.
    let done = prepare(arriving, false);
    assert!(done.formulas.is_empty());
    assert_eq!(done.markdown, arriving);
    // A blank line after the opener ends its chance, also in a stream.
    assert!(prepare("$$ x\n\nmore", true).formulas.is_empty());
    // An inline opener with no closer stays text in a stream.
    assert!(prepare("Here \\(x +", true).formulas.is_empty());
}

#[test]
fn the_image_scheme_is_never_the_replys_own() {
    let text = "An image ![a](protean-math-0:0) and $$x$$";
    let p = prepare(text, false);
    assert_eq!(p.src(0), "protean-math-1:0");
    assert!(p.markdown.contains("![a](protean-math-0:0)"));
    assert_eq!(p.display("protean-math-0:0"), None, "the reply's own image");
    assert!(p.display("protean-math-1:0").is_some());
}

#[test]
fn nothing_panics_on_any_input() {
    let texts = [
        "",
        "$",
        "$$",
        "\\",
        "\\(",
        "\\[",
        "`",
        "``$x$",
        "$`$`",
        "é$é$é",
        "\\é",
        "$$\n",
        "\\[\n>\n",
        "> \\(a\n> b\\)",
        "日本$x$語",
        "$\u{0}$",
        "\\\\\\",
        "$$$$$$",
        "$a$$b$",
    ];
    for text in texts {
        for streaming in [false, true] {
            let p = prepare(text, streaming);
            assert!(p.formulas.len() <= text.len());
        }
    }
}

#[test]
fn a_closed_inline_span_becomes_an_image_that_stays_in_its_line() {
    let p = prepare(
        "The mean is \\(\\frac{a+b}{2}\\), and $x^2$ too.\n\n$$\\sum_k k$$",
        false,
    );
    let mut heard = Vec::new();
    let set = p.set_inline(|n, f| {
        heard.push((n, f.source.clone()));
        true
    });
    // Only the inline formulas are asked, in order; the display one stays its block image.
    assert_eq!(
        heard,
        [(0, "\\frac{a+b}{2}".to_string()), (1, "x^2".to_string())]
    );
    assert_eq!(
        set,
        "The mean is ![\\\\frac\\{a\\+b\\}\\{2\\}](inline:protean-math-0:0), and \
         ![x\\^2](inline:protean-math-0:1) too.\n\n![\\$\\$\\\\sum\\_k k\\$\\$](protean-math-0:2)"
    );
    // The source names the inline formula; a display source and a reply's own do not.
    assert_eq!(
        p.inline("inline:protean-math-0:1")
            .map(|(n, f)| (n, f.kind)),
        Some((1, Kind::Inline))
    );
    assert_eq!(p.inline_src(0), "inline:protean-math-0:0");
    assert_eq!(
        p.inline("inline:protean-math-0:2"),
        None,
        "a display formula"
    );
    assert_eq!(p.inline("protean-math-0:0"), None);
    assert_eq!(p.inline("inline:0"), None, "a reply's own inline image");
    assert_eq!(p.display("inline:protean-math-0:0"), None);
    // With nothing set, the markdown is the pass's own: each inline formula a code span.
    assert_eq!(p.set_inline(|_, _| false), p.markdown);
    // The scheme guard holds for inline images too.
    let own = prepare("![a](inline:protean-math-0:0) and $y$", false);
    assert_eq!(own.inline_src(0), "inline:protean-math-1:0");
    assert_eq!(own.inline("inline:protean-math-0:0"), None);
}

#[test]
fn an_open_inline_span_stays_text_until_it_closes() {
    let open = "The mean is \\(\\frac{a+b}{2}";
    let p = prepare(open, true);
    assert!(p.formulas.is_empty());
    // Plain text: its source, with a second backslash so that the screen shows the opener.
    assert_eq!(
        p.set_inline(|_, _| true),
        "The mean is \\\\(\\frac{a+b}{2}",
        "plain text, as written"
    );
    let closed = prepare(&format!("{open}\\) here"), true);
    assert_eq!(
        closed.set_inline(|_, _| true),
        "The mean is ![\\\\frac\\{a\\+b\\}\\{2\\}](inline:protean-math-0:0) here"
    );
    // A `$` that has no closer yet is text too.
    assert_eq!(prepare("So $x +", true).set_inline(|_, _| true), "So $x +");
}

#[test]
fn a_price_and_math_in_code_stay_text_when_formulas_are_set() {
    let text = "It costs $5 and $10 today.";
    assert_eq!(prepare(text, false).set_inline(|_, _| true), text);
    let code = "Run `echo $HOME and $PATH` or ``a $x$ b``.\n\n```tex\n$$x^2$$ and \\(y\\)\n```\n\nThen $z$.";
    assert_eq!(
        prepare(code, false).set_inline(|_, _| true),
        "Run `echo $HOME and $PATH` or ``a $x$ b``.\n\n```tex\n$$x^2$$ and \\(y\\)\n```\n\nThen ![z](inline:protean-math-0:0)."
    );
}

#[test]
fn a_formula_that_is_not_drawn_or_sits_in_a_table_stays_its_code_span() {
    // The app refuses the first (the engine refused it, or it is too wide) and sets the second.
    let p = prepare("Wide \\(a+b\\) and small $c$.", false);
    assert_eq!(
        p.set_inline(|n, _| n == 1),
        "Wide `\\(a+b\\)` and small ![c](inline:protean-math-0:1)."
    );
    // A table's cells draw an image's alt text, so a formula in a table is not asked.
    for table in [
        "| a | b |\n|---|---|\n| $x$ | \\(y\\) |",
        "> | a |\n> |:-:|\n> | $x$ |",
    ] {
        let p = prepare(table, false);
        assert!(!p.formulas.is_empty(), "{table}");
        let mut asked = false;
        let set = p.set_inline(|_, _| {
            asked = true;
            true
        });
        assert!(!asked, "{table}");
        assert_eq!(set, p.markdown);
    }
    // A paragraph after the table's blank line is asked again.
    let p = prepare("| a |\n|---|\n| $x$ |\n\nThen $y$.", false);
    assert!(
        p.set_inline(|_, _| true)
            .ends_with("Then ![y](inline:protean-math-0:1).")
    );
}

#[test]
fn an_inline_formula_fits_the_column_and_512_points() {
    assert!(fits_inline(40.0, 20.0, 392.0));
    assert!(!fits_inline(400.0, 20.0, 392.0), "wider than the column");
    assert!(fits_inline(512.0, 20.0, 900.0));
    assert!(!fits_inline(512.5, 20.0, 900.0), "wider than 512 points");
    assert!(!fits_inline(40.0, 512.5, 900.0), "taller than 512 points");
    assert!(fits_inline(500.0, 20.0, f32::INFINITY));
    assert!(!fits_inline(600.0, 20.0, f32::INFINITY));
    assert!(!fits_inline(f32::NAN, 20.0, 392.0));
    assert!(!fits_inline(40.0, f32::INFINITY, 392.0));
    assert!(!fits_inline(40.0, 20.0, -1.0));
    assert_eq!(
        INLINE_MOST * 2.0,
        1024.0,
        "inside an atlas page at twice the scale"
    );
}

#[test]
fn a_formula_must_fit_the_line_of_the_list_item_or_quote_that_holds_it() {
    let text = "Plain $x$.\n\n- One $x$\n  - Two $x$\n\n> Quoted $x$\n\n> - Quoted item $x$";
    let p = prepare(text, false);
    let at = |lists, quotes| Nesting { lists, quotes };
    let nestings: Vec<Nesting> = (0..5).map(|n| p.nesting(n)).collect();
    assert_eq!(nestings, [at(0, 0), at(1, 0), at(2, 0), at(0, 1), at(1, 1)]);
    // The kit's indents: 32 points a list, 2 and 12 a quote.
    assert_eq!(at(2, 0).indent(), 64.0);
    assert_eq!(at(0, 1).indent(), 14.0);
    assert_eq!(at(1, 1).indent(), 46.0);
    // A formula of nearly the column's width fits a plain paragraph only.
    let column = 392.0;
    let near = column - 10.0;
    assert!(p.fits(0, near, 14.0, column), "a plain paragraph");
    for n in 1..5 {
        assert!(
            !p.fits(n, near, 14.0, column),
            "formula {n}: {:?}",
            p.nesting(n)
        );
    }
    // A small one fits all of them.
    for n in 0..5 {
        assert!(p.fits(n, 20.0, 14.0, column), "formula {n}");
    }
    // The bounds of `fits_inline` stay.
    assert!(!p.fits(0, 513.0, 14.0, f32::INFINITY));
    assert!(p.fits(2, 500.0, 14.0, f32::INFINITY));
    assert!(!p.fits(9, 20.0, 14.0, -1.0), "no room");
}

#[test]
fn setting_formulas_never_panics_on_any_input() {
    let texts = [
        "",
        "$",
        "\\(",
        "$a$$b$",
        "é$é$é",
        "日本$x$語",
        "> \\(a\n> b\\)",
        "$a`b$ and \\(`x\\)",
        "| $x$ |\n|-|",
        "\\(]\\) $[$ \\(![x](y)\\)",
    ];
    for text in texts {
        for streaming in [false, true] {
            let p = prepare(text, streaming);
            let _ = p.set_inline(|_, _| true);
            let _ = p.set_inline(|n, _| n % 2 == 0);
        }
    }
}
