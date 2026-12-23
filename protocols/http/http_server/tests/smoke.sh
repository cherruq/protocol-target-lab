#!/usr/bin/env bash
set -euo pipefail
project_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../../../.." && pwd)
cd "$project_root"
case ${SCENARIO:-http-basic} in
    http-basic) ;;
    *) printf '%s\n' 'Supported scenario: http-basic.' >&2; exit 2 ;;
esac
args=(--host "${TARGET_ADDR:-127.0.0.1}" --port "${TARGET_PORT:-18090}")
args+=(--response-length "${RESPONSE_LENGTH:-64}" --response-mode "${RESPONSE_MODE:-fixed}")
exec python3 protocols/http/http_server/tests/http_smoke.py "${args[@]}"
