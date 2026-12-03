#!/usr/bin/env bash
# Start the brain's fixture (`protean dry <scenario> --serve`) and its lobby on one scratch root, for the app's live checks.
# Usage: scripts/dry-brain.sh [scenario]   (default: deps). Prints the root, then keeps both alive until Ctrl-C.
# The root is written to reports/dry-root.txt for the app: `protean-rune -- --brain "$(cat reports/dry-root.txt)"`.
# PROTEAN_BRAIN_REPO names the brain's repository (the default is ../protean beside this one).
set -euo pipefail
scenario="${1:-deps}"
here="$(cd "$(dirname "$0")/.." && pwd)"
brain_repo="${PROTEAN_BRAIN_REPO:-$here/../protean}"
[ -d "$brain_repo/src/protean" ] || { echo "dry-brain.sh: $brain_repo is not the brain's repository; set PROTEAN_BRAIN_REPO" >&2; exit 1; }
mkdir -p "$here/reports"
log="$here/reports/dry-brain.log"
: > "$log"
(cd "$brain_repo" && PYTHONUNBUFFERED=1 exec uv run protean dry "$scenario" --serve) >>"$log" 2>&1 &
brain=$!
root=""
for _ in $(seq 1 120); do
  root="$(/usr/bin/grep -o 'served on .*' "$log" | head -1 | sed 's/served on //')" || true
  [ -n "$root" ] && break
  sleep 0.5
done
if [ -z "$root" ]; then echo "the fixture printed no root; see $log" >&2; kill "$brain" 2>/dev/null || true; exit 1; fi
printf '%s\n' "$root" > "$here/reports/dry-root.txt"
echo "root: $root"
(cd "$brain_repo" && PYTHONUNBUFFERED=1 exec uv run protean --brain "$root" lobby --dry) >>"$here/reports/dry-lobby.log" 2>&1 &
lobby=$!
trap 'kill "$lobby" "$brain" 2>/dev/null || true' EXIT INT TERM
printf "%s\n%s\n" "$brain" "$lobby" > "$here/reports/dry-pids.txt"
echo "brain pid $brain, lobby pid $lobby (reports/dry-pids.txt); Ctrl-C stops both"
wait "$brain"
