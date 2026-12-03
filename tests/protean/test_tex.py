"""LaTeX math on the wire: a seat's reply is a JSON string, and a TeX command
written with one backslash must reach the stored text whole. The chat seat's turn in `chat.jsonl` and the thinker's
`standing` in `task.json` keep each command, and a correct reply decodes as `json.loads` decodes it. The runner is
scripted, so no model is called."""

from __future__ import annotations

import json
import random
import shutil
from pathlib import Path

import pytest

from protean import beat, state
from protean.dry import REPO, ScriptedRunner, make_workspace
from protean.graph import chat, director
from protean.graph.budget import Caps
from protean.runner import RunResult
from protean.state import Root, Task

# The reply of check 9b as a model writes it when it forgets to double each backslash: one backslash before each TeX
# command, a `\\` line break inside `aligned`, a real line break (`\n`), a tab (`\t`) and an escaped quote (`\"`).
BARE = (r"The step is \(\frac{a}{b}\), with \theta and \nabla f.\nThe rates are \beta and \rho, and \alpha is fixed."
        r"\tA tab, and a \"quote\".\n\[\begin{aligned} x &= 1 \\ y &= 2 \end{aligned}\]")
# What the console must get: each command whole, each real escape decoded.
WHOLE = (r"The step is \(\frac{a}{b}\), with \theta and \nabla f." "\n"
         r"The rates are \beta and \rho, and \alpha is fixed." "\t" 'A tab, and a "quote".' "\n"
         r"\[\begin{aligned} x &= 1 \\ y &= 2 \end{aligned}\]")
TASK_ID = "task-20261119T100000"


def _chat_receipt(result: str) -> dict:
    """A chat receipt as the CLI prints it, with `result` the seat's raw text."""
    return {"type": "result", "is_error": False, "session_id": "c-1", "total_cost_usd": 0.1, "result": result}


def _chatted(root: Root, result: str) -> dict:
    """One chat call on a saved session whose seat answers `result`; the seat's turn as `chat.jsonl` holds it."""
    root.path.mkdir(parents=True, exist_ok=True)
    root.chat_prompt.write_text("# chat prompt\n")
    root.voice_prompt.write_text("# voice part\n")
    task = Task(TASK_ID, "Explain the step.", "/nowhere")
    state.save(root, task)
    flight = chat.prepare(root, task, Caps(), "Show the step as math.")
    chat.call(flight, ScriptedRunner([], [], chat=[_chat_receipt(result)]))
    lines = [json.loads(line) for line in root.chat_file(TASK_ID).read_text(encoding="utf-8").splitlines()]
    assert [line["who"] for line in lines] == ["operator", "seat"]
    return lines[1]


def _answer(result: str) -> tuple[str, str | None] | None:
    return chat.decode(RunResult(0, json.dumps(_chat_receipt(result)), ""))[1]


def _standing(result: str) -> str | None:
    move, errors = director.decode_move(result, Task("t", "g", "/w"))
    assert move is not None, errors
    return move.standing


def _rest(standing_raw: str) -> str:
    """A thinker `rest` reply whose `standing` is the raw JSON string body `standing_raw`, as the model wrote it."""
    return '{"rest": true, "state": {"standing": "' + standing_raw + '", "open": []}}'


# --- check 9b: the chat seat and the thinker ---


def test_a_chat_reply_with_single_backslashes_reaches_the_transcript_with_each_command_whole(root: Root):
    seat = _chatted(root, '{"reply": "' + BARE + '", "think": null}')
    assert seat.get("error") is None, seat
    assert seat["text"] == WHOLE


def test_a_thinker_reply_with_single_backslashes_is_stored_with_each_command_whole(root: Root, tmp_path: Path):
    root.path.mkdir(parents=True, exist_ok=True)
    for prompt in ("thinker.md", "editor.md", "reader.md"):
        shutil.copy(REPO / "brain" / "protean" / prompt, root.path / prompt)
    reply = {"type": "result", "subtype": "success", "is_error": False, "session_id": "s", "total_cost_usd": 0.1,
             "result": _rest(BARE)}
    runner = ScriptedRunner([reply], [])
    task = beat.run("Explain the step.", str(make_workspace(tmp_path / "ws")), root, Caps(), runner)
    assert task.moves and task.moves[-1].kind == "rest", [move.kind for move in task.moves]
    stored = json.loads(root.task_file(task.id).read_text(encoding="utf-8"))
    assert stored["standing"] == WHOLE


@pytest.mark.parametrize("raw, whole", [
    (r"See \(\frac{a}{b}\).", r"See \(\frac{a}{b}\)."),  # \f: a form feed today
    (r"See \(\theta\).", r"See \(\theta\)."),  # \t: a tab today
    (r"See \(\nabla f\).", r"See \(\nabla f\)."),  # \n: a line break today
    (r"See \(\beta\).", r"See \(\beta\)."),  # \b: a backspace today
    (r"See \(\rho\).", r"See \(\rho\)."),  # \r: a carriage return today
    (r"See \(\alpha\).", r"See \(\alpha\)."),  # not a JSON escape: the decode fails today
    (r"Use \frac{a}{b}, \beta and \rho, then \theta and \nabla.",
     r"Use \frac{a}{b}, \beta and \rho, then \theta and \nabla."),
])
def test_each_command_with_one_backslash_decodes_whole_for_both_seats(raw: str, whole: str):
    assert _answer('{"reply": "' + raw + '", "think": null}') == (whole, None)
    assert _standing(_rest(raw)) == whole


# --- a correct reply decodes as today ---


def test_a_reply_that_already_doubles_its_backslashes_gains_no_third():
    result = json.dumps({"reply": WHOLE, "think": None})
    assert r"\\frac" in result and r"\\\\ y" in result  # each backslash doubled, the line break as four
    assert _answer(result) == (WHOLE, None)
    assert _standing(json.dumps({"rest": True, "state": {"standing": WHOLE, "open": []}})) == WHOLE


def test_a_reply_with_no_backslash_decodes_byte_identical_to_today():
    for reply in ("Plain prose, no math.", "It says 'add b.txt' and stops.", "a.txt is in. b.txt waits {o1}.",
                  "café, naïve, 日本 and a smile \U0001F600"):
        result = json.dumps({"reply": reply, "think": None}, ensure_ascii=False)
        assert "\\" not in result
        assert _answer(result) == (reply, None)
        rest = json.dumps({"rest": True, "state": {"standing": reply, "open": []}}, ensure_ascii=False)
        assert _standing(rest) == reply


def test_each_real_json_escape_decodes_as_today():
    """A line break, a tab, a quote, a doubled backslash, a solidus, a `\\uXXXX` escape and its surrogate pair, and a
    control character that no TeX name follows."""
    raw = r"one\ntwo\tthree \"four\" \\ five \/ six é 😀 \b \f7 \r\n end"
    loaded = json.loads('"' + raw + '"').strip()
    assert _answer('{"reply": "' + raw + '", "think": null}') == (loaded, None)
    assert _standing(_rest(raw)) == loaded


def test_a_line_break_before_a_word_that_is_no_command_stays_a_line_break():
    """`\\new` is no TeX name, so it stays a line break and `ew`, as today. A reply with no other bare command keeps
    `\\ne`, `\\ni` and `\\nless` as line breaks and `\\to` as a tab, though each is a TeX name."""
    raw = r"First line\new line\ne.g. this\ni.e. that\tTo do: \nless\to do"
    loaded = json.loads('"' + raw + '"')
    assert _answer('{"reply": "' + raw + '", "think": null}') == (loaded, None)
    assert _standing(_rest(raw)) == loaded


def test_any_correct_reply_without_a_backspace_form_feed_or_carriage_return_decodes_as_json_loads_does():
    """Random strings of letters, backslashes, line breaks, tabs, quotes and TeX's own characters: as `json.dumps`
    writes them, both decodes give back the string, stripped."""
    pieces = ["\\", "\\\\", "\n", "\t", '"', " ", "a", "e", "n", "t", "u", "b", "f", "r", "ho", "abla", "heta", "frac",
              "beta", "alpha", "(", ")", "[", "]", "{", "}", "&", "$", "00e9", "i", "ewline", "u2019"]
    rng = random.Random(9)
    for _ in range(2000):
        text = "x" + "".join(rng.choice(pieces) for _ in range(rng.randrange(1, 14))) + "x"
        assert _answer(json.dumps({"reply": text, "think": None})) == (text, None), text
        assert _standing(json.dumps({"rest": True, "state": {"standing": text, "open": []}})) == text, text


def test_a_text_whose_every_backslash_is_doubled_is_read_once_more_and_another_text_stays():
    """The paid check of 2026-12-01: a keeper that kept a text of the message wrote each backslash four times in its
    JSON answer, so the stored memory held `\\\\(x\\\\sqrt{2}\\\\)` and no formula could be set. `tex.halved` reads
    such a text once more: each run of backslashes has an even length, and the text holds a doubled math opener."""
    from protean.graph import tex

    doubled = "Focus.\n- \\\\(x\\\\sqrt{x^2+1}\\\\,dx\\\\) and \\\\[\\\\frac{1}{3}\\\\] [[a1000000-0001#2]]\n"
    whole = "Focus.\n- \\(x\\sqrt{x^2+1}\\,dx\\) and \\[\\frac{1}{3}\\] [[a1000000-0001#2]]\n"
    assert tex.halved(doubled) == whole
    assert tex.halved(whole) == whole  # a correct text stays
    # A line break of TeX (`\\`) beside a command with one backslash: the text is not doubled, and it stays.
    rows = "\\[\\begin{aligned} x &= 1 \\\\ y &= 2 \\end{aligned}\\]"
    assert tex.halved(rows) == rows
    # Each run is even, but no math opener is doubled: a path of another system, or plain text. It stays.
    assert tex.halved("C:\\\\Users\\\\x and a\\\\b") == "C:\\\\Users\\\\x and a\\\\b"
    assert tex.halved("No backslash at all.") == "No backslash at all."
    # Four backslashes that were written eight times come back as four: one reading, not two.
    assert tex.halved("\\\\(a \\\\\\\\ b\\\\)") == "\\(a \\\\ b\\)"
