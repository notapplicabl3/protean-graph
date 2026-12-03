"""The keeper: a seat that keeps the two texts of one aemorph, its instructions and its memory, called by the lobby.

After each exchange of a chat of an aemorph (`POST /chat` with `aemorph`, not a question chat, and only when the seat
answered), once after the creation of an aemorph, and once for each steer of the operator (`POST /aemorph/steer`), the
lobby makes one call of the keeper in the background (`graph/lobby.py`). The call never holds the chat's reply: the
lobby starts it once the answer has left. One keeper
runs at a time for an aemorph, under the aemorph's lock, and it reads the two texts under that lock (`prepare`), so a
second keeper reads what the first wrote.

The keeper reads only its message (`message`): one JSON object that the lobby builds with no model, keys in this order:
`operator` (as the chat seat gets it), `aemorph` (`{"name", "about"}`), `instructions` and `memory` (the two texts as
the files hold them), `bounds` (`BOUNDS`), `chats` (each chat of the aemorph that holds a turn: `id`, `title`, `turns`,
`last`), `exchange` (`{"chat", "title", "turn", "ask", "reply"}`: the chat, its title, the 1-based line of the seat's
turn in the chat's transcript, the operator's text and the seat's reply; null for the call after a creation),
`from_chat` (`{"id", "title", "turns", "lines"}`, `started_from`: the chat that a start from a chat moved into the
aemorph, its title, its last turns as the chat seat is sent them and how many lines its transcript holds; null at a
start from scratch and after an exchange), `steer` (the operator's words of a steer, as they were sent: how the aemorph
must change; with a steer, `exchange` and `from_chat` are null; null for each other call) and `log` (the last
`LOG_SENT` entries of the aemorph's log, each with `when`, `who`, `kind`, `changed` and `why`, and no text, so a row of
a steer holds no words). It answers one JSON
object, `{"instructions": null | "...", "memory": null | "...", "why": "..."}` (`answer_of`, after the TeX repair
that the chat seat's decode uses). Null means no change to that text, and a text equal to the text now is no change.
Each text is judged alone (`judge`): a text over its bound is refused, the text of before stays, and the other text
still applies.

The seat reads nothing itself: `claude -p` with no user settings, no MCP server, no directory, no tool (`--tools ""`),
json output, its own model (`keeper_model`), the cap `keeper_call_usd` (`argv`) and the wall `keeper_wall_seconds`, in
the empty folder `state/lobby/keeper-seat/`. Its prompt is `keeper.md` in the brain root, with the voice part
(`voice.md`) after it, as each chat seat has it (`chat.system_prompt`).

Each call writes exactly one entry to the aemorph's log (`Keeping`), of the kind `start` (after a creation), `refresh`
(after an exchange) or `steer` (with `steer`, the words, as its last key): the entry of its answer (`settle`), or of its
failure, with `error` and what it spent (the receipt's cost, else the clipped cap), or the `interrupted` entry that an
exception or the lobby's close writes while the call is out (`interrupt`). A call that the close cuts before it starts
is never made and writes no entry (`Keeping.open`). The entry is written before the texts, so
the log always holds the text of before of a change. A call that fails changes no text. Its spend is in its entry
only: never in a chat's spend, never in a session's. The wire is `docs/console-api.md` § Aemorphs.
"""

from __future__ import annotations

import json
import threading
from collections.abc import Callable
from pathlib import Path
from typing import Any

from protean.graph import aemorph as aemorphs
from protean.graph import budget, chat, console, director, tex
from protean.graph.budget import Caps
from protean.operator import load_operator
from protean.runner import NO_MCP, Runner, RunResult, _cents, charged_cap
from protean.state import Root

LOG_SENT = 10  # entries of the log that the keeper's message carries, the newest last
BOUNDS = {"instructions": chat.INSTRUCTIONS_BOUND, "memory": chat.MEMORY_BOUND}  # characters of each text
CHAT_KEYS = ("id", "title", "turns", "last")  # what the keeper is told of each chat of the aemorph
INTERRUPTED = chat.INTERRUPTED
# The `kind` of the keeper's entry: after a creation, after an exchange, for a steer of the operator.
START, REFRESH, STEER = "start", "refresh", "steer"
Echo = Callable[[str], None]


def _silent(_: str) -> None:
    pass


def chats(root: Root, aemorph: str) -> list[dict[str, Any]]:
    """Each chat of the aemorph that holds a turn, the last activity first, as `chat.aemorph_chats` makes it with no
    model, with only `CHAT_KEYS`: `turns` is how many lines its transcript holds."""
    return [{key: listed[key] for key in CHAT_KEYS} for listed in chat.aemorph_chats(root, aemorph)]


def sent_log(entries: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """The last `LOG_SENT` entries of the log, oldest first, each with `when`, `who`, `kind`, `changed` and `why`, and
    no text. What the operator wrote is the text that the message holds at the first call after the edit; a copy of it
    in each of ten rows was most of the keeper's input, and so of its cost."""
    return [{key: entry.get(key) for key in ("when", "who", "kind", "changed", "why")} for entry in entries[-LOG_SENT:]]


def started_from(root: Root, aemorph: str, thread: str) -> dict[str, Any]:
    """The chat that a start from a chat moved into the aemorph, as the keeper's first call is told it, with no model:
    `id`, `title` (as a client is shown it, `chat.shown_meta`), `turns` (its last `chat.TURNS_SENT` turns as
    `chat.sent` gives them, never a failed seat turn) and `lines` (how many lines its transcript holds, so the last
    line of the file is line `lines`). A transcript that cannot be read is the `500` of `chat.read`."""
    turns = chat.read(root, None, thread, aemorph=aemorph)
    title = chat.shown_meta(chat.read_thread_meta(root, None, thread, aemorph=aemorph), turns)["title"]
    return {"id": thread, "title": title, "turns": chat.sent(turns),
            "lines": chat._lines(root.thread_file(None, thread, aemorph=aemorph))}


def message(root: Root, meta: dict[str, Any], instructions: str, memory_text: str, listed: list[dict[str, Any]],
            exchange: dict[str, Any] | None, entries: list[dict[str, Any]],
            from_chat: dict[str, Any] | None = None, steer: str | None = None) -> dict[str, Any]:
    """The keeper's whole input, with no model, keys in their order (the module's docstring). A profile that does not
    load raises as `load_operator` does."""
    return {"operator": load_operator(root).as_message(), "aemorph": {"name": meta["name"], "about": meta["about"]},
            "instructions": instructions, "memory": memory_text, "bounds": dict(BOUNDS), "chats": listed,
            "exchange": exchange, "from_chat": from_chat, "steer": steer, "log": sent_log(entries)}


def argv(caps: Caps, root: Root) -> list[str]:
    """The keeper call, as the describer's: no user settings, no MCP server, no directory, no tool (`--tools ""`), json
    output, the seat's model, `keeper_call_usd` as its cap (no budget clips it), its prompt with the voice part after
    it, by the chat seat's step (`chat.system_prompt`)."""
    return [
        "claude", "-p", "--setting-sources", "", *NO_MCP, "--output-format", "json",
        "--max-budget-usd", _cents(caps.keeper_call_usd),
        "--model", caps.keeper_model, "--permission-mode", "dontAsk", "--tools", "",
        "--system-prompt", chat.system_prompt(root, root.keeper_prompt),
    ]


def answer_of(result: object) -> dict[str, Any] | None:
    """The keeper's answer in the receipt's `result`: its first JSON object, read as the chat seat's is (each TeX
    command written with one backslash kept whole, `tex.repair`), with `instructions` and `memory` each present and
    null or a string, and `why` a string that is not white space only (kept stripped), each string with no lone
    surrogate (`aemorph.encodable`: a text that UTF-8 cannot encode could never be written). A text whose every
    backslash is doubled is read once more (`tex.halved`). Other keys are ignored. None for any other shape."""
    if not isinstance(result, str):
        return None
    try:
        found, _ = director.first_object(tex.repair(result))
    except RecursionError:  # brackets nested past the decoder's depth: no object of the keeper's shape
        return None
    if found is None or any(key not in found for key in (*aemorphs.TEXTS, "why")):
        return None
    if any(found[text] is not None and not isinstance(found[text], str) for text in aemorphs.TEXTS):
        return None
    why = found["why"]
    if not isinstance(why, str) or not why.strip():
        return None
    if not all(aemorphs.encodable(value) for value in (*(found[text] or "" for text in aemorphs.TEXTS), why)):
        return None
    # A text that the keeper kept from its JSON message can come back with each backslash twice: read it once more.
    return {**{text: None if found[text] is None else tex.halved(found[text]) for text in aemorphs.TEXTS},
            "why": why.strip()}


def decode(res: RunResult) -> tuple[dict | None, dict[str, Any] | None, str]:
    """(receipt, answer, reason) from one run. The answer is set only when a usable receipt's `result` carries the
    keeper's object; the reason is then `ok`, else why not: `timed_out`, `no_receipt`, `cap_hit`, `refused` (the
    receipt says it is an error) or `shape` (no result text, or no object of the keeper's shape)."""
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
    found = answer_of(receipt.get("result"))
    return receipt, found, "ok" if found is not None else "shape"


def judge(current: dict[str, str], answer: dict[str, Any]) -> tuple[dict[str, str], list[str]]:
    """(the new texts, the refused texts) of an answer against the texts now, each text alone: null, or the text now,
    is no change; a text longer than its bound (`BOUNDS`) is refused, and the text of before stays; another text is
    the new text."""
    after, refused = {}, []
    for text in aemorphs.TEXTS:
        value = answer[text]
        if value is None or value == current[text]:
            continue
        if len(value) > BOUNDS[text]:
            refused.append(text)
            continue
        after[text] = value
    return after, refused


class Keeping:
    """One keeper call, ready to go: its argv, its message, its clipped cap, its wall, the two texts that its message
    holds (`current`), the exchange that it follows (None after a creation and for a steer) and the words of its steer
    (`steer`, else None), which its entry holds. It opens when its call starts (`open`),
    as a chat's `Flight` does. Once open, it writes its entry exactly once: the call's own (`settle`), or the
    `interrupted` entry that an exception or the lobby's close writes while the call is out (`interrupt`). A keeping
    that the close cuts before it opened writes no entry, books nothing, and never calls."""

    def __init__(self, root: Root, aemorph: str, call: list[str], stdin: str, caps: Caps, current: dict[str, str],
                 exchange: dict[str, Any] | None, folder: Path, steer: str | None = None) -> None:
        self.root, self.aemorph, self.argv, self.stdin, self.folder = root, aemorph, call, stdin, folder
        self.cap, self.wall, self.current = charged_cap(call), caps.keeper_wall_seconds, dict(current)
        self.steer = steer
        self.kind = STEER if steer is not None else START if exchange is None else REFRESH
        self.chat = None if exchange is None else exchange["chat"]
        self.turn = None if exchange is None else exchange["turn"]
        self._lock = threading.Lock()
        self._opened = self._settled = self._cut = False

    def open(self) -> bool:
        """The call starts: true, and from now the keeping writes its entry once. False when the keeping was cut before
        it opened (`interrupt`): then no call starts."""
        with self._lock:
            if self._cut:
                return False
            self._opened = True
            return True

    def path(self, text: str) -> Path:
        return (self.root.aemorph_instructions_file if text == "instructions"
                else self.root.aemorph_memory_file)(self.aemorph)

    def settle(self, cost: float, answer: dict[str, Any] | None, error: str | None) -> dict[str, Any] | None:
        """Write the call's entry, once, then each text that it changed (`judge`; none when there is no answer); the
        entry as written, or None when the call never opened or the entry is already written. Raises OSError: when the
        entry cannot be written, no text changes."""
        with self._lock:
            if not self._opened or self._settled:
                return None
            after, refused = judge(self.current, answer) if answer is not None else ({}, [])
            entry = aemorphs.append_log(self.root, self.aemorph, aemorphs.fields(
                "keeper", self.kind, {text: self.current[text] for text in after}, after, chat=self.chat,
                turn=self.turn, why=None if answer is None else answer["why"], cost=cost, error=error,
                refused=refused, steer=self.steer))
            self._settled = True
            for text in entry["changed"]:
                aemorphs.write_text(self.path(text), after[text])
            return entry

    def interrupt(self) -> dict[str, Any] | None:
        """The entry of a call cut while it was out: `interrupted`, charged the clipped cap, no text changed. A keeping
        that has not opened yet has spent nothing: it is marked cut, so `open` refuses it and no call starts (None, and
        no entry)."""
        with self._lock:
            if not self._opened:
                self._cut = True
                return None
        return self.settle(self.cap, None, INTERRUPTED)


def prepare(root: Root, aemorph: str, caps: Caps, exchange: dict[str, Any] | None,
            moved: str | None = None, steer: str | None = None) -> Keeping:
    """One keeper call for the aemorph, nothing written yet: the meta, the two texts, the chats and the log read as
    they are now (the lobby holds the aemorph's lock), the message, the argv, and the keeper's empty folder made.
    `exchange` is `{"chat", "turn", "ask", "reply"}` (the chat's title is read here), or None after a creation and for
    a steer. `moved` is the chat that a start from a chat moved into the aemorph (the message's `from_chat`,
    `started_from`), or None. `steer` is the operator's words of a steer (the message's `steer`), or None; the lobby
    gives a steer with no exchange and no `moved`. An aemorph that is gone is the `404` of the lobby; a text, a
    transcript or the log that cannot be read is its `500`; a profile that does not load, a prompt or a voice part that
    cannot be read or a folder that cannot be made raises."""
    meta = aemorphs.read_meta(root, aemorph)
    if meta is None:
        raise console.Refused(404, f"no aemorph {aemorph}")
    current = {"instructions": aemorphs.read_text(root.aemorph_instructions_file(aemorph)),
               "memory": aemorphs.read_text(root.aemorph_memory_file(aemorph))}
    told = None
    if exchange is not None:
        thread = exchange["chat"]
        title = chat.shown_meta(chat.read_thread_meta(root, None, thread, aemorph=aemorph),
                                chat.read(root, None, thread, aemorph=aemorph))["title"]
        told = {"chat": thread, "title": title, "turn": exchange["turn"], "ask": exchange["ask"],
                "reply": exchange["reply"]}
    origin = None if moved is None else started_from(root, aemorph, moved)
    built = message(root, meta, current["instructions"], current["memory"], chats(root, aemorph), told,
                    aemorphs.read_log(root, aemorph), origin, steer)
    folder = root.keeper_dir.resolve()
    folder.mkdir(parents=True, exist_ok=True)
    return Keeping(root, aemorph, argv(caps, root), json.dumps(built, indent=2), caps, current, exchange, folder,
                   steer)


def _settle(keeping: Keeping, echo: Echo, cost: float, answer: dict[str, Any] | None,
            error: str | None) -> dict[str, Any] | None:
    try:
        return keeping.settle(cost, answer, error)
    except OSError as exc:
        echo(f"lobby: the keeper of the aemorph {keeping.aemorph} could not write its entry or a text: {exc}")
        return None


def run(keeping: Keeping, runner: Runner, echo: Echo = _silent) -> dict[str, Any] | None:
    """Open the keeping (`Keeping.open`), make the one call, then write its entry (`Keeping.settle`): the entry as
    written, or None when the lobby's close cut the keeping before it opened (then the runner is never called and no
    entry is written), when the close wrote the entry while the call was out, or when it could not be written (told
    through `echo`). An exception from the runner is the `interrupted` entry at the clipped cap; any other
    interruption writes that entry and propagates."""
    if not keeping.open():
        return None
    try:
        res = runner(keeping.argv, keeping.stdin, keeping.folder, keeping.wall)
    except Exception as exc:  # noqa: BLE001 - a runner that raises is the interrupted entry at the clipped cap
        echo(f"lobby: the keeper's call on the aemorph {keeping.aemorph} raised {type(exc).__name__}: {exc}")
        return _settle(keeping, echo, keeping.cap, None, INTERRUPTED)
    except BaseException:
        try:
            keeping.interrupt()
        except OSError as failed:  # the signal propagates as itself; the entry that could not be written is told
            echo(f"lobby: the keeper of the aemorph {keeping.aemorph} was cut, and its entry could not be written: "
                 f"{failed}")
        raise
    receipt, answer, reason = decode(res)
    cost = keeping.cap if receipt is None else budget.cost_of(receipt)
    return _settle(keeping, echo, cost, answer, None if answer is not None else reason)
