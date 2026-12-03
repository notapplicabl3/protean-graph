"""The aemorphs: folders of Chat mode with an identity, a store that the lobby owns.

An aemorph is one folder, `state/lobby/aemorphs/<id>/` (`Root.aemorph_dir`). It holds `meta.json` (`read_meta`: its
`name`, the text of what it is `about`, `created`, `pinned` and `archived`; private, written whole by a rename, as a
thread's meta file is written), `instructions.md` and `memory.md` (`read_text`: plain UTF-8 text, and a missing file
reads as the empty text), and `chats/<thread>/`, one folder for each of its chats. A chat folder has the layout of a
thread of the chat home: its transcript, its meta file, its files and `threads/<thread>/` for its question chats
(`graph/chat.py` and `graph/files.py`, with the key `aemorph`). The lobby makes the id (`create`: a new lower-case
UUID, which matches the thread id pattern `chat.THREAD_ID`), and the folder is made with no reuse, so an id is unique
on the root. The lobby checks an id from a request before it builds a path from it.

At its creation, `instructions.md` holds the `about` text and `memory.md` is empty. After that, the keeper
(`graph/keeper.py`) and the operator's edit and put-back (the lobby) change them: `write_text` writes one text whole
by a rename. `log.jsonl` (`Root.aemorph_log_file`) is the aemorph's change log: one JSON line for each change of a
text and for each call of the keeper, appended (`append_log`) and never rewritten, so the text of before of each
change stays. An entry (`fields`, then `append_log`): `n` (its 1-based line number), `when`, `who` (`keeper` or
`operator`), `kind` (`start`, `refresh`, `steer`, `edit` or `restore`), `chat` and `turn` (the chat and the line of
the seat's turn of the exchange that a refresh followed, else null), `why`, `cost_usd` (a keeper call's spend, else
null), `changed` (the texts that it changed, in the order of `TEXTS`), `before` and `after` (each text in `changed`
with its text of before and of after, and null for the other), `error` (why a keeper call changed nothing, else null)
and `refused` (the texts that the keeper sent over their bound); the entry of a steer also has `steer`, the operator's
words, and no other entry has that key. A creation writes the first entry, the operator's `start`. No model is called
here, and nothing here is in `task.json`. The wire is `docs/console-api.md` § Aemorphs.

An aemorph can start from a thread of the chat home (`POST /aemorphs` with `from`): the lobby makes the aemorph
(`create`, whose `start` entry then names that chat in `chat`), then moves the chat's folder into it as its first chat
(`move_chat`), under the locks that keep each other writer out, and writes its meta file only once the move counts
(`publish`). The move is one rename of the folder, and it counts
only when each file under the folder has the same digest after it as before (`digests`). A move that does not count
puts the folder back in its place, and the lobby then removes the new aemorph (`discard`), which holds no chat. No
step of the move deletes a file of a chat.
"""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import stat
import tempfile
import uuid
from collections.abc import Iterable
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from protean.graph import budget, console
from protean.state import Root

NAME_LIMIT = 50  # characters of an aemorph's name, its outer white space removed
TEXTS = ("instructions", "memory")  # the two texts of an aemorph, in the order that an entry's `changed` keeps
ROWS = 100  # the newest entries of the log that `GET /aemorph` gives, each as a row (`row`)


def _now() -> str:
    return datetime.now(UTC).isoformat(timespec="seconds")


def new_id() -> str:
    """A new aemorph id: a lower-case UUID, 36 characters of `a-f`, `0-9` and `-`, so it is a thread id."""
    return str(uuid.uuid4())


def valid_name(value: object) -> bool:
    """A name: a string of 1 to `NAME_LIMIT` characters once its outer white space is removed."""
    return isinstance(value, str) and 0 < len(value.strip()) <= NAME_LIMIT


def encodable(text: str) -> bool:
    """`text` can be written as UTF-8: it holds no lone UTF-16 surrogate (a JSON `\\ud800` with no pair). The lobby
    refuses a name or a text that cannot be encoded before it writes anything, and the keeper's decode refuses such an
    answer (`graph/keeper.py`)."""
    try:
        text.encode("utf-8")
    except UnicodeEncodeError:
        return False
    return True


def ids(root: Root) -> list[str]:
    """The name of each real folder directly under `state/lobby/aemorphs/` (a link is never followed), sorted. No
    folder there is no aemorph. The lobby keeps only the names that are aemorph ids. A folder that cannot be read is a
    `500`."""
    try:
        with os.scandir(root.aemorphs_dir) as entries:
            return sorted(entry.name for entry in entries if entry.is_dir(follow_symlinks=False))
    except FileNotFoundError:
        return []
    except OSError as exc:
        raise console.Refused(500, f"aemorphs: {exc}") from None


def read_meta(root: Root, aemorph: str) -> dict[str, Any] | None:
    """The aemorph's meta file as the lobby last wrote it: {`name`, `about` (a string, or None for a value of another
    shape), `created`, `pinned`, `archived`}. None when there is no aemorph: the file is absent, cannot be read or does
    not parse, or its `name` is not a name (`valid_name`) or its `created` is not a string. A mark that is not true or
    false reads as false."""
    try:
        found = json.loads(root.aemorph_meta_file(aemorph).read_bytes().decode("utf-8"))
    except (OSError, ValueError, RecursionError):
        return None
    if not isinstance(found, dict) or not valid_name(found.get("name")) or not isinstance(found.get("created"), str):
        return None
    about = found.get("about")
    return {"name": found["name"], "about": about if isinstance(about, str) else None, "created": found["created"],
            **{key: found[key] if isinstance(found.get(key), bool) else False for key in ("pinned", "archived")}}


def write_meta(root: Root, aemorph: str, meta: dict[str, Any]) -> None:
    """The meta file written whole: a private temp file renamed over it (`console._write_private`). The lobby holds
    the aemorph's lock around its read and this write."""
    console._write_private(root.aemorph_meta_file(aemorph), meta)


def read_text(path: Path) -> str:
    """One text of an aemorph (`instructions.md`, `memory.md`): its bytes as UTF-8. A missing file is the empty text;
    a file that cannot be read, or that is not UTF-8, is a `500`."""
    try:
        return path.read_bytes().decode("utf-8")
    except FileNotFoundError:
        return ""
    except (OSError, UnicodeDecodeError) as exc:
        raise console.Refused(500, f"aemorph texts: {exc}") from None


def write_text(path: Path, text: str) -> None:
    """One text written whole: a private temp file in the same folder, renamed over it, so a reader never reads it
    half written. Raises OSError."""
    fd, tmp = tempfile.mkstemp(dir=path.parent, prefix=f".{path.name}.", suffix=".tmp")
    try:
        try:
            os.write(fd, text.encode("utf-8"))
        finally:
            os.close(fd)
        os.replace(tmp, path)
    except BaseException:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise


def fields(who: str, kind: str, before: dict[str, str] | None = None, after: dict[str, str] | None = None, *,
           chat: str | None = None, turn: int | None = None, why: str | None = None, cost: float | None = None,
           error: str | None = None, refused: Iterable[str] = (), steer: str | None = None) -> dict[str, Any]:
    """An entry of the log, with no `n` and no `when` yet (`append_log` adds them), its keys in their order.
    `before` and `after` hold the texts that the entry changed, each by its name in `TEXTS`; `changed` lists them in
    that order, and each text that did not change is null in both. `steer` (the operator's words of a steer) is the
    last key, and only an entry of a steer has it."""
    before, after = before or {}, after or {}
    changed = [text for text in TEXTS if text in after]
    return {"who": who, "kind": kind, "chat": chat, "turn": turn, "why": why, "cost_usd": cost, "changed": changed,
            "before": {text: before.get(text) if text in changed else None for text in TEXTS},
            "after": {text: after[text] if text in changed else None for text in TEXTS},
            "error": error, "refused": [text for text in TEXTS if text in set(refused)],
            **({} if steer is None else {"steer": steer})}


def append_log(root: Root, aemorph: str, entry: dict[str, Any]) -> dict[str, Any]:
    """Append one entry (`fields`) to the aemorph's log as one JSON line, and give it whole: `n`, its 1-based line
    number in the file, and `when`, then its fields. A last line with no newline (a write that a crash cut) is closed
    first, so the new line is line `n`. The file is private (mode 0600). The caller holds the aemorph's lock, so no
    two writers count the lines at one time. Raises OSError."""
    path = root.aemorph_log_file(aemorph)
    try:
        data = path.read_bytes()
    except FileNotFoundError:
        data = b""
    cut = bool(data) and not data.endswith(b"\n")
    whole = {"n": data.count(b"\n") + (2 if cut else 1), "when": _now(), **entry}
    with os.fdopen(os.open(path, os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o600), "a", encoding="utf-8") as handle:
        handle.write(("\n" if cut else "") + json.dumps(whole) + "\n")
    return whole


def _log_lines(root: Root, aemorph: str) -> list[bytes]:
    """The complete lines of the log, each without its newline; no file is no line. A file that cannot be read is a
    `500`."""
    try:
        data = root.aemorph_log_file(aemorph).read_bytes()
    except FileNotFoundError:
        return []
    except OSError as exc:
        raise console.Refused(500, f"aemorph log: {exc}") from None
    return data.split(b"\n")[:-1]  # what follows the last newline is not a complete line


def _entry(line: bytes) -> dict[str, Any] | None:
    try:
        found = json.loads(line)
    except (ValueError, RecursionError):
        return None
    return found if isinstance(found, dict) else None


def read_log(root: Root, aemorph: str) -> list[dict[str, Any]]:
    """Each entry of the log, oldest first: each complete line that is a JSON object. A line that does not parse is
    skipped. A file that cannot be read is a `500`."""
    return [found for found in map(_entry, _log_lines(root, aemorph)) if found is not None]


def log_entry(root: Root, aemorph: str, n: int) -> dict[str, Any] | None:
    """The entry on line `n` (1-based) of the log, whole; None when there is no such line or it is no JSON object."""
    lines = _log_lines(root, aemorph)
    return _entry(lines[n - 1]) if 1 <= n <= len(lines) else None


def row(entry: dict[str, Any]) -> dict[str, Any]:
    """An entry as a row of `GET /aemorph`: every key but `before` and `after` (so the row of a steer has `steer`)."""
    return {key: value for key, value in entry.items() if key not in ("before", "after")}


def spent(entries: list[dict[str, Any]]) -> float:
    """What the keeper has spent on the aemorph: the sum of each entry's `cost_usd` that is a dollar amount."""
    costs = (budget._dollars(entry.get("cost_usd")) for entry in entries)
    return round(sum((cost for cost in costs if cost is not None), 0.0), 7)


def create(root: Root, name: str, about: str, chat: str | None = None) -> str:
    """Make one aemorph, and give its id: the folder (mode 0700, made with no reuse: an id that is already there is a
    `500`, never a second aemorph in one folder), `instructions.md` with the `about` text, an empty `memory.md`, the
    first entry of the log (the operator's `start`: `instructions` from the empty text to the `about` text; its `chat`
    is `chat`, the thread of the chat home that the aemorph starts from, else null), then `meta.json` (`name` with its
    outer white space removed, `about`, `created`, not pinned, not archived). The meta file comes last, so the aemorph
    exists only once it is whole. At a start from a chat (`chat`), the meta file is not written here: the lobby writes
    it (`publish`) only once the move of the chat counts, so no route knows the aemorph while the move runs. A write
    that fails removes the folder and is a `500`. The lobby checks `name`, `about` and `chat` before."""
    found = new_id()
    folder = root.aemorph_dir(found)
    try:
        root.aemorphs_dir.mkdir(parents=True, exist_ok=True)
        os.mkdir(folder, 0o700)
    except FileExistsError:
        raise console.Refused(500, f"aemorph: the id {found} is taken") from None
    except OSError as exc:
        raise console.Refused(500, f"aemorph: its folder cannot be made: {exc}") from None
    try:
        write_text(root.aemorph_instructions_file(found), about)
        write_text(root.aemorph_memory_file(found), "")
        append_log(root, found, fields("operator", "start", {"instructions": ""}, {"instructions": about}, chat=chat))
        if chat is None:
            publish(root, found, name, about)
    except OSError as exc:
        shutil.rmtree(folder, ignore_errors=True)
        raise console.Refused(500, f"aemorph: its files cannot be written: {exc}") from None
    return found


def publish(root: Root, aemorph: str, name: str, about: str) -> None:
    """Write the first meta file of an aemorph (`create`): `name` with its outer white space removed, `about`,
    `created`, not pinned, not archived. From then on the aemorph exists. Raises OSError."""
    write_meta(root, aemorph, {"name": name.strip(), "about": about, "created": _now(), "pinned": False,
                               "archived": False})


# --- the move of a chat at a start ---


class Unmovable(Exception):
    """A chat's folder that holds a link, or an entry that is neither a regular file nor a folder: no move."""


class MoveFailed(console.Refused):
    """A move of a chat that did not count (`move_chat`): a `500` that says what failed. `back` is true when the chat's
    folder is in its old place, so the lobby can remove the new aemorph; false when it could not be put back, and then
    nothing is removed."""

    def __init__(self, message: str, back: bool) -> None:
        super().__init__(500, message)
        self.back = back


def _sha256(path: Path) -> str:
    """The SHA-256 of a regular file's bytes, read with no follow of a link."""
    digest = hashlib.sha256()
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW), "rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def digests(folder: Path) -> dict[str, str]:
    """Each regular file under `folder`, by its path relative to `folder`, with the SHA-256 of its bytes (hex). The walk
    follows no link. `Unmovable` when `folder` itself, or an entry under it, is a link or neither a folder nor a
    regular file; OSError when an entry cannot be read."""
    if not stat.S_ISDIR(os.lstat(folder).st_mode):
        raise Unmovable("its folder is a link or not a folder")

    def fail(exc: OSError) -> None:
        raise exc

    found = {}
    for where, dirs, names in os.walk(folder, onerror=fail, followlinks=False):
        for name in sorted(dirs + names):
            path = Path(where) / name
            mode, relative = os.lstat(path).st_mode, str(path.relative_to(folder))
            if stat.S_ISLNK(mode):
                raise Unmovable(f"{relative} in its folder is a link")
            if stat.S_ISREG(mode):
                found[relative] = _sha256(path)
            elif not stat.S_ISDIR(mode):
                raise Unmovable(f"{relative} in its folder is not a regular file or a folder")
    return found


def move_chat(root: Root, chat: str, aemorph: str) -> None:
    """Move the thread `chat` of the chat home (`Root.thread_dir`), whole, into the aemorph as its chat: the digests of
    its folder (`digests`), one rename of the folder to its place in the aemorph (both are under `state/lobby/`, on one
    file system), then the digests at the new place. The move counts only when the two are equal. Else the folder goes
    back with one rename, and `MoveFailed` says what failed: a link in the folder, a file that cannot be read, a rename
    that fails, or digests that differ, each with `back` true; or a folder that cannot be put back, with `back` false
    and the path where the folder is now. No file is copied, and none is deleted. The lobby holds the locks that keep
    each other writer of the chat out (`graph/lobby.py`)."""
    source, target = root.thread_dir(None, chat), root.thread_dir(None, chat, aemorph=aemorph)
    failed = f"chat {chat} did not move"
    try:
        before = digests(source)
    except Unmovable as exc:
        raise MoveFailed(f"{failed}: {exc}", True) from None
    except OSError as exc:
        raise MoveFailed(f"{failed}: its files cannot be read: {exc}", True) from None
    try:
        target.parent.mkdir(exist_ok=True)
        os.rename(source, target)
    except OSError as exc:
        raise MoveFailed(f"{failed}: the rename failed: {exc}", True) from None
    try:
        after = digests(target)
    except (Unmovable, OSError) as exc:
        why = f"its files cannot be read after the rename: {exc}"
    else:
        why = None if after == before else "the digests of its files differ after the rename"
    if why is None:
        return
    try:
        os.rename(target, source)
    except OSError as exc:
        raise MoveFailed(f"chat {chat} moved, but {why}, and it could not be put back: {exc}; its folder is now "
                         f"{target.absolute()}", False) from None
    raise MoveFailed(f"{failed}: {why}; it is back in its place", True)


def discard(root: Root, aemorph: str) -> bool:
    """Remove an aemorph that a start made and that holds no chat (`create`, then a move that did not count): its meta
    file first, so it is no aemorph from then on, then its two texts and its log, then its folder `chats/` and its own
    folder, each only when it is empty (`os.rmdir`), so no byte of a chat goes. True when its folder is gone; false
    when a step fails, and the steps after it do not run."""
    for path in (root.aemorph_meta_file(aemorph), root.aemorph_instructions_file(aemorph),
                 root.aemorph_memory_file(aemorph), root.aemorph_log_file(aemorph)):
        try:
            path.unlink()
        except FileNotFoundError:
            pass
        except OSError:
            return False
    for folder in (root.threads_dir(None, aemorph=aemorph), root.aemorph_dir(aemorph)):
        try:
            os.rmdir(folder)
        except FileNotFoundError:
            pass
        except OSError:
            return False
    return True
