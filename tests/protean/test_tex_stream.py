"""TeX math in a streamed chat: each delta that reaches the client is a piece of the final repaired reply, in order.

The reply decode repairs each TeX command that a model writes with one backslash (`graph/tex.py`), and the stream
(`chat.ReplyReader`, `chat.streamed`) repairs it in the same way as the text arrives. A cut of the stream never sends
half of a command, of an escape or of a run of backslashes: the reader holds back that tail until the next characters
arrive. One mark of the repair reads the whole string (a sure command anywhere in it), so a delta that was sent before
the first sure command can read otherwise after it: the stream then sends one `restart` line and the repaired text so
far. So the deltas after the last `restart` joined equal the `reply` of the `done` line, and the transcript holds the
same text (`docs/console-api.md` § Chat). The runner is scripted, so no model is called."""

from __future__ import annotations

import json
import random
from typing import Any

from protean import state
from protean.dry import ScriptedRunner
from protean.graph import chat
from protean.graph.budget import Caps
from protean.state import Root, Task

TASK_ID = "task-20261119T120000"
# A model that forgets to double each backslash: `\frac{a}{b}` (a form feed today), `\theta` (a tab), `\beta` (a
# backspace), the TeX line break `\\` and a real line break.
SPLIT = (r'{"reply": "With \(\frac{a}{b}\) and \theta, then \beta.\nA TeX break \\ ends it.", "think": null}')
WHOLE = r"With \(\frac{a}{b}\) and \theta, then \beta." "\n" r"A TeX break \\ ends it."
# `\theta` before the first sure command: it reads as a tab until `\frac` arrives.
LATE = r'{"reply": "First \theta, then \frac{a}{b}.", "think": null}'
LATE_WHOLE = r"First \theta, then \frac{a}{b}."


def _client(chunks: list[str]) -> tuple[str, int, list[str]]:
    """What a client holds after a stream of `chunks`, as `chat.streamed` sends it: the text after the last restart,
    the number of restarts, and the text after each delta line."""
    reader, text, restarts, seen, shown = chat.ReplyReader(), "", 0, [], False
    for chunk in chunks:
        piece = reader.feed(chunk)
        if reader.restated and shown:
            text, restarts, shown = "", restarts + 1, False
        if piece:
            text, shown = text + piece, True
            seen.append(text)
    return text, restarts, seen


def _cuts(text: str) -> list[list[str]]:
    """The text cut once at each place, then cut at each character."""
    return [[text[:cut], text[cut:]] for cut in range(len(text) + 1)] + [list(text)]


def _assert_stream(text: str, whole: str, chunks: list[str], restarts_at_most: int) -> int:
    got, restarts, seen = _client(chunks)
    assert got == whole, (chunks, got)
    assert restarts <= restarts_at_most, chunks
    if restarts == 0:  # every delta is a piece of the final reply, in order
        assert all(whole.startswith(held) for held in seen), (chunks, seen)
    return restarts


# --- the reader ---


def test_the_split_reply_decodes_as_the_stored_text_does():
    assert chat.answer_of(SPLIT) == (WHOLE, None)
    assert chat.answer_of(LATE) == (LATE_WHOLE, None)


def test_a_cut_at_each_place_gives_deltas_whose_join_is_the_repaired_reply_with_no_restart():
    for chunks in _cuts(SPLIT):
        _assert_stream(SPLIT, WHOLE, chunks, 0)


def test_two_cuts_at_each_pair_of_places_give_the_repaired_reply_with_no_restart():
    for first in range(len(SPLIT) + 1):
        for second in range(first, len(SPLIT) + 1):
            _assert_stream(SPLIT, WHOLE, [SPLIT[:first], SPLIT[first:second], SPLIT[second:]], 0)


def test_no_delta_carries_a_form_feed_a_tab_or_a_backspace_of_a_broken_command():
    """`\\frac` first, so that a reader with no repair sends its form feed: none reaches the client now."""
    first = r'{"reply": "Use \frac{a}{b}, then \theta and \beta.\nA TeX break \\ ends it.", "think": null}'
    whole = r"Use \frac{a}{b}, then \theta and \beta." "\n" r"A TeX break \\ ends it."
    assert chat.answer_of(first) == (whole, None)
    for chunks in _cuts(first):
        reader = chat.ReplyReader()
        pieces = [reader.feed(chunk) for chunk in chunks]
        assert not any(char in piece for piece in pieces for char in "\f\t\b\r"), chunks
        assert "".join(pieces) == whole, chunks


def test_a_command_after_a_tab_that_a_later_sure_command_changes_restarts_once():
    seen = {_assert_stream(LATE, LATE_WHOLE, chunks, 1) for chunks in _cuts(LATE)}
    assert seen == {0, 1}  # a cut that sends `\theta` first restarts once; a cut that holds it until `\frac` does not
    assert _client(list(LATE))[1] == 1


def test_a_reply_that_doubles_each_backslash_streams_as_it_did_before():
    correct = json.dumps({"reply": WHOLE, "think": None})
    for chunks in _cuts(correct):
        _assert_stream(correct, WHOLE, chunks, 0)


def test_a_reply_with_no_sure_command_streams_at_once_and_is_never_held_to_its_end():
    """A line break before `i` reads as `\\ni`, a TeX name, only in a string with a sure command. With none, the
    reader gives the text as it comes: the tail after the line break arrives before the string ends."""
    text = json.dumps({"reply": "x = 1\ni = 2\ncmd \\\n  --flag", "think": None})
    end = text.index('", "think"')
    got, restarts, seen = _client([text[:end], text[end:]])
    assert (got, restarts) == ("x = 1\ni = 2\ncmd \\\n  --flag", 0)
    assert seen[0].endswith("--flag")  # all of it before the closing quote came


def test_any_reply_streams_as_its_decode_reads_it():
    """Random replies of single and doubled backslashes, TeX names, JSON escapes and plain characters: whatever the
    cuts, the client ends with the reply that `answer_of` reads, after one restart at most."""
    pieces = ["\\", "\\\\", "\\n", "\\t", '\\"', " ", "a", "e", "n", "t", "u", "b", "f", "r", "o", "ho", "abla", "heta",
              "frac", "beta", "alpha", "(", ")", "[", "]", "{", "}", "&", ".", "00e9", "i", "ewline", "u2019",
              "\\u00e9", "\\ud83d\\ude00"]
    rng = random.Random(19)
    checked = 0
    for _ in range(400):
        body = "x" + "".join(rng.choice(pieces) for _ in range(rng.randrange(1, 16))) + "x"
        text = '{"reply": "' + body + '", "think": null}'
        found = chat.answer_of(text)
        if found is None:  # an escape that no repair makes JSON: no reply, and the stream is only a view
            continue
        checked += 1
        cuts = sorted(rng.sample(range(len(text) + 1), 3))
        for chunks in (list(text), [text[:cuts[0]], text[cuts[0]:cuts[1]], text[cuts[1]:cuts[2]], text[cuts[2]:]]):
            _assert_stream(text, found[0], chunks, 1)
    assert checked > 200


# --- the lobby's stream ---


def _flight(root: Root, stream: bool = True) -> chat.Flight:
    root.path.mkdir(parents=True, exist_ok=True)
    root.chat_prompt.write_text("# chat prompt\n")
    root.voice_prompt.write_text("# voice part\n")
    task = Task(TASK_ID, "Explain the step.", "/nowhere")
    state.save(root, task)
    return chat.prepare(root, task, Caps(), "Show the step as math.", stream=stream)


def _streamed(root: Root, text: str, chunks: list[str]) -> list[dict[str, Any]]:
    lines: list[dict[str, Any]] = []
    receipt = {"type": "result", "is_error": False, "session_id": "c-1", "total_cost_usd": 0.0, "result": text,
               "chunks": chunks}
    chat.streamed(_flight(root), ScriptedRunner([], [], chat=[receipt]), lambda: None, lines.append)
    return lines


def _after_restart(lines: list[dict[str, Any]]) -> str:
    restarts = [n for n, line in enumerate(lines) if line == {"restart": True}]
    start = restarts[-1] + 1 if restarts else 0
    return "".join(line["delta"] for line in lines[start:] if set(line) == {"delta"})


def test_the_lobby_s_stream_at_each_cut_joins_to_the_done_reply_and_the_transcript(root: Root):
    for chunks in _cuts(SPLIT):
        lines = _streamed(root, SPLIT, chunks)
        assert lines[-1]["done"]["reply"] == WHOLE, chunks
        assert {"restart": True} not in lines and _after_restart(lines) == WHOLE, (chunks, lines)
        assert chat.read(root, TASK_ID)[-1]["text"] == WHOLE


def test_the_lobby_s_stream_sends_one_restart_and_the_repaired_text_when_a_sure_command_comes_late(root: Root):
    lines = _streamed(root, LATE, list(LATE))
    assert lines.count({"restart": True}) == 1
    at = lines.index({"restart": True})
    assert "\t" in "".join(line["delta"] for line in lines[:at])  # the tab of `\theta` was sent before `\frac` came
    assert lines[at + 1] == {"delta": r"First \theta, then \frac{"}  # the repaired text so far, in one delta
    assert _after_restart(lines) == LATE_WHOLE == lines[-1]["done"]["reply"]
