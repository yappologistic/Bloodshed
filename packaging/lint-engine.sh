#!/usr/bin/env bash
# The engine's lint. `blood lint` ends with 0 when all it has is advice, so any finding is counted here.
set -euo pipefail
cd "$(dirname "$0")/../engine"
code=0
found=$(blood lint --no-color 2>&1) || code=$?
printf '%s\n' "$found"
[ "$code" -eq 0 ] || exit "$code"
grep -qx 'ok: 0 lint findings' <<<"$found" || { echo "advice counts as a finding here" >&2; exit 1; }
