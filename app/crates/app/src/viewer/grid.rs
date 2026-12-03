//! A sheet as a grid: column letters over the rows, the row numbers down the leading edge, each
//! column as wide as its widest cell (within bounds), every other row striped. Only the rows on
//! screen are built (`virtual_rows`). The grid scrolls sideways when it is wider than the reader.
//!
//! The kit's `Table` reads its rows and its `TableState` from the window's state through `fn`
//! pointers, which the fixed `reader` signature cannot give; this grid reads the decoded sheet.

use super::Body;
use crate::theme;
use rune::{El, GrowthSpec, ScrollSpec, col, el, row, text};
use rune_kit::Kit;
use std::borrow::Cow;
use std::sync::Arc;

/// A row's height and the row-number column's width, in points.
const ROW_HEIGHT: f32 = 24.0;
const NUMBER_WIDTH: f32 = 44.0;
/// A cell's text inset from its column's edges.
const CELL_PAD: f32 = 8.0;

/// The grid of sheet `shown` of `body`.
pub(super) fn draw<S: 'static>(body: Arc<Body>, shown: usize, k: &Kit) -> El {
    let Some(grid) = (match &*body {
        Body::Sheet(grids) => grids.get(shown),
        _ => None,
    }) else {
        return el().key("reader-sheet");
    };
    if grid.sheet.rows.is_empty() {
        return col()
            .key("reader-sheet")
            .w_full()
            .grow(1.0)
            .padding(theme::S4)
            .center()
            .child(
                text("This sheet is empty.")
                    .key("sheet-empty")
                    .font(k.ty.ui)
                    .color(k.c.text_muted),
            );
    }
    let total = NUMBER_WIDTH + grid.widths.iter().sum::<f32>();
    let t = theme::tokens(k.dark);
    let header = row()
        .key("sheet-header")
        .w(total)
        .h(ROW_HEIGHT)
        .center_y()
        .fill(t.surface)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_muted)
        .child(el().w(NUMBER_WIDTH))
        .children(grid.widths.iter().enumerate().map(|(i, w)| {
            text(column_name(i))
                .font(theme::micro())
                .color(k.c.text_muted)
                .w(*w)
                .px(CELL_PAD)
        }));
    let count = grid.sheet.rows.len();
    let kit = k.clone();
    let rows = col()
        .key("sheet-rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            ROW_HEIGHT,
            |_: &S, i| Cow::Owned(format!("row-{i}")),
            move |_: &S, i| sheet_row(&body, shown, i, &kit),
        );
    let table = col()
        .key("sheet-table")
        .w(total)
        .h_full()
        .child(header)
        .child(
            col()
                .key("sheet-viewport")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(rows),
        );
    col()
        .key("reader-sheet")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll_x()
        .child(table)
}

/// Row `i` of sheet `shown`: its number, then one cell per column. A cell with text is keyed
/// `cell-<row>-<column>`, from 0.
fn sheet_row(body: &Body, shown: usize, i: usize, k: &Kit) -> El {
    let Body::Sheet(grids) = body else {
        return el();
    };
    let Some(grid) = grids.get(shown) else {
        return el();
    };
    let cells = grid.sheet.rows.get(i).map_or(&[][..], Vec::as_slice);
    let mut line = row()
        .key(format!("row-{i}"))
        .role("row")
        .w_full()
        .h(ROW_HEIGHT)
        .center_y()
        .child(
            text((i + 1).to_string())
                .font(theme::mono_small())
                .color(k.c.text_faint)
                .w(NUMBER_WIDTH)
                .px(CELL_PAD),
        );
    if i % 2 == 1 {
        line = line.fill(theme::tokens(k.dark).selection);
    }
    for (j, width) in grid.widths.iter().enumerate() {
        let cell = cells.get(j).map_or("", String::as_str);
        line = line.child(if cell.is_empty() {
            el().w(*width)
        } else {
            row()
                .role("gridcell")
                .w(*width)
                .px(CELL_PAD)
                .clip_soft(0.0)
                .child(
                    text(cell.to_string())
                        .key(format!("cell-{i}-{j}"))
                        .font(k.ty.ui)
                        .color(k.c.text_base)
                        .truncate()
                        .shrink()
                        .min_w(0.0)
                        .help_when_truncated(cell.to_string()),
                )
        });
    }
    line
}

/// A spreadsheet's column name: `A` to `Z`, then `AA`, `AB` and on.
pub(super) fn column_name(mut i: usize) -> String {
    let mut name = Vec::new();
    loop {
        name.push(b'A' + (i % 26) as u8);
        if i < 26 {
            break;
        }
        i = i / 26 - 1;
    }
    name.reverse();
    String::from_utf8(name).unwrap_or_default()
}
