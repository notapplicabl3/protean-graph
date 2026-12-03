"""The gone check (the connectors SPEC, check 5): a copy of this repository without one connector is whole.

A person runs it by hand, from the root of this repository. It is no part of the battery, because it runs the whole
battery once more. It makes no model call, and it writes only into its own scratch folder and into the file that
`--out` names:

    uv run python scripts/connector_gone.py <name> [--out FILE] [--keep]

What it does:

1. It copies each file of the tree that git tracks or would track (never a file that git ignores) into a scratch
   folder, and it deletes `src/protean/connectors/<name>/` and `tests/protean/connectors/<name>/` there.
2. It runs the whole remaining battery in the copy, with the interpreter that runs this script. The copy's own source
   is first on the import path (the script checks that `protean` imports from the copy), and each temporary file of
   the battery goes into the scratch folder.
3. It runs the search of the core paths (the connectors SPEC, decision 9: `tests/protean/test_core_names.py`) on the
   copy, with the name of each connector folder that is left, the fixed word `factory`, and `<name>`.
4. It starts one scripted session on a scratch root with the copy's code. The root's profile and `config.json` still
   name the connector: the profile has the entry of the connector's dry path, and the config has its default limits.
   The session must print one notice line and run.

It prints `RESULT: PASS`, or `RESULT: FAIL` with the reason, and it exits 0 or 1 (2 for a usage error).
"""

from __future__ import annotations

import sys

sys.dont_write_bytecode = True  # no `__pycache__` in this repository from the script's own imports

import argparse  # noqa: E402
import importlib.util  # noqa: E402
import json  # noqa: E402
import os  # noqa: E402
import shutil  # noqa: E402
import subprocess  # noqa: E402
import tempfile  # noqa: E402
from pathlib import Path  # noqa: E402
from typing import Any  # noqa: E402

REPO = Path(__file__).resolve().parents[1]
BATTERY_SECONDS = 900  # the remaining battery; it takes about two minutes on this machine
SEED = ("thinker.md", "editor.md", "reader.md", "describer.md", "chat.md", "chat-home.md", "chat-about.md",
        "chat-aemorph.md", "keeper.md", "voice.md", "config.json")
SESSION = """
import json, sys
from pathlib import Path
from protean import beat
from protean.dry import ScriptedRunner, make_workspace
from protean.graph import connectors
from protean.graph.budget import load_caps
from protean.state import Root

root = Root(sys.argv[1])
standing = {"standing": "The connector is gone, and the session runs.", "open": []}
rest = {"type": "result", "is_error": False, "session_id": "gone", "total_cost_usd": 0.0,
        "result": json.dumps({"rest": True, "state": standing})}
runner, lines = ScriptedRunner([rest], []), []
task = beat.run("the gone check", make_workspace(Path(sys.argv[2])), root, load_caps(root), runner,
                echo=lines.append, unattended=0.0, notify=None)
message = json.loads(runner.calls[0][1])
print(json.dumps({"lines": lines, "moves": [m.kind for m in task.moves], "found": connectors.names(),
                  "message": sorted(message), "seats": [call.seat for call in task.calls]}))
"""


class Out:
    """The run's lines, printed as they come and kept for `--out`, with the scratch folder and the repository written
    short."""

    def __init__(self, scratch: Path) -> None:
        self.lines: list[str] = []
        self.swaps = [(str(scratch.resolve()), "<scratch>"), (str(scratch), "<scratch>"), (str(REPO), "<repo>")]

    def __call__(self, line: str = "") -> None:
        for long, short in self.swaps:
            line = line.replace(long, short)
        self.lines.append(line)
        print(line, flush=True)


def tree(repo: Path) -> list[str]:
    """Each file that git tracks or would track in `repo` and that exists now, relative and sorted."""
    listed = subprocess.run(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"], cwd=repo,
                            capture_output=True, check=True).stdout.decode("utf-8")
    return sorted({path for path in listed.split("\0") if path and os.path.lexists(repo / path)})


def copy_tree(repo: Path, target: Path) -> int:
    """The files of `tree` copied into `target`; how many."""
    files = tree(repo)
    for path in files:
        (target / path).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(repo / path, target / path, follow_symlinks=False)
    return len(files)


def delete(copy: Path, folder: str) -> int:
    """Delete one folder of the copy; how many files it held."""
    path = copy / folder
    count = sum(1 for item in path.rglob("*") if item.is_file()) if path.is_dir() else 0
    shutil.rmtree(path, ignore_errors=True)
    return count


def child_env(copy: Path, scratch: Path) -> dict[str, str]:
    """The environment of each process that runs the copy's code: its source first on the import path, the temporary
    files in the scratch folder, no bytecode written, the battery's failing model shim first on PATH, and no git hook
    of the machine."""
    env = {key: value for key, value in os.environ.items() if not key.startswith("PROTEAN_")}
    count = int(env.get("GIT_CONFIG_COUNT") or 0)
    (scratch / "tmp").mkdir(exist_ok=True)
    env.update(PYTHONPATH=str(copy / "src"), TMPDIR=str(scratch / "tmp"), PYTHONDONTWRITEBYTECODE="1",
               PATH=f"{copy / 'tests' / 'protean' / 'shim'}{os.pathsep}{env.get('PATH', '')}",
               **{f"GIT_CONFIG_KEY_{count}": "core.hooksPath", f"GIT_CONFIG_VALUE_{count}": os.devnull,
                  "GIT_CONFIG_COUNT": str(count + 1)})
    return env


def imports_from(copy: Path, env: dict[str, str]) -> Path:
    """Where `protean` imports from, for the copy's processes."""
    proc = subprocess.run([sys.executable, "-c", "import protean; print(protean.__file__)"], cwd=copy, env=env,
                          capture_output=True, text=True, check=True)
    return Path(proc.stdout.strip()).resolve()


def battery(copy: Path, scratch: Path, env: dict[str, str], out: Out) -> tuple[bool, str]:
    """The remaining battery in the copy: whether it is green, and its last line."""
    argv = [sys.executable, "-m", "pytest", "tests/protean", "-q", "-p", "no:cacheprovider",
            f"--basetemp={scratch / 'pytest'}"]
    out("$ python -m pytest tests/protean -q -p no:cacheprovider --basetemp=<scratch>/pytest  (in the copy)")
    report = scratch / "battery.txt"
    try:
        with report.open("w", encoding="utf-8") as sink:
            code = subprocess.run(argv, cwd=copy, env=env, stdout=sink, stderr=subprocess.STDOUT,
                                  timeout=BATTERY_SECONDS).returncode
    except subprocess.TimeoutExpired:
        return False, f"the battery did not end in {BATTERY_SECONDS} seconds"
    lines = [line for line in report.read_text(encoding="utf-8").splitlines() if line.strip()]
    for line in lines[-12:] if code != 0 else []:
        out(f"    {line}")
    return code == 0, lines[-1] if lines else "no output"


def search(copy: Path, name: str) -> tuple[list[str], list[str], int]:
    """The search of decision 9 on the copy, with the copy's own test file: the words, the hits, the files read."""
    path = copy / "tests" / "protean" / "test_core_names.py"
    spec = importlib.util.spec_from_file_location("protean_core_names", path)
    names = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(names)
    words = sorted(set(names.connector_names(copy)) | {name})
    return words, names.hits(copy, words), len(names.core_files(copy))


def session_root(copy: Path, scratch: Path, name: str) -> Path:
    """A scratch root with the copy's prompts and config, whose profile and config still name the connector `name`:
    the profile entry of its dry path and its default limits, read from this repository's folder before the delete."""
    from protean.graph import connectors  # this repository's code, which still has the folder
    from protean.state import Root

    root = Root(scratch / "root")
    root.path.mkdir()
    for seed in SEED:
        shutil.copy2(copy / "brain" / "protean" / seed, root.path / seed)
    connector = connectors.load(name)
    config = json.loads(root.config_file.read_text(encoding="utf-8"))
    config["connectors"] = {name: dict(connector.limits)}
    root.config_file.write_text(json.dumps(config, indent=2) + "\n", encoding="utf-8")
    entry = connector.dry_entry(root)
    (root.path / "operator.json").write_text(json.dumps({"connectors": {name: entry}}) + "\n", encoding="utf-8")
    return root.path


def session(copy: Path, root: Path, scratch: Path, env: dict[str, str]) -> dict[str, Any]:
    """One scripted session with the copy's code on `root`: its echo lines, moves, seats and message keys."""
    proc = subprocess.run([sys.executable, "-c", SESSION, str(root), str(scratch / "workspace")], cwd=copy, env=env,
                          capture_output=True, text=True, timeout=120)
    if proc.returncode != 0:
        raise RuntimeError(f"the session failed (exit {proc.returncode}): {proc.stderr.strip()[-600:]}")
    return json.loads(proc.stdout.strip().splitlines()[-1])


def run(name: str, out_file: Path | None, keep: bool) -> int:
    scratch = Path(tempfile.mkdtemp(prefix="protean-gone-"))
    out, reasons = Out(scratch), []
    try:
        out(f"# The gone check: the connector {name}")
        out()
        copy = scratch / "tree"
        out(f"the copy: <scratch>/tree, {copy_tree(REPO, copy)} files that git tracks or would track")
        for folder in (f"src/protean/connectors/{name}", f"tests/protean/connectors/{name}"):
            out(f"deleted: {folder}/ ({delete(copy, folder)} files)")
        env = child_env(copy, scratch)
        where = imports_from(copy, env)
        out(f"protean imports from {where}")
        if not where.is_relative_to(copy.resolve()):
            reasons.append("protean does not import from the copy")
        out()
        out("## The remaining battery")
        out()
        green, last = battery(copy, scratch, env, out)
        out(f"result: {last}")
        if not green:
            reasons.append(f"the remaining battery is not green ({last})")
        out()
        out("## The search of the core paths (decision 9)")
        out()
        words, hits, read = search(copy, name)
        out(f"words: {', '.join(words)}; core files read: {read}")
        out("no hit" if not hits else "\n".join(f"hit: {hit}" for hit in hits))
        if hits:
            reasons.append(f"the core names a connector ({len(hits)} hits)")
        out()
        out(f"## A session whose profile and config still name {name}")
        out()
        root = session_root(copy, scratch, name)
        ran = session(copy, root, scratch, env)
        notices = [line for line in ran["lines"] if line.startswith("notice: ")]
        for line in notices:
            out(line)
        out(f"connectors found: {ran['found'] or 'none'}; moves: {', '.join(ran['moves'])}; seats: "
            f"{', '.join(ran['seats'])}; the thinker's message has a connectors key: {'connectors' in ran['message']}")
        if len(notices) != 1 or f"the connector {name}," not in notices[0]:
            reasons.append(f"the session printed {len(notices)} notice lines for {name}, not one")
        if ran["moves"] != ["rest"] or "connectors" in ran["message"]:
            reasons.append("the session did not run as a session with no connector")
        out()
        if reasons:
            out(f"RESULT: FAIL ({'; '.join(reasons)})")
        else:
            out(f"RESULT: PASS (the remaining battery: {last}; the search: no hit; one notice line; the session ran)")
    except BaseException as exc:
        out(f"RESULT: FAIL ({type(exc).__name__}: {exc})")
        reasons.append(str(exc))
        if not isinstance(exc, Exception):
            raise
    finally:
        if out_file is not None:
            out_file.parent.mkdir(parents=True, exist_ok=True)
            out_file.write_text("\n".join(out.lines) + "\n", encoding="utf-8")
        if keep:
            print(f"kept: {scratch}")
        else:
            shutil.rmtree(scratch, ignore_errors=True)
    return 1 if reasons else 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("name", help="the connector: a folder of src/protean/connectors/")
    parser.add_argument("--out", type=Path, help="keep the output in this file")
    parser.add_argument("--keep", action="store_true", help="keep the scratch folder")
    args = parser.parse_args()
    folder = REPO / "src" / "protean" / "connectors"
    known = sorted(p.name for p in folder.iterdir() if (p / "__init__.py").is_file())
    if args.name not in known:
        print(f"connector_gone: no connector {args.name!r} (known: {', '.join(known) or 'none'})", file=sys.stderr)
        return 2
    return run(args.name, args.out, args.keep)


if __name__ == "__main__":
    sys.exit(main())
