"""The chat seat on the web (`graph/chat.py`, the `/chat` routes and `/sessions` of `graph/lobby.py`, `Caps.chat_web` in
`graph/budget.py`, `dry.py`), `docs/console-api.md` § Chat. With the cap `chat_web`, the seat's argv names the CLI's
two web tools, approves them and denies WebFetch the local hosts, in both homes, beside Read when the thread has a
file; with `chat_web` false, the argv is the argv before the web. No argv names a tool that acts. A streamed call reads each web call of the CLI's stream (`tool_calls`), sends it as one `tool`
line at once, and the seat's turn keeps the list as `tools`, which `GET /chat` serves; a turn with no web call has no
such key. `/sessions` lists `chat_web` exactly when the caps turn it on, and a `chat_web` that is not true or false
is refused as a bad cap is. The dry seat answers a streamed `web:` question with one scripted search and one scripted
page read before its reply. The runner is injected (`ScriptedRunner`), so no model is called."""

from __future__ import annotations

import http.client
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import time
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any

import pytest

from protean import dry
from protean.dry import CHAT_REPLY, CHAT_THINK, CHAT_TITLE, REPO, WEB_PAGE, WEB_PAUSE, WEB_REPLY, ScriptedRunner
from protean.graph import chat, files, lobby
from protean.graph.budget import Caps, load_caps
from protean.runner import NO_MCP, RunResult
from protean.state import Root, Task, save

TASK_ID = "task-20261129T100000"
A = "a0000000-0001"  # thread ids as a client makes them
B = "b0000000-0002"
SESSION_PROMPT = "# chat prompt\n"
HOME_PROMPT = "# chat home prompt\n"
VOICE = "# voice part\n"  # the scratch root's `voice.md`, after each chat prompt (`tests/protean/test_voice.py`)
LOCAL = ["WebFetch(domain:localhost)", "WebFetch(domain:127.0.0.1)", "WebFetch(domain:[::1])"]
ACTS = ("Bash", "Write", "Edit", "Task", "NotebookEdit")  # no argv of the chat seat names one


def _argv_before(prompt: str, tools: list[str], output: list[str] | None = None) -> list[str]:
    """The chat seat's argv with the default caps, `tools` in the place of the grant and `output` in the place of
    `--output-format json`."""
    return ["claude", "-p", "--setting-sources", "", *NO_MCP, *(output or ["--output-format", "json"]),
            "--max-budget-usd", "0.50", "--model", "claude-opus-5", "--permission-mode", "dontAsk", *tools,
            "--system-prompt", prompt + "\n" + VOICE]


def _web(folder: Path | None) -> list[str]:
    """The grant with `chat_web`: the two forms that the probe proved, with no file and with a files folder."""
    if folder is None:
        return ["--tools", "WebSearch,WebFetch", "--allowedTools", "WebSearch", "WebFetch", "--disallowedTools", *LOCAL]
    return ["--tools", "Read,WebSearch,WebFetch", "--allowedTools", f"Read(/{folder}/**)", "WebSearch", "WebFetch",
            "--disallowedTools", *LOCAL, "--add-dir", str(folder)]


def _plain_grant(folder: Path | None) -> list[str]:
    """The grant before the web: no tool with no file, Read on the files folder with one."""
    if folder is None:
        return ["--tools", ""]
    return ["--tools", "Read", "--allowedTools", f"Read(/{folder}/**)", "--add-dir", str(folder)]


STREAMED = ["--output-format", "stream-json", "--verbose", "--include-partial-messages"]


# --- the lobby, the session, the wire ---


@pytest.fixture
def served(root: Root) -> Iterator[Callable[..., lobby.Lobby]]:
    """A lobby on `root` with both chat prompts, `config.json` as `config` gives it (none: no file), and an injected
    runner, closed after the test; its spawn refuses."""
    opened: list[lobby.Lobby] = []

    def no_spawn(argv: list[str], **kwargs: Any) -> Any:
        raise AssertionError(f"a chat test spawned a brain: {argv}")

    def start(runner: Any = None, config: dict | None = None) -> lobby.Lobby:
        root.path.mkdir(parents=True, exist_ok=True)
        root.chat_prompt.write_text(SESSION_PROMPT)
        root.chat_home_prompt.write_text(HOME_PROMPT)
        root.voice_prompt.write_text(VOICE)
        if config is not None:
            root.config_file.write_text(json.dumps(config))
        desk = lobby.Lobby(root, spawn=no_spawn, echo=lambda _: None,
                           runner=ScriptedRunner([], []) if runner is None else runner)
        desk.start()
        opened.append(desk)
        return desk

    yield start
    for desk in opened:
        desk.close()


def _prompted(root: Root) -> None:
    root.path.mkdir(parents=True, exist_ok=True)
    root.chat_prompt.write_text(SESSION_PROMPT)
    root.chat_home_prompt.write_text(HOME_PROMPT)
    root.voice_prompt.write_text(VOICE)


def _saved(root: Root) -> Task:
    task = Task(TASK_ID, thought="Read the brief.", workspace="/nowhere", project="demo",
                created="2026-11-29T10:00:00+00:00", tick=2, standing="The brief waits.")
    save(root, task)
    return task


def _raw(desk: lobby.Lobby, method: str, path: str, body: dict | None = None) -> tuple[int, str | None, bytes]:
    host, port = desk.address
    conn = http.client.HTTPConnection(host, port, timeout=30)
    try:
        conn.request(method, path, body=None if body is None else json.dumps(body).encode(),
                     headers={"Authorization": f"Bearer {desk.token}"})
        resp = conn.getresponse()
        return resp.status, resp.getheader("Content-Type"), resp.read()
    finally:
        conn.close()


def _json(desk: lobby.Lobby, method: str, path: str, body: dict | None = None) -> tuple[int, dict]:
    status, _, raw = _raw(desk, method, path, body)
    return status, json.loads(raw)


def _stream(desk: lobby.Lobby, body: dict) -> list[dict]:
    """A streamed chat read to its end: its lines, once the head says `200` and NDJSON."""
    status, kind, raw = _raw(desk, "POST", "/chat", {**body, "stream": True})
    assert (status, kind) == (200, "application/x-ndjson"), raw
    return [json.loads(line) for line in raw.splitlines()]


def _turns(root: Root, task_id: str | None = TASK_ID, thread: str = chat.MAIN) -> list[dict]:
    path = root.thread_file(task_id, thread)
    return [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []


def _deltas(lines: list[dict]) -> list[str]:
    return [line["delta"] for line in lines if set(line) == {"delta"}]


# --- the CLI's lines, as a probe of the real CLI recorded them (2026-11-29) ---


SEARCH = {"type": "tool_use", "id": "toolu_1", "name": "WebSearch",
          "input": {"query": "latest stable Rust release version", "mode": "standard"}, "caller": {"type": "direct"}}
FETCH = {"type": "tool_use", "id": "toolu_2", "name": "WebFetch",
         "input": {"url": "https://releases.rs/", "prompt": "What is the newest stable Rust release?"}}
FETCH_AGAIN = {"type": "tool_use", "id": "toolu_3", "name": "WebFetch",
               "input": {"url": "https://blog.rust-lang.org/", "prompt": "Which release is the newest?"}}
READ = {"type": "tool_use", "id": "toolu_4", "name": "Read", "input": {"file_path": "/files/f1-brief.txt"}}
SEARCHED = {"name": "WebSearch", "query": "latest stable Rust release version"}
FETCHED = {"name": "WebFetch", "url": "https://releases.rs/"}
FETCHED_AGAIN = {"name": "WebFetch", "url": "https://blog.rust-lang.org/"}
REPLY = "Rust 1.91 is the newest stable release ([releases.rs](https://releases.rs/))."
ANSWER = json.dumps({"reply": REPLY, "think": None})


def _event(event: dict) -> str:
    return json.dumps({"type": "stream_event", "event": event, "session_id": "c-1", "parent_tool_use_id": None})


def _assistant(block: dict) -> str:
    return json.dumps({"type": "assistant", "message": {"role": "assistant", "content": [block]},
                       "parent_tool_use_id": None, "session_id": "c-1"})


def _start() -> str:
    return _event({"type": "message_start", "message": {"id": "msg", "type": "message", "role": "assistant",
                                                        "content": []}})


def _use(index: int, call: dict) -> list[str]:
    """One tool_use block as the CLI streams it: its start, its input as one `input_json_delta`, its stop, then its own
    `assistant` line with the whole block."""
    return [_event({"type": "content_block_start", "index": index, "content_block": {**call, "input": {}}}),
            _event({"type": "content_block_delta", "index": index,
                    "delta": {"type": "input_json_delta", "partial_json": json.dumps(call["input"])}}),
            _event({"type": "content_block_stop", "index": index}), _assistant(call)]


def _thinking(index: int) -> list[str]:
    block = {"type": "thinking", "thinking": "Search for WebSearch and read a page.", "signature": "s"}
    return [_event({"type": "content_block_start", "index": index, "content_block": {"type": "thinking",
                                                                                     "thinking": ""}}),
            _event({"type": "content_block_delta", "index": index,
                    "delta": {"type": "thinking_delta", "thinking": block["thinking"]}}),
            _event({"type": "content_block_stop", "index": index}), _assistant(block)]


def _text(chunks: list[str]) -> list[str]:
    return [_event({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
            *[_event({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": chunk}})
              for chunk in chunks],
            _event({"type": "content_block_stop", "index": 0}), _assistant({"type": "text", "text": "".join(chunks)})]


def _result_of(call: dict) -> str:
    return json.dumps({"type": "user", "message": {"role": "user", "content": [
        {"type": "tool_result", "tool_use_id": call["id"], "content": "A page."}]}})


def _stop() -> str:
    return _event({"type": "message_stop"})


def _receipt(result: str = ANSWER, cost: float = 0.0646, **extra: Any) -> str:
    return json.dumps({"type": "result", "is_error": False, "session_id": "c-1", "total_cost_usd": cost,
                       "result": result, **extra})


def _script(*lines: str) -> dict:
    """A scripted streamed chat: the init line, `lines` in order, each handed over as it is written."""
    return {"stdout": "\n".join([json.dumps({"type": "system", "subtype": "init", "session_id": "c-1"}), *lines])
            + "\n", "returncode": 0}


ANSWER_CHUNKS = [ANSWER[:20], ANSWER[20:50], ANSWER[50:]]
# The search call of the probe, in its order: a message with a search and a page read, a message with a thinking block
# and one more page read, then the message that answers.
SEARCH_CALL = _script(_start(), *_use(0, SEARCH), *_use(1, FETCH), _stop(), _result_of(SEARCH), _result_of(FETCH),
                      _start(), *_thinking(0), *_use(1, FETCH_AGAIN), _stop(), _result_of(FETCH_AGAIN),
                      _start(), *_text(ANSWER_CHUNKS), _stop(), _receipt())


# --- (a) the argv with chat_web, and the argv without it ---


@pytest.mark.parametrize("home", [False, True], ids=["session", "home"])
@pytest.mark.parametrize("stream", [False, True], ids=["plain", "streamed"])
def test_with_chat_web_the_argv_is_one_of_the_two_forms_that_the_probe_proved(root: Root, home: bool, stream: bool):
    _prompted(root)
    prompt = HOME_PROMPT if home else SESSION_PROMPT
    folder = (root.files_dir(None, A) if home else root.files_dir(TASK_ID)).absolute()
    output = STREAMED if stream else None
    caps = Caps(chat_web=True)
    assert chat.argv(caps, root, 0.0, stream=stream, home=home) == _argv_before(prompt, _web(None), output)
    assert chat.argv(caps, root, 0.0, folder, stream, home) == _argv_before(prompt, _web(folder), output)
    assert _web(None) == ["--tools", "WebSearch,WebFetch", "--allowedTools", "WebSearch", "WebFetch",
                          "--disallowedTools", "WebFetch(domain:localhost)", "WebFetch(domain:127.0.0.1)",
                          "WebFetch(domain:[::1])"]


@pytest.mark.parametrize("home", [False, True], ids=["session", "home"])
@pytest.mark.parametrize("stream", [False, True], ids=["plain", "streamed"])
def test_with_chat_web_false_the_argv_is_the_argv_before_the_web(root: Root, home: bool, stream: bool):
    _prompted(root)
    prompt = HOME_PROMPT if home else SESSION_PROMPT
    folder = (root.files_dir(None, A) if home else root.files_dir(TASK_ID)).absolute()
    output = STREAMED if stream else None
    for caps in (Caps(), Caps(chat_web=False)):
        assert chat.argv(caps, root, 0.0, stream=stream, home=home) == _argv_before(prompt, ["--tools", ""], output)
        assert chat.argv(caps, root, 0.0, folder, stream, home) == _argv_before(prompt, _plain_grant(folder), output)
    assert Caps().chat_web is False  # the code's default serves the battery's pins


def test_the_lobby_builds_the_web_argv_from_the_config_in_both_homes(root: Root, served):
    _saved(root)
    runner = ScriptedRunner([], [])
    desk = served(runner, {"chat_web": True})
    assert _json(desk, "POST", "/chat", {"task": TASK_ID, "text": "What is new?"})[0] == 200
    assert _json(desk, "POST", "/chat", {"thread": A, "text": "What is new?"})[0] == 200
    files.add(root, TASK_ID, Caps(), "brief.txt", [b"The brief.\n"], 11)
    assert set(_stream(desk, {"task": TASK_ID, "text": "And the brief?"})[-1]) == {"done"}
    (session, _, _, _), (home, _, _, _), (with_file, _, _, _) = runner.calls
    caps = Caps(chat_web=True)
    assert session == chat.argv(caps, root, 0.0) == _argv_before(SESSION_PROMPT, _web(None))
    assert home == chat.argv(caps, root, 0.0, home=True) == _argv_before(HOME_PROMPT, _web(None))
    assert with_file == _argv_before(SESSION_PROMPT, _web(root.files_dir(TASK_ID).absolute()), STREAMED)
    assert all("Write" not in argv for argv in (session, home, with_file))  # the scripted runner's mark of the worker


# --- (b) no tool that acts ---


@pytest.mark.parametrize("web", [False, True], ids=["no-web", "web"])
@pytest.mark.parametrize("home", [False, True], ids=["session", "home"])
@pytest.mark.parametrize("with_file", [False, True], ids=["no-file", "file"])
@pytest.mark.parametrize("stream", [False, True], ids=["plain", "streamed"])
def test_no_argv_of_the_chat_seat_names_a_tool_that_acts(root: Root, web: bool, home: bool, with_file: bool,
                                                         stream: bool):
    _prompted(root)
    folder = (root.files_dir(None, A) if home else root.files_dir(TASK_ID)).absolute() if with_file else None
    argv = chat.argv(Caps(chat_web=web), root, 0.0, folder, stream, home)
    grant = argv[argv.index("--tools"):argv.index("--system-prompt")]
    words = {word for arg in grant for word in re.split(r"[,(]", arg)}
    assert not words & set(ACTS), words
    assert not any(arg.startswith(ACTS) for arg in argv)
    named = {name for name in argv[argv.index("--tools") + 1].split(",") if name}
    assert named <= {"Read", "WebSearch", "WebFetch"} and argv.count("--tools") == 1
    assert ("Read" in named) is with_file and ({"WebSearch", "WebFetch"} <= named) is web
    assert argv[argv.index("--permission-mode") + 1] == "dontAsk" and "--dangerously-skip-permissions" not in argv


# --- (c) the tool lines of a stream ---


def test_a_search_line_and_a_page_read_line_give_their_one_key_each():
    assert chat.tool_calls(_assistant(SEARCH)) == [SEARCHED]
    assert chat.tool_calls(_assistant(FETCH)) == [FETCHED]
    probe = ('{"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "toolu_x", "name": "WebSearch", '
             '"input": {"query": "latest stable Rust release version", "mode": "standard"}, "caller": {"type": '
             '"direct"}}]}}')
    assert chat.tool_calls(probe) == [SEARCHED]  # the receipt's line, as it was written
    two = json.dumps({"type": "assistant", "message": {"content": [SEARCH, {"type": "text", "text": "x"}, FETCH]}})
    assert chat.tool_calls(two) == [SEARCHED, FETCHED]  # each block of one line, in order
    for found in (chat.tool_calls(_assistant(SEARCH)), chat.tool_calls(_assistant(FETCH))):
        assert not {"prompt", "mode", "id", "input", "type", "caller"} & set(found[0])


@pytest.mark.parametrize("given, expected", [
    ({}, {"name": "WebSearch"}),
    ({"query": 5}, {"name": "WebSearch"}),
    ({"query": None}, {"name": "WebSearch"}),
    ({"query": ["a"]}, {"name": "WebSearch"}),
    ({"url": "https://example.com/"}, {"name": "WebSearch"}),
    ({"query": ""}, {"name": "WebSearch", "query": ""}),
    ("not an object", {"name": "WebSearch"}),
    (None, {"name": "WebSearch"}),
], ids=["empty", "number", "null", "list", "other-key", "empty-string", "string", "none"])
def test_a_search_whose_input_has_no_string_query_gives_its_name_alone(given: Any, expected: dict):
    assert chat.tool_calls(_assistant({**SEARCH, "input": given})) == [expected]
    fetch = {**FETCH, "input": given if not isinstance(given, dict) or "url" not in given else {"query": "x"}}
    assert chat.tool_calls(_assistant(fetch)) == [{"name": "WebFetch"}]


@pytest.mark.parametrize("line", [
    _assistant({"type": "text", "text": '{"reply": "x"}'}),
    _assistant({"type": "thinking", "thinking": "Use WebSearch."}),
    _assistant(READ),
    _assistant({**SEARCH, "name": "Bash"}),
    _assistant({**SEARCH, "name": "websearch"}),
    _assistant({**SEARCH, "name": ["WebSearch"]}),
    _assistant({**SEARCH, "name": None}),
    _assistant({**SEARCH, "type": "server_tool_use"}),
    _assistant({**SEARCH, "type": "tool_result"}),
    _event({"type": "content_block_start", "index": 0, "content_block": {**SEARCH, "input": {}}}),
    _event({"type": "content_block_delta", "index": 0,
            "delta": {"type": "input_json_delta", "partial_json": json.dumps(SEARCH["input"])}}),
    json.dumps({"type": "user", "message": {"content": [SEARCH]}}),
    json.dumps({"type": "result", "message": {"content": [SEARCH]}}),
    json.dumps({"type": "assistant", "message": {"content": SEARCH}}),
    json.dumps({"type": "assistant", "message": [SEARCH]}),
    json.dumps({"type": "assistant", "content": [SEARCH]}),
    json.dumps({"type": "assistant", "message": {"content": ["WebSearch", 5, None]}}),
    json.dumps([{"type": "assistant", "message": {"content": [SEARCH]}}]),
    "not json at all",
    "",
], ids=["text", "thinking", "read", "bash", "lower-case", "name-list", "name-null", "server-tool", "tool-result",
        "block-start", "input-delta", "user-line", "result-line", "content-object", "message-list", "no-message",
        "blocks-not-objects", "json-list", "not-json", "empty"])
def test_a_line_of_a_near_shape_gives_no_call(line: str):
    assert chat.tool_calls(line) == []


# --- (d) a streamed call through the lobby ---


def test_the_tool_lines_come_before_the_first_delta_and_the_turn_keeps_them(root: Root, served):
    _saved(root)
    desk = served(ScriptedRunner([], [], chat=[SEARCH_CALL]), {"chat_web": True})
    lines = _stream(desk, {"task": TASK_ID, "text": "Which Rust release is the newest?"})
    tools = [SEARCHED, FETCHED, FETCHED_AGAIN]
    assert lines[:3] == [{"tool": tool} for tool in tools]
    assert all(set(line) == {"delta"} for line in lines[3:-1]) and "".join(_deltas(lines)) == REPLY
    assert lines[-1] == {"done": {"reply": REPLY, "think": None, "cost_usd": 0.0646, "chat_usd": 0.0646,
                                  "chat_max_usd": 3.0, "tools": tools}}
    turns = _turns(root)
    assert [{key: value for key, value in turn.items() if key != "when"} for turn in turns] == [
        {"who": "operator", "text": "Which Rust release is the newest?", "think": None, "cost_usd": None},
        {"who": "seat", "text": REPLY, "think": None, "cost_usd": 0.0646, "tools": tools}]
    status, page = _json(desk, "GET", f"/chat?task={TASK_ID}")
    assert status == 200 and page["turns"] == turns  # served whole, `tools` and all


def test_a_call_with_no_web_call_writes_no_tools_key_and_done_has_none(root: Root, served):
    _saved(root)
    plain = _script(_start(), *_text(ANSWER_CHUNKS), _stop(), _receipt(cost=0.02))
    desk = served(ScriptedRunner([], [], chat=[plain]), {"chat_web": True})
    lines = _stream(desk, {"task": TASK_ID, "text": "What does the brief say?"})
    assert not any("tool" in line for line in lines) and "tools" not in lines[-1]["done"]
    assert [list(turn) for turn in _turns(root)] == [["when", "who", "text", "think", "cost_usd"]] * 2
    assert "tools" not in _json(desk, "GET", f"/chat?task={TASK_ID}")[1]["turns"][1]


def test_a_read_call_sends_no_line_and_is_not_kept(root: Root, served):
    _saved(root)
    files.add(root, TASK_ID, Caps(), "brief.txt", [b"The brief.\n"], 11)
    script = _script(_start(), *_use(0, READ), *_use(1, SEARCH), _stop(), _result_of(READ), _result_of(SEARCH),
                     _start(), *_text(ANSWER_CHUNKS), _stop(), _receipt(cost=0.03))
    desk = served(ScriptedRunner([], [], chat=[script]), {"chat_web": True})
    lines = _stream(desk, {"task": TASK_ID, "text": "Check the brief against the web."})
    assert [line for line in lines if "tool" in line] == [{"tool": SEARCHED}]
    assert lines[-1]["done"]["tools"] == [SEARCHED] and _turns(root)[-1]["tools"] == [SEARCHED]


def test_a_tool_call_after_a_first_message_s_deltas_sends_the_restart_before_the_tool_line(root: Root, served):
    """A first message that writes a reply, then calls WebSearch; the answer comes in a second message. The text of
    the first message is not the answer, so its one `restart` line goes out before the `tool` line: a client drops
    the text and shows the call while it runs. The second message starts with no second `restart`."""
    _saved(root)
    first = json.dumps({"reply": "I will look it up.", "think": None})
    script = _script(_start(), *_text([first[:15], first[15:]]), *_use(1, SEARCH), *_use(2, FETCH), _stop(),
                     _result_of(SEARCH), _result_of(FETCH), _start(), *_text(ANSWER_CHUNKS), _stop(),
                     _receipt(cost=0.04))
    desk = served(ScriptedRunner([], [], chat=[script]), {"chat_web": True})
    lines = _stream(desk, {"task": TASK_ID, "text": "Is there a newer release?"})
    at = lines.index({"restart": True})
    assert "".join(_deltas(lines[:at])) == "I will look it up." and lines.count({"restart": True}) == 1
    assert lines[at + 1:at + 3] == [{"tool": SEARCHED}, {"tool": FETCHED}]
    assert all(set(line) == {"delta"} for line in lines[at + 3:-1]) and "".join(_deltas(lines[at + 3:])) == REPLY
    assert lines[-1]["done"]["tools"] == [SEARCHED, FETCHED]


def test_a_failed_streamed_call_keeps_its_tools_on_the_failed_turn(root: Root, served):
    _saved(root)
    refused = _script(_start(), *_use(0, SEARCH), _stop(), _result_of(SEARCH),
                      _receipt(result="", cost=0.05, is_error=True, subtype="error_during_execution"))
    desk = served(ScriptedRunner([], [], chat=[refused]), {"chat_web": True})
    lines = _stream(desk, {"task": TASK_ID, "text": "Search, please."})
    assert lines == [{"tool": SEARCHED}, {"failed": {"error": "chat seat: refused", "cost_usd": 0.05,
                                                     "chat_usd": 0.05, "chat_max_usd": 3.0}}]
    assert {key: value for key, value in _turns(root)[-1].items() if key != "when"} == {
        "who": "seat", "text": None, "think": None, "cost_usd": 0.05, "error": "refused", "tools": [SEARCHED]}


def test_an_interrupted_streamed_call_keeps_its_tools_on_the_interrupted_turn(root: Root, served):
    _saved(root)

    class Breaks:
        streams_lines = True

        def __call__(self, argv: list[str], stdin: str | None, cwd: Path, timeout: int,
                     on_line: Callable[[str], None] | None = None) -> RunResult:
            assert on_line is not None
            for line in (_start(), *_use(0, SEARCH), *_use(1, FETCH)):
                on_line(line)
            raise RuntimeError("the seat's process died")

    desk = served(Breaks(), {"chat_web": True})
    lines = _stream(desk, {"task": TASK_ID, "text": "Search, please."})
    assert lines == [{"tool": SEARCHED}, {"tool": FETCHED}, {"failed": {
        "error": "chat seat: interrupted", "cost_usd": 0.5, "chat_usd": 0.5, "chat_max_usd": 3.0}}]
    assert _turns(root)[-1]["error"] == "interrupted" and _turns(root)[-1]["tools"] == [SEARCHED, FETCHED]


def test_a_plain_call_records_no_web_call(root: Root, served):
    """The known limit: a plain call reads only its receipt, so its turn and its answer have no `tools`."""
    _saved(root)
    receipt = json.loads(_receipt(cost=0.06))
    desk = served(ScriptedRunner([], [], chat=[receipt]), {"chat_web": True})
    status, body = _json(desk, "POST", "/chat", {"task": TASK_ID, "text": "Which release is the newest?"})
    assert status == 200 and body == {"reply": REPLY, "think": None, "cost_usd": 0.06, "chat_usd": 0.06,
                                      "chat_max_usd": 3.0}
    assert "tools" not in _turns(root)[-1]


def test_a_home_thread_streams_its_tool_lines_and_keeps_them(root: Root, served):
    desk = served(ScriptedRunner([], [], chat=[SEARCH_CALL]), {"chat_web": True})
    lines = _stream(desk, {"thread": A, "text": "Which Rust release is the newest?"})
    tools = [SEARCHED, FETCHED, FETCHED_AGAIN]
    assert lines[:3] == [{"tool": tool} for tool in tools] and lines[-1]["done"]["tools"] == tools
    assert lines[-1]["done"]["thread"] == A and _turns(root, None, A)[-1]["tools"] == tools
    assert _json(desk, "GET", f"/chat?thread={A}")[1]["turns"] == _turns(root, None, A)


# --- (e) the capability ---


def test_sessions_lists_chat_web_exactly_when_the_caps_turn_it_on(root: Root, served):
    desk = served()  # no config: the code's default, false
    assert _json(desk, "GET", "/sessions")[1]["capabilities"] == list(lobby.CAPABILITIES)
    assert "chat_web" not in lobby.CAPABILITIES
    for config, listed in (({"chat_web": True}, [*lobby.CAPABILITIES, "chat_web"]),
                           ({"chat_web": False}, list(lobby.CAPABILITIES)),
                           ({"chat_max_usd": 2.0}, list(lobby.CAPABILITIES))):
        root.config_file.write_text(json.dumps(config))  # read again for each request
        status, body = _json(desk, "GET", "/sessions")
        assert (status, body["capabilities"]) == (200, listed), config


def test_a_config_that_does_not_load_lists_no_chat_web_and_the_list_still_answers(root: Root, served):
    _saved(root)
    desk = served()
    for broken in ("{", json.dumps({"chat_web": "yes"})):
        root.config_file.write_text(broken)
        status, body = _json(desk, "GET", "/sessions")
        assert status == 200 and body["capabilities"] == list(lobby.CAPABILITIES) and len(body["sessions"]) == 1


# --- (f) the dry seat ---


def test_the_dry_seat_answers_a_streamed_web_question_with_a_search_and_a_page_read(root: Root, served):
    _saved(root)
    desk = served(ScriptedRunner([], []), {"chat_web": True})
    lines = _stream(desk, {"task": TASK_ID, "text": "web:  rust release  "})
    tools = [{"name": "WebSearch", "query": "rust release"}, {"name": "WebFetch", "url": WEB_PAGE}]
    assert lines[:2] == [{"tool": tool} for tool in tools]
    deltas = lines[2:-1]
    assert len(deltas) >= 3 and all(set(line) == {"delta"} for line in deltas)
    assert "".join(_deltas(deltas)) == WEB_REPLY and f"]({WEB_PAGE})" in WEB_REPLY  # a markdown link to the page
    assert lines[-1] == {"done": {"reply": WEB_REPLY, "think": None, "cost_usd": 0.01, "chat_usd": 0.01,
                                  "chat_max_usd": 3.0, "tools": tools}}
    assert _turns(root)[-1]["tools"] == tools
    assert _json(desk, "GET", f"/chat?task={TASK_ID}")[1]["turns"][-1]["tools"] == tools


def test_the_dry_seat_answers_a_plain_web_question_with_the_web_reply_and_no_tools(root: Root, served):
    _saved(root)
    desk = served(ScriptedRunner([], []), {"chat_web": True})
    assert _json(desk, "POST", "/chat", {"task": TASK_ID, "text": "web: rust release"}) == (200, {
        "reply": WEB_REPLY, "think": None, "cost_usd": 0.01, "chat_usd": 0.01, "chat_max_usd": 3.0})
    assert "tools" not in _turns(root)[-1]


def test_the_dry_seat_answers_each_other_chat_as_before(root: Root, served):
    """A question that does not start with `web:`, a `web:` question with `chat_web` false (no WebSearch in its argv),
    and a `web:` question while the chat queue holds an entry: each is answered as before, with no `tool` line."""
    _saved(root)
    desk = served(ScriptedRunner([], []), {"chat_web": True})
    for text in ("What is new on the web?", " web: leading space", "Web: capital"):
        lines = _stream(desk, {"task": TASK_ID, "text": text})
        assert "".join(_deltas(lines)) == CHAT_REPLY and not any("tool" in line for line in lines), text
    root.config_file.write_text(json.dumps({"chat_web": False}))
    lines = _stream(desk, {"task": TASK_ID, "text": "web: rust release"})
    assert lines[-1]["done"]["reply"] == CHAT_REPLY and not any("tool" in line for line in lines)
    queued = json.loads(_receipt(cost=0.02))
    root.config_file.write_text(json.dumps({"chat_web": True}))
    desk.runner = ScriptedRunner([], [], chat=[queued])
    lines = _stream(desk, {"task": TASK_ID, "text": "web: rust release"})
    assert lines[-1]["done"]["reply"] == REPLY and not any("tool" in line for line in lines)


def test_the_dry_web_lines_are_the_cli_s_shapes_paced_apart(root: Root):
    folder = root.chat_dir(TASK_ID)
    folder.mkdir(parents=True)
    _prompted(root)
    argv = chat.argv(Caps(chat_web=True), root, 0.0, stream=True)
    seen: list[tuple[float, str]] = []
    res = ScriptedRunner([], [])(argv, json.dumps({"ask": "web: x", "turns": []}), folder, 120,
                                 on_line=lambda line: seen.append((time.monotonic(), line)))
    assert res.stdout == "".join(line + "\n" for _, line in seen)
    kinds = [(chat.message_start(line), chat.tool_calls(line), chat.text_delta(line) is not None) for _, line in seen]
    starts = [n for n, (start, _, _) in enumerate(kinds) if start]
    calls = [n for n, (_, found, _) in enumerate(kinds) if found]
    first_delta = next(n for n, (_, _, delta) in enumerate(kinds) if delta)
    assert len(starts) == 2 and len(calls) == 2 and starts[0] < calls[0] < calls[1] < starts[1] < first_delta
    assert [kinds[n][1] for n in calls] == [[{"name": "WebSearch", "query": "x"}], [{"name": "WebFetch",
                                                                                     "url": WEB_PAGE}]]
    for line in (seen[n][1] for n in calls):
        block = json.loads(line)["message"]["content"][0]
        assert block["type"] == "tool_use" and set(block["input"]) == ({"query", "mode"} if block["name"] ==
                                                                        "WebSearch" else {"url", "prompt"})
    assert seen[calls[1]][0] - seen[calls[0]][0] >= WEB_PAUSE * 0.9  # a client can show each call
    assert json.loads(seen[-1][1])["result"] == dry.CHAT_WEB["result"]
    plain = chat.argv(Caps(chat_web=True), root, 0.0)
    assert ScriptedRunner([], [])(plain, json.dumps({"ask": "web: x"}), folder, 120).stdout == json.dumps(dry.CHAT_WEB)


def test_protean_lobby_dry_lists_chat_web_and_answers_a_web_question(root: Root, tmp_path: Path):
    """`protean lobby --dry` as `python -m protean.cli` runs it, on a root seeded as `protean dry` seeds one: the
    seeded config turns the web on, so `/sessions` lists `chat_web`; a first streamed `web:` question in a home thread
    gives the two `tool` lines, the deltas of the web reply, and `done` with the title and `tools`; the shim on PATH
    records no call."""
    root.path.mkdir(parents=True)
    for name in dry.SEED_FILES:
        shutil.copy2(REPO / "brain" / "protean" / name, root.path / name)
    assert load_caps(root).chat_web is True
    shim_log = tmp_path / "shim.log"
    proc = subprocess.Popen([sys.executable, "-m", "protean.cli", "--brain", str(root.path), "lobby", "--dry"],
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                            env={**os.environ, "PYTHONUNBUFFERED": "1", "PROTEAN_SHIM_LOG": str(shim_log)})
    try:
        deadline = time.monotonic() + 20
        while not root.lobby_file.exists() and time.monotonic() < deadline and proc.poll() is None:
            time.sleep(0.05)
        assert proc.poll() is None
        info = json.loads(root.lobby_file.read_text())

        def call(method: str, path: str, body: dict | None = None) -> tuple[int, Any]:
            conn = http.client.HTTPConnection(info["host"], info["port"], timeout=10)
            try:
                conn.request(method, path, body=None if body is None else json.dumps(body).encode(),
                             headers={"Authorization": f"Bearer {info['token']}"})
                resp = conn.getresponse()
                if resp.getheader("Content-Type") != "application/x-ndjson":
                    return resp.status, json.loads(resp.read())
                return resp.status, [json.loads(line) for line in resp.read().splitlines()]
            finally:
                conn.close()

        assert call("GET", "/sessions")[1]["capabilities"][-1] == "chat_web"
        status, lines = call("POST", "/chat", {"thread": B, "text": "web: rust release", "stream": True})
        tools = [{"name": "WebSearch", "query": "rust release"}, {"name": "WebFetch", "url": WEB_PAGE}]
        assert status == 200 and lines[:2] == [{"tool": tool} for tool in tools]
        assert "".join(_deltas(lines[2:-1])) == WEB_REPLY
        assert lines[-1] == {"done": {"reply": WEB_REPLY, "think": None, "cost_usd": 0.01, "chat_usd": 0.01,
                                      "chat_max_usd": 25.0, "thread": B, "title": CHAT_TITLE, "tools": tools}}
        assert call("POST", "/chat", {"thread": B, "text": "And today?"})[1] == {
            "reply": CHAT_REPLY, "think": None, "cost_usd": 0.01, "chat_usd": 0.02, "chat_max_usd": 25.0, "thread": B}
        proc.send_signal(signal.SIGTERM)
        assert proc.wait(timeout=20) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
    assert not shim_log.exists()  # no call reached the binary's stand-in
    assert CHAT_THINK not in json.dumps(_turns(root, None, B))  # the home stores think as null


# --- (g) the cap ---


@pytest.mark.parametrize("value", ["true", "yes", 1, 0, 1.0, None, [], {}], ids=[
    "string-true", "string-yes", "one", "zero", "float", "null", "list", "object"])
def test_a_chat_web_that_is_not_true_or_false_is_refused_as_a_bad_cap_is(root: Root, served, value: Any):
    root.path.mkdir(parents=True, exist_ok=True)
    root.config_file.write_text(json.dumps({"chat_web": value}))
    with pytest.raises(ValueError, match=rf": chat_web must be true or false, got {re.escape(repr(value))}$"):
        load_caps(root)
    _saved(root)
    desk = served()
    status, body = _json(desk, "POST", "/chat", {"task": TASK_ID, "text": "hi"})
    assert status == 500 and body["error"].startswith("config: ") and "chat_web must be true or false" in body["error"]


def test_true_and_false_load_and_the_shipped_config_turns_the_web_on(root: Root):
    root.path.mkdir(parents=True)
    for value in (True, False):
        root.config_file.write_text(json.dumps({"chat_web": value}))
        assert load_caps(root).chat_web is value
    root.config_file.unlink()
    assert load_caps(root).chat_web is False  # a missing key keeps the code's default
    assert json.loads((REPO / "brain" / "protean" / "config.json").read_text())["chat_web"] is True
    assert load_caps(Root(REPO / "brain" / "protean")).chat_web is True
