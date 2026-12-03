//! Logs (`Panes.swift`, `LogDrawer`): one drawer under the flow with four segments. Events are
//! the rows since the app attached (a record: the lobby's log page); Transcript is the
//! transcript's history page where the capability is listed; Ticks are the log's events as the
//! brain's walks (`record::walks::TickBand`), one row per band that opens to its events; on a
//! brain that walks the beat, a band's second line names its phases with the step's nodes and
//! what triage found (`record::beat::BeatWalk`);
//! Connection is `record::readouts::ConnectionText`. Load earlier shows where the history says
//! earlier lines exist.

use super::session_page::Page;
use super::{chevron, events, heading, note, press_row, quiet};
use crate::state::{LogSegment, State};
use crate::theme;
use console::EventItem;
use console::models::{HistoryCursor, HistoryPage, HistorySource};
use console::record::beat::{BeatWalk, WalkPart};
use console::record::readouts::{ConnectionFacts, ConnectionText};
use console::record::usd;
use console::record::walks::TickBand;
use console::session::Phase;
use rune::{El, ScrollSpec, col, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, SegmentedControl,
};

/// The body's one height for every segment, so a switch never moves the flow.
pub const BODY_HEIGHT: f32 = 172.0;
/// How many bands the Ticks segment keeps, newest last.
pub const BAND_LIMIT: usize = 60;
/// The words for a brain or a lobby without `/history` (`HistoryWords`).
pub const UNAVAILABLE: &str = "History unavailable from this brain";
pub const NOT_LOADED: &str = "Earlier lines not loaded";
pub const LOADING: &str = "Loading history…";

pub fn drawer(s: &State, p: &Page, k: &Kit) -> El {
    let segment = s.page.log_segment;
    let labels: Vec<&str> = LogSegment::ALL.iter().map(|g| g.title()).collect();
    let segments = SegmentedControl::new(&labels, Some(segment.index()))
        .label("Logs segment")
        .fit()
        .on_pick(|s: &mut State, i: usize, _| {
            if let Some(seg) = LogSegment::ALL.get(i) {
                s.pick_segment(*seg);
            }
        })
        .build(k);
    let head = row()
        .key("logs-head")
        .w_full()
        .h(40.0)
        .px(theme::INSET)
        .gap(theme::S2)
        .center_y()
        .child(heading(k, "Logs"))
        .child(row().key("logs-segments").child(segments))
        .child(
            text(coverage(s, p, segment))
                .key("logs-coverage")
                .font(k.ty.small_medium)
                .color(k.c.text_muted)
                .truncate()
                .shrink(),
        )
        .child(rune::el().grow(1.0).a11y_hidden())
        .child(
            IconButton::new(k.glyph.close)
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Regular)
                .label("Hide logs")
                .help("Hide logs (⇧⌘Y)")
                .on_press(|s: &mut State| s.toggle_logs())
                .build(k)
                .key("logs-close"),
        );
    let body = match segment {
        LogSegment::Events => events_segment(s, p, k),
        LogSegment::Transcript => transcript(s, p, k),
        LogSegment::Ticks => ticks(s, p, k),
        LogSegment::Connection => connection(s, p, k),
    };
    col()
        .key("logs")
        .w_full()
        .fill(theme::tokens(k.dark).surface)
        .child(super::seam(k))
        .child(head)
        .child(
            col()
                .key("logs-body")
                .w_full()
                .h(BODY_HEIGHT)
                .px(theme::INSET)
                .pb(theme::S1)
                .child(body),
        )
}

/// The history page of `source` for the page's session, from its owner now.
fn page_of<'a>(
    s: &'a State,
    p: &Page,
    source: HistorySource,
) -> Option<&'a Result<HistoryPage, String>> {
    if s.console_serves(&p.task) {
        s.session.history_page(source)
    } else {
        s.lobby.history_page(&p.task, source)
    }
}

/// Whether the owner serves `/history`.
fn serves(s: &State, p: &Page) -> bool {
    if s.console_serves(&p.task) {
        p.snapshot.supports("history")
    } else {
        s.lobby.supports("history")
    }
}

fn coverage(s: &State, p: &Page, segment: LogSegment) -> String {
    let range = |page: &HistoryPage| format!("bytes {}–{} of {}", page.from, page.to, page.size);
    let held = |source| match page_of(s, p, source) {
        Some(Ok(page)) => range(page),
        _ if serves(s, p) => NOT_LOADED.to_string(),
        _ => UNAVAILABLE.to_string(),
    };
    match segment {
        LogSegment::Connection => connection_text(s, p).coverage,
        LogSegment::Transcript => held(HistorySource::Transcript),
        LogSegment::Events | LogSegment::Ticks if p.live => {
            let since = connection_text(s, p).coverage;
            let earlier = if serves(s, p) {
                NOT_LOADED
            } else {
                UNAVAILABLE
            };
            format!("{since} · {earlier}")
        }
        LogSegment::Events | LogSegment::Ticks => format!("Record: {}", held(HistorySource::Log)),
    }
}

/// Load earlier where the page says earlier lines exist, and Newest where newer ones do. On
/// the live page with no page yet, Load earlier asks for the log's newest page.
fn paging(s: &State, p: &Page, source: HistorySource, k: &Kit) -> Option<El> {
    if !serves(s, p) {
        return None;
    }
    let page = match page_of(s, p, source) {
        Some(Ok(page)) => Some(page),
        _ => None,
    };
    // The live page's Events are the rows since attach: the first Load earlier shows the log's
    // page above them, asking for it when none is held.
    let first = p.live && source == HistorySource::Log && !s.page.earlier_shown(&p.task);
    let earlier = if first {
        Some(page.is_none().then_some(HistoryCursor::Newest))
    } else {
        page.filter(|pg| pg.older)
            .map(|pg| Some(HistoryCursor::Before(pg.from)))
    };
    let newer = page
        .filter(|pg| pg.newer && !first)
        .map(|_| Some(HistoryCursor::Newest));
    if earlier.is_none() && newer.is_none() {
        return None;
    }
    let button = |key: &str, label: &str, cursor: Option<HistoryCursor>| {
        let task = p.task.clone();
        Button::new(label)
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut State| {
                s.page.show_earlier(&task);
                if let Some(cursor) = cursor {
                    s.load_history(&task, source, cursor);
                }
            })
            .build(k)
            .key(key)
    };
    Some(
        row()
            .key("paging")
            .gap(theme::S1)
            .children(earlier.map(|c| button("load-earlier", "Load earlier", c)))
            .children(newer.map(|c| button("load-newest", "Newest", c))),
    )
}

fn scroll(key: &str, rows: Vec<El>, stick_bottom: bool) -> El {
    col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom })
        .child(col().w_full().children(rows))
}

fn page_rows(page: &HistoryPage, k: &Kit) -> Vec<El> {
    page.lines.iter().map(|e| events::entry_row(k, e)).collect()
}

fn events_segment(s: &State, p: &Page, k: &Kit) -> El {
    let mut out = col().w_full().h_full().min_h(0.0).gap(theme::S1);
    out = out.children(paging(s, p, HistorySource::Log, k));
    if p.live {
        if s.page.earlier_shown(&p.task)
            && let Some(Ok(page)) = page_of(s, p, HistorySource::Log)
        {
            out = out.child(note(
                k,
                "earlier-head",
                format!(
                    "From the log, bytes {}–{} of {}:",
                    page.from, page.to, page.size
                ),
            ));
            out = out.child(scroll("earlier-lines", page_rows(page, k), false).max_h(72.0));
        }
        return out.child(events::rows(&s.session, k));
    }
    let rows = match page_of(s, p, HistorySource::Log) {
        Some(Ok(page)) if page.lines.is_empty() => {
            vec![quiet(k, "record-log-empty", "The log has no lines.")]
        }
        Some(Ok(page)) => page_rows(page, k),
        Some(Err(error)) => vec![quiet(
            k,
            "record-log-error",
            format!("The lobby could not read the log: {error}"),
        )],
        None if serves(s, p) => vec![quiet(k, "record-log-loading", LOADING)],
        None => vec![quiet(k, "record-log-none", "This lobby serves no history.")],
    };
    out.child(scroll("events", rows, false))
}

fn transcript(s: &State, p: &Page, k: &Kit) -> El {
    let mut out = col().w_full().h_full().min_h(0.0).gap(theme::S1);
    if !serves(s, p) {
        return out.child(quiet(k, "transcript-none", UNAVAILABLE));
    }
    out = out.children(paging(s, p, HistorySource::Transcript, k));
    let rows = match page_of(s, p, HistorySource::Transcript) {
        Some(Ok(page)) if page.lines.is_empty() => vec![quiet(
            k,
            "transcript-empty",
            "The transcript has no lines in this page.",
        )],
        Some(Ok(page)) => page_rows(page, k),
        Some(Err(error)) => vec![quiet(k, "transcript-error", error.clone())],
        None => vec![quiet(k, "transcript-loading", LOADING)],
    };
    out.child(scroll("transcript", rows, true))
}

/// The bands of the page's events: the stream's since attach on the live page, the log page's
/// for a record.
fn bands(s: &State, p: &Page) -> Vec<TickBand> {
    if p.live {
        let first = s.session.events_dropped();
        let events: Vec<(u64, console::Event)> = s
            .session
            .events()
            .iter()
            .enumerate()
            .filter_map(|(i, item)| match item {
                EventItem::Event(e) => Some((first + i as u64, e.clone())),
                _ => None,
            })
            .collect();
        return TickBand::bands(&events, BAND_LIMIT);
    }
    match page_of(s, p, HistorySource::Log) {
        Some(Ok(page)) => TickBand::from_log(&page.lines, BAND_LIMIT),
        _ => Vec::new(),
    }
}

fn ticks(s: &State, p: &Page, k: &Kit) -> El {
    let bands = bands(s, p);
    if bands.is_empty() {
        return quiet(k, "ticks-empty", "No tick events in the loaded lines.");
    }
    let rows: Vec<El> = bands
        .iter()
        .enumerate()
        .map(|(i, band)| band_row(s, p, i, band, k))
        .collect();
    scroll("ticks-list", rows, true)
}

fn band_row(s: &State, p: &Page, index: usize, band: &TickBand, k: &Kit) -> El {
    let id = band.id();
    let open = s.page.band_open(&p.task, &id);
    let charge = band.charged();
    let line = row()
        .w_full()
        .min_h(24.0)
        .px(theme::S1)
        .gap(theme::S2)
        .center_y()
        .child(chevron(k, open))
        .child(
            text(band.label())
                .key("band-label")
                .font(theme::mono_small())
                .color(k.c.text_base)
                .w(44.0),
        )
        .child(
            text(band.title())
                .key("band-title")
                .font(k.ty.text_xsmall)
                .color(k.c.text_base)
                .truncate()
                .shrink(),
        )
        .children(band.note().map(|n| {
            text(n)
                .key("band-note")
                .font(k.ty.small_medium)
                .color(k.c.warning.fg)
                .truncate()
                .shrink()
        }))
        .child(rune::el().grow(1.0).a11y_hidden())
        .child(
            text(format!("{} events", band.items.len()))
                .font(k.ty.small)
                .color(k.c.text_faint),
        )
        .child(
            text(usd(charge))
                .key("band-charge")
                .font(theme::mono_small())
                .color(k.c.text_muted),
        );
    let toggle = id.clone();
    let mut block = col().key(format!("band-{index}")).w_full().child(press_row(
        k,
        format!("band-row-{index}"),
        format!("{} · {}", band.label(), band.title()),
        line,
        move |s: &mut State, _| {
            if let Some(task) = s.page_task() {
                s.page.toggle_band(&task, &toggle);
            }
        },
    ));
    if let Some(walk) = band
        .fired
        .as_ref()
        .and_then(|f| BeatWalk::of(f, p.snapshot))
    {
        block = block.child(beat_line(index, &walk, k));
    }
    if open {
        block = block.child(
            col()
                .key(format!("band-{index}-items"))
                .w_full()
                .pl(20.0)
                .children(band.items.iter().enumerate().map(|(j, item)| {
                    events::row_el(
                        k,
                        format!("band-{index}-item-{j}"),
                        events::clock(item.event.ts.as_deref()),
                        item.event.event.clone(),
                        events::line(&item.event.event, &item.event.fields),
                        false,
                    )
                })),
        );
    }
    block
}

/// A beat's walk under its band: the phases in the muted mono face, the step's nodes in the base
/// ink between them, then what triage found.
fn beat_line(index: usize, walk: &BeatWalk, k: &Kit) -> El {
    let mut parts = row()
        .key(format!("band-{index}-walk"))
        .role("group")
        .label(walk.text())
        .gap(theme::S1)
        .center_y();
    for (i, part) in walk.parts.iter().enumerate() {
        if i > 0 {
            parts = parts.child(text("·").font(theme::mono_small()).color(k.c.text_faint));
        }
        parts = parts.child(match part {
            WalkPart::Phase(name) => text(name.clone())
                .font(theme::mono_small())
                .color(k.c.text_muted),
            WalkPart::Nodes(nodes) => text(nodes.join(" → "))
                .font(theme::mono_small())
                .color(k.c.text_base),
        });
    }
    row()
        .w_full()
        .pl(20.0 + 44.0 + theme::S2 * 2.0)
        .pr(theme::S1)
        .pb(2.0)
        .gap(theme::S3)
        .center_y()
        .child(parts)
        .children(walk.triggers.clone().map(|words| {
            text(words)
                .key(format!("band-{index}-triggers"))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate()
                .shrink()
        }))
}

fn connection_text(s: &State, p: &Page) -> ConnectionText {
    let (now, offset) = s.now();
    if p.live {
        let facts = s.times.facts(&s.session, now);
        ConnectionText::new(&facts, s.times.last_line_at, false, now, offset)
    } else {
        ConnectionText::new(&ConnectionFacts::default(), None, true, now, offset)
    }
}

fn connection(s: &State, p: &Page, k: &Kit) -> El {
    let c = connection_text(s, p);
    let reconnecting = p.live && matches!(s.session.phase(), Phase::Reconnecting { .. });
    let lines: Vec<El> = c
        .lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            row()
                .key(format!("connection-line-{i}"))
                .w_full()
                .gap(theme::S2)
                .items_start()
                .child(
                    text(line.label)
                        .font(k.ty.small_medium)
                        .color(k.c.text_muted)
                        .w(110.0),
                )
                .child(
                    text(line.value.clone())
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_base)
                        .selectable(true)
                        .wrap()
                        .grow(1.0)
                        .shrink(),
                )
        })
        .collect();
    col()
        .key("connection")
        .w_full()
        .h_full()
        .min_h(0.0)
        .gap(theme::S1)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(
            text(c.headline)
                .key("connection-headline")
                .font(k.ty.ui_medium)
                .color(if reconnecting {
                    k.c.warning.fg
                } else {
                    k.c.text_base
                })
                .wrap(),
        )
        .children(lines)
        .child(note(k, "connection-coverage", c.coverage))
}
