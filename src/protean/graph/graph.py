"""The node registry: the six nodes of the graph and the four phases of the beat, declared once, as data.

A node does work on the state: a model seat, or a check that writes a verdict. Each node has a name, who fires it
(`runtime` or `thinker`) and its edges: `after` names the nodes that run before it in a beat and `before` the nodes
that run after it, whenever both are in the beat; `brings` names the nodes its firing adds to the beat after it (the
fixed edges: the grader after a worker unit, the gate after the grader); `within` names the nodes inside whose call it
also runs (the one nested edge: the gate inside the thinker's call, as its admit hook); `seats` names the model seats
it calls (the reader is the gate's seat, never a node). `always` marks a node in every beat (the describer, in close);
`queued` marks a firing that waits for a later beat, one per beat. `id` is the key an edge names: the node's name.

Everything that only moves the record forward is a step of a phase, never a node (`BEAT`): `open` (repair, block,
budget, release), `schedule` (triage, pick, hold), `step` (the beat's fired nodes, along their edges) and `close`
(block, the describer, save), in this order in every beat. A guardrail is a phase rule or a fixed edge, never a choice
of the thinker. The edges alone order the step phase: two of its nodes that no edge orders, or a cycle, are refused
(`Unordered`), never settled by where they are declared. Every legal shape of a beat is declared too (`SHAPES`), and
`check` orders each one at import, so a registry that leaves one unordered is refused before any beat runs, never
mid-walk after a paid call. Nothing here imports the rest of the brain, so the record (`state.py`) and the decoder
(`graph/director.py`) read it too.

The thinker is the center. Triage fires it when a trigger holds (`TRIGGERS`), and pick fires it when nothing is left
to run. Its move is the conditional edge (`FIRES`): a `task`, an `explore` or a `reply` to a unit fires the worker, and
a `connect` move or a `reply` to a question of the open order fires the connectors node; each waits in the queue for a
later beat. An `ask` or an `ideas` raises the console interrupt and a `rest` raises the rest interrupt (`INTERRUPTS`),
which the thinker's node handles in its own beat. One firing per move in this version (`firing_errors`). The thinker
can neither fire, skip nor reorder a phase, a step or a fixed edge.
"""

from __future__ import annotations

from collections.abc import Collection, Sequence
from dataclasses import dataclass

RUNTIME, THINKER = "runtime", "thinker"
STEP = "step"  # the phase that runs the beat's fired nodes


@dataclass(frozen=True)
class Node:
    """One declared node of the registry; see the module docstring for each field."""

    name: str
    fired_by: str
    after: tuple[str, ...] = ()
    before: tuple[str, ...] = ()
    brings: tuple[str, ...] = ()
    within: tuple[str, ...] = ()
    always: bool = False
    queued: bool = False
    id: str = ""
    seats: tuple[str, ...] = ()

    @property
    def key(self) -> str:
        """The id an edge names: `id`, else the node's name."""
        return self.id or self.name


NODES: tuple[Node, ...] = (
    # The thinker's call (the seat key stays `director`): fired by triage when a trigger holds, else by pick when
    # nothing is left to run. Its move is the conditional edge; an interrupt it raises is handled inside it.
    Node("thinker", RUNTIME, seats=("director",)),
    # One unit's attempt, or one explore (the worker's explore form, never graded: it brings nothing). A unit's
    # attempt that ends on the worker's question exit brings nothing either: nothing is graded.
    Node("worker", THINKER, brings=("grader", "gate"), queued=True, seats=("worker",)),
    # One short exchange with the service of the open order's connector (`graph/connectors.py`): submit an approved
    # order, send one answer, cancel, extend, or take the return. The order runs outside the session between two
    # firings; no beat waits for it. An exchange with no unit brings nothing; a firing with a unit (the return of an
    # order's one unit) brings the grader and the gate, as a worker unit does.
    Node("connectors", THINKER, brings=("grader", "gate"), queued=True),
    # The free checks of the attempt, in the grading clone: its own grade, the re-checks, the clean clone.
    Node("grader", RUNTIME, after=("worker", "connectors")),
    # Once every free check passed, the weakening check (one reader call when a protected path was touched); then the
    # verdict and, on a pass, its two durable writes (`passed`, then `task/<id>` and `integrated`). Inside the
    # thinker's call, and at the release of a held plan, branch admission through the same reader seat.
    Node("gate", RUNTIME, after=("grader",), within=("thinker",), seats=("reader",)),
    # The describer's call: what the session delivered, rewritten from the last summary and the beat's delta, kept on
    # the record as `delivered`. A step of close in every beat, before save, so the beat's own save keeps it; it never
    # ends the beat, its spend never counts against the allowance, and its call's time accrues nothing.
    Node("describer", RUNTIME, always=True, seats=("describer",)),
)


@dataclass(frozen=True)
class Phase:
    """One phase of the beat: its name and its steps in order. A step names a step act of the beat (`beat.ACTS`) or
    a node; the step phase declares none, since it runs the beat's fired nodes."""

    name: str
    steps: tuple[str, ...] = ()


BEAT: tuple[Phase, ...] = (
    # Resume from the checkpoint: finish a pass cut between its two writes and a rest's cut memory line, and end the
    # beat on a terminal session, an open question, something held for `approve` or a wait for a thought; block the
    # pending units whose needs died; every ceiling and the call floor, before the first paid call of the beat; the
    # resume input of an `approve` (a released plan passes the gate's admission; an answered `reader_cap` weakening
    # check is finished).
    Phase("open", ("repair", "block", "budget", "release")),
    # Triage: whether the thinker runs now (`TRIGGERS`); pick: else the next queued work, a replied unit first, then
    # the runnable unit, then the queued explore, and with none the thinker; hold: in `hold`, the picked retry, the
    # attempt after a reply or the explore waits for `approve`.
    Phase("schedule", ("triage", "pick", "hold")),
    # The beat's fired nodes, along their edges: the thinker, or the worker and the nodes its firing brings.
    Phase(STEP),
    # Block again; the describer; count the beat and its active time, save, echo the beat's line.
    Phase("close", ("block", "describer", "save")),
)

# Each move kind and what it fires: a node, or an interrupt that the thinker's node handles. One firing per move.
# A `reply` names the two nodes it can fire: the worker for a unit's question, the connectors node for a question of
# the open order; the decoded move fires the one node that asked.
FIRES: dict[str, tuple[str, ...]] = {
    "task": ("worker",), "explore": ("worker",), "ask": ("console",), "ideas": ("console",), "rest": ("rest",),
    "reply": ("worker", "connectors"), "connect": ("connectors",),
}

# The interrupts the thinker raises, each with the stores it writes. The console carries a question or options to the
# operator, and the session waits for the answer or a thought; a rest writes the memory line, and the session waits
# for a thought.
INTERRUPTS: dict[str, tuple[str, ...]] = {"console": (), "rest": ("memory",)}

# What makes triage fire the thinker before the next queued work, in the order triage reads them; each is a rule with
# no model call (`beat.TRIAGE`). A failed attempt with attempts left is no trigger (the beat retries it), and a
# runtime problem (a moved branch, unknown spend, a cap) stays a hold that waits for the operator.
TRIGGERS: tuple[str, ...] = (
    "question",  # a worker's question opened on a unit since the thinker's last call (it then waits for a reply)
    "failed",  # a unit failed for good since the thinker's last call
    "blocked",  # a unit became blocked since the thinker's last call
    "explore",  # an explore landed, or ended without a report, since the thinker's last call
    "thought",  # the operator's think landed since the thinker's last call
    "answer",  # the operator's answer to the thinker's own question landed since the thinker's last call
    "order",  # the open order has a question with no answer, or the order ended since the thinker's last call
)


@dataclass(frozen=True)
class Shape:
    """One legal shape of a beat, by what its step phase runs: `adds`, the nodes the runtime fires into it (the
    thinker), and `fire`, its one firing, with `unit` for a worker on a task unit or the connectors node on an
    order's unit (a sample id; none for an explore or an exchange with no unit). What the firing brings follows from
    the registry (`brought`)."""

    adds: tuple[str, ...] = ()
    fire: str | None = None
    unit: str | None = None


# Every legal shape of a beat. A beat that ends before its step phase has no shape; a held firing keeps the shape it
# was drawn in.
SHAPES: dict[str, Shape] = {
    "thinker": Shape(adds=("thinker",)),  # its move fires the worker, which waits in the queue, or raises an interrupt
    "worker on a unit": Shape(fire="worker", unit="u-1"),
    "worker on an explore": Shape(fire="worker"),
    "connectors on an order": Shape(fire="connectors"),  # one exchange with the service of the open order
    "connectors on an order's unit": Shape(fire="connectors", unit="u-1"),  # the return of a branch: the candidate
}


class Unordered(ValueError):
    """The edges leave two nodes of one beat unordered, form a cycle, or a node entered the beat behind one that must
    follow it; or the registry is refused another way (`check`)."""


def entries(nodes: Sequence[Node] | None = None) -> dict[str, Node]:
    """Each node by the id its edges are named by."""
    return {node.key: node for node in (NODES if nodes is None else nodes)}


def named(name: str, nodes: Sequence[Node] | None = None) -> list[Node]:
    """Every node called `name`: none for an undeclared name."""
    return [n for n in (NODES if nodes is None else nodes) if n.name == name]


def node(name: str, nodes: Sequence[Node] | None = None) -> Node | None:
    """The node called `name`, or None when no node has that name (a step, a seat or an interrupt is no node)."""
    found = named(name, nodes)
    return found[0] if found else None


def always(nodes: Sequence[Node] | None = None) -> list[str]:
    """The ids of the nodes in every beat."""
    return [n.key for n in (NODES if nodes is None else nodes) if n.always]


def steps(beat: Sequence[Phase] | None = None) -> list[str]:
    """Every step a phase declares, once each, in the beat's order (block is a step of open and of close)."""
    return list(dict.fromkeys(step for phase in (BEAT if beat is None else beat) for step in phase.steps))


def seats(nodes: Sequence[Node] | None = None) -> list[str]:
    """Every model seat a node calls, once each."""
    return list(dict.fromkeys(seat for n in (NODES if nodes is None else nodes) for seat in n.seats))


def brought(name: str, unit: str | None = None, nodes: Sequence[Node] | None = None) -> tuple[str, ...]:
    """The nodes a firing of `name` adds to its beat. A worker firing without a unit is an explore, and a connectors
    firing without a unit is an exchange that grades nothing (an order's with no unit, or one's before its return):
    neither is graded, so it brings nothing. A connectors firing with a unit is the return of an order's unit."""
    if name in ("worker", "connectors") and unit is None:
        return ()
    found = node(name, nodes)
    return found.brings if found is not None else ()


def nested(name: str, host: str, nodes: Sequence[Node] | None = None) -> bool:
    """Whether node `name` runs inside the call of node `host` (a `within` edge)."""
    found = node(name, nodes)
    return found is not None and host in found.within


def order(ids: Collection[str], nodes: Sequence[Node] | None = None) -> list[str]:
    """The ids, in the one order their edges allow. An edge binds only when both its ends are in `ids`. Two nodes
    ready at the same step, or a cycle, raise `Unordered`: the edges alone order the step phase."""
    table = entries(nodes)
    present = set(ids)
    unknown = sorted(present - set(table))
    if unknown:
        raise Unordered(f"no node {', '.join(unknown)} is declared")
    preds: dict[str, set[str]] = {key: set() for key in present}
    for key in present:
        entry = table[key]
        preds[key] |= {a for a in entry.after if a in present}
        for b in entry.before:
            if b in present:
                preds[b].add(key)
    walk: list[str] = []
    while len(walk) < len(present):
        ready = sorted(key for key in present if key not in walk and not preds[key] - set(walk))
        if not ready:
            raise Unordered(f"the edges form a cycle among {', '.join(sorted(present - set(walk)))}")
        if len(ready) > 1:
            raise Unordered(f"no edge orders {', '.join(ready)}")
        walk.append(ready[0])
    return walk


def walk(shape: str, nodes: Sequence[Node] | None = None) -> list[str]:
    """A whole beat of `shape` (`SHAPES`) as its `walked` records it: each phase by name, and in the step phase the
    nodes the runtime fires into it, its firing and the nodes that firing brings, in the one order their edges
    allow."""
    found = SHAPES[shape]
    ids = list(found.adds)
    if found.fire is not None:
        ids += [found.fire, *brought(found.fire, found.unit, nodes)]
    fired = order(ids, nodes)
    return [name for phase in BEAT for name in (fired if phase.name == STEP else [phase.name])]


def fires(kind: str) -> list[str]:
    """What a move of `kind` fires (`FIRES`); nothing for a kind no move has (a goal-mode record's)."""
    return list(FIRES.get(kind, ()))


def runtime_only(name: str, nodes: Sequence[Node] | None = None) -> bool:
    """Whether `name` is the runtime's alone: a node the runtime fires, a step of a phase, or a seat a node calls."""
    found = node(name, nodes)
    if found is not None:
        return found.fired_by != THINKER
    return name in steps() or name in seats(nodes)


def firing_errors(fire: Sequence[str], nodes: Sequence[Node] | None = None) -> list[str]:
    """Why a decoded firing set is refused: not exactly one firing, a name that is no declared node or interrupt, or
    a name that is the runtime's alone (`runtime_only`). Empty when the thinker may fire it."""
    errors = []
    if len(fire) != 1:
        errors.append(f"a reply fires exactly one node in this version; it fired {list(fire) or 'none'}")
    for name in fire:
        if name in INTERRUPTS:
            continue
        if runtime_only(name, nodes):
            errors.append(f"{name!r} is fired by the runtime, never by the thinker")
        elif node(name, nodes) is None:
            errors.append(f"{name!r} is no declared node")
    return errors


def check(nodes: Sequence[Node] | None = None) -> None:
    """Refuse a registry that cannot be walked: a repeated id, an edge, a `brings` or a `within` naming nothing
    declared, an unknown `fired_by`, thinker nodes that are not exactly the worker and the connectors node, a beat
    whose step phase is not there exactly once or declares a step, a phase step that names a node the thinker fires, a
    move that fires neither a thinker node nor an interrupt, a trigger named twice, or a shape of beat (`SHAPES`) that
    the edges do not order."""
    nodes = NODES if nodes is None else nodes
    keys = [n.key for n in nodes]
    if len(keys) != len(set(keys)):
        raise Unordered(f"an id is declared twice: {sorted(k for k in set(keys) if keys.count(k) > 1)}")
    names = {n.name for n in nodes}
    for n in nodes:
        if n.fired_by not in (RUNTIME, THINKER):
            raise Unordered(f"{n.key}: fired_by must be {RUNTIME} or {THINKER}, not {n.fired_by!r}")
        missing = [k for k in n.after + n.before if k not in keys] + [k for k in n.brings + n.within if k not in names]
        if missing:
            raise Unordered(f"{n.key} names {', '.join(missing)}, which no node declares")
    thinker_fired = sorted(n.name for n in nodes if n.fired_by == THINKER)
    if thinker_fired != ["connectors", "worker"]:
        raise Unordered("the thinker fires exactly the worker and the connectors node")
    stepped = [phase for phase in BEAT if phase.name == STEP]
    if len(stepped) != 1 or stepped[0].steps:
        raise Unordered("the beat has exactly one step phase, and it declares no step")
    if any(step in thinker_fired for step in steps()):
        raise Unordered("a phase step is never a node the thinker fires")
    for kind, fired in FIRES.items():
        if any(name not in INTERRUPTS and name not in thinker_fired for name in fired):
            raise Unordered(f"{kind!r} fires {list(fired)}: a move fires the worker, the connectors node or an "
                            "interrupt")
    if len(TRIGGERS) != len(set(TRIGGERS)):
        raise Unordered("a trigger is named twice")
    for shape in SHAPES:
        try:
            walk(shape, nodes)
        except Unordered as exc:
            raise Unordered(f"a beat of shape {shape!r}: {exc}") from None


check()
