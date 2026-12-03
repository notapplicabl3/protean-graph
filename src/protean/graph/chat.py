"""The chat seat: the operator talks to a session, and the talk is not a tick.

The lobby makes one fresh model call per operator turn (`POST /chat`, `graph/lobby.py`), on a live session or an ended
one; the thinker is never called and the record is never written. The seat reads only its message (`message`): one
JSON object the lobby builds with no model from the record as the last tick saved it — the operator, the thought record,
each later thought of the operator (the texts, in order), the last delivered summary, the moves, the units, the questions, the project's memory as the thinker gets it, the
session's files (`files.seat_view`) and documents (`documents`), the chat
so far (the last `TURNS_SENT` turns, newest last, never a failed seat turn), the operator's text (`ask`) and the
record's `tick`. It answers one JSON object, `{"reply": "...", "think": null | "..."}` (`decode`): `think` is a thought
it proposes, which only the operator's own press sends on. In its first reply of a thread (its message's `turns` holds
no seat turn), the object also has `title` (`title_of`), which the lobby keeps as the thread's title.

The seat reads its message, the session's files and the pages of the web that it opens: `claude -p` with no user
settings, no MCP server, json output, its own model (`chat_model`), its cap clipped to what the thread's chat budget
has left (`argv`), in an empty folder (`state/<task>/chat/`). With no file, it has no directory; when the session has a
file that is not removed, it has the tool `Read` and one `--add-dir` on the session's files folder. With the cap
`chat_web`, it also has the CLI's two web tools, `WebSearch` and `WebFetch` (`WEB_TOOLS`), and WebFetch cannot open a
local host (`LOCAL_HOSTS`); with `chat_web` false and no file, it has no tool (`--tools ""`). Its prompt is `chat.md`
in the brain root. A streamed call (`streamed`) asks for the CLI's stream-json lines: the lobby reads the `reply`
string out of the text deltas as it grows (`text_delta`, `ReplyReader`), repaired as the decode repairs it
(`tex.Mend`), starts again at each new message of the seat (`message_start`, after one `restart` line when deltas were
sent), sends one `tool` line for each web call of the seat (`tool_calls`), which the seat's turn keeps as `tools`, and
the receipt is the stream's final `result` line, decoded as a plain call's receipt is. A plain call records no web
call: a known limit. The system prompt of each kind below is its prompt file, then the voice part, `voice.md`
(`system_prompt`), which holds the seat to the operator's style rules of the profile.

A session's chat is one or more threads. A thread is one conversation with its own transcript and its own context: the
message of a call replays the turns of its thread only. The client names a thread (`valid_thread`), and the first send
creates it. The thread `main` is the session's `state/<task>/chat.jsonl`, read and appended in place; each other thread
keeps `state/<task>/threads/<thread>/chat.jsonl`. Each thread may have a meta file beside it (`read_thread_meta`: its
title, pin and archive mark, which the lobby writes), and `entry` gives a thread as `GET /chat/threads` lists it.

A thread can also belong to no session: it lives in the lobby's chat home, `state/lobby/chat/<thread>/`, with its
transcript, its meta file and its own files (`graph/files.py`). Each function here that takes `task_id` takes None for
it, so the two homes share one code path: the store, the lock, the cap, the title and the stream. Only the seat
differs. A thread of the chat home has its own prompt, `chat-home.md`, and its own message (`home_message`): the
operator, the thread's files, its turns and the question, with no key of a session's record and no memory. It works in
the empty folder `state/lobby/chat-seat/`, and its reply never proposes a thought: its `think` is stored as null. In
the chat home, the name `main` is a thread id with no special meaning. At its start, the lobby removes each folder
there that holds no turn and has had no change for 24 hours (`sweep_home`).

A thread of the chat home that holds a turn can have question chats: threads that ask about it (`about`, the id of
that thread, which the functions here that take `thread` also take). A question chat lives in
`state/lobby/chat/<about>/threads/<thread>/`, with its transcript and its meta file, and it shares the code of a thread
of the chat home: the store, the cap, the title and the stream; the lobby gives it a lock of its own. Only the seat
differs: its prompt is `chat-about.md`, its message is `about_message` (the operator; the chat that it is about, with
its title, its last `TURNS_SENT` turns, how many older turns they leave out and the path of its transcript; that chat's
files; its own turns; the question), and it always has the tool `Read`, approved inside the folder of that chat only
(`about_folder`). It never writes a byte of that chat's transcript, meta file or files.

A thread can also be a chat of an aemorph (`aemorph`, the id of a folder of the lobby, `graph/aemorph.py`, which the
functions here that take `about` also take): it lives in `state/lobby/aemorphs/<aemorph>/chats/<thread>/`, and it is a
thread of the chat home in each respect (the store, its files, the cap, the title, the stream and its question chats,
which take `about` and `aemorph` together). Only the seat differs: its prompt is `chat-aemorph.md`, its message is
`aemorph_message` (the operator; the aemorph's name, instructions and memory; `chats`, each chat of the aemorph that
holds a turn, made with no model by `aemorph_chats`; `documents`, the aemorph's own files, which the operator gives
each chat of the aemorph, made with no model by `files.home_view`, with the path of the text copy of each PDF; the
thread's files, its turns and the question), and it always has the tools `Read`, `Grep` and `Glob`, with one rule
that approves Read inside the folder of the aemorph only (`aemorph_folder`), which holds the documents and their text
copies too. Its `think` is stored as null. `INSTRUCTIONS_BOUND`
and `MEMORY_BOUND` are the bounds of the two texts, which `GET /aemorph` gives and which the keeper
(`graph/keeper.py`) and the operator's edit hold the texts to; nothing here enforces them. After the seat's turn of a
chat of an aemorph, the lobby calls the keeper (`Flight.turn` and `Flight.line` name the exchange); this seat never
changes the two texts.

The transcript is its own file (`read`, `append`): one line per turn, never in `task.json`.
The chat's spend is the sum of the file's `cost_usd` (`total`), capped by `chat_max_usd` for the thread and
`chat_call_usd` for one call, and never counted toward the session's ceiling; under the call floor of what is left the
turn is refused. The operator's turn is written before the call starts, and the seat's turn once after it (`Flight`):
the reply, or a failed turn with `text` null, its `error` and what the call spent (the receipt's cost, else the
clipped cap). An interruption writes the failed turn with `interrupted` and the clipped cap before it propagates. The
wire is `docs/console-api.md` § Chat. `GET /chat` also says how near the thread is to the bound of the seat's message
(`context`).
"""

from __future__ import annotations

import json
import os
import re
import shutil
import stat
import threading
import time
from collections.abc import Callable, Iterable
from dataclasses import asdict, dataclass
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from protean.graph import aemorph as aemorphs
from protean.graph import budget, console, director, memory, tex, worker
from protean.graph import files as store
from protean.graph.budget import Caps
from protean.operator import load_operator
from protean.runner import CALL_FLOOR_USD, NO_MCP, LineSink, Runner, RunResult, _cents, charged_cap, launch
from protean.state import MAIN_THREAD, Root, Task

TEXT_LIMIT = console.TEXT_LIMIT  # characters of one operator turn (8000)
TURNS_SENT = 50  # turns of the thread so far that the seat's message carries
INSTRUCTIONS_BOUND = 6000  # characters of an aemorph's instructions (`GET /aemorph`'s `bounds`; `graph/keeper.py`)
MEMORY_BOUND = 12000  # characters of an aemorph's memory (`GET /aemorph`'s `bounds`; `graph/keeper.py`)
TURNS_SERVED = 200  # turns `GET /chat` serves
MAIN = MAIN_THREAD  # the thread of a request that names none: the session's `chat.jsonl`
THREAD_ID = re.compile(r"[a-z0-9][a-z0-9-]{7,39}")  # a thread id that a client makes (or `main`), matched whole
TITLE_CHARS = 60  # at most this many characters of the first question make a thread's first title
TITLE_LIMIT = 120  # characters of a title that the operator types, its outer white space removed
STORED = ("operator", "seat")  # the sources of a title that a thread's meta file keeps
INTERRUPTED = "interrupted"
REASONS = ("timed_out", "no_receipt", "cap_hit", "refused", "shape", INTERRUPTED)  # why a seat turn failed
# A streamed call's output, in place of `--output-format json`: the CLI's lines, with the text deltas as they come.
STREAM_FORMAT = ("--output-format", "stream-json", "--verbose", "--include-partial-messages")
# The seat's web tools with `chat_web` (built into the CLI), each with the one key of its input that a tool line keeps,
# and the hosts that WebFetch must not open (`--disallowedTools`), as the probe of 2026-11-29 proved them.
WEB_TOOLS = ("WebSearch", "WebFetch")
WEB_KEYS = {"WebSearch": "query", "WebFetch": "url"}
LOCAL_HOSTS = ("WebFetch(domain:localhost)", "WebFetch(domain:127.0.0.1)", "WebFetch(domain:[::1])")
Echo = Callable[[str], None]
Send = Callable[[dict[str, Any]], None]


def _silent(_: str) -> None:
    pass


def _now() -> str:
    return datetime.now(UTC).isoformat(timespec="seconds")


# --- the transcript ---


def operator_turn(text: str, files: Iterable[str] = ()) -> dict[str, Any]:
    """The operator's turn; `files`, the ids of the session's files that the question names, only when there is one."""
    named = list(files)
    return {"when": _now(), "who": "operator", "text": text, "think": None, "cost_usd": None,
            **({"files": named} if named else {})}


def seat_turn(reply: str, think: str | None, cost: float) -> dict[str, Any]:
    return {"when": _now(), "who": "seat", "text": reply, "think": think, "cost_usd": cost}


def failed_turn(reason: str, cost: float) -> dict[str, Any]:
    """A seat turn with no answer: `text` null, the reason in the added key `error`, and what the call spent."""
    return {"when": _now(), "who": "seat", "text": None, "think": None, "cost_usd": cost, "error": reason}


def read(root: Root, task_id: str | None, thread: str = MAIN, about: str | None = None,
         aemorph: str | None = None) -> list[dict[str, Any]]:
    """Every turn of the thread's transcript (`Root.thread_file`; `main` is the session's `chat.jsonl`; with `about`,
    a question chat's; with `aemorph`, a chat of that aemorph), oldest first: each complete line that is a JSON
    object. A partial last line (a write in progress) and a line that does not parse are skipped; no file is no turn. A
    file that cannot be read is a `500`."""
    return _turns(_data(root, task_id, thread, about, aemorph))


def read_lines(root: Root, task_id: str | None, thread: str = MAIN, about: str | None = None,
               aemorph: str | None = None) -> tuple[list[dict[str, Any]], int]:
    """`read`, and how many complete lines the transcript holds, both from one read of the file: a send that appends
    a line between two reads never makes them differ (`served_from`)."""
    data = _data(root, task_id, thread, about, aemorph)
    return _turns(data), data.count(b"\n")


def _data(root: Root, task_id: str | None, thread: str, about: str | None, aemorph: str | None) -> bytes:
    """The bytes of the thread's transcript; no file is no byte. A file that cannot be read is a `500`."""
    try:
        return root.thread_file(task_id, thread, about, aemorph).read_bytes()
    except FileNotFoundError:
        return b""
    except OSError as exc:
        raise console.Refused(500, f"chat transcript: {exc}") from None


def _turns(data: bytes) -> list[dict[str, Any]]:
    turns = []
    for line in data.split(b"\n")[:-1]:  # what follows the last newline is not a complete line
        try:
            turn = json.loads(line)
        except (ValueError, RecursionError):
            continue
        if isinstance(turn, dict):
            turns.append(turn)
    return turns


def append(root: Root, task_id: str | None, turn: dict[str, Any], thread: str = MAIN,
           about: str | None = None, aemorph: str | None = None) -> None:
    """One turn, as one JSON line at the end of the thread's transcript. The first turn of a thread other than `main`
    makes its folder, and so does the first turn of each thread of the chat home (`task_id` None), of each chat of an
    aemorph (`aemorph`) and of each question chat (`about`)."""
    path = root.thread_file(task_id, thread, about, aemorph)
    if task_id is None or thread != MAIN:
        path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a", encoding="utf-8") as handle:
        handle.write(json.dumps(turn) + "\n")


def total(turns: list[dict[str, Any]]) -> float:
    """What the chat has spent: the sum of every turn's `cost_usd` that is a dollar amount, a failed call's included."""
    spent = (budget._dollars(turn.get("cost_usd")) for turn in turns)
    return round(sum((cost for cost in spent if cost is not None), 0.0), 7)


def served(turns: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """The turns `GET /chat` serves: the last `TURNS_SERVED`, oldest first, each as it was written."""
    return turns[-TURNS_SERVED:]


def _failed(turn: dict[str, Any]) -> bool:
    return turn.get("who") == "seat" and ("error" in turn or turn.get("text") is None)


def sent(turns: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """The chat so far as the seat is sent it: every turn but a failed seat turn, the last `TURNS_SENT`, newest last,
    each with `when`, `who`, `text` and `think`."""
    kept = [turn for turn in turns if not _failed(turn)][-TURNS_SENT:]
    return [{key: turn.get(key) for key in ("when", "who", "text", "think")} for turn in kept]


def context(turns: list[dict[str, Any]]) -> dict[str, int]:
    """How much of the thread the seat's next message carries, from the whole transcript: `context_turns` is the
    most turns that it carries (`TURNS_SENT`), `context_left` how many more turns the thread takes before its oldest
    turn leaves the message, and `context_cut` the turns that the message leaves out. A failed seat turn is never
    sent, so it is not counted. At most one of `context_left` and `context_cut` is above 0."""
    held = sum(1 for turn in turns if not _failed(turn))
    return {"context_turns": TURNS_SENT, "context_left": max(0, TURNS_SENT - held),
            "context_cut": max(0, held - TURNS_SENT)}


# --- the threads ---


def valid_thread(value: object) -> bool:
    """A thread id: `main`, or 8 to 40 characters of `a-z`, `0-9` and `-` that start with a letter or a digit. So an id
    is always one path component, and never `.` or `..`."""
    return value == MAIN or isinstance(value, str) and THREAD_ID.fullmatch(value) is not None


def thread_ids(root: Root, task_id: str | None, about: str | None = None, aemorph: str | None = None) -> list[str]:
    """The session's threads that hold a turn: `main` when `chat.jsonl` holds one, then each folder under `threads/`
    whose name is a thread id and whose transcript holds one, by name. A folder of another name, or with no turn, is
    no thread. With `task_id` None, the threads of the chat home: each folder under `state/lobby/chat/` by the same
    rule, `main` as any other name. With `about` too, the question chats about that thread of the chat home: each
    folder under `state/lobby/chat/<about>/threads/` by the same rule. With `aemorph`, the chats of that aemorph, each
    folder under `state/lobby/aemorphs/<aemorph>/chats/` by the same rule (with `about` too, the question chats about
    that chat of the aemorph)."""
    found = [MAIN] if task_id is not None and read(root, task_id) else []
    try:
        names = sorted(path.name for path in root.threads_dir(task_id, about, aemorph).iterdir() if path.is_dir())
    except FileNotFoundError:
        names = []
    except OSError as exc:
        raise console.Refused(500, f"chat transcript: {exc}") from None
    return found + [name for name in names if (task_id is None or name != MAIN) and valid_thread(name)
                    and read(root, task_id, name, about, aemorph)]


def _draft(root: Root, thread: str) -> bool:
    """The thread of the chat home holds no turn: it has no `chat.jsonl`, or a regular `chat.jsonl` in which `read`
    finds no turn. A transcript that is not a regular file (a link, never followed) is not a draft, so the sweep keeps
    what it does not read. A transcript that cannot be read raises."""
    path = root.thread_file(None, thread)
    try:
        info = os.lstat(path)
    except FileNotFoundError:
        return True
    return stat.S_ISREG(info.st_mode) and not read(root, None, thread)


def _newest(folder: Path) -> float:
    """The newest modification time of `folder` and of each entry under it, each read with no follow of a link, and a
    link to a folder never entered. An entry that cannot be read raises OSError."""
    def fail(exc: OSError) -> None:
        raise exc

    newest = os.lstat(folder).st_mtime
    for where, dirs, names in os.walk(folder, onerror=fail, followlinks=False):
        for name in dirs + names:
            newest = max(newest, os.lstat(os.path.join(where, name)).st_mtime)
    return newest


def sweep_home(root: Root, now: float | None = None) -> list[str]:
    """At the lobby's start: remove each draft of the chat home; the names removed. A draft is a real folder directly
    under `state/lobby/chat/` whose name is a thread id, whose transcript holds no turn (`_draft`) and whose newest
    modification time (`_newest`) is older than `files.STAGED_SECONDS`: an upload with a new thread id makes such a
    folder, and no route lists it. A link directly under `state/lobby/chat/` is unlinked, never followed, whatever its
    name. Every other entry stays: a folder whose thread has a turn, whatever its age, a name that is not a thread id,
    and an entry that is not a folder. An entry that cannot be read or removed is skipped, so the sweep never raises.
    It runs before the lobby serves, as `files.sweep` does, so no upload or send can race it."""
    now = time.time() if now is None else now
    home = root.threads_dir(None)
    try:
        names = sorted(os.listdir(home))
    except OSError:
        return []
    gone = []
    for name in names:
        where = home / name
        try:
            mode = os.lstat(where).st_mode
            if stat.S_ISLNK(mode):
                os.unlink(where)
                gone.append(name)
                continue
            if not stat.S_ISDIR(mode) or not valid_thread(name) or not _draft(root, name):
                continue
            if now - _newest(where) < store.STAGED_SECONDS:
                continue
        except (OSError, console.Refused):
            continue
        shutil.rmtree(where, ignore_errors=True)
        if not os.path.lexists(where):
            gone.append(name)
    return gone


def read_thread_meta(root: Root, task_id: str | None, thread: str, about: str | None = None,
                     aemorph: str | None = None) -> dict[str, Any]:
    """A thread's meta file as the lobby last wrote it (with `about`, a question chat's; with `aemorph`, a chat of that
    aemorph's): {`title` (a string, or None with none), `title_source` (the source of that title, `operator` or
    `seat`; None with no title), `pinned`, `archived`}. A file that is absent, that cannot be read or that does not
    parse reads as no title, not pinned and not archived, and so does each value of another shape in it (a title of 0
    or more than `TITLE_LIMIT` characters, or with no source that the file keeps)."""
    try:
        found = json.loads(root.thread_meta_file(task_id, thread, about, aemorph).read_bytes().decode("utf-8"))
    except (OSError, ValueError, RecursionError):
        found = None
    found = found if isinstance(found, dict) else {}
    title, source = found.get("title"), found.get("title_source")
    kept = isinstance(title, str) and bool(title.strip()) and len(title) <= TITLE_LIMIT and source in STORED
    return {"title": title if kept else None, "title_source": source if kept else None,
            **{key: found[key] if isinstance(found.get(key), bool) else False for key in ("pinned", "archived")}}


def first_line(turns: list[dict[str, Any]]) -> str | None:
    """A thread's first title: the first line of its first question, cut at a word boundary to at most `TITLE_CHARS`
    characters (a word longer than that is cut at the limit). None when no operator turn has text."""
    text = next((turn["text"] for turn in turns if turn.get("who") == "operator" and isinstance(turn.get("text"), str)
                 and turn["text"].strip()), None)
    if text is None:
        return None
    line = text.strip().splitlines()[0].strip()
    if len(line) <= TITLE_CHARS:
        return line
    space = line.rfind(" ", 0, TITLE_CHARS + 1)
    return line[:space].rstrip() if space > 0 else line[:TITLE_CHARS]


def shown_meta(meta: dict[str, Any], turns: list[dict[str, Any]]) -> dict[str, Any]:
    """The title, its source, the pin and the archive mark as a client is given them: a stored title (the operator's,
    or the seat's) wins; else the first line of the first question, with the source `first_line`."""
    title, source = (meta["title"], meta["title_source"]) if meta["title"] is not None else (first_line(turns),
                                                                                             "first_line")
    return {"title": title, "title_source": source, "pinned": meta["pinned"], "archived": meta["archived"]}


def entry(root: Root, task_id: str | None, thread: str, asking: bool, about: str | None = None,
          aemorph: str | None = None) -> dict[str, Any]:
    """One thread as `GET /chat/threads` lists it (with `about`, one question chat; with `aemorph`, one chat of that
    aemorph): `id`, the title and its source, `created` and `last` (the `when` of its first and its last turn), `turns`
    (how many, a failed seat turn included), the pin, the archive mark, `chat_usd` (what the thread has spent) and
    `state`: `asking` while a chat of the thread is in flight (`asking`), else `failed` when its last turn is a failed
    seat turn or a question with no seat turn after it, else `idle`."""
    turns = read(root, task_id, thread, about, aemorph)
    meta = shown_meta(read_thread_meta(root, task_id, thread, about, aemorph), turns)
    last = turns[-1] if turns else None
    unanswered = last is not None and (_failed(last) or last.get("who") == "operator")
    return {"id": thread, "title": meta["title"], "title_source": meta["title_source"],
            "created": turns[0].get("when") if turns else None, "last": last.get("when") if last else None,
            "turns": len(turns), "pinned": meta["pinned"], "archived": meta["archived"], "chat_usd": total(turns),
            "state": "asking" if asking else "failed" if unanswered else "idle"}


def _lines(path: Path) -> int:
    """How many complete lines a transcript holds (each ends with a newline); no file is 0. A file that cannot be read
    is a `500`."""
    try:
        return path.read_bytes().count(b"\n")
    except FileNotFoundError:
        return 0
    except OSError as exc:
        raise console.Refused(500, f"chat transcript: {exc}") from None


def served_from(lines: int, served_turns: int) -> int:
    """The 1-based line, in the transcript of a chat in an aemorph, of the first turn that `GET /chat` serves: the
    complete lines of the file (`lines`, counted from the bytes that gave the turns, `read_lines`) less the turns
    served, plus 1. A chat with no turn says 1. It is exact when each line of the file is a turn, which holds for each
    line that the lobby wrote whole."""
    return lines - served_turns + 1


def aemorph_chats(root: Root, aemorph: str, this: str | None = None) -> list[dict[str, Any]]:
    """Each chat of the aemorph that holds a turn (`thread_ids`), the last activity first (tie: the id, descending),
    made with no model: `id`, `title` (its title as a client is shown it, `shown_meta`), `turns` (how many lines its
    transcript holds, so a line of the file is found by its number), `last` (the `when` of its last turn), `path` (the
    absolute path of its transcript, which the seat of the aemorph reads) and `this` (true for the chat `this`)."""
    found = []
    for chat in thread_ids(root, None, aemorph=aemorph):
        turns = read(root, None, chat, aemorph=aemorph)
        path = root.thread_file(None, chat, aemorph=aemorph)
        title = shown_meta(read_thread_meta(root, None, chat, aemorph=aemorph), turns)["title"]
        found.append({"id": chat, "title": title, "turns": _lines(path),
                      "last": turns[-1].get("when") if turns else None, "path": str(path.absolute()),
                      "this": chat == this})
    found.sort(key=lambda listed: (str(listed["last"] or ""), listed["id"]), reverse=True)
    return found


# --- the seat ---


def documents(task: Task) -> list[dict[str, str]]:
    """The session's documents as the seat is sent them: each path of each branch that `console.artifacts` lists, as
    {`branch`, `path`}, in its order. Empty with no workspace, as the snapshot's artifacts are."""
    return [{"branch": entry["branch"], "path": path} for entry in console.artifacts(task)["branches"]
            for path in entry["paths"]]


def message(task: Task, root: Root, turns: list[dict[str, Any]], ask: str,
            shown: list[dict[str, Any]] | None = None, named: Iterable[str] = ()) -> dict[str, Any]:
    """The seat's whole input, from the record and the transcript with no model. `files` is `shown` (the session's
    files, `files.seat_view`, read here when it is None) and `documents` the session's documents (`documents`): both
    always present, empty when there is none. `ask_files` is the ids of the files that this question names (`named`),
    so the seat knows which file "this file" is. A profile that does not load raises as `load_operator` does."""
    return {
        "operator": load_operator(root).as_message(),
        "thought": {"seed": task.thought, "standing": task.standing, "open": [asdict(item) for item in task.open],
                    "decided": [asdict(decision) for decision in task.decided]},
        "thoughts": [thought.text for thought in task.thoughts],
        "delivered": task.delivered.text if task.delivered is not None else None,
        "moves": [{"id": m.id, "kind": m.kind, "line": m.line, "outcome": m.outcome} for m in task.moves],
        "units": [{"id": u.id, "intent": u.intent, "status": u.status, "summary": u.summary} for u in task.units],
        "questions": [{"id": q.id, "asker": q.asker, "reason": q.reason, "text": q.text, "status": q.status,
                       "answer": q.answer} for q in task.questions],
        "memory": memory.recall(root, task.project, task.id),
        "files": store.seat_view(root, task) if shown is None else shown,
        "documents": documents(task),
        "turns": sent(turns),
        "ask": ask,
        "ask_files": list(named),
        "tick": task.tick,
    }


def home_message(root: Root, turns: list[dict[str, Any]], ask: str, shown: list[dict[str, Any]],
                 named: Iterable[str] = ()) -> dict[str, Any]:
    """The whole input of the seat in a thread of the chat home, with no model: `operator` (the name and the
    preferences), `files` (`shown`, the thread's files, `files.home_view`; empty when there is none), `turns` (the
    thread's own, as `sent` gives them), `ask` and `ask_files` (the ids of the files that this question names). It has
    no key of a session's record and no `memory`: the thread belongs to no session. A profile that does not load
    raises as `load_operator` does."""
    return {"operator": load_operator(root).as_message(), "files": shown, "turns": sent(turns), "ask": ask,
            "ask_files": list(named)}


def aemorph_message(root: Root, name: str, instructions: str, memory_text: str, chats: list[dict[str, Any]],
                    aemorph_documents: list[dict[str, Any]], turns: list[dict[str, Any]], ask: str,
                    shown: list[dict[str, Any]], named: Iterable[str] = ()) -> dict[str, Any]:
    """The whole input of the seat in a chat of an aemorph, with no model, keys in this order: `operator` (as
    `home_message`), `aemorph` (`{"name": <its name>}`), `instructions` and `memory` (the two texts as the aemorph's
    files hold them, `memory_text`), `chats` (each chat of the aemorph that holds a turn, this one included,
    `aemorph_chats`), `documents` (`aemorph_documents`, the aemorph's documents, `files.home_view` with no thread:
    the same list for each chat of the aemorph, each with `text`, the absolute path of the text copy of a document
    of the kind `pdf` or null, `graph/pdftext.py`; empty when there is none), then `files`, `turns`, `ask` and
    `ask_files` as `home_message` gives them, the thread's own. It has no key of a session's record. A profile that
    does not load raises as `load_operator` does."""
    return {"operator": load_operator(root).as_message(), "aemorph": {"name": name}, "instructions": instructions,
            "memory": memory_text, "chats": chats, "documents": aemorph_documents, "files": shown,
            "turns": sent(turns), "ask": ask, "ask_files": list(named)}


def about_message(root: Root, about: str, chat_turns: list[dict[str, Any]], turns: list[dict[str, Any]], ask: str,
                  shown: list[dict[str, Any]], aemorph: str | None = None) -> dict[str, Any]:
    """The whole input of the seat in a question chat about the thread `about` of the chat home (with `aemorph`, about
    that chat of the aemorph), with no model: `operator` (as `home_message`), `about` (that thread: `title`, its title
    as a client is shown it, `shown_meta`; `turns`, its last `TURNS_SENT` turns as `sent` gives them, from
    `chat_turns`, its whole transcript; `cut`, how many older turns `turns` leaves out, `context`'s `context_cut`;
    `path`, the absolute path of its transcript, which the seat reads with Read), `files` (`shown`, that thread's
    files, `files.home_view`), `turns` (the question chat's own, as `sent` gives them) and `ask`. No file belongs to a
    question chat, so it has no `ask_files`. A profile that does not load raises as `load_operator` does."""
    return {"operator": load_operator(root).as_message(),
            "about": {"title": shown_meta(read_thread_meta(root, None, about, aemorph=aemorph), chat_turns)["title"],
                      "turns": sent(chat_turns), "cut": context(chat_turns)["context_cut"],
                      "path": str(root.thread_file(None, about, aemorph=aemorph).absolute())},
            "files": shown, "turns": sent(turns), "ask": ask}


def about_folder(root: Root, about: str, aemorph: str | None = None) -> Path:
    """The folder of the thread `about` of the chat home (with `aemorph`, of that chat of the aemorph), as a question
    chat's `--add-dir` names it: absolute, as `files.folder` gives a files folder. It holds that thread's transcript,
    its meta file and its files."""
    return root.thread_dir(None, about, aemorph=aemorph).absolute()


def aemorph_folder(root: Root, aemorph: str) -> Path:
    """The folder of the aemorph, as the `--add-dir` of a chat of the aemorph names it: absolute, as `about_folder`
    gives a chat's folder. It holds the aemorph's meta file, its two texts, each of its chats and its documents."""
    return root.aemorph_dir(aemorph).absolute()


def thread_cap(caps: Caps, about: object = None) -> float:
    """The cap of one chat thread: `chat_about_max_usd` for a question chat (`about` names the chat that it asks
    about, or is true), else `chat_max_usd`."""
    return caps.chat_about_max_usd if about else caps.chat_max_usd


def cap_usd(caps: Caps, spent: float, about: object = None) -> str:
    """The call's `--max-budget-usd`: `chat_call_usd` clipped to what the thread's budget (`thread_cap`) has left,
    down to the cent."""
    return _cents(min(caps.chat_call_usd, thread_cap(caps, about) - spent))


def system_prompt(root: Root, prompt: Path) -> str:
    """The system prompt of each kind of chat seat (`argv`) and of the keeper (`graph/keeper.py`): the text of its
    prompt file, one empty line, then the text of the voice part (`Root.voice_prompt`, `voice.md`), which holds the
    seat to the operator's style rules of the profile. A file that cannot be read raises OSError, so no call runs
    without the voice part."""
    text = prompt.read_text(encoding="utf-8").rstrip("\n")
    return f"{text}\n\n{root.voice_prompt.read_text(encoding='utf-8')}"


def argv(caps: Caps, root: Root, spent: float, folder: Path | None = None, stream: bool = False,
         home: bool = False, about: bool = False, aemorph: bool = False) -> list[str]:
    """The chat call, as the describer's: no user settings, no MCP server, no directory, no tool (`--tools ""`), json
    output, the seat's model, its cap clipped to what the chat budget has left, its prompt with the voice part after
    it (`system_prompt`, in each case below). With `folder` (the
    session's files folder, `files.folder`, given when the session has a file that is not removed) the one tool is
    `Read` and the one directory is that folder; with `stream`, the output is the CLI's stream-json lines with their
    text deltas (`STREAM_FORMAT`). Nothing else differs, so a plain call with no file is the call it always was. With
    `home` (a thread of the chat home), the prompt is `chat-home.md` and `folder` is the thread's own files folder; the
    rest is the same argv. With `about` (a question chat), the prompt is `chat-about.md` and `folder` is the folder of
    the thread that it is about (`about_folder`), always given; the rest is the same argv. With `caps.chat_web`, the
    tools are also `WEB_TOOLS`, each approved, and WebFetch is denied the local hosts (`LOCAL_HOSTS`): after Read and
    its rule when there is a folder, and before its `--add-dir`. With `chat_web` false, the argv is the argv before the
    web, in each case. With `aemorph` (a chat of an aemorph), the prompt is `chat-aemorph.md`, `folder` is the
    aemorph's folder (`aemorph_folder`), always given, and the tools are `Read`, `Grep` and `Glob` (then the web tools)
    with the one rule that approves Read inside that folder: no rule approves Grep or Glob by itself."""
    web = WEB_TOOLS if caps.chat_web else ()
    denied = ("--disallowedTools", *LOCAL_HOSTS) if web else ()
    if folder is not None:
        readers = ("Read", "Grep", "Glob") if aemorph else ("Read",)
        tools = ("--tools", ",".join((*readers, *web)), "--allowedTools", f"Read(/{folder}/**)", *web, *denied,
                 "--add-dir", str(folder))
    else:
        tools = ("--tools", ",".join(web), "--allowedTools", *web, *denied) if web else ("--tools", "")
    return [
        "claude", "-p", "--setting-sources", "", *NO_MCP, *(STREAM_FORMAT if stream else ("--output-format", "json")),
        "--max-budget-usd", cap_usd(caps, spent, about),
        "--model", caps.chat_model, "--permission-mode", "dontAsk",
        *tools,
        "--system-prompt", system_prompt(root, root.chat_aemorph_prompt if aemorph else root.chat_about_prompt
                                         if about else root.chat_home_prompt if home else root.chat_prompt),
    ]


def _seat_object(result: object) -> dict | None:
    """The first JSON object of the receipt's `result`, read as `director.first_object` reads a thinker reply, each
    TeX command written with one backslash kept whole (`tex.repair`); None with none."""
    if not isinstance(result, str):
        return None
    try:
        found, _ = director.first_object(tex.repair(result))
    except RecursionError:  # brackets nested past the decoder's depth: no object of the seat's shape
        return None
    return found


def answer_of(result: object) -> tuple[str, str | None] | None:
    """(reply, think) from the receipt's `result`: its first JSON object (`_seat_object`), with `reply` a non-empty
    string and `think` absent, null or a string (an empty one reads as null). Other keys are ignored here (`title`:
    `title_of`). None for any other shape."""
    found = _seat_object(result)
    if found is None:
        return None
    reply, think = found.get("reply"), found.get("think")
    if not isinstance(reply, str) or not reply.strip() or not (think is None or isinstance(think, str)):
        return None
    return reply.strip(), (think.strip() or None) if think is not None else None


def title_of(result: object) -> str | None:
    """The seat's `title` in the receipt's `result` (the prompt asks for it on a thread's first reply): a string,
    each run of white space in it one space, of 1 to `TITLE_LIMIT` characters after that. None with no title, and for
    a title of another shape."""
    found = _seat_object(result)
    title = found.get("title") if found is not None else None
    if not isinstance(title, str):
        return None
    title = " ".join(title.split())
    return title if 0 < len(title) <= TITLE_LIMIT else None


def decode(res: RunResult, stream: bool = False) -> tuple[dict | None, tuple[str, str | None] | None, str]:
    """(receipt, answer, reason) from one run. The answer is set only when a usable receipt's `result` carries the
    seat's object; the reason is then `ok`, else why not: `timed_out`, `no_receipt`, `cap_hit`, `refused` (the receipt
    says it is an error) or `shape` (no result text, or no object of the seat's shape). A `stream` run's receipt is its
    final `result` line, read as the worker's is (`worker.final_event`)."""
    if res.timed_out:
        return None, None, "timed_out"
    if stream:
        receipt = worker.final_event(res.stdout)
    else:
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


# --- the stream: the reply as it is written ---


ESCAPES = {'"': '"', "\\": "\\", "/": "/", "b": "\b", "f": "\f", "n": "\n", "r": "\r", "t": "\t"}
HEX = frozenset("0123456789abcdefABCDEF")


def _stream_event(line: str) -> Any:
    """The `event` of one line of the CLI's stream that is `{"type": "stream_event", "event": ...}`; None for any other
    line."""
    try:
        found = json.loads(line)
    except (ValueError, RecursionError):
        return None
    return found.get("event") if isinstance(found, dict) and found.get("type") == "stream_event" else None


def text_delta(line: str) -> str | None:
    """The text that one line of the CLI's stream adds to the seat's text: the `text` of a text delta, `{"type":
    "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": "..."}}}`. None
    for every other line, so a stream of another shape gives no text at all."""
    event = _stream_event(line)
    delta = event.get("delta") if isinstance(event, dict) and event.get("type") == "content_block_delta" else None
    text = delta.get("text") if isinstance(delta, dict) and delta.get("type") == "text_delta" else None
    return text if isinstance(text, str) else None


def message_start(line: str) -> bool:
    """True for the line of the CLI's stream that starts a new message of the seat, `{"type": "stream_event", "event":
    {"type": "message_start", ...}}`: a seat with Read can write a message, call Read, and answer in a later message,
    and only the last message's text is the receipt's `result`."""
    event = _stream_event(line)
    return isinstance(event, dict) and event.get("type") == "message_start"


def tool_calls(line: str) -> list[dict[str, str]]:
    """The web calls that one line of the CLI's stream makes: for each `tool_use` block of `WEB_TOOLS` in the content
    of an `assistant` line, `{"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "WebSearch",
    "input": {"query": "..."}}]}}`, in order, `{"name": <name>, <its key>: <the input's value>}` (`WEB_KEYS`: `query`
    of a search, `url` of a page read), with no other key of the block or of its input. An input with no string at
    that key gives the name alone. Empty for every other line: a text or a thinking block, a Read call, a call of
    another name, and each line of another type, so a stream of another shape gives no call at all."""
    try:
        found = json.loads(line)
    except (ValueError, RecursionError):
        return []
    message = found.get("message") if isinstance(found, dict) and found.get("type") == "assistant" else None
    content = message.get("content") if isinstance(message, dict) else None
    calls = []
    for block in content if isinstance(content, list) else ():
        name = block.get("name") if isinstance(block, dict) and block.get("type") == "tool_use" else None
        if not isinstance(name, str) or name not in WEB_KEYS:
            continue
        given = block.get("input")
        value = given.get(WEB_KEYS[name]) if isinstance(given, dict) else None
        calls.append({"name": name, **({WEB_KEYS[name]: value} if isinstance(value, str) else {})})
    return calls


class ReplyReader:
    """The string value of the first `reply` key of the seat's object, read out of its text as the text grows: `feed`
    takes the next characters of the text and gives the reply's characters that became complete. The reply's raw text
    is repaired as the decode repairs it (`tex.Mend`): a TeX command, an escape or a run of backslashes that a cut of
    the text splits waits for the next characters. Then each JSON escape is decoded (`_Unescape`). It stops at the
    string's end. White space at the reply's start is never given, and white space at the end of what is decoded waits
    for a character that is not white space, so what it gives is a prefix of the stripped reply that `answer_of`
    reads. Once in a reply at most, the first sure TeX command changes the reading of a part already given: then
    `restated` is true after that `feed`, and what it gives is the reply from its start, in place of all that it gave
    before. Text before the first `{` is skipped; a `reply` whose value is not a string, or a first object that ends
    with none, gives nothing. The text it reads is only a view: the answer is the receipt's."""

    def __init__(self) -> None:
        self._depth = 0  # the bracket depth in the first object; 0 before it
        self._in_string = self._escaped = False  # in a string that is not the reply, and just after its backslash
        self._key: list[str] | None = None  # the raw characters of a key of the first object, while it is read
        self._key_next = False  # the next string at depth 1 is a key
        self._after: str | None = None  # after the key `reply`: "colon", then "value"
        self._reply = False  # in the reply's string
        self._slashes = 0  # the backslashes at the end of the reply's raw text so far
        self._mend = tex.Mend()
        self._text = _Unescape()
        self._given = ""  # all that `feed` gave since the start, or since it restated the reply
        self.restated = False
        self._done = False

    def feed(self, text: str) -> str:
        self.restated = False
        raw: list[str] = []
        closed = False
        for char in text:
            if self._done:
                break
            if not self._reply:
                self._seek(char)
            elif char == '"' and self._slashes % 2 == 0:  # the quote that ends the reply's string
                closed = self._done = True
            else:
                self._slashes = self._slashes + 1 if char == "\\" else 0
                raw.append(char)
        if not raw and not closed:
            return ""
        repaired, again = self._mend.push("".join(raw), closed)
        repaired += '"' if closed else ""  # the end of the string: a high surrogate with no pair is given alone
        if again:  # the first sure command reads a part already given otherwise: decode the reply again
            self._text = _Unescape()
            whole = self._text.feed(repaired)
            if whole.startswith(self._given):
                piece = whole[len(self._given):]
            else:
                self.restated, piece, self._given = True, whole, ""
        else:
            piece = self._text.feed(repaired)
        self._given += piece
        self._done = self._done or self._text.done
        return piece

    def _seek(self, char: str) -> None:
        """One character before the reply's string: the first object's keys at depth 1, and the colon and the quote
        after the key `reply`."""
        if self._depth == 0:
            if char == "{":
                self._depth, self._key_next = 1, True
            return
        if self._in_string:
            if self._escaped:
                self._escaped = False
            elif char == "\\":
                self._escaped = True
            elif char == '"':
                self._in_string = False
                if self._key is not None:
                    self._after = "colon" if _decoded(self._key) == "reply" else None
                    self._key = None
                return
            if self._key is not None:
                self._key.append(char)
            return
        if char.isspace():
            return
        if self._after == "colon":
            self._after = "value" if char == ":" else None
            return
        if self._after == "value":
            self._reply, self._done, self._after = char == '"', char != '"', None
            return
        if char == '"':
            self._in_string = True
            if self._depth == 1 and self._key_next:
                self._key, self._key_next = [], False
        elif char in "{[":
            self._depth += 1
        elif char in "}]":
            self._depth -= 1
            self._done = self._depth == 0  # the first object ended with no reply string
        elif char == "," and self._depth == 1:
            self._key_next = True


class _Unescape:
    """A JSON string's body decoded as its characters arrive (`feed`; never its closing quote): each JSON escape, a
    `\\uXXXX` pair of surrogates as one character (a half that waits for its pair is not given yet), white space at
    the start never given and white space at the end held until a character that is not white space comes. An escape
    that is not JSON ends it (`done`): the receipt says the rest."""

    def __init__(self) -> None:
        self._escape: str | None = None  # an escape: its characters after the backslash
        self._high: int | None = None  # a high surrogate that waits for its low half
        self._space = ""  # white space that waits for a character that is not white space
        self._begun = self.done = False

    def feed(self, text: str) -> str:
        out: list[str] = []
        for char in text:
            if self.done:
                break
            self._char(char, out)
        return "".join(out)

    def _char(self, char: str, out: list[str]) -> None:
        if self._escape is not None:
            self._escape += char
            if self._escape[0] != "u":
                mapped, self._escape = ESCAPES.get(self._escape), None
                if mapped is None:  # not JSON: the reply stops here, and the receipt says the rest
                    self.done = True
                    return
                self._flush_high(out)
                self._give(mapped, out)
            elif len(self._escape) == 5:
                digits, self._escape = self._escape[1:], None
                if not set(digits) <= HEX:
                    self.done = True
                    return
                self._code(int(digits, 16), out)
            return
        if char == "\\":
            self._escape = ""
            return
        self._flush_high(out)
        if char == '"':
            self.done = True
            return
        self._give(char, out)

    def _code(self, code: int, out: list[str]) -> None:
        """A `\\uXXXX` escape: a low surrogate after a high one is their one character; a high one waits."""
        if 0xDC00 <= code <= 0xDFFF and self._high is not None:
            high, self._high = self._high, None
            self._give(chr(0x10000 + ((high - 0xD800) << 10) + (code - 0xDC00)), out)
            return
        self._flush_high(out)
        if 0xD800 <= code <= 0xDBFF:
            self._high = code
            return
        self._give(chr(code), out)

    def _flush_high(self, out: list[str]) -> None:
        """A high surrogate that no low one follows: given alone, as the JSON decoder gives it."""
        if self._high is not None:
            high, self._high = self._high, None
            self._give(chr(high), out)

    def _give(self, char: str, out: list[str]) -> None:
        if char.isspace():
            if self._begun:
                self._space += char
            return
        out.append(self._space + char)
        self._space, self._begun = "", True


def _decoded(raw: list[str]) -> str | None:
    """A key's raw characters as the string they encode; None when they are not a JSON string's inside."""
    try:
        found = json.loads('"' + "".join(raw) + '"')
    except (ValueError, RecursionError):
        return None
    return found if isinstance(found, str) else None


# --- one call ---


class Flight:
    """One chat call, ready to go: its argv, its message and its clipped cap. It writes the operator's turn when the
    call opens (`open`) and the seat's turn exactly once after: the call's own (`settle`), or the failed turn with
    `interrupted` that an exception or the lobby's close writes while the call is out (`interrupt`). Both go into the
    transcript of its thread. `named` is the thread that the request named, or None: then the thread is `main`, and the
    answer has no `thread` key, as it had none before threads. `task_id` None is a thread of the chat home (`home`),
    which a request always names; its seat turn keeps `think` null. With `about` too, the thread is a question chat
    about that thread of the chat home, and `home` holds for it as well. With `aemorph`, the thread is a chat of that
    aemorph (with `about` too, a question chat about that chat of the aemorph), and `home` holds for it as well.
    `tools` is the web calls of a streamed call so far (`called`, `tool_calls`), in order: the seat's turn, a failed one
    included, keeps them as `tools` when there is one, and a turn with none has no such key."""

    def __init__(self, root: Root, task_id: str | None, text: str, call: list[str], stdin: str, caps: Caps,
                 files: Iterable[str] = (), stream: bool = False, named: str | None = None,
                 about: str | None = None, aemorph: str | None = None) -> None:
        if task_id is None and named is None:
            raise ValueError("a chat of the chat home needs its thread")
        self.root, self.task_id, self.text, self.argv, self.stdin = root, task_id, text, call, stdin
        self.cap, self.wall, self.max_usd = charged_cap(call), caps.chat_wall_seconds, thread_cap(caps, about)
        self.files, self.stream = list(files), stream  # the ids the question names; a streamed call
        self.thread, self.named, self.about = MAIN if named is None else named, named, about
        self.aemorph = aemorph
        self.home = task_id is None
        # How the lobby's output names the chat: the session, the thread of the chat home, the chat of an aemorph, or
        # the question chat.
        chat = f"the chat home thread {about}" if aemorph is None else f"the chat {about} of the aemorph {aemorph}"
        self.where = (f"the question chat {self.thread} about {chat}" if about is not None
                      else f"the chat {self.thread} of the aemorph {aemorph}" if aemorph is not None
                      else f"the chat home thread {self.thread}" if self.home else str(task_id))
        self.tools: list[dict[str, str]] = []
        self.turn: dict[str, Any] | None = None  # the seat's turn as `settle` wrote it
        self.line: int | None = None  # its 1-based line in the transcript; None when the file cannot be read back
        self._lock = threading.Lock()
        self._opened = self._settled = self._cut = False

    def open(self) -> Path:
        """Write the operator's turn and make the seat's empty folder; the folder, resolved. A flight that was cut
        before it opened (`interrupt`) writes nothing and is the `502` of an interrupted call: its seat is never
        called."""
        with self._lock:
            if self._cut:
                raise console.Refused(502, f"chat seat: {INTERRUPTED}")
            folder = self.root.chat_dir(self.task_id).resolve()
            folder.mkdir(parents=True, exist_ok=True)
            append(self.root, self.task_id, operator_turn(self.text, self.files), self.thread, self.about,
                   self.aemorph)
            self._opened = True
        return folder

    def called(self, tool: dict[str, str]) -> None:
        """One web call of the seat, added to `tools`."""
        with self._lock:
            self.tools.append(tool)

    def settle(self, turn: dict[str, Any]) -> bool:
        """Write the seat's turn, once, with `tools` when the seat made a web call: false when the call never opened
        or its seat turn is already written. The turn as written is `turn`, and its line in the transcript `line` (the
        keeper's message names it, `graph/keeper.py`)."""
        with self._lock:
            if not self._opened or self._settled:
                return False
            written = {**turn, "tools": list(self.tools)} if self.tools else turn
            append(self.root, self.task_id, written, self.thread, self.about, self.aemorph)
            self._settled, self.turn = True, written
            try:
                self.line = self.root.thread_file(self.task_id, self.thread, self.about,
                                                  self.aemorph).read_bytes().count(b"\n")
            except OSError:
                self.line = None
            return True

    def spent(self) -> float:
        """What the thread has spent: the sum of its transcript, read again."""
        return total(read(self.root, self.task_id, self.thread, self.about, self.aemorph))

    def label(self) -> dict[str, str]:
        """`{"thread": <id>}` when the request named a thread, else nothing: the key that an answer adds."""
        return {} if self.named is None else {"thread": self.named}

    def interrupt(self) -> bool:
        """The failed seat turn of a call cut while it was out: `interrupted`, charged the clipped cap. A flight that
        has not opened yet has spent nothing: it is marked cut, so `open` refuses it and no call starts (false)."""
        with self._lock:
            if not self._opened:
                self._cut = True
                return False
        return self.settle(failed_turn(INTERRUPTED, self.cap))


def prepare(root: Root, task: Task | None, caps: Caps, text: str, files: Iterable[str] = (),
            stream: bool = False, thread: str | None = None, about: str | None = None,
            aemorph: str | None = None) -> Flight:
    """The call for the operator's `text` in `thread` (None: the request named none, and the thread is `main`), nothing
    written yet: the thread's transcript read, the thread's budget checked (under the call floor of what `chat_max_usd`
    has left, the `409` that names the thread's spend), then the message, whose `turns` are the thread's own, and the
    argv: the files folder is granted exactly when the message lists a file (`files.seat_view`, read once). `files` is
    the ids that the question names, already checked against the session's index; `stream` asks for the CLI's lines. A
    profile that does not load, or a prompt that cannot be read, is a `500`. With `task` None, the thread is one of
    the chat home and must be named: the message is `home_message`, with the thread's own files (`files.home_view`),
    and the argv is the home's, granted the thread's own files folder exactly when the message lists a file. With
    `about` too (never with a session), the thread is a question chat about that thread of the chat home: its
    transcript is read once, the message is `about_message`, with that thread's files, and the argv is the question
    chat's, always granted the folder of that thread (`about_folder`). With `aemorph` (never with a session), the thread
    is a chat of that aemorph: the store is the chat's own, the message is `aemorph_message`, with the aemorph's name
    and its two texts as its files hold them (`graph/aemorph.py`; an aemorph that is gone is the `404`, and a text that
    cannot be read the `500` of `aemorph.read_text`), `chats` (`aemorph_chats`, read before this chat's turn is
    written) and `documents` (the aemorph's documents, `files.home_view` with no thread), and the argv is the
    aemorph's, always granted its folder (`aemorph_folder`), which holds the documents too. With `about` and `aemorph`,
    the thread is a question chat about that chat of the aemorph, by the rules of `about`. A voice part that cannot be
    read (`system_prompt`) is the `500` of a prompt, `chat prompt: <why>`, in each case."""
    if task is None and thread is None:
        raise ValueError("a chat of the chat home needs its thread")
    if task is not None and about is not None:
        raise ValueError("a question chat is about a thread of the chat home, never of a session")
    if task is not None and aemorph is not None:
        raise ValueError("a chat of an aemorph belongs to no session")
    task_id = None if task is None else task.id
    turns = read(root, task_id, MAIN if thread is None else thread, about, aemorph)
    spent = total(turns)
    most = thread_cap(caps, about)
    if most - spent < CALL_FLOOR_USD:
        raise console.Refused(409, f"chat budget spent: ${spent:.2f} of ${most:.2f}")
    if about is not None:
        chat_turns, shown = read(root, None, about, aemorph=aemorph), store.home_view(root, about, aemorph)
    else:
        shown = store.home_view(root, thread, aemorph) if task is None else store.seat_view(root, task)
    if aemorph is not None and about is None:
        held = aemorphs.read_meta(root, aemorph)
        if held is None:
            raise console.Refused(404, f"no aemorph {aemorph}")
        instructions = aemorphs.read_text(root.aemorph_instructions_file(aemorph))
        memory_text = aemorphs.read_text(root.aemorph_memory_file(aemorph))
        listed = aemorph_chats(root, aemorph, thread)
        shared = store.home_view(root, None, aemorph)  # the aemorph's documents, the same for each of its chats
    try:
        if about is not None:
            built = about_message(root, about, chat_turns, turns, text, shown, aemorph)
        elif aemorph is not None:
            built = aemorph_message(root, held["name"], instructions, memory_text, listed, shared, turns, text,
                                    shown, files)
        else:
            built = (home_message(root, turns, text, shown, files) if task is None
                     else message(task, root, turns, text, shown, files))
        stdin = json.dumps(built, indent=2)
    except (OSError, ValueError) as exc:
        raise console.Refused(500, f"operator profile: {exc}") from None
    try:
        if about is not None:
            call = argv(caps, root, spent, about_folder(root, about, aemorph), stream, about=True)
        elif aemorph is not None:
            call = argv(caps, root, spent, aemorph_folder(root, aemorph), stream, aemorph=True)
        else:
            call = argv(caps, root, spent, store.folder(root, task_id, thread) if shown else None, stream,
                        home=task is None)
    except (OSError, ValueError) as exc:
        raise console.Refused(500, f"chat prompt: {exc}") from None
    return Flight(root, task_id, text, call, stdin, caps, files, stream, thread, about, aemorph)


@dataclass
class Ended:
    """How one call ended, once its seat turn is written: the answer (reply, think) and what it spent, or no answer,
    with the status and the error that the plain call refuses with (`502 "chat seat: <reason>"`, or the `500` of a
    transcript that could not be written). `title` is the seat's title of an answer that gave one (`title_of`)."""

    found: tuple[str, str | None] | None
    cost: float
    status: int = 200
    error: str = ""
    title: str | None = None


Keep = Callable[[str], None]  # the lobby's store of the seat's title for the flight's thread; it must not raise


def _open(flight: Flight) -> Path:
    try:
        return flight.open()
    except OSError as exc:
        raise console.Refused(500, f"chat transcript: {exc}") from None


def _run(flight: Flight, folder: Path, runner: Runner, echo: Echo, on_line: LineSink | None = None,
         keep: Keep | None = None) -> Ended:
    """The runner invoked (through `launch` with `on_line`, for a streamed call), then the seat's turn, then the
    seat's title of an answer that gave one, handed to `keep` once that turn is written. In a thread of the chat home,
    the answer's `think` is null, in the turn and in the answer, whatever the reply carries. An exception from the
    runner is the failed turn with `interrupted` at the clipped cap; any other interruption (SIGINT, SIGTERM) writes
    that turn and propagates."""
    interrupted = Ended(None, flight.cap, 502, f"chat seat: {INTERRUPTED}")
    try:
        if on_line is None:
            res = runner(flight.argv, flight.stdin, folder, flight.wall)
        else:
            res = launch(runner, flight.argv, flight.stdin, folder, flight.wall, on_line)
    except Exception as exc:  # noqa: BLE001 - a runner that raises is the failed turn at the clipped cap
        echo(f"lobby: the chat seat's call on {flight.where} raised {type(exc).__name__}: {exc}")
        try:
            flight.interrupt()
        except OSError as failed:
            return Ended(None, flight.cap, 500, f"chat transcript: {failed}")
        return interrupted
    except BaseException:
        try:
            flight.interrupt()
        except OSError as failed:  # the signal propagates as itself; the turn that could not be written is told
            echo(f"lobby: the chat on {flight.where} was cut, and its seat turn could not be written: {failed}")
        raise
    receipt, found, reason = decode(res, flight.stream)
    if found is not None and flight.home:  # a thread of the chat home never proposes a thought
        found = (found[0], None)
    cost = flight.cap if receipt is None else budget.cost_of(receipt)
    try:
        written = flight.settle(failed_turn(reason, cost) if found is None else seat_turn(*found, cost))
    except OSError as exc:
        return Ended(None, cost, 500, f"chat transcript: {exc}")
    if not written:  # the lobby's close wrote the interrupted turn while the call was out
        return interrupted
    if found is None:
        return Ended(None, cost, 502, f"chat seat: {reason}")
    title = title_of(receipt.get("result"))
    if title is not None and keep is not None:
        keep(title)
    return Ended(found, cost, title=title)


def _body(flight: Flight, ended: Ended) -> dict[str, Any]:
    """The answer of a call that answered, with `chat_usd` the thread's sum after it. When the request named a thread,
    `thread`, and `title` when the seat gave one: a request that names no thread gets the answer of before threads.
    `tools` when the seat made a web call (only a streamed call records one)."""
    titled = {"title": ended.title} if ended.title is not None and flight.named is not None else {}
    return {"reply": ended.found[0], "think": ended.found[1], "cost_usd": ended.cost,
            "chat_usd": flight.spent(), "chat_max_usd": flight.max_usd, **flight.label(), **titled,
            **({"tools": list(flight.tools)} if flight.tools else {})}


def call(flight: Flight, runner: Runner, echo: Echo = _silent, keep: Keep | None = None) -> dict[str, Any]:
    """Make the one call: the operator's turn is written first, then the runner is invoked, then the seat's turn, then
    `keep` gets the seat's title when it gave one. The answer `POST /chat` gives, with `chat_usd` the thread's sum
    after the call; a call with no answer is the `502` that names its reason, its spend written in its failed turn. An
    exception from the runner is the failed turn with `interrupted` and its `502`; any other interruption (SIGINT,
    SIGTERM) writes that turn and propagates."""
    ended = _run(flight, _open(flight), runner, echo, keep=keep)
    if ended.found is None:
        raise console.Refused(ended.status, ended.error)
    return _body(flight, ended)


def streamed(flight: Flight, runner: Runner, head: Callable[[], None], send: Send, echo: Echo = _silent,
             keep: Keep | None = None) -> None:
    """Make the one call as a stream: the operator's turn is written first (a refusal there is the plain call's, and
    nothing is sent), then `head` starts the answer, then the runner is invoked through `launch`, each text delta of
    its lines read by a `ReplyReader` and each piece of the reply that becomes complete sent as `{"delta": "..."}`.
    Each `message_start` line starts a new reader; when deltas were sent since the start or the last restart, it sends
    `{"restart": true}` first, so a client drops the text so far. A reader that restates the reply (`restated`: a late
    sure TeX command changed a part sent) sends that line too, then the repaired reply so far. So the deltas after the
    last restart are a prefix of the last message's repaired reply, and all of it when the streamed text is the
    receipt's `result`. Each web call of a line (`tool_calls`) is sent at once as `{"tool": {"name", "query" or
    "url"}}` and kept on the flight (`Flight.called`), so the seat's turn holds them as `tools`. A message that calls
    a tool is not the answer: when deltas were sent since the start or the last restart, the restart line goes out
    before the first `tool` line of that message, and the next message then starts with none. The last line sent is
    `{"done": <the plain call's answer>}` (with `tools` when there is one; the seat's title handed to `keep` before
    it, as in `call`) or `{"failed": {"error", "cost_usd", "chat_usd", "chat_max_usd"}}`, with the plain call's
    error. `head` and `send` must not raise: the transcript and the spend are written as for a plain call, whatever
    becomes of the client."""
    folder = _open(flight)
    head()
    reader, shown = ReplyReader(), False  # `shown`: a delta was sent since the start or the last restart

    def on_line(line: str) -> None:
        nonlocal reader, shown
        tools = tool_calls(line)
        if tools and shown:  # the text so far is not the answer: the client drops it before it shows the call
            send({"restart": True})
            reader, shown = ReplyReader(), False
        for tool in tools:
            flight.called(tool)
            send({"tool": tool})
        if message_start(line):
            if shown:
                send({"restart": True})
            reader, shown = ReplyReader(), False
            return
        text = text_delta(line)
        if not text:
            return
        piece = reader.feed(text)
        if reader.restated and shown:  # the repaired reply replaces the deltas sent: the client drops them
            send({"restart": True})
            shown = False
        if piece:
            send({"delta": piece})
            shown = True

    ended = _run(flight, folder, runner, echo, on_line, keep)
    try:
        last = {"done": _body(flight, ended)} if ended.found is not None else {"failed": {
            "error": ended.error, "cost_usd": ended.cost, "chat_usd": flight.spent(), "chat_max_usd": flight.max_usd,
            **flight.label()}}
    except console.Refused as refused:  # the transcript cannot be read back: the plain call's `500`, as a last line
        last = {"failed": {"error": str(refused), "cost_usd": ended.cost, "chat_usd": None,
                           "chat_max_usd": flight.max_usd, **flight.label()}}
    send(last)
