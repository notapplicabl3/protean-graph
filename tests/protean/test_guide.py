"""The guide (`docs/guide/`) follows the code.

The guide is the reader's reference to what the brain does: one section file for each part, built into one PDF
together with the app's half. A section names the parts it is the home of with `\\covers{kind}{name}`, and states a
value of `config.json` with `\\capvalue{key}{value}`. These tests compare both with the code, in both directions: a
part that exists has a home in the guide, and the guide names no part that is gone. So a change that adds or removes a
verb, a console operation, a move, a node, a lobby route, a mode or a config key fails here until the guide follows.
A connector's section is in its own folder (`src/protean/connectors/<name>/guide.tex`), so a delete of the folder takes
its section too. A connector's default ceilings, which its folder ships, count as config keys by the dotted name
`connectors.<name>.<limit>`, and its own section states them: a `connectors` entry in the config is only an override,
which the operator adds. A change in how an existing part behaves is not visible here: the map's rule covers it.

A clone without the guide folder skips these tests.
"""

from __future__ import annotations

import argparse
import json
import re
from pathlib import Path

import pytest

from protean import cli, state
from protean.graph import connectors, graph, lobby

REPO = Path(__file__).resolve().parents[2]
GUIDE = REPO / "docs" / "guide"
CONFIG = REPO / "brain" / "protean" / "config.json"
CONNECTORS = REPO / "src" / "protean" / "connectors"  # each connector's own section: `<name>/guide.tex`
NAME = re.compile(r"\d\d-[a-z0-9-]+\.tex")
OWN = re.compile(r"connectors/[a-z0-9_]+/guide\.tex")  # the name of a connector's section in `sections`
COVERS = re.compile(r"\\covers\{([a-z]+)\}\{([^{}]+)\}")
CAPVALUE = re.compile(r"\\capvalue\{([^{}]+)\}\{([^{}]+)\}")
HOW = ("the guide must follow the code: change the section file in docs/guide/ that is the home of this part, or add "
       "one (the rule and the build command are in CLAUDE.md)")

pytestmark = pytest.mark.skipif(not GUIDE.is_dir(), reason="this clone carries no guide folder")


def sections() -> dict[str, str]:
    """Each section file by its name: the files of `docs/guide/`, then each connector's `guide.tex`, named
    `connectors/<name>/guide.tex`."""
    files = {path.name: path.read_text() for path in sorted(GUIDE.glob("*.tex"))}
    files.update({f"connectors/{path.parent.name}/guide.tex": path.read_text()
                  for path in sorted(CONNECTORS.glob("*/guide.tex"))})
    return files


def text() -> str:
    return "\n".join(sections().values())


def subcommands(parser: argparse.ArgumentParser) -> dict[str, argparse.ArgumentParser]:
    (action,) = [a for a in parser._actions if isinstance(a, argparse._SubParsersAction)]
    return dict(action.choices)


def parts() -> dict[str, set[str]]:
    """Each kind of part and the names that exist now, read from the code."""
    verbs = subcommands(cli.build_parser())
    return {
        "verb": set(verbs),
        "ctl": set(subcommands(verbs["ctl"])),
        "move": set(graph.FIRES),
        "node": {node.name for node in graph.NODES},
        "route": set(lobby.GETS) | set(lobby.POSTS),
        "mode": set(state.MODES),
    }


def test_each_section_file_is_one_section_with_balanced_braces_and_no_package():
    files = sections()
    assert files, "docs/guide/ holds no section file"
    for name, body in files.items():
        assert NAME.fullmatch(name) or OWN.fullmatch(name), (f"{name}: a section file is NN-name.tex, and its number "
                                                            "gives its place; a connector's is its folder's guide.tex")
        assert body.startswith("\\section{"), f"{name}: the first line is its \\section{{...}}"
        assert len(re.findall(r"\\section\{", body)) == 1, f"{name}: one file holds one section"
        bare = re.sub(r"\\[{}]", "", body)
        assert bare.count("{") == bare.count("}"), f"{name}: the braces do not balance"
        for banned in ("\\usepackage", "\\input", "\\include", "\\newcommand", "\\begin{document}"):
            assert banned not in body, f"{name}: {banned} belongs to the preamble, not to a section"
        assert "``" not in body, f'{name}: write a quotation with plain double quotes ("..."); the page prints `` as it is'


def test_each_part_that_exists_has_a_home_in_the_guide():
    named = set(COVERS.findall(text()))
    missing = sorted((kind, name) for kind, names in parts().items() for name in names if (kind, name) not in named)
    assert not missing, (f"no section carries {', '.join(f'\\covers{{{k}}}{{{n}}}' for k, n in missing)}; " + HOW)


def test_the_guide_names_no_part_that_is_gone():
    exist = parts()
    gone = sorted((kind, name) for kind, name in COVERS.findall(text()) if name not in exist.get(kind, ()))
    assert not gone, (f"the guide still carries {', '.join(f'\\covers{{{k}}}{{{n}}}' for k, n in gone)}, and the code "
                      "has no such part (the kinds are " + ", ".join(sorted(exist)) + "); " + HOW)


def config_values() -> dict[str, object]:
    """Each value of `config.json` by its key (the top-level values that are no object), and each connector's default
    ceilings, which its folder ships, as `connectors.<name>.<limit>`."""
    data = json.loads(CONFIG.read_text())
    values = {key: value for key, value in data.items() if not isinstance(value, dict)}
    for name, connector in connectors.found().items():
        values.update({f"connectors.{name}.{key}": value for key, value in connector.limits.items()})
    return values


def test_each_value_of_the_config_is_in_the_guide_and_equal_to_the_file():
    config = config_values()
    stated = CAPVALUE.findall(text())
    absent = sorted(set(config) - {key for key, _ in stated})
    assert not absent, f"no section states {', '.join(f'\\capvalue{{{key}}}{{...}}' for key in absent)}; " + HOW
    for key, shown in stated:
        assert key in config, f"\\capvalue{{{key}}}{{{shown}}}: config.json has no key {key}; " + HOW
        value = config[key]
        # A boolean (`chat_web`, 2026-11-29) is stated as `config.json` writes it: `true` or `false`.
        same = (shown == json.dumps(value) if isinstance(value, bool) else shown == value if isinstance(value, str)
                else float(shown.replace(",", "")) == float(value))
        assert same, f"\\capvalue{{{key}}}{{{shown}}}: config.json says {value!r}; " + HOW


def test_each_connector_has_its_own_section_in_its_folder_and_it_states_the_folder_s_defaults():
    """The section of a connector is `guide.tex` in its folder, and the values of its default ceilings are stated
    there, not in a section of `docs/guide/`."""
    stated = {name: {key for key, _ in CAPVALUE.findall(body)} for name, body in sections().items()}
    for name, connector in connectors.found().items():
        own = f"connectors/{name}/guide.tex"
        assert own in stated, f"the connector {name} has no section: add src/protean/connectors/{name}/guide.tex"
        keys = {f"connectors.{name}.{key}" for key in connector.limits}
        assert keys <= stated[own], f"{own} must state {', '.join(sorted(keys - stated[own]))}"
        assert not any(keys & found for file, found in stated.items() if file != own), f"{name}: state it in {own}"


def test_the_shipped_config_holds_no_entry_of_a_connector():
    """The folder's defaults apply: `connectors.<name>` in `config.json` is only an override that the operator adds."""
    assert json.loads(CONFIG.read_text()).get("connectors", {}) == {}
