#!/usr/bin/env bash
# Redraws the small pictures the look picker shows; size is `PICTURE` in looks/picker.rs.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
looks=$here/../../src/looks
target=${CARGO_TARGET_DIR:-$here/../../../../target}
mkdir -p "$target"
work=$(mktemp -d "$target/pictures.XXXX")
trap 'rm -r "$work"' EXIT
for look in market trade-site two-pane strip ledger dial floating; do
    "$here/run.sh" rare "$work/$look.png" --look "$look" --no-art --backdrop bare --fit 281x256
    mv "$work/$look.png" "$looks/${look/-/_}/picture.png"
done
