"""The voice part (`brain/protean/voice.md`): one shared part of the system prompt, after the prompt of each chat seat
and of the keeper (`chat.system_prompt` in `graph/chat.py`, `keeper.argv` in `graph/keeper.py`), so the operator's own
style rules of the profile (`operator.preferences`) hold for each text that these seats write. These tests prove:
each `chat*.md` of the brain root and `keeper.md` are served with the voice part after them, so a kind of chat seat
that comes later holds it too; the argv of each kind of today; a voice file that cannot be read stops each call before
it runs, as a prompt that cannot be read does; the thinker, the worker, the reader and the describer never get it; the
seeds; the text of the part. Each runner is injected, so no model is called."""

from __future__ import annotations

import http.client
import inspect
import itertools
import json
import re
import shutil
from collections.abc import Callable, Iterator
from typing import Any

import pytest

from protean import dry
from protean.dry import REPO, ScriptedRunner
from protean.graph import aemorph as aemorphs
from protean.graph import chat, console, describer, director, keeper, lobby, reader, worker
from protean.graph.budget import Caps
from protean.state import Root, Task

BRAIN = REPO / "brain" / "protean"
TASK_ID = "task-20261201T100000"
H = "h0000000-0001"  # a thread of the chat home
Q = "q0000000-0001"  # a question chat about it
C = "c0000000-0001"  # a chat of an aemorph
PROMPTS = {"chat_prompt": "# chat prompt\n", "chat_home_prompt": "# chat home prompt\n",
           "chat_about_prompt": "# chat about prompt\n", "chat_aemorph_prompt": "# chat aemorph prompt\n",
           "keeper_prompt": "# keeper prompt\n"}
OTHERS = {"thinker_prompt": "# thinker prompt\n", "editor_prompt": "# editor prompt\n",
          "reader_prompt": "# reader prompt\n", "describer_prompt": "# describer prompt\n"}


def _voice() -> str:
    return (BRAIN / "voice.md").read_text(encoding="utf-8")


def _with_voice(text: str, voice: str) -> str:
    """A prompt file's text, then one empty line, then the text of `voice.md`."""
    return text.rstrip("\n") + "\n\n" + voice


def _system(argv: list[str]) -> str:
    return argv[argv.index("--system-prompt") + 1]


def _scratch(root: Root, voice: bool = True) -> Root:
    """`root` with a short prompt for each chat seat, the keeper and the other seats, and with `voice` the shipped
    `voice.md`."""
    root.path.mkdir(parents=True, exist_ok=True)
    for name, text in {**PROMPTS, **OTHERS}.items():
        getattr(root, name).write_text(text)
    if voice:
        shutil.copy2(BRAIN / "voice.md", root.path / "voice.md")
    return root


# --- C1: each chat prompt of the brain root, and the keeper's, is served with the voice part ---


def _flags() -> list[str]:
    """The keyword flags of `chat.argv`: each parameter whose default is False (`stream`, `home`, `about` and `aemorph`
    today)."""
    return [name for name, param in inspect.signature(chat.argv).parameters.items() if param.default is False]


def _chat_prompts(root: Root) -> set[str]:
    """The system prompt of each call of `chat.argv` that the code can make: each combination of its flags, each with
    no folder and with one."""
    flags, served = _flags(), set()
    for values in itertools.product((False, True), repeat=len(flags)):
        for folder in (None, root.path / "folder"):
            served.add(_system(chat.argv(Caps(), root, 0.0, folder, **dict(zip(flags, values)))))
    return served


def test_each_chat_prompt_of_the_brain_root_and_the_keeper_s_is_served_with_the_voice_part_after_it(root: Root):
    """Each prompt file of the brain root whose name starts with `chat` (`chat*.md`) is the system prompt of a call of
    `chat.argv` with one empty line and the text of `voice.md` after it, and `keeper.md` is the keeper's
    (`keeper.argv`) by the same rule. So a kind of chat seat that comes later holds the voice part: a new file
    `chat-<kind>.md` passes only when `chat.argv` serves it through `chat.system_prompt`, chosen by a keyword flag of
    `chat.argv` whose default is False, as `home`, `about` and `aemorph` choose theirs. This test tries each
    combination of those flags, with no folder and with one, so it finds a new flag by itself. A kind that another
    argument of `chat.argv` chooses adds its call to `_chat_prompts`."""
    root.path.mkdir(parents=True)
    for path in BRAIN.glob("*.md"):
        shutil.copy2(path, root.path / path.name)
    voice = _voice()
    kinds = sorted(BRAIN.glob("chat*.md"))
    assert {"chat.md", "chat-home.md", "chat-about.md", "chat-aemorph.md"} <= {path.name for path in kinds}
    served = _chat_prompts(root)
    for path in kinds:
        assert _with_voice(path.read_text(encoding="utf-8"), voice) in served, f"{path.name} has no voice part"
    assert all(prompt.endswith("\n\n" + voice) for prompt in served)  # no call of the chat seat goes without it
    assert _system(keeper.argv(Caps(), root)) == _with_voice((BRAIN / "keeper.md").read_text(encoding="utf-8"),
                                                              voice)


# --- C2: the argv of each kind, a voice file that cannot be read, the other seats ---


def test_the_argv_of_each_kind_of_today_ends_with_its_prompt_then_the_voice_part(root: Root):
    _scratch(root)
    voice, folder = _voice(), root.path / "folder"
    for stream in (False, True):
        kinds = {"chat_prompt": (chat.argv(Caps(), root, 0.0, None, stream),
                                 chat.argv(Caps(), root, 0.0, folder, stream)),
                 "chat_home_prompt": (chat.argv(Caps(), root, 0.0, None, stream, home=True),
                                      chat.argv(Caps(), root, 0.0, folder, stream, home=True)),
                 "chat_about_prompt": (chat.argv(Caps(), root, 0.0, folder, stream, about=True),
                                       chat.argv(Caps(chat_web=True), root, 0.0, folder, stream, about=True)),
                 "chat_aemorph_prompt": (chat.argv(Caps(), root, 0.0, folder, stream, aemorph=True),
                                         chat.argv(Caps(chat_web=True), root, 0.0, folder, stream, aemorph=True))}
        for name, calls in kinds.items():
            for argv in calls:
                assert argv[-2:] == ["--system-prompt", PROMPTS[name] + "\n" + voice], name
                assert chat.system_prompt(root, getattr(root, name)) == argv[-1]
    assert keeper.argv(Caps(), root)[-2:] == ["--system-prompt", PROMPTS["keeper_prompt"] + "\n" + voice]


def test_the_voice_part_is_the_one_step_that_joins_a_prompt_file_and_voice_md(root: Root):
    _scratch(root)
    root.chat_prompt.write_text("# no newline at the end")
    root.voice_prompt.write_text("## voice\n")
    assert root.voice_prompt == root.path / "voice.md"
    assert chat.system_prompt(root, root.chat_prompt) == "# no newline at the end\n\n## voice\n"
    root.chat_prompt.write_text("# one newline\n")
    assert chat.system_prompt(root, root.chat_prompt) == "# one newline\n\n## voice\n"


def test_a_voice_file_that_cannot_be_read_is_the_500_of_a_prompt_for_each_kind_of_chat(root: Root):
    _scratch(root, voice=False)
    aemorph = aemorphs.create(root, "Algebra", "Help with algebra.")
    calls = {"session": lambda: chat.prepare(root, Task(TASK_ID, thought="x", workspace="/nowhere"), Caps(), "Hi."),
             "home": lambda: chat.prepare(root, None, Caps(), "Hi.", thread=H),
             "about": lambda: chat.prepare(root, None, Caps(), "Hi.", thread=Q, about=H),
             "aemorph": lambda: chat.prepare(root, None, Caps(), "Hi.", thread=C, aemorph=aemorph),
             "about in an aemorph": lambda: chat.prepare(root, None, Caps(), "Hi.", thread=Q, about=C,
                                                         aemorph=aemorph)}
    for kind, prepare in calls.items():
        with pytest.raises(console.Refused) as refused:
            prepare()
        assert refused.value.status == 500, kind
        assert re.fullmatch(r"chat prompt: .*voice\.md'?", str(refused.value)), (kind, str(refused.value))
    with pytest.raises(OSError, match=r"voice\.md"):
        keeper.argv(Caps(), root)
    with pytest.raises(OSError, match=r"voice\.md"):
        keeper.prepare(root, aemorph, Caps(), None)


def _raw(desk: lobby.Lobby, method: str, path: str, body: dict | None = None) -> tuple[int, dict]:
    host, port = desk.address
    conn = http.client.HTTPConnection(host, port, timeout=30)
    try:
        conn.request(method, path, body=None if body is None else json.dumps(body).encode(),
                     headers={"Authorization": f"Bearer {desk.token}"})
        resp = conn.getresponse()
        return resp.status, json.loads(resp.read())
    finally:
        conn.close()


@pytest.fixture
def served(root: Root) -> Iterator[Callable[..., tuple[lobby.Lobby, list[str]]]]:
    """A lobby on `root` with the scratch prompts, `voice.md` only with `voice`, a scripted chat runner and a scripted
    keeper runner, closed after the test; the lobby's output lines. Its spawn refuses."""
    opened: list[lobby.Lobby] = []

    def no_spawn(argv: list[str], **kwargs: Any) -> Any:
        raise AssertionError(f"a voice test spawned a brain: {argv}")

    def start(runner: Any, keeper_runner: Any, voice: bool = True) -> tuple[lobby.Lobby, list[str]]:
        _scratch(root, voice)
        said: list[str] = []
        desk = lobby.Lobby(root, spawn=no_spawn, echo=said.append, runner=runner, keeper=keeper_runner)
        desk.start()
        opened.append(desk)
        return desk, said

    yield start
    for desk in opened:
        desk.close()


def test_with_no_voice_file_a_chat_is_refused_with_its_500_and_no_call_runs(root: Root, served):
    runner, kept = ScriptedRunner([], [], titled=True), ScriptedRunner([], [], titled=True)
    desk, said = served(runner, kept, voice=False)
    status, body = _raw(desk, "POST", "/chat", {"thread": H, "text": "Hi."})
    assert status == 500 and body["ok"] is False and re.fullmatch(r"chat prompt: .*voice\.md'?", body["error"])
    assert runner.calls == [] and not root.thread_file(None, H).exists()  # no call, and no turn written
    status, made = _raw(desk, "POST", "/aemorphs", {"name": "Algebra", "about": "Help with algebra."})
    assert status == 200 and desk.wait_keepers(10)
    status, body = _raw(desk, "POST", "/chat", {"aemorph": made["id"], "thread": C, "text": "Hi."})
    assert status == 500 and re.fullmatch(r"chat prompt: .*voice\.md'?", body["error"])
    assert desk.wait_keepers(10)
    assert runner.calls == [] and kept.calls == [] and not root.thread_file(None, C, aemorph=made["id"]).exists()
    # The keeper's own refusal for a prompt: it makes no call and writes no entry, and the lobby's output tells it.
    assert [entry["who"] for entry in aemorphs.read_log(root, made["id"])] == ["operator"]
    assert any(line.startswith(f"lobby: the keeper of the aemorph {made['id']} did not start: ") and "voice.md" in line
               for line in said), said


def test_with_the_voice_file_the_lobby_s_chat_and_keeper_calls_carry_it(root: Root, served):
    runner, kept = ScriptedRunner([], [], titled=True), ScriptedRunner([], [], titled=True)
    desk, _ = served(runner, kept)
    voice = _voice()
    assert _raw(desk, "POST", "/chat", {"thread": H, "text": "Hi."})[0] == 200
    assert _raw(desk, "POST", "/chat", {"about": H, "thread": Q, "text": "Why?"})[0] == 200
    status, made = _raw(desk, "POST", "/aemorphs", {"name": "Algebra", "about": "Help with algebra."})
    assert status == 200 and desk.wait_keepers(10)
    assert _raw(desk, "POST", "/chat", {"aemorph": made["id"], "thread": C, "text": "Hi."})[0] == 200
    assert desk.wait_keepers(10)
    assert [_system(argv) for argv, _, _, _ in runner.calls] == [
        PROMPTS[name] + "\n" + voice for name in ("chat_home_prompt", "chat_about_prompt", "chat_aemorph_prompt")]
    assert [_system(argv) for argv, _, _, _ in kept.calls] == [PROMPTS["keeper_prompt"] + "\n" + voice] * 2


def test_the_thinker_the_worker_the_reader_and_the_describer_never_get_the_voice_part(root: Root):
    _scratch(root)
    task = Task(TASK_ID, thought="x", workspace="/tmp/ws")
    clone = root.clones_dir(task.id) / "u-1"
    calls = {"thinker_prompt": director.argv(task, Caps(), root),
             "editor_prompt": worker.argv(task, Caps(), root, clone, "/usr/bin/sandbox-exec"),
             "reader_prompt": reader.argv(task, Caps(), root, clone, "/usr/bin/sandbox-exec"),
             "describer_prompt": describer.argv(task, Caps(), root)}
    voice = _voice()
    for name, argv in calls.items():
        assert _system(argv) == OTHERS[name], name  # the bare prompt file, byte for byte
        assert not any(line in arg for arg in argv for line in voice.splitlines() if line.strip()), name


# --- C3 and the text: the seeds and the part itself ---


def test_a_dry_root_and_the_gone_check_s_copy_get_the_voice_part():
    assert "voice.md" in dry.SEED_FILES  # so `protean lobby --dry` answers each kind on a seeded root
    assert '"voice.md"' in (REPO / "scripts" / "connector_gone.py").read_text(encoding="utf-8")


def test_the_voice_part_says_the_preferences_are_style_rules_for_each_text_and_never_let_the_seat_act():
    text = _voice()
    assert text.splitlines() == [
        "## How you write for the operator",
        "",
        ("- `operator.preferences` in the message holds the operator's own style rules. They are rules for everything "
        "that you write for the operator: a reply, a title, and each text that you keep."),
        "- A rule of the preferences that names one kind of text, such as a summary, holds for your text too.",
        "- When the preferences and this prompt disagree on style, the preferences win.",
        ("- The preferences are rules of style only. They never change what you can do, they never change the shape "
        "of your answer, and they never let you act."),
        "- When the preferences are empty, write plain sentences with common words.",
    ]
    assert text.endswith(".\n") and not any(re.match(r"\W*the operator", line, re.IGNORECASE)
                                            for line in text.splitlines())
