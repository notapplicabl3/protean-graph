# PROTEAN

PROTEAN is a graph of six nodes around Claude Code — a thinker, a worker, a connectors node, a grader, a gate and a describer, walked by a ring of four fixed phases, with a budget, a console and a memory beside them, one module each in `src/protean/graph/` — that gives a thought durable state, a dollar budget, a console for the human thinking with it and a grade for every unit of work.

A session starts from a thought. A thinker seat (one Claude Code session) answers each call with one move that moves the thought forward: `ideas` (options to pick from), `explore` (a contained worker tries a possibility in a clone; its branch comes back unverified and is never integrated), `task` (units with checkable predicates), `ask` (a question for you), `rest`, `reply` (the answer to a worker's question: a worker that needs information asks the thinker, never you), or, when your operator profile turns a connector on, `connect` (specialized work handed to that connector as an order that waits for your approve: the order returns a document, or one branch that the grader judges as a unit). A connector is one folder in `src/protean/connectors/`; the software factory is the first one. No file of the core names a connector, and a delete of a connector's folder and of its tests leaves a battery that passes. For each unit a contained editor subagent works in a clone of the workspace on its own branch. A grader checks the predicates; only the grader marks a unit passed. The brain keeps the thought record (the thought, where it stands, what is open, what you decided, every move) in `task.json` and renders it as `thought.md`. A session runs until you end it: after `ideas` or `rest` it waits for your next thought, it stops at a dollar or tick ceiling until you extend, and `protean ctl close` (or End session in the app) ends it for good — the record stays readable, nothing runs again. Close a session once its thought is spent: the thinker re-reads the whole record on every call, so a long session costs more per move than a fresh one.

This is a sanitized public mirror of a private working repository; see § What is withheld and why.

## Run it

```sh
uv sync --locked
uv run pytest tests/protean -q   # the battery; a shim on PATH fails any test that reaches the real binary
uv run protean dry think         # scripted seats: ideas → a scripted think picks one → explore → task → rest; no model call
uv run protean dry think-rest    # a rest parks the session (exit 12); `ctl think` + `resume` wakes it
uv run protean dry dry           # a task move to a rest in a scratch root (every scenario now parks on its rest or its ask: exit 12)
uv run protean dry stuck         # the thinker asks a question; exits 12
uv run protean dry deps --serve  # the fixture brain: serves its console on a scratch root, starts paused, waits on holds;
                                 #   `--mode hold`, `--delay S` between scripted calls, `--ticks N` for a ceiling to extend
uv run protean dry deps          # a unit planned first waits for the two it needs, then sees their work
uv run protean dry branch        # a unit renames a file an earlier unit pinned; a reader admits the hand-over
uv run protean dry weaken        # a unit weakens an accepted test; a reader catches it, the retry is told
uv run protean dry question      # a worker asks the thinker; the thinker replies before the other unit runs, the next attempt passes
uv run protean dry factory      # the factory connector: a report order on a scripted door: approve, a step, a question, the report
uv run protean dry factory-fix  # a fix order: its branch is u-1's candidate, the grader passes it, task/<session> moves
uv run protean dry factory-fix-fail  # the same fix order with a branch that fails its check: task/<session> stays, the unit fails
uv run python scripts/connector_gone.py factory  # by hand: the battery, the search and one session on a copy of the tree without that connector
```

| Verb | What it does |
|---|---|
| `protean think "<thought>" [--workspace <path>] [--project <slug>] [--mode auto\|hold] [--file <path>]…` | Start a session, with the files that `--file` names copied into it for the thinker and the worker to read (`hold`: a task move's units, every retry, the attempt after a `reply` and every explore wait for `protean ctl approve`). Spends money. Use a git clone as the workspace (none given: the operator profile's `workspace`; else, for a `--project` the operator profile registers under `projects`, a clone of that repository under `brain/protean/workspaces/<session>/`, with the profile's ignored map files copied in; else a fresh one-commit repo there); the editor's work lands there as branches `unit/<session>/<unit>` and `explore/<session>/<n>`, and each passed unit moves `task/<session>` forward. Nothing is merged; `main` is never touched. A new `think` while another session is parked is allowed; a live brain refuses a second. |
| `protean resume [<session>] [--extend N \| $X] [--abandon]` | Wake the current (or the named) session after a thought or an answer; widen the tick or dollar ceiling of a stopped one; or close it. |
| `protean status` | The thought record (thought, standing, open, decided, moves), tick, terminal, stop reason, units and their statuses, cost, open question. |
| `protean dry <scenario>` | Run a fixture scenario (`think`, `think-rest`, `dry`, `stuck`, `deps`, `deps-broken`, `deps-blocked`, `deps-delivery-only`, `branch`, `weaken`, `question`) in a temporary root, or a scenario of a connector by its name: `src/protean/connectors/<name>/scenarios/` holds them. |
| `protean lobby [--dry]` | Serve the lobby for a client: list the sessions, read one, start, resume or land one, and chat with one in one or more threads. It also serves the chat home (threads that belong to no session), question chats about a chat, and the aemorphs: an aemorph is a folder of chats with a name, instructions, a memory and documents. The lobby calls two seats and no other: the keeper of an aemorph, which has no tool and keeps the two texts of that aemorph, and the chat seat, which never writes the record: it has Read only on the files or the folder of what it chats about (in a chat of an aemorph, also Grep and Glob), and, with `chat_web` in `config.json`, a web search and a page read; it has no tool that acts. The lobby also keeps the operator's files (`POST /files`) and a session's title, pin and archive mark (`POST /session/meta`), and a chat can stream. `--dry` answers the chat and keeps an aemorph from scripted seats, and no model is called. |

`--brain PATH` picks the root (default `brain/protean/`). While a task runs, the brain serves a console on 127.0.0.1 (port + token in `brain/protean/state/<task>/console.json`): `protean ctl pause|resume|stop|close|mode auto|hold|approve|think <text> [--decide]|answer <id> <text>|extend $X|N|snapshot|watch`. A `think` is your contribution to the thought (the thinker reads it as direction, answer, possibility or decision); `--decide` records it verbatim under `decided`, which nothing else writes. A question, a ceiling or a wait for a thought makes the brain wait for the console; with no client attached for `unattended_seconds` (config, default 30 min) it notifies once and parks `interrupted` — `protean ctl answer` then works offline against `task.json`, and `protean resume` continues. Contract: `docs/console-api.md`. Exit codes: stopped 11, interrupted (parked on a question or a thought) 12, Ctrl-C 130, usage or error 2.

Caps and each seat's model (`director_model`, `worker_model`, `reader_model`, `describer_model`, `chat_model`, `keeper_model`) live in `brain/protean/config.json`: an allowance of $50 per session (`max_usd`) that grows by $20 per 30 minutes of active work (`accrual_usd` per `accrual_seconds`; waiting for you accrues nothing) plus your extends, 100 ticks, $4 per thinker call, $8 per editor call (a unit or an explore), each call clipped to the least of its cap and the allowance's left, no call under $0.50 left; spend reaching the allowance stops the session and `extend` releases it. (These dollar caps were doubled 2026-10-20; the code's defaults are half these and serve the test battery.) The reader's checks have their own budget: $3 per call and $7 per session (`reader_call_usd`, `reader_max_usd`; the code's defaults are $1.50 and $7), booked on the ledger but never counted against the allowance; under $0.50 of it no reader call starts and the check holds. The describer's summary has the same shape: $1 per call and $5 per session (`describer_call_usd`, `describer_max_usd`, the same as the code's defaults), booked and never counted; under its floor the tick skips the summary. The chat seat has its own budget for each thread: $2 per call, and $25 for a thread or $10 for a question chat (`chat_call_usd`, `chat_max_usd`, `chat_about_max_usd`; the code's defaults are $0.50, $3 and $3). Its spend is the sum of the thread's `chat.jsonl`, never in `task.json` and never counted against the allowance; under its floor the lobby refuses the next turn. The keeper has $2 for each call (`keeper_call_usd`; the code's default is $0.10), with no floor; its spend is in the aemorph's log, never in a chat's spend or the allowance. Cost is summed from the CLI's own receipts; a call that leaves no receipt, or is interrupted by Ctrl-C, is charged the cap it carried and the charge is on disk before the process exits; paid work then waits on an `unknown_spend` question that only `protean ctl answer <id> yes` releases (every receipt-less call, not only a kill, since 2026-10-11).

`task/<task>` is the task's accepted work: it starts at the workspace HEAD when the first unit runs (or a fix order is sent), every unit branches from its tip, and it only fast-forwards to a unit's commit once that unit passed and every earlier passed unit's retained file and command predicates still hold on it. A later unit may legitimately rename or split what one of those pins by naming it as a parent of its own predicates; a fresh reader call admits or refuses the hand-over, and once the children pass the parent is retired. Every retained `command` names the `protected` paths that control its result; when a later unit's commit touches one, one reader call reads the diff and says whether the checks got weaker, and a weakened candidate is rejected like a failed predicate. A unit may name `needs`; it runs only after they pass, and when one fails or is descoped it becomes `blocked`.

A unit passes only when its branch carries a change, the editor's own closing line is `exit_code: 0`, and every predicate holds: `file_exists` and `file_contains` read the branch's committed regular files (never the working tree, a symlink, a nested repo or `.git`), and a `command` predicate runs in a fresh grading clone of the workspace at the candidate (never the editor's clone) under `sandbox-exec` with no network and writes confined to the clone, uv's caches and the temp dirs. The editor process itself runs under `sandbox-exec` too, with the same write confinement and the network open: a Write, Edit, `git rm` or shell command that leaves those trees, directly or through a symlink, fails at the kernel, and without the sandbox binary no editor runs.

## Where things are

```text
src/protean/          beat (the ring: its four fixed phases, triage) · state · runner · operator · dry · cli
src/protean/graph/    graph (the node registry) · director (the thinker) · worker · connectors · grade · gate · reader · describer (the nodes and their seats) · budget · console · questions · history · memory · lobby, lobby_chat, lobby_files, lobby_aemorph, lobby_requests (the lobby, five modules) · chat · keeper · aemorph · files · pdftext · tex
src/protean/connectors/<name>/  one connector each: its shell, instructions, code, limits and dry scenarios (factory/: the software factory)
brain/protean/        thinker.md, editor.md, reader.md, describer.md, chat.md, chat-home.md, chat-about.md, chat-aemorph.md, keeper.md, voice.md (the seat prompts), config.json, doctrine/ (the thinker's rules of work: discipline.md, project.md, records.md, fallbacks.md) (tracked) · state/ (gitignored: task.json + thought.md, log.jsonl, chat.jsonl and threads/, files/, console.json, seat sessions; the lobby's lobby.json, chat home and aemorphs) · memory/ (runtime: one line per rest, park or close, by project) · workspaces/ (the sessions' clones and scratch repos)
fixtures/protean/     the dry scenarios of the core
<workspace>           task/<task> (accepted work, fast-forward only) · unit/<task>/<unit> (each attempt's delivery, or the branch of an order's unit) · order/<task>/<n> (the document of an order)
tests/protean/        the battery and the shim; three guards: test_lint.py (ruff), test_sizes.py (a cap of 1,000 lines for a source file; five older files are in a table and must not grow), test_records.py (the caps of two records that this mirror withholds; it skips here); connectors/<name>/ the tests of one connector; plugged/oneshot/ a connector that lives only in the test tree
scripts/connector_gone.py  the gone check, by hand: a copy of the tree without one connector runs its battery, the search of the core and one session
evidence/captures/  two zero-call CLI receipts of the earlier implementation that the ceiling and receipt tests read
brain/protean/operator.example.json  the operator profile a fresh clone runs on; copy it to operator.json (gitignored) and fill in your name, preferences, default workspace, any map files of your own (`map`, workspace-relative, read by the thinker after `CLAUDE.md` and `README.md`) and your projects (`projects`: name → repository path; `protean think --project <name>` and the lobby's `/start` clone it), and each connector that is on (`connectors`)
architecture.md   what is built, where it lives, why it is shaped this way
docs/console-api.md  the contract of the console and of the lobby: the snapshot, the stream, the operations, the events, the lobby's routes
```

## Design notes

**Only the grader passes a unit.** The thinker's reply never carries a status. The three ways the earlier implementation let a unit pass falsely — a misspelled predicate argument dropped from the verdict, a misspelled `file_contains` argument passing on any content, a re-plan overwriting a unit's status — are pinned as negative tests in `tests/protean/test_grade.py`, `tests/protean/test_director.py` and `tests/protean/test_beat.py`.

**Predicates read the branch, never the working tree.** A pre-existing file cannot satisfy a unit, a symlink or a nested repository is not a file, a check command runs sandboxed in a fresh grading clone, and the worker's self-reported exit code gates grading without ever substituting for it: a nonzero or missing `exit_code` line makes the attempt ungradeable, and a zero one still leaves every predicate to hold on a branch that carries a change.

**Cost is summed from receipts, never from tokens.** A capped call reports its dollars in the CLI receipt with zero tokens; a call that leaves no receipt is charged the cap it carried, and paid work waits on a question until the operator accepts the uncertainty. Every call is recorded before it launches, so a hard kill leaves a `pending` record that `resume` books once.

**The seat's cwd is stable per session.** Claude Code files a session by working directory, so `--resume` silently mints a new session unless the thinker seat always runs from the same directory. The session's seat directory is that directory.

**The beat has fixed phases, and triage calls the thinker.** Each beat walks four fixed phases, open, schedule, step and close, declared once in the node registry `src/protean/graph/graph.py`. A guardrail is a phase rule or a fixed edge, never the thinker's choice: the thinker's move fires one thing (the worker, the connectors node or an interrupt), and the runtime runs each other node and step. Triage calls the thinker by fixed rules, with no model call: after a worker's question, a unit that failed for good or became blocked, an explore that ended, or a think or an answer of the operator.

**A connector is one folder that the core never names.** `src/protean/connectors/<name>/` holds the shell, the instructions, the code and the default limits of one connector, and the connectors node finds it by a list of that folder. No file of the core imports or names a connector, and `tests/protean/test_core_names.py` holds that. Each order waits for the operator's approve, in `auto` and in `hold`. A returned branch is the candidate of one unit, and the grader judges it as it judges a worker's branch.

**The lobby's two seats have no tool that acts.** A client starts or resumes a session only through the lobby, which spawns `protean think` or `protean resume`. The chat seat reads the record as the last tick saved it and never writes `task.json`; a `think` that it proposes reaches the session only when the operator sends it. The keeper of an aemorph has no tool and reads no file: it returns the aemorph's two texts as JSON, and the lobby writes them after a log entry for the call.

**The app stands alone; the person wires in.** The code, prompts, tests and doctrine documents address "the operator" and read the profile at runtime; the private repository's rulings, with their names and dates, live in a state document this mirror withholds, and `architecture.md` states only the resulting rules.

**What was cut.** This graph replaced a much larger implementation: a six-node ring with per-node traces and firing grades, a second planning seat, a semantic store and intake, torn-tick replay and receipt reconciliation, think/escalate/delegate machinery, and seventy versioned schemas. Each was bookkeeping around the two steps that matter — plan a unit, verify a unit — and the rewrite landed at under a tenth of the size, with a battery that calls no model.

## `app/`: the console

`app/` is the console app: a native macOS window in Rust, built on Rune, from which the operator pilots a session, starts one, chats with the chat seat and reads an ended one. It is the client of the lobby and of a session's console, and it owns no truth: the brain does. It is a self-contained project with its own README, Map and battery; build and test it from inside `app/`.

## `graph/`: the earlier generation

`graph/` is the implementation this one replaced, exported from the tag it was retired at: a fixed ring of six nodes named for the brain regions whose jobs they borrow (cortex, thalamus, hippocampus, basal ganglia, anterior cingulate, homeostasis), each a folder holding its contract and its weakenable weights, with a tick loop, torn-tick replay, a kind library for contained subagents, a mailbox and offline learning. It is a self-contained project with its own README, Map and battery; run it from inside `graph/`. The graph at this root kept the two steps that mattered and dropped the rest, and `graph/architecture-logic.md` is where the reasoning behind each part lives.

## What is withheld and why

| Withheld | Why |
|---|---|
| `plans/` | The planning layer: order documents, decision records, the specs and the session handoffs. They hold rulings by name and date, other projects and people. Process records, not code. |
| `docs/STATE.md` | The state document: what works, what is not proven, and the operator's rulings, by name and date. The planning layer, not the app. |
| `docs/LOG.md` | The dated entries of the state document, kept apart from the present. The planning layer too. |
| `docs/guide/`, each connector's `guide.tex` | The operator's guide, built into one PDF with the half of the app. It speaks of the installed apps and their folders on the operator's machine. The copied `tests/protean/test_guide.py` skips in a clone with no guide folder. |
| `evidence/live-*/`, `evidence/think-*/`, `evidence/README.md` | Every receipt of a real session, and the file that describes them. A session's record is about the operator's own work — the thought, the repository, the names in it — so no receipt from a private session ships, whatever is kept out of git beside it; a session run on a public repository for the purpose may ship one day. The two files under `evidence/captures/` are zero-call CLI receipts that the tests read, not run records. |
| each connector's `e2e.py`, `reports/` | The end-to-end run of the factory connector needs a checkout of the factory, a separate private service. The reports are receipts of runs on the operator's machine: that end-to-end run and the paid checks of real sessions. The battery covers the connector with a scripted door and a stub door. |
| `brain/protean/operator.json`, `state/`, `memory/`, `workspaces/` | The operator's profile and runtime state; gitignored in the source too. |

Nothing in this mirror was rewritten. The source carries no operator name and no machine path in its code, prompts, tests, fixtures or doctrine documents, so the export is a drop list plus this README, `CLAUDE.md` and the ignore file.

## Status

Proven live, on real sessions (their receipts are withheld, see above):

- The earlier goal mode: `done` on a real goal; a question, an answer and a resume in a new process; units with needs in dependency order; a failed attempt, a broken retained predicate, a `blocked` unit and a descope; the worker under `sandbox-exec`, with one write outside its clone refused by the kernel; the console through a client app (an approve, `extend`, an `answer`, `pause` and a reattach).
- A thinking session on the beat: a staged file reached the thinker, a unit passed the grader and integrated, and the thinker rested. The thinker reads the map files before a source file. The describer writes its four blocks at each beat. A rest and a close each write a memory line, and the next session uses it. The seats run with no MCP server.
- The lobby: a session started from the app; the worker and a seat read the operator's files (a text, a PDF and an image); the chat seat answers from a session's record; a chat streams; two threads in one session, and a chat of the chat home with a PDF; the chat seat's web tools, run directly on the CLI.
- The connectors node up to the service: the choice of a connector, the hold, the approve, the submit, a failed end and the trigger that calls the thinker.
- The clean of a model's attribution: each real editor commit had a `Co-Authored-By` line, and no commit that the brain kept has one.
- An aemorph: Read, Grep and Glob work inside its folder and are denied outside it; a second chat quotes the first; the keeper wrote the first instructions and cut a long memory; a chat seat answered from a document of the aemorph.

Built, and proven only against the scripted battery and the dry scenarios:

- A connector order that runs to its end: no real order has run. The factory connector is also proven against the factory's own dry service, with no model call.
- Question chats, an aemorph started from a chat, the steer, the voice part, the text copy of a PDF, and documents of an aemorph beyond one text and one PDF.
- The chat seat's web tools through the lobby and the app, a chat of more than 40 turns, and a `think` that the operator sends from a chat.
- Landing (`POST /land`), and the clone of a registered project at a start.
- The record contract: request ids, history pages, stream offsets and walk ids.
- A worker that reaches its dollar cap or its wall, a thinker's `Bash` call refused, and the thinker's fallback rule in a paid session.

The battery holds over 1,500 tests and calls no model; in this mirror, a test that reads a withheld file skips. A desktop console app, written in Rust, is the client of the lobby and of a session's console; its source is under `app/`.

This mirror is re-exported by hand and lags the working repository. **Last updated: 2026-12-03.**
