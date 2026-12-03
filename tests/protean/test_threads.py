"""Chat threads of a session (`graph/chat.py`, the chat routes of `graph/lobby.py`), `docs/console-api.md` § Chat.

A thread is one chat conversation with its own transcript and its own context. The session's `chat.jsonl` is its
thread `main`, read and appended in place. These tests prove: the old file lists as one thread `main` with every turn,
and its bytes stay the same after a read, a list and a meta write; a call in one thread sends no turn of another
thread; the chat cap is the cap of one thread, and a failed call counts in its own thread only; two threads of one
session run at one time, and each transcript holds its own turns; a second send in one thread is still the `409`; the
refusals of a bad id, an archived thread and a thread with no turn; the list, the meta route and the capability. The
runner is injected (`ScriptedRunner`), so no model is called."""

from __future__ import annotations

import hashlib
import http.client
import json
import os
import stat
import threading
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any
from urllib.parse import quote

import pytest

from protean import state
from protean.dry import CHAT_REPLY, CHAT_THINK, ScriptedRunner
from protean.graph import chat, files, lobby
from protean.graph.budget import Caps
from protean.runner import RunResult
from protean.state import Root, Task, save

TASK_ID = "task-20261119T100000"
A = "a0000000-0001"  # two thread ids as a client makes them
B = "b0000000-0002"
OWN = object()  # the lobby's own token
ENTRY_KEYS = {"id", "title", "title_source", "created", "last", "turns", "pinned", "archived", "chat_usd", "state"}
# A session's `chat.jsonl` as a run before threads left it: six turns, with a failed seat turn and a question that
# names a file, each line written as `chat.append` writes one.
OLD_TURNS = [
    {"when": "2026-11-12T09:00:00+00:00", "who": "operator", "text": "What did u-1 deliver?\nAnd where is it?",
     "think": None, "cost_usd": None},
    {"when": "2026-11-12T09:00:09+00:00", "who": "seat", "text": "It wrote a.txt at the root.", "think": None,
     "cost_usd": 0.12},
    {"when": "2026-11-12T09:01:00+00:00", "who": "operator", "text": "Why not b.txt?", "think": None,
     "cost_usd": None},
    {"when": "2026-11-12T09:01:30+00:00", "who": "seat", "text": None, "think": None, "cost_usd": 0.5,
     "error": "timed_out"},
    {"when": "2026-11-12T09:02:00+00:00", "who": "operator", "text": "Read the brief and say what it asks.",
     "think": None, "cost_usd": None, "files": ["f1"]},
    {"when": "2026-11-12T09:02:20+00:00", "who": "seat", "text": "The brief asks for b.txt.",
     "think": "Add b.txt at the root.", "cost_usd": 0.2},
]
OLD = "".join(json.dumps(turn) + "\n" for turn in OLD_TURNS).encode("utf-8")
BAD_IDS = ["", "Main", "MAIN", "main ", "abcdefg", "-abcdefgh", "a" * 41, "abcd_efgh", "abcd.efgh", "../abcdefgh",
           "abcdefgh/x", "abcdéfgh", "abcdefgh\n", "ABCDEFGH"]
GOOD_IDS = ["main", "abcdefgh", "0-------", "a" * 40, "c0ffee00-1111-2222-3333-444455556666"]


@pytest.fixture
def served(root: Root) -> Iterator[Callable[..., lobby.Lobby]]:
    """A lobby on `root` with the chat prompt and an injected runner, closed after the test; its spawn refuses."""
    opened: list[lobby.Lobby] = []

    def no_spawn(argv: list[str], **kwargs: Any) -> Any:
        raise AssertionError(f"a thread test spawned a brain: {argv}")

    def start(runner: Any = None) -> lobby.Lobby:
        root.path.mkdir(parents=True, exist_ok=True)
        root.chat_prompt.write_text("# chat prompt\n")
        root.voice_prompt.write_text("# voice part\n")
        desk = lobby.Lobby(root, spawn=no_spawn, echo=lambda _: None,
                           runner=ScriptedRunner([], []) if runner is None else runner)
        desk.start()
        opened.append(desk)
        return desk

    yield start
    for desk in opened:
        desk.close()


def _raw(desk: lobby.Lobby, method: str, path: str, data: bytes | None = None, token: object = OWN
         ) -> tuple[int, str | None, bytes]:
    host, port = desk.address
    conn = http.client.HTTPConnection(host, port, timeout=30)
    headers = {} if token is None else {"Authorization": f"Bearer {desk.token if token is OWN else token}"}
    try:
        conn.request(method, path, body=data, headers=headers)
        resp = conn.getresponse()
        return resp.status, resp.getheader("Content-Type"), resp.read()
    finally:
        conn.close()


def _json(desk: lobby.Lobby, method: str, path: str, body: dict | None = None, token: object = OWN
          ) -> tuple[int, dict]:
    status, _, raw = _raw(desk, method, path, None if body is None else json.dumps(body).encode(), token)
    return status, json.loads(raw)


def _send(desk: lobby.Lobby, text: str = "What did the session find?", thread: Any = None, **extra: Any
          ) -> tuple[int, dict]:
    """One plain `POST /chat`; `thread` is left out of the body when it is None."""
    body = {"task": TASK_ID, "text": text, **({} if thread is None else {"thread": thread}), **extra}
    return _json(desk, "POST", "/chat", body)


def _stream(desk: lobby.Lobby, text: str, thread: str) -> list[dict]:
    status, kind, raw = _raw(desk, "POST", "/chat", json.dumps({"task": TASK_ID, "text": text, "stream": True,
                                                                "thread": thread}).encode())
    assert (status, kind) == (200, "application/x-ndjson"), raw
    return [json.loads(line) for line in raw.splitlines()]


def _listed(desk: lobby.Lobby) -> list[dict]:
    status, body = _json(desk, "GET", f"/chat/threads?task={TASK_ID}")
    assert status == 200 and set(body) == {"threads", "chat_max_usd"}, body
    return body["threads"]


def _entry(desk: lobby.Lobby, thread: str) -> dict:
    (found,) = [entry for entry in _listed(desk) if entry["id"] == thread]
    return found


def _meta(desk: lobby.Lobby, thread: Any, **keys: Any) -> tuple[int, dict]:
    return _json(desk, "POST", "/chat/thread/meta", {"task": TASK_ID, "thread": thread, **keys})


def _saved(root: Root, task_id: str = TASK_ID) -> Task:
    task = Task(task_id, thought="Read the brief.", workspace="/nowhere", project="demo",
                created="2026-11-19T10:00:00+00:00", tick=2, standing="The brief waits.")
    save(root, task)
    return task


def _turns(path: Path) -> list[dict]:
    return [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []


def _bare(turns: list[dict]) -> list[dict]:
    return [{key: value for key, value in turn.items() if key != "when"} for turn in turns]


def _reply(reply: str = "The record shows a.txt.", think: str | None = None, cost: float = 0.1) -> dict:
    return {"type": "result", "is_error": False, "session_id": "c-1", "total_cost_usd": cost,
            "result": json.dumps({"reply": reply, "think": think})}


def _stdin(runner: ScriptedRunner, n: int = -1) -> dict:
    return json.loads(runner.calls[n][1])


def _sha(root: Root) -> str:
    return hashlib.sha256(root.chat_file(TASK_ID).read_bytes()).hexdigest()


class Held:
    """A runner that holds each chat call whose question starts with `hold` until `release` is set, and answers each
    call with its own reply, which names the question. `out` counts the calls that it holds now."""

    streams_lines = True

    def __init__(self, hold: str = "question") -> None:
        self.hold, self.release = hold, threading.Event()
        self.changed = threading.Condition()
        self.out = 0
        self.calls: list[tuple[list[str], str | None, Path, int]] = []

    def __call__(self, argv: list[str], stdin: str | None, cwd: Path, timeout: int,
                 on_line: Callable[[str], None] | None = None) -> RunResult:
        self.calls.append((argv, stdin, cwd, timeout))
        ask = json.loads(stdin or "{}")["ask"]
        if ask.startswith(self.hold):
            with self.changed:
                self.out += 1
                self.changed.notify_all()
            try:
                if not self.release.wait(10):
                    raise RuntimeError("the test never released the call")
            finally:
                with self.changed:
                    self.out -= 1
        inner = ScriptedRunner([], [], chat=[_reply(f"The answer to {ask}.", cost=0.02)])
        return inner(argv, stdin, cwd, timeout, on_line=on_line)

    def held(self, count: int) -> bool:
        """True once `count` calls are held at one time (within 10 s)."""
        with self.changed:
            return self.changed.wait_for(lambda: self.out >= count, 10)


def _old_session(root: Root) -> None:
    """A session folder as a run before threads left it: the record, its log, one file in the store, the seat's
    empty folder, the session's meta and the six turns of `OLD`."""
    _saved(root)
    state.append_log(root, TASK_ID, {"event": "start", "thought": "Read the brief.", "mode": "auto"})
    data = b"The brief: add b.txt.\n"
    files.add(root, TASK_ID, Caps(), "brief.txt", [data], len(data))
    root.chat_dir(TASK_ID).mkdir()
    root.meta_file(TASK_ID).write_text(json.dumps({"title": "The brief", "pinned": False, "archived": False}))
    root.chat_file(TASK_ID).write_bytes(OLD)


# --- the migration: the old file is the thread `main` ---


def test_the_old_chat_file_is_thread_main_with_every_turn_and_its_bytes_stay_the_same(root: Root, served):
    _old_session(root)
    digest = _sha(root)
    runner = ScriptedRunner([], [])
    desk = served(runner)
    # the answer of `GET /chat` before threads, with the three counts of the seat's context added since
    before = {"turns": OLD_TURNS, "chat_usd": 0.82, "chat_max_usd": 3.0, "context_turns": 50, "context_left": 45,
              "context_cut": 0}
    assert _json(desk, "GET", f"/chat?task={TASK_ID}") == (200, before)
    assert _json(desk, "GET", f"/chat?task={TASK_ID}&thread=main") == (200, {**before, "thread": "main"})
    assert _sha(root) == digest  # a read changes no byte
    main = {"id": "main", "title": "What did u-1 deliver?", "title_source": "first_line",
            "created": "2026-11-12T09:00:00+00:00", "last": "2026-11-12T09:02:20+00:00", "turns": 6, "pinned": False,
            "archived": False, "chat_usd": 0.82, "state": "idle"}
    assert _listed(desk) == [main]
    assert _sha(root) == digest  # a list changes no byte
    assert _meta(desk, "main", title="  The brief, part one  ", pinned=True) == (
        200, {"meta": {"title": "The brief, part one", "title_source": "operator", "pinned": True, "archived": False}})
    assert _sha(root) == digest  # a meta write changes no byte
    assert _listed(desk) == [{**main, "title": "The brief, part one", "title_source": "operator", "pinned": True}]
    assert _sha(root) == digest
    assert sorted(os.listdir(root.thread_dir(TASK_ID, "main"))) == ["meta.json"]  # no copy of the transcript
    assert sorted(os.listdir(root.threads_dir(TASK_ID))) == ["main"]
    for body in ({"task": TASK_ID, "text": "And now?"}, {"task": TASK_ID, "thread": "main", "text": "And then?"}):
        assert _json(desk, "POST", "/chat", body)[0] == 200
    data = root.chat_file(TASK_ID).read_bytes()
    assert data[:len(OLD)] == OLD and hashlib.sha256(data[:len(OLD)]).hexdigest() == digest  # appended in place
    assert [turn["text"] for turn in _turns(root.chat_file(TASK_ID))[6:]] == ["And now?", CHAT_REPLY, "And then?",
                                                                              CHAT_REPLY]
    assert sorted(os.listdir(root.thread_dir(TASK_ID, "main"))) == ["meta.json"]
    sent = [turn["text"] for turn in _stdin(runner)["turns"]]  # the context of `main` is the old file
    assert sent == ["What did u-1 deliver?\nAnd where is it?", "It wrote a.txt at the root.", "Why not b.txt?",
                    "Read the brief and say what it asks.", "The brief asks for b.txt.", "And now?", CHAT_REPLY]


def test_a_session_with_no_chat_lists_no_thread_and_a_session_meta_is_not_a_thread_s(root: Root, served):
    _saved(root)
    desk = served()
    assert _listed(desk) == []
    assert _json(desk, "POST", "/session/meta", {"task": TASK_ID, "title": "A session title"})[0] == 200
    assert _listed(desk) == [] and not root.threads_dir(TASK_ID).exists()
    assert _send(desk, "First question?")[0] == 200
    assert [(entry["id"], entry["title"], entry["turns"]) for entry in _listed(desk)] == [
        ("main", "First question?", 2)]


# --- the context of a thread ---


def test_a_call_in_thread_b_holds_no_turn_of_thread_a(root: Root, served):
    _saved(root)
    runner = ScriptedRunner([], [], chat=[_reply("Alpha reply one."), _reply("Alpha reply two."),
                                          _reply("Bravo reply one."), _reply("Bravo reply two."),
                                          _reply("Alpha reply three."), _reply("Main reply.")])
    desk = served(runner)
    for text in ("alpha question one", "alpha question two"):
        assert _send(desk, text, A)[0] == 200
    assert _send(desk, "bravo question one", B)[0] == 200
    first = _stdin(runner)
    assert first["turns"] == [] and first["ask"] == "bravo question one"
    assert "alpha" not in runner.calls[-1][1].lower()  # no turn of A anywhere in the message
    assert _send(desk, "bravo question two", B)[0] == 200
    assert [turn["text"] for turn in _stdin(runner)["turns"]] == ["bravo question one", "Bravo reply one."]
    assert "alpha" not in runner.calls[-1][1].lower()
    assert _send(desk, "alpha question three", A)[0] == 200
    assert [turn["text"] for turn in _stdin(runner)["turns"]] == ["alpha question one", "Alpha reply one.",
                                                                  "alpha question two", "Alpha reply two."]
    assert "bravo" not in runner.calls[-1][1].lower()
    assert _send(desk, "main question")[0] == 200
    assert _stdin(runner)["turns"] == []  # `main` sees neither thread
    assert list(_stdin(runner)) == list(_stdin(runner, 0))  # the message keeps its keys in every thread
    for thread, word in ((A, "alpha"), (B, "bravo"), ("main", "main")):
        texts = [turn["text"].lower() for turn in _turns(root.thread_file(TASK_ID, thread))]
        assert texts and all(text.startswith(word) for text in texts), thread
    assert root.thread_file(TASK_ID, A) == root.threads_dir(TASK_ID) / A / "chat.jsonl"
    assert root.thread_file(TASK_ID, "main") == root.chat_file(TASK_ID)


def test_a_thread_s_call_runs_in_the_session_s_empty_chat_folder_with_the_argv_of_today(root: Root, served):
    _saved(root)
    runner = ScriptedRunner([], [])
    desk = served(runner)
    assert _send(desk, "In a thread?", A)[0] == 200
    assert _send(desk, "In main?")[0] == 200
    (in_thread, _, cwd, timeout), (in_main, _, main_cwd, _) = runner.calls
    assert in_thread == in_main == chat.argv(Caps(), root, 0.0) and timeout == 120
    assert cwd == main_cwd == root.chat_dir(TASK_ID).resolve() and list(cwd.iterdir()) == []
    assert [len(_turns(root.thread_file(TASK_ID, thread))) for thread in (A, "main")] == [2, 2]


# --- the money of a thread ---


def test_a_thread_at_its_cap_refuses_while_a_second_thread_of_the_session_answers(root: Root, served):
    _saved(root)
    root.config_file.write_text(json.dumps({"chat_call_usd": 0.8, "chat_max_usd": 1.5}))
    runner = ScriptedRunner([], [], chat=[{"timed_out": True}, _reply(cost=0.7)])  # then the fixed reply at $0.01
    desk = served(runner)
    assert _send(desk, "one", A) == (502, {"ok": False, "error": "chat seat: timed_out"})  # charged its cap, 0.80
    status, body = _send(desk, "two", A)  # 0.70 left in A: a cap of 0.70
    assert (status, body["cost_usd"], body["chat_usd"], body["chat_max_usd"], body["thread"]) == (200, 0.7, 1.5, 1.5,
                                                                                                  A)
    assert _send(desk, "three", A) == (409, {"ok": False, "error": "chat budget spent: $1.50 of $1.50"})
    status, body = _send(desk, "four", B)  # a second thread of the same session answers
    assert (status, body["cost_usd"], body["chat_usd"], body["chat_max_usd"], body["thread"]) == (200, 0.01, 0.01,
                                                                                                  1.5, B)
    caps = [call[call.index("--max-budget-usd") + 1] for call, _, _, _ in runner.calls]
    assert caps == ["0.80", "0.70", "0.80"]  # B's cap is not clipped by what A spent
    assert len(_turns(root.thread_file(TASK_ID, A))) == 4  # the refused press wrote nothing
    assert _json(desk, "GET", f"/chat?task={TASK_ID}&thread={A}")[1]["chat_usd"] == 1.5  # the failed call counts here
    assert _json(desk, "GET", f"/chat?task={TASK_ID}&thread={B}")[1]["chat_usd"] == 0.01  # and not here
    assert _json(desk, "GET", f"/chat?task={TASK_ID}")[1]["chat_usd"] == 0.0  # nor in `main`
    assert {entry["id"]: entry["chat_usd"] for entry in _listed(desk)} == {A: 1.5, B: 0.01}
    assert _send(desk, "five") == (200, {"reply": CHAT_REPLY, "think": CHAT_THINK, "cost_usd": 0.01,
                                         "chat_usd": 0.01, "chat_max_usd": 1.5})  # `main`: the answer of today
    saved = state.load(root, TASK_ID)
    assert (saved.cost_usd, saved.calls) == (0.0, [])  # the session's ledger never saw a chat


def test_an_answer_names_its_thread_only_when_the_request_named_one(root: Root, served):
    _saved(root)
    desk = served()
    today = {"reply": CHAT_REPLY, "think": CHAT_THINK, "cost_usd": 0.01, "chat_usd": 0.01, "chat_max_usd": 3.0}
    assert _send(desk, "No thread?") == (200, today)
    assert _send(desk, "Thread main?", "main") == (200, {**today, "chat_usd": 0.02, "thread": "main"})
    assert _send(desk, "Thread A?", A) == (200, {**today, "thread": A})
    assert _json(desk, "GET", f"/chat?task={TASK_ID}&thread={B}") == (200, {
        "turns": [], "chat_usd": 0.0, "chat_max_usd": 3.0, "context_turns": 50, "context_left": 50, "context_cut": 0,
        "thread": B})
    done = _stream(desk, "Streamed in B?", B)[-1]
    assert done == {"done": {**today, "thread": B}}
    assert not (root.threads_dir(TASK_ID) / "main").exists()  # a send to `main` writes no thread folder


# --- two threads at one time ---


def test_two_threads_of_one_session_stream_at_one_time_and_each_transcript_holds_its_own_turns(root: Root, served):
    _saved(root)
    held = Held()
    desk = served(held)
    lines: dict[str, list[dict]] = {}
    workers = [threading.Thread(target=lambda thread=thread: lines.update(
        {thread: _stream(desk, f"question of {thread}", thread)})) for thread in (A, B)]
    for worker in workers:
        worker.start()
    try:
        assert held.held(2)  # both calls are out at one time: neither thread waits for the other
        refusal = (409, {"ok": False, "error": "a chat is in flight"})
        for thread in (A, B):
            assert _send(desk, "again", thread) == refusal, thread  # one chat in flight for each thread
            status, kind, raw = _raw(desk, "POST", "/chat", json.dumps(
                {"task": TASK_ID, "text": "again", "stream": True, "thread": thread}).encode())
            assert (status, kind, json.loads(raw)) == (409, "application/json", refusal[1]), thread
        assert {entry["id"]: entry["state"] for entry in _listed(desk)} == {A: "asking", B: "asking"}
        assert _send(desk, "Is main free?")[0] == 200  # a third thread of the session answers meanwhile
    finally:
        held.release.set()
        for worker in workers:
            worker.join(10)
    for thread in (A, B):
        reply = f"The answer to question of {thread}."
        assert lines[thread][-1] == {"done": {"reply": reply, "think": None, "cost_usd": 0.02, "chat_usd": 0.02,
                                              "chat_max_usd": 3.0, "thread": thread}}
        assert reply.startswith("".join(line["delta"] for line in lines[thread][:-1]))
        assert _bare(_turns(root.thread_file(TASK_ID, thread))) == [
            {"who": "operator", "text": f"question of {thread}", "think": None, "cost_usd": None},
            {"who": "seat", "text": reply, "think": None, "cost_usd": 0.02}]
    assert [turn["text"] for turn in _turns(root.chat_file(TASK_ID))] == ["Is main free?", ("The answer to Is main "
                                                                                           "free?.")]
    assert {entry["id"]: entry["state"] for entry in _listed(desk)} == {A: "idle", B: "idle", "main": "idle"}
    assert TASK_ID not in desk._flights  # the in-flight table is empty again
    assert _send(desk, "And now?", A)[0] == 200  # the slot of each thread is free once its call ends


def test_a_lobby_closed_with_two_threads_in_flight_writes_each_interrupted_turn_once(root: Root, served):
    _saved(root)
    held = Held()
    desk = served(held)
    answers: dict[str, tuple[int, dict]] = {}
    workers = [threading.Thread(target=lambda thread=thread: answers.update(
        {thread: _send(desk, f"question of {thread}", thread)})) for thread in (A, B)]
    for worker in workers:
        worker.start()
    try:
        assert held.held(2)
        desk.close()
        for thread in (A, B):
            assert [(turn["who"], turn.get("error")) for turn in _turns(root.thread_file(TASK_ID, thread))] == [
                ("operator", None), ("seat", "interrupted")], thread
    finally:
        held.release.set()
        for worker in workers:
            worker.join(10)
    for thread in (A, B):
        assert answers[thread] == (502, {"ok": False, "error": "chat seat: interrupted"})
        assert len(_turns(root.thread_file(TASK_ID, thread))) == 2


# --- the refusals ---


@pytest.mark.parametrize("bad", BAD_IDS + [5, None, True, ["abcdefgh"]])
def test_a_bad_thread_id_on_post_chat_is_400_before_the_session_is_read_and_writes_nothing(root: Root, served,
                                                                                          bad: Any):
    _saved(root)
    runner = ScriptedRunner([], [])
    desk = served(runner)
    refusal = (400, {"ok": False, "error": "thread is not a valid id"})
    assert _json(desk, "POST", "/chat", {"task": TASK_ID, "text": "hi", "thread": bad}) == refusal
    assert _json(desk, "POST", "/chat", {"task": "task-20991231T000000", "text": "hi", "thread": bad}) == refusal
    assert _json(desk, "POST", "/chat", {"task": TASK_ID, "text": "hi", "thread": bad, "stream": True}) == refusal
    assert _json(desk, "POST", "/chat", {"task": TASK_ID, "text": "", "thread": bad})[1]["error"] == (
        "text must be a non-empty string")  # the body's earlier checks come first
    assert _json(desk, "POST", "/chat", {"task": TASK_ID, "text": "hi", "thread": bad, "stream": 1})[1]["error"] == (
        "stream must be true or false")
    assert runner.calls == [] and not root.chat_file(TASK_ID).exists() and not root.threads_dir(TASK_ID).exists()


@pytest.mark.parametrize("good", GOOD_IDS)
def test_each_good_thread_id_is_taken_and_its_first_send_makes_its_folder(root: Root, served, good: str):
    _saved(root)
    desk = served()
    assert _send(desk, "Is this id good?", good)[1]["thread"] == good
    assert [turn["who"] for turn in _turns(root.thread_file(TASK_ID, good))] == ["operator", "seat"]
    if good != "main":
        assert sorted(os.listdir(root.thread_dir(TASK_ID, good))) == ["chat.jsonl"]


def test_a_bad_thread_id_in_a_query_is_400_and_a_repeated_one_too(root: Root, served):
    _saved(root)
    data = b"The brief.\n"
    files.add(root, TASK_ID, Caps(), "brief.txt", [data], len(data))
    desk = served()
    refusal = (400, {"ok": False, "error": "thread is not a valid id"})
    for bad in BAD_IDS:
        query = f"task={TASK_ID}&thread={quote(bad, safe='')}"
        assert _json(desk, "GET", f"/chat?{query}") == refusal, bad
        assert _json(desk, "GET", f"/files?{query}") == refusal, bad
        assert _json(desk, "GET", f"/files/content?{query}&id=f1") == refusal, bad
        assert _json(desk, "POST", f"/files?{query}&name=x.txt", None) == refusal, bad
    for route in ("/chat", "/files", "/files/content"):
        assert _json(desk, "GET", f"{route}?task={TASK_ID}&thread={A}&thread={A}&id=f1") == (
            400, {"ok": False, "error": f"{route} takes one thread"}), route
    # A thread with no task is a thread of the chat home (2026-11-19): it reads that thread, which has no turn.
    assert _json(desk, "GET", f"/chat?thread={A}") == (200, {
        "turns": [], "chat_usd": 0.0, "chat_max_usd": 3.0, "context_turns": 50, "context_left": 50, "context_cut": 0,
        "thread": A})
    assert _json(desk, "GET", "/chat?task=task-20991231T000000&thread=bad") == refusal  # before the session's 404
    for bad in BAD_IDS + [5, None]:
        assert _json(desk, "POST", "/files/remove", {"task": TASK_ID, "id": "f1", "thread": bad}) == refusal, bad
    assert [record["id"] for record in files.listing(root, TASK_ID)] == ["f1"]  # nothing was removed
    assert not root.threads_dir(TASK_ID).exists()


def test_the_files_routes_with_a_thread_serve_the_session_s_files_as_without_one(root: Root, served):
    _saved(root)
    desk = served()
    status, _, raw = _raw(desk, "POST", f"/files?task={TASK_ID}&thread={A}&name=brief.txt", b"The brief.\n")
    assert status == 200 and json.loads(raw)["file"]["id"] == "f1"
    plain = _json(desk, "GET", f"/files?task={TASK_ID}")
    assert plain[0] == 200 and [record["id"] for record in plain[1]["files"]] == ["f1"]
    for thread in (A, B, "main"):
        assert _json(desk, "GET", f"/files?task={TASK_ID}&thread={thread}") == plain
        assert _raw(desk, "GET", f"/files/content?task={TASK_ID}&thread={thread}&id=f1")[2] == b"The brief.\n"
    assert _json(desk, "POST", "/files/remove", {"task": TASK_ID, "id": "f1", "thread": B})[0] == 200
    assert _json(desk, "GET", f"/files?task={TASK_ID}&thread={A}")[1]["files"] == []
    assert not root.threads_dir(TASK_ID).exists()  # no route but a send makes a thread


def test_a_send_to_an_archived_thread_is_409_before_the_in_flight_check_and_writes_nothing(root: Root, served):
    _saved(root)
    held = Held(hold="first")
    desk = served(held)
    answers: dict[str, tuple[int, dict]] = {}
    first = threading.Thread(target=lambda: answers.update(first=_send(desk, "first question", A)))
    first.start()
    try:
        assert held.held(1)  # a chat is in flight in A
        assert _meta(desk, A, archived=True) == (200, {"meta": {"title": "first question", "title_source": "first_line",
                                                                "pinned": False, "archived": True}})
        archived = (409, {"ok": False, "error": "thread is archived"})
        assert _send(desk, "second question", A) == archived  # not "a chat is in flight": it comes first
        assert _send(desk, "second question", A, stream=True) == archived
        assert _send(desk, "", A)[0] == 400  # the 400s come before it
    finally:
        held.release.set()
        first.join(10)
    assert answers["first"][0] == 200  # the call in flight ends as it began
    assert [turn["text"] for turn in _turns(root.thread_file(TASK_ID, A))] == ["first question",
                                                                               "The answer to first question."]
    root.config_file.write_text(json.dumps({"chat_max_usd": 0.4}))  # a spent budget: the archive mark comes first
    assert _send(desk, "third question", A) == (409, {"ok": False, "error": "thread is archived"})
    root.config_file.unlink()
    assert _send(desk, "In B?", B)[0] == 200  # another thread of the session answers
    assert _entry(desk, A)["archived"] is True
    assert _meta(desk, A, archived=False)[0] == 200
    assert _send(desk, "fourth question", A)[0] == 200
    assert len(_turns(root.thread_file(TASK_ID, A))) == 4


def test_a_meta_write_on_a_thread_with_no_turn_is_404_and_makes_no_folder(root: Root, served):
    _saved(root)
    desk = served()
    for thread in ("main", A):
        assert _meta(desk, thread, title="x") == (404, {"ok": False, "error": f"no thread {thread}"}), thread
    assert _json(desk, "GET", f"/chat?task={TASK_ID}&thread={A}")[0] == 200  # a read makes no thread either
    assert not root.threads_dir(TASK_ID).exists() and not root.chat_file(TASK_ID).exists()
    assert _listed(desk) == []


def test_each_refusal_of_the_thread_meta_route_comes_in_its_order_and_writes_nothing(root: Root, served):
    _saved(root)
    root.state_dir("task-20261119T120000").mkdir(parents=True)
    root.task_file("task-20261119T120000").write_text("{")  # a record that does not load
    desk = served()
    assert _send(desk, "A first question.", A)[0] == 200

    def refused(body: dict, status: int, error: str) -> None:
        assert _json(desk, "POST", "/chat/thread/meta", body) == (status, {"ok": False, "error": error}), body

    for body in ({}, {"task": ""}, {"task": 5}):
        refused(body, 400, "meta needs task")
    # A thread with no task is a thread of the chat home (2026-11-19), where these two threads have no turn.
    refused({"thread": A, "title": "x"}, 404, f"no thread {A}")
    refused({"task": None, "thread": "bad"}, 400, "thread is not a valid id")
    for body in ({"task": TASK_ID}, {"task": TASK_ID, "title": "x"}, {"task": "task-20991231T000000"}):
        refused(body, 400, "meta needs thread")
    for bad in BAD_IDS + [5, None]:
        refused({"task": "task-20991231T000000", "thread": bad, "title": 5}, 400, "thread is not a valid id")
    for name in ("task-20991231T000000", "..", "../x"):
        refused({"task": name, "thread": A, "title": 5}, 404, f"no session {name}")
    status, body = _json(desk, "POST", "/chat/thread/meta", {"task": "task-20261119T120000", "thread": A,
                                                              "pinned": True})
    assert status == 404 and body["error"].startswith("session task-20261119T120000 does not load: ")
    refused({"task": TASK_ID, "thread": B, "title": 5}, 404, f"no thread {B}")  # before the keys are read
    for body in ({"task": TASK_ID, "thread": A}, {"task": TASK_ID, "thread": A, "name": "x", "pin": True}):
        refused(body, 400, "meta needs title, pinned or archived")
    for title in (5, True, ["x"], {"text": "x"}, "x" * 121):
        refused({"task": TASK_ID, "thread": A, "title": title, "pinned": "yes"}, 400,
                "title must be a string of at most 120 characters")
    for pinned in (None, 1, "true"):
        refused({"task": TASK_ID, "thread": A, "title": "fine", "pinned": pinned, "archived": "no"}, 400,
                "pinned must be true or false")
    for archived in (None, 1, "false"):
        refused({"task": TASK_ID, "thread": A, "pinned": True, "archived": archived}, 400,
                "archived must be true or false")
    assert sorted(os.listdir(root.thread_dir(TASK_ID, A))) == ["chat.jsonl"]  # no refusal wrote a meta file
    assert not root.thread_dir(TASK_ID, B).exists()


def test_the_new_routes_answer_401_without_the_token_and_405_for_another_method(root: Root, served):
    _saved(root)
    desk = served()
    assert _send(desk, "A question.", A)[0] == 200
    for method, path, body in (("GET", f"/chat/threads?task={TASK_ID}", None),
                               ("POST", "/chat/thread/meta", {"task": TASK_ID, "thread": A, "pinned": True})):
        for token in (None, "not-the-token", desk.token[:-1]):
            assert _json(desk, method, path, body, token) == (401, {"ok": False, "error": "unauthorized"}), token
    for method in ("POST", "PUT", "DELETE"):
        assert _json(desk, method, f"/chat/threads?task={TASK_ID}", {}) == (
            405, {"ok": False, "error": "/chat/threads takes GET"}), method
    for method in ("GET", "PUT", "DELETE"):
        assert _json(desk, method, "/chat/thread/meta", {"task": TASK_ID, "thread": A, "pinned": True}) == (
            405, {"ok": False, "error": "/chat/thread/meta takes POST"}), method
    assert not root.thread_meta_file(TASK_ID, A).exists()
    # With no task, the list is the chat home's (2026-11-19), and it has no thread.
    assert _json(desk, "GET", "/chat/threads") == (200, {"threads": [], "chat_max_usd": 3.0})
    for path, status, error in (("/chat/threads?task=", 400, "/chat/threads needs task"),
                                (f"/chat/threads?task={TASK_ID}&task={TASK_ID}", 400, "/chat/threads takes one task"),
                                ("/chat/threads?task=task-20991231T000000", 404, "no session task-20991231T000000")):
        assert _json(desk, "GET", path) == (status, {"ok": False, "error": error}), path


# --- the list and the meta ---


def test_each_thread_in_the_list_has_its_ten_keys_and_the_newest_activity_comes_first(root: Root, served):
    _saved(root)
    turns = {"main": ["2026-11-19T10:00:00+00:00", "2026-11-19T10:00:05+00:00"],
             A: ["2026-11-19T09:00:00+00:00", "2026-11-19T11:00:00+00:00"],
             B: ["2026-11-19T10:30:00+00:00", "2026-11-19T10:30:05+00:00"]}
    for thread, (asked, answered) in turns.items():
        chat.append(root, TASK_ID, {**chat.operator_turn(f"The question of {thread}"), "when": asked}, thread)
        chat.append(root, TASK_ID, {**chat.seat_turn("An answer.", None, 0.03), "when": answered}, thread)
    (root.threads_dir(TASK_ID) / "Not-An-Id").mkdir()  # a folder whose name is not a thread id is no thread
    (root.threads_dir(TASK_ID) / "c0000000-0003").mkdir()  # a folder with no turn is no thread
    (root.threads_dir(TASK_ID) / "d0000000-0004").write_text("a file")
    desk = served()
    listed = _listed(desk)
    assert [entry["id"] for entry in listed] == [A, B, "main"]  # the last activity, newest first
    assert all(set(entry) == ENTRY_KEYS for entry in listed)
    assert listed[0] == {"id": A, "title": f"The question of {A}", "title_source": "first_line",
                         "created": "2026-11-19T09:00:00+00:00", "last": "2026-11-19T11:00:00+00:00", "turns": 2,
                         "pinned": False, "archived": False, "chat_usd": 0.03, "state": "idle"}


def test_a_failed_call_marks_its_thread_failed_and_a_good_one_marks_it_idle_again(root: Root, served):
    _saved(root)
    desk = served(ScriptedRunner([], [], chat=[{"timed_out": True}]))
    assert _send(desk, "Will this fail?", A)[0] == 502
    assert (_entry(desk, A)["state"], _entry(desk, A)["chat_usd"], _entry(desk, A)["turns"]) == ("failed", 0.5, 2)
    assert _send(desk, "And this?", A)[0] == 200
    assert _entry(desk, A)["state"] == "idle"
    chat.append(root, TASK_ID, chat.operator_turn("A question whose seat turn a kill lost."), A)
    assert _entry(desk, A)["state"] == "failed"  # an operator turn with no answer and no call in flight


@pytest.mark.parametrize("asked, title", [
    ("Short question?", "Short question?"),
    ("  First line here  \nSecond line", "First line here"),
    ("Please read the brief that I attached and tell me which of its three parts needs work first",
     "Please read the brief that I attached and tell me which of"),
    ("a" * 70, "a" * 60),  # no space: a cut at 60 characters
    ("x" * 59 + "y tail of the line", "x" * 59 + "y"),  # a word that ends at character 60 stays whole
    ("x" * 59 + " tail of the line", "x" * 59),
])
def test_the_first_line_title_is_the_first_line_of_the_first_question_cut_at_a_word(root: Root, served,
                                                                                    asked: str, title: str):
    _saved(root)
    desk = served()
    assert _send(desk, asked, A)[0] == 200
    assert _send(desk, "A later question.", A)[0] == 200
    entry = _entry(desk, A)
    assert (entry["title"], entry["title_source"]) == (title, "first_line")
    assert len(entry["title"]) <= chat.TITLE_CHARS == 60


def test_a_typed_title_is_the_operator_s_until_an_empty_title_removes_it(root: Root, served):
    _saved(root)
    desk = served()
    assert _send(desk, "What is in the brief?", A)[0] == 200
    shown = {"title": "The brief", "title_source": "operator", "pinned": False, "archived": False}
    assert _meta(desk, A, title="  The brief ") == (200, {"meta": shown})
    assert {key: _entry(desk, A)[key] for key in shown} == shown
    assert _meta(desk, A, pinned=True) == (200, {"meta": {**shown, "pinned": True}})  # a key left out keeps its value
    assert _meta(desk, A, archived=True, pinned=False) == (200, {"meta": {**shown, "archived": True}})
    on_disk = root.thread_meta_file(TASK_ID, A)
    assert json.loads(on_disk.read_text()) == {"title": "The brief", "title_source": "operator", "pinned": False,
                                               "archived": True}
    assert stat.S_IMODE(on_disk.stat().st_mode) == 0o600
    assert sorted(os.listdir(on_disk.parent)) == ["chat.jsonl", "meta.json"]  # written whole: no temp is left
    for empty in ("", "  ", None):
        assert _meta(desk, A, title="Again")[0] == 200
        assert _meta(desk, A, title=empty) == (200, {"meta": {"title": "What is in the brief?",
                                                              "title_source": "first_line", "pinned": False,
                                                              "archived": True}}), empty
    assert _meta(desk, A, title="t" * 120)[1]["meta"]["title"] == "t" * 120


@pytest.mark.parametrize("text", ["{not json", "", "[1, 2]", "null", "[" * 100_000])
def test_a_thread_meta_file_that_does_not_parse_reads_as_the_default(root: Root, served, text: str):
    _saved(root)
    desk = served()
    assert _send(desk, "A question?", A)[0] == 200
    root.thread_meta_file(TASK_ID, A).write_text(text)
    entry = _entry(desk, A)
    assert (entry["title"], entry["title_source"], entry["pinned"], entry["archived"]) == (
        "A question?", "first_line", False, False)
    assert _send(desk, "Still open?", A)[0] == 200  # a broken file is no archive mark
    root.thread_meta_file(TASK_ID, A).write_text(json.dumps({"title": 5, "title_source": "operator",
                                                             "pinned": "yes", "archived": True}))
    entry = _entry(desk, A)
    assert (entry["title"], entry["title_source"], entry["pinned"], entry["archived"]) == (
        "A question?", "first_line", False, True)


def test_a_thread_meta_write_takes_a_lock_of_its_own(root: Root, served):
    """The thread meta lock is held: a write waits for it, and the session meta lock and the lock of a start stay
    free."""
    _saved(root)
    desk = served()
    assert _send(desk, "A question?", A)[0] == 200
    answers: dict[str, tuple[int, dict]] = {}
    with desk._thread_meta_writing:
        writer = threading.Thread(target=lambda: answers.update(first=_meta(desk, A, title="Waited")))
        writer.start()
        writer.join(0.5)
        assert writer.is_alive() and not root.thread_meta_file(TASK_ID, A).exists()  # it waits for its lock
        assert desk._spawning.acquire(blocking=False)  # a start would not wait for it
        desk._spawning.release()
        assert _json(desk, "POST", "/session/meta", {"task": TASK_ID, "pinned": True})[0] == 200  # nor a session meta
    writer.join(10)
    assert answers["first"] == (200, {"meta": {"title": "Waited", "title_source": "operator", "pinned": False,
                                               "archived": False}})


# --- the capability ---


def test_sessions_lists_chat_threads_among_the_lobby_s_capabilities(root: Root, served):
    status, body = _json(served(), "GET", "/sessions")
    # The written list is in test_lobby.py (test_sessions_lists_memory_among_the_lobby_s_capabilities).
    assert status == 200 and body["capabilities"] == list(lobby.CAPABILITIES)
    assert "chat_threads" in lobby.CAPABILITIES
    assert "/chat/threads" in lobby.GETS and "/chat/thread/meta" in lobby.POSTS
    assert "/chat/threads" not in lobby.POSTS and "/chat/thread/meta" not in lobby.GETS
