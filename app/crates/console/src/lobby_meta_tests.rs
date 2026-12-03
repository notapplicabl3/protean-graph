//! The title rule, the sidebar's list, the presses with their refusals and their answers, Undo,
//! and the search, against the fixture `lobby-meta.json` (a lobby that lists `meta`) and the same
//! index without the capability.

use super::*;
use crate::lobby::LobbyEvent;
use crate::models::SessionIndex;
use std::time::Instant;

const META: &str = include_str!("../fixtures/lobby-meta.json");

fn index(meta: bool) -> SessionIndex {
    let mut index: SessionIndex = serde_json::from_str(META).expect("the fixture reads");
    if !meta {
        index.capabilities.retain(|c| c != META_CAPABILITY);
    }
    index
}

fn lobby(meta: bool) -> Lobby {
    let mut lobby = Lobby::new();
    lobby.apply(LobbyEvent::Index {
        index: index(meta),
        now: Instant::now(),
    });
    lobby
}

fn tasks(rows: &[SessionSummary]) -> Vec<&str> {
    rows.iter().map(|s| s.task.as_str()).collect()
}

fn row<'a>(lobby: &'a Lobby, task: &str) -> &'a SessionSummary {
    let index = lobby.index().expect("an index");
    index
        .sessions
        .iter()
        .find(|s| s.task == task)
        .expect("listed")
}

const TICKS: &str = "task-20261022T180000";
const VIEWER: &str = "task-20261021T120000";
const READER: &str = "task-20261020T090000";
const LEDGER: &str = "task-20261019T150000";
const LIVE: &str = "task-20261018T090000";
const BADGE: &str = "task-20261017T110000";

#[test]
fn the_title_is_the_operators_else_the_first_line_of_the_seed() {
    let lobby = lobby(true);
    assert_eq!(lobby.title_of(row(&lobby, TICKS)), "Tick band drift");
    assert_eq!(
        lobby.title_of(row(&lobby, VIEWER)),
        "Sketch a viewer for star charts, the way an atlas app shows them"
    );
    // An empty title is no title.
    assert_eq!(
        lobby.title_of(row(&lobby, BADGE)),
        "Find why the badge count lags"
    );
    let mut summary = SessionSummary {
        task: "task-9".into(),
        thought: "\n  first words \nsecond".into(),
        title: Some("  ".into()),
        ..SessionSummary::default()
    };
    assert_eq!(title(&summary, true), "first words");
    summary.thought = " \n ".into();
    assert_eq!(title(&summary, true), "task-9", "no words: the id");
    summary.title = Some(" Named ".into());
    assert_eq!(title(&summary, true), "Named");
    assert_eq!(title(&summary, false), "task-9", "without meta, no title");
    // The title bar of a page: by the index, else the seed's first line.
    assert_eq!(lobby.title_for(TICKS, "anything"), "Tick band drift");
    assert_eq!(lobby.title_for("task-x", "a seed\nmore"), "a seed");
    assert_eq!(
        self::lobby(false).title_for(TICKS, "Why do the tick bands drift?"),
        "Why do the tick bands drift?"
    );
}

#[test]
fn the_pinned_group_comes_first_and_the_project_groups_keep_neither_pinned_nor_archived() {
    let lobby = lobby(true);
    let list = lobby.sidebar_list();
    assert_eq!(tasks(&list.pinned), [TICKS, LIVE], "newest first");
    let groups: Vec<(&str, Vec<&str>)> = list
        .groups
        .iter()
        .map(|g| (g.title(), tasks(&g.rows)))
        .collect();
    assert_eq!(
        groups,
        [("protean-mac", vec![VIEWER]), ("protean", vec![BADGE])],
        "no scratch group: both scratch sessions are pinned"
    );
    assert_eq!(tasks(&list.archived), [READER, LEDGER]);
    assert_eq!(list.archived.len(), 2, "the Archived row's count");
    // A pinned session that is archived shows in no group, and not under Pinned.
    let mut sessions = index(true).sessions;
    sessions[0].archived = true;
    let list = sidebar_list(&sessions, true);
    assert_eq!(tasks(&list.pinned), [LIVE]);
    assert_eq!(tasks(&list.archived), [TICKS, READER, LEDGER]);
    // Nothing archived: no Archived row.
    for s in &mut sessions {
        s.archived = false;
    }
    assert!(sidebar_list(&sessions, true).archived.is_empty());
}

#[test]
fn without_meta_the_groups_the_titles_and_the_search_are_those_of_before() {
    let mut lobby = lobby(false);
    let sessions = index(false).sessions;
    assert!(!lobby.serves_meta());
    let list = lobby.sidebar_list();
    assert!(list.pinned.is_empty() && list.archived.is_empty());
    assert_eq!(list.groups, group_by_project(&sessions));
    for summary in &sessions {
        assert_eq!(
            lobby.title_of(summary),
            first_line(&summary.thought, &summary.task)
        );
        assert_eq!(mark(summary, false), None);
        assert!(lobby.meta_items(&summary.task).is_empty());
    }
    for query in [
        "",
        "budget",
        "ledger",
        "tick band",
        "protean",
        "scratch",
        "task-2026101",
    ] {
        let before = crate::record::search::filter(&sessions, query);
        assert_eq!(lobby.search(query), before, "the query {query:?}");
    }
    assert_eq!(
        lobby.meta_press(TICKS, MetaPress::Pin),
        LobbyStep::NotSent("this lobby does not keep titles, pins or archive marks".into())
    );
    assert!(lobby.archived_notice().is_none());
}

#[test]
fn the_search_matches_a_title_and_a_standing_and_marks_an_archived_result() {
    let lobby = lobby(true);
    let found = |query: &str| -> Vec<String> {
        lobby.search(query).iter().map(|s| s.task.clone()).collect()
    };
    // The title only: the seed says "tick bands drift", the title "Tick band drift".
    assert_eq!(found("band drift"), [TICKS]);
    assert_eq!(
        found("LEDGER FORMATS"),
        [LEDGER],
        "any case, an archived one"
    );
    // The standing only: no seed, title, project or id says "budget column".
    assert_eq!(found("budget column"), [LEDGER]);
    assert_eq!(
        found("budget"),
        [READER, LEDGER, BADGE],
        "the lobby's order"
    );
    assert_eq!(found("scratch"), [TICKS, LIVE]);
    assert_eq!(found("task-20261017"), [BADGE]);
    assert_eq!(found("").len(), 6, "an empty query: every session");
    let marks: Vec<Option<&str>> = lobby
        .search("budget")
        .into_iter()
        .map(|s| mark(s, lobby.serves_meta()))
        .collect();
    assert_eq!(marks, [Some("Archived"), Some("Archived"), None]);
}

#[test]
fn the_menu_has_rename_pin_and_archive_in_order_and_hides_what_does_not_apply() {
    let lobby = lobby(true);
    assert_eq!(
        lobby.meta_items(VIEWER),
        [MetaItem::Rename, MetaItem::Pin, MetaItem::Archive]
    );
    assert_eq!(
        lobby.meta_items(TICKS),
        [MetaItem::Rename, MetaItem::Unpin, MetaItem::Archive]
    );
    assert_eq!(lobby.meta_items(READER), [MetaItem::Unarchive]);
    assert!(lobby.meta_items("task-x").is_empty());
    let words: Vec<(&str, &str)> = [
        MetaItem::Rename,
        MetaItem::Pin,
        MetaItem::Unpin,
        MetaItem::Archive,
        MetaItem::Unarchive,
    ]
    .iter()
    .map(|i| (i.label(), i.menu_title()))
    .collect();
    assert_eq!(
        words,
        [
            ("Rename", "Rename Session…"),
            ("Pin", "Pin Session"),
            ("Unpin", "Unpin Session"),
            ("Archive", "Archive Session"),
            ("Unarchive", "Unarchive Session"),
        ]
    );
    assert_eq!(
        (PINNED, ARCHIVED, SESSION_ARCHIVED, UNDO),
        ("Pinned", "Archived", "Session archived", "Undo")
    );
}

/// The one effect of a sent press.
fn sent(step: LobbyStep) -> (PressId, String, MetaChange) {
    let LobbyStep::Sent { id, effects } = step else {
        panic!("the press goes: {step:?}")
    };
    match effects.as_slice() {
        [
            LobbyEffect::Meta {
                id: e,
                task,
                change,
            },
        ] if *e == id => (id, task.clone(), change.clone()),
        other => panic!("one meta effect: {other:?}"),
    }
}

#[test]
fn a_press_is_pending_until_the_answer_and_the_list_changes_only_from_the_lobbys_words() {
    let mut lobby = lobby(true);
    let (id, task, change) = sent(lobby.meta_press(VIEWER, MetaPress::Rename("  Viewer  ".into())));
    assert_eq!(task, VIEWER);
    assert_eq!(
        change,
        MetaChange {
            title: Some("Viewer".into()),
            ..MetaChange::default()
        },
        "only the key that changes, its outer white space removed"
    );
    assert!(lobby.is_meta_pending(VIEWER));
    assert_eq!(
        row(&lobby, VIEWER).title,
        None,
        "nothing changes before the answer"
    );
    assert_eq!(
        lobby.meta_press(VIEWER, MetaPress::Pin),
        LobbyStep::NotSent(format!(
            "a change to {VIEWER} is already waiting for its answer"
        ))
    );
    // Another session can go meanwhile.
    let (pin, _, change) = sent(lobby.meta_press(BADGE, MetaPress::Pin));
    assert_eq!(change.pinned, Some(true));
    assert_eq!((change.title, change.archived), (None, None));
    // An answer to another press changes nothing.
    assert!(
        lobby
            .apply(LobbyEvent::MetaSet {
                id: PressId(id.0 + 100),
                task: VIEWER.into(),
                result: Ok(SessionMeta::default()),
            })
            .is_empty()
    );
    assert!(lobby.is_meta_pending(VIEWER));
    // The lobby's three values go in, as it answered them.
    let effects = lobby.apply(LobbyEvent::MetaSet {
        id,
        task: VIEWER.into(),
        result: Ok(SessionMeta {
            title: Some("Viewer".into()),
            pinned: false,
            archived: false,
        }),
    });
    assert_eq!(effects, [LobbyEffect::Repoll], "the next /sessions follows");
    assert!(!lobby.is_meta_pending(VIEWER));
    assert_eq!(lobby.title_of(row(&lobby, VIEWER)), "Viewer");
    lobby.apply(LobbyEvent::MetaSet {
        id: pin,
        task: BADGE.into(),
        result: Ok(SessionMeta {
            title: None,
            pinned: true,
            archived: false,
        }),
    });
    assert_eq!(tasks(&lobby.sidebar_list().pinned), [TICKS, LIVE, BADGE]);
    // The next /sessions is the truth again.
    lobby.apply(LobbyEvent::Index {
        index: index(true),
        now: Instant::now(),
    });
    assert_eq!(row(&lobby, VIEWER).title, None);
    assert!(lobby.take_meta_notices().is_empty(), "no refusal");
}

#[test]
fn a_refusal_of_the_lobby_changes_nothing_and_says_why_in_its_words() {
    let mut lobby = lobby(true);
    let (id, ..) = sent(lobby.meta_press(VIEWER, MetaPress::Archive));
    let effects = lobby.apply(LobbyEvent::MetaSet {
        id,
        task: VIEWER.into(),
        result: Err(BrainError::Refused {
            status: 500,
            error: "session meta: disk full".into(),
        }),
    });
    assert!(effects.is_empty());
    assert!(!row(&lobby, VIEWER).archived);
    assert!(
        lobby.archived_notice().is_none(),
        "no Undo for a refused archive"
    );
    assert_eq!(
        lobby.take_meta_notices(),
        [MetaNotice {
            title: "Archive: refused".into(),
            line: Some("session meta: disk full".into()),
        }]
    );
    assert!(lobby.take_meta_notices().is_empty(), "each notice once");
    // No answer: the write may have landed, so the list is read again.
    let (id, ..) = sent(lobby.meta_press(VIEWER, MetaPress::Pin));
    let effects = lobby.apply(LobbyEvent::MetaSet {
        id,
        task: VIEWER.into(),
        result: Err(BrainError::Transport("timed out".into())),
    });
    assert_eq!(effects, [LobbyEffect::Repoll]);
    assert_eq!(
        lobby.take_meta_notices(),
        [MetaNotice {
            title: "No answer from the lobby".into(),
            line: Some("Pin may or may not have landed: no answer: timed out".into()),
        }]
    );
}

#[test]
fn each_refusal_is_mirrored_before_a_send() {
    let long = "x".repeat(TITLE_LIMIT + 1);
    let mut lobby = lobby(true);
    let refused = |lobby: &mut Lobby, task: &str, press: MetaPress| {
        let why = lobby.meta_refusal(task, &press);
        assert_eq!(
            lobby.meta_press(task, press),
            LobbyStep::NotSent(why.clone().unwrap_or_default())
        );
        why
    };
    assert_eq!(
        refused(&mut lobby, VIEWER, MetaPress::Rename(long.clone())).as_deref(),
        Some("the title is longer than 120 characters")
    );
    // At the limit, and longer only by its outer white space, it goes.
    let at_limit = format!("  {}  ", "é".repeat(TITLE_LIMIT));
    assert_eq!(
        lobby.meta_refusal(VIEWER, &MetaPress::Rename(at_limit)),
        None
    );
    assert_eq!(
        refused(&mut lobby, "task-x", MetaPress::Pin).as_deref(),
        Some("no session task-x")
    );
    assert_eq!(
        refused(&mut lobby, "", MetaPress::Pin).as_deref(),
        Some("no session named")
    );
    assert_eq!(
        refused(&mut self::lobby(false), VIEWER, MetaPress::Pin).as_deref(),
        Some("this lobby does not keep titles, pins or archive marks")
    );
    assert_eq!(
        refused(&mut Lobby::new(), VIEWER, MetaPress::Pin).as_deref(),
        Some("this lobby does not keep titles, pins or archive marks"),
        "no index yet"
    );
    lobby.apply(LobbyEvent::Absent {
        reason: "the lobby (pid 9) is gone".into(),
        now: Instant::now(),
    });
    assert_eq!(
        refused(&mut lobby, VIEWER, MetaPress::Archive).as_deref(),
        Some("no lobby is attached")
    );
    assert!(!lobby.is_meta_pending(VIEWER), "a refusal sends nothing");
}

#[test]
fn undo_unarchives_the_last_archived_session_once() {
    let mut lobby = lobby(true);
    let archive = |lobby: &mut Lobby, task: &str| {
        let (id, ..) = sent(lobby.meta_press(task, MetaPress::Archive));
        lobby.apply(LobbyEvent::MetaSet {
            id,
            task: task.into(),
            result: Ok(SessionMeta {
                archived: true,
                ..SessionMeta::default()
            }),
        });
    };
    assert!(lobby.archived_notice().is_none());
    archive(&mut lobby, VIEWER);
    assert_eq!(
        lobby.archived_notice().map(|s| s.task.as_str()),
        Some(VIEWER),
        "the notice shows after the lobby's answer"
    );
    assert_eq!(
        tasks(&lobby.sidebar_list().archived),
        [VIEWER, READER, LEDGER]
    );
    let (id, task, change) = sent(lobby.undo_archive());
    assert_eq!((task.as_str(), change.archived), (VIEWER, Some(false)));
    assert!(lobby.archived_notice().is_none(), "one press");
    assert_eq!(
        lobby.undo_archive(),
        LobbyStep::NotSent("nothing to undo".into())
    );
    lobby.apply(LobbyEvent::MetaSet {
        id,
        task: VIEWER.into(),
        result: Ok(SessionMeta::default()),
    });
    assert!(!row(&lobby, VIEWER).archived);
    // Archiving another session ends the Undo of the first.
    archive(&mut lobby, VIEWER);
    archive(&mut lobby, BADGE);
    assert_eq!(
        lobby.archived_notice().map(|s| s.task.as_str()),
        Some(BADGE)
    );
    // A dismissed notice has no Undo.
    lobby.dismiss_archived();
    assert!(lobby.archived_notice().is_none());
    assert_eq!(
        lobby.undo_archive(),
        LobbyStep::NotSent("nothing to undo".into())
    );
    // A session that the next /sessions lists as not archived has no notice.
    archive(&mut lobby, TICKS);
    lobby.apply(LobbyEvent::Index {
        index: index(true),
        now: Instant::now(),
    });
    assert!(lobby.archived_notice().is_none());
}

#[test]
fn a_rename_to_the_title_that_shows_changes_nothing() {
    let lobby = lobby(true);
    assert!(!lobby.renames(TICKS, " Tick band drift "));
    assert!(lobby.renames(TICKS, "Tick drift"));
    assert!(lobby.renames(TICKS, ""), "an empty text removes the title");
    assert!(!lobby.renames(VIEWER, &lobby.title_of(row(&lobby, VIEWER))));
    assert!(!lobby.renames(VIEWER, "  "), "no title to remove");
    assert!(lobby.renames(VIEWER, "Viewer"));
}

#[test]
fn homes_current_line_and_last_session_card_name_the_session_by_the_title_rule() {
    let with = lobby(true);
    let (summary, title) = with.current_titled().expect("the current session");
    assert_eq!(summary.task, LIVE);
    assert_eq!(
        title, "Hello file in one line",
        "the operator's title, not the seed"
    );
    assert_eq!(
        with.listed_title(LEDGER).as_deref(),
        Some("Ledger formats"),
        "the card's session, by the rule"
    );
    assert_eq!(
        with.listed_title(BADGE).as_deref(),
        Some("Find why the badge count lags"),
        "an empty title is the seed's first line"
    );
    assert_eq!(with.listed_title("task-unknown"), None);
    // Without meta: the seed's first line, as before.
    let without = lobby(false);
    assert_eq!(
        without.current_titled().map(|(_, t)| t).as_deref(),
        Some("dry scenario: think")
    );
    assert_eq!(
        without.listed_title(LEDGER).as_deref(),
        Some("Compare the two ledger formats")
    );
    // No current session, or one that the index does not list: no line.
    let mut none = index(true);
    none.current = None;
    let mut lobby = Lobby::new();
    lobby.apply(LobbyEvent::Index {
        index: none,
        now: Instant::now(),
    });
    assert_eq!(lobby.current_titled(), None);
}

#[test]
fn the_projects_status_words_do_not_count_an_archived_session() {
    let newest = |lobby: &Lobby, project: &str| {
        lobby
            .project_rows()
            .into_iter()
            .find(|r| r.project == project)
            .and_then(|r| r.newest)
            .map(|s| s.task)
    };
    let with = lobby(true);
    // `protean`: its newest session (the reader budget) is archived; the badge session counts.
    assert_eq!(newest(&with, "protean").as_deref(), Some(BADGE));
    assert_eq!(newest(&with, "protean-mac").as_deref(), Some(VIEWER));
    // Without meta, an archive mark is not known: the newest session, as before.
    let without = lobby(false);
    assert_eq!(newest(&without, "protean").as_deref(), Some(READER));
    // A project whose sessions are all archived keeps its row, with no status words.
    let mut index = index(true);
    for s in &mut index.sessions {
        if s.project == "protean" {
            s.archived = true;
        }
    }
    let mut all = Lobby::new();
    all.apply(LobbyEvent::Index {
        index,
        now: Instant::now(),
    });
    let rows = all.project_rows();
    let row = rows
        .iter()
        .find(|r| r.project == "protean")
        .expect("the row stays");
    assert_eq!(row.newest, None);
}

#[test]
fn the_sessions_heading_counts_the_pinned_and_grouped_rows_and_not_the_archived() {
    let list = lobby(true).sidebar_list();
    assert_eq!(list.shown(), 4, "two pinned and two grouped");
    assert_eq!(list.archived.len(), 2, "apart under the Archived row");
    let all = lobby(false).sidebar_list();
    assert_eq!(
        all.shown(),
        index(false).sessions.len(),
        "without meta, every row"
    );
}
