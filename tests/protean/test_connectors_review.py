"""The review of the connectors build: one repro test for each of its seven findings, written before the fix.

Each test names its finding. No test here names a connector of the repository. A test writes its own small connector
into a scratch folder (`_write`), or it uses the connector of the test tree (`plugged/oneshot/`), and the node lists
that folder in place of `src/protean/connectors/` (`_plug`). No test opens a socket, and none makes a model call.
"""

from __future__ import annotations

import importlib
import importlib.util
import itertools
import json
import os
import re
import shutil
import sys
from collections.abc import Iterator
from dataclasses import fields
from pathlib import Path
from typing import Any

import pytest

import protean.connectors
from protean import beat, dry, state
from protean.dry import ScriptedRunner, make_workspace
from protean.graph import connectors, console, director, grade, reader, worker
from protean.graph.budget import Caps
from protean.graph.connectors import Connector, ConnectorError
from protean.state import ORDER, RUNTIME, Move, Predicate, Root, Task, Unit

HERE = Path(__file__).resolve().parent
PLUGGED = HERE / "plugged"
REPO = HERE.parents[1]
PROBE = "probe_"  # the start of the name of each connector that a test here writes
STANDINGS = itertools.count(1)
QUESTION = "Is the README one line long?"

# The code of a connector that a test writes: `NAME` and `DOES` are put in. Its own check of an order accepts any
# object, its rows show each key of the order, and an entry's `token_file` is its one secret file.
CODE = '''\
from pathlib import Path

from protean.graph.connectors import Connector

HERE = Path(__file__).resolve().parent


class Probe(Connector):
    name = NAME
    does = DOES
    instructions = HERE / "instructions.md"
    limits = {"max_usd": 1.0, "max_pages": 10}

    def check(self, entry, where):
        return []

    def secrets(self, entry):
        return [entry["token_file"]] if isinstance(entry, dict) and "token_file" in entry else []

    def connect(self, entry, driver):
        return {"driver": driver}

    def decode(self, value, task, decode_units):
        return (dict(value) if isinstance(value, dict) else {}), [], []

    def rows(self, order):
        return [{"label": str(key), "text": str(value)} for key, value in order.charter.items()]


CONNECTOR = Probe()
'''
LIMITS = '    limits = {"max_usd": 1.0, "max_pages": 10}\n'


def _reply(obj: dict, cost: float = 0.1) -> dict:
    obj = {**obj, "state": {"standing": f"Standing {next(STANDINGS)}.", "open": []}}
    return {"type": "result", "is_error": False, "session_id": "s-1", "total_cost_usd": cost, "result": json.dumps(obj)}


def _rest() -> dict:
    return _reply({"rest": True})


def _code(name: str, does: str = "A probe service that the review's tests make.", limits: bool = True) -> str:
    code = CODE.replace("NAME", repr(name)).replace("DOES", repr(does))
    return code if limits else code.replace(LIMITS, "")


def _write(folder: Path, name: str, code: str) -> Path:
    """A connector folder `name` under `folder`, with its code and an instructions file."""
    package = folder / name
    package.mkdir(parents=True)
    (package / "__init__.py").write_text(code)
    (package / "instructions.md").write_text("# The probe\n\nAn order is one object.\n")
    return package


def _plug(monkeypatch: pytest.MonkeyPatch, folder: Path) -> None:
    """Point the node at `folder`: its list of connectors, and where the code of each one is found."""
    monkeypatch.setattr(connectors, "FOLDER", folder)
    monkeypatch.setattr(protean.connectors, "__path__", [*protean.connectors.__path__, str(folder)])
    monkeypatch.setattr(connectors, "POLL_SECONDS", 0.0)
    importlib.invalidate_caches()


@pytest.fixture(autouse=True)
def forget_probes() -> Iterator[None]:
    """The code of each connector that a test wrote leaves the interpreter after the test."""
    yield
    for name in [name for name in sys.modules if name.startswith(f"protean.connectors.{PROBE}")]:
        del sys.modules[name]
    for attr in [attr for attr in vars(protean.connectors) if attr.startswith(PROBE)]:
        delattr(protean.connectors, attr)


def _seed(root: Root) -> None:
    root.path.mkdir(parents=True)
    for prompt in (root.thinker_prompt, root.editor_prompt, root.reader_prompt):
        prompt.write_text("p\n")


def _profile(root: Root, connectors_: dict[str, Any]) -> Path:
    path = root.path / "operator.json"
    path.write_text(json.dumps({"connectors": connectors_}) + "\n")
    return path


# --- finding 1: a connector folder that does not load is off, with one notice line, and nothing raises ---


BROKEN = {
    "import": ('raise RuntimeError("the code of this connector fails at import")\n', "RuntimeError"),
    "bare": ('"""A package with no connector in it."""\n', "CONNECTOR"),
    "long": (None, "201 characters"),
    "nolimits": (None, "limits"),
}


@pytest.mark.parametrize("on", [False, True], ids=["off", "on"])
@pytest.mark.parametrize("kind", list(BROKEN), ids=["a failed import", "no CONNECTOR",
                                                    "a description over 200 characters", "no limits"])
def test_finding_1_a_connector_folder_that_does_not_load_is_off_with_one_notice_line_and_the_session_runs(
    tmp_path: Path, root: Root, monkeypatch: pytest.MonkeyPatch, kind: str, on: bool
):
    """The folder is skipped, on or off: the session prints one notice line with its name and the reason, and runs to
    its end as a session with no connector on. The environment of a child (each git command) does not raise."""
    folder = tmp_path / "connectors"
    name = f"{PROBE}{kind}_{'on' if on else 'off'}"
    code, said = BROKEN[kind]
    if kind == "long":
        code = _code(name, does="x" * 201)
    elif kind == "nolimits":
        code = _code(name, limits=False)
    _write(folder, name, code)
    _plug(monkeypatch, folder)
    _seed(root)
    if on:
        _profile(root, {name: {}})
    assert connectors.names() == [name] and connectors.found() == {}
    assert grade.child_env() and connectors.child_drops() == ()
    runner, lines = ScriptedRunner([_rest()], []), []
    task = beat.run("t", make_workspace(tmp_path / "ws"), root, Caps(), runner, echo=lines.append, unattended=0.0,
                    notify=None)
    (notice,) = [line for line in lines if line.startswith("notice: ")]
    assert notice.startswith(f"notice: the connector {name} does not load, so it is off: ") and said in notice
    assert "\n" not in notice and len(notice) <= 300
    assert [m.kind for m in task.moves] == ["rest"] and task.awaiting_thought and task.order is None
    message = json.loads(runner.calls[0][1])
    assert "connectors" not in message and "order" not in message
    snap = console.snapshot(task, Caps(), False, connectors=console.shells(root))
    assert snap["connectors"] == [] and "connectors" not in snap["capabilities"]


# --- finding 2: the core refuses an order that names a ceiling, before the connector reads it ---


class Accepts(Connector):
    """A connector of this test whose own check of an order accepts any object."""

    name, does = f"{PROBE}accepts", "A probe service that accepts any order."
    limits = {"max_usd": 1.0, "max_pages": 10}  # noqa: RUF012 - code only reads them

    def __init__(self, instructions: Path) -> None:
        self.instructions = instructions

    def decode(self, value: object, task: Task, decode_units: Any) -> tuple[dict[str, Any], list, list[str]]:
        return (dict(value) if isinstance(value, dict) else {}), [], []


def test_finding_2_the_core_refuses_an_order_that_names_a_ceiling_when_the_connector_accepts_it(tmp_path: Path):
    probe = Accepts(tmp_path / "instructions.md")
    task, on = Task(id="t", workspace=str(tmp_path)), {probe.name: probe}
    for key, value in (("max_usd", 5), ("max_pages", 99), ("limits", {"max_usd": 5})):
        _, _, _, _, errors = connectors.decode_move({"to": probe.name, "order": {"question": QUESTION, key: value}},
                                                    task, on, None)
        assert errors == [f"connect.order names a ceiling ({key}): the config sets the ceilings of an order"]
    text = json.dumps({"connect": {"to": probe.name, "order": {"question": QUESTION, "max_usd": 5}},
                       "state": {"standing": "One order.", "open": []}})
    _, errors = director.decode_move(text, task, on)
    assert "connect.order names a ceiling (max_usd): the config sets the ceilings of an order" in errors
    _, charter, _, _, errors = connectors.decode_move({"to": probe.name, "order": {"question": QUESTION}}, task, on,
                                                      None)
    assert errors == [] and charter == {"question": QUESTION}


# --- finding 3: a move carries no `returns`, and a record that holds it loads ---


def test_finding_3_a_connect_move_carries_no_returns_and_a_saved_move_that_holds_it_loads(
    tmp_path: Path, root: Root, monkeypatch: pytest.MonkeyPatch
):
    """A field of one connector goes as a row of the order. The move, the snapshot and the thinker's message carry no
    `returns`. A move of a record saved before the fix holds the key: the record loads, and its next save drops it."""
    folder, name = tmp_path / "connectors", f"{PROBE}returns"
    _write(folder, name, _code(name))
    _plug(monkeypatch, folder)
    _seed(root)
    _profile(root, {name: {}})
    order = {"question": QUESTION, "returns": "report"}
    runner = ScriptedRunner([_reply({"connect": {"to": name, "order": order}})], [])
    task = beat.run("t", make_workspace(tmp_path / "ws"), root, Caps(), runner, unattended=0.0, notify=None)
    assert task.held.kind == ORDER and task.moves[0].kind == "connect"
    assert {"label": "returns", "text": "report"} in task.held.rows
    assert "returns" not in {f.name for f in fields(Move)}
    snap = console.snapshot(task, Caps(), False, connectors=console.shells(root))
    assert snap["moves"][0]["kind"] == "connect" and "returns" not in snap["moves"][0]
    assert "returns" not in director.thinker_message(task, Caps(), [])["moves"][0]
    saved = json.loads(root.task_file(task.id).read_text())
    assert "returns" not in saved["moves"][0]
    saved["moves"][0]["returns"] = "report"
    old = state.from_json(json.dumps(saved))
    assert (old.moves[0].kind, old.moves[0].connector) == ("connect", name)
    assert "returns" not in json.loads(state.to_json(old))["moves"][0]


# --- finding 4: an order whose connector is turned off stops the session on a question for the operator ---


def _oneshot(monkeypatch: pytest.MonkeyPatch) -> Any:
    _plug(monkeypatch, PLUGGED)
    return importlib.import_module("protean.connectors.oneshot")


def _slow(module: Any) -> Any:
    class Slow(module.Service):
        """The service of the test tree, slower: the order ships only when `ready`, and the first read of its events
        stops the brain, as a Ctrl-C does."""

        def __init__(self) -> None:
            super().__init__()
            self.ready, self.stops = False, 1

        def events(self, order_id: str) -> list[dict[str, Any]]:
            if self.stops:
                self.stops -= 1
                raise KeyboardInterrupt
            if not self.ready:
                self.requests.append(("events", order_id))
                return []
            return super().events(order_id)

    return Slow()


@pytest.fixture
def never_waits_for_ever(monkeypatch: pytest.MonkeyPatch) -> None:
    """A wait on an order with no look at its service never ends: the test fails at once in place of a hang."""
    real = console.Console.wait

    def wait(self: Any, hold: tuple[str, ...], seen: int, line: str, unattended: bool, poll: Any = None) -> bool:
        if hold[0] == "order" and poll is None:
            raise AssertionError(f"the session waits for ever: {line}")
        return real(self, hold, seen, line, unattended, poll)

    monkeypatch.setattr(console.Console, "wait", wait)


def _connect(service: Any) -> Any:
    return lambda _root, _name, _driver: service


def _in_flight(tmp_path: Path, root: Root, monkeypatch: pytest.MonkeyPatch) -> tuple[Any, ScriptedRunner, Task]:
    """A session whose order to the connector of the test tree is at the service and has not shipped: the operator
    approves the order, the submit lands, and a stop parks the session."""
    module = _oneshot(monkeypatch)
    _seed(root)
    dry.name_connector(root, "oneshot")
    service = _slow(module)
    runner = ScriptedRunner([_reply({"connect": {"to": "oneshot", "order": {"question": QUESTION}}}), _rest()], [])
    task = beat.run("ask the service", make_workspace(tmp_path / "ws"), root, Caps(), runner, unattended=0.0,
                    notify=None, connect=_connect(service))
    assert task.held.kind == ORDER and service.requests == []
    beat.offline_op(root, Caps(), "approve", {})
    with pytest.raises(KeyboardInterrupt):
        beat.resume(root, Caps(), runner, unattended=0.0, notify=None, connect=_connect(service))
    task = state.load(root, task.id)
    assert (task.order.stage, task.terminal) == ("submitted", "interrupted")
    return service, runner, task


def _turn_off(how: str, root: Root, tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """`off`: the profile has no entry for the connector. `gone`: its folder is not there."""
    if how == "off":
        (root.path / "operator.json").write_text("{}\n")
    else:
        empty = tmp_path / "no-connectors"
        empty.mkdir()
        monkeypatch.setattr(connectors, "FOLDER", empty)


def _turn_on(how: str, root: Root, monkeypatch: pytest.MonkeyPatch) -> None:
    if how == "off":
        dry.name_connector(root, "oneshot")
    else:
        monkeypatch.setattr(connectors, "FOLDER", PLUGGED)


def _stranded(root: Root, runner: ScriptedRunner, service: Any) -> tuple[Task, list[str]]:
    """A resume while the order's connector is not on: the session stops on the runtime question and parks."""
    sent, lines = list(service.requests), []
    task = beat.resume(root, Caps(), runner, echo=lines.append, unattended=0.0, notify=None,
                       connect=_connect(service))
    assert service.requests == sent  # nothing reached the service
    assert (task.terminal, task.order.stage) == ("interrupted", "submitted")
    (asked,) = state.open_questions(task)
    assert (asked.asker, asked.reason) == (RUNTIME, "stale_tip")
    for words in ("connector oneshot", "is not on", "resume the session", "close the session",
                  "cannot cancel the order at the service"):
        assert words in asked.text, (words, asked.text)
    parked = [e for e in state.read_log(root, task.id) if e["event"] == "parked"]
    assert (parked[-1]["hold"], parked[-1]["on"]) == ("question", asked.id)
    return task, lines


@pytest.mark.parametrize("how", ["off", "gone"])
def test_finding_4_an_order_whose_connector_is_turned_off_stops_the_session_and_a_resume_after_it_is_back_continues(
    tmp_path: Path, root: Root, monkeypatch: pytest.MonkeyPatch, never_waits_for_ever: None, how: str
):
    service, runner, task = _in_flight(tmp_path, root, monkeypatch)
    _turn_off(how, root, tmp_path, monkeypatch)
    task, lines = _stranded(root, runner, service)
    (asked,) = state.open_questions(task)
    assert any(asked.id in line and "oneshot" in line for line in lines)
    _turn_on(how, root, monkeypatch)
    service.ready = True
    task = beat.resume(root, Caps(), runner, unattended=0.0, notify=None, connect=_connect(service))
    assert (task.order.stage, task.order.end) == ("done", "shipped")
    assert state.find_question(task, asked.id).status == "superseded" and not state.open_questions(task)
    assert [m.kind for m in task.moves] == ["connect", "rest"] and task.awaiting_thought
    assert worker.git_bytes(["show", f"refs/heads/order/{task.id}/1:oneshot-answer.md"], Path(task.workspace))


@pytest.mark.parametrize("how", ["off", "gone"])
def test_finding_4_close_ends_a_session_whose_order_has_a_connector_that_is_not_on(
    tmp_path: Path, root: Root, monkeypatch: pytest.MonkeyPatch, never_waits_for_ever: None, how: str
):
    service, runner, task = _in_flight(tmp_path, root, monkeypatch)
    _turn_off(how, root, tmp_path, monkeypatch)
    task, _ = _stranded(root, runner, service)
    (asked,) = state.open_questions(task)
    sent = list(service.requests)
    event = beat.offline_op(root, Caps(), "close", {})
    assert event["event"] == "close" and event["superseded"] == [asked.id]
    task = state.load(root, task.id)
    assert state.is_closed(task) and task.stop_reason == "closed" and not state.open_questions(task)
    assert service.requests == sent  # the close cannot reach a service whose connector is not on
    task = beat.resume(root, Caps(), runner, unattended=0.0, notify=None, connect=_connect(service))
    assert state.is_closed(task) and service.requests == sent


# --- finding 5: the core says "the service", never the factory's word "the door" ---


def _core_names() -> Any:
    spec = importlib.util.spec_from_file_location("protean_core_names_of_the_review", HERE / "test_core_names.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_finding_5_the_core_says_the_service_when_it_does_not_answer_and_when_it_has_no_such_order(
    tmp_path: Path, root: Root, monkeypatch: pytest.MonkeyPatch
):
    module = _oneshot(monkeypatch)

    class Lost(module.Service):
        """The first read of the order's events gets no answer; each later read gets a 404: its state was reset."""

        reads = 0

        def events(self, order_id: str) -> list[dict[str, Any]]:
            self.reads += 1
            if self.reads == 1:
                raise ConnectorError("the service did not answer in 30 seconds")
            raise ConnectorError(f"the service answered HTTP 404: no order {order_id}", 404)

    _seed(root)
    dry.name_connector(root, "oneshot")
    service = Lost()
    runner = ScriptedRunner([_reply({"connect": {"to": "oneshot", "order": {"question": QUESTION}}}), _rest()], [])
    task = beat.run("t", make_workspace(tmp_path / "ws"), root, Caps(), runner, unattended=0.0, notify=None,
                    connect=_connect(service))
    beat.offline_op(root, Caps(), "approve", {})
    lines: list[str] = []
    task = beat.resume(root, Caps(), runner, echo=lines.append, unattended=0.0, notify=None,
                       connect=_connect(service))
    assert connectors.GONE == "the service has no such order"
    assert (task.order.stage, task.order.end, task.order.reason) == ("ended", "failed", connectors.GONE)
    assert f"order {task.order.id}: the service does not answer (the service did not answer in 30 seconds)" in lines
    assert f"order {task.order.id}: the service has no such order" in lines
    assert not [line for line in lines if "door" in line]
    assert _core_names().hits(REPO, ["door"]) == []


# --- finding 6: the `order` event row of the wire page names `refused` ---


def test_finding_6_the_order_event_row_names_refused_at_answered_and_extended():
    text = (REPO / "docs" / "console-api.md").read_text(encoding="utf-8")
    (row,) = [line for line in text.splitlines() if line.startswith("| `order` |")]
    assert re.search(r"`refused` [^;|]*at `answered` and `extended`", row), row


# --- finding 7: the deny of a connector's secret files fails closed ---


@pytest.mark.skipif(shutil.which("sandbox-exec") is None, reason="sandbox-exec is absent on this host")
def test_finding_7_a_profile_that_turns_invalid_stops_the_next_sandboxed_call_and_a_root_with_no_profile_runs(
    tmp_path: Path, root: Root, monkeypatch: pytest.MonkeyPatch
):
    folder, name = tmp_path / "connectors", f"{PROBE}secret"
    _write(folder, name, _code(name))
    _plug(monkeypatch, folder)
    _seed(root)
    token = tmp_path / "token"
    token.write_text("the-probe-secret\n")
    profile = _profile(root, {name: {"token_file": str(token)}})
    console_file = root.console_file("task-20261122T120000")
    clone, workspace = make_workspace(tmp_path / "clone"), tmp_path / "ws"
    workspace.mkdir()
    assert grade.quoted(os.path.realpath(token)) in grade.read_deny(console_file)
    profile.write_text('{"connectors": ')  # the profile turns invalid between two calls
    for build in (lambda: grade.read_deny(console_file), lambda: worker.sandbox_profile(clone, console_file),
                  lambda: reader.sandbox_profile(clone, workspace, console_file)):
        with pytest.raises(ValueError, match="no sandboxed call starts: the operator profile does not load"):
            build()
    unit = Unit(id="u-1", intent="i", predicates=[Predicate("command", {"cmd": "touch ran"}, retain=False)])
    with pytest.raises(ValueError, match="no sandboxed call starts"):
        grade.grade(unit, clone, 0, console_file=console_file)
    assert not (clone / "ran").exists()
    bare = Root(tmp_path / "bare")  # a root with no profile file names no connector: nothing to deny, and it runs
    (bare.path / "state").mkdir(parents=True)
    assert grade.read_deny(bare.console_file("task-20261122T120000")).count("deny file-read*") == 4
    assert grade.grade(unit, clone, 0, console_file=bare.console_file("task-20261122T120000")).passed
    assert (clone / "ran").exists()


@pytest.mark.skipif(shutil.which("sandbox-exec") is None, reason="sandbox-exec is absent on this host")
def test_finding_7_in_a_session_the_worker_call_does_not_start_once_the_profile_turns_invalid(
    tmp_path: Path, root: Root, monkeypatch: pytest.MonkeyPatch
):
    """The thinker's call reads a valid profile. The profile turns invalid before the worker's call: that call does
    not start, the brain stops with the reason (the CLI shows it as it shows a refused profile), and the record holds
    no call of the worker."""
    folder, name = tmp_path / "connectors", f"{PROBE}session"
    _write(folder, name, _code(name))
    _plug(monkeypatch, folder)
    _seed(root)
    token = tmp_path / "token"
    token.write_text("the-probe-secret\n")
    profile = _profile(root, {name: {"token_file": str(token)}})

    class Turns(ScriptedRunner):
        def __call__(self, argv: list[str], stdin: str | None, cwd: Path, timeout: int, on_line: Any = None) -> Any:
            res = super().__call__(argv, stdin, cwd, timeout, on_line)
            if self.seat(argv) == "director":
                profile.write_text('{"connectors": ')
            return res

    unit = {"id": "u-1", "intent": "write a.txt", "predicates": [{"kind": "file_exists", "args": {"path": "a.txt"}}]}
    write = {"write": {"a.txt": "A\n"}, "commit": True, "exit_code": 0, "result": "wrote a.txt", "total_cost_usd": 0.5}
    runner = Turns([_reply({"task": [unit]})], [write])
    with pytest.raises(ValueError) as raised:
        beat.run("t", make_workspace(tmp_path / "ws"), root, Caps(), runner, unattended=0.0, notify=None)
    seats = [runner.seat(call[0]) for call in runner.calls if runner.seat(call[0]) != "describer"]
    assert seats == ["director"], f"the worker's call started with no deny of the secret file: {seats}"
    assert "no sandboxed call starts: the operator profile does not load" in str(raised.value)
    task = state.load(root, state.current(root).id)
    assert [c.seat for c in task.calls if c.seat != "describer"] == ["director"]
    assert task.units[0].id == "u-1" and not (Path(task.workspace) / "a.txt").exists()


# --- the session's finding on fix 1: a connector that is on and does not load keeps its secret files denied ---


@pytest.mark.parametrize("how", ["a folder that does not load", "no folder"])
def test_a_connector_that_is_on_and_does_not_load_keeps_each_path_of_its_entry_denied(
    how: str, tmp_path: Path, root: Root, monkeypatch: pytest.MonkeyPatch
):
    """The connector's own code names its secret files. When that code does not load, or its folder is gone, the node
    cannot ask it, so each absolute path in the connector's profile entry is denied: the deny never depends on code
    that failed."""
    folder, name = tmp_path / "connectors", f"{PROBE}lost"
    folder.mkdir()
    if how == "a folder that does not load":
        _write(folder, name, BROKEN["import"][0])
    _plug(monkeypatch, folder)
    _seed(root)
    token = tmp_path / "token"
    token.write_text("the-probe-secret\n")
    _profile(root, {name: {"url": "http://127.0.0.1:1", "token_file": str(token), "retries": 3}})
    assert connectors.secrets(root) == [str(token)]
    assert grade.quoted(os.path.realpath(token)) in grade.read_deny(root.console_file("task-20261122T120000"))
