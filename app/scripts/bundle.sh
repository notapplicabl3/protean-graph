#!/usr/bin/env bash
# Build the release binary and install it as ~/Applications/Protean Dev.app through the
# vendored Rune installer (scripts/rune/mac-app). `--only-relaunch`: a closed app is installed
# and not opened; a copy that runs is swapped and opened again with its own arguments.
# Arguments after `--` go to the app, for example: scripts/bundle.sh -- --brain ~/protean/brain/protean
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
cd "$here"
if [ -d /opt/homebrew/opt/rustup/bin ]; then
  export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
fi
# The flavour (crates/console/src/flavour.rs holds the same name and bundle id). Protean Dev
# is the default. Protean Prime is built only by a promotion, in the Prime clone.
flavour="${PROTEAN_FLAVOR:-dev}"
case "$flavour" in
  dev) name="Protean Dev"; id=com.protean.console.dev ;;
  prime) name="Protean Prime"; id=com.protean.console.rune ;;
  *) echo "bundle.sh: PROTEAN_FLAVOR is '$flavour'; it must be dev or prime" >&2; exit 2 ;;
esac
export PROTEAN_FLAVOR="$flavour"
cargo build --release -p protean-rune
# The guide follows each build of the app, so a promotion renews the Prime guide. A guide that
# does not build never stops the app's build: the last built guide stays, and this line says so.
scripts/guide.sh || echo "bundle.sh: the guide did not build; the last built guide stays" >&2
exec scripts/rune/mac-app --name "$name" --id "$id" --exe protean-rune \
  --bin target/release/protean-rune --icon crates/app/assets/brand/Protean.icns --only-relaunch "$@"
