"""The text copy of a PDF document of an aemorph, which the lobby writes at the upload, so that the chat seat can
search the PDF with Grep.

After an upload to the documents of an aemorph (`graph/files.py` with `aemorph` and no `thread`) stored a file of the
kind `pdf`, the lobby calls `make` under its file lock of the documents (`lobby._store_key`). `make` takes the text of
each page with `pypdf` (`text_of`) and writes one UTF-8 file, `state/lobby/aemorphs/<id>/text/<file id>.txt`
(`Root.aemorph_text_file`): a line `[page N]` (N from 1) starts each page, then the text of that page, then one empty
line. The copy is written whole by a rename, in the folder `text/` opened with no follow of a link (`_write`), as the
store writes its files. A failure never stops the upload: a PDF with no text at all (a scan), a PDF that `pypdf`
refuses or that raises anything, and a PDF that needs a password give no copy (`text_of` is None). A page that raises
is skipped, with its `[page N]` line and no text. The wall `WALL_SECONDS` is read on `clock` at the start and between
two pages, never inside a page: a copy that the wall cuts keeps the pages so far and ends with one line
`[cut after page N of M: the wall of 20 seconds]`.

The copy is not a document: it has no id, no line in `files.jsonl` and no part in a limit, and no `/files` route lists
or serves it. On the wire, a document of the kind `pdf` has `text` (`exists`), and the message of each chat of the
aemorph has the absolute path of the copy (`path`, through `files.home_view`), inside the folder of the aemorph, which
the one Read rule of the seat covers. A removal of the document deletes its copy after its bytes (`remove`), under the
same file lock. This module is the only one that imports `pypdf`, and only when it reads a PDF (`text_of`), so a
process that never reads a PDF does not load it.
"""

from __future__ import annotations

import io
import os
import secrets
import stat
import time
from collections.abc import Callable

from protean.state import Root

WALL_SECONDS = 20  # the most seconds that one copy reads pages for, read between two pages
clock: Callable[[], float] = time.monotonic  # the clock that the wall is read on (the battery scripts it)
FOLDER = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW  # how the folder `text/` is opened: a link there is refused


def text_of(data: bytes) -> str | None:
    """The text copy of the PDF `data`: for each page, a line `[page N]`, the text of the page with no white space at
    its end and no NUL character (a NUL makes Grep take the file for binary), then one empty line. A page that raises
    is skipped, with its line and no text. None when no page gives text: a scan, blank pages, bytes that `pypdf`
    refuses or that raise anything, and a PDF that does not open with an empty password. Before each page after the
    first, the time since the start is read on `clock`: at `WALL_SECONDS` or more, the copy ends with the line
    `[cut after page N of M: the wall of 20 seconds]`, N the pages read and M the pages of the PDF."""
    started = clock()
    from pypdf import PasswordType, PdfReader  # here, not at the top: only a PDF upload loads the package

    try:
        reader = PdfReader(io.BytesIO(data))
        if reader.is_encrypted and reader.decrypt("") == PasswordType.NOT_DECRYPTED:
            return None
        total = len(reader.pages)
    except Exception:  # noqa: BLE001 - a PDF that pypdf refuses, or that raises: no copy, and the document stays
        return None
    parts: list[str] = []
    found = False
    for n in range(total):
        if n and clock() - started >= WALL_SECONDS:
            parts.append(f"[cut after page {n} of {total}: the wall of {WALL_SECONDS} seconds]\n")
            break
        try:
            words = reader.pages[n].extract_text()
        except Exception:  # noqa: BLE001 - a page that raises is skipped: its line, and no text
            words = ""
        words = words.replace("\x00", "").rstrip() if isinstance(words, str) else ""
        found = found or bool(words)
        parts.append(f"[page {n + 1}]\n" + (f"{words}\n" if words else "") + "\n")
    return "".join(parts) if found else None


def make(root: Root, aemorph: str, file_id: str, data: bytes) -> bool:
    """The text copy of the aemorph's document `file_id`, whose bytes are `data`: True when the copy is written,
    False when the PDF gives no text (`text_of`), and then nothing is written. The text is UTF-8 (a character that
    UTF-8 cannot hold is replaced). A copy that cannot be written raises OSError and leaves no part of it. The lobby
    holds its file lock of the documents around the call."""
    text = text_of(data)
    if text is None:
        return False
    _write(root, aemorph, file_id, text.encode("utf-8", "replace"))
    return True


def _write(root: Root, aemorph: str, file_id: str, data: bytes) -> None:
    """Write the copy whole: the folder `text/` made (mode 0700) when it is absent and opened with no follow of a link,
    then a private temp file in it (`O_CREAT | O_EXCL | O_NOFOLLOW`), renamed over `<file id>.txt`. A rename replaces
    a link at that name, never its target. A write that fails removes the temp file and raises OSError."""
    folder = root.aemorph_text_dir(aemorph)
    try:
        os.mkdir(folder, 0o700)
    except FileExistsError:
        pass
    dfd = os.open(folder, FOLDER)
    try:
        name = root.aemorph_text_file(aemorph, file_id).name
        temp = f".{name}.{secrets.token_hex(8)}.tmp"
        fd = os.open(temp, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600, dir_fd=dfd)
        try:
            try:
                view = memoryview(data)
                while view:
                    view = view[os.write(fd, view):]
            finally:
                os.close(fd)
            os.replace(temp, name, src_dir_fd=dfd, dst_dir_fd=dfd)
        except BaseException:
            try:
                os.unlink(temp, dir_fd=dfd)
            except OSError:
                pass  # the failure of the write is what the caller is told
            raise
    finally:
        os.close(dfd)


def exists(root: Root, aemorph: str, file_id: str) -> bool:
    """Whether the aemorph's document `file_id` has its text copy: a regular file in the real folder `text/`, each
    looked at with no follow of a link. A link at either place, or a copy that cannot be looked at, is no copy."""
    try:
        dfd = os.open(root.aemorph_text_dir(aemorph), FOLDER)
    except OSError:
        return False
    try:
        found = os.stat(root.aemorph_text_file(aemorph, file_id).name, dir_fd=dfd, follow_symlinks=False)
    except OSError:
        return False
    finally:
        os.close(dfd)
    return stat.S_ISREG(found.st_mode)


def path(root: Root, aemorph: str, file_id: str) -> str | None:
    """The absolute path of the copy of the aemorph's document `file_id`, as the message of a chat of the aemorph has
    it (`text`), inside the folder of the aemorph; None when the document has no copy (`exists`)."""
    return str(root.aemorph_text_file(aemorph, file_id).absolute()) if exists(root, aemorph, file_id) else None


def remove(root: Root, aemorph: str, file_id: str) -> None:
    """Delete the text copy of the aemorph's document `file_id`, through the folder `text/` opened with no follow of a
    link: no folder and no copy leave nothing to delete, and a link at the name of the copy is deleted, never its
    target. Any other failure raises OSError. The lobby calls it after the removal of the document, under the same
    file lock."""
    try:
        dfd = os.open(root.aemorph_text_dir(aemorph), FOLDER)
    except FileNotFoundError:
        return
    try:
        os.unlink(root.aemorph_text_file(aemorph, file_id).name, dir_fd=dfd)
    except FileNotFoundError:
        pass
    finally:
        os.close(dfd)
