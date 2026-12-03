"""The describer (`graph/describer.py`, the describe node in `beat.py`), SPEC-delivered checks 2 and 3: the extract
from a fixture record and a fixture clone (byte-stable, first call whole, incremental call with the diff from the last
tip, the patch cut at 64 KiB), the seat's argv (no directory, no tool, no user settings) and the other seats' argv and
messages left as they were; the node after every other node and before save in each shape, its call recorded before
the runner is invoked, its spend booked but never counted, its skip under its own budget's floor, a reply without the
four heads, a runner exception that costs the tick nothing else, and `delivered` on the snapshot, on a lobby record
read and on an old record's load."""

from __future__ import annotations

import json
import shutil
import subprocess
import threading
from dataclasses import asdict
from pathlib import Path
from typing import Any

import pytest

from protean import beat, dry, state
from protean.dry import DESCRIBED, REPO, ScriptedRunner, make_workspace
from protean.graph import budget, console, describer, director, graph, lobby, reader, worker
from protean.graph.budget import Caps
from protean.runner import NO_MCP, RunResult
from protean.state import (
    Call,
    Decision,
    Delivered,
    Fired,
    Move,
    OpenItem,
    Predicate,
    Question,
    Root,
    Task,
    Thought,
    Unit,
    from_json,
    load,
    save,
)

TASK_ID = "task-20261108T100000"
BRANCH = f"task/{TASK_ID}"
EXPLORE_BRANCH = f"explore/{TASK_ID}/1"
GIT_ID = ["-c", "user.name=t", "-c", "user.email=t@t.invalid", "-c", "commit.gpgsign=false"]
FOUR = "**Delivered.** a.txt exists.\n\n**Where.** The root.\n\n**Unplanned, landed.** None.\n\n**Open.** None."


def _git(cwd: Path, *args: str) -> str:
    return subprocess.run(["git", *GIT_ID, *args], cwd=cwd, check=True, capture_output=True, text=True).stdout.strip()


def _commit(workspace: Path, branch: str, files: dict[str, str | bytes]) -> str:
    """Commit `files` on `branch` (created from its current tip, else from HEAD) without moving HEAD: the brain never
    checks anything out in the workspace."""
    scratch = workspace.parent / f"wt-{branch.replace('/', '-')}"
    exists = subprocess.run(["git", "rev-parse", "--verify", "--quiet", f"refs/heads/{branch}"], cwd=workspace,
                            capture_output=True).returncode == 0
    if exists:
        _git(workspace, "worktree", "add", "--quiet", str(scratch), branch)
    else:
        _git(workspace, "worktree", "add", "--quiet", "-b", branch, str(scratch), "HEAD")
    for rel, text in files.items():
        (scratch / rel).parent.mkdir(parents=True, exist_ok=True)
        if isinstance(text, bytes):
            (scratch / rel).write_bytes(text)
        else:
            (scratch / rel).write_text(text)
    _git(scratch, "add", "-A")
    _git(scratch, "commit", "--quiet", "-m", f"commit on {branch}")
    tip = _git(scratch, "rev-parse", "HEAD")
    _git(workspace, "worktree", "remove", "--force", str(scratch))
    return tip


@pytest.fixture
def clone(tmp_path: Path) -> Path:
    """The fixture clone: the dry workspace with `task/<task>` one commit ahead of HEAD (a.txt) and one landed explore
    branch (notes.md)."""
    workspace = make_workspace(tmp_path / "ws")
    _commit(workspace, BRANCH, {"a.txt": "a\n"})
    _commit(workspace, EXPLORE_BRANCH, {"notes.md": "what the explore found\n"})
    return workspace


def _record(workspace: Path) -> Task:
    """The fixture record: two thoughts, an ideas, an explore that landed and a task move, a passed unit and a pending
    one, an answered question and an open one, what is open and what was decided."""
    return Task(
        TASK_ID, "Add a.txt and b.txt at the root.", str(workspace), tick=4, cost_usd=1.2,
        accepted=_git(workspace, "rev-parse", BRANCH),
        thoughts=[Thought("start with a.txt", "2026-11-08T10:01:00+00:00"),
                  Thought("then b.txt", "2026-11-08T10:02:00+00:00")],
        standing="a.txt is in. b.txt waits for u-2.",
        open=[OpenItem("o1", "where b.txt goes")],
        decided=[Decision("a.txt at the root", "2026-11-08T10:01:00+00:00", 1)],
        moves=[Move("m1", "ideas", "ideas i1, i2", 0.1, "proposed"),
               Move("m2", "explore", "look at the root", 0.3, "landed", branch=EXPLORE_BRANCH, brief="look",
                    report="It fits.", paths=["notes.md"]),
               Move("m3", "task", "task u-1, u-2", 0.2, "u-1 passed, u-2 pending", branch=BRANCH,
                    units=["u-1", "u-2"])],
        units=[Unit("u-1", "write a.txt", [Predicate("file_exists", {"path": "a.txt"})], "passed", 1,
                    integrated=True),
               Unit("u-2", "write b.txt", [Predicate("file_exists", {"path": "b.txt"})])],
        questions=[Question("q1", "director", "which name?", "question", status="answered", answer="a.txt"),
                   Question("q2", "director", "keep b.txt short?", "question")],
    )


def _summary(task: Task, text: str = FOUR) -> Delivered:
    """The record's `delivered` as the node writes it for this record now (the tick its save would count)."""
    return describer.summary(describer.extract(task), text, "2026-11-08T10:05:00+00:00", task.tick + 1, 0.05, 0.05)


# --- check 2: the extract, the argv ---


def test_the_first_extract_is_byte_stable_and_holds_every_thought_move_unit_and_open_question(clone: Path):
    task = _record(clone)
    first, second = describer.extract(task), describer.extract(task)
    assert first.text.encode() == second.text.encode() and first == second
    text = first.text
    assert text.startswith("# The last summary\n\nnone yet\n") and "# The whole record (no summary yet)" in text
    for line in ("- thought 1: start with a.txt", "- thought 2: then b.txt", "- m1 ideas · proposed",
                 "- m2 explore · landed", "- m3 task · u-1 passed, u-2 pending", "- u-1 · passed · integrated",
                 "- u-2 · pending · not integrated", "- q1 (director) · answered · which name? · answer: a.txt",
                 "- q2 (director) · open · keep b.txt short?", "- o1: where b.txt goes",
                 "- think 1: a.txt at the root", "Add a.txt and b.txt at the root.", "a.txt is in. b.txt waits for u-2."):
        assert line in text, line
    base, tip = _git(clone, "rev-parse", "HEAD"), task.accepted
    assert f"# The diff of {BRANCH}, {base}..{tip}" in text and "+a\n" in text and "a.txt" in text
    assert f"- {EXPLORE_BRANCH} (an explore, never graded): notes.md" in text
    assert "what the explore found" not in text  # an explore gives its name and paths, never its patch
    assert (first.base, first.cut) == (base, False)
    assert first.tips == [{"branch": BRANCH, "tip": tip},
                          {"branch": EXPLORE_BRANCH, "tip": _git(clone, "rev-parse", EXPLORE_BRANCH)}]
    assert first.seen == {"thoughts": 2, "moves": {"m1": "proposed", "m2": "landed", "m3": "u-1 passed, u-2 pending"},
                          "units": {"u-1": ["passed", True, 1], "u-2": ["pending", False, 0]},
                          "questions": {"q1": ["answered", True], "q2": ["open", False]}}


def test_the_incremental_extract_holds_the_last_text_and_only_what_changed_since_delivered_tick(clone: Path):
    task = _record(clone)
    task.delivered = _summary(task, "**Delivered.** LAST\n\n**Where.** x\n\n**Unplanned, landed.** None.\n\n**Open.** y")
    old_tip = task.accepted
    task.accepted = _commit(clone, BRANCH, {"b.txt": "b\n"})  # u-2 passed on a new commit
    task.units[1].status, task.units[1].integrated, task.units[1].attempts = "passed", True, 1
    task.moves[2].outcome = "u-1 passed, u-2 passed"
    task.thoughts.append(Thought("now a README", "2026-11-08T10:06:00+00:00"))
    task.questions[1].status, task.questions[1].answer = "answered", "yes"
    text = describer.extract(task).text
    assert "**Delivered.** LAST" in text and f"# What changed since tick {task.delivered.tick}" in text
    assert "- thought 3: now a README" in text and "thought 1:" not in text and "thought 2:" not in text
    assert "- m3 task · u-1 passed, u-2 passed" in text and "- m1 " not in text and "- m2 " not in text
    assert "- u-2 · passed · integrated" in text and "- u-1 " not in text
    assert "- q2 (director) · answered · keep b.txt short? · answer: yes" in text and "- q1 " not in text
    assert f"# The diff of {BRANCH}, {old_tip}..{task.accepted}" in text  # from the last tip, not from the base
    assert "+b\n" in text and "+a\n" not in text
    assert "- o1: where b.txt goes" in text and "- think 1: a.txt at the root" in text  # always whole


def test_the_incremental_extract_says_so_when_nothing_moved_and_when_the_branch_does_not_exist(clone: Path):
    task = _record(clone)
    task.delivered = _summary(task)
    text = describer.extract(task).text
    assert f"No change: {BRANCH} has not moved since {task.accepted}." in text
    for heading in ("## The operator's thoughts", "## Moves", "## Units", "## Questions"):
        assert f"{heading}\n\n(none)" in text
    _git(clone, "update-ref", "-d", f"refs/heads/{BRANCH}")
    assert f"No diff: {BRANCH} does not exist yet." in describer.extract(task).text


def test_the_patch_is_cut_at_64_kib_and_cut_is_set(clone: Path):
    task = _record(clone)
    big = "".join(f"line {n:06d} of a long file\n" for n in range(4000))  # ~100 KiB
    task.accepted = _commit(clone, BRANCH, {"big.txt": big})
    found = describer.extract(task)
    assert found.cut and describer.PATCH_BOUND == 65536
    patch = found.text.split("```diff\n", 1)[1].split("\n```", 1)[0]
    assert len(patch.encode()) <= 65536 and "big.txt" in found.text
    assert "The patch is cut at 65536 bytes of " in found.text
    assert describer.extract(task).text == found.text  # the same record and clone: the same bytes, cut included


def _prompted(root: Root) -> Root:
    root.path.mkdir(parents=True, exist_ok=True)
    for prompt in (root.thinker_prompt, root.editor_prompt, root.reader_prompt):
        prompt.write_text("p\n")
    root.describer_prompt.write_text("# describer prompt\n")
    return root


def test_the_describer_argv_has_no_add_dir_no_tool_and_no_user_settings(root: Root):
    _prompted(root)
    task = Task(TASK_ID, "g", "/tmp/ws")
    argv = describer.argv(task, Caps(describer_model="made-up-describer-4"), root)
    assert argv[:2] == ["claude", "-p"] and argv[argv.index("--setting-sources") + 1] == ""
    assert argv[argv.index("--tools") + 1] == "" and argv.count("--tools") == 1  # `--tools ""`: no tool at all
    assert "--add-dir" not in argv and "--allowedTools" not in argv and "--resume" not in argv
    assert not {"Read", "Grep", "Glob", "Write", "Edit", "Bash"} & set(argv)
    assert not any("sandbox-exec" in arg for arg in argv)
    joined = " ".join(argv)
    assert " ".join(NO_MCP) in joined and argv[argv.index("--output-format") + 1] == "json"
    assert argv[argv.index("--model") + 1] == "made-up-describer-4"
    assert argv[argv.index("--max-budget-usd") + 1] == "1.00"  # `describer_call_usd`, under its own budget's left
    assert argv[argv.index("--system-prompt") + 1] == "# describer prompt\n"
    spent = Task(TASK_ID, "g", "/tmp/ws", calls=[Call("c1", "describer", 1, 1.0, outcome="ok", charge_usd=4.3,
                                                       booked=True)], cost_usd=4.3)
    assert describer.argv(spent, Caps(), root)[argv.index("--max-budget-usd") + 1] == "0.70"  # 5.00 less 4.30
    assert ScriptedRunner.seat(argv) == "describer"
    clone = root.clones_dir(task.id) / "u-1"
    assert ScriptedRunner.seat(director.argv(task, Caps(), root)) == "director"
    assert ScriptedRunner.seat(worker.argv(task, Caps(), root, clone, "/usr/bin/sandbox-exec")) == "worker"
    assert ScriptedRunner.seat(reader.argv(task, Caps(), root, clone, "/usr/bin/sandbox-exec")) == "reader"


def test_the_thinker_s_the_worker_s_and_the_reader_s_argv_and_messages_do_not_change_with_delivered(root: Root,
                                                                                                    clone: Path):
    """The new field never reaches another seat: the thinker's message and argv for a record with `delivered` are the
    ones for the same record without it; the worker's and the reader's take no record field it could change. The
    battery's own pins (the golden thinker messages, the worker's and the reader's argv tests) hold as they were."""
    _prompted(root)
    task = _record(clone)
    before = (director.thinker_message(task, Caps(), []), director.argv(task, Caps(), root))
    unit, brief, clone_dir = task.units[1], {"check": "weakening", "intent": "i"}, root.clones_dir(task.id) / "u-2"
    others = (worker.argv(task, Caps(), root, clone_dir, "sandbox-exec", unit), worker.message(unit),
              reader.argv(task, Caps(), root, clone_dir, "sandbox-exec"), reader.message(brief))
    task.delivered = _summary(task)
    assert (director.thinker_message(task, Caps(), []), director.argv(task, Caps(), root)) == before
    assert "delivered" not in director.thinker_message(task, Caps(), [])
    assert (worker.argv(task, Caps(), root, clone_dir, "sandbox-exec", unit), worker.message(unit),
            reader.argv(task, Caps(), root, clone_dir, "sandbox-exec"), reader.message(brief)) == others


def test_the_decode_takes_only_the_four_heads_in_their_order():
    def ran(result: Any, **extra: Any) -> RunResult:
        return RunResult(0, json.dumps({"type": "result", "is_error": False, "total_cost_usd": 0.1, "result": result,
                                        **extra}), "")

    assert describer.decode(ran(FOUR))[1:] == (FOUR, "ok")
    assert describer.decode(ran("  " + FOUR + "\n"))[1] == FOUR
    swapped = FOUR.replace("**Where.**", "**W.**").replace("**Open.**", "**Where.**")
    for bad in ("**Delivered.** only", swapped, FOUR.replace("**Unplanned, landed.**", "Unplanned"), None):
        assert describer.decode(ran(bad))[1:] == (None, "shape")
    assert describer.decode(ran(FOUR, is_error=True))[1:] == (None, "refused")
    assert describer.decode(ran("", subtype=budget.CAP_HIT))[1:] == (None, "cap_hit")
    assert describer.decode(RunResult(1, "not json", ""))[1:] == (None, "no_receipt")
    assert describer.decode(RunResult(-9, "", "", True))[1:] == (None, "timed_out")


def test_the_seat_prompt_names_the_four_heads_in_order_and_no_one(root: Root):
    text = (REPO / "brain" / "protean" / "describer.md").read_text(encoding="utf-8")
    assert describer.blocks(text) is not None  # the four heads, in their order
    assert "the operator" in text
    assert "describer.md" in dry.SEED_FILES  # a dry root gets it, so `protean dry` walks the seat


# --- check 3: the node ---


def _reply(obj: dict, cost: float = 0.1) -> dict:
    return {"type": "result", "is_error": False, "session_id": "s-1", "total_cost_usd": cost, "result": json.dumps(obj)}


def _rest(standing: str = "It rests.") -> dict:
    return _reply({"rest": True, "state": {"standing": standing, "open": []}})


def _described(cost: float = 0.3, text: str = FOUR) -> dict:
    return {"type": "result", "is_error": False, "session_id": "d-1", "total_cost_usd": cost, "result": text}


@pytest.fixture
def env(root: Root, tmp_path: Path) -> tuple[Root, Path]:
    return _prompted(root), make_workspace(tmp_path / "ws")


def _session(root: Root, workspace: Path, **fields: Any) -> Task:
    task = Task(TASK_ID, "g", str(workspace), **fields)
    save(root, task)
    return task


def _events(root: Root, name: str) -> list[dict]:
    """The session's `name` events without `ts` and `walk` (`test_each_describe_event_carries_its_tick_and_walk`
    pins the walk)."""
    return [{k: v for k, v in e.items() if k not in ("ts", "walk")} for e in state.read_log(root, TASK_ID)
            if e["event"] == name]


def test_describe_walks_after_every_other_node_and_before_save_in_each_shape(env: tuple[Root, Path],
                                                                            monkeypatch: pytest.MonkeyPatch):
    """The describer is a node (beat SPEC A2) and a step of close, the last phase: after block's second run and
    every node of the step phase, before save."""
    close = graph.BEAT[-1]
    assert (close.name, close.steps) == ("close", ("block", "describer", "save"))
    for shape in graph.SHAPES:
        walk = graph.walk(shape)
        assert walk[-1] == "close" and "describer" not in walk, shape  # inside close: after the step phase's nodes
    describer_node = graph.node("describer")
    assert (describer_node.fired_by, describer_node.always, describer_node.after, describer_node.before) == (
        graph.RUNTIME, True, (), ())
    assert graph.firing_errors(["describer"]) == ["'describer' is fired by the runtime, never by the thinker"]
    assert {n["id"] for n in console.graph_view()["nodes"]} >= {"describer"}
    assert all(walk[-1] == "close" for walk in console.graph_view()["shapes"].values())
    assert console.graph_view()["beat"][-1] == {"name": "close", "steps": ["block", "describer", "save"]}
    root, workspace = env
    visited: list[str] = []
    monkeypatch.setattr(beat, "ACTS", {name: (lambda tick, name=name, act=act: visited.append(name) or act(tick))
                                       for name, act in beat.ACTS.items()})
    task = beat.run_tick(_session(root, workspace), Caps(), root, ScriptedRunner([_rest()], []))
    assert visited[-3:] == ["block", "describer", "save"]
    assert task.fired.walked[-1] == "close" == load(root, TASK_ID).fired.walked[-1]


def test_the_describer_call_is_recorded_and_saved_before_the_runner_is_invoked(env: tuple[Root, Path]):
    root, workspace = env
    seen: list[tuple[str, str, str]] = []
    scripted = ScriptedRunner([_rest()], [], describer=[_described()])

    def spy(argv: list[str], stdin: str | None, cwd: Path, timeout: int) -> RunResult:
        if ScriptedRunner.seat(argv) == "describer":
            last = load(root, TASK_ID).calls[-1]  # what is on disk the moment the runner is called
            seen.append((last.seat, last.outcome, str(cwd)))
            assert stdin is not None and stdin.startswith("# The last summary") and timeout == 300
        return scripted(argv, stdin, cwd, timeout)

    task = beat.run_tick(_session(root, workspace), Caps(), root, spy)
    assert seen == [("describer", "pending", str((root.state_dir(TASK_ID) / "describer").resolve()))]
    call = task.calls[-1]
    assert (call.seat, call.outcome, call.cap_usd, call.charge_usd, call.booked) == ("describer", "ok", 1.0, 0.3, True)
    assert [e["seat"] for e in _events(root, "launch")] == ["director", "describer"]
    assert [e["seat"] for e in _events(root, "call")] == ["director", "describer"]


def test_the_describer_s_spend_lands_in_cost_usd_and_delivered_total_usd_and_never_in_counted_usd(
    env: tuple[Root, Path]
):
    root, workspace = env
    runner = ScriptedRunner([_rest("One."), _rest("Two.")], [], describer=[_described(0.3)])  # then the canned $0.05
    task = beat.run_tick(_session(root, workspace), Caps(), root, runner)
    assert task.cost_usd == pytest.approx(0.4) and budget.counted_usd(task) == pytest.approx(0.1)
    assert budget.describer_usd(task) == pytest.approx(0.3)
    first = load(root, TASK_ID).delivered
    assert (first.text, first.tick, first.cost_usd, first.total_usd, first.cut) == (FOUR, 1, 0.3, 0.3, False)
    task.awaiting_thought = False
    task = beat.run_tick(task, Caps(), root, runner)
    saved = load(root, TASK_ID)
    assert saved.delivered.text == DESCRIBED["result"] and saved.delivered.tick == saved.tick == 2
    assert (saved.delivered.cost_usd, saved.delivered.total_usd) == (0.05, pytest.approx(0.35))
    assert saved.cost_usd == pytest.approx(0.55) and budget.counted_usd(saved) == pytest.approx(0.2)
    assert budget.allowance_reason(saved, Caps(max_usd=0.3)) is None  # 0.55 booked, 0.20 counted
    assert _events(root, "described") == [{"event": "described", "tick": 0, "cost_usd": 0.3, "total_usd": 0.3,
                                           "cut": False},
                                          {"event": "described", "tick": 1, "cost_usd": 0.05,
                                           "total_usd": pytest.approx(0.35), "cut": False}]
    ceilings = console.snapshot(saved, Caps(), live=False)["ceilings"]
    assert (ceilings["describer_usd"], ceilings["describer_max_usd"], ceilings["describer_call_usd"]) == (
        pytest.approx(0.35), 5.0, 1.0)
    assert ceilings["counted_usd"] == pytest.approx(0.2)


def test_under_the_floor_of_the_describer_s_budget_the_node_skips_with_describe_skipped_and_the_tick_saves(
    env: tuple[Root, Path]
):
    root, workspace = env
    spent = Call("c1", "describer", 1, 5.0, outcome="ok", charge_usd=4.6, booked=True)
    runner = ScriptedRunner([_rest()], [])
    task = beat.run_tick(_session(root, workspace, calls=[spent], cost_usd=4.6), Caps(), root, runner)
    assert [ScriptedRunner.seat(argv) for argv, _, _, _ in runner.calls] == ["director"]  # no describer call
    assert _events(root, "describe_skipped") == [{"event": "describe_skipped", "tick": 0, "reason": "budget"}]
    saved = load(root, TASK_ID)
    assert (saved.tick, saved.delivered, saved.moves[-1].kind, saved.fired.walked[-1:]) == (1, None, "rest", ["close"])
    assert task.terminal is None  # the describer's spend never stops the session: 4.60 is not counted


def test_a_reply_without_the_four_heads_leaves_delivered_as_it_was_and_logs_describe_failed(env: tuple[Root, Path]):
    root, workspace = env
    kept = Delivered(FOUR, "2026-11-08T10:00:00+00:00", 3, None, [], 0.05, 0.05, False, {"thoughts": 0})
    runner = ScriptedRunner([_rest()], [], describer=[_described(0.2, "Delivered: a.txt. Where: root.")])
    task = beat.run_tick(_session(root, workspace, tick=3, delivered=kept), Caps(), root, runner)
    assert task.delivered == kept and load(root, TASK_ID).delivered == kept
    assert _events(root, "describe_failed") == [{"event": "describe_failed", "tick": 3, "reason": "shape",
                                                 "cost_usd": 0.2}]
    assert _events(root, "described") == [] and task.cost_usd == pytest.approx(0.3)  # the call's spend is booked


def test_a_timed_out_describer_call_is_charged_its_cap_and_holds_paid_work_as_every_seat_s(env: tuple[Root, Path]):
    root, workspace = env
    runner = ScriptedRunner([_rest()], [], describer=[{"timed_out": True}])
    task = beat.run_tick(_session(root, workspace), Caps(), root, runner)
    call = task.calls[-1]
    assert (call.seat, call.outcome, call.charge_usd, call.actual_usd) == ("describer", "timed_out", 1.0,
                                                                           budget.UNKNOWN)
    assert _events(root, "describe_failed") == [{"event": "describe_failed", "tick": 0, "reason": "timed_out",
                                                 "cost_usd": 1.0}]
    assert [q.reason for q in state.open_questions(load(root, TASK_ID))] == ["unknown_spend"]
    assert load(root, TASK_ID).tick == 1 and task.delivered is None


def test_a_runner_exception_in_the_node_leaves_the_tick_s_other_work_saved(env: tuple[Root, Path]):
    root, workspace = env
    scripted = ScriptedRunner([_rest("The rest is saved.")], [])

    def breaks(argv: list[str], stdin: str | None, cwd: Path, timeout: int) -> RunResult:
        if ScriptedRunner.seat(argv) == "describer":
            raise RuntimeError("the describer's process could not start")
        return scripted(argv, stdin, cwd, timeout)

    lines: list[str] = []
    task = beat.run_tick(_session(root, workspace), Caps(), root, breaks, echo=lines.append)
    saved = load(root, TASK_ID)
    assert (saved.tick, saved.standing, [m.kind for m in saved.moves], saved.awaiting_thought) == (
        1, "The rest is saved.", ["rest"], True)
    assert saved.fired.walked[-1:] == ["close"] and lines == ["tick 1: thinker m1 rest; awaiting a thought ($0.10)"]
    assert _events(root, "describe_failed") == [{"event": "describe_failed", "tick": 0, "reason": "error",
                                                 "error": "RuntimeError", "cost_usd": 1.0}]
    assert saved.delivered is None and saved.calls[-1].outcome == "interrupted" and task.terminal is None
    assert [e["event"] for e in state.read_log(root, TASK_ID)][-1] == "fired"  # the walk ended whole


def test_a_missing_seat_prompt_fails_the_node_before_any_call(env: tuple[Root, Path]):
    root, workspace = env
    root.describer_prompt.unlink()
    runner = ScriptedRunner([_rest()], [])
    task = beat.run_tick(_session(root, workspace), Caps(), root, runner)
    assert [ScriptedRunner.seat(argv) for argv, _, _, _ in runner.calls] == ["director"]
    assert [c.seat for c in task.calls] == ["director"] and load(root, TASK_ID).tick == 1
    assert _events(root, "describe_failed") == [{"event": "describe_failed", "tick": 0, "reason": "error",
                                                 "error": "FileNotFoundError", "cost_usd": 0.0}]


def test_an_interruption_during_the_describer_call_books_its_cap_and_propagates(env: tuple[Root, Path]):
    root, workspace = env
    scripted = ScriptedRunner([_rest()], [])

    def stop(argv: list[str], stdin: str | None, cwd: Path, timeout: int) -> RunResult:
        if ScriptedRunner.seat(argv) == "describer":
            raise KeyboardInterrupt
        return scripted(argv, stdin, cwd, timeout)

    with pytest.raises(KeyboardInterrupt):
        beat.run_tick(_session(root, workspace), Caps(), root, stop)
    saved = load(root, TASK_ID)
    assert (saved.calls[-1].seat, saved.calls[-1].outcome, saved.calls[-1].booked) == ("describer", "interrupted", True)
    assert saved.cost_usd == pytest.approx(1.1) and saved.tick == 0  # booked before the stop; the tick is not counted
    assert [e["seat"] for e in _events(root, "interrupted")] == ["describer"] and _events(root, "describe_failed") == []


def test_the_snapshot_and_a_lobby_record_read_both_carry_delivered(env: tuple[Root, Path]):
    root, workspace = env
    task = beat.run_tick(_session(root, workspace), Caps(), root, ScriptedRunner([_rest()], [], describer=[
        _described()]))
    snap = console.snapshot(task, Caps(), live=False)
    assert snap["delivered"] == asdict(task.delivered) and snap["delivered"]["text"] == FOUR
    assert snap["prices"]["describer"] is None  # priced from its model, like every seat: Caps() pins no price
    read = lobby.Lobby(root).session(TASK_ID)
    assert read["delivered"] == json.loads(json.dumps(asdict(load(root, TASK_ID).delivered)))
    assert console.snapshot(Task("t", "g", "/w"), Caps(), live=False)["delivered"] is None
    opus = {"input": 5.0, "output": 25.0, "cache_read": 0.5, "cache_creation": 10.0}
    assert console.prices(Caps(prices={"claude-opus-5": opus}))["describer"] == opus


def test_delivered_round_trips_and_a_record_without_it_loads_with_none(root: Root, clone: Path):
    task = _record(clone)
    task.delivered = _summary(task)
    assert from_json(state.to_json(task)) == task
    raw = json.loads(state.to_json(task))
    del raw["delivered"]
    assert from_json(json.dumps(raw)).delivered is None


EVIDENCE = sorted((REPO / "evidence").glob("*/task.json"))  # runs 1–6 and sessions 7–11, when the tree has them


def test_eleven_evidence_records_are_there_to_load():
    if not EVIDENCE:
        pytest.skip("the receipts are not in this tree (withheld from the public mirror)")
    assert len(EVIDENCE) == 11


@pytest.mark.parametrize("source", EVIDENCE, ids=[path.parent.name for path in EVIDENCE])
def test_each_evidence_record_loads_unchanged_and_keeps_its_delivered(source: Path):
    """A record from before the field has no `delivered`; it loads with None and its snapshot carries null. The
    think-5 record (2026-11-08, the first live session with the describer) carries one; it loads as written and the
    snapshot hands its text through. Every other field reads as it did. Read, never written: its bytes are the same
    after."""
    before = source.read_bytes()
    raw = json.loads(before)
    task = from_json(before.decode("utf-8"))
    assert task.id == raw["id"] and task.cost_usd == raw["cost_usd"]
    assert len(task.calls) == len(raw.get("calls", [])) and len(task.units) == len(raw.get("units", []))
    shown = console.snapshot(task, Caps(), live=False)["delivered"]
    if "delivered" in raw:
        assert task.delivered is not None and task.delivered.text == raw["delivered"]["text"]
        assert shown is not None and shown["text"] == raw["delivered"]["text"]
    else:
        assert task.delivered is None and shown is None
    assert source.read_bytes() == before


def test_the_dry_think_scenario_walks_describe_in_every_tick_and_ends_with_delivered(tmp_path: Path):
    root = Root(tmp_path / "brain")
    root.path.mkdir()
    for name in dry.SEED_FILES:
        shutil.copy2(REPO / "brain" / "protean" / name, root.path / name)
    task, _ = dry.run_scenario("think", root, make_workspace(tmp_path / "ws"), dry.scenario_runner("think"),
                               lambda _: None)
    walks = [e["walked"] for e in state.read_log(root, task.id) if e["event"] == "fired"]
    assert walks and all(walk[-1] == "close" for walk in walks)
    saved = load(root, task.id)
    assert saved.delivered is not None and saved.delivered.tick == saved.tick == len(walks)
    assert [e["tick"] for e in state.read_log(root, task.id) if e["event"] == "described"] == list(range(len(walks)))


# --- the review's fix batch (2026-11-08) ---


def test_the_describer_s_call_time_adds_nothing_to_active_seconds(env: tuple[Root, Path], clock):
    """A 60 s describer call, as the scripted clock reads it, accrues no allowance: only the thinker's 30 s count, and
    a describer call that fails after 60 s counts nothing either."""
    root, workspace = env
    scripted = ScriptedRunner([_rest("One."), _rest("Two.")], [])

    def timed(argv: list[str], stdin: str | None, cwd: Path, timeout: int) -> RunResult:
        seat = ScriptedRunner.seat(argv)
        clock.now += {"director": 30.0, "describer": 60.0}[seat]
        if seat == "describer" and len(scripted.calls) > 2:
            raise RuntimeError("the second describer call fails after its minute")
        return scripted(argv, stdin, cwd, timeout)

    task = beat.run_tick(_session(root, workspace), Caps(), root, timed)
    assert task.active_seconds == 30.0 and load(root, TASK_ID).active_seconds == 30.0
    assert task.delivered is not None  # the call ran its 60 s and landed
    task.awaiting_thought = False
    task = beat.run_tick(task, Caps(), root, timed)
    assert task.active_seconds == 60.0 and [e["reason"] for e in _events(root, "describe_failed")] == ["error"]


def test_budget_left_usd_is_the_allowance_less_the_counted_spend():
    """The thinker is told what it may still spend: the reader's and the describer's spend never count, so they never
    shrink the number (the session's ruling, 2026-11-08)."""
    booked = [Call("c1", "director", 1, 2.0, outcome="ok", charge_usd=1.0, booked=True),
              Call("c2", "reader", 1, 1.5, outcome="ok", charge_usd=0.5, booked=True),
              Call("c3", "describer", 1, 1.0, outcome="ok", charge_usd=0.7, booked=True)]
    task = Task(TASK_ID, "g", "/tmp/ws", calls=booked, cost_usd=2.2)
    caps = Caps(max_usd=10.0)
    message = director.thinker_message(task, caps, [])
    assert message["budget_left_usd"] == round(budget.allowance(task, caps) - budget.counted_usd(task), 2) == 9.0


def test_a_stat_over_its_bound_and_a_long_path_list_are_cut_and_cut_is_true(clone: Path):
    task = _record(clone)
    files = {f"area/a_rather_long_directory_name/file_number_{n:04d}_with_a_long_name.txt": f"{n}\n"
             for n in range(400)}
    task.accepted = _commit(clone, BRANCH, files)
    found = describer.extract(task)
    stat = found.text.split("## Stat\n\n```\n", 1)[1].split("\n```", 1)[0]
    assert len(stat.encode()) <= describer.STAT_BOUND == 16384 and found.cut
    assert "The stat is cut at 16384 bytes of " in found.text
    task_row = next(line for line in found.text.splitlines() if line.startswith(f"- {BRANCH} at "))
    assert task_row.endswith(", and 201 more") and task_row.count(", ") == 200  # a.txt and 400 files: 200 listed


def test_the_patch_section_of_a_latin_1_patch_is_at_most_65536_bytes_of_utf_8(clone: Path):
    """The bound is on the text the seat receives: each Latin-1 byte reads as U+FFFD, three bytes, so a patch under
    64 KiB of raw bytes is still cut."""
    task = _record(clone)
    latin = b"".join(b"caf\xe9 cr\xe8me br\xfbl\xe9e " + str(n).encode() + b"\n" for n in range(2500))
    task.accepted = _commit(clone, BRANCH, {"menu.txt": latin})
    found = describer.extract(task)
    patch = found.text.split("```diff\n", 1)[1].split("\n```", 1)[0]
    raw = subprocess.run(["git", "diff", f"{_git(clone, 'rev-parse', 'HEAD')}..{task.accepted}"], cwd=clone,
                         capture_output=True, check=True).stdout
    assert len(raw) < 65536 < len(raw.decode("utf-8", "replace").encode())  # under the bound raw, over it read
    assert len(patch.encode()) <= 65536 and found.cut and "\ufffd" in patch
    assert len(describer.message(found).split("```diff\n", 1)[1].split("\n```", 1)[0].encode()) <= 65536


def test_a_rejected_attempt_that_leaves_a_unit_pending_shows_as_changed(clone: Path):
    task = _record(clone)
    task.delivered = _summary(task)
    unit = task.units[1]
    unit.attempts, unit.summary = 1, "wrote b.txt [grade: p1 file_exists: missing: b.txt]"  # still pending
    text = describer.extract(task).text
    assert ("- u-2 · pending · not integrated · attempts 1 · write b.txt · last attempt: wrote b.txt [grade: p1 "
            "file_exists: missing: b.txt]") in text
    assert describer.fingerprint(task)["units"]["u-2"] == ["pending", False, 1]


def _tick(task: Task, root: Root, runner: Any, caps: Caps | None = None) -> beat.Tick:
    task.fired = Fired(tick=task.tick, walk="walk-1")
    return beat.Tick(task, caps or Caps(), root, runner, lambda _: None)


def test_a_task_move_s_outcome_is_current_in_the_extract_the_seat_receives(env: tuple[Root, Path]):
    root, workspace = env
    unit = Unit("u-1", "write a.txt", [Predicate("file_exists", {"path": "a.txt"})], "passed", 1)
    task = _session(root, workspace, units=[unit],
                    moves=[Move("m1", "task", "task u-1", 0.2, "u-1 pending", units=["u-1"])])
    runner = ScriptedRunner([], [], describer=[_described()])
    beat._describe(_tick(task, root, runner))
    (_argv, stdin, _, _), = runner.calls
    assert "- m1 task · u-1 passed · task u-1" in stdin and task.delivered.seen["moves"] == {"m1": "u-1 passed"}


def test_a_think_that_lands_while_the_extract_is_built_is_in_both_the_text_and_seen_or_in_neither(
    clone: Path, monkeypatch: pytest.MonkeyPatch
):
    """The record's sections and the fingerprint are built under the state lock a console think lands under: a think
    that tries to land between them waits, so `seen` never counts a thought the text does not show."""
    task, landed = _record(clone), threading.Event()
    real_delta = describer._delta

    def think() -> None:
        with state.LOCK:
            task.thoughts.append(Thought("a late thought", "2026-11-08T10:09:00+00:00"))
        landed.set()

    def delta(*args: Any) -> list[str]:
        lines = real_delta(*args)
        threading.Thread(target=think, daemon=True).start()
        assert not landed.wait(0.2)  # it waits on the lock the build holds
        return lines

    monkeypatch.setattr(describer, "_delta", delta)
    found = describer.extract(task)
    assert landed.wait(5)  # it lands once the build lets the lock go
    shown = sum(line.startswith("- thought ") for line in found.text.splitlines())
    assert found.seen["thoughts"] == shown == 2 and len(task.thoughts) == 3
    monkeypatch.setattr(describer, "_delta", real_delta)
    task.delivered = describer.summary(found, FOUR, "", 5, 0.05, 0.05)
    assert "- thought 3: a late thought" in describer.extract(task).text  # the next call shows it


def test_a_stop_during_the_describer_call_parks_the_record_through_the_drive(env: tuple[Root, Path]):
    root, workspace = env
    scripted = ScriptedRunner([_rest()], [])

    def stop(argv: list[str], stdin: str | None, cwd: Path, timeout: int) -> RunResult:
        if ScriptedRunner.seat(argv) == "describer":
            raise KeyboardInterrupt
        return scripted(argv, stdin, cwd, timeout)

    with pytest.raises(KeyboardInterrupt):
        beat.run("g", workspace, root, Caps(), stop, unattended=0.0, notify=None)
    saved = state.current(root)
    assert (saved.terminal, saved.calls[-1].seat, saved.calls[-1].outcome) == ("interrupted", "describer",
                                                                               "interrupted")
    parked = [e for e in state.read_log(root, saved.id) if e["event"] == "parked"]
    assert [(e["hold"], e["on"]) for e in parked] == [("stop", "the operator")]


@pytest.mark.parametrize("make", ["missing", "no git"])
def test_an_extract_without_a_readable_workspace_says_so(tmp_path: Path, make: str):
    path = tmp_path / "ws"
    if make == "no git":
        path.mkdir()
        (path / "a.txt").write_text("a\n")
    task = Task(TASK_ID, "g", str(path), moves=[Move("m1", "rest", "rest", 0.1, "rested")])
    found = describer.extract(task)
    assert "base: none: the workspace could not be read" in found.text
    assert "No diff: the workspace could not be read." in found.text and "- m1 rest · rested" in found.text
    assert (found.base, found.tips, found.cut) == (None, [], False)


@pytest.mark.parametrize("entry, reason, cost, unknown", [
    ({"type": "result", "is_error": True, "subtype": budget.CAP_HIT, "total_cost_usd": 1.0, "session_id": "d"},
     "cap_hit", 1.0, False),
    ({"type": "result", "is_error": True, "subtype": "error_during_execution", "total_cost_usd": 0.2,
      "result": FOUR, "session_id": "d"}, "refused", 0.2, False),
    ({"stdout": "not a receipt"}, "no_receipt", 1.0, True),
], ids=["cap_hit", "refused", "no_receipt"])
def test_a_capped_a_refused_and_a_receipt_less_call_fail_through_the_node(env: tuple[Root, Path], entry: dict,
                                                                          reason: str, cost: float, unknown: bool):
    root, workspace = env
    task = beat.run_tick(_session(root, workspace), Caps(), root, ScriptedRunner([_rest()], [], describer=[entry]))
    assert _events(root, "describe_failed") == [{"event": "describe_failed", "tick": 0, "reason": reason,
                                                 "cost_usd": cost}]
    saved = load(root, TASK_ID)
    assert (saved.delivered, saved.tick, saved.calls[-1].seat, saved.calls[-1].charge_usd) == (None, 1, "describer",
                                                                                               cost)
    assert (saved.calls[-1].actual_usd == budget.UNKNOWN) is unknown
    assert [q.reason for q in state.open_questions(saved)] == (["unknown_spend"] if unknown else [])
    assert budget.counted_usd(task) == pytest.approx(0.1)  # the thinker's alone


def test_each_describe_event_carries_its_tick_and_walk(env: tuple[Root, Path]):
    """`described`, `describe_failed` and `describe_skipped` carry the `tick` and `walk` of the walk that logs them,
    as its `launch`, `call` and `fired` do; the record's `delivered.tick` is the tick the summary completes."""
    root, workspace = env
    caps = Caps(describer_max_usd=0.9)  # 0.30, then 0.20: 0.40 left, under the floor on the third tick
    runner = ScriptedRunner([_rest("One."), _rest("Two."), _rest("Three.")], [],
                            describer=[_described(0.3), _described(0.2, "no heads")])
    task = _session(root, workspace)
    for _ in range(3):
        task = beat.run_tick(task, caps, root, runner)
        task.awaiting_thought = False
    log = state.read_log(root, TASK_ID)
    names = ("described", "describe_failed", "describe_skipped")
    stamped = [(e["event"], e["tick"], e["walk"]) for e in log if e["event"] in names]
    walks = [(e["tick"], e["walk"]) for e in log if e["event"] == "fired"]
    assert stamped == [(name, tick, walk) for name, (tick, walk) in zip(names, walks)] and len(set(walks)) == 3
    assert [t for t, _ in walks] == [0, 1, 2]
    launches = [(e["tick"], e["walk"]) for e in log if e["event"] == "launch" and e["seat"] == "describer"]
    assert launches == walks[:2]
    assert load(root, TASK_ID).delivered.tick == 1  # the summary of the first walk completes tick 1
