"""The seat's title for a thread (`graph/chat.py`, the chat routes of `graph/lobby.py`, `brain/protean/chat.md`,
`dry.py`), `docs/console-api.md` § Chat.

The seat's reply object can carry `title`: three to six words that name the conversation. The prompt asks for it only
when the message's `turns` holds no turn of the seat, so the message keeps its keys. The lobby stores the title as the
thread's, with the source `seat`, under the thread meta lock, only while the stored title is not the operator's: a
typed title is never overwritten. The answer of a request that names a thread, and the `done` line of its stream,
carry `title` when the seat gave one; a request that names no thread gets the answer of today. With no title, the first
line of the first question stays the title. No second model call is made. The scripted runner of `protean lobby --dry`
gives a canned title on a thread's first reply. The runner is injected (`ScriptedRunner`), so no model is called."""

from __future__ import annotations

import http.client
import json
import os
import shutil
import signal
import stat
import subprocess
import sys
import threading
import time
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any

import pytest

from protean import dry
from protean.dry import CHAT_REPLY, CHAT_THINK, CHAT_TITLE, REPO, ScriptedRunner
from protean.graph import lobby
from protean.runner import RunResult
from protean.state import Root, Task, save

TASK_ID = "task-20261119T130000"
A = "a0000000-0001"
B = "b0000000-0002"
KEYS = ["operator", "thought", "thoughts", "delivered", "moves", "units", "questions", "memory", "files", "documents",
        "turns", "ask", "ask_files", "tick"]
TODAY = {"reply": CHAT_REPLY, "think": CHAT_THINK, "cost_usd": 0.01, "chat_usd": 0.01, "chat_max_usd": 3.0}
SHIPPED = {**TODAY, "chat_max_usd": 25.0}  # `protean lobby --dry` runs on the tracked config, with its chat cap
PROMPT_LINE = ("- `title`: only in your first reply, when `turns` holds no turn of the seat, add `title`: three to six "
               "words that name the conversation.")


@pytest.fixture
def served(root: Root) -> Iterator[Callable[..., lobby.Lobby]]:
    """A lobby on `root` with the chat prompt and an injected runner, closed after the test; its spawn refuses."""
    opened: list[lobby.Lobby] = []

    def no_spawn(argv: list[str], **kwargs: Any) -> Any:
        raise AssertionError(f"a title test spawned a brain: {argv}")

    def start(runner: Any = None, echo: Callable[[str], None] | None = None) -> lobby.Lobby:
        root.path.mkdir(parents=True, exist_ok=True)
        root.chat_prompt.write_text("# chat prompt\n")
        root.voice_prompt.write_text("# voice part\n")
        desk = lobby.Lobby(root, spawn=no_spawn, echo=echo or (lambda _: None),
                           runner=ScriptedRunner([], []) if runner is None else runner)
        desk.start()
        opened.append(desk)
        return desk

    yield start
    for desk in opened:
        desk.close()


def _saved(root: Root) -> Task:
    task = Task(TASK_ID, thought="Read the brief.", workspace="/nowhere", project="demo",
                created="2026-11-19T10:00:00+00:00", tick=2, standing="The brief waits.")
    save(root, task)
    return task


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


def _send(desk: lobby.Lobby, text: str = "Where is a.txt?", thread: str | None = A) -> tuple[int, dict]:
    body = {"task": TASK_ID, "text": text, **({} if thread is None else {"thread": thread})}
    return _json(desk, "POST", "/chat", body)


def _stream(desk: lobby.Lobby, text: str, thread: str) -> list[dict]:
    status, kind, raw = _raw(desk, "POST", "/chat", json.dumps({"task": TASK_ID, "text": text, "stream": True,
                                                                "thread": thread}).encode())
    assert (status, kind) == (200, "application/x-ndjson"), raw
    return [json.loads(line) for line in raw.splitlines()]


def _entry(desk: lobby.Lobby, thread: str) -> dict:
    status, body = _json(desk, "GET", f"/chat/threads?task={TASK_ID}")
    assert status == 200
    (found,) = [entry for entry in body["threads"] if entry["id"] == thread]
    return found


def _named(desk: lobby.Lobby, thread: str) -> tuple[str, str]:
    entry = _entry(desk, thread)
    return entry["title"], entry["title_source"]


def _titled(reply: str = "The record shows a.txt.", title: Any = "Where a.txt went", cost: float = 0.1,
            think: str | None = None) -> dict:
    """A chat receipt whose seat object carries `title`."""
    return {"type": "result", "is_error": False, "session_id": "c-1", "total_cost_usd": cost,
            "result": json.dumps({"reply": reply, "think": think, "title": title})}


def _plain(reply: str = "The record shows a.txt.", cost: float = 0.1) -> dict:
    return {"type": "result", "is_error": False, "session_id": "c-1", "total_cost_usd": cost,
            "result": json.dumps({"reply": reply, "think": None})}


def _on_disk(root: Root, thread: str = A) -> dict:
    return json.loads(root.thread_meta_file(TASK_ID, thread).read_text())


def _turns(root: Root, thread: str = A) -> list[dict]:
    path = root.thread_file(TASK_ID, thread)
    return [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []


class Gate:
    """A runner that holds each chat call until `release` is set, then answers it from `inner`; `out` counts the calls
    that it holds now."""

    streams_lines = True

    def __init__(self, inner: ScriptedRunner) -> None:
        self.inner, self.release, self.changed, self.out = inner, threading.Event(), threading.Condition(), 0

    def __call__(self, argv: list[str], stdin: str | None, cwd: Path, timeout: int,
                 on_line: Callable[[str], None] | None = None) -> RunResult:
        with self.changed:
            self.out += 1
            self.changed.notify_all()
        try:
            if not self.release.wait(10):
                raise RuntimeError("the test never released the call")
        finally:
            with self.changed:
                self.out -= 1
        return self.inner(argv, stdin, cwd, timeout, on_line=on_line)

    def held(self, count: int) -> bool:
        with self.changed:
            return self.changed.wait_for(lambda: self.out >= count, 10)


# --- the seat writes the title ---


def test_a_first_reply_with_a_title_names_the_thread_with_the_source_seat(root: Root, served):
    _saved(root)
    runner = ScriptedRunner([], [], chat=[_titled()])
    desk = served(runner)
    assert _send(desk) == (200, {"reply": "The record shows a.txt.", "think": None, "cost_usd": 0.1, "chat_usd": 0.1,
                                 "chat_max_usd": 3.0, "thread": A, "title": "Where a.txt went"})
    assert _named(desk, A) == ("Where a.txt went", "seat")
    assert _on_disk(root) == {"title": "Where a.txt went", "title_source": "seat", "pinned": False, "archived": False}
    assert stat.S_IMODE(root.thread_meta_file(TASK_ID, A).stat().st_mode) == 0o600
    assert sorted(os.listdir(root.thread_dir(TASK_ID, A))) == ["chat.jsonl", "meta.json"]  # written whole
    assert len(runner.calls) == 1  # no second model call for the title
    assert [turn["text"] for turn in _turns(root)] == ["Where is a.txt?", "The record shows a.txt."]


def test_a_streamed_first_reply_carries_the_title_on_its_done_line(root: Root, served):
    _saved(root)
    desk = served(ScriptedRunner([], [], chat=[_titled("The brief asks for b.txt.", "The brief and b.txt")]))
    lines = _stream(desk, "What does the brief ask?", B)
    assert lines[-1] == {"done": {"reply": "The brief asks for b.txt.", "think": None, "cost_usd": 0.1,
                                  "chat_usd": 0.1, "chat_max_usd": 3.0, "thread": B, "title": "The brief and b.txt"}}
    assert "".join(line["delta"] for line in lines[:-1]) == "The brief asks for b.txt."  # the title is no delta
    assert _named(desk, B) == ("The brief and b.txt", "seat")


def test_a_reply_with_no_title_keeps_the_first_line_and_writes_no_meta_file(root: Root, served):
    _saved(root)
    desk = served(ScriptedRunner([], [], chat=[_plain(), _plain()]))
    status, body = _send(desk, "Where is a.txt?\nAnd b.txt?")
    assert status == 200 and "title" not in body
    assert "title" not in _stream(desk, "And now?", A)[-1]["done"]
    assert _named(desk, A) == ("Where is a.txt?", "first_line")
    assert not root.thread_meta_file(TASK_ID, A).exists()


def test_a_request_that_names_no_thread_gets_the_answer_of_today_and_main_keeps_the_seat_s_title(root: Root, served):
    _saved(root)
    desk = served(ScriptedRunner([], [], chat=[_titled(CHAT_REPLY, "Main thread title", 0.01, CHAT_THINK)]))
    assert _send(desk, "No thread?", None) == (200, TODAY)
    assert _named(desk, "main") == ("Main thread title", "seat")
    assert root.chat_file(TASK_ID).exists() and root.thread_meta_file(TASK_ID, "main").exists()


def test_a_typed_title_is_never_overwritten_by_the_seat(root: Root, served):
    """A title typed while the first call is out stays: the seat's title of that call is not stored, nor is a title of
    a later reply. The answer still says what the seat gave."""
    _saved(root)
    gate = Gate(ScriptedRunner([], [], chat=[_titled(title="The seat's title"), _titled(title="Another seat title")]))
    desk = served(gate)
    answers: dict[str, tuple[int, dict]] = {}
    first = threading.Thread(target=lambda: answers.update(first=_send(desk)))
    first.start()
    try:
        assert gate.held(1)
        assert _json(desk, "POST", "/chat/thread/meta", {"task": TASK_ID, "thread": A, "title": "Typed"})[0] == 200
    finally:
        gate.release.set()
        first.join(10)
    assert answers["first"][0] == 200 and answers["first"][1]["title"] == "The seat's title"
    assert _named(desk, A) == ("Typed", "operator")
    assert _send(desk, "Again?")[1]["title"] == "Another seat title"
    assert _named(desk, A) == ("Typed", "operator")
    assert _on_disk(root) == {"title": "Typed", "title_source": "operator", "pinned": False, "archived": False}


def test_a_seat_title_is_stored_only_while_the_stored_title_is_not_the_operator_s(root: Root, served):
    _saved(root)
    desk = served(ScriptedRunner([], [], chat=[_titled(title="First seat title"), _titled(title="Second seat title"),
                                               _titled(title="Third seat title")]))
    assert _send(desk)[0] == 200
    assert _named(desk, A) == ("First seat title", "seat")
    assert _send(desk, "And then?")[0] == 200
    assert _named(desk, A) == ("Second seat title", "seat")  # a seat title is not the operator's
    assert _json(desk, "POST", "/chat/thread/meta", {"task": TASK_ID, "thread": A, "pinned": True})[0] == 200
    assert _named(desk, A) == ("Second seat title", "seat")  # a pin keeps the title and its source
    assert _json(desk, "POST", "/chat/thread/meta", {"task": TASK_ID, "thread": A, "title": "Mine"})[0] == 200
    assert _send(desk, "Last?")[0] == 200
    assert _named(desk, A) == ("Mine", "operator")
    assert _on_disk(root)["pinned"] is True


def test_the_seat_s_title_is_written_under_the_thread_meta_lock_alone(root: Root, served):
    _saved(root)
    desk = served(ScriptedRunner([], [], chat=[_titled()]))
    answers: dict[str, tuple[int, dict]] = {}
    with desk._thread_meta_writing:
        sender = threading.Thread(target=lambda: answers.update(first=_send(desk)))
        sender.start()
        deadline = time.monotonic() + 10
        while len(_turns(root)) < 2 and time.monotonic() < deadline:
            time.sleep(0.01)
        sender.join(0.3)
        assert len(_turns(root)) == 2 and sender.is_alive()  # the seat's turn is in; the title waits for its lock
        assert not root.thread_meta_file(TASK_ID, A).exists() and "first" not in answers
        assert desk._meta_writing.acquire(blocking=False)  # the session meta lock is free
        desk._meta_writing.release()
        assert desk._spawning.acquire(blocking=False)  # and so is the lock of a start
        desk._spawning.release()
    sender.join(10)
    assert answers["first"][1]["title"] == "Where a.txt went"
    assert _on_disk(root)["title_source"] == "seat"


@pytest.mark.parametrize("title", [5, None, True, "", "   ", "x" * 121, ["a title"], {"title": "x"}])
def test_a_title_of_another_shape_is_no_title(root: Root, served, title: Any):
    _saved(root)
    desk = served(ScriptedRunner([], [], chat=[_titled(title=title)]))
    status, body = _send(desk)
    assert status == 200 and "title" not in body
    assert _named(desk, A) == ("Where is a.txt?", "first_line")
    assert not root.thread_meta_file(TASK_ID, A).exists()


def test_a_title_s_white_space_runs_become_one_space(root: Root, served):
    _saved(root)
    desk = served(ScriptedRunner([], [], chat=[_titled(title="  Where\n a.txt\t went  "), _titled(title="t" * 120)]))
    assert _send(desk)[1]["title"] == "Where a.txt went"
    assert _named(desk, A) == ("Where a.txt went", "seat")
    assert _send(desk, "Long?", B)[1]["title"] == "t" * 120  # 120 characters is the limit of a title


def test_a_failed_reply_stores_no_title(root: Root, served):
    _saved(root)
    no_reply = {"type": "result", "is_error": False, "session_id": "c-1", "total_cost_usd": 0.1,
                "result": json.dumps({"title": "A title with no reply"})}
    desk = served(ScriptedRunner([], [], chat=[no_reply]))
    assert _send(desk) == (502, {"ok": False, "error": "chat seat: shape"})
    assert _named(desk, A) == ("Where is a.txt?", "first_line")
    assert not root.thread_meta_file(TASK_ID, A).exists()


def test_the_message_shows_a_first_reply_as_turns_with_no_seat_turn_and_keeps_its_keys(root: Root, served):
    """A thread whose first call failed has no seat turn in the next message, since a failed seat turn is never sent:
    the seat is still asked for a title. After a reply, the message has a seat turn."""
    _saved(root)
    runner = ScriptedRunner([], [], chat=[{"timed_out": True}, _titled(), _plain()])
    desk = served(runner)
    assert _send(desk, "One?")[0] == 502
    assert _send(desk, "Two?")[0] == 200
    assert _send(desk, "Three?")[0] == 200
    messages = [json.loads(stdin) for _, stdin, _, _ in runner.calls]
    assert [[turn["who"] for turn in message["turns"]] for message in messages] == [
        [], ["operator"], ["operator", "operator", "seat"]]
    assert all(list(message) == KEYS for message in messages)  # no key is added for the title
    assert _named(desk, A) == ("Where a.txt went", "seat")


# --- the prompt ---


def test_the_chat_prompt_asks_for_the_title_in_its_answer_section_only_on_the_first_reply():
    text = (REPO / "brain" / "protean" / "chat.md").read_text(encoding="utf-8")
    answer = text[text.index("## The answer"):text.index("## Rules")]
    assert text.count(PROMPT_LINE) == 1 and PROMPT_LINE in answer


# --- the scripted lobby ---


def test_the_titled_scripted_runner_gives_its_canned_title_on_a_thread_s_first_reply_only(root: Root, served):
    _saved(root)
    desk = served(ScriptedRunner([], [], titled=True))
    assert _send(desk, "First in A?") == (200, {**TODAY, "thread": A, "title": CHAT_TITLE})
    assert _send(desk, "Second in A?") == (200, {**TODAY, "chat_usd": 0.02, "thread": A})
    lines = _stream(desk, "First in B?", B)
    assert lines[-1] == {"done": {**TODAY, "thread": B, "title": CHAT_TITLE}}
    assert "".join(line["delta"] for line in lines[:-1]) == CHAT_REPLY
    assert _named(desk, A) == _named(desk, B) == (CHAT_TITLE, "seat")
    assert len(CHAT_TITLE.split()) in range(3, 7)


def test_the_scripted_runner_with_no_title_answers_as_before(root: Root, served):
    _saved(root)
    desk = served(ScriptedRunner([], []))
    assert _send(desk, "First in A?") == (200, {**TODAY, "thread": A})
    assert ScriptedRunner([], [], titled=True)(["claude", "-p", "--output-format", "json"], "{}",
                                               root.chat_dir(TASK_ID), 120).stdout == json.dumps(dry.CHAT_TITLED)


def test_two_threads_of_a_titled_scripted_lobby_run_at_one_time_and_each_gets_its_title(root: Root, served):
    _saved(root)
    gate = Gate(ScriptedRunner([], [], titled=True))
    desk = served(gate)
    lines: dict[str, list[dict]] = {}
    workers = [threading.Thread(target=lambda thread=thread: lines.update(
        {thread: _stream(desk, f"question of {thread}", thread)})) for thread in (A, B)]
    for worker in workers:
        worker.start()
    try:
        assert gate.held(2)  # both calls are out at one time
    finally:
        gate.release.set()
        for worker in workers:
            worker.join(10)
    for thread in (A, B):
        assert lines[thread][-1] == {"done": {**TODAY, "thread": thread, "title": CHAT_TITLE}}
        assert [turn["text"] for turn in _turns(root, thread)] == [f"question of {thread}", CHAT_REPLY]
        assert _named(desk, thread) == (CHAT_TITLE, "seat")


def _wait(check: Callable[[], bool], seconds: float = 20.0) -> bool:
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if check():
            return True
        time.sleep(0.02)
    return check()


def test_protean_lobby_dry_answers_a_session_thread_as_the_contract_states(root: Root, tmp_path: Path):
    """`protean lobby --dry` as `python -m protean.cli` runs it: a first send in a new thread, a second send, a
    first streamed send in a second thread, the thread list, a typed title, and two streams in two new threads at one
    time. The shim on PATH records no call."""
    root.path.mkdir(parents=True)
    for name in dry.SEED_FILES:
        shutil.copy2(REPO / "brain" / "protean" / name, root.path / name)
    _saved(root)
    shim_log = tmp_path / "shim.log"
    proc = subprocess.Popen([sys.executable, "-m", "protean.cli", "--brain", str(root.path), "lobby", "--dry"],
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                            env={**os.environ, "PYTHONUNBUFFERED": "1", "PROTEAN_SHIM_LOG": str(shim_log)})
    try:
        assert _wait(lambda: root.lobby_file.exists() or proc.poll() is not None) and proc.poll() is None
        info = json.loads(root.lobby_file.read_text())

        def call(method: str, path: str, body: dict | None = None) -> tuple[int, Any]:
            conn = http.client.HTTPConnection(info["host"], info["port"], timeout=10)
            try:
                conn.request(method, path, body=None if body is None else json.dumps(body).encode(),
                             headers={"Authorization": f"Bearer {info['token']}"})
                resp = conn.getresponse()
                if resp.getheader("Content-Type") != "application/x-ndjson":
                    return resp.status, json.loads(resp.read())
                arrived = []  # each line of a stream with the time it came
                while line := resp.readline():
                    arrived.append((time.monotonic(), json.loads(line)))
                return resp.status, arrived
            finally:
                conn.close()

        assert call("POST", "/chat", {"task": TASK_ID, "thread": A, "text": "What is open?"}) == (
            200, {**SHIPPED, "thread": A, "title": CHAT_TITLE})
        assert call("POST", "/chat", {"task": TASK_ID, "thread": A, "text": "And then?"}) == (
            200, {**SHIPPED, "chat_usd": 0.02, "thread": A})
        status, lines = call("POST", "/chat", {"task": TASK_ID, "thread": B, "text": "What is done?", "stream": True})
        deltas = [line["delta"] for _, line in lines if "delta" in line]
        assert status == 200 and len(deltas) >= 3 and "".join(deltas) == CHAT_REPLY
        assert lines[-1][1] == {"done": {**SHIPPED, "thread": B, "title": CHAT_TITLE}}
        status, listed = call("GET", f"/chat/threads?task={TASK_ID}")
        assert status == 200 and {entry["id"]: {key: value for key, value in entry.items()
                                                if key not in ("id", "created", "last")}
                                  for entry in listed["threads"]} == {
            B: {"title": CHAT_TITLE, "title_source": "seat", "turns": 2, "pinned": False, "archived": False,
                "chat_usd": 0.01, "state": "idle"},
            A: {"title": CHAT_TITLE, "title_source": "seat", "turns": 4, "pinned": False, "archived": False,
                "chat_usd": 0.02, "state": "idle"}}
        assert all(entry["created"] and entry["last"] for entry in listed["threads"])
        assert call("POST", "/chat/thread/meta", {"task": TASK_ID, "thread": A, "title": "My own title"}) == (
            200, {"meta": {"title": "My own title", "title_source": "operator", "pinned": False, "archived": False}})
        assert call("POST", "/chat", {"task": TASK_ID, "thread": A, "text": "Still mine?"})[0] == 200
        status, listed = call("GET", f"/chat/threads?task={TASK_ID}")  # `when` has whole seconds: compare by id
        assert {entry["id"]: (entry["title"], entry["title_source"]) for entry in listed["threads"]} == {
            A: ("My own title", "operator"), B: (CHAT_TITLE, "seat")}
        streams: dict[str, tuple[int, Any]] = {}
        both = ("c0000000-0003", "d0000000-0004")
        workers = [threading.Thread(target=lambda thread=thread: streams.update({thread: call(
            "POST", "/chat", {"task": TASK_ID, "thread": thread, "text": f"Ask {thread}", "stream": True})}))
            for thread in both]
        for worker in workers:
            worker.start()
        for worker in workers:
            worker.join(20)
        for thread in both:
            status, lines = streams[thread]
            assert status == 200 and lines[-1][1] == {"done": {**SHIPPED, "thread": thread, "title": CHAT_TITLE}}
        firsts = [streams[thread][1][0][0] for thread in both]
        ends = [streams[thread][1][-1][0] for thread in both]
        assert max(firsts) < min(ends)  # each stream's first delta came before either stream ended: at one time
        proc.send_signal(signal.SIGTERM)
        assert proc.wait(timeout=20) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
    assert not shim_log.exists()  # no call reached the binary's stand-in
    for thread in both:
        assert [turn["text"] for turn in _turns(root, thread)] == [f"Ask {thread}", CHAT_REPLY]
