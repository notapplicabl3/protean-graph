"""The lobby's `/chat` routes: the threads, the meta of a thread and the in-flight table.

`Lobby` (`graph/lobby.py`) inherits the class `LobbyChat` of this module. The class has no state of its own:
`Lobby.__init__` sets each attribute that its methods use.

`POST /chat` makes one call of the chat seat (`graph/chat.py`, through the injected `runner`) in one thread of a live or
an ended session (`thread`; none is `main`, the session's `chat.jsonl`), one in flight for each thread, and writes only
that thread's transcript, never `task.json`; with `"stream": true` it answers NDJSON as the call runs (`_Lines`: the
reply's deltas, then one `done` or `failed` line); `GET /chat` serves a thread's transcript, `GET /chat/threads` lists
the threads (`thread_list`), and `POST /chat/thread/meta` sets a thread's title, pin and archive mark under a lock of
its own (`write_thread_meta`); under the same lock, the seat's title of a thread's first reply becomes the thread's
title unless the operator typed one (`_keep_title`). A chat route or a `/files` route with a `thread` and no `task` is
in the chat home: the threads of no session, under `state/lobby/chat/<thread>/`, each with its own files, by the same
code as a session's threads (`graph/chat.py`); `GET /chat/threads` with no `task` lists them. A chat route with `about`
(a thread of the chat home that holds a turn), a `thread` and no `task` is in a question chat about that thread: under
`state/lobby/chat/<about>/threads/<thread>/`, by the same code, with its own seat and a lock of its own; it writes no
byte of that thread's transcript, meta file or files, and the `/files` routes do not take `about`. A chat route or a
`/files` route with `aemorph`, a `thread` and no `task` is in a chat of that aemorph, by the same code as a thread of
the chat home, with its own seat and the key `(AEMORPH, <aemorph>)` in the in-flight table (with `about` too, a question
chat about that chat of the aemorph); a send while the aemorph is archived is refused. The wire is `docs/console-api.md`
§ Chat.
"""

from __future__ import annotations

import json
from collections.abc import Callable
from http.server import BaseHTTPRequestHandler
from typing import Any
from urllib.parse import parse_qs

from protean.graph import chat, console, files
from protean.graph.lobby_requests import (
    AEMORPH,
    THREAD_INVALID,
    _aemorph_body,
    _home_body,
    _home_query,
    _meta_change,
    _query_aemorph,
    _query_task,
    _query_thread,
)

ABOUT_INVALID = "about is not a valid id"
ABOUT = "about"  # with a thread id of the chat home, the in-flight table's key of the question chats about that thread
IN_FLIGHT = "a chat is in flight"  # the `409` of a thread whose slot in the in-flight table is held


class LobbyChat:
    """The `/chat` routes of `Lobby`: a part of that class, with no state of its own."""

    # --- a thread's title, pin and archive mark ---

    def write_thread_meta(self, body: dict[str, Any]) -> tuple[int, dict[str, Any]]:
        """`POST /chat/thread/meta {"task", "thread", "title"?, "pinned"?, "archived"?}`: as `/session/meta`, for one
        thread that holds a turn, in its own meta file (`Root.thread_meta_file`), written whole by a rename under the
        lobby's thread meta lock alone; no byte of a transcript or of `task.json`. A typed title has the source
        `operator`; an empty one, or null, removes it, and the first line of the first question is the title again.
        The answer is the four values as the thread list shows them (`chat.shown_meta`). A `thread` with no `task`
        (`_home_body`) is a thread of the chat home; with `about` (`_about_body`), a question chat about that thread of
        the chat home, which must hold a turn (`_about_chat`). With `aemorph` (`_aemorph_body`), a chat of that
        aemorph, which must exist (`_aemorph_meta`; with `about` too, a question chat about that chat of the aemorph).
        Under the lock, the thread must still hold a turn, since a start of an aemorph from a chat moves its folder
        under the same lock (`_start_from`). The refusals come in the order `docs/console-api.md` § Chat lists."""
        task_id = body.get("task")
        morph = _aemorph_body(body, "meta")
        about = _about_body(body, "meta")
        home = morph is None and about is None and _home_body(body)
        if morph is None and about is None and not home and (not isinstance(task_id, str) or not task_id):
            raise console.Refused(400, "meta needs task")
        if "thread" not in body:
            raise console.Refused(400, "meta needs thread")
        thread = body["thread"]
        if not chat.valid_thread(thread):
            raise console.Refused(400, THREAD_INVALID)
        if morph is not None:
            self._aemorph_meta(morph)
        if about is not None:
            self._about_chat(about, morph)
        key = None if home or about is not None or morph is not None else self._chat_task(task_id).id
        turns = chat.read(self.root, key, thread, about, morph)
        if not turns:
            raise console.Refused(404, f"no thread {thread}")
        change = _meta_change(body)
        if "title" in change:
            change["title_source"] = "operator" if change["title"] is not None else None
        with self._thread_meta_writing:
            turns = chat.read(self.root, key, thread, about, morph)  # again under the lock: a move may have taken it
            if not turns:
                raise console.Refused(404, f"no thread {thread}")
            meta = {**chat.read_thread_meta(self.root, key, thread, about, morph), **change}
            try:
                console._write_private(self.root.thread_meta_file(key, thread, about, morph), meta)
            except OSError as exc:
                raise console.Refused(500, f"thread meta: {exc}") from None
        return 200, {"meta": chat.shown_meta(meta, turns)}

    def _keep_title(self, task_id: str | None, thread: str, title: str, about: str | None = None,
                    aemorph: str | None = None) -> None:
        """The seat's title as the thread's, with the source `seat`, in the thread's meta file (each other value kept),
        under the thread meta lock alone, only while the stored title is not the operator's: a typed title is never
        overwritten. A file that cannot be written is told, and the chat's answer goes out all the same. `task_id`
        None is a thread of the chat home; with `about` too, a question chat about that thread; with `aemorph`, a chat
        of that aemorph (with `about` too, a question chat about that chat of the aemorph)."""
        with self._thread_meta_writing:
            meta = chat.read_thread_meta(self.root, task_id, thread, about, aemorph)
            if meta["title_source"] == "operator":
                return
            try:
                console._write_private(self.root.thread_meta_file(task_id, thread, about, aemorph),
                                       {**meta, "title": title, "title_source": "seat"})
            except OSError as exc:
                home = "the chat home" if aemorph is None else f"the aemorph {aemorph}"
                where = (f"{home} thread {about}" if about is not None else home if task_id is None
                         else task_id)
                self.echo(f"lobby: the seat's title of the thread {thread} on {where} could not be written: {exc}")

    # --- the chat ---

    def chat_page(self, query: str) -> dict[str, Any]:
        """`GET /chat?task=<id>[&thread=<id>]`: the thread's transcript (`chat.served`: the last 200 turns, oldest
        first), what the thread has spent (the whole file's sum) and its cap, the three counts of the seat's context
        (`chat.context`, from the whole file), and `thread` when the query named one; `task` checked as `/session`
        checks it, then `thread`. A thread with no turn is an empty list, and nothing is
        made for it. With no `task` and a `thread` (`_home_query`), the thread is one of the chat home. With `about`
        (`_query_about`), a `thread` is needed, and it is a question chat about that thread of the chat home, which
        must hold a turn (`_about_chat`); an archive mark on either does not stop a read. With `aemorph`
        (`_query_aemorph`), a `thread` is needed, and it is a chat of that aemorph, which must exist (`_aemorph_meta`;
        with `about` too, a question chat about that chat of the aemorph); its archive mark does not stop a read."""
        morph = _query_aemorph("/chat", query)
        about = _query_about("/chat", query)
        if about is not None or morph is not None:
            key, named = None, _query_thread("/chat", query)
            if named is None:
                raise console.Refused(400, "/chat needs thread")
            if morph is not None:
                self._aemorph_meta(morph)
            if about is not None:
                self._about_chat(about, morph)
        elif _home_query(query):
            key, named = None, _query_thread("/chat", query)
        else:
            task_id = _query_task("/chat", query)
            named = _query_thread("/chat", query)
            key = self._chat_task(task_id).id
        turns, lines = chat.read_lines(self.root, key, chat.MAIN if named is None else named, about, morph)
        caps = self._caps()
        served = chat.served(turns)
        # A pointer in the memory and a log entry of the keeper name a message of a chat in an aemorph by its line,
        # counted in the bytes that gave the turns: one read of the file.
        where = {"first_line": chat.served_from(lines, len(served))} if morph and not about else {}
        return {"turns": served, "chat_usd": chat.total(turns), "chat_max_usd": chat.thread_cap(caps, about),
                **chat.context(turns), **where, **({} if named is None else {"thread": named})}

    def thread_list(self, query: str) -> dict[str, Any]:
        """`GET /chat/threads?task=<id>`: each thread of the session that holds a turn (`chat.thread_ids`), as
        `chat.entry` gives it, the last activity first (tie: id descending). A session with only its old `chat.jsonl`
        lists one thread, `main`; a session with no chat lists none. `task` is checked as on `/chat`. With no `task`
        key, the threads of the chat home, by the same rule; never a question chat. With `about` (`_query_about`), the
        question chats about that thread of the chat home, which must hold a turn (`_about_chat`), by the same rule.
        With `aemorph` (`_query_aemorph`), the chats of that aemorph, which must exist (`_aemorph_meta`), by the same
        rule (with `about` too, the question chats about that chat of the aemorph)."""
        key = None
        morph = _query_aemorph("/chat/threads", query)
        about = _query_about("/chat/threads", query)
        if morph is not None:
            self._aemorph_meta(morph)
        if about is not None:
            self._about_chat(about, morph)
        elif morph is None and "task" in parse_qs(query, keep_blank_values=True):
            key = self._chat_task(_query_task("/chat/threads", query)).id
        with self._chatting:
            asking = set(self._flights.get(_slot(key, about, morph), {}))
        found = [chat.entry(self.root, key, thread, thread in asking, about, morph)
                 for thread in chat.thread_ids(self.root, key, about, morph)]
        found.sort(key=lambda entry: (str(entry["last"] or ""), entry["id"]), reverse=True)
        # The cap of one chat of this list (`chat.thread_cap`), so a client knows it before a chat has a turn.
        return {"threads": found, "chat_max_usd": chat.thread_cap(self._caps(), about)}

    def _take_flight(self, task_id: str | None | tuple[str, ...], thread: str, closing: console.Refused) -> None:
        """Hold the thread's slot in the in-flight table: refused when the lobby closes, or when a chat of that thread
        is in flight already (the `409`). `task_id` is the table's key (`_slot`): the session's id, None for the chat
        home, `(ABOUT, <thread>)` for the question chats about that thread of the chat home, `(AEMORPH, <aemorph>)`
        for the chats of an aemorph, or `(ABOUT, <chat>, <aemorph>)` for the question chats about that chat of the
        aemorph. A question chat about a thread of the chat home that a start of an aemorph moves now (`_hold_move`) is
        that `409` too."""
        with self._chatting:
            if self._closing:
                raise closing
            moving = isinstance(task_id, tuple) and len(task_id) == 2 and task_id[0] == ABOUT and \
                task_id[1] in self._moving
            if moving or thread in self._flights.get(task_id, {}):
                raise console.Refused(409, IN_FLIGHT)
            self._flights.setdefault(task_id, {})[thread] = None

    def _free_flight(self, task_id: str | None | tuple[str, ...], thread: str) -> None:
        """Free the thread's slot; a session with no chat in flight leaves the table."""
        with self._chatting:
            threads = self._flights.get(task_id, {})
            threads.pop(thread, None)
            if not threads:
                self._flights.pop(task_id, None)

    def _hold_move(self, thread: str) -> None:
        """Hold the slot of the thread `thread` of the chat home in the in-flight table for a move (`_start_from`), and
        mark the thread as moving, so no send to it and no question chat about it starts until `_free_move`: the `409`
        of a call in flight when a chat of that thread, or a question chat about it, is in flight now. One step under
        the chat lock."""
        with self._chatting:
            if thread in self._flights.get(None, {}) or self._flights.get((ABOUT, thread)):
                raise console.Refused(409, IN_FLIGHT)
            self._flights.setdefault(None, {})[thread] = None
            self._moving.add(thread)

    def _free_move(self, thread: str) -> None:
        """The end of a move: the thread is no longer moving, and its slot is free."""
        with self._chatting:
            self._moving.discard(thread)
        self._free_flight(None, thread)

    def chat_turn(self, body: dict[str, Any], req: BaseHTTPRequestHandler | None = None,
                  after: list[Callable[[], None]] | None = None) -> tuple[int, dict[str, Any]] | None:
        """`POST /chat`: one turn of the operator's and one call of the chat seat (`graph/chat.py`) in one thread of the
        session (`thread`; none named is `main`, and the answer is the answer it was before threads), on the record as
        the last tick saved it, live or ended; no byte of `task.json` is written. One chat in flight for each thread,
        under the lobby's chat lock alone: never `_spawning`, never the session's lock. The refusals come in the order
        `docs/console-api.md` § Chat lists, each a plain answer. With `"stream": true` the call's answer is written to
        `req` as NDJSON once the call starts (`_Lines`), and None is returned; else the plain answer is returned. A
        `thread` with no `task` (`_home_body`) is a thread of the chat home: the same path, with its own seat
        (`chat.prepare` with no session), its own files and its key None in the in-flight table. With `about`
        (`_about_body`), the `thread` is a question chat about that thread of the chat home: the same path, with its
        own seat (`chat.prepare` with `about`), no file of its own, and its key `(ABOUT, <about>)` in the in-flight
        table; that thread must hold a turn (`_about_chat`) and not be archived. With `aemorph` (`_aemorph_body`), the
        `thread` is a chat of that aemorph, which must exist (`_aemorph_meta`) and not be archived: the same path, with
        its own seat (`chat.prepare` with `aemorph`), its own files and its key `(AEMORPH, <aemorph>)` in the in-flight
        table; with `about` too, a question chat about that chat of the aemorph, by the rules of `about`. After a seat
        turn of a chat of an aemorph that answered (never a question chat's), one keeper call follows the exchange
        (`_exchanged`): for a plain call, its start goes into `after`, which the handler runs once the answer has left
        (with no `after`, it starts at once); for a streamed one, it starts once the `done` line is sent."""
        task_id, text = body.get("task"), body.get("text")
        morph = _aemorph_body(body, "chat")
        about = _about_body(body, "chat")
        home = morph is None and about is None and _home_body(body)
        if morph is None and about is None and not home and (not isinstance(task_id, str) or not task_id):
            raise console.Refused(400, "chat needs task")
        if (about is not None or morph is not None) and "thread" not in body:
            raise console.Refused(400, "chat needs thread")
        if not isinstance(text, str) or not text.strip():
            raise console.Refused(400, "text must be a non-empty string")
        if len(text) > chat.TEXT_LIMIT:
            raise console.Refused(400, f"text is longer than {chat.TEXT_LIMIT} characters")
        stream = body.get("stream", False)
        if not isinstance(stream, bool):
            raise console.Refused(400, "stream must be true or false")
        given = body.get("thread") if "thread" in body else None
        if "thread" in body and not chat.valid_thread(given):
            raise console.Refused(400, THREAD_INVALID)
        thread = chat.MAIN if given is None else given
        task = None if home or about is not None or morph is not None else self._chat_task(task_id)
        key = None if task is None else task.id
        held = None if morph is None else self._aemorph_meta(morph)
        if about is not None:
            self._about_chat(about, morph)
            if isinstance(body.get("files"), list) and body["files"]:
                raise console.Refused(400, "a question chat takes no file")
            named = console._file_ids(body, set())
        else:
            own = home or morph is not None  # the thread's own store, not a session's
            have = files.ids(self.root, key, thread if own else None, morph) if body.get("files") else set()
            named = console._file_ids(body, have, "the thread" if own else "the session")
        if held is not None and held["archived"]:
            raise console.Refused(409, f"aemorph {morph} is archived")
        if about is not None and chat.read_thread_meta(self.root, None, about, aemorph=morph)["archived"]:
            raise console.Refused(409, f"chat {about} is archived")
        if chat.read_thread_meta(self.root, key, thread, about, morph)["archived"]:
            raise console.Refused(409, "thread is archived")
        slot = _slot(key, about, morph)
        closing = console.Refused(502, f"chat seat: {chat.INTERRUPTED}")
        self._take_flight(slot, thread, closing)
        try:
            if about is not None and morph is None:  # again under the slot: a start of an aemorph may have moved it
                self._about_chat(about)
            flight = chat.prepare(self.root, task, self._caps(), text, named, stream, given, about, morph)
            with self._chatting:
                if self._closing:  # the lobby closed during the preparation: nothing is written, no call starts
                    raise closing
                self._flights[slot][thread] = flight

            def keep(title: str) -> None:
                self._keep_title(key, thread, title, about, morph)

            if not stream or req is None:
                answer = chat.call(flight, self.runner, self.echo, keep)
                self._exchanged(flight, morph, about, text, after)
                return 200, answer
            lines = _Lines(req)
            chat.streamed(flight, self.runner, lines.head, lines.send, self.echo, keep)
            self._exchanged(flight, morph, about, text, None)
            return None
        finally:
            self._free_flight(slot, thread)

    def _exchanged(self, flight: chat.Flight, aemorph: str | None, about: str | None, text: str,
                   after: list[Callable[[], None]] | None) -> None:
        """One keeper call for the exchange that `flight` ended, when it is a chat of an aemorph (not a question chat)
        whose seat turn holds a reply: registered now (`_keeper_start`), so the aemorph is `updating` from here, and
        started at once, or by the handler once the answer has left when `after` is given. A failed seat turn, a
        question chat and every other chat get none."""
        turn = flight.turn
        if aemorph is None or about is not None or turn is None or turn.get("error") is not None:
            return
        if not isinstance(turn.get("text"), str):
            return
        start = self._keeper_start(aemorph, {"chat": flight.thread, "turn": flight.line, "ask": text,
                                             "reply": turn["text"]})
        if after is None:
            start()
        else:
            after.append(start)


class _Lines:
    """A streamed chat's answer on its connection: `head` writes `200`, `application/x-ndjson` and no `Content-Length`
    (HTTP/1.0: the answer ends when the connection closes), as the console's `/stream` does; `send` writes one JSON
    object as one line, at once. Neither raises: a client that went away (`gone`) is no longer written to, and the call
    runs to its end."""

    def __init__(self, req: BaseHTTPRequestHandler) -> None:
        self.req, self.gone = req, False

    def head(self) -> None:
        try:
            self.req.send_response(200)
            self.req.send_header("Content-Type", "application/x-ndjson")
            self.req.send_header("Cache-Control", "no-store")
            self.req.end_headers()
        except OSError:
            self.gone = True

    def send(self, line: dict[str, Any]) -> None:
        if self.gone:
            return
        try:
            self.req.wfile.write(json.dumps(line).encode("utf-8") + b"\n")
            self.req.wfile.flush()
        except OSError:
            self.gone = True


def _slot(task_id: str | None, about: str | None, aemorph: str | None) -> str | None | tuple[str, ...]:
    """The in-flight table's key of a chat: the session's id or None (the chat home); `(ABOUT, <about>)` for a
    question chat about a thread of the chat home; `(AEMORPH, <aemorph>)` for a chat of an aemorph; `(ABOUT, <about>,
    <aemorph>)` for a question chat about that chat of the aemorph."""
    if about is not None:
        return (ABOUT, about) if aemorph is None else (ABOUT, about, aemorph)
    return (AEMORPH, aemorph) if aemorph is not None else task_id


def _about_body(body: dict[str, Any], route: str) -> str | None:
    """The `about` of a body, the thread of the chat home that a question chat is about; None when the body has no
    `about` key. With a `task` that is not null it is a `400`, and so is a value that is not a thread id (null
    included). `route` names the route in the first refusal (`chat`, `meta`)."""
    if "about" not in body:
        return None
    if body.get("task") is not None:
        raise console.Refused(400, f"{route} takes task or about, not both")
    if not chat.valid_thread(body["about"]):
        raise console.Refused(400, ABOUT_INVALID)
    return body["about"]


def _query_about(route: str, query: str) -> str | None:
    """The one `about` value of a query; None when the query has no `about` key. With a `task` key it is a `400`, and
    so is a repeated one and a value that is not a thread id (`chat.valid_thread`), an empty one included."""
    params = parse_qs(query, keep_blank_values=True)
    values = params.get("about", [])
    if not values:
        return None
    if "task" in params:
        raise console.Refused(400, f"{route} takes task or about, not both")
    if len(values) > 1:
        raise console.Refused(400, f"{route} takes one about")
    if not chat.valid_thread(values[0]):
        raise console.Refused(400, ABOUT_INVALID)
    return values[0]
