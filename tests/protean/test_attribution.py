"""The model's attribution in a candidate's commit messages (seen 2026-11-18): one repro test for each case, written
before the fix.

The worker seat is the `claude` CLI, and it adds an attribution of the model to each commit message that it writes: a
`Co-Authored-By:` trailer, a line with "Generated with" and "Claude Code", or a bare link to its session under
`https://claude.ai/code/`. The brain took the worker's commits as they were, so a pass carried the lines into
`task/<session>`, and the Land press would carry them into the project's own repository. The brain now cleans the
messages itself, in the workspace, before it reads the candidate (`worker.clean_attribution`).

Each test scripts its worker (`Committing`: each commit with its whole message, under a fixed author, committer and
dates), and none makes a model call (the shim on PATH fails any).
"""

from __future__ import annotations

import itertools
import json
import os
import re
import subprocess
from collections.abc import Callable
from pathlib import Path
from typing import Any

import pytest

from protean import beat, state
from protean.dry import ScriptedRunner, make_workspace
from protean.graph import worker
from protean.graph.budget import Caps
from protean.runner import RunResult
from protean.state import Root, Task

# The identity and the dates of each scripted commit: far from the clock of the test, so a rewrite that took a new date
# or a new name shows.
WORKER = {"GIT_AUTHOR_NAME": "The Worker", "GIT_AUTHOR_EMAIL": "worker@example.invalid",
          "GIT_AUTHOR_DATE": "2001-02-03T04:05:06+0100", "GIT_COMMITTER_NAME": "The Committer",
          "GIT_COMMITTER_EMAIL": "committer@example.invalid", "GIT_COMMITTER_DATE": "2002-03-04T05:06:07-0200"}
TRAILER = "Co-Authored-By: Claude Opus 5 <noreply@anthropic.com>"
GENERATED = "\U0001F916 Generated with [Claude Code](https://claude.com/claude-code)"
SESSION_LINK = "https://claude.ai/code/session_01ABCdefGHI"
# The test's own reading of an attribution line, kept apart from the code's: what must not reach `task/<session>`.
ATTRIBUTION = re.compile(r"^\s*co-authored-by:|generated with.*claude code|^\s*https://claude\.ai/code/\S*\s*$",
                         re.IGNORECASE)
IDENTITY = "--format=%an%x00%ae%x00%ad%x00%cn%x00%ce%x00%cd"
RECEIPT = {"type": "result", "is_error": False, "session_id": "dry-worker", "result": "done\nexit_code: 0",
           "total_cost_usd": 0.5}
STANDINGS = itertools.count(1)


def _git(cwd: Path | str, *args: str, data: str | None = None) -> str:
    return subprocess.run(["git", "-c", "commit.gpgsign=false", *args], cwd=cwd, input=data, capture_output=True,
                          text=True, check=True, env={**os.environ, **WORKER}).stdout.strip()


def _commit(repo: Path, files: dict[str, str], message: str) -> str:
    """One commit of `files` in `repo` with `message` exactly as given (no cleanup), under `WORKER`; its id."""
    for rel, text in files.items():
        (repo / rel).parent.mkdir(parents=True, exist_ok=True)
        (repo / rel).write_text(text, encoding="utf-8")
    _git(repo, "add", "-A")
    _git(repo, "commit", "--quiet", "--allow-empty", "--cleanup=verbatim", "-F", "-", data=message)
    return _git(repo, "rev-parse", "HEAD")


def commits(*made: tuple[dict[str, str], str]) -> Callable[[Path], None]:
    """A worker's act: each (files, message) committed in turn on the clone's branch."""
    def act(clone: Path) -> None:
        for files, message in made:
            _commit(clone, files, message)
    return act


class Committing(ScriptedRunner):
    """The scripted worker, whose entry is `{"act": <a function of the clone>}`: the act commits as a test says, then
    the call reports `exit_code: 0`. `made` keeps the tip that each call left in its clone."""

    def __init__(self, director: list[dict[str, Any]], worker_: list[dict[str, Any]]) -> None:
        super().__init__(director, worker_)
        self.made: list[str] = []

    def _work(self, entry: dict[str, Any], clone: Path) -> RunResult:  # type: ignore[override]
        entry["act"](clone)
        self.made.append(_git(clone, "rev-parse", "HEAD"))
        return RunResult(0, json.dumps(RECEIPT), "")


def _message(repo: Path | str, commit: str) -> str:
    """The commit's message, byte for byte: the raw object after its headers."""
    raw = subprocess.run(["git", "cat-file", "commit", commit], cwd=repo, capture_output=True, check=True).stdout
    return raw.partition(b"\n\n")[2].decode("utf-8")


def _range(repo: Path | str, base: str, tip: str) -> list[str]:
    """The commits of `base..tip`, oldest first."""
    return _git(repo, "rev-list", "--reverse", f"{base}..{tip}").split()


def _identities(repo: Path | str, base: str, tip: str) -> list[str]:
    """The author's and the committer's name, email and raw date of each commit of `base..tip`, oldest first."""
    return _git(repo, "log", "--reverse", "--date=raw", IDENTITY, f"{base}..{tip}").splitlines()


def _attributed(repo: Path | str, base: str, tip: str) -> list[str]:
    """Each line of a commit message in `base..tip` that is an attribution line, by the test's own reading."""
    return [line for commit in _range(repo, base, tip) for line in _message(repo, commit).splitlines()
            if ATTRIBUTION.search(line)]


def _reply(obj: dict, cost: float = 0.1) -> dict:
    if "state" not in obj:
        obj = {**obj, "state": {"standing": f"Standing {next(STANDINGS)}.", "open": []}}
    return {"type": "result", "is_error": False, "session_id": "s-1", "total_cost_usd": cost, "result": json.dumps(obj)}


@pytest.fixture
def ready(tmp_path: Path, root: Root, task: Task) -> tuple[Root, Task]:
    root.path.mkdir(parents=True)
    root.editor_prompt.write_text("# editor prompt\n")
    task.workspace = str(make_workspace(tmp_path / "ws"))
    return root, task


@pytest.fixture
def repo(tmp_path: Path) -> tuple[Path, str]:
    """A scratch repository on `main` with one seed commit, and that commit (the base of each range)."""
    path = make_workspace(tmp_path / "repo")
    return path, _git(path, "rev-parse", "HEAD")


# --- (a) a worker's commits: after the beat integrates the unit, task/<session> holds no attribution line ---

M1 = f"Add a.txt\n\nThe first file.\n\n{TRAILER}\n"
M2 = f"Add b.txt\n\nThe second file.\n\n{GENERATED}\n\nAnd a last line.\n"
M3 = f"Add c.txt\n\n{SESSION_LINK}\n\n{GENERATED}\n\n{TRAILER.lower()}\n"
CLEAN = ["Add a.txt\n\nThe first file.\n", "Add b.txt\n\nThe second file.\n\nAnd a last line.\n", "Add c.txt\n"]
THREE = {"id": "u-1", "intent": "write three files", "predicates": [
    {"kind": "file_exists", "args": {"path": "a.txt"}}, {"kind": "file_exists", "args": {"path": "b.txt"}},
    {"kind": "file_exists", "args": {"path": "c.txt"}}]}


def test_attribution_a_worker_s_commits_reach_the_task_branch_with_no_attribution_line(tmp_path: Path, root: Root):
    """The scripted worker commits three times, each message with attribution lines. After the beat integrates the
    unit, no commit of `task/<session>` holds one; the tree is the worker's, and so are the author, the committer and
    both dates of each commit. The candidate, the verdict's commit and the accepted tip are the rewritten tip."""
    root.path.mkdir(parents=True)
    root.thinker_prompt.write_text("m\n")
    root.editor_prompt.write_text("e\n")
    workspace = make_workspace(tmp_path / "ws")
    base = _git(workspace, "rev-parse", "HEAD")
    act = commits(({"a.txt": "A\n"}, M1), ({"b.txt": "B\n"}, M2), ({"c.txt": "C\n"}, M3))
    runner = Committing([_reply({"task": [THREE]}), _reply({"rest": True})], [{"act": act}])
    task = beat.run("three files", workspace, root, Caps(), runner)
    unit, (made,) = task.units[0], runner.made
    assert (unit.status, unit.integrated) == ("passed", True)
    tip = _git(workspace, "rev-parse", f"refs/heads/task/{task.id}")
    assert tip == unit.candidate == task.accepted == _git(workspace, "rev-parse", f"refs/heads/unit/{task.id}/u-1")
    assert _attributed(workspace, base, made) != [] and _attributed(workspace, base, tip) == []
    assert [_message(workspace, commit) for commit in _range(workspace, base, tip)] == CLEAN
    assert _git(workspace, "rev-parse", f"{tip}^{{tree}}") == _git(workspace, "rev-parse", f"{made}^{{tree}}")
    assert _identities(workspace, base, tip) == _identities(workspace, base, made)
    assert len(_identities(workspace, base, tip)) == 3
    (verdict,) = [e for e in state.read_log(root, task.id) if e["event"] == "verdict"]
    assert (verdict["status"], verdict["commit"]) == ("passed", tip)


def test_attribution_the_worker_s_candidate_is_clean_and_its_clone_is_not_touched(ready: tuple[Root, Task]):
    """At the worker: the candidate read in the workspace has the clean messages and the editor's tree, what changed is
    the same, and the editor's clone stays clean on its own commit (the brain never writes into the editor's `.git`)."""
    root, task = ready
    workspace = Path(task.workspace)
    base = _git(workspace, "rev-parse", "HEAD")
    runner = Committing([], [{"act": commits(({"a.txt": "first\n"}, M1))}])
    res = worker.run_unit(task, task.units[0], Caps(), root, runner)
    (made,) = runner.made
    assert (res.delivered, res.delivery_note, res.changed) == (True, "", ["a.txt"])
    assert res.candidate != made and _message(workspace, res.candidate) == CLEAN[0]
    assert _git(workspace, "rev-parse", f"{res.candidate}^{{tree}}") == _git(workspace, "rev-parse", f"{made}^{{tree}}")
    assert _git(workspace, "rev-parse", f"refs/heads/{res.branch}") == res.candidate
    assert _git(res.clone, "status", "--porcelain") == "" and _git(res.clone, "rev-parse", "HEAD") == made
    assert _attributed(workspace, base, res.candidate) == [] and "[" not in res.summary


# --- (c) a range with no attribution line keeps its commit ids ---


def test_attribution_a_range_with_no_attribution_line_keeps_its_commit_ids(repo: tuple[Path, str]):
    path, base = repo
    _git(path, "checkout", "--quiet", "-b", "unit/t/u-1")
    first = _commit(path, {"a.txt": "A\n"}, "Add a.txt\n\nCo-authored work is not a trailer here.\n")
    second = _commit(path, {"b.txt": "B\n"},
                     "Add b.txt\n\nGenerated with care.\n\nhttps://example.com/claude.ai/code/\n")
    cleaned = worker.clean_attribution(path, base, "unit/t/u-1", "u-1: two files")
    assert (cleaned.tip, cleaned.rewritten, cleaned.left) == (second, 0, "")
    assert _range(path, base, "unit/t/u-1") == [first, second]


# --- (d) a range that cannot be rewritten safely is left as it is, and the return says so ---


def test_attribution_a_range_with_a_merge_commit_is_left_as_it_is_and_the_return_says_so(repo: tuple[Path, str]):
    path, base = repo
    _git(path, "checkout", "--quiet", "-b", "side")
    _commit(path, {"s.txt": "S\n"}, f"Add s.txt\n\n{TRAILER}\n")
    _git(path, "checkout", "--quiet", "-b", "unit/t/u-1", base)
    _commit(path, {"m.txt": "M\n"}, f"Add m.txt\n\n{TRAILER}\n")
    _git(path, "merge", "--quiet", "--no-ff", "--no-edit", "side")
    tip = _git(path, "rev-parse", "HEAD")
    before = _range(path, base, tip)
    cleaned = worker.clean_attribution(path, base, "unit/t/u-1", "u-1: a merge")
    assert (cleaned.tip, cleaned.rewritten) == (tip, 0) and "merge commit" in cleaned.left
    assert _git(path, "rev-parse", "refs/heads/unit/t/u-1") == tip and _range(path, base, tip) == before


def test_attribution_a_base_that_is_not_an_ancestor_is_left_as_it_is_and_the_return_says_so(repo: tuple[Path, str]):
    path, base = repo
    _git(path, "checkout", "--quiet", "--orphan", "unit/t/u-1")
    tip = _commit(path, {"o.txt": "O\n"}, f"Add o.txt\n\n{TRAILER}\n")
    cleaned = worker.clean_attribution(path, base, "unit/t/u-1", "u-1: an orphan")
    assert (cleaned.tip, cleaned.rewritten) == (tip, 0) and "not an ancestor" in cleaned.left
    assert _git(path, "rev-parse", "refs/heads/unit/t/u-1") == tip


def test_attribution_a_worker_s_merge_is_not_cleaned_and_the_attempt_carries_one_line(ready: tuple[Root, Task]):
    """At the worker: a range that cannot be rewritten never fails the attempt; the attempt's summary carries the one
    line that says why the lines stay."""
    root, task = ready

    def merged(clone: Path) -> None:
        branch = _git(clone, "branch", "--show-current")
        _git(clone, "checkout", "--quiet", "-b", "side")
        _commit(clone, {"s.txt": "S\n"}, f"Add s.txt\n\n{TRAILER}\n")
        _git(clone, "checkout", "--quiet", branch)
        _commit(clone, {"a.txt": "A\n"}, f"Add a.txt\n\n{TRAILER}\n")
        _git(clone, "merge", "--quiet", "--no-ff", "--no-edit", "side")

    runner = Committing([], [{"act": merged}])
    res = worker.run_unit(task, task.units[0], Caps(), root, runner)
    (made,) = runner.made
    assert (res.delivered, res.delivery_note, res.candidate) == (True, "", made)
    assert "merge commit" in res.summary


# --- (e) a message of only attribution lines becomes the unit's id and intent in one line ---


def test_attribution_a_message_of_only_attribution_lines_becomes_the_unit_s_id_and_intent(ready: tuple[Root, Task]):
    root, task = ready
    task.units[0].intent = "write a.txt\nwith one line"
    runner = Committing([], [{"act": commits(({"a.txt": "A\n"}, f"{TRAILER}\n\n{SESSION_LINK}\n\n{GENERATED}\n"))}])
    res = worker.run_unit(task, task.units[0], Caps(), root, runner)
    assert res.delivered and _message(task.workspace, res.candidate) == "u1: write a.txt with one line\n"


# --- the rules of the lines ---


@pytest.mark.parametrize("message, clean", [
    (f"Fix it\n\n{TRAILER}\n", "Fix it\n"),
    ("Fix it\n\nCO-AUTHORED-BY: someone <s@example.invalid>\n", "Fix it\n"),
    (f"Fix it\n\nBody.\n\n\n{GENERATED}\n\n\nMore.\n", "Fix it\n\nBody.\n\nMore.\n"),
    (f"Fix it\n\n\nA run of two blank lines that no removal left.\n\n{TRAILER}\n\n\n",
     "Fix it\n\n\nA run of two blank lines that no removal left.\n"),
    ("Fix it\nGenerated with Claude Code\nNext line.\n", "Fix it\nNext line.\n"),
    (f"{TRAILER}\n\nFix it\n", "Fix it\n"),
    (f"Fix it\n\n  {SESSION_LINK}  \n", "Fix it\n"),
    (f"Fix it\n\nsee {SESSION_LINK}\n", None),
    ("Fix it\n\nGenerated with a script.\n", None),
    ("Fix it\n\nhttps://claude.ai/chat/abc\n", None),
], ids=["trailer", "trailer in capitals", "a removal between two runs", "an old run stays", "no blank line",
        "a removal at the start", "a bare link with spaces", "a link inside text stays", "generated alone stays",
        "a link elsewhere stays"])
def test_attribution_the_lines_that_go_and_the_blank_lines_that_the_removal_leaves(message: str, clean: str | None):
    cleaned = worker.clean_message(message.encode("utf-8"), "u-1: the fallback")
    assert cleaned == (clean.encode("utf-8") if clean is not None else None)


def test_attribution_an_empty_result_is_the_fallback_in_one_line_and_never_empty():
    assert worker.clean_message(f"{TRAILER}\n\n\n".encode(), "u-1:  the\n fallback ") == b"u-1: the fallback\n"
    assert worker.clean_message(f"{GENERATED}\n".encode(), "u-1") == b"u-1\n"
