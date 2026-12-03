"""A session's title, pin and archive mark (`state/<task>/meta.json`, which only the lobby writes) and the standing of
each move (`moves[].standing`), `docs/console-api.md` § The lobby and § Snapshot.

A title, a pin and an archive mark each read back on `/sessions` and in the answer of `POST /session/meta`; a key that
is left out keeps its value; an empty title removes the title; each refusal, in its order, writes nothing; `401`
without the token and `405` for GET; a meta write on a live session changes no byte of its `task.json` and takes no
lock that a start takes, only its own; a `meta.json` that does not parse reads as the default and the lobby serves on;
the order of `/sessions` does not change; `/sessions` lists `meta`. A dry session of three moves carries three
standings in the snapshot, each the standing of its move's `thought` event, and the eleven evidence records still load,
each move's standing at its default. No model is called: the lobby's runner and spawn are injected, and the dry
session runs on its scripted seats on a scratch root."""

from __future__ import annotations

import fcntl
import http.client
import json
import os
import threading
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any

import pytest

from protean import beat, state
from protean.dry import REPO, ScriptedRunner, make_workspace, scenario_runner
from protean.graph import console, lobby
from protean.graph.budget import Caps
from protean.state import Move, Root, Task, from_json, save, to_json

TASK_ID = "task-20261118T100000"
OLDER_ID = "task-20261118T090000"
NEWER_ID = "task-20261118T110000"
OWN = object()  # the lobby's own token
DEFAULT = {"title": None, "pinned": False, "archived": False}
HELD: list[Any] = []  # session locks this test holds as a live brain would, released after each test


@pytest.fixture(autouse=True)
def _release_locks() -> Iterator[None]:
    yield
    while HELD:
        HELD.pop().close()


@pytest.fixture
def served(root: Root) -> Iterator[Callable[..., lobby.Lobby]]:
    """Start a lobby on `root` with an injected runner, closed after the test. Its spawn refuses: no test here starts a
    brain."""
    opened: list[lobby.Lobby] = []

    def no_spawn(argv: list[str], **kwargs: Any) -> Any:
        raise AssertionError(f"a meta test spawned a brain: {argv}")

    def start() -> lobby.Lobby:
        root.path.mkdir(parents=True, exist_ok=True)
        desk = lobby.Lobby(root, spawn=no_spawn, echo=lambda _: None, runner=ScriptedRunner([], []))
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


def _meta(desk: lobby.Lobby, task_id: str = TASK_ID, **keys: Any) -> tuple[int, dict]:
    return _json(desk, "POST", "/session/meta", {"task": task_id, **keys})


def _saved(root: Root, task_id: str = TASK_ID, created: str = "2026-11-18T10:00:00+00:00", **fields: Any) -> Task:
    task = Task(task_id, **{"thought": f"the thought of {task_id}", "workspace": "/nowhere", "created": created,
                            "standing": "It stands.", **fields})
    save(root, task)
    return task


def _listed(desk: lobby.Lobby, task_id: str = TASK_ID) -> dict[str, Any]:
    status, body = _json(desk, "GET", "/sessions")
    assert status == 200
    (row,) = [summary for summary in body["sessions"] if summary["task"] == task_id]
    return {key: row[key] for key in DEFAULT}


def _console_up(root: Root, task_id: str) -> None:
    """A live brain on `task_id`: its console file names this process, and this process holds the session's lock on
    its own descriptor, as `beat._task_lock` holds it."""
    console._write_private(root.console_file(task_id), {"host": "127.0.0.1", "port": 1, "token": "brain-token",
                                                        "pid": os.getpid(), "task": task_id})
    handle = (root.state_dir(task_id) / "lock").open("a+", encoding="utf-8")
    fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
    HELD.append(handle)


# --- the three values read back ---


def test_a_session_with_no_meta_file_lists_the_default(root: Root, served):
    _saved(root)
    desk = served()
    assert _listed(desk) == DEFAULT and not root.meta_file(TASK_ID).exists()
    assert lobby.read_meta(root, TASK_ID) == DEFAULT


def test_a_title_a_pin_and_an_archive_mark_each_read_back_on_sessions_and_in_the_answer(root: Root, served):
    _saved(root)
    desk = served()
    assert _meta(desk, title="  The greeting file  ") == (200, {"meta": {"title": "The greeting file",
                                                                         "pinned": False, "archived": False}})
    assert _listed(desk) == {"title": "The greeting file", "pinned": False, "archived": False}
    assert _meta(desk, pinned=True) == (200, {"meta": {"title": "The greeting file", "pinned": True,
                                                       "archived": False}})
    assert _listed(desk) == {"title": "The greeting file", "pinned": True, "archived": False}
    assert _meta(desk, archived=True) == (200, {"meta": {"title": "The greeting file", "pinned": True,
                                                         "archived": True}})
    assert _listed(desk) == {"title": "The greeting file", "pinned": True, "archived": True}
    on_disk = json.loads(root.meta_file(TASK_ID).read_text(encoding="utf-8"))
    assert on_disk == {"title": "The greeting file", "pinned": True, "archived": True}
    assert "meta" in lobby.CAPABILITIES and "/session/meta" in lobby.POSTS and "/session/meta" not in lobby.GETS


def test_a_key_that_is_left_out_keeps_its_value(root: Root, served):
    _saved(root)
    desk = served()
    assert _meta(desk, title="First", pinned=True, archived=True)[0] == 200
    assert _meta(desk, pinned=False) == (200, {"meta": {"title": "First", "pinned": False, "archived": True}})
    assert _meta(desk, title="Second") == (200, {"meta": {"title": "Second", "pinned": False, "archived": True}})
    assert _meta(desk, archived=False, pinned=True) == (200, {"meta": {"title": "Second", "pinned": True,
                                                                       "archived": False}})
    assert _listed(desk) == {"title": "Second", "pinned": True, "archived": False}


@pytest.mark.parametrize("empty", ["", "   \n\t ", None], ids=["empty", "white space", "null"])
def test_an_empty_title_removes_the_title(root: Root, served, empty: str | None):
    _saved(root)
    desk = served()
    assert _meta(desk, title="A name", pinned=True)[0] == 200
    assert _meta(desk, title=empty) == (200, {"meta": {"title": None, "pinned": True, "archived": False}})
    assert _listed(desk) == {"title": None, "pinned": True, "archived": False}


def test_a_title_of_120_characters_is_the_limit_after_its_outer_white_space_is_removed(root: Root, served):
    _saved(root)
    desk = served()
    assert _meta(desk, title="  " + "t" * 120 + "  ")[1]["meta"]["title"] == "t" * 120
    assert _meta(desk, title="t" * 121) == (400, {"ok": False,
                                                  "error": "title must be a string of at most 120 characters"})
    assert _listed(desk)["title"] == "t" * 120  # the refused write changed nothing


# --- the refusals, in their order ---


def test_each_refusal_has_its_status_and_text_in_its_order_and_writes_nothing(root: Root, served):
    _saved(root)
    root.state_dir("task-20261118T120000").mkdir(parents=True)
    root.task_file("task-20261118T120000").write_text("{")  # a record that does not load
    desk = served()

    def refused(body: dict, status: int, error: str) -> None:
        assert _json(desk, "POST", "/session/meta", body) == (status, {"ok": False, "error": error}), body

    for body in ({}, {"task": ""}, {"task": 5}, {"task": None}, {"title": "x"}, {"task": "", "pinned": "x"}):
        refused(body, 400, "meta needs task")  # first: before the session is read
    for name in ("task-20991231T000000", "..", "../x"):
        refused({"task": name, "title": 5}, 404, f"no session {name}")  # before the keys are read
    status, body = _json(desk, "POST", "/session/meta", {"task": "task-20261118T120000", "pinned": True})
    assert status == 404 and body["error"].startswith("session task-20261118T120000 does not load: ")
    for body in ({"task": TASK_ID}, {"task": TASK_ID, "name": "x", "pin": True}):
        refused(body, 400, "meta needs title, pinned or archived")
    for title in (5, True, ["x"], {"text": "x"}, "x" * 121):
        refused({"task": TASK_ID, "title": title, "pinned": "yes", "archived": 1}, 400,
                "title must be a string of at most 120 characters")  # before pinned and archived
    for pinned in (None, 1, 0, "true", []):
        refused({"task": TASK_ID, "title": "fine", "pinned": pinned, "archived": "no"}, 400,
                "pinned must be true or false")  # before archived
    for archived in (None, 1, "false"):
        refused({"task": TASK_ID, "title": "fine", "pinned": True, "archived": archived}, 400,
                "archived must be true or false")
    assert not root.meta_file(TASK_ID).exists()  # no refusal wrote the file
    assert not root.meta_file("task-20261118T120000").exists()
    assert _listed(desk) == DEFAULT


def test_a_meta_file_that_cannot_be_written_is_a_500_and_the_lobby_serves_on(root: Root, served):
    _saved(root)
    root.meta_file(TASK_ID).mkdir()  # a folder at the file's place: the rename cannot replace it
    desk = served()
    status, body = _meta(desk, title="A name")
    assert status == 500 and body["error"].startswith("session meta: ")
    assert sorted(os.listdir(root.state_dir(TASK_ID))) == ["meta.json", "task.json", "thought.md"]  # no temp left
    assert _listed(desk) == DEFAULT  # a folder reads as the default
    root.meta_file(TASK_ID).rmdir()
    assert _meta(desk, title="A name")[0] == 200


def test_401_without_the_token_and_405_for_get(root: Root, served):
    _saved(root)
    desk = served()
    for token in (None, "not-the-token", desk.token[:-1]):
        assert _json(desk, "POST", "/session/meta", {"task": TASK_ID, "pinned": True}, token) == (
            401, {"ok": False, "error": "unauthorized"}), token
    for method in ("GET", "PUT", "DELETE", "PATCH"):
        assert _json(desk, method, "/session/meta", {"task": TASK_ID, "pinned": True}) == (
            405, {"ok": False, "error": "/session/meta takes POST"}), method
    assert _json(desk, "GET", f"/session/meta?task={TASK_ID}") == (405, {"ok": False,
                                                                        "error": "/session/meta takes POST"})
    assert not root.meta_file(TASK_ID).exists()
    assert _json(desk, "POST", "/session", {}) == (405, {"ok": False, "error": "/session takes GET"})  # unchanged


# --- a live session, the locks ---


def test_a_meta_write_on_a_live_session_changes_no_byte_of_task_json_and_takes_no_lock_of_a_start(root: Root, served):
    _saved(root)
    _console_up(root, TASK_ID)
    desk = served()
    assert desk.live(TASK_ID)[0]  # a brain serves the session
    record = {path: path.read_bytes() for path in (root.task_file(TASK_ID), root.thought_file(TASK_ID))}
    with desk._spawning:  # held by a start, a resume or a land: the meta write answers all the same
        assert _meta(desk, title="Live", pinned=True, archived=False)[0] == 200
        assert _meta(desk, archived=True)[0] == 200
    assert {path: path.read_bytes() for path in record} == record  # no byte of task.json or thought.md
    assert not root.log_file(TASK_ID).exists()  # and no log line
    assert desk.live(TASK_ID)[0]  # the brain's lock was never taken from it
    assert _listed(desk) == {"title": "Live", "pinned": True, "archived": True}


def test_a_meta_write_takes_a_lock_of_its_own_that_a_start_never_waits_for(root: Root, served):
    """The meta lock is held: a write waits for it, and the lock of a start, a resume or a land stays free."""
    _saved(root)
    desk = served()
    answers: dict[str, tuple[int, dict]] = {}
    with desk._meta_writing:
        writer = threading.Thread(target=lambda: answers.update(first=_meta(desk, title="Waited")))
        writer.start()
        writer.join(0.5)
        assert writer.is_alive() and not root.meta_file(TASK_ID).exists()  # it waits for the meta lock
        assert desk._spawning.acquire(blocking=False)  # a start would not wait for it
        desk._spawning.release()
    writer.join(10)
    assert answers["first"] == (200, {"meta": {"title": "Waited", "pinned": False, "archived": False}})


def test_a_meta_write_on_an_ended_session_answers(root: Root, served):
    _saved(root, terminal="stopped", stop_reason="closed")
    desk = served()
    assert _meta(desk, archived=True) == (200, {"meta": {"title": None, "pinned": False, "archived": True}})


# --- the file that does not parse, the order of the list ---


@pytest.mark.parametrize("text", ["{not json", "", "[1, 2]", "null", '"a title"', "[" * 100_000],
                         ids=["broken", "empty", "a list", "null", "a string", "too deep"])
def test_a_meta_file_that_does_not_parse_reads_as_the_default_and_the_lobby_serves_on(root: Root, served,
                                                                                     text: str):
    _saved(root)
    root.meta_file(TASK_ID).write_text(text, encoding="utf-8")
    desk = served()
    assert _listed(desk) == DEFAULT
    assert lobby.read_meta(root, TASK_ID) == DEFAULT
    assert _meta(desk, pinned=True) == (200, {"meta": {"title": None, "pinned": True, "archived": False}})
    assert _listed(desk) == {"title": None, "pinned": True, "archived": False}


def test_each_value_of_another_shape_in_the_file_reads_as_its_default(root: Root, served):
    _saved(root)
    root.meta_file(TASK_ID).write_text(json.dumps({"title": 5, "pinned": "yes", "archived": True, "other": 1}),
                                       encoding="utf-8")
    assert lobby.read_meta(root, TASK_ID) == {"title": None, "pinned": False, "archived": True}
    root.meta_file(TASK_ID).write_bytes(b'{"title": "\xff"}')  # not UTF-8
    assert lobby.read_meta(root, TASK_ID) == DEFAULT
    assert _listed(served()) == DEFAULT


def test_the_order_of_sessions_does_not_change_with_a_pin_or_an_archive_mark(root: Root, served):
    _saved(root, OLDER_ID, "2026-11-18T09:00:00+00:00")
    _saved(root, TASK_ID, "2026-11-18T10:00:00+00:00")
    _saved(root, NEWER_ID, "2026-11-18T11:00:00+00:00")
    desk = served()
    assert _meta(desk, OLDER_ID, pinned=True)[0] == 200
    assert _meta(desk, NEWER_ID, archived=True)[0] == 200
    status, body = _json(desk, "GET", "/sessions")
    assert status == 200 and [row["task"] for row in body["sessions"]] == [NEWER_ID, TASK_ID, OLDER_ID]
    assert [(row["pinned"], row["archived"]) for row in body["sessions"]] == [(False, True), (False, False),
                                                                              (True, False)]
    # The written list is in test_lobby.py (test_sessions_lists_memory_among_the_lobby_s_capabilities).
    assert body["capabilities"] == list(lobby.CAPABILITIES)


# --- the standing of each move ---


def test_a_dry_session_of_three_moves_carries_three_standings_each_its_thought_event_s(root: Root, tmp_path: Path):
    """The `question` scenario: a task, a reply to the worker's question, a rest. Each move keeps the standing as it
    left it, and the snapshot carries it on every move."""
    root.path.mkdir(parents=True)
    for prompt in (root.thinker_prompt, root.editor_prompt, root.reader_prompt, root.describer_prompt):
        prompt.write_text("p\n")
    task = beat.run("dry scenario: question", make_workspace(tmp_path / "ws"), root, Caps(),
                    scenario_runner("question"), unattended=0.0, notify=None)
    moves = console.snapshot(task, Caps(), live=False)["moves"]
    assert [move["kind"] for move in moves] == ["task", "reply", "rest"]
    logged = {event["move"]: event["standing"] for event in state.read_log(root, task.id)
              if event["event"] == "thought"}
    standings = [move["standing"] for move in moves]
    assert len(set(standings)) == 3 and all(standings)
    assert standings == [logged[move["id"]] for move in moves]
    assert standings[-1] == task.standing  # the last move left the record's standing
    again = state.load(root, task.id)
    assert [move.standing for move in again.moves] == standings  # saved in task.json


def test_a_move_from_before_the_field_loads_with_an_empty_standing_and_the_snapshot_carries_it():
    task = Task("task-20261118T130000", "t", "/nowhere", moves=[Move("m1", "rest", "rest", 0.1, "rested")])
    older = json.loads(to_json(task))
    del older["moves"][0]["standing"]
    loaded = from_json(json.dumps(older))
    assert loaded.moves[0].standing == ""
    assert console.snapshot(loaded, Caps(), live=False)["moves"][0]["standing"] == ""
    assert from_json(to_json(Task("t2", moves=[Move("m1", "ask", standing="Two ways.")]))).moves[0].standing == \
        "Two ways."


EVIDENCE = sorted((REPO / "evidence").glob("*/task.json"))


@pytest.mark.skipif(not EVIDENCE, reason="the receipts are not in this tree (withheld from the public mirror)")
def test_the_eleven_evidence_records_still_load_with_each_move_s_standing_at_its_default():
    assert len(EVIDENCE) == 11
    for source in EVIDENCE:
        before = source.read_bytes()
        task = from_json(before.decode("utf-8"))
        assert all(move.standing == "" for move in task.moves), source
        snap = json.loads(json.dumps(console.snapshot(task, Caps(), live=False)))
        assert [move["standing"] for move in snap["moves"]] == [""] * len(task.moves), source
        assert source.read_bytes() == before
