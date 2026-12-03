"""The real client of the factory's door (`door.Door`) against a stub door on 127.0.0.1 (the factory SPEC's checks 7
and 9).

The stub follows the door's contract for another program: a bearer token on every request, `X-Factory-Driver` naming
the driver, JSON in and out, an error as `{"error": "<one line>"}` with its HTTP code, and the routes of an order. It
keeps no order of its own: a scripted door (`dry.ScriptedDoor`) answers behind it, so a whole report order runs through
real HTTP with no model call. No test here opens a socket beyond 127.0.0.1.
"""

from __future__ import annotations

import json
import os
import tempfile
import threading
import time
from collections.abc import Iterator
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any
from urllib.parse import parse_qs, unquote, urlsplit

import pytest

from protean import dry, state
from protean.connectors.factory.door import Door, FactoryError
from protean.connectors.factory.dry import ScriptedDoor
from protean.dry import make_workspace, scenario_runner, scenario_service
from protean.graph import connectors, console
from protean.graph.budget import Caps
from protean.state import Root

TOKEN = "stub-door-token-4f1e9a7c2b6d"
DRIVER = "protean-task-20261117T150000"


class Stub(ThreadingHTTPServer):
    daemon_threads = True
    block_on_close = False
    door: ScriptedDoor
    token: str
    stall: float = 0.0
    seen: list[dict[str, Any]]


class _Handler(BaseHTTPRequestHandler):
    server: Stub

    def log_message(self, format: str, *args: Any) -> None:
        pass

    def _reply(self, code: int, payload: Any, raw: bytes | None = None) -> None:
        data = raw if raw is not None else json.dumps(payload).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/octet-stream" if raw is not None else "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def _handle(self, method: str) -> None:
        split = urlsplit(self.path)
        query = {key: values[0] for key, values in parse_qs(split.query).items()}
        length = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(length) if length else b""
        self.server.seen.append({"method": method, "path": split.path, "auth": self.headers.get("Authorization"),
                                 "driver": self.headers.get("X-Factory-Driver")})
        if self.server.stall:
            time.sleep(self.server.stall)
        if self.headers.get("Authorization") != f"Bearer {self.server.token}":
            return self._reply(401, {"error": "a valid bearer token is required"})
        door, parts = self.server.door, [unquote(p) for p in split.path.strip("/").split("/")]
        try:
            if parts[0] == "uploads" and method == "PUT":
                with tempfile.TemporaryDirectory() as folder:
                    path = Path(folder) / parts[1]
                    path.write_bytes(body)
                    return self._reply(200, {"upload": door.upload(path)})
            data = json.loads(body) if body.strip() else {}
            if parts == ["orders"]:
                if method == "POST":
                    return self._reply(200, door.submit(data["charter"], data["repo"], data["limits"]))
                return self._reply(200, door.orders())
            order, action = parts[1], parts[2] if len(parts) > 2 else ""
            if action == "":
                return self._reply(200, door.status(order))
            if action == "inbox":
                kinds = query.get("kinds", "").split(",") if query.get("kinds") else None
                return self._reply(200, door.inbox(order, float(query.get("timeout", 0)), kinds))
            if action == "ack":
                return self._reply(200, door.ack(order, int(data["seq"])))
            if action == "questions":
                return self._reply(200, door.questions(order))
            if action == "answer":
                return self._reply(200, door.answer(order, data["question"], data["answer"]))
            if action == "cancel":
                return self._reply(200, door.cancel(order))
            if action == "extend":
                return self._reply(200, door.extend(order, data["usd"], data["agents"], data["minutes"]))
            if action == "result":
                return self._reply(200, door.result(order))
            if action == "file":
                return self._reply(200, None, raw=door.file(order, query["name"]))
            return self._reply(404, {"error": f"no route {split.path}"})
        except FactoryError as exc:
            return self._reply(exc.status or 500, {"error": str(exc).split(": ", 1)[-1]})

    def do_GET(self) -> None:
        self._handle("GET")

    def do_POST(self) -> None:
        self._handle("POST")

    def do_PUT(self) -> None:
        self._handle("PUT")


@contextmanager
def stub(door: ScriptedDoor, token: str = TOKEN) -> Iterator[Stub]:
    server = Stub(("127.0.0.1", 0), _Handler)
    server.door, server.token, server.seen = door, token, []
    threading.Thread(target=server.serve_forever, kwargs={"poll_interval": 0.01}, daemon=True).start()
    try:
        yield server
    finally:
        server.shutdown()
        server.server_close()


def _client(server: Stub, token_file: Path, timeout: float = 5.0) -> Door:
    return Door(f"http://127.0.0.1:{server.server_address[1]}", token_file, DRIVER, timeout=timeout)


@pytest.fixture
def token_file(tmp_path: Path) -> Path:
    path = tmp_path / "door" / "token"
    path.parent.mkdir()
    path.write_text(TOKEN + "\n")
    path.chmod(0o600)
    return path


QUESTION = {"type": "question", "question": {"id": "q1", "question": "Which folder?", "options": ["src", "lib"]}}


def _door() -> ScriptedDoor:
    return ScriptedDoor({"order": "ord-7", "files": {"report.md": "# R\n"}, "batches": [
        {"after": "submit", "events": [{"type": "step", "state": "survey"}, QUESTION], "status": {"state": "work"}},
        {"after": "answer q1", "events": [{"type": "shipped"}], "status": {"state": "shipped"}}]})


def test_the_client_runs_every_route_of_an_order_with_the_token_and_the_driver(tmp_path: Path, token_file: Path):
    door = _door()
    with stub(door) as server:
        client = _client(server, token_file)
        bundle = tmp_path / "workspace.bundle"
        bundle.write_bytes(b"# v2 git bundle\n")
        upload = client.upload(bundle)
        assert upload == "u1-workspace.bundle" and door.uploads == [b"# v2 git bundle\n"]
        limits = {"max_usd": 100.0, "max_agents": 150, "max_minutes": 480}
        snapshot = client.submit({"goal": "g", "notes": "n"}, {"upload": upload, "ref": "HEAD"}, limits)
        assert snapshot["id"] == "ord-7" and door.submitted[0]["limits"] == limits
        assert [row["id"] for row in client.orders()] == ["ord-7"]
        got = client.inbox("ord-7", 0.0, list(connectors.KINDS))
        assert [e["type"] for e in got["events"]] == ["step", "question"] and got["last"] == 2
        assert client.ack("ord-7", 2)["cursor"] == 2 and client.inbox("ord-7")["events"] == []
        assert [q["id"] for q in client.questions("ord-7")] == ["q1"]
        assert client.answer("ord-7", "q1", "src")["state"] == "answered"
        assert [e["type"] for e in client.inbox("ord-7", 0.0, list(connectors.KINDS))["events"]] == ["shipped"]
        assert client.status("ord-7")["state"] == "shipped"
        assert client.result("ord-7")["files"] == ["report.md"]
        assert client.file("ord-7", "report.md") == b"# R\n"
        extended = client.extend("ord-7", 100.0, 150, 480)
        assert extended["limits"] == {"max_usd": 200.0, "max_agents": 300, "max_minutes": 960}
        with pytest.raises(FactoryError) as already:
            client.cancel("ord-7")  # a shipped order: the door's 409, never an answer
        assert already.value.status == 409
    assert {r["auth"] for r in server.seen} == {f"Bearer {TOKEN}"} and {r["driver"] for r in server.seen} == {DRIVER}
    assert [(r["method"], r["path"]) for r in server.seen][:3] == [
        ("PUT", "/uploads/workspace.bundle"), ("POST", "/orders"), ("GET", "/orders")]


def test_a_cancel_reaches_the_door(token_file: Path):
    door = _door()
    with stub(door) as server:
        client = _client(server, token_file)
        client.submit({"goal": "g"}, {"upload": "u"}, {})
        assert client.cancel("ord-7")["state"] == "cancelled" and ("cancel", "ord-7") in door.requests


def test_a_401_a_409_and_a_timeout_are_errors_never_answers(token_file: Path):
    door = _door()
    with stub(door, token="another-token") as server:
        with pytest.raises(FactoryError) as refused:
            _client(server, token_file).orders()
        assert refused.value.status == 401 and TOKEN not in str(refused.value)
    with stub(door) as server:
        client = _client(server, token_file)
        client.submit({"goal": "g"}, {"upload": "u"}, {})
        with pytest.raises(FactoryError) as early:
            client.result("ord-7")
        assert early.value.status == 409 and "has not shipped" in str(early.value)
        with pytest.raises(FactoryError) as closed:
            client.answer("ord-7", "q9", "x")
        assert closed.value.status == 409
        server.stall = 0.5
        with pytest.raises(FactoryError) as slow:
            _client(server, token_file, timeout=0.1).orders()
        assert slow.value.status is None and "did not answer" in str(slow.value)
        server.stall = 0.0
    with pytest.raises(FactoryError) as gone:
        Door("http://127.0.0.1:9", token_file, DRIVER, timeout=1.0).orders()
    assert gone.value.status is None


def test_the_token_is_read_from_its_file_at_each_request(token_file: Path):
    door = _door()
    with stub(door) as server:
        client = _client(server, token_file)
        assert client.orders() == []
        token_file.write_text("a-new-token\n")
        with pytest.raises(FactoryError):
            client.orders()
        server.token = "a-new-token"
        assert client.orders() == []
        token_file.unlink()
        with pytest.raises(FactoryError) as missing:
            client.orders()
    assert missing.value.status == 401 and [r["auth"] for r in server.seen][-1] == "Bearer a-new-token"


def test_a_whole_report_order_through_the_real_client_leaves_no_copy_of_the_token(tmp_path: Path, token_file: Path,
                                                                                    monkeypatch: pytest.MonkeyPatch):
    """`protean dry factory` with the real client against the stub door: the order ships and its report is listed,
    and no file under the brain root, no workspace object, no model call's argv or message, and no env var holds the
    token. The token file is outside the root, so the whole root is searched."""
    monkeypatch.setattr(connectors, "POLL_SECONDS", 0.0)
    root = Root(tmp_path / "brain")
    root.path.mkdir()
    for prompt in (root.thinker_prompt, root.editor_prompt, root.reader_prompt):
        prompt.write_text("p\n")
    door = scenario_service("factory")
    runner = scenario_runner("factory")
    workspace = make_workspace(tmp_path / "ws")
    with stub(door) as server:
        url = f"http://127.0.0.1:{server.server_address[1]}"
        (root.path / "operator.json").write_text(json.dumps({"connectors": {"factory": {
            "url": url, "token_file": str(token_file)}}}))
        steps = dry.read_jsonl(dry.scenario_folder("factory") / "client.jsonl")
        client = dry.ScriptedClient(root, steps)
        client.start()
        try:
            from protean import beat
            task = beat.run("t", workspace, root, Caps(), dry._Gated(runner, client), unattended=0.0, notify=None)
        finally:
            client.finished.set()
            client.join(client.timeout)
    assert client.error is None and task.order.stage == "done" and task.order.id == door.order
    assert {r["auth"] for r in server.seen} == {f"Bearer {TOKEN}"}
    assert {r["driver"] for r in server.seen} == {f"protean-{task.id}"}
    assert console.snapshot(task, Caps(), False)["artifacts"]["branches"][-1]["branch"] == f"order/{task.id}/1"
    secret = TOKEN.encode()
    holders = [p for p in root.path.rglob("*") if p.is_file() and secret in p.read_bytes()]
    holders += [p for p in workspace.rglob("*") if p.is_file() and secret in p.read_bytes()]
    assert holders == []
    assert not any(TOKEN in arg for argv, _, _, _ in runner.calls for arg in argv)
    assert not any(TOKEN in (stdin or "") for _, stdin, _, _ in runner.calls)
    assert not any(TOKEN in value for value in os.environ.values())
    assert TOKEN not in json.dumps(console.snapshot(task, Caps(), False, connectors=console.shells(root)))
    assert all(TOKEN not in json.dumps(event) for event in state.read_log(root, task.id))
