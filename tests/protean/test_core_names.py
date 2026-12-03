"""The core names no connector (the connectors SPEC, decision 9), so a delete of a connector's folder leaves the core
with no word about that connector.

The core paths (`CORE`) are the brain's own code, its seat prompts and doctrine, its shipped config and profile
example, the console contract and the core sections of the guide. A core path fails here when its name or its text
holds the name of a connector folder (`src/protean/connectors/<name>/`), in any case, also inside a longer word. The
fixed word `factory` is checked too, so the test keeps its teeth after that folder is deleted. The Python identifier
`default_factory` is no hit. `scripts/connector_gone.py` runs the same search on a copy of the tree.

This file reads tracked text only, with the standard library, so the script can load it by its path.
"""

from __future__ import annotations

from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
CORE = ("src/protean/*.py", "src/protean/graph/**/*", "brain/protean/*.md", "brain/protean/doctrine/**/*",
        "brain/protean/config.json", "brain/protean/operator.example.json", "docs/console-api.md", "docs/guide/**/*")
FIXED = ("factory",)  # the first connector's name, checked after its folder is gone too
EXEMPT = ("default_factory",)  # a word of the Python standard library


def core_files(repo: Path) -> list[Path]:
    """Each file of the core paths, sorted; a `__pycache__` folder is no part of the core."""
    found = {path for pattern in CORE for path in repo.glob(pattern) if path.is_file()}
    return sorted(path for path in found if "__pycache__" not in path.relative_to(repo).parts)


def connector_names(repo: Path) -> list[str]:
    """The name of each folder under `src/protean/connectors/`, and the fixed words."""
    folder = repo / "src" / "protean" / "connectors"
    names = {path.name for path in folder.iterdir() if path.is_dir() and not path.name.startswith(("_", "."))} \
        if folder.is_dir() else set()
    return sorted(names | set(FIXED))


def _bare(text: str) -> str:
    """The text in lower case, with each exempt word taken out."""
    for word in EXEMPT:
        text = text.replace(word, "")
    return text.lower()


def hits(repo: Path, words: list[str]) -> list[str]:
    """Each place in the core paths of `repo` that holds one of `words`: `path: word` for a path's own name,
    `path:line: word: text` for a line."""
    found = []
    for path in core_files(repo):
        rel = path.relative_to(repo).as_posix()
        text = path.read_bytes().decode("utf-8", "replace")
        for word in words:
            if word.lower() in _bare(rel):
                found.append(f"{rel}: {word}")
            found += [f"{rel}:{n}: {word}: {line.strip()[:100]}" for n, line in enumerate(text.splitlines(), 1)
                      if word.lower() in _bare(line)]
    return found


def test_no_core_path_holds_the_name_of_a_connector():
    words = connector_names(REPO)
    assert "factory" in words and core_files(REPO)
    found = hits(REPO, words)
    assert found == [], ("the core names a connector; move the text into the connector's folder, or say it with no "
                         "name:\n" + "\n".join(found))


def test_the_search_finds_a_name_in_any_case_inside_a_word_and_in_a_path_but_not_default_factory(tmp_path: Path):
    """The search on a small tree: a connector folder `widget`, and a hit of each kind."""
    (tmp_path / "src" / "protean" / "connectors" / "widget").mkdir(parents=True)
    (tmp_path / "src" / "protean" / "connectors" / "__pycache__").mkdir()
    graph = tmp_path / "src" / "protean" / "graph"
    graph.mkdir()
    (graph / "clean.py").write_text("items: list = field(default_factory=list)\n")
    (graph / "mixed.py").write_text("ok\nThe WIDGETS wait.\nfactory_usd = 0\n")
    (graph / "factory.py").write_text("ok\n")
    (graph / "__pycache__").mkdir()
    (graph / "__pycache__" / "widget.pyc").write_bytes(b"widget")
    (tmp_path / "docs").mkdir()
    (tmp_path / "docs" / "notes.md").write_text("a factory, outside the core paths\n")
    assert connector_names(tmp_path) == ["factory", "widget"]
    assert hits(tmp_path, connector_names(tmp_path)) == [
        "src/protean/graph/factory.py: factory",
        "src/protean/graph/mixed.py:3: factory: factory_usd = 0",
        "src/protean/graph/mixed.py:2: widget: The WIDGETS wait.",
    ]
