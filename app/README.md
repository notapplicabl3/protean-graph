# protean-rune

The Protean console in Rust on Rune: a native macOS window from which the operator pilots a brain session, starts one, chats with the chat seat, and reads an ended one. It is the client of the lobby and of a session's console of the brain at the root of this repository. It owns no truth: the brain does. The app runs on macOS only; it has no other target.

This is a sanitized public mirror of a private working repository; see § What is withheld and why.

## JUST GO

1. Start a brain, or the fixture: `PROTEAN_BRAIN_REPO=.. scripts/dry-brain.sh deps` from `app/` (it prints the root). The variable names the brain's repository, which is the parent folder in this mirror.
2. Run the app on it: `cargo run -p protean-rune -- --brain <root>`.
3. After a change, render the scenes and look: `target/debug/protean-rune --snap reports/snaps/live.png --scene live --size 1040x680 --theme dark`.
4. Before a commit: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check`.

## Why it exists

The app rebuilds an earlier console, written in Swift, on Rune: a GPU-rendered Rust UI framework whose apps run headless, so an agent can render a page to PNG, dump the element tree and drive it with a script. The earlier app is not in this mirror; the code and the docs call it "the Swift app".

Rune comes from a public fork, `notapplicabl3/rune`, branch `protean-inline-box`: upstream `anomalyco/rune` plus three commits that the app needs (an inline box, a paragraph's accessible name, and two inline images in one word) and one commit that removes the workflow files of upstream. `Cargo.toml` pins the fork to one revision, and Cargo fetches it from there.

## Status

Each part of the Swift app exists here at its smallest complete form: the sidebar with Search, Projects, Documents and Settings; Home with the composer, Workspace and the Last session card; the session page with the flow, the current card and the composer; the side panel with Documents, Context and Chat; Logs; the Graph; the record page with Resume session and Land; a document viewer for markdown, PDF, images, spreadsheets and text; the menus; notifications, the Dock badge and a menu-bar item. Every money press and Land confirm first. The app starts the lobby of its root when none answers, and Settings has Start, Stop and Restart for it; a session has one Restart press. The Chat tab is a conversation with the session's chat seat, live or after the session ended; a reply can propose a thought, which one press sends to the live session.

Later builds added the operator's files, many chats in one session, the Build and Chat modes with the chat home, LaTeX math in a reply (display and inline), the web status of a chat, question chats, and aemorphs with their documents and Steer. Many parts have met only the scripted brain: the battery and the brain's dry fixture. A real window showed a streamed reply with inline formulas, and the aemorph screens. No person has looked yet at the line of the cutoff of a chat, the earlier replies or the documents of an aemorph, and the menus, the Dock badge and the menu-bar item have no review. No real order of a connector has run to its report, and no real steer and no real web call through the app have run.

Known defects:

- A `\left( \right)` pair around a sum sits low.
- After a move, the app can keep the moved chat as the open chat of the chat home, so the next launch opens the first chat.
- The time of the open chat row ends 20 points left of the other times.
- The ignored test `live_chat_stream` fails against the fixture, because it presses Chat while the toolbar moves.
- A document's name does not open in the reader, because the reader's cache is keyed by a session.
- On the session page, the thought composer and the composer of the side panel are not on one line.

## Quickstart

```sh
export PATH=/opt/homebrew/opt/rustup/bin:$PATH   # rustup from Homebrew; rust-toolchain.toml selects 1.99.1
cargo test --workspace                              # the library's tests, then the app's
PROTEAN_BRAIN_REPO=.. scripts/dry-brain.sh deps &   # the brain's fixture and its lobby on a scratch root
cargo test -p protean-rune --test live_dry -- --ignored --nocapture   # attaches, presses Resume, writes a report of the run
scripts/bundle.sh                                   # release build → ~/Applications/Protean Dev.app
```

The app takes `--brain <path>` after `--` for one launch; the flag saves nothing. Without it, the app reads the saved root (set in Settings > Brain, kept under `~/Library/Application Support/`), else the default root of its flavour, a folder under the home folder. In a clone of this mirror, give the root with `--brain` or save it in Settings > Brain. One build-time value, `PROTEAN_FLAVOR` (`dev`, the default, or `prime`), selects the app's name, bundle id, settings folder and default root (`crates/console/src/flavour.rs`). `scripts/bundle.sh` also tries to build the operator's guide, which this mirror withholds; the bundle builds without it.

## Layout

```
crates/console/   the client library: brain root, wire, models, the session and lobby machines, the control rules; the tests
crates/app/       the Rune window: state, pump, routes, scenes, views; the ignored live tests against the brain's fixture
scripts/          dry-brain.sh (the fixture), bundle.sh (the bundle), rune/ (the installer vendored from Rune)
```

Depth: `architecture.md` (the what and the where), `CLAUDE.md` (the map for a session), and the contract `../docs/console-api.md` in the brain at the root of this repository.

## What is withheld and why

| Withheld | Why |
|---|---|
| `plans/` | The planning layer: the specs, the design research records, the briefs, the notes, the queue and the session handoffs. They hold rulings by name and date. Process records, not code. An id such as R15, S29 or A6 in a comment names a finding of a design research record that this mirror withholds. |
| `docs/STATE.md`, `docs/LOG.md` | The records: the present of the app and one dated entry for each build. § Status above summarizes the present. |
| `docs/guide/`, `scripts/guide.sh` | The app's half of the operator's guide, built into one PDF with the brain's half. It speaks of the installed apps and their folders on the operator's machine. The guide tests skip in a clone with no guide folder. |
| `reports/` | The captured checks of runs on the operator's machine. The scenes render their pictures and trees again on any machine. |
| `scripts/promote.sh`, `scripts/promote-test.sh`, `scripts/prime-notice.md` | The setup of one machine: a working copy and a copy in use, and the script that carries one into the other. |

Nothing in this mirror was rewritten: the export is a drop list plus this README, `CLAUDE.md` and the ignore file.

A comment that names `~/protean/docs/console-api.md` means `../docs/console-api.md`: the working repository keeps the brain in a folder of its own.

This mirror is re-exported by hand and lags the working repository. **Last updated: 2026-12-03.**
