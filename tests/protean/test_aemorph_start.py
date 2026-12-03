"""The start of an aemorph from a chat (`POST /aemorphs` with `from`: `_from_chat`, `_start_from` and the move's locks
in `graph/lobby.py`; `move_chat`, `digests` and `discard` in `graph/aemorph.py`; `started_from` in `graph/keeper.py`;
`kept` in `dry.py`; `brain/protean/keeper.md`), `docs/console-api.md` § Aemorphs.

A start from a chat makes the aemorph as a start from scratch does, then moves the thread of the chat home that `from`
names into it as its first chat: one rename of the chat's folder, which counts only when each file has the same
digest after it as before. A move that does not count leaves the chat in its place and leaves no new aemorph. These
tests prove: the move keeps each byte, the chat leaves the chat home's list and shows under the aemorph with its title,
its pin, its files, its question chat and its spend; a failed rename, digests that differ and a link in the folder each
leave the chat in place and no aemorph; a folder that cannot be put back stays in the aemorph and nothing is removed;
each refusal of `from` in its order; the `409` of a chat or a question chat in flight; a held move that no send,
upload, question chat or meta write gets into; the start entry, `from_chat` and the dry keeper's first memory; the
capability; the prompt's lines. The runners are injected, so no model is called; a test waits for a keeper with
`Lobby.wait_keepers` or for an event, never for a fixed time."""

from __future__ import annotations

import hashlib
import http.client
import json
import os
import shutil
import threading
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any, Self

import pytest

from protean import dry
from protean.dry import CHAT_REPLY, CHAT_TITLE, KEPT_WHY, REPO, ScriptedRunner
from protean.graph import aemorph as aemorphs
from protean.graph import chat, lobby
from protean.runner import RunResult
from protean.state import Root

X = "x0000000-0001"  # the chat of the chat home that a start moves, ids as a client makes them
Y = "y0000000-0002"
Q = "q0000000-0001"  # a question chat about X
UNKNOWN = "u0000000-0000"  # a thread id that no chat of the chat home has
ABOUT = "Help me with the homework of algebra."
TITLE = "Homework 6, typed"
VIEW_KEYS = ["id", "name", "pinned", "archived", "created", "last", "chats", "state", "about", "instructions",
             "memory", "bounds", "keeper_usd", "log"]
MESSAGE_KEYS = ["operator", "aemorph", "instructions", "memory", "bounds", "chats", "exchange", "from_chat", "steer",
                "log"]
NULLS = json.dumps({"instructions": None, "memory": None, "why": "No change."})
IN_FLIGHT = {"ok": False, "error": "a chat is in flight"}


class Keeper:
    """A keeper runner that answers two nulls at $0.01 and records each call."""

    def __init__(self) -> None:
        self.calls: list[tuple[list[str], str | None, Path, int]] = []

    def __call__(self, argv: list[str], stdin: str | None, cwd: Path, timeout: int) -> RunResult:
        self.calls.append((argv, stdin, cwd, timeout))
        return RunResult(0, json.dumps({"type": "result", "is_error": False, "session_id": "k-1",
                                        "total_cost_usd": 0.01, "result": NULLS}), "")

    def messages(self) -> list[dict[str, Any]]:
        return [json.loads(stdin) for _, stdin, _, _ in self.calls]


class Held:
    """A chat runner that holds each call whose question starts with `hold` until `release` is set (10 s at most),
    and answers each call with the fixed reply at $0.01. `held(n)` is true once `n` calls are held at one time."""

    streams_lines = True

    def __init__(self) -> None:
        self.release, self.changed, self.out = threading.Event(), threading.Condition(), 0

    def __call__(self, argv: list[str], stdin: str | None, cwd: Path, timeout: int,
                 on_line: Callable[[str], None] | None = None) -> RunResult:
        if json.loads(stdin or "{}")["ask"].startswith("hold"):
            with self.changed:
                self.out += 1
                self.changed.notify_all()
            try:
                if not self.release.wait(10):
                    raise RuntimeError("the test never released the call")
            finally:
                with self.changed:
                    self.out -= 1
        return RunResult(0, json.dumps(dry.CHATTED), "")

    def held(self, count: int) -> bool:
        with self.changed:
            return self.changed.wait_for(lambda: self.out >= count, 10)


class Noted:
    """A lock that sets `reached` when a caller comes to it, then takes the lock that it wraps."""

    def __init__(self, inner: Any, reached: threading.Event) -> None:
        self.inner, self.reached = inner, reached

    def __enter__(self) -> Self:
        self.reached.set()
        self.inner.acquire()
        return self

    def __exit__(self, *exc: object) -> None:
        self.inner.release()


@pytest.fixture
def served(root: Root) -> Iterator[Callable[..., lobby.Lobby]]:
    """A lobby on `root` with the chat prompts and the keeper's, the chat runner `runner` (a `ScriptedRunner`, which
    answers each chat with the fixed reply at $0.01) and the keeper runner `keeper` (a `Keeper`), closed after the
    test; its spawn refuses."""
    opened: list[lobby.Lobby] = []

    def no_spawn(argv: list[str], **kwargs: Any) -> Any:
        raise AssertionError(f"a start test spawned a brain: {argv}")

    def start(runner: Any = None, keeper: Any = None) -> lobby.Lobby:
        root.path.mkdir(parents=True, exist_ok=True)
        for prompt in (root.chat_prompt, root.chat_home_prompt, root.chat_about_prompt, root.chat_aemorph_prompt):
            prompt.write_text("# chat prompt\n")
        root.keeper_prompt.write_text("# keeper prompt\n")
        root.voice_prompt.write_text("# voice part\n")
        desk = lobby.Lobby(root, spawn=no_spawn, echo=lambda _: None,
                           runner=ScriptedRunner([], []) if runner is None else runner,
                           keeper=Keeper() if keeper is None else keeper)
        desk.start()
        opened.append(desk)
        return desk

    yield start
    for desk in opened:
        desk.close()


def _raw(desk: lobby.Lobby, method: str, path: str, data: bytes | None = None) -> tuple[int, str | None, bytes]:
    host, port = desk.address
    conn = http.client.HTTPConnection(host, port, timeout=30)
    try:
        conn.request(method, path, body=data, headers={"Authorization": f"Bearer {desk.token}"})
        resp = conn.getresponse()
        return resp.status, resp.getheader("Content-Type"), resp.read()
    finally:
        conn.close()


def _json(desk: lobby.Lobby, method: str, path: str, body: dict | None = None) -> tuple[int, dict]:
    status, _, raw = _raw(desk, method, path, None if body is None else json.dumps(body).encode())
    return status, json.loads(raw)


def _start(desk: lobby.Lobby, source: Any = X, name: str = "Algebra course", about: str = ABOUT) -> tuple[int, dict]:
    """One `POST /aemorphs` with `from`; it does not wait for the keeper."""
    return _json(desk, "POST", "/aemorphs", {"name": name, "about": about, "from": source})


def _home(desk: lobby.Lobby, text: str, thread: str = X) -> tuple[int, dict]:
    return _json(desk, "POST", "/chat", {"thread": thread, "text": text})


def _ask(desk: lobby.Lobby, text: str, thread: str = Q, about: str = X) -> tuple[int, dict]:
    return _json(desk, "POST", "/chat", {"about": about, "thread": thread, "text": text})


def _upload(desk: lobby.Lobby, query: str, data: bytes) -> tuple[int, dict]:
    status, _, raw = _raw(desk, "POST", f"/files?{query}", data)
    return status, json.loads(raw)


def _listed(desk: lobby.Lobby, query: str = "") -> list[dict]:
    status, body = _json(desk, "GET", f"/chat/threads{query}")
    assert status == 200 and set(body) == {"threads", "chat_max_usd"}, body
    return body["threads"]


def _digests(folder: Path) -> dict[str, str]:
    """The SHA-256 of each regular file under `folder`, by its path in the folder; the question chats included."""
    found = {}
    for where, _, names in os.walk(folder):
        for name in names:
            path = Path(where) / name
            found[str(path.relative_to(folder))] = hashlib.sha256(path.read_bytes()).hexdigest()
    return found


def _log(root: Root, aemorph: str) -> list[dict]:
    return [json.loads(line) for line in root.aemorph_log_file(aemorph).read_text().splitlines()]


def _chat(desk: lobby.Lobby, thread: str = X) -> None:
    """A chat of the chat home with a transcript (two exchanges), a meta file with a typed title and a pin, two
    files and one question chat (`Q`) that holds an exchange."""
    assert _home(desk, "What is HW6 about?", thread)[0] == 200
    assert _upload(desk, f"thread={thread}&name=hw6.pdf", b"%PDF-1.4 the sheet of HW6\n")[0] == 200
    assert _upload(desk, f"thread={thread}&name=notes.txt", "My notes: café, naïve, ✓\r\n".encode())[0] == 200
    assert _home(desk, "And problem 3?", thread)[0] == 200
    assert _json(desk, "POST", "/chat/thread/meta", {"thread": thread, "title": TITLE, "pinned": True})[0] == 200
    assert _ask(desk, "What did I ask first?", Q, thread)[0] == 200


def _refused(got: tuple[int, dict], status: int, error: str) -> None:
    assert got == (status, {"ok": False, "error": error})


def _no_aemorph(desk: lobby.Lobby, root: Root) -> None:
    """No aemorph is listed, and no folder is left under `state/lobby/aemorphs/`."""
    assert _json(desk, "GET", "/aemorphs") == (200, {"aemorphs": []})
    assert not root.aemorphs_dir.exists() or os.listdir(root.aemorphs_dir) == []


# --- check 9: the move keeps each byte ---


def test_a_start_from_a_chat_moves_it_whole_and_the_chat_home_lists_it_no_more(root: Root, served):
    kept = Keeper()
    desk = served(keeper=kept)
    _chat(desk)
    _chat(desk, Y)  # a second chat of the chat home, which stays
    old = root.thread_dir(None, X)
    before, listed = _digests(old), {entry["id"]: entry for entry in _listed(desk)}
    assert set(before) == {"chat.jsonl", "meta.json", "files.jsonl", "files/f1-hw6.pdf", "files/f2-notes.txt",
                           f"threads/{Q}/chat.jsonl"}
    assert set(listed) == {X, Y}
    status, made = _start(desk)
    assert status == 200, made
    aemorph = made["id"]
    assert list(made) == [*VIEW_KEYS, "moved"] and made["moved"] == X
    assert (made["chats"], made["state"], made["last"]) == (1, "updating", listed[X]["last"])
    assert desk.wait_keepers(10)
    new = root.thread_dir(None, X, aemorph=aemorph)
    assert new == root.aemorph_dir(aemorph) / "chats" / X
    assert _digests(new) == before  # each file at the new place has its digest of before
    assert not os.path.lexists(old)
    assert [entry["id"] for entry in _listed(desk)] == [Y]  # the chat home lists the chat no more
    assert _listed(desk, f"?aemorph={aemorph}") == [{**listed[X], "title": TITLE, "title_source": "operator",
                                                    "pinned": True}]
    assert _listed(desk, f"?aemorph={aemorph}")[0]["chat_usd"] == 0.02  # its spend so far stays its own
    (question,) = _listed(desk, f"?aemorph={aemorph}&about={X}")
    assert question["id"] == Q and question["turns"] == 2
    status, page = _json(desk, "GET", f"/chat?aemorph={aemorph}&about={X}&thread={Q}")
    assert status == 200 and [turn["text"] for turn in page["turns"]] == ["What did I ask first?", CHAT_REPLY]
    _refused(_json(desk, "GET", f"/chat/threads?about={X}"), 404, f"no chat {X}")
    shown = _json(desk, "GET", f"/files?aemorph={aemorph}&thread={X}")[1]["files"]
    assert [(record["id"], record["name"]) for record in shown] == [("f1", "hw6.pdf"), ("f2", "notes.txt")]
    assert _raw(desk, "GET", f"/files/content?aemorph={aemorph}&thread={X}&id=f2")[2] == \
        "My notes: café, naïve, ✓\r\n".encode()
    assert _log(root, aemorph)[0]["chat"] == X and len(kept.calls) == 1
    # A send to the chat in the aemorph works, and keeps each line of before.
    transcript = (new / "chat.jsonl").read_bytes()
    status, answer = _json(desk, "POST", "/chat", {"aemorph": aemorph, "thread": X, "text": "And problem 4?"})
    assert status == 200 and (answer["reply"], answer["chat_usd"]) == (CHAT_REPLY, 0.03)
    assert desk.wait_keepers(10)
    grown = (new / "chat.jsonl").read_bytes()
    assert grown.startswith(transcript) and grown.count(b"\n") == transcript.count(b"\n") + 2
    moved = _digests(new)
    # A send to its old place in the chat home starts a new empty thread there, with no byte of the old one.
    assert _home(desk, "A new chat with an old id.")[1]["chat_usd"] == 0.01
    assert sorted(os.listdir(old)) == ["chat.jsonl"]
    assert [turn["text"] for turn in chat.read(root, None, X)] == ["A new chat with an old id.", CHAT_REPLY]
    assert not any(question in (old / "chat.jsonl").read_bytes() for question in (b"HW6", b"problem 3", b"problem 4"))
    assert {entry["id"]: (entry["title"], entry["pinned"], entry["turns"]) for entry in _listed(desk)} == {
        X: ("A new chat with an old id.", False, 2), Y: (listed[Y]["title"], True, 4)}
    assert _digests(new) == moved  # the send in the chat home wrote nothing into the aemorph


def test_a_start_with_no_from_answers_as_before_and_its_start_entry_names_no_chat(root: Root, served):
    kept = Keeper()
    desk = served(keeper=kept)
    status, made = _json(desk, "POST", "/aemorphs", {"name": "Algebra course", "about": ABOUT})
    assert status == 200 and list(made) == VIEW_KEYS and "moved" not in made
    assert desk.wait_keepers(10)
    assert _log(root, made["id"])[0]["chat"] is None
    assert kept.messages()[0]["from_chat"] is None


# --- check 9: a failed move leaves the chat in place ---


def test_a_failed_rename_answers_500_and_leaves_the_chat_in_place_and_no_aemorph(root: Root, served,
                                                                                 monkeypatch: pytest.MonkeyPatch):
    kept = Keeper()
    desk = served(keeper=kept)
    _chat(desk)
    old = root.thread_dir(None, X)
    before, listed = _digests(old), _listed(desk)
    rename, tried = os.rename, []

    def failing(source: Any, target: Any) -> None:
        tried.append((Path(source), Path(target)))
        if Path(source) == old:
            raise OSError(5, "the disk said no")
        rename(source, target)

    monkeypatch.setattr(os, "rename", failing)
    _refused(_start(desk), 500, f"chat {X} did not move: the rename failed: [Errno 5] the disk said no")
    assert tried == [(old, root.thread_dir(None, X, aemorph=tried[0][1].parent.parent.name))]
    assert _digests(old) == before and _listed(desk) == listed
    _no_aemorph(desk, root)
    assert desk.wait_keepers(10) and kept.calls == []  # no keeper call
    assert desk._flights == {} and desk._moving == set()  # the slot and the mark are free
    monkeypatch.setattr(os, "rename", rename)
    assert _home(desk, "Still here?")[0] == 200  # the chat works in its place
    assert _start(desk)[0] == 200  # and a later start moves it


def test_digests_that_differ_after_the_rename_put_the_folder_back_and_leave_no_aemorph(
        root: Root, served, monkeypatch: pytest.MonkeyPatch):
    kept = Keeper()
    desk = served(keeper=kept)
    _chat(desk)
    old = root.thread_dir(None, X)
    before, listed = _digests(old), _listed(desk)
    real, seen = aemorphs.digests, []

    def differ(folder: Path) -> dict[str, str]:
        found = real(folder)
        seen.append(Path(folder))
        return {**found, "chat.jsonl": "0" * 64} if len(seen) == 2 else found

    rename, renamed = os.rename, []

    def recorded(source: Any, target: Any) -> None:
        renamed.append((Path(source), Path(target)))
        rename(source, target)

    monkeypatch.setattr(aemorphs, "digests", differ)
    monkeypatch.setattr(os, "rename", recorded)
    _refused(_start(desk), 500,
             f"chat {X} did not move: the digests of its files differ after the rename; it is back in its place")
    new = seen[1]
    assert seen == [old, new] and new.parent.name == "chats"
    assert renamed == [(old, new), (new, old)]  # one rename there, and one back
    assert _digests(old) == before and _listed(desk) == listed  # each digest as before
    _no_aemorph(desk, root)
    assert desk.wait_keepers(10) and kept.calls == []


def test_a_link_in_the_chat_s_folder_refuses_the_move_before_any_rename(root: Root, served, tmp_path: Path,
                                                                        monkeypatch: pytest.MonkeyPatch):
    desk = served()
    _chat(desk)
    old = root.thread_dir(None, X)
    outside = tmp_path / "outside.txt"
    outside.write_text("Not a file of the chat.\n")
    os.symlink(outside, old / "files" / "link.txt")
    before, listed = _digests(old), _listed(desk)
    renamed: list[Any] = []
    monkeypatch.setattr(os, "rename", lambda *args: renamed.append(args))
    _refused(_start(desk), 500, f"chat {X} did not move: files/link.txt in its folder is a link")
    assert renamed == []  # refused before any rename
    assert _digests(old) == before and _listed(desk) == listed
    assert os.path.islink(old / "files" / "link.txt")  # the move deletes no entry of the chat
    _no_aemorph(desk, root)


def test_a_folder_that_cannot_be_put_back_stays_in_the_aemorph_and_nothing_is_removed(
        root: Root, served, monkeypatch: pytest.MonkeyPatch):
    kept = Keeper()
    desk = served(keeper=kept)
    _chat(desk)
    old = root.thread_dir(None, X)
    before = _digests(old)
    real, seen = aemorphs.digests, []

    def differ(folder: Path) -> dict[str, str]:
        seen.append(Path(folder))
        return {} if len(seen) == 2 else real(folder)

    rename = os.rename

    def no_way_back(source: Any, target: Any) -> None:
        if Path(target) == old:
            raise OSError(5, "the disk said no")
        rename(source, target)

    monkeypatch.setattr(aemorphs, "digests", differ)
    monkeypatch.setattr(os, "rename", no_way_back)
    new = None

    status, body = _start(desk)
    new = seen[1]
    assert (status, body) == (500, {"ok": False, "error": (
        f"chat {X} moved, but the digests of its files differ after the rename, and it could not be put back: "
        f"[Errno 5] the disk said no; its folder is now {new.absolute()}")})
    assert _digests(new) == before and not os.path.lexists(old)  # the chat is whole, where the answer says
    made = new.parent.parent.name  # nothing is removed, and the move did not count: no meta file, so no list shows it
    assert new == root.thread_dir(None, X, aemorph=made) and not root.aemorph_meta_file(made).exists()
    assert _json(desk, "GET", "/aemorphs") == (200, {"aemorphs": []})
    assert desk.wait_keepers(10) and kept.calls == [] and len(_log(root, made)) == 1


# --- the refusals, the 409 and a held move ---


def test_each_refusal_of_from_comes_in_its_order_and_writes_nothing(root: Root, served):
    desk = served()
    _chat(desk)
    assert _upload(desk, f"thread={Y}&name=draft.txt", b"A file of a thread with no turn.\n")[0] == 200
    home = root.threads_dir(None)
    before = _digests(home)

    def refused(body: dict, status: int, error: str) -> None:
        _refused(_json(desk, "POST", "/aemorphs", body), status, error)

    refused({"name": "", "about": "", "from": "bad"}, 400, "name must be a string of 1 to 50 characters")
    refused({"name": "A", "about": " ", "from": "bad"}, 400, "about must be a non-empty string")
    refused({"name": "A", "about": "x" * 6001, "from": X}, 400,
            "about is longer than 6000 characters, the bound of the instructions")
    for bad in (None, 5, "", "bad", "Main", "../abcdefgh", "a" * 41, [X], {"id": X}):
        refused({"name": "A", "about": ABOUT, "from": bad}, 400, "from is not a valid id")
    refused({"name": "A", "about": ABOUT, "from": UNKNOWN}, 404, f"no chat {UNKNOWN}")
    refused({"name": "A", "about": ABOUT, "from": Y}, 404, f"no chat {Y}")  # a folder with no turn
    refused({"name": "A", "about": ABOUT, "from": "main"}, 404, "no chat main")
    assert _raw(desk, "POST", "/aemorphs", b"[1]")[0] == 400
    assert not root.aemorphs_dir.exists()  # a refusal writes nothing
    assert _digests(home) == before


def test_about_over_the_bound_of_the_instructions_is_the_400_with_from_and_nothing_moves(root: Root, served):
    """A fix of leg B1: with `from` too, `about` is held to the bound of the instructions that it becomes."""
    desk = served()
    _chat(desk)
    old = root.thread_dir(None, X)
    before = _digests(old)
    _refused(_start(desk, about="x" * 6001), 400, "about is longer than 6000 characters, the bound of the instructions")
    assert not root.aemorphs_dir.exists() and _digests(old) == before  # nothing is written, and the chat stays
    status, made = _start(desk, about="y" * 6000)  # the bound itself passes
    assert status == 200 and made["moved"] == X and made["instructions"] == "y" * 6000
    assert desk.wait_keepers(10)


def test_a_start_while_the_chat_or_a_question_chat_about_it_is_in_flight_is_the_409(root: Root, served):
    held = Held()
    desk = served(held)
    _chat(desk)
    before = _digests(root.thread_dir(None, X))
    for send in (lambda: _home(desk, "hold the chat"), lambda: _ask(desk, "hold a question", "r0000000-0002")):
        answers: list[tuple[int, dict]] = []
        worker = threading.Thread(target=lambda send=send: answers.append(send()))  # noqa: B023 - this pass joins it
        worker.start()
        try:
            assert held.held(1)
            assert _start(desk) == (409, IN_FLIGHT)
        finally:
            held.release.set()
            worker.join(10)
        held.release.clear()
        assert answers[0][0] == 200
    assert not root.aemorphs_dir.exists()
    grown = _digests(root.thread_dir(None, X))
    assert grown["files/f1-hw6.pdf"] == before["files/f1-hw6.pdf"]  # the refusals wrote nothing
    assert desk._flights == {} and desk._moving == set()
    status, made = _start(desk)
    assert status == 200 and made["moved"] == X
    assert desk.wait_keepers(10)


def test_no_send_upload_question_chat_or_meta_write_gets_into_a_held_move(root: Root, served,
                                                                          monkeypatch: pytest.MonkeyPatch):
    desk = served()
    _chat(desk)
    old = root.thread_dir(None, X)
    before = _digests(old)
    real, entered, release, calls = aemorphs.digests, threading.Event(), threading.Event(), [0]

    def holding(folder: Path) -> dict[str, str]:
        calls[0] += 1
        if calls[0] == 1:  # the digests of before: the move holds its locks here
            entered.set()
            if not release.wait(10):
                raise RuntimeError("the test never released the move")
        return real(folder)

    monkeypatch.setattr(aemorphs, "digests", holding)
    got: dict[str, tuple[int, dict]] = {}
    mover = threading.Thread(target=lambda: got.update(start=_start(desk)))
    mover.start()
    workers = [mover]
    try:
        assert entered.wait(10)
        file_reached, meta_reached = threading.Event(), threading.Event()
        file_lock, meta_lock = desk._file_lock, desk._thread_meta_writing
        monkeypatch.setattr(desk, "_file_lock", lambda key: Noted(file_lock(key), file_reached)
                            if key == (lobby.HOME, X) else file_lock(key))
        monkeypatch.setattr(desk, "_thread_meta_writing", Noted(meta_lock, meta_reached))
        assert _home(desk, "A send during the move.") == (409, IN_FLIGHT)
        assert _ask(desk, "A question chat during the move.") == (409, IN_FLIGHT)
        assert _ask(desk, "A new question chat during the move.", "r0000000-0002") == (409, IN_FLIGHT)
        assert {entry["id"]: entry["state"] for entry in _listed(desk)} == {X: "asking"}
        upload = threading.Thread(target=lambda: got.update(upload=_upload(desk, f"thread={X}&name=late.txt",
                                                                          b"Sent during the move.\n")))
        meta = threading.Thread(target=lambda: got.update(meta=_json(desk, "POST", "/chat/thread/meta",
                                                                     {"thread": X, "title": "Too late"})))
        for worker in (upload, meta):
            worker.start()
            workers.append(worker)
        assert file_reached.wait(10) and meta_reached.wait(10)  # each waits for its lock, which the move holds
        assert _digests(old) == before and "upload" not in got and "meta" not in got
    finally:
        release.set()
        for worker in workers:
            worker.join(10)
    assert got["start"][0] == 200
    aemorph = got["start"][1]["id"]
    assert _digests(root.thread_dir(None, X, aemorph=aemorph)) == before  # nothing got into the moved folder
    assert got["meta"] == (404, {"ok": False, "error": f"no thread {X}"})  # under its lock, the chat had moved
    assert got["upload"][0] == 200  # it waited, then made a new folder of the chat home with no turn
    assert sorted(os.listdir(old)) == ["files", "files.jsonl"] and os.listdir(old / "files") == ["f1-late.txt"]
    assert _listed(desk) == [] and desk._moving == set()
    assert desk.wait_keepers(10)


def _held_move(monkeypatch: pytest.MonkeyPatch) -> tuple[threading.Event, threading.Event]:
    """Hold the move at its first digests, where the start holds its locks and the folder of the new aemorph is made:
    (`entered`, set once the move is held; `release`, which the test sets to let it go)."""
    real, entered, release, calls = aemorphs.digests, threading.Event(), threading.Event(), [0]

    def holding(folder: Path) -> dict[str, str]:
        calls[0] += 1
        if calls[0] == 1:
            entered.set()
            if not release.wait(10):
                raise RuntimeError("the test never released the move")
        return real(folder)

    monkeypatch.setattr(aemorphs, "digests", holding)
    return entered, release


def test_the_new_aemorph_is_known_to_no_route_until_its_move_counts(root: Root, served,
                                                                     monkeypatch: pytest.MonkeyPatch):
    """A fix of leg B3: the meta file of an aemorph that starts from a chat is written only once the move counts, so
    no send, upload or question chat gets into its new place while the move runs, and no list shows it."""
    desk = served()
    _chat(desk)
    before = _digests(root.thread_dir(None, X))
    entered, release = _held_move(monkeypatch)
    got: dict[str, tuple[int, dict]] = {}
    mover = threading.Thread(target=lambda: got.update(start=_start(desk)))
    mover.start()
    try:
        assert entered.wait(10)
        (made,) = os.listdir(root.aemorphs_dir)  # the folder of the new aemorph
        unknown = (404, {"ok": False, "error": f"no aemorph {made}"})
        sent = {"aemorph": made, "thread": X, "text": "A send during the move."}
        assert _json(desk, "POST", "/chat", sent) == unknown
        assert _upload(desk, f"aemorph={made}&thread={X}&name=late.txt", b"Sent during the move.\n") == unknown
        assert _json(desk, "POST", "/chat", {"aemorph": made, "about": X, "thread": Q,
                                             "text": "A question chat during the move."}) == unknown
        assert _json(desk, "GET", "/aemorphs") == (200, {"aemorphs": []})
        assert _json(desk, "GET", f"/aemorph?id={made}") == unknown
        assert not root.aemorph_meta_file(made).exists() and not root.threads_dir(None, aemorph=made).exists()
    finally:
        release.set()
        mover.join(10)
    assert got["start"][0] == 200 and got["start"][1]["id"] == made, got
    assert desk.wait_keepers(10)
    assert _digests(root.thread_dir(None, X, aemorph=made)) == before  # nothing got into the new place
    assert [entry["id"] for entry in _json(desk, "GET", "/aemorphs")[1]["aemorphs"]] == [made]
    assert _json(desk, "POST", "/chat", {"aemorph": made, "thread": X, "text": "A send after the move."})[0] == 200
    assert _upload(desk, f"aemorph={made}&thread={X}&name=late.txt", b"Sent after the move.\n")[0] == 200
    assert _json(desk, "POST", "/chat", {"aemorph": made, "about": X, "thread": Q,
                                         "text": "A question chat after the move."})[0] == 200
    assert desk.wait_keepers(10)


def test_a_send_during_a_move_that_fails_is_the_404_and_no_folder_of_the_new_aemorph_stays(
        root: Root, served, monkeypatch: pytest.MonkeyPatch):
    kept = Keeper()
    desk = served(keeper=kept)
    _chat(desk)
    old = root.thread_dir(None, X)
    before, listed = _digests(old), _listed(desk)
    entered, release = _held_move(monkeypatch)
    rename = os.rename

    def failing(source: Any, target: Any) -> None:
        if Path(source) == old:
            raise OSError(5, "the disk said no")
        rename(source, target)

    monkeypatch.setattr(os, "rename", failing)
    got: dict[str, tuple[int, dict]] = {}
    mover = threading.Thread(target=lambda: got.update(start=_start(desk)))
    mover.start()
    try:
        assert entered.wait(10)
        (made,) = os.listdir(root.aemorphs_dir)
        assert _json(desk, "POST", "/chat", {"aemorph": made, "thread": X, "text": "A send during the move."}) == (
            404, {"ok": False, "error": f"no aemorph {made}"})
    finally:
        release.set()
        mover.join(10)
    _refused(got["start"], 500, f"chat {X} did not move: the rename failed: [Errno 5] the disk said no")
    assert not os.path.lexists(root.aemorph_dir(made))  # no folder of the new aemorph
    _no_aemorph(desk, root)
    assert _digests(old) == before and _listed(desk) == listed  # the chat is in its place, each file as before
    assert desk.wait_keepers(10) and kept.calls == []


# --- the keeper's first call, the dry keeper, the capability and the prompt ---


def test_the_keeper_s_first_call_holds_from_chat_and_the_start_entry_names_the_chat(root: Root, served):
    kept = Keeper()
    desk = served(keeper=kept)
    for n in range(31):  # 62 turns, and one failed seat turn among them: 63 lines
        chat.append(root, None, chat.operator_turn(f"Question {n}."), X)
        if n == 20:
            chat.append(root, None, chat.failed_turn("timed_out", 0.5), X)
        chat.append(root, None, chat.seat_turn(f"Answer {n}.", None, 0.01), X)
    assert _json(desk, "POST", "/chat/thread/meta", {"thread": X, "title": TITLE})[0] == 200
    turns = chat.read(root, None, X)
    status, made = _start(desk)
    assert status == 200 and made["moved"] == X
    assert desk.wait_keepers(10)
    aemorph = made["id"]
    (message,) = kept.messages()
    assert list(message) == MESSAGE_KEYS and message["exchange"] is None
    origin = message["from_chat"]
    assert list(origin) == ["id", "title", "turns", "lines"]
    assert (origin["id"], origin["title"], origin["lines"]) == (X, TITLE, 63)
    assert origin["turns"] == chat.sent(turns) and len(origin["turns"]) == 50
    assert origin["turns"][-1]["text"] == "Answer 30." and all(turn["text"] for turn in origin["turns"])
    assert [chat_["id"] for chat_ in message["chats"]] == [X]
    start, written = _log(root, aemorph)
    assert (start["who"], start["kind"], start["chat"], start["turn"]) == ("operator", "start", X, None)
    assert (written["who"], written["kind"], written["chat"]) == ("keeper", "start", None)
    assert _json(desk, "POST", "/chat", {"aemorph": aemorph, "thread": X, "text": "One more."})[0] == 200
    assert desk.wait_keepers(10)
    assert kept.messages()[-1]["from_chat"] is None and kept.messages()[-1]["exchange"]["chat"] == X
    assert _json(desk, "POST", "/aemorphs", {"name": "From scratch", "about": ABOUT})[0] == 200
    assert desk.wait_keepers(10)
    assert kept.messages()[-1]["from_chat"] is None and kept.messages()[-1]["exchange"] is None


def test_the_dry_keeper_writes_the_first_memory_with_a_pointer_to_the_moved_chat(root: Root):
    """The lobby as `protean lobby --dry` makes it: one `ScriptedRunner` with `titled`, for the chat seat and the
    keeper, on a root seeded as `protean dry` seeds one."""
    root.path.mkdir(parents=True)
    for name in dry.SEED_FILES:
        shutil.copy2(REPO / "brain" / "protean" / name, root.path / name)
    desk = lobby.Lobby(root, runner=ScriptedRunner([], [], titled=True))
    desk.start()
    try:
        assert _home(desk, "What is a group?")[0] == 200
        status, made = _start(desk, about="Help me with algebra.")
        assert status == 200 and made["moved"] == X
        assert desk.wait_keepers(10)
        aemorph = made["id"]
        assert root.aemorph_instructions_file(aemorph).read_text() == "About: Help me with algebra."
        assert root.aemorph_memory_file(aemorph).read_text() == f"- {CHAT_TITLE} [[{X}#2]]\n"
        view = _json(desk, "GET", f"/aemorph?id={aemorph}")[1]
        assert view["log"][0]["why"] == KEPT_WHY and view["log"][0]["changed"] == ["instructions", "memory"]
    finally:
        desk.close()
    seen = {"aemorph": {"name": "A", "about": "B."}, "exchange": None,
            "from_chat": {"id": X, "title": "Homework", "turns": [], "lines": 7}}
    assert json.loads(dry.kept(json.dumps(seen))["result"]) == {
        "instructions": "About: B.", "memory": f"- Homework [[{X}#7]]\n", "why": KEPT_WHY}
    assert json.loads(dry.kept(json.dumps({**seen, "from_chat": None}))["result"])["memory"] is None


def test_sessions_lists_aemorph_from_after_aemorph_keeper(root: Root, served):
    capabilities = _json(served(), "GET", "/sessions")[1]["capabilities"]
    assert capabilities == list(lobby.CAPABILITIES)
    assert capabilities.index("aemorph_from") == capabilities.index("aemorph_keeper") + 1


def test_the_keeper_prompt_says_what_it_writes_at_a_start_from_a_chat():
    text = (REPO / "brain" / "protean" / "keeper.md").read_text(encoding="utf-8")
    for sentence in ("- `from_chat`: the chat that the aemorph starts from, or null.",
                     "`lines` is the number of lines in the file of that chat, so its last line is line `lines`.",
                     "`from_chat` is null after an exchange, and at a start from scratch.",
                     ("When `from_chat` is not null, the aemorph starts from that chat. This rule replaces the rule "
                     "above for the memory:"),
                     ("- Write the first instructions from `about` and from that chat: who the chat seat should be, "
                     "how the operator wants answers, and what the work is about."),
                     ("- Write the first memory: the current focus, the open work, the facts and the decisions that "
                     "the operator gave, and one line for that chat with its pointers. Write each pointer as "
                     "`[[<chat id>#<line>]]`, with the id of that chat."),
                     "- The part \"The memory is an index\" holds for the first memory too."):
        assert sentence in text, sentence
