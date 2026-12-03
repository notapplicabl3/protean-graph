use super::*;
use crate::models::SessionSummary;
use crate::test_support::fixture;

fn summary(task: &str, project: &str, created: &str) -> SessionSummary {
    SessionSummary {
        task: task.into(),
        project: project.into(),
        created: created.into(),
        ..SessionSummary::default()
    }
}

fn tasks(groups: &[SidebarGroup]) -> Vec<Vec<&str>> {
    groups
        .iter()
        .map(|g| g.rows.iter().map(|r| r.task.as_str()).collect())
        .collect()
}

#[test]
fn group_by_project_orders_as_sidebar_grouping_swift_does() {
    // SidebarGroupingTests.twoProjectsAndScratch: the lobby's order is not the time order.
    let sessions = [
        summary("a1", "alpha", "2026-11-01T10:00:00+00:00"),
        summary("s1", "", "2026-11-05T12:00:00+00:00"),
        summary("b1", "beta", "2026-11-03T09:00:00+00:00"),
        summary("a2", "alpha", "2026-11-04T08:00:00+00:00"),
        summary("s2", "_root", "2026-11-02T07:00:00+00:00"),
    ];
    let groups = group_by_project(&sessions);
    assert_eq!(
        groups.iter().map(|g| g.title()).collect::<Vec<_>>(),
        ["alpha", "beta", "Scratch"]
    );
    assert_eq!(
        groups
            .iter()
            .map(|g| g.project.as_str())
            .collect::<Vec<_>>(),
        ["alpha", "beta", ""]
    );
    assert_eq!(
        tasks(&groups),
        [vec!["a2", "a1"], vec!["b1"], vec!["s1", "s2"]]
    );
    assert_eq!(
        groups.iter().map(|g| g.is_scratch()).collect::<Vec<_>>(),
        [false, false, true]
    );
    assert_eq!(
        groups.iter().map(|g| g.rows.len()).sum::<usize>(),
        sessions.len()
    );
    assert_eq!(project_of(&sessions[4]), "");
    assert_eq!(project_of(&sessions[0]), "alpha");

    // SidebarGroupingTests.timeOrder: the order reads the time, not the text.
    let sessions = [
        // 10:00Z, written at -04:00: newer than the 09:30Z row though its text sorts lower.
        summary("east", "p", "2026-11-04T06:00:00-04:00"),
        summary("utc", "p", "2026-11-04T09:30:00.250Z"),
        summary("odd", "p", "yesterday"),
        summary("tie1", "q", "2026-11-01T00:00:00+00:00"),
        summary("tie2", "q", "2026-11-01T00:00:00+00:00"),
        summary("blank", "r", ""),
    ];
    let groups = group_by_project(&sessions);
    assert_eq!(
        groups
            .iter()
            .map(|g| g.project.as_str())
            .collect::<Vec<_>>(),
        ["p", "q", "r"]
    );
    assert_eq!(
        tasks(&groups),
        [
            vec!["east", "utc", "odd"],
            vec!["tie1", "tie2"],
            vec!["blank"]
        ]
    );
    assert!(group_by_project(&[]).is_empty());

    // SidebarGroupingTests.fixtureIndex.
    let index: SessionIndex =
        serde_json::from_str(&fixture("lobby-sessions.json")).expect("an index");
    let groups = group_by_project(&index.sessions);
    assert_eq!(
        groups.iter().map(|g| g.title()).collect::<Vec<_>>(),
        ["protean-mac", "protean", "Scratch"]
    );
    assert_eq!(
        tasks(&groups),
        [
            vec!["task-20261023T020000"],
            vec!["task-20261020T090000"],
            vec!["task-20261022T180000"]
        ]
    );
}

#[test]
fn wire_times_read_zones_and_fractions() {
    assert_eq!(wire_time("1970-01-01T00:00:00+00:00"), Some((0, 0)));
    assert_eq!(wire_time("1970-01-01T00:00:00Z"), Some((0, 0)));
    assert_eq!(
        wire_time("1970-01-01T00:00Z"),
        None,
        "under 20 characters is no wire time"
    );
    assert_eq!(wire_time("1970-01-01T00:00:01.5Z"), Some((1, 500_000_000)));
    assert_eq!(
        wire_time("2026-11-04T06:00:00-04:00"),
        wire_time("2026-11-04T10:00:00+00:00")
    );
    assert_eq!(
        wire_time("2000-03-01T00:00:00+00:00"),
        Some((951_868_800, 0))
    );
    for bad in [
        "yesterday",
        "",
        "2026-11-04 06:00:00+00:00",
        "2026-13-04T06:00:00+00:00",
        "2026-11-04T06:00:00+25:00",
    ] {
        assert_eq!(wire_time(bad), None, "{bad}");
    }
}

fn index(current: Option<&str>, live: &[&str], all: &[&str]) -> SessionIndex {
    SessionIndex {
        current: current.map(str::to_string),
        sessions: all
            .iter()
            .map(|t| SessionSummary {
                task: t.to_string(),
                live: live.contains(t),
                ..SessionSummary::default()
            })
            .collect(),
        capabilities: vec!["history".into(), "memory".into()],
    }
}

#[test]
fn a_start_is_starting_until_the_index_lists_its_session_live() {
    let mut lobby = Lobby::new();
    let now = Instant::now();
    assert_eq!(
        lobby.start_refusal("a thought").as_deref(),
        Some("no lobby is attached")
    );
    lobby.apply(LobbyEvent::Index {
        index: index(Some("task-1"), &[], &["task-1"]),
        now,
    });
    assert_eq!(lobby.phase(), &LobbyPhase::Attached);
    assert_eq!(
        lobby.start_refusal("  ").as_deref(),
        Some("the thought is empty")
    );
    let request = StartRequest {
        thought: "a thought".into(),
        ..StartRequest::default()
    };
    let LobbyStep::Sent { id, effects } = lobby.start(request.clone()) else {
        panic!("a start goes")
    };
    assert_eq!(
        effects,
        vec![LobbyEffect::Start {
            id,
            request: request.clone()
        }]
    );
    assert!(lobby.is_starting());
    assert_eq!(
        lobby.start(request),
        LobbyStep::NotSent("a session is still coming up".into())
    );
    let launched = Launched {
        task: Some("task-2".into()),
        pid: Some(9),
        log: Some("/l".into()),
    };
    let effects = lobby.apply(LobbyEvent::Answered {
        id,
        result: Ok(launched),
        now,
    });
    assert_eq!(effects, vec![LobbyEffect::Repoll]);
    assert_eq!(
        lobby.last_outcome(),
        Some(&LobbyOutcome::Launched {
            op: LobbyOp::Start,
            task: Some("task-2".into()),
            thought: Some("a thought".into())
        })
    );
    // Listed but not live yet: still starting.
    lobby.apply(LobbyEvent::Index {
        index: index(Some("task-2"), &[], &["task-1", "task-2"]),
        now,
    });
    assert!(lobby.is_starting());
    lobby.apply(LobbyEvent::Index {
        index: index(Some("task-2"), &["task-2"], &["task-1", "task-2"]),
        now,
    });
    assert!(!lobby.is_starting());
    // A live session refuses a second start, as the lobby's 409 does.
    assert_eq!(
        lobby.start_refusal("another").as_deref(),
        Some("a brain is live: task-2")
    );
}

#[test]
fn an_unnamed_launch_settles_on_a_new_live_current_or_times_out() {
    let now = Instant::now();
    let mut lobby = Lobby::new().with_launch_timeout(Duration::from_secs(60));
    lobby.apply(LobbyEvent::Index {
        index: index(Some("task-1"), &[], &["task-1"]),
        now,
    });
    let LobbyStep::Sent { id, .. } = lobby.resume("task-1") else {
        panic!("a resume goes")
    };
    lobby.apply(LobbyEvent::Answered {
        id,
        result: Ok(Launched::default()),
        now,
    });
    // `current` did not move: no arrival, though task-1 is live.
    lobby.apply(LobbyEvent::Index {
        index: index(Some("task-1"), &["task-1"], &["task-1"]),
        now,
    });
    assert!(lobby.is_starting());
    let late = now + Duration::from_secs(61);
    lobby.apply(LobbyEvent::Absent {
        reason: "no lobby.json: run protean lobby".into(),
        now: late,
    });
    assert!(!lobby.is_starting());
    assert_eq!(
        lobby.last_outcome(),
        Some(&LobbyOutcome::NoConsole {
            op: LobbyOp::Resume,
            log: None
        })
    );
    // The index stays readable while the lobby is gone.
    assert!(lobby.index().is_some());
    assert_eq!(
        lobby.phase(),
        &LobbyPhase::Absent("no lobby.json: run protean lobby".into())
    );
}

#[test]
fn a_refused_start_names_the_lobbys_words_and_frees_the_press() {
    let now = Instant::now();
    let mut lobby = Lobby::new();
    lobby.apply(LobbyEvent::Index {
        index: index(None, &[], &[]),
        now,
    });
    let LobbyStep::Sent { id, .. } = lobby.start(StartRequest {
        thought: "t".into(),
        ..StartRequest::default()
    }) else {
        panic!("a start goes")
    };
    let error = BrainError::Refused {
        status: 400,
        error: "workspace is not an existing directory".into(),
    };
    lobby.apply(LobbyEvent::Answered {
        id,
        result: Err(error),
        now,
    });
    assert_eq!(
        lobby.last_outcome(),
        Some(&LobbyOutcome::Refused(
            "workspace is not an existing directory".into()
        ))
    );
    assert!(!lobby.is_starting());
}

#[test]
fn a_record_opens_with_one_page_of_its_log_when_the_lobby_serves_history() {
    let now = Instant::now();
    let mut lobby = Lobby::new();
    lobby.apply(LobbyEvent::Index {
        index: index(None, &[], &["task-1"]),
        now,
    });
    let effects = lobby.open_record("task-1");
    assert_eq!(effects.len(), 2);
    assert!(matches!(
        &effects[1],
        LobbyEffect::FetchHistory {
            source: HistorySource::Log,
            cursor: HistoryCursor::Newest,
            ..
        }
    ));
    let mut old = Lobby::new();
    old.apply(LobbyEvent::Index {
        index: SessionIndex::default(),
        now,
    });
    assert_eq!(
        old.open_record("task-1"),
        vec![LobbyEffect::FetchRecord {
            task: "task-1".into()
        }]
    );
    lobby.apply(LobbyEvent::Record {
        task: "task-1".into(),
        result: Err(BrainError::Refused {
            status: 404,
            error: "no session task-1".into(),
        }),
    });
    assert_eq!(
        lobby.record("task-1"),
        Some(&Err("404: no session task-1".to_string()))
    );
}
