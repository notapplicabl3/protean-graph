//! A reply in markdown (S47 to S58, as later rulings change them):
//! a seat reply in the Chat tab and the thinker's reply in the flow, drawn
//! by the kit's `Markdown` as the reader draws a document (`viewer/reader.rs`). The text is
//! selectable and wraps. Raw HTML shows as text. A code block sits in the kit's frame under a
//! header with its language and a Copy press; its lines keep whole and it scrolls sideways, as a
//! wide table does in its own region. A link to an `http` or `https` page shows the kit's globe and
//! opens in the browser on a press; any other link is text. An image never loads: the kit shows
//! its alt text. The rules are the library's (`console::record::rendered`).
//!
//! Math comes out before the markdown parser reads the reply (`console::record::math`), because
//! the parser takes a backslash before punctuation as an escape. A display formula is an image of
//! its own, which the kit lifts out of its paragraph: in its place, the formula as set math
//! (`crate::math`), centred, in a row that scrolls sideways when the formula is wider than the
//! column. A formula that the engine refuses, or that a stream has not closed yet, shows as its
//! written source in the code style. A closed inline formula sits in its line, on the text's
//! baseline (`reply_inline`); one that the engine refuses or that is too wide for the line shows
//! as its source in the inline code style. A drag selection copies a formula as its source.

#[path = "reply_inline.rs"]
mod inline;

use crate::math::{self, Drawn};
use crate::state::State;
use crate::theme;
use console::record::chat::{COPY_CODE, COPY_CODE_HELP};
use console::record::math::{self as pass, Formula, Kind};
use console::record::rendered::{self, Pending};
use rune::{El, Icon, LinkPaint, Span, Tx, col, el, row, text};
use rune_kit::markdown::CodeFrame;
use rune_kit::{
    ControlSize, IconButton, IconButtonVariant, Kit, Markdown, MarkdownStyle, Progress,
};
use std::rc::Rc;

/// Ask again: an arrow that comes round.
pub static ASK_AGAIN: Icon = Icon {
    name: "protean-ask-again",
    view: 16.0,
    body: r#"<path d="M12.6 8.4A4.6 4.6 0 1 1 11.3 4.9M12.7 2.6V5.4H9.9" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// Edit: a pencil.
pub static EDIT: Icon = Icon {
    name: "protean-edit",
    view: 16.0,
    body: r#"<path d="M3 13L3.6 10.4L10.4 3.6C11 3 11.9 3 12.4 3.6C13 4.1 13 5 12.4 5.6L5.6 12.4Z M9.4 4.6L11.4 6.6" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

/// The size and the gap of the globe before a link that opens in the browser (S57).
const LINK_ICON: (f32, f32) = (13.0, 3.0);

/// `source` as a reply, keyed `key`, in a column `column` points wide. While `streaming`, the
/// text so far grows in place with the kit's streaming mode, with no typing animation (S26, S37);
/// a code block or a table that is still arriving waits as a plain bar under it (S27).
pub fn markdown(key: &str, source: &str, streaming: bool, column: f32, k: &Kit) -> El {
    let prepared = Rc::new(pass::prepare(source, streaming));
    let set = Rc::new(inline::set(
        &prepared,
        column,
        theme::math_size(k.ty.ui),
        k.dark,
    ));
    let (shown, pending) = if streaming {
        let cut = rendered::streamed(&set.markdown);
        (cut.shown, cut.pending)
    } else {
        (rendered::shown_source(&set.markdown), None)
    };
    let ink = k.c.text_base;
    let kit = k.clone();
    let (pictures, frames, math_kit) = (prepared.clone(), prepared.clone(), k.clone());
    let (in_line, lines) = (prepared.clone(), set.clone());
    // A drag selection that holds a formula copies its source: the kit's copy skips a picture.
    let copy = set.any().then(|| {
        let shown: Rc<str> = shown.as_str().into();
        move |sel: &rune::TextSelection| inline::copy(&shown, &prepared, &set, sel)
    });
    // The page's own sizes: the reply reads as the bubbles and the turns around it do.
    let style = MarkdownStyle::from_kit(k)
        .body_font(theme::reply(k.ty.ui))
        .heading_font(1, k.ty.body_medium)
        .heading_font(2, k.ty.body_medium)
        .heading_font(3, k.ty.ui_medium)
        .code_block_font(k.ty.mono)
        .link_icons(LINK_ICON.0, LINK_ICON.1);
    let view = Markdown::new(shown)
        .style(style)
        .selectable(true)
        .scroll_wide(true)
        .streaming(streaming)
        .on_link_tx(|s: &mut State, url: &str, tx: &mut Tx| s.open_link(url, tx))
        // A link that does not open reads as the text around it (S56).
        .link_style(move |url| {
            (!rendered::link_opens(url)).then(|| {
                (
                    Span {
                        color: Some(ink),
                        ..Span::new(0, 0)
                    },
                    LinkPaint::new(),
                )
            })
        })
        .link_help(rendered::link_help)
        .code_frame(move |card, frame| code(card, frame, &kit))
        // Only a display formula of this reply has a picture: any other image never loads.
        .images(move |src| pictures.display(src).map(|_| math::placeholder()))
        .image_frame(move |image, frame| match frames.display(frame.src) {
            Some((n, formula)) => display(n, formula, &math_kit),
            None => image,
        })
        // Only an inline formula of this reply sits in its line.
        .inline_images(move |src| lines.picture(&in_line, src))
        .build(k);
    let reply = col()
        .key(key.to_string())
        .w_full()
        .child(view)
        .children(pending.map(|what| waiting(what, k)));
    match copy {
        Some(copy) => reply.selection_copy(copy),
        None => reply,
    }
}

/// A code block (S48 to S50, S54): the header with the fence's language at the leading end and
/// Copy at the trailing end, over the kit's frame, which scrolls sideways. The frame's label
/// names the language and the line count.
fn code(card: El, frame: &CodeFrame<'_>, k: &Kit) -> El {
    let source = frame.source.to_string();
    let copy = IconButton::new(&rune_kit::glyphs::COPY)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(COPY_CODE)
        .help(COPY_CODE_HELP)
        .on_press_tx(move |s: &mut State, tx: &mut Tx| s.copy_code(&source, tx))
        .build(k)
        .key("code-copy");
    col()
        .key(format!("code-{}", frame.index))
        .w_full()
        .gap(2.0)
        .child(
            row()
                .key("code-head")
                .w_full()
                .min_h(24.0)
                .pl(theme::S1)
                .center_y()
                .child(
                    text(rendered::code_header(frame.language))
                        .key("code-language")
                        .font(theme::mono_small())
                        .color(k.c.text_muted)
                        .truncate()
                        .shrink(),
                )
                .child(rune::el().grow(1.0).a11y_hidden())
                .child(copy),
        )
        .child(card.label(rendered::code_label(frame.language, frame.source)))
}

/// Display formula `n` in its place: set math in its row, else its written source in the code
/// style, with a tooltip that says why.
fn display(n: usize, formula: &Formula, k: &Kit) -> El {
    let shown = if formula.kind == Kind::Open {
        source(n, &formula.written, pass::ARRIVING, k)
    } else {
        match &*math::drawn(&formula.source, theme::math_size(k.ty.ui), k.dark) {
            Drawn::Set(set) => set_math(n, set, formula.source.trim()),
            Drawn::Refused(_) => source(n, &formula.written, pass::NOT_DRAWN, k),
        }
    };
    // The kit keys the block it is given by its place, so the formula's own key sits inside.
    col().w_full().child(shown)
}

/// A drawn formula, centred in a row that scrolls sideways when the formula is wider than the
/// column. Its accessible label is its source. A raster cut into tiles has each tile in its place.
fn set_math(n: usize, set: &math::Formula, label: &str) -> El {
    let (w, h) = (set.width, set.height);
    let picture = el()
        .key(format!("math-{n}"))
        .role("image")
        .label(label)
        .w(w)
        .h(h);
    let picture = match &set.tiles[..] {
        [one] => picture.pixels(&one.pixels),
        tiles => picture.children(tiles.iter().map(|tile| {
            let [x, y, tw, th] = tile.place;
            el().absolute(x * w, y * h)
                .w(tw * w)
                .h(th * h)
                .pixels(&tile.pixels)
                .a11y_hidden()
        })),
    };
    col()
        .key(format!("math-row-{n}"))
        .w_full()
        .scroll_x()
        .child(row().w_full().justify_center().child(picture))
}

/// A formula's written source in the code style of a code block: selectable, with `help` as its
/// tooltip.
fn source(n: usize, written: &str, help: &str, k: &Kit) -> El {
    col()
        .key(format!("math-source-{n}"))
        .w_full()
        .radius(6.0)
        .fill(k.c.layer_01)
        .border(0.5, k.c.border_muted)
        .px(theme::INSET)
        .py(theme::S2)
        .help(help.to_string())
        .child(
            text(written.trim().to_string())
                .key(format!("math-source-{n}-text"))
                .font(k.ty.mono)
                .color(k.c.text_base)
                .selectable(true)
                .selection_color(k.selection())
                .wrap(),
        )
}

/// The plain placeholder of a code block or a table that is still arriving (S27).
fn waiting(what: Pending, k: &Kit) -> El {
    let key = match what {
        Pending::Code => "reply-pending-code",
        Pending::Table => "reply-pending-table",
    };
    row()
        .key(key)
        .w_full()
        .pt(theme::S2)
        .child(
            col()
                .w_full()
                .max_w(160.0)
                .child(Progress::new(None).build(k)),
        )
        .a11y_hidden()
}

/// One action under a reply (S38, S40): an icon button with its accessible label and the
/// tooltip that says its effect; off, the tooltip says why.
pub fn action(
    key: String,
    icon: &'static Icon,
    label: &str,
    help: String,
    off: bool,
    press: impl Fn(&mut State, &mut Tx) + 'static,
    k: &Kit,
) -> El {
    IconButton::new(icon)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(label)
        .help(help)
        .disabled(off)
        .on_press_tx(press)
        .build(k)
        .key(key)
}

/// The action row under a reply: always visible, never revealed on hover (S38).
pub fn actions(key: String, actions: Vec<El>) -> El {
    row().key(key).gap(2.0).pt(2.0).center_y().children(actions)
}

/// Copy on a reply (S41): its words as a toast.
pub fn copy(key: String, text: String, k: &Kit) -> El {
    action(
        key,
        &rune_kit::glyphs::COPY,
        console::record::chat::COPY,
        console::record::chat::COPY_HELP.to_string(),
        false,
        move |s: &mut State, tx: &mut Tx| s.copy_reply(Some(&text), tx),
        k,
    )
}
