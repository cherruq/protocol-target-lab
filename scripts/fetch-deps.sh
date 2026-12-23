#!/usr/bin/env bash
set -euo pipefail
project_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$project_root"
if [[ ${OFFLINE:-0} == 1 ]]; then
    printf '%s\n' 'fetch-deps is an explicit online preparation step; omit OFFLINE=1.' >&2
    exit 2
fi
cargo fetch --locked
(cd frontend && npm ci --cache "$project_root/.local/cache/npm" --no-audit --no-fund)
bases=$(python3 -B scripts/roles.py bases)
while IFS= read -r base_image; do
    [[ -n "$base_image" ]] && docker pull "$base_image"
done <<< "$bases"
python3 -B scripts/roles.py build-builders
printf '%s\n' 'Cargo/npm, locked runtime bases, and build images prepared.'
