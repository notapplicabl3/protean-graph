"""The second connector, which exists only in the test tree (the connectors SPEC: check 7, and check 8 for it).

`plugged/oneshot/` is a connector folder outside `src/`. Each test here points the node at `plugged/` (`plug`): the
node lists that folder in place of `src/protean/connectors/`, and the package `protean.connectors` also looks there
for a connector's code. No core file changes for it. Its service answers at the first exchange, so an order has no
step and no question, and its return is one document. No test opens a socket and none makes a model call.
"""

from __future__ import annotations

import itertools
import json
import sys
from pathlib import Path

import pytest

import protean.connectors
from protean import beat, dry, state
from protean.dry import ScriptedRunner, make_workspace
from protean.graph import connectors, console, worker
from protean.graph.budget import Caps, load_caps
from protean.state import AUTO, HOLD, ORDER, Root, Task

PLUGGED = Path(__file__).resolve().parent / "plugged"
SRC = Path(protean.connectors.__file__).resolve().parent
QUESTION = "Is the README one line long?"
STANDINGS = itertools.count(1)


def plug(patch: pytest.MonkeyPatch) -> None:
    """Point the node at `plugged/`: its list of connectors, and where the code of each one is found."""
    patch.setattr(connectors, "FOLDER", PLUGGED)
    patch.setattr(protean.connectors, "__path__", [*protean.connectors.__path__, str(PLUGGED)])
    patch.setattr(connectors, "POLL_SECONDS", 0.0)


@pytest.fixture(autouse=True)
def plugged(monkeypatch: pytest.MonkeyPatch) -> None:
    plug(monkeypatch)


def _reply(obj: dict, cost: float = 0.1) -> dict:
    obj = {**obj, "state": {"standing": f"Standing {next(STANDINGS)}.", "open": []}}
    return {"type": "result", "is_error": False, "session_id": "s-1", "total_cost_usd": cost, "result": json.dumps(obj)}


def _runner() -> ScriptedRunner:
    return ScriptedRunner([_reply({"connect": {"to": "oneshot", "order": {"question": QUESTION}}}, 0.2),
                           _reply({"rest": True})], [])


@pytest.fixture
def env(tmp_path: Path, root: Root) -> tuple[Root, Path]:
    """A scratch root whose profile turns the connector on (`dry.name_connector`, its dry entry: `{}`)."""
    root.path.mkdir(parents=True)
    for prompt in (root.thinker_prompt, root.editor_prompt, root.reader_prompt):
        prompt.write_text("p\n")
    assert dry.name_connector(root, "oneshot") == {}
    return root, make_workspace(tmp_path / "ws")


def _order(root: Root, workspace: Path, service: object, mode: str = AUTO, caps: Caps | None = None) -> Task:
    """The session moves the order and parks on it held; the operator approves it offline, and the session resumes."""
    runner, caps = _runner(), caps or Caps()
    task = beat.run("ask the service", workspace, root, caps, runner, unattended=0.0, notify=None, mode=mode,
                    connect=lambda _root, _name, _driver: service)
    assert task.held is not None and task.held.kind == ORDER and task.order.stage == "held"
    assert service.requests == []  # nothing reached the service before the approve
    beat.offline_op(root, caps, "approve", {})
    return beat.resume(root, caps, runner, unattended=0.0, notify=None,
                       connect=lambda _root, _name, _driver: service)


def _stages(root: Root, task: Task) -> list[str]:
    return [e["stage"] for e in state.read_log(root, task.id) if e["event"] == "order"]


def test_the_node_finds_the_connector_of_the_test_tree_by_a_list_of_its_folder(env: tuple[Root, Path]):
    root, _ = env
    assert connectors.names() == ["oneshot"] and not (SRC / "oneshot").exists()
    shell = connectors.load("oneshot")
    assert connectors.check_shell(shell, "oneshot") == []
    assert Path(sys.modules[type(shell).__module__].__file__).resolve().is_relative_to(PLUGGED)
    assert Path(shell.instructions).resolve().is_relative_to(PLUGGED)
    assert connectors.on(root) == {"oneshot": shell}
    assert connectors.shells(root) == [{"name": "oneshot", "does": shell.does}]
    assert connectors.notices(root) == [] and connectors.secrets(root) == []


@pytest.mark.parametrize("mode", [AUTO, HOLD])
def test_the_order_waits_for_the_approve_in_auto_and_in_hold(env: tuple[Root, Path], mode: str):
    """Nothing reaches the service before the approve, in either mode; a resume with no approve sends nothing too."""
    root, workspace = env
    service = connectors.load("oneshot").connect({}, "protean-test")
    runner = _runner()
    task = beat.run("ask the service", workspace, root, Caps(), runner, unattended=0.0, notify=None, mode=mode,
                    connect=lambda _root, _name, _driver: service)
    assert task.held.kind == ORDER and task.held.connector == "oneshot" and service.requests == []
    assert task.held.rows == [{"label": "Question", "text": QUESTION}]
    task = beat.resume(root, Caps(), runner, unattended=0.0, notify=None, connect=lambda _r, _n, _d: service)
    assert task.order.stage == "held" and service.requests == []
    beat.offline_op(root, Caps(), "approve", {})
    task = beat.resume(root, Caps(), runner, unattended=0.0, notify=None, connect=lambda _r, _n, _d: service)
    assert [r[0] for r in service.requests][:2] == ["find", "submit"]  # the mark is looked for before the submit
    assert task.order.stage == "done" and task.order.end == "shipped"


def test_the_limits_of_the_submitted_order_equal_its_own_and_the_config_overrides_them(env: tuple[Root, Path],
                                                                                        tmp_path: Path):
    root, workspace = env
    own = connectors.load("oneshot").limits
    service = connectors.load("oneshot").connect({}, "protean-test")
    task = _order(root, workspace, service)
    (submitted,) = [r for r in service.requests if r[0] == "submit"]
    assert submitted[2] == own == task.order.limits == connectors.limits(Caps(), "oneshot")
    other = Root(tmp_path / "brain2")  # a second root: a second session in the same second needs one
    other.path.mkdir()
    for prompt in (other.thinker_prompt, other.editor_prompt, other.reader_prompt):
        prompt.write_text("p\n")
    dry.name_connector(other, "oneshot")
    other.config_file.write_text(json.dumps({"connectors": {"oneshot": {"max_usd": 0.75}}}))
    caps, again = load_caps(other), connectors.load("oneshot").connect({}, "protean-test")
    task = _order(other, make_workspace(tmp_path / "ws2"), again, caps=caps)
    (submitted,) = [r for r in again.requests if r[0] == "submit"]
    assert submitted[2] == {"max_usd": 0.75, "max_words": 400} == task.order.limits
    _, _, errors = connectors.load("oneshot").decode({"question": QUESTION, "max_usd": 9}, task, None)
    assert errors == ["an order names no ceiling (max_usd): the config sets the ceilings of an order"]


def test_the_document_lands_on_the_order_branch_and_is_in_artifacts_with_no_step_and_no_question(
    env: tuple[Root, Path]
):
    root, workspace = env
    service = connectors.load("oneshot").connect({}, "protean-test")
    task = _order(root, workspace, service)
    assert _stages(root, task) == ["held", "submitted", "shipped", "ended"]
    assert [c.seat for c in task.calls if c.seat != "describer"] == ["director", "director"]
    assert [(m.kind, m.connector) for m in task.moves] == [("connect", "oneshot"), ("rest", "")]
    branch, path = f"order/{task.id}/{task.order.n}", "oneshot-answer.md"
    document = worker.git_bytes(["show", f"refs/heads/{branch}:{path}"], workspace)
    assert document == f"# The answer\n\n{QUESTION}\n\nYes. The service answered at once.\n".encode()
    snap = console.snapshot(task, Caps(), False, connectors=console.shells(root))
    assert {"branch": branch, "paths": [path]}.items() <= snap["artifacts"]["branches"][-1].items()
    assert snap["moves"][0]["report"] == document.decode() and snap["moves"][0]["unverified"] is True
    assert snap["connectors"] == [{"name": "oneshot", "does": connectors.load("oneshot").does}]
    assert "connectors" in snap["capabilities"] and snap["order"] is None
    assert task.connectors_usd == 0.05 and task.order.questions == []
