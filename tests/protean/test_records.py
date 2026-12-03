"""The record guard: the two records that each session reads first stay small.

`CLAUDE.md` is the map: the purpose, the task table and the rules. `docs/STATE.md` is the present. Each has a cap in
bytes. A dated entry goes to `docs/LOG.md`, which has no cap, because no route says to read it first.

A clone without the state file skips these tests.
"""

from __future__ import annotations

from pathlib import Path

import pytest

REPO = Path(__file__).resolve().parents[2]
# Each record with a cap, by its path in the repository, with the most bytes that it can have.
CAPS = {"CLAUDE.md": 16_000, "docs/STATE.md": 24_000}

pytestmark = pytest.mark.skipif(not (REPO / "docs" / "STATE.md").is_file(), reason="this clone carries no state file")


def problem(name: str, size: int, cap: int) -> str | None:
    """The text for a record of more than `cap` bytes, or None for a record at its cap or under it."""
    if size <= cap:
        return None
    return (f"{name} has {size} bytes, over its cap of {cap}: move a dated entry to docs/LOG.md, and move a "
            "description of behaviour to the document that owns it")


def test_a_record_over_its_cap_fails_and_a_record_at_its_cap_does_not():
    assert problem("docs/STATE.md", 24_001, 24_000) == (
        "docs/STATE.md has 24001 bytes, over its cap of 24000: move a dated entry to docs/LOG.md, and move a "
        "description of behaviour to the document that owns it")
    assert problem("docs/STATE.md", 24_000, 24_000) is None
    assert problem("CLAUDE.md", 0, 16_000) is None


def test_the_map_and_the_present_are_under_their_caps():
    found = [problem(name, (REPO / name).stat().st_size, cap) for name, cap in CAPS.items()]
    assert found == [None, None], [text for text in found if text]
