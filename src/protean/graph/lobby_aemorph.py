"""The lobby's aemorph routes and the keeper.

`Lobby` (`graph/lobby.py`) inherits the class `LobbyAemorph` of this module. The class has no state of its own:
`Lobby.__init__` sets each attribute that its methods use.

An aemorph is a folder of the lobby with a name, two texts and its chats (`graph/aemorph.py`): `GET /aemorphs` lists
them, `POST /aemorphs` makes one (with `from`, from a thread of the chat home, which moves into it as its first chat:
`_start_from`, one rename under the thread's slot, its file lock, the thread meta lock and the aemorph's two locks,
checked by the digests of its files), `GET /aemorph` reads one, and `POST /aemorph/meta` sets its name, pin and archive
mark under a meta lock for that aemorph (`_aemorph_meta_lock`); no route deletes one. After each exchange of a chat of
an aemorph, once its answer has left, and after a creation, the lobby starts one call of the keeper in the background
(`graph/keeper.py`, `_keeper_start`, through the injected `keeper` runner): one runs at a time for an aemorph, under its
lock, and the aemorph's `state` is `updating` while one runs or waits. `GET /aemorph/log` gives one entry of the
aemorph's log whole, and `POST /aemorph/text` and `POST /aemorph/restore` are the operator's edit and put-back of a
text, under the same lock, refused while a keeper runs or waits; `POST /aemorph/steer` starts one keeper call with the
operator's words that say how the aemorph must change (`steer_aemorph`), refused while a keeper runs or waits and for an
archived aemorph; the close cuts a keeper in flight as it cuts a chat. The wire is `docs/console-api.md` § Aemorphs.
"""

from __future__ import annotations

import threading
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import Any

from protean.graph import aemorph as aemorphs
from protean.graph import chat, console
from protean.graph import keeper as keepers
from protean.graph.lobby_requests import AEMORPH_INVALID, _query_one, _store_key, _valid_aemorph

AEMORPH_KEYS = ("name", "pinned", "archived")  # what `POST /aemorph/meta` sets
FROM = "from"  # the key of `POST /aemorphs` that names the thread of the chat home that a start moves into the aemorph
FROM_INVALID = "from is not a valid id"
TEXT_INVALID = "text must be instructions or memory"  # `POST /aemorph/text` and `POST /aemorph/restore`
ENTRY_INVALID = "entry must be a whole number of 1 or more"  # `GET /aemorph/log` and `POST /aemorph/restore`
TEXT_POLL_SECONDS = 0.05  # how often an edit or a put-back that waits for the aemorph's lock looks for a keeper


class LobbyAemorph:
    """The aemorph routes and the keeper of `Lobby`: a part of that class, with no state of its own."""

    # --- the aemorphs ---

    def _aemorph_lock(self, aemorph: str) -> threading.Lock:
        """The lock of one aemorph: one keeper call at a time (`_keep`: it holds the lock for its whole call), one edit
        or put-back of a text at a time (`_text_lock`), and the move of a start from a chat (`_start_from`). Never
        `_spawning`, a session's lock, a meta lock or the chat lock."""
        with self._aemorphing_lock:
            return self._aemorphing.setdefault(aemorph, threading.Lock())

    def _aemorph_meta_lock(self, aemorph: str) -> threading.Lock:
        """The meta lock of one aemorph: one write of its meta file at a time (`write_aemorph_meta`). Not the aemorph's
        lock, so a meta write answers at once while a keeper of that aemorph runs."""
        with self._aemorphing_lock:
            return self._aemorph_metas.setdefault(aemorph, threading.Lock())

    def _aemorph_entry(self, aemorph: str, meta: dict[str, Any]) -> dict[str, Any]:
        """One aemorph as `GET /aemorphs` lists it: `id`, `name`, `pinned`, `archived`, `created`, `last` (the `when`
        of the newest turn of any of its chats, else `created`), `chats` (how many of its chats hold a turn,
        `chat.aemorph_chats`) and `state` (`updating` while a keeper of the aemorph runs or waits, `_updating`, else
        `idle`)."""
        chats = chat.aemorph_chats(self.root, aemorph)
        last = max((listed["last"] for listed in chats if isinstance(listed["last"], str)), default=None)
        return {"id": aemorph, "name": meta["name"], "pinned": meta["pinned"], "archived": meta["archived"],
                "created": meta["created"], "last": meta["created"] if last is None else last, "chats": len(chats),
                "state": "updating" if self._updating(aemorph) else "idle"}

    def aemorph_list(self) -> dict[str, Any]:
        """`GET /aemorphs`: each aemorph of the root (each folder under `state/lobby/aemorphs/` whose name is an
        aemorph id and whose meta file reads, `aemorph.read_meta`), as `_aemorph_entry` gives it, the last activity
        first (tie: the id, descending). A folder of another name, or whose meta file does not read, is no aemorph."""
        found = []
        for aemorph in aemorphs.ids(self.root):
            meta = aemorphs.read_meta(self.root, aemorph) if _valid_aemorph(aemorph) else None
            if meta is not None:
                found.append(self._aemorph_entry(aemorph, meta))
        found.sort(key=lambda entry: (str(entry["last"]), entry["id"]), reverse=True)
        return {"aemorphs": found}

    def _aemorph_view(self, aemorph: str) -> dict[str, Any]:
        """One aemorph as `GET /aemorph` gives it: its entry in the list, then `about`, `instructions` and `memory`
        (the two texts as its files hold them, `aemorph.read_text`), `bounds` (`chat.INSTRUCTIONS_BOUND` and
        `chat.MEMORY_BOUND`), `keeper_usd` (the sum of the log's `cost_usd`, `aemorph.spent`) and `log` (the last
        `aemorph.ROWS` entries of the log, the newest first, each as a row with no `before` and no `after`)."""
        meta = self._aemorph_meta(aemorph)
        view = {**self._aemorph_entry(aemorph, meta), "about": meta["about"],
                "instructions": aemorphs.read_text(self.root.aemorph_instructions_file(aemorph)),
                "memory": aemorphs.read_text(self.root.aemorph_memory_file(aemorph)),
                "bounds": {"instructions": chat.INSTRUCTIONS_BOUND, "memory": chat.MEMORY_BOUND}}
        entries = aemorphs.read_log(self.root, aemorph)
        return {**view, "keeper_usd": aemorphs.spent(entries),
                "log": [aemorphs.row(entry) for entry in reversed(entries[-aemorphs.ROWS:])]}

    def aemorph_page(self, query: str) -> dict[str, Any]:
        """`GET /aemorph?id=<id>`: one aemorph (`_aemorph_view`). `id` once and not empty (`_query_one`), then an
        aemorph id (`400`), then an aemorph that exists (`404`)."""
        aemorph = _query_one("/aemorph", query, "id")
        if not _valid_aemorph(aemorph):
            raise console.Refused(400, AEMORPH_INVALID)
        return self._aemorph_view(aemorph)

    def make_aemorph(self, body: dict[str, Any]) -> tuple[int, dict[str, Any]]:
        """`POST /aemorphs {"name", "about", "from"?}`: make one aemorph (`aemorph.create`: its folder,
        `instructions.md` with the `about` text, an empty `memory.md`, the operator's `start` entry of its log, then its
        meta file), register one keeper call with no exchange, which writes the first instructions from `about`
        (`_keeper_start`), and answer the aemorph as `GET /aemorph` gives it then (`state` `updating`); the keeper
        starts once that answer is made, and the answer never waits for it. `name` is 1 to `aemorph.NAME_LIMIT`
        characters once its outer white space is removed, and that form is kept; `about` is a text of 1 to
        `chat.INSTRUCTIONS_BOUND` characters (the bound of the instructions that it becomes) that is not white space
        only; neither holds a lone surrogate (`aemorph.encodable`). With `from` (`_from_chat`, a
        thread of the chat home that holds a turn), the start is from that chat: the chat moves into the new aemorph as
        its first chat (`_start_from`), the `start` entry names it in `chat`, the keeper's call is told it
        (`from_chat`) and writes the first memory too, and the answer adds `moved`. A body with no `from` is answered as
        before. The refusals come in the order `docs/console-api.md` § Aemorphs lists; a refusal writes nothing."""
        name, about = body.get("name"), body.get("about")
        if not aemorphs.valid_name(name):
            raise console.Refused(400, f"name must be a string of 1 to {aemorphs.NAME_LIMIT} characters")
        if not aemorphs.encodable(name):
            raise console.Refused(400, "name must hold no lone surrogate")
        if not isinstance(about, str) or not about.strip():
            raise console.Refused(400, "about must be a non-empty string")
        if len(about) > chat.INSTRUCTIONS_BOUND:  # `about` is the first instructions
            raise console.Refused(400, f"about is longer than {chat.INSTRUCTIONS_BOUND} characters, the bound of the "
                                       "instructions")
        if not aemorphs.encodable(about):
            raise console.Refused(400, "about must hold no lone surrogate")
        source = self._from_chat(body)
        if source is None:
            made = aemorphs.create(self.root, name, about)
            start = self._keeper_start(made, None)
            try:
                return 200, self._aemorph_view(made)
            finally:
                start()
        made = self._start_from(source, name, about)
        start = self._keeper_start(made, None, source)
        try:
            return 200, {**self._aemorph_view(made), "moved": source}
        finally:
            start()

    def _from_chat(self, body: dict[str, Any]) -> str | None:
        """The `from` of a start: None when the body has no `from` key; else a thread id (`chat.valid_thread`, null
        included: `400 "from is not a valid id"`) of a thread of the chat home that holds a turn (`404 "no chat
        <id>"`)."""
        if FROM not in body:
            return None
        source = body[FROM]
        if not chat.valid_thread(source):
            raise console.Refused(400, FROM_INVALID)
        self._about_chat(source)
        return source

    def _start_from(self, source: str, name: str, about: str) -> str:
        """Make the aemorph of a start from the thread `source` of the chat home, and move that thread into it as its
        first chat; its id. First the thread's slot in the in-flight table (`_hold_move`: the `409` while a chat of
        it, or a question chat about it, is in flight; after it, no send to it and no question chat about it starts),
        then its file lock (no upload or removal of its files runs) and the thread meta lock (no title, pin or archive
        mark is written), then the check that it still holds a turn (the `404`), then the aemorph with no meta file
        (`aemorph.create`, its `start` entry names `source`), then the aemorph's lock and its meta lock, then the move
        (`aemorph.move_chat`: the digests, one rename, the digests again), then the meta file (`aemorph.publish`), only
        once the move counts: until then no route knows the aemorph (`404 "no aemorph <id>"`) and `GET /aemorphs` does
        not list it. Each lock is let go after that. A move that did not count is its `500`: when the thread's folder
        is back in its place, the new aemorph is removed first (`aemorph.discard`), and the answer also tells a folder
        of it that stays; when the folder could not be put back, nothing is removed, and no meta file is written. A
        meta file that cannot be written after the move is a `500` that says where the chat is, and nothing is
        removed."""
        self._hold_move(source)
        try:
            with self._file_lock(_store_key(None, source)), self._thread_meta_writing:
                self._about_chat(source)  # again, under the hold: a start before this one may have moved it
                made = aemorphs.create(self.root, name, about, source)
                with self._aemorph_lock(made), self._aemorph_meta_lock(made):
                    try:
                        aemorphs.move_chat(self.root, source, made)
                    except aemorphs.MoveFailed as failed:
                        if failed.back and not aemorphs.discard(self.root, made):
                            raise console.Refused(500, f"{failed}; the folder of the new aemorph stays at "
                                                       f"{self.root.aemorph_dir(made).absolute()}") from None
                        raise
                    try:
                        aemorphs.publish(self.root, made, name, about)
                    except OSError as exc:
                        raise console.Refused(500, f"chat {source} moved, but the meta file of the aemorph {made} "
                                                   f"cannot be written: {exc}; its folder is now "
                                                   f"{self.root.thread_dir(None, source, aemorph=made).absolute()}"
                                              ) from None
        finally:
            self._free_move(source)
        return made

    def write_aemorph_meta(self, body: dict[str, Any]) -> tuple[int, dict[str, Any]]:
        """`POST /aemorph/meta {"id", "name"?, "pinned"?, "archived"?}`: each key that is present replaces its value
        in the aemorph's meta file, and each that is absent keeps it; the answer is the three values after the write.
        The checks are those of a creation for `name` and those of a thread's meta for the two marks
        (`_aemorph_change`). The read, the change and the rename are one step under the aemorph's meta lock
        (`_aemorph_meta_lock`), never its lock, so the write answers at once while a keeper runs. The refusals come in
        the order `docs/console-api.md` § Aemorphs lists."""
        if "id" not in body:
            raise console.Refused(400, "meta needs id")
        aemorph = body["id"]
        if not _valid_aemorph(aemorph):
            raise console.Refused(400, AEMORPH_INVALID)
        self._aemorph_meta(aemorph)
        change = _aemorph_change(body)
        with self._aemorph_meta_lock(aemorph):
            meta = {**self._aemorph_meta(aemorph), **change}
            try:
                aemorphs.write_meta(self.root, aemorph, meta)
            except OSError as exc:
                raise console.Refused(500, f"aemorph meta: {exc}") from None
        return 200, {"meta": {key: meta[key] for key in AEMORPH_KEYS}}

    # --- the keeper ---

    def _updating(self, aemorph: str) -> bool:
        """A keeper call of the aemorph runs or waits (`_keeper_start`)."""
        with self._keeping:
            return aemorph in self._keepers

    def wait_keepers(self, timeout: float | None = None) -> bool:
        """Wait until no keeper call runs or waits, on any aemorph: true once none does, false when `timeout` seconds
        passed first. Not a route: the battery waits on it."""
        with self._keeping:
            return self._keeping.wait_for(lambda: not self._keepers, timeout)

    def _keeper_start(self, aemorph: str, exchange: dict[str, Any] | None,
                      moved: str | None = None, steer: str | None = None) -> Callable[[], None]:
        """Register one keeper call of the aemorph, so its `state` is `updating` from now, and give what starts it: a
        thread of its own (`_keep`). `exchange` is `{"chat", "turn", "ask", "reply"}`, or None after a creation and
        for a steer; `moved` is the chat that a start from a chat moved into the aemorph, or None; `steer` is the
        operator's words of a steer (`steer_aemorph`), or None. A steer registers only while no keeper of the aemorph
        runs or waits: else `409 "aemorph <id> is updating"`, and nothing is registered (the check and the count are one
        step). Once the lobby closes, nothing is registered and the start does nothing."""
        with self._keeping:
            if self._keepers_closed:
                return _nothing
            if steer is not None and aemorph in self._keepers:
                raise console.Refused(409, f"aemorph {aemorph} is updating")
            self._keepers[aemorph] = self._keepers.get(aemorph, 0) + 1

        def start() -> None:
            try:
                threading.Thread(target=self._keep, args=(aemorph, exchange, moved, steer), name="protean-keeper",
                                 daemon=True).start()
            except RuntimeError as exc:  # no thread can start: the call never runs
                self.echo(f"lobby: the keeper of the aemorph {aemorph} did not start: {exc}")
                self._kept_one(aemorph)

        return start

    def _kept_one(self, aemorph: str) -> None:
        """One keeper call of the aemorph ran, or was dropped: it no longer counts, and each wait looks again."""
        with self._keeping:
            left = self._keepers.get(aemorph, 1) - 1
            if left > 0:
                self._keepers[aemorph] = left
            else:
                self._keepers.pop(aemorph, None)
            self._keeping.notify_all()

    def _keep(self, aemorph: str, exchange: dict[str, Any] | None, moved: str | None = None,
              steer: str | None = None) -> None:
        """One keeper call (`graph/keeper.py`), in its own thread: it waits for the aemorph's lock and holds it for
        the whole call, so one keeper runs at a time for an aemorph and each reads the two texts that the one before
        wrote. A keeper whose lobby closed while it waited is dropped, with no entry and no spend. One that cannot be
        prepared (the aemorph, a text, the log, the profile, the prompt or the config cannot be read) makes no call and
        writes no entry; the lobby's output tells it. Else the call runs through the `keeper` runner, and its entry is
        written once (`keeper.run`), or by the close while it is out; a close before the call starts cuts it, and the
        runner is never called. `moved` is the chat of a start from a chat, which the message names in `from_chat`, and
        `steer` the operator's words of a steer, which the message holds in `steer`."""
        try:
            with self._aemorph_lock(aemorph):
                with self._keeping:
                    if self._keepers_closed:
                        return
                try:
                    keeping = keepers.prepare(self.root, aemorph, self._caps(), exchange, moved, steer)
                except (console.Refused, OSError, ValueError) as exc:
                    self.echo(f"lobby: the keeper of the aemorph {aemorph} did not start: {exc}")
                    return
                with self._keeping:
                    if self._keepers_closed:
                        return
                    self._kept.add(keeping)
                try:
                    keepers.run(keeping, self.keeper, self.echo)
                finally:
                    with self._keeping:
                        self._kept.discard(keeping)
        finally:
            self._kept_one(aemorph)

    # --- the edit and the put-back of a text ---

    @contextmanager
    def _text_lock(self, aemorph: str) -> Iterator[None]:
        """The aemorph's lock for an edit or a put-back of the operator: `409 "aemorph <id> is updating"` while a
        keeper of the aemorph runs or waits, before the lock is taken and again under it. A request never waits for a
        keeper's call: it looks for one each `TEXT_POLL_SECONDS` while the lock is held."""
        lock = self._aemorph_lock(aemorph)
        updating = console.Refused(409, f"aemorph {aemorph} is updating")
        while True:
            if self._updating(aemorph):
                raise updating
            if lock.acquire(timeout=TEXT_POLL_SECONDS):
                break
        try:
            if self._updating(aemorph):
                raise updating
            yield
        finally:
            lock.release()

    def _text_path(self, aemorph: str, text: str) -> Path:
        return (self.root.aemorph_instructions_file if text == "instructions"
                else self.root.aemorph_memory_file)(aemorph)

    def _put_text(self, aemorph: str, text: str, value: str, kind: str, why: str | None = None) -> None:
        """Under the aemorph's lock (`_text_lock`): the text set to `value` with one entry of the operator, its text of
        before kept in the entry, which is written first. A value equal to the text now changes nothing and writes no
        entry. A text, or the log, that cannot be read or written is a `500`."""
        with self._text_lock(aemorph):
            path = self._text_path(aemorph, text)
            current = aemorphs.read_text(path)
            if value == current:
                return
            try:
                aemorphs.append_log(self.root, aemorph, aemorphs.fields("operator", kind, {text: current},
                                                                         {text: value}, why=why))
            except OSError as exc:
                raise console.Refused(500, f"aemorph log: {exc}") from None
            try:
                aemorphs.write_text(path, value)
            except OSError as exc:
                raise console.Refused(500, f"aemorph texts: {exc}") from None

    def _named_aemorph(self, body: dict[str, Any], route: str) -> str:
        """The aemorph of an edit's, a put-back's or a steer's body: `id` present (`<route> needs id`), an aemorph id
        (`400`), an aemorph that exists (`404`)."""
        if "id" not in body:
            raise console.Refused(400, f"{route} needs id")
        aemorph = body["id"]
        if not _valid_aemorph(aemorph):
            raise console.Refused(400, AEMORPH_INVALID)
        self._aemorph_meta(aemorph)
        return aemorph

    def write_aemorph_text(self, body: dict[str, Any]) -> tuple[int, dict[str, Any]]:
        """`POST /aemorph/text {"id", "text": "instructions" | "memory", "value"}`: the operator's edit. The text is
        written whole, with one entry of the operator (`kind` `edit`), and the answer is the aemorph as `GET /aemorph`
        gives it. A value over the text's bound is a `400` that names the bound; a value with a lone surrogate
        (`aemorph.encodable`) is a `400` too, before anything is written; a value equal to the text now changes
        nothing and writes no entry; an archived aemorph still takes an edit. The refusals come in the order
        `docs/console-api.md` § Aemorphs lists."""
        aemorph = self._named_aemorph(body, "text")
        text, value = body.get("text"), body.get("value")
        if text not in aemorphs.TEXTS:
            raise console.Refused(400, TEXT_INVALID)
        if not isinstance(value, str):
            raise console.Refused(400, "value must be a string")
        bound = keepers.BOUNDS[text]
        if len(value) > bound:
            raise console.Refused(400, f"value is longer than {bound} characters, the bound of the {text}")
        if not aemorphs.encodable(value):  # before the entry: the log never names a change that the write cannot make
            raise console.Refused(400, "value must hold no lone surrogate")
        self._put_text(aemorph, text, value, "edit")
        return 200, self._aemorph_view(aemorph)

    def restore_aemorph_text(self, body: dict[str, Any]) -> tuple[int, dict[str, Any]]:
        """`POST /aemorph/restore {"id", "entry": <n>, "text": "instructions" | "memory"}`: the operator's put-back. The
        text is set to the bytes of the `before` text of entry `n` of the log, with one new entry of the operator
        (`kind` `restore`, its `why` names the entry), and the answer is the aemorph as `GET /aemorph` gives it. An
        entry that did not change that text is a `400`, an entry that the log does not hold a `404`; a text that is the
        same as the text now changes nothing and writes no entry; an archived aemorph still takes a put-back. The
        refusals come in the order `docs/console-api.md` § Aemorphs lists."""
        aemorph = self._named_aemorph(body, "restore")
        text, n = body.get("text"), body.get("entry")
        if text not in aemorphs.TEXTS:
            raise console.Refused(400, TEXT_INVALID)
        if not isinstance(n, int) or isinstance(n, bool) or n < 1:
            raise console.Refused(400, ENTRY_INVALID)
        found = aemorphs.log_entry(self.root, aemorph, n)
        if found is None:
            raise console.Refused(404, f"aemorph {aemorph} has no entry {n}")
        changed, before = found.get("changed"), found.get("before")
        if not (isinstance(changed, list) and text in changed and isinstance(before, dict)
                and isinstance(before.get(text), str)):
            raise console.Refused(400, f"entry {n} did not change the {text}")
        self._put_text(aemorph, text, before[text], "restore", f"Put back the {text} as it was before entry {n}.")
        return 200, self._aemorph_view(aemorph)

    def steer_aemorph(self, body: dict[str, Any]) -> tuple[int, dict[str, Any]]:
        """`POST /aemorph/steer {"id", "text"}`: the operator's steer, the words that say how the aemorph must change.
        One keeper call with those words as `steer` and no exchange is registered (`_keeper_start`), so the aemorph is
        `updating` from here, and the answer is the aemorph as `GET /aemorph` gives it then; the keeper starts once that
        answer is made, as after a creation, and the answer never waits for it. The keeper rewrites the instructions
        from the words, and the memory only when they ask for it; its entry has the kind `steer` and holds the words as
        they were sent (`keeper.Keeping`). One press makes one call, under the keeper's cap; no other route starts the
        call of a steer. The refusals come in the order `docs/console-api.md` § Aemorphs lists: the id
        (`_named_aemorph`), then `text` (a string that is not white space only, of at most `chat.TEXT_LIMIT`
        characters, that UTF-8 can encode, `aemorph.encodable`), then `409` for an archived aemorph, then `409` while a
        keeper of the aemorph runs or waits. A refusal writes nothing and starts no call."""
        aemorph = self._named_aemorph(body, "steer")
        words = body.get("text")
        if not isinstance(words, str) or not words.strip():
            raise console.Refused(400, "text must be a non-empty string")
        if len(words) > chat.TEXT_LIMIT:
            raise console.Refused(400, f"text is longer than {chat.TEXT_LIMIT} characters")
        if not aemorphs.encodable(words):
            raise console.Refused(400, "text must hold no lone surrogate")
        if self._aemorph_meta(aemorph)["archived"]:
            raise console.Refused(409, f"aemorph {aemorph} is archived")
        start = self._keeper_start(aemorph, None, steer=words)
        try:
            return 200, self._aemorph_view(aemorph)
        finally:
            start()

    def aemorph_log(self, query: str) -> dict[str, Any]:
        """`GET /aemorph/log?id=<id>&entry=<n>`: `{"entry": ...}`, entry `n` of the aemorph's log whole, with its
        `before` and `after`. `id` as on `GET /aemorph`, then `entry` once and not empty, a whole number of 1 or more
        (`400`), and an entry that the log holds (`404`)."""
        aemorph = _query_one("/aemorph/log", query, "id")
        if not _valid_aemorph(aemorph):
            raise console.Refused(400, AEMORPH_INVALID)
        self._aemorph_meta(aemorph)
        value = _query_one("/aemorph/log", query, "entry")
        if not (value.isascii() and value.isdigit()) or int(value) < 1:
            raise console.Refused(400, ENTRY_INVALID)
        n = int(value)
        found = aemorphs.log_entry(self.root, aemorph, n)
        if found is None:
            raise console.Refused(404, f"aemorph {aemorph} has no entry {n}")
        return {"entry": found}


def _nothing() -> None:
    """The start of a keeper call that the closed lobby did not register."""


def _aemorph_change(body: dict[str, Any]) -> dict[str, Any]:
    """The keys of an aemorph's meta write that are present, checked, in the order of their refusals: none of the
    three is a `400`; a name is a string of 1 to `aemorph.NAME_LIMIT` characters once its outer white space is removed
    (that form is kept) with no lone surrogate, as at a creation; `pinned` and `archived` are true or false, as in a
    thread's meta."""
    if not any(key in body for key in AEMORPH_KEYS):
        raise console.Refused(400, "meta needs name, pinned or archived")
    change: dict[str, Any] = {}
    if "name" in body:
        if not aemorphs.valid_name(body["name"]):
            raise console.Refused(400, f"name must be a string of 1 to {aemorphs.NAME_LIMIT} characters")
        if not aemorphs.encodable(body["name"]):
            raise console.Refused(400, "name must hold no lone surrogate")
        change["name"] = body["name"].strip()
    for key in ("pinned", "archived"):
        if key in body:
            if not isinstance(body[key], bool):
                raise console.Refused(400, f"{key} must be true or false")
            change[key] = body[key]
    return change
