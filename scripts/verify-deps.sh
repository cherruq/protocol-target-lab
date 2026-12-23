#!/usr/bin/env bash
set -euo pipefail
project_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$project_root"
test -s Cargo.lock
test -s frontend/package-lock.json
cargo metadata --locked --offline --format-version 1 > /dev/null
(cd frontend && npm cache verify --cache "$project_root/.local/cache/npm")
bases=$(python3 -B scripts/roles.py bases)
while IFS= read -r base_image; do
    [[ -n "$base_image" ]] && docker image inspect "$base_image" > /dev/null
done <<< "$bases"
builders=$(python3 -B scripts/roles.py builders)
while IFS= read -r build_image; do
    [[ -n "$build_image" ]] && docker image inspect "$build_image" > /dev/null
done <<< "$builders"
printf '%s\n' 'Cargo resolves offline, npm cache is intact, and all runtime bases and build images are local.'
