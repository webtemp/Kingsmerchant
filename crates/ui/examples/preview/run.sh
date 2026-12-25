#!/usr/bin/env bash
# Sandboxed so clicks can't type into, open, or copy anything on this desktop.
set -euo pipefail
root=$(cd "$(dirname "$0")/../../../.." && pwd)
[ $# -ge 2 ] || { echo "usage: run.sh <scene|all> <out.png|dir> [--step ...]..." >&2; exit 2; }
target=${CARGO_TARGET_DIR:-$root/target}
defs=${XDG_CACHE_HOME:-$HOME/.cache}/kingsmerchant/definitions
cargo build -q --manifest-path "$root/Cargo.toml" -p ui --example preview
scene=$1 out=$(realpath -m "$2")
shift 2
if [ "$scene" = all ]; then dir=$out; else dir=$(dirname "$out"); fi
mkdir -p "$dir"
exec bwrap --ro-bind / / --dev /dev --proc /proc --tmpfs /run/user --tmpfs /tmp \
    --ro-bind "$root" "$root" --ro-bind "$target" "$target" --bind "$dir" "$dir" \
    --unshare-pid --die-with-parent --clearenv --setenv PATH /usr/bin \
    --setenv HOME /tmp --setenv UI_PREVIEW_DEFINITIONS "$defs" \
    "$target/debug/examples/preview" "$scene" "$out" "$@"
