#!/usr/bin/env bash
# The Rust tests, with a desktop to run on where the runner has none.
set -euo pipefail
run=(cargo test --workspace --locked --no-fail-fast)
if [ "$(uname -s)" = Linux ] && [ -z "${DISPLAY:-}" ]; then
  Xvfb :99 -screen 0 1440x900x24 -nolisten tcp &
  trap 'kill %1' EXIT
  export DISPLAY=:99
  sleep 1
  dbus-run-session -- bash -c 'openbox & until xdotool get_num_desktops >/dev/null 2>&1; do sleep 0.1; done; sleep 0.5; "$@"' _ "${run[@]}"
else
  "${run[@]}"
fi
