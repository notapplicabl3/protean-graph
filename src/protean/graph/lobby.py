"""The lobby: a standing console for the brain root (`protean lobby`), so a client lists the sessions, reads one offline,
reads its documents, starts or wakes one, and chats with one, with no brain running.

One process that calls two seats, the chat seat and the keeper: 127.0.0.1 only, an ephemeral port, a per-process token
in `state/lobby.json` (mode 0600, written whole by rename, removed at exit while the token is still its own). The wire
and the server are the console's (`graph/console.py`: HTTP/1.0, one request per connection, the bearer token, JSON
errors; its `_Server` and `_Handler` call `Lobby.handle` as they call `Console.handle`). `GET /sessions`,
`GET /session`, `GET /file`, `GET /history` (one bounded page of a session's log or transcript, `graph/history.py`),
`GET /memory` (a project's
lines of the brain's long-term memory, `graph/memory.py`) and `GET /projects` (the operator profile's project registry,
each project with how many sessions it has) read state; `POST /start` and
`POST /resume` spawn one detached `protean think` or `protean resume` of this interpreter, refused while any session's
brain is live, and answer once that brain's console is up or the wait runs out. `POST /land` pushes a session's
accepted work (`task/<session>` in its clone) into the registered project's repository as the branch
`protean/<session>`: never `main`, never a merge, never forced. The
operator typing the thought and pressing send is the go; the lobby itself spends nothing but the chat and the keeper.
`POST /session/meta` sets a session's title, pin and archive mark in `state/<task>/meta.json` (`read_meta`; `/sessions`
carries the three), under a meta lock of its own, never `task.json`.

Three modules beside this one each hold one route family, as a class that `Lobby` inherits. `graph/lobby_files.py` holds
the `/files` routes. `graph/lobby_chat.py` holds the `/chat` routes and the meta of a thread. `graph/lobby_aemorph.py`
holds the aemorph routes and the keeper. `graph/lobby_requests.py` holds the checks of a request that two or more of
these modules use.

The wire is `docs/console-api.md` § The lobby, § Chat, § Aemorphs and § Files.
"""

from __future__ import annotations

import hmac
import json
import os
import secrets
import subprocess
import sys
import threading
import time
from collections.abc import Callable
from datetime import UTC, datetime
from http.server import BaseHTTPRequestHandler
from pathlib import Path
from typing import Any
from urllib.parse import unquote, urlsplit

from protean import beat, state
from protean.graph import aemorph as aemorphs
from protean.graph import chat, console, files, history, memory, worker
from protean.graph import keeper as keepers
from protean.graph.budget import Caps, load_caps
from protean.graph.lobby_aemorph import LobbyAemorph
from protean.graph.lobby_chat import LobbyChat, _Lines  # noqa: F401 - a test reads `lobby._Lines`
from protean.graph.lobby_files import LobbyFiles
from protean.graph.lobby_requests import (
    BODY_SECONDS,
    HOME,  # noqa: F401 - a test reads `lobby.HOME`
    STAGING,
    TITLE_LIMIT,
    _meta_change,
    _query_one,
    _query_task,
    _store_key,  # noqa: F401 - the tests read `lobby._store_key`
    _valid_aemorph,  # noqa: F401 - a test reads `lobby._valid_aemorph`
)
from protean.operator import load_operator
from protean.runner import Runner, real_runner
from protean.state import AUTO, MODES, Root, Task

WAIT_SECONDS = 15.0  # how long a spawn waits for the new brain's console
WAIT_POLL_SECONDS = 0.2
LOG_TAIL = 600  # characters of a failed spawn's log in its 500
THOUGHT_LIMIT = console.TEXT_LIMIT
GETS = ("/sessions", "/session", "/file", "/history", "/memory", "/projects", "/chat", "/files", "/files/content",
        "/chat/threads", "/aemorphs", "/aemorph", "/aemorph/log")
POSTS = ("/start", "/resume", "/land", "/chat", "/files", "/files/remove",  # `/chat`, `/files` and `/aemorphs` take
         "/session/meta", "/chat/thread/meta", "/aemorphs", "/aemorph/meta",  # both methods
         "/aemorph/text", "/aemorph/restore", "/aemorph/steer")
# What the lobby serves beyond its frozen routes, in `/sessions` (record redesign).
CAPABILITIES = ("history", "memory", "projects", "land", "chat", "files", "meta", "chat_stream", "chat_threads",
                "chat_home", "chat_about", "aemorphs", "aemorph_keeper", "aemorph_from", "aemorph_steer",
                "aemorph_documents")
CHAT_WEB = "chat_web"  # listed after `CAPABILITIES` only when the caps turn the chat seat's web on (`Caps.chat_web`)
REFUSAL_LIMIT = 500  # characters of git's words in the 409 of a push that git refused
# What a `task.json` that does not load raises (`state.from_json`): a skipped session, never a failed request.
UNLOADABLE = (OSError, ValueError, TypeError, KeyError, AttributeError)
Spawn = Callable[..., Any]  # `subprocess.Popen`'s shape: the argv, then its keyword arguments; returns a child
Echo = Callable[[str], None]


def _silent(_: str) -> None:
    pass


def _one_component(value: object) -> bool:
    """A session id names exactly one directory under `state/`: no `/`, never `.` or `..`."""
    return isinstance(value, str) and value not in ("", ".", "..") and "/" not in value and "\x00" not in value


def _passable(value: str) -> bool:
    """`value` can be one argument of a child process: no NUL, and UTF-8 encodable (no lone surrogate). `Popen`
    raises ValueError on either (audit 2026-10-23, B5)."""
    if "\x00" in value:
        return False
    try:
        value.encode("utf-8")
    except UnicodeEncodeError:
        return False
    return True


def _alive(pid: int) -> bool:
    """The process exists: signal 0 reaches it, or it exists under another user (PermissionError)."""
    try:
        os.kill(pid, 0)
    except PermissionError:
        return True
    except (OSError, OverflowError):
        return False
    return True


class Lobby(LobbyFiles, LobbyChat, LobbyAemorph):
    """The serving side of the lobby. `spawn` starts a brain (default `subprocess.Popen`; the battery injects one that
    records its argv); `wait_seconds` and `poll_seconds` bound the wait for that brain's console. `runner` makes the
    chat seat's call (default `real_runner`; `protean lobby --dry` and the battery inject a scripted one), and `keeper`
    the keeper's (default: `runner`, so one runner serves both seats; the battery may inject its own)."""

    def __init__(self, root: Root, spawn: Spawn = subprocess.Popen, echo: Echo = _silent,
                 runner: Runner = real_runner, keeper: Runner | None = None) -> None:
        self.root, self.spawn, self.echo, self.runner = root, spawn, echo, runner
        self.keeper = runner if keeper is None else keeper
        self.token = secrets.token_urlsafe(32)
        self.server: console._Server | None = None
        self.wait_seconds, self.poll_seconds = WAIT_SECONDS, WAIT_POLL_SECONDS
        self.children: list[Any] = []  # spawned brains not yet reaped
        # One start, resume or land at a time: the live check and the spawn are one step, and a land holds it too, so
        # a resume sent during a land waits for it (never a brain that dies on the session's lock), and a second land
        # press waits, then reads the first's record (already landed).
        self._spawning = threading.Lock()
        # `children` is appended by a start and pruned by every request: its own lock, never `_spawning`, which a start
        # holds for its whole wait (a list polled during a launch would block behind it) (audit 2026-10-23, B6).
        self._children = threading.Lock()
        # The skips `/sessions` has echoed, by (session, message): each told once, forgotten when it lists again (H1).
        self._told: set[tuple[str, str]] = set()
        # Handler threads share `_told`: its check-and-add and its forget hold this (audit 2026-10-23, I2).
        self._told_lock = threading.Lock()
        # The chats in flight, by session and then by thread (None while one is prepared): one for each thread, so two
        # threads of one session run side by side. A session leaves the table when its last chat ends. The key None
        # holds the threads of the chat home, and the key `(ABOUT, <thread>)` the question chats about that thread of
        # the chat home; `(AEMORPH, <aemorph>)` holds the chats of an aemorph, and `(ABOUT, <chat>, <aemorph>)` the
        # question chats about that chat of the aemorph (`_slot`). Their own lock, never `_spawning` or the session's
        # lock (`beat._task_lock`): a chat never writes the record.
        self._flights: dict[str | None | tuple[str, ...], dict[str, chat.Flight | None]] = {}
        self._chatting = threading.Lock()
        self._closing = False  # set by `close` under `_chatting`: no chat call starts after it
        # One upload or removal of the operator's files at a time for each session, one for the staged files, and one
        # for each thread of the chat home or chat of an aemorph: a lock for each (a second waits), never `_spawning`
        # or the session's lock (`beat._task_lock`).
        self._filing: dict[str | tuple[str, ...], threading.Lock] = {}
        self._filing_lock = threading.Lock()
        # One meta write at a time (its read, its change and its rename are one step, so no key is lost), under a lock
        # of its own: never `_spawning` or the session's lock (`beat._task_lock`), since it never writes the record.
        self._meta_writing = threading.Lock()
        # One thread meta write at a time, by the same rule, under a lock of its own: not the session meta's lock.
        self._thread_meta_writing = threading.Lock()
        # One lock for each aemorph (`_aemorph_lock`): one keeper call, edit or put-back of its texts at a time, and a
        # start from a chat holds it for the move. Never `_spawning`, a session's lock, a meta lock or the chat lock.
        self._aemorphing: dict[str, threading.Lock] = {}
        self._aemorphing_lock = threading.Lock()
        # One meta lock for each aemorph (`_aemorph_meta_lock`): its meta write's read, change and rename are one step
        # under it. Not the aemorph's lock, so a meta write never waits for a keeper.
        self._aemorph_metas: dict[str, threading.Lock] = {}
        # The threads of the chat home that a start of an aemorph moves now (`_hold_move`): no question chat about one
        # starts. Under `_chatting`.
        self._moving: set[str] = set()
        # The keeper's calls (`_keeper_start`): for each aemorph, how many run or wait (its `state` is `updating` while
        # one does), the calls out now (the close cuts each), and the close's mark, after which no keeper starts. Under
        # one condition of their own (`wait_keepers` waits on it), which a keeper takes while it holds its aemorph's
        # lock and never the other way round; never `_spawning`, a session's lock or the chat lock.
        self._keepers: dict[str, int] = {}
        self._kept: set[keepers.Keeping] = set()
        self._keepers_closed = False
        self._keeping = threading.Condition()

    @property
    def address(self) -> tuple[str, int]:
        host, port = self.server.server_address[:2]
        return host, port

    def start(self) -> None:
        """Serve. First, each staged folder older than 24 hours goes (`files.sweep`), and so does each folder of the
        chat home that holds no turn and has had no change for 24 hours, and each link there (`chat.sweep_home`)."""
        gone = files.sweep(self.root)
        if gone:
            self.echo(f"lobby: removed {len(gone)} staged file(s) older than 24 hours: {', '.join(gone)}")
        drafts = chat.sweep_home(self.root)
        if drafts:
            self.echo(f"lobby: removed {len(drafts)} folder(s) or link(s) of the chat home with no turn: "
                      f"{', '.join(drafts)}")
        self.server = console._Server((console.HOST, 0), console._Handler)
        self.server.console = self  # the handler's duck type: `handle(req, method)`
        threading.Thread(target=self.server.serve_forever, kwargs={"poll_interval": console.POLL_SECONDS},
                         name="protean-lobby", daemon=True).start()
        host, port = self.address
        console._write_private(self.root.lobby_file, {"host": host, "port": port, "token": self.token,
                                                      "pid": os.getpid()})

    def close(self) -> None:
        """Stop serving, write the failed seat turn (`interrupted`, the clipped cap) of each chat still in flight, then
        the entry (`interrupted`, the clipped cap) of each keeper call still out; a keeper that waits, or whose call has
        not started (`keeper.Keeping.open`), is dropped, with no entry and no spend. Then remove `state/lobby.json` if
        it still carries this lobby's token."""
        if self.server is not None:
            self.server.shutdown()
            self.server.server_close()
        with self._chatting:
            self._closing = True  # a chat still in its preparation refuses itself; one not opened yet is cut below
            flights = [flight for threads in self._flights.values() for flight in threads.values()
                       if flight is not None]
        for flight in flights:
            try:
                flight.interrupt()
            except OSError as exc:
                self.echo(f"lobby: the chat on {flight.where} was cut, and its seat turn could not be written: {exc}")
        with self._keeping:
            self._keepers_closed = True  # a keeper that waits is dropped; none starts after this
            out = list(self._kept)
        for keeping in out:
            try:
                keeping.interrupt()
            except OSError as exc:
                self.echo(f"lobby: the keeper of the aemorph {keeping.aemorph} was cut, and its entry could not be "
                          f"written: {exc}")
        try:
            if json.loads(self.root.lobby_file.read_text(encoding="utf-8")).get("token") == self.token:
                self.root.lobby_file.unlink()
        except (OSError, ValueError, AttributeError):
            pass

    # --- the wire ---

    def handle(self, req: BaseHTTPRequestHandler, method: str) -> None:
        path, query = req.path.split("?", 1)[0], urlsplit(req.path).query
        upload = method == "POST" and path == "/files"  # the one body that is not JSON: `upload` reads it, never here
        raw = None if upload else console._raw_body(req)
        header = req.headers.get("Authorization") or ""
        if not (header.startswith("Bearer ") and hmac.compare_digest(header[7:].encode(), self.token.encode())):
            if upload:
                _drain(req)
            return console._reply(req, 401, {"ok": False, "error": "unauthorized"})
        if path not in GETS + POSTS:
            return console._reply(req, 404, {"ok": False, "error": f"no endpoint {path}"})
        if not (method == "GET" and path in GETS or method == "POST" and path in POSTS):
            wants = " or ".join(verb for verb, paths in (("GET", GETS), ("POST", POSTS)) if path in paths)
            return console._reply(req, 405, {"ok": False, "error": f"{path} takes {wants}"})
        self._reap()
        after: list[Callable[[], None]] = []  # what starts once the answer has left: the keeper of a plain chat
        try:
            if upload:
                status, payload = self.upload(req, query)
                return console._reply(req, status, payload)
            if path == "/file":
                return console.serve_file(req, self._task(_query_task(path, query)), query)
            if path == "/files/content":
                return self.serve_content(req, query)
            if path == "/files":
                status, payload = 200, self.files_page(query)
            elif path == "/files/remove":
                status, payload = self.remove_file(console._parse(raw))
            elif path == "/session/meta":
                status, payload = self.write_meta(console._parse(raw))
            elif path == "/chat/thread/meta":
                status, payload = self.write_thread_meta(console._parse(raw))
            elif path == "/chat/threads":
                status, payload = 200, self.thread_list(query)
            elif path == "/aemorphs" and method == "GET":
                status, payload = 200, self.aemorph_list()
            elif path == "/aemorphs":
                status, payload = self.make_aemorph(console._parse(raw))
            elif path == "/aemorph":
                status, payload = 200, self.aemorph_page(query)
            elif path == "/aemorph/meta":
                status, payload = self.write_aemorph_meta(console._parse(raw))
            elif path == "/aemorph/log":
                status, payload = 200, self.aemorph_log(query)
            elif path == "/aemorph/text":
                status, payload = self.write_aemorph_text(console._parse(raw))
            elif path == "/aemorph/restore":
                status, payload = self.restore_aemorph_text(console._parse(raw))
            elif path == "/aemorph/steer":
                status, payload = self.steer_aemorph(console._parse(raw))
            elif path == "/chat" and method == "GET":
                status, payload = 200, self.chat_page(query)
            elif path == "/chat":
                answered = self.chat_turn(console._parse(raw), req, after)
                if answered is None:  # streamed: the answer is written
                    return
                status, payload = answered
            elif path == "/history":
                status, payload = self.history_page(query)
            elif path == "/sessions":
                status, payload = 200, self.sessions()
            elif path == "/session":
                status, payload = 200, self.session(_query_task(path, query))
            elif path == "/memory":
                status, payload = 200, self.memory_lines(query)
            elif path == "/projects":
                status, payload = 200, self.projects()
            elif path == "/start":
                status, payload = self.start_session(console._parse(raw))
            elif path == "/land":
                status, payload = self.land_session(console._parse(raw))
            else:
                status, payload = self.resume_session(console._parse(raw))
        except (console.Refused, history.Refused, files.Refused) as refused:
            status, payload = refused.status, {"ok": False, "error": str(refused)}
            if upload and refused.status != 413:  # a 413 never reads one byte of the body
                _drain(req)
        try:
            console._reply(req, status, payload)
        finally:
            for start in after:
                start()

    # --- reading state ---

    def _ids(self) -> list[str]:
        """Every directory under `state/`, by name."""
        try:
            return sorted(p.name for p in (self.root.path / "state").iterdir() if p.is_dir())
        except FileNotFoundError:
            return []

    def _current(self) -> str | None:
        """The session `state/current` names, or None."""
        try:
            return self.root.current_file.read_text(encoding="utf-8").strip() or None
        except OSError:
            return None

    def live(self, task_id: str) -> tuple[bool, int | None]:
        """Whether a brain serves the session now, and the pid its console file names: live exactly when
        `state/<task>/console.json` exists, its pid is alive, and the session's lock is held (`beat.live_holder`: a
        brain holds it for its whole drive, console included, and the kernel drops it with the process, so a reused
        pid never keeps a dead session live — audit 2026-10-23, B2); the pid is None when there is no such file (or it
        names none). The lock is probed only behind a live pid; when no brain holds it (a stale session whose pid was
        reused) the probe itself takes it for an instant and lets it go. A lock the probe cannot open (a directory, a
        permission error) is neither live nor not live, since reading it as not live could let a second brain start:
        `/sessions` skips that session (brief 8, F2), and `/session` on that session, and `/start` / `/resume` while any
        session's lock is unprobeable, answer `500` (brief 7, item 5)."""
        try:
            info = json.loads(self.root.console_file(task_id).read_text(encoding="utf-8"))
        except (OSError, ValueError):
            return False, None
        pid = info.get("pid") if isinstance(info, dict) else None
        if isinstance(pid, bool) or not isinstance(pid, int) or pid <= 0:
            return False, None
        if not _alive(pid):
            return False, pid
        try:
            holder = beat.live_holder(self.root, task_id)
        except OSError as exc:
            raise console.Refused(500, f"session {task_id}: its lock cannot be probed: {exc}") from None
        return holder is not None, pid

    def _any_live(self) -> str | None:
        return next((task_id for task_id in self._ids() if self.live(task_id)[0]), None)

    def summary(self, task: Task) -> dict[str, Any]:
        """One session in the list: the record's own facts, enough for a client to label the row without fetching
        the record — the latest move's kind (a pick wait after `ideas`, a thought wait after `rest`), how many ideas
        it offered, and the model call in flight (`doing`, as the snapshot carries it) — and the session's title, pin
        and archive mark (`read_meta`)."""
        live, pid = self.live(task.id)
        last = task.moves[-1] if task.moves else None
        return {"task": task.id, "thought": task.thought, "project": task.project, "workspace": task.workspace,
                "created": task.created, "tick": task.tick, "cost_usd": task.cost_usd, "terminal": task.terminal,
                "stop_reason": task.stop_reason, "paused": task.paused, "mode": task.mode,
                "awaiting_thought": task.awaiting_thought, "open_questions": len(state.open_questions(task)),
                "held": console.held_label(task.held) if task.held is not None else None,
                "held_approved": task.held.approved if task.held is not None else None, "moves": len(task.moves),
                "last_move": last.kind if last is not None else None,
                "last_ideas": len(last.ideas) if last is not None and last.kind == "ideas" else 0,
                "doing": console.doing(task),
                "standing": task.standing, **read_meta(self.root, task.id), "live": live, "pid": pid}

    def sessions(self) -> dict[str, Any]:
        """`GET /sessions`: every `state/<task>/task.json` that loads, newest `created` first (tie: id descending); one
        that does not load is skipped and echoed, and so is one whose lock cannot be probed (brief 8, F2: one broken
        session never blanks the list; `/session` on that session, and `/start` / `/resume` while any session's lock is
        unprobeable, still answer 500). `capabilities` is `CAPABILITIES`, then `chat_web` when the config, read again,
        turns the chat seat's web on; a config that does not load lists no `chat_web`, and the list still answers."""
        found = []
        for task_id in self._ids():
            if not self.root.task_file(task_id).is_file():
                continue
            try:
                task = state.load(self.root, task_id)
            except UNLOADABLE as exc:
                self._skip(task_id, f"its task.json does not load ({exc})")
                continue
            try:
                found.append(self.summary(task))
            except console.Refused as refused:
                self._skip(task_id, str(refused))
                continue
            self._forget(task_id)
        found.sort(key=lambda s: (str(s["created"] or ""), str(s["task"])), reverse=True)
        try:
            web = load_caps(self.root).chat_web
        except (OSError, ValueError):
            web = False
        return {"current": self._current(), "sessions": found,
                "capabilities": [*CAPABILITIES, *((CHAT_WEB,) if web else ())]}

    def _forget(self, task_id: str) -> None:
        """A session listed: its echoed skips are forgotten, so a later break is told again (H1)."""
        with self._told_lock:
            self._told = {told for told in self._told if told[0] != task_id}

    def _skip(self, task_id: str, why: str) -> None:
        """Echo a session `/sessions` skipped, once per (session, message) until it lists again (audit 2026-10-23, H1:
        a broken lock polled every 2 s per window would bury the lobby's stdout)."""
        with self._told_lock:
            if (task_id, why) in self._told:
                return
            self._told.add((task_id, why))
        self.echo(f"lobby: skipped {task_id}: {why}")

    def _task(self, task_id: str) -> Task:
        """The session `task_id` names, or a 404: not one path component, no `task.json`, or one that does not load."""
        if not _one_component(task_id) or not self.root.task_file(task_id).is_file():
            raise console.Refused(404, f"no session {task_id}")
        try:
            return state.load(self.root, task_id)
        except UNLOADABLE as exc:
            raise console.Refused(404, f"session {task_id} does not load: {exc}") from None

    def session(self, task_id: str) -> dict[str, Any]:
        """`GET /session?task=<id>`: the session's snapshot as the console builds it, `live` as `live` says, the caps
        reloaded for this request, with the log and transcript offsets."""
        task = self._task(task_id)
        try:
            caps = load_caps(self.root)
        except (OSError, ValueError) as exc:
            raise console.Refused(500, f"config: {exc}") from None
        live, _ = self.live(task.id)
        return {**console.snapshot(task, caps, live, connectors=console.shells(self.root)),
                "log_bytes": history.complete_size(self.root.log_file(task.id)),
                "transcript_bytes": history.complete_size(self.root.transcript_file(task.id))}

    def history_page(self, query: str) -> tuple[int, dict[str, Any]]:
        """`GET /history?task=<id>&source=…`: one page of the session's log or transcript, as the console's `/history`
        reads it (`graph/history.py`), for any session whose record loads, live or not. The query is checked first (a
        key it does not take, or one repeated, is a 400), then `task` as `/session` answers it (missing or empty: 400;
        no such session, or a record that does not load: 404)."""
        found = history.params(query, ("task", *history.KEYS))
        if not found.get("task"):
            raise console.Refused(400, "/history needs task")
        task = self._task(found.pop("task"))
        return history.answer(self.root, task.id, found)

    def memory_lines(self, query: str) -> dict[str, Any]:
        """`GET /memory?project=<name>`: the brain's long-term memory of one project, as `memory.recall` hands it to a
        thinker (each earlier session's latest line, the newest `memory.SESSIONS` sessions, oldest first), with no
        session left out. An unknown or scratch project, or a project with no file, gives an empty list. A missing,
        empty or repeated `project`, or a name that is not one path component, is a 400."""
        project = _query_one("/memory", query, "project")
        if not _one_component(project):
            raise console.Refused(400, f"project {project!r} is not one path component")
        return {"project": project,
                "sessions": memory.recall(self.root, project, exclude_session="", limit=memory.SESSIONS)}

    def projects(self) -> dict[str, Any]:
        """`GET /projects`: the operator profile's project registry (`Operator.projects`), sorted by name, each project
        with its repository path and how many sessions on the root name it (a `task.json` that does not load counts for
        none). A profile that does not load is a 500."""
        try:
            registry = load_operator(self.root).projects
        except (OSError, ValueError) as exc:
            raise console.Refused(500, f"operator profile: {exc}") from None
        counts: dict[str, int] = {}
        for task_id in self._ids():
            if not self.root.task_file(task_id).is_file():
                continue
            try:
                project = state.load(self.root, task_id).project
            except UNLOADABLE:
                continue
            counts[project] = counts.get(project, 0) + 1
        return {"projects": [{"name": name, "repo": registry[name], "sessions": counts.get(name, 0)}
                             for name in sorted(registry)]}

    # --- starting a brain ---

    def start_session(self, body: dict[str, Any]) -> tuple[int, dict[str, Any]]:
        """`POST /start`: validate, refuse while a brain is live, spawn `protean think`, wait for its console."""
        thought = body.get("thought")
        if not isinstance(thought, str) or not thought.strip():
            raise console.Refused(400, "thought must be a non-empty string")
        if len(thought) > THOUGHT_LIMIT:
            raise console.Refused(400, f"thought is longer than {THOUGHT_LIMIT} characters")
        if not _passable(thought):
            raise console.Refused(400, "thought must hold no NUL character and no lone surrogate")
        mode = AUTO if body.get("mode") is None else body["mode"]
        if mode not in MODES:
            raise console.Refused(400, f"mode must be one of {', '.join(MODES)}")
        workspace = body.get("workspace")
        if workspace is not None and not (isinstance(workspace, str) and workspace and _passable(workspace)
                                          and Path(workspace).is_dir()):
            raise console.Refused(400, f"workspace {workspace!r} is not an existing directory")
        project = "_root" if body.get("project") is None else body["project"]
        if not isinstance(project, str) or not project.strip():
            raise console.Refused(400, "project must be a non-empty string")
        if not _passable(project):
            raise console.Refused(400, "project must hold no NUL character and no lone surrogate")
        staged = self._staged(body.get("files"))
        with self._spawning:
            self._refuse_live()
            before = self._current()
            # Options first, then `--`, then the thought: a thought that starts with `-` is a thought, never an
            # option of the child (audit 2026-10-23, B3).
            argv = ([sys.executable, "-m", "protean.cli", "--brain", str(self.root.path), "think",
                     "--project", project, "--mode", mode]
                    + (["--workspace", workspace] if workspace is not None else [])
                    + [arg for path in staged.values() for arg in ("--file", str(path))] + ["--", thought])

            def started() -> str | None:  # `current` moved to a session whose console is up
                now = self._current()
                return now if now is not None and now != before and self.root.console_file(now).exists() else None
            status, payload = self._launch("think", argv, started)
        if staged and payload.get("task") is not None:  # its brain copied them before its console came up
            with self._file_lock(STAGING):
                for sid in staged:
                    files.unstage(self.root, sid)
        return status, payload

    def _staged(self, value: object) -> dict[str, Path]:
        """`/start`'s `files`: absent or null is none; else a list of staged ids (`files.staged`), each kept once in
        its order, with the path of its one file. Anything else is a `400`."""
        if value is None:
            return {}
        if not isinstance(value, list) or not all(isinstance(sid, str) for sid in value):
            raise console.Refused(400, "files must be a list of staged file ids")
        found = {}
        for sid in dict.fromkeys(value):
            path = files.staged(self.root, sid)
            if path is None:
                raise console.Refused(400, f"no staged file {sid}")
            found[sid] = path
        return found

    def resume_session(self, body: dict[str, Any]) -> tuple[int, dict[str, Any]]:
        """`POST /resume`: the session must exist and be open, and no brain live; spawn `protean resume <task>` and
        wait for that session's console."""
        task_id = body.get("task")
        if not isinstance(task_id, str) or not task_id:
            raise console.Refused(400, "resume needs task")
        task = self._task(task_id)
        if state.is_closed(task):
            raise console.Refused(409, f"task {task.id} is closed ({task.stop_reason or task.terminal})")
        with self._spawning:
            self._refuse_live()
            before = self._console_text(task_id)
            argv = [sys.executable, "-m", "protean.cli", "--brain", str(self.root.path), "resume", task_id]

            def woke() -> str | None:  # a console file for this session, written after the spawn
                now = self._console_text(task_id)
                return task_id if now is not None and now != before else None
            return self._launch("resume", argv, woke)

    def _console_text(self, task_id: str) -> str | None:
        try:
            return self.root.console_file(task_id).read_text(encoding="utf-8")
        except OSError:
            return None

    def _refuse_live(self) -> None:
        live = self._any_live()
        if live is not None:
            raise console.Refused(409, f"a brain is live: {live}")

    def _log_path(self) -> Path:
        """A new `state/lobby/launch-<UTC>.log` (the directory created); a second spawn in the same second gets `-2`."""
        folder = self.root.lobby_log_dir
        folder.mkdir(parents=True, exist_ok=True)
        stamp = datetime.now(UTC).strftime("%Y%m%dT%H%M%SZ")
        path, n = folder / f"launch-{stamp}.log", 2
        while path.exists():
            path, n = folder / f"launch-{stamp}-{n}.log", n + 1
        return path

    def _launch(self, verb: str, argv: list[str], ready: Callable[[], str | None]) -> tuple[int, dict[str, Any]]:
        """Spawn one detached brain (its own session, stdin closed, stdout and stderr to a new log, the environment
        plus `PYTHONUNBUFFERED=1`), then poll `ready` until it names the session, the child exits, or the wait runs
        out. A nonzero exit during the wait is a 500 with the log's tail; an argv the OS refuses (ValueError) is a 400
        with the empty log removed."""
        log = self._log_path()
        try:
            with log.open("xb") as handle:
                child = self.spawn(argv, stdin=subprocess.DEVNULL, stdout=handle, stderr=subprocess.STDOUT,
                                   start_new_session=True, env={**os.environ, "PYTHONUNBUFFERED": "1"})
        except ValueError as exc:
            log.unlink(missing_ok=True)
            return 400, {"ok": False, "error": f"protean {verb} could not start: {exc}"}
        except OSError as exc:
            return 500, {"ok": False, "error": f"protean {verb} could not start: {exc}"}
        with self._children:
            self.children.append(child)
        self.echo(f"lobby: protean {verb} spawned (pid {child.pid}), its output in {log}")
        deadline = time.monotonic() + self.wait_seconds
        task = ready()
        while task is None:
            code = child.poll()
            if code is not None:
                if code != 0:
                    tail = log.read_bytes().decode("utf-8", "replace")[-LOG_TAIL:]
                    return 500, {"ok": False, "error": f"protean {verb} exited {code}: {tail}"}
                task = ready()
                break
            if time.monotonic() >= deadline:
                break
            time.sleep(self.poll_seconds)
            task = ready()
        return 200, {"ok": True, "task": task, "pid": child.pid, "log": str(log)}

    def _reap(self) -> None:
        """Collect spawned brains that have exited, so none lingers as a zombie whose pid still answers signal 0."""
        # A snapshot polled and rebound under the lock (brief 8, F4): without the lock the rebind loses an append.
        with self._children:
            self.children = [child for child in list(self.children) if child.poll() is None]

    # --- landing the accepted work ---

    def land_session(self, body: dict[str, Any]) -> tuple[int, dict[str, Any]]:
        """`POST /land`: push the sha the session's record accepted (`task/<session>` in its workspace) into the
        registered project's repository as `protean/<session>`, then record it. The checks and the push run under the
        lobby's start lock (`_spawning`: a start or a resume sent meanwhile waits) and the session's lock
        (`beat._task_lock`, as an offline operation takes it), so no brain starts on the session between them; a lock
        that a brain holds is the live 409. The refusals come in the order `docs/console-api.md` § The lobby lists."""
        task_id = body.get("task")
        if not isinstance(task_id, str) or not task_id:
            raise console.Refused(400, "land needs task")
        self._task(task_id)
        is_live = f"session {task_id} is live: stop or close it first"
        with self._spawning:
            if self.live(task_id)[0]:
                raise console.Refused(409, is_live)
            try:
                with beat._task_lock(self.root, task_id):
                    return self._land(task_id, self._task(task_id))
            except beat.TaskRunning:
                raise console.Refused(409, is_live) from None
            except OSError as exc:  # the lock file cannot be opened or locked: `_land` turns its own errors to refusals
                raise console.Refused(500, f"session {task_id}: its lock cannot be taken: {exc}") from None

    def _land(self, task_id: str, task: Task) -> tuple[int, dict[str, Any]]:
        """The land itself, under the session's lock: the checks, the push of the record's accepted sha (never forced,
        no tag, no submodule), the read-back of the branch in the repository, then the record (`task.landed`) and the
        `land` event."""
        if task.id != task_id:  # before any refspec or save path is built from the record
            raise console.Refused(500, f"session {task_id}: its record names another id")
        tip = state.accepted_work(task)
        if tip is None:
            raise console.Refused(409, f"session {task.id} has no accepted work")
        repo = self._registered_origin(task)
        workspace = Path(task.workspace)
        try:
            found = worker.git(["rev-parse", "--verify", "--quiet", f"refs/heads/task/{task.id}"], workspace).strip()
        except (worker.WorkerError, OSError):
            found = None
        if found != tip:  # moved by hand, deleted, or a pass cut between its two writes (a resume repairs that first)
            raise console.Refused(409, f"session {task.id}: task/{task.id} moved outside the beat")
        if task.landed is not None and task.landed.get("tip") == tip:
            raise console.Refused(409, f"session {task.id} is already landed at {tip}")
        branch = f"protean/{task.id}"
        self._refuse_checked_out(repo, branch)
        push = ["-c", "push.followTags=false", "-c", "push.recurseSubmodules=no", "push", "--quiet", str(repo),
                f"{tip}:refs/heads/{branch}"]
        try:
            worker.git(push, workspace)
        except (worker.WorkerError, OSError) as exc:
            words = " ".join(str(exc).removeprefix(f"git {' '.join(push)}: ").split())
            raise console.Refused(409, f"git refused the push: {words[:REFUSAL_LIMIT]}") from None
        try:
            pushed = worker.git(["rev-parse", "--verify", f"refs/heads/{branch}"], repo).strip()
        except (worker.WorkerError, OSError) as exc:
            raise console.Refused(500, f"landing not verified: {exc}") from None
        if pushed != tip:
            raise console.Refused(500, f"landing not verified: {branch} in {repo} is at {pushed}, not at {tip}")
        when = datetime.now(UTC).isoformat(timespec="seconds")
        task.landed = {"branch": branch, "tip": tip, "repo": str(repo), "when": when}
        try:
            state.save(self.root, task)
            state.append_log(self.root, task.id, {"event": "land", "actor": "lobby", "branch": branch, "tip": tip,
                                                  "repo": str(repo), "when": when})
        except OSError as exc:
            raise console.Refused(500, f"{branch} landed at {tip}, but its record or its log event could not be "
                                       f"written: {exc}") from None
        self.echo(f"lobby: landed {task.id} as {branch} at {tip} in {repo}")
        return 200, {"landed": dict(task.landed)}

    @staticmethod
    def _refuse_checked_out(repo: Path, branch: str) -> None:
        """Refuse the push when `branch` is checked out in the repository, in its own working tree or a linked one
        (`git worktree list` names each one's branch): git refuses that push in its own words, or, under
        `receive.denyCurrentBranch=updateInstead`, rewrites that working tree. A listing git refuses is that 409 too,
        with git's words."""
        try:
            listing = worker.git(["worktree", "list", "--porcelain"], repo)
        except (worker.WorkerError, OSError) as exc:
            words = " ".join(str(exc).split())
            raise console.Refused(409, f"git refused the push: {words[:REFUSAL_LIMIT]}") from None
        if f"branch refs/heads/{branch}" in listing.splitlines():
            raise console.Refused(409, f"git refused the push: {branch} is checked out in the repository")

    def _registered_origin(self, task: Task) -> Path:
        """The registered project repository the session's workspace is a clone of: the workspace's `origin` URL (a
        `file://` URL read as its path), resolved, equal to one resolved path of the operator profile's `projects`. A
        missing workspace, no `origin`, or an `origin` that no project registers is the 409; a profile that does not
        load is a 500, as on `/projects`."""
        not_a_clone = console.Refused(409, f"workspace of {task.id} is not a clone of a registered project")
        try:
            registry = load_operator(self.root).projects
        except (OSError, ValueError) as exc:
            raise console.Refused(500, f"operator profile: {exc}") from None
        workspace = Path(task.workspace)
        if not task.workspace or not workspace.is_dir():
            raise not_a_clone
        try:
            url = worker.git(["remote", "get-url", "origin"], workspace).strip()
            parts = urlsplit(url)
            if parts.scheme == "file":  # `file:///abs/path` (or `file://localhost/...`) names the path in it
                if parts.netloc not in ("", "localhost"):
                    raise not_a_clone
                url = unquote(parts.path)
            origin = (workspace / url).resolve() if url else None  # an absolute URL keeps itself under `/`
            registered = {Path(repo).resolve() for repo in registry.values()}
        except (worker.WorkerError, OSError, RuntimeError):
            raise not_a_clone from None
        if origin is None or origin not in registered:
            raise not_a_clone
        return origin

    # --- a session's title, pin and archive mark ---

    def write_meta(self, body: dict[str, Any]) -> tuple[int, dict[str, Any]]:
        """`POST /session/meta {"task", "title"?, "pinned"?, "archived"?}`: each key that is present replaces its
        value in `state/<task>/meta.json`, and each that is absent keeps it; the answer is the three values after the
        write. A title is a string, its outer white space removed, of at most `TITLE_LIMIT` characters; an empty one,
        or null, removes it. On a live or an ended session, under the lobby's meta lock alone: never `_spawning`, never
        the session's lock, and no byte of `task.json`. The refusals come in the order `docs/console-api.md`
        § The lobby lists."""
        task_id = body.get("task")
        if not isinstance(task_id, str) or not task_id:
            raise console.Refused(400, "meta needs task")
        task = self._chat_task(task_id)
        change = _meta_change(body)
        with self._meta_writing:
            meta = {**read_meta(self.root, task.id), **change}
            try:
                console._write_private(self.root.meta_file(task.id), meta)
            except OSError as exc:
                raise console.Refused(500, f"session meta: {exc}") from None
        return 200, {"meta": meta}

    # --- the helpers that two or more route families use ---

    def _caps(self) -> Caps:
        """The caps, read again for this request; a config that does not load is a 500, as on `/session`."""
        try:
            return load_caps(self.root)
        except (OSError, ValueError) as exc:
            raise console.Refused(500, f"config: {exc}") from None

    def _chat_task(self, task_id: str) -> Task:
        """The session a chat route names, as `_task` loads it; a record that names another id is a `500`, as on
        `/land`: every chat path is built from the record's id, so it must be the one the request checked."""
        task = self._task(task_id)
        if task.id != task_id:
            raise console.Refused(500, f"session {task_id}: its record names another id")
        return task

    def _about_chat(self, about: str, aemorph: str | None = None) -> None:
        """The thread of the chat home (with `aemorph`, the chat of that aemorph) that a question chat is about must
        hold a turn: else `404 "no chat <id>"`."""
        if not chat.read(self.root, None, about, aemorph=aemorph):
            raise console.Refused(404, f"no chat {about}")

    def _aemorph_meta(self, aemorph: str) -> dict[str, Any]:
        """The meta of the aemorph that a request names (`aemorph.read_meta`), or `404 "no aemorph <id>"`. The id is
        checked before."""
        meta = aemorphs.read_meta(self.root, aemorph)
        if meta is None:
            raise console.Refused(404, f"no aemorph {aemorph}")
        return meta


def read_meta(root: Root, task_id: str) -> dict[str, Any]:
    """A session's title, pin and archive mark, as `state/<task>/meta.json` holds them: {`title` (a string, or None
    with none), `pinned`, `archived`}. A file that is absent, that cannot be read or that does not parse reads as
    `{"title": None, "pinned": False, "archived": False}`, and so does each value of another shape in it (a title that
    is not a string of 1 to `TITLE_LIMIT` characters, a mark that is not true or false)."""
    try:
        found = json.loads(root.meta_file(task_id).read_bytes().decode("utf-8"))
    except (OSError, ValueError, RecursionError):
        found = None
    found = found if isinstance(found, dict) else {}
    title = found.get("title")
    return {"title": title if isinstance(title, str) and title.strip() and len(title) <= TITLE_LIMIT else None,
            **{key: found[key] if isinstance(found.get(key), bool) else False for key in ("pinned", "archived")}}


def _drain(req: BaseHTTPRequestHandler) -> None:
    """Read and drop the body of an upload that was refused before its reading started, when it is small (at most the
    64 KiB of a JSON body, as every other route reads its body before it answers), so the connection closes cleanly. A
    larger body is never read."""
    if getattr(req, "protean_body", False):
        return
    value = (req.headers.get("Content-Length") or "").strip()
    if value.isascii() and value.isdigit() and 0 < int(value) <= console.BODY_LIMIT:
        try:
            req.connection.settimeout(BODY_SECONDS)
            req.rfile.read(int(value))
        except OSError:
            pass


def run(root: Root, echo: Echo = print, runner: Runner = real_runner) -> int:
    """`protean lobby`: serve until SIGINT or SIGTERM (the CLI's handlers raise KeyboardInterrupt), then close; the
    chat seat's calls go through `runner` (`--dry`: a scripted one)."""
    lobby = Lobby(root, echo=echo, runner=runner)
    try:
        lobby.start()
        echo(f"lobby served on {root.path}")
        echo("lobby: state/lobby.json")
        while True:
            time.sleep(3600)
    except KeyboardInterrupt:
        pass
    finally:
        lobby.close()
    return 0
