"""Ceilings and spend: the caps, the stop test, the dollar cost of one call's receipt, and the per-call record.

Every model call's record is saved before its process starts and booked once: in the step that made it,
in the interruption that cut it, or by the resume after a kill. A call that left no receipt is charged its
reserved cap and its actual spend stays UNKNOWN.
"""

from __future__ import annotations

import json
import math
from dataclasses import dataclass, field, fields, replace
from datetime import UTC, datetime

from protean.state import Call, Root, Task

UNKNOWN = "UNKNOWN"
CAP_HIT = "error_max_budget_usd"  # the receipt subtype of a call the CLI ended at its --max-budget-usd
# (record key, `modelUsage` per-model key, `usage` key) for each token count a receipt can carry.
TOKEN_FIELDS = (
    ("input", "inputTokens", "input_tokens"),
    ("output", "outputTokens", "output_tokens"),
    ("cache_read", "cacheReadInputTokens", "cache_read_input_tokens"),
    ("cache_creation", "cacheCreationInputTokens", "cache_creation_input_tokens"),
)
PRICE_KEYS = tuple(name for name, _, _ in TOKEN_FIELDS)  # a model's prices, USD per million tokens of each count


@dataclass
class Caps:
    """Per-task ceilings, per-call limits and the model pinned to each seat. `max_usd` is where the session's dollar
    allowance starts; `accrual_usd` is what every `accrual_seconds` of active work adds to it, pro rata (`allowance`).

    `prices` maps a model to its USD per million tokens for each of `PRICE_KEYS`, for the console to hand the app; the
    brain prices nothing with them. claude-opus-5's are pinned from Anthropic's price table (input, output) and proven
    on run 6's receipts: with the 1-hour cache write at $10, input·5 + output·25 + cache_read·0.5 + cache_creation·10
    gives calls c2 ($2.795631) and c3 ($1.82465) to the cent."""

    # These defaults are the battery's fixture numbers. The operator's live numbers are `brain/protean/config.json`,
    # where every dollar cap was doubled 2026-10-20 (the operator's ruling during session 7; the tick ceiling stayed).
    max_usd: float = 25.0
    max_ticks: int = 100
    accrual_usd: float = 10.0
    accrual_seconds: int = 1800
    director_call_usd: float = 2.0
    worker_call_usd: float = 4.0
    director_wall_seconds: int = 300
    worker_wall_seconds: int = 900
    max_attempts_per_unit: int = 2
    unattended_seconds: int | None = None  # console: no client attached this long after a hold opens -> notify once and park; None -> console.UNATTENDED_SECONDS (1800, the session's default)
    # The reader seat's per-call cap, charged to the task; 0.5 until run 6, where the weakening reader
    # on a unit that edits one protected test file cost $0.65 twice against 0.50 and burned both attempts.
    reader_call_usd: float = 1.5
    # The reader's own session budget (2026-10-20): reader spend is booked like every call's but never counts toward
    # the allowance; together the reader's calls may spend this much, and under the call floor of it none starts.
    reader_max_usd: float = 7.0
    reader_wall_seconds: int = 300
    # The describer seat (2026-11-08): one call per tick that writes what the session delivered. Its spend is booked
    # like every call's but never counts toward the allowance; its calls may spend `describer_max_usd` together, and
    # under the call floor of what is left the node skips.
    describer_call_usd: float = 1.0
    describer_max_usd: float = 5.0
    describer_wall_seconds: int = 300
    # The chat seat (2026-11-11, `graph/chat.py`): one call per operator turn, made by the lobby. Its spend in one
    # thread is the sum of that thread's transcript, never written to `task.json` and never counted toward the
    # allowance; the calls of one thread may spend `chat_max_usd` together, and under the call floor of what is left in
    # that thread the lobby refuses the turn.
    chat_call_usd: float = 0.5
    chat_max_usd: float = 3.0
    # A question chat (`about`, 2026-11-30) has a cap of its own in place of `chat_max_usd` (2026-12-02): a side chat
    # that asks about a chat spends less than the chat. The code's default is the chat's; the tracked config sets it.
    chat_about_max_usd: float = 3.0
    chat_wall_seconds: int = 120
    # The chat seat's web reach (2026-11-29, `chat.argv`): true gives the seat the CLI's WebSearch and WebFetch. The
    # default is the battery's: with false, the seat's argv is the argv it had before the web. The config turns it on.
    chat_web: bool = False
    # The keeper (2026-12-01, `graph/keeper.py`): one call after each exchange of a chat of an aemorph, made by the
    # lobby, which may rewrite the aemorph's instructions and memory. Its spend is in the aemorph's log, never in a
    # chat's spend or a session's; one call may spend `keeper_call_usd`, with no clip and no floor.
    keeper_call_usd: float = 0.1  # the code's default; the tracked `config.json` sets 2.0 (a full rewrite: $0.15)
    keeper_wall_seconds: int = 120
    director_model: str = "claude-opus-5"  # each seat's `--model`
    worker_model: str = "claude-opus-5"
    reader_model: str = "claude-opus-5"
    describer_model: str = "claude-opus-5"  # follows `reader_model`'s default
    chat_model: str = "claude-opus-5"  # as every seat's; the live check's receipts decide whether it moves
    keeper_model: str = "claude-opus-5"  # as every seat's
    prices: dict[str, dict[str, float]] = field(default_factory=dict)
    # The ceilings of each order to a connector (`graph/connectors.py`), from the config only: `connectors.<name>`, each
    # a limit of that connector, over the defaults its folder ships. The thinker never sets one. A connector's cost is
    # booked on the session as `connectors_usd` and never counted against the allowance. An operator's `yes` to
    # `order_stopped` extends a stopped order by these once more.
    connectors: dict[str, dict[str, int | float]] = field(default_factory=dict)
    # The operator's files of a session (`graph/files.py`): the bytes of one file, how many files a session keeps, and
    # their bytes together. A removed file does not count. The staging area of the lobby has the same three limits.
    file_max_bytes: int = 25_165_824
    files_max: int = 20
    files_max_bytes: int = 104_857_600


def _is_number(value: object) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool)


def _prices(config: object, value: object) -> dict[str, dict[str, float]]:
    """`prices` as `Caps` holds it: each model (a non-empty string) mapped to exactly `PRICE_KEYS`, each a non-negative
    number; anything else raises as an unknown key does."""
    if not isinstance(value, dict):
        raise ValueError(f"{config}: prices must map each model to its prices, got {value!r}")
    for model, entry in value.items():
        if (not model.strip() or not isinstance(entry, dict) or set(entry) != set(PRICE_KEYS)
                or any(_dollars(entry[key]) is None for key in PRICE_KEYS)):
            raise ValueError(f"{config}: prices for {model!r} must map exactly {', '.join(PRICE_KEYS)} to "
                             f"non-negative numbers (USD per million tokens), got {entry!r}")
    return {model: {key: float(entry[key]) for key in PRICE_KEYS} for model, entry in value.items()}


def _connectors(config: object, value: object) -> dict[str, dict[str, int | float]]:
    """`connectors` as `Caps` holds it: each connector's name mapped to its ceilings, each one of that connector's
    limits (`connectors.check_limits`); an entry for a connector with no folder is kept and never read (it is off)."""
    from protean.graph import connectors  # the node imports this module: it is read here, at the call
    if not isinstance(value, dict):
        raise ValueError(f"{config}: connectors must map each connector to its ceilings, got {value!r}")
    problems = [problem for name, entry in value.items()
                for problem in connectors.check_limits(name, entry, f"connectors.{name}")]
    if problems:
        raise ValueError(f"{config}: " + "; ".join(problems))
    return {name: dict(entry) for name, entry in value.items()}


def load_caps(root: Root) -> Caps:
    """Caps from `config.json`; a missing file or key keeps the default, an unknown key raises. A model is a non-empty
    string, `chat_web` true or false, `prices` as `_prices` reads it, `connectors` as `_connectors` reads it, every
    other value a number (`accrual_seconds` one above zero)."""
    try:
        data = json.loads(root.config_file.read_text(encoding="utf-8"))
    except FileNotFoundError:
        return Caps()
    if not isinstance(data, dict):
        raise ValueError(f"{root.config_file}: expected a JSON object")
    for suffix in ("call_usd", "wall_seconds"):
        old, new = f"manager_{suffix}", f"director_{suffix}"
        if old in data:  # Accept existing custom configs without changing their limits.
            if new in data and data[new] != data[old]:
                raise ValueError(f"{root.config_file}: conflicting keys {old} and {new}")
            data[new] = data.pop(old)
    known = {f.name: f for f in fields(Caps)}
    unknown = sorted(data.keys() - known.keys())
    if unknown:
        raise ValueError(f"{root.config_file}: unknown key(s) {', '.join(unknown)}")
    if "prices" in data:
        data["prices"] = _prices(root.config_file, data["prices"])
    if "connectors" in data:
        data["connectors"] = _connectors(root.config_file, data["connectors"])
    for name, value in data.items():
        if name in ("prices", "connectors"):
            continue
        if isinstance(known[name].default, bool):
            if not isinstance(value, bool):
                raise ValueError(f"{root.config_file}: {name} must be true or false, got {value!r}")
            continue
        if isinstance(known[name].default, str):
            if not isinstance(value, str) or not value.strip():
                raise ValueError(f"{root.config_file}: {name} must be a non-empty string, got {value!r}")
            continue
        wants_int = isinstance(known[name].default, int)
        if not _is_number(value) or (wants_int and not isinstance(value, int)):
            kind = "an integer" if wants_int else "a number"
            raise ValueError(f"{root.config_file}: {name} must be {kind}, got {value!r}")
    if data.get("accrual_seconds", 1) <= 0:
        raise ValueError(f"{root.config_file}: accrual_seconds must be above zero, got {data['accrual_seconds']!r}")
    return Caps(**data)


def accrued_usd(task: Task, caps: Caps) -> float:
    """What active work has added to the allowance: `accrual_usd` for every `accrual_seconds` of `active_seconds`, pro
    rata (continuous, never in steps)."""
    return caps.accrual_usd * task.active_seconds / caps.accrual_seconds


def allowance(task: Task, caps: Caps) -> float:
    """What the session may spend in all: `max_usd`, plus every `extend`, plus what active
    work has accrued (`accrued_usd`)."""
    return caps.max_usd + task.extra_usd + accrued_usd(task, caps)


def reader_usd(task: Task) -> float:
    """What the reader's booked calls have spent: charged to the session's ledger, never to its allowance."""
    return sum((call.charge_usd or 0.0 for call in task.calls if call.seat == "reader" and call.booked), 0.0)


def describer_usd(task: Task) -> float:
    """What the describer's booked calls have spent: charged to the session's ledger, never to its allowance."""
    return sum((call.charge_usd or 0.0 for call in task.calls if call.seat == "describer" and call.booked), 0.0)


def connectors_usd(task: Task) -> float:
    """The connectors' cost figure for the session's orders, booked on its ledger, never on its allowance."""
    return task.connectors_usd


def counted_usd(task: Task) -> float:
    """The booked spend the allowance counts: everything but the reader's, the describer's and the connectors'."""
    return task.cost_usd - reader_usd(task) - describer_usd(task) - connectors_usd(task)


def call_caps(task: Task, caps: Caps) -> Caps:
    """`caps` as a call is clipped by: `max_usd` raised by what has accrued, so what the runner counts as left
    (`runner.usd_left`: `max_usd` plus the task's extensions, less its cost and any `spent`) is what the allowance has
    left. Every per-call cap, wall, model and price stays, so `usd_cap` gives the least of the per-call cap and the
    allowance's left, and the call floor applies to that. An `extend` landing mid-step still counts (the runner reads
    the task's extensions live); active time moves only at a tick's save. Only a call's argv and its floor read it."""
    return replace(caps, max_usd=caps.max_usd + accrued_usd(task, caps))


def wider(caps: Caps) -> Caps:
    """`caps` with the reader's per-call cap doubled: the cap a reader call that reached its own is asked again under
    (`gate.ask`), still clipped by what the allowance has left as every call is (`call_caps`, `runner.usd_cap`)."""
    return replace(caps, reader_call_usd=2 * caps.reader_call_usd)


def allowance_reason(task: Task, caps: Caps) -> str | None:
    """The allowance the session's counted spend (`counted_usd`: the reader's and the describer's excluded) has
    reached, named with its numbers, or None while it is under it (a sum of receipts may land a hair under the allowance
    it reached)."""
    allowed, counted = allowance(task, caps), counted_usd(task)
    if counted >= allowed - 1e-9:
        return f"max_usd: {counted:.2f} >= {round(allowed, 2)}"
    return None


def stop_reason(task: Task, caps: Caps) -> str | None:
    """The ceiling the task has reached, named with its numbers, or None while under every one: the allowance
    (`allowance_reason`), or `max_ticks` with every extension."""
    max_ticks = caps.max_ticks + task.extra_ticks
    reached = allowance_reason(task, caps)
    if reached:
        return reached
    if task.tick >= max_ticks:
        return f"max_ticks: {task.tick} >= {max_ticks}"
    return None


def _dollars(value: object) -> float | None:
    """A usable dollar amount: a finite, non-negative number that is not a bool."""
    if _is_number(value) and math.isfinite(value) and value >= 0:
        return float(value)
    return None


def reported_cost(receipt: dict) -> float | None:
    """Dollars the receipt reports: `total_cost_usd`, else the sum of `modelUsage[*].costUSD`; None when it
    carries no dollar figure at all."""
    total = _dollars(receipt.get("total_cost_usd"))
    if total is not None:
        return total
    usage = receipt.get("modelUsage")
    if not isinstance(usage, dict):
        return None
    costs = [c for c in (_dollars(m.get("costUSD")) for m in usage.values() if isinstance(m, dict)) if c is not None]
    return float(sum(costs)) if costs else None


def cost_of(receipt: dict) -> float:
    """Dollars one call spent: `total_cost_usd`, else the sum of `modelUsage[*].costUSD`, else 0.

    Capped calls report their dollars but zero tokens, so cost is never estimated from tokens.
    """
    reported = reported_cost(receipt)
    return 0.0 if reported is None else reported


def cap_hit(receipt: dict) -> bool:
    """The receipt confirms the call ended because it reached its dollar cap: its `subtype` is `CAP_HIT`
    (`evidence/captures/p4-at-cap.stdout.json`). An incomplete reply alone is never a cap hit."""
    return receipt.get("subtype") == CAP_HIT


def _count(value: object) -> int | None:
    return value if isinstance(value, int) and not isinstance(value, bool) and value >= 0 else None


def tokens_of(receipt: dict) -> dict[str, int | None]:
    """The token counts a receipt reports, each summed over `modelUsage` (a capped call's `usage` block reads
    zero while `modelUsage` keeps the real counts), else `usage`'s own count, else None. Never 0 for a count
    the receipt does not carry."""
    usage = receipt.get("modelUsage")
    models = [m for m in usage.values() if isinstance(m, dict)] if isinstance(usage, dict) else []
    flat = receipt.get("usage") if isinstance(receipt.get("usage"), dict) else {}
    tokens: dict[str, int | None] = {}
    for name, per_model, overall in TOKEN_FIELDS:
        counts = [c for c in (_count(m.get(per_model)) for m in models) if c is not None]
        tokens[name] = sum(counts) if counts else _count(flat.get(overall))
    return tokens


def open_call(task: Task, seat: str, attempt: int, cap: float, message: str | None, unit: str | None = None) -> Call:
    """Add a pending record for a call about to start, with its reserved cap, when it was opened (`started`, the
    snapshot's `doing.since`) and the walk it runs in (`walk`, the tick's `Fired.walk`; None outside one); the caller
    saves the task before the process launches."""
    call = Call(id=f"c{len(task.calls) + 1}", seat=seat, attempt=attempt, cap_usd=cap, unit=unit, tick=task.tick,
                message_bytes=None if message is None else len(message.encode("utf-8")),
                started=datetime.now(UTC).isoformat(timespec="seconds"),
                walk=task.fired.walk if task.fired is not None else None)
    task.calls.append(call)
    return call


def session_before(task: Task, receipt: dict, call: Call) -> tuple[float, dict[str, int]]:
    """What the receipt's session had already spent before `call`: a resumed `claude -p --resume` reports
    `total_cost_usd` and `usage` for the WHOLE session (session 7: $8.64 then $8.88 for a $0.24 call, booked as
    $17.52), so a call's own spend is the receipt's figure less the latest earlier receipt of the same session, and
    its tokens are the receipt's less what the session's earlier records already hold. A fresh session (the worker,
    the reader, a thinker call after a cold stretch) has nothing before it."""
    session = receipt.get("session_id")
    spent, tokens = 0.0, {name: 0 for name, _, _ in TOKEN_FIELDS}
    if not isinstance(session, str):
        return spent, tokens
    for earlier in task.calls:
        if earlier is call or earlier.session_id != session or earlier.receipt_cost_usd is None:
            continue
        spent = earlier.receipt_cost_usd
        for name in tokens:
            tokens[name] += earlier.tokens.get(name) or 0
    return spent, tokens


def call_cost(task: Task, receipt: dict, call: Call) -> tuple[float, tuple[float, dict[str, int]]]:
    """Dollars one call of a possibly resumed session spent (`cost_of` less `session_before`, never below 0), with
    the baseline to hand `resolve`."""
    before = session_before(task, receipt, call)
    return round(max(0.0, cost_of(receipt) - before[0]), 7), before


def resolve(call: Call, charge: float, receipt: dict | None = None, *, timed_out: bool = False,
            interrupted: bool = False, before: tuple[float, dict[str, int]] | None = None) -> None:
    """Fill a record from how its call ended: the charge the seat books and the receipt, None when the call
    left no usable one. What the receipt does not carry stays None. `before` (`session_before`) makes a resumed
    session's cumulative receipt this call's own: `actual_usd` and `tokens` are the receipt's figures less it."""
    if interrupted:
        call.outcome = "interrupted"
    elif timed_out:
        call.outcome = "timed_out"
    elif receipt is None:
        call.outcome = "no_receipt"
    else:
        call.outcome = "error" if receipt.get("is_error") else "ok"
    call.charge_usd = charge
    if receipt is not None:
        call.receipt_cost_usd = reported_cost(receipt)
        call.subtype = receipt.get("subtype") if isinstance(receipt.get("subtype"), str) else None
        call.tokens = tokens_of(receipt)
        call.session_id = receipt.get("session_id") if isinstance(receipt.get("session_id"), str) else None
        if before is not None:
            call.tokens = {name: None if count is None else max(0, count - before[1].get(name, 0))
                           for name, count in call.tokens.items()}
    spent = 0.0 if before is None else before[0]
    call.actual_usd = UNKNOWN if call.receipt_cost_usd is None else round(max(0.0, call.receipt_cost_usd - spent), 7)


def book(task: Task, call: Call) -> None:
    """Add one resolved call's charge to `task.cost_usd` and mark it booked, leaving every other record as it is (the
    gate's reader call, booked while the director's own records still wait for their step)."""
    if not call.booked and call.outcome != "pending":
        task.cost_usd += call.charge_usd or 0.0
        call.booked = True


def mark_booked(task: Task) -> list[Call]:
    """Mark booked every resolved record not yet booked, once the caller has added those calls' charges to
    `task.cost_usd`; returns them for the log."""
    newly = [call for call in task.calls if not call.booked and call.outcome != "pending"]
    for call in newly:
        call.booked = True
    return newly


def recover(task: Task) -> tuple[list[Call], list[Call]]:
    """Book, once, every record a kill left unbooked: one holding its receipt is charged what the receipt
    said; one still pending left no receipt, so it is charged its reserved cap, marked lost, and its actual
    spend is UNKNOWN. Returns (booked, lost); a booked record is never charged again."""
    booked: list[Call] = []
    lost: list[Call] = []
    for call in task.calls:
        if call.booked:
            continue
        if call.outcome == "pending":
            call.outcome, call.charge_usd, call.actual_usd = "lost", call.cap_usd, UNKNOWN
            lost.append(call)
        task.cost_usd += call.charge_usd or 0.0
        call.booked = True
        booked.append(call)
    return booked, lost
