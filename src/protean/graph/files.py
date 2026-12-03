"""The operator's files in a session: the store, which the lobby owns.

The bytes are in `state/<task>/files/` (`Root.files_dir`): one regular file for each upload, under the one path
component the store made, `<id>-<safe name>` (`safe_name`); the name from a request is never a path. The index is
`state/<task>/files.jsonl` (`Root.files_index`): one JSON line for each file (`id` `f1`, `f2`, … never reused; `name`
as the operator gave it; `stored`; `bytes`; `kind`, from the bytes (`kind_of`); `sha256`; `when`, UTC ISO seconds) and
one line for each removal (`{"id", "removed": "<when>"}`). The index is the truth: a line that does not parse, and a
partial last line, are skipped, as `chat.jsonl` is read. Nothing of it is in `task.json`, in the workspace or in git.
The lobby writes the store on an upload and a removal, and a starting brain writes it once for its `--file` files
before its first thinker call (`add_path`): two processes, so `add` and `remove` hold the store's lock (`_locked`, an
exclusive `flock` on the session's folder `state/<task>/`) around the read of the index, the write of the bytes and
the append, and the second writer waits.

A write opens its target with `O_CREAT | O_EXCL | O_NOFOLLOW` inside a folder that the store opened with no follow of
a link, so a link at the folder's place or at the target's name is refused, and it hashes while it writes. A failed or
short write removes the partial file and adds no index line; an index line whose write fails is cut back off the
index (`_append`), so a later line never completes it. The limits are the config's (`file_max_bytes`,
`files_max`, `files_max_bytes`); a removed file does not count. A file sent before its session exists is staged
(`stage`): `state/lobby/staged/<id>/<safe name>` (`Root.staged_dir`), ids `s1`, `s2`, …, under the same limits for the
whole staging area, with the name as the operator gave it beside the bytes, which the new session's file keeps
(`given_name`); a staged folder older than `STAGED_SECONDS` goes at the lobby's start (`sweep`).

The thinker and the worker reach the files through one more `--add-dir` (`folder`) and a `files` list in their message
(`seat_view`).

A thread of the lobby's chat home belongs to no session and has its own store, with the same limits: each function
that takes `task_id` takes None and the `thread` for it. Its folder is `state/lobby/chat/<thread>/` (`Root.store_dir`):
the bytes in its `files/`, the index in its `files.jsonl`. Only the lobby writes it, and its seat reads it
(`home_view`). A folder there with files and no turn goes at the lobby's start when it is older than
`STAGED_SECONDS` (`chat.sweep_home`). A chat of an aemorph has a store of the same form and limits: each function that
takes the `thread` also takes `aemorph`, and the folder is `state/lobby/aemorphs/<aemorph>/chats/<thread>/`. An
aemorph also has its documents: a store of the same form and limits in the aemorph's own folder,
`state/lobby/aemorphs/<aemorph>/` (`files/` and `files.jsonl`), which each function reaches with `task_id` None,
`thread` None and `aemorph` set; a refusal names it `aemorph <id>`. Only the lobby writes it, and the seat of each
chat of the aemorph is sent it (`home_view`), with the path of the text copy of each document of the kind `pdf`
(`graph/pdftext.py`; the copy is no file of the store). The wire is `docs/console-api.md` § Files.
"""

from __future__ import annotations

import codecs
import fcntl
import hashlib
import json
import os
import re
import shutil
import stat
import time
from collections.abc import Iterable, Iterator
from contextlib import contextmanager
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from protean.graph import pdftext
from protean.graph.budget import Caps
from protean.state import Root, Task

CHUNK = 64 * 1024  # the most bytes that one read of a body or a file moves
NAME_LIMIT = 120  # characters of a safe name
GIVEN_LIMIT = 1024  # characters of a name as the operator gave it
SUFFIX_LIMIT = 16  # characters of the suffix that a cut name keeps
STAGED_SECONDS = 24 * 3600
FILE_ID = re.compile(r"f[1-9][0-9]*")
STAGED_ID = re.compile(r"s[1-9][0-9]*")
STORED = re.compile(r"f([1-9][0-9]*)-")
UNSAFE = re.compile(r"[^A-Za-z0-9._-]")
SHA256 = re.compile(r"[0-9a-f]{64}")
KINDS = ("pdf", "image", "text", "other")
IMAGES = (b"\x89PNG\r\n\x1a\n", b"\xff\xd8\xff", b"GIF87a", b"GIF89a")
WIRE = ("id", "name", "bytes", "kind", "sha256", "when")  # a file as the lobby answers it
LOBBY = "the lobby"  # whose staged files a refusal names
GIVEN = ".name"  # a staged file's name as the operator gave it: `<safe name>.name` beside its bytes, `{"name": …}`


class Refused(ValueError):
    """A file operation that the store does not admit; `status` is the HTTP status that the lobby answers it with."""

    def __init__(self, status: int, message: str) -> None:
        super().__init__(message)
        self.status = status


def _now() -> str:
    return datetime.now(UTC).isoformat(timespec="seconds")


# --- names and kinds ---


def safe_name(name: str) -> str:
    """The name that the store keeps of `name`: its last `/`-component, each character but an ASCII letter, a digit,
    `.`, `_` and `-` turned into `_`, `file` when nothing but dots is left, and at most `NAME_LIMIT` characters (a
    longer name loses the end of its stem and keeps its suffix). Never empty, never a path."""
    safe = UNSAFE.sub("_", name.rsplit("/", 1)[-1])
    if not safe.strip("."):
        safe = "file"
    if len(safe) > NAME_LIMIT:
        stem, suffix = os.path.splitext(safe)
        suffix = suffix if len(suffix) <= SUFFIX_LIMIT else ""
        safe = (stem if suffix else safe)[:NAME_LIMIT - len(suffix)] + suffix
    return safe


class _Sniff:
    """The kind of a file's bytes as they stream past: the signature of the first bytes (`pdf`: `%PDF`; `image`: PNG,
    JPEG, GIF, WebP), else `text` when every byte is valid UTF-8 with no NUL, else `other`."""

    def __init__(self) -> None:
        self.head, self.text = b"", True
        self._decoder = codecs.getincrementaldecoder("utf-8")()

    def feed(self, chunk: bytes) -> None:
        if len(self.head) < 12:
            self.head += chunk[:12 - len(self.head)]
        if self.text and b"\x00" in chunk:
            self.text = False
        if self.text:
            try:
                self._decoder.decode(chunk)
            except UnicodeDecodeError:
                self.text = False

    def kind(self) -> str:
        if self.head.startswith(b"%PDF"):
            return "pdf"
        if self.head.startswith(IMAGES) or (self.head[:4] == b"RIFF" and self.head[8:12] == b"WEBP"):
            return "image"
        if self.text:
            try:
                self._decoder.decode(b"", final=True)
            except UnicodeDecodeError:
                return "other"
            return "text"
        return "other"


def kind_of(data: bytes) -> str:
    """The kind of `data`, as the store reads it while it writes (`_Sniff`)."""
    sniff = _Sniff()
    sniff.feed(data)
    return sniff.kind()


# --- the index ---


def _lines(path: Path) -> list[dict[str, Any]]:
    """Every complete line of an index that is a JSON object, in order; no file is no line. A link at its place, or a
    file that cannot be read, is a `500`."""
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW)
    except FileNotFoundError:
        return []
    except OSError as exc:
        raise Refused(500, f"the files index cannot be read: {exc}") from None
    try:
        with os.fdopen(fd, "rb") as handle:
            data = handle.read()
    except OSError as exc:
        raise Refused(500, f"the files index cannot be read: {exc}") from None
    lines = []
    for line in data.split(b"\n")[:-1]:  # what follows the last newline is not a complete line
        try:
            found = json.loads(line)
        except (ValueError, RecursionError):
            continue
        if isinstance(found, dict):
            lines.append(found)
    return lines


def _is_record(line: dict[str, Any]) -> bool:
    """A file line as the store writes it: its `stored` one component that the store makes for its id."""
    fid, stored, size = line.get("id"), line.get("stored"), line.get("bytes")
    return (isinstance(fid, str) and FILE_ID.fullmatch(fid) is not None and isinstance(line.get("name"), str)
            and isinstance(stored, str) and stored.startswith(f"{fid}-")
            and safe_name(stored[len(fid) + 1:]) == stored[len(fid) + 1:]
            and isinstance(size, int) and not isinstance(size, bool) and size >= 0 and line.get("kind") in KINDS
            and isinstance(line.get("sha256"), str) and SHA256.fullmatch(line["sha256"]) is not None
            and isinstance(line.get("when"), str))


def _owner(task_id: str | None, thread: str | None, aemorph: str | None = None) -> str:
    """How a refusal names a store: `session <id>`, `thread <id>` for a thread of the chat home (and for a chat of an
    aemorph), or `aemorph <id>` for the documents of an aemorph (`aemorph` and no `thread`)."""
    if task_id is not None:
        return f"session {task_id}"
    return f"aemorph {aemorph}" if thread is None and aemorph is not None else f"thread {thread}"


def _read(root: Root, task_id: str | None, thread: str | None = None,
          aemorph: str | None = None) -> tuple[list[dict[str, Any]], set[int]]:
    """The index of the session (or of the chat home's thread; with `aemorph`, of that aemorph's chat): its files
    that are not removed, oldest first (the first line of an id counts), and the number of every id that a line took. A
    line of another shape is skipped."""
    found: dict[str, dict[str, Any]] = {}
    removed: set[str] = set()
    taken: set[int] = set()
    for line in _lines(root.files_index(task_id, thread, aemorph)):
        fid = line.get("id")
        if not isinstance(fid, str) or FILE_ID.fullmatch(fid) is None:
            continue
        if set(line) == {"id", "removed"} and isinstance(line["removed"], str):
            removed.add(fid)
            taken.add(int(fid[1:]))
        elif _is_record(line) and fid not in found:
            found[fid] = line
            taken.add(int(fid[1:]))
    return [record for fid, record in found.items() if fid not in removed], taken


def listing(root: Root, task_id: str | None, thread: str | None = None,
            aemorph: str | None = None) -> list[dict[str, Any]]:
    """The session's files that are not removed, oldest first, each as its index line holds it."""
    return _read(root, task_id, thread, aemorph)[0]


def ids(root: Root, task_id: str | None, thread: str | None = None, aemorph: str | None = None) -> set[str]:
    """The ids of the session's files that are not removed: the files that a think may name."""
    return {record["id"] for record in listing(root, task_id, thread, aemorph)}


def wire(record: dict[str, Any]) -> dict[str, Any]:
    """A file as the lobby answers it: `id`, `name`, `bytes`, `kind`, `sha256`, `when` (never the stored name)."""
    return {key: record[key] for key in WIRE}


def _append(path: Path, line: dict[str, Any]) -> None:
    """One JSON line at the end of an index, opened with no follow of a link; a partial last line (a write cut short)
    gets its newline first, so the new line stands alone. When the write fails, the file is cut back to its length
    before the write and the failure is raised, so no part of the line stays for a later newline to complete."""
    data = (json.dumps(line) + "\n").encode("utf-8")
    fd = os.open(path, os.O_RDWR | os.O_APPEND | os.O_CREAT | os.O_NOFOLLOW, 0o600)
    try:
        size = os.fstat(fd).st_size
        if size and os.pread(fd, 1, size - 1) != b"\n":
            data = b"\n" + data
        view = memoryview(data)
        try:
            while view:
                view = view[os.write(fd, view):]
        except BaseException:
            try:
                os.ftruncate(fd, size)
            except OSError:
                pass  # the failure of the write is what the caller is told
            raise
    finally:
        os.close(fd)


@contextmanager
def _locked(root: Root, task_id: str | None, thread: str | None = None,
            aemorph: str | None = None) -> Iterator[None]:
    """The store's lock of one session: an exclusive `flock` on its folder `state/<task>/`, held while the store reads
    the index, writes the bytes and appends (`add`, `remove`), so a lobby's upload or removal and a starting brain's
    `--file` copy never write the index at one time; the second waits. The lock is on the folder itself, so it adds no
    file anywhere, and the kernel drops it with the process. With no session folder there is no index and no folder
    to write: nothing is locked, and the store refuses as it did. A thread of the chat home has no folder before its
    first file or turn: then nothing is locked either, and `add` makes the folder under the lobby's own lock of the
    thread. A chat of an aemorph (`aemorph`) is locked as a thread of the chat home is; the documents of an aemorph
    (`aemorph` and no `thread`) by a `flock` on the aemorph's folder. A lock that cannot be taken is a `500`."""
    try:
        fd = os.open(root.store_dir(task_id, thread, aemorph), os.O_RDONLY | os.O_DIRECTORY)
    except FileNotFoundError:
        fd = None
    except OSError as exc:
        raise Refused(500, f"{_owner(task_id, thread, aemorph)}: the files lock cannot be taken: {exc}") from None
    if fd is None:
        yield
        return
    try:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX)
        except OSError as exc:
            raise Refused(500, f"{_owner(task_id, thread, aemorph)}: the files lock cannot be taken: {exc}") from None
        yield
    finally:
        os.close(fd)


# --- the bytes ---


def _open_folder(folder: Path, owner: str) -> int:
    """A descriptor of `folder`, made (mode 0700) when it is absent: a real directory, opened with no follow of a link,
    so a link at its place is refused (`500`), as anything else that is not a directory is."""
    try:
        os.mkdir(folder, 0o700)
    except FileExistsError:
        pass
    except OSError as exc:
        raise Refused(500, f"{owner}: its files folder cannot be made: {exc}") from None
    try:
        return os.open(folder, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    except OSError:
        raise Refused(500, f"{owner}: its files folder is not a real folder") from None


def _unlink(dfd: int, name: str) -> None:
    try:
        os.unlink(name, dir_fd=dfd)
    except OSError:
        pass


def _write(dfd: int, stored: str, chunks: Iterable[bytes], length: int) -> tuple[str, str]:
    """Write `length` bytes from `chunks` to a new file `stored` in the folder `dfd`, hashed as they pass: (sha256,
    kind). The target is opened with O_CREAT | O_EXCL | O_NOFOLLOW, so a name that exists, a link included, is
    refused. A source that ends early or fails is a short write (`400`), a write that fails is a `500`; either removes
    the partial file before it raises."""
    try:
        fd = os.open(stored, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600, dir_fd=dfd)
    except FileExistsError:
        raise Refused(500, f"the store could not create {stored}: it exists") from None
    except OSError as exc:
        raise Refused(500, f"the store could not create {stored}: {exc}") from None
    digest, sniff, got = hashlib.sha256(), _Sniff(), 0
    try:
        try:
            source = iter(chunks)
            while got < length:
                try:
                    chunk = next(source, b"")
                except OSError as exc:
                    raise Refused(400, f"the body could not be read after {got} of {length} bytes: {exc}") from None
                if not chunk:
                    raise Refused(400, f"the body ended after {got} of {length} bytes")
                chunk = chunk[:length - got]
                try:
                    view = memoryview(chunk)
                    while view:
                        view = view[os.write(fd, view):]
                except OSError as exc:
                    raise Refused(500, f"the store could not write {stored}: {exc}") from None
                digest.update(chunk)
                sniff.feed(chunk)
                got += len(chunk)
        finally:
            os.close(fd)
    except BaseException:
        _unlink(dfd, stored)
        raise
    return digest.hexdigest(), sniff.kind()


def next_number(taken: Iterable[int]) -> int:
    """The number of the next id: one more than any that an index line or a stored name took, so no id is reused."""
    return 1 + max(taken, default=0)


def _limits(owner: str, noun: str, caps: Caps, length: int, held: list[int]) -> None:
    """The three limits of the config, in this order: one file over `file_max_bytes` (`413`), then `files_max` files
    held, then `files_max_bytes` passed together (`409` each). A removed file is not held."""
    if length > caps.file_max_bytes:
        raise Refused(413, f"the file is over the {caps.file_max_bytes}-byte bound")
    if len(held) >= caps.files_max:
        raise Refused(409, f"{owner} has {len(held)} {noun}")
    if sum(held) + length > caps.files_max_bytes:
        raise Refused(409, f"{owner}: its {noun} would pass {caps.files_max_bytes} bytes")


def add(root: Root, task_id: str | None, caps: Caps, name: str, chunks: Iterable[bytes], length: int,
        thread: str | None = None, aemorph: str | None = None) -> dict[str, Any]:
    """Add one file of `length` bytes, which the operator named `name`, to the session's store: the limits first, then
    the bytes written and hashed under the name that the store makes (`<id>-<safe name>`), then its index line.
    Returns its index line. The session's `state/<task>/` must exist. With `task_id` None, the store of the chat
    home's thread `thread`, under the same limits: its folder is made after the limits when it is absent. The whole
    add holds the store's lock (`_locked`); the lobby holds its own file lock of the session (or the thread) around
    it too. With `aemorph`, the store of that aemorph's chat `thread`, as a thread of the chat home's; with `aemorph`
    and `thread` None, the store of the aemorph's documents, in the aemorph's folder."""
    owner = _owner(task_id, thread, aemorph)
    with _locked(root, task_id, thread, aemorph):
        live, taken = _read(root, task_id, thread, aemorph)
        _limits(owner, "files", caps, length, [record["bytes"] for record in live])
        if task_id is None:
            try:
                root.store_dir(None, thread, aemorph).mkdir(parents=True, exist_ok=True)
            except OSError as exc:
                raise Refused(500, f"{owner}: its folder cannot be made: {exc}") from None
        dfd = _open_folder(root.files_dir(task_id, thread, aemorph), owner)
        try:
            taken |= {int(found.group(1)) for entry in os.listdir(dfd) if (found := STORED.match(entry))}
            fid = f"f{next_number(taken)}"
            stored = f"{fid}-{safe_name(name)}"
            sha, kind = _write(dfd, stored, chunks, length)
            record = {"id": fid, "name": name, "stored": stored, "bytes": length, "kind": kind, "sha256": sha,
                      "when": _now()}
            try:
                _append(root.files_index(task_id, thread, aemorph), record)
            except OSError as exc:
                _unlink(dfd, stored)
                raise Refused(500, f"{owner}: the files index could not be written: {exc}") from None
        finally:
            os.close(dfd)
    return record


def add_path(root: Root, task_id: str, caps: Caps, path: Path) -> dict[str, Any]:
    """`protean think --file <path>`: the file at `path` (a link to a file is followed: the operator named it), named by
    its last component, or by the name kept beside a staged file (`given_name`), added through `add` with its size as
    the length. A path that is not a regular file, or that cannot be read, is a `400`."""
    try:
        fd = os.open(path, os.O_RDONLY)
    except OSError as exc:
        raise Refused(400, f"file {path} cannot be read: {exc}") from None
    with os.fdopen(fd, "rb") as handle:
        info = os.fstat(handle.fileno())
        if not stat.S_ISREG(info.st_mode):
            raise Refused(400, f"file {path} is not a regular file")
        return add(root, task_id, caps, given_name(root, Path(path)), iter(lambda: handle.read(CHUNK), b""),
                   info.st_size)


def _live(root: Root, task_id: str | None, file_id: str, thread: str | None = None,
          aemorph: str | None = None) -> dict[str, Any]:
    record = next((found for found in listing(root, task_id, thread, aemorph) if found["id"] == file_id), None)
    if record is None:
        raise Refused(404, f"{_owner(task_id, thread, aemorph)} has no file {file_id}")
    return record


def content(root: Root, task_id: str | None, file_id: str, thread: str | None = None,
            aemorph: str | None = None) -> bytes:
    """The bytes of one file that is not removed, read through the folder with no follow of a link: a file the index
    has not, or whose bytes are gone or not a regular file, is a `404`."""
    owner = _owner(task_id, thread, aemorph)
    record = _live(root, task_id, file_id, thread, aemorph)
    try:
        dfd = os.open(root.files_dir(task_id, thread, aemorph), os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    except OSError:
        raise Refused(404, f"{owner}: the bytes of {file_id} are not in a real files folder") from None
    try:
        fd = os.open(record["stored"], os.O_RDONLY | os.O_NOFOLLOW, dir_fd=dfd)
    except OSError:
        raise Refused(404, f"{owner}: the bytes of {file_id} are gone") from None
    finally:
        os.close(dfd)
    with os.fdopen(fd, "rb") as handle:
        if not stat.S_ISREG(os.fstat(handle.fileno()).st_mode):
            raise Refused(404, f"{owner}: {file_id} is not a regular file")
        return handle.read()


def remove(root: Root, task_id: str | None, file_id: str, thread: str | None = None,
           aemorph: str | None = None) -> dict[str, Any]:
    """Remove one file that is not removed: its removal line first (the index is the truth, so no seat is given the file
    after it), then its bytes, the whole under the store's lock (`_locked`). A file that the index has not is a `404`.
    Returns {`id`, `when`}."""
    with _locked(root, task_id, thread, aemorph):
        record = _live(root, task_id, file_id, thread, aemorph)
        when = _now()
        try:
            _append(root.files_index(task_id, thread, aemorph), {"id": file_id, "removed": when})
        except OSError as exc:
            raise Refused(500, f"{_owner(task_id, thread, aemorph)}: the files index could not be written: {exc}"
                          ) from None
        try:
            dfd = os.open(root.files_dir(task_id, thread, aemorph), os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        except FileNotFoundError:
            return {"id": file_id, "when": when}
        except OSError as exc:
            raise Refused(500, f"{file_id} is removed from the index, but its bytes could not be deleted: {exc}"
                          ) from None
        try:
            os.unlink(record["stored"], dir_fd=dfd)
        except FileNotFoundError:
            pass
        except OSError as exc:
            raise Refused(500, f"{file_id} is removed from the index, but its bytes could not be deleted: {exc}"
                          ) from None
        finally:
            os.close(dfd)
    return {"id": file_id, "when": when}


# --- what a seat is given ---


def folder(root: Root, task_id: str | None, thread: str | None = None, aemorph: str | None = None) -> Path:
    """The session's files folder as a seat's `--add-dir` names it: absolute. With `task_id` None, the files folder of
    the chat home's thread `thread` (with `aemorph`, of that aemorph's chat)."""
    return root.files_dir(task_id, thread, aemorph).absolute()


def seat_view(root: Root, task: Task) -> list[dict[str, Any]]:
    """The session's files as the thinker and the worker are sent them (`files` in the message), oldest first: `id`,
    `name`, `path` (absolute, inside `folder`), `bytes`, `kind` and `thought`, the index of the first thought that named
    the file (0 for the seed, `Task.thought_files`; n for `thoughts[n-1]`), None for a file that no thought named. Empty
    when the session has no file that is not removed, and when its index cannot be read."""
    try:
        live = listing(root, task.id)
    except Refused:
        return []
    named = {fid: 0 for fid in task.thought_files}
    for n, thought in enumerate(task.thoughts, start=1):
        for fid in thought.files:
            named.setdefault(fid, n)
    where = folder(root, task.id)
    return [{"id": record["id"], "name": record["name"], "path": str(where / record["stored"]),
             "bytes": record["bytes"], "kind": record["kind"], "thought": named.get(record["id"])} for record in live]


def home_view(root: Root, thread: str | None, aemorph: str | None = None) -> list[dict[str, Any]]:
    """The files of the chat home's thread `thread` (with `aemorph`, of that aemorph's chat) as its seat is sent them
    (`files` in its message), oldest first: `id`, `name`, `path` (absolute, inside `folder`), `bytes` and `kind`. No
    thought names a file there, so no file has `thought`. Empty when the thread has no file that is not removed, and
    when its index cannot be read. With `aemorph` and `thread` None, the aemorph's documents, in the same form with one
    more key after `kind`, `text`: the absolute path of the text copy of a document of the kind `pdf` when the copy
    exists (`pdftext.path`), else null, and null for each document of another kind. These are the `documents` of the
    message of each chat of the aemorph (`chat.aemorph_message`)."""
    try:
        live = listing(root, None, thread, aemorph)
    except Refused:
        return []
    where = folder(root, None, thread, aemorph)
    shown = [{"id": record["id"], "name": record["name"], "path": str(where / record["stored"]),
              "bytes": record["bytes"], "kind": record["kind"]} for record in live]
    if thread is None and aemorph is not None:  # the documents of an aemorph
        for entry in shown:
            entry["text"] = pdftext.path(root, aemorph, entry["id"]) if entry["kind"] == "pdf" else None
    return shown


# --- the staged files ---


def staged(root: Root, sid: object) -> Path | None:
    """The one file of the staged id `sid`, or None: `sid` is `s<n>`, its folder is a real directory, and it holds one
    regular file (never a link), with the regular file of its given name beside it (`<name>` + `GIVEN`) or alone (a
    folder that an older lobby staged)."""
    if not isinstance(sid, str) or STAGED_ID.fullmatch(sid) is None:
        return None
    where = root.staged_dir / sid
    try:
        if not stat.S_ISDIR(os.lstat(where).st_mode):
            return None
        entries = os.listdir(where)
        found = entries if len(entries) == 1 else [entry for entry in entries if entry + GIVEN in entries]
        if len(entries) > 2 or len(found) != 1 or not all(stat.S_ISREG(os.lstat(where / entry).st_mode)
                                                          for entry in entries):
            return None
    except OSError:
        return None
    return where / found[0]


def given_name(root: Root, path: Path) -> str:
    """The name that the operator gave the file at `path`: for a staged file of this root (`staged/<id>/<safe
    name>`), the name kept beside its bytes (`stage`); else, and when that file is absent, a link or holds no name that
    an upload takes, the last component of `path`."""
    folder = path.parent
    try:
        if STAGED_ID.fullmatch(folder.name) is None or folder.parent.resolve() != root.staged_dir.resolve():
            return path.name
        fd = os.open(path.with_name(path.name + GIVEN), os.O_RDONLY | os.O_NOFOLLOW)
        with os.fdopen(fd, "rb") as handle:
            name = json.loads(handle.read().decode("utf-8")).get("name")
    except (OSError, RuntimeError, ValueError, RecursionError, AttributeError):
        return path.name
    if isinstance(name, str) and name and "\x00" not in name and len(name) <= GIVEN_LIMIT:
        return name
    return path.name


def _staged_ids(root: Root) -> list[str]:
    try:
        return sorted(entry for entry in os.listdir(root.staged_dir) if STAGED_ID.fullmatch(entry))
    except OSError:
        return []


def stage(root: Root, caps: Caps, name: str, chunks: Iterable[bytes], length: int) -> dict[str, Any]:
    """Stage one file sent before its session exists: `state/lobby/staged/<id>/<safe name>`, the id `s<n>` one more
    than any staged folder there, under the three limits for the whole staging area, and `name` as the operator gave
    it beside the bytes (`<safe name>.name`, written after them, so `staged` never takes it for the bytes). The folder
    is the record: no index. Returns the file as an upload's answer carries it."""
    held = [os.lstat(path).st_size for sid in _staged_ids(root) if (path := staged(root, sid)) is not None]
    _limits(LOBBY, "staged files", caps, length, held)
    try:
        root.staged_dir.mkdir(parents=True, exist_ok=True)
    except OSError as exc:
        raise Refused(500, f"{LOBBY}: its staging folder cannot be made: {exc}") from None
    base = _open_folder(root.staged_dir, LOBBY)
    try:
        sid = f"s{next_number(int(entry[1:]) for entry in os.listdir(base) if STAGED_ID.fullmatch(entry))}"
        try:
            os.mkdir(sid, 0o700, dir_fd=base)
            own = os.open(sid, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=base)
        except OSError as exc:
            raise Refused(500, f"{LOBBY}: the staged folder {sid} cannot be made: {exc}") from None
        stored = safe_name(name)
        try:
            sha, kind = _write(own, stored, chunks, length)
            given = (json.dumps({"name": name}) + "\n").encode("utf-8")
            try:
                _write(own, stored + GIVEN, [given], len(given))
            except BaseException:
                _unlink(own, stored)
                raise
        except BaseException:
            os.close(own)
            try:
                os.rmdir(sid, dir_fd=base)
            except OSError:
                pass
            raise
        os.close(own)
    finally:
        os.close(base)
    return {"id": sid, "name": name, "bytes": length, "kind": kind, "sha256": sha, "when": _now()}


def unstage(root: Root, sid: str) -> None:
    """Remove one staged folder (a link at its place is unlinked, never followed)."""
    where = root.staged_dir / sid
    if where.is_symlink():
        where.unlink(missing_ok=True)
    else:
        shutil.rmtree(where, ignore_errors=True)


def sweep(root: Root, now: float | None = None) -> list[str]:
    """At the lobby's start: remove each staged folder older than `STAGED_SECONDS` (by its mtime); the ids removed."""
    now = time.time() if now is None else now
    gone = []
    for sid in _staged_ids(root):
        try:
            if now - os.lstat(root.staged_dir / sid).st_mtime < STAGED_SECONDS:
                continue
        except OSError:
            continue
        unstage(root, sid)
        gone.append(sid)
    return gone
