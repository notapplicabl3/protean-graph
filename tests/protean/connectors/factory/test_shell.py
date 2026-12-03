"""The factory's shell and instructions (the connectors SPEC: decision 5, check 6 for the factory).

The shell is the folder's name and one description of at most 200 characters, and it always loads. The thinker reads
the instructions file with Read on need: in a scripted run, each thinker message carries the shell and the path of the
instructions file, and no line of the file; the call reads the connector's folder with one more `--add-dir`.
"""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from protean import dry
from protean.dry import make_workspace, scenario_runner
from protean.graph import connectors
from protean.state import Root


@pytest.fixture(autouse=True)
def poll_at_once(monkeypatch: pytest.MonkeyPatch) -> None:
    """A wait reads the scripted inbox at once: the battery never sleeps on a real clock for the door."""
    monkeypatch.setattr(connectors, "POLL_SECONDS", 0.0)


def _strings(value: object) -> list[str]:
    """Every string a JSON value holds, keys too."""
    if isinstance(value, str):
        return [value]
    if isinstance(value, dict):
        return [s for key, item in value.items() for s in (key, *_strings(item))]
    if isinstance(value, list):
        return [s for item in value for s in _strings(item)]
    return []


def test_the_factory_shell_is_its_folder_s_name_and_one_line_of_at_most_200_characters():
    shell = connectors.load("factory")
    assert connectors.check_shell(shell, "factory") == [] and shell.name == "factory"
    assert 0 < len(shell.does) <= connectors.DOES_MAX and "\n" not in shell.does
    assert shell.instructions.name == "instructions.md" and shell.instructions.parent.name == "factory"


def test_a_scripted_run_carries_the_shell_in_each_thinker_message_and_no_line_of_the_instructions(
    tmp_path: Path, root: Root
):
    root.path.mkdir(parents=True)
    for prompt in (root.thinker_prompt, root.editor_prompt, root.reader_prompt):
        prompt.write_text("p\n")
    runner = scenario_runner("factory")
    task, _ = dry.run_scenario("factory", root, make_workspace(tmp_path / "ws"), runner, lambda _: None)
    shell = connectors.load("factory")
    lines = [line.strip() for line in shell.instructions.read_text(encoding="utf-8").splitlines() if line.strip()]
    assert len(lines) > 10
    thinker = [(argv, stdin) for argv, stdin, _, _ in runner.calls if runner.seat(argv) == "director"]
    assert len(thinker) == 3 and task.order.stage == "done"
    for argv, stdin in thinker:
        message = json.loads(stdin.split("\n\nYour previous answer was rejected:")[0])
        assert message["connectors"] == [{"name": "factory", "does": shell.does,
                                          "instructions": str(shell.instructions.resolve())}]
        text = "\n".join([stdin, *_strings(message)])
        assert [line for line in lines if line in text] == []  # the path only, never a line of the file
        folder = str(shell.instructions.resolve().parent)
        assert argv[argv.index(folder) - 1] == "--add-dir"
