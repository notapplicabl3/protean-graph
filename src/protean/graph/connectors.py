"""The connectors node: one node for specialized work, and the order that it carries to one connector at a time.

A connector is one folder, `src/protean/connectors/<name>/`, with four parts: a shell (its name and one description,
`DOES_MAX` characters at most), its instructions (one file, which the thinker reads with Read on need), its code (the
`Connector` that its package holds as `CONNECTOR`) and its default limits. The node finds each connector by a list of
that folder (`found`) and never imports one by name. A connector is on when its folder exists and the operator profile
names it under `connectors.<name>` (`on`); a profile or config entry with no folder gives one notice line at the
start (`notices`), and the session runs.

The node owns what is the same for each connector. A connector supplies only what is its own (the `Connector`
contract):

- The hold and the approve: a `connect` order waits for the operator's approve, in `auto` and in `hold`. The approve
  saves it `pending` with a nonce before any request leaves (`approved`).
- One open order for all connectors, and no other work beside it (`move_errors`, `decode_move`).
- The wait between two beats and the landing of events: no beat waits for an order. Each firing of the node is one
  short exchange (`step`): submit, send one answer, cancel, extend, or take the return. Between two beats the node
  reads the order's events (`land`), lands them on the record, saves, and only then acks them, so a kill never loses
  an event and a resume reads each one once. With no news the session waits and polls (`Poll`); the wait never parks.
- The trigger `order` for a question or an end (`triggered`).
- The recovery: a resume or a submit that timed out looks for the nonce at the service and adopts that order.
- The ledger: the connector's cost figure is booked on the session as `connectors_usd` and never counted against the
  allowance. The ceilings of an order come from the config only (`limits`); only the operator's `yes` to
  `order_stopped` extends a stopped order, by the same ceilings once more.

A return is one of two kinds. A document is unverified: it lands as one committed file on `order/<session>/<n>`, which
the snapshot's `artifacts` lists, and the move keeps a bounded excerpt. A branch is the candidate of the order's one
unit: the node verifies the bundle, fetches the one branch into `unit/<session>/<unit>`, refuses a branch that does
not descend from the order's base, cleans the model's attribution lines out of its commit messages as it cleans a
worker's (`worker.clean_attribution`), and its firing brings the grader and the gate, as a worker's attempt does. The
order stays `shipped` until the gate decides the unit (`concluded`), so a kill during the grade takes the return again.

The client of a connector's service is injected, as a `Runner` is (`connect`): the battery scripts it, and no test
reaches a real service. A secret of a connector (its files, `secrets`; its environment names, `child_drops`) never
enters an argv, an env, the record, a log, a snapshot or an event.
"""

from __future__ import annotations

import importlib
import secrets as tokens
import shutil
import subprocess
import tempfile
import time
from collections.abc import Callable, Mapping
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from protean import state
from protean.graph import console, grade, questions, worker
from protean.graph.budget import Caps
from protean.operator import load_operator
from protean.state import RUNTIME, Held, Order, OrderQuestion, Root, Task, Unit

Echo = Callable[[str], None]
PACKAGE = "protean.connectors"
FOLDER = Path(__file__).resolve().parents[1] / "connectors"  # one folder for each connector
DOES_MAX = 200  # the characters of a shell's description
REASON_MAX = 160  # the characters of the reason why a connector folder does not load
POLL_SECONDS = 10.0  # how often a wait reads the events of an order in flight (the battery sets 0)
EXCERPT = 4000  # characters of a document that the move keeps
# The kinds of event that a connector reports and the node lands: a step, a question, a question that the service
# closed another way, an alarm, a ceiling stop, the ship, and the three ends.
KINDS = ("question", "alarm", "shipped", "refused", "failed", "stopped", "cancelled", "step", "question_answered",
         "question_defaulted")
ENDS = ("refused", "failed", "cancelled")
STATUS = ("state", "spend", "limits", "summary", "stop_reason")  # the keys of a status that the node reads
IN_FLIGHT = ("pending", "submitted", "shipped")
GONE = "the service has no such order"  # the reason of an order the service answers 404 for (its state was reset)
GIT_ID = ["-c", "user.name=protean", "-c", "user.email=protean@protean.invalid", "-c", "commit.gpgsign=false"]
Clients = Mapping[str, Any]  # the client of each connector that is on, by name


def _silent(_: str) -> None:
    pass


class ConnectorError(Exception):
    """A request that the service of a connector did not answer well: `status` is its HTTP code, or None when the
    service did not answer (no connection, a timeout). A 401 counts as no answer, and a 404 for the open order ends it.
    Never an answer. The message never carries a secret."""

    def __init__(self, line: str, status: int | None = None) -> None:
        super().__init__(line)
        self.status = status


class Failed(Exception):
    """A connector cannot prepare the order on this machine: the order ends `failed`, with this text as its reason."""


@dataclass
class Return:
    """What a shipped order gives back (`Connector.take`): a `document` (bytes, unverified) and its `path` on the
    order's branch, the service's `notes`, and for an order with a unit its `branch` (the service's name for it) with
    the `bundle` that holds it; `refused` says why the branch cannot be taken (then the unit gets no candidate)."""

    document: bytes = b""
    path: str = ""
    notes: list[str] = field(default_factory=list)
    branch: str = ""
    bundle: bytes | None = None
    refused: str = ""


DecodeUnits = Callable[[object, Task], "tuple[list[Unit], list[str]]"]


class Connector:
    """The contract: what one connector supplies to the node, and nothing more. Its package holds one instance as
    `CONNECTOR`. The shell is `name` (the folder's name) and `does`; `instructions` is the one file of its
    instructions; `limits` are the default ceilings of an order, which `config.json` overrides under
    `connectors.<name>`; `env` names the environment variables that no child of the brain gets; `keeps` names the keys
    of its own status that the record keeps for its rows; `scenarios` is the folder of its dry scenarios.

    Each exchange takes the client that `connect` made and the order, and raises `ConnectorError` when the service
    does not answer well."""

    name: str = ""
    does: str = ""
    instructions: Path
    limits: dict[str, int | float]
    env: tuple[str, ...] = ()
    keeps: tuple[str, ...] = ()
    scenarios: Path | None = None

    # --- the profile entry and its secrets ---

    def check(self, entry: object, where: str) -> list[str]:
        """Why the profile's entry at `where` (`connectors.<name>`) is not usable; empty when it is."""
        raise NotImplementedError

    def secrets(self, entry: dict[str, Any]) -> list[str]:
        """The files that hold a secret of this connector: the sandboxes deny reading each one."""
        raise NotImplementedError

    def connect(self, entry: dict[str, Any], driver: str) -> Any:
        """The real client of the service for one session, which names itself `driver` there."""
        raise NotImplementedError

    # --- the thinker's order and what the operator sees ---

    def decode(self, value: object, task: Task, decode_units: DecodeUnits) -> tuple[dict[str, Any], list[Unit],
                                                                                    list[str]]:
        """The thinker's `order`: the order as the service gets it, the one unit of an order that returns a branch
        (none for one that returns a document; `decode_units` decodes it as a unit of a `task` move), and the errors.
        A ceiling in the order is an error: the config sets them."""
        raise NotImplementedError

    def rows(self, order: Order) -> list[dict[str, str]]:
        """The rows that the operator sees for the order, each a `label` and a `text`: from the order (`charter`)
        while it is held, else from the service's status as the brain last read it (`status`)."""
        raise NotImplementedError

    def progress(self, status: dict[str, Any]) -> str:
        """One short phrase of the order's progress for its move's line, or ""."""
        return ""

    # --- the exchanges ---

    def find(self, client: Any, order: Order) -> str | None:
        """The service's id of the order that carries `order.nonce`, or None: so a kill never opens a second one."""
        raise NotImplementedError

    def submit(self, client: Any, task: Task, order: Order, keep: Callable[[], None]) -> dict[str, Any]:
        """Send the approved order with `order.limits`; its status (with `id`). What the order starts from goes on the
        record (`order.base`, then `keep()` saves it) before any request leaves. `Failed` when it cannot be prepared."""
        raise NotImplementedError

    def events(self, client: Any, order: Order) -> list[dict[str, Any]]:
        """The order's events that this driver has not acked, each with its `seq` and a `type` of `KINDS`."""
        raise NotImplementedError

    def peek(self, client: Any, order: Order) -> bool:
        """One cheap look at the service: whether an event waits for this driver (False before the order has an id)."""
        raise NotImplementedError

    def ack(self, client: Any, order: Order, seq: int) -> None:
        """Move this driver's place marker past `seq`."""
        raise NotImplementedError

    def status(self, client: Any, order: Order) -> dict[str, Any]:
        """The order's status: `STATUS` and the connector's own `keeps`."""
        raise NotImplementedError

    def answer(self, client: Any, order: Order, question: str, text: str) -> None:
        """Send the thinker's answer to one question of the order."""
        raise NotImplementedError

    def cancel(self, client: Any, order: Order) -> dict[str, Any]:
        """Stop the order for good; its status."""
        raise NotImplementedError

    def extend(self, client: Any, order: Order, more: dict[str, Any]) -> dict[str, Any]:
        """Add `more` (the config's ceilings) to the order's limits; its status."""
        raise NotImplementedError

    def take(self, client: Any, order: Order) -> Return:
        """The return of a shipped order. A failure of the first request raises; a later failure that is an answer
        (not a 401) is a `Return` with `refused`."""
        raise NotImplementedError

    # --- the dry path ---

    def scripted(self, folder: Path) -> Any | None:
        """The scripted client of the dry scenario in `folder`, or None when it has none."""
        return None

    def dry_entry(self, root: Root) -> dict[str, Any]:
        """The profile entry of a scratch root whose service is scripted: no request leaves the machine."""
        raise NotImplementedError


# --- the list of the folder, and which connectors are on ---


def names() -> list[str]:
    """The name of each connector folder, sorted: each folder under `FOLDER` that holds an `__init__.py`."""
    if not FOLDER.is_dir():
        return []
    return sorted(path.name for path in FOLDER.iterdir()
                  if path.is_dir() and (path / "__init__.py").is_file() and path.name.isidentifier())


def _clause(text: str) -> str:
    """A reason as one short clause: one line, at most `REASON_MAX` characters."""
    text = " ".join(text.split())
    return text if len(text) <= REASON_MAX else text[:REASON_MAX - 1] + "…"


def _load(name: str) -> Connector | str:
    """The connector of the folder `name`, its shell checked (`check_shell`), or why it does not load, in one short
    clause: its code fails at import, its package gives no `CONNECTOR`, or its shell is not usable."""
    try:
        module = importlib.import_module(f"{PACKAGE}.{name}")
    except (Exception, SystemExit) as exc:  # noqa: BLE001 - a folder whose code fails is off, never fatal
        return _clause(f"its code fails at import ({type(exc).__name__}: {exc})")
    connector = getattr(module, "CONNECTOR", None)
    if connector is None:
        return "its package gives no CONNECTOR"
    try:
        problems = check_shell(connector, name)
    except Exception as exc:  # noqa: BLE001 - a shell that cannot be read is not usable
        return _clause(f"its shell cannot be read ({type(exc).__name__}: {exc})")
    return _clause("; ".join(problems)) if problems else connector


def load(name: str) -> Connector:
    """The connector of the folder `name`, its shell checked (`check_shell`); ValueError with the reason when it does
    not load."""
    found_ = _load(name)
    if isinstance(found_, str):
        raise ValueError(f"connector {name}: {found_}")
    return found_


def _own(name: str) -> Connector | None:
    """The connector of the folder `name` when it loads; None when the folder is not there or does not load (off)."""
    found_ = _load(name) if name in names() else None
    return None if isinstance(found_, str) else found_


def _survey() -> tuple[dict[str, Connector], dict[str, str]]:
    """Each connector folder: the connectors that load, by name, and the reason of each folder that does not."""
    good, bad = {}, {}
    for name in names():
        found_ = _load(name)
        if isinstance(found_, str):
            bad[name] = found_
        else:
            good[name] = found_
    return good, bad


def found() -> dict[str, Connector]:
    """Every connector whose folder exists and loads, by name. A folder that does not load is skipped: it is off,
    and `notices` gives one line for it. So a broken folder never stops a session or the lobby."""
    return _survey()[0]


def broken() -> dict[str, str]:
    """Each connector folder that does not load, by name, with the reason in one short clause."""
    return _survey()[1]


def check_shell(connector: Connector, folder: str) -> list[str]:
    """Why a connector's shell is not usable: its name is not its folder's, its description is not one line of text
    of at most `DOES_MAX` characters, it names no instructions file or that file does not exist, or its default limits
    are not an object."""
    problems = []
    name = getattr(connector, "name", None)
    if name != folder:
        problems.append(f"the shell's name {name!r} is not the folder's name {folder!r}")
    does = getattr(connector, "does", None)
    if not isinstance(does, str) or not does.strip() or "\n" in does:
        problems.append("the shell's description must be one line of text")
    elif len(does) > DOES_MAX:
        problems.append(f"the shell's description has {len(does)} characters; at most {DOES_MAX}")
    instructions = getattr(connector, "instructions", None)
    if instructions is None:
        problems.append("the connector names no instructions file")
    elif not Path(instructions).is_file():
        problems.append(f"the instructions file {instructions} does not exist")
    if not isinstance(getattr(connector, "limits", None), dict):
        problems.append("the connector has no default limits: an object of the ceilings of an order")
    return problems


def entries(root: Root) -> dict[str, dict[str, Any]]:
    """The profile's `connectors` entries, by name. A profile that does not load names none here: the seat that reads
    the profile raises on it."""
    try:
        return load_operator(root).connectors
    except (ValueError, OSError):
        return {}


def on(root: Root) -> dict[str, Connector]:
    """The connectors that are on: the folder exists and the profile names it."""
    named = entries(root)
    return {name: connector for name, connector in found().items() if name in named}


def notices(root: Root, caps: Caps | None = None) -> list[str]:
    """One line for each connector with no folder that the profile or the config (`caps.connectors`) names: it is
    off, and the session runs. A name that both name gets one line. Then one line for each connector folder that does
    not load (`broken`), on or off: its name and the reason; it is off, and the session runs."""
    named = {"the profile": set(entries(root)), "the config": set(caps.connectors) if caps is not None else set()}
    lines = []
    for name in sorted(set().union(*named.values()) - set(names())):
        who = [source for source, found_ in named.items() if name in found_]
        verb = "name" if len(who) > 1 else "names"
        lines.append(f"notice: {' and '.join(who)} {verb} the connector {name}, which has no folder here; it is off")
    for name, why in sorted(broken().items()):
        lines.append(f"notice: the connector {name} does not load, so it is off: {why}")
    return lines


def shells(root: Root) -> list[dict[str, str]]:
    """The shell of each connector that is on, as the snapshot lists it: `name` and `does`."""
    return [{"name": name, "does": connector.does} for name, connector in on(root).items()]


def folders(root: Root) -> list[Path]:
    """The folder of each connector that is on: the thinker reads its instructions there (one `--add-dir` each)."""
    return [Path(connector.instructions).resolve().parent for connector in on(root).values()]


def secrets(root: Root) -> list[str]:
    """The secret files of each connector that is on, which the sandboxes deny. This list fails closed: a profile that
    cannot be read or is not valid raises ValueError, so no sandboxed call starts without the deny of a secret file.
    A root with no profile file names no connector, and nothing is denied. A connector's own code names its secret
    files. When the profile names a connector whose code does not load, or whose folder is gone, the node cannot ask
    it, so each absolute path in that entry is denied: the deny never depends on code that failed."""
    try:
        named = load_operator(root).connectors
    except (ValueError, OSError) as exc:
        raise ValueError(f"no sandboxed call starts: the operator profile does not load, so the secret files of a "
                         f"connector cannot be denied ({exc})") from None
    good = found()
    paths: list[str] = []
    for name, entry in named.items():
        if name in good:
            paths.extend(good[name].secrets(entry))
        elif isinstance(entry, dict):
            paths.extend(value for value in entry.values() if isinstance(value, str) and Path(value).is_absolute())
    return paths


def child_drops() -> tuple[str, ...]:
    """The environment names that no child of the brain gets: each connector's own, whether it is on or off."""
    return tuple(name for connector in found().values() for name in connector.env)


def check_entry(name: str, entry: object, where: str) -> list[str]:
    """Why the profile's entry for `name` is not usable; nothing to check for a name with no folder, or with a folder
    that does not load (it is off)."""
    connector = _own(name)
    return connector.check(entry, where) if connector is not None else []


def check_limits(name: str, value: object, where: str) -> list[str]:
    """Why the config's ceilings for `name` are not usable: each key is one of the connector's limits, an integer
    where its default is one, else a number, above zero. Nothing to check for a name with no folder, or with a folder
    that does not load (it is off)."""
    if not isinstance(value, dict):
        return [f"{where} must be an object of ceilings, got {value!r}"]
    connector = _own(name)
    if connector is None:
        return []
    defaults, problems = connector.limits, []
    for key, number in value.items():
        if key not in defaults:
            problems.append(f"{where}.{key} is no ceiling of the connector {name} ({', '.join(defaults)})")
        elif isinstance(number, bool) or not isinstance(number, (int, float)) or number <= 0 or (
                isinstance(defaults[key], int) and not isinstance(number, int)):
            kind = "an integer" if isinstance(defaults[key], int) else "a number"
            problems.append(f"{where}.{key} must be {kind} above zero, got {number!r}")
    return problems


def connect(root: Root, name: str, driver: str) -> Any | None:
    """The real client of the connector `name` for one session, named `driver`; None when it is not on."""
    entry, connector = entries(root).get(name), _own(name)
    return None if entry is None or connector is None else connector.connect(entry, driver)


Connect = Callable[[Root, str, str], Any]


def clients(root: Root, task: Task, connect_: Connect = connect) -> dict[str, Any]:
    """The client of each connector that is on, for this session (`connect_`, injected as a runner is)."""
    return {name: connect_(root, name, driver_name(task)) for name in on(root)}


def driver_name(task: Task) -> str:
    """The name this session gives itself at a service: its own place marker there."""
    return f"protean-{task.id}"


def limits(caps: Caps, name: str) -> dict[str, Any]:
    """The ceilings of an order to `name`, from the config alone: the connector's defaults, under `config.json`'s
    `connectors.<name>`."""
    defaults = load(name).limits
    given = caps.connectors.get(name) or {}
    return {key: given.get(key, value) for key, value in defaults.items()}


# --- the thinker's move ---


def move_errors(kind: str, task: Task) -> list[str]:
    """Why a move of `kind` is not legal now. While an order is open, only a `reply` to one of its questions, a
    `connect` cancel, an `ask` and a `rest` are."""
    if state.order_open(task) and kind not in ("reply", "connect", "ask", "rest"):
        return [(f"an order is open ({task.order.move}): the legal moves are reply to a question of the order, "
                f"connect with cancel, ask and rest, not {kind}")]
    return []


def decode_move(value: object, task: Task, on_: Mapping[str, Connector],
                decode_units: DecodeUnits) -> tuple[str, dict[str, Any] | None, bool, list[Unit], list[str]]:
    """The `connect` move: `{"to": "<name>", "order": {...}}` or `{"to": "<name>", "cancel": true}`, `to` a
    connector that is on. An order that names a ceiling is refused by the node first (`ceiling_errors`), then the order
    is checked by its connector (`Connector.decode`), and it needs no open order and no other work beside it (a
    pending unit, a queued explore, a held progression); a cancel needs an open order to that connector. Returns
    (the name, the decoded order or None, whether it cancels, the order's unit, the errors)."""
    shape = 'connect must be {"to": "<connector>", "order": {...}} or {"to": "<connector>", "cancel": true}'
    if not isinstance(value, dict) or "to" not in value or len(set(value) & {"order", "cancel"}) != 1 \
            or not set(value) <= {"to", "order", "cancel"}:
        return "", None, False, [], [shape]
    to = value["to"]
    if not isinstance(to, str) or to not in on_:
        return "", None, False, [], [(f"connect.to names {to!r}, which is no connector that is on "
                                     f"({', '.join(on_) or 'none'})")]
    if "cancel" in value:
        errors = [] if value["cancel"] is True else ["connect.cancel must be true"]
        if not state.order_open(task):
            errors.append("connect cancel names no open order")
        elif task.order.connector != to:
            errors.append(f"connect cancel names {to}, and the open order goes to {task.order.connector}")
        return to, None, True, [], errors
    errors = ceiling_errors(value["order"], on_[to])
    charter, units, own = on_[to].decode(value["order"], task, decode_units)
    errors += own
    if state.order_open(task):
        errors.append(f"an order is open ({task.order.move}): one order at a time")
    busy = [u.id for u in task.units if u.status == "pending"]
    busy += [m.id for m in task.moves if m.kind == "explore" and m.outcome in ("pending", "running")]
    if busy or task.held is not None:
        errors.append("an order runs with no other work beside it: "
                      + (f"{', '.join(busy)} still wait" if busy else "something is held for approve"))
    return to, charter, False, units, errors


def ceiling_errors(order: object, connector: Connector) -> list[str]:
    """An order that names a ceiling is a decode error for the thinker, whatever the connector's own check says: a key
    of the connector's limits, or the key `limits`. The config sets the ceilings of an order."""
    if not isinstance(order, dict):
        return []
    named = [key for key in order if key == "limits" or key in connector.limits]
    return [f"connect.order names a ceiling ({', '.join(named)}): the config sets the ceilings of an order"] if named \
        else []


def reply_errors(value: dict[str, Any], task: Task) -> tuple[str, str, str, list[str]]:
    """A `reply` to a question of the open order: `{"question": "<id>", "answer": "...", "why": "<one sentence>"}`, the
    question open at the service and with no answer yet. Returns (question id, answer, why, errors); the answer's own
    bounds are the beat's reply bounds, checked by the caller."""
    if set(value) != {"question", "answer", "why"}:
        return "", "", "", ['a reply to the order must be {"question": "<id>", "answer": "...", "why": "..."}']
    qid, why, errors = value["question"], value["why"], []
    order = task.order if state.order_open(task) else None
    found_ = next((q for q in order.questions if q.id == qid), None) if order is not None else None
    if found_ is None:
        errors.append(f"reply names {qid!r}, which is no question of the open order")
    elif found_.reply is not None or found_.closed:
        errors.append(f"reply names {found_.id}, which already has an answer")
    if not isinstance(why, str) or not why.strip() or "\n" in why.strip():
        errors.append("reply.why must be one sentence on one line: the reason for the answer")
        why = ""
    return (found_.id if found_ is not None else ""), value.get("answer"), why.strip(), errors


def new_order(task: Task, move_id: str, name: str, charter: dict[str, Any], caps: Caps, unit: str = "") -> Order:
    """The order a `connect` move opens, held for approve, with the rows of its held card; its number counts the
    session's orders. `unit` is the order's one unit, when it returns a branch."""
    n = 1 if task.order is None else task.order.n + 1  # each earlier order, a dropped one too, kept its number
    order = Order(move=move_id, n=n, charter=dict(charter), limits=limits(caps, name), unit=unit, connector=name)
    order.rows = load(name).rows(order)
    return order


def held(task: Task, units: list[Unit]) -> Held:
    """The held card of the session's new order: its move, connector, rows, limits and unit."""
    order = task.order
    return Held(kind=state.ORDER, move=order.move, charter=dict(order.charter), limits=dict(order.limits),
                units=list(units), connector=order.connector, rows=[dict(row) for row in order.rows])


def approved(task: Task, held_: Held | None = None) -> None:
    """The operator approved the held order: it is saved `pending` with a fresh nonce, before any request leaves. The
    order's unit (`held.units`) enters the session here: the order's approve is its one hold."""
    order = task.order
    order.stage, order.nonce = "pending", tokens.token_hex(8)
    if held_ is not None:
        task.units.extend(held_.units)
    _rows(task)
    _outcome(task)


def unit_of(task: Task) -> Unit | None:
    """The one unit of the session's order, once it entered the session; None for an order that returns a document."""
    order = task.order
    if order is None or not order.unit:
        return None
    return next((u for u in task.units if u.id == order.unit), None)


def max_attempts(task: Task, unit: Unit, caps: Caps) -> int:
    """The attempts a unit has: one for the unit of the approved order (`state.order_unit`: the service's one
    branch), the config's for any other."""
    return 1 if unit.id == state.order_unit(task) else caps.max_attempts_per_unit


def return_unit(task: Task, exchange: str | None) -> str | None:
    """The unit the node's firing names: the order's unit for its return (the firing then brings the grader and the
    gate), else None."""
    order = task.order
    return order.unit or None if exchange == "return" and order is not None else None


def _unit_ends(task: Task) -> None:
    """The order ended before its return (refused, failed or cancelled): its unit that still waits fails with the
    order's end as its reason, so no worker ever runs it and the thinker hears of it (trigger `failed`)."""
    unit, order = unit_of(task), task.order
    if unit is not None and unit.status == "pending":
        unit.status = "failed"
        unit.summary = (f"the order ended before its return: {order.end}"
                        + (f": {order.reason}" if order.reason else ""))[:300]


def ask_cancel(task: Task, move: Any) -> str:
    """A `connect` cancel: the exchange is due, the next beat sends it. The order's open questions are withdrawn: no
    answer to them goes out, and none calls the thinker again."""
    task.order.cancel = True
    _withdraw(task.order)
    move.order = task.order.id
    return f"cancel of order {task.order.id or task.order.move} queued"


def replied(task: Task, qid: str, answer: str, why: str, move_id: str) -> None:
    """The thinker answered a question of the order: the next beat with no trigger sends it."""
    question = next(q for q in task.order.questions if q.id == qid)
    question.reply, question.why, question.move = answer, why, move_id
    order_move = _move(task)
    if order_move is not None:
        order_move.answers.append({"question": qid, "text": answer, "why": why})


# --- triage, pick and the wait ---


def in_flight(task: Task) -> bool:
    """The session's order is approved and not over: pending, submitted, or shipped with its return not taken."""
    return task.order is not None and task.order.stage in IN_FLIGHT


def triggered(task: Task) -> list[str]:
    """Trigger `order`: each question of the order with no answer from the thinker (while the thinker's own `ask` is
    not open, it does not rest on the order, and no cancel is due), or the order's move when the order ended since the
    thinker's last call (`Seen.orders`)."""
    order = task.order
    if order is None:
        return []
    if order.stage in state.ORDER_ENDED:
        seen = task.seen.orders if task.seen is not None else []
        return [] if order.move in seen else [order.move]
    asking = any(q.asker == state.DIRECTOR and q.status == "open" for q in task.questions)
    if order.stage not in ("submitted", "shipped") or asking or task.awaiting_thought or order.cancel:
        return []
    return [q.id for q in order.questions if q.reply is None and not q.closed]


def due(task: Task) -> str | None:
    """The exchange that the open order needs next, or None: `cancel`, `submit` (approved, pending), `extend`,
    `return` (shipped), or `answer <question>` (the oldest answer not sent). None while the service does not answer:
    the wait polls it, and the next beat tries again."""
    order = task.order
    if order is None or order.stage not in IN_FLIGHT or not order.reachable:
        return None
    if order.cancel:
        return "cancel"
    if order.stage == "pending":
        return "submit"
    if order.extend:
        return "extend"
    if order.stage == "shipped":
        return "return"
    question = next((q for q in order.questions if q.reply is not None and not q.sent and not q.closed), None)
    return None if question is None else f"answer {question.id}"


def stranded(root: Root, task: Task, clients_: Clients | None) -> str:
    """Why the session's order in flight can reach no service in this drive, in one short clause; "" when it can or
    when no order is in flight. Its connector is not on: its folder is not here, its folder does not load, or the
    profile does not name it. Or this drive has no client of it: the connector was turned on after the drive started.
    Then the session must not wait for the order (`beat._strand`)."""
    if not in_flight(task):
        return ""
    name = task.order.connector
    if name not in names():
        return f"the folder of the connector {name} is not here"
    why = _load(name)
    if isinstance(why, str):
        return _clause(f"the folder of the connector {name} does not load: {why}")
    try:
        named = load_operator(root).connectors
    except (ValueError, OSError) as exc:
        return _clause(f"the operator profile does not load ({exc})")
    if name not in named:
        return f"the operator profile has no entry connectors.{name}"
    if not clients_ or clients_.get(name) is None:
        return "this run of the session has no client of the connector"
    return ""


def stranded_text(task: Task, why: str) -> str:
    """The text of the runtime question that stops a session whose order in flight can reach no service: the
    connector, why it is not on, and the two ways on."""
    order = task.order
    return (f"Order {order.id or order.move} goes to the connector {order.connector}, which is not on: {why}. The "
            "session does not wait for the order. To continue the order, turn the connector on again (its folder and "
            f"the profile entry connectors.{order.connector}), then resume the session. Or close the session. A close "
            "cannot cancel the order at the service, so the service can continue to work on the order.")


def _client(task: Task, clients_: Clients | None) -> Any | None:
    """The client of the connector of the session's order, or None."""
    if clients_ is None or task.order is None:
        return None
    return clients_.get(task.order.connector)


class Poll:
    """What a wait between two beats calls while an order is in flight: at most every `POLL_SECONDS`, one look at the
    service. True ends the wait: an event waits to land, a service that did not answer answers again, or the service
    has no such order (a 404: the landing then ends the order)."""

    def __init__(self, task: Task, clients_: Clients | None, every: float | None = None) -> None:
        self.task, self.clients = task, clients_
        self.every = POLL_SECONDS if every is None else every
        self.next_at = 0.0

    def __call__(self) -> bool:
        order, client = self.task.order, _client(self.task, self.clients)
        if client is None or order is None or order.stage not in IN_FLIGHT or time.monotonic() < self.next_at:
            return False
        self.next_at = time.monotonic() + self.every
        try:
            waiting = load(order.connector).peek(client, order)
        except ConnectorError as exc:
            return exc.status == 404
        if not order.reachable:
            with state.LOCK:
                order.reachable = True
            return True
        return waiting


# --- the landing between two beats ---


def _log(task: Task, stage: str, **fields: Any) -> dict[str, Any]:
    """One `order` log event of the session's order: its connector, and its unit when it has one."""
    order = task.order
    return {"event": "order", "stage": stage, "connector": order.connector, "move": order.move, "order": order.id,
            **({"unit": order.unit} if order.unit else {}), **fields}


def _move(task: Task) -> Any:
    return next((m for m in task.moves if task.order is not None and m.id == task.order.move), None)


def outcome(order: Order) -> str:
    """One short line of the order's state, for its move's `outcome`."""
    name = order.id or "the order"
    status = order.status or {}
    if order.stage == "held":
        return "held for approve"
    if order.stage == "pending":
        return "approved; the submit is not confirmed"
    if order.stage in ("done", "ended"):
        said = f"{name}: {order.end}" + (f": {order.reason}" if order.reason else "")
        return " ".join(said.split())[:160]
    spend = (status.get("spend") or {}).get("cost_usd")
    parts = [f"{name}: {status.get('state') or order.stage}"]
    own = _own(order.connector)
    progress = own.progress(status) if own is not None else ""
    if order.stage == "shipped":
        parts = [f"{name}: shipped; the return waits"]
    elif progress:
        parts.append(progress)
    asked = sum(q.reply is None and not q.closed for q in order.questions)
    if asked and order.stage == "submitted":
        parts.append(f"{asked} question{'s' if asked != 1 else ''} open")
    if isinstance(spend, (int, float)):
        parts.append(f"${spend:.2f}")
    if not order.reachable:
        parts.append("the service does not answer")
    return ", ".join(parts)[:160]


def _outcome(task: Task) -> None:
    """The order's move says the order's state in one line; an order with a unit that ended says its unit's status
    too."""
    move = _move(task)
    if move is not None:
        move.outcome, move.order = outcome(task.order), task.order.id
        order, unit = task.order, unit_of(task)
        if unit is not None and order.stage in state.ORDER_ENDED:
            said = f"{order.id or 'the order'}: {order.end}; {unit.id} {unit.status}" + (
                f": {order.reason}" if order.reason else "")
            move.outcome = " ".join(said.split())[:160]


def _rows(task: Task) -> None:
    """The rows of the order, built again by its connector from what the record holds now."""
    order, own = task.order, _own(task.order.connector)
    if own is not None:
        order.rows = own.rows(order)


def _status(task: Task, snapshot: dict[str, Any]) -> None:
    """Keep the service's status as the brain read it (`STATUS` and the connector's `keeps`), build the rows again,
    and book what its cost figure added on the session's ledger."""
    order, connector = task.order, _own(task.order.connector)
    own = connector.keeps if connector is not None else ()
    order.status = {key: snapshot[key] for key in (*STATUS, *own) if key in snapshot}
    cost = (snapshot.get("spend") or {}).get("cost_usd")
    if isinstance(cost, (int, float)) and not isinstance(cost, bool) and cost > order.booked_usd:
        task.cost_usd += cost - order.booked_usd
        task.connectors_usd += cost - order.booked_usd
        order.booked_usd = float(cost)
    _rows(task)


def _unreachable(task: Task, root: Root, exc: ConnectorError) -> str:
    """The service did not answer (or refused the token): logged once until it answers again; the wait polls it."""
    order = task.order
    line = f"order {order.id or order.move}: the service does not answer ({exc})"
    if order.reachable:
        with state.LOCK:
            order.reachable = False
            _outcome(task)
            state.save(root, task)
            state.append_log(root, task.id, _log(task, "unreachable", error=str(exc)[:300]))
    return line


def _gone(task: Task, root: Root) -> str:
    """The service answered 404 for the open order: it has no such order (its state was reset). The order ends on the
    record, `failed`, so no wait and no exchange looks for it again; its waiting unit fails with it (`_save`), and the
    thinker hears of the end once (trigger `order`; a rest on the order wakes)."""
    order = task.order
    order.stage, order.end, order.reason = "ended", "failed", GONE
    order.cancel, order.extend, order.extend_to, order.stopped = False, False, {}, ""
    _withdraw(order)
    task.awaiting_thought = False
    _save(root, task, _log(task, "ended", end="failed", reason=GONE))
    return f"order {order.id}: {GONE}"


def _question(record: dict[str, Any]) -> OrderQuestion:
    def text(key: str) -> str:
        value = record.get(key)
        return value if isinstance(value, str) else ""
    options = record.get("options") if isinstance(record.get("options"), list) else []
    return OrderQuestion(id=str(record.get("id")), question=text("question"), context=text("context"),
                         options=[str(o) for o in options], suggested=text("suggested"),
                         reversible=record.get("reversible") is True, default=text("default"))


def _withdraw(order: Order) -> None:
    for question in order.questions:
        if question.reply is None and not question.closed:
            question.closed = "withdrawn"


def _land_one(task: Task, event: dict[str, Any]) -> tuple[list[dict[str, Any]], str | None]:
    """One event of the service onto the record: its `order` log events, and the stop reason when a ceiling stopped
    it."""
    order, kind = task.order, event.get("type")
    if kind == "step":
        return [{"stage": "step", "state": event.get("state")}], None
    if kind == "question" and isinstance(event.get("question"), dict):
        found_ = _question(event["question"])
        if all(q.id != found_.id for q in order.questions):
            order.questions.append(found_)
            task.awaiting_thought = False  # news for the thinker: a rest on the order wakes
        return [{"stage": "question", "question": found_.id, "text": found_.question}], None
    if kind in ("question_answered", "question_defaulted"):
        question = next((q for q in order.questions if q.id == event.get("question")), None)
        if question is None or question.sent:
            return [], None
        question.closed = "defaulted" if kind == "question_defaulted" else "answered"
        return [{"stage": "answered", "question": question.id, "by": event.get("by"),
                 "text": event.get("answer")}], None
    if kind == "alarm":
        return [{"stage": "alarm", "alarm": event.get("alarm"), "detail": event.get("detail", "")}], None
    if kind == "stopped":
        return [{"stage": "stopped", "reason": event.get("reason")}], str(event.get("reason") or "a ceiling")
    if kind == "shipped":
        order.stage = "shipped"
        _withdraw(order)
        task.awaiting_thought = False
        return [{"stage": "shipped"}], None
    if kind in ENDS:
        order.stage, order.end, order.reason = "ended", kind, str(event.get("reason") or "")
        _withdraw(order)
        task.awaiting_thought = False
        return [{"stage": "ended", "end": kind, "reason": order.reason}], None
    return [], None


def land(task: Task, root: Root, clients_: Clients | None, caps: Caps, echo: Echo = _silent) -> bool:
    """Between two beats: the events of the order in flight that this driver has not received, landed on the record
    in order (an event whose `seq` the record already holds is skipped: a kill between the save and the ack), the
    service's status read again, saved and logged, and only then acked. A ceiling stop is recorded on the order in the
    landing's save (`Order.stopped`), then opens the runtime question `order_stopped` (`_owed_stop`); a kill between
    the two leaves the record with the stop and no question, and the next landing opens it. A 404 from the service ends
    the order (`_gone`). True when an event landed."""
    order, client = task.order, _client(task, clients_)
    if client is None or order is None or order.stage != "submitted" or order.id is None:
        return False
    connector = load(order.connector)
    _owed_stop(task, root, caps)
    try:
        got = connector.events(client, order)
    except ConnectorError as exc:
        echo(_gone(task, root) if exc.status == 404 else _unreachable(task, root, exc))
        return False
    events = sorted((e for e in got or [] if isinstance(e, dict) and isinstance(e.get("seq"), int)),
                    key=lambda e: e["seq"])
    last = max([order.seq, *(e["seq"] for e in events)])
    fresh = [e for e in events if e["seq"] > order.seq]
    if not fresh and order.reachable:
        if events:
            _ack(connector, client, order, last)
        return False
    logged, stopped = [], None
    try:
        snapshot = connector.status(client, order) if fresh else None
    except ConnectorError as exc:
        if exc.status == 404:
            echo(_gone(task, root))
            return False
        snapshot = None
    with state.LOCK:
        order.reachable = True
        for event in fresh:
            lines, stop = _land_one(task, event)
            logged += [_log(task, line.pop("stage"), seq=event["seq"], **line) for line in lines]
            stopped = stop or stopped
        order.seq = last
        if stopped is not None:  # the stop is on the record in the save that lands it
            order.stopped = stopped
        if snapshot is not None:
            _status(task, snapshot)
        if order.stage == "ended":
            _unit_ends(task)
        _outcome(task)
        state.save(root, task)
        for event in logged:
            state.append_log(root, task.id, event)
    for event in logged:
        echo(f"order {order.id}: {event['stage']}" + (f" {event['state']}" if event.get("state") else "")
             + (f" {event['question']}" if event.get("question") else ""))
    _owed_stop(task, root, caps)
    _ack(connector, client, order, last)
    return bool(fresh)


def _owed_stop(task: Task, root: Root, caps: Caps) -> None:
    """The record shows a ceiling stop with no `order_stopped` question yet (`Order.stopped`): the question opens now,
    and its save clears the mark. So a kill never loses the question, and the question never opens twice."""
    order = task.order
    if not order.stopped:
        return
    with state.LOCK:
        reason, order.stopped = order.stopped, ""
        _stopped(task, root, caps, reason)


def _ack(connector: Connector, client: Any, order: Order, seq: int) -> None:
    """Move this driver's place marker; a failure is harmless: the next landing reads the events again and skips
    them by `seq`."""
    try:
        connector.ack(client, order, seq)
    except ConnectorError:
        pass


def _ceilings(more: dict[str, Any]) -> str:
    """The config's ceilings of an order in a few words: `max_usd 100, max_minutes 480`."""
    return ", ".join(f"{key} {value:g}" if isinstance(value, (int, float)) else f"{key} {value}"
                     for key, value in more.items())


def _stopped(task: Task, root: Root, caps: Caps, reason: str) -> None:
    """A ceiling stopped the order: a runtime hold for the operator, never a trigger for the thinker. A status with
    no cost figure gives a question that says so: an unknown spend is never shown as $0.00."""
    order, more = task.order, limits(caps, task.order.connector)
    spend = (order.status.get("spend") or {}).get("cost_usd")
    known = isinstance(spend, (int, float)) and not isinstance(spend, bool)
    spent = f"It has spent about ${spend:.2f} at list prices." if known else "Its spend is not known."
    text = (f"The {order.connector} connector stopped order {order.id} at a ceiling: {reason}. {spent} "
            f"Answer `yes` to extend it once more by the config's ceilings "
            f"({_ceilings(more)}), or `no` to cancel it.")
    questions.ask(root, task, RUNTIME, "order_stopped", text, order_stopped={"order": order.id, "move": order.move})


def consume(task: Task, question: state.Question) -> dict[str, Any]:
    """Act once on the operator's answer to `order_stopped`: `yes` makes the extension due, `no` the cancel (which
    withdraws the order's open questions, as the thinker's cancel does)."""
    order = task.order
    if order is not None and order.stage in IN_FLIGHT:
        if console.is_yes(question.answer or ""):
            order.extend, question.disposition = True, "extended"
        else:
            order.cancel, question.disposition = True, "cancelled"
            _withdraw(order)
    else:
        question.disposition = "continued"
    return {"event": "runtime_answer", "id": question.id, "reason": question.reason,
            "disposition": question.disposition}


# --- the node: one exchange per firing ---


def step(task: Task, caps: Caps, root: Root, client: Any | None, exchange: str | None,
         echo: Echo = _silent) -> str:
    """The node's act: the one exchange that pick drew (`due`), with the client of the order's connector. The beat's
    line."""
    order = task.order
    if client is None:
        return _unreachable(task, root, ConnectorError("no client of the service is connected"))
    connector = load(order.connector)
    if exchange == "cancel":
        return _cancel(task, root, connector, client)
    if exchange == "submit":
        return _submit(task, caps, root, connector, client)
    if exchange == "extend":
        return _extend(task, caps, root, connector, client)
    if exchange == "return":
        return _return(task, root, connector, client)
    if exchange is not None and exchange.startswith("answer "):
        return _answer(task, root, connector, client, exchange.split(" ", 1)[1])
    return f"order {order.id or order.move}: nothing to exchange"


def _save(root: Root, task: Task, *events: dict[str, Any]) -> None:
    """Save the record after an exchange, then log its events. An order that ended takes its waiting unit with it
    (`_unit_ends`)."""
    with state.LOCK:
        if task.order.stage == "ended":
            _unit_ends(task)
        _outcome(task)
        state.save(root, task)
        for event in events:
            state.append_log(root, task.id, event)


def _submit(task: Task, caps: Caps, root: Root, connector: Connector, client: Any) -> str:
    """The approved order goes to the service: first the nonce is looked for there (a resume, or a submit that timed
    out, adopts that order); else the connector submits it with the config's ceilings, and puts what the order starts
    from on the pending record before any request leaves. A refusal (a 4xx other than 401) ends the order; a service
    that does not answer, a 401 or a 5xx (the service may have opened the order) leaves it pending, and the next beat
    looks for the nonce first."""
    order = task.order
    order.limits = limits(caps, order.connector)
    try:
        adopted = connector.find(client, order)
    except ConnectorError as exc:
        return _unreachable(task, root, exc)
    if adopted is not None:
        order.id, order.stage = str(adopted), "submitted"
        _save(root, task, _log(task, "submitted", adopted=True, limits=order.limits))
        return f"order {order.id}: adopted by its mark (no second order)"
    try:
        snapshot = connector.submit(client, task, order, lambda: _save(root, task))
    except ConnectorError as exc:
        if exc.status is not None and exc.status != 401 and exc.status < 500:
            order.stage, order.end, order.reason = "ended", "failed", f"the service refused the order: {exc}"[:300]
            _save(root, task, _log(task, "ended", end="failed", reason=order.reason))
            return f"order {order.move}: {order.reason}"
        try:
            adopted = connector.find(client, order)
        except ConnectorError:
            adopted = None
        if adopted is None:
            return _unreachable(task, root, exc)
        snapshot = {"id": adopted}
    except Failed as exc:
        order.stage, order.end, order.reason = "ended", "failed", str(exc)[:300]
        _save(root, task, _log(task, "ended", end="failed", reason=order.reason))
        return f"order {order.move}: {order.reason}"
    order.id, order.stage = str(snapshot["id"]), "submitted"
    if "state" in snapshot:
        _status(task, snapshot)
    _save(root, task, _log(task, "submitted", adopted=False, limits=order.limits))
    return f"order {order.id}: submitted with the config's ceilings"


def _answer(task: Task, root: Root, connector: Connector, client: Any, qid: str) -> str:
    """One answer of the thinker goes to the service. A question the service closed meanwhile is closed here too."""
    order = task.order
    question = next(q for q in order.questions if q.id == qid)
    try:
        connector.answer(client, order, qid, question.reply)
    except ConnectorError as exc:
        if exc.status is None or exc.status == 401:
            return _unreachable(task, root, exc)
        question.closed = f"refused: {exc}"[:200]
        _save(root, task, _log(task, "answered", question=qid, by="driver", text=question.reply,
                               refused=str(exc)[:300]))
        return f"order {order.id}: the service refused the answer to {qid} ({exc})"
    question.sent = True
    _save(root, task, _log(task, "answered", question=qid, by="driver", text=question.reply))
    return f"order {order.id}: answered {qid}"


def _cancel(task: Task, root: Root, connector: Connector, client: Any) -> str:
    """The order stops for good at the service. A pending order whose submit never landed ends with no request. A 404
    ends the order on the record (`_gone`). An order that shipped before the cancel keeps no open question."""
    order = task.order
    if order.id is None:
        try:
            adopted = connector.find(client, order)
        except ConnectorError as exc:
            return _unreachable(task, root, exc)
        if adopted is None:
            order.stage, order.end, order.cancel = "ended", "cancelled", False
            order.reason = "cancelled before the submit"
            _save(root, task, _log(task, "ended", end="cancelled", reason=order.reason))
            return f"order {order.move}: cancelled before the submit"
        order.id = str(adopted)
    try:
        snapshot = connector.cancel(client, order)
    except ConnectorError as exc:
        if exc.status is None or exc.status == 401:
            return _unreachable(task, root, exc)
        if exc.status == 404:
            return _gone(task, root)
        try:
            snapshot = connector.status(client, order)
        except ConnectorError as again:
            return _gone(task, root) if again.status == 404 else _unreachable(task, root, again)
    _status(task, snapshot)
    end = snapshot.get("state") if snapshot.get("state") in ("shipped", *ENDS) else "cancelled"
    order.cancel = False
    if end == "shipped":  # it shipped before the cancel reached it: the return is still taken
        order.stage = "shipped"
        _withdraw(order)
        _save(root, task, _log(task, "shipped"))
        return f"order {order.id}: shipped before the cancel"
    order.stage, order.end, order.reason = "ended", end, str(snapshot.get("stop_reason") or "the driver cancelled")
    _withdraw(order)
    _save(root, task, _log(task, "ended", end=end, reason=order.reason))
    return f"order {order.id}: {end}"


def _extend(task: Task, caps: Caps, root: Root, connector: Connector, client: Any) -> str:
    """A `yes` to `order_stopped`: the order's ceilings grow by the config's once more, and never twice. The service's
    `extend` adds to its limits, so before the request leaves, the record saves the limits that it reaches
    (`Order.extend_to`: the order's limits as the service last reported them, plus the config's ceilings). With that
    target on the record, the extension is in doubt: a retry or a resume reads the order's status first, and sends
    the extension only while every limit of the service is still below its target."""
    order, more = task.order, limits(caps, task.order.connector)
    if order.extend_to:
        try:
            snapshot = connector.status(client, order)
        except ConnectorError as exc:  # whether the first request landed is not known: nothing is sent
            return _gone(task, root) if exc.status == 404 else _unreachable(task, root, exc)
        _status(task, snapshot)
        if _reached(snapshot.get("limits"), order.extend_to):
            order.extend, order.extend_to = False, {}
            _save(root, task, _log(task, "extended", already=True, **more))
            return f"order {order.id}: the extension had reached the service already"
    else:
        now = order.status.get("limits") if isinstance(order.status.get("limits"), dict) else {}
        order.extend_to = {key: _number(now.get(key, order.limits.get(key))) + more[key] for key in more}
        _save(root, task)
    try:
        snapshot = connector.extend(client, order, dict(more))
    except ConnectorError as exc:
        if exc.status is None or exc.status == 401:
            return _unreachable(task, root, exc)
        order.extend, order.extend_to = False, {}
        _save(root, task, _log(task, "extended", refused=str(exc)[:300], **more))
        return f"order {order.id}: the service refused the extension ({exc})"
    order.extend, order.extend_to = False, {}
    _status(task, snapshot)
    _save(root, task, _log(task, "extended", **more))
    return f"order {order.id}: extended by the config's ceilings"


def _number(value: Any) -> float:
    """A limit as a number: 0 when it is none."""
    return float(value) if isinstance(value, (int, float)) and not isinstance(value, bool) else 0.0


def _reached(now: Any, target: dict[str, Any]) -> bool:
    """Whether the service's limits show that an extension in doubt landed: one limit at or above its target, or
    limits that cannot be compared. Then nothing is sent again, so one `yes` never widens an order twice."""
    if not isinstance(now, dict):
        return True
    return any(not isinstance(now.get(key), (int, float)) or isinstance(now.get(key), bool) or now[key] >= goal
               for key, goal in target.items())


# --- the return: a document, or a branch for the order's unit ---


def git(args: list[str], cwd: Path, data: bytes | None = None, env: dict[str, str] | None = None) -> str:
    """One hardened git command of the brain in `cwd`, under the brain's own identity; its stdout, or
    `worker.WorkerError` with git's message."""
    proc = subprocess.run(["git", *grade.GIT_HARDENING, *GIT_ID, *args], cwd=cwd, input=data, capture_output=True,
                          env={**grade.git_env(), **(env or {})})
    if proc.returncode != 0:
        raise worker.WorkerError(f"git {' '.join(args[:2])}: {proc.stderr.decode('utf-8', 'replace').strip()}")
    return proc.stdout.decode("utf-8", "replace").strip()


def _commit_document(task: Task, order: Order, data: bytes, path: str) -> str:
    """The document as one committed file at `path` on `order/<session>/<n>`, on top of the commit the order was given;
    returns the branch. Plumbing only: nothing is checked out in the workspace."""
    workspace, branch = Path(task.workspace), f"order/{task.id}/{order.n}"
    base = order.base or git(["rev-parse", "--verify", "HEAD^{commit}"], workspace)
    blob = git(["hash-object", "-w", "--stdin"], workspace, data=data)
    index = Path(tempfile.mkdtemp(prefix="protean-order-index-"))
    try:
        env = {"GIT_INDEX_FILE": str(index / "index")}
        git(["read-tree", base], workspace, env=env)
        git(["update-index", "--add", "--cacheinfo", f"100644,{blob},{path}"], workspace, env=env)
        tree = git(["write-tree"], workspace, env=env)
    finally:
        shutil.rmtree(index, ignore_errors=True)
    commit = git(["commit-tree", tree, "-p", base, "-m", f"protean: the {order.connector} report of order {order.id}"],
                  workspace)
    git(["update-ref", f"refs/heads/{branch}", commit], workspace)
    return branch


def _keep_document(task: Task, order: Order, data: bytes, path: str) -> str | None:
    """The document committed on its branch (`_commit_document`), and a bounded excerpt of it on the move, unverified;
    returns the branch, None when there was no document or it could not be committed (then `order.reason` says
    why)."""
    move = _move(task)
    branch = None
    if data:
        try:
            branch = _commit_document(task, order, data, path)
        except worker.WorkerError as exc:
            order.reason = f"the report could not be committed: {exc}"[:300]
    text = data.decode("utf-8", "replace")
    if move is not None:
        move.report = text if len(text) <= EXCERPT else text[:EXCERPT - 1] + "…"
        move.branch, move.paths = branch, [path] if branch else []
    return branch


def _taken(task: Task, root: Root, connector: Connector, client: Any) -> Return | str:
    """The connector's return of the shipped order, or the beat's line when the service did not answer (the return
    stays due) or has no such order (a 404 for the first request: the order ends, `_gone`). Any other failure of the
    first request is a `Return` that `refused` names."""
    order = task.order
    try:
        return connector.take(client, order)
    except ConnectorError as exc:
        if exc.status is None or exc.status == 401:
            return _unreachable(task, root, exc)
        if exc.status == 404:
            return _gone(task, root)
        return Return(refused=f"the return could not be taken: {exc}")


def _return(task: Task, root: Root, connector: Connector, client: Any) -> str:
    """The shipped order's return when it returns a document: the document committed on its branch. The move keeps an
    excerpt, unverified; nothing grades a document. A return with no document ends the order `failed`: the document
    is all that such an order delivers, so an order with none never ends `shipped`."""
    order = task.order
    taken = _taken(task, root, connector, client)
    if isinstance(taken, str):
        return taken
    if taken.refused or not taken.document:
        order.stage, order.end = "ended", "failed"
        order.reason = (taken.refused or f"the {order.connector} connector returned no document")[:300]
        _save(root, task, _log(task, "ended", end="failed", reason=order.reason))
        return f"order {order.id}: {order.reason}"
    branch = _keep_document(task, order, taken.document, taken.path)
    order.stage, order.end = "done", "shipped"
    order.notes = [str(n) for n in taken.notes][:20]
    _save(root, task, _log(task, "ended", end="shipped", reason=order.reason, branch=branch,
                           path=taken.path if branch else None, notes=order.notes))
    return f"order {order.id}: shipped; report on {branch} (unverified)" if branch else f"order {order.id}: shipped"


Taken = tuple[Unit, worker.WorkerResult, str]  # the return of an order with a unit: its unit, the candidate, the tip


def take_unit(task: Task, root: Root, client: Any | None, echo: Echo = _silent) -> tuple[str, Taken | None]:
    """The return of a shipped order with a unit, the node's exchange when its firing names the unit: the document,
    kept as an order with no unit keeps it, then the service's branch as the unit's one candidate (`_candidate`),
    handed to the grader and the gate with the accepted tip it must extend, as a worker's attempt is. A return that the
    service refused, or one that `_candidate` refuses, is a candidate that delivered nothing, with the plain reason, so
    the grader fails the unit and nothing moves. Nothing is saved here: the gate's verdict saves the unit and the
    order's end together (`concluded`), so a kill before it takes the return again. None, with the beat's line, when
    the service did not answer (the return stays due and nothing is graded), when it has no such order (a 404 for the
    first request: the order ends and its unit fails, `_gone`), or when the unit was already decided (the order ends
    now)."""
    order, unit = task.order, unit_of(task)
    if unit is None:
        order.stage, order.end, order.reason = "ended", "failed", f"its unit {order.unit} is not in the session"
        _save(root, task, _log(task, "ended", end="failed", reason=order.reason))
        return f"order {order.id}: {order.reason}", None
    if unit.status != "pending":
        concluded(task, unit, root)
        _save(root, task)
        return f"order {order.id}: {order.end}; {unit.id} was {unit.status}", None
    if client is None:
        return _unreachable(task, root, ConnectorError("no client of the service is connected")), None
    taken = _taken(task, root, load(order.connector), client)
    if isinstance(taken, str):
        return taken, None
    order.reason = ""
    kept = _keep_document(task, order, taken.document, taken.path) if taken.document else None
    order.notes = [str(n) for n in taken.notes][:20]
    unit.attempts = 1  # its one attempt, set again (never added) when a kill makes the beat take the return again
    clone = root.clones_dir(task.id).resolve() / unit.id  # where a worker's clone would be: the order has none
    res = (_refused(order, clone, taken.refused[:300], taken.branch) if taken.refused
           else _candidate(task, order, unit, taken.branch, taken.bundle, clone))
    order.reason = order.reason or res.delivery_note[:300]
    line = (f"order {order.id}: shipped; its branch {taken.branch} is {unit.id}'s candidate on {res.branch}"
            if res.delivered else f"order {order.id}: shipped; {unit.id} gets no candidate: {res.delivery_note}")
    echo(line + (f"; report on {kept} (unverified)" if kept else ""))
    return line[:300], (unit, res, order.base or "")


def _refused(order: Order, clone: Path, why: str, named: str = "", ref: str = "",
             candidate: str = "") -> worker.WorkerResult:
    """A return the unit cannot be graded on: a candidate that delivered nothing, with `why` as its plain reason.
    `named` is the service's branch name; `ref`, the unit's branch in the workspace when one was fetched, else ""."""
    said = (f"the {order.connector}'s branch {named} of order {order.id}" if named
            else f"the {order.connector}'s return of order {order.id}")
    return worker.WorkerResult(0, 0.0, said, clone, ref, [], False, why, candidate)


def _heads(bundle_file: Path, workspace: Path) -> dict[str, str]:
    """{ref: commit} of a bundle file that git verified."""
    heads = {}
    for line in git(["bundle", "list-heads", str(bundle_file)], workspace).splitlines():
        sha, _, ref = line.partition(" ")
        if ref:
            heads[ref.strip()] = sha.strip()
    return heads


def _candidate(task: Task, order: Order, unit: Unit, branch: str, data: bytes | None,
               clone: Path) -> worker.WorkerResult:
    """The service's branch as `unit`'s candidate. The bundle is outside input: written to a private folder, verified
    by git in the workspace (its prerequisite commits must be there), and only the one branch the return names is
    fetched (no tags, no FETCH_HEAD), into the unit's own ref `unit/<session>/<unit>`. The accepted tip must still be
    the order's base, and the fetched commit must descend from it; a branch that does not is deleted again. Then its
    commit messages lose the model's attribution lines (`worker.clean_attribution`), so the candidate is the cleaned
    tip; a range that stays as it is adds its one line to the summary. What changed is read in the workspace from the
    base. Any refusal is a candidate that delivered nothing (`_refused`)."""
    workspace, ours, who = Path(task.workspace), f"unit/{task.id}/{unit.id}", order.connector
    if not branch:
        return _refused(order, clone, f"the {who}'s result names no branch, so nothing came back to grade")
    if not data:
        return _refused(order, clone, f"the {who} sent an empty bundle for its branch {branch}", branch)
    folder = Path(tempfile.mkdtemp(prefix="protean-branch-"))
    try:
        path = folder / "changes.bundle"
        path.write_bytes(data)
        path.chmod(0o600)
        try:
            git(["bundle", "verify", "--quiet", str(path)], workspace)
            heads = _heads(path, workspace)
        except worker.WorkerError as exc:
            return _refused(order, clone, f"git does not verify the {who}'s bundle: {exc}"[:300], branch)
        want = f"refs/heads/{branch}"
        if want not in heads:
            return _refused(order, clone, f"the {who}'s bundle holds no branch {branch}", branch)
        try:
            tip = worker.accepted_tip(task)
        except worker.WorkerError as exc:
            return _refused(order, clone, f"the accepted tip cannot be read: {exc}"[:300], branch)
        if not order.base or tip != order.base:
            return _refused(order, clone, f"the accepted tip {tip[:12]} is not the order's base "
                                          f"{(order.base or 'unknown')[:12]}: it moved since the submit", branch)
        try:  # forced: a take after a kill fetches the service's branch again over the one that the first take cleaned
            git(["fetch", "--quiet", "--no-tags", "--no-write-fetch-head", str(path), f"+{want}:refs/heads/{ours}"],
                 workspace)
            candidate = git(["rev-parse", "--verify", f"refs/heads/{ours}^{{commit}}"], workspace)
        except worker.WorkerError as exc:
            return _refused(order, clone, f"the {who}'s branch could not be fetched: {exc}"[:300], branch)
        try:
            git(["merge-base", "--is-ancestor", order.base, candidate], workspace)
        except worker.WorkerError:
            git(["update-ref", "-d", f"refs/heads/{ours}", candidate], workspace)
            return _refused(order, clone, f"the {who}'s branch {branch} does not descend from the order's base "
                                          f"{order.base[:12]}", branch)
        cleaned = worker.clean_attribution(workspace, order.base, ours, f"{unit.id}: {unit.intent}")
        candidate = cleaned.tip or candidate
        said = f"the {who}'s branch {branch} of order {order.id}" + (f" [{cleaned.left}]" if cleaned.left else "")
        changed = worker.changed_paths(workspace, order.base, f"refs/heads/{ours}")
        if not changed:
            return _refused(order, clone, "no change on the branch: nothing was delivered", branch, ours, candidate)
        return worker.WorkerResult(0, 0.0, said, clone, ours, changed, True, "", candidate)
    finally:
        shutil.rmtree(folder, ignore_errors=True)


def concluded(task: Task, unit: Unit, root: Root) -> None:
    """The gate decided a unit (`beat._conclude`, before its save): when it is the order's unit, the order ends with
    it, `done` and shipped, its move says how (`_outcome`), and the `order` event `ended` names the unit's status.
    Nothing for any other unit."""
    order = task.order
    if order is None or order.unit != unit.id or order.stage != "shipped" or unit.status == "pending":
        return
    order.stage, order.end = "done", "shipped"
    _outcome(task)
    move = _move(task)
    branch = move.branch if move is not None else None
    path = move.paths[0] if move is not None and move.paths else None
    state.append_log(root, task.id, _log(task, "ended", end="shipped", reason=order.reason, branch=branch,
                                         path=path if branch else None, notes=order.notes, status=unit.status))


def close(root: Root, task_id: str, clients_: Clients | None) -> str | None:
    """`close` cancels the order: on the record as the close saved it, the cancel that the close made due is sent, and
    the record saved again. None when no order was in flight."""
    with state.LOCK:
        try:
            task = state.load(root, task_id)
        except (OSError, ValueError):
            return None
    if not in_flight(task) or not task.order.cancel:
        return None
    client = _client(task, clients_)
    if client is None:
        return f"order {task.order.id}: the close could not cancel it (no client of the service)"
    task.order.reachable = True
    return _cancel(task, root, load(task.order.connector), client)


# --- what the thinker is shown ---


def order_view(task: Task) -> dict[str, Any] | None:
    """The session's order as the thinker sees it (null before the first): its connector, move, id, stage, the
    service's state, the connector's rows, the order as decoded (`charter`), its `unit` (null for an order with no
    unit; the unit itself is in `units`), the questions still open with any answer given, the summary, the spend, and
    how it ended."""
    order = task.order
    if order is None or order.stage == "dropped":
        return None
    status = order.status or {}
    return {
        "connector": order.connector, "move": order.move, "id": order.id, "stage": order.stage,
        "state": status.get("state"), "rows": [dict(row) for row in order.rows], "charter": dict(order.charter),
        "unit": order.unit or None,
        "questions": [{"id": q.id, "question": q.question, "context": q.context, "options": list(q.options),
                       "suggested": q.suggested, "reversible": q.reversible, "default": q.default,
                       "answer": q.reply} for q in order.questions if not q.closed and not q.sent],
        "summary": status.get("summary", ""), "spend_usd": order.booked_usd, "reachable": order.reachable,
        "end": order.end or None, "reason": order.reason or None,
    }


def message_view(root: Root, task: Task) -> dict[str, Any] | None:
    """What the thinker's message carries about connectors, only when one is on: `connectors`, one shell for each
    (`name`, `does`, and the path of its `instructions` file, never a line of it), and `order`, the session's order
    (`order_view`). None when no connector is on: the message then has neither key."""
    turned_on = on(root)
    if not turned_on:
        return None
    return {"connectors": [{"name": name, "does": connector.does,
                            "instructions": str(Path(connector.instructions).resolve())}
                           for name, connector in turned_on.items()],
            "order": order_view(task)}
