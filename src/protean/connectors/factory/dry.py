"""The scripted door of the software factory, for the battery and `protean dry`: no request leaves the machine.

`ScriptedDoor` answers as the factory's door does (the client `door.Client`), from a scenario's `door.json`; the
scenarios are in `scenarios/` beside this file. `token_file` gives a scratch root the token file that its profile entry
names; the scripted door never reads it.
"""

from __future__ import annotations

import json
import shutil
import subprocess
import tempfile
from pathlib import Path
from typing import Any

from protean.connectors.factory.connector import CHANGES_FILE, REPORT_FILE
from protean.connectors.factory.door import FactoryError
from protean.state import Root

GIT_ID = ["-c", "user.name=protean dry", "-c", "user.email=dry@protean.invalid"]


def _git(args: list[str], cwd: Path) -> None:
    subprocess.run(["git", *GIT_ID, *args], cwd=cwd, check=True, capture_output=True, text=True)


DOOR_TOKEN = "dry-factory-token-0123456789abcdef"  # the scratch root's token file for the scripted door
EMPTY_LOOKS = 2000  # inbox reads with nothing to give before the scripted door says its script is spent


class ScriptedDoor:
    """A scripted door of the software factory (`door.Client`), from a scenario's `door.json`: one
    order (`order`, its id), its `batches` of events in order, each released once its `after` came to pass since the
    batch before (`submit`, `ack`, `answer <question>`, `cancel`, `extend`, or `looks <n>`: n inbox reads in a row with
    nothing to give), with a `status` patch, and the `files` of
    its return. It keeps the inbox's place marker as the door does, and records every request it gets (`requests`), so
    a test reads what reached the door and when. Inbox reads with nothing to give, past `EMPTY_LOOKS`, raise: a
    scripted wait never spins for ever.

    A fix order's door has `fix`: the result's `branch` (the factory names it `factory/<order>`), and how the branch is
    made at the submit, as the factory makes it on the uploaded workspace: `writes` ({path: text}) committed on top of
    the upload's one branch, or with `orphan` on a new root commit (a branch that does not descend from the order's
    base); then `changes.bundle` holds that branch less the upload's commit, as bytes. `bundle` (text) replaces the
    bytes with a file that git does not verify, and an empty `branch` is a result that names no branch."""

    def __init__(self, script: dict[str, Any]) -> None:
        self.order = str(script.get("order", "ord-dry-1"))
        self.batches = [dict(batch) for batch in script.get("batches", [])]
        self.files = {name: text.encode("utf-8") for name, text in script.get("files", {}).items()}
        self.fix = dict(script["fix"]) if isinstance(script.get("fix"), dict) else None
        self.notes = list(script.get("notes", []))
        self.requests: list[tuple[Any, ...]] = []
        self.submitted: list[dict[str, Any]] = []
        self.uploads: list[bytes] = []
        self.happened: set[str] = set()
        self.events: list[dict[str, Any]] = []
        self.cursor, self.looks = 0, 0
        self.answers: dict[str, str] = {}
        self.state: dict[str, Any] = {"id": self.order, "state": "intake", "step": "intake", "goal": "",
                                      "returns": "report", "counts": {"units": {}, "findings": {}}, "lanes": [],
                                      "spend": {"cost_usd": 0.0, "agents": 0, "minutes": 0.0}, "limits": {},
                                      "stop_reason": "", "summary": "The order is intake.", "questions": []}

    def _known(self, order_id: str) -> None:
        if not self.submitted or order_id != self.order:
            raise FactoryError(f"the door answered HTTP 404: no order {order_id}", 404)

    def _release(self) -> None:
        while self.batches and self.batches[0].get("after") in self.happened:
            batch = self.batches.pop(0)
            self.happened = set()
            for event in batch.get("events", []):
                self.events.append({"seq": len(self.events) + 1, "ts": 0.0, **event})
                if event.get("type") == "question":
                    self.state["questions"].append(dict(event["question"]))
                if event.get("type") in ("shipped", "refused", "failed", "cancelled"):
                    self.state["questions"] = []
            self.state.update(batch.get("status", {}))

    def snapshot(self) -> dict[str, Any]:
        return {**json.loads(json.dumps(self.state)), "seq": len(self.events)}

    def upload(self, path: Path) -> str:
        self.requests.append(("upload", Path(path).name))
        self.uploads.append(Path(path).read_bytes())
        return f"u{len(self.uploads)}-{Path(path).name}"

    def submit(self, charter: dict[str, Any], repo: dict[str, Any], limits: dict[str, Any]) -> dict[str, Any]:
        self.requests.append(("submit", charter["goal"]))
        self.submitted.append({"charter": dict(charter), "repo": dict(repo), "limits": dict(limits)})
        self.state.update(goal=charter["goal"], limits=dict(limits), returns=charter.get("returns", "report"))
        if self.fix is not None and self.fix.get("branch") and self.uploads:
            self.files[CHANGES_FILE] = self._changes(self.uploads[-1])
        self.happened.add("submit")
        return self.snapshot()

    def _changes(self, upload: bytes) -> bytes:
        """The fix order's `changes.bundle`, made as the factory makes it: its branch on the uploaded workspace (the
        upload's one ref), the scripted `writes` committed, then a bundle of that branch less the upload's commit (a
        whole bundle for an `orphan` branch); or the scripted `bundle` text."""
        fix = self.fix
        if "bundle" in fix:
            return str(fix["bundle"]).encode("utf-8")
        work = Path(tempfile.mkdtemp(prefix="protean-dry-door-"))
        try:
            (work / "upload.bundle").write_bytes(upload)
            repo, ref = work / "copy", f"refs/heads/{fix['branch']}"
            _git(["init", "--quiet", "-b", "main", str(repo)], work)
            heads = subprocess.run(["git", "bundle", "list-heads", str(work / "upload.bundle")], cwd=repo, check=True,
                                   capture_output=True, text=True).stdout.split()
            _git(["fetch", "--quiet", str(work / "upload.bundle"), f"{heads[1]}:refs/heads/base"], repo)
            if fix.get("orphan"):
                _git(["checkout", "--quiet", "--orphan", fix["branch"]], repo)
            else:
                _git(["checkout", "--quiet", "-b", fix["branch"], "base"], repo)
            for rel, text in (fix.get("writes") or {}).items():
                (repo / rel).parent.mkdir(parents=True, exist_ok=True)
                (repo / rel).write_text(text, encoding="utf-8")
            _git(["add", "-A"], repo)
            _git(["commit", "--quiet", "--allow-empty", "-m", str(fix.get("message") or "dry: the factory's fix")],
                 repo)
            _git(["bundle", "create", "--quiet", str(work / "changes.bundle"), ref,
                  *([] if fix.get("orphan") else ["^refs/heads/base"])], repo)
            return (work / "changes.bundle").read_bytes()
        finally:
            shutil.rmtree(work, ignore_errors=True)

    def orders(self) -> list[dict[str, Any]]:
        self.requests.append(("orders",))
        return [{"id": self.order, "state": self.state["state"], "goal": self.state["goal"]}] if self.submitted else []

    def status(self, order_id: str) -> dict[str, Any]:
        self.requests.append(("status", order_id))
        self._known(order_id)
        return self.snapshot()

    def inbox(self, order_id: str, timeout: float = 0.0, kinds: list[str] | None = None) -> dict[str, Any]:
        self.requests.append(("inbox", order_id))
        self._known(order_id)
        self._release()
        found = [e for e in self.events if e["seq"] > self.cursor and (kinds is None or e["type"] in kinds)]
        self.looks = 0 if found else self.looks + 1
        if not found:
            self.happened.add(f"looks {self.looks}")  # a batch may wait for so many looks with nothing to give
        if self.looks > EMPTY_LOOKS:
            raise RuntimeError("the scripted door has no event left to give")
        return {"driver": "dry", "cursor": self.cursor, "events": found,
                "last": found[-1]["seq"] if found else self.cursor}

    def ack(self, order_id: str, seq: int) -> dict[str, Any]:
        self.requests.append(("ack", order_id, seq))
        self._known(order_id)
        self.cursor = max(self.cursor, min(int(seq), len(self.events)))
        self.happened.add("ack")
        return {"name": "dry", "cursor": self.cursor}

    def questions(self, order_id: str) -> list[dict[str, Any]]:
        self.requests.append(("questions", order_id))
        self._known(order_id)
        return [dict(q) for q in self.state["questions"]]

    def answer(self, order_id: str, question_id: str, text: str) -> dict[str, Any]:
        self.requests.append(("answer", order_id, question_id, text))
        self._known(order_id)
        if all(q.get("id") != question_id for q in self.state["questions"]):
            raise FactoryError(f"the door answered HTTP 409: question {question_id} is not open", 409)
        self.state["questions"] = [q for q in self.state["questions"] if q.get("id") != question_id]
        self.answers[question_id] = text
        self.happened.add(f"answer {question_id}")
        return {"id": question_id, "state": "answered", "answer": text}

    def cancel(self, order_id: str) -> dict[str, Any]:
        self.requests.append(("cancel", order_id))
        self._known(order_id)
        if self.state["state"] in ("shipped", "refused", "failed", "cancelled"):
            raise FactoryError(f"the door answered HTTP 409: order {order_id} is already "
                                       f"{self.state['state']}", 409)
        self.events.append({"seq": len(self.events) + 1, "ts": 0.0, "type": "cancelled",
                            "reason": "the driver cancelled the order"})
        self.state.update(state="cancelled", stop_reason="the driver cancelled the order", questions=[])
        self.happened.add("cancel")
        return self.snapshot()

    def extend(self, order_id: str, usd: float, agents: int, minutes: int) -> dict[str, Any]:
        self.requests.append(("extend", order_id, usd, agents, minutes))
        self._known(order_id)
        limits = self.state["limits"]
        limits.update(max_usd=limits.get("max_usd", 0) + usd, max_agents=limits.get("max_agents", 0) + agents,
                      max_minutes=limits.get("max_minutes", 0) + minutes)
        self.happened.add("extend")
        return self.snapshot()

    def result(self, order_id: str) -> dict[str, Any]:
        self.requests.append(("result", order_id))
        self._known(order_id)
        if self.state["state"] != "shipped":
            raise FactoryError(f"the door answered HTTP 409: order {order_id} has not shipped", 409)
        report = self.files.get(REPORT_FILE, b"").decode("utf-8")
        branch = str((self.fix or {}).get("branch") or "")
        bundle = f"/factory/state/orders/{self.order}/out/{CHANGES_FILE}" if branch else ""
        return {"state": "shipped", "report": report, "findings": [], "files": sorted(self.files), "bundle": bundle,
                "branch": branch, "notes": list(self.notes), "origin": ""}

    def file(self, order_id: str, name: str) -> bytes:
        self.requests.append(("file", order_id, name))
        self._known(order_id)
        if name not in self.files:
            raise FactoryError(f"the door answered HTTP 404: no file {name!r}", 404)
        return self.files[name]


def token_file(root: Root, token: str = DOOR_TOKEN) -> Path:
    """A scratch root's token file of the door, mode 0600, beside its profile; the scripted door never reads it, so no
    request leaves the machine. Returns the file."""
    path = root.path / "factory.token"
    path.write_text(token + "\n", encoding="utf-8")
    path.chmod(0o600)
    return path


def name_a_factory(root: Root, token: str = DOOR_TOKEN) -> Path:
    """Give a scratch root an operator profile that names the factory connector, with its token file beside it (mode
    0600); the scripted door never reads either, so no request leaves the machine. Returns the token file."""
    path = token_file(root, token)
    (root.path / "operator.json").write_text(json.dumps({"connectors": {"factory": {
        "url": "http://127.0.0.1:9", "token_file": str(path)}}}) + "\n", encoding="utf-8")
    return path
