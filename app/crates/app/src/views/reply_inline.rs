//! Inline math in a reply (leg C4): each closed inline formula that the engine sets in its text
//! style and that fits its line (the column less the indent of a list or a quote that holds it)
//! is drawn in its line, on the text's baseline (`Markdown::inline_images`). Which formula sits
//! in its line is the library's rule (`console::record::math`); this module draws the pictures
//! and gives the copy rule (`console::record::math_copy`) the texts as the kit draws them.

use crate::math::{self, Drawn};
use console::record::math::Prepared;
use console::record::math_copy::{self, Selected, SetText};
use rune::{InlineImage, TextSelection};
use rune_kit::markdown::{Block, Inline, Style, parse_cached};
use std::ops::Range;

/// A reply's formulas set in their lines: the markdown that the kit reads, and the picture of
/// each set formula by its index.
pub(super) struct Set {
    pub(super) markdown: String,
    pictures: Vec<Option<InlineImage>>,
}

/// Draws each inline formula of `prepared` that its line in a column `column` points wide can
/// hold (`Prepared::fits`: a list item's or a quote's line is narrower), at `size` points to the
/// em in the text's ink of the theme (`dark`), at the window's scale. A formula that the engine
/// refuses, or that does not fit, stays its source in the code style.
pub(super) fn set(prepared: &Prepared, column: f32, size: f32, dark: bool) -> Set {
    let mut pictures = vec![None; prepared.formulas.len()];
    let markdown = prepared.set_inline(|n, formula| {
        let drawn = math::drawn_inline(&formula.source, size, dark);
        let Drawn::Set(set) = &*drawn else {
            return false;
        };
        if !prepared.fits(n, set.width, set.height, column) {
            return false;
        }
        pictures[n] = set.in_line();
        pictures[n].is_some()
    });
    Set { markdown, pictures }
}

impl Set {
    /// The picture for an image source in a line, when it names a formula that this reply sets.
    pub(super) fn picture(&self, prepared: &Prepared, src: &str) -> Option<InlineImage> {
        let (n, _) = prepared.inline(src)?;
        self.pictures.get(n)?.clone()
    }

    /// Whether any formula sits in its line.
    pub(super) fn any(&self) -> bool {
        self.pictures.iter().any(Option::is_some)
    }
}

/// What copying a selection in the reply gives (`El::selection_copy`): the drawn text with each
/// formula that the selection holds as written; `None` copies the drawn text. `shown` is the
/// markdown that the kit drew. The texts are read only here, on a copy.
pub(super) fn copy(
    shown: &str,
    prepared: &Prepared,
    set: &Set,
    sel: &TextSelection,
) -> Option<String> {
    let mut texts = Vec::new();
    walk(&parse_cached(shown), prepared, set, &mut texts);
    if texts.is_empty() {
        return None;
    }
    let selected: Vec<Selected> = sel
        .texts()
        .iter()
        .map(|t| Selected {
            len: t.len(),
            range: t.range(),
            text: t.text(),
        })
        .collect();
    math_copy::selection_copy(&texts, &selected, sel.text())
}

/// The texts of `blocks` that the kit draws with formulas in their lines, in order: a
/// paragraph's and a heading's, in a list or a quote too. A table cell draws an image's alt text.
fn walk(blocks: &[Block], prepared: &Prepared, set: &Set, out: &mut Vec<SetText>) {
    for block in blocks {
        match block {
            Block::Para(inl) | Block::Heading(_, inl) => out.extend(cut(inl, prepared, set)),
            Block::List { items, .. } => {
                for item in items {
                    walk(item, prepared, set, out);
                }
            }
            Block::Quote(inner) => walk(inner, prepared, set, out),
            _ => {}
        }
    }
}

/// `inl` as the kit draws it with this reply's formulas in its line: the alt text of each image
/// that the app answers cut out, as the kit's paragraph cuts it, the padding of inline code that
/// copying skips, and each formula at the byte that it sits before, with its written form.
fn cut(inl: &Inline, prepared: &Prepared, set: &Set) -> Option<SetText> {
    let text = &inl.text;
    let mut cuts: Vec<(Range<usize>, &str)> = inl
        .images
        .iter()
        .filter(|(a, b, _)| {
            a <= b && *b <= text.len() && text.is_char_boundary(*a) && text.is_char_boundary(*b)
        })
        .filter(|(_, _, src)| set.picture(prepared, src).is_some())
        .filter_map(|(a, b, src)| Some((*a..*b, prepared.inline(src)?.1.written.as_str())))
        .collect();
    if cuts.is_empty() {
        return None;
    }
    cuts.sort_by_key(|c| c.0.start);
    cuts.dedup_by(|next, prev| next.0.start < prev.0.end);
    // Where byte `x` of the text moves to once the cuts are out.
    let moved = |x: usize| {
        cuts.iter().fold(x, |out, (r, _)| {
            if x >= r.end {
                out - r.len()
            } else if x > r.start {
                out - (x - r.start)
            } else {
                out
            }
        })
    };
    let mut content = String::with_capacity(text.len());
    let mut last = 0;
    for (r, _) in &cuts {
        content.push_str(&text[last..r.start]);
        last = r.end;
    }
    content.push_str(&text[last..]);
    let uncopied = inl
        .spans
        .iter()
        .filter(|s| s.2 == Style::CodePad)
        .map(|&(a, b, _)| moved(a)..moved(b))
        .filter(|r| r.start < r.end)
        .collect();
    let formulas = cuts
        .iter()
        .map(|(r, written)| (moved(r.start), written.to_string()))
        .collect();
    Some(SetText {
        content,
        uncopied,
        formulas,
    })
}
