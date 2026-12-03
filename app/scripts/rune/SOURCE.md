# Vendored from Rune

These files are unchanged copies from `anomalyco/rune` at revision
`a5e45a4e4b0c20c1692842ced919e01df71f0618` (the upstream revision under the fork that `Cargo.toml` pins; the fork's commits do not touch these files):

| File here | Source in the Rune checkout | sha256 |
|---|---|---|
| `mac-app` | `scripts/mac-app` | `a4a7e154167732ac105c65d298d7d7c22d2815954b5f46ffff3da416d3e4d323` |
| `mac_app_install.py` | `scripts/mac_app_install.py` | `fd12bd538f4949acbab2f6b05473b5958ffec49e050f5d47a10f6e17e88228bd` |
| `mac_app_bundle.py` | `scripts/mac_app_bundle.py` (imported by `mac_app_install.py`) | `b5b8d50df3b7acd8a1129a2f439f4dc9dc6efcc47880177979ed71a5cabc08dc` |

Rune is under the MIT licence: `LICENSE` beside this file is its text, with its copyright notice, and it covers these three files.

The two Python files import only the standard library. The installer's own documentation is
`scripts/mac-app.md` in the Rune checkout. Copy them again when the Rune pin moves, and update
the revision and the hashes here.
