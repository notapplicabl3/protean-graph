"""The client of the software factory's HTTP door (its contract for another program is its own `docs/door-api.md`).

`Door` is the real client: the standard library only, no proxy and no redirect, so the token goes only to the door.
Each request reads the token again from the file that the profile names (`connectors.factory.token_file`), sends it
only in the request's header, and names this session's driver in `X-Factory-Driver`. The token never enters an argv,
an env, the record, a log, a snapshot or an event. The battery scripts the door (`dry.ScriptedDoor`), and one test
module runs `Door` against a stub door on 127.0.0.1.
"""

from __future__ import annotations

import http.client
import json
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any, Protocol
from urllib.parse import quote, urlencode

from protean.graph.connectors import ConnectorError

TIMEOUT = 30.0  # seconds for one request to the door


class FactoryError(ConnectorError):
    """A request the door did not answer well: `status` is its HTTP code, or None when the door did not answer (no
    connection, a timeout). Never an answer. The message never carries the token."""


class Client(Protocol):
    """The door as the factory connector uses it; `Door` is real, `dry.ScriptedDoor` is scripted. Each method returns
    the door's JSON reply (`file` its bytes) or raises `FactoryError`."""

    def upload(self, path: Path) -> str: ...
    def submit(self, charter: dict[str, Any], repo: dict[str, Any], limits: dict[str, Any]) -> dict[str, Any]: ...
    def orders(self) -> list[dict[str, Any]]: ...
    def status(self, order_id: str) -> dict[str, Any]: ...
    def inbox(self, order_id: str, timeout: float = 0.0, kinds: list[str] | None = None) -> dict[str, Any]: ...
    def ack(self, order_id: str, seq: int) -> dict[str, Any]: ...
    def questions(self, order_id: str) -> list[dict[str, Any]]: ...
    def answer(self, order_id: str, question_id: str, text: str) -> dict[str, Any]: ...
    def cancel(self, order_id: str) -> dict[str, Any]: ...
    def extend(self, order_id: str, usd: float, agents: int, minutes: int) -> dict[str, Any]: ...
    def result(self, order_id: str) -> dict[str, Any]: ...
    def file(self, order_id: str, name: str) -> bytes: ...


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args: Any, **kwargs: Any) -> None:
        return None  # a redirect is an error: the token never follows it


_OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}), _NoRedirect())


class Door:
    """The real client of the door: urllib only, no proxy and no redirect, so the token goes only to the door. Each
    request reads the token from `token_file` again and names this session's driver in `X-Factory-Driver`."""

    def __init__(self, url: str, token_file: str | Path, driver: str, timeout: float = TIMEOUT) -> None:
        self.url, self.token_file, self.driver, self.timeout = url.rstrip("/"), Path(token_file), driver, timeout

    def _token(self) -> str:
        try:
            token = self.token_file.read_text(encoding="utf-8").strip()
        except OSError as exc:
            raise FactoryError(f"the token file of the door cannot be read: {exc.strerror or type(exc).__name__}",
                               401) from None
        if not token:
            raise FactoryError("the token file of the door is empty", 401)
        return token

    def _send(self, method: str, path: str, body: Any = None, query: dict[str, Any] | None = None,
              data: Any = None, headers: dict[str, str] | None = None, raw: bool = False) -> Any:
        sent = {"Authorization": f"Bearer {self._token()}", "Accept": "application/json",
                "X-Factory-Driver": self.driver, **(headers or {})}
        if body is not None:
            data = json.dumps(body).encode("utf-8")
            sent["Content-Type"] = "application/json"
        elif data is None and method in ("POST", "PUT"):
            data = b""
        full = self.url + path + (f"?{urlencode(query)}" if query else "")
        request = urllib.request.Request(full, data=data, method=method, headers=sent)
        try:
            with _OPENER.open(request, timeout=self.timeout) as reply:
                payload = reply.read()
        except urllib.error.HTTPError as exc:
            try:
                line = json.loads(exc.read()).get("error")
            except (OSError, ValueError, AttributeError):
                line = None
            raise FactoryError(f"the door answered HTTP {exc.code}: {line or exc.reason}", exc.code) from None
        except TimeoutError:
            raise FactoryError(f"the door did not answer in {self.timeout:g} seconds") from None
        except urllib.error.URLError as exc:
            raise FactoryError(f"the door does not answer: {exc.reason}") from None
        except http.client.HTTPException as exc:  # a bad status line, a reply cut short: no answer, and no status
            raise FactoryError(f"the door sent a broken HTTP reply ({type(exc).__name__})") from None
        except OSError as exc:
            raise FactoryError(f"the door does not answer: {exc}") from None
        if raw:
            return payload
        try:
            return json.loads(payload)
        except ValueError:
            raise FactoryError("the door sent a reply that is not JSON") from None

    @staticmethod
    def _order(order_id: str) -> str:
        return "/orders/" + quote(str(order_id), safe="")

    def upload(self, path: Path) -> str:
        size = Path(path).stat().st_size
        with Path(path).open("rb") as handle:
            reply = self._send("PUT", "/uploads/" + quote(Path(path).name, safe=""), data=handle,
                               headers={"Content-Type": "application/octet-stream", "Content-Length": str(size)})
        if not isinstance(reply, dict) or not reply.get("upload"):
            raise FactoryError("the door returned no upload id")
        return str(reply["upload"])

    def submit(self, charter: dict[str, Any], repo: dict[str, Any], limits: dict[str, Any]) -> dict[str, Any]:
        return self._send("POST", "/orders", {"charter": charter, "repo": repo, "limits": limits})

    def orders(self) -> list[dict[str, Any]]:
        return self._send("GET", "/orders")

    def status(self, order_id: str) -> dict[str, Any]:
        return self._send("GET", self._order(order_id))

    def inbox(self, order_id: str, timeout: float = 0.0, kinds: list[str] | None = None) -> dict[str, Any]:
        query: dict[str, Any] = {"timeout": float(timeout)}
        if kinds:
            query["kinds"] = ",".join(kinds)
        return self._send("GET", self._order(order_id) + "/inbox", query=query)

    def ack(self, order_id: str, seq: int) -> dict[str, Any]:
        return self._send("POST", self._order(order_id) + "/ack", {"seq": int(seq)})

    def questions(self, order_id: str) -> list[dict[str, Any]]:
        return self._send("GET", self._order(order_id) + "/questions")

    def answer(self, order_id: str, question_id: str, text: str) -> dict[str, Any]:
        return self._send("POST", self._order(order_id) + "/answer",
                          {"question": question_id, "answer": text, "by": "driver"})

    def cancel(self, order_id: str) -> dict[str, Any]:
        return self._send("POST", self._order(order_id) + "/cancel", {})

    def extend(self, order_id: str, usd: float, agents: int, minutes: int) -> dict[str, Any]:
        return self._send("POST", self._order(order_id) + "/extend", {"usd": usd, "agents": agents, "minutes": minutes})

    def result(self, order_id: str) -> dict[str, Any]:
        return self._send("GET", self._order(order_id) + "/result")

    def file(self, order_id: str, name: str) -> bytes:
        return self._send("GET", self._order(order_id) + "/file", query={"name": name}, raw=True)
