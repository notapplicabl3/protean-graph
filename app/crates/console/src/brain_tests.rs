use super::*;
use crate::test_support::{dead_pid, live_pid, temp_root, write_console, write_lobby};
use std::path::PathBuf;

#[test]
fn a_non_loopback_host_in_console_json_is_refused() {
    let dir = temp_root("refused-host");
    let root = BrainRoot::at(&dir);
    for host in ["10.0.0.7", "localhost", "0.0.0.0", "127.0.0.2", "::1"] {
        write_console(&dir, "task-1", host, 4242, live_pid(), "secret-token");
        assert_eq!(
            root.console_endpoint("task-1"),
            Err(EndpointError::RefusedHost(host.to_string()))
        );
        match root.lookup_console() {
            ConsoleLookup::Invalid { task, reason } => {
                assert_eq!(task, "task-1");
                assert!(reason.contains(host), "{reason}");
                assert!(!reason.contains("secret-token"), "{reason}");
            }
            other => panic!("a refused host must not be live: {other:?}"),
        }
    }
    write_lobby(&dir, "192.168.1.2", 4243, live_pid(), "secret-token");
    assert_eq!(
        root.lobby_endpoint(),
        Err(EndpointError::RefusedHost("192.168.1.2".to_string()))
    );
}

#[test]
fn console_json_gives_port_pid_task_and_a_live_lookup() {
    let dir = temp_root("console-json");
    let root = BrainRoot::at(&dir);
    write_console(&dir, "task-1", LOOPBACK, 4242, live_pid(), "secret-token");
    let endpoint = root
        .console_endpoint("task-1")
        .expect("a usable console.json");
    assert_eq!((endpoint.port, endpoint.task.as_str()), (4242, "task-1"));
    assert_eq!(endpoint.token.bearer(), "Bearer secret-token");
    assert!(endpoint.is_running());
    assert_eq!(root.lookup_console(), ConsoleLookup::Live(endpoint));
}

#[test]
fn a_malformed_or_missing_file_is_refused_without_its_contents() {
    let dir = temp_root("malformed");
    let root = BrainRoot::at(&dir);
    assert_eq!(root.lobby_endpoint(), Err(EndpointError::Missing));
    std::fs::write(dir.join("state/current"), "task-1").expect("state/current");
    assert_eq!(
        root.lookup_console(),
        ConsoleLookup::Missing {
            task: "task-1".to_string()
        }
    );
    std::fs::create_dir_all(dir.join("state/task-1")).expect("the session folder");
    let bad = [
        "not json",
        r#"{"host": "127.0.0.1", "port": 0, "token": "t", "task": "task-1"}"#,
        r#"{"host": "127.0.0.1", "port": 70000, "token": "t", "task": "task-1"}"#,
        r#"{"host": "127.0.0.1", "port": 4242, "token": "", "task": "task-1"}"#,
        r#"{"host": "127.0.0.1", "port": 4242, "token": "two words", "task": "task-1"}"#,
        r#"{"host": "127.0.0.1", "port": 4242, "token": "t"}"#,
    ];
    for text in bad {
        std::fs::write(dir.join("state/task-1/console.json"), text).expect("console.json");
        assert_eq!(
            root.console_endpoint("task-1"),
            Err(EndpointError::Malformed),
            "{text}"
        );
    }
}

#[test]
fn current_task_is_one_path_component() {
    let dir = temp_root("current");
    let root = BrainRoot::at(&dir);
    assert_eq!(root.current_task(), None);
    for (text, task) in [
        ("task-1\n", Some("task-1")),
        ("  ", None),
        ("a/b", None),
        ("..", None),
        (".", None),
    ] {
        std::fs::write(dir.join("state/current"), text).expect("state/current");
        assert_eq!(root.current_task().as_deref(), task, "{text:?}");
    }
    assert_eq!(root.lookup_console(), ConsoleLookup::NoTask);
}

#[test]
fn a_dead_pid_is_not_alive_and_the_lookup_says_dead() {
    let dir = temp_root("dead-pid");
    let pid = dead_pid();
    write_console(&dir, "task-1", LOOPBACK, 4242, pid, "secret-token");
    assert!(!pid_alive(pid as i32));
    assert!(pid_alive(live_pid() as i32));
    assert!(!pid_alive(0));
    assert!(!pid_alive(-1));
    let pid = pid as i32;
    assert_eq!(
        BrainRoot::at(&dir).lookup_console(),
        ConsoleLookup::Dead {
            task: "task-1".to_string(),
            pid
        }
    );
}

#[test]
fn the_root_resolves_argument_then_saved_path_then_default() {
    let home = PathBuf::from("/home/op");
    let arg = Some(PathBuf::from("/brains/a"));
    let saved = Some(PathBuf::from("~/protean/b"));
    let root = BrainRoot::resolve_in(arg.clone(), saved.clone(), &home);
    assert_eq!(
        (root.path(), root.is_default()),
        (Path::new("/brains/a"), false)
    );
    let root = BrainRoot::resolve_in(None, saved, &home);
    assert_eq!(root.path(), Path::new("/home/op/protean/b"));
    assert_eq!(
        root.resume_command(),
        "protean --brain /home/op/protean/b resume"
    );
    let root = BrainRoot::resolve_in(Some(PathBuf::new()), None, &home);
    assert_eq!(
        (root.path(), root.is_default()),
        (Path::new("/home/op/protean/brain/protean"), true)
    );
    assert_eq!(root.resume_command(), "protean resume");
}

#[test]
fn the_token_debug_is_redacted() {
    let endpoint = ConsoleEndpoint::for_tests(4242, 7, "task-1", "secret-token");
    let lobby = LobbyEndpoint::for_tests(4243, 7, "secret-token");
    for text in [
        format!("{endpoint:?}"),
        format!("{lobby:?}"),
        format!("{:?}", endpoint.token),
    ] {
        assert!(!text.contains("secret-token"), "{text}");
        assert!(text.contains("<redacted>"), "{text}");
    }
}

#[test]
fn the_lobby_command_comes_from_the_root_and_a_missing_program_starts_nothing() {
    // A root as the brain lays it out: `<repo>/brain/protean`, its program in `<repo>/.venv`.
    let tree = temp_root("lobby-command");
    let root = tree.join("repo/brain/protean");
    std::fs::create_dir_all(&root).expect("the root");
    let at = BrainRoot::at(&root);
    // No program file yet: no command, and the reason names the path it looked at.
    let why = at.lobby_command().expect_err("no program, no command");
    assert!(why.contains("repo/.venv/bin/protean"), "{why}");
    assert!(!why.contains(".."), "the reason names a plain path: {why}");
    let bin = tree.join("repo/.venv/bin");
    std::fs::create_dir_all(&bin).expect("the venv");
    std::fs::write(bin.join("protean"), "#!/bin/sh\n").expect("the program");
    let command = at.lobby_command().expect("a command");
    let repo = std::fs::canonicalize(tree.join("repo")).expect("the repo");
    assert_eq!(command.program, repo.join(".venv/bin/protean"));
    let args: Vec<String> = command
        .args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        args,
        ["--brain", root.to_str().expect("utf-8"), "lobby"],
        "the brain gets the root as the app names it"
    );
    // A root that does not exist names its parents' program, by name.
    let gone = BrainRoot::at("/nowhere/repo/brain/protean");
    let why = gone.lobby_command().expect_err("no program");
    assert!(why.contains("/nowhere/repo/.venv/bin/protean"), "{why}");
    let _ = std::fs::remove_dir_all(&tree);
}
