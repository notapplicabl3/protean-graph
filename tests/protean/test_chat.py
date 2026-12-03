"""The chat seat (`graph/chat.py`) and the lobby's `POST /chat` and `GET /chat`, SPEC-chat checks 2 and 3 and
`docs/console-api.md` § Chat: a chat on a live session reads the record as saved and writes no byte of `task.json`; a
chat on a closed session answers; the seat's argv has no tool and no `--add-dir`; the message carries its keys and at
most the last 50 turns, never a failed seat turn; a `think` reaches the transcript and the answer; each refusal with
its status and text, in the wire's order; one chat in flight for each session; the chat budget, a failed call's spend
counted; a failed call's two lines; an interruption's seat turn written before it propagates; the 200-turn bound of
`GET /chat`; 401, 405 and 404 as on the other routes; neither the start lock nor the session's lock taken; `protean
lobby --dry` answers the fixed reply and reaches no real binary; `/sessions` lists `chat`; the prompt's pin. The runner
is injected (`ScriptedRunner`, whose chat queue never runs dry), so no model is called."""

from __future__ import annotations

import fcntl
import http.client
import json
import os
import shutil
import signal
import subprocess
import sys
import threading
import time
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any

import pytest

from protean import beat, dry, state
from protean.cli import DEFAULT_BRAIN
from protean.dry import CHAT_REPLY, CHAT_THINK, REPO, ScriptedRunner
from protean.graph import budget, chat, console, lobby
from protean.graph.budget import CAP_HIT, Caps, load_caps
from protean.runner import NO_MCP, RunResult
from protean.state import Decision, Delivered, Move, OpenItem, Predicate, Question, Root, Task, Thought, Unit, save

TASK_ID = "task-20261111T100000"
OTHER_ID = "task-20261111T110000"
OWN = object()  # the lobby's own token
# The key set moved when the message gained the session's `files` and `documents` (2026-11-18): the operator
# approved the move.
KEYS = ["operator", "thought", "thoughts", "delivered", "moves", "units", "questions", "memory", "files", "documents",
        "turns", "ask", "ask_files", "tick"]
HELD: list[Any] = []  # session locks this test holds as a live brain would, released after each test
VOICE = "# voice part\n"  # the scratch root's `voice.md`, after the chat prompt (`tests/protean/test_voice.py`)


@pytest.fixture(autouse=True)
def _release_locks() -> Iterator[None]:
    yield
    while HELD:
        HELD.pop().close()


def _prompted(root: Root) -> Root:
    root.path.mkdir(parents=True, exist_ok=True)
    root.chat_prompt.write_text("# chat prompt\n")
    root.voice_prompt.write_text(VOICE)
    return root


@pytest.fixture
def served(root: Root) -> Iterator[Callable[..., lobby.Lobby]]:
    """Start a lobby on `root` with the chat prompt and an injected runner (the scripted runner unless `runner` says
    otherwise), closed after the test. Its spawn refuses: no test here starts a brain."""
    opened: list[lobby.Lobby] = []

    def no_spawn(argv: list[str], **kwargs: Any) -> Any:
        raise AssertionError(f"a chat test spawned a brain: {argv}")

    def start(runner: Any = None, echo: Callable[[str], None] | None = None) -> lobby.Lobby:
        _prompted(root)
        desk = lobby.Lobby(root, spawn=no_spawn, echo=echo or (lambda _: None),
                           runner=ScriptedRunner([], []) if runner is None else runner)
        desk.start()
        opened.append(desk)
        return desk

    yield start
    for desk in opened:
        desk.close()


def _json(desk: lobby.Lobby, method: str, path: str, body: dict | None = None, token: object = OWN
          ) -> tuple[int, dict]:
    host, port = desk.address
    conn = http.client.HTTPConnection(host, port, timeout=30)
    headers = {} if token is None else {"Authorization": f"Bearer {desk.token if token is OWN else token}"}
    try:
        conn.request(method, path, body=None if body is None else json.dumps(body).encode(), headers=headers)
        resp = conn.getresponse()
        return resp.status, json.loads(resp.read())
    finally:
        conn.close()


def _post(desk: lobby.Lobby, text: str = "What did the session find?", task_id: str = TASK_ID) -> tuple[int, dict]:
    return _json(desk, "POST", "/chat", {"task": task_id, "text": text})


def _record(task_id: str = TASK_ID, **fields: Any) -> Task:
    """A session record with something in every part the seat reads."""
    base: dict[str, Any] = {
        "thought": "Add a.txt at the root.", "workspace": "/nowhere", "project": "demo",
        "created": "2026-11-11T10:00:00+00:00", "tick": 3, "standing": "a.txt is in. b.txt waits.",
        "open": [OpenItem("o1", "where b.txt goes")],
        "decided": [Decision("a.txt at the root", "2026-11-11T10:01:00+00:00", 1)],
        "moves": [Move("m1", "task", "task u-1", 0.2, "u-1 passed", units=["u-1"])],
        "units": [Unit("u-1", "write a.txt", [Predicate("file_exists", {"path": "a.txt"})], "passed", 1,
                    summary="wrote a.txt [grade: p1 file_exists: passed]", plain_summary="a.txt exists")],
        "questions": [Question("q1", "director", "keep b.txt short?", "question", status="answered", answer="yes")],
        "delivered": Delivered("**Delivered.** a.txt.\n\n**Where.** The root.\n\n**Unplanned, landed.** None.\n\n"
                            "**Open.** b.txt.", "2026-11-11T10:02:00+00:00", 3)}
    base.update(fields)
    return Task(task_id, **base)


def _saved(root: Root, task_id: str = TASK_ID, **fields: Any) -> Task:
    task = _record(task_id, **fields)
    save(root, task)
    return task


def _console_up(root: Root, task_id: str) -> None:
    """A live brain on `task_id`: its console file names this process, and this process holds the session's lock on
    its own descriptor, as `beat._task_lock` holds it."""
    console._write_private(root.console_file(task_id), {"host": "127.0.0.1", "port": 1, "token": "brain-token",
                                                        "pid": os.getpid(), "task": task_id})
    handle = (root.state_dir(task_id) / "lock").open("a+", encoding="utf-8")
    fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
    HELD.append(handle)


def _reply(reply: str = "The record shows a.txt.", think: str | None = None, cost: float = 0.1, **extra: Any
           ) -> dict:
    """A chat receipt, as the CLI prints it: its `result` the seat's object."""
    return {"type": "result", "is_error": False, "session_id": "c-1", "total_cost_usd": cost,
            "result": json.dumps({"reply": reply, "think": think}), **extra}


def _lines(root: Root, task_id: str = TASK_ID) -> list[dict]:
    path = root.chat_file(task_id)
    return [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []


def _stdin(runner: ScriptedRunner, n: int = -1) -> dict:
    return json.loads(runner.calls[n][1])


class Gate:
    """A runner that holds every call on `task_id` until `release` is set (`out` says one is held), then answers from
    the scripted runner; a call on another session answers at once."""

    def __init__(self, inner: ScriptedRunner, task_id: str = TASK_ID) -> None:
        self.inner, self.task_id = inner, task_id
        self.out, self.release = threading.Event(), threading.Event()

    def __call__(self, argv: list[str], stdin: str | None, cwd: Path, timeout: int) -> RunResult:
        if Path(cwd).parent.name == self.task_id:
            self.out.set()
            if not self.release.wait(10):
                raise RuntimeError("the test never released the call")
        return self.inner(argv, stdin, cwd, timeout)


def _in_background(desk: lobby.Lobby, answers: dict, key: str, task_id: str = TASK_ID) -> threading.Thread:
    thread = threading.Thread(target=lambda: answers.update({key: _post(desk, task_id=task_id)}))
    thread.start()
    return thread


# --- the record: live and closed sessions ---


def test_a_chat_on_a_live_session_reads_the_record_as_saved_and_leaves_task_json_byte_identical(root: Root, served):
    task = _saved(root)
    _console_up(root, TASK_ID)
    desk = served(runner := ScriptedRunner([], [], chat=[_reply("It wrote a.txt.")]))
    assert desk.live(TASK_ID)[0]  # a brain serves the session
    files = {path: path.read_bytes() for path in (root.task_file(TASK_ID), root.thought_file(TASK_ID))}
    assert not root.log_file(TASK_ID).exists()
    status, body = _post(desk, "What did u-1 deliver?")
    assert (status, body["reply"], body["think"]) == (200, "It wrote a.txt.", None)
    assert {path: path.read_bytes() for path in files} == files  # no byte of task.json or thought.md
    assert not root.log_file(TASK_ID).exists()  # and no log line
    sent = _stdin(runner)
    assert sent["tick"] == task.tick == 3 and sent["thought"]["standing"] == task.standing
    assert sent["moves"] == [{"id": "m1", "kind": "task", "line": "task u-1", "outcome": "u-1 passed"}]
    assert sent["delivered"] == task.delivered.text
    assert desk.live(TASK_ID)[0]  # the brain's lock was never taken from it


def test_a_chat_on_a_closed_session_answers(root: Root, served):
    _saved(root, terminal="stopped", stop_reason="closed")
    desk = served()
    status, body = _post(desk, "What did you leave open?")
    assert (status, body) == (200, {"reply": CHAT_REPLY, "think": CHAT_THINK, "cost_usd": 0.01, "chat_usd": 0.01,
                                    "chat_max_usd": 3.0})
    assert [(turn["who"], turn["text"]) for turn in _lines(root)] == [("operator", "What did you leave open?"),
                                                                     ("seat", CHAT_REPLY)]


# --- the seat: argv, message, decode ---


def test_the_seat_s_argv_has_no_tool_no_add_dir_and_no_user_settings(root: Root, served):
    _prompted(root)
    argv = chat.argv(Caps(chat_model="made-up-chat-6"), root, 0.0)
    assert argv[:2] == ["claude", "-p"] and argv[argv.index("--setting-sources") + 1] == ""
    assert argv[argv.index("--tools") + 1] == "" and argv.count("--tools") == 1  # `--tools ""`: no tool at all
    assert "--add-dir" not in argv and "--allowedTools" not in argv and "--resume" not in argv
    assert not {"Read", "Grep", "Glob", "Write", "Edit", "Bash"} & set(argv)
    assert not any("sandbox-exec" in arg for arg in argv)
    assert " ".join(NO_MCP) in " ".join(argv) and argv[argv.index("--output-format") + 1] == "json"
    assert argv[argv.index("--model") + 1] == "made-up-chat-6"
    assert argv[argv.index("--max-budget-usd") + 1] == "0.50"  # `chat_call_usd`
    assert chat.argv(Caps(), root, 2.8)[argv.index("--max-budget-usd") + 1] == "0.20"  # 3.00 less 2.80
    assert argv[argv.index("--system-prompt") + 1] == "# chat prompt\n" + "\n" + VOICE
    _saved(root)
    runner = ScriptedRunner([], [])
    assert _post(served(runner))[0] == 200
    (call, _, cwd, timeout), = runner.calls
    assert call == chat.argv(Caps(), root, 0.0) and timeout == Caps().chat_wall_seconds == 120
    assert cwd == root.chat_dir(TASK_ID).resolve() and list(cwd.iterdir()) == []  # an empty folder
    assert ScriptedRunner.seat(call) == "describer"  # the describer's shape: the folder tells the two apart


def test_the_message_carries_its_keys_and_bounds_turns_to_the_last_fifty(root: Root, served):
    _saved(root, thoughts=[Thought("Keep b.txt short.", "2026-11-11T10:01:30+00:00")])
    root.memory_file("demo").parent.mkdir(parents=True, exist_ok=True)
    earlier = {"session": "task-20261101T100000", "when": "2026-11-01T10:00:00+00:00", "event": "close",
               "thought": "an earlier thought", "standing": "done", "open": [], "decided": []}
    root.memory_file("demo").write_text(json.dumps(earlier) + "\n")
    for n in range(30):  # 60 good turns, then a failed seat turn
        chat.append(root, TASK_ID, chat.operator_turn(f"question {n}"))
        chat.append(root, TASK_ID, chat.seat_turn(f"answer {n}", None, 0.01))
    chat.append(root, TASK_ID, chat.operator_turn("question 30"))
    chat.append(root, TASK_ID, chat.failed_turn("shape", 0.02))
    runner = ScriptedRunner([], [])
    assert _post(served(runner), "And now?")[0] == 200
    sent = _stdin(runner)
    assert list(sent) == KEYS
    assert sent["operator"] == {"name": "the operator", "preferences": ""}
    assert sent["thought"] == {"seed": "Add a.txt at the root.", "standing": "a.txt is in. b.txt waits.",
                               "open": [{"id": "o1", "line": "where b.txt goes"}],
                               "decided": [{"text": "a.txt at the root", "created": "2026-11-11T10:01:00+00:00",
                                            "think": 1}]}
    assert sent["thoughts"] == ["Keep b.txt short."]  # the operator's later thoughts, the texts only
    assert sent["units"] == [{"id": "u-1", "intent": "write a.txt", "status": "passed",
                              "summary": "wrote a.txt [grade: p1 file_exists: passed]"}]
    assert sent["questions"] == [{"id": "q1", "asker": "director", "reason": "question", "text": "keep b.txt short?",
                                  "status": "answered", "answer": "yes"}]
    assert sent["memory"] == [earlier] and sent["ask"] == "And now?" and sent["tick"] == 3
    turns = sent["turns"]
    assert len(turns) == chat.TURNS_SENT == 50 and all(set(turn) == {"when", "who", "text", "think"} for turn in turns)
    expected = [text for n in range(30) for text in (f"question {n}", f"answer {n}")] + ["question 30"]
    assert [turn["text"] for turn in turns] == expected[-50:]  # newest last; the failed seat turn is never sent
    assert all(turn["text"] is not None for turn in turns)
    empty = chat.message(Task("t", "g", "/w"), root, [], "hi")
    assert (empty["delivered"], empty["moves"], empty["turns"], empty["memory"]) == (None, [], [], [])


def test_the_decode_takes_one_object_with_a_reply_and_a_null_or_text_think():
    def ran(result: Any, **extra: Any) -> RunResult:
        return RunResult(0, json.dumps({"type": "result", "is_error": False, "total_cost_usd": 0.1,
                                        "result": result, **extra}), "")

    assert chat.decode(ran('{"reply": "Yes.", "think": null}'))[1:] == (("Yes.", None), "ok")
    assert chat.decode(ran('Here: {"reply": " Yes. ", "think": " Add b.txt. "}'))[1:] == (("Yes.", "Add b.txt."),
                                                                                         "ok")
    assert chat.decode(ran('{"reply": "Yes."}'))[1] == ("Yes.", None)  # an absent think reads as null
    assert chat.decode(ran('{"reply": "Yes.", "think": ""}'))[1] == ("Yes.", None)
    for bad in ('{"reply": "", "think": null}', '{"think": "x"}', '{"reply": 5}', '{"reply": "a", "think": 5}',
                "no object", None):
        assert chat.decode(ran(bad))[1:] == (None, "shape"), bad
    assert chat.decode(ran('{"reply": "a"}', is_error=True))[1:] == (None, "refused")
    assert chat.decode(ran("", subtype=CAP_HIT))[1:] == (None, "cap_hit")
    assert chat.decode(RunResult(1, "not json", ""))[1:] == (None, "no_receipt")
    assert chat.decode(RunResult(-9, "", "", True))[1:] == (None, "timed_out")


def test_a_think_in_the_reply_reaches_the_transcript_and_the_answer(root: Root, served):
    _saved(root)
    desk = served(ScriptedRunner([], [], chat=[_reply("Then b.txt goes next.", "Add b.txt at the root.", 0.12)]))
    status, body = _post(desk, "let's do b.txt next")
    assert (status, body) == (200, {"reply": "Then b.txt goes next.", "think": "Add b.txt at the root.",
                                    "cost_usd": 0.12, "chat_usd": 0.12, "chat_max_usd": 3.0})
    operator, seat = _lines(root)
    assert (operator["who"], operator["text"], operator["think"], operator["cost_usd"]) == (
        "operator", "let's do b.txt next", None, None)
    assert (seat["who"], seat["text"], seat["think"], seat["cost_usd"]) == (
        "seat", "Then b.txt goes next.", "Add b.txt at the root.", 0.12)
    assert "error" not in seat and set(seat) == {"when", "who", "text", "think", "cost_usd"}
    status, page = _json(desk, "GET", f"/chat?task={TASK_ID}")
    assert (status, page["turns"], page["chat_usd"], page["chat_max_usd"]) == (200, [operator, seat], 0.12, 3.0)


# --- the refusals, in the wire's order ---


def test_each_refusal_before_the_call_has_its_status_and_text_in_the_wire_s_order(root: Root, served):
    _saved(root)
    root.state_dir("task-20261111T120000").mkdir(parents=True)
    root.task_file("task-20261111T120000").write_text("{")  # a record that does not load
    runner = ScriptedRunner([], [])
    desk = served(runner)

    def refused(body: dict, status: int, error: str) -> None:
        assert _json(desk, "POST", "/chat", body) == (status, {"ok": False, "error": error}), body

    for body in ({}, {"task": ""}, {"task": 5}, {"task": None}, {"text": "hi"}, {"task": "", "text": ""}):
        refused(body, 400, "chat needs task")  # first: before the text is read
    for text in (None, "", "   \n", 5, ["hi"]):
        refused({"task": TASK_ID, "text": text}, 400, "text must be a non-empty string")
        refused({"task": "task-20991231T000000", "text": text}, 400, "text must be a non-empty string")  # before 404
    refused({"task": "task-20991231T000000", "text": "x" * 8001}, 400, "text is longer than 8000 characters")
    for name in ("task-20991231T000000", "..", "../x"):
        refused({"task": name, "text": "hi"}, 404, f"no session {name}")
    status, body = _json(desk, "POST", "/chat", {"task": "task-20261111T120000", "text": "hi"})
    assert status == 404 and body["error"].startswith("session task-20261111T120000 does not load: ")
    assert runner.calls == [] and not root.chat_file(TASK_ID).exists()  # nothing called, nothing written
    assert _post(desk, "x" * 8000)[0] == 200  # 8000 characters is the limit, not over it


def test_a_second_chat_while_one_is_in_flight_is_409_before_the_budget_and_another_session_answers(root: Root,
                                                                                                   served):
    _saved(root)
    _saved(root, OTHER_ID)
    root.config_file.parent.mkdir(parents=True, exist_ok=True)
    gate = Gate(ScriptedRunner([], []))
    desk = served(gate)
    answers: dict[str, tuple[int, dict]] = {}
    first = _in_background(desk, answers, "first")
    try:
        assert gate.out.wait(10)
        assert _post(desk, "again") == (409, {"ok": False, "error": "a chat is in flight"})
        root.config_file.write_text(json.dumps({"chat_max_usd": 0.1}))  # the budget is now spent too: in flight first
        assert _post(desk, "and again") == (409, {"ok": False, "error": "a chat is in flight"})
        assert _json(desk, "POST", "/chat", {"task": TASK_ID, "text": ""})[0] == 400  # the 400s come before it
        root.config_file.unlink()
        assert _post(desk, task_id=OTHER_ID)[0] == 200  # one in flight for each session, not one for the lobby
        assert [turn["who"] for turn in _lines(root)] == ["operator"]  # the refused presses wrote nothing
    finally:
        gate.release.set()
        first.join(10)
    assert answers["first"][0] == 200 and _post(desk, "now")[0] == 200  # the slot is free once the call ends
    assert [turn["who"] for turn in _lines(root)] == ["operator", "seat", "operator", "seat"]


@pytest.mark.parametrize("entry, reason, cost", [
    ({"timed_out": True}, "timed_out", 0.5),
    ({"stdout": "not a receipt"}, "no_receipt", 0.5),
    ({"type": "result", "is_error": True, "subtype": CAP_HIT, "total_cost_usd": 0.5, "session_id": "c"}, "cap_hit",
     0.5),
    ({"type": "result", "is_error": True, "subtype": "error_during_execution", "total_cost_usd": 0.2,
      "result": '{"reply": "x"}', "session_id": "c"}, "refused", 0.2),
    (_reply() | {"result": "I cannot answer in JSON."}, "shape", 0.1),
], ids=["timed_out", "no_receipt", "cap_hit", "refused", "shape"])
def test_a_failed_call_is_502_and_leaves_the_operator_s_turn_and_a_seat_turn_with_its_error(
        root: Root, served, entry: dict, reason: str, cost: float):
    _saved(root)
    runner = ScriptedRunner([], [], chat=[entry])
    desk = served(runner)
    assert _post(desk, "Why u-1?") == (502, {"ok": False, "error": f"chat seat: {reason}"})
    operator, seat = _lines(root)
    assert {k: v for k, v in operator.items() if k != "when"} == {"who": "operator", "text": "Why u-1?",
                                                                  "think": None, "cost_usd": None}
    assert {k: v for k, v in seat.items() if k != "when"} == {"who": "seat", "text": None, "think": None,
                                                              "cost_usd": cost, "error": reason}
    status, page = _json(desk, "GET", f"/chat?task={TASK_ID}")
    assert (status, page["chat_usd"]) == (200, cost) and page["turns"] == [operator, seat]  # its spend counts
    assert _post(desk, "Try again.")[0] == 200
    assert [(t["who"], t["text"]) for t in _stdin(runner)["turns"]] == [("operator", "Why u-1?")]  # never sent
    assert len(_lines(root)) == 4


def test_the_budget_409_clips_each_cap_to_what_is_left_and_counts_a_failed_call_s_spend(root: Root, served):
    _prompted(root)
    root.config_file.write_text(json.dumps({"chat_call_usd": 0.8, "chat_max_usd": 1.5}))
    _saved(root)
    refusal = {"type": "result", "is_error": True, "subtype": "error_during_execution", "total_cost_usd": 0.2,
               "session_id": "c"}
    runner = ScriptedRunner([], [], chat=[{"timed_out": True}, refusal])  # then the fixed reply at $0.01
    desk = served(runner)
    assert _post(desk)[0] == 502  # charged its clipped cap, 0.80
    assert _post(desk)[0] == 502  # 0.70 left: a cap of 0.70, charged the receipt's 0.20
    status, body = _post(desk)  # 0.50 left: a cap of 0.50, at the floor
    assert (status, body["chat_usd"], body["chat_max_usd"]) == (200, 1.01, 1.5)
    caps = [call[call.index("--max-budget-usd") + 1] for call, _, _, _ in runner.calls]
    assert caps == ["0.80", "0.70", "0.50"]
    before = root.chat_file(TASK_ID).read_bytes()
    assert _post(desk) == (409, {"ok": False, "error": "chat budget spent: $1.01 of $1.50"})
    assert len(runner.calls) == 3 and root.chat_file(TASK_ID).read_bytes() == before  # no call, no turn
    status, page = _json(desk, "GET", f"/chat?task={TASK_ID}")
    assert (status, page["chat_usd"], page["chat_max_usd"]) == (200, 1.01, 1.5)
    assert [turn.get("error") for turn in page["turns"] if turn["who"] == "seat"] == ["timed_out", "refused", None]
    saved = state.load(root, TASK_ID)  # the session's ledger never saw the chat
    assert (saved.cost_usd, budget.counted_usd(saved), saved.calls) == (0.0, 0.0, [])
    assert "chat" not in root.task_file(TASK_ID).read_text()


def test_an_interruption_writes_the_interrupted_seat_turn_before_it_propagates(root: Root, served):
    task = _saved(root)
    seen: list[list[dict]] = []

    def stop(argv: list[str], stdin: str | None, cwd: Path, timeout: int) -> RunResult:
        seen.append(_lines(root))  # what is on disk the moment the runner is called
        raise KeyboardInterrupt

    flight = chat.prepare(_prompted(root), task, Caps(), "Stop here.")
    with pytest.raises(KeyboardInterrupt):
        chat.call(flight, stop)
    assert [[turn["who"] for turn in lines] for lines in seen] == [["operator"]]  # written before the call
    assert {k: v for k, v in _lines(root)[-1].items() if k != "when"} == {
        "who": "seat", "text": None, "think": None, "cost_usd": 0.5, "error": "interrupted"}
    echoed: list[str] = []

    def breaks(argv: list[str], stdin: str | None, cwd: Path, timeout: int) -> RunResult:
        raise RuntimeError("the seat's process could not start")

    desk = served(breaks, echo=echoed.append)
    assert _post(desk, "Again?") == (502, {"ok": False, "error": "chat seat: interrupted"})
    assert [(t["who"], t.get("error")) for t in _lines(root)] == [("operator", None), ("seat", "interrupted")] * 2
    assert echoed == [(f"lobby: the chat seat's call on {TASK_ID} raised RuntimeError: the seat's process could not "
                      "start")]
    assert _json(desk, "GET", f"/chat?task={TASK_ID}")[1]["chat_usd"] == 1.0  # both cut calls, at their caps


def test_a_lobby_closed_while_a_chat_is_in_flight_writes_its_interrupted_turn_once(root: Root, served):
    """SIGINT and SIGTERM close the lobby (`lobby.run`): the chat in flight gets its failed seat turn there, and the
    call that returns after it writes no second one."""
    _saved(root)
    gate = Gate(ScriptedRunner([], []))
    desk = served(gate)
    answers: dict[str, tuple[int, dict]] = {}
    first = _in_background(desk, answers, "first")
    try:
        assert gate.out.wait(10)
        desk.close()
        assert [(t["who"], t.get("error"), t["cost_usd"]) for t in _lines(root)] == [("operator", None, None),
                                                                                    ("seat", "interrupted", 0.5)]
    finally:
        gate.release.set()
        first.join(10)
    assert answers["first"] == (502, {"ok": False, "error": "chat seat: interrupted"})
    assert len(_lines(root)) == 2


def test_a_chat_that_the_close_finds_before_its_call_opened_never_calls_the_seat(root: Root, served):
    """The review of 2026-11-11, finding 1: a close during the preparation of a chat, or before its operator turn is
    written, must stop that call. Else a paid call starts after the close, and nothing holds its spend."""
    task = _saved(root)
    runner = ScriptedRunner([], [])
    flight = chat.prepare(_prompted(root), task, Caps(), "Cut before the call.")
    assert flight.interrupt() is False  # the close finds a flight that has not opened: no turn to write yet
    with pytest.raises(console.Refused) as cut:
        chat.call(flight, runner)
    assert (cut.value.status, str(cut.value)) == (502, "chat seat: interrupted")
    assert runner.calls == [] and _lines(root) == []  # no call, so no spend and no turn
    desk = served(runner)
    desk.close()  # a request that a handler thread still holds after the close
    with pytest.raises(console.Refused) as late:
        desk.chat_turn({"task": TASK_ID, "text": "After the close."})
    assert (late.value.status, str(late.value)) == (502, "chat seat: interrupted")
    assert runner.calls == [] and _lines(root) == []


def test_chat_refuses_a_record_that_names_another_id(root: Root, served):
    """The review of 2026-11-11, finding 2: a `task.json` under another directory names another session. No chat
    path is built from the id inside it, as `/land` builds none."""
    task = _saved(root)
    other = "task-20261109T130000"
    root.state_dir(other).mkdir(parents=True)
    shutil.copy(root.task_file(task.id), root.task_file(other))
    runner = ScriptedRunner([], [])
    desk = served(runner)
    refusal = {"ok": False, "error": f"session {other}: its record names another id"}
    assert _post(desk, task_id=other) == (500, refusal)
    assert _json(desk, "GET", f"/chat?task={other}") == (500, refusal)
    assert runner.calls == [] and _lines(root) == [] and _lines(root, other) == []


def test_a_cut_call_whose_seat_turn_cannot_be_written_still_answers(root: Root, served):
    """The review of 2026-11-11, finding 3: the runner raises, and the transcript cannot take the failed turn. The
    client gets the transcript's `500`, never a closed connection; a signal still propagates as itself."""
    _saved(root)

    def locks_then(error: BaseException) -> Callable[..., RunResult]:
        def runner(argv: list[str], stdin: str | None, cwd: Path, timeout: int) -> RunResult:
            root.chat_file(TASK_ID).chmod(0o400)  # the operator's turn is in; the seat's turn cannot follow
            raise error
        return runner

    desk = served(locks_then(RuntimeError("the seat's process could not start")))
    try:
        status, answer = _post(desk)
        assert status == 500 and answer["error"].startswith("chat transcript: ")
        root.chat_file(TASK_ID).chmod(0o600)
        flight = chat.prepare(root, state.load(root, TASK_ID), Caps(), "Again?")
        with pytest.raises(KeyboardInterrupt):
            chat.call(flight, locks_then(KeyboardInterrupt()))
    finally:
        root.chat_file(TASK_ID).chmod(0o600)


def test_a_reply_too_deep_to_decode_is_a_failed_turn_with_its_spend(root: Root, served):
    """The review of 2026-11-11, finding 4: a `result` nested past the decoder's depth is `shape`, with the call's
    spend in its failed turn, never an exception that leaves the call unbooked."""
    _saved(root)
    deep = '{"reply": ' + "[" * 100_000
    assert chat.answer_of(deep) is None
    runner = ScriptedRunner([], [], chat=[{"type": "result", "is_error": False, "session_id": "c-1",
                                          "total_cost_usd": 0.07, "result": deep}])
    assert _post(served(runner)) == (502, {"ok": False, "error": "chat seat: shape"})
    assert [(t["who"], t.get("error"), t["cost_usd"]) for t in _lines(root)] == [("operator", None, None),
                                                                                ("seat", "shape", 0.07)]


# --- GET /chat ---


def test_get_chat_serves_the_last_200_turns_oldest_first_and_the_spend_of_the_whole_file(root: Root, served):
    _saved(root)
    desk = served()
    assert _json(desk, "GET", f"/chat?task={TASK_ID}") == (200, {
        "turns": [], "chat_usd": 0.0, "chat_max_usd": 3.0, "context_turns": 50, "context_left": 50, "context_cut": 0})
    for n in range(125):
        chat.append(root, TASK_ID, chat.operator_turn(f"q{n}"))
        chat.append(root, TASK_ID, chat.seat_turn(f"a{n}", None, 0.01))
    with root.chat_file(TASK_ID).open("a") as handle:
        handle.write('not a turn\n[1, 2]\n{"who": "seat", "text": "a partial line wri')  # skipped, all three
    status, page = _json(desk, "GET", f"/chat?task={TASK_ID}")
    assert status == 200 and len(page["turns"]) == chat.TURNS_SERVED == 200
    assert [turn["text"] for turn in page["turns"]] == [t for n in range(25, 125) for t in (f"q{n}", f"a{n}")]
    assert page["chat_usd"] == 1.25 and page["chat_max_usd"] == 3.0  # 125 seat turns of the whole file, not 100
    # the 250 good turns of the whole file, not the 200 served: the seat reads the last 50, and 200 are cut off
    assert (page["context_turns"], page["context_left"], page["context_cut"]) == (50, 0, 200)


def test_get_chat_counts_the_turns_left_before_the_cutoff_and_the_turns_cut_off(root: Root, served):
    """`context_turns` is the turns that the seat's message carries at most, `context_left` how many more turns the
    thread takes before its oldest turn leaves the message, and `context_cut` the turns that the next message leaves
    out. A failed seat turn is never sent, so it is never counted."""
    _saved(root)
    desk = served()

    def counts() -> tuple[int, int, int]:
        status, page = _json(desk, "GET", f"/chat?task={TASK_ID}")
        assert status == 200
        return page["context_turns"], page["context_left"], page["context_cut"]

    for n in range(21):
        chat.append(root, TASK_ID, chat.operator_turn(f"q{n}"))
        chat.append(root, TASK_ID, chat.seat_turn(f"a{n}", None, 0.01))
    assert counts() == (50, 8, 0)  # 42 turns
    chat.append(root, TASK_ID, chat.operator_turn("q21"))
    chat.append(root, TASK_ID, chat.failed_turn("shape", 0.02))
    assert counts() == (50, 7, 0)  # the question counts, the failed seat turn does not
    for n in range(22, 25):
        chat.append(root, TASK_ID, chat.operator_turn(f"q{n}"))
        chat.append(root, TASK_ID, chat.seat_turn(f"a{n}", None, 0.01))
    assert counts() == (50, 1, 0)  # 49 turns
    chat.append(root, TASK_ID, chat.operator_turn("q25"))
    assert counts() == (50, 0, 0)  # 50 turns: the next message still carries each of them
    chat.append(root, TASK_ID, chat.seat_turn("a25", None, 0.01))
    chat.append(root, TASK_ID, chat.operator_turn("q26"))
    chat.append(root, TASK_ID, chat.seat_turn("a26", None, 0.01))
    assert counts() == (50, 0, 3)  # 53 turns: the oldest 3 are cut off
    assert len(chat.sent(chat.read(root, TASK_ID))) == 50


# --- the route, the locks, the capability ---


def test_chat_answers_401_405_and_404_as_the_other_routes(root: Root, served):
    _saved(root)
    desk = served(runner := ScriptedRunner([], []))
    for method, path, body in (("GET", f"/chat?task={TASK_ID}", None), ("POST", "/chat", {"task": TASK_ID,
                                                                                         "text": "hi"})):
        for token in (None, "not-the-token", desk.token[:-1]):
            assert _json(desk, method, path, body, token) == (401, {"ok": False, "error": "unauthorized"}), token
    for method in ("PUT", "DELETE", "PATCH"):
        assert _json(desk, method, "/chat", {"task": TASK_ID, "text": "hi"}) == (
            405, {"ok": False, "error": "/chat takes GET or POST"}), method
    assert _json(desk, "POST", "/session", {}) == (405, {"ok": False, "error": "/session takes GET"})  # unchanged
    assert _json(desk, "GET", "/land") == (405, {"ok": False, "error": "/land takes POST"})
    assert _json(desk, "GET", "/chats") == (404, {"ok": False, "error": "no endpoint /chats"})
    for path, status, error in (("/chat", 400, "/chat needs task"), ("/chat?task=", 400, "/chat needs task"),
                                (f"/chat?task={TASK_ID}&task={TASK_ID}", 400, "/chat takes one task"),
                                ("/chat?task=task-20991231T000000", 404, "no session task-20991231T000000"),
                                ("/chat?task=..", 404, "no session .."), ("/chat?task=..%2Fx", 404, "no session ../x")):
        assert _json(desk, "GET", path) == (status, {"ok": False, "error": error}), path
    assert runner.calls == [] and not root.chat_file(TASK_ID).exists()


def test_the_chat_takes_neither_the_start_lock_nor_the_session_s_lock(root: Root, served):
    _saved(root)
    gate = Gate(ScriptedRunner([], []))
    desk = served(gate)
    answers: dict[str, tuple[int, dict]] = {}
    first = _in_background(desk, answers, "first")
    try:
        assert gate.out.wait(10)
        assert desk._spawning.acquire(blocking=False)  # a start, a resume or a land would not wait for the chat
        desk._spawning.release()
        assert beat.live_holder(root, TASK_ID) is None  # nor would a brain that takes the session's lock
        with beat._task_lock(root, TASK_ID):
            pass
    finally:
        gate.release.set()
        first.join(10)
    assert answers["first"][0] == 200
    with desk._spawning:  # held by a start, a resume or a land: the chat answers all the same
        _console_up(root, TASK_ID)  # and a brain holds the session's lock
        assert _post(desk, "While you run?")[0] == 200


def test_protean_lobby_dry_answers_the_fixed_reply_and_reaches_no_real_binary(root: Root, tmp_path: Path,
                                                                             monkeypatch: pytest.MonkeyPatch):
    """`protean lobby --dry`, as `python -m protean.cli` runs it, on a root seeded as `protean dry` seeds one: the chat
    is the scripted seat's fixed reply, and the shim on PATH records no call. The same chat through the default runner
    reaches the shim: that is the real binary's seat."""
    root.path.mkdir(parents=True)
    for name in dry.SEED_FILES:
        shutil.copy2(REPO / "brain" / "protean" / name, root.path / name)
    _saved(root)
    shim_log = tmp_path / "shim.log"
    proc = subprocess.Popen([sys.executable, "-m", "protean.cli", "--brain", str(root.path), "lobby", "--dry"],
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                            env={**os.environ, "PYTHONUNBUFFERED": "1", "PROTEAN_SHIM_LOG": str(shim_log)})
    try:
        deadline = time.monotonic() + 20
        while not root.lobby_file.exists() and time.monotonic() < deadline and proc.poll() is None:
            time.sleep(0.05)
        info = json.loads(root.lobby_file.read_text())

        def call(method: str, path: str, body: dict | None = None) -> tuple[int, dict]:
            conn = http.client.HTTPConnection(info["host"], info["port"], timeout=10)
            try:
                conn.request(method, path, body=None if body is None else json.dumps(body).encode(),
                             headers={"Authorization": f"Bearer {info['token']}"})
                resp = conn.getresponse()
                return resp.status, json.loads(resp.read())
            finally:
                conn.close()

        assert call("POST", "/chat", {"task": TASK_ID, "text": "What is open?"}) == (
            200, {"reply": CHAT_REPLY, "think": CHAT_THINK, "cost_usd": 0.01, "chat_usd": 0.01, "chat_max_usd": 25.0})
        status, page = call("GET", f"/chat?task={TASK_ID}")
        assert status == 200 and [turn["text"] for turn in page["turns"]] == ["What is open?", CHAT_REPLY]
        # The written list is in test_lobby.py (test_sessions_lists_memory_among_the_lobby_s_capabilities).
        assert call("GET", "/sessions")[1]["capabilities"] == [*lobby.CAPABILITIES, "chat_web"]  # and the web (2026-11-29)
        proc.send_signal(signal.SIGTERM)
        assert proc.wait(timeout=20) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
    assert not shim_log.exists()  # no call reached the binary's stand-in
    monkeypatch.setenv("PROTEAN_SHIM_LOG", str(shim_log))
    real = lobby.Lobby(root)  # the default runner: `real_runner`, the shim first on PATH
    assert real.runner is lobby.real_runner
    real.start()
    try:
        assert _json(real, "POST", "/chat", {"task": TASK_ID, "text": "And through the binary?"}) == (
            502, {"ok": False, "error": "chat seat: no_receipt"})
    finally:
        real.close()
    logged = shim_log.read_text()  # one call, its argv on one line but the prompt's own newlines
    assert logged.startswith("-p --setting-sources ") and logged.count("-p --setting-sources ") == 1


def test_sessions_lists_chat_among_the_lobby_s_capabilities(root: Root, served):
    status, body = _json(served(), "GET", "/sessions")
    # The written list is in test_lobby.py (test_sessions_lists_memory_among_the_lobby_s_capabilities).
    assert status == 200 and body["capabilities"] == list(lobby.CAPABILITIES)
    assert "/chat" in lobby.GETS and "/chat" in lobby.POSTS and "chat" in lobby.CAPABILITIES


def test_the_caps_carry_the_chat_s_four_keys_and_the_tracked_config_pins_them(root: Root):
    caps = Caps()
    assert (caps.chat_call_usd, caps.chat_max_usd, caps.chat_wall_seconds, caps.chat_model) == (
        0.5, 3.0, 120, "claude-opus-5")
    shipped = load_caps(Root(DEFAULT_BRAIN))
    assert (shipped.chat_call_usd, shipped.chat_max_usd, shipped.chat_wall_seconds, shipped.chat_model) == (
        2.0, 25.0, 240, "claude-opus-5")  # the tracked caps and wall are above the code's defaults
    assert shipped.chat_model in shipped.prices  # priced as every seat's model
    root.path.mkdir(parents=True)
    root.config_file.write_text(json.dumps({"chat_model": ""}))
    with pytest.raises(ValueError, match=": chat_model must be a non-empty string"):
        load_caps(root)


# --- check 4: the prompt's pin ---


def test_the_chat_prompt_says_it_has_no_tool_never_acts_does_not_invent_and_answers_the_json_shape():
    text = (REPO / "brain" / "protean" / "chat.md").read_text(encoding="utf-8")
    # The "no tool" sentence moved when a session's files gave the seat `Read` (2026-11-18): the operator approved it.
    # The "read only" sentence moved with the review's fix of the Read grant: it names the files that `files` lists.
    # The two tool sentences became one when the seat took the web (2026-11-29): the operator approved it.
    for sentence in ("You read only this message and the files that `files` lists.",
                     "When `files` is not empty, you have the tool Read", "You never act",
                     "Do not invent a fact, a file, a result or a reason.",
                     "Answer with one JSON object and nothing else.", '{"reply": "...", "think": null}',
                     '{"reply": "...", "think": "..."}', "Use the operator's words as far as possible.",
                     "`tick`: the tick of the record that you read.", "You never send it.",
                     # The math line came with decision 14 of SPEC-modes (2026-11-19), which the operator approved.
                     "- Math: write math in `reply` as LaTeX.",
                     (r"Put math inside a sentence between `\(` and `\)`, and a formula on its own line between `\[` "
                     r"and `\]`."),
                     r"In your JSON answer, write each backslash twice: `\\frac{a}{b}` gives `\frac{a}{b}`.",
                     # The title line came with the seat's title for a thread (2026-11-19), which the operator approved.
                     ("- `title`: only in your first reply, when `turns` holds no turn of the seat, add `title`: three "
                     "to six words that name the conversation.")):
        assert sentence in text, sentence
    assert all(f"`{key}`" in text for key in KEYS)  # every key of the message is named
    assert "the operator" in text
    assert "chat.md" in dry.SEED_FILES  # a dry root gets it, so `protean lobby --dry` answers on it


def test_the_chat_prompt_says_a_claim_comes_from_the_message_or_from_a_file_that_files_lists():
    """The prompt grants Read on the files that `files` lists, so the rule on where a claim comes from names those
    files too (the sentence on what the seat reads is pinned above), and no sentence names the message alone."""
    text = (REPO / "brain" / "protean" / "chat.md").read_text(encoding="utf-8")
    # The rule gained the page when the seat took the web (2026-11-29): the operator approved it.
    assert ("Every claim comes from the message or from a file that `files` lists, or from a page that you read and "
            "name.") in text
    assert "Every claim comes from the message." not in text and "You read only this message." not in text
