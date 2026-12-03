"""The text copy of a PDF document of an aemorph (`graph/pdftext.py`; `Root.aemorph_text_dir` and
`Root.aemorph_text_file` in `state.py`; `text` in `files.home_view` with no thread; `upload`, `files_page`,
`remove_file`, `_document`, `_copy_text` and `_drop_text` in `graph/lobby.py`; `brain/protean/chat-aemorph.md`),
`docs/console-api.md` § Files, § Aemorphs and § Chat.

When an upload to the documents of an aemorph stores a file of the kind `pdf`, the lobby takes the text of each page
with `pypdf` and writes one UTF-8 file, `text/<file id>.txt`, in the folder of the aemorph. A line `[page N]` starts
each page. The copy is not a document: it has no id, no line in the index and no part in a limit, and no route lists
or serves it. These tests prove: the PDF of the helper reads back in `pypdf`; an upload of a PDF with text writes the
copy, the wire says `text` true, and the message carries the path inside the folder of the aemorph; a PDF with no
text, a broken PDF, a PDF that raises and a PDF with a password keep the document and write no copy; a page that
raises is skipped; the wall cuts a copy, read on the injected clock; a link at the place of the folder of the copies
is refused; a removal deletes the copy, and a copy that cannot be deleted does not fail the removal; the copy never
counts and no route serves it; a document that is not a PDF and a PDF in each other store get no copy and no new key;
the lobby's file lock of the documents holds the copy and its removal; the lines of the prompt. Each runner is
injected, so no model is called; a test waits with `Lobby.wait_keepers` or an event, never for a fixed time."""

from __future__ import annotations

import http.client
import io
import json
import os
import re
import threading
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any, Self
from urllib.parse import quote

import pypdf
import pytest

from protean.dry import REPO, ScriptedRunner
from protean.graph import chat, files, lobby, pdftext
from protean.graph.budget import load_caps
from protean.runner import RunResult
from protean.state import Root, Task, save

C = "c0000000-0001"  # chats of an aemorph, ids as a client makes them
D = "d0000000-0002"
H = "h0000000-0003"  # a thread of the chat home
TASK_ID = "task-20261202T120000"
DOCUMENT_KEYS = ["id", "name", "path", "bytes", "kind", "text"]  # a document in the message of a chat of the aemorph
FILE_KEYS = ["id", "name", "path", "bytes", "kind"]  # a file of a chat in its message, as before
WIRE_KEYS = ["id", "name", "bytes", "kind", "sha256", "when"]  # a file on the wire, as before
NOTES = b"Signals 2, lecture 4: the Laplace transform of a step is 1/s.\n"
PNG = b"\x89PNG\r\n\x1a\n" + b"\x00" * 24
BROKEN = b"%PDF-1.7\n" + bytes(range(256)) + b"\n%%EOF\n"  # the kind `pdf`, and no PDF that `pypdf` reads


def pdf(*pages: str | None) -> bytes:
    """The bytes of a minimal PDF, made by hand: one page for each item of `pages`, with that one line of text in the
    standard font Helvetica (`BT /F1 12 Tf 72 720 Td (<words>) Tj ET`), or a blank page for None. The words hold no
    parenthesis and no backslash."""
    count = len(pages)
    kids = " ".join(f"{4 + 2 * n} 0 R" for n in range(count))
    objects = [b"<< /Type /Catalog /Pages 2 0 R >>",
               f"<< /Type /Pages /Kids [{kids}] /Count {count} >>".encode(),
               b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    for n, words in enumerate(pages):
        stream = b"" if words is None else f"BT /F1 12 Tf 72 720 Td ({words}) Tj ET".encode()
        objects.append(f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> "
                       f"/Contents {5 + 2 * n} 0 R >>".encode())
        objects.append(b"<< /Length %d >>\nstream\n" % len(stream) + stream + b"\nendstream")
    out = bytearray(b"%PDF-1.4\n")
    offsets = []
    for number, body in enumerate(objects, start=1):
        offsets.append(len(out))
        out += f"{number} 0 obj\n".encode() + body + b"\nendobj\n"
    xref = len(out)
    out += f"xref\n0 {len(objects) + 1}\n".encode() + b"0000000000 65535 f \n"
    out += b"".join(f"{offset:010d} 00000 n \n".encode() for offset in offsets)
    out += f"trailer\n<< /Size {len(objects) + 1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode()
    return bytes(out)


def locked(data: bytes, user: str = "secret") -> bytes:
    """`data` with a password (`user`, and the owner's `owner`), in RC4 of 128 bits, which `pypdf` writes and reads
    with no other package. An empty `user` makes a PDF that opens with no password."""
    writer = pypdf.PdfWriter(clone_from=pypdf.PdfReader(io.BytesIO(data)))
    writer.encrypt(user_password=user, owner_password="owner", algorithm="RC4-128")
    out = io.BytesIO()
    writer.write(out)
    return out.getvalue()


STEP = "The Laplace transform of a step is 1 over s."
RAMP = "The transform of a ramp is 1 over s squared."
LECTURE = pdf(STEP, RAMP)
COPY = f"[page 1]\n{STEP}\n\n[page 2]\n{RAMP}\n\n"  # the text copy of LECTURE


def _nulls(argv: list[str], stdin: str | None, cwd: Path, timeout: int) -> RunResult:
    """A keeper's answer of two nulls at $0.01: no text changes."""
    return RunResult(0, json.dumps({"type": "result", "is_error": False, "session_id": "k-1", "total_cost_usd": 0.01,
                                    "result": json.dumps({"instructions": None, "memory": None, "why": "No change."})}),
                     "")


@pytest.fixture
def served(root: Root) -> Iterator[Callable[..., lobby.Lobby]]:
    """A lobby on `root` with the chat prompts, the keeper's prompt and the voice part, `config.json` as `config`
    gives it (none: no file), the chat runner `runner` (a `ScriptedRunner` by default), the keeper `_nulls`, and the
    lobby's lines into `said` when it is given; closed after the test. Its spawn refuses."""
    opened: list[lobby.Lobby] = []

    def no_spawn(argv: list[str], **kwargs: Any) -> Any:
        raise AssertionError(f"a text copy test spawned a brain: {argv}")

    def start(runner: Any = None, config: dict | None = None, said: list[str] | None = None) -> lobby.Lobby:
        root.path.mkdir(parents=True, exist_ok=True)
        for prompt in (root.chat_prompt, root.chat_home_prompt, root.chat_about_prompt, root.chat_aemorph_prompt):
            prompt.write_text("# chat prompt\n")
        root.keeper_prompt.write_text("# keeper prompt\n")
        root.voice_prompt.write_text("# voice part\n")
        if config is not None:
            root.config_file.write_text(json.dumps(config))
        desk = lobby.Lobby(root, spawn=no_spawn, echo=(lambda _: None) if said is None else said.append,
                           runner=ScriptedRunner([], []) if runner is None else runner, keeper=_nulls)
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


def _upload(desk: lobby.Lobby, query: str, data: bytes) -> tuple[int, dict]:
    status, _, raw = _raw(desk, "POST", f"/files?{query}", data)
    return status, json.loads(raw)


def _add(desk: lobby.Lobby, aemorph: str, name: str, data: bytes) -> dict:
    """One upload of a document that answers `200`: the file as the answer gives it."""
    status, body = _upload(desk, f"aemorph={aemorph}&name={quote(name, safe='')}", data)
    assert status == 200, body
    return body["file"]


def _listed(desk: lobby.Lobby, aemorph: str) -> dict:
    status, body = _json(desk, "GET", f"/files?aemorph={aemorph}")
    assert status == 200, body
    return body


def _remove(desk: lobby.Lobby, aemorph: str, file_id: str) -> tuple[int, dict]:
    return _json(desk, "POST", "/files/remove", {"aemorph": aemorph, "id": file_id})


def _make(desk: lobby.Lobby) -> str:
    """One `POST /aemorphs` that answers `200`, then the wait for its keeper; the aemorph's id."""
    status, body = _json(desk, "POST", "/aemorphs", {"name": "Signals 2", "about": "Help me with Signals 2."})
    assert status == 200, body
    assert desk.wait_keepers(10)
    return body["id"]


def _send(desk: lobby.Lobby, aemorph: str, text: str, thread: str = C) -> tuple[int, dict]:
    """One plain `POST /chat` in a chat of the aemorph; its keeper call has ended when this returns."""
    answer = _json(desk, "POST", "/chat", {"aemorph": aemorph, "thread": thread, "text": text})
    assert desk.wait_keepers(10)
    return answer


def _documents(desk: lobby.Lobby, runner: ScriptedRunner, aemorph: str, thread: str = C) -> list[dict]:
    """`documents` of the message of one send in a chat of the aemorph."""
    assert _send(desk, aemorph, "What do my notes say?", thread)[0] == 200
    return json.loads(runner.calls[-1][1])["documents"]


def _copy(root: Root, aemorph: str, file_id: str) -> str:
    return root.aemorph_text_file(aemorph, file_id).read_text(encoding="utf-8")


# --- the PDF of the helper ---


def test_the_helper_builds_a_pdf_whose_words_pypdf_reads_back():
    data = pdf("alpha words", None, "gamma words")
    assert data.startswith(b"%PDF") and files.kind_of(data) == "pdf"
    reader = pypdf.PdfReader(io.BytesIO(data))
    assert not reader.is_encrypted
    assert [page.extract_text() for page in reader.pages] == ["alpha words", "", "gamma words"]
    closed = pypdf.PdfReader(io.BytesIO(locked(data)))
    assert closed.is_encrypted and closed.decrypt("") == pypdf.PasswordType.NOT_DECRYPTED
    assert closed.decrypt("secret") != pypdf.PasswordType.NOT_DECRYPTED
    assert closed.pages[0].extract_text() == "alpha words"


# --- check 1: the copy, the wire and the message ---


def test_an_upload_of_a_pdf_with_text_writes_its_copy_and_the_wire_and_the_message_carry_it(root: Root, served):
    runner = ScriptedRunner([], [])
    desk = served(runner)
    aemorph = _make(desk)
    folder = root.aemorph_dir(aemorph)
    before = set(os.listdir(folder))
    status, body = _upload(desk, f"aemorph={aemorph}&name={quote('lecture 4.pdf')}", LECTURE)
    assert status == 200 and list(body) == ["file"] and list(body["file"]) == WIRE_KEYS + ["text"]
    answer = body["file"]
    assert (answer["id"], answer["kind"], answer["bytes"], answer["text"]) == ("f1", "pdf", len(LECTURE), True)
    assert set(os.listdir(folder)) - before == {"files", "files.jsonl", "text"}
    assert root.aemorph_text_dir(aemorph) == folder / "text"
    assert root.aemorph_text_file(aemorph, "f1") == folder / "text" / "f1.txt"
    assert os.listdir(folder / "text") == ["f1.txt"]  # the copy alone: no temp file stays
    assert (folder / "text" / "f1.txt").read_bytes() == COPY.encode("utf-8")
    assert os.listdir(folder / "files") == ["f1-lecture_4.pdf"]
    assert (folder / "files" / "f1-lecture_4.pdf").read_bytes() == LECTURE  # the document is the bytes as sent
    assert _listed(desk, aemorph)["files"] == [answer]
    argv = chat.argv(load_caps(root), root, 0.0, chat.aemorph_folder(root, aemorph), aemorph=True)
    documents = _documents(desk, runner, aemorph)
    assert runner.calls[-1][0] == argv  # the argv does not change
    home = chat.aemorph_folder(root, aemorph)
    assert documents == [{"id": "f1", "name": "lecture 4.pdf", "path": str(home / "files" / "f1-lecture_4.pdf"),
                          "bytes": len(LECTURE), "kind": "pdf", "text": str(home / "text" / "f1.txt")}]
    assert list(documents[0]) == DOCUMENT_KEYS and documents == files.home_view(root, None, aemorph)
    copy = Path(documents[0]["text"])
    assert copy.is_absolute() and copy.is_relative_to(home)  # inside the one Read rule of the seat
    assert copy.read_text(encoding="utf-8") == COPY
    assert _documents(desk, runner, aemorph, D) == documents  # each chat of the aemorph gets the same path


def test_the_copy_puts_a_page_line_before_each_page_and_one_empty_line_after_it():
    assert pdftext.text_of(pdf("one", None, "three")) == "[page 1]\none\n\n[page 2]\n\n[page 3]\nthree\n\n"
    assert pdftext.text_of(pdf("only")) == "[page 1]\nonly\n\n"
    assert pdftext.WALL_SECONDS == 20


# --- check 2: no text, a broken PDF, a password, a page that raises, the wall ---


def test_a_pdf_with_no_text_a_broken_pdf_and_a_pdf_with_a_password_keep_the_document_and_write_no_copy(root: Root,
                                                                                                      served):
    runner = ScriptedRunner([], [])
    desk = served(runner)
    aemorph = _make(desk)
    samples = {"scan.pdf": pdf(None, None), "broken.pdf": BROKEN, "locked.pdf": locked(LECTURE)}
    for name, data in samples.items():
        status, body = _upload(desk, f"aemorph={aemorph}&name={name}", data)
        assert status == 200 and list(body["file"]) == WIRE_KEYS + ["text"], body
        assert (body["file"]["kind"], body["file"]["text"]) == ("pdf", False)
    listed = _listed(desk, aemorph)["files"]
    assert [(entry["name"], entry["text"]) for entry in listed] == [(name, False) for name in samples]
    for entry, data in zip(listed, samples.values()):
        assert _raw(desk, "GET", f"/files/content?aemorph={aemorph}&id={entry['id']}")[2] == data  # kept whole
    assert not root.aemorph_text_dir(aemorph).exists()
    documents = _documents(desk, runner, aemorph)
    assert [(entry["name"], entry["text"]) for entry in documents] == [(name, None) for name in samples]
    assert all(list(entry) == DOCUMENT_KEYS for entry in documents)
    assert pdftext.text_of(pdf(None, None)) is None and pdftext.text_of(BROKEN) is None
    assert pdftext.text_of(locked(LECTURE)) is None and pdftext.text_of(b"") is None


def test_a_pdf_that_opens_with_no_password_gets_its_copy(root: Root, served):
    desk = served()
    aemorph = _make(desk)
    assert _add(desk, aemorph, "restricted.pdf", locked(LECTURE, user=""))["text"] is True  # an owner password only
    assert _copy(root, aemorph, "f1") == COPY


def test_a_pdf_that_pypdf_refuses_with_any_error_keeps_the_document_and_writes_no_copy(
        root: Root, served, monkeypatch: pytest.MonkeyPatch):
    desk = served()
    aemorph = _make(desk)

    class Refusing:
        def __init__(self, *args: Any, **kwargs: Any) -> None:
            raise RuntimeError("not an error of pypdf")

    monkeypatch.setattr(pypdf, "PdfReader", Refusing)
    assert pdftext.text_of(LECTURE) is None
    answer = _add(desk, aemorph, "lecture.pdf", LECTURE)
    assert answer["text"] is False and _listed(desk, aemorph)["files"] == [answer]
    assert not root.aemorph_text_dir(aemorph).exists()


def test_a_page_that_raises_is_skipped_with_its_page_line_and_no_text(root: Root, served,
                                                                      monkeypatch: pytest.MonkeyPatch):
    real = pypdf.PageObject.extract_text

    def flaky(self: pypdf.PageObject, *args: Any, **kwargs: Any) -> str:
        words = real(self, *args, **kwargs)
        if "boom" in words:
            raise ValueError("a page that pypdf cannot read")
        return words

    monkeypatch.setattr(pypdf.PageObject, "extract_text", flaky)
    assert pdftext.text_of(pdf("first page", "boom", "third page")) == (
        "[page 1]\nfirst page\n\n[page 2]\n\n[page 3]\nthird page\n\n")
    assert pdftext.text_of(pdf("boom", "boom")) is None  # no page gave text: no copy
    desk = served()
    aemorph = _make(desk)
    assert _add(desk, aemorph, "lecture.pdf", pdf("first page", "boom"))["text"] is True
    assert _copy(root, aemorph, "f1") == "[page 1]\nfirst page\n\n[page 2]\n\n"


def test_a_copy_that_the_wall_cuts_keeps_its_pages_so_far_and_ends_with_the_cut_line(
        root: Root, served, monkeypatch: pytest.MonkeyPatch):
    reads: list[float] = []
    times = [0.0, 5.0, 25.0]  # the start, before page 2, before page 3: past the wall of 20 seconds

    def clock() -> float:
        reads.append(times[min(len(reads), len(times) - 1)])
        return reads[-1]

    monkeypatch.setattr(pdftext, "clock", clock)
    desk = served()
    aemorph = _make(desk)
    answer = _add(desk, aemorph, "long.pdf", pdf("alpha", "beta", "gamma"))
    assert answer["text"] is True and _listed(desk, aemorph)["files"] == [answer]
    assert _copy(root, aemorph, "f1") == (
        "[page 1]\nalpha\n\n[page 2]\nbeta\n\n[cut after page 2 of 3: the wall of 20 seconds]\n")
    assert reads == times  # the clock is read at the start and between pages, never inside a page
    reads.clear()
    times[:] = [0.0, 19.0]  # under the wall: the copy is whole
    assert pdftext.text_of(pdf("alpha", "beta")) == "[page 1]\nalpha\n\n[page 2]\nbeta\n\n"


def test_a_link_at_the_place_of_the_folder_of_the_copies_is_refused_and_the_upload_keeps_the_document(
        root: Root, served, tmp_path: Path):
    said: list[str] = []
    desk = served(said=said)
    aemorph = _make(desk)
    outside = tmp_path / "outside"
    outside.mkdir()
    root.aemorph_text_dir(aemorph).symlink_to(outside, target_is_directory=True)
    answer = _add(desk, aemorph, "lecture.pdf", LECTURE)
    assert answer["text"] is False and _listed(desk, aemorph)["files"] == [answer]
    assert list(outside.iterdir()) == []  # nothing is written through the link
    assert any(f"the text copy of f1 of the aemorph {aemorph} could not be written" in line for line in said), said
    (outside / "f1.txt").write_text(COPY)  # a copy behind a link is never shown
    assert _listed(desk, aemorph)["files"][0]["text"] is False
    assert files.home_view(root, None, aemorph)[0]["text"] is None


# --- check 3: a removal ---


def test_a_removal_deletes_the_copy_and_the_list_and_the_next_message_have_neither(root: Root, served):
    runner = ScriptedRunner([], [])
    desk = served(runner)
    aemorph = _make(desk)
    _add(desk, aemorph, "a.pdf", LECTURE)
    second = _add(desk, aemorph, "b.pdf", pdf("The second document."))
    first_copy = root.aemorph_text_file(aemorph, "f1")
    listed = _documents(desk, runner, aemorph)
    assert [entry["text"] for entry in listed] == [str(first_copy.absolute()),
                                                   str(root.aemorph_text_file(aemorph, "f2").absolute())]
    status, removed = _remove(desk, aemorph, "f1")
    assert status == 200 and list(removed) == ["removed"] and removed["removed"]["id"] == "f1"
    assert not os.path.lexists(first_copy) and not os.path.lexists(listed[0]["path"])
    assert os.listdir(root.aemorph_text_dir(aemorph)) == ["f2.txt"]
    assert _listed(desk, aemorph)["files"] == [second]
    assert _documents(desk, runner, aemorph) == [listed[1]]
    assert _documents(desk, runner, aemorph, D) == [listed[1]]
    assert _remove(desk, aemorph, "f1") == (404, {"ok": False, "error": f"aemorph {aemorph} has no file f1"})


def test_a_copy_that_cannot_be_deleted_does_not_fail_the_removal_and_the_lobby_says_why(root: Root, served,
                                                                                       tmp_path: Path):
    said: list[str] = []
    desk = served(said=said)
    aemorph = _make(desk)
    _add(desk, aemorph, "a.pdf", LECTURE)
    kept = tmp_path / "kept"
    root.aemorph_text_dir(aemorph).rename(kept)
    root.aemorph_text_dir(aemorph).symlink_to(kept, target_is_directory=True)  # the copy is not deleted through it
    status, removed = _remove(desk, aemorph, "f1")
    assert status == 200 and removed["removed"]["id"] == "f1"
    assert _listed(desk, aemorph)["files"] == [] and os.listdir(root.files_dir(None, None, aemorph)) == []
    assert (kept / "f1.txt").read_text(encoding="utf-8") == COPY
    assert any(f"the text copy of f1 of the aemorph {aemorph} could not be deleted" in line for line in said), said


def test_a_removal_whose_bytes_cannot_be_deleted_still_deletes_the_copy(root: Root, served):
    desk = served()
    aemorph = _make(desk)
    _add(desk, aemorph, "a.pdf", LECTURE)
    folder = root.files_dir(None, None, aemorph)
    os.chmod(folder, 0o500)  # the bytes of the document cannot be deleted
    try:
        status, body = _remove(desk, aemorph, "f1")
    finally:
        os.chmod(folder, 0o700)
    assert status == 500 and "removed from the index" in body["error"], body
    assert _listed(desk, aemorph)["files"] == []  # the removal line is the truth: the document is gone
    assert not root.aemorph_text_file(aemorph, "f1").exists()  # so its copy went with it


# --- check 4: the copy never counts, and no route serves it ---


def test_the_copy_never_counts_in_a_limit_and_no_files_route_lists_or_serves_it(root: Root, served):
    first, second = LECTURE, pdf("The second document.")
    desk = served(config={"files_max": 3, "files_max_bytes": len(first) + len(second) + 1})
    aemorph = _make(desk)
    _add(desk, aemorph, "a.pdf", first)
    _add(desk, aemorph, "b.pdf", second)
    copies = [root.aemorph_text_file(aemorph, fid) for fid in ("f1", "f2")]
    assert all(copy.stat().st_size > 1 for copy in copies)
    with_copies = _listed(desk, aemorph)
    assert with_copies["bytes"] == len(first) + len(second)
    assert (with_copies["max_files"], with_copies["max_bytes"]) == (3, len(first) + len(second) + 1)
    for copy in copies:  # the same list with no copy, but for `text`
        copy.unlink()
    without = _listed(desk, aemorph)
    assert [entry["text"] for entry in without["files"]] == [False, False]
    assert {**without, "files": [{**entry, "text": True} for entry in without["files"]]} == with_copies
    assert _remove(desk, aemorph, "f1")[0] == 200
    assert _add(desk, aemorph, "a.pdf", first)["text"] is True  # f3, with a copy again
    held = len(first) + len(second)
    assert _listed(desk, aemorph)["bytes"] == held
    assert sum(path.stat().st_size for path in root.aemorph_text_dir(aemorph).iterdir()) > 1
    assert _add(desk, aemorph, "c.md", b"x")["id"] == "f4"  # the one byte that is left: the copies hold none of it
    assert _listed(desk, aemorph)["bytes"] == held + 1
    assert _upload(desk, f"aemorph={aemorph}&name=d.md", b"x") == (
        409, {"ok": False, "error": f"aemorph {aemorph} has 3 files"})
    index = [json.loads(line) for line in root.files_index(None, None, aemorph).read_text().splitlines()]
    assert [line["id"] for line in index] == ["f1", "f2", "f1", "f3", "f4"]  # the removal line of f1 before f3
    assert not any(".txt" in json.dumps(line) for line in index)
    assert sorted(os.listdir(root.files_dir(None, None, aemorph))) == ["f2-b.pdf", "f3-a.pdf", "f4-c.md"]
    for asked in ("f3.txt", "text/f3.txt", "text", "f3"):
        status, _, raw = _raw(desk, "GET", f"/files/content?aemorph={aemorph}&id={quote(asked, safe='')}")
        if asked == "f3":
            assert (status, raw) == (200, first)  # the document's own bytes, never its copy
        else:
            assert (status, json.loads(raw)) == (404, {"ok": False, "error": f"aemorph {aemorph} has no file {asked}"})
    assert [entry["id"] for entry in _listed(desk, aemorph)["files"]] == ["f2", "f3", "f4"]
    assert _remove(desk, aemorph, "f3.txt") == (404, {"ok": False, "error": f"aemorph {aemorph} has no file f3.txt"})
    assert root.aemorph_text_file(aemorph, "f3").exists()


def test_twenty_pdfs_with_their_copies_fill_the_limit_of_twenty_files(root: Root, served):
    desk = served()
    aemorph = _make(desk)
    sent = [pdf(f"The page of document {n}.") for n in range(1, 21)]
    for n, data in enumerate(sent, start=1):
        assert _add(desk, aemorph, f"d{n}.pdf", data)["text"] is True
    assert len(os.listdir(root.aemorph_text_dir(aemorph))) == 20
    listed = _listed(desk, aemorph)
    assert (len(listed["files"]), listed["bytes"], listed["max_files"]) == (20, sum(map(len, sent)), 20)
    assert _upload(desk, f"aemorph={aemorph}&name=d21.pdf", sent[0]) == (
        409, {"ok": False, "error": f"aemorph {aemorph} has 20 files"})
    assert len(os.listdir(root.aemorph_text_dir(aemorph))) == 20


# --- check 5: no copy and no new key beyond `text` null ---


def test_a_document_that_is_not_a_pdf_has_text_null_in_the_message_and_no_text_key_on_the_wire(root: Root, served):
    runner = ScriptedRunner([], [])
    desk = served(runner)
    aemorph = _make(desk)
    for name, data in (("notes.md", NOTES), ("figure.png", PNG), ("blob.bin", b"\x00\x01\x02")):
        answer = _add(desk, aemorph, name, data)
        assert list(answer) == WIRE_KEYS and answer["kind"] != "pdf"
    assert all(list(entry) == WIRE_KEYS for entry in _listed(desk, aemorph)["files"])
    assert not root.aemorph_text_dir(aemorph).exists()
    root.aemorph_text_dir(aemorph).mkdir()
    root.aemorph_text_file(aemorph, "f1").write_text("[page 1]\nnot a copy\n\n")  # a file there is not a copy of f1
    documents = _documents(desk, runner, aemorph)
    assert [(entry["kind"], entry["text"]) for entry in documents] == [("text", None), ("image", None),
                                                                        ("other", None)]
    assert all(list(entry) == DOCUMENT_KEYS for entry in documents)
    assert all(list(entry) == WIRE_KEYS for entry in _listed(desk, aemorph)["files"])


def test_a_pdf_in_a_chat_of_the_aemorph_in_a_thread_of_the_chat_home_in_a_session_and_staged_gets_no_copy(
        root: Root, served):
    runner = ScriptedRunner([], [])
    desk = served(runner)
    aemorph = _make(desk)
    save(root, Task(TASK_ID, thought="Read the brief.", workspace="/nowhere", created="2026-12-02T12:00:00+00:00"))
    for query in (f"aemorph={aemorph}&thread={C}", f"thread={H}", f"task={TASK_ID}"):
        status, body = _upload(desk, f"{query}&name=lecture.pdf", LECTURE)
        assert status == 200 and list(body["file"]) == WIRE_KEYS and body["file"]["kind"] == "pdf", query
        status, listed = _json(desk, "GET", f"/files?{query}")
        assert status == 200 and [list(entry) for entry in listed["files"]] == [WIRE_KEYS], query
    status, staged = _upload(desk, "name=lecture.pdf", LECTURE)
    assert status == 200 and list(staged["file"]) == WIRE_KEYS
    assert _send(desk, aemorph, "What is in my file?")[0] == 200
    message = json.loads(runner.calls[-1][1])
    assert message["documents"] == [] and [list(entry) for entry in message["files"]] == [FILE_KEYS]
    assert [list(entry) for entry in files.home_view(root, H)] == [FILE_KEYS]
    assert not root.aemorph_text_dir(aemorph).exists()
    assert [path for path in root.path.rglob("*") if path.name == "text" or path.suffix == ".txt"] == []


# --- item 7: the lock of the documents ---


def test_the_copy_is_made_and_deleted_under_the_file_lock_of_the_documents_and_after_the_bytes_go(
        root: Root, served, monkeypatch: pytest.MonkeyPatch):
    desk = served()
    aemorph = _make(desk)
    key = lobby._store_key(None, None, aemorph)
    seen: list[tuple[Any, ...]] = []
    made, dropped = pdftext.make, pdftext.remove

    def make(*args: Any) -> bool:
        seen.append(("make", desk._file_lock(key).locked(), files.ids(root, None, None, aemorph)))
        return made(*args)

    def remove(*args: Any) -> None:
        seen.append(("remove", desk._file_lock(key).locked(), files.ids(root, None, None, aemorph),
                     os.listdir(root.files_dir(None, None, aemorph))))
        dropped(*args)

    monkeypatch.setattr(pdftext, "make", make)
    monkeypatch.setattr(pdftext, "remove", remove)
    assert _add(desk, aemorph, "a.pdf", LECTURE)["text"] is True
    assert _remove(desk, aemorph, "f1")[0] == 200
    assert seen == [("make", True, {"f1"}), ("remove", True, set(), [])]  # the index line and the bytes first
    assert os.listdir(root.aemorph_text_dir(aemorph)) == []


class Watched:
    """A file lock of the lobby that says when a second request waits for it (`waits`)."""

    def __init__(self) -> None:
        self.lock, self.waits = threading.Lock(), threading.Event()

    def __enter__(self) -> Self:
        if not self.lock.acquire(blocking=False):
            self.waits.set()
            self.lock.acquire()
        return self

    def __exit__(self, *exc: object) -> None:
        self.lock.release()

    def locked(self) -> bool:
        return self.lock.locked()


def test_an_upload_and_a_removal_at_one_time_leave_no_copy_without_its_document(root: Root, served,
                                                                                monkeypatch: pytest.MonkeyPatch):
    desk = served()
    aemorph = _make(desk)
    watched = Watched()
    desk._filing[lobby._store_key(None, None, aemorph)] = watched  # type: ignore[assignment]
    entered, release = threading.Event(), threading.Event()
    real = pdftext.text_of

    def slow(data: bytes) -> str | None:
        entered.set()
        assert release.wait(10), "the test never released the copy"
        return real(data)

    monkeypatch.setattr(pdftext, "text_of", slow)
    got: dict[str, tuple[int, dict]] = {}
    upload = threading.Thread(target=lambda: got.update(upload=_upload(desk, f"aemorph={aemorph}&name=a.pdf",
                                                                       LECTURE)))
    removal = threading.Thread(target=lambda: got.update(removal=_remove(desk, aemorph, "f1")))
    upload.start()
    try:
        assert entered.wait(10)  # the document is in the index, and its copy is not written yet
        assert files.ids(root, None, None, aemorph) == {"f1"}
        removal.start()
        assert watched.waits.wait(10)  # the removal waits for the upload's lock
    finally:
        release.set()
    upload.join(30)
    removal.join(30)
    assert got["upload"][0] == 200 and got["upload"][1]["file"]["text"] is True
    assert got["removal"][0] == 200 and got["removal"][1]["removed"]["id"] == "f1"
    assert _listed(desk, aemorph)["files"] == []
    assert os.listdir(root.aemorph_text_dir(aemorph)) == []  # no copy without its document


# --- item 8: the prompt ---


def test_the_chat_aemorph_prompt_tells_the_seat_to_search_the_text_copy():
    text = (REPO / "brain" / "protean" / "chat-aemorph.md").read_text(encoding="utf-8")
    lines = text.splitlines()
    key = ("- `documents`: the documents of the aemorph, which the operator gave to each of its chats, oldest first. "
           "Each has its `id`, its `name`, its `path`, its size in `bytes`, its `kind` (`pdf`, `image`, `text` or "
           "`other`) and `text`: the path of a text copy of a document of the kind `pdf`, or null when the document "
           "has none. The list is empty when the aemorph has no document.")
    chats = next(n for n, line in enumerate(lines) if line.startswith("- `chats`:"))
    assert lines[chats + 1] == key
    pages = [
        ("- In a document of the kind `text`, use Grep on its `path` to find the place. Then use Read with a line "
        "offset to read that part."),
        ("- A document of the kind `pdf` has no lines for Grep. When its `text` is not null, search the text copy: use "
        "Grep on the path in `text` to find the place, then use Read with a line offset to read that part. A line "
        "`[page N]` in the text copy starts page N of the PDF."),
        ("- Read pages of the PDF itself only for what the text copy cannot give: a figure, a formula that the text "
        "copy does not hold whole, or a PDF with `text` null. Use Read with a range of pages, and read only the pages "
        "that the question needs."),
        "- Do not read a document when `ask` does not need it."]
    start = lines.index(pages[0])
    assert lines[start:start + len(pages)] == pages
    assert lines.index("## The documents") < start < lines.index("## The answer")
    for gone in (("Each has its `id`, its `name`, its `path`, its size in `bytes` and its `kind` (`pdf`, `image`, "
                 "`text` or `other`). The list is empty when the aemorph has no document."),
                 ("- A document of the kind `pdf` has no lines for Grep. Use Read with a range of pages, and read only "
                 "the pages that the question needs.")):
        assert gone not in text, gone
    assert "'" not in text.replace("operator's", "")  # no contraction
    assert not any(re.match(r"\W*the operator", line, re.IGNORECASE) for line in lines)
