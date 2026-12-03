"""Scripted seats for the dry path, so the battery and `protean dry` never reach a model.

A scenario is `fixtures/protean/<scenario>/`: `director.jsonl` (the thinker's replies, in its seat's key), `worker.jsonl`
(the worker's, for task units and explores alike, in call order), `reader.jsonl` when a reader is asked,
`describer.jsonl` when a scenario wants other replies than the describer's canned one (`DESCRIBED`), and
`client.jsonl` when the scenario has a scripted console client (`ScriptedClient`). A connector's scenarios are in its
own folder (`Connector.scenarios`), with what its scripted service reads (`Connector.scripted`); the scenario's root
then gets an operator profile that turns that connector on (`name_connector`). Each runs as a thinking session on a
scratch root and workspace. `think` is the thinking session end to end: ideas, then its scripted client sends a console
`think` that picks one, an explore, a task and a rest; `think-rest` is a single rest that parks unattended (an offline
`protean ctl think` and `protean resume` wake it on a kept root). The others re-drive the goal-mode scenarios as
sessions whose first move is a `task`: `dry`, `stuck`, `deps`, `deps-broken`, `deps-blocked`, `deps-delivery-only`,
`branch` and `weaken`. `question` is the worker's question exit: a unit's worker asks, the thinker replies before the
other unit runs, and the next attempt passes on the branch the question kept. With `--serve`, any scenario is the
fixture brain a console client develops against (`dry think --serve` for the thought page): it starts paused, waits on
holds, and its own scripted client stays out of the way.
"""

from __future__ import annotations

import http.client
import itertools
import json
import re
import shutil
import subprocess
import tempfile
import threading
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

from protean import beat
from protean.graph import connectors, console
from protean.graph.budget import load_caps
from protean.runner import RunResult
from protean.state import Root, Task

REPO = Path(__file__).resolve().parents[2]
FIXTURES = REPO / "fixtures" / "protean"
SEED_FILES = ("thinker.md", "editor.md", "reader.md", "describer.md", "chat.md", "chat-home.md", "chat-about.md",
              "chat-aemorph.md", "keeper.md", "voice.md", "config.json")
# The describer's reply when its queue is empty: a valid four-block summary at a small cost, so every scenario and
# test walks the describer without a line for it in its script.
DESCRIBED = {"type": "result", "is_error": False, "session_id": "dry-describer", "total_cost_usd": 0.05,
             "result": "**Delivered.** The scripted session ran its moves.\n\n**Where.** The dry workspace.\n\n"
                       "**Unplanned, landed.** None.\n\n**Open.** None."}
# The chat seat's reply when its queue is empty (`protean lobby --dry`, and every test that queues none): one fixed
# sentence with one fixed `think`, at $0.01. The chat seat is told apart from the describer by its working directory,
# `state/<task>/chat/` (`graph/chat.py`), or `state/lobby/chat-seat/` in a thread of the chat home, in a question chat
# and in a chat of an aemorph: its argv has the describer's shape. The lobby stores the fixed `think` as null in each.
CHAT_DIR = "chat"
HOME_CHAT_DIR = "chat-seat"
CHAT_REPLY = "This is the scripted chat seat. It read the record, and no model was called."
CHAT_THINK = "Continue with the next open item."
CHATTED = {"type": "result", "is_error": False, "session_id": "dry-chat", "total_cost_usd": 0.01,
           "result": json.dumps({"reply": CHAT_REPLY, "think": CHAT_THINK})}
# The fixed reply as a streamed chat writes it: the same object, its first `.` as the escape `\u002e`, so one cut of the
# stream falls inside an escape (`chat_chunks`); 50 ms between its chunks, so that a client sees separate lines.
CHAT_STREAMED = {**CHATTED, "result": json.dumps({"reply": CHAT_REPLY, "think": CHAT_THINK}).replace(".", "\\u002e", 1)}
CHAT_PAUSE = 0.05
# The fixed reply of a thread's first reply when the runner gives a title (`titled`, as `protean lobby --dry` makes
# it): the same answer with a fixed `title`, plain and streamed.
CHAT_TITLE = "The scripted chat seat"
CHAT_TITLED = {**CHATTED, "result": json.dumps({"reply": CHAT_REPLY, "think": CHAT_THINK, "title": CHAT_TITLE})}
CHAT_TITLED_STREAMED = {**CHAT_TITLED, "result": CHAT_TITLED["result"].replace(".", "\\u002e", 1)}
# A dry chat on the web: a chat whose `ask` starts with `WEB_ASK` and whose argv names WebSearch in `--tools` (the cap
# `chat_web`) is answered with this reply, which links the one page that it read, with `think` null, at $0.01. A
# streamed one first gets one scripted search of the rest of the `ask` and one scripted read of `WEB_PAGE`, in the
# CLI's line shapes (`web_lines`), `WEB_PAUSE` apart, so that a client shows each call before the reply.
WEB_ASK = "web:"
WEB_PAGE = "https://example.com/"
WEB_REPLY = ("This is the scripted chat seat. It searched the web and read one page, "
             f"[Example Domain]({WEB_PAGE}), and no model was called.")
WEB_PAUSE = 0.5
CHAT_WEB = {**CHATTED, "result": json.dumps({"reply": WEB_REPLY, "think": None})}
CHAT_WEB_TITLED = {**CHATTED, "result": json.dumps({"reply": WEB_REPLY, "think": None, "title": CHAT_TITLE})}
# The keeper's answer when its queue is empty (`protean lobby --dry`, and every test that queues none), at $0.01
# (`kept`). The keeper is told apart from the describer by its working directory, `state/lobby/keeper-seat/`
# (`graph/keeper.py`): its argv has the describer's shape.
KEEPER_DIR = "keeper-seat"
KEPT_WHY = "This is the scripted keeper. No model was called."
GIT_ID = ["-c", "user.name=protean dry", "-c", "user.email=dry@protean.invalid"]


def read_jsonl(path: Path) -> list[dict[str, Any]]:
    """One object per non-blank line; a missing file is an empty script."""
    if not path.exists():
        return []
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]


def _git(args: list[str], cwd: Path) -> None:
    subprocess.run(["git", *GIT_ID, *args], cwd=cwd, check=True, capture_output=True, text=True)


def _option(argv: list[str], name: str) -> str | None:
    """The value after `name` in an argv, or None."""
    return argv[argv.index(name) + 1] if name in argv[:-1] else None


def chat_chunks(text: str) -> list[str]:
    """A streamed chat's text cut as the dry seat writes it: three cuts or more inside the `reply` string (at its first
    and second third, and right after its first backslash, inside an escape), so the reply arrives in three pieces or
    more; a text with no `reply` string is cut at its thirds. The chunks joined are the text."""
    found = re.search(r'"reply"\s*:\s*"', text)
    try:
        start, end = (found.end(), json.decoder.scanstring(text, found.end())[1] - 1) if found else (0, len(text))
    except ValueError:
        start, end = found.end(), len(text)
    cuts = {start + (end - start) // 3, start + 2 * (end - start) // 3}
    slash = text.find("\\", start, end)
    if slash >= 0:
        cuts.add(slash + 1)
    points = [0, *sorted(cut for cut in cuts if 0 < cut < len(text)), len(text)]
    return [text[a:b] for a, b in itertools.pairwise(points) if a < b]


def _first_reply(stdin: str | None) -> bool:
    """True for a chat message whose `turns` holds no turn of the seat: the thread's first reply, which the prompt
    asks to carry a title. A message that does not parse is false."""
    try:
        message = json.loads(stdin or "")
    except (ValueError, RecursionError):
        return False
    turns = message.get("turns") if isinstance(message, dict) else None
    return not (isinstance(turns, list) and any(isinstance(turn, dict) and turn.get("who") == "seat" for turn in turns))


def _web_query(argv: list[str], stdin: str | None) -> str | None:
    """The search of a dry chat on the web: the rest of the message's `ask` after `WEB_ASK`, stripped, when `--tools`
    names WebSearch. None for every other chat, and for a message that does not parse."""
    tools = _option(argv, "--tools")
    if tools is None or "WebSearch" not in tools.split(","):
        return None
    try:
        message = json.loads(stdin or "")
    except (ValueError, RecursionError):
        return None
    ask = message.get("ask") if isinstance(message, dict) else None
    return ask[len(WEB_ASK):].strip() if isinstance(ask, str) and ask.startswith(WEB_ASK) else None


def web_lines(query: str) -> list[str]:
    """A scripted web call in the CLI's line shapes, as a probe of the real CLI recorded them (2026-11-29): the `message_start` of a
    message, its `assistant` line with a WebSearch of `query`, its `assistant` line with a WebFetch of `WEB_PAGE`, and
    the `message_start` of the message that answers."""
    def start(n: int) -> str:
        return json.dumps({"type": "stream_event", "event": {"type": "message_start", "message": {
            "id": f"msg_dry_{n}", "type": "message", "role": "assistant", "content": []}}})

    def use(n: int, name: str, given: dict[str, str]) -> str:
        return json.dumps({"type": "assistant", "message": {"role": "assistant", "content": [
            {"type": "tool_use", "id": f"toolu_dry_{n}", "name": name, "input": given}]}})

    return [start(1), use(1, "WebSearch", {"query": query, "mode": "standard"}),
            use(2, "WebFetch", {"url": WEB_PAGE, "prompt": "What does the page say?"}), start(2)]


def kept(stdin: str | None) -> dict[str, Any]:
    """The scripted keeper's receipt for its message, at $0.01, with no model. After an exchange: `memory` is the
    memory now and one line for that exchange, `- <the chat's title> [[<chat>#<turn>]]`, unless the memory holds that
    line already (then null), and `instructions` is null. After a creation (`exchange` null): `instructions` is
    `About: <about>`, and `memory` is null; at a start from a chat (`from_chat` an object), `memory` is one line for
    that chat, `- <its title> [[<its id>#<its lines>]]`. For a steer (`steer` a string): `instructions` is the
    instructions now, then the line `Steer: <the words>` (a line break before it when the instructions are not empty
    and do not end with one), and `memory` is null. `why` is `KEPT_WHY`. A message that does not parse gets two
    nulls."""
    try:
        message = json.loads(stdin or "")
    except (ValueError, RecursionError):
        message = None
    answer: dict[str, Any] = {"instructions": None, "memory": None, "why": KEPT_WHY}
    exchange = message.get("exchange") if isinstance(message, dict) else None
    steer = message.get("steer") if isinstance(message, dict) else None
    if isinstance(steer, str):
        now = message.get("instructions") if isinstance(message.get("instructions"), str) else ""
        answer["instructions"] = now + ("\n" if now and not now.endswith("\n") else "") + f"Steer: {steer}"
    elif isinstance(message, dict) and exchange is None:
        about = message.get("aemorph", {}).get("about") if isinstance(message.get("aemorph"), dict) else None
        answer["instructions"] = f"About: {about}"
        origin = message.get("from_chat")
        if isinstance(origin, dict):
            answer["memory"] = f"- {origin.get('title')} [[{origin.get('id')}#{origin.get('lines')}]]\n"
    elif isinstance(exchange, dict):
        memory = message.get("memory") if isinstance(message.get("memory"), str) else ""
        line = f"- {exchange.get('title')} [[{exchange.get('chat')}#{exchange.get('turn')}]]"
        if line not in memory.splitlines():
            answer["memory"] = memory + ("\n" if memory and not memory.endswith("\n") else "") + line + "\n"
    return {"type": "result", "is_error": False, "session_id": "dry-keeper", "total_cost_usd": 0.01,
            "result": json.dumps(answer)}


def _hand_over(lines: list[str], on_line: Callable[[str], None] | None, pause: float) -> None:
    """Each line to `on_line` in order, `pause` seconds apart; a failing `on_line` never stops the lines, as the real
    runner's read never stops (`runner._streamed`). No `on_line`, no wait."""
    if on_line is None:
        return
    for n, line in enumerate(lines):
        if n and pause:
            time.sleep(pause)
        try:
            on_line(line)
        except Exception:  # noqa: BLE001, S110 - the stdout is the receipt
            pass


class ScriptedRunner:
    """A Runner that answers from six queues and records every call it is given.

    A director entry (the seat's key; the thinker in its role, `director.jsonl` in a fixture) is the whole stdout object
    the CLI would print, its `result` one move plus `state`. A worker entry acts inside the clone it is started in, a
    unit's or an explore's: `write` files, `delete` paths, `commit` them, then report `result` with an `exit_code: N`
    line and `total_cost_usd`. A reader entry (the sandboxed seat without a write tool) is the stdout object too, and
    so is a describer entry (`describer.jsonl`; the seat with no tool, no sandbox and no directory). Any seat's entry
    may instead be `{"timed_out": true}`, or `{"stdout": "<raw text>"}` for a call that leaves no receipt.

    The describer's queue alone never runs dry: while it is empty, the describer is answered `DESCRIBED`, a valid
    four-block summary at $0.05, so a scenario or a test needs no line for the describer. A test that wants a
    specific reply or a failure queues it. The chat queue (the seat whose call runs in a folder named `CHAT_DIR`, or
    `HOME_CHAT_DIR` in a thread of the chat home, with or without the `--add-dir` of the files) never runs dry either:
    one queue for both homes. While it is empty, the chat seat is answered `CHATTED`, the fixed reply with its fixed
    `think`. A runner made `titled` (`protean lobby --dry`) answers a thread's first reply, a message whose `turns`
    holds no seat turn, with `CHAT_TITLED`: that reply with the fixed `title`. With no `titled`, no fixed reply has a
    title, as before. While the chat queue is empty, a chat on the web (an `ask` that starts with `WEB_ASK`, and
    WebSearch in `--tools`) is answered `CHAT_WEB` (`CHAT_WEB_TITLED` on a first reply of a `titled` runner): plain,
    the reply alone; streamed, the scripted web call (`web_lines`) before its deltas. The keeper's queue (the seat whose
    call runs in a folder named `KEEPER_DIR`) never runs dry either: while it is empty, the keeper is answered `kept`,
    which reads the keeper's message.

    A streamed chat (`--output-format stream-json`) is answered in the CLI's lines (`_streamed`), each handed to
    `on_line` as it is written (`streams_lines`, as the real runner does; no other seat's call hands over a line): the
    entry's `result` text cut into text deltas (`chat_chunks`, or the entry's own `chunks`, `pause` seconds apart),
    then the entry itself as the final `result` line. An empty queue streams `CHAT_STREAMED`, `CHAT_PAUSE` apart. A
    `stdout` entry hands over each of its lines, as it is.
    """

    streams_lines = True

    def __init__(self, director: list[dict[str, Any]], worker: list[dict[str, Any]],
                 reader: list[dict[str, Any]] | None = None, describer: list[dict[str, Any]] | None = None,
                 chat: list[dict[str, Any]] | None = None, titled: bool = False,
                 keeper: list[dict[str, Any]] | None = None) -> None:
        self.director, self.worker, self.reader = list(director), list(worker), list(reader or [])
        self.describer, self.chat, self.titled = list(describer or []), list(chat or []), titled
        self.keeper = list(keeper or [])
        self.calls: list[tuple[list[str], str | None, Path, int]] = []
        self.spent: dict[str, float] = {}  # per session id: what its receipts have reported so far

    @staticmethod
    def seat(argv: list[str]) -> str:
        """Which seat an argv is: the worker carries the Write tool, the reader is sandboxed without it, the director
        names a directory (`--add-dir`, the workspace), and the describer has none of the three."""
        if "Write" in argv:
            return "worker"
        if argv and argv[0].endswith("sandbox-exec"):
            return "reader"
        return "director" if "--add-dir" in argv else "describer"

    def __call__(self, argv: list[str], stdin: str | None, cwd: Path, timeout: int,
                 on_line: Callable[[str], None] | None = None) -> RunResult:
        self.calls.append((argv, stdin, cwd, timeout))
        seat = self.seat(argv)
        if seat in ("describer", "director") and Path(cwd).name in (CHAT_DIR, HOME_CHAT_DIR):  # the thinker's: `seat`
            seat = "chat"
        if seat == "describer" and Path(cwd).name == KEEPER_DIR:
            seat = "keeper"
        if argv and argv[0].endswith("sandbox-exec") and argv[1:2] == ["-p"]:
            argv = argv[3:]
        if not argv or argv[0] != "claude":
            raise ValueError(f"the scripted runner only answers model calls, got {argv[:1]}")
        streamed = seat == "chat" and _option(argv, "--output-format") == "stream-json"
        queue = {"worker": self.worker, "reader": self.reader, "director": self.director,
                 "describer": self.describer, "chat": self.chat, "keeper": self.keeper}[seat]
        if not queue and seat == "describer":
            return RunResult(0, json.dumps(DESCRIBED), "")
        if not queue and seat == "keeper":
            return RunResult(0, json.dumps(kept(stdin)), "")
        if not queue and seat == "chat":
            titled = self.titled and _first_reply(stdin)
            query = _web_query(argv, stdin)
            if query is not None:
                web = CHAT_WEB_TITLED if titled else CHAT_WEB
                if streamed:
                    return self._streamed(web, argv, on_line, CHAT_PAUSE, web_lines(query))
                return RunResult(0, json.dumps(web), "")
            if streamed:
                return self._streamed(CHAT_TITLED_STREAMED if titled else CHAT_STREAMED, argv, on_line, CHAT_PAUSE)
            return RunResult(0, json.dumps(CHAT_TITLED if titled else CHATTED), "")
        if not queue:
            raise RuntimeError(f"the scripted {seat} has no reply left")
        entry = queue.pop(0)
        if seat == "worker":
            return self._work(entry, Path(cwd))
        if entry.get("timed_out"):
            return RunResult(-9, "", "", True)
        if "stdout" in entry:
            if streamed:
                _hand_over(entry["stdout"].splitlines(), on_line, float(entry.get("pause", 0.0)))
            return RunResult(entry.get("returncode", 1), entry["stdout"], "scripted: no receipt")
        if streamed:
            return self._streamed(entry, argv, on_line, float(entry.get("pause", 0.0)))
        return RunResult(0, json.dumps(self._cumulative(entry, argv)), "")

    def _streamed(self, entry: dict[str, Any], argv: list[str], on_line: Callable[[str], None] | None,
                  pause: float, before: list[str] | None = None) -> RunResult:
        """A streamed chat's stdout, its lines handed to `on_line` as they are written: an init line, the lines
        `before` (a scripted web call, `web_lines`, `WEB_PAUSE` apart), one text delta for each chunk of the entry's
        `result` (its own `chunks`, else `chat_chunks`), the assistant's message, then the entry as the final `result`
        line (with no `chunks` or `pause`; a `result` that only `chunks` gives is their concatenation)."""
        receipt = {key: value for key, value in entry.items() if key not in ("chunks", "pause")}
        chunks = [str(chunk) for chunk in entry["chunks"]] if isinstance(entry.get("chunks"), list) else None
        if chunks is not None and "result" not in receipt:
            receipt["result"] = "".join(chunks)
        receipt = self._cumulative(receipt, argv)
        text = receipt.get("result") if isinstance(receipt.get("result"), str) else ""
        head = [json.dumps({"type": "system", "subtype": "init", "session_id": receipt.get("session_id")})]
        deltas = [json.dumps({"type": "stream_event", "event": {"type": "content_block_delta", "index": 0,
                                                                "delta": {"type": "text_delta", "text": chunk}}})
                  for chunk in (chat_chunks(text) if chunks is None else chunks)]
        tail = [json.dumps({"type": "assistant", "message": {"role": "assistant",
                                                             "content": [{"type": "text", "text": text}]}}),
                json.dumps(receipt)]
        web = list(before or [])
        for part, paced in ((head, 0.0), (web, WEB_PAUSE), (deltas, pause), (tail, 0.0)):
            _hand_over(part, on_line, paced)
        return RunResult(0, "".join(line + "\n" for line in head + web + deltas + tail), "")

    def _cumulative(self, entry: dict[str, Any], argv: list[str]) -> dict[str, Any]:
        """What the CLI prints: an entry's `total_cost_usd` is the call's own spend, but a call that resumes a session
        (`--resume <id>`, the thinker's within a warm stretch) reports the session's whole spend so far, as
        `claude -p --resume` does."""
        session, cost = entry.get("session_id"), float(entry.get("total_cost_usd", 0.0))
        if not isinstance(session, str):
            return entry
        resumed = "--resume" in argv and argv[argv.index("--resume") + 1] == session
        cost = self.spent.get(session, 0.0) + cost if resumed else cost
        self.spent[session] = cost
        return {**entry, "total_cost_usd": round(cost, 7)}

    @staticmethod
    def _work(entry: dict[str, Any], clone: Path) -> RunResult:
        for rel, content in entry.get("write", {}).items():
            path = clone / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content, encoding="utf-8")
        for rel in entry.get("delete", []):
            (clone / rel).unlink()
        if entry.get("commit"):
            _git(["add", "-A"], clone)
            _git(["commit", "--quiet", "--allow-empty", "-m", "dry: scripted worker"], clone)
        if entry.get("timed_out"):
            return RunResult(-9, "", "", True)
        result = entry.get("result", "")
        if "exit_code" in entry:
            result += f"\nexit_code: {entry['exit_code']}"
        receipt = {"type": "result", "is_error": False, "session_id": "dry-worker", "result": result,
                   "total_cost_usd": entry.get("total_cost_usd", 0.0)}
        return RunResult(entry.get("returncode", 0), json.dumps(receipt), "")


CLIENT_SECONDS = 30.0  # how long the scripted client waits for the console, or for one line of the stream


class ScriptedClient(threading.Thread):
    """A fixture's scripted console client, from its `client.jsonl`: one step per line, `{"on": "<event>", "op":
    "<operation>", "body": {...}}`. It attaches to the live brain's stream, so a hold waits for it as for any client,
    and sends each step's operation through the console the first time the stream shows the step's event after the
    step before; after the last step it leaves, so the next hold parks as an unattended one does. `attached` is set once
    the brain counts it as attached (or once it fails: `error`); `snapshot` is the stream's first line, the snapshot a
    client attaches to; `sent` holds each operation's event as the console answered it; `finished` tells it the run
    ended."""

    def __init__(self, root: Root, steps: list[dict[str, Any]], timeout: float = CLIENT_SECONDS) -> None:
        super().__init__(name="protean-dry-client", daemon=True)
        self.root, self.steps, self.timeout = root, steps, timeout
        self.attached, self.finished = threading.Event(), threading.Event()
        self.snapshot: dict[str, Any] | None = None
        self.sent: list[dict[str, Any]] = []
        self.error: BaseException | None = None

    def run(self) -> None:
        try:
            self._drive()
        except BaseException as exc:  # noqa: BLE001 - surfaced by `run_scenario` once the run ends
            self.error = exc
        finally:
            self.attached.set()

    def _console(self) -> tuple[str, int, str]:
        """The session the brain serves, its port and its token, once its console file exists."""
        deadline = time.monotonic() + self.timeout
        while time.monotonic() < deadline and not self.finished.is_set():
            try:
                task_id = self.root.current_file.read_text(encoding="utf-8").strip()
                info = json.loads(self.root.console_file(task_id).read_text(encoding="utf-8"))
                return task_id, int(info["port"]), str(info["token"])
            except (OSError, ValueError, KeyError):
                time.sleep(0.02)
        raise RuntimeError("the brain served no console")

    def _drive(self) -> None:
        task_id, port, token = self._console()
        conn = http.client.HTTPConnection(console.HOST, port, timeout=self.timeout)
        try:
            conn.request("GET", "/stream", headers={"Authorization": f"Bearer {token}"})
            stream = conn.getresponse()
            first = stream.readline() if stream.status == 200 else b""
            if not first:
                raise RuntimeError(f"the console refused the stream: {stream.status}")
            self.snapshot = json.loads(first)["snapshot"]  # written once the brain counts this client as attached
            self.attached.set()
            for step in self.steps:
                while True:
                    line = stream.readline()
                    if not line:
                        raise RuntimeError(f"the stream ended before a {step['on']!r} event")
                    if json.loads(line).get("event") == step["on"]:
                        break
                status, payload = console.request(self.root, task_id, "POST", f"/{step['op']}", step.get("body", {}))
                if status != 200:
                    raise RuntimeError(f"{step['op']} refused ({status}): {payload.get('error', payload)}")
                self.sent.append(payload["event"])
        finally:
            conn.close()


class _Gated:
    """A scenario's runner while its scripted client drives it: the first call waits until the client is attached, so
    the client sees every event and the first hold waits for it instead of parking."""

    def __init__(self, inner: Any, client: ScriptedClient) -> None:
        self.inner, self.client = inner, client

    def __call__(self, argv: list[str], stdin: str | None, cwd: Path, timeout: int) -> RunResult:
        if not self.client.attached.wait(self.client.timeout) or self.client.error is not None:
            raise RuntimeError(f"the scripted client is not attached: {self.client.error or 'timed out'}")
        return self.inner(argv, stdin, cwd, timeout)


def run_scenario(scenario: str, root: Root, workspace: Path, runner: Any, echo: beat.Echo = print, *,
                 mode: str = beat.AUTO, service: Any = None) -> tuple[Task, ScriptedClient | None]:
    """One scenario as a session on `root` and `workspace`, with nobody attached but the scenario's own scripted client
    when its `client.jsonl` names one (then `runner` is gated on its attach): a hold nobody releases parks at once, and
    nothing is shown on the desktop. A connector's scenario talks to its scripted service (`service`, else the one its
    connector makes from the scenario's folder), and its root gets a profile that turns that connector on unless it
    has one. Returns the session and the client, whose `error` is raised once the run ends."""
    service = service if service is not None else scenario_service(scenario)
    name = scenario_connector(scenario)
    if name is not None and not (root.path / "operator.json").exists():
        name_connector(root, name)
    steps = read_jsonl(scenario_folder(scenario) / "client.jsonl")
    client = ScriptedClient(root, steps) if steps else None
    if client is not None:
        client.start()
        runner = _Gated(runner, client)
    try:
        task = beat.run(f"dry scenario: {scenario}", workspace, root, load_caps(root), runner, echo=echo,
                        unattended=0.0, notify=None, mode=mode, connect=lambda _root, _name, _driver: service)
    finally:
        if client is not None:
            client.finished.set()
            client.join(client.timeout)
    if client is not None and client.error is not None:
        raise RuntimeError(f"the scripted client of {scenario!r} failed: {client.error}")
    return task, client


def scenario_runner(scenario: str) -> ScriptedRunner:
    """The scripted runner for a scenario's folder (`scenario_folder`)."""
    folder = scenario_folder(scenario)
    return ScriptedRunner(read_jsonl(folder / "director.jsonl"), read_jsonl(folder / "worker.jsonl"),
                          read_jsonl(folder / "reader.jsonl"), read_jsonl(folder / "describer.jsonl"))


def make_workspace(path: Path) -> Path:
    """A one-commit git repository to run a scenario against."""
    path.mkdir(parents=True)
    (path / "README.md").write_text("# dry workspace\n", encoding="utf-8")
    _git(["init", "--quiet", "-b", "main"], path)
    _git(["add", "-A"], path)
    _git(["commit", "--quiet", "-m", "dry: seed"], path)
    return path


def scenarios() -> dict[str, Path]:
    """Each scenario by name, with its folder: the core's under `FIXTURES`, then each connector's under its own
    folder (`Connector.scenarios`, found by a list of the connectors folder); a scenario has a `director.jsonl`."""
    found = {p.name: p for p in sorted(FIXTURES.iterdir()) if (p / "director.jsonl").is_file()}
    for connector in connectors.found().values():
        if connector.scenarios is not None and Path(connector.scenarios).is_dir():
            found.update({p.name: p for p in sorted(Path(connector.scenarios).iterdir())
                          if (p / "director.jsonl").is_file() and p.name not in found})
    return found


def scenario_folder(scenario: str) -> Path:
    """The folder of `scenario`; ValueError naming the known ones when there is none."""
    known = scenarios()
    if scenario not in known:
        raise ValueError(f"unknown scenario {scenario!r} (known: {', '.join(sorted(known))})")
    return known[scenario]


def scenario_connector(scenario: str) -> str | None:
    """The connector whose folder holds `scenario`, or None for a scenario of the core."""
    folder = scenarios().get(scenario)
    return next((name for name, connector in connectors.found().items() if folder is not None
                 and connector.scenarios is not None and Path(connector.scenarios) == folder.parent), None)


def scenario_service(scenario: str) -> Any | None:
    """The scripted service of a connector's scenario (`Connector.scripted`), or None when the scenario has none."""
    name = scenario_connector(scenario)
    return None if name is None else connectors.load(name).scripted(scenario_folder(scenario))


def name_connector(root: Root, name: str) -> dict[str, Any]:
    """Give a scratch root an operator profile that turns the connector `name` on, with the entry its dry path gives
    (`Connector.dry_entry`): its service is scripted, so no request leaves the machine. Returns the entry."""
    entry = connectors.load(name).dry_entry(root)
    (root.path / "operator.json").write_text(json.dumps({"connectors": {name: entry}}) + "\n", encoding="utf-8")
    return entry


class Serving:
    """A scripted runner wrapped for `--serve`: a pause before every model call so a person can press between ticks,
    and the editor's lines streamed into the transcript (`streams_lines`, as the real runner does): an init line, the
    editor's text, then the receipt line itself. The scripted answers are untouched."""

    streams_lines = True

    def __init__(self, inner: ScriptedRunner, delay: float) -> None:
        self.inner, self.delay = inner, delay

    def __call__(self, argv: list[str], stdin: str | None, cwd: Path, timeout: int,
                 on_line: Any = None) -> RunResult:
        if self.delay:
            time.sleep(self.delay)
        res = self.inner(argv, stdin, cwd, timeout)
        if on_line is not None and ScriptedRunner.seat(argv) == "worker" and res.stdout:
            receipt = json.loads(res.stdout)
            on_line(json.dumps({"type": "system", "subtype": "init", "session_id": receipt.get("session_id")}))
            on_line(json.dumps({"type": "assistant", "message": {"role": "assistant", "content": [
                {"type": "text", "text": receipt.get("result", "")}]}}))
            on_line(res.stdout)
        return res


def dry(scenario: str, root_template: Root, echo: beat.Echo = print, *, serve: bool = False, mode: str = beat.AUTO,
        delay: float = 0.0, ticks: int | None = None, unattended: float | None = None) -> Task:
    """Run a scenario on a scratch root and workspace, both removed afterwards.

    Without `serve`, nobody attaches but the scenario's own scripted client, when it has one (`run_scenario`). `serve`
    is the fixture brain a console client develops against: the session starts paused and serves its console on the
    scratch root (printed, with the attach line) until a client presses Resume; holds wait on the console with the
    configured unattended timeout (`unattended` overrides it) instead of parking at once; the scenario's scripted client
    never runs (the attached client is the driver); scripted calls are paced by `delay` seconds; `ticks` caps the
    scenario at that many ticks so `extend` can be exercised. The real brain root's `state/` is never touched: only the
    seed files are copied out of it."""
    runner = scenario_runner(scenario)
    scratch = Path(tempfile.mkdtemp(prefix="protean-dry-"))
    try:
        root = Root(scratch / "brain")
        root.path.mkdir()
        for name in SEED_FILES:
            shutil.copy2(root_template.path / name, root.path / name)
        if ticks is not None:
            config = json.loads(root.config_file.read_text(encoding="utf-8"))
            config["max_ticks"] = ticks
            root.config_file.write_text(json.dumps(config, indent=2) + "\n", encoding="utf-8")
        caps = load_caps(root)
        workspace = make_workspace(scratch / "workspace")
        service, name = scenario_service(scenario), scenario_connector(scenario)
        if not serve:
            driven = (scenario_folder(scenario) / "client.jsonl").is_file()
            echo(f"dry {scenario}: scripted seats on a scratch root" + (", driven by its scripted client" if driven
                                                                         else ""))
            return run_scenario(scenario, root, workspace, runner, echo, mode=mode, service=service)[0]
        if unattended is None:
            unattended = console.UNATTENDED_SECONDS if caps.unattended_seconds is None else caps.unattended_seconds
        echo(f"dry {scenario}: scripted seats served on {root.path}")
        echo(f"attach: protean --brain {root.path} ctl watch  (the task starts paused; `ctl resume` runs it)")
        if name is not None:
            name_connector(root, name)
        return beat.run(f"dry scenario: {scenario}", workspace, root, caps, Serving(runner, delay), echo=echo,
                        unattended=unattended, notify=console.notify, mode=mode, paused=True,
                        connect=lambda _root, _name, _driver: service)
    finally:
        shutil.rmtree(scratch, ignore_errors=True)
