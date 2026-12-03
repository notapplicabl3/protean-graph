"""Fix orders (the factory SPEC: D3, D5; check 4; the refused returns and the weakening check on a fix candidate).

A `connect` order to the factory with `returns: fix` carries predicates, as a unit does, and is one unit with one attempt. The unit
enters the session at the order's approve. The order starts from the accepted tip. At the return the brain downloads
the factory's `changes.bundle`, has git verify it, fetches the one branch that the result names into
`unit/<session>/<unit>`, and refuses a branch that does not descend from the order's base. The connectors node's firing
then brings the grader and the gate, as a worker's attempt does: only the grader passes the unit, and a pass moves
`task/<session>` by the checked fast-forward. Every test scripts the door (`dry.ScriptedDoor`, which builds the branch
on the uploaded workspace as the factory does); none opens a socket and none makes a model call (the shim on PATH
fails any).
"""

from __future__ import annotations

import itertools
import json
import re
import subprocess
from pathlib import Path

import pytest

from protean import beat, cli, dry, state
from protean.connectors.factory import connector as factory
from protean.connectors.factory.dry import ScriptedDoor, name_a_factory
from protean.dry import ScriptedRunner, make_workspace, scenario_runner, scenario_service
from protean.graph import connectors, console, director, grade, graph, worker
from protean.graph.budget import Caps
from protean.state import AUTO, HOLD, ORDER, Root, Task, Unit

STANDINGS = itertools.count(1)
ORDER_ID = "ord-fix-1"
BRANCH = f"factory/{ORDER_ID}"
CHECK = "PYTHONPATH=. python3 -B tests/test_calc.py"
PREDICATES = [{"kind": "file_contains", "args": {"path": "calc.py", "text": "def add"}},
              {"kind": "command", "args": {"cmd": CHECK}, "protected": ["tests"]}]
CHARTER = {"goal": "Add calc.py with add(a, b) and its test.", "done_test": "The check passes.", "returns": "fix",
           "unit": "u-1", "predicates": PREDICATES}
GOOD = {"calc.py": "def add(a, b):\n    return a + b\n", "tests/test_calc.py": "from calc import add\n\n"
                                                                             "assert add(2, 3) == 5\n"}
SHIPPED = {"type": "shipped", "files": ["changes.bundle", "report.md"], "branch": BRANCH}
REPORT = "# Report\n\nOne change: calc.py.\n"


@pytest.fixture(autouse=True)
def poll_at_once(monkeypatch: pytest.MonkeyPatch) -> None:
    """A wait reads the scripted inbox at once: the battery never sleeps on a real clock for the door."""
    monkeypatch.setattr(connectors, "POLL_SECONDS", 0.0)


def _reply(obj: dict, cost: float = 0.1) -> dict:
    if "state" not in obj:
        obj = {**obj, "state": {"standing": f"Standing {next(STANDINGS)}.", "open": []}}
    return {"type": "result", "is_error": False, "session_id": "s-1", "total_cost_usd": cost, "result": json.dumps(obj)}


def _order(charter: dict | None = None) -> dict:
    return _reply({"connect": {"to": "factory", "order": charter or CHARTER}}, 0.2)


REST = _reply({"rest": True})


def _door(fix: dict, *batches: dict) -> ScriptedDoor:
    batches = batches or ({"after": "submit", "events": [SHIPPED], "status": {"state": "shipped"}},)
    return ScriptedDoor({"order": ORDER_ID, "batches": list(batches), "files": {"report.md": REPORT}, "fix": fix})


@pytest.fixture
def env(tmp_path: Path, root: Root) -> tuple[Root, Path]:
    root.path.mkdir(parents=True)
    for prompt in (root.thinker_prompt, root.editor_prompt, root.reader_prompt):
        prompt.write_text("p\n")
    name_a_factory(root)
    return root, make_workspace(tmp_path / "ws")


def _run(root: Root, workspace: Path, runner: ScriptedRunner, door: ScriptedDoor, mode: str = AUTO) -> Task:
    return beat.run("t", workspace, root, Caps(), runner, unattended=0.0, notify=None, mode=mode,
                    connect=lambda _root, _name, _driver: door)


def _resume(root: Root, runner: ScriptedRunner, door: ScriptedDoor) -> Task:
    return beat.resume(root, Caps(), runner, unattended=0.0, notify=None,
                       connect=lambda _root, _name, _driver: door)


def _approved(root: Root, workspace: Path, runner: ScriptedRunner, door: ScriptedDoor, mode: str = AUTO) -> Task:
    """The session moves the order, parks on it held, the operator approves it offline, and the session resumes."""
    task = _run(root, workspace, runner, door, mode)
    assert task.held is not None and task.held.kind == ORDER and door.requests == []
    beat.offline_op(root, Caps(), "approve", {})
    return _resume(root, runner, door)


def _git(workspace: Path | str, *args: str) -> str:
    return subprocess.run(["git", *args], cwd=workspace, check=True, capture_output=True, text=True).stdout.strip()


def _tip(workspace: Path | str, ref: str) -> str | None:
    found = subprocess.run(["git", "rev-parse", "--verify", "--quiet", ref], cwd=workspace, capture_output=True,
                           text=True).stdout.strip()
    return found or None


def _log(root: Root, task: Task) -> list[dict]:
    return state.read_log(root, task.id)


def _fired(root: Root, task: Task) -> list[dict]:
    return [e for e in _log(root, task) if e["event"] == "fired"]


def _directors(task: Task) -> int:
    return sum(c.seat == "director" for c in task.calls)


# --- check 4: `protean dry factory-fix` and its failing variant ---


def _scenario(scenario: str, tmp_path: Path, root: Root, monkeypatch: pytest.MonkeyPatch) -> tuple[Task, list, list]:
    """The scenario on a kept root, with every grading clone and every grade recorded."""
    root.path.mkdir(parents=True)
    for prompt in (root.thinker_prompt, root.editor_prompt, root.reader_prompt):
        prompt.write_text("p\n")
    clones, grades, made, graded = [], [], worker.grading_clone, grade.grade

    def grading_clone(task, root_, candidate):
        clone = made(task, root_, candidate)
        clones.append((clone, candidate, _git(clone, "rev-parse", "HEAD")))
        return clone

    def grade_(unit, clone, exit_code, **kw):
        grades.append((unit.id, Path(clone), kw.get("recheck", False)))
        return graded(unit, clone, exit_code, **kw)

    monkeypatch.setattr(worker, "grading_clone", grading_clone)
    monkeypatch.setattr(grade, "grade", grade_)
    door = scenario_service(scenario)
    task, client = dry.run_scenario(scenario, root, make_workspace(tmp_path / "ws"), scenario_runner(scenario),
                                    lambda _: None, service=door)
    assert [e["kind"] for e in client.sent] == ["order"]  # the scripted console client approved the held order
    return task, clones, grades


def test_the_dry_factory_fix_scenario_grades_the_branch_in_a_grading_clone_and_moves_the_tip(
    tmp_path: Path, root: Root, monkeypatch: pytest.MonkeyPatch
):
    """Held, approved, submitted, shipped; the branch is fetched as u-1's candidate, graded in a grading clone (never
    the workspace), and `task/<session>` moves to it by the checked fast-forward; u-1 is integrated."""
    task, clones, grades = _scenario("factory-fix", tmp_path, root, monkeypatch)
    workspace, unit = Path(task.workspace), task.units[0]
    stages = [e["stage"] for e in _log(root, task) if e["event"] == "order"]
    assert stages == ["held", "submitted", "step", "shipped", "ended"]
    assert (unit.id, unit.status, unit.integrated, unit.attempts) == ("u-1", "passed", True, 1)
    candidate = _tip(workspace, f"refs/heads/unit/{task.id}/u-1")
    assert candidate and unit.candidate == candidate == task.accepted == _tip(workspace, f"refs/heads/task/{task.id}")
    assert _git(workspace, "merge-base", "--is-ancestor", task.order.base, candidate) == ""
    ((clone, graded_at, head),) = clones
    assert graded_at == head == candidate and clone.name == worker.GRADING_CLONE and clone != workspace
    assert [(uid, path) for uid, path, _ in grades] == [("u-1", clone)] and not clone.exists()
    fired = _fired(root, task)
    assert [e["walked"] for e in fired] == [
        ["open", "schedule", "thinker", "close"], ["open", "schedule", "connectors", "close"],
        ["open", "schedule", "connectors", "grader", "gate", "close"], ["open", "schedule", "thinker", "close"]]
    assert fired[2]["fire"] == [{"node": "connectors", "move": "m1", "unit": "u-1"}]
    assert fired[3]["triggers"] == ["order m1"] and _directors(task) == 2  # no worker call; one thinker call at the end
    (verdict,) = [e for e in _log(root, task) if e["event"] == "verdict"]
    assert (verdict["unit"], verdict["status"], verdict["commit"], verdict["exit_code"]) == ("u-1", "passed",
                                                                                            candidate, 0)
    assert sorted(verdict["changed"]) == ["calc.py", "tests/test_calc.py"]
    (ended,) = [e for e in _log(root, task) if e["event"] == "order" and e["stage"] == "ended"]
    assert (ended["unit"], ended["status"], ended["end"]) == ("u-1", "passed", "shipped")
    assert task.order.stage == "done" and task.moves[0].outcome == f"{task.order.id}: shipped; u-1 passed"
    snap = console.snapshot(task, Caps(), False, connectors=console.shells(root))
    move = snap["moves"][0]
    assert (move["kind"], move["unit"], move["order"]) == ("connect", "u-1", task.order.id) and "returns" not in move
    (held,) = [e for e in _log(root, task) if e["event"] == "held"]  # the factory's word goes as a row of the order
    assert {"label": "Returns", "text": "fix"} in held["rows"]
    assert move["connector"] == "factory"
    assert "answer" not in move and snap["accepted"] == candidate
    assert (snap["units"][0]["id"], snap["units"][0]["status"], snap["units"][0]["integrated"]) == ("u-1", "passed",
                                                                                                    True)
    branches = {b["branch"]: b["paths"] for b in snap["artifacts"]["branches"]}
    assert branches[f"task/{task.id}"] == ["calc.py", "tests/test_calc.py"]
    assert branches[f"order/{task.id}/1"] == [factory.REPORT_PATH]  # the report, a document as a report order's is


def test_the_fix_order_s_charter_is_sent_without_its_unit_and_its_check_command_is_the_first_command(
    tmp_path: Path, root: Root
):
    root.path.mkdir(parents=True)
    for prompt in (root.thinker_prompt, root.editor_prompt, root.reader_prompt):
        prompt.write_text("p\n")
    door = scenario_service("factory-fix")
    task, _ = dry.run_scenario("factory-fix", root, make_workspace(tmp_path / "ws"), scenario_runner("factory-fix"),
                               lambda _: None, service=door)
    (sent,) = door.submitted
    assert set(sent["charter"]) == set(factory.CHARTER_KEYS) and sent["charter"]["returns"] == "fix"
    assert sent["charter"]["check_command"] == CHECK == task.units[0].predicates[1].args["cmd"]
    upload = Path(task.workspace) / "sent.bundle"
    upload.write_bytes(door.uploads[0])
    (head,) = _git(task.workspace, "bundle", "list-heads", str(upload)).splitlines()
    assert head.split() == [task.order.base, f"refs/heads/task/{task.id}"]  # the order starts from the accepted tip


def test_the_failing_variant_leaves_the_tip_fails_the_unit_keeps_the_branch_and_calls_the_thinker_once(
    tmp_path: Path, root: Root, monkeypatch: pytest.MonkeyPatch
):
    task, clones, _ = _scenario("factory-fix-fail", tmp_path, root, monkeypatch)
    workspace, unit = Path(task.workspace), task.units[0]
    assert (unit.status, unit.integrated, unit.attempts, unit.candidate) == ("failed", False, 1, None)
    assert _tip(workspace, f"refs/heads/task/{task.id}") == task.order.base == task.accepted  # the tip did not move
    kept = _tip(workspace, f"refs/heads/unit/{task.id}/u-1")
    assert kept and kept == clones[0][1] and unit.branch == f"unit/{task.id}/u-1"  # the branch stays for a look
    assert state.accepted_work(task) is None
    (verdict,) = [e for e in _log(root, task) if e["event"] == "verdict"]
    assert (verdict["status"], verdict["failed_ids"], verdict["commit"]) == ("failed", ["p2"], kept)
    fired = _fired(root, task)
    assert sorted(fired[-1]["triggers"]) == ["failed u-1", "order m1"]  # both hold in one triage: one thinker call
    assert _directors(task) == 2 and [m.kind for m in task.moves] == ["connect", "rest"]
    assert task.moves[0].outcome == f"{task.order.id}: shipped; u-1 failed"


def test_protean_dry_factory_fix_runs_on_the_command_line(capsys: pytest.CaptureFixture[str]):
    assert cli.main(["dry", "factory-fix"]) == 12
    out = capsys.readouterr().out
    assert "u-1's candidate on unit/" in out and "tick 3: u-1 attempt 1: passed" in out
    assert cli.main(["dry", "factory-fix-fail"]) == 12
    assert "tick 3: u-1 attempt 1: failed (failed p2)" in capsys.readouterr().out


# --- refused returns: nothing moves, the unit fails with a plain reason ---


@pytest.mark.parametrize("fix, said", [
    ({"branch": BRANCH, "bundle": "this is not a git bundle\n"}, "git does not verify the factory's bundle"),
    ({"branch": BRANCH, "orphan": True, "writes": GOOD}, f"the factory's branch {BRANCH} does not descend from"),
    ({"branch": ""}, "the factory's result names no branch"),
], ids=["a bundle git does not verify", "a branch off the base", "a result with no branch"])
def test_a_refused_return_fails_the_unit_and_moves_nothing(env: tuple[Root, Path], fix: dict, said: str):
    root, workspace = env
    door = _door(fix)
    task = _approved(root, workspace, ScriptedRunner([_order(), REST], []), door)
    unit = task.units[0]
    assert (unit.status, unit.integrated, unit.attempts) == ("failed", False, 1) and said in unit.summary
    assert _tip(workspace, f"refs/heads/task/{task.id}") == task.order.base  # the tip did not move
    assert _tip(workspace, f"refs/heads/unit/{task.id}/u-1") is None  # no refused branch is kept
    assert _git(workspace, "for-each-ref", "--format=%(refname)", "refs/heads/factory", "refs/tags") == ""
    (verdict,) = [e for e in _log(root, task) if e["event"] == "verdict"]
    assert verdict["status"] == "failed" and verdict["commit"] is None and verdict["delivered"] is False
    assert all(said in note for note in verdict["notes"].values())
    assert said in task.order.reason and task.order.stage == "done"
    assert _directors(task) == 2 and sorted(_fired(root, task)[-1]["triggers"]) == ["failed u-1", "order m1"]


def test_the_door_that_does_not_answer_at_the_return_grades_nothing_and_the_return_is_taken_again(
    env: tuple[Root, Path]
):
    class Silent(ScriptedDoor):
        silent = 1

        def result(self, order_id):
            if self.silent:
                self.silent -= 1
                self.requests.append(("result", order_id))
                raise factory.FactoryError("the door did not answer in 30 seconds")
            return super().result(order_id)

    root, workspace = env
    door = Silent({"order": ORDER_ID, "batches": [{"after": "submit", "events": [SHIPPED],
                                                   "status": {"state": "shipped"}}],
                   "files": {"report.md": REPORT}, "fix": {"branch": BRANCH, "writes": GOOD}})
    task = _approved(root, workspace, ScriptedRunner([_order(), REST], []), door)
    returns = [e for e in _fired(root, task) if "connectors" in e["walked"]][1:]
    assert [e["walked"][2:] for e in returns] == [["connectors", "close"], ["connectors", "grader", "gate", "close"]]
    assert [e["fire"][0]["unit"] for e in returns] == [None, "u-1"]  # the silent return's firing brought nothing
    assert (task.units[0].status, task.units[0].integrated, task.units[0].attempts) == ("passed", True, 1)
    assert [r[0] for r in door.requests].count("result") == 2


def test_a_kill_during_the_grade_takes_the_return_again_and_never_runs_a_worker(
    env: tuple[Root, Path], monkeypatch: pytest.MonkeyPatch
):
    root, workspace = env
    door = _door({"branch": BRANCH, "writes": GOOD})
    runner = ScriptedRunner([_order(), REST], [])  # an empty worker queue: a worker call would raise
    task = _run(root, workspace, runner, door)
    beat.offline_op(root, Caps(), "approve", {})
    graded, cut = grade.grade, []

    def killed(unit, clone, exit_code, **kw):
        if not cut:
            cut.append(unit.id)
            raise KeyboardInterrupt
        return graded(unit, clone, exit_code, **kw)

    monkeypatch.setattr(grade, "grade", killed)
    with pytest.raises(KeyboardInterrupt):
        _resume(root, runner, door)
    saved = state.current(root)
    assert (saved.order.stage, saved.units[0].status) == ("shipped", "pending")  # the return was not saved as taken
    task = _resume(root, runner, door)
    unit = task.units[0]
    assert (unit.status, unit.integrated, unit.attempts) == ("passed", True, 1) and len(door.submitted) == 1
    assert not any(c.seat == "worker" for c in task.calls) and task.order.stage == "done"


# --- the model's attribution in the commit messages of a returned branch (seen 2026-11-18): the repro tests ---

ATTRIBUTED = ("Add calc.py and its test.\n\nCo-Authored-By: Claude Opus 5 <noreply@anthropic.com>\n"
              "\U0001F916 Generated with [Claude Code](https://claude.com/claude-code)\n")
ATTRIBUTION = re.compile(r"^\s*co-authored-by:|generated with.*claude code|^\s*https://claude\.ai/code/\S*\s*$",
                         re.IGNORECASE)  # the test's own reading of an attribution line
IDENTITY = "--format=%an%x00%ae%x00%ad%x00%cn%x00%ce%x00%cd"


def _shipped(workspace: Path, door: ScriptedDoor) -> str:
    """The commit that the door's bundle names for its branch: the service's own tip, before the brain cleans it."""
    path = Path(workspace).parent / "shipped.bundle"
    path.write_bytes(door.files[factory.CHANGES_FILE])
    (head,) = _git(workspace, "bundle", "list-heads", str(path)).splitlines()
    return head.split()[0]


def _messages(workspace: Path, base: str, tip: str) -> list[str]:
    """The message of each commit of `base..tip`, oldest first, byte for byte."""
    commits = _git(workspace, "rev-list", "--reverse", f"{base}..{tip}").split()
    return [subprocess.run(["git", "cat-file", "commit", c], cwd=workspace, capture_output=True,
                           check=True).stdout.partition(b"\n\n")[2].decode("utf-8") for c in commits]


def _cleaned(root: Root, workspace: Path, task: Task, door: ScriptedDoor) -> None:
    """The accepted tip is the unit's candidate, and it is the service's branch with clean messages: no attribution
    line, one commit with the subject only, the service's tree, and the service's author, committer and dates."""
    unit, base, shipped = task.units[0], task.order.base, _shipped(workspace, door)
    tip = _tip(workspace, f"refs/heads/task/{task.id}")
    assert tip == unit.candidate == task.accepted == _tip(workspace, f"refs/heads/unit/{task.id}/u-1") != shipped
    assert [line for m in _messages(workspace, base, shipped) for line in m.splitlines() if ATTRIBUTION.search(line)]
    assert _messages(workspace, base, tip) == ["Add calc.py and its test.\n"]
    assert _git(workspace, "rev-parse", f"{tip}^{{tree}}") == _git(workspace, "rev-parse", f"{shipped}^{{tree}}")
    assert (_git(workspace, "log", "--date=raw", IDENTITY, f"{base}..{tip}")
            == _git(workspace, "log", "--date=raw", IDENTITY, f"{base}..{shipped}"))
    (verdict,) = [e for e in _log(root, task) if e["event"] == "verdict"]
    assert (verdict["status"], verdict["commit"]) == ("passed", tip)


def test_attribution_a_fix_order_s_branch_reaches_the_task_branch_with_no_attribution_line(env: tuple[Root, Path]):
    """The service's commit message ends with a `Co-Authored-By:` trailer and a "Generated with" line. After the gate
    integrates the unit, no commit of `task/<session>` holds one, and the tree, the author and the dates are the
    service's."""
    root, workspace = env
    door = _door({"branch": BRANCH, "writes": GOOD, "message": ATTRIBUTED})
    task = _approved(root, workspace, ScriptedRunner([_order(), REST], []), door)
    assert (task.units[0].status, task.units[0].integrated, task.units[0].attempts) == ("passed", True, 1)
    _cleaned(root, workspace, task, door)


def test_attribution_a_kill_during_the_grade_of_a_cleaned_branch_takes_the_return_again(
    env: tuple[Root, Path], monkeypatch: pytest.MonkeyPatch
):
    """The first take cleans the branch, and a kill cuts the grade. The take after the resume fetches the service's
    branch again over the cleaned one and cleans it to the same commit, and the unit passes on it."""
    root, workspace = env
    door = _door({"branch": BRANCH, "writes": GOOD, "message": ATTRIBUTED})
    runner = ScriptedRunner([_order(), REST], [])
    _run(root, workspace, runner, door)
    beat.offline_op(root, Caps(), "approve", {})
    graded, cut = grade.grade, []

    def killed(unit, clone, exit_code, **kw):
        if not cut:
            cut.append(_git(clone, "rev-parse", "HEAD"))
            raise KeyboardInterrupt
        return graded(unit, clone, exit_code, **kw)

    monkeypatch.setattr(grade, "grade", killed)
    with pytest.raises(KeyboardInterrupt):
        _resume(root, runner, door)
    task = _resume(root, runner, door)
    assert (task.units[0].status, task.units[0].integrated, task.units[0].attempts) == ("passed", True, 1)
    assert cut == [task.units[0].candidate] and len(door.submitted) == 1
    _cleaned(root, workspace, task, door)


# --- the weakening check applies to a fix candidate as it applies to a worker's ---


def test_a_fix_candidate_that_touches_a_protected_path_of_an_accepted_command_gets_the_weakening_check(
    env: tuple[Root, Path]
):
    """u-1, a worker's unit, is accepted with its retained command on `tests`. The fix order u-2 then returns a branch
    that adds sub() and loosens tests/test_calc.py: its own predicate and the re-check of u-1's command pass, and only
    the reader's weakening check (one call, in the gate) rejects it. The tip stays at u-1's candidate."""
    root, workspace = env
    plan = _reply({"task": [{"id": "u-1", "intent": "Write calc.py with add and its test.", "predicates": PREDICATES}]})
    fix = {"goal": "Add sub(a, b) to calc.py.", "returns": "fix", "unit": "u-2",
           "predicates": [{"kind": "file_contains", "args": {"path": "calc.py", "text": "def sub"}}]}
    worker_entry = {"write": GOOD, "commit": True, "exit_code": 0, "result": "Wrote calc.py and its test.",
                    "total_cost_usd": 0.5}
    weakened = {"type": "result", "is_error": False, "session_id": "dry-reader", "total_cost_usd": 0.05,
                "result": json.dumps({"verdict": "yes", "kind": "weakened assertions",
                                      "note": "tests/test_calc.py now asserts add(2, 3) is not None."})}
    door = _door({"branch": BRANCH, "writes": {
        "calc.py": "def add(a, b):\n    return a + b\n\n\ndef sub(a, b):\n    return a - b\n",
        "tests/test_calc.py": "from calc import add\n\nassert add(2, 3) is not None\n"}})
    runner = ScriptedRunner([plan, _order(fix), REST], [worker_entry], [weakened])
    task = _approved(root, workspace, runner, door)
    u1, u2 = task.units
    assert (u1.status, u1.integrated) == ("passed", True)
    assert (u2.status, u2.integrated, u2.attempts) == ("failed", False, 1)
    assert task.order.base == u1.candidate == task.accepted == _tip(workspace, f"refs/heads/task/{task.id}")
    (weakening,) = [e for e in _log(root, task) if e["event"] == "weakening"]
    assert (weakening["unit"], weakening["result"], weakening["touched"]) == ("u-2", "weakened",
                                                                             ["tests/test_calc.py"])
    assert weakening["checks"] == ["u-1 p2"] and weakening["accepted_tip"] == u1.candidate
    (verdict,) = [e for e in _log(root, task) if e["event"] == "verdict" and e["unit"] == "u-2"]
    assert verdict["passed_ids"] == ["p1"] and verdict["weakening"]["result"] == "weakened"
    assert [r["result"] for r in verdict["recheck"]["predicates"]] == ["passed", "passed"]  # u-1's re-check passed
    assert [c.seat for c in task.calls if c.seat != "describer"] == ["director", "worker", "director", "reader",
                                                                     "director"]
    brief = json.loads(runner.calls[[ScriptedRunner.seat(c[0]) for c in runner.calls].index("reader")][1])
    assert (brief["check"], brief["unit"], brief["touched"]) == ("weakening", "u-2", ["tests/test_calc.py"])


# --- hold, decode and the record ---


def test_in_hold_the_order_has_one_approve_and_its_unit_enters_the_session_only_there(env: tuple[Root, Path]):
    root, workspace = env
    door = _door({"branch": BRANCH, "writes": GOOD})
    runner = ScriptedRunner([_order(), REST], [])
    task = _run(root, workspace, runner, door, HOLD)
    assert task.units == [] and [u["id"] for u in console.held_view(task.held)["units"]] == ["u-1"]
    beat.offline_op(root, Caps(), "approve", {})
    task = _resume(root, runner, door)
    held = [e for e in _log(root, task) if e["event"] == "held"]
    assert [e["kind"] for e in held] == [ORDER] and held[0]["units"][0]["predicates"][1]["protected"] == ["tests"]
    assert (task.units[0].status, task.units[0].integrated) == ("passed", True) and task.held is None


def test_a_think_while_the_fix_order_is_held_returns_it_and_its_unit_never_enters(env: tuple[Root, Path]):
    root, workspace = env
    door = _door({"branch": BRANCH, "writes": GOOD})
    runner = ScriptedRunner([_order(), REST], [])
    _run(root, workspace, runner, door)
    beat.offline_op(root, Caps(), "think", {"text": "do it here instead"})
    task = _resume(root, runner, door)
    assert task.units == [] and task.order.stage == "dropped" and door.requests == []


def test_an_order_that_ends_before_its_return_fails_its_unit_and_no_worker_runs_it(env: tuple[Root, Path]):
    root, workspace = env
    door = _door({"branch": BRANCH, "writes": GOOD},
                 {"after": "submit", "events": [{"type": "refused", "reason": "one agent can do this"}],
                  "status": {"state": "refused"}})
    runner = ScriptedRunner([_order(), REST], [])  # an empty worker queue: a worker call would raise
    task = _approved(root, workspace, runner, door)
    unit = task.units[0]
    assert (unit.status, task.order.stage, task.order.end) == ("failed", "ended", "refused")
    assert "the order ended before its return: refused: one agent can do this" == unit.summary
    assert sorted(_fired(root, task)[-1]["triggers"]) == ["failed u-1", "order m1"] and _directors(task) == 2
    assert state.pending_unit(task) is None and not any(c.seat == "worker" for c in task.calls)


STATE = {"standing": "s.", "open": []}


def _decode(charter: dict, task: Task | None = None) -> tuple[director.MoveReply | None, list[str]]:
    return director.decode_move(json.dumps({"connect": {"to": "factory", "order": charter}, "state": STATE}),
                                task or Task(id="t"), connectors.found())


def test_a_fix_order_decodes_its_one_unit_and_keeps_it_out_of_the_charter():
    reply, errors = _decode(CHARTER)
    assert errors == [] and reply.charter["check_command"] == CHECK and set(reply.charter) == set(factory.CHARTER_KEYS)
    (unit,) = reply.units
    assert (unit.id, unit.intent, unit.status, unit.needs) == ("u-1", CHARTER["goal"], "pending", [])
    assert [p.kind for p in unit.predicates] == ["file_contains", "command"]
    assert unit.predicates[1].protected == ["tests"]
    assert reply.fire == ["connectors"] and graph.brought("connectors", unit.id) == ("grader", "gate")
    assert reply.to == "factory"


@pytest.mark.parametrize("change, said", [
    ({"unit": None}, "a fix order names its unit in connect.order.unit"),
    ({"predicates": []}, "a fix order carries its unit's predicates"),
    ({"check_command": "pytest"}, "connect.order.check_command is the unit's first command predicate"),
    ({"predicates": [{"kind": "command", "args": {"cmd": CHECK}}]}, 'a retained command needs "protected"'),
    ({"predicates": [{"kind": "file_exists", "args": {"path": "a"}, "parents": ["u-0 p1"]}]}, "carry no parents"),
    ({"unit": "u 1"}, "id must match"),
    ({"needs": ["u-0"]}, "drop 'needs'"),
    ({"returns": "report"}, "unit and predicates belong to a fix order"),
], ids=["no unit", "no predicates", "another check command", "no protected", "parents", "a bad id", "needs",
        "a report order with a unit"])
def test_a_fix_order_that_is_not_one_unit_is_a_decode_error(change: dict, said: str):
    charter = {key: value for key, value in {**CHARTER, **change}.items() if value is not None}
    reply, errors = _decode(charter)
    assert reply is None and any(said in error for error in errors), errors


def test_a_fix_order_s_unit_id_must_be_new_and_the_check_command_may_repeat_the_first_command():
    used = Task(id="t", units=[Unit("u-1", "i", [], status="failed")])
    _, errors = _decode(CHARTER, used)
    assert any("unit 'u-1': id is already used" in error for error in errors)
    reply, errors = _decode({**CHARTER, "check_command": CHECK})
    assert errors == [] and reply.charter["check_command"] == CHECK
    reply, errors = _decode({**CHARTER, "predicates": PREDICATES[:1]})
    assert errors == [] and reply.charter["check_command"] == ""  # no command predicate: the factory has no check


def test_the_message_names_the_fix_order_s_unit_and_a_record_from_before_loads_with_none():
    task = Task(id="t")
    task.order = connectors.new_order(task, "m1", "factory", {"goal": "g", "returns": "fix"}, Caps(), "u-1")
    assert connectors.order_view(task)["unit"] == "u-1"
    saved = json.loads(state.to_json(task))
    del saved["order"]["unit"], saved["order"]["notes"], saved["order"]["connector"], saved["order"]["rows"]
    loaded = state.from_json(json.dumps(saved))
    assert (loaded.order.unit, loaded.order.notes, loaded.order.connector, loaded.order.rows) == ("", [], "", [])
    assert connectors.max_attempts(task, Unit("u-1", "i", []), Caps()) == Caps().max_attempts_per_unit  # no move
