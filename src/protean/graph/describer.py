"""The describer seat: one fresh model call per tick that writes, for the operator, what the session has delivered.

The brain builds the seat's whole input with no model (`extract`): the last summary, the thought record (always
whole), the thoughts, moves, units and questions that are new or changed since the last summary, the branches, and
the diff of `task/<task>` since the tip the last summary saw (the workspace's HEAD, `artifacts.base`, before the first
summary). The git reads use the workspace read-only. The extract is bounded: the stat at `STAT_BOUND` bytes, the patch
at `PATCH_BOUND` bytes and each branch's paths at `PATHS_BOUND`, and it says where it cut; the record's sections hold
only what the record holds. An explore branch gives its name and its paths only, never its patch: nothing graded it.

What changed is read against a small fingerprint the last summary stores (`fingerprint`, `Delivered.seen`): the
number of the operator's thoughts (they are only ever appended), each move's `outcome`, each unit's `status`,
`integrated` and `attempts`, and each question's `status` and whether it has an answer. An item is changed when it is new or its entry
differs. The first call has no fingerprint and takes the whole record.

The seat reads nothing itself: `claude -p` with no user settings, no MCP server, no directory, no tool (`--tools ""`),
json output, its own model, and its cap clipped to what its own session budget has left (`describer_max_usd`). Its
prompt is `describer.md` in the brain root. Its answer must carry the four bold heads (`HEADS`) in their order
(`blocks`); the text is kept whole. The call is recorded before launch like every seat's (`Call`, seat `describer`);
the describer node, a step of close (`beat.py`), books it and writes the record's `delivered`.
"""

from __future__ import annotations

import json
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from protean.graph import budget, console, worker
from protean.graph.budget import Caps
from protean.runner import NO_MCP, RunResult, usd_cap
from protean.state import LOCK, Delivered, Root, Task

HEADS = ("**Delivered.**", "**Where.**", "**Unplanned, landed.**", "**Open.**")
PATCH_BOUND = 65536  # bytes of the patch the extract carries (64 KiB); the rest is cut and `cut` is set
STAT_BOUND = 16384  # bytes of the stat it carries (16 KiB), cut the same way
PATHS_BOUND = 200  # paths listed for one branch; the rest is counted ("and N more")
STAT_WIDTH = "--stat=160"  # a fixed width, so the stat never follows the terminal's
DIFF_FLAGS = ("--no-color", "--no-ext-diff", "--no-textconv")
NONE = "(none)"
NONE_YET = "none yet"
SEAT_DIR = "describer"  # the call's working directory under the session's state: empty, read by nothing


@dataclass
class Extract:
    """The seat's input as text, with what the record keeps beside the summary it produces: the workspace's `base`, each
    branch's `tip` [{`branch`, `tip`}], whether the patch was `cut`, and the fingerprint the next call reads its
    delta against (`seen`)."""

    text: str
    base: str | None = None
    tips: list[dict[str, str]] = field(default_factory=list)
    cut: bool = False
    seen: dict[str, Any] = field(default_factory=dict)


def fingerprint(task: Task) -> dict[str, Any]:
    """What the next call's delta is read against: the thoughts' count, each move's outcome, each unit's status,
    whether it is integrated and its attempts (a rejected attempt leaves a unit pending, one attempt on), each
    question's status and whether it has an answer."""
    return {"thoughts": len(task.thoughts),
            "moves": {move.id: move.outcome for move in task.moves},
            "units": {unit.id: _unit_key(unit) for unit in task.units},
            "questions": {q.id: [q.status, q.answer is not None] for q in task.questions}}


def _unit_key(unit: Any) -> list[Any]:
    return [unit.status, unit.integrated, unit.attempts]


def _line(text: str) -> str:
    return " ".join(str(text).split())


def _bounded(data: bytes, bound: int) -> tuple[str, bool]:
    """`data` as text of at most `bound` bytes of UTF-8, and whether it was cut. A byte that is not UTF-8 is read as
    U+FFFD (three bytes), so the text is cut after the decode: the bound holds for what the seat receives."""
    text = data.decode("utf-8", "replace")
    encoded = text.encode("utf-8")
    if len(encoded) <= bound:
        return text, False
    return encoded[:bound].decode("utf-8", "ignore"), True


def _items(lines: list[str]) -> list[str]:
    return lines or [NONE]


def _record(task: Task) -> list[str]:
    """The thought record, always whole: the operator's thought, the standing, what is open, what they decided."""
    lines = ["# The thought record", "", "## Thought", "", task.thought or NONE, "", "## Standing", "",
             task.standing or NONE, "", "## Open", ""]
    lines += _items([f"- {item.id}: {_line(item.line)}" for item in task.open])
    lines += ["", "## Decided", ""]
    lines += _items([f"- think {d.think}: {_line(d.text)}" for d in task.decided])
    return lines


def _delta(task: Task, seen: dict[str, Any] | None, since: int | None) -> list[str]:
    """The operator's thoughts, the moves, the units and the questions that are new or changed since `seen`; every one
    when there is no `seen` (the first call)."""
    seen = seen or {}
    moves, units, questions = seen.get("moves", {}), seen.get("units", {}), seen.get("questions", {})
    head = "# The whole record (no summary yet)" if since is None else f"# What changed since tick {since}"
    lines = [head, "", "## The operator's thoughts", ""]
    lines += _items([f"- thought {n}: {_line(t.text)}" for n, t in enumerate(task.thoughts, 1)
                     if n > seen.get("thoughts", 0)])
    lines += ["", "## Moves", ""]
    lines += _items([f"- {m.id} {m.kind} · {_line(m.outcome) or 'no outcome yet'} · {_line(m.line)}"
                     for m in task.moves if moves.get(m.id) != m.outcome])
    lines += ["", "## Units", ""]
    lines += _items([f"- {u.id} · {u.status} · {'integrated' if u.integrated else 'not integrated'} · attempts "
                     f"{u.attempts} · {_line(u.intent)}" + (f" · last attempt: {_line(u.summary)}" if u.summary else "")
                     for u in task.units if units.get(u.id) != _unit_key(u)])
    lines += ["", "## Questions", ""]
    lines += _items([f"- {q.id} ({q.asker}) · {q.status} · {_line(q.text)}"
                     + (f" · answer: {_line(q.answer)}" if q.answer is not None else "")
                     for q in task.questions if questions.get(q.id) != [q.status, q.answer is not None]])
    return lines


def _branches(task: Task, found: dict[str, Any]) -> tuple[list[str], bool]:
    """The branches the session committed (`console.artifacts`): the task branch with its tip and paths, each landed
    explore by its name and paths only; at most `PATHS_BOUND` paths a branch, the rest counted. (The lines, whether a
    list was cut.)"""
    lines = ["# Branches", "", f"base: {found['base'] or 'none: the workspace could not be read'}", ""]
    rows, cut = [], False
    for branch in found["branches"]:
        listed, more = branch["paths"][:PATHS_BOUND], len(branch["paths"]) - PATHS_BOUND
        paths = ", ".join(listed) + (f", and {more} more" if more > 0 else "")
        cut = cut or more > 0
        if branch["branch"] == f"task/{task.id}":
            rows.append(f"- {branch['branch']} at {branch['tip']}: {paths}")
        else:
            rows.append(f"- {branch['branch']} (an explore, never graded): {paths}")
    return lines + _items(rows), cut


def _tip(workspace: Path, ref: str) -> str:
    try:
        return worker.git(["rev-parse", "--verify", "--quiet", f"{ref}^{{commit}}"], workspace).strip()
    except worker.WorkerError:
        return ""


def _diff(task: Task, base: str | None, tip: str, since: str | None) -> tuple[list[str], bool]:
    """The diff of `task/<task>` from `since` (the tip the last summary saw), else from `base`, to its `tip` now: the
    stat cut at `STAT_BOUND` bytes and the patch at `PATCH_BOUND` bytes of the text the seat receives; (the lines,
    whether either was cut). A branch that does not exist, a branch that has not moved, or a git failure is said in one
    line."""
    branch, workspace = f"task/{task.id}", Path(task.workspace)
    if base is None:
        return ["# The diff", "", "No diff: the workspace could not be read."], False
    if not tip:
        return ["# The diff", "", f"No diff: {branch} does not exist yet."], False
    start = since or base
    lines = [f"# The diff of {branch}, {start}..{tip}", ""]
    if start == tip:
        return lines + [f"No change: {branch} has not moved since {start}."], False
    try:
        stat = worker.git_bytes(["diff", *DIFF_FLAGS, STAT_WIDTH, f"{start}..{tip}"], workspace)
        patch = worker.git_bytes(["diff", *DIFF_FLAGS, f"{start}..{tip}"], workspace)
    except worker.WorkerError as exc:
        return lines + [f"No diff: git could not read it ({_line(str(exc))[:300]})."], False
    stat_text, stat_cut = _bounded(stat, STAT_BOUND)
    patch_text, patch_cut = _bounded(patch, PATCH_BOUND)
    lines += ["## Stat", "", "```", stat_text.rstrip("\n"), "```"]
    if stat_cut:
        lines += ["", f"The stat is cut at {STAT_BOUND} bytes of {len(stat)}; the rest is not shown."]
    lines += ["", "## Patch", "", "```diff", patch_text.rstrip("\n"), "```"]
    if patch_cut:
        lines += ["", f"The patch is cut at {PATCH_BOUND} bytes of {len(patch)}; the rest is not shown."]
    return lines, stat_cut or patch_cut


def extract(task: Task) -> Extract:
    """The seat's whole input, built with no model and the same bytes for the same record and workspace: the last
    summary (or "none yet"), the thought record, the delta since the last summary (`_delta`), the branches, and the
    diff since the tip the last summary saw (`_diff`). The record's sections and the fingerprint are built together
    under the state lock a console operation lands under, so a think or an answer that lands meanwhile is in both or
    in neither; the git reads run outside it. `cut` is true when any bound was hit: the patch, the stat, a branch's
    paths."""
    last, branch = task.delivered, f"task/{task.id}"
    found = console.artifacts(task)
    tip = _tip(Path(task.workspace), worker.accepted_ref(task)) if found["base"] is not None else ""
    tips = ([{"branch": branch, "tip": tip}] if tip else []) + [
        {"branch": b["branch"], "tip": b["tip"]} for b in found["branches"] if b["branch"] != branch]
    since = None
    if last is not None:
        since = next((t["tip"] for t in last.tips if t.get("branch") == branch), None)
    diff, diff_cut = _diff(task, found["base"], tip, since)
    branches, paths_cut = _branches(task, found)
    with LOCK:
        record = _record(task) + [""]
        record += _delta(task, last.seen if last is not None else None, last.tick if last is not None else None)
        seen = fingerprint(task)
    lines = ["# The last summary", "", last.text if last is not None else NONE_YET, ""] + record + [""]
    lines += branches + [""] + diff
    return Extract("\n".join(lines) + "\n", found["base"], tips, diff_cut or paths_cut, seen)


def message(found: Extract) -> str:
    """The seat's user message: the extract, as text."""
    return found.text


def seat_dir(root: Root, task: Task) -> Path:
    """The call's working directory: an empty folder under the session's state, created on need."""
    path = (root.state_dir(task.id) / SEAT_DIR).resolve()
    path.mkdir(parents=True, exist_ok=True)
    return path


def argv(task: Task, caps: Caps, root: Root) -> list[str]:
    """The describer call: no user settings, no MCP server, no directory, no tool (`--tools ""` leaves the seat with
    none), json output, the seat's model, its cap clipped to what its own budget has left, its prompt."""
    return [
        "claude", "-p", "--setting-sources", "", *NO_MCP, "--output-format", "json",
        "--max-budget-usd", usd_cap(caps.describer_call_usd, task, caps, describer=True),
        "--model", caps.describer_model, "--permission-mode", "dontAsk", "--tools", "",
        "--system-prompt", root.describer_prompt.read_text(encoding="utf-8"),
    ]


def blocks(text: str) -> str | None:
    """The answer, whole and stripped, when it carries the four heads (`HEADS`) in their order; else None."""
    at = -1
    for head in HEADS:
        at = text.find(head, at + 1)
        if at < 0:
            return None
    return text.strip()


def decode(res: RunResult) -> tuple[dict | None, str | None, str]:
    """(receipt, text, reason) from one run. The text is set only when a usable receipt's `result` carries the four
    blocks; the reason is then `ok`, else why not: `timed_out`, `no_receipt`, `cap_hit`, `refused` (the receipt says
    it is an error) or `shape` (no result text, or not the four heads in their order)."""
    if res.timed_out:
        return None, None, "timed_out"
    try:
        receipt = json.loads(res.stdout)
    except (json.JSONDecodeError, RecursionError):
        receipt = None
    if not isinstance(receipt, dict):
        return None, None, "no_receipt"
    if budget.cap_hit(receipt):
        return receipt, None, "cap_hit"
    if receipt.get("is_error"):
        return receipt, None, "refused"
    text = blocks(receipt["result"]) if isinstance(receipt.get("result"), str) else None
    return receipt, text, "ok" if text is not None else "shape"


def summary(found: Extract, text: str, created: str, tick: int, cost: float, total: float) -> Delivered:
    """The record's new `delivered`: the text, when and for which tick, what the extract read, and the spend."""
    return Delivered(text=text, created=created, tick=tick, base=found.base, tips=list(found.tips), cost_usd=cost,
                     total_usd=total, cut=found.cut, seen=found.seen)
