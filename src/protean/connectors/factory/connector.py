"""The software factory as a connector: its shell, its limits, its order (the charter), its rows and its exchanges
with the factory's door.

A Protean session hands the factory one large task as an order: the thinker writes the charter (a `connect` move to
`factory`), the operator approves it, and the factory plans and runs the order on its own host. The connectors node
(`protean.graph.connectors`) owns the hold, the wait, the landing of events, the recovery and the ledger; this module
supplies only what is the factory's own.

The door's rows carry the goal and no notes, so the nonce of an order rides in both: in the notes, and as a last line
of the goal (`charter_sent`). A report order returns one document, `factory-report.md`. A fix order (`returns: fix`)
is one unit with one attempt: its charter carries the unit's id and predicates, as a unit of a `task` move does, and
its `check_command` is the unit's first `command` predicate. The order starts from the accepted tip (`bundle`), and its
return is the factory's `changes.bundle` with the one branch that the result names.
"""

from __future__ import annotations

import json
import shutil
import tempfile
from collections.abc import Callable
from pathlib import Path
from typing import Any

from protean import state
from protean.connectors.factory.door import Door, FactoryError
from protean.graph import connectors, worker
from protean.graph.connectors import Connector, DecodeUnits, Failed, Return
from protean.state import Order, Root, Task, Unit

HERE = Path(__file__).resolve().parent
REPORT_PATH = "factory-report.md"  # the report's path on its branch
REPORT_FILE = "report.md"  # the report's name under the order's `out/` at the factory
CHANGES_FILE = "changes.bundle"  # a fix order's branch under the order's `out/` at the factory
CHARTER_KEYS = ("goal", "done_test", "returns", "check_command", "decide_alone", "notes", "force")
FIX_KEYS = ("unit", "predicates")  # a fix order's unit, which the brain keeps: never sent to the door
CEILING_KEYS = ("max_usd", "max_agents", "max_minutes", "concurrency", "limits")
RETURNS = ("report", "fix")
LABELS = {"goal": "Goal", "done_test": "Done test", "returns": "Returns", "check_command": "Check command",
          "decide_alone": "Decide alone", "notes": "Notes", "force": "Force"}


# --- the charter ---


def decode_charter(value: object) -> tuple[dict[str, Any], list[str]]:
    """A factory order's charter: `goal` (non-empty text) and optional `done_test`, `check_command`, `decide_alone`,
    `notes` (text), `returns` (`report` or `fix`) and `force` (true or false); a fix order also carries its unit
    (`unit`, `predicates`: `decode_fix`), which stays out of the charter the door receives. A ceiling is a decode error
    (the config sets them), and so is any other key."""
    if not isinstance(value, dict):
        return {}, ['connect.order must be a charter object: {"goal": "...", "done_test": "...", ...}']
    errors = []
    ceilings = [key for key in value if key in CEILING_KEYS]
    if ceilings:
        errors.append(f"a charter names no ceiling ({', '.join(ceilings)}): the config sets the ceilings of an order")
    returns = value.get("returns", "report")
    keys = CHARTER_KEYS + (FIX_KEYS if returns == "fix" else ())
    unknown = [key for key in value if key not in keys and key not in CEILING_KEYS]
    if unknown:
        errors.append(f"a charter holds only {', '.join(keys)}; drop {', '.join(map(repr, unknown))}"
                      + ("" if returns == "fix" else " (unit and predicates belong to a fix order)"))
    goal = value.get("goal")
    if not isinstance(goal, str) or not goal.strip():
        errors.append("connect.order.goal must be non-empty text")
    if returns not in RETURNS:
        errors.append(f"connect.order.returns must be report or fix, not {returns!r}")
    force = value.get("force", False)
    if not isinstance(force, bool):
        errors.append("connect.order.force must be true or false")
    texts = {}
    for key in ("done_test", "check_command", "decide_alone", "notes"):
        text = value.get(key, "")
        if not isinstance(text, str):
            errors.append(f"connect.order.{key} must be text")
            text = ""
        texts[key] = text.strip()
    charter = {"goal": goal.strip() if isinstance(goal, str) else "", "done_test": texts["done_test"],
               "returns": returns if returns in RETURNS else "report", "check_command": texts["check_command"],
               "decide_alone": texts["decide_alone"], "notes": texts["notes"], "force": force is True}
    return charter, errors


def decode_fix(value: dict[str, Any], charter: dict[str, Any], task: Task,
               decode_units: DecodeUnits) -> tuple[list[Unit], list[str]]:
    """A fix order's one unit: its id (`unit`) and its `predicates`, decoded as a unit of a `task` move is
    (`decode_units`, the decoder's own validation: kinds, paths, `protected` on a retained command), with the charter's
    goal as its intent. It names no `needs` (it starts from the accepted tip) and no predicate `parents` (no branch is
    admitted for a fix order). The charter's `check_command` is the unit's first `command` predicate: the brain sets it
    when the charter names none, and another command is a decode error."""
    errors = []
    uid, predicates = value.get("unit"), value.get("predicates")
    if not isinstance(uid, str) or not uid.strip():
        errors.append('a fix order names its unit in connect.order.unit: {"unit": "<id>", "predicates": [...]}')
    if not isinstance(predicates, list) or not predicates:
        errors.append("a fix order carries its unit's predicates in connect.order.predicates, as a unit does")
    elif any(isinstance(p, dict) and p.get("parents") for p in predicates):
        errors.append("connect.order: a fix order's predicates carry no parents; no branch is admitted for a fix order")
    if errors:
        return [], errors
    units, errors = decode_units([{"id": uid, "intent": charter["goal"] or "the fix order",
                                   "predicates": predicates}], task)
    if errors or len(units) != 1:
        return [], [f"connect.order: {error}" for error in errors] or ["connect.order: the unit could not be read"]
    unit = units[0]
    first = next((str(p.args.get("cmd", "")) for p in unit.predicates if p.kind == "command"), "")
    if charter["check_command"] and charter["check_command"] != first:
        errors.append(f"connect.order.check_command is the unit's first command predicate ({first or 'none'}): "
                      "drop it, or make it that command")
    charter["check_command"] = first
    return ([] if errors else [unit]), errors


def charter_sent(order: Order) -> dict[str, Any]:
    """The charter as the door receives it: the thinker's, with the nonce in its notes and as the goal's last line (the
    door's list of orders shows the goal, never the notes)."""
    mark = f"protean order mark {order.nonce}"
    charter = dict(order.charter)
    charter["notes"] = (charter.get("notes", "") + f"\n\n{mark}").strip()
    charter["goal"] = charter["goal"] + f"\n\n({mark}: the driver finds its order by this mark.)"
    return charter


def bundle(task: Task, target: Path) -> str:
    """The workspace as one git bundle with one ref: the accepted work when a unit is integrated, else the workspace's
    HEAD. A fix order always sends the accepted tip, `task/<session>`, which it starts at the workspace's HEAD when it
    does not exist yet (`worker.accepted_tip`, as a first unit does), so its branch can move that ref. Returns the
    commit it carries."""
    workspace = Path(task.workspace)
    fix = task.order is not None and bool(task.order.unit)
    if fix:
        worker.accepted_tip(task)
    ref = worker.accepted_ref(task) if fix or state.accepted_work(task) else "HEAD"
    base = connectors.git(["rev-parse", "--verify", f"{ref}^{{commit}}"], workspace)
    connectors.git(["bundle", "create", "--quiet", str(target), ref], workspace)
    return base


def _report_bytes(client: Any, order: Order, result: dict[str, Any]) -> bytes:
    """The report of a shipped order: the bytes of `report.md` when the result lists it, else the result's text."""
    if REPORT_FILE in (result.get("files") or []):
        return client.file(order.id, REPORT_FILE)
    return str(result.get("report") or "").encode()


def _counted(counts: Any) -> str:
    """`{state: n}` in a few words: `2 done, 1 running`; "" when nothing is counted."""
    if not isinstance(counts, dict):
        return ""
    return ", ".join(f"{n} {name}" for name, n in counts.items() if isinstance(n, int) and n)


class Factory(Connector):
    """The software factory: the contract of `protean.graph.connectors.Connector`, through its HTTP door."""

    name = "factory"
    does = ("The software factory: a service on its own host that runs one large task with many agents. It returns "
            "a report, or one branch for one unit.")
    instructions = HERE / "instructions.md"
    # The ruled defaults of 2026-11-17.
    limits = {"max_usd": 100.0, "max_agents": 150, "max_minutes": 480}  # noqa: RUF012 - code only reads them
    env = ("FACTORY_TOKEN",)  # a shell may export the door's token: no child of the brain gets it
    keeps = ("step", "counts", "lanes")
    scenarios = HERE / "scenarios"

    def check(self, entry: object, where: str) -> list[str]:
        """The entry names the door's `url` (http or https) and the absolute path of its `token_file`, and nothing
        else."""
        if not isinstance(entry, dict) or set(entry) != {"url", "token_file"}:
            return [f'{where} must be {{"url": ..., "token_file": ...}}, got {entry!r}']
        url, token, problems = entry["url"], entry["token_file"], []
        if not isinstance(url, str) or not url.startswith(("http://", "https://")):
            problems.append(f"{where}.url must be an http or https URL, got {url!r}")
        if not isinstance(token, str) or not Path(token).is_absolute():
            problems.append(f"{where}.token_file must be an absolute path, got {token!r}")
        return problems

    def secrets(self, entry: dict[str, Any]) -> list[str]:
        return [str(entry["token_file"])]

    def connect(self, entry: dict[str, Any], driver: str) -> Door:
        return Door(entry["url"], entry["token_file"], driver)

    def decode(self, value: object, task: Task, decode_units: DecodeUnits) -> tuple[dict[str, Any], list[Unit],
                                                                                    list[str]]:
        charter, errors = decode_charter(value)
        units: list[Unit] = []
        if charter.get("returns") == "fix" and isinstance(value, dict):  # its one unit, as a task's units
            units, unit_errors = decode_fix(value, charter, task, decode_units)
            errors += unit_errors
        return charter, units, errors

    def rows(self, order: Order) -> list[dict[str, str]]:
        """Held: one row for each key of the charter that says something. In flight: the step, the units and the
        findings that the factory counts, and one row for each lane."""
        if order.stage in ("held", "dropped"):
            rows = []
            for key, label in LABELS.items():
                value = order.charter.get(key)
                if key == "force":
                    value = "yes" if value is True else ""
                if isinstance(value, str) and value:
                    rows.append({"label": label, "text": value})
            return rows
        status, rows = order.status or {}, []
        if status.get("step"):
            rows.append({"label": "Step", "text": str(status["step"])})
        counts = status.get("counts") if isinstance(status.get("counts"), dict) else {}
        for key, label in (("units", "Units"), ("findings", "Findings")):
            if said := _counted(counts.get(key)):
                rows.append({"label": label, "text": said})
        for lane in status.get("lanes") if isinstance(status.get("lanes"), list) else []:
            if isinstance(lane, dict):
                rows.append({"label": f"Lane {lane.get('title') or lane.get('id')}",
                             "text": f"{lane.get('state')}, {lane.get('units_done', 0)} of "
                                     f"{lane.get('units_total', 0)} units"})
        return rows

    def progress(self, status: dict[str, Any]) -> str:
        units = (status.get("counts") or {}).get("units") or {}
        done, total = units.get("done", 0), sum(units.values()) if units else 0
        return f"{done} of {total} units done" if total else ""

    # --- the exchanges ---

    def find(self, client: Any, order: Order) -> str | None:
        """The door's row of the order that carries this nonce, when one exists: its id."""
        mark = f"protean order mark {order.nonce}"
        row = next((row for row in client.orders() if isinstance(row, dict) and mark in str(row.get("goal", ""))),
                   None)
        return None if row is None else str(row["id"])

    def submit(self, client: Any, task: Task, order: Order, keep: Callable[[], None]) -> dict[str, Any]:
        """The workspace uploaded as a bundle and the order submitted with the config's ceilings. The commit the bundle
        carries (`order.base`) is saved on the pending record before the upload leaves, so an adopted order has it."""
        folder = Path(tempfile.mkdtemp(prefix="protean-order-"))
        try:
            try:
                base = bundle(task, folder / "workspace.bundle")
            except worker.WorkerError as exc:
                raise Failed(f"the workspace could not be bundled: {exc}") from None
            if order.base != base:  # on the pending record before any upload leaves
                order.base = base
                keep()
            upload = client.upload(folder / "workspace.bundle")
            return client.submit(charter_sent(order), {"upload": upload, "ref": "HEAD"}, dict(order.limits))
        finally:
            shutil.rmtree(folder, ignore_errors=True)

    def events(self, client: Any, order: Order) -> list[dict[str, Any]]:
        return client.inbox(order.id, timeout=0.0, kinds=list(connectors.KINDS)).get("events") or []

    def peek(self, client: Any, order: Order) -> bool:
        if order.id is None:
            client.orders()
            return False
        return bool(client.inbox(order.id, timeout=0.0, kinds=list(connectors.KINDS)).get("events"))

    def ack(self, client: Any, order: Order, seq: int) -> None:
        client.ack(order.id, seq)

    def status(self, client: Any, order: Order) -> dict[str, Any]:
        return client.status(order.id)

    def answer(self, client: Any, order: Order, question: str, text: str) -> None:
        client.answer(order.id, question, text)

    def cancel(self, client: Any, order: Order) -> dict[str, Any]:
        return client.cancel(order.id)

    def extend(self, client: Any, order: Order, more: dict[str, Any]) -> dict[str, Any]:
        return client.extend(order.id, more["max_usd"], more["max_agents"], more["max_minutes"])

    def take(self, client: Any, order: Order) -> Return:
        """The result, the report's bytes, and for a fix order the factory's `changes.bundle` of the branch that the
        result names. After the result answered, a refusal of the door is a `Return` that `refused` names."""
        result = client.result(order.id)
        notes = [str(n) for n in result.get("notes") or []]
        branch = str(result.get("branch") or "") if order.unit else ""
        try:
            report = _report_bytes(client, order, result)
        except FactoryError as exc:
            if exc.status is None or exc.status == 401:
                raise
            return Return(notes=notes, branch=branch, refused=f"the return could not be taken: {exc}")
        data, refused = None, ""
        if branch:
            try:
                data = client.file(order.id, CHANGES_FILE)
            except FactoryError as exc:
                if exc.status is None or exc.status == 401:
                    raise
                refused = f"the factory's {CHANGES_FILE} could not be taken: {exc}"
        return Return(document=report, path=REPORT_PATH, notes=notes, branch=branch, bundle=data, refused=refused)

    # --- the dry path ---

    def scripted(self, folder: Path) -> Any | None:
        """The scripted door of a scenario's `door.json`, or None when the scenario has none."""
        from protean.connectors.factory.dry import ScriptedDoor
        path = folder / "door.json"
        return ScriptedDoor(json.loads(path.read_text(encoding="utf-8"))) if path.is_file() else None

    def dry_entry(self, root: Root) -> dict[str, Any]:
        from protean.connectors.factory.dry import token_file
        return {"url": "http://127.0.0.1:9", "token_file": str(token_file(root))}
