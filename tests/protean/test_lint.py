"""The lint guard: ruff finds nothing in the source and the tests.

The rules are the default rules of the ruff version that the `dev` group of `pyproject.toml` pins, less the rules that
its `[tool.ruff]` turns off, each with its reason. A finding fails the battery here, with the lines of ruff in the
message. The positive control shows that the guard can fail: ruff finds an unused import in a scratch file.
"""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
CONFIG = REPO / "pyproject.toml"


def ruff(*args: str | Path, cwd: Path = REPO) -> subprocess.CompletedProcess[str]:
    """One run of `ruff check` through the interpreter of the battery, so the pinned version runs."""
    return subprocess.run([sys.executable, "-m", "ruff", "check", *map(str, args)], cwd=cwd, capture_output=True,
                          text=True, timeout=120)


def test_ruff_finds_nothing_in_the_source_and_the_tests():
    done = ruff("src", "tests")
    assert done.returncode == 0, (f"ruff check src tests ended with exit {done.returncode}. Fix each finding, or "
                                  f"turn its rule off in pyproject.toml with its reason:\n{done.stdout}{done.stderr}")


def test_ruff_finds_an_unused_import_in_a_scratch_file(tmp_path: Path):
    scratch = tmp_path / "scratch.py"
    scratch.write_text("import json\n")
    done = ruff("--no-cache", "--config", CONFIG, scratch, cwd=tmp_path)
    assert done.returncode != 0 and "F401" in done.stdout, (f"ruff did not find the unused import (exit "
                                                           f"{done.returncode}):\n{done.stdout}{done.stderr}")
