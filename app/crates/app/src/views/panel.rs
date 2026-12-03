//! The side panel (`Session/SidePanel.swift`): one tab at a time, Documents, Context or Chat,
//! under a head with the three tabs, Expand and Close. Documents lists the session's files by
//! branch and reads one in place with Back and Pop out; Context shows the session in nine fixed
//! sections (`panel/context.rs`); Chat is the conversation with the session's chat seat
//! (`panel/chat.rs`).

pub(crate) mod chat;
mod context;
mod files;
pub(crate) mod threads;

pub use threads::{CONTROLS as THREAD_CONTROLS, notice as thread_notice};

use super::session_page::Page;
use super::{BACK, EXPAND, POP_OUT, SAVE, press_row, quiet};
use crate::state::State;
use crate::state::file_name;
use crate::theme;
use crate::viewer;
use console::attach::Composer;
use console::document::byte_text;
use console::lobby::is_operator_file;
use console::record::files::{ADDED, NO_PREVIEW};
use console::record::markdown::{Block, BlockKind};
use console::record::panel::{Placement, SidePanelTab};
use console::{ArtifactDocument, DocumentKind, DocumentState};
use rune::{El, ScrollSpec, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

pub fn panel(s: &State, p: &Page, placement: Placement, k: &Kit, layer: &mut Vec<El>) -> El {
    let state = s.page.panel(&p.task);
    let tab = state.open().unwrap_or(SidePanelTab::Documents);
    let t = theme::tokens(k.dark);
    let body = match tab {
        SidePanelTab::Documents => documents(s, p, k, layer),
        SidePanelTab::Context => scrolling("panel-context", context::context(s, p, k)),
        SidePanelTab::Chat => chat::chat(s, p, k, layer),
    };
    let mut out = col()
        .key("side-panel")
        .role("group")
        .label(format!("Side panel: {}", tab.title()))
        .min_h(0.0)
        .fill(t.page)
        .child(head(s, p, tab, k))
        .child(col().w_full().grow(1.0).min_h(0.0).child(body));
    // Beside the flow the frame draws one seam at its leading edge, and the panel's top edge
    // carries it on under the toolbar; over the flow the panel floats with its own edge.
    if placement == Placement::Overlay && !state.expanded() {
        out = k.elevate(out.border(1.0, k.c.border_muted), &k.elevation.floating);
    } else if placement == Placement::Beside && !state.expanded() {
        out = out.child(super::seam_top(k).key("panel-top"));
    }
    out
}

fn scrolling(key: &str, content: El) -> El {
    col()
        .key(key)
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(
            col()
                .w_full()
                .padding(theme::S3)
                .gap(theme::S3)
                .child(content),
        )
}

/// The head: the three tabs (the open one in the primary ink), then Expand and Close.
fn head(s: &State, p: &Page, open: SidePanelTab, k: &Kit) -> El {
    let expanded = s.page.panel(&p.task).expanded();
    let mut head = row()
        .key("panel-head")
        .w_full()
        .h(theme::PANEL_HEAD)
        .px(theme::S2)
        .gap(theme::S1)
        .center_y();
    for tab in SidePanelTab::ALL {
        let on = tab == open;
        head = head.child(
            Button::new(tab.title())
                .variant(if on {
                    ButtonVariant::Ghost
                } else {
                    ButtonVariant::GhostMuted
                })
                .control_size(ControlSize::Regular)
                .help(if on {
                    format!("{} is open", tab.title())
                } else {
                    format!("Show {} in the panel", tab.title())
                })
                .on_press(move |s: &mut State| s.show_tab(tab))
                .build(k)
                .key(format!("panel-tab-{}", tab.title().to_lowercase()))
                .checked(on),
        );
    }
    head.child(rune::el().grow(1.0).a11y_hidden())
        .child(
            IconButton::new(&EXPAND)
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Regular)
                .label(if expanded {
                    "Restore the panel"
                } else {
                    "Expand the panel"
                })
                .help(if expanded {
                    "Restore: the panel returns beside the session"
                } else {
                    "Expand: the panel fills the flow above the composer"
                })
                .on_press(|s: &mut State| s.toggle_expanded())
                .build(k)
                .key("panel-expand"),
        )
        .child(
            IconButton::new(k.glyph.close)
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Regular)
                .label("Close the side panel")
                .help("Close the panel (Escape)")
                .on_press(|s: &mut State| {
                    s.close_panel();
                })
                .build(k)
                .key("panel-close"),
        )
}

/// Documents: the reader when a row is open, else the list by branch.
fn documents(s: &State, p: &Page, k: &Kit, layer: &mut Vec<El>) -> El {
    if let Some(document) = s.page.document(&p.task) {
        return reader(s, p, document, k, layer);
    }
    let mut list = col().key("document-list").w_full().gap(theme::S3);
    // Where the lobby lists `files`: the operator's files first, then the agent's (S81).
    let added = Composer::Documents(p.task.clone());
    let shown = s.attach_shown(&added);
    if shown {
        list = list.child(files::added(s, p, k)).child(files::made_head(k));
    }
    match &p.snapshot.artifacts {
        None => {
            list = list.child(quiet(
                k,
                "documents-none",
                "The brain publishes no documents",
            ))
        }
        Some(artifacts) => {
            let rows = artifacts.documents();
            if rows.is_empty() {
                list = list.child(quiet(k, "documents-empty", "No documents committed yet"));
            }
            let mut branches: Vec<&str> = Vec::new();
            for row in &rows {
                if !branches.contains(&row.branch.as_str()) {
                    branches.push(&row.branch);
                }
            }
            for branch in branches {
                list = list.child(branch_group(s, p, branch, &rows, k));
            }
        }
    }
    // A drop on the list adds the files to the session with no thought (S83).
    super::attach::drop_target(scrolling("panel-documents", list), s, &added)
}

fn branch_group(s: &State, p: &Page, branch: &str, rows: &[ArtifactDocument], k: &Kit) -> El {
    let count = rows.iter().filter(|r| r.branch == branch).count();
    let explore = !branch.starts_with("task/");
    let mut head = row()
        .key("branch-head")
        .w_full()
        .gap(theme::S2)
        .pb(theme::S1)
        .child(
            text(branch.to_string())
                .font(theme::mono_small())
                .color(k.c.text_muted)
                .truncate()
                .shrink(),
        );
    if explore {
        head = head.child(
            text("UNVERIFIED")
                .font(theme::mono_small())
                .color(k.c.text_muted)
                .help("An explore's documents: nothing grades them and they are never integrated"),
        );
    }
    head = head.child(rune::el().grow(1.0).a11y_hidden()).child(
        text(count.to_string())
            .font(k.ty.small_medium)
            .color(k.c.text_muted),
    );
    let mut group = col()
        .key(format!("branch-{}", branch.replace('/', "-")))
        .w_full()
        .child(head);
    for (index, document) in rows.iter().enumerate() {
        if document.branch != branch {
            continue;
        }
        let size = match s.document_state(&p.task, document) {
            DocumentState::Ready(bytes) => Some(byte_text(bytes.len())),
            _ => None,
        };
        let content = row()
            .w_full()
            .min_h(26.0)
            .px(theme::S1)
            .gap(theme::S2)
            .center_y()
            .child(
                text(document.path.clone())
                    .font(k.ty.mono)
                    .color(k.c.text_base)
                    .truncate()
                    .shrink(),
            )
            .child(rune::el().grow(1.0).a11y_hidden())
            .children(size.map(|b| text(b).font(theme::mono_small()).color(k.c.text_muted)));
        let open = document.clone();
        group = group.child(
            press_row(
                k,
                format!("doc-row-{index}"),
                document.path.clone(),
                content,
                move |s, _| s.open_document(open.clone()),
            )
            .help(format!("Read {} in the panel", document.path)),
        );
    }
    group
}

/// The reader in place of the list: Back, the path and branch, Pop out, then the document in
/// the library's words while it loads, is too large or failed.
fn reader(s: &State, p: &Page, document: &ArtifactDocument, k: &Kit, layer: &mut Vec<El>) -> El {
    let state = s.document_state(&p.task, document);
    let viewed = s.viewed(&p.task, document);
    let added = is_operator_file(document);
    let mut facts = row().gap(theme::S1).child(
        text(if added {
            ADDED.to_string()
        } else {
            document.branch.clone()
        })
        .font(theme::mono_small())
        .color(k.c.text_muted)
        .truncate()
        .shrink(),
    );
    if !added && !document.branch.starts_with("task/") {
        facts = facts.child(
            text("UNVERIFIED")
                .font(theme::mono_small())
                .color(k.c.text_muted),
        );
    }
    if let DocumentState::Ready(bytes) = &state {
        facts = facts.child(
            text(format!("· {}", byte_text(bytes.len())))
                .font(k.ty.small_medium)
                .color(k.c.text_muted),
        );
    }
    if let Some(doc) = viewed {
        let kind = doc.kind_label();
        if !kind.is_empty() {
            facts = facts.child(
                text(format!("· {kind}"))
                    .font(k.ty.small_medium)
                    .color(k.c.text_muted),
            );
        }
    }
    let head = row()
        .key("reader-head")
        .w_full()
        .px(theme::INSET)
        .py(theme::S2)
        .gap(theme::S2)
        .center_y()
        .child(
            Button::new("Back")
                .icon(&BACK)
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Regular)
                .help("Back to the documents of this session")
                .on_press(|s: &mut State| s.close_document())
                .build(k)
                .key("doc-back"),
        )
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(file_name(&document.path))
                        .key("reader-title")
                        .role("heading")
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .truncate()
                        .help(document.path.clone()),
                )
                .child(facts),
        )
        .child(
            IconButton::new(&SAVE)
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Regular)
                .label("Save a copy…")
                .help("Save a copy: the bytes of this document to a file on this Mac")
                .disabled(!matches!(state, DocumentState::Ready(_)))
                .on_press_tx(|s: &mut State, tx| s.save_copy(tx))
                .build(k)
                .key("doc-save-copy"),
        )
        .child(
            IconButton::new(&POP_OUT)
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Regular)
                .label("Pop out to the Document window")
                .help("Pop out: open it in the Document window")
                .disabled(viewed.is_none())
                .on_press(|s: &mut State| s.pop_out())
                .build(k)
                .key("doc-pop-out"),
        );
    let message = |key: &str, words: String, retry: bool| {
        col()
            .key(key)
            .w_full()
            .h_full()
            .center()
            .padding(theme::S3)
            .gap(theme::S2)
            .child(
                text(words)
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .selectable(true)
                    .wrap(),
            )
            .children(retry.then(|| {
                Button::new("Retry")
                    .variant(ButtonVariant::Neutral)
                    .control_size(ControlSize::Regular)
                    .help(
                        "Ask for this document again; a request already on its way is not repeated",
                    )
                    .on_press(|s: &mut State| s.retry_document())
                    .build(k)
                    .key("doc-retry")
            }))
    };
    let unshown = viewed.is_some_and(|d| d.kind_label() == DocumentKind::Binary.label());
    let body = match (&state, viewed) {
        // An operator's file that the reader cannot show: its name and the words of S22.
        (DocumentState::Ready(_), Some(_)) if added && unshown => message(
            "reader-no-preview",
            format!("{}. {NO_PREVIEW}.", file_name(&document.path)),
            false,
        ),
        (DocumentState::Ready(_), Some(doc)) => col()
            .key("reader-body")
            .w_full()
            .h_full()
            .min_h(0.0)
            .child(viewer::reader::<State>(
                doc,
                &s.reader,
                |s: &mut State| &mut s.reader,
                k,
                layer,
            )),
        (DocumentState::TooLarge(words), _) => message("reader-too-large", words.clone(), false),
        (DocumentState::Failed(words), _) => message("reader-failed", words.clone(), true),
        _ => message(
            "reader-loading",
            format!("Loading {}…", document.path),
            true,
        ),
    };
    col()
        .key("doc-reader")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(head)
        .child(super::seam(k))
        .child(col().w_full().grow(1.0).min_h(0.0).child(body))
}

/// One markdown block of the summary, drawn by its kind in the theme's type.
pub(crate) fn block(index: usize, b: &Block, k: &Kit) -> El {
    let key = format!("block-{index}");
    let t = theme::tokens(k.dark);
    let words = |font, ink| {
        text(b.plain.clone())
            .font(font)
            .color(ink)
            .selectable(true)
            .selection_color(k.selection())
            .wrap()
    };
    match &b.kind {
        BlockKind::Heading(level) => {
            let font = if *level <= 2 {
                theme::section()
            } else {
                k.ty.ui_medium
            };
            words(font, k.c.text_base)
                .key(key)
                .role("heading")
                .pt(theme::S1)
        }
        BlockKind::Paragraph => words(k.ty.ui, k.c.text_base).key(key),
        BlockKind::ListItem {
            ordered,
            ordinal,
            depth,
        } => {
            let marker = if *ordered {
                format!("{ordinal}.")
            } else {
                "•".to_string()
            };
            row()
                .key(key)
                .w_full()
                .gap(theme::S1)
                .items_start()
                .pl(12.0 * (*depth as f32 - 1.0))
                .child(
                    text(marker)
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .w(16.0)
                        .a11y_hidden(),
                )
                .child(words(k.ty.ui, k.c.text_base).grow(1.0).shrink())
        }
        BlockKind::Code { .. } => col()
            .key(key)
            .w_full()
            .padding(theme::S2)
            .radius(theme::BADGE_RADIUS)
            .fill(t.raised)
            .child(words(k.ty.mono, k.c.text_base)),
        BlockKind::Quote => row()
            .key(key)
            .w_full()
            .gap(theme::S2)
            .child(
                rune::el()
                    .w(2.0)
                    .h_full()
                    .fill(k.c.border_muted)
                    .a11y_hidden(),
            )
            .child(words(k.ty.ui, k.c.text_muted).grow(1.0).shrink()),
        BlockKind::Rule => super::seam(k).key(key),
    }
}
