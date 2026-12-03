"""The review of the factory node (now the connectors node with the factory connector): one repro test for each
finding F1 to F10, written before its fix.

Each test names its finding. Every test scripts the door (`dry.ScriptedDoor`), or runs the real client (`door.Door`)
against a stub on 127.0.0.1; none makes a model call (the shim on PATH fails any).
"""

from __future__ import annotations

import contextlib
import itertools
import json
import socket
import threading
from collections.abc import Iterator
from pathlib import Path

import pytest

from protean import beat, cli, runner, state
from protean.connectors.factory import connector as factory
from protean.connectors.factory.dry import ScriptedDoor, name_a_factory
from protean.dry import ScriptedRunner, make_workspace
from protean.graph import connectors, console, grade, questions
from protean.graph.budget import Caps
from protean.state import ORDER, Held, Root, Task

STANDINGS = itertools.count(1)
ORDER_ID = "ord-1"
REPORT = "# Report\n\nOne finding: README.md, line 1.\n"
CHARTER = {"goal": "Scan every module for dead code and report each case.", "done_test": "Each case names a file."}
SHIPPED = {"type": "shipped", "files": ["report.md"]}
STOPPED = {"type": "stopped", "reason": "the dollar ceiling: $100.00", "hint": "extend"}
GONE = "the service has no such order"
BRANCH = f"factory/{ORDER_ID}"
FIX = {"goal": "Add calc.py with add(a, b).", "done_test": "calc.py has add.", "returns": "fix", "unit": "u-1",
       "predicates": [{"kind": "file_contains", "args": {"path": "calc.py", "text": "def add"}}]}
GOOD = {"calc.py": "def add(a, b):\n    return a + b\n"}
FIX_SHIPPED = {"type": "shipped", "files": ["changes.bundle", "report.md"], "branch": BRANCH}


@pytest.fixture(autouse=True)
def poll_at_once(monkeypatch: pytest.MonkeyPatch) -> None:
    """A wait reads the scripted inbox at once: the battery never sleeps on a real clock for the door."""
    monkeypatch.setattr(connectors, "POLL_SECONDS", 0.0)


def _reply(obj: dict, cost: float = 0.1) -> dict:
    if "state" not in obj:
        obj = {**obj, "state": {"standing": f"Standing {next(STANDINGS)}.", "open": []}}
    return {"type": "result", "is_error": False, "session_id": "s-1", "total_cost_usd": cost, "result": json.dumps(obj)}


ORDER_MOVE = _reply({"connect": {"to": "factory", "order": CHARTER}}, 0.2)
FIX_MOVE = _reply({"connect": {"to": "factory", "order": FIX}}, 0.2)
CANCEL = _reply({"connect": {"to": "factory", "cancel": True}})
REST = _reply({"rest": True})


def _question(qid: str, text: str = "Does the scan cover the tests too?") -> dict:
    return {"type": "question", "question": {"id": qid, "question": text, "context": "c", "options": ["yes", "no"],
                                             "suggested": "no", "reversible": True, "default": "no"}}


def _batch(after: str, *events: dict, **status: object) -> dict:
    return {"after": after, "events": list(events), "status": status}


def _script(*batches: dict, fix: dict | None = None) -> dict:
    return {"order": ORDER_ID, "batches": list(batches), "files": {"report.md": REPORT},
            **({"fix": fix} if fix is not None else {})}


@pytest.fixture
def env(tmp_path: Path, root: Root) -> tuple[Root, Path]:
    root.path.mkdir(parents=True)
    for prompt in (root.thinker_prompt, root.editor_prompt, root.reader_prompt):
        prompt.write_text("p\n")
    name_a_factory(root)
    return root, make_workspace(tmp_path / "ws")


def _run(root: Root, workspace: Path, runner_: ScriptedRunner, door: ScriptedDoor) -> Task:
    return beat.run("t", workspace, root, Caps(), runner_, unattended=0.0, notify=None,
                    connect=lambda _root, _name, _driver: door)


def _resume(root: Root, runner_: ScriptedRunner, door: ScriptedDoor) -> Task:
    return beat.resume(root, Caps(), runner_, unattended=0.0, notify=None,
                       connect=lambda _root, _name, _driver: door)


def _approved(root: Root, workspace: Path, runner_: ScriptedRunner, door: ScriptedDoor) -> Task:
    """The session moves an order, parks on it held, the operator approves it offline, and the session resumes."""
    task = _run(root, workspace, runner_, door)
    assert task.held is not None and task.held.kind == ORDER
    beat.offline_op(root, Caps(), "approve", {})
    return _resume(root, runner_, door)


def _directors(task: Task) -> int:
    return sum(c.seat == "director" for c in task.calls)


def _fired(root: Root, task: Task) -> list[dict]:
    return [e for e in state.read_log(root, task.id) if e["event"] == "fired"]


# --- F1: one `yes` widens the ceilings once, whatever the door's reply did ---


class ExtendReplyLost(ScriptedDoor):
    """The door widens the order once, and its reply never reaches the brain: a timeout."""

    lost = 1

    def extend(self, order_id, usd, agents, minutes):
        snapshot = super().extend(order_id, usd, agents, minutes)
        if self.lost:
            self.lost -= 1
            raise factory.FactoryError("the door did not answer in 30 seconds")
        return snapshot


class KilledAfterExtend(ScriptedDoor):
    """The door widens the order, and the brain is killed before it saves the reply."""

    def extend(self, order_id, usd, agents, minutes):
        super().extend(order_id, usd, agents, minutes)
        raise KeyboardInterrupt


@pytest.mark.parametrize("door_class", [ExtendReplyLost, KilledAfterExtend],
                         ids=["the reply of the extend is lost", "a kill before the save of the extend"])
def test_f1_one_yes_to_order_stopped_widens_the_ceilings_once(env: tuple[Root, Path], door_class: type):
    root, workspace = env
    door = door_class(_script(_batch("submit", STOPPED, state="stopped"), _batch("extend", SHIPPED, state="shipped")))
    runner_ = ScriptedRunner([ORDER_MOVE, REST], [])
    task = _approved(root, workspace, runner_, door)
    (asked,) = state.open_questions(task)
    beat.offline_op(root, Caps(), "answer", {"id": asked.id, "text": "yes"})
    if door_class is KilledAfterExtend:
        with pytest.raises(KeyboardInterrupt):
            _resume(root, runner_, door)
        door.__class__ = ScriptedDoor  # the door again, as the resume meets it
    task = _resume(root, runner_, door)
    assert [r for r in door.requests if r[0] == "extend"] == [("extend", ORDER_ID, 100.0, 150, 480)]
    assert door.state["limits"] == {"max_usd": 200.0, "max_agents": 300, "max_minutes": 960}
    assert task.order.stage == "done" and not task.order.extend


# --- F2: a cancel with an open question calls the thinker no more ---


def test_f2_a_cancel_by_the_thinker_with_an_open_question_goes_out_with_no_second_thinker_call(
    env: tuple[Root, Path]
):
    root, workspace = env
    door = ScriptedDoor(_script(_batch("submit", _question("q1"))))
    task = _approved(root, workspace, ScriptedRunner([ORDER_MOVE, CANCEL, REST, REST, REST], []), door)
    assert [e["walked"][2] for e in _fired(root, task)] == ["thinker", "connectors", "thinker", "connectors",
                                                             "thinker"]
    assert ("cancel", ORDER_ID) in door.requests and (task.order.stage, task.order.end) == ("ended", "cancelled")
    assert _directors(task) == 3 and task.order.questions[0].closed == "withdrawn"


def test_f2_a_no_to_order_stopped_with_an_open_question_cancels_with_no_thinker_call(env: tuple[Root, Path]):
    root, workspace = env
    door = ScriptedDoor(_script(_batch("submit", _question("q1"), STOPPED, state="stopped")))
    runner_ = ScriptedRunner([ORDER_MOVE, REST, REST, REST], [])
    task = _approved(root, workspace, runner_, door)
    (asked,) = state.open_questions(task)
    assert asked.reason == "order_stopped" and _directors(task) == 1
    beat.offline_op(root, Caps(), "answer", {"id": asked.id, "text": "no"})
    task = _resume(root, runner_, door)
    after = _fired(root, task)[-2:]  # the beats after the answer: the cancel, then the thinker for the order's end
    assert [(e["walked"][2], e["triggers"]) for e in after] == [("connectors", []), ("thinker", ["order m1"])]
    assert ("cancel", ORDER_ID) in door.requests and (task.order.stage, task.order.end) == ("ended", "cancelled")
    assert _directors(task) == 2 and task.order.questions[0].closed == "withdrawn"


def test_f2_a_cancel_that_meets_a_shipped_order_withdraws_its_open_questions(root: Root):
    root.path.mkdir(parents=True)
    task = Task(id="task-20261118T120000", thought="t")
    task.order = state.Order(move="m1", stage="submitted", id=ORDER_ID, cancel=True, connector="factory",
                             questions=[state.OrderQuestion("q1", "which?")])
    state.save(root, task)
    door = ScriptedDoor(_script())
    door.submitted.append({})
    door.state["state"] = "shipped"
    connectors.step(task, Caps(), root, door, "cancel")
    assert task.order.stage == "shipped" and task.order.questions[0].closed == "withdrawn"
    assert connectors.triggered(task) == []


# --- F3: a returned fix order's unit id is free for a `task` unit ---


def test_f3_a_task_unit_that_reuses_the_id_of_a_returned_fix_order_runs(env: tuple[Root, Path]):
    root, workspace = env
    door = ScriptedDoor(_script(fix={"branch": BRANCH, "writes": GOOD}))
    plan = _reply({"task": [{"id": "u-1", "intent": "Write calc.py with add.", "predicates": FIX["predicates"]}]})
    work = {"write": GOOD, "commit": True, "exit_code": 0, "result": "Wrote calc.py.", "total_cost_usd": 0.5}
    runner_ = ScriptedRunner([FIX_MOVE, plan, REST, REST, REST], [work])
    _run(root, workspace, runner_, door)
    beat.offline_op(root, Caps(), "think", {"text": "do it here, not at the factory"})
    task = _resume(root, runner_, door)
    unit = task.units[0]
    assert (unit.id, unit.status, unit.integrated) == ("u-1", "passed", True)
    assert any(c.seat == "worker" for c in task.calls) and door.requests == []
    assert task.moves[0].unit is None and task.order.stage == "dropped"
    assert connectors.max_attempts(task, unit, Caps()) == Caps().max_attempts_per_unit


# --- F4: a kill between the landing's save and the question loses no `order_stopped` ---


def test_f4_a_kill_after_the_landing_saved_a_stop_still_opens_order_stopped(
    env: tuple[Root, Path], monkeypatch: pytest.MonkeyPatch
):
    root, workspace = env
    door = ScriptedDoor(_script(_batch("submit", STOPPED, state="stopped")))
    runner_ = ScriptedRunner([ORDER_MOVE, REST], [])
    _run(root, workspace, runner_, door)
    beat.offline_op(root, Caps(), "approve", {})
    asked, cut = questions.ask, []

    def killed(root_, task_, asker, reason, text, **kw):
        if reason == "order_stopped" and not cut:
            cut.append(reason)
            raise KeyboardInterrupt
        return asked(root_, task_, asker, reason, text, **kw)

    monkeypatch.setattr(questions, "ask", killed)
    with pytest.raises(KeyboardInterrupt):
        _resume(root, runner_, door)
    assert cut and state.current(root).order.seq == 1  # the landing was saved past the stop
    with contextlib.suppress(RuntimeError):  # the scripted door runs dry when the wait polls it for ever
        _resume(root, runner_, door)
    saved = state.current(root)
    assert [q.reason for q in state.open_questions(saved)] == ["order_stopped"]
    assert saved.terminal == "interrupted"


# --- F5: the base of a fix order is on the pending record before the upload ---


class KilledAfterSubmit(ScriptedDoor):
    """The door takes the order, and the brain is killed before it reads the reply."""

    def submit(self, charter, repo, limits):
        super().submit(charter, repo, limits)
        raise KeyboardInterrupt


def test_f5_a_fix_order_adopted_after_a_kill_at_the_submit_keeps_its_base(env: tuple[Root, Path]):
    root, workspace = env
    door = KilledAfterSubmit(_script(_batch("submit", FIX_SHIPPED, state="shipped"),
                                     fix={"branch": BRANCH, "writes": GOOD}))
    runner_ = ScriptedRunner([FIX_MOVE, REST], [])
    _run(root, workspace, runner_, door)
    beat.offline_op(root, Caps(), "approve", {})
    with pytest.raises(KeyboardInterrupt):
        _resume(root, runner_, door)
    door.__class__ = ScriptedDoor  # the door again, as the resume meets it
    task = _resume(root, runner_, door)
    unit = task.units[0]
    assert (unit.status, unit.integrated) == ("passed", True), unit.summary
    assert len(door.submitted) == 1 and task.accepted == unit.candidate


# --- F6: an approve that names a move releases only that move's held item ---


def test_f6_an_approve_that_names_another_move_is_refused_and_releases_nothing():
    task = Task(id="t", held=Held(kind=ORDER, move="m5", charter=dict(CHARTER)))
    with pytest.raises(console.Refused) as stale:
        console.apply(task, Caps(), "approve", {"move": "m3"}, False)
    assert stale.value.status == 409 and "m5" in str(stale.value) and "m3" in str(stale.value)
    assert not task.held.approved
    with pytest.raises(console.Refused) as bad:
        console.apply(task, Caps(), "approve", {"move": 3}, False)
    assert bad.value.status == 400 and not task.held.approved
    event = console.apply(task, Caps(), "approve", {"move": "m5"}, False)
    assert task.held.approved and event["move"] == "m5"
    plain = Task(id="t", held=Held(kind=ORDER, move="m5", charter=dict(CHARTER)))
    console.apply(plain, Caps(), "approve", {}, False)  # an approve with no move releases what is held, as before
    assert plain.held.approved


def test_f6_protean_ctl_approve_takes_the_move(root: Root, capsys: pytest.CaptureFixture[str]):
    root.path.mkdir(parents=True)
    task = Task(id="task-20261118T130000", thought="t", held=Held(kind=ORDER, move="m5", charter=dict(CHARTER)))
    state.save(root, task)
    state.set_current(root, task.id)
    assert cli.main(["--brain", str(root.path), "ctl", "approve", "--move", "m3"]) == cli.EXIT_USAGE
    assert "m3" in capsys.readouterr().err and not state.load(root, task.id).held.approved
    assert cli.main(["--brain", str(root.path), "ctl", "approve", "--move", "m5"]) == 0
    assert state.load(root, task.id).held.approved


# --- F7: a reply that breaks HTTP is an error of the door, never a crash ---


@contextlib.contextmanager
def _broken_door(reply: bytes) -> Iterator[int]:
    """A server on 127.0.0.1 that answers every request with `reply`, then closes the connection."""
    server = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    server.bind(("127.0.0.1", 0))
    server.listen()

    def serve() -> None:
        while True:
            try:
                conn, _ = server.accept()
            except OSError:
                return
            with conn:
                conn.recv(65536)
                conn.sendall(reply)

    threading.Thread(target=serve, daemon=True).start()
    try:
        yield server.getsockname()[1]
    finally:
        server.close()


@pytest.mark.parametrize("reply, kind", [
    (b"HELLO\r\n\r\n", "BadStatusLine"),
    (b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 100\r\n\r\n{}", "IncompleteRead"),
], ids=["a bad status line", "a reply cut short"])
def test_f7_a_reply_that_breaks_http_is_a_factory_error_with_no_status(tmp_path: Path, reply: bytes, kind: str):
    token_file = tmp_path / "token"
    token_file.write_text("stub-token\n")
    with _broken_door(reply) as port, pytest.raises(factory.FactoryError) as broken:
        factory.Door(f"http://127.0.0.1:{port}", token_file, "protean-t", timeout=5.0).orders()
    assert broken.value.status is None and kind in str(broken.value) and "stub-token" not in str(broken.value)


# --- F8: a 401 or a 5xx at the submit leaves the order pending, so a resubmit adopts it ---


class SubmitFails(ScriptedDoor):
    """The door answers the first submit with an HTTP error; `created` says whether it opened the order first."""

    code, created, failing = 502, True, 1

    def submit(self, charter, repo, limits):
        if not self.failing:
            return super().submit(charter, repo, limits)
        self.failing -= 1
        if self.created:
            super().submit(charter, repo, limits)
        else:
            self.requests.append(("submit", charter["goal"]))
        raise factory.FactoryError(f"the door answered HTTP {self.code}: scripted", self.code)


@pytest.mark.parametrize("status, created, ends", [
    (502, True, False), (500, False, False), (401, False, False), (409, False, True),
], ids=["a 502 after the order opened", "a 500 before it opened", "a 401", "a 409 ends the order"])
def test_f8_only_a_4xx_other_than_401_at_the_submit_ends_the_order(env: tuple[Root, Path], status: int,
                                                                  created: bool, ends: bool):
    root, workspace = env
    door = SubmitFails(_script(_batch("submit", SHIPPED, state="shipped")))
    door.code, door.created = status, created
    task = _approved(root, workspace, ScriptedRunner([ORDER_MOVE, REST, REST], []), door)
    if ends:
        assert (task.order.stage, task.order.end) == ("ended", "failed") and door.submitted == []
        return
    assert (task.order.stage, task.order.end, task.order.id) == ("done", "shipped", ORDER_ID)
    assert len(door.submitted) == 1


# --- F9: a 404 for the open order ends it ---


class Reset(ScriptedDoor):
    """The factory's state was reset after the order reached it: every route of the order answers 404, and the list of
    orders is empty. Past `PATIENCE` such answers it raises, so a wait that never ends cannot hang the battery."""

    PATIENCE = 60
    reset_at = "submit"
    reset = False
    gone = 0

    def submit(self, charter, repo, limits):
        snapshot = super().submit(charter, repo, limits)
        self.reset = self.reset_at == "submit"
        return snapshot

    def _known(self, order_id):
        if self.reset:
            self.gone += 1
            if self.gone > self.PATIENCE:
                raise RuntimeError("the door answered 404 for the order again and again: the wait never ends")
            raise factory.FactoryError(f"the door answered HTTP 404: no order {order_id}", 404)
        super()._known(order_id)

    def orders(self):
        return [] if self.reset else super().orders()

    def result(self, order_id):
        if self.reset_at == "result":
            self.reset = True
        return super().result(order_id)


def test_f9_a_404_on_the_inbox_ends_the_order_and_calls_the_thinker_once(env: tuple[Root, Path]):
    root, workspace = env
    door = Reset(_script(_batch("submit", SHIPPED, state="shipped")))
    runner_ = ScriptedRunner([ORDER_MOVE, REST, REST, REST], [])
    with contextlib.suppress(RuntimeError):  # the door's patience ends a wait that never parks
        _approved(root, workspace, runner_, door)
    task = state.current(root)
    assert (task.order.stage, task.order.end, task.order.reason) == ("ended", "failed", GONE)
    assert door.gone == 1 and task.terminal == "interrupted"  # one 404 ended it, and the session parked as usual
    assert _directors(task) == 2 and _fired(root, task)[-1]["triggers"] == ["order m1"]


def test_f9_a_404_on_the_result_of_a_fix_order_ends_it_and_fails_its_unit(env: tuple[Root, Path]):
    root, workspace = env
    door = Reset(_script(_batch("submit", FIX_SHIPPED, state="shipped"), fix={"branch": BRANCH, "writes": GOOD}))
    door.reset_at = "result"
    runner_ = ScriptedRunner([FIX_MOVE, REST, REST], [])
    with contextlib.suppress(RuntimeError):
        _approved(root, workspace, runner_, door)
    task = state.current(root)
    unit = task.units[0]
    assert (task.order.stage, task.order.end, task.order.reason) == ("ended", "failed", GONE)
    assert unit.status == "failed" and GONE in unit.summary and not unit.integrated and door.gone == 1
    assert _directors(task) == 2 and not any(c.seat == "worker" for c in task.calls)


def test_f9_a_404_on_the_cancel_of_close_ends_the_order(env: tuple[Root, Path]):
    root, workspace = env
    door = Reset(_script(_batch("submit", _question("q1"))))
    door.reset_at = "never"
    runner_ = ScriptedRunner([ORDER_MOVE, _reply({"ask": "Should the factory also read the tests?"})], [])
    task = _approved(root, workspace, runner_, door)
    assert task.terminal == "interrupted" and connectors.in_flight(task)
    door.reset = True
    beat.offline_op(root, Caps(), "close", {}, connect=lambda _root, _name, _driver: door)
    task = state.current(root)
    assert (task.order.stage, task.order.end, task.order.reason) == ("ended", "failed", GONE)
    assert door.gone == 1


# --- F10: no child of the brain gets `FACTORY_TOKEN` ---


def test_f10_no_child_process_of_the_brain_gets_the_factory_token(tmp_path: Path,
                                                                  monkeypatch: pytest.MonkeyPatch):
    monkeypatch.setenv("FACTORY_TOKEN", "door-secret-in-the-shell")
    assert "FACTORY_TOKEN" not in grade.git_env()
    assert "FACTORY_TOKEN" not in grade._command_env()
    seat = runner.real_runner(["/usr/bin/env"], None, tmp_path, 10)
    assert seat.returncode == 0 and "PATH=" in seat.stdout and "door-secret-in-the-shell" not in seat.stdout
