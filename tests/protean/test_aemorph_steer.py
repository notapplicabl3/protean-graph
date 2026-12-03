"""The steer of an aemorph (`POST /aemorph/steer`: `steer_aemorph` and `_keeper_start` in `graph/lobby.py`; `steer` in
`message`, `Keeping` and `prepare` of `graph/keeper.py`; `steer` in `fields` of `graph/aemorph.py`; `kept` in
`dry.py`; `brain/protean/keeper.md`), `docs/console-api.md` § Aemorphs.

In a steer, the operator writes in plain words how an aemorph must change. The lobby starts one keeper call with those
words as `steer` and no exchange, in the background, as after a creation. The keeper rewrites the instructions from
them, and the memory only when the words ask for it. The call writes one entry of the kind `steer`, which holds the
words. These tests prove: one press makes one call, whose message holds the words; the answer says `updating`; the
entry and the row hold the words, and no other entry or row has the key; each refusal in its order writes nothing and
starts no call; a steer's keeper that fails, or that the close cuts, changes no text; the cap, the spend and no change
of a chat's spend; the message of an exchange and of a creation has `steer` null; the capability; the dry keeper's
steer; the prompt's lines. Each runner is injected, so no model is called; a test waits for a keeper with
`Lobby.wait_keepers` or an event, never for a fixed time."""

from __future__ import annotations

import http.client
import json
import re
import shutil
import threading
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any

import pytest

from protean import dry
from protean.dry import KEPT_WHY, REPO, ScriptedRunner
from protean.graph import keeper, lobby
from protean.graph.budget import load_caps
from protean.runner import RunResult
from protean.state import Root

C = "c0000000-0001"  # a chat of an aemorph, ids as a client makes them
X = "x0000000-0001"  # a chat of the chat home
UNKNOWN = "e0000000-0000-4000-8000-000000000000"  # an aemorph id that no aemorph has
ABOUT = "Help me with the homework of algebra."
WORDS = "  Answer with Socratic questions.\nStop using LaTeX.  "  # stored as sent: no strip
ENTRY_KEYS = ["n", "when", "who", "kind", "chat", "turn", "why", "cost_usd", "changed", "before", "after", "error",
              "refused"]
ROW_KEYS = [key for key in ENTRY_KEYS if key not in ("before", "after")]
OLD_MESSAGE_KEYS = ["operator", "aemorph", "instructions", "memory", "bounds", "chats", "exchange", "from_chat", "log"]
MESSAGE_KEYS = ["operator", "aemorph", "instructions", "memory", "bounds", "chats", "exchange", "from_chat", "steer",
                "log"]
VIEW_KEYS = ["id", "name", "pinned", "archived", "created", "last", "chats", "state", "about", "instructions",
             "memory", "bounds", "keeper_usd", "log"]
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
        raise AssertionError(f"a steer test spawned a brain: {argv}")

    def start(keeper_runner: Any = None, runner: Any = None, config: dict | None = None) -> lobby.Lobby:
        root.path.mkdir(parents=True, exist_ok=True)
        for prompt in (root.chat_prompt, root.chat_home_prompt, root.chat_about_prompt, root.chat_aemorph_prompt):
            prompt.write_text("# chat prompt\n")
        root.keeper_prompt.write_text("# keeper prompt\n")
        root.voice_prompt.write_text("# voice part\n")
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


def _make(desk: lobby.Lobby, about: str = ABOUT) -> str:
    """One `POST /aemorphs` that answers `200`, then the wait for its keeper; the aemorph's id."""
    status, body = _json(desk, "POST", "/aemorphs", {"name": "Algebra course", "about": about})
    assert status == 200, body
    assert desk.wait_keepers(10)
    return body["id"]


def _steer(desk: lobby.Lobby, aemorph: str, words: Any = WORDS) -> tuple[int, dict]:
    """One `POST /aemorph/steer`; it does not wait for the keeper."""
    return _json(desk, "POST", "/aemorph/steer", {"id": aemorph, "text": words})


def _send(desk: lobby.Lobby, aemorph: str, text: str) -> tuple[int, dict]:
    """One plain `POST /chat` in the chat C of an aemorph; it does not wait for the keeper."""
    return _json(desk, "POST", "/chat", {"aemorph": aemorph, "thread": C, "text": text})


def _view(desk: lobby.Lobby, aemorph: str) -> dict:
    status, body = _json(desk, "GET", f"/aemorph?id={aemorph}")
    assert status == 200, body
    return body


def _texts(root: Root, aemorph: str) -> tuple[bytes, bytes]:
    return root.aemorph_instructions_file(aemorph).read_bytes(), root.aemorph_memory_file(aemorph).read_bytes()


def _log(root: Root, aemorph: str) -> list[dict]:
    return [json.loads(line) for line in root.aemorph_log_file(aemorph).read_text().splitlines()]


def _refused(got: tuple[int, dict], status: int, error: str) -> None:
    assert got == (status, {"ok": False, "error": error})


def _bare(entry: dict) -> dict:
    return {key: value for key, value in entry.items() if key != "when"}


# --- C1: one press, one call, one entry that holds the words ---


def test_a_steer_makes_one_keeper_call_whose_message_holds_the_words_and_its_entry_and_row_hold_them(root: Root,
                                                                                                     served):
    steered = "You are a tutor. Ask Socratic questions. Write no LaTeX.\n"
    kept = Keeper(_answer(why="Nothing to keep yet."),
                  _answer(steered, why="The steer: Socratic questions and no LaTeX.", cost=0.04))
    desk = served(kept)
    aemorph = _make(desk)
    status, answered = _steer(desk, aemorph)
    assert status == 200 and list(answered) == VIEW_KEYS and answered["id"] == aemorph
    assert answered["state"] == "updating"  # the keeper is registered before the answer is made
    assert answered["instructions"] == ABOUT and answered["log"][0]["kind"] == "start"  # its entry is not in yet
    assert desk.wait_keepers(10)
    assert len(kept.calls) == 2  # one press, one call
    message = kept.messages()[-1]
    assert list(message) == MESSAGE_KEYS
    assert (message["steer"], message["exchange"], message["from_chat"]) == (WORDS, None, None)
    assert (message["instructions"], message["memory"]) == (ABOUT, "")
    assert _texts(root, aemorph) == (steered.encode(), b"")  # the memory stays: the answer left it null
    log = _log(root, aemorph)
    assert len(log) == 3 and list(log[2]) == [*ENTRY_KEYS, "steer"]
    assert _bare(log[2]) == {
        "n": 3, "who": "keeper", "kind": "steer", "chat": None, "turn": None,
        "why": "The steer: Socratic questions and no LaTeX.", "cost_usd": 0.04, "changed": ["instructions"],
        "before": {"instructions": ABOUT, "memory": None}, "after": {"instructions": steered, "memory": None},
        "error": None, "refused": [], "steer": WORDS}
    assert all("steer" not in entry for entry in log[:2])  # no other entry has the key
    view = _view(desk, aemorph)
    assert view["state"] == "idle" and view["instructions"] == steered and view["keeper_usd"] == 0.06
    newest, *older = view["log"]
    assert list(newest) == [*ROW_KEYS, "steer"] and newest["steer"] == WORDS and newest["kind"] == "steer"
    assert all(list(row) == ROW_KEYS for row in older)  # each other row has no `steer`
    assert _json(desk, "GET", f"/aemorph/log?id={aemorph}&entry=3") == (200, {"entry": log[2]})


def test_a_steer_changes_the_memory_only_through_the_answer_and_one_with_two_nulls_still_writes_its_entry(
        root: Root, served):
    both = ("You are a tutor of HW7.\n", "Focus: HW7.\n")
    kept = Keeper(_answer(), _answer(*both, why="The focus is HW7 now."), _answer(why="The texts do it already."))
    desk = served(kept)
    aemorph = _make(desk)
    assert _steer(desk, aemorph, "From now on this is about HW7.")[0] == 200
    assert desk.wait_keepers(10)
    assert _texts(root, aemorph) == tuple(text.encode() for text in both)
    assert _steer(desk, aemorph, "Keep to HW7.")[0] == 200
    assert desk.wait_keepers(10)
    assert _texts(root, aemorph) == tuple(text.encode() for text in both)
    log = _log(root, aemorph)
    assert [(entry["kind"], entry["changed"], entry["steer"]) for entry in log[2:]] == [
        ("steer", ["instructions", "memory"], "From now on this is about HW7."), ("steer", [], "Keep to HW7.")]
    assert log[2]["before"] == {"instructions": ABOUT, "memory": ""}
    assert (log[3]["before"], log[3]["after"], log[3]["why"]) == (NULLS, NULLS, "The texts do it already.")
    assert len(kept.calls) == 3


def test_the_next_keeper_reads_what_the_steer_wrote_and_its_log_row_of_the_steer_holds_no_text(root: Root, served):
    steered = "Ask Socratic questions.\n"
    kept = Keeper(_answer(), _answer(steered, why="Socratic questions."))
    desk = served(kept)
    aemorph = _make(desk)
    assert _steer(desk, aemorph)[0] == 200
    assert desk.wait_keepers(10)
    assert _send(desk, aemorph, "What is HW6 about?")[0] == 200
    assert desk.wait_keepers(10)
    message = kept.messages()[-1]
    assert message["steer"] is None and message["exchange"]["chat"] == C
    assert message["instructions"] == steered
    steer_row = message["log"][-1]
    assert steer_row == {"when": _log(root, aemorph)[2]["when"], "who": "keeper", "kind": "steer",
                         "changed": ["instructions"], "why": "Socratic questions."}  # no text, no words
    assert _log(root, aemorph)[3]["kind"] == "refresh" and "steer" not in _log(root, aemorph)[3]


# --- C2: each refusal in its order writes nothing and starts no call ---


def test_each_refusal_of_a_steer_comes_in_its_order_and_writes_nothing_and_starts_no_call(root: Root, served):
    kept = Keeper()
    desk = served(kept)
    aemorph = _make(desk)
    before, log, calls = _texts(root, aemorph), _log(root, aemorph), len(kept.calls)

    def refused(body: dict, status: int, error: str) -> None:
        _refused(_json(desk, "POST", "/aemorph/steer", body), status, error)
        assert _texts(root, aemorph) == before and _log(root, aemorph) == log and len(kept.calls) == calls
        assert not desk._updating(aemorph) and desk.wait_keepers(0)

    refused({"text": "Be brief."}, 400, "steer needs id")
    refused({}, 400, "steer needs id")
    for bad in (None, 5, "", "bad", "main", "../abcdefgh"):
        refused({"id": bad, "text": "Be brief."}, 400, "aemorph is not a valid id")
        refused({"id": bad, "text": None}, 400, "aemorph is not a valid id")  # the id comes first
    refused({"id": UNKNOWN, "text": "Be brief."}, 404, f"no aemorph {UNKNOWN}")
    refused({"id": UNKNOWN, "text": ""}, 404, f"no aemorph {UNKNOWN}")
    refused({"id": aemorph}, 400, "text must be a non-empty string")
    for bad in (None, 5, True, ["Be brief."], {"text": "Be brief."}, "", " ", " \n\t\r "):
        refused({"id": aemorph, "text": bad}, 400, "text must be a non-empty string")
    refused({"id": aemorph, "text": "x" * 8001}, 400, "text is longer than 8000 characters")
    refused({"id": aemorph, "text": "\ud800" * 8001}, 400, "text is longer than 8000 characters")  # length first
    refused({"id": aemorph, "text": "A \ud800 steer."}, 400, "text must hold no lone surrogate")
    assert _raw(desk, "POST", "/aemorph/steer", b"[1]")[0] == 400  # the body must be one JSON object
    _refused(_json(desk, "GET", "/aemorph/steer"), 405, "/aemorph/steer takes POST")
    assert _json(desk, "POST", "/aemorph/meta", {"id": aemorph, "archived": True})[0] == 200
    refused({"id": aemorph, "text": ""}, 400, "text must be a non-empty string")  # the text before the archive mark
    refused({"id": aemorph, "text": "Be brief."}, 409, f"aemorph {aemorph} is archived")
    assert _json(desk, "POST", "/aemorph/meta", {"id": aemorph, "archived": False})[0] == 200
    assert _steer(desk, aemorph, "x" * 8000)[0] == 200  # the bound itself passes
    assert desk.wait_keepers(10) and len(kept.calls) == calls + 1
    assert _log(root, aemorph)[-1]["steer"] == "x" * 8000


def test_a_steer_is_409_while_a_keeper_runs_or_waits_and_the_archive_mark_comes_first(root: Root, served):
    held, own = Hold(), Hold()
    kept = Keeper(_answer(), held, _answer(), own)
    desk = served(kept)
    aemorph = _make(desk)
    updating = f"aemorph {aemorph} is updating"
    assert _send(desk, aemorph, "A question.")[0] == 200
    assert held.entered.wait(10)  # the keeper of the exchange runs
    _refused(_steer(desk, aemorph), 409, updating)
    assert _json(desk, "POST", "/aemorph/meta", {"id": aemorph, "archived": True})[0] == 200
    _refused(_steer(desk, aemorph), 409, f"aemorph {aemorph} is archived")  # the archive mark comes first
    assert _json(desk, "POST", "/aemorph/meta", {"id": aemorph, "archived": False})[0] == 200
    held.release.set()
    assert desk.wait_keepers(10)
    assert len(_log(root, aemorph)) == 3 and len(kept.calls) == 2  # the exchange's entry, and no steer's
    with desk._aemorph_lock(aemorph):  # a keeper waits for the lock
        assert _send(desk, aemorph, "Another question.")[0] == 200
        assert desk._keepers == {aemorph: 1}
        _refused(_steer(desk, aemorph), 409, updating)
    assert desk.wait_keepers(10) and len(kept.calls) == 3
    status, answered = _steer(desk, aemorph)  # the steer's own keeper runs: a second press is the 409
    assert status == 200 and answered["state"] == "updating"
    assert own.entered.wait(10)
    _refused(_steer(desk, aemorph, "A second press."), 409, updating)
    own.release.set()
    assert desk.wait_keepers(10)
    log = _log(root, aemorph)
    assert [entry["kind"] for entry in log] == ["start", "start", "refresh", "refresh", "steer"]
    assert [entry.get("steer") for entry in log] == [None, None, None, None, WORDS]
    assert len(kept.calls) == 4


# --- C3: a steer's keeper that fails, or that the close cuts ---


def test_a_steer_s_keeper_that_fails_changes_no_text_and_writes_one_entry_with_its_error_and_its_spend(root: Root,
                                                                                                      served):
    cap_hit = {"type": "result", "subtype": "error_max_budget_usd", "is_error": True, "total_cost_usd": 0.11}
    refused = {"type": "result", "is_error": True, "total_cost_usd": 0.04, "result": "No."}
    kept = Keeper(_answer("You are a tutor.\n", "Focus.\n"), {"timed_out": True}, {"stdout": "not a receipt"},
                  cap_hit, refused, {"raise": "the runner broke"}, _answer(raw="No JSON here.", cost=0.03))
    desk = served(kept)
    aemorph = _make(desk)
    before = _texts(root, aemorph)
    for n in range(6):
        status, answered = _steer(desk, aemorph, f"Steer {n}.")
        assert status == 200 and answered["state"] == "updating"
        assert desk.wait_keepers(10)
    assert _texts(root, aemorph) == before == (b"You are a tutor.\n", b"Focus.\n")
    failed = _log(root, aemorph)[2:]
    assert [(entry["kind"], entry["steer"], entry["error"], entry["cost_usd"]) for entry in failed] == [
        ("steer", "Steer 0.", "timed_out", 0.1), ("steer", "Steer 1.", "no_receipt", 0.1),
        ("steer", "Steer 2.", "cap_hit", 0.11), ("steer", "Steer 3.", "refused", 0.04),
        ("steer", "Steer 4.", "interrupted", 0.1), ("steer", "Steer 5.", "shape", 0.03)]
    assert all((entry["changed"], entry["before"], entry["after"], entry["why"], entry["chat"], entry["turn"])
               == ([], NULLS, NULLS, None, None, None) for entry in failed)
    assert _view(desk, aemorph)["keeper_usd"] == 0.5  # 0.02, then 0.1, 0.1, 0.11, 0.04, 0.1 and 0.03


def test_the_close_cuts_a_steer_s_keeper_in_flight_and_its_entry_holds_the_words(root: Root, served):
    held = Hold(_answer("Written after the close.\n", why="Too late."))
    kept = Keeper(_answer(), held)
    desk = served(kept)
    aemorph = _make(desk)
    before = _texts(root, aemorph)
    assert _steer(desk, aemorph)[0] == 200
    assert held.entered.wait(10)
    desk.close()
    log = _log(root, aemorph)  # read before the held call returns: the close wrote the entry
    assert len(log) == 3 and _bare(log[2]) == {
        "n": 3, "who": "keeper", "kind": "steer", "chat": None, "turn": None, "why": None, "cost_usd": 0.1,
        "changed": [], "before": NULLS, "after": NULLS, "error": "interrupted", "refused": [], "steer": WORDS}
    held.release.set()
    assert desk.wait_keepers(10)
    assert _log(root, aemorph) == log and _texts(root, aemorph) == before and len(kept.calls) == 2


def test_a_steer_s_keeper_that_the_close_cuts_before_its_call_starts_never_calls_and_writes_no_entry(
        root: Root, served, monkeypatch: pytest.MonkeyPatch):
    kept = Keeper()
    desk = served(kept)
    aemorph = _make(desk)
    log = _log(root, aemorph)
    real, reached, release, threads = keeper.run, threading.Event(), threading.Event(), []

    def held(keeping: keeper.Keeping, runner: Any, echo: Any = None) -> dict[str, Any] | None:
        threads.append(threading.current_thread())
        reached.set()  # registered (prepared and among the calls out), and its run has not begun
        if not release.wait(10):
            raise RuntimeError("the test never released the keeper")
        return real(keeping, runner, echo)

    monkeypatch.setattr(keeper, "run", held)
    assert _steer(desk, aemorph)[0] == 200
    assert reached.wait(10) and len(desk._kept) == 1
    (keeping,) = desk._kept
    assert (keeping.kind, keeping.steer) == ("steer", WORDS)
    desk.close()
    release.set()
    assert desk.wait_keepers(10)
    (thread,) = threads
    thread.join(10)
    assert not thread.is_alive() and desk._kept == set()
    assert len(kept.calls) == 1  # the creation's call only: the steer's runner call never ran
    assert _log(root, aemorph) == log and _texts(root, aemorph) == (ABOUT.encode(), b"")


# --- C4: the money, and the code of before ---


def test_a_steer_s_argv_has_the_keeper_s_cap_and_its_cost_is_in_keeper_usd_and_no_chat_usd_changes(root: Root,
                                                                                                   served):
    kept = Keeper(_answer(cost=0.02), _answer(cost=0.02), _answer("Ask Socratic questions.\n", cost=0.07))
    desk = served(kept, config={"keeper_call_usd": 0.25, "keeper_model": "made-up-keeper-1"})
    aemorph = _make(desk)
    assert _send(desk, aemorph, "A question.")[1]["chat_usd"] == 0.01
    assert desk.wait_keepers(10)
    page = _json(desk, "GET", f"/chat?aemorph={aemorph}&thread={C}")[1]
    listed = _json(desk, "GET", f"/chat/threads?aemorph={aemorph}")[1]["threads"]
    assert _steer(desk, aemorph)[0] == 200
    assert desk.wait_keepers(10)
    argv = kept.calls[-1][0]
    assert argv == keeper.argv(load_caps(root), root)
    assert argv[argv.index("--max-budget-usd") + 1] == "0.25" and argv[argv.index("--model") + 1] == "made-up-keeper-1"
    assert argv[argv.index("--tools") + 1] == "" and "--add-dir" not in argv
    assert _log(root, aemorph)[-1]["cost_usd"] == 0.07
    assert _view(desk, aemorph)["keeper_usd"] == 0.11
    assert _json(desk, "GET", f"/chat?aemorph={aemorph}&thread={C}")[1] == page  # the chat's spend is as before
    assert _json(desk, "GET", f"/chat/threads?aemorph={aemorph}")[1]["threads"] == listed
    assert page["chat_usd"] == 0.01


def test_the_message_of_a_creation_an_exchange_and_a_start_from_a_chat_has_steer_null_and_else_its_keys_of_before(
        root: Root, served):
    kept = Keeper()
    desk = served(kept)
    status, made = _json(desk, "POST", "/aemorphs", {"name": "Algebra", "about": ABOUT, "steer": "Not a steer."})
    assert status == 200
    assert desk.wait_keepers(10)
    aemorph = made["id"]
    assert _json(desk, "POST", "/chat", {"aemorph": aemorph, "thread": C, "text": "A question.",
                                         "steer": "Not a steer."})[0] == 200
    assert desk.wait_keepers(10)
    assert _json(desk, "POST", "/chat", {"thread": X, "text": "A chat of the chat home."})[0] == 200
    status, moved = _json(desk, "POST", "/aemorphs", {"name": "From X", "about": ABOUT, "from": X})
    assert status == 200 and moved["moved"] == X
    assert desk.wait_keepers(10)
    creation, exchange, start = kept.messages()
    for message in (creation, exchange, start):
        assert list(message) == MESSAGE_KEYS and message["steer"] is None
        assert [key for key in message if key != "steer"] == OLD_MESSAGE_KEYS
    assert creation["exchange"] is None and creation["from_chat"] is None
    assert exchange["exchange"]["chat"] == C and start["from_chat"]["id"] == X
    for entry in [*_log(root, aemorph), *_log(root, moved["id"])]:
        assert list(entry) == ENTRY_KEYS and entry["kind"] in ("start", "refresh")  # no entry has `steer`


# --- C5: the capability, the dry keeper's steer and the prompt ---


def test_sessions_lists_aemorph_steer_after_aemorph_from_and_the_route_takes_post(root: Root, served):
    capabilities = _json(served(), "GET", "/sessions")[1]["capabilities"]
    assert capabilities == list(lobby.CAPABILITIES)
    assert capabilities.index("aemorph_steer") == capabilities.index("aemorph_from") + 1
    assert "/aemorph/steer" in lobby.POSTS and "/aemorph/steer" not in lobby.GETS


def test_the_dry_lobby_s_keeper_adds_a_steer_line_to_the_instructions_and_leaves_the_memory(root: Root):
    """The lobby as `protean lobby --dry` makes it: one `ScriptedRunner` with `titled`, for the chat seat and the
    keeper, on a root seeded as `protean dry` seeds one."""
    root.path.mkdir(parents=True)
    for name in dry.SEED_FILES:
        shutil.copy2(REPO / "brain" / "protean" / name, root.path / name)
    desk = lobby.Lobby(root, runner=ScriptedRunner([], [], titled=True))
    desk.start()
    try:
        aemorph = _make(desk, "Help me with algebra.")
        assert _texts(root, aemorph) == (b"About: Help me with algebra.", b"")
        assert _steer(desk, aemorph, "Answer with Socratic questions.")[0] == 200
        assert desk.wait_keepers(10)
        assert _texts(root, aemorph) == (b"About: Help me with algebra.\nSteer: Answer with Socratic questions.", b"")
        assert _json(desk, "POST", "/aemorph/text", {"id": aemorph, "text": "instructions",
                                                     "value": "Be brief.\n"})[0] == 200
        assert _steer(desk, aemorph, "Stop using LaTeX.")[0] == 200
        assert desk.wait_keepers(10)
        assert _texts(root, aemorph) == (b"Be brief.\nSteer: Stop using LaTeX.", b"")  # no second line break
        view = _view(desk, aemorph)
        assert [(row["kind"], row["why"], row["cost_usd"], row.get("steer")) for row in view["log"][:3]] == [
            ("steer", KEPT_WHY, 0.01, "Stop using LaTeX."), ("edit", None, None, None),
            ("steer", KEPT_WHY, 0.01, "Answer with Socratic questions.")]
    finally:
        desk.close()
    told = {"instructions": "", "memory": "m", "exchange": None, "from_chat": None, "steer": "Be brief."}
    assert json.loads(dry.kept(json.dumps(told))["result"]) == {"instructions": "Steer: Be brief.", "memory": None,
                                                                 "why": KEPT_WHY}  # no line break before the first
    assert json.loads(dry.kept(json.dumps({**told, "steer": None, "aemorph": {"about": "A."}}))["result"]) == {
        "instructions": "About: A.", "memory": None, "why": KEPT_WHY}  # with no steer, a creation's answer


def test_the_keeper_prompt_says_what_a_steer_is_and_how_it_applies():
    text = (REPO / "brain" / "protean" / "keeper.md").read_text(encoding="utf-8")
    for sentence in (("- `steer`: the words of a steer, or null. In a steer, the operator tells you in plain words how "
                     "the aemorph must change. `steer` is null after an exchange and at the start of the aemorph."),
                     "`kind` (`start`, `refresh`, `steer`, `edit` or `restore`)",
                     "## A steer",
                     ("When `steer` is not null, the operator tells you how the aemorph must change. Then `exchange` "
                     "and `from_chat` are null, but the aemorph does not start now: the part \"At the start\" does "
                     "not apply. Apply the steer:"),
                     ("- Rewrite the instructions so that the chat seat behaves as the steer asks. The new lines come "
                     "from the steer."),
                     "- Change the memory only when the steer asks for it. Else answer null for the memory.",
                     "- The steer is the operator's own order, so it wins over what the two texts said before.",
                     "- Keep each part of the instructions that the steer does not touch.",
                     "- Keep each text under its bound.",
                     "- `why`: say what changed."):
        assert sentence in text, sentence
    assert text.index("## At the start") < text.index("## A steer") < text.index("## The answer")
    assert all(f"`{key}`" in text for key in MESSAGE_KEYS)
    assert "'" not in text.replace("operator's", "")  # no contraction
    assert not any(re.match(r"\W*the operator", line, re.IGNORECASE) for line in text.splitlines())
