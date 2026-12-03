"""The lobby's `/files` routes: the operator's files and the documents of an aemorph.

`Lobby` (`graph/lobby.py`) inherits the class `LobbyFiles` of this module. The class has no state of its own:
`Lobby.__init__` sets each attribute that its methods use.

`POST /files` takes the bytes of one of the operator's files (the one body that is not JSON, read here in chunks up to
its stated length, never by `console._raw_body`) into a session's store or the staging area (`graph/files.py`),
`GET /files` and `GET /files/content` read them, and `POST /files/remove` removes one; an upload or a removal holds its
session's file lock, never the start lock or the session's lock, and writes only `state/<task>/files/` and
`files.jsonl`, or `state/lobby/staged/`. A `/files` route with `aemorph` and no `thread` is on the documents of that
aemorph: the store in its own folder (`graph/files.py`), under a file lock of its own (`_store_key`), which each chat of
the aemorph is sent as `documents`. Under the same lock, an upload of a document of the kind `pdf` writes its text copy
after its index line (`_copy_text`, `graph/pdftext.py`), and a removal deletes the copy after the bytes (`_drop_text`),
so an upload and a removal of one aemorph at one time leave no copy without its document. The wire is
`docs/console-api.md` § Files.
"""

from __future__ import annotations

import threading
from collections.abc import Iterator
from http.server import BaseHTTPRequestHandler
from typing import Any
from urllib.parse import parse_qs

from protean.graph import chat, console, files, pdftext
from protean.graph.lobby_requests import (
    AEMORPH,
    BODY_SECONDS,
    THREAD_INVALID,
    _aemorph_body,
    _home_body,
    _home_query,
    _query_aemorph,
    _query_one,
    _query_task,
    _query_thread,
    _store_key,
)
from protean.state import Task


class LobbyFiles:
    """The `/files` routes of `Lobby`: a part of that class, with no state of its own."""

    # --- the operator's files ---

    def _file_lock(self, key: str | tuple[str, ...]) -> threading.Lock:
        """The file lock of one session (`STAGING` for the staged files, `(HOME, <thread>)` for a thread of the chat
        home, `(AEMORPH, <aemorph>, <thread>)` for a chat of an aemorph, `(AEMORPH, <aemorph>)` for the documents of an
        aemorph): one upload or removal at a time."""
        with self._filing_lock:
            return self._filing.setdefault(key, threading.Lock())

    def upload(self, req: BaseHTTPRequestHandler, query: str) -> tuple[int, dict[str, Any]]:
        """`POST /files?task=<id>&name=<name>`: the body is the file's bytes (`graph/files.py`). The refusals, in the
        order `docs/console-api.md` § Files lists them: the query (`name` once, not empty, no NUL, at most 1024
        characters; `task`, when given, once and not empty); the session as on `/chat` (no `task`: the file is
        staged; no `task` and a `thread`: the file goes into that thread's store in the chat home; `aemorph` and a
        `thread`: into the store of that chat of the aemorph; `aemorph` and no `thread`: into the aemorph's documents,
        `_files_home`);
        `Content-Length` (absent `411`, not a whole number `400`, over `file_max_bytes` `413`), all before one byte of
        the body is read; then, under the file lock of the session (or the thread), the two `409` limits; then the
        body, read in chunks of at most 64 KiB up to its stated length (`_body`): one that ends early is a `400`, and
        nothing of it is kept. First of all, a query with `about` is a `400` (`_query_no_about`). A document of an
        aemorph of the kind `pdf` gets its text copy under the same file lock, after its index line and before the
        answer (`_copy_text`), and the answer is `_document`: a failure of the copy never stops the upload."""
        _query_no_about("/files", query)
        params = parse_qs(query, keep_blank_values=True)
        names = params.get("name", [])
        if len(names) > 1:
            raise console.Refused(400, "/files takes one name")
        if not names or not names[0]:
            raise console.Refused(400, "/files needs name")
        name = names[0]
        if "\x00" in name:
            raise console.Refused(400, "name must hold no NUL character")
        if len(name) > files.GIVEN_LIMIT:
            raise console.Refused(400, f"name is longer than {files.GIVEN_LIMIT} characters")
        stored = "task" in params or AEMORPH in params or _home_query(query)  # else the file is staged
        task_id, thread, morph = self._files_home("/files", query) if stored else (None, None, None)
        length = _content_length(req)
        caps = self._caps()
        if length > caps.file_max_bytes:
            raise files.Refused(413, f"the file is over the {caps.file_max_bytes}-byte bound")
        chunks = _body(req, length)
        with self._file_lock(_store_key(task_id, thread, morph)):
            if task_id is None and thread is None and morph is None:
                return 200, {"file": files.stage(self.root, caps, name, chunks, length)}
            record = files.add(self.root, task_id, caps, name, chunks, length, thread, morph)
            if morph is None or thread is not None:
                return 200, {"file": files.wire(record)}
            if record["kind"] == "pdf":
                self._copy_text(morph, record["id"])
            return 200, {"file": self._document(morph, record)}

    def _copy_text(self, aemorph: str, file_id: str) -> None:
        """The text copy of the aemorph's document `file_id` of the kind `pdf`, which an upload has just stored
        (`pdftext.make`, on the bytes as the store reads them back), under the file lock of the documents that the
        upload holds. A failure never stops the upload: the document stays, with no copy. A PDF with no text writes
        nothing and says nothing; a copy that cannot be read or written is told on the lobby's lines."""
        try:
            pdftext.make(self.root, aemorph, file_id, files.content(self.root, None, file_id, None, aemorph))
        except Exception as exc:  # noqa: BLE001 - the upload answers `200` with its document all the same
            self.echo(f"lobby: the text copy of {file_id} of the aemorph {aemorph} could not be written: {exc}")

    def _document(self, aemorph: str, record: dict[str, Any]) -> dict[str, Any]:
        """A document of the aemorph as the lobby answers it: `files.wire`, and for a document of the kind `pdf` one
        more key, `text`, true when its text copy exists (`pdftext.exists`), else false. A document of another kind
        has no `text`, and the files of each other store are `files.wire` alone."""
        answer = files.wire(record)
        if record["kind"] == "pdf":
            answer["text"] = pdftext.exists(self.root, aemorph, record["id"])
        return answer

    def _gone(self, aemorph: str, file_id: str) -> bool:
        """Whether `file_id` has the form of a file id and is no document of the aemorph now: its removal line is
        written. An index that cannot be read says nothing, so it is False."""
        if files.FILE_ID.fullmatch(file_id) is None:
            return False
        try:
            return file_id not in files.ids(self.root, None, None, aemorph)
        except files.Refused:
            return False

    def _drop_text(self, aemorph: str, file_id: str) -> None:
        """After the removal of the aemorph's document `file_id` (its index line, then its bytes), delete its text
        copy (`pdftext.remove`), under the same file lock. A copy that cannot be deleted does not fail the removal:
        the index line is the truth, so the document is gone, no list, message or route shows the copy again, and no
        later document takes its id. The lobby tells it on its lines, so the stray file can be found."""
        try:
            pdftext.remove(self.root, aemorph, file_id)
        except OSError as exc:
            self.echo(f"lobby: the text copy of {file_id} of the aemorph {aemorph} could not be deleted: {exc}")

    def files_page(self, query: str) -> dict[str, Any]:
        """`GET /files?task=<id>`: the session's files that are not removed, oldest first, what they hold together, and
        the three limits; `task` as on `/chat`. With no `task`, an empty list and the three limits, so a client knows
        the limits before a session exists; with no `task` and a `thread`, the files of that thread of the chat home;
        with `aemorph` and a `thread`, the files of that chat of the aemorph; with `aemorph` and no `thread`, the
        aemorph's documents, each as `_document` gives it (a text copy is no file: it is never listed and never
        counts). A query with `about` is a `400` (`_query_no_about`)."""
        _query_no_about("/files", query)
        live: list[dict[str, Any]] = []
        thread = morph = None
        params = parse_qs(query, keep_blank_values=True)
        if "task" in params or AEMORPH in params or _home_query(query):
            task_id, thread, morph = self._files_home("/files", query)
            live = files.listing(self.root, task_id, thread, morph)
        caps = self._caps()
        shown = ([self._document(morph, record) for record in live] if morph is not None and thread is None
                 else [files.wire(record) for record in live])
        return {"files": shown, "bytes": sum(record["bytes"] for record in live),
                "max_files": caps.files_max, "max_bytes": caps.files_max_bytes, "file_max_bytes": caps.file_max_bytes}

    def serve_content(self, req: BaseHTTPRequestHandler, query: str) -> None:
        """`GET /files/content?task=<id>&id=<file id>`: the file's bytes in one write with `Content-Length`, as `/file`
        sends a document; `task` as on `/chat` (or a `thread` of the chat home with no `task`, or `aemorph` and a
        `thread`, or `aemorph` alone for the aemorph's documents, `_files_home`), then `id` once and not empty; a file
        the session (or the thread, or the aemorph) has not, or removed, is a `404`. A query with `about` is a `400`
        first (`_query_no_about`)."""
        _query_no_about("/files/content", query)
        task_id, thread, morph = self._files_home("/files/content", query)
        data = files.content(self.root, task_id, _query_one("/files/content", query, "id"), thread, morph)
        req.send_response(200)
        req.send_header("Content-Type", "application/octet-stream")
        req.send_header("Content-Length", str(len(data)))
        req.end_headers()
        req.wfile.write(data)

    def remove_file(self, body: dict[str, Any]) -> tuple[int, dict[str, Any]]:
        """`POST /files/remove {"task", "id"}`: the removal line, then the bytes go (`files.remove`), under the
        session's file lock; `task` as on `/chat`. With a `thread` and no `task` (`_home_body`), the file of that
        thread of the chat home, under the thread's file lock. With `aemorph` (`_aemorph_body`) and a `thread`, the
        file of that chat of the aemorph, under its file lock; with `aemorph` and no `thread` key, the aemorph's
        document, under the file lock of its documents, and then its text copy goes too (`_drop_text`), under the same
        lock. A body with the key `about` is a `400` first: a question chat has no file of its own."""
        if "about" in body:
            raise console.Refused(400, "remove takes no about")
        task_id, file_id = body.get("task"), body.get("id")
        morph = _aemorph_body(body, "remove")
        home = morph is None and _home_body(body)
        if morph is None and not home and (not isinstance(task_id, str) or not task_id):
            raise console.Refused(400, "remove needs task")
        if not isinstance(file_id, str) or not file_id:
            raise console.Refused(400, "remove needs id")
        if "thread" in body and not chat.valid_thread(body["thread"]):  # a thread reads the session's files
            raise console.Refused(400, THREAD_INVALID)
        if morph is not None:
            self._aemorph_meta(morph)
            thread = body.get("thread")  # no `thread` key: the documents of the aemorph
            with self._file_lock(_store_key(None, thread, morph)):
                try:
                    removed = files.remove(self.root, None, file_id, thread, morph)
                except files.Refused as refused:
                    # A `500` after the removal line (the bytes could not go): the line is the truth, so the
                    # document is gone, and its text copy goes too. Its id was a live one, never a path.
                    if thread is None and refused.status == 500 and self._gone(morph, file_id):
                        self._drop_text(morph, file_id)
                    raise
                if thread is None:
                    self._drop_text(morph, file_id)
                return 200, {"removed": removed}
        if home:
            with self._file_lock(_store_key(None, body["thread"])):
                return 200, {"removed": files.remove(self.root, None, file_id, body["thread"])}
        task = self._chat_task(task_id)
        with self._file_lock(task.id):
            return 200, {"removed": files.remove(self.root, task.id, file_id)}

    def _files_task(self, route: str, query: str) -> Task:
        """The session of a `/files` route's query, as `/chat` checks it: `task` once and not empty, then `thread` when
        it is there (`_query_thread`: a thread reads the session's files, so it changes nothing else), then the
        session."""
        task_id = _query_task(route, query)
        _query_thread(route, query)
        return self._chat_task(task_id)

    def _files_home(self, route: str, query: str) -> tuple[str | None, str | None, str | None]:
        """The store of a `/files` route's query, as (session id, thread, aemorph): with `aemorph` (`_query_aemorph`),
        `(None, <thread>, <aemorph>)`, that chat of the aemorph, the thread checked as `_query_thread` checks it, or
        with no `thread` key `(None, None, <aemorph>)`, the documents of the aemorph; the aemorph must exist
        (`_aemorph_meta`), and its archive mark and its keeper do not stop the route. With no `task` and a `thread`
        (`_home_query`), `(None, <thread>, None)`, that thread of the chat home; else `(<session id>, None, None)`, the
        session as `_files_task` reads it."""
        morph = _query_aemorph(route, query)
        if morph is not None:
            thread = _query_thread(route, query)
            self._aemorph_meta(morph)
            return None, thread, morph
        if _home_query(query):
            return None, _query_thread(route, query), None
        return self._files_task(route, query).id, None, None


def _content_length(req: BaseHTTPRequestHandler) -> int:
    """An upload's stated length: no `Content-Length` is a `411`, one that is not a whole number of bytes a `400`."""
    value = req.headers.get("Content-Length")
    if value is None:
        raise console.Refused(411, "/files needs Content-Length")
    value = value.strip()
    if not (value.isascii() and value.isdigit()):
        raise console.Refused(400, "Content-Length must be a whole number of bytes")
    return int(value)


def _body(req: BaseHTTPRequestHandler, length: int) -> Iterator[bytes]:
    """An upload's body, beside `console._raw_body`: chunks of at most 64 KiB (`files.CHUNK`), up to `length` bytes and
    never past them; each read waits at most `BODY_SECONDS`, and the chunks end early when the client's body does. The
    request is marked once the first read starts, so no refusal drains it (`_drain`)."""
    req.protean_body = True  # type: ignore[attr-defined]
    req.connection.settimeout(BODY_SECONDS)
    left = length
    while left:
        chunk = req.rfile.read(min(files.CHUNK, left))
        if not chunk:
            return
        left -= len(chunk)
        yield chunk


def _query_no_about(route: str, query: str) -> None:
    """A `/files` route takes no `about` (a question chat has no file of its own): a query with an `about` key, of any
    value, is a `400`, before anything is read or written."""
    if "about" in parse_qs(query, keep_blank_values=True):
        raise console.Refused(400, f"{route} takes no about")
