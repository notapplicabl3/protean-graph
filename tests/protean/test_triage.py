"""Triage, the worker's question exit and the thinker's reply (beat SPEC decisions 9–11, checks 3b and 3c).

Triage is the first step of `schedule`: fixed rules with no model call that call the thinker before the next queued
work. One test per trigger, each against the same record without it; a failed attempt with attempts left is no
trigger; a record from before `seen` has no since-trigger; the trigger set is data. The worker's question exit spends
no attempt, grades nothing, keeps the branch and opens the question on the unit for the thinker, never for the
operator; the thinker's `reply` fires the worker on that unit, and the next attempt carries the answer. A third
question counts as a failed attempt.
"""

from __future__ import annotations

import itertools
import json
import subprocess
from pathlib import Path

import pytest

from protean import beat, dry, state
from protean.dry import GIT_ID, ScriptedRunner, make_workspace, scenario_runner
from protean.graph import console, graph, questions, worker
from protean.graph.budget import Caps
from protean.state import (
    DIRECTOR,
    HOLD,
    RETRY,
    Asked,
    Firing,
    Held,
    Move,
    Predicate,
    Root,
    Seen,
    Task,
    Unit,
    load,
    open_questions,
    save,
    set_current,
)

STANDINGS = itertools.count(1)
TASK_ID = "task-20261115T120000"


def _unit(uid: str, **fields: object) -> Unit:
    return Unit(uid, f"write {uid}.txt", [Predicate("file_exists", {"path": f"{uid}.txt"})], **fields)


def _plan(*uids: str) -> list[dict]:
    return [{"id": uid, "intent": f"write {uid}.txt", "predicates": [{"kind": "file_exists",
                                                                      "args": {"path": f"{uid}.txt"}}]} for uid in uids]


def _pass(uid: str) -> dict:
    return {"write": {f"{uid}.txt": "x\n"}, "commit": True, "exit_code": 0, "result": f"wrote {uid}.txt",
            "total_cost_usd": 0.5}


FAIL = {"write": {"wrong.txt": "x\n"}, "commit": True, "exit_code": 1, "result": "could not", "total_cost_usd": 0.5}


def _ask(question: str, write: dict | None = None) -> dict:
    """A worker that commits what it has and ends on the question exit (no `exit_code` line)."""
    return {"write": write or {"draft.txt": "d\n"}, "commit": True, "result": f"Stuck.\nquestion: {question}",
            "total_cost_usd": 0.3}


def _reply(obj: dict, cost: float = 0.1) -> dict:
    """A thinker reply; a move without `state` gets one whose standing no earlier reply had."""
    if "state" not in obj:
        obj = {**obj, "state": {"standing": f"Standing {next(STANDINGS)}.", "open": []}}
    return {"type": "result", "is_error": False, "session_id": "s-1", "total_cost_usd": cost, "result": json.dumps(obj)}


@pytest.fixture
def env(tmp_path: Path, root: Root) -> tuple[Root, Path]:
    root.path.mkdir(parents=True)
    root.thinker_prompt.write_text("m\n")
    root.editor_prompt.write_text("e\n")
    return root, make_workspace(tmp_path / "ws")


def _task(root: Root, workspace: Path, **fields: object) -> Task:
    task = Task(id=TASK_ID, thought="t", workspace=str(workspace), **fields)
    save(root, task)
    set_current(root, task.id)
    return task


def _calls(task: Task) -> list[tuple[str, str | None, int]]:
    """Every model call but the describer's, as (seat, unit, attempt)."""
    return [(c.seat, c.unit, c.attempt) for c in task.calls if c.seat != "describer"]


def _events(root: Root, name: str) -> list[dict]:
    return [{k: v for k, v in e.items() if k != "ts"} for e in state.read_log(root, TASK_ID) if e["event"] == name]


THINKER_BEAT = ["open", "schedule", "thinker", "close"]


# --- one test per trigger ---


def _fails_for_good_while_two_wait(root: Root, workspace: Path) -> Task:
    """The thinker plans three independent units; u-1 fails both attempts; then five beats in all, the thinker's
    second move an explore, so a worker can run after it."""
    runner = ScriptedRunner([_reply({"task": _plan("u-1", "u-2", "u-3")}), _reply({"explore": "why u-1 failed"})],
                            [FAIL, FAIL, _pass("u-2"), _pass("u-3")])
    task = _task(root, workspace)
    for _ in range(5):
        beat.run_tick(task, Caps(), root, runner)
    return task


def test_a_unit_that_fails_for_good_while_two_independent_units_wait_calls_the_thinker_not_the_next_unit(
    env: tuple[Root, Path]
):
    """Check 3c. A failed attempt with attempts left is no trigger: the beat retries it. Once the thinker was called,
    the trigger is spent, and the next queued unit runs."""
    task = _fails_for_good_while_two_wait(*env)
    assert _calls(task) == [("director", None, 1), ("worker", "u-1", 1), ("worker", "u-1", 2), ("director", None, 1),
                            ("worker", "u-2", 1)]
    assert [(u.id, u.status) for u in task.units] == [("u-1", "failed"), ("u-2", "passed"), ("u-3", "pending")]
    fired = _events(env[0], "fired")
    assert [e["triggers"] for e in fired] == [[], [], [], ["failed u-1"], []]
    assert fired[3]["walked"] == THINKER_BEAT and task.seen.units == ["u-1"]


def test_without_the_failed_trigger_the_next_unit_runs_first_as_before_the_beat(
    env: tuple[Root, Path], monkeypatch: pytest.MonkeyPatch
):
    """The trigger set is data in the registry (decision 9): drop one name, and what runs changes."""
    monkeypatch.setattr(graph, "TRIGGERS", tuple(name for name in graph.TRIGGERS if name != "failed"))
    task = _fails_for_good_while_two_wait(*env)
    assert _calls(task) == [("director", None, 1), ("worker", "u-1", 1), ("worker", "u-1", 2), ("worker", "u-2", 1),
                            ("worker", "u-3", 1)]
    assert [e["triggers"] for e in _events(env[0], "fired")] == [[], [], [], [], []]


def _one_beat(root: Root, task: Task, worker_replies: list[dict] | None = None) -> tuple[Task, ScriptedRunner]:
    runner = ScriptedRunner([_reply({"rest": True})], worker_replies or [_pass("u-3")])
    beat.run_tick(task, Caps(), root, runner)
    return task, runner


def test_a_unit_that_became_blocked_since_the_thinker_s_last_call_calls_it(env: tuple[Root, Path]):
    root, workspace = env
    units = [_unit("u-1", status="failed", attempts=2), _unit("u-2", needs=["u-1"]), _unit("u-3")]
    task, _ = _one_beat(root, _task(root, workspace, units=units, seen=Seen(units=["u-1"])))
    assert (_calls(task), task.fired.triggers, task.units[1].status) == ([("director", None, 1)], ["blocked u-2"],
                                                                        "blocked")
    seen = _task(root, workspace, units=[_unit("u-1", status="failed", attempts=2),
                                         _unit("u-2", status="blocked", needs=["u-1"]), _unit("u-3")],
                 seen=Seen(units=["u-1", "u-2"]))
    task, _ = _one_beat(root, seen)  # both were shown: the next unit runs
    assert (_calls(task), task.fired.triggers) == ([("worker", "u-3", 1)], [])


@pytest.mark.parametrize("outcome, triggers", [
    ("landed", True), ("not fetched: no change on the branch", True), ("lost: the brain stopped during its call", True),
    ("interrupted", True), ("pending", False), ("returned", False),
])
def test_an_explore_that_ended_since_the_thinker_s_last_call_calls_it(env: tuple[Root, Path], outcome: str,
                                                                      triggers: bool):
    """Landed, or ended without a report; a queued or a returned explore has not ended. The unit waits either way, and
    a queued explore waits behind it."""
    root, workspace = env
    moves = [Move("m1", "explore", "try it", 0.4, outcome, branch="explore/t/1")]
    task, _ = _one_beat(root, _task(root, workspace, units=[_unit("u-3")], moves=moves, seen=Seen()))
    if triggers:
        assert (_calls(task), task.fired.triggers) == ([("director", None, 1)], ["explore m1"])
    else:
        assert (_calls(task), task.fired.triggers) == ([("worker", "u-3", 1)], [])


def test_the_operator_s_think_since_the_thinker_s_last_call_calls_it_before_the_queued_unit(env: tuple[Root, Path]):
    root, workspace = env
    task, _ = _one_beat(root, _task(root, workspace, units=[_unit("u-3")], seen=Seen()))
    assert (_calls(task), task.fired.triggers) == ([("worker", "u-3", 1)], [])  # no think: the unit runs
    task = _task(root, workspace, units=[_unit("u-3")], seen=Seen())
    console.apply(task, Caps(), "think", {"text": "do u-3 smaller"}, False)
    task, runner = _one_beat(root, task)
    assert (_calls(task), task.fired.triggers, task.seen.thoughts) == ([("director", None, 1)], ["thought 1"], 1)
    assert json.loads(runner.calls[0][1])["thoughts"] == ["do u-3 smaller"]


def test_the_operator_s_answer_to_the_thinker_s_question_calls_it_before_the_queued_unit(env: tuple[Root, Path]):
    root, workspace = env
    task = _task(root, workspace, units=[_unit("u-3")], seen=Seen())
    questions.ask(root, task, DIRECTOR, "question", "which file?")
    console.apply(task, Caps(), "answer", {"id": "q1", "text": "u-3.txt"}, False)
    beat._settle(task, Caps(), root, lambda _: None)
    task, runner = _one_beat(root, task)
    assert (_calls(task), task.fired.triggers, task.seen.answer) == ([("director", None, 1)], ["answer q1"], "q1")
    assert json.loads(runner.calls[0][1])["answer"]["answer"] == "u-3.txt"
    task.awaiting_thought = False  # past the rest's wait: the answer was shown, so it is no trigger again
    task, _ = _one_beat(root, task)
    assert (_calls(task)[-1], task.fired.triggers) == (("worker", "u-3", 1), [])


def test_a_record_from_before_seen_has_no_trigger_that_counts_since_the_thinker_s_last_call(env: tuple[Root, Path]):
    """An old record behaves as before until its next thinker call: the queued unit runs."""
    root, workspace = env
    units = [_unit("u-1", status="failed", attempts=2), _unit("u-3")]
    moves = [Move("m1", "explore", "try it", 0.4, "landed", branch="explore/t/1")]
    task = _task(root, workspace, units=units, moves=moves)
    console.apply(task, Caps(), "think", {"text": "more"}, False)
    raw = json.loads(root.task_file(task.id).read_text())
    assert "seen" in raw and raw["seen"] is None
    del raw["seen"]
    old = state.from_json(json.dumps(raw))
    assert old.seen is None
    task, _ = _one_beat(root, old)
    assert (_calls(task), task.fired.triggers) == ([("worker", "u-3", 1)], [])


# --- the worker's question exit and the thinker's reply ---


def test_a_question_exit_spends_no_attempt_grades_nothing_and_opens_the_question_for_the_thinker_only(
    env: tuple[Root, Path]
):
    root, workspace = env
    task = _task(root, workspace, units=[_unit("u-1"), _unit("u-2")])
    answer = "Write it at the root."
    runner = ScriptedRunner([_reply({"reply": {"unit": "u-1", "answer": answer}})],
                            [_ask("Where does u-1.txt go?"), _pass("u-1"), _pass("u-2")])
    lines: list[str] = []
    beat.run_tick(task, Caps(), root, runner, echo=lines.append)
    u1 = task.units[0]
    assert (u1.status, u1.attempts, u1.asked) == ("pending", 0, [Asked("Where does u-1.txt go?", 1)])
    assert (task.fired.walked, _events(root, "verdict"), open_questions(task)) == (
        ["open", "schedule", "worker", "close"], [], [])  # no grader, no gate; no question for the operator
    (asked,) = _events(root, "worker_question")
    assert (asked["unit"], asked["attempt"], asked["question"], asked["branch"]) == (
        "u-1", 1, "Where does u-1.txt go?", f"unit/{TASK_ID}/u-1")
    assert asked["commit"] and lines == ["tick 1: u-1 attempt 1: a question for the thinker, no attempt spent ($0.30)"]
    saved = load(root, TASK_ID)
    assert saved.units[0].attempts == 0 and saved.units[0].asked == u1.asked
    assert console.snapshot(saved, Caps(), live=False)["units"][0]["question"] == "Where does u-1.txt go?"
    assert console.snapshot(saved, Caps(), live=False)["units"][1]["question"] is None

    beat.run_tick(task, Caps(), root, runner)  # the next beat: the thinker, before u-2
    assert (_calls(task)[-1], task.fired.triggers) == (("director", None, 1), ["question u-1"])
    shown = json.loads(runner.calls[1][1])["units"]
    assert shown[0]["question"] == "Where does u-1.txt go?" and "question" not in shown[1]
    assert (task.moves[-1].kind, task.moves[-1].unit, task.moves[-1].answer, task.moves[-1].outcome) == (
        "reply", "u-1", answer, "replied")
    assert u1.asked == [Asked("Where does u-1.txt go?", 1, answer, "m1")]
    (replied,) = _events(root, "reply")
    assert (replied["move"], replied["unit"], replied["answer"]) == ("m1", "u-1", answer)
    snap = console.snapshot(task, Caps(), live=False)
    assert snap["units"][0]["question"] is None
    assert (snap["moves"][-1]["kind"], snap["moves"][-1]["unit"], snap["moves"][-1]["answer"]) == ("reply", "u-1", answer)

    beat.run_tick(task, Caps(), root, runner)  # the reply fires the worker on u-1: its attempt 1 again
    assert _calls(task)[-1] == ("worker", "u-1", 1) and task.fired.fire == [Firing("worker", move="m1", unit="u-1")]
    message = runner.calls[2][1]
    assert json.dumps("Where does u-1.txt go?") in message and json.dumps(answer) in message
    assert (u1.status, u1.attempts) == ("passed", 1)
    beat.run_tick(task, Caps(), root, runner)
    assert _calls(task)[-1] == ("worker", "u-2", 1) and "questions and answers" not in runner.calls[3][1]


def test_the_next_attempt_starts_on_the_branch_the_question_kept(env: tuple[Root, Path]):
    """The asking attempt committed `draft.txt`; the next attempt adds `u-1.txt` only, and both are on the candidate."""
    root, workspace = env
    unit = Unit("u-1", "write both", [Predicate("file_exists", {"path": "draft.txt"}),
                                      Predicate("file_exists", {"path": "u-1.txt"})])
    task = _task(root, workspace, units=[unit])
    runner = ScriptedRunner([_reply({"reply": {"unit": "u-1", "answer": "go on"}})], [_ask("ok?"), _pass("u-1")])
    for _ in range(3):
        beat.run_tick(task, Caps(), root, runner)
    assert (unit.status, unit.attempts) == ("passed", 1)
    (verdict,) = _events(root, "verdict")
    assert sorted(verdict["changed"]) == ["draft.txt", "u-1.txt"]


def test_a_kept_branch_that_no_longer_extends_the_accepted_tip_is_not_kept(env: tuple[Root, Path]):
    _root, workspace = env
    git = ["git", *GIT_ID]
    base = subprocess.run(["git", "rev-parse", "HEAD"], cwd=workspace, capture_output=True, text=True).stdout.strip()
    subprocess.run([*git, "commit", "-q", "--allow-empty", "-m", "ahead"], cwd=workspace, check=True)
    ahead = subprocess.run(["git", "rev-parse", "HEAD"], cwd=workspace, capture_output=True, text=True).stdout.strip()
    subprocess.run([*git, "branch", "unit/t/u-1", ahead], cwd=workspace, check=True)
    task = Task(id="t", workspace=str(workspace))
    assert worker.kept_start(task, "unit/t/u-1", base) == ahead  # it extends the tip: kept
    subprocess.run([*git, "checkout", "-q", "--orphan", "other"], cwd=workspace, check=True)
    subprocess.run([*git, "commit", "-q", "--allow-empty", "-m", "elsewhere"], cwd=workspace, check=True)
    elsewhere = subprocess.run(["git", "rev-parse", "HEAD"], cwd=workspace, capture_output=True, text=True).stdout.strip()
    assert worker.kept_start(task, "unit/t/u-1", elsewhere) == elsewhere  # it does not: the tip
    assert worker.kept_start(task, "unit/t/u-9", base) == base  # no such branch: the tip


def test_a_third_question_on_one_unit_counts_as_a_failed_attempt(env: tuple[Root, Path]):
    root, workspace = env
    unit = _unit("u-1")
    task = _task(root, workspace, units=[unit])
    runner = ScriptedRunner([_reply({"reply": {"unit": "u-1", "answer": "a1"}}),
                             _reply({"reply": {"unit": "u-1", "answer": "a2"}})],
                            [_ask("q1"), _ask("q2"), _ask("q3"), _pass("u-1")])
    for _ in range(6):
        beat.run_tick(task, Caps(), root, runner)
    assert _calls(task) == [("worker", "u-1", 1), ("director", None, 1), ("worker", "u-1", 1), ("director", None, 1),
                            ("worker", "u-1", 1), ("worker", "u-1", 2)]
    assert [(a.text, a.reply) for a in unit.asked] == [("q1", "a1"), ("q2", "a2")]  # the third is no question
    first, second = _events(root, "verdict")
    assert (first["attempt"], first["passed"], first["status"], first["ungradeable_ids"]) == (1, False, "pending",
                                                                                              ["p1"])
    assert first["notes"]["p1"] == ("file_exists: the worker asked a question past the 2 a unit may ask, so the "
                                    "attempt counts as failed: q3")
    assert (second["attempt"], second["passed"], unit.status, unit.attempts) == (2, True, "passed", 2)
    assert [e["question"] for e in _events(root, "worker_question")] == ["q1", "q2"]


def test_with_one_attempt_allowed_a_third_question_fails_the_unit_and_triage_calls_the_thinker(env: tuple[Root, Path]):
    root, workspace = env
    unit = _unit("u-1", asked=[Asked("q1", 1, "a1", "m1"), Asked("q2", 1, "a2", "m2")])
    task = _task(root, workspace, units=[unit, _unit("u-2")], seen=Seen())
    runner = ScriptedRunner([_reply({"rest": True})], [_ask("q3")])
    beat.run_tick(task, Caps(max_attempts_per_unit=1), root, runner)
    beat.run_tick(task, Caps(max_attempts_per_unit=1), root, runner)
    assert (unit.status, unit.attempts, _calls(task)) == ("failed", 1, [("worker", "u-1", 1), ("director", None, 1)])
    assert task.fired.triggers == ["failed u-1"]


def test_the_dry_question_scenario_asks_replies_and_passes_with_no_model_call(tmp_path: Path, root: Root):
    """Check 3b on `protean dry question`: the question spends no attempt, the next beat calls the thinker before the
    other unit, its reply reaches the next attempt's input, and the unit passes. The shim on PATH fails any real
    call."""
    root.path.mkdir(parents=True)
    for prompt in (root.thinker_prompt, root.editor_prompt, root.reader_prompt):
        prompt.write_text("p\n")
    runner = scenario_runner("question")
    lines: list[str] = []
    task, _ = dry.run_scenario("question", root, make_workspace(tmp_path / "ws"), runner, lines.append)
    assert _calls(task) == [("director", None, 1), ("worker", "u-1", 1), ("director", None, 1), ("worker", "u-1", 1),
                            ("worker", "u-2", 1), ("director", None, 1)]
    assert [(u.id, u.status, u.attempts) for u in task.units] == [("u-1", "passed", 1), ("u-2", "passed", 1)]
    assert [(m.kind, m.outcome) for m in task.moves] == [("task", "u-1 passed, u-2 passed"), ("reply", "replied"),
                                                         ("rest", "rested")]
    fired = [e for e in state.read_log(root, task.id) if e["event"] == "fired"]
    assert [e["walked"] for e in fired] == [THINKER_BEAT, ["open", "schedule", "worker", "close"], THINKER_BEAT,
                                            ["open", "schedule", "worker", "grader", "gate", "close"],
                                            ["open", "schedule", "worker", "grader", "gate", "close"], THINKER_BEAT]
    assert [e["triggers"] for e in fired] == [[], [], ["question u-1"], [], [], []]
    workers = [stdin for argv, stdin, _, _ in runner.calls if ScriptedRunner.seat(argv) == "worker"]
    reply = task.moves[1].answer
    assert reply and json.dumps(reply) not in workers[0] and json.dumps(reply) in workers[1]
    assert lines[2:4] == ["tick 2: u-1 attempt 1: a question for the thinker, no attempt spent ($0.30)",
                          "tick 3: thinker m2 replied to u-1's question ($0.10)"]
    assert task.terminal == "interrupted" and task.awaiting_thought


# --- the question is a since-trigger: it calls the thinker once, and queued work runs while it waits ---


EXPLORED = {"write": {"notes.txt": "the port is 8080\n"}, "commit": True, "exit_code": 0, "result": "The port is 8080.",
            "total_cost_usd": 0.2}


def _asks_while_u2_waits(root: Root, workspace: Path) -> tuple[Task, ScriptedRunner]:
    """u-1's worker asks while u-2 waits; the thinker answers with an explore, not a reply, and replies only after the
    explore ended. Six beats."""
    thinker = [_reply({"explore": "find the port"}), _reply({"reply": {"unit": "u-1", "answer": "8080"}})]
    runner = ScriptedRunner(thinker, [_ask("Which port?"), _pass("u-2"), EXPLORED, _pass("u-1")])
    task = _task(root, workspace, units=[_unit("u-1"), _unit("u-2")], seen=Seen())
    for _ in range(6):
        beat.run_tick(task, Caps(), root, runner)
    return task, runner


def test_a_question_the_thinker_saw_and_did_not_reply_to_lets_the_queued_work_run(env: tuple[Root, Path]):
    """The question calls the thinker once. Its explore and u-2 then run while u-1's question waits, and the explore
    that ended calls it again, which replies."""
    task, _ = _asks_while_u2_waits(*env)
    assert _calls(task) == [("worker", "u-1", 1), ("director", None, 1), ("worker", "u-2", 1), ("worker", None, 1),
                            ("director", None, 1), ("worker", "u-1", 1)]
    assert [e["triggers"] for e in _events(env[0], "fired")] == [[], ["question u-1"], [], [], ["explore m1"], []]
    assert [(u.id, u.status, u.attempts) for u in task.units] == [("u-1", "passed", 1), ("u-2", "passed", 1)]


def test_an_attempt_after_a_reply_whose_branch_was_not_kept_is_told_so(env: tuple[Root, Path]):
    """u-2 integrated while u-1's question waited, so u-1's kept branch no longer extends the accepted tip: the next
    attempt starts at the tip, and its message says plainly that the earlier branch was not kept."""
    _, runner = _asks_while_u2_waits(*env)
    message = [stdin for argv, stdin, _, _ in runner.calls if ScriptedRunner.seat(argv) == "worker"][-1]
    assert json.dumps("Which port?") in message and json.dumps("8080") in message
    assert "The branch that the earlier attempt left was not kept." in message
    assert sorted(_events(env[0], "verdict")[-1]["changed"]) == ["u-1.txt"]  # draft.txt stayed on the old branch


def test_a_kept_branch_is_not_called_lost_in_the_attempt_s_message(env: tuple[Root, Path]):
    root, workspace = env
    task = _task(root, workspace, units=[_unit("u-1")])
    runner = ScriptedRunner([_reply({"reply": {"unit": "u-1", "answer": "go on"}})], [_ask("ok?"), _pass("u-1")])
    for _ in range(3):
        beat.run_tick(task, Caps(), root, runner)
    message = [stdin for argv, stdin, _, _ in runner.calls if ScriptedRunner.seat(argv) == "worker"][-1]
    assert json.dumps("go on") in message and "not kept" not in message


def test_a_second_question_on_the_same_attempt_is_a_new_question_for_triage(env: tuple[Root, Path]):
    """The question exit spends no attempt, so both questions name attempt 1; the second still calls the thinker
    before the waiting unit."""
    root, workspace = env
    runner = ScriptedRunner([_reply({"reply": {"unit": "u-1", "answer": "a1"}}),
                             _reply({"reply": {"unit": "u-1", "answer": "a2"}})], [_ask("q1"), _ask("q2")])
    task = _task(root, workspace, units=[_unit("u-1"), _unit("u-2")], seen=Seen())
    for _ in range(4):
        beat.run_tick(task, Caps(), root, runner)
    assert [(a.text, a.attempt) for a in task.units[0].asked] == [("q1", 1), ("q2", 1)]
    assert [e["triggers"] for e in _events(root, "fired")] == [[], ["question u-1"], [], ["question u-1"]]
    assert _calls(task)[-1] == ("director", None, 1)


# --- `seen` is what an acted thinker call was shown ---


INVALID = {"type": "result", "is_error": False, "session_id": "s-1", "total_cost_usd": 0.6, "result": "I think so."}


@pytest.mark.parametrize("replies, caps, kind", [
    ([_reply({"rest": True})], Caps(), "rest"),  # an accepted move
    ([_reply({"rest": True, "state": {"standing": "Same.", "open": []}})], Caps(), "no_progress"),
    ([{"stdout": "no receipt"}], Caps(), "unreceipted"),
    ([{"type": "result", "is_error": True, "subtype": "error_max_budget_usd", "session_id": "s-1",
       "total_cost_usd": 2.0, "result": ""}], Caps(), "ceiling"),  # the call reached its dollar cap
    ([INVALID, INVALID], Caps(), "invalid"),  # invalid twice
    ([INVALID], Caps(max_usd=1.0), "stopped"),  # invalid, and no room left for the retry
], ids=["accepted", "no_progress", "unreceipted", "ceiling", "invalid", "stopped"])
def test_seen_is_written_only_by_a_thinker_call_whose_reply_the_beat_acted_on(env: tuple[Root, Path], replies: list,
                                                                             caps: Caps, kind: str):
    """A call whose move was never acted on leaves `seen` as it was, so its trigger still holds on a later beat."""
    root, workspace = env
    units = [_unit("u-1", status="failed", attempts=2), _unit("u-3")]
    task = _task(root, workspace, units=units, seen=Seen(), standing="Same.")
    beat.run_tick(task, caps, root, ScriptedRunner(replies, []))
    assert (_calls(task)[0], task.fired.triggers) == (("director", None, 1), ["failed u-1"])
    assert _events(root, "director")[-1]["reply"] == kind
    assert task.seen == (Seen(units=["u-1"]) if kind in ("rest", "no_progress") else Seen())
    assert load(root, TASK_ID).seen == task.seen


# --- in `hold`, the attempt after a reply waits for approve like a retry ---


@pytest.mark.parametrize("attempts", [0, 1])
def test_in_hold_the_attempt_after_a_reply_waits_for_approve_whatever_its_number(env: tuple[Root, Path],
                                                                               attempts: int):
    """It is one more paid worker call: held as a retry (`Held` kind `retry`, the attempt it runs as), and `approve`
    releases it."""
    root, workspace = env
    unit = _unit("u-1", attempts=attempts, asked=[Asked("where?", attempts + 1, "at the root", "m1")])
    task = _task(root, workspace, units=[unit], mode=HOLD)
    runner = ScriptedRunner([], [_pass("u-1")])
    beat.run_tick(task, Caps(), root, runner)
    assert (_calls(task), task.held) == ([], Held(kind=RETRY, unit="u-1", attempt=attempts + 1,
                                                  directions=0))
    assert load(root, TASK_ID).held == task.held
    console.apply(task, Caps(), "approve", {}, False)
    beat.run_tick(task, Caps(), root, runner)
    assert (_calls(task), task.held, unit.status) == ([("worker", "u-1", attempts + 1)], None, "passed")
