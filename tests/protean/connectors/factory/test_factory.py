"""The factory connector and report orders (the factory SPEC: D1, D2, D4, D5; checks 3, 5, 6, 7, 8 in part, 11; the
connectors SPEC: the node `connectors`, the move `connect`, checks 4, 6 and 8 for the factory).

A session hands one large task to the software factory as a report order: the thinker's `connect` move, held for the
operator's approve in `auto` and in `hold`, submitted with the config's ceilings, in flight across beats with no beat
waiting for it, its events landed between two beats, its questions answered by `reply`, its report stored as a
document. Every test scripts the door (`dry.ScriptedDoor`); none opens a socket and none makes a model call (the shim on
PATH fails any).
"""

from __future__ import annotations

import http.client
import itertools
import json
import os
import shutil
import subprocess
from pathlib import Path

import pytest

from protean import beat, dry, state
from protean.connectors.factory import connector as factory
from protean.connectors.factory.dry import ScriptedDoor, name_a_factory
from protean.dry import ScriptedRunner, make_workspace, scenario_runner, scenario_service
from protean.graph import connectors, console, director, grade, graph, reader, worker
from protean.graph.budget import Caps
from protean.state import AUTO, HOLD, ORDER, Order, OrderQuestion, Root, Task, load

STANDINGS = itertools.count(1)
ORDER_ID = "ord-1"
REPORT = "# Report\n\nOne finding: README.md, line 1.\n"
CHARTER = {"goal": "Scan every module for dead code and report each case.", "done_test": "Each case names a file."}


@pytest.fixture(autouse=True)
def poll_at_once(monkeypatch: pytest.MonkeyPatch) -> None:
    """A wait reads the scripted inbox at once: the battery never sleeps on a real clock for the door."""
    monkeypatch.setattr(connectors, "POLL_SECONDS", 0.0)


def _reply(obj: dict, cost: float = 0.1) -> dict:
    if "state" not in obj:
        obj = {**obj, "state": {"standing": f"Standing {next(STANDINGS)}.", "open": []}}
    return {"type": "result", "is_error": False, "session_id": "s-1", "total_cost_usd": cost, "result": json.dumps(obj)}


ORDER_MOVE = _reply({"connect": {"to": "factory", "order": CHARTER}}, 0.2)
REST = _reply({"rest": True})


def _answer(qid: str, text: str = "No.") -> dict:
    return _reply({"reply": {"question": qid, "answer": text, "why": "The thought says so."}})


def _question(qid: str, text: str = "Does the scan cover the tests too?") -> dict:
    return {"type": "question", "question": {"id": qid, "question": text, "context": "c", "options": ["yes", "no"],
                                             "suggested": "no", "reversible": True, "default": "no"}}


def _door(*batches: dict, files: dict | None = None) -> ScriptedDoor:
    return ScriptedDoor({"order": ORDER_ID, "batches": list(batches),
                         "files": {"report.md": REPORT} if files is None else files})


SHIPPED = {"type": "shipped", "files": ["report.md"]}


def _batch(after: str, *events: dict, **status: object) -> dict:
    return {"after": after, "events": list(events), "status": status}


@pytest.fixture
def env(tmp_path: Path, root: Root) -> tuple[Root, Path]:
    root.path.mkdir(parents=True)
    for prompt in (root.thinker_prompt, root.editor_prompt, root.reader_prompt):
        prompt.write_text("p\n")
    name_a_factory(root)
    return root, make_workspace(tmp_path / "ws")


def _run(root: Root, workspace: Path, runner: ScriptedRunner, door: ScriptedDoor, *, mode: str = AUTO,
         caps: Caps | None = None) -> Task:
    return beat.run("t", workspace, root, caps or Caps(), runner, unattended=0.0, notify=None, mode=mode,
                    connect=lambda _root, _name, _driver: door)


def _resume(root: Root, runner: ScriptedRunner, door: ScriptedDoor | None, caps: Caps | None = None) -> Task:
    return beat.resume(root, caps or Caps(), runner, unattended=0.0, notify=None,
                       connect=lambda _root, _name, _driver: door)


def _approved(root: Root, workspace: Path, runner: ScriptedRunner, door: ScriptedDoor, **kw: object) -> Task:
    """The session moves an order, parks on it held, the operator approves it offline, and the session resumes."""
    task = _run(root, workspace, runner, door, **kw)
    assert task.held is not None and task.held.kind == ORDER
    beat.offline_op(root, kw.get("caps") or Caps(), "approve", {})
    return _resume(root, runner, door, kw.get("caps"))


def _calls(task: Task) -> list[str]:
    return [c.seat for c in task.calls if c.seat != "describer"]


def _log(root: Root, task: Task) -> list[dict]:
    return state.read_log(root, task.id)


def _stages(root: Root, task: Task) -> list[str]:
    return [e["stage"] for e in _log(root, task) if e["event"] == "order"]


# --- check 3: `protean dry factory` ---


def test_the_dry_factory_scenario_holds_submits_lands_a_step_answers_ships_and_serves_the_report(
    tmp_path: Path, root: Root
):
    """Held, approved, submitted; one step lands and starts no model call; the thinker answers the one question with a
    `reply`; the order ships; the report is in `artifacts`, and `/file` returns it byte-identical."""
    root.path.mkdir(parents=True)
    for prompt in (root.thinker_prompt, root.editor_prompt, root.reader_prompt):
        prompt.write_text("p\n")
    door = scenario_service("factory")
    lines: list[str] = []
    task, client = dry.run_scenario("factory", root, make_workspace(tmp_path / "ws"), scenario_runner("factory"),
                                    lines.append, service=door)
    assert [e["kind"] for e in client.sent] == ["order"]  # the scripted console client approved the held order
    assert _calls(task) == ["director", "director", "director"]
    assert [(m.kind, m.outcome) for m in task.moves] == [
        ("connect", f"{door.order}: shipped"), ("reply", "replied"), ("rest", "rested")]
    log = _log(root, task)
    stages = [(e["stage"], e.get("state") or e.get("question") or e.get("end")) for e in log if e["event"] == "order"]
    assert stages == [("held", None), ("submitted", None), ("step", "survey"), ("question", "q1"), ("answered", "q1"),
                      ("step", "assemble"), ("shipped", None), ("ended", "shipped")]
    # the step lands between two beats: no beat and no model call between it and the question that ends the wait
    first = next(i for i, e in enumerate(log) if e["event"] == "order" and e["stage"] == "step")
    asked = next(i for i, e in enumerate(log) if e["event"] == "order" and e["stage"] == "question")
    assert [e["event"] for e in log[first:asked + 1]] == ["order", "order"]
    fired = [e for e in log if e["event"] == "fired"]
    assert [e["walked"] for e in fired] == [
        ["open", "schedule", "thinker", "close"], ["open", "schedule", "connectors", "close"],
        ["open", "schedule", "thinker", "close"], ["open", "schedule", "connectors", "close"],
        ["open", "schedule", "connectors", "close"], ["open", "schedule", "thinker", "close"]]
    assert [e["triggers"] for e in fired] == [[], [], ["order q1"], [], [], [f"order {task.moves[0].id}"]]
    assert door.answers == {"q1": "No. Leave the tests folder out of the scan."}
    assert task.moves[0].answers == [{"question": "q1", "text": "No. Leave the tests folder out of the scan.",
                                      "why": "The thought asks about the notes of the project, not about its tests."}]
    branch = f"order/{task.id}/1"
    snap = console.snapshot(task, Caps(), False, connectors=console.shells(root))
    assert {"branch": branch, "paths": [factory.REPORT_PATH]}.items() <= snap["artifacts"]["branches"][-1].items()
    assert snap["moves"][0]["report"].startswith("# Report") and snap["moves"][0]["unverified"] is True
    assert "connectors" in snap["capabilities"] and snap["order"] is None  # nothing in flight once the return is taken
    assert snap["moves"][0]["connector"] == "factory" and [s["name"] for s in snap["connectors"]] == ["factory"]
    with console.serve(root, task, Caps()) as desk:
        host, port = desk.address
        conn = http.client.HTTPConnection(host, port, timeout=10)
        conn.request("GET", f"/file?branch={branch}&path={factory.REPORT_PATH}",
                     headers={"Authorization": f"Bearer {desk.token}"})
        reply = conn.getresponse()
        assert reply.status == 200 and reply.read() == door.files["report.md"]
        conn.close()
    assert "tick 2: order ord-20261117-120000-dry1: submitted with the config's ceilings" in lines
    assert task.terminal == "interrupted" and task.awaiting_thought


def test_protean_dry_factory_runs_on_the_command_line(capsys: pytest.CaptureFixture[str]):
    from protean import cli
    assert cli.main(["dry", "factory"]) == 12
    out = capsys.readouterr().out
    assert "order ord-20261117-120000-dry1: step survey" in out and "report on order/" in out


# --- check 5: in flight, no beat waits for the order ---


def test_with_an_order_in_flight_and_no_event_no_beat_runs_and_no_model_call_starts(env: tuple[Root, Path]):
    """The door gives nothing for three looks, then a question: the wait between two beats holds, never parks (with
    nobody attached and an unattended timeout of 0), and the question ends it."""
    root, workspace = env
    door = _door(_batch("submit"), _batch("looks 3", _question("q1")), _batch("answer q1", SHIPPED, state="shipped"))
    runner = ScriptedRunner([ORDER_MOVE, _answer("q1"), REST], [])
    task = _approved(root, workspace, runner, door)
    log = _log(root, task)
    submitted = next(i for i, e in enumerate(log) if e["event"] == "order" and e["stage"] == "submitted")
    asked = next(i for i, e in enumerate(log) if e["event"] == "order" and e["stage"] == "question")
    between = [e["event"] for e in log[submitted + 1:asked]]
    assert "launch" not in between and between.count("fired") == 1  # only the submit beat's own `fired`
    assert sum(r[0] == "inbox" for r in door.requests) >= 4 and "parked" not in between
    assert _calls(task) == ["director", "director", "director"] and task.order.stage == "done"


def test_the_order_hold_waits_on_the_door_and_never_parks(env: tuple[Root, Path]):
    """`_hold` names the order; its wait is not unattended, and a poll that finds an event ends it."""
    root, workspace = env
    task = Task(id="task-20261117T120000", thought="t", workspace=str(workspace))
    task.order = Order(move="m1", stage="submitted", id=ORDER_ID, connector="factory")
    assert beat._hold(task) == ("order", ORDER_ID)
    task.order.questions.append(OrderQuestion("q1", "which?"))
    assert beat._hold(task) is None  # a question with no answer: the trigger holds, a beat runs
    task.order.questions[0].reply = "this"
    assert beat._hold(task) is None  # an answer to send: the connectors node has an exchange due
    task.order.questions[0].sent = True
    task.awaiting_thought = True
    assert beat._hold(task) == ("order", ORDER_ID)  # a rest on the order waits for it too, not for a thought alone
    looks = iter([False, False, True])
    state.save(root, task)
    with console.serve(root, task, Caps(), unattended=0.0) as desk:
        assert desk.wait(("order", ORDER_ID), desk.mark(), "waiting", unattended=False, poll=lambda: next(looks))


def test_two_open_questions_get_two_replies_in_two_beats(env: tuple[Root, Path]):
    root, workspace = env
    door = _door(_batch("submit", _question("q1"), _question("q2", "Which folder first?")),
                 _batch("answer q2", SHIPPED, state="shipped"))
    runner = ScriptedRunner([ORDER_MOVE, _answer("q1"), _answer("q2", "src first."), REST], [])
    task = _approved(root, workspace, runner, door)
    fired = [e for e in _log(root, task) if e["event"] == "fired"]
    assert [e["triggers"] for e in fired][2:5] == [["order q1", "order q2"], ["order q2"], []]
    assert [e["walked"][2] for e in fired] == ["thinker", "connectors", "thinker", "thinker", "connectors",
                                               "connectors", "connectors", "thinker"]
    assert [r[2:] for r in door.requests if r[0] == "answer"] == [("q1", "No."), ("q2", "src first.")]
    assert [(m.kind, m.question) for m in task.moves] == [("connect", None), ("reply", "q1"), ("reply", "q2"),
                                                          ("rest", None)]


def test_a_rest_on_the_order_waits_for_its_next_event_and_a_question_wakes_it(env: tuple[Root, Path]):
    root, workspace = env
    door = _door(_batch("submit", _question("q1")), _batch("looks 2", _question("q2")),
                 _batch("answer q2", SHIPPED, state="shipped"))
    runner = ScriptedRunner([ORDER_MOVE, _reply({"rest": True}), _answer("q1"), _answer("q2"), REST], [])
    task = _approved(root, workspace, runner, door)
    log = _log(root, task)
    triggers = [e["triggers"] for e in log if e["event"] == "fired"]
    # the thinker rested on q1: no beat asks it again until the factory's next question wakes the rest
    assert triggers[2:5] == [["order q1"], ["order q1", "order q2"], ["order q2"]]
    rested = next(i for i, e in enumerate(log) if e["event"] == "rest")
    woke = next(i for i, e in enumerate(log) if e["event"] == "order" and e.get("question") == "q2")
    between = [e["event"] for e in log[rested:woke]]
    assert between.count("fired") == 1 and "parked" not in between
    assert [m.kind for m in task.moves] == ["connect", "rest", "reply", "reply", "rest"]


# --- check 6: money ---


@pytest.mark.parametrize("mode", [AUTO, HOLD])
def test_no_request_reaches_the_door_before_the_approve_in_auto_and_in_hold(env: tuple[Root, Path], mode: str):
    root, workspace = env
    door = _door(_batch("submit", SHIPPED, state="shipped"))
    runner = ScriptedRunner([ORDER_MOVE, REST], [])
    task = _run(root, workspace, runner, door, mode=mode)
    assert (task.held.kind, task.held.approved, task.terminal, door.requests) == (ORDER, False, "interrupted", [])
    assert task.order.stage == "held" and console.held_view(task.held)["limits"] == connectors.limits(Caps(), "factory")
    if mode == HOLD:  # a change to `auto` does not release an order
        beat.offline_op(root, Caps(), "mode", {"mode": "auto"})
        task = _resume(root, runner, door)
        assert task.held is not None and door.requests == []
    beat.offline_op(root, Caps(), "approve", {})
    task = _resume(root, runner, door)
    assert door.requests[:2] == [("orders",), ("upload", "workspace.bundle")] and door.submitted


def test_a_think_while_the_order_is_held_returns_it_and_nothing_reaches_the_door(env: tuple[Root, Path]):
    root, workspace = env
    door = _door()
    runner = ScriptedRunner([ORDER_MOVE, REST], [])
    _run(root, workspace, runner, door)
    beat.offline_op(root, Caps(), "think", {"text": "not the factory, do it here"})
    task = _resume(root, runner, door)
    assert task.moves[0].outcome == "returned" and task.order.stage == "dropped" and door.requests == []
    assert [e for e in _log(root, task) if e["event"] == "returned"][0]["kind"] == ORDER


def test_the_limits_of_the_submitted_order_equal_the_config_and_a_charter_with_a_ceiling_is_a_decode_error(
    env: tuple[Root, Path]
):
    root, workspace = env
    root.config_file.write_text(json.dumps({"connectors": {"factory": {"max_usd": 12.5, "max_agents": 7,
                                                                       "max_minutes": 33}}}))
    caps = dry.load_caps(root)
    widened = _reply({"connect": {"to": "factory", "order": {**CHARTER, "max_usd": 900}}})
    door = _door(_batch("submit", SHIPPED, state="shipped"))
    runner = ScriptedRunner([widened, widened], [])
    task = _run(root, workspace, runner, door, caps=caps)
    assert task.order is None and door.requests == []  # invalid twice: the runtime asks, nothing was ordered
    retry = runner.calls[1][1]
    assert "a charter names no ceiling (max_usd): the config sets the ceilings of an order" in retry
    for ceiling in ("max_agents", "max_minutes", "concurrency", "limits"):
        _, errors = director.decode_move(json.dumps({"connect": {"to": "factory", "order": {**CHARTER, ceiling: 1}},
                                                     "state": {"standing": "s.", "open": []}}), Task(id="t"),
                                         connectors.found())
        assert any("names no ceiling" in e for e in errors), ceiling


def test_the_submitted_limits_are_the_config_s(env: tuple[Root, Path]):
    root, workspace = env
    root.config_file.write_text(json.dumps({"connectors": {"factory": {"max_usd": 12.5, "max_agents": 7,
                                                                       "max_minutes": 33}}}))
    caps = dry.load_caps(root)
    door = _door(_batch("submit", SHIPPED, state="shipped"))
    task = _approved(root, workspace, ScriptedRunner([ORDER_MOVE, REST], []), door, caps=caps)
    (sent,) = door.submitted
    assert sent["limits"] == {"max_usd": 12.5, "max_agents": 7, "max_minutes": 33} == task.order.limits
    assert sent["repo"] == {"upload": "u1-workspace.bundle", "ref": "HEAD"}
    assert sent["charter"]["returns"] == "report" and task.order.nonce in sent["charter"]["notes"]
    assert door.uploads[0].startswith(b"# v2 git bundle")  # the upload is the workspace as one git bundle


def test_only_the_operator_s_yes_to_order_stopped_extends_and_no_cancels(env: tuple[Root, Path]):
    root, workspace = env
    stopped = {"type": "stopped", "reason": "the dollar ceiling: $100.00", "hint": "extend"}
    door = _door(_batch("submit", stopped, state="stopped"), _batch("extend", SHIPPED, state="shipped"))
    runner = ScriptedRunner([ORDER_MOVE, REST], [])
    task = _approved(root, workspace, runner, door)
    (asked,) = state.open_questions(task)
    assert (asked.asker, asked.reason, task.terminal) == ("runtime", "order_stopped", "interrupted")
    assert not any(r[0] == "extend" for r in door.requests)
    with pytest.raises(console.Refused, match="`yes` extends it once more"):
        beat.offline_op(root, Caps(), "answer", {"id": asked.id, "text": "extend by 500"})
    beat.offline_op(root, Caps(), "answer", {"id": asked.id, "text": "yes"})
    task = _resume(root, runner, door)
    assert [r for r in door.requests if r[0] == "extend"] == [("extend", ORDER_ID, 100.0, 150, 480)]
    assert task.order.stage == "done" and "extended" in _stages(root, task)


def test_an_order_stopped_question_says_that_the_spend_is_not_known_and_never_zero_dollars(env: tuple[Root, Path]):
    """A stopped order whose status carries no spend: the question that asks for an extension says that the spend is
    not known. It never says $0.00, which reads as a real figure."""
    root, workspace = env
    door = _door(_batch("submit", {"type": "stopped", "reason": "minutes"}, state="stopped", spend=None))
    task = _approved(root, workspace, ScriptedRunner([ORDER_MOVE, REST], []), door)
    (asked,) = state.open_questions(task)
    assert asked.reason == "order_stopped"
    assert "Its spend is not known." in asked.text and "$0.00" not in asked.text


def test_a_report_order_that_ships_with_no_report_ends_failed_and_never_reads_as_shipped(env: tuple[Root, Path]):
    """The service ships an order and gives no report: no `report.md` in its files and no text in its result. The
    order ends `failed` with that reason. It never ends `shipped` with nothing behind the word."""
    root, workspace = env
    door = _door(_batch("submit", {"type": "shipped", "files": []}, state="shipped"), files={})
    task = _approved(root, workspace, ScriptedRunner([ORDER_MOVE, REST], []), door)
    assert (task.order.stage, task.order.end) == ("ended", "failed")
    assert task.order.reason == "the factory connector returned no document"
    assert task.moves[0].outcome == f"{ORDER_ID}: failed: the factory connector returned no document"
    assert not task.moves[0].branch and task.moves[0].paths == []
    (ended,) = [e for e in _log(root, task) if e["event"] == "order" and e["stage"] == "ended"]
    assert (ended["end"], ended["reason"]) == ("failed", "the factory connector returned no document")


def test_a_no_to_order_stopped_cancels_the_order(env: tuple[Root, Path]):
    root, workspace = env
    door = _door(_batch("submit", {"type": "stopped", "reason": "minutes"}, state="stopped"))
    runner = ScriptedRunner([ORDER_MOVE, REST], [])
    task = _approved(root, workspace, runner, door)
    beat.offline_op(root, Caps(), "answer", {"id": state.open_questions(task)[0].id, "text": "no"})
    task = _resume(root, runner, door)
    assert [r[0] for r in door.requests if r[0] in ("cancel", "extend")] == ["cancel"]
    assert (task.order.stage, task.order.end) == ("ended", "cancelled")


def test_the_factory_s_spend_is_booked_as_connectors_usd_and_never_counted(env: tuple[Root, Path]):
    root, workspace = env
    door = _door(_batch("submit", SHIPPED, state="shipped", spend={"cost_usd": 30.0, "agents": 9, "minutes": 40}))
    task = _approved(root, workspace, ScriptedRunner([ORDER_MOVE, REST], []), door)
    ceilings = console.ceilings(task, Caps())
    assert task.connectors_usd == ceilings["connectors_usd"] == 30.0
    assert ceilings["counted_usd"] == pytest.approx(task.cost_usd - 30.0 - ceilings["describer_usd"])
    assert ceilings["counted_usd"] < Caps().max_usd  # $30 of factory spend is over nothing the allowance counts


# --- decode: the legal moves ---


STATE = {"standing": "s.", "open": []}


def _decode(obj: dict, task: Task) -> tuple[director.MoveReply | None, list[str]]:
    return director.decode_move(json.dumps({**obj, "state": STATE}), task, connectors.found())


def test_while_an_order_is_open_only_reply_cancel_ask_and_rest_are_legal():
    task = Task(id="t", order=Order(move="m1", stage="submitted", id=ORDER_ID, connector="factory",
                                    questions=[OrderQuestion("q1", "which?")]))
    for obj in ({"explore": "try"}, {"ideas": []}, {"task": []}, {"connect": {"to": "factory", "order": CHARTER}}):
        reply, errors = _decode(obj, task)
        assert reply is None and any("an order is open (m1)" in e for e in errors), obj
    for obj in ({"rest": True}, {"ask": "which?"}, {"connect": {"to": "factory", "cancel": True}},
                {"reply": {"question": "q1", "answer": "a", "why": "w"}}):
        reply, errors = _decode(obj, task)
        assert errors == [], (obj, errors)
    replied = _decode({"reply": {"question": "q1", "answer": "a", "why": "w"}}, task)[0]
    assert (replied.order_question, replied.fire) == ("q1", ["connectors"])
    assert _decode({"connect": {"to": "factory", "cancel": True}}, task)[0].fire == ["connectors"]
    _, errors = _decode({"reply": {"question": "q9", "answer": "a", "why": "w"}}, task)
    assert "reply names 'q9', which is no question of the open order" in errors
    _, errors = _decode({"reply": {"question": "q1", "answer": "a", "why": "two\nlines"}}, task)
    assert any("reply.why must be one sentence" in e for e in errors)


def test_an_order_needs_no_other_work_beside_it_and_a_cancel_needs_an_open_order():
    from protean.state import Predicate, Unit
    busy = Task(id="t", units=[Unit("u-1", "i", [Predicate("file_exists", {"path": "a"})])])
    _, errors = _decode({"connect": {"to": "factory", "order": CHARTER}}, busy)
    assert any("no other work beside it" in e for e in errors)
    _, errors = _decode({"connect": {"to": "factory", "cancel": True}}, Task(id="t"))
    assert "connect cancel names no open order" in errors


# --- check 7: recovery ---


class KilledAfterSubmit(ScriptedDoor):
    """The door takes the order, and the brain is killed before it reads the reply."""

    def submit(self, charter, repo, limits):
        super().submit(charter, repo, limits)
        raise KeyboardInterrupt


def test_a_kill_between_the_submit_and_its_save_opens_no_second_order_on_resume(env: tuple[Root, Path]):
    root, workspace = env
    script = {"order": ORDER_ID, "batches": [_batch("submit", SHIPPED, state="shipped")],
              "files": {"report.md": REPORT}}
    door = KilledAfterSubmit(script)
    runner = ScriptedRunner([ORDER_MOVE, REST], [])
    _run(root, workspace, runner, door)
    beat.offline_op(root, Caps(), "approve", {})
    with pytest.raises(KeyboardInterrupt):
        _resume(root, runner, door)
    saved = state.current(root)
    assert (saved.order.stage, saved.order.id, len(door.submitted)) == ("pending", None, 1) and saved.order.nonce
    door.__class__ = ScriptedDoor  # the door again, as the resume meets it
    task = _resume(root, runner, door)
    assert len(door.submitted) == 1 and task.order.id == ORDER_ID and task.order.stage == "done"
    (submitted,) = [e for e in _log(root, task) if e["event"] == "order" and e["stage"] == "submitted"]
    assert submitted["adopted"] is True


def test_a_submit_that_timed_out_adopts_the_order_it_opened(env: tuple[Root, Path]):
    class TimedOut(ScriptedDoor):
        def submit(self, charter, repo, limits):
            super().submit(charter, repo, limits)
            raise factory.FactoryError("the door did not answer in 30 seconds")

    root, workspace = env
    door = TimedOut({"order": ORDER_ID, "batches": [_batch("submit", SHIPPED, state="shipped")],
                     "files": {"report.md": REPORT}})
    task = _approved(root, workspace, ScriptedRunner([ORDER_MOVE, REST], []), door)
    assert len(door.submitted) == 1 and task.order.id == ORDER_ID and task.order.stage == "done"


class KilledAtTheFirstAck(ScriptedDoor):
    """The record that holds the events is saved, and the brain is killed before its ack reaches the door."""

    killed = False

    def ack(self, order_id, seq):
        if not self.killed:
            self.killed = True
            raise KeyboardInterrupt
        return super().ack(order_id, seq)


def test_a_resume_with_an_open_order_reads_each_held_event_one_time(env: tuple[Root, Path]):
    root, workspace = env
    door = KilledAtTheFirstAck({"order": ORDER_ID, "files": {"report.md": REPORT}, "batches": [
        _batch("submit", {"type": "step", "state": "survey"}, {"type": "alarm", "alarm": "usage_limit"}),
        _batch("ack", SHIPPED, state="shipped")]})
    runner = ScriptedRunner([ORDER_MOVE, REST], [])
    _run(root, workspace, runner, door)
    beat.offline_op(root, Caps(), "approve", {})
    with pytest.raises(KeyboardInterrupt):
        _resume(root, runner, door)
    assert state.current(root).order.seq == 2 and door.cursor == 0  # saved, not acked
    task = _resume(root, runner, door)
    assert _stages(root, task).count("step") == 1 and _stages(root, task).count("alarm") == 1
    assert task.order.stage == "done"


def _parked_on_an_ask(root: Root, workspace: Path, door: ScriptedDoor) -> Task:
    """An order in flight, and the thinker asked the operator: the session parks on the question."""
    runner = ScriptedRunner([ORDER_MOVE, _reply({"ask": "Should the factory also read the tests?"})], [])
    task = _approved(root, workspace, runner, door)
    assert task.terminal == "interrupted" and connectors.in_flight(task)
    return task


def test_close_cancels_the_order_in_flight(env: tuple[Root, Path]):
    root, workspace = env
    door = _door(_batch("submit", _question("q1")))
    _parked_on_an_ask(root, workspace, door)
    beat.offline_op(root, Caps(), "close", {}, connect=lambda _root, _name, _driver: door)
    task = state.current(root)
    assert ("cancel", ORDER_ID) in door.requests and (task.order.stage, task.order.end) == ("ended", "cancelled")
    assert task.stop_reason == "closed"


def test_a_close_cancels_a_pending_order_that_never_reached_the_door_with_no_request(root: Root):
    root.path.mkdir(parents=True)
    task = Task(id="task-20261117T130000", thought="t", order=Order(move="m1", stage="pending", nonce="n1",
                                                                    connector="factory"))
    state.save(root, task)
    console.apply(task, Caps(), "close", {}, False)
    state.save(root, task)
    door = _door()
    assert connectors.close(root, task.id, {"factory": door}) == "order m1: cancelled before the submit"
    assert door.requests == [("orders",)] and load(root, task.id).order.end == "cancelled"


# --- check 11: a root with no factory (the connectors SPEC's check 4: no connector on) ---


def test_a_root_with_no_factory_behaves_as_before(tmp_path: Path, root: Root):
    root.path.mkdir(parents=True)
    root.thinker_prompt.write_text("p\n")
    task = Task(id="t", workspace=str(make_workspace(tmp_path / "ws")))
    runner = ScriptedRunner([ORDER_MOVE, ORDER_MOVE], [])
    beat.run_tick(task, Caps(), root, runner)
    message = json.loads(runner.calls[0][1])
    assert "connectors" not in message and "order" not in message and task.order is None
    retry = runner.calls[1][1]
    assert "drop 'connect'" in retry
    assert "exactly one move of ideas, explore, task, ask, rest, reply; it carried none" in retry
    snap = console.snapshot(task, Caps(), False, connectors=console.shells(root))
    assert "connectors" not in snap["capabilities"] and snap["connectors"] == []
    assert not connectors.on(root) and grade.read_deny(root.console_file("t")).count("deny file-read*") == 4
    assert runner.calls[0][0].count("--add-dir") == 1  # the workspace only: no connector's folder


def test_a_root_that_names_a_factory_carries_it_in_the_message_and_the_capability(env: tuple[Root, Path]):
    root, workspace = env
    task = Task(id="t", workspace=str(workspace))
    runner = ScriptedRunner([REST], [])
    beat.run_tick(task, Caps(), root, runner)
    message = json.loads(runner.calls[0][1])
    shell = connectors.load("factory")
    assert message["connectors"] == [{"name": "factory", "does": shell.does,
                                      "instructions": str(shell.instructions.resolve())}]
    assert message["order"] is None
    assert connectors.limits(Caps(), "factory") == {"max_usd": 100.0, "max_agents": 150, "max_minutes": 480}
    assert "connectors" in console.snapshot(task, Caps(), False, connectors=console.shells(root))["capabilities"]
    argv = runner.calls[0][0]
    assert argv[argv.index(str(shell.instructions.resolve().parent)) - 1] == "--add-dir"


def test_a_bad_factory_entry_in_the_profile_is_refused_by_name(root: Root):
    from protean.operator import load_operator
    root.path.mkdir(parents=True)
    for entry, problem in (({"url": "ftp://x", "token_file": "/t"}, "factory.url"),
                           ({"url": "http://x", "token_file": "rel"}, "factory.token_file"),
                           ({"url": "http://x"}, "factory must be")):
        (root.path / "operator.json").write_text(json.dumps({"connectors": {"factory": entry}}))
        with pytest.raises(ValueError, match=problem):
            load_operator(root)


# --- check 7 (token): the three sandboxes ---


@pytest.mark.skipif(shutil.which("sandbox-exec") is None, reason="sandbox-exec is absent on this host")
def test_under_the_real_profiles_the_token_file_of_the_door_cannot_be_read(root: Root, tmp_path: Path):
    """The worker's, a check command's and the reader's profiles, with a sibling file as the positive control, and the
    token file reached through a link too."""
    root.path.mkdir(parents=True)
    token_file = name_a_factory(root, "the-door-secret")
    task_id = "task-20261117T140000"
    root.state_dir(task_id).mkdir(parents=True)
    plain = root.path / "plain.txt"
    plain.write_text("plain\n")
    clone, workspace = tmp_path / "clone", tmp_path / "ws"
    clone.mkdir()
    workspace.mkdir()
    (clone / "link").symlink_to(token_file)
    sandbox = shutil.which("sandbox-exec")
    clause = grade.read_deny(root.console_file(task_id))
    assert grade.quoted(os.path.realpath(token_file)) in clause
    for profile in (grade._sandbox_profile(clone, root.console_file(task_id)),
                    worker.sandbox_profile(clone, root.console_file(task_id)),
                    reader.sandbox_profile(clone, workspace, root.console_file(task_id))):
        for secret in (token_file, clone / "link"):
            done = subprocess.run([sandbox, "-p", profile, "/bin/cat", str(secret)], capture_output=True, text=True)
            assert done.returncode != 0 and "secret" not in done.stdout, (secret, done.stdout, done.stderr)
        done = subprocess.run([sandbox, "-p", profile, "/bin/cat", str(plain)], capture_output=True, text=True)
        assert done.returncode == 0 and done.stdout == "plain\n", done.stderr


# --- the registry ---


def test_a_connectors_firing_with_a_unit_brings_the_grader_and_the_gate_and_a_report_order_brings_nothing():
    """The edge a fix order's return takes later: the connectors node brings the grader and the gate, as a worker unit
    does; a report order's exchange is graded by nothing."""
    assert graph.brought("connectors", None) == ()
    assert graph.order(["connectors", *graph.brought("connectors", "u-1")]) == ["connectors", "grader", "gate"]
    assert graph.walk("connectors on an order") == ["open", "schedule", "connectors", "close"]
    assert graph.node("connectors").fired_by == graph.THINKER and graph.node("connectors").seats == ()


# --- `protean dry factory --serve`: the fixture brain a console develops against ---


def test_the_served_factory_scenario_waits_for_resume_and_approve_and_ships(monkeypatch: pytest.MonkeyPatch):
    import threading
    import time

    from protean.dry import REPO

    lines: list[str] = []
    done: list[Task] = []
    run = threading.Thread(target=lambda: done.append(dry.dry("factory", Root(REPO / "brain" / "protean"),
                                                              echo=lines.append, serve=True, delay=0.0,
                                                              unattended=0.2)), daemon=True)
    run.start()

    def wait(get):
        deadline = time.monotonic() + 15.0
        while time.monotonic() < deadline:
            try:
                found = get()
            except (OSError, ValueError, KeyError, StopIteration):
                found = None
            if found:
                return found
            time.sleep(0.02)
        raise AssertionError(f"timed out; last lines: {lines[-3:]}")

    root = Root(Path(wait(lambda: next(l for l in lines if "served on " in l)).split("served on ", 1)[1]))
    task_id = wait(lambda: state.current(root)).id
    info = wait(lambda: json.loads(root.console_file(task_id).read_text()))

    def call(method: str, path: str) -> tuple[int, dict]:
        conn = http.client.HTTPConnection("127.0.0.1", info["port"], timeout=10)
        try:
            conn.request(method, path, body=b"{}" if method == "POST" else None,
                         headers={"Authorization": f"Bearer {info['token']}"})
            reply = conn.getresponse()
            return reply.status, json.loads(reply.read() or b"{}")
        finally:
            conn.close()

    assert call("POST", "/resume")[0] == 200
    held = wait(lambda: (snap := call("GET", "/snapshot")[1])["held"] and snap)
    assert held["held"]["kind"] == ORDER and "connectors" in held["capabilities"] and held["order"] is None
    assert held["held"]["connector"] == "factory" and held["held"]["rows"][0]["label"] == "Goal"
    assert call("POST", "/approve")[0] == 200
    run.join(30)
    assert not run.is_alive() and done[0].order.stage == "done"
    assert any(line.startswith("tick 5: order ") and "report on order/" in line for line in lines)
