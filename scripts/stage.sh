#!/usr/bin/env bash
# Stage an addon into termo's extensions dir for instant local install.
#
#   scripts/stage.sh <addon>        # build + copy into the add-on manager's dir
#
# The add-on manager scans <data>/termo/addons/extensions/<name>/ for a
# manifest.json + dynamic library, so after this runs the addon shows up in
# `termo ext list` and the GUI add-on manager — restart termo (or rescan).
set -euo pipefail

ADDON="${1:-}"
[[ -n "$ADDON" ]] || { echo "usage: $0 <addon>"; exit 1; }
[[ -d "addons/$ADDON" ]] || { echo "no addon dir addons/$ADDON"; exit 1; }

NAME="$(sed -n 's/^name = "\(.*\)"/\1/p' "addons/$ADDON/Cargo.toml" | head -1)"
[[ -n "$NAME" ]] || { echo "cannot read crate name from addons/$ADDON/Cargo.toml"; exit 1; }

# The add-on manager's data dir (matches service::addons_base_dir()).
case "$(uname -s)" in
  Darwin) DATA="$HOME/Library/Application Support" ;;
  Linux)  DATA="${XDG_DATA_HOME:-$HOME/.local/share}" ;;
  *)      DATA="$HOME" ;; # Windows: not staged here, use the release workflow
esac
DEST="$DATA/termo/addons/extensions/$NAME"

echo "building $NAME (release)"
cargo build -p "$NAME" --release

TARGET_DIR="${CARGO_TARGET_DIR:-target}"
echo "staging into $DEST"
rm -rf "$DEST"
mkdir -p "$DEST"
if [[ "$(uname -s)" == "Darwin" ]]; then
  LIB="$TARGET_DIR/release/lib${NAME}.dylib"
else
  LIB="$TARGET_DIR/release/lib${NAME}.so"
fi
[[ -f "$LIB" ]] || { echo "built library not found: $LIB"; exit 1; }
cp "$LIB" "$DEST/"
cp "addons/$ADDON/manifest.json" "$DEST/manifest.json"

echo "staged:"
ls -la "$DEST"
echo
echo "enable it with: termo ext list   (or restart termo and use the add-on manager)"
