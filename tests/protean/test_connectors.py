"""The connectors node's own rules, with no connector of the repository (the connectors SPEC: decisions 2, 4 and 5,
and the fast part of check 5).

A connector's shell is its name and one description of at most `connectors.DOES_MAX` characters (decision 5); the
node refuses a longer one. A profile entry or a config entry for a connector with no folder is off: it gives one
notice line and loads (decision 4). The config's ceilings for a connector with no folder are kept and never read. With
an empty connectors folder, the node finds none and a session runs as it does with no connector on.
"""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from protean.graph import budget, connectors
from protean.graph.budget import Caps
from protean.graph.connectors import Connector
from protean.operator import load_operator
from protean.state import Root


class Shell(Connector):
    """A connector that exists only in this test: its shell and nothing more."""

    def __init__(self, name: str, does: str, instructions: Path) -> None:
        self.name, self.does, self.instructions, self.limits = name, does, instructions, {"max_usd": 1.0}


@pytest.fixture
def instructions(tmp_path: Path) -> Path:
    path = tmp_path / "instructions.md"
    path.write_text("# a connector\n")
    return path


def test_a_shell_description_of_more_than_200_characters_is_refused(instructions: Path):
    assert connectors.DOES_MAX == 200
    assert connectors.check_shell(Shell("probe", "x" * 200, instructions), "probe") == []
    (problem,) = connectors.check_shell(Shell("probe", "x" * 201, instructions), "probe")
    assert problem == "the shell's description has 201 characters; at most 200"


@pytest.mark.parametrize("does, folder, said", [
    ("two\nlines", "probe", "the shell's description must be one line of text"),
    ("  ", "probe", "the shell's description must be one line of text"),
    ("one line", "other", "the shell's name 'probe' is not the folder's name 'other'"),
], ids=["two lines", "empty", "another folder"])
def test_a_shell_that_is_not_one_line_or_not_its_folder_s_is_refused(instructions: Path, does: str, folder: str,
                                                                      said: str):
    assert said in connectors.check_shell(Shell("probe", does, instructions), folder)


def test_a_shell_whose_instructions_file_is_missing_is_refused(tmp_path: Path):
    (problem,) = connectors.check_shell(Shell("probe", "one line", tmp_path / "absent.md"), "probe")
    assert problem.startswith("the instructions file ") and problem.endswith(" does not exist")


def test_a_profile_entry_with_no_connector_folder_is_off_and_gives_one_notice_line(root: Root):
    root.path.mkdir(parents=True)
    gone = "no_such_connector_here"
    assert gone not in connectors.names()
    (root.path / "operator.json").write_text(json.dumps({"connectors": {gone: {"anything": 1}}}))
    assert load_operator(root).connectors == {gone: {"anything": 1}}  # it loads: an entry with no folder is off
    assert gone not in connectors.on(root) and connectors.shells(root) == []
    assert connectors.notices(root) == [(f"notice: the profile names the connector {gone}, which has no folder here; "
                                        "it is off")]
    root.config_file.write_text(json.dumps({"connectors": {gone: {"max_usd": 5.0}}}))
    assert budget.load_caps(root).connectors == {gone: {"max_usd": 5.0}}  # kept, never read


def test_the_config_s_connectors_must_be_an_object_of_ceilings(root: Root):
    root.path.mkdir(parents=True)
    for value, said in (([], "connectors must map each connector to its ceilings"),
                        ({"no_such_connector_here": 3}, "must be an object of ceilings")):
        root.config_file.write_text(json.dumps({"connectors": value}))
        with pytest.raises(ValueError, match=said):
            budget.load_caps(root)


def test_the_profile_s_connectors_must_be_an_object(root: Root):
    root.path.mkdir(parents=True)
    (root.path / "operator.json").write_text(json.dumps({"connectors": ["a"]}))
    with pytest.raises(ValueError, match="connectors must map each connector's name to its entry"):
        load_operator(root)


def test_a_session_whose_profile_names_a_connector_with_no_folder_prints_one_notice_line_and_runs(
    tmp_path: Path, root: Root
):
    from protean import beat
    from protean.dry import ScriptedRunner, make_workspace
    from protean.graph.budget import Caps

    root.path.mkdir(parents=True)
    root.thinker_prompt.write_text("p\n")
    gone = "no_such_connector_here"
    (root.path / "operator.json").write_text(json.dumps({"connectors": {gone: {"url": "http://127.0.0.1:9"}}}))
    rest = {"type": "result", "is_error": False, "session_id": "s-1", "total_cost_usd": 0.1,
            "result": json.dumps({"rest": True, "state": {"standing": "Nothing to do.", "open": []}})}
    runner, lines = ScriptedRunner([rest], []), []
    task = beat.run("t", make_workspace(tmp_path / "ws"), root, Caps(), runner, echo=lines.append, unattended=0.0,
                    notify=None)
    assert [line for line in lines if line.startswith("notice: ")] == [
        f"notice: the profile names the connector {gone}, which has no folder here; it is off"]
    assert [m.kind for m in task.moves] == ["rest"] and task.awaiting_thought
    message = json.loads(runner.calls[0][1])
    assert "connectors" not in message and "order" not in message


def test_a_config_entry_with_no_connector_folder_gives_one_notice_line_too_and_one_line_when_both_name_it(
    tmp_path: Path, root: Root
):
    """Decision 4: a config entry (`connectors.<name>` in `config.json`) for a connector with no folder is off as a
    profile entry is. One name gets one line, also when the profile and the config both name it."""
    from protean import beat
    from protean.dry import ScriptedRunner, make_workspace

    root.path.mkdir(parents=True)
    root.thinker_prompt.write_text("p\n")
    gone, other = "no_such_connector_here", "no_such_connector_either"
    root.config_file.write_text(json.dumps({"connectors": {gone: {"max_usd": 5.0}}}))
    assert connectors.notices(root, budget.load_caps(root)) == [
        f"notice: the config names the connector {gone}, which has no folder here; it is off"]
    (root.path / "operator.json").write_text(json.dumps({"connectors": {gone: {}, other: {}}}))
    caps = budget.load_caps(root)
    assert connectors.notices(root, caps) == [
        f"notice: the profile names the connector {other}, which has no folder here; it is off",
        f"notice: the profile and the config name the connector {gone}, which has no folder here; it is off"]
    rest = {"type": "result", "is_error": False, "session_id": "s-1", "total_cost_usd": 0.1,
            "result": json.dumps({"rest": True, "state": {"standing": "Nothing to do.", "open": []}})}
    lines: list[str] = []
    task = beat.run("t", make_workspace(tmp_path / "ws"), root, caps, ScriptedRunner([rest], []), echo=lines.append,
                    unattended=0.0, notify=None)
    assert [line for line in lines if line.startswith("notice: ")] == connectors.notices(root, caps)
    assert [m.kind for m in task.moves] == ["rest"]


def test_with_an_empty_connectors_folder_the_node_finds_none_and_a_scripted_session_with_no_order_runs(
    tmp_path: Path, root: Root, monkeypatch: pytest.MonkeyPatch
):
    """Check 5, the fast part: a tree whose connectors folder is empty, as after the delete of each connector. The
    node finds none, no secret name is dropped, `protean dry` knows only the scenarios of the core, and a scripted
    session runs with no `connectors` key, no capability, and no notice line."""
    from protean import beat, dry
    from protean.dry import ScriptedRunner, make_workspace
    from protean.graph import console

    empty = tmp_path / "connectors"
    empty.mkdir()
    monkeypatch.setattr(connectors, "FOLDER", empty)
    assert connectors.names() == [] and connectors.found() == {} and connectors.child_drops() == ()
    core = sorted(p.name for p in dry.FIXTURES.iterdir() if (p / "director.jsonl").is_file())
    assert sorted(dry.scenarios()) == core
    root.path.mkdir(parents=True)
    root.thinker_prompt.write_text("p\n")
    rest = {"type": "result", "is_error": False, "session_id": "s-1", "total_cost_usd": 0.1,
            "result": json.dumps({"rest": True, "state": {"standing": "Nothing to do.", "open": []}})}
    runner, lines = ScriptedRunner([rest], []), []
    task = beat.run("t", make_workspace(tmp_path / "ws"), root, budget.load_caps(root), runner, echo=lines.append,
                    unattended=0.0, notify=None)
    assert [m.kind for m in task.moves] == ["rest"] and task.order is None and task.awaiting_thought
    assert not [line for line in lines if line.startswith("notice: ")]
    message = json.loads(runner.calls[0][1])
    assert "connectors" not in message and "order" not in message
    snap = console.snapshot(task, Caps(), False, connectors=console.shells(root))
    assert snap["connectors"] == [] and "connectors" not in snap["capabilities"] and snap["order"] is None
