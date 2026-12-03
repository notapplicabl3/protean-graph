"""Task state: dataclasses, one JSON file per task, and an append-only event log.

The brain's console thread writes the same files as the beat, so every save and every log append takes `LOCK`.
"""

from __future__ import annotations

import copy
import json
import os
import re
import threading
from dataclasses import KW_ONLY, InitVar, asdict, dataclass, field, fields
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from protean.graph import graph


@dataclass
class Predicate:
    """One checkable condition: a kind from `grade.PREDICATE_KINDS` and its arguments.

    `retain` is the director's flag, true unless it says otherwise: a retained predicate is a lasting promise,
    re-checked on every later candidate once its unit is accepted; a delivery-only one (false) must pass its own unit's
    grade and is never checked again. Nothing flips it after decode; a record from before the flag loads retained.

    Branching: `parents` names the accepted retained predicates (`"<unit> <pid>"`) this new one inherits, admitted once
    by the reader at the gate. When its unit is integrated, each parent gains it in `children`, records
    `last_passed_commit` (the last accepted commit it passed on, from the verdict records) and leaves the re-check set;
    its record is kept, never deleted or edited otherwise.

    `protected` names, on a `command`, the paths relative to the tree that control its result (its tests, their config;
    a directory covers everything under it). A retained command must name at least one; once its unit is accepted, a
    later candidate that touches one gets the gate's weakening check (one reader call) before it integrates. A record
    from before the field loads with none."""

    kind: str
    args: dict[str, Any]
    retain: bool = True
    parents: list[str] = field(default_factory=list)
    children: list[str] = field(default_factory=list)
    last_passed_commit: str | None = None
    protected: list[str] = field(default_factory=list)


def predicate_view(predicate: Predicate) -> dict[str, Any]:
    """A predicate as a seat or a client is shown it: `kind` and `args`, plus `"retain": false` on a delivery-only one
    (absent means retained, as in a plan), `parents` on a child, `children` on a parent the branch replaced and
    `protected` on a command, each only when non-empty."""
    view: dict[str, Any] = {"kind": predicate.kind, "args": copy.deepcopy(predicate.args)}
    if predicate.retain is False:
        view["retain"] = False
    if predicate.parents:
        view["parents"] = list(predicate.parents)
    if predicate.children:
        view["children"] = list(predicate.children)
    if predicate.protected:
        view["protected"] = list(predicate.protected)
    return view


@dataclass
class Asked:
    """One question a unit's worker asked through its question exit: its `text` (one line) and the `attempt` it ended
    (the number the next attempt runs as, since the exit spends no attempt); once the thinker answers it with a
    `reply` move, the `reply` (the answer) and that `move`'s id. The question is open while `reply` is None."""

    text: str
    attempt: int
    reply: str | None = None
    move: str | None = None


@dataclass
class Unit:
    """A small piece of work. `status` is one of pending, passed, failed, descoped, blocked.

    `needs` names units that must pass and be integrated first. `candidate` is the commit a pass
    accepted; `integrated` turns true once `task/<task>` has moved to it. `rationale` is the director's account of a
    branch (what the parents promised, how the children keep it), set only on a unit whose predicates carry parents.
    `summary` is the runtime's: the worker's last report with its grade, or why the unit was blocked or descoped.
    `plain_summary` is the director's one plain sentence for the operator, beside `intent`, the editor's brief (without it,
    plans read as "hyper concentrated gibberish slop"); the wire calls it `summary`, and a record without it loads
    with none. `asked` is every question the unit's worker asked through its question exit (`Asked`), oldest first; a
    record from before the field loads with none."""

    id: str
    intent: str
    predicates: list[Predicate]
    status: str = "pending"
    attempts: int = 0
    branch: str | None = None
    summary: str = ""
    needs: list[str] = field(default_factory=list)
    candidate: str | None = None
    integrated: bool = False
    rationale: str = ""
    plain_summary: str = ""
    asked: list[Asked] = field(default_factory=list)


def _no_tokens() -> dict[str, int | None]:
    return {"input": None, "output": None, "cache_read": None, "cache_creation": None}


@dataclass
class Call:
    """One model call in the receipt (`task.json` and `log.jsonl`, never a director message).

    Saved with `outcome` "pending" and its reserved `cap_usd` (the clipped `--max-budget-usd`) before the
    process starts; resolved to ok, error, timed_out, no_receipt or interrupted when it ends, or to lost
    when a resume finds it still pending. `attempt` is the unit's attempt for the worker and the try within
    one plan (1 or 2) for the director. `charge_usd` is what the task is charged; `receipt_cost_usd` is
    what the receipt reported, None without one. `actual_usd` is the receipt's figure, or "UNKNOWN" when no
    receipt can say; the worker and the reader are fresh sessions per call; the thinker resumes its session within a warm
    stretch, whose receipt reports the whole session, so its figure is taken less the session's earlier receipt
    (`budget.session_before`); `tokens` the same way. `booked` turns true once `task.cost_usd` includes the charge. A measurement the
    receipt does not carry is None, never 0. `walk` is the id of the walk (`Fired.walk`) the call was opened in; None on
    a record from before the field and on a call opened outside a walk."""

    id: str
    seat: str
    attempt: int
    cap_usd: float
    unit: str | None = None
    tick: int = 0
    message_bytes: int | None = None
    outcome: str = "pending"
    subtype: str | None = None
    charge_usd: float | None = None
    receipt_cost_usd: float | None = None
    actual_usd: float | str | None = None
    tokens: dict[str, int | None] = field(default_factory=_no_tokens)
    session_id: str | None = None
    booked: bool = False
    started: str | None = None  # when the pending record was opened (UTC, ISO seconds); None on an older record
    walk: str | None = None


DIRECTOR, RUNTIME = "director", "runtime"


@dataclass
class Question:
    """One question for the operator, kept in `task.json`. `asker` is director or runtime; `reason` names why it was asked
    (question, invalid_plan, no_progress, stale_tip, cap_hit, unknown_spend; descope and done_refused on
    goal-mode records). `status` is open, answered
    or superseded; an answer binds to this id only, once, with its declared `actor`. `disposition` is what the
    runtime did once it acted on the item; `context` holds what it needs to act (the descope's units, the calls)."""

    id: str
    asker: str
    text: str
    reason: str
    created: str = ""
    status: str = "open"
    answer: str | None = None
    actor: str | None = None
    disposition: str | None = None
    context: dict[str, Any] = field(default_factory=dict)


@dataclass
class Thought:
    """One of the operator's contributions to the session (a console `think`; a `steer` on a goal-mode record),
    carried whole and in order in every later message to the seat: direction, an answer, a possibility or a decision,
    as the seat reads it. `request_id` is the client's id for the `think` that landed it (`Request`); None when the
    client sent none. The seat is sent the text only.

    `files` is the ids of the session's files that the think named (`graph/files.py`), empty by default, so an older
    record loads. It is an attribute, not a dataclass field: `asdict` of a thought keeps its four keys, and `to_json`
    writes `files` only on a thought that names one, so a thought with no file is saved as it was before."""

    text: str
    created: str = ""
    actor: str = "console"
    request_id: str | None = None
    files: InitVar[list[str] | None] = None

    def __post_init__(self, files: list[str] | None) -> None:
        self.files: list[str] = list(files or [])


Direction = Thought  # goal mode's name, kept for the tests that still build them by it


@dataclass
class OpenItem:
    """One possibility or question still live in the thought record: an id and one line, as the thinker's `state`
    last named it."""

    id: str
    line: str


@dataclass
class Decision:
    """One of the operator's decisions: their text verbatim, when, and the index in `thoughts` (from 1)
    of the `think` that said it. Only a console `think` marked `decide` adds one; the thinker never does."""

    text: str
    created: str = ""
    think: int = 0


MOVE_KINDS = ("ideas", "explore", "task", "ask", "rest", "reply", "connect")


@dataclass
class Idea:
    """One option of an `ideas` move: its id, a one-line case, a one-line cost to explore it, and the `open` id it
    serves."""

    id: str
    case: str
    cost: str
    serves: str


@dataclass
class Move:
    """One move in the session's log, written by the brain only. `kind` is one of `MOVE_KINDS`; `line` says it in one
    line; `cost_usd` is what it spent; `outcome` what became of it. Its pointers are set where the kind carries one:
    `branch` (an explore's `explore/<session>/<n>`, a task's `task/<session>`), `units` (a task's unit ids), `question`
    (an ask's question id), `ideas` (an ideas move's items), `brief` (an explore's brief, whole, as the thinker gave it)
    and `report` (an explore's worker report, unverified by construction: nothing grades an explore), `paths` (a
    landed explore's own changed paths, read in the workspace when it lands), and `unit` and `answer` (a reply's unit
    and its answer, whole). A `connect` move carries `connector` (the connector it names), `order` (the service's id of
    its order, once submitted), `branch` (the document's `order/<session>/<n>`), `paths` (the document's path there),
    `report` (a bounded excerpt of the document, unverified), `answers` [{`question`, `text`, `why`}] (each answer the
    thinker gave alone to a question of the order) and, for an order with a unit, `unit` (its one unit, which the
    grader judges on the returned branch); a `reply` to a question of the order carries that question's id in
    `question` and the answer in `answer`. `fire`
    names what the move fires (`graph.FIRES`: a task, an explore or a reply to a unit the worker node, a connect move
    or a reply to the order the connectors node, an ask or ideas the console interrupt, a rest the rest interrupt), as
    decoded. `standing` is the thought's standing as the move left it, the text its `thought` event carries. A record
    from before `brief`, `paths`, `unit`, `answer`, `order`, `answers`, `standing` or `connector` loads with none, and
    one from before `fire` with the firing its kind derives. A move saved with `returns` (a word of one connector, which
    the move no longer keeps: the order's rows show it) loads without it."""

    id: str
    kind: str
    line: str = ""
    cost_usd: float = 0.0
    outcome: str = ""
    branch: str | None = None
    units: list[str] = field(default_factory=list)
    question: str | None = None
    ideas: list[Idea] = field(default_factory=list)
    report: str | None = None
    brief: str = ""
    paths: list[str] = field(default_factory=list)
    fire: list[str] = field(default_factory=list)
    unit: str | None = None
    answer: str = ""
    order: str | None = None
    answers: list[dict[str, str]] = field(default_factory=list)
    standing: str = ""
    connector: str = ""


@dataclass
class Firing:
    """One firing a beat ran: the worker node, or an interrupt of the thinker's move (`console` or `rest`), with the
    move it came from and, for a task unit, the unit. An explore is a worker firing with no unit."""

    node: str
    move: str | None = None
    unit: str | None = None


@dataclass
class Fired:
    """One beat's firing set: `tick` as the beat's `Call` records carry it (the beats counted before it), the firings
    it drew (a worker's from the queue; a console or rest interrupt from its own thinker call), `walked`, the phases and
    the step phase's nodes it ran, in order, up to where it ended (a record from before the beat's phases names the
    registry nodes of that time), and `triggers`, what triage found (`<trigger> <id>`, as `beat.TRIAGE` names it;
    empty when none held and on an older record). The beat rewrites it at each beat's start and every save in the beat
    persists it, so `task.json` keeps only the latest; the log keeps one `fired` event per beat."""

    tick: int = 0
    fire: list[Firing] = field(default_factory=list)
    walked: list[str] = field(default_factory=list)
    # The walk's own id (`beat.run_tick`), unique within the session; `tick` stays the ticks counted before it, so a walk
    # cut before its save and the walk that runs that tick again share `tick` and differ here. None on an older record.
    walk: str | None = None
    triggers: list[str] = field(default_factory=list)


@dataclass
class Seen:
    """What the last thinker call that the beat acted on was shown, as triage compares the record with it: how many of
    the operator's thoughts its message carried, the id of the thinker's own question whose answer it carried (None
    when none), the units that were failed or blocked, the explores that had ended (`ended_explore`), and the open
    worker questions, each as `<unit> q<n>`, the unit's n-th question (`question_id`; none on a record from before the
    field); and `orders`, the connect moves whose order had ended (`order_ended`; none on a record from before the
    field)."""

    thoughts: int = 0
    answer: str | None = None
    units: list[str] = field(default_factory=list)
    explores: list[str] = field(default_factory=list)
    questions: list[str] = field(default_factory=list)
    orders: list[str] = field(default_factory=list)


@dataclass
class Request:
    """One accepted operation a client named with a `request_id` (`think` or `answer`), kept in `task.json` by the same
    save that landed it: the id, the operation, its payload as received (think `text` and `decide`; answer `id` and
    `text`) and the event it was answered with. The same id with the same operation and payload is answered with
    `event` again and changes nothing; with any other, it is refused. A refused or failed operation is never kept."""

    request_id: str
    op: str
    payload: dict[str, Any]
    event: dict[str, Any]


@dataclass
class Delivered:
    """The current summary of what the session delivered, written by the describer node (`graph/describer.py`): `text`
    (the four blocks, markdown), when it was written (`created`), `tick` (the tick it completes: the count that tick's
    save writes), the workspace's `base` and each branch's `tip` [{`branch`, `tip`}] when the extract was read, the
    call's `cost_usd`, the describer's whole spend in the session (`total_usd`), `cut` (the patch was cut at its bound)
    and `seen`, the small fingerprint of the record the next call's delta is read against (`describer.fingerprint`).
    Only the current summary is kept."""

    text: str
    created: str = ""
    tick: int = 0
    base: str | None = None
    tips: list[dict[str, str]] = field(default_factory=list)
    cost_usd: float = 0.0
    total_usd: float = 0.0
    cut: bool = False
    seen: dict[str, Any] = field(default_factory=dict)


AUTO, HOLD = "auto", "hold"
MODES = (AUTO, HOLD)
MAIN_THREAD = "main"  # the chat thread of a request that names none: the session's `chat.jsonl` (`Root.thread_file`)
# A chat thread of no session lives in the lobby's chat home. Each path of a thread takes `task_id` None for it.
PLAN, RETRY, EXPLORE, ORDER = "plan", "retry", "explore", "order"


@dataclass
class Held:
    """A progression waiting for `approve` in `hold` mode: a `task` move's `plan` (its `units`, which enter the session
    only when released), a unit's `retry` (`unit`, and the `attempt` it would be) or an `explore` (its `brief`); and in
    either mode a connector's `order` (its `connector`, the order as its connector decoded it in `charter`, the `rows`
    that the operator sees, which its connector built, and the `limits` the config sets; `auto` never releases it).
    `move` names the move a plan, an explore or an order came from. `directions` is how many thoughts the session had
    when it was held: one after that returns it to the thinker. `approved` is set by `approve`; the beat releases it
    at the tick boundary. `admitted` marks a plan whose branches already passed the gate inside its thinker call (the
    call started in `auto`), so its release makes no second reader call. A record from before `move`, `brief`,
    `charter`, `limits`, `connector` and `rows` loads with none.
    """

    kind: str
    units: list[Unit] = field(default_factory=list)
    unit: str | None = None
    attempt: int = 0
    directions: int = 0
    approved: bool = False
    admitted: bool = False
    move: str | None = None
    brief: str = ""
    charter: dict[str, Any] = field(default_factory=dict)
    limits: dict[str, Any] = field(default_factory=dict)
    connector: str = ""
    rows: list[dict[str, str]] = field(default_factory=list)


@dataclass
class OrderQuestion:
    """One question of the open order that the service sent to its driver, as the brain landed it: the service's `id`
    and its record (`question`, `context`, `options`, `suggested`, `reversible`, `default`); the thinker's answer
    (`reply`, `why` and the `move` of its `reply`), None until it gives one; `sent` once the service took the answer;
    `closed` when the service closed it another way (`defaulted`, `withdrawn`, or `answered` by another driver)."""

    id: str
    question: str = ""
    context: str = ""
    options: list[str] = field(default_factory=list)
    suggested: str = ""
    reversible: bool = False
    default: str = ""
    reply: str | None = None
    why: str = ""
    move: str | None = None
    sent: bool = False
    closed: str = ""


# The stages of an order on the record: `held` for approve; `pending` (approved and saved with its nonce, the submit
# not confirmed); `submitted` (the service's id known, the order runs outside the session); `shipped` (the return waits
# to be taken); `done` (the return taken); `ended` (refused, failed or cancelled); `dropped` (a thought or a close
# dropped it before approve).
ORDER_OPEN = ("held", "pending", "submitted", "shipped")
ORDER_ENDED = ("done", "ended")


@dataclass
class Order:
    """The session's order to one connector (one at a time): the `move` it came from and its number `n` in the session
    (its document's branch is `order/<session>/<n>`), the `connector` it goes to, the `charter` (the order as its
    connector decoded it) and the `limits` the config set, `stage` (`ORDER_OPEN`, `ORDER_ENDED`, `dropped`), the
    `nonce` the submit carries, the service's `id`, `seq` (the last event of the service the record landed), `status`
    (the service's status as the brain last read it), `rows` (what the operator sees of it, which its connector built
    from the charter or the status), `reachable` (whether the service answered the last request), the `questions` it
    sent, `base` (the commit the order starts from), `booked_usd` (its cost figure booked on the session as
    `connectors_usd`), `end` and `reason` (how it ended), and the exchanges due: `cancel` (the thinker's cancel, or the
    operator's `no` to `order_stopped`) and `extend` (the operator's `yes` to `order_stopped`). `unit` is the order's
    one unit when it returns a branch (its id; "" for an order that returns a document and on a record from before the
    field): its predicates grade the returned branch, and the order stays `shipped` until the gate decides that unit.
    `notes` are the assumptions and defaulted questions the service's return listed, kept from the return until its
    `ended` event (none on a record from before the field). `extend_to` holds the limits that the one extension of a
    `yes` reaches, saved before its request leaves: while it is set, the extension is in doubt, and a retry reads the
    service's limits before it sends again. `stopped` is the reason of a ceiling stop that the record landed and whose
    `order_stopped` question is not open yet (both empty on a record from before the fields). A record from before
    `connector` and `rows` loads with none."""

    move: str
    n: int = 1
    charter: dict[str, Any] = field(default_factory=dict)
    limits: dict[str, Any] = field(default_factory=dict)
    stage: str = "held"
    nonce: str = ""
    id: str | None = None
    seq: int = 0
    status: dict[str, Any] = field(default_factory=dict)
    reachable: bool = True
    questions: list[OrderQuestion] = field(default_factory=list)
    base: str | None = None
    booked_usd: float = 0.0
    end: str = ""
    reason: str = ""
    cancel: bool = False
    extend: bool = False
    unit: str = ""
    notes: list[str] = field(default_factory=list)
    extend_to: dict[str, Any] = field(default_factory=dict)
    stopped: str = ""
    connector: str = ""
    rows: list[dict[str, str]] = field(default_factory=list)


def order_unit(task: Task) -> str:
    """The unit of the session's order once the operator approved it (the order on the record, neither held nor
    dropped); "" for an order with no unit, before the approve, and after a think or a close dropped it."""
    order = task.order
    return order.unit if order is not None and order.stage not in ("held", "dropped") else ""


def order_open(task: Task) -> bool:
    """The session has an open order: held, pending, submitted, or shipped with its return not taken yet."""
    return task.order is not None and task.order.stage in ORDER_OPEN


def order_ended(task: Task) -> str | None:
    """The move of the session's order once it ended (its return taken, or refused, failed or cancelled); else None."""
    return task.order.move if task.order is not None and task.order.stage in ORDER_ENDED else None


@dataclass
class Task:
    """A session (a task, in goal mode): the operator's thought and its units. `terminal` is None while running, else done,
    stopped or interrupted. `accepted` is the tip of `task/<id>` in the workspace as the beat last wrote it: None until
    the first unit runs, then the base commit the branch starts at (the first unit's dispatch), then each integrated
    candidate. The session has accepted work only once a unit is integrated (`accepted_work`); the snapshot's
    `accepted` and the lobby's land read it that way.
    `calls` is every model call's record, oldest first. `questions`, `thoughts`, `paused`, `mode` (auto or hold) and
    `held` (the progression waiting for `approve`, or None) are the console's state.

    The thought record lives here, so one save writes a move, its booking and the record
    together: `thought` is the operator's seed, verbatim, never edited; `thoughts` every contribution since, in order;
    `standing` (at most five plain sentences) and `open` are what the thinker's last accepted move said; `decided`
    is the operator's only and `moves` the brain's only. `awaiting_thought` is true after an `ideas` or a `rest` until a thought
    lands. `active_seconds` is the wall time the beat has spent driving ticks, each tick's added at its save; it accrues
    the dollar allowance. `fired` is the latest tick's firing set (`Fired`), None before the first tick and on a record
    from before the field. `requests` is the ledger of operations a client named with a `request_id` (`Request`), oldest
    first; a record from before it loads with none. `delivered` is the current summary of what the session delivered
    (`Delivered`), None before the first and on a record from before the field. `landed` is the last landing of the
    accepted work into the project's repository ({`branch`, `tip`, `repo`, `when`}), which only the lobby's `POST /land`
    writes; it is None before the first landing and on a record from before the field. `order` is the session's order
    to a connector (`Order`, the open one or the last), None before the first; `connectors_usd` is the connectors' cost
    figure booked on the session (in `cost_usd`, never counted against the allowance). `seen` is what the thinker's
    last acted call was shown (`Seen`), None before the first call and on a record from before the field: then no
    trigger that counts since that call holds, and every open worker question is unseen. `thought.md` beside
    `task.json` renders the thought record on every save (`render_thought`).

    `goal` and `directions` are goal mode's names for `thought` and `thoughts`: the constructor takes them, they read
    and write the same values, an older record loads them, and nothing writes them (as `manager_session` became
    `director_session`)."""

    id: str
    thought: str = ""
    workspace: str = ""
    project: str = "_root"
    tick: int = 0
    units: list[Unit] = field(default_factory=list)
    cost_usd: float = 0.0
    terminal: str | None = None
    stop_reason: str = ""
    director_session: str | None = None
    director_called_at: str | None = None  # when the last thinker call returned (UTC, seconds): the stretch clock
    created: str = ""
    extra_usd: float = 0.0
    extra_ticks: int = 0
    accepted: str | None = None
    calls: list[Call] = field(default_factory=list)
    questions: list[Question] = field(default_factory=list)
    paused: bool = False
    mode: str = AUTO
    held: Held | None = None
    thoughts: list[Thought] = field(default_factory=list)
    standing: str = ""
    open: list[OpenItem] = field(default_factory=list)
    decided: list[Decision] = field(default_factory=list)
    moves: list[Move] = field(default_factory=list)
    awaiting_thought: bool = False
    active_seconds: float = 0.0
    fired: Fired | None = None
    requests: list[Request] = field(default_factory=list)
    delivered: Delivered | None = None
    landed: dict[str, Any] | None = None
    seen: Seen | None = None
    order: Order | None = None
    connectors_usd: float = 0.0
    thought_files: list[str] = field(default_factory=list)  # the ids of the seed's files (`protean think --file`)
    _: KW_ONLY
    goal: InitVar[str | None] = None
    directions: InitVar[list[Thought] | None] = None

    def __post_init__(self, goal: str | None, directions: list[Thought] | None) -> None:
        if goal is not None:
            self.thought = goal
        if directions is not None:
            self.thoughts = directions


def _alias(name: str) -> property:
    return property(lambda task: getattr(task, name), lambda task, value: setattr(task, name, value),
                    doc=f"goal mode's name for `{name}`; reads and writes it")


# After the class, so the generated constructor keeps its None defaults for the two names.
Task.goal = _alias("thought")  # type: ignore[assignment]
Task.directions = _alias("thoughts")  # type: ignore[assignment]


CLONE_FAILED = "clone failed: "  # the stop reason of a session whose clone failed at its start (`beat.run`)
FILES_REFUSED = "files refused: "  # the stop reason of a session whose store refused a `--file` at its start


def is_closed(task: Task) -> bool:
    """The record admits no operation and no resume: the operator closed the session (`close`, 2026-10-20), abandoned it
    (`resume --abandon`), its clone failed at its start (no workspace exists to work in), its store refused a file at
    its start (the session never ran on the operator's files), or it is a goal-mode record that ended `done` (runs
    1–6)."""
    return (task.terminal == "done" or task.stop_reason in ("abandoned", "closed")
            or (task.terminal == "stopped" and task.stop_reason.startswith((CLONE_FAILED, FILES_REFUSED))))


def accepted_work(task: Task) -> str | None:
    """The tip of the session's accepted work: `accepted` once at least one unit is integrated, else None. Before the
    first integration `accepted` is only the base commit the first unit branched from, which holds no work of the
    session."""
    return task.accepted if any(unit.integrated for unit in task.units) else None


def open_questions(task: Task) -> list[Question]:
    """Every question still waiting for the operator, oldest first."""
    return [q for q in task.questions if q.status == "open"]


def find_question(task: Task, question_id: str) -> Question | None:
    return next((q for q in task.questions if q.id == question_id), None)


def add_question(task: Task, asker: str, reason: str, text: str, context: dict[str, Any] | None = None) -> Question:
    """A new open question with the next id; an existing item is never replaced or reworded."""
    question = Question(id=f"q{len(task.questions) + 1}", asker=asker, text=text, reason=reason,
                        created=_utc_now().isoformat(timespec="seconds"), context=dict(context or {}))
    task.questions.append(question)
    return question


def to_json(task: Task) -> str:
    """The task as indented JSON text; a thought's `files` only when it names one (`Thought`)."""
    data = asdict(task)
    for view, thought in zip(data["thoughts"], task.thoughts):
        if thought.files:
            view["files"] = list(thought.files)
    return json.dumps(data, indent=2) + "\n"


def from_json(text: str) -> Task:
    """Rebuild a task, its units, their predicates, call records, questions, thoughts and the thought record from
    `to_json` output. A record saved before a field existed loads with that field's default (a move's `fire`: the
    firing its kind derives); the file is never versioned. Goal mode's `goal` and `directions` load as `thought` and `thoughts`. The pre-console `question` text
    is dropped (questions live in `questions` now), and so are the two money fields a record of 2026-10-17 carries
    (the allowance replaced them). A top-level key of a saved record that the code does not know is dropped at
    load, and so is a move's `returns`."""
    data = json.loads(text)
    if "manager_session" in data:  # Saved tasks from before the role rename.
        data.setdefault("director_session", data.pop("manager_session"))
    if "goal" in data:  # Saved tasks from before the thinking sessions.
        data.setdefault("thought", data.pop("goal"))
    if "directions" in data:
        data.setdefault("thoughts", data.pop("directions"))
    data.pop("question", None)
    data.pop("sitting_start_usd", None)
    data.pop("sitting_extra_usd", None)
    for key in set(data) - {f.name for f in fields(Task)}:  # a key the code does not know is dropped
        data.pop(key)
    units = [_unit(u) for u in data.pop("units", [])]
    calls = [Call(**c) for c in data.pop("calls", [])]
    questions = [Question(**q) for q in data.pop("questions", [])]
    thoughts = [Thought(**t) for t in data.pop("thoughts", [])]
    open_items = [OpenItem(**o) for o in data.pop("open", [])]
    decided = [Decision(**d) for d in data.pop("decided", [])]
    moves = [Move(**{**{k: v for k, v in m.items() if k != "returns"},  # an older connect move's word: dropped
                     "ideas": [Idea(**i) for i in m.get("ideas", [])],
                     "fire": m["fire"] if "fire" in m else graph.fires(m["kind"])}) for m in data.pop("moves", [])]
    held = data.pop("held", None)
    held = None if held is None else Held(**{**held, "units": [_unit(u) for u in held.get("units", [])]})
    fired = data.pop("fired", None)
    fired = None if fired is None else Fired(**{**fired, "fire": [Firing(**f) for f in fired.get("fire", [])]})
    requests = [Request(**r) for r in data.pop("requests", [])]
    delivered = data.pop("delivered", None)
    delivered = None if delivered is None else Delivered(**delivered)
    seen = data.pop("seen", None)
    seen = None if seen is None else Seen(**seen)
    order = data.pop("order", None)
    order = None if order is None else Order(**{**order, "questions": [OrderQuestion(**q)
                                                                       for q in order.get("questions", [])]})
    return Task(**data, units=units, calls=calls, questions=questions, thoughts=thoughts, open=open_items,
                decided=decided, moves=moves, held=held, fired=fired, requests=requests, delivered=delivered,
                seen=seen, order=order)


def _unit(data: dict[str, Any]) -> Unit:
    return Unit(**{**data, "predicates": [Predicate(**p) for p in data["predicates"]],
                   "asked": [Asked(**a) for a in data.get("asked", [])]})


def _utc_now() -> datetime:
    return datetime.now(UTC)


def new_task_id(now: datetime | None = None) -> str:
    """`task-YYYYMMDDTHHMMSS`, from `now` or the current UTC time."""
    return "task-" + (now or _utc_now()).strftime("%Y%m%dT%H%M%S")


@dataclass
class Root:
    """The brain root: tracked prompts and config, plus generated task state."""

    path: Path

    def __post_init__(self) -> None:
        self.path = Path(self.path)

    def state_dir(self, task_id: str) -> Path:
        return self.path / "state" / task_id

    def task_file(self, task_id: str) -> Path:
        return self.state_dir(task_id) / "task.json"

    def log_file(self, task_id: str) -> Path:
        return self.state_dir(task_id) / "log.jsonl"

    def seat_dir(self, task_id: str) -> Path:
        return self.state_dir(task_id) / "seat"

    def clones_dir(self, task_id: str) -> Path:
        return self.state_dir(task_id) / "clones"

    def transcript_file(self, task_id: str) -> Path:
        """The editor's live transcript: one `transcript` event per stdout line of each editor call. A console field
        only, kept out of `task.json` and the log, so nothing in it reaches the director or a verdict."""
        return self.state_dir(task_id) / "transcript.jsonl"

    def chat_file(self, task_id: str) -> Path:
        """The chat seat's transcript (`graph/chat.py`): one JSON line per turn, the operator's and the seat's. Never in
        `task.json` or the log, so the lobby that writes it and a live brain never write one file."""
        return self.state_dir(task_id) / "chat.jsonl"

    def chat_dir(self, task_id: str | None) -> Path:
        """The chat seat's working directory: an empty folder, read by nothing. Every thread of the session uses it.
        With `task_id` None, the folder of the chat home's seat, `state/lobby/chat-seat/`, which every thread of the
        chat home uses."""
        return self.lobby_log_dir / "chat-seat" if task_id is None else self.state_dir(task_id) / "chat"

    def threads_dir(self, task_id: str | None, about: str | None = None, aemorph: str | None = None) -> Path:
        """The session's chat threads (`graph/chat.py`): one folder for each thread, `threads/<thread>/`, with its
        transcript and its meta file. With `task_id` None, the chat home, `state/lobby/chat/`: the threads of no
        session, each folder with its transcript, its meta file and its own files. With `about` (a thread of the chat
        home, `task_id` None), the question chats about that thread, `state/lobby/chat/<about>/threads/`, each folder
        with its transcript and its meta file; `about` with a session is a ValueError. With `aemorph` (`task_id`
        None), the chats of that aemorph, `state/lobby/aemorphs/<aemorph>/chats/`, each folder as a thread of the
        chat home; with `about` too, the question chats about that chat of the aemorph, in its folder's `threads/`;
        `aemorph` with a session is a ValueError. Only the lobby writes them."""
        if aemorph is not None:
            if task_id is not None:
                raise ValueError("a chat of an aemorph belongs to no session")
            if about is not None:
                return self.thread_dir(None, about, aemorph=aemorph) / "threads"
            return self.aemorph_dir(aemorph) / "chats"
        if about is not None:
            if task_id is not None:
                raise ValueError("a question chat is about a thread of the chat home, never of a session")
            return self.thread_dir(None, about) / "threads"
        return self.lobby_log_dir / "chat" if task_id is None else self.state_dir(task_id) / "threads"

    def thread_dir(self, task_id: str | None, thread: str, about: str | None = None,
                   aemorph: str | None = None) -> Path:
        """The folder of one chat thread (with `about`, of one question chat; with `aemorph`, of one chat of that
        aemorph). The lobby checks the thread id, `about` and `aemorph` before it builds this path."""
        return self.threads_dir(task_id, about, aemorph) / thread

    def thread_file(self, task_id: str | None, thread: str, about: str | None = None,
                    aemorph: str | None = None) -> Path:
        """The transcript of one chat thread. The thread `main` of a session is the session's `chat.jsonl`
        (`chat_file`): the lobby reads it and appends to it in place, and never copies it. Each other thread keeps its
        own `chat.jsonl` in its folder. In the chat home, in an aemorph and in a question chat (`about`), the name
        `main` has no special meaning."""
        if task_id is not None and thread == MAIN_THREAD:
            return self.chat_file(task_id)
        return self.thread_dir(task_id, thread, about, aemorph) / "chat.jsonl"

    def thread_meta_file(self, task_id: str | None, thread: str, about: str | None = None,
                         aemorph: str | None = None) -> Path:
        """One thread's title, pin and archive mark (`POST /chat/thread/meta`), written whole by a rename, the thread
        `main` included, and a question chat's (`about`) and a chat of an aemorph's (`aemorph`) too. Only the lobby
        writes it."""
        return self.thread_dir(task_id, thread, about, aemorph) / "meta.json"

    def store_dir(self, task_id: str | None, thread: str | None = None, aemorph: str | None = None) -> Path:
        """The folder of one store of the operator's files (`graph/files.py`): the session's `state/<task>/`; with
        `task_id` None, the folder of the chat home's thread `thread`, or with `aemorph` the folder of that aemorph's
        chat `thread`; with `aemorph` and `thread` None, the folder of the aemorph itself, whose store holds the
        aemorph's documents. With `task_id`, `thread` and `aemorph` all None it is a ValueError. The store's lock is on
        this folder."""
        if task_id is not None:
            return self.state_dir(task_id)
        if thread is None:
            if aemorph is None:
                raise ValueError("a store of the chat home needs its thread")
            return self.aemorph_dir(aemorph)
        return self.thread_dir(None, thread, aemorph=aemorph)

    def files_dir(self, task_id: str | None, thread: str | None = None, aemorph: str | None = None) -> Path:
        """The operator's files of the session (`graph/files.py`): one regular file for each upload, under the name
        the store made. The lobby and a `protean think --file` write it; the thinker and the worker read it. With
        `task_id` None, the files of the chat home's thread `thread` (with `aemorph`, of that aemorph's chat; with
        `aemorph` and no `thread`, the aemorph's documents), which only the lobby writes."""
        return self.store_dir(task_id, thread, aemorph) / "files"

    def files_index(self, task_id: str | None, thread: str | None = None, aemorph: str | None = None) -> Path:
        """The index of the session's files: one JSON line for each file and one for each removal. Never in
        `task.json`. The lobby writes it on an upload and a removal, and a starting brain once for its `--file` files;
        the store's lock keeps the two apart (`graph/files.py`). With `task_id` None, the index of the chat home's
        thread `thread` (with `aemorph`, of that aemorph's chat; with `aemorph` and no `thread`, of the aemorph's
        documents)."""
        return self.store_dir(task_id, thread, aemorph) / "files.jsonl"

    @property
    def aemorphs_dir(self) -> Path:
        """The aemorphs (`graph/aemorph.py`): one folder for each, `state/lobby/aemorphs/<id>/`. Only the lobby
        writes them."""
        return self.lobby_log_dir / "aemorphs"

    def aemorph_dir(self, aemorph: str) -> Path:
        """The folder of one aemorph: its `meta.json`, `instructions.md`, `memory.md` and `chats/`, and the store of
        its documents, `files/` and `files.jsonl` (`store_dir`). The lobby checks the id before it builds this path."""
        return self.aemorphs_dir / aemorph

    def aemorph_meta_file(self, aemorph: str) -> Path:
        """One aemorph's name, text of what it is about, time of creation, pin and archive mark, written whole by a
        rename. Only the lobby writes it."""
        return self.aemorph_dir(aemorph) / "meta.json"

    def aemorph_instructions_file(self, aemorph: str) -> Path:
        """One aemorph's instructions: plain UTF-8 text, which each chat of the aemorph is sent."""
        return self.aemorph_dir(aemorph) / "instructions.md"

    def aemorph_memory_file(self, aemorph: str) -> Path:
        """One aemorph's memory: plain UTF-8 text, which each chat of the aemorph is sent."""
        return self.aemorph_dir(aemorph) / "memory.md"

    def aemorph_log_file(self, aemorph: str) -> Path:
        """One aemorph's change log (`graph/aemorph.py`): one JSON line for each change of its two texts and for each
        call of the keeper, appended and never rewritten. Only the lobby writes it."""
        return self.aemorph_dir(aemorph) / "log.jsonl"

    def aemorph_text_dir(self, aemorph: str) -> Path:
        """The text copies of one aemorph's documents of the kind `pdf` (`graph/pdftext.py`): one UTF-8 file for each
        document that has text. A copy is not a document: it has no id, no line in `files.jsonl` and no part in a
        limit. Only the lobby writes it."""
        return self.aemorph_dir(aemorph) / "text"

    def aemorph_text_file(self, aemorph: str, file_id: str) -> Path:
        """The text copy of the aemorph's document `file_id`: `text/<file id>.txt`, a line `[page N]` before the text
        of each page. The lobby checks both ids before it builds this path."""
        return self.aemorph_text_dir(aemorph) / f"{file_id}.txt"

    @property
    def keeper_dir(self) -> Path:
        """The keeper's working directory (`graph/keeper.py`): an empty folder, `state/lobby/keeper-seat/`, read by
        nothing."""
        return self.lobby_log_dir / "keeper-seat"

    def meta_file(self, task_id: str) -> Path:
        """The session's title, pin and archive mark (`graph/lobby.py`, `POST /session/meta`), written whole by a
        rename. Only the lobby writes it, and it is never in `task.json`, so the lobby and a live brain never write one
        file."""
        return self.state_dir(task_id) / "meta.json"

    def thought_file(self, task_id: str) -> Path:
        """`thought.md`: the thought record as the operator reads it, rendered from `task.json` on every save; a view, never read
        back (it can be ahead of `task.json` after a save that failed at its commit: `save`)."""
        return self.state_dir(task_id) / "thought.md"

    def console_file(self, task_id: str) -> Path:
        """Port, token and pid of the live brain's console; mode 0600, gone when no brain serves the task."""
        return self.state_dir(task_id) / "console.json"

    def memory_file(self, project: str) -> Path:
        """The brain's long-term memory of one project (`graph/memory.py`), one JSON line per remembered event. The
        name keeps `[A-Za-z0-9._-]` and turns every other character into `_`, and a name of dots alone is `_`, so a
        project never names a path outside `memory/`; the directory is created on write."""
        safe = re.sub(r"[^A-Za-z0-9._-]", "_", project)
        if not safe.strip("."):
            safe = "_"
        return self.path / "memory" / f"{safe}.jsonl"

    @property
    def current_file(self) -> Path:
        return self.path / "state" / "current"

    @property
    def lobby_file(self) -> Path:
        """Host, port, token and pid of the lobby (`graph/lobby.py`); mode 0600, gone when no lobby serves."""
        return self.path / "state" / "lobby.json"

    @property
    def lobby_log_dir(self) -> Path:
        """Where the lobby writes each spawned brain's stdout and stderr, one `launch-<UTC>.log` per spawn."""
        return self.path / "state" / "lobby"

    @property
    def staged_dir(self) -> Path:
        """The files sent before their session exists (`graph/files.py`): one folder for each, `staged/<id>/`."""
        return self.path / "state" / "lobby" / "staged"

    @property
    def config_file(self) -> Path:
        return self.path / "config.json"

    @property
    def thinker_prompt(self) -> Path:
        """The director seat's prompt in its thinker role."""
        return self.path / "thinker.md"

    @property
    def doctrine_dir(self) -> Path:
        """The thinker's doctrine: tracked markdown files of the operator's rules of work, beside the seat prompts. The
        thinker reads them on need through its own `--add-dir`, and nothing writes them at run time."""
        return self.path / "doctrine"

    @property
    def editor_prompt(self) -> Path:
        return self.path / "editor.md"

    @property
    def reader_prompt(self) -> Path:
        return self.path / "reader.md"

    @property
    def describer_prompt(self) -> Path:
        """The describer seat's prompt (`graph/describer.py`)."""
        return self.path / "describer.md"

    @property
    def chat_prompt(self) -> Path:
        """The chat seat's prompt (`graph/chat.py`)."""
        return self.path / "chat.md"

    @property
    def chat_home_prompt(self) -> Path:
        """The chat seat's prompt for a thread of the chat home, which belongs to no session (`graph/chat.py`)."""
        return self.path / "chat-home.md"

    @property
    def chat_about_prompt(self) -> Path:
        """The chat seat's prompt for a question chat, which asks about a thread of the chat home or a chat of an
        aemorph (`graph/chat.py`)."""
        return self.path / "chat-about.md"

    @property
    def chat_aemorph_prompt(self) -> Path:
        """The chat seat's prompt for a chat of an aemorph (`graph/chat.py`)."""
        return self.path / "chat-aemorph.md"

    @property
    def keeper_prompt(self) -> Path:
        """The keeper's prompt: the seat that keeps the two texts of an aemorph (`graph/keeper.py`)."""
        return self.path / "keeper.md"

    @property
    def voice_prompt(self) -> Path:
        """The voice part: the operator's style rules of the profile hold for each text of the seat. It follows the
        prompt of each chat seat and of the keeper (`chat.system_prompt`), and of no other seat."""
        return self.path / "voice.md"


def _write_atomic(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(text, encoding="utf-8")
    os.replace(tmp, path)


LOCK = threading.RLock()  # every save and log append; the console thread takes it around each operation


NONE = "(none)"


def _one_line(text: str) -> str:
    return " ".join(text.split())


def _move_line(move: Move) -> str:
    """One move on one line: id, kind, its line, cost and outcome, then each pointer it carries."""
    parts = [move.id, move.kind, _one_line(move.line), f"${move.cost_usd:.2f}", _one_line(move.outcome)]
    if move.branch:
        parts.append(f"branch {move.branch}")
    if move.units:
        parts.append("units " + ", ".join(move.units))
    if move.question:
        parts.append(f"question {move.question}")
    if move.ideas:
        parts.append("ideas " + ", ".join(idea.id for idea in move.ideas))
    if move.unit:
        parts.append(f"unit {move.unit}")
    if move.order:
        parts.append(f"order {move.order}")
    if move.report is not None:
        first = next((line for line in move.report.splitlines() if line.strip()), "")
        parts.append(f"report (unverified): {_one_line(first)}".rstrip())
    return "- " + " · ".join(part for part in parts if part)


def render_thought(task: Task) -> str:
    """`thought.md` for `task`, pure: the thought verbatim, then standing, open, decided (the operator's text verbatim, its
    later lines indented under the item) and the moves, one line each. Every section is there, `(none)` when empty."""
    lines = ["# Thought", "", task.thought, "", "## Standing", "", task.standing or NONE, "", "## Open", ""]
    lines += [f"- {item.id}: {_one_line(item.line)}" for item in task.open] or [NONE]
    lines += ["", "## Decided", ""]
    lines += [f"- think {d.think}, {d.created}: " + d.text.replace("\n", "\n  ") for d in task.decided] or [NONE]
    lines += ["", "## Moves", ""]
    lines += [_move_line(move) for move in task.moves] or [NONE]
    return "\n".join(lines) + "\n"


def save(root: Root, task: Task) -> None:
    """Write the view `thought.md`, then `task.json`, replacing the previous copy in one rename: that rename is the
    commit point, so a save that raises has committed nothing (a failed view write never leaves the record saved).
    When the view was written and `task.json` was not, `thought.md` is ahead of the record until the next save; it is
    never read back, so nothing loads it as state."""
    with LOCK:
        _write_atomic(root.thought_file(task.id), render_thought(task))
        _write_atomic(root.task_file(task.id), to_json(task))


def load(root: Root, task_id: str) -> Task:
    """Read one task. A missing task file raises `FileNotFoundError`."""
    return from_json(root.task_file(task_id).read_text(encoding="utf-8"))


def current(root: Root) -> Task | None:
    """The task `state/current` names, or None when no task has been started."""
    try:
        task_id = root.current_file.read_text(encoding="utf-8").strip()
    except FileNotFoundError:
        return None
    return load(root, task_id) if task_id else None


def set_current(root: Root, task_id: str) -> None:
    """Point `state/current` at a task id."""
    _write_atomic(root.current_file, task_id + "\n")


def _append(path: Path, event: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    line = json.dumps({"ts": _utc_now().isoformat(timespec="seconds"), **event})
    with LOCK, path.open("a", encoding="utf-8") as handle:
        handle.write(line + "\n")


def append_log(root: Root, task_id: str, event: dict[str, Any]) -> None:
    """Append one event as a JSON line, stamped with a UTC `ts`."""
    _append(root.log_file(task_id), event)


def append_transcript(root: Root, task_id: str, event: dict[str, Any]) -> None:
    """Append one transcript event to `transcript.jsonl`, stamped like a log line; never to the log."""
    _append(root.transcript_file(task_id), event)


def read_log(root: Root, task_id: str) -> list[dict[str, Any]]:
    """Every event in the task's log, oldest first; an absent log is empty."""
    try:
        lines = root.log_file(task_id).read_text(encoding="utf-8").splitlines()
    except FileNotFoundError:
        return []
    return [json.loads(line) for line in lines if line.strip()]


def open_question(unit: Unit) -> Asked | None:
    """The question the unit's worker asked that the thinker has not answered yet, or None."""
    return unit.asked[-1] if unit.asked and unit.asked[-1].reply is None else None


def question_id(unit: Unit) -> str:
    """The id of the unit's latest worker question, as `Seen.questions` records it: `<unit> q<n>`, its n-th question.
    The question exit spends no attempt, so two questions can name the same attempt; the count tells them apart."""
    return f"{unit.id} q{len(unit.asked)}"


def replied(unit: Unit) -> Asked | None:
    """The unit's question that the thinker answered and whose next attempt has not run yet, or None."""
    last = unit.asked[-1] if unit.asked else None
    return last if last is not None and last.reply is not None and unit.attempts < last.attempt else None


def ended_explore(move: Move) -> bool:
    """An explore move that ran and ended: landed, not fetched, interrupted, lost or failed. A queued, running or
    returned explore has not."""
    return move.kind == "explore" and move.outcome not in ("", "pending", "running", "returned")


def pending_unit(task: Task) -> Unit | None:
    """The unit to run next: a pending unit whose worker's question the thinker answered, first (the reply fires the
    worker on it); else the first pending unit whose every need has passed and been integrated and whose worker's
    question is not open (it waits for the thinker's reply); or None. The unit of an approved order is never one
    (`order_unit`): the connector's service does its work, and only its order's return grades it."""
    ordered = {order_unit(task)} - {""}
    answered = next((unit for unit in task.units if unit.status == "pending" and replied(unit) is not None
                     and unit.id not in ordered), None)
    if answered is not None:
        return answered
    ready = {unit.id for unit in task.units if unit.status == "passed" and unit.integrated}
    return next((unit for unit in task.units if unit.status == "pending" and set(unit.needs) <= ready
                 and open_question(unit) is None and unit.id not in ordered), None)


def block_dependents(task: Task) -> list[tuple[Unit, Unit]]:
    """Mark `blocked` every pending unit that needs a failed, descoped or blocked unit, transitively.
    Returns each newly blocked unit with the need that blocked it."""
    by_id = {unit.id: unit for unit in task.units}
    blocked: list[tuple[Unit, Unit]] = []
    changed = True
    while changed:
        changed = False
        for unit in task.units:
            dead = [by_id[n] for n in unit.needs if n in by_id and by_id[n].status in ("failed", "descoped", "blocked")]
            if unit.status == "pending" and dead:
                unit.status, unit.summary = "blocked", f"blocked: needs {dead[0].id} ({dead[0].status})"
                blocked.append((unit, dead[0]))
                changed = True
    return blocked
