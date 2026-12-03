"""The size guard: no Python file of the source passes 1,000 lines.

Each read of a large file costs the change that needs it. The cap holds each `src/protean/**/*.py`. The files that
passed the cap when the guard came are in `LISTED`, each with its count of lines then. A listed file must not grow,
and a listed file at the cap or under it leaves the table, so a split of a listed file removes its row. A count of
lines is the count of `wc -l`.
"""

from __future__ import annotations

from collections.abc import Mapping
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SOURCE = REPO / "src" / "protean"
CAP = 1000
# Each file over the cap, by its path under src/protean/, with the most lines that it can have. A row only goes down.
LISTED = {
    "beat.py": 1820,
    "graph/connectors.py": 1416,
    "graph/console.py": 1195,
    "graph/chat.py": 1166,
    "state.py": 1080,
}


def lines(path: Path) -> int:
    """The count of lines as `wc -l` gives it: the newline characters of the file."""
    return path.read_bytes().count(b"\n")


def sizes() -> dict[str, int]:
    """Each Python file of the source, by its path under `src/protean/`, with its count of lines."""
    return {path.relative_to(SOURCE).as_posix(): lines(path) for path in sorted(SOURCE.rglob("*.py"))}


def problems(counts: Mapping[str, int], listed: Mapping[str, int]) -> list[str]:
    """Each break of the size rule, one text for each file. `counts` is each file with its count of lines, `listed`
    the table. A listed file that is not in `counts` has no line, so it must leave the table too."""
    found = []
    for path in sorted(set(counts) | set(listed)):
        count = counts.get(path, 0)
        if path not in listed:
            if count > CAP:
                found.append(f"{path} has {count} lines, over the cap of {CAP}: split the file")
        elif count > listed[path]:
            found.append(f"{path} has {count} lines, and its row in LISTED allows {listed[path]}: a listed file "
                         "must not grow")
        elif count <= CAP:
            found.append(f"{path} has {count} lines, at the cap of {CAP} or under it: the file must leave the table, "
                         "so remove its row from LISTED")
    return found


def test_a_file_that_is_not_in_the_table_fails_at_1001_lines():
    found = problems({"scratch.py": 1001}, {})
    assert len(found) == 1 and found[0].startswith("scratch.py has 1001 lines, over the cap"), found


def test_a_listed_file_that_grew_by_one_line_fails():
    found = problems({"big.py": 1501}, {"big.py": 1500})
    assert len(found) == 1 and "must not grow" in found[0], found


def test_a_listed_file_at_the_cap_fails_and_must_leave_the_table():
    found = problems({"big.py": 1000}, {"big.py": 1500})
    assert len(found) == 1 and found[0].startswith("big.py has 1000 lines") and "must leave the table" in found[0], found
    gone = problems({}, {"big.py": 1500})
    assert len(gone) == 1 and gone[0].startswith("big.py has 0 lines") and "must leave the table" in gone[0], gone


def test_a_clean_mapping_gives_no_problem():
    counts = {"small.py": 1000, "big.py": 1500, "shrunk.py": 1200}
    assert problems(counts, {"big.py": 1500, "shrunk.py": 1300}) == []


def test_each_source_file_keeps_the_size_rule():
    found = problems(sizes(), LISTED)
    assert not found, "the size rule of src/protean/ is broken:\n" + "\n".join(found)
