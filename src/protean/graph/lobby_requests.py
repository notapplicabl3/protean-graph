"""The parts of a lobby request that two or more modules of the lobby use: the checks of a query or a body, the key of a
file lock, and their constants.

`graph/lobby.py` and its three route modules (`graph/lobby_files.py`, `graph/lobby_chat.py`, `graph/lobby_aemorph.py`)
import these names from here. No module of the lobby imports `graph/lobby.py`, so each one imports with no cycle.
"""

from __future__ import annotations

from typing import Any
from urllib.parse import parse_qs

from protean.graph import chat, console

TITLE_LIMIT = chat.TITLE_LIMIT  # characters of a session's title or a thread's, its outer white space removed
THREAD_INVALID = "thread is not a valid id"
AEMORPH_INVALID = "aemorph is not a valid id"
AEMORPH = "aemorph"  # with an aemorph id, the in-flight table's and the file lock's key of the chats of that aemorph
META_KEYS = ("title", "pinned", "archived")  # a session's meta, in `state/<task>/meta.json` and on `/sessions`
BODY_SECONDS = 30.0  # how long one read of an upload's body waits for the client
STAGING = ""  # the file lock's key for the staged files (no session id is empty)
HOME = "chat home"  # with a thread id, the file lock's key of that thread of the chat home (a tuple, no session id)


def _meta_change(body: dict[str, Any]) -> dict[str, Any]:
    """The keys of a meta write that are present, checked, in the order of their refusals: none of the three is a
    `400`; a title is a string of at most `TITLE_LIMIT` characters once its outer white space is removed (that form is
    kept; an empty one, or null, is None); `pinned` and `archived` are true or false."""
    if not any(key in body for key in META_KEYS):
        raise console.Refused(400, "meta needs title, pinned or archived")
    change: dict[str, Any] = {}
    if "title" in body:
        title = body["title"]
        if title is not None and not (isinstance(title, str) and len(title.strip()) <= TITLE_LIMIT):
            raise console.Refused(400, f"title must be a string of at most {TITLE_LIMIT} characters")
        change["title"] = (title or "").strip() or None
    for key in ("pinned", "archived"):
        if key in body:
            if not isinstance(body[key], bool):
                raise console.Refused(400, f"{key} must be true or false")
            change[key] = body[key]
    return change


def _valid_aemorph(value: object) -> bool:
    """An aemorph id: a string that matches the thread id pattern (`chat.THREAD_ID`) whole, so an id is always one
    path component, and never `.`, `..` or `main`."""
    return isinstance(value, str) and chat.THREAD_ID.fullmatch(value) is not None


def _home_query(query: str) -> bool:
    """A query of the chat home: it has a `thread` key and no `task` key."""
    params = parse_qs(query, keep_blank_values=True)
    return "task" not in params and "thread" in params


def _home_body(body: dict[str, Any]) -> bool:
    """A body of the chat home: its `task` is absent or null, and its `thread` is present and not null."""
    return body.get("task") is None and body.get("thread") is not None


def _aemorph_body(body: dict[str, Any], route: str) -> str | None:
    """The `aemorph` of a body, the aemorph that a chat belongs to; None when the body has no `aemorph` key. With a
    `task` that is not null it is a `400`, and so is a value that is not an aemorph id (null included). `route` names
    the route in the first refusal (`chat`, `meta`, `remove`)."""
    if AEMORPH not in body:
        return None
    if body.get("task") is not None:
        raise console.Refused(400, f"{route} takes task or aemorph, not both")
    if not _valid_aemorph(body[AEMORPH]):
        raise console.Refused(400, AEMORPH_INVALID)
    return body[AEMORPH]


def _query_aemorph(route: str, query: str) -> str | None:
    """The one `aemorph` value of a query; None when the query has no `aemorph` key. With a `task` key it is a
    `400`, and so is a repeated one and a value that is not an aemorph id, an empty one included."""
    params = parse_qs(query, keep_blank_values=True)
    values = params.get(AEMORPH, [])
    if not values:
        return None
    if "task" in params:
        raise console.Refused(400, f"{route} takes task or aemorph, not both")
    if len(values) > 1:
        raise console.Refused(400, f"{route} takes one aemorph")
    if not _valid_aemorph(values[0]):
        raise console.Refused(400, AEMORPH_INVALID)
    return values[0]


def _store_key(task_id: str | None, thread: str | None, aemorph: str | None = None) -> str | tuple[str, ...]:
    """The key of the file lock of a store: the session's id, `(HOME, <thread>)` for a thread of the chat home,
    `(AEMORPH, <aemorph>, <thread>)` for a chat of an aemorph, `(AEMORPH, <aemorph>)` for the documents of an aemorph,
    else `STAGING`."""
    if task_id is not None:
        return task_id
    if aemorph is not None:
        return (AEMORPH, aemorph) if thread is None else (AEMORPH, aemorph, thread)
    return (HOME, thread) if thread is not None else STAGING


def _query_task(route: str, query: str) -> str:
    """The one `task` value of a query: missing, empty or repeated is a 400."""
    return _query_one(route, query, "task")


def _query_thread(route: str, query: str) -> str | None:
    """The one `thread` value of a query, or None when the query has none (the thread is then `main`): repeated is a
    400, and so is a value that is not a thread id (`chat.valid_thread`), an empty one included."""
    values = parse_qs(query, keep_blank_values=True).get("thread", [])
    if len(values) > 1:
        raise console.Refused(400, f"{route} takes one thread")
    if values and not chat.valid_thread(values[0]):
        raise console.Refused(400, THREAD_INVALID)
    return values[0] if values else None


def _query_one(route: str, query: str, key: str) -> str:
    """The one `key` value of a query: missing, empty or repeated is a 400."""
    values = parse_qs(query, keep_blank_values=True).get(key, [])
    if len(values) > 1:
        raise console.Refused(400, f"{route} takes one {key}")
    if not values or not values[0]:
        raise console.Refused(400, f"{route} needs {key}")
    return values[0]
