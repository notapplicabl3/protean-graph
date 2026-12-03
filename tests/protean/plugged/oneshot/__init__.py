"""A second connector, which lives only in the test tree (the connectors SPEC, check 7).

It is the second use of the seam. The core finds it by a list of a connectors folder, with no edit of a core file: a
test points the node at the folder `plugged/` in place of `src/protean/connectors/`. The folder holds the four parts of
a connector: the shell (`OneShot.name`, `OneShot.does`), the instructions (`instructions.md`), the code (this file)
and the default limits (`OneShot.limits`).

Its service answers at the first exchange. The submit opens the order, and the order has shipped then. So an order
has no step and no question, and its return is one document. The service is an object in memory (`Service`): nothing
leaves the process, and the service records each request that it gets.
"""

from __future__ import annotations

from pathlib import Path
from typing import Any

from protean.graph.connectors import Connector, ConnectorError, Return

HERE = Path(__file__).resolve().parent
PATH = "oneshot-answer.md"  # the path of the document on its branch
COST = 0.05  # the service's cost figure for one order


class Service:
    """The service in memory: each order ships at its submit, with one event, and its return is one short document."""

    def __init__(self) -> None:
        self.requests: list[tuple[Any, ...]] = []
        self.orders: dict[str, dict[str, Any]] = {}

    def _order(self, order_id: str) -> dict[str, Any]:
        if order_id not in self.orders:
            raise ConnectorError(f"the service answered HTTP 404: no order {order_id}", 404)
        return self.orders[order_id]

    def _status(self, order_id: str) -> dict[str, Any]:
        order = self._order(order_id)
        return {"id": order_id, "state": "shipped", "spend": {"cost_usd": COST}, "limits": dict(order["limits"]),
                "summary": "The answer is ready.", "stop_reason": ""}

    def find(self, mark: str) -> str | None:
        self.requests.append(("find", mark))
        return next((order_id for order_id, order in self.orders.items() if order["mark"] == mark), None)

    def submit(self, question: str, mark: str, limits: dict[str, Any]) -> dict[str, Any]:
        self.requests.append(("submit", question, dict(limits)))
        order_id = f"one-{len(self.orders) + 1}"
        self.orders[order_id] = {"mark": mark, "question": question, "limits": dict(limits), "acked": 0}
        return self._status(order_id)

    def events(self, order_id: str) -> list[dict[str, Any]]:
        self.requests.append(("events", order_id))
        shipped = [{"seq": 1, "type": "shipped"}]
        return [event for event in shipped if event["seq"] > self._order(order_id)["acked"]]

    def ack(self, order_id: str, seq: int) -> None:
        self.requests.append(("ack", order_id, seq))
        self._order(order_id)["acked"] = seq

    def status(self, order_id: str) -> dict[str, Any]:
        self.requests.append(("status", order_id))
        return self._status(order_id)

    def other(self, kind: str, order_id: str) -> dict[str, Any]:
        """An answer, a cancel or an extend: the order shipped at its submit, so nothing changes."""
        self.requests.append((kind, order_id))
        return self._status(order_id)

    def result(self, order_id: str) -> str:
        self.requests.append(("result", order_id))
        return f"# The answer\n\n{self._order(order_id)['question']}\n\nYes. The service answered at once.\n"


class OneShot(Connector):
    """The connector of `Service`: an order is one question, and its return is one document."""

    name = "oneshot"
    does = ("A test service that answers one question at once with one short document. Its order has no step and no "
            "question.")
    instructions = HERE / "instructions.md"
    limits = {"max_usd": 1.5, "max_words": 400}  # noqa: RUF012 - code only reads them

    def check(self, entry: object, where: str) -> list[str]:
        return [] if entry == {} else [f"{where} must be {{}}: the connector needs no fact, got {entry!r}"]

    def secrets(self, entry: dict[str, Any]) -> list[str]:
        return []

    def connect(self, entry: dict[str, Any], driver: str) -> Service:
        return Service()

    def decode(self, value: object, task: Any, decode_units: Any) -> tuple[dict[str, Any], list, list[str]]:
        if not isinstance(value, dict):
            return {}, [], ['connect.order must be {"question": "<one line>"}']
        errors = [f"an order names no ceiling ({key}): the config sets the ceilings of an order"
                  for key in value if key in self.limits]
        errors += [f"an order holds only question; drop {key!r}" for key in value
                   if key != "question" and key not in self.limits]
        question = value.get("question")
        if not isinstance(question, str) or not question.strip() or "\n" in question.strip():
            errors.append("connect.order.question must be one line of text")
            question = ""
        return {"question": question.strip()}, [], errors

    def rows(self, order: Any) -> list[dict[str, str]]:
        if order.stage in ("held", "dropped"):
            return [{"label": "Question", "text": order.charter.get("question", "")}]
        state = (order.status or {}).get("state")
        return [{"label": "State", "text": str(state)}] if state else []

    def find(self, client: Service, order: Any) -> str | None:
        return client.find(order.nonce)

    def submit(self, client: Service, task: Any, order: Any, keep: Any) -> dict[str, Any]:
        return client.submit(order.charter["question"], order.nonce, dict(order.limits))

    def events(self, client: Service, order: Any) -> list[dict[str, Any]]:
        return client.events(order.id)

    def peek(self, client: Service, order: Any) -> bool:
        return order.id is not None and bool(client.events(order.id))

    def ack(self, client: Service, order: Any, seq: int) -> None:
        client.ack(order.id, seq)

    def status(self, client: Service, order: Any) -> dict[str, Any]:
        return client.status(order.id)

    def answer(self, client: Service, order: Any, question: str, text: str) -> None:
        client.other("answer", order.id)

    def cancel(self, client: Service, order: Any) -> dict[str, Any]:
        return client.other("cancel", order.id)

    def extend(self, client: Service, order: Any, more: dict[str, Any]) -> dict[str, Any]:
        return client.other("extend", order.id)

    def take(self, client: Service, order: Any) -> Return:
        return Return(document=client.result(order.id).encode("utf-8"), path=PATH)

    def dry_entry(self, root: Any) -> dict[str, Any]:
        return {}


CONNECTOR = OneShot()
