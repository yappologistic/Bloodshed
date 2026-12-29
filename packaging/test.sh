#!/usr/bin/env bash
# The Rust tests, with a desktop to run on where the runner has none.
set -euo pipefail
run=(cargo test --workspace --locked --no-fail-fast)
if [ "$(uname -s)" = Linux ] && [ -z "${DISPLAY:-}" ]; then
  Xvfb :99 -screen 0 1440x900x24 -nolisten tcp &
  trap 'kill %1' EXIT
  export DISPLAY=:99
  sleep 1
  dbus-run-session -- bash -c 'openbox & "$@"' _ "${run[@]}"
else
  "${run[@]}"
fi
