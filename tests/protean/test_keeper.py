"""The keeper of an aemorph (`graph/keeper.py`, the keeper's part of `graph/lobby.py`, the log of `graph/aemorph.py`,
`brain/protean/keeper.md`, `dry.py`), `docs/console-api.md` § Aemorphs.

After each exchange of a chat of an aemorph, and after a creation, the lobby makes one call of the keeper in the
background, under the aemorph's lock. Its answer can rewrite the aemorph's instructions and memory, each within its
bound, and each call writes one entry to the aemorph's log, `state/lobby/aemorphs/<id>/log.jsonl`. The operator edits
a text (`POST /aemorph/text`) and puts back the text of before of an entry (`POST /aemorph/restore`), and reads one
entry whole (`GET /aemorph/log`). These tests prove: the apply of an answer (two nulls, a text, a text over its bound,
another shape); a keeper that fails or that the close cuts; the order of the answer and the keeper; two keepers in
sequence; the edit, the put-back and their refusals; the cap, the model and the spend; no keeper for a question chat
or after a failed seat turn; the start; the state; the log's rows; the message; the capability; the dry keeper; the
prompt's pin; the caps. Each runner is injected, so no model is called; a test waits for a keeper with
`Lobby.wait_keepers` or an event, never for a fixed time."""

from __future__ import annotations

import http.client
import json
import os
import re
import shutil
import threading
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any

import pytest

from protean import dry
from protean.dry import CHAT_REPLY, CHAT_TITLE, KEPT_WHY, REPO, ScriptedRunner
from protean.graph import aemorph as aemorphs
from protean.graph import chat, console, keeper, lobby
from protean.graph.budget import Caps, load_caps
from protean.runner import NO_MCP, RunResult
from protean.state import Root

C = "c0000000-0001"  # chats of an aemorph, ids as a client makes them
D = "d0000000-0002"
Q = "q0000000-0001"  # a question chat
UNKNOWN = "e0000000-0000-4000-8000-000000000000"  # an aemorph id that no aemorph has
ABOUT = "Help me with the homework of algebra."
KEEPER_PROMPT = "# keeper prompt\n"
VOICE = "# voice part\n"  # the scratch root's `voice.md`, after each prompt (`tests/protean/test_voice.py`)
ENTRY_KEYS = ["n", "when", "who", "kind", "chat", "turn", "why", "cost_usd", "changed", "before", "after", "error",
              "refused"]
ROW_KEYS = [key for key in ENTRY_KEYS if key not in ("before", "after")]
MESSAGE_KEYS = ["operator", "aemorph", "instructions", "memory", "bounds", "chats", "exchange", "from_chat", "steer",
                "log"]
NULLS = {"instructions": None, "memory": None}


def _answer(instructions: str | None = None, memory: str | None = None, why: str = "No change.", cost: float = 0.02,
            raw: str | None = None) -> dict[str, Any]:
    """A keeper's receipt: its `result` is the answer object, or `raw` as it is."""
    result = raw if raw is not None else json.dumps({"instructions": instructions, "memory": memory, "why": why})
    return {"type": "result", "is_error": False, "session_id": "k-1", "total_cost_usd": cost, "result": result}


class Keeper:
    """A keeper runner: each call takes the next step (a receipt, `{"timed_out": true}`, `{"stdout": ...}`, `{"raise":
    ...}`, or a callable that answers in its place); with no step left, two nulls at $0.02. It records each call."""

    def __init__(self, *steps: Any) -> None:
        self.steps = list(steps)
        self.calls: list[tuple[list[str], str | None, Path, int]] = []

    def __call__(self, argv: list[str], stdin: str | None, cwd: Path, timeout: int) -> RunResult:
        self.calls.append((argv, stdin, cwd, timeout))
        step = self.steps.pop(0) if self.steps else _answer()
        if callable(step):
            return step(argv, stdin, cwd, timeout)
        if "raise" in step:
            raise RuntimeError(step["raise"])
        if step.get("timed_out"):
            return RunResult(-9, "", "", True)
        if "stdout" in step:
            return RunResult(1, step["stdout"], "scripted: no receipt")
        return RunResult(0, json.dumps(step), "")

    def messages(self) -> list[dict[str, Any]]:
        return [json.loads(stdin) for _, stdin, _, _ in self.calls]


class Hold:
    """A step that holds its call until `release` is set (10 s at most), then answers `answer`; `entered` is set once
    the call is in."""

    def __init__(self, answer: dict[str, Any] | None = None) -> None:
        self.answer = answer or _answer()
        self.entered, self.release = threading.Event(), threading.Event()

    def __call__(self, argv: list[str], stdin: str | None, cwd: Path, timeout: int) -> RunResult:
        self.entered.set()
        if not self.release.wait(10):
            raise RuntimeError("the test never released the keeper")
        return RunResult(0, json.dumps(self.answer), "")


@pytest.fixture
def served(root: Root) -> Iterator[Callable[..., lobby.Lobby]]:
    """A lobby on `root` with the chat prompts and the keeper's, `config.json` as `config` gives it (none: no file),
    the keeper runner `keeper` and the chat runner `runner` (a `ScriptedRunner`, which answers each chat with the fixed
    reply at $0.01), closed after the test; its spawn refuses."""
    opened: list[lobby.Lobby] = []

    def no_spawn(argv: list[str], **kwargs: Any) -> Any:
        raise AssertionError(f"a keeper test spawned a brain: {argv}")

    def start(keeper_runner: Any = None, runner: Any = None, config: dict | None = None) -> lobby.Lobby:
        root.path.mkdir(parents=True, exist_ok=True)
        for prompt in (root.chat_prompt, root.chat_home_prompt, root.chat_about_prompt, root.chat_aemorph_prompt):
            prompt.write_text("# chat prompt\n")
        root.keeper_prompt.write_text(KEEPER_PROMPT)
        root.voice_prompt.write_text(VOICE)
        if config is not None:
            root.config_file.write_text(json.dumps(config))
        desk = lobby.Lobby(root, spawn=no_spawn, echo=lambda _: None,
                           runner=ScriptedRunner([], []) if runner is None else runner,
                           keeper=Keeper() if keeper_runner is None else keeper_runner)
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


def _make(desk: lobby.Lobby, about: str = ABOUT, name: str = "Algebra course") -> str:
    """One `POST /aemorphs` that answers `200`, then the wait for its keeper; the aemorph's id."""
    status, body = _json(desk, "POST", "/aemorphs", {"name": name, "about": about})
    assert status == 200, body
    assert desk.wait_keepers(10)
    return body["id"]


def _send(desk: lobby.Lobby, aemorph: str, text: str, thread: str = C, **extra: Any) -> tuple[int, dict]:
    """One plain `POST /chat` in a chat of an aemorph; it does not wait for the keeper."""
    return _json(desk, "POST", "/chat", {"aemorph": aemorph, "thread": thread, "text": text, **extra})


def _stream(desk: lobby.Lobby, body: dict) -> list[dict]:
    status, kind, raw = _raw(desk, "POST", "/chat", json.dumps({**body, "stream": True}).encode())
    assert (status, kind) == (200, "application/x-ndjson"), raw
    return [json.loads(line) for line in raw.splitlines()]


def _view(desk: lobby.Lobby, aemorph: str) -> dict:
    status, body = _json(desk, "GET", f"/aemorph?id={aemorph}")
    assert status == 200, body
    return body


def _texts(root: Root, aemorph: str) -> tuple[bytes, bytes]:
    return root.aemorph_instructions_file(aemorph).read_bytes(), root.aemorph_memory_file(aemorph).read_bytes()


def _log(root: Root, aemorph: str) -> list[dict]:
    return [json.loads(line) for line in root.aemorph_log_file(aemorph).read_text().splitlines()]


def _turns(root: Root, aemorph: str, thread: str = C) -> list[dict]:
    path = root.thread_file(None, thread, aemorph=aemorph)
    return [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []


def _refused(got: tuple[int, dict], status: int, error: str) -> None:
    assert got == (status, {"ok": False, "error": error})


# --- check 5: the apply of an answer ---


def test_an_answer_with_two_nulls_changes_no_file_and_writes_one_entry_with_changed_empty(root: Root, served):
    kept = Keeper(_answer(why="Nothing to keep yet."), _answer(), _answer(instructions=ABOUT, why="The same text."))
    desk = served(kept)
    aemorph = _make(desk)
    before = _texts(root, aemorph)
    assert _send(desk, aemorph, "First question.")[0] == 200
    assert desk.wait_keepers(10)
    assert _send(desk, aemorph, "Second question.")[0] == 200  # a text equal to the text now is no change
    assert desk.wait_keepers(10)
    assert _texts(root, aemorph) == before == (ABOUT.encode(), b"")
    log = _log(root, aemorph)
    assert [entry["n"] for entry in log] == [1, 2, 3, 4] and all(list(entry) == ENTRY_KEYS for entry in log)
    assert [(entry["who"], entry["kind"], entry["changed"], entry["error"]) for entry in log] == [
        ("operator", "start", ["instructions"], None), ("keeper", "start", [], None),
        ("keeper", "refresh", [], None), ("keeper", "refresh", [], None)]
    assert {key: value for key, value in log[2].items() if key != "when"} == {
        "n": 3, "who": "keeper", "kind": "refresh", "chat": C, "turn": 2, "why": "No change.", "cost_usd": 0.02,
        "changed": [], "before": NULLS, "after": NULLS, "error": None, "refused": []}
    assert (log[1]["chat"], log[1]["turn"], log[1]["why"]) == (None, None, "Nothing to keep yet.")
    assert (log[3]["turn"], log[3]["why"]) == (4, "The same text.")
    assert len(kept.calls) == 3


def test_an_answer_with_a_text_replaces_it_and_the_entry_holds_the_bytes_of_before_and_after(root: Root, served):
    first = "You are a tutor of algebra.\r\n\tUse short steps. Café, naïve, ✓ \n"
    memory = "Focus: homework 6.\n- First question [[c0000000-0001#2]]\n"
    both = ("You are a tutor of algebra.\n", "Focus: homework 7.\n")
    kept = Keeper(_answer(instructions=first, why="The first instructions."),
                  _answer(memory=memory, why="A pointer to the first chat."),
                  _answer(*both, why="The focus moved."),
                  _answer(raw='{"instructions": null, "memory": "Use \\frac{a}{b} and \\theta.", "why": "Math."}'))
    desk = served(kept)
    about = "Algebra.\r\nBe brief.  "
    aemorph = _make(desk, about)
    assert _texts(root, aemorph) == (first.encode(), b"")
    assert _send(desk, aemorph, "First question.")[0] == 200
    assert desk.wait_keepers(10)
    assert _texts(root, aemorph) == (first.encode(), memory.encode())
    assert _send(desk, aemorph, "Second question.")[0] == 200
    assert desk.wait_keepers(10)
    assert _texts(root, aemorph) == tuple(text.encode() for text in both)
    log = _log(root, aemorph)
    assert (log[1]["changed"], log[1]["before"], log[1]["after"]) == (
        ["instructions"], {"instructions": about, "memory": None}, {"instructions": first, "memory": None})
    assert log[1]["before"]["instructions"].encode() == about.encode()  # the bytes of before, as the file held them
    assert (log[2]["changed"], log[2]["before"], log[2]["after"]) == (
        ["memory"], {"instructions": None, "memory": ""}, {"instructions": None, "memory": memory})
    assert (log[3]["changed"], log[3]["before"], log[3]["after"]) == (
        ["instructions", "memory"], {"instructions": first, "memory": memory},
        {"instructions": both[0], "memory": both[1]})
    assert [entry["why"] for entry in log[1:]] == ["The first instructions.", "A pointer to the first chat.",
                                                   "The focus moved."]
    assert _send(desk, aemorph, "Some math.")[0] == 200
    assert desk.wait_keepers(10)
    # The TeX repair of the chat seat's decode keeps each command whole: `\f` and `\t` are no escapes here.
    assert root.aemorph_memory_file(aemorph).read_text() == "Use \\frac{a}{b} and \\theta."


def test_a_text_over_its_bound_is_refused_and_the_other_text_applies(root: Root, served):
    kept = Keeper(_answer(), _answer("x" * 6001, "y" * 12000, why="Too long."),
                  _answer("z" * 6000, "w" * 12001, why="Too long again."))
    desk = served(kept)
    aemorph = _make(desk)
    assert _send(desk, aemorph, "One.")[0] == 200
    assert desk.wait_keepers(10)
    assert _texts(root, aemorph) == (ABOUT.encode(), b"y" * 12000)  # the memory at its bound applies
    assert _send(desk, aemorph, "Two.")[0] == 200
    assert desk.wait_keepers(10)
    assert _texts(root, aemorph) == (b"z" * 6000, b"y" * 12000)
    log = _log(root, aemorph)
    assert [(entry["changed"], entry["refused"], entry["error"]) for entry in log[2:]] == [
        (["memory"], ["instructions"], None), (["instructions"], ["memory"], None)]
    assert log[2]["before"] == {"instructions": None, "memory": ""}  # the refused text is in neither
    assert log[3]["after"] == {"instructions": "z" * 6000, "memory": None}
    assert keeper.BOUNDS == {"instructions": chat.INSTRUCTIONS_BOUND, "memory": chat.MEMORY_BOUND} == {
        "instructions": 6000, "memory": 12000}


def test_an_answer_of_another_shape_changes_nothing(root: Root, served):
    raws = ["No JSON here.", '["not", "an object"]', '{"instructions": null, "memory": null}',
            '{"memory": "m", "why": "No instructions key."}', '{"instructions": 5, "memory": null, "why": "x"}',
            '{"instructions": null, "memory": ["a"], "why": "x"}', '{"instructions": null, "memory": null, "why": " "}',
            '{"instructions": null, "memory": null, "why": 5}']
    no_result = {key: value for key, value in _answer().items() if key != "result"}
    kept = Keeper(_answer(), *(_answer(raw=raw, cost=0.03) for raw in raws), {**no_result, "total_cost_usd": 0.03})
    desk = served(kept)
    aemorph = _make(desk)
    for n in range(len(raws) + 1):
        assert _send(desk, aemorph, f"Question {n}.")[0] == 200
        assert desk.wait_keepers(10)
    assert _texts(root, aemorph) == (ABOUT.encode(), b"")
    shaped = _log(root, aemorph)[2:]
    assert len(shaped) == len(raws) + 1
    assert all((entry["error"], entry["changed"], entry["cost_usd"], entry["why"], entry["before"], entry["after"])
               == ("shape", [], 0.03, None, NULLS, NULLS) for entry in shaped)
    assert keeper.answer_of('{"instructions": "A", "memory": null, "why": " Why. ", "extra": 1}') == {
        "instructions": "A", "memory": None, "why": "Why."}  # another key is ignored, `why` is kept stripped


def test_an_answer_that_utf_8_cannot_encode_is_the_error_shape_and_changes_no_text(root: Root, served):
    """A fix of leg B2: a lone UTF-16 surrogate (JSON `\\ud800`) in `instructions`, `memory` or `why` is no answer of
    the keeper's shape, so no entry names a change that the write of a text cannot make."""
    raws = ['{"instructions": "A \\ud800 text.", "memory": null, "why": "New instructions."}',
            '{"instructions": null, "memory": "A \\ud800 memory.", "why": "A new memory."}',
            '{"instructions": "Fine instructions.", "memory": null, "why": "Why \\ud800."}']
    kept = Keeper(_answer(), *(_answer(raw=raw, cost=0.03) for raw in raws))
    desk = served(kept)
    aemorph = _make(desk)
    before = _texts(root, aemorph)
    for n in range(len(raws)):
        assert _send(desk, aemorph, f"Question {n}.")[0] == 200  # the client gets its answer
        assert desk.wait_keepers(10)
    assert _texts(root, aemorph) == before == (ABOUT.encode(), b"")
    shaped = _log(root, aemorph)[2:]
    assert [(entry["error"], entry["changed"], entry["cost_usd"], entry["why"], entry["before"], entry["after"])
            for entry in shaped] == [("shape", [], 0.03, None, NULLS, NULLS)] * len(raws)
    assert sorted(os.listdir(root.aemorph_dir(aemorph))) == ["chats", "instructions.md", "log.jsonl", "memory.md",
                                                             "meta.json"]  # no temp file is left


def test_an_edit_whose_value_utf_8_cannot_encode_is_the_400_and_writes_nothing(root: Root, served):
    """A fix of leg B2: the value is refused before the entry is written, so the log names no change that the write
    of the text cannot make, and the client gets an answer."""
    desk = served()
    aemorph = _make(desk)
    before, log = _texts(root, aemorph), _log(root, aemorph)
    for text in ("instructions", "memory"):
        _refused(_json(desk, "POST", "/aemorph/text", {"id": aemorph, "text": text, "value": "A \ud800 text."}),
                 400, "value must hold no lone surrogate")
    assert _texts(root, aemorph) == before and _log(root, aemorph) == log
    assert sorted(os.listdir(root.aemorph_dir(aemorph))) == ["instructions.md", "log.jsonl", "memory.md", "meta.json"]


# --- check 6: a keeper that fails, or that is cut ---


def test_a_keeper_that_fails_leaves_both_texts_and_writes_one_entry_with_its_error_and_its_spend(root: Root,
                                                                                                 served):
    cap_hit = {"type": "result", "subtype": "error_max_budget_usd", "is_error": True, "total_cost_usd": 0.11}
    refused = {"type": "result", "is_error": True, "total_cost_usd": 0.04, "result": "No."}
    kept = Keeper(_answer("You are a tutor.\n", "Focus.\n"), {"timed_out": True}, {"stdout": "not a receipt"},
                  cap_hit, refused, {"raise": "the runner broke"})
    desk = served(kept)
    aemorph = _make(desk)
    before = _texts(root, aemorph)
    for n in range(5):
        assert _send(desk, aemorph, f"Question {n}.")[1]["reply"] == CHAT_REPLY
        assert desk.wait_keepers(10)
    assert _texts(root, aemorph) == before == (b"You are a tutor.\n", b"Focus.\n")
    failed = _log(root, aemorph)[2:]
    assert [(entry["error"], entry["cost_usd"], entry["changed"], entry["turn"]) for entry in failed] == [
        ("timed_out", 0.1, [], 2), ("no_receipt", 0.1, [], 4), ("cap_hit", 0.11, [], 6), ("refused", 0.04, [], 8),
        ("interrupted", 0.1, [], 10)]  # the receipt's cost, else the clipped cap, as a failed chat turn books
    assert all(entry["before"] == entry["after"] == NULLS and entry["why"] is None for entry in failed)
    turns = _turns(root, aemorph)
    assert [turn["text"] for turn in turns[1::2]] == [CHAT_REPLY] * 5  # each reply is written, whatever the keeper


def test_the_close_cuts_a_keeper_in_flight_and_drops_one_that_waits(root: Root, served):
    held = Hold(_answer(memory="Written after the close.\n", why="Too late."))
    kept = Keeper(_answer(), held, _answer(memory="Never asked.\n"))
    desk = served(kept)
    aemorph = _make(desk)
    before = _texts(root, aemorph)
    assert _send(desk, aemorph, "Question in C.")[0] == 200
    assert held.entered.wait(10)
    assert _send(desk, aemorph, "Question in D.", D)[0] == 200  # its keeper waits for the aemorph's lock
    assert desk._keepers == {aemorph: 2} and _view(desk, aemorph)["state"] == "updating"
    desk.close()
    log = _log(root, aemorph)  # read before the held call returns: the close wrote the entry
    assert len(log) == 3 and {key: value for key, value in log[2].items() if key != "when"} == {
        "n": 3, "who": "keeper", "kind": "refresh", "chat": C, "turn": 2, "why": None, "cost_usd": 0.1,
        "changed": [], "before": NULLS, "after": NULLS, "error": "interrupted", "refused": []}
    held.release.set()
    assert desk.wait_keepers(10)
    assert _log(root, aemorph) == log  # the held call's own answer writes nothing, and D's keeper never ran
    assert _texts(root, aemorph) == before and len(kept.calls) == 2
    assert [turn["text"] for turn in _turns(root, aemorph, C)] == ["Question in C.", CHAT_REPLY]
    assert [turn["text"] for turn in _turns(root, aemorph, D)] == ["Question in D.", CHAT_REPLY]


def test_a_keeper_that_the_close_cuts_before_its_call_starts_never_calls_and_writes_no_entry(
        root: Root, served, monkeypatch: pytest.MonkeyPatch):
    """A fix of leg B2: the close can fall between the registration of a keeping and its run. The close then marks
    the keeping cut, with no entry and no spend, and the run never calls the runner for it."""
    kept = Keeper()
    desk = served(kept)
    real, reached, release, threads = keeper.run, threading.Event(), threading.Event(), []

    def held(keeping: keeper.Keeping, runner: Any, echo: Any = None) -> dict[str, Any] | None:
        threads.append(threading.current_thread())
        reached.set()  # registered (prepared and among the calls out), and its run has not begun
        if not release.wait(10):
            raise RuntimeError("the test never released the keeper")
        return real(keeping, runner, echo)

    monkeypatch.setattr(keeper, "run", held)
    status, made = _json(desk, "POST", "/aemorphs", {"name": "Algebra", "about": ABOUT})
    assert status == 200
    aemorph = made["id"]
    assert reached.wait(10) and len(desk._kept) == 1
    desk.close()
    release.set()
    assert desk.wait_keepers(10)
    (thread,) = threads
    thread.join(10)
    assert not thread.is_alive() and desk._kept == set()  # no thread is left
    assert kept.calls == []  # the runner was never called for the keeper
    log = _log(root, aemorph)
    assert [(entry["who"], entry["kind"]) for entry in log] == [("operator", "start")]  # no entry for the keeper
    assert _texts(root, aemorph) == (ABOUT.encode(), b"")


def test_the_answer_of_a_plain_and_of_a_streamed_chat_leaves_before_the_keeper_runs(root: Root, served,
                                                                                    monkeypatch: pytest.MonkeyPatch):
    order: list[tuple[Any, ...]] = []
    reply, send = console._reply, lobby._Lines.send

    def replied(req: Any, status: int, payload: dict) -> None:
        reply(req, status, payload)
        if req.path == "/chat":
            order.append(("answer", payload.get("thread")))

    def sent(self: Any, line: dict) -> None:
        send(self, line)
        if "done" in line:
            order.append(("done", line["done"]["thread"]))

    def keep(argv: list[str], stdin: str | None, cwd: Path, timeout: int) -> RunResult:
        exchange = json.loads(stdin or "{}")["exchange"]
        if exchange is not None:  # the seat's turn is written already, on the line that `turn` names
            written = _turns(root, aemorph, exchange["chat"])[exchange["turn"] - 1]
            order.append(("keeper", exchange["chat"], written["who"], written["text"]))
        return RunResult(0, json.dumps(_answer()), "")

    monkeypatch.setattr(console, "_reply", replied)
    monkeypatch.setattr(lobby._Lines, "send", sent)
    desk = served(Keeper(*([keep] * 3)))
    aemorph = _make(desk)
    assert _send(desk, aemorph, "A plain question.")[0] == 200
    assert desk.wait_keepers(10)
    assert _stream(desk, {"aemorph": aemorph, "thread": D, "text": "A streamed question."})[-1]["done"]["thread"] == D
    assert desk.wait_keepers(10)
    assert order == [("answer", C), ("keeper", C, "seat", CHAT_REPLY), ("done", D), ("keeper", D, "seat", CHAT_REPLY)]


def test_the_answer_never_waits_for_the_keeper(root: Root, served):
    held = Hold()
    desk = served(Keeper(_answer(), held))
    aemorph = _make(desk)
    assert _send(desk, aemorph, "A question.") == (200, {"reply": CHAT_REPLY, "think": None, "cost_usd": 0.01,
                                                         "chat_usd": 0.01, "chat_max_usd": 3.0, "thread": C})
    assert held.entered.wait(10) and _view(desk, aemorph)["state"] == "updating"  # the keeper is still out
    held.release.set()
    assert desk.wait_keepers(10) and _view(desk, aemorph)["state"] == "idle"


# --- check 7: two keepers of one aemorph run in sequence ---


def test_two_chats_answer_at_one_time_and_their_keepers_run_in_sequence(root: Root, served):
    both = threading.Barrier(2, timeout=10)  # the two chat calls are out at one time

    def chatting(argv: list[str], stdin: str | None, cwd: Path, timeout: int, on_line: Any = None) -> RunResult:
        both.wait()
        return RunResult(0, json.dumps(dry.CHATTED), "")

    go, lock, active, most = threading.Event(), threading.Lock(), [0], [0]

    def refresh(argv: list[str], stdin: str | None, cwd: Path, timeout: int) -> RunResult:
        with lock:
            active[0] += 1
            most[0] = max(most[0], active[0])
        try:
            if not go.wait(10):
                raise RuntimeError("the test never let the keeper go")
            message = json.loads(stdin or "{}")
            memory = message["memory"] + f"- {message['exchange']['chat']}\n"
            return RunResult(0, json.dumps(_answer(memory=memory, why="One more pointer.")), "")
        finally:
            with lock:
                active[0] -= 1

    kept = Keeper(_answer(), refresh, refresh)
    desk = served(kept, chatting)
    aemorph = _make(desk)
    answers: dict[str, tuple[int, dict]] = {}
    workers = [threading.Thread(target=lambda chat_id=chat_id: answers.update({chat_id: _send(
        desk, aemorph, f"question in {chat_id}", chat_id)})) for chat_id in (C, D)]
    for worker in workers:
        worker.start()
    for worker in workers:
        worker.join(10)
    assert {chat_id: answer[0] for chat_id, answer in answers.items()} == {C: 200, D: 200}
    assert desk._keepers == {aemorph: 2}  # one keeper runs, the other waits for the aemorph's lock
    go.set()
    assert desk.wait_keepers(10)
    assert most[0] == 1 and len(kept.calls) == 3
    first, second = kept.messages()[1:]
    assert first["memory"] == ""
    assert second["memory"] == f"- {first['exchange']['chat']}\n"  # the second read what the first wrote
    assert {first["exchange"]["chat"], second["exchange"]["chat"]} == {C, D}
    assert root.aemorph_memory_file(aemorph).read_text() == (f"- {first['exchange']['chat']}\n"
                                                             f"- {second['exchange']['chat']}\n")


# --- check 8: the edit and the put-back ---


def test_an_edit_writes_the_text_and_one_entry_of_the_operator(root: Root, served):
    desk = served()
    aemorph = _make(desk)
    status, view = _json(desk, "POST", "/aemorph/text", {"id": aemorph, "text": "instructions",
                                                         "value": "You are my tutor.\r\n"})
    assert status == 200 and view == _view(desk, aemorph) and view["instructions"] == "You are my tutor.\r\n"
    assert root.aemorph_instructions_file(aemorph).read_bytes() == b"You are my tutor.\r\n"
    assert _json(desk, "POST", "/aemorph/text", {"id": aemorph, "text": "memory", "value": "m" * 12000})[0] == 200
    assert root.aemorph_memory_file(aemorph).read_bytes() == b"m" * 12000  # the bound itself passes
    log = _log(root, aemorph)
    assert {key: value for key, value in log[2].items() if key != "when"} == {
        "n": 3, "who": "operator", "kind": "edit", "chat": None, "turn": None, "why": None, "cost_usd": None,
        "changed": ["instructions"], "before": {"instructions": ABOUT, "memory": None},
        "after": {"instructions": "You are my tutor.\r\n", "memory": None}, "error": None, "refused": []}
    assert (log[3]["changed"], log[3]["before"]["memory"], log[3]["after"]["memory"]) == (["memory"], "", "m" * 12000)
    assert _json(desk, "POST", "/aemorph/text", {"id": aemorph, "text": "memory", "value": "m" * 12000})[0] == 200
    assert len(_log(root, aemorph)) == 4  # a value equal to the text now writes no entry
    assert _json(desk, "POST", "/aemorph/meta", {"id": aemorph, "archived": True})[0] == 200
    assert _json(desk, "POST", "/aemorph/text", {"id": aemorph, "text": "memory", "value": ""})[0] == 200
    assert root.aemorph_memory_file(aemorph).read_bytes() == b""  # an archived aemorph still takes an edit
    assert _view(desk, aemorph)["log"][0]["kind"] == "edit"


def test_a_restore_puts_back_the_bytes_of_before_as_a_new_entry(root: Root, served):
    about = "Algebra.\r\n\tCafé ✓  \n"
    kept = Keeper(_answer("You are a tutor.\n", why="The first instructions."), _answer(memory="- One [[c#2]]\n"))
    desk = served(kept)
    aemorph = _make(desk, about)
    assert _send(desk, aemorph, "One.")[0] == 200
    assert desk.wait_keepers(10)
    status, view = _json(desk, "POST", "/aemorph/restore", {"id": aemorph, "entry": 2, "text": "instructions"})
    assert status == 200 and view["instructions"] == about
    assert root.aemorph_instructions_file(aemorph).read_bytes() == about.encode()  # the bytes as they were
    log = _log(root, aemorph)  # 1: the start, 2: its keeper, 3: the keeper of the exchange, 4: the put-back
    assert {key: value for key, value in log[3].items() if key != "when"} == {
        "n": 4, "who": "operator", "kind": "restore", "chat": None, "turn": None,
        "why": "Put back the instructions as it was before entry 2.", "cost_usd": None, "changed": ["instructions"],
        "before": {"instructions": "You are a tutor.\n", "memory": None},
        "after": {"instructions": about, "memory": None}, "error": None, "refused": []}
    assert _json(desk, "POST", "/aemorph/restore", {"id": aemorph, "entry": 3, "text": "memory"})[0] == 200
    assert root.aemorph_memory_file(aemorph).read_bytes() == b""  # entry 5
    assert _json(desk, "POST", "/aemorph/restore", {"id": aemorph, "entry": 4, "text": "instructions"})[0] == 200
    assert root.aemorph_instructions_file(aemorph).read_bytes() == b"You are a tutor.\n"  # a put-back goes back too
    assert _json(desk, "POST", "/aemorph/restore", {"id": aemorph, "entry": 5, "text": "memory"})[0] == 200
    assert root.aemorph_memory_file(aemorph).read_bytes() == b"- One [[c#2]]\n" and len(_log(root, aemorph)) == 7
    assert _json(desk, "POST", "/aemorph/restore", {"id": aemorph, "entry": 7, "text": "memory"})[0] == 200
    assert len(_log(root, aemorph)) == 8 and root.aemorph_memory_file(aemorph).read_bytes() == b""
    assert _json(desk, "POST", "/aemorph/restore", {"id": aemorph, "entry": 3, "text": "memory"})[0] == 200
    assert len(_log(root, aemorph)) == 8  # the text of before is the text now: no entry


def test_each_refusal_of_the_edit_and_the_put_back_comes_in_its_order_and_writes_nothing(root: Root, served):
    desk = served(Keeper(_answer("You are a tutor.\n")))
    aemorph = _make(desk)
    before, log = _texts(root, aemorph), _log(root, aemorph)

    def text(body: dict, status: int, error: str) -> None:
        _refused(_json(desk, "POST", "/aemorph/text", body), status, error)

    def restore(body: dict, status: int, error: str) -> None:
        _refused(_json(desk, "POST", "/aemorph/restore", body), status, error)

    text({"text": "memory", "value": "x"}, 400, "text needs id")
    for bad in (None, 5, "", "bad", "main", "../abcdefgh"):
        text({"id": bad, "text": "memory", "value": "x"}, 400, "aemorph is not a valid id")
        restore({"id": bad, "text": "memory", "entry": 1}, 400, "aemorph is not a valid id")
    text({"id": UNKNOWN, "text": "memory", "value": "x"}, 404, f"no aemorph {UNKNOWN}")
    for bad in (None, "about", "Memory", 1):
        text({"id": aemorph, "text": bad, "value": "x"}, 400, "text must be instructions or memory")
        restore({"id": aemorph, "text": bad, "entry": 1}, 400, "text must be instructions or memory")
    text({"id": aemorph, "text": "memory"}, 400, "value must be a string")
    text({"id": aemorph, "text": "memory", "value": None}, 400, "value must be a string")
    text({"id": aemorph, "text": "instructions", "value": "x" * 6001}, 400,
         "value is longer than 6000 characters, the bound of the instructions")
    text({"id": aemorph, "text": "memory", "value": "x" * 12001}, 400,
         "value is longer than 12000 characters, the bound of the memory")
    restore({"text": "memory", "entry": 1}, 400, "restore needs id")
    restore({"id": UNKNOWN, "text": "memory", "entry": 1}, 404, f"no aemorph {UNKNOWN}")
    for bad in (None, "1", 0, -1, True, 1.5):
        restore({"id": aemorph, "text": "memory", "entry": bad}, 400, "entry must be a whole number of 1 or more")
    restore({"id": aemorph, "text": "memory"}, 400, "entry must be a whole number of 1 or more")
    restore({"id": aemorph, "text": "memory", "entry": 3}, 404, f"aemorph {aemorph} has no entry 3")
    restore({"id": aemorph, "text": "memory", "entry": 1}, 400, "entry 1 did not change the memory")
    restore({"id": aemorph, "text": "memory", "entry": 2}, 400, "entry 2 did not change the memory")
    assert _raw(desk, "POST", "/aemorph/text", b"[1]")[0] == 400  # the body must be one JSON object
    _refused(_json(desk, "GET", "/aemorph/text"), 405, "/aemorph/text takes POST")
    _refused(_json(desk, "GET", "/aemorph/restore"), 405, "/aemorph/restore takes POST")
    _refused(_json(desk, "POST", "/aemorph/log", {}), 405, "/aemorph/log takes GET")
    assert _texts(root, aemorph) == before and _log(root, aemorph) == log  # a refusal writes nothing


def test_the_edit_and_the_put_back_are_409_while_a_keeper_runs_or_waits(root: Root, served):
    held = Hold(_answer(memory="Kept.\n"))
    desk = served(Keeper(_answer(), held))
    aemorph = _make(desk)
    edit = {"id": aemorph, "text": "memory", "value": "Mine.\n"}
    put_back = {"id": aemorph, "text": "instructions", "entry": 1}
    updating = f"aemorph {aemorph} is updating"
    assert _send(desk, aemorph, "A question.")[0] == 200
    assert held.entered.wait(10)  # a keeper runs
    _refused(_json(desk, "POST", "/aemorph/text", edit), 409, updating)
    _refused(_json(desk, "POST", "/aemorph/restore", put_back), 409, updating)
    held.release.set()
    assert desk.wait_keepers(10)
    with desk._aemorph_lock(aemorph):  # a keeper waits for the lock
        assert _send(desk, aemorph, "Another question.")[0] == 200
        assert desk._keepers == {aemorph: 1}
        _refused(_json(desk, "POST", "/aemorph/text", edit), 409, updating)
        _refused(_json(desk, "POST", "/aemorph/restore", put_back), 409, updating)
    assert desk.wait_keepers(10)
    assert root.aemorph_memory_file(aemorph).read_text() == "Kept.\n"
    assert _json(desk, "POST", "/aemorph/text", edit)[0] == 200
    assert _json(desk, "POST", "/aemorph/restore", put_back)[0] == 200


# --- the meta lock (leg B3: a fix of leg B2) ---


def test_the_meta_route_answers_at_once_while_a_keeper_runs_and_both_files_stay_whole(root: Root, served):
    held = Hold(_answer("You are a tutor of algebra.\n", "- First [[c0000000-0001#2]]\n", why="Both texts."))
    desk = served(Keeper(held))
    status, made = _json(desk, "POST", "/aemorphs", {"name": "Algebra", "about": ABOUT})
    assert status == 200
    aemorph = made["id"]
    assert held.entered.wait(10)  # the keeper of the creation runs, and holds the aemorph's lock
    answered, got = threading.Event(), {}

    def meta() -> None:
        got["answer"] = _json(desk, "POST", "/aemorph/meta", {"id": aemorph, "name": "Calculus", "pinned": True})
        answered.set()

    threading.Thread(target=meta, daemon=True).start()
    try:
        assert answered.wait(5), "the meta route waited for the keeper"
        assert got["answer"] == (200, {"meta": {"name": "Calculus", "pinned": True, "archived": False}})
        assert desk._updating(aemorph) and not held.release.is_set()  # the keeper is still out
    finally:
        held.release.set()
    assert desk.wait_keepers(10)
    assert json.loads(root.aemorph_meta_file(aemorph).read_text()) == {
        "name": "Calculus", "about": ABOUT, "created": made["created"], "pinned": True, "archived": False}
    assert _texts(root, aemorph) == (b"You are a tutor of algebra.\n", b"- First [[c0000000-0001#2]]\n")
    log = _log(root, aemorph)
    assert [(entry["who"], entry["kind"], entry["changed"]) for entry in log] == [
        ("operator", "start", ["instructions"]), ("keeper", "start", ["instructions", "memory"])]
    view = _view(desk, aemorph)
    assert (view["name"], view["pinned"], view["state"]) == ("Calculus", True, "idle")
    assert desk._aemorph_meta_lock(aemorph) is desk._aemorph_meta_lock(aemorph)  # one meta lock for each aemorph
    assert desk._aemorph_meta_lock(aemorph) is not desk._aemorph_lock(aemorph)


# --- check 10: the money ---


def test_the_keeper_s_argv_has_its_cap_no_tool_and_its_model(root: Root, served):
    kept = Keeper()
    desk = served(kept, config={"keeper_call_usd": 0.25, "keeper_model": "made-up-keeper-1",
                                "keeper_wall_seconds": 77})
    _make(desk)
    ((argv, _, cwd, timeout),) = kept.calls
    assert argv == ["claude", "-p", "--setting-sources", "", *NO_MCP, "--output-format", "json",
                    "--max-budget-usd", "0.25", "--model", "made-up-keeper-1", "--permission-mode", "dontAsk",
                    "--tools", "", "--system-prompt", KEEPER_PROMPT + "\n" + VOICE]
    assert argv == keeper.argv(load_caps(root), root)
    assert "--add-dir" not in argv and "--allowedTools" not in argv and argv[argv.index("--tools") + 1] == ""
    assert cwd == root.keeper_dir.resolve() == (root.path / "state" / "lobby" / "keeper-seat").resolve()
    assert list(cwd.iterdir()) == [] and timeout == 77
    shipped = keeper.argv(Caps(), root)  # the defaults: $0.10 and every seat's model
    assert shipped[shipped.index("--max-budget-usd") + 1] == "0.10"
    assert shipped[shipped.index("--model") + 1] == "claude-opus-5"


def test_each_call_s_cost_is_in_its_entry_and_get_aemorph_gives_their_sum_and_no_chat_usd_changes(root: Root,
                                                                                                    served):
    kept = Keeper(_answer(cost=0.02), _answer(memory="One.\n", cost=0.03), {"timed_out": True},
                  {"type": "result", "is_error": True, "total_cost_usd": 0.04})
    desk = served(kept)
    aemorph = _make(desk)
    for n in range(3):
        assert _send(desk, aemorph, f"Question {n}.")[1]["chat_usd"] == round(0.01 * (n + 1), 2)
        assert desk.wait_keepers(10)
    assert [entry["cost_usd"] for entry in _log(root, aemorph)] == [None, 0.02, 0.03, 0.1, 0.04]
    view = _view(desk, aemorph)
    assert view["keeper_usd"] == 0.19
    assert [row["cost_usd"] for row in view["log"]] == [0.04, 0.1, 0.03, 0.02, None]
    page = _json(desk, "GET", f"/chat?aemorph={aemorph}&thread={C}")[1]
    assert page["chat_usd"] == 0.03 and chat.total(_turns(root, aemorph)) == 0.03  # the keeper's spend is not in it
    (listed,) = _json(desk, "GET", f"/chat/threads?aemorph={aemorph}")[1]["threads"]
    assert listed["chat_usd"] == 0.03


# --- when the keeper runs ---


def test_no_keeper_call_for_a_question_chat_and_none_after_a_failed_seat_turn(root: Root, served):
    runner = ScriptedRunner([], [], chat=[dry.CHATTED, {"timed_out": True}, {"stdout": "no receipt"}, dry.CHATTED,
                                          {"timed_out": True}])
    kept = Keeper()
    desk = served(kept, runner)
    aemorph = _make(desk)
    assert _send(desk, aemorph, "An answered question.")[0] == 200
    assert desk.wait_keepers(10) and len(kept.calls) == 2
    assert _send(desk, aemorph, "A question that fails.") == (502, {"ok": False, "error": "chat seat: timed_out"})
    lines = _stream(desk, {"aemorph": aemorph, "thread": D, "text": "A streamed question that fails."})
    assert lines[-1]["failed"]["error"] == "chat seat: no_receipt"
    body = {"aemorph": aemorph, "about": C, "thread": Q}
    assert _json(desk, "POST", "/chat", {**body, "text": "A question chat."})[0] == 200
    assert _json(desk, "POST", "/chat", {**body, "text": "It fails."})[0] == 502
    assert desk.wait_keepers(10)
    assert len(kept.calls) == 2 and len(_log(root, aemorph)) == 3  # the start, its keeper, one exchange
    assert _json(desk, "POST", "/chat", {"thread": C, "text": "A thread of the chat home."})[0] == 200
    assert desk.wait_keepers(10) and len(kept.calls) == 2


def test_a_creation_writes_the_start_entry_and_one_keeper_call_with_no_exchange(root: Root, served):
    kept = Keeper(_answer("You are a tutor of algebra.\n", why="The first instructions from about."))
    desk = served(kept)
    aemorph = _make(desk, "algebra.\n\\(x^2\\)")
    start, written = _log(root, aemorph)
    assert {key: value for key, value in start.items() if key != "when"} == {
        "n": 1, "who": "operator", "kind": "start", "chat": None, "turn": None, "why": None, "cost_usd": None,
        "changed": ["instructions"], "before": {"instructions": "", "memory": None},
        "after": {"instructions": "algebra.\n\\(x^2\\)", "memory": None}, "error": None, "refused": []}
    assert (written["who"], written["kind"], written["chat"], written["turn"], written["changed"]) == (
        "keeper", "start", None, None, ["instructions"])
    ((_, stdin, _, _),) = kept.calls
    message = json.loads(stdin)
    assert list(message) == MESSAGE_KEYS and message["exchange"] is None
    assert message["aemorph"] == {"name": "Algebra course", "about": "algebra.\n\\(x^2\\)"}
    assert (message["instructions"], message["memory"], message["chats"]) == ("algebra.\n\\(x^2\\)", "", [])
    assert message["bounds"] == {"instructions": 6000, "memory": 12000}
    assert message["log"] == [{"when": start["when"], "who": "operator", "kind": "start",
                               "changed": ["instructions"], "why": None}]  # a row holds no text
    assert set(message["operator"]) == {"name", "preferences"}
    assert root.aemorph_instructions_file(aemorph).read_text() == "You are a tutor of algebra.\n"


def test_the_state_is_updating_while_a_keeper_runs_or_waits_and_idle_after(root: Root, served):
    held = Hold()
    desk = served(Keeper(held))
    status, made = _json(desk, "POST", "/aemorphs", {"name": "Algebra", "about": ABOUT})  # its keeper is held
    assert status == 200 and made["state"] == "updating" and made["log"][0]["kind"] == "start"
    assert held.entered.wait(10)
    aemorph = made["id"]
    assert _view(desk, aemorph)["state"] == "updating"
    assert [(entry["id"], entry["state"]) for entry in _json(desk, "GET", "/aemorphs")[1]["aemorphs"]] == [
        (aemorph, "updating")]
    assert desk.wait_keepers(0.05) is False  # one runs
    held.release.set()
    assert desk.wait_keepers(10)
    assert _view(desk, aemorph)["state"] == "idle"
    assert _json(desk, "GET", "/aemorphs")[1]["aemorphs"][0]["state"] == "idle"


# --- the log's rows and one entry whole ---


def test_get_aemorph_gives_the_log_as_rows_and_get_aemorph_log_gives_one_entry_whole(root: Root, served):
    desk = served(Keeper(_answer("You are a tutor.\n", cost=0.05)))
    aemorph = _make(desk)
    for n in range(104):  # with the start and its keeper, 106 entries
        assert _json(desk, "POST", "/aemorph/text", {"id": aemorph, "text": "memory", "value": f"m{n}"})[0] == 200
    view = _view(desk, aemorph)
    assert len(view["log"]) == 100 and [row["n"] for row in view["log"]] == list(range(106, 6, -1))
    assert all(list(row) == ROW_KEYS for row in view["log"]) and view["keeper_usd"] == 0.05
    assert _json(desk, "GET", f"/aemorph/log?id={aemorph}&entry=2") == (200, {"entry": _log(root, aemorph)[1]})
    whole = _json(desk, "GET", f"/aemorph/log?id={aemorph}&entry=106")[1]["entry"]
    assert list(whole) == ENTRY_KEYS and (whole["before"]["memory"], whole["after"]["memory"]) == ("m102", "m103")
    assert {key: whole[key] for key in ROW_KEYS} == view["log"][0]

    def refused(query: str, status: int, error: str) -> None:
        _refused(_json(desk, "GET", f"/aemorph/log{query}"), status, error)

    refused("?entry=1", 400, "/aemorph/log needs id")
    refused("?id=&entry=1", 400, "/aemorph/log needs id")
    refused(f"?id={aemorph}&id={aemorph}&entry=1", 400, "/aemorph/log takes one id")
    refused("?id=bad&entry=1", 400, "aemorph is not a valid id")
    refused(f"?id={UNKNOWN}&entry=1", 404, f"no aemorph {UNKNOWN}")
    refused(f"?id={aemorph}", 400, "/aemorph/log needs entry")
    refused(f"?id={aemorph}&entry=", 400, "/aemorph/log needs entry")
    refused(f"?id={aemorph}&entry=1&entry=2", 400, "/aemorph/log takes one entry")
    for bad in ("0", "-1", "x", "1.5", "%EF%BC%91"):
        refused(f"?id={aemorph}&entry={bad}", 400, "entry must be a whole number of 1 or more")
    refused(f"?id={aemorph}&entry=107", 404, f"aemorph {aemorph} has no entry 107")


# --- the keeper's message ---


def test_the_keeper_s_message_holds_its_keys_the_exchange_and_the_last_ten_rows(root: Root, served):
    kept = Keeper()
    runner = ScriptedRunner([], [], chat=[{**dry.CHATTED, "result": json.dumps(
        {"reply": "The answer.", "think": None, "title": "Homework 6"})}])
    desk = served(kept, runner)
    aemorph = _make(desk)
    for n in range(10):
        assert _json(desk, "POST", "/aemorph/text", {"id": aemorph, "text": "memory", "value": f"Focus {n}.\n"})[0] \
            == 200
    assert _send(desk, aemorph, "What is HW6 about?")[0] == 200
    assert desk.wait_keepers(10)
    message = kept.messages()[-1]
    assert list(message) == MESSAGE_KEYS
    assert (message["instructions"], message["memory"]) == (ABOUT, "Focus 9.\n")
    assert message["exchange"] == {"chat": C, "title": "Homework 6", "turn": 2, "ask": "What is HW6 about?",
                                   "reply": "The answer."}
    (listed,) = message["chats"]
    assert listed == {"id": C, "title": "Homework 6", "turns": 2, "last": _turns(root, aemorph)[1]["when"]}
    log = _log(root, aemorph)[:12]  # the entries that the message saw: the start, its keeper, ten edits
    assert len(message["log"]) == 10 and [row["when"] for row in message["log"]] == [entry["when"] for entry in
                                                                                     log[2:]]
    # A row holds no text. The paid check of 2026-12-01: an edit of 11,639 characters went into each later message as
    # the `after` of its row, and it was three quarters of the keeper's input. The text of the operator is the text
    # in `instructions` or `memory` at the first call after the edit.
    assert message["log"][-1] == {"when": log[-1]["when"], "who": "operator", "kind": "edit", "changed": ["memory"],
                                  "why": None}
    assert all(set(row) == {"when", "who", "kind", "changed", "why"} for row in message["log"])
    assert message["memory"] == "Focus 9.\n"  # the edit of the operator is the text that the keeper gets
    assert _send(desk, aemorph, "And HW7?")[0] == 200
    assert desk.wait_keepers(10)
    rows = kept.messages()[-1]["log"]
    assert rows[-1] == {"when": _log(root, aemorph)[12]["when"], "who": "keeper", "kind": "refresh", "changed": [],
                        "why": "No change."}  # an entry of the keeper has no `after`


# --- the capability, the dry keeper, the prompt and the caps ---


def test_sessions_lists_aemorph_keeper_after_aemorphs(root: Root, served):
    capabilities = _json(served(), "GET", "/sessions")[1]["capabilities"]
    assert capabilities == list(lobby.CAPABILITIES)
    assert capabilities.index("aemorph_keeper") == capabilities.index("aemorphs") + 1
    assert "/aemorph/log" in lobby.GETS and {"/aemorph/text", "/aemorph/restore"} <= set(lobby.POSTS)
    assert "/aemorph/log" not in lobby.POSTS and not {"/aemorph/text", "/aemorph/restore"} & set(lobby.GETS)


def test_the_dry_lobby_s_keeper_writes_the_first_instructions_and_a_pointer_for_each_exchange(root: Root):
    """The lobby as `protean lobby --dry` makes it: one `ScriptedRunner` with `titled`, for the chat seat and the
    keeper, on a root seeded as `protean dry` seeds one."""
    root.path.mkdir(parents=True)
    for name in dry.SEED_FILES:
        shutil.copy2(REPO / "brain" / "protean" / name, root.path / name)
    runner = ScriptedRunner([], [], titled=True)
    desk = lobby.Lobby(root, runner=runner)
    desk.start()
    try:
        aemorph = _make(desk, "Help me with algebra.")
        assert _texts(root, aemorph) == (b"About: Help me with algebra.", b"")
        assert _send(desk, aemorph, "What is a group?")[0] == 200
        assert desk.wait_keepers(10)
        assert root.aemorph_memory_file(aemorph).read_text() == f"- {CHAT_TITLE} [[{C}#2]]\n"
        assert _send(desk, aemorph, "And a subgroup?")[0] == 200
        assert desk.wait_keepers(10)
        assert _stream(desk, {"aemorph": aemorph, "thread": D, "text": "And a ring?"})[-1]["done"]["thread"] == D
        assert desk.wait_keepers(10)
        assert root.aemorph_memory_file(aemorph).read_text() == (f"- {CHAT_TITLE} [[{C}#2]]\n"
                                                                 f"- {CHAT_TITLE} [[{C}#4]]\n"
                                                                 f"- {CHAT_TITLE} [[{D}#2]]\n")
        view = _view(desk, aemorph)
        assert view["keeper_usd"] == 0.04 and [row["why"] for row in view["log"][:4]] == [KEPT_WHY] * 4
        assert view["instructions"] == "About: Help me with algebra."
    finally:
        desk.close()
    seen = {"memory": f"- {CHAT_TITLE} [[{C}#2]]\n",
            "exchange": {"chat": C, "title": CHAT_TITLE, "turn": 2, "ask": "x", "reply": "y"}}
    assert json.loads(dry.kept(json.dumps(seen))["result"]) == {**NULLS, "why": KEPT_WHY}  # the line is there
    assert json.loads(dry.kept("not JSON")["result"]) == {**NULLS, "why": KEPT_WHY}
    assert "keeper.md" in dry.SEED_FILES
    assert '"keeper.md"' in (REPO / "scripts" / "connector_gone.py").read_text()


def test_the_keeper_prompt_says_what_it_keeps_how_it_answers_and_what_it_never_does():
    text = (REPO / "brain" / "protean" / "keeper.md").read_text(encoding="utf-8")
    pointer = (REPO / "brain" / "protean" / "chat-aemorph.md").read_text(encoding="utf-8")
    for sentence in ("You keep two texts of one aemorph: its instructions and its memory.",
                     "You read only this message, and you have no tool.",
                     "- who the chat seat is in this aemorph,", "- what the aemorph is for,",
                     "- how the operator wants answers in this aemorph,", "- what the work is about now.",
                     "`memory` says what the aemorph knows now:", "- the current focus,", "- the open work,",
                     "- the facts and the decisions that the operator gave,",
                     "- for each chat, one line with its pointers.",
                     "So the memory says where a thing is. It never copies what a chat says.",
                     ("- A chat has one line: its title, then a few words for each topic, each with the pointer to "
                     "the reply of that topic."),
                     ("- The words of a topic name it. They do not give the answer, the argument, a source or a "
                     "conclusion of the chat seat. The pointer leads to these."),
                     ("- A new topic in a chat adds a few words and a pointer to the line of that chat. It never adds "
                     "a second line for that chat."),
                     "- A fact or a decision is one sentence, and it holds only what the operator said.",
                     ("- The focus, an open item and a fact each have 25 words or fewer. A topic of a chat has 6 "
                     "words or fewer."),
                     ("- When the memory in the message does not follow these rules, make it follow them the next "
                     "time that you change it."),
                     "Write it as `[[<chat id>#<line>]]`",
                     ("Change a text only when the exchange gives a reason: a new fact about what the operator wants, "
                     "a correction, a new chat, a new topic in a chat, or work that ended."),
                     "Most exchanges need no change. Then answer null for both texts.",
                     "Move both texts toward what the operator asks for and corrects. Use the operator's own terms.",
                     "Do not only add. Remove what the chats no longer use. Join lines that say one thing. Shorten.",
                     ("Keep each text under its bound, with room to spare. When a text is near its bound, shorten it "
                     "first."),
                     "Never undo an edit of the operator that the log shows. Build on that edit.",
                     "Do not invent. Each line comes from `about`, the exchange, the two texts or the log.",
                     "Write a text whole: the full new text, never a diff",
                     "`why`: one sentence that says what changed and why, or why nothing changed.",
                     ("When `exchange` is null, the aemorph starts now. Write the first instructions from `about`. "
                     "Answer null for the memory."),
                     '{"instructions": null, "memory": null, "why": "..."}',
                     "Answer with one JSON object and nothing else."):
        assert sentence in text, sentence
    assert all(f"`{key}`" in text for key in MESSAGE_KEYS)
    assert "the operator" in text and "'" not in text.replace("operator's", "")  # no contraction
    for prompt in (text, pointer):
        assert not any(re.match(r"\W*the operator", line, re.IGNORECASE) for line in prompt.splitlines())
    assert ("- A pointer in `memory` is written `[[<chat id>#<line>]]`. It names one message: that line of the file "
            "of that chat, where the first line is 1. Read that line with Read.") in pointer.splitlines()


def test_the_caps_carry_the_keeper_s_three_and_the_tracked_config_pins_them(root: Root):
    caps = Caps()
    assert (caps.keeper_call_usd, caps.keeper_wall_seconds, caps.keeper_model) == (0.1, 120, "claude-opus-5")
    tracked = json.loads((REPO / "brain" / "protean" / "config.json").read_text())
    # The tracked config has the cap that the operator set after the paid check of 2026-12-01 ("give more generous
    # caps"): a rewrite of a memory at its bound costs about $0.15, and $0.10 stopped it. The operator then set $2
    # for a keeper call and for a chat call (2026-12-02). The code's default stays.
    assert (tracked["keeper_call_usd"], tracked["keeper_wall_seconds"], tracked["keeper_model"]) == (
        2.0, 120, "claude-opus-5")
    root.path.mkdir(parents=True)
    root.config_file.write_text(json.dumps({"keeper_model": ""}))
    with pytest.raises(ValueError, match=r": keeper_model must be a non-empty string, got ''$"):
        load_caps(root)
    root.config_file.write_text(json.dumps({"keeper_wall_seconds": 1.5}))
    with pytest.raises(ValueError, match=r": keeper_wall_seconds must be an integer, got 1.5$"):
        load_caps(root)
    assert os.path.basename(root.keeper_prompt) == "keeper.md"
    assert root.aemorph_log_file("abcdefgh") == root.aemorph_dir("abcdefgh") / "log.jsonl"
    assert aemorphs.ROWS == 100 and keeper.LOG_SENT == 10


def test_a_keeper_text_whose_every_backslash_is_doubled_is_stored_with_each_backslash_once(root: Root, served):
    """The paid check of 2026-12-01: the keeper kept the math of the memory and wrote each of its backslashes four
    times in its JSON answer, so the stored memory held `\\\\(` where it held `\\(` before. The decode reads such
    a text once more (`tex.halved`), and the log's `after` is the text as stored."""
    over = json.dumps({"instructions": None, "why": "Kept the method.",
                       "memory": "Method: \\\\(u = x^2+1\\\\), \\\\(du = 2x\\\\,dx\\\\). [[c0000000-0001#2]]\n"})
    kept = Keeper(_answer(why="The start."), _answer(raw=over))
    desk = served(kept)
    aemorph = _make(desk, "Calculus.")
    assert _send(desk, aemorph, "A question with math.")[0] == 200
    assert desk.wait_keepers(10)
    whole = "Method: \\(u = x^2+1\\), \\(du = 2x\\,dx\\). [[c0000000-0001#2]]\n"
    assert root.aemorph_memory_file(aemorph).read_text() == whole
    assert _log(root, aemorph)[-1]["after"]["memory"] == whole
