"""The operator: the person a brain runs for, read from one profile file at runtime and never written inline.

`brain/protean/operator.json` (gitignored) names the operator; `operator.example.json` beside it (tracked) is
what a fresh clone runs on. Prompts, runtime strings, docs and tests say "the operator" and read this.
"""

from __future__ import annotations

import json
from dataclasses import dataclass, field, fields
from pathlib import Path

from protean.state import Root

PROFILE = "operator.json"
EXAMPLE = "operator.example.json"


@dataclass(frozen=True)
class Operator:
    name: str = "the operator"
    preferences: str = ""  # free text the thinker reads: how the operator wants to be written to, what they care about
    workspace: str | None = None  # the default workspace when `protean think` names none
    map: tuple[str, ...] = ()  # the operator's own map files, workspace-relative, read after the fixed ones (`director.MAP_FILES`)
    # The project registry: a project name to the absolute path of its git repository (a relative path or one that
    # starts with `~` does not load). `protean think --project <name>` with no workspace clones it under the brain
    # (`beat.clone_workspace`); the lobby lists it as written (`GET /projects`).
    projects: dict[str, str] = field(default_factory=dict)
    # The connectors that are on (`graph/connectors.py`): each connector's name mapped to its own facts, which its
    # connector checks (`Connector.check`). A name with no connector folder is kept, and it is off. A secret file that
    # an entry names never enters an argv, an env, the record or a log; the sandboxes of the worker, the reader and a
    # check command deny reading it.
    connectors: dict[str, dict] = field(default_factory=dict)

    def as_message(self) -> dict[str, str]:
        """What a seat is told: name and preferences only, never the workspace path."""
        return {"name": self.name, "preferences": self.preferences}


def profile_file(root: Root) -> Path:
    return root.path / PROFILE


def example_file(root: Root) -> Path:
    return root.path / EXAMPLE


def load_operator(root: Root) -> Operator:
    """The operator from `operator.json`, else from `operator.example.json`, else the default. A missing key keeps the
    default; an unknown key, an empty name or a non-string value raises, naming the file."""
    for file in (profile_file(root), example_file(root)):
        try:
            data = json.loads(file.read_text(encoding="utf-8"))
        except FileNotFoundError:
            continue
        return _decode(file, data)
    return Operator()


def _check_connectors(file: Path, value: object) -> None:
    """`connectors` maps each connector's name to its entry, which that connector checks; an entry for a name with no
    connector folder is not checked (it is off)."""
    from protean.graph import connectors  # the node reads this module: it is read here, at the call
    if not isinstance(value, dict):
        raise ValueError(f"{file}: connectors must map each connector's name to its entry, got {value!r}")
    problems = [problem for name, entry in value.items()
                for problem in connectors.check_entry(name, entry, f"connectors.{name}")]
    if problems:
        raise ValueError(f"{file}: " + "; ".join(problems))


def _decode(file: Path, data: object) -> Operator:
    if not isinstance(data, dict):
        raise ValueError(f"{file}: expected a JSON object")
    known = {f.name for f in fields(Operator)}
    unknown = sorted(data.keys() - known)
    if unknown:
        raise ValueError(f"{file}: unknown key(s) {', '.join(unknown)}")
    for key, value in data.items():
        if key == "workspace" and value is None:
            continue
        if key == "connectors":
            _check_connectors(file, value)
            continue
        if key == "map":
            if not isinstance(value, list) or not all(isinstance(v, str) and v.strip() for v in value):
                raise ValueError(f"{file}: map must be a list of workspace-relative paths, got {value!r}")
            continue
        if key == "projects":
            if not isinstance(value, dict) or not all(isinstance(name, str) and name.strip() and isinstance(repo, str)
                                                      and repo.strip() for name, repo in value.items()):
                raise ValueError(f"{file}: projects must map each project name to a repository path, got {value!r}")
            for name, repo in value.items():  # absolute, as written: `~` is not expanded
                if not Path(repo).is_absolute():
                    raise ValueError(f"{file}: project {name!r} must name an absolute repository path, got {repo!r}")
            continue
        if not isinstance(value, str):
            raise ValueError(f"{file}: {key} must be a string, got {value!r}")
    name = data.get("name", Operator.name)
    if not name.strip():
        raise ValueError(f"{file}: name must be a non-empty string")
    return Operator(**{**data, "map": tuple(data.get("map", ())), "projects": dict(data.get("projects", {})),
                       "connectors": {name: dict(entry) if isinstance(entry, dict) else entry  # a name with no folder
                                      for name, entry in data.get("connectors", {}).items()}})
