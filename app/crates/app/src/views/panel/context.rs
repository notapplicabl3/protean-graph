//! The Context tab (`console::record::context`): the nine sections in `Section::ALL`'s order,
//! each under its header; an empty one keeps its header and shows its quiet line. Status, Goal,
//! Needs you and Standing never collapse; only Details does. The rules and the words are the
//! library's; this file draws them.

use super::super::session_page::Page;
use super::super::{chevron, heading, note, press_row, quiet};
use super::block;
use crate::state::State;
use crate::theme;
use console::record::context::{
    ContextPanel, DOCUMENTS_PRESS, Fact, GOAL_LINES, PlanRow, Rows, Said, Section, StatusStrip,
    UnitMark, goal_toggle,
};
use console::record::current::PageMode;
use console::record::panel::{SidePanel, SidePanelTab};
use rune::{El, Icon, Span, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

static PASSED: Icon = Icon {
    name: "protean-unit-passed",
    view: 16.0,
    body: r#"<path d="M3.5 8.5L6.5 11.5L12.5 4.5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

static FAILED: Icon = Icon {
    name: "protean-unit-failed",
    view: 16.0,
    body: r#"<path d="M4.5 4.5L11.5 11.5M11.5 4.5L4.5 11.5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" fill="none"/>"#,
};

static BLOCKED: Icon = Icon {
    name: "protean-unit-blocked",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="5.2" stroke="currentColor" stroke-width="1.5" fill="none"/><path d="M4.4 11.6L11.6 4.4" stroke="currentColor" stroke-width="1.5"/>"#,
};

static PENDING: Icon = Icon {
    name: "protean-unit-pending",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="4.8" stroke="currentColor" stroke-width="1.5" fill="none"/>"#,
};

static OTHER: Icon = Icon {
    name: "protean-unit-other",
    view: 16.0,
    body: r#"<path d="M4.5 8H11.5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>"#,
};

/// The panel's text width before a layout gives one: the panel's width less the padding.
const FIRST_WIDTH: f32 = SidePanel::DEFAULT_WIDTH as f32 - 2.0 * theme::S3;

pub(super) fn context(s: &State, p: &Page, k: &Kit) -> El {
    let (now, _) = s.now();
    let panel = ContextPanel::new(
        p.snapshot,
        &p.status,
        &p.destination,
        p.mode == PageMode::Live,
        now,
    );
    col()
        .key("context")
        .w_full()
        .gap(theme::S4)
        .children(Section::ALL.map(|section| section_el(s, p, &panel, section, now, k)))
}

/// One section: its header (a disclosure for the section that collapses), then its content, or
/// its quiet line while it is empty.
fn section_el(
    s: &State,
    p: &Page,
    panel: &ContextPanel,
    section: Section,
    now: f64,
    k: &Kit,
) -> El {
    let key = section.key();
    let open = s.page.context_open(&p.task, section);
    let title = heading(k, &panel.header(section).text())
        .key(format!("context-head-{key}"))
        .role("heading");
    let head = if section.collapses() {
        disclosure(section, title, open, k)
    } else {
        title
    };
    let out = col()
        .key(format!("context-section-{key}"))
        .role("group")
        .label(section.title())
        .w_full()
        .gap(theme::S2)
        .child(head);
    if section.collapses() && !open {
        return out;
    }
    if let Some(words) = panel.quiet(section) {
        return out
            .child(quiet(k, &format!("context-empty-{key}"), words))
            .children(describing(panel, section, k));
    }
    let body = match section {
        Section::Status => status(panel, k),
        Section::Goal => goal(panel, open, k),
        Section::NeedsYou => needs(panel, k),
        Section::Standing => prose(k, "context-standing", &panel.standing),
        Section::Delivered => delivered(panel, now, k),
        Section::Plan => list(
            section,
            Rows::of(&panel.plan, open),
            |i, r: &PlanRow| plan_row(i, r, k),
            k,
        ),
        Section::Open => list(
            section,
            Rows::of(&panel.open, open),
            |i, item| {
                row()
                    .key(format!("context-open-{i}"))
                    .w_full()
                    .gap(theme::S2)
                    .items_start()
                    .child(id_text(k, &item.id))
                    .child(prose(k, &format!("context-open-{i}-line"), &item.line).grow(1.0))
            },
            k,
        ),
        Section::YourWords => list(
            section,
            Rows::of(&panel.words, open),
            |i, said: &Said| {
                col()
                    .key(format!("context-said-{i}"))
                    .w_full()
                    .gap(2.0)
                    .child(prose(k, &format!("context-said-{i}-text"), &said.text))
                    .child(
                        text(said.time.compact.clone())
                            .key(format!("context-said-{i}-time"))
                            .font(theme::mono_small())
                            .color(k.c.text_faint)
                            .help(said.time.full.clone()),
                    )
            },
            k,
        ),
        Section::Details => details(panel, k),
    };
    out.child(body)
}

/// Text the operator can read and copy, wrapped at the panel's width.
fn prose(k: &Kit, key: &str, words: &str) -> El {
    text(words.to_string())
        .key(key)
        .font(k.ty.ui)
        .color(k.c.text_base)
        .selectable(true)
        .selection_color(k.selection())
        .wrap()
        .shrink()
        .min_w(0.0)
}

/// An id in the small mono face, set down to sit on the first line of the text beside it.
fn id_text(k: &Kit, id: &str) -> El {
    text(id.to_string())
        .font(theme::mono_small())
        .color(k.c.text_muted)
        .pt(2.0)
}

/// The two key-value lines: each key in the supporting ink, each value in the ink, the
/// separators in the tertiary ink. A line wraps where the panel is narrow.
fn status(panel: &ContextPanel, k: &Kit) -> El {
    let lines = panel.strip.lines.iter().enumerate().map(|(i, line)| {
        let (words, keys) = StatusStrip::text(line);
        let mut spans = Vec::new();
        for (n, &(start, end)) in keys.iter().enumerate() {
            if n > 0 {
                let gap = StatusStrip::SEPARATOR.len();
                spans.push(Span::new(start - gap, start).color(k.c.text_faint));
            }
            spans.push(Span::new(start, end).color(k.c.text_muted));
        }
        rune::rich(words, spans)
            .key(format!("context-status-{i}"))
            .font(k.ty.ui)
            .color(k.c.text_base)
            .selectable(true)
            .selection_color(k.selection())
    });
    col()
        .key("context-status")
        .w_full()
        .gap(2.0)
        .children(lines)
}

/// The seed verbatim, clamped to `GOAL_LINES` lines; the press shows the whole text, and shows
/// only when the text needs more lines than that at the panel's width.
fn goal(panel: &ContextPanel, whole: bool, k: &Kit) -> El {
    let font = k.ty.ui;
    let width = rune::memo::layout_with("context-goal-text", |r| r[2]).unwrap_or(FIRST_WIDTH);
    let (_, height) = rune::text::measure(&panel.goal, &[], font, Some(width.max(1.0)));
    let long = height > font.line_height * GOAL_LINES as f32 + 0.5;
    let words = prose(k, "context-goal-text", &panel.goal);
    col()
        .w_full()
        .gap(theme::S1)
        .child(if whole {
            words
        } else {
            words
                .max_lines(GOAL_LINES)
                .help_when_truncated(panel.goal.clone())
        })
        .children(long.then(|| toggle(Section::Goal, goal_toggle(whole), k)))
}

/// Each wait by its name, then what it waits on in the record's words.
fn needs(panel: &ContextPanel, k: &Kit) -> El {
    col()
        .key("context-needs")
        .w_full()
        .gap(theme::S2)
        .children(panel.needs.iter().enumerate().map(|(i, w)| {
            col()
                .key(format!("context-wait-{i}"))
                .w_full()
                .gap(2.0)
                .child(
                    text(w.name.clone())
                        .key(format!("context-wait-{i}-name"))
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .wrap(),
                )
                .children(
                    (!w.detail.is_empty())
                        .then(|| prose(k, &format!("context-wait-{i}-detail"), &w.detail)),
                )
        }))
}

/// The summary's blocks as the brain wrote them, the receipt, and the describer's call while it
/// runs.
fn delivered(panel: &ContextPanel, now: f64, k: &Kit) -> El {
    col()
        .key("context-delivered")
        .w_full()
        .gap(theme::S2)
        .child(
            col()
                .key("context-blocks")
                .w_full()
                .gap(theme::S1)
                .children(
                    panel
                        .summary
                        .blocks
                        .iter()
                        .enumerate()
                        .map(|(i, b)| block(i, b, k)),
                ),
        )
        .children(panel.summary.receipt(now).map(|receipt| {
            text(receipt)
                .key("context-receipt")
                .font(k.ty.small_medium)
                .color(k.c.text_faint)
                .wrap()
        }))
        .children(describing(panel, Section::Delivered, k))
}

/// The note under Delivered while the describer's call runs on a live page.
fn describing(panel: &ContextPanel, section: Section, k: &Kit) -> Option<El> {
    (section == Section::Delivered && panel.summary.describing).then(|| {
        note(
            k,
            "context-describing",
            "The brain writes the next summary now.",
        )
    })
}

/// A list's shown rows, then its "Show all N" or "Show fewer".
fn list<T>(section: Section, rows: Rows<T>, draw: impl Fn(usize, &T) -> El, k: &Kit) -> El {
    col()
        .key(format!("context-{}-rows", section.key()))
        .w_full()
        .gap(theme::S2)
        .children(rows.shown.iter().enumerate().map(|(i, r)| draw(i, r)))
        .children(rows.toggle.map(|words| toggle(section, &words, k)))
}

/// The press that opens a section past its default or closes it again, for this session.
fn toggle(section: Section, words: &str, k: &Kit) -> El {
    row().w_full().child(
        Button::new(words)
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut State| s.toggle_context(section))
            .build(k)
            .key(format!("context-more-{}", section.key())),
    )
}

/// One unit: its mark (the brain's word as its help), its id, its sentence and its open question
/// under it, its attempts.
fn plan_row(i: usize, r: &PlanRow, k: &Kit) -> El {
    let (icon, ink) = match r.mark {
        UnitMark::Passed => (&PASSED, k.c.success.icon),
        UnitMark::Failed => (&FAILED, k.c.danger.icon),
        UnitMark::Blocked => (&BLOCKED, k.c.warning.icon),
        UnitMark::Pending => (&PENDING, k.c.text_muted),
        UnitMark::Other => (&OTHER, k.c.text_muted),
    };
    row()
        .key(format!("context-plan-{i}"))
        .w_full()
        .gap(theme::S2)
        .items_start()
        .child(
            row()
                .key(format!("context-plan-{i}-mark"))
                .h(k.ty.ui.line_height)
                .center_y()
                .label(r.status.clone())
                .help(r.status.clone())
                .child(rune::icon(icon, 11.0).color(ink).a11y_hidden()),
        )
        .child(id_text(k, &r.id))
        .child(
            col()
                .w_full()
                .gap(2.0)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(prose(k, &format!("context-plan-{i}-line"), &r.line))
                .children(r.question.as_ref().map(|q| {
                    text(q.clone())
                        .key(format!("context-plan-{i}-question"))
                        .font(k.ty.small_medium)
                        .color(k.c.text_muted)
                        .selectable(true)
                        .selection_color(k.selection())
                        .wrap()
                })),
        )
        .children(r.attempts.clone().map(|a| {
            text(a)
                .key(format!("context-plan-{i}-attempts"))
                .font(k.ty.small_medium)
                .color(k.c.text_muted)
                .pt(2.0)
        }))
}

/// The header of the section that collapses (the Home's Last session form): the chevron and the
/// title as one press, closed until the operator opens it, kept by session.
fn disclosure(section: Section, title: El, open: bool, k: &Kit) -> El {
    let head = press_row(
        k,
        format!("context-{}-toggle", section.key()),
        section.title(),
        row()
            .gap(theme::S1)
            .center_y()
            .min_h(22.0)
            .child(chevron(k, open))
            .child(title),
        move |s, _| s.toggle_context(section),
    )
    .expanded(open)
    .help(if open {
        "Collapse the details"
    } else {
        "Expand the details: the workspace and the branches"
    });
    row().w_full().child(head)
}

/// Details, open: the workspace path, the branch count and the press that opens the Documents
/// tab. No list of documents: they have their home in that tab.
fn details(panel: &ContextPanel, k: &Kit) -> El {
    col()
        .key("context-details")
        .w_full()
        .gap(theme::S2)
        .children(panel.details.iter().map(|f| fact(f, k)))
        .child(
            row().w_full().child(
                Button::new(DOCUMENTS_PRESS)
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .help("The documents the session's branches committed")
                    .on_press(|s: &mut State| s.show_tab(SidePanelTab::Documents))
                    .build(k)
                    .key("context-open-documents"),
            ),
        )
}

/// A label and its value (A14): the label in the micro face at the leading edge, the value
/// beside it, broken anywhere so that a long path wraps inside the panel.
fn fact(f: &Fact, k: &Kit) -> El {
    row()
        .key(format!("context-{}", f.key.to_lowercase()))
        .w_full()
        .gap(theme::S2)
        .items_start()
        .child(
            text(f.key.to_uppercase())
                .font(theme::micro())
                .color(k.c.text_faint)
                .w(72.0)
                .pt(2.0),
        )
        .child(
            text(f.value.clone())
                .key(format!("context-{}-value", f.key.to_lowercase()))
                .font(k.ty.mono)
                .color(k.c.text_base)
                .selectable(true)
                .selection_color(k.selection())
                .wrap_anywhere()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
}
