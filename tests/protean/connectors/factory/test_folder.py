"""Everything of the factory is in its own folders (the connectors SPEC, decisions 2 and 4): its dry scenarios by
name, its guide section, and its end-to-end script. A delete of `src/protean/connectors/factory/` and of this folder
takes each of them, and the core keeps no word about the factory.

A clone without the guide section or without the end-to-end script skips the test of that file.
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

from protean import cli, dry
from protean.graph import connectors

SCENARIOS = ("factory", "factory-fix", "factory-fix-fail")
GUIDE = connectors.FOLDER / "factory" / "guide.tex"
E2E = connectors.FOLDER / "factory" / "e2e.py"


def test_the_dry_scenarios_of_the_factory_are_known_by_name(capsys: pytest.CaptureFixture[str]):
    """The error of an unknown scenario names the factory's three beside the core's (it moved from `test_cli.py`)."""
    assert cli.main(["dry", "nope"]) == 2
    assert ("unknown scenario 'nope' (known: branch, deps, deps-blocked, deps-broken, deps-delivery-only, dry, "
            "factory, factory-fix, factory-fix-fail, question, stuck, think, think-rest, weaken)"
            in capsys.readouterr().err)
    assert {dry.scenario_connector(name) for name in SCENARIOS} == {"factory"}


@pytest.mark.skipif(not GUIDE.is_file(), reason="this clone carries no guide section of the factory")
def test_the_factory_s_guide_section_is_in_its_folder_and_names_each_of_its_scenarios():
    """The README names the core's scenarios only; the factory's section names its own, as its folder holds them."""
    shell = connectors.load("factory")
    section = shell.instructions.parent / "guide.tex"
    body = section.read_text(encoding="utf-8")
    assert body.startswith("\\section{The factory}")
    table = body[body.index("\\subsection{Its dry scenarios}"):]
    named = re.findall(r"^\\code\{([a-z-]+)\} &", table, re.MULTILINE)
    held = sorted(p.name for p in shell.scenarios.iterdir() if (p / "director.jsonl").is_file())
    assert sorted(named) == held == sorted(SCENARIOS)


@pytest.mark.skipif(not E2E.is_file(), reason="this clone carries no end-to-end script of the factory")
def test_the_end_to_end_script_is_in_the_folder_and_finds_the_repository():
    """`python -m protean.connectors.factory.e2e` runs from the repository's root: its paths are the repository's."""
    from protean.connectors.factory import e2e

    assert e2e.REPO == dry.REPO and e2e.SHIM.is_dir() and (e2e.REPO / "brain" / "protean" / "config.json").is_file()
    assert Path(e2e.__file__).resolve() == connectors.FOLDER / "factory" / "e2e.py"
