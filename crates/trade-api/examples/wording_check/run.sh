#!/usr/bin/env bash
# Run after a new league: lists the mods the app can't find on the trade site.
set -euo pipefail
root=$(cd "$(dirname "$0")/../../../.." && pwd)
stats=${XDG_CACHE_HOME:-$HOME/.cache}/kingsmerchant/definitions/stats.json
[ -f "$stats" ] || { echo "start Kingsmerchant once first, it downloads $stats" >&2; exit 1; }
wordings=$(mktemp)
trap 'rm -f "$wordings"' EXIT
curl -fsS -o "$wordings" \
    https://repoe-fork.github.io/poe2/stat_translations/stat_descriptions.min.json
cargo run -q --manifest-path "$root/Cargo.toml" -p trade-api --example wording_check -- \
    "$stats" "$wordings" "$@"
