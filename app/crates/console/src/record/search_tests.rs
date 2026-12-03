use super::*;
use crate::models::SessionIndex;
use crate::test_support::fixture;
use serde_json::json;

fn rows() -> Vec<SessionSummary> {
    let index: SessionIndex =
        serde_json::from_str(&fixture("lobby-sessions.json")).expect("the lobby fixture");
    index.sessions
}

fn summary(task: &str, project: &str, created: &str) -> SessionSummary {
    serde_json::from_value(
        json!({"task": task, "thought": format!("Thought of {task}"),
        "project": project, "created": created}),
    )
    .expect("a row")
}

fn tasks(found: &[&SessionSummary]) -> Vec<String> {
    found.iter().map(|s| s.task.clone()).collect()
}

#[test]
fn the_search_matches_the_thought_the_project_and_the_task_in_any_case() {
    let all = rows();
    assert_eq!(
        filter(&all, "").len(),
        3,
        "an empty query matches every session"
    );
    assert_eq!(filter(&all, "  \n").len(), 3);
    assert_eq!(
        tasks(&filter(&all, "VIEWER")),
        ["task-20261023T020000"],
        "the thought"
    );
    assert_eq!(
        tasks(&filter(&all, "protean")),
        ["task-20261023T020000", "task-20261020T090000"],
        "the project, in the lobby's order"
    );
    assert_eq!(
        tasks(&filter(&all, "scratch")),
        ["task-20261022T180000"],
        "the scratch project"
    );
    assert_eq!(
        tasks(&filter(&all, " 20261020 ")),
        ["task-20261020T090000"],
        "the task id"
    );
    assert!(filter(&all, "no such words").is_empty());
    assert!(
        matches("ROOT", "", "", "my-root-task"),
        "a task id that names root"
    );
    assert!(
        !matches("_root", "", "_root", "t"),
        "the brain's scratch name is not searched"
    );
}

#[test]
fn the_projects_are_newest_first_with_scratch_last() {
    let sessions = [
        summary("a1", "alpha", "2026-11-01T10:00:00+00:00"),
        summary("s1", "", "2026-11-05T12:00:00+00:00"),
        summary("b1", "beta", "2026-11-03T09:00:00+00:00"),
        summary("a2", "alpha", "2026-11-04T08:00:00+00:00"),
        summary("s2", "_root", "2026-11-02T07:00:00+00:00"),
    ];
    let listed = projects(&sessions);
    assert_eq!(
        listed.iter().map(|p| p.title.as_str()).collect::<Vec<_>>(),
        ["alpha", "beta", "Scratch"]
    );
    assert_eq!(
        listed
            .iter()
            .map(|p| p.project.as_str())
            .collect::<Vec<_>>(),
        ["alpha", "beta", ""]
    );
    assert_eq!(
        listed
            .iter()
            .map(|p| p.newest.as_ref().map(|n| n.task.as_str()))
            .collect::<Vec<_>>(),
        [Some("a2"), Some("b1"), Some("s1")]
    );
    assert_eq!(
        listed.iter().map(|p| p.is_scratch).collect::<Vec<_>>(),
        [false, false, true]
    );
    let fixture_projects: Vec<String> = projects(&rows()).into_iter().map(|p| p.title).collect();
    assert_eq!(fixture_projects, ["protean-mac", "protean", "Scratch"]);
    assert!(projects(&[]).is_empty());
}
