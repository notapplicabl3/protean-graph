//! The session page's foot (`SessionPage.foot`, `StatusRow`, `FootRow`, `RecordFoot`), which the
//! side panel never covers: the status row (its press leads to the current card), the composer
//! on the live page or the record's foot (Resume session, Land) on a record, then one row with
//! Mode at the leading end and the ticks and Spend at the trailing end. Spend opens its lines
//! above it, and on the live page Extend….

use super::controls::{self, extend_probe};
use super::session_page::Page;
use super::{dot, press_row, seam};
use crate::state::{State, Tool};
use crate::theme;
use console::Mode;
use console::lobby::LandOutcome;
use console::lobby::landed_line;
use console::record::panel::Placement;
use console::record::readouts::{SpendDetails, SpendLevel, snapshot_ticks};
use console::status::{Kind, Tint};
use rune::{El, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Kit, Placement as Side, Popover, Select, SelectAppearance,
};

/// The foot at the width that the frame gives it: the flow's column while the panel sits beside
/// the flow, else the pane.
pub fn foot(s: &State, p: &Page, placement: Placement, k: &Kit, layer: &mut Vec<El>) -> El {
    let middle = if p.live {
        // The run indicator sits inside the capsule at its leading end, as in the Swift app.
        {
            let indicator = super::run::indicator(s, p, k, layer);
            controls::think(s, Some(indicator), k)
        }
    } else {
        record_foot(s, p, k)
    };
    col()
        .key("foot-band")
        .w_full()
        .items_center()
        .px(theme::S3)
        .pt(theme::S2)
        .pb(theme::INSET)
        .child(
            col()
                .key("foot")
                .w_full()
                .max_w(theme::READING_WIDTH)
                .gap(theme::S2)
                .child(status_row(p, placement, k))
                .child(middle)
                .child(foot_row(s, p, k, layer)),
        )
}

/// The status row: the dot, the state, how many responses are needed, and where Go to leads.
fn status_row(p: &Page, placement: Placement, k: &Kit) -> El {
    let d = &p.destination;
    let tint = if p.working { Tint::Live } else { p.status.tint };
    let mut content = row()
        .h(theme::STATUS_ROW)
        .px(theme::S2)
        .gap(theme::S2)
        .center_y()
        .child(dot(k, tint))
        .child(
            text(p.status.label.clone())
                .key("status-label")
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .truncate()
                .shrink(),
        );
    if d.needed > 0 {
        content = content.child(
            row()
                .key("status-needed")
                .h(18.0)
                .px(6.0)
                .center_y()
                .radius(theme::BADGE_RADIUS)
                .fill(theme::tokens(k.dark).warning.alpha(0.16))
                .child(
                    text(format!("{} needed", d.needed))
                        .font(k.ty.small_medium)
                        .color(k.c.text_base),
                ),
        );
    }
    content = content.child(
        text(format!("{} →", d.label))
            .key("status-destination")
            .font(k.ty.small_medium)
            .color(k.c.text_muted),
    );
    let request = d.selected.as_ref().map(|r| r.id());
    let help = format!("{} {}.", p.status.explanation, d.label);
    row().key("status").w_full().child(
        press_row(k, "status-row", "Session state", content, move |s, tx| {
            s.go_to_current(request.clone(), placement, tx)
        })
        .help(help),
    )
}

/// Mode at the leading end; the ticks and Spend at the trailing end.
fn foot_row(s: &State, p: &Page, k: &Kit, layer: &mut Vec<El>) -> El {
    let mode = if p.live {
        controls::mode(s, p.snapshot, k, layer)
    } else {
        let current = p.snapshot.mode().unwrap_or(Mode::Auto);
        Select::new("record-mode", &["auto", "hold"])
            .label("Mode")
            .appearance(SelectAppearance::Inline)
            .width(104.0)
            .current(Some(current.as_str()))
            .disabled(true)
            .build(k, layer)
            .help("A record: the mode cannot change here")
    };
    row()
        .key("foot-row")
        .w_full()
        .gap(theme::S3)
        .center_y()
        .child(mode)
        .child(el().grow(1.0).a11y_hidden())
        .child(
            text(snapshot_ticks(p.snapshot))
                .key("ticks")
                .font(theme::mono_small())
                .color(k.c.text_muted)
                .truncate()
                .shrink()
                .min_w(0.0)
                .help("Ticks the budget counted, of the limit. A walk that ended before its tick saved shows in Logs ▸ Ticks."),
        )
        .child(spend(s, p, k, layer))
}

/// A capacity bar on the counted part of the allowance: grey until 80%, then the warning, then
/// the critical hue at the allowance.
fn gauge(k: &Kit, fraction: f64, level: SpendLevel, width: f32) -> El {
    let t = theme::tokens(k.dark);
    let ink = match level {
        SpendLevel::Over => t.critical,
        SpendLevel::Near => t.warning,
        SpendLevel::Normal => t.ink2,
    };
    let part = (fraction.clamp(0.0, 1.0) as f32) * width;
    row()
        .key("spend-gauge")
        .w(width)
        .h(4.0)
        .radius(2.0)
        .fill(t.hair)
        .child(el().w(part).h(4.0).radius(2.0).fill(ink))
        .a11y_hidden()
}

/// Spend: the counted spend against the allowance; its popover holds the details and, on the
/// live page, Extend….
fn spend(s: &State, p: &Page, k: &Kit, layer: &mut Vec<El>) -> El {
    let details = SpendDetails::of(p.snapshot);
    let open = s.page.tool == Some(Tool::Spend);
    let headline = details.headline.clone();
    let mini = details.fraction.map(|f| gauge(k, f, details.level, 36.0));
    let trigger = Button::new(format!("Spend {headline}"))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .expanded(open)
        .label_with(move |_, ink| {
            row()
                .gap(theme::S2)
                .center_y()
                .child(text(headline).font(theme::mono_small()).color(ink))
                .children(mini)
        })
        .on_press(|s: &mut State| s.toggle_tool(Tool::Spend))
        .help(if p.live {
            "Spend: counted against the allowance. Details and Extend"
        } else {
            "Final spend: counted against the allowance. Details"
        })
        .build(k)
        .key("spend");
    let line = |key: &str, words: String| {
        text(words)
            .key(key)
            .font(k.ty.small_medium)
            .color(k.c.text_muted)
            .selectable(true)
            .selection_color(k.selection())
            .wrap()
    };
    let mut body = col()
        .key("spend-lines")
        .w(super::tools::POPOVER_BODY)
        .gap(theme::S2)
        .child(
            text(if p.live { "Spend" } else { "Final spend" })
                .key("spend-title")
                .role("heading")
                .font(theme::section())
                .color(k.c.text_base),
        )
        .child(
            text(details.counted.clone())
                .key("spend-counted")
                .font(k.ty.ui)
                .color(k.c.text_base)
                .wrap(),
        )
        .children(details.fraction.map(|f| gauge(k, f, details.level, 272.0)))
        .child(
            col()
                .w_full()
                .gap(2.0)
                .child(line("spend-total", details.total.clone()))
                .children(details.reader.clone().map(|r| line("spend-reader", r)))
                .children(
                    details
                        .connectors
                        .clone()
                        .map(|r| line("spend-connectors", r)),
                )
                .children(details.parts.clone().map(|r| line("spend-parts", r)))
                .children(details.active.clone().map(|r| line("spend-active", r))),
        );
    body = if p.live {
        body.child(seam(k)).child(controls::control(
            &s.session,
            "press-extend",
            "Extend…",
            extend_probe(),
            ButtonVariant::Outline,
            ControlSize::Regular,
            k,
            |s, _| {
                s.page.tool = None;
                s.open_extend();
            },
        ))
    } else {
        body.child(line(
            "spend-record",
            "A record: nothing more can be spent here.".to_string(),
        ))
    };
    Popover::new("spend-popover")
        .trigger(trigger)
        .label("Spend details")
        .open(open)
        .placement(Side::TopEnd)
        .on_close(|s: &mut State| s.page.tool = None)
        .child(body)
        .build(k, layer)
}

/// The record's foot in the composer's place: what the record is, Resume session where the
/// lobby allows it, Land where `Lobby::land_refusal` says nothing (else why not, as its help),
/// and the lobby's answers.
fn record_foot(s: &State, p: &Page, k: &Kit) -> El {
    let task = p.task.clone();
    let snapshot = p.snapshot;
    let listed = s
        .lobby
        .index()
        .and_then(|i| i.sessions.iter().find(|r| r.task == task));
    let driven = listed.map_or(snapshot.live, |r| r.live);
    let closed = snapshot.is_closed() || listed.is_some_and(|r| r.is_closed());
    let resumable = !closed && !driven && snapshot.terminal.as_deref() != Some("abandoned");
    let then = if closed || (!driven && !resumable) {
        "nothing runs again."
    } else if driven {
        "a brain drives it; this window is not attached to it."
    } else {
        match p.status.kind {
            Kind::Parked => "Resume session wakes it in the brain.",
            Kind::BrainGone => "Resume session starts it again.",
            _ => "Resume session continues it in the brain.",
        }
    };
    let landing = s.lobby.is_landing(&task);
    let mut line = row()
        .key("record-foot-row")
        .w_full()
        .gap(theme::S3)
        .center_y()
        .child(
            rune::icon(k.glyph.lock, 11.0)
                .color(k.c.text_muted)
                .a11y_hidden(),
        )
        .child(
            text(format!("Read-only record · {}; {then}", p.status.label))
                .key("record-foot-words")
                .font(k.ty.small_medium)
                .color(k.c.text_muted)
                .wrap()
                .grow(1.0)
                .shrink(),
        );
    if resumable {
        let refusal = if landing {
            Some("A land of this session waits for its answer".to_string())
        } else {
            s.lobby.resume_refusal(&task)
        };
        let resume_task = task.clone();
        line = line.child(
            Button::new("Resume session")
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Regular)
                .disabled(refusal.is_some())
                .help(refusal.unwrap_or_else(|| {
                    "Wake this session: the brain resumes it and the window attaches".to_string()
                }))
                .on_press_tx(move |s: &mut State, tx| s.resume_session(&resume_task, tx))
                .build(k)
                .key("resume-session"),
        );
    }
    let refusal = s.lobby.land_refusal(&task);
    let land_task = task.clone();
    line = line.child(
        Button::new(if landing { "Landing…" } else { "Land" })
            .variant(ButtonVariant::Neutral)
            .control_size(ControlSize::Regular)
            .disabled(refusal.is_some())
            .help(refusal.unwrap_or_else(|| {
                format!(
                    "Push the accepted work to the project's repository as protean/{task}; you merge it yourself"
                )
            }))
            .on_press_tx(move |s: &mut State, tx| s.land(&land_task, tx))
            .build(k)
            .key("land"),
    );
    let said = |key: &str, words: String| {
        text(words)
            .key(key)
            .font(k.ty.small_medium)
            .color(k.c.text_muted)
            .selectable(true)
            .selection_color(k.selection())
            .wrap()
    };
    let mut foot = col().key("record-foot").w_full().gap(theme::S1).child(line);
    if let Some(landed) = &snapshot.landed {
        foot = foot.child(said("landed-line", landed_line(landed, &task)));
    }
    if let Some(words) = s.resume_words(&task) {
        foot = foot.child(said("resume-outcome", words));
    }
    match s.lobby.land_outcome(&task) {
        Some(LandOutcome::Landed(_)) if snapshot.landed.is_some() => {}
        Some(outcome) if !landing => foot = foot.child(said("land-outcome", outcome.words(&task))),
        _ => {}
    }
    foot
}
