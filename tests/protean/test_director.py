"""The director seat in its thinker role: argv and seat cwd, mint-then-resume, the one retry, the call floor, a status
it cannot set, the receipt-less and capped calls, an unchanged standing returned at once, and the `task` move's units
decoded by the plan's own validation (needs, retain, a cut-off reply)."""

from __future__ import annotations

import json
import re
from pathlib import Path

import pytest

from protean.dry import REPO, ScriptedRunner
from protean.graph import director, reader, worker
from protean.graph.budget import Caps
from protean.runner import RunResult
from protean.state import Predicate, Root, Task

UNIT = {"id": "u-2", "intent": "write b.txt", "predicates": [{"kind": "file_exists", "args": {"path": "b.txt"}}]}
STATE = {"standing": "b.txt is planned.", "open": []}
PROMPT = REPO / "brain" / "protean" / "thinker.md"


def _reply(obj: object, cost: float = 0.25, session: str = "sess-1") -> dict:
    text = obj if isinstance(obj, str) else json.dumps(obj)
    return {"type": "result", "is_error": False, "session_id": session, "total_cost_usd": cost, "result": text}


def _task_move(*units: dict, standing: str = STATE["standing"]) -> dict:
    return {"task": list(units), "state": {**STATE, "standing": standing}}


@pytest.fixture
def seeded(root: Root) -> Root:
    root.path.mkdir(parents=True)
    root.thinker_prompt.write_text("# thinker prompt\n")
    return root


def test_a_thinker_call_within_the_hour_resumes_its_session_and_a_cold_one_starts_fresh(seeded: Root, task: Task):
    """2026-10-22 (the operator: the session owns its short-term memory): a call under an hour after the last resumes
    the seat's session; after that it starts fresh on the record. The user's MCP servers are off on every call."""
    runner = ScriptedRunner([_reply(_task_move(UNIT)), _reply({"rest": True, "state": {**STATE, "standing": "x."}})],
                            [])
    first = director.next_move(task, Caps(), seeded, runner)
    assert first.session_id == "sess-1" and first.kind == "task" and first.cost_usd == 0.25
    assert [u.id for u in first.move.units] == ["u-2"] and first.move.standing == "b.txt is planned."
    argv, stdin, cwd, timeout = runner.calls[0]
    assert argv == [
        "claude", "-p", "--setting-sources", "", "--strict-mcp-config", "--mcp-config", '{"mcpServers":{}}',
        "--output-format", "json", "--max-budget-usd", "2.00", "--model", "claude-opus-5",
        "--permission-mode", "dontAsk", "--tools", "Read", "Grep", "Glob", "--allowedTools", "Read", "Grep", "Glob",
        "--add-dir", "/tmp/ws", "--system-prompt", "# thinker prompt\n",
    ]
    assert cwd == seeded.seat_dir(task.id) and cwd.is_dir() and timeout == 300
    message = json.loads(stdin)
    assert (message["thought"], message["units"][0]["id"], message["budget_left_usd"], message["notes"]) == (
        "make a.txt", "u1", 25.0, [])
    task.director_session, task.standing = first.session_id, first.move.standing
    assert task.director_called_at and director.warm(task)  # the first call just returned: a warm stretch
    assert director.next_move(task, Caps(), seeded, runner).kind == "rest"
    argv2, _, cwd2, _ = runner.calls[1]
    assert argv2[-4:] == ["--resume", "sess-1", "--system-prompt", "# thinker prompt\n"] and cwd2 == cwd
    task.director_called_at = "2026-10-22T00:00:00+00:00"  # a cold stretch: the next call is a fresh session
    assert not director.warm(task)
    runner.director.append(_reply({"rest": True, "state": {**STATE, "standing": "y."}}))
    director.next_move(task, Caps(), seeded, runner)
    assert "--resume" not in runner.calls[2][0] and runner.calls[2][0] == argv


def test_a_malformed_reply_is_retried_once_then_becomes_the_runtime_s_question(seeded: Root, task: Task):
    runner = ScriptedRunner([_reply("Let us start with a.txt."), _reply({"task": [], "state": STATE}, cost=0.5)], [])
    reply = director.next_move(task, Caps(), seeded, runner)
    assert len(runner.calls) == 2 and reply.cost_usd == 0.75 and reply.move is None and reply.kind == "invalid"
    assert reply.question == "The thinker returned an invalid reply twice: units must be a non-empty list"
    assert "Your previous answer was rejected:\n- the reply holds no JSON object" in runner.calls[1][1]
    assert runner.calls[1][0][-4:-2] == ["--resume", "sess-1"]  # the retry resumes: seconds old, a warm stretch


def test_the_retry_recovers_a_misspelled_predicate(seeded: Root, task: Task):
    bad = _task_move({**UNIT, "predicates": [{"kind": "exit_code", "args": {"expected": 0}}]})
    fenced = "Move:\n```json\n" + json.dumps(_task_move(UNIT)) + "\n```"
    runner = ScriptedRunner([_reply(bad), _reply(fenced)], [])
    reply = director.next_move(task, Caps(), seeded, runner)
    assert [u.id for u in reply.move.units] == ["u-2"] and reply.question is None
    assert "unit 'u-2': p1 exit_code: unknown arg 'expected'" in runner.calls[1][1]


def test_calls_are_clipped_to_what_is_left_and_no_retry_goes_below_the_floor(seeded: Root, task: Task):
    task.cost_usd = 24.0
    runner = ScriptedRunner([_reply("no move here", cost=0.6)], [])
    reply = director.next_move(task, Caps(), seeded, runner)
    argv = runner.calls[0][0]
    assert argv[argv.index("--max-budget-usd") + 1] == "1.00" and len(runner.calls) == 1
    assert (reply.stop, reply.errors, reply.kind) == (
        "max_usd: remaining $0.40 below the $0.50 call floor", ["the reply holds no JSON object"], "stopped")
    assert reply.cost_usd == 0.6 and reply.question is None


def test_a_status_carried_in_a_task_move_is_ignored(seeded: Root, task: Task):
    claimed = {**UNIT, "status": "passed", "attempts": 3, "summary": "already done", "branch": "main"}
    reply = director.next_move(task, Caps(), seeded, ScriptedRunner([_reply(_task_move(claimed))], []))
    (unit,) = reply.move.units
    assert (unit.status, unit.attempts, unit.summary, unit.branch) == ("pending", 0, "", None)


def test_a_unit_s_summary_for_the_operator_is_kept_stripped_and_never_required(seeded: Root, task: Task):
    """The operator's plain sentence beside the editor's intent is optional, so a move without one decodes as
    every plan before it did; it lands in `plain_summary`, never in the worker's `summary`."""
    plain = {**UNIT, "summary": "  Adds b.txt so the demo has a second file.  "}
    bare, odd = {**UNIT, "id": "u-3"}, {**UNIT, "id": "u-4", "summary": None}
    reply = director.next_move(task, Caps(), seeded, ScriptedRunner([_reply(_task_move(plain, bare, odd))], []))
    assert (reply.kind, reply.errors) == ("task", [])
    assert [(u.id, u.plain_summary, u.summary) for u in reply.move.units] == [
        ("u-2", "Adds b.txt so the demo has a second file.", ""), ("u-3", "", ""), ("u-4", "", "")]


def test_an_unchanged_standing_comes_back_at_once_unadmitted_and_unretried(seeded: Root, task: Task):
    """the call returns the reply marked `unchanged`, with no retry and no admission, so no
    reader is paid for a move the beat will not act on."""
    task.standing = STATE["standing"]
    admitted: list[list[str]] = []
    runner = ScriptedRunner([_reply(_task_move(UNIT))], [])
    reply = director.next_move(task, Caps(), seeded, runner, admit=lambda units, spent: admitted.append(units) or [])
    assert (reply.kind, reply.unchanged, reply.move.kind, len(runner.calls), admitted) == (
        "no_progress", True, "task", 1, [])


@pytest.mark.parametrize("stdout, timed_out, why", [
    ("", True, "the call timed out after 300s"),
    ("Error: not logged in", False, "stdout was not one JSON object (exit 1): "),
])
def test_timeouts_and_garbage_leave_no_receipt_so_the_cap_counts_and_nothing_is_retried(
    seeded: Root, task: Task, stdout: str, timed_out: bool, why: str
):
    calls = []
    def runner(argv, stdin, cwd, timeout):
        calls.append(argv)
        return RunResult(-9 if timed_out else 1, stdout, "", timed_out)
    reply = director.next_move(task, Caps(), seeded, runner)
    assert len(calls) == 1 and reply.kind == "unreceipted" and reply.unreceipted == why
    assert reply.cost_usd == pytest.approx(2.0) and reply.question is None


def test_a_confirmed_cap_hit_is_never_retried_and_names_its_cap_and_constraint(seeded: Root, task: Task):
    calls = []
    def runner(argv, stdin, cwd, timeout):
        calls.append(argv)
        return RunResult(1, '{"is_error": true, "subtype": "error_max_budget_usd", "total_cost_usd": 2.05}', "")
    reply = director.next_move(task, Caps(), seeded, runner)
    assert len(calls) == 1 and reply.kind == "ceiling" and reply.question is None and reply.cost_usd == 2.05
    assert reply.ceiling == {"seat": "director", "call": "c1", "cap_usd": 2.0, "bound_by": "per_call_limit",
                             "per_call_limit_usd": 2.0, "task_left_usd": 25.0, "charged_usd": 2.05,
                             "subtype": "error_max_budget_usd"}
    task.cost_usd = 24.25
    assert director.next_move(task, Caps(), seeded, runner).ceiling["bound_by"] == "task_budget" and len(calls) == 2
    assert calls[1][calls[1].index("--max-budget-usd") + 1] == "0.75"


def test_a_call_with_no_receipt_is_charged_its_clipped_cap_and_never_retried(seeded: Root, task: Task):
    task.cost_usd = 24.0
    calls: list[list[str]] = []
    def timeout(argv, *_):
        calls.append(argv)
        return RunResult(-9, "", "", True)
    reply = director.next_move(task, Caps(), seeded, timeout)
    assert (reply.cost_usd, reply.kind, len(calls)) == (1.0, "unreceipted", 1)
    assert reply.unreceipted == "the call timed out after 300s"
    (record,) = task.calls
    assert (record.outcome, record.charge_usd, record.actual_usd) == ("timed_out", 1.0, "UNKNOWN")


def test_the_message_carries_the_attempt_cap_the_prompt_names(task: Task):
    assert director.thinker_message(task, Caps(max_attempts_per_unit=3), [])["max_attempts_per_unit"] == 3
    prompt = PROMPT.read_text()
    assert "`max_attempts_per_unit`" in prompt and "fails twice" not in prompt


def _decode(obj: object, task: Task):
    return director.decode_move(obj if isinstance(obj, str) else json.dumps(obj), task)


@pytest.mark.parametrize("units, error", [
    ([UNIT, UNIT], "id is already used"),
    ([{**UNIT, "id": "u1"}], "id is already used"),
    ([{**UNIT, "id": "../escape"}], "id must match"),
    ([{**UNIT, "predicates": []}], "a unit needs at least one predicate"),
    ([{**UNIT, "predicates": [{"kind": "file_exists"}]}], "predicates must be a list"),
])
def test_decode_rejects_bad_units_in_a_task_move(task: Task, units: list, error: str):
    reply, errors = _decode(_task_move(*units), task)
    assert reply is None and any(error in e for e in errors), errors


# live-2 (2026-09-27): the director twice ended a valid plan one `}` short; the decoder then took the
# first nested object that parsed (a unit) and reported "carried none", so the retry was told the wrong error.
TRUNCATED = ('{"task": [{"id": "u-2", "intent": "write b.txt", "predicates": [{"kind": "file_exists", "args": '
             '{"path": "b.txt"}}]}], "state": {"standing": "b.txt is planned.", "open": []}')


def test_a_reply_cut_off_before_its_closing_brackets_is_completed(task: Task):
    reply, errors = _decode(TRUNCATED, task)
    assert errors == [] and [u.id for u in reply.units] == ["u-2"]
    reply, errors = _decode(TRUNCATED[: TRUNCATED.rindex("[]}")] + "[]", task)  # two closers short
    assert errors == [] and reply.units[0].predicates[0].args == {"path": "b.txt"}
    assert _decode('{"ask": "which?', task)[0] is None  # cut inside a string stays unreadable


def test_a_broken_outer_object_names_its_parse_error_instead_of_a_nested_object(task: Task):
    broken = '{"task": [{"id": "u-2", "intent": "write b.txt", "predicates": []}] oops}'
    reply, errors = _decode(broken, task)
    assert reply is None and "carried none" in errors[0] and "did not parse" in errors[0], errors


def test_pending_notes_cross_the_role_rename(root: Root):
    from protean.state import append_log
    for event in [{"to_manager": "stale"}, {"event": "manager"},
                  {"to_manager": "the operator answered"}, {"to_director": "retry"}]:
        append_log(root, "t", event)
    assert director.pending_notes(root, "t") == ["the operator answered", "retry"]
    append_log(root, "t", {"event": "director"})
    assert director.pending_notes(root, "t") == []


def _unit(uid: str, *needs: str) -> dict:
    return {**UNIT, "id": uid, "needs": list(needs)}


@pytest.mark.parametrize("units, error", [
    ([_unit("u-2", "u-9")], "unit 'u-2': needs 'u-9', which is no unit in the task or this plan"),
    ([_unit("u-2", "u-2")], "unit 'u-2': needs itself"),
    ([_unit("u-2", "u-3"), _unit("u-3", "u-4"), _unit("u-4", "u-2")], "unit 'u-2': needs form a cycle: u-2 -> u-3 -> u-4 -> u-2"),
    ([{**UNIT, "needs": "u1"}], "unit 'u-2': needs must be a list of unit ids"),
])
def test_decode_rejects_bad_needs(task: Task, units: list, error: str):
    reply, errors = _decode(_task_move(*units), task)
    assert reply is None and error in errors, errors


def test_decode_takes_needs_on_the_session_and_later_in_the_same_move(task: Task):
    reply, errors = _decode(_task_move(_unit("u-3", "u-2", "u1"), _unit("u-2")), task)
    assert errors == [] and [(u.id, u.needs) for u in reply.units] == [("u-3", ["u-2", "u1"]), ("u-2", [])]
    assert _decode(_task_move(UNIT), task)[0].units[0].needs == []


def test_the_message_shows_needs_and_the_prompt_documents_them(task: Task):
    task.units[0].needs = ["u0"]
    assert director.thinker_message(task, Caps(), [])["units"][0]["needs"] == ["u0"]
    prompt = PROMPT.read_text()
    assert '"needs"' in prompt and "`blocked`" in prompt


def test_decode_refuses_a_need_on_a_unit_that_passed_before_the_accepted_branch(task: Task):
    task.units[0].status = "passed"
    reply, errors = _decode(_task_move(_unit("u-2", "u1")), task)
    assert reply is None and errors == [
        "unit 'u-2': needs 'u1', which passed before the accepted branch existed and cannot be built on"], errors
    task.units[0].candidate, task.units[0].integrated = "abc", True
    assert _decode(_task_move(_unit("u-2", "u1")), task)[1] == []


# Retention: `retain` per predicate, default retained, a boolean or a decode error.

def test_decode_reads_retain_per_predicate_and_an_absent_flag_is_retained(task: Task):
    preds = [{"kind": "file_exists", "args": {"path": "b.txt"}},
             {"kind": "file_exists", "args": {"path": "stub.txt"}, "retain": False},
             {"kind": "command", "args": {"cmd": "true"}, "retain": True, "protected": ["tests"]}]
    reply, errors = _decode(_task_move({**UNIT, "predicates": preds}), task)
    assert errors == [] and [p.retain for p in reply.units[0].predicates] == [True, False, True]


@pytest.mark.parametrize("value", ["yes", 1, None, "false"])
def test_decode_rejects_a_retain_that_is_not_a_boolean_naming_unit_and_predicate(task: Task, value: object):
    preds = [{"kind": "file_exists", "args": {"path": "b.txt"}},
             {"kind": "file_exists", "args": {"path": "stub.txt"}, "retain": value}]
    reply, errors = _decode(_task_move({**UNIT, "predicates": preds}), task)
    assert reply is None and errors == [f"unit 'u-2': p2 file_exists: retain must be true or false, not {value!r}"]


def test_a_non_boolean_retain_goes_back_to_the_thinker_on_the_retry(seeded: Root, task: Task):
    bad = _task_move({**UNIT, "predicates": [{**UNIT["predicates"][0], "retain": "yes"}]})
    runner = ScriptedRunner([_reply(bad), _reply(_task_move(UNIT))], [])
    reply = director.next_move(task, Caps(), seeded, runner)
    assert [(u.id, [p.retain for p in u.predicates]) for u in reply.move.units] == [("u-2", [True])]
    assert "- unit 'u-2': p1 file_exists: retain must be true or false, not 'yes'" in runner.calls[1][1]


def test_the_message_shows_retain_only_on_a_delivery_only_predicate_and_the_prompt_documents_it(task: Task):
    task.units[0].predicates.append(Predicate("file_exists", {"path": "stub.txt"}, retain=False))
    assert director.thinker_message(task, Caps(), [])["units"][0]["predicates"] == [
        {"kind": "file_exists", "args": {"path": "a.txt"}},
        {"kind": "file_exists", "args": {"path": "stub.txt"}, "retain": False}]
    prompt = PROMPT.read_text()
    (paragraph,) = [line for line in prompt.splitlines() if line.startswith("Each predicate is a lasting promise")]
    assert prompt.count('"retain": false') == 1 and '"retain": false' in paragraph
    assert "re-checked" in paragraph and "cannot be dropped" in paragraph
    assert "accepted unit's retained predicates" in prompt


def test_the_prompt_tells_the_thinker_that_committed_documents_reach_the_operator_in_the_app():
    """PLAN § Next order — documents, item 3 (2026-10-22): told only once the console served them (`artifacts`,
    `GET /file`), so the thinker never promises a channel that does not exist — and never one outside the workspace."""
    prompt = PROMPT.read_text()
    (paragraph,) = [line for line in prompt.splitlines() if line.startswith("Documents reach the operator")]
    assert "listed for the operator in the app and readable there" in paragraph
    assert "a worker writes only inside its clone of the workspace" in paragraph



def test_the_prompt_tells_the_thinker_that_memory_is_earlier_sessions_and_never_overrides_this_one():
    """The brain's long-term memory (the operator, 2026-10-22): `memory` in the message is earlier sessions on the same
    project, built on, never in place of this session's own thoughts and decisions."""
    prompt = PROMPT.read_text()
    (paragraph,) = [line for line in prompt.splitlines() if line.startswith("Memory: ")]
    assert "earlier sessions on this same project, oldest first" in paragraph
    assert "it never overrides this session's `thoughts` or `decided`" in paragraph


def test_the_prompt_tells_the_thinker_that_memory_carries_what_each_earlier_session_delivered_and_how_it_ended():
    """The hand-over (bundle 3, 2026-11-08): each memory line carries `delivered` and how the session ended, and a
    thought that continues an earlier session starts from its open items and its delivered text."""
    (paragraph,) = [line for line in PROMPT.read_text().splitlines() if line.startswith("Memory: ")]
    assert ("Each earlier session also carries what it delivered (`delivered`, when it has one) and how it ended "
            "(`event`: rest, park or close); when the thought continues an earlier session, start from its open items "
            "and its delivered text.") in paragraph


# The doctrine and the map (the operator's rulings of 2026-10-30): the thinker's message points at its own doctrine
# folder and at the project's map files, and it reads them on need; neither ever reaches the worker or the reader.

DOCTRINE = Root(REPO / "brain" / "protean").doctrine_dir


def test_the_prompt_tells_the_thinker_to_say_the_plan_of_a_task_move_with_more_than_one_unit():
    """Plan first: a `task` move with more than one unit says the plan and why in its own `standing`."""
    (paragraph,) = [line for line in PROMPT.read_text().splitlines() if line.startswith('- `{"task"')]
    assert "If a `task` move has more than one unit, say the plan and its reason" in paragraph
    assert "in the move's own `standing`" in paragraph


def test_the_prompt_tells_the_thinker_to_deliver_the_smallest_version_and_widen_it_only_on_the_operator_s_word():
    """Simplicity first: the smallest version that meets the thought, wider only when the operator asks."""
    (paragraph,) = [line for line in PROMPT.read_text().splitlines() if line.startswith('- `{"task"')]
    assert "Deliver the smallest version of the work that meets the thought." in paragraph
    assert "Widen it only when the operator asks for more." in paragraph


def test_the_prompt_tells_the_thinker_to_name_a_failure_s_cause_and_to_explore_one_with_no_known_cause():
    """Every symptom explained: a repair names the cause; no known cause is an explore first, never a new unit with
    the same work. The runtime's own attempts do not change."""
    (paragraph,) = [line for line in PROMPT.read_text().splitlines()
                    if line.startswith("A unit that fails its allowed attempts")]
    assert "A unit that repairs a failure names the cause of that failure." in paragraph
    assert "If a failure has no known cause, do not give a new unit with the same work. Explore the failure first." in paragraph
    assert "The runtime still gives each unit its own attempts (`max_attempts_per_unit`)." in paragraph


def test_the_prompt_tells_the_thinker_when_to_read_each_doctrine_file_and_never_the_whole_folder():
    """The doctrine paragraph: what `doctrine` is, one file at a time on need, and the table of when to read each."""
    lines = PROMPT.read_text().splitlines()
    (paragraph,) = [line for line in lines if line.startswith("Doctrine: ")]
    assert "`doctrine` in the message, when it is there, is the path of the brain's own folder of the operator's " \
           "rules of work" in paragraph
    assert "Read a doctrine file only when you need it, one file at a time, never the whole folder." in paragraph
    (discipline,) = [line for line in lines if line.startswith("| `discipline.md` |")]
    (project,) = [line for line in lines if line.startswith("| `project.md` |")]
    assert "Before a `task` move with more than one unit, when a unit failed, and when the thought is not clear" in \
        discipline
    assert "Also before an `ask` move, because it says when to ask and when to decide." in discipline  # the shell delta of 2026-11-07
    assert "Before the first `task` move on a workspace, and when a move changes a fact that a map file states" in \
        project


def test_the_discipline_file_carries_the_shell_delta_within_forty_lines():
    """The 2026-11-07 re-map: the folder carries fixed goal / free method, stay in scope and the three-case ask rule
    of the operator's shell, and stays within the SPEC's forty lines."""
    text = (REPO / "brain" / "protean" / "doctrine" / "discipline.md").read_text()
    assert len(text.splitlines()) <= 40
    assert "## Fixed goal, free method" in text and "## Stay in scope" in text
    assert "`ask` only when the thought cannot be met as stated" in text
    assert "A decision at a real fork names the rejected option in `standing`" in text


def test_the_doctrine_table_tells_the_thinker_to_read_the_records_file_before_a_move_that_changes_a_stated_fact():
    """The records rule (bundle 3, 2026-11-08): the table's row for `records.md`, as the brief fixed it."""
    (records,) = [line for line in PROMPT.read_text().splitlines() if line.startswith("| `records.md` |")]
    assert records == ("| `records.md` | Before a `task` move that changes the structure of the project, a command, "
                       "or a fact that a record of the project states: a map file, or a state document that a map "
                       "file names. |")


def test_the_records_file_keeps_a_record_s_update_in_the_same_unit_within_forty_lines():
    """`records.md`: what a record is, the same-unit rule, and what is not a record, within the forty lines."""
    text = (REPO / "brain" / "protean" / "doctrine" / "records.md").read_text()
    assert len(text.splitlines()) <= 40 and text.startswith("# records\n")
    assert "## What a record is" in text and "## The rule" in text and "## What is not a record" in text
    assert "update the record in that unit" in text and "Never give the update of a record to a later unit." in text
    assert "In `standing`, say which record each unit updates." in text
    assert "The brain never reaches them" in text


def test_the_doctrine_table_tells_the_thinker_to_read_the_fallbacks_file_before_a_move_that_writes_code():
    """The fallback rule: the table's row for `fallbacks.md`."""
    (fallbacks,) = [line for line in PROMPT.read_text().splitlines() if line.startswith("| `fallbacks.md` |")]
    assert fallbacks == ("| `fallbacks.md` | Before a `task` move with a unit that writes or changes code, and when "
                         "the work of a unit has a second path that nobody asked for. |")


def test_the_fallbacks_file_keeps_a_second_path_out_of_a_unit_within_forty_lines():
    """`fallbacks.md`: what a fallback is, the rule, the one case where a second path is correct, and the predicate
    that tells the method from a fallback, within the forty lines."""
    text = (REPO / "brain" / "protean" / "doctrine" / "fallbacks.md").read_text()
    assert len(text.splitlines()) <= 40 and text.startswith("# fallbacks\n")
    assert all(head in text for head in ("## What a fallback is", "## The rule", "## When a second path is correct",
                                         "## Predicates"))
    assert "each unit builds that method, with no second path behind it" in text
    assert "A missing value stays missing: null or an error, never a value that reads as real." in text
    assert "Never add a fallback to make a unit pass." in text
    assert "only when the thought, a line in `decided` or a map file of the project asks for it" in text
    assert "Write a predicate that fails when only a fallback ran." in text


def test_the_prompt_tells_the_thinker_to_read_the_map_before_the_first_task_move_and_to_doubt_a_stale_one():
    """The project sentence: `map` lists the project's own map files; read them first, and doubt one the code
    contradicts."""
    (paragraph,) = [line for line in PROMPT.read_text().splitlines() if line.startswith("Map: ")]
    assert "lists the project's own map files, as paths relative to the workspace" in paragraph
    assert "Read them before the first `task` move." in paragraph
    assert "Doubt a map that the code contradicts." in paragraph


def _doctrine_block(prompt: str) -> str:
    """The doctrine paragraph with its table: the `Doctrine: ` line and the blank and table lines after it, up to the
    next paragraph."""
    lines = prompt.splitlines()
    start = next(n for n, line in enumerate(lines) if line.startswith("Doctrine: "))
    end = next((n for n in range(start + 1, len(lines)) if lines[n].strip() and not lines[n].startswith("|")),
               len(lines))
    return "\n".join(lines[start:end])


def test_the_doctrine_paragraph_names_exactly_the_files_in_the_doctrine_folder():
    """The prompt's table is the folder's only index: each file it names exists, and it names each file in the
    folder, so a file added or removed on one side alone fails here."""
    named = set(re.findall(r"`([^`/]+\.md)`", _doctrine_block(PROMPT.read_text())))
    folder = {path.name for path in DOCTRINE.iterdir()}  # every entry: the reach covers them all
    assert named and named == folder, (named, folder)


def test_the_message_carries_the_doctrine_path_only_when_the_folder_exists(task: Task, root: Root):
    assert root.doctrine_dir == root.path / "doctrine"
    assert "doctrine" not in director.thinker_message(task, Caps(), [])
    assert "doctrine" not in director.thinker_message(task, Caps(), [], doctrine=root.doctrine_dir)  # no folder
    root.path.mkdir(parents=True)
    root.doctrine_dir.write_text("a file, not a folder\n")
    assert "doctrine" not in director.thinker_message(task, Caps(), [], doctrine=root.doctrine_dir)
    root.doctrine_dir.unlink()
    root.doctrine_dir.mkdir()
    (root.doctrine_dir / "rules.md").write_text("never in the message\n")
    message = director.thinker_message(task, Caps(), [], doctrine=root.doctrine_dir)
    assert message["doctrine"] == str(root.doctrine_dir) and Path(message["doctrine"]).is_absolute()
    assert "never in the message" not in json.dumps(message)  # the path only, never a file's text


def test_the_map_lists_the_workspace_s_map_files_in_order_and_is_absent_for_a_bare_workspace(
    task: Task, tmp_path: Path
):
    workspace = tmp_path / "ws"
    workspace.mkdir()
    task.workspace = str(workspace)
    assert director.project_map(task.workspace) == [] and "map" not in director.thinker_message(task, Caps(), [])
    (workspace / "CLAUDE.md").mkdir()  # a directory is no map file
    (workspace / "notes").mkdir()
    (workspace / "notes" / "MAP.md").write_text("notes\n")  # the operator's own map file, named in the profile
    (tmp_path / "readme.txt").write_text("# r\n")
    (workspace / "README.md").symlink_to(tmp_path / "readme.txt")  # a link never counts: it may point out of the workspace
    assert "map" not in director.thinker_message(task, Caps(), [])  # the profile's file counts only when the profile names it
    assert director.thinker_message(task, Caps(), [], extra_map=["notes/MAP.md"])["map"] == ["notes/MAP.md"]
    (workspace / "CLAUDE.md").rmdir()
    (workspace / "CLAUDE.md").write_text("# map\n")
    (workspace / "README.md").unlink()
    (workspace / "README.md").write_text("# r\n")  # a regular file in place of the link
    (workspace / "CLAUDE.md").chmod(0)  # listed, never read
    assert director.thinker_message(task, Caps(), [])["map"] == ["CLAUDE.md", "README.md"]
    extra = ["notes/MAP.md", "README.md", "notes/MAP.md", "absent.md"]  # fixed first, duplicates dropped, missing skipped
    assert director.project_map(task.workspace, extra) == ["CLAUDE.md", "README.md", "notes/MAP.md"]
    assert director.project_map(task.workspace) == list(director.MAP_FILES)


def test_a_doctrine_folder_adds_one_add_dir_naming_it_exactly_and_its_path_to_the_message(seeded: Root, task: Task):
    """Without the folder the call is the one the first test pins; with it, a second `--add-dir` right after the
    workspace's names the folder exactly, never the brain root, whose `state/` holds the console token."""
    bare = director.argv(task, Caps(), seeded)
    assert bare.count("--add-dir") == 1 and str(seeded.doctrine_dir) not in bare
    seeded.doctrine_dir.mkdir()
    at = bare.index("/tmp/ws") + 1
    assert director.argv(task, Caps(), seeded) == bare[:at] + ["--add-dir", str(seeded.doctrine_dir)] + bare[at:]
    assert str(seeded.path) not in director.argv(task, Caps(), seeded)
    runner = ScriptedRunner([_reply(_task_move(UNIT))], [])
    director.next_move(task, Caps(), seeded, runner)
    argv, stdin, _, _ = runner.calls[0]
    assert argv[at:at + 2] == ["--add-dir", str(seeded.doctrine_dir)] and argv.count("--add-dir") == 2
    assert json.loads(stdin)["doctrine"] == str(seeded.doctrine_dir)


def test_a_symlinked_doctrine_folder_grants_nothing(seeded: Root, task: Task):
    """A link named `doctrine` (to the root, or anywhere) is not a folder: no second `--add-dir`, no `doctrine` key,
    so the reach can never widen past the real folder."""
    seeded.doctrine_dir.symlink_to(seeded.path, target_is_directory=True)
    assert seeded.doctrine_dir.is_dir()
    argv = director.argv(task, Caps(), seeded)
    assert argv.count("--add-dir") == 1 and str(seeded.doctrine_dir) not in argv
    assert "doctrine" not in director.thinker_message(task, Caps(), [], doctrine=seeded.doctrine_dir)


def test_the_worker_and_the_reader_get_no_doctrine_path_in_their_argv_or_message(root: Root, task: Task):
    """Only the thinker reads doctrine: with the folder in place, the editor's and the reader's calls name no doctrine
    path and add no directory, and their messages carry none."""
    from protean.graph import gate
    from protean.state import Move
    root.path.mkdir(parents=True)
    for prompt in (root.thinker_prompt, root.editor_prompt, root.reader_prompt):
        prompt.write_text("# prompt\n")
    root.doctrine_dir.mkdir()
    doctrine, clone = str(root.doctrine_dir), root.clones_dir(task.id) / "u1"
    assert doctrine in director.argv(task, Caps(), root)
    for argv in (worker.argv(task, Caps(), root, clone, "sandbox-exec", task.units[0]),
                 reader.argv(task, Caps(), root, clone, "sandbox-exec")):
        assert "--add-dir" not in argv and not any(doctrine in arg for arg in argv), argv
    for message in (worker.message(task.units[0]), worker.explore_message(Move(id="m1", kind="explore", brief="b")),
                    reader.message(gate.brief(task, task.units[0], root))):
        assert doctrine not in message and '"doctrine"' not in message, message
