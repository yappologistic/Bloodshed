#!/usr/bin/env bash
# macos.sh DMG OUT: installs from the disk image, starts the app on the runner's desktop and uses it.
# Fails when its window never appears. Leaves screenshots, a log and a video.
source "$(dirname "$0")/../lib.sh"
dmg=$1 out=$2
mkdir -p "$out"
work=$(mktemp -d)
pid='' film=''
finish() {
  local code=$?
  if [ $code -ne 0 ]; then
    screencapture -x "$out/failure.png" || true
    echo "--- the app's log"; tail -60 "$out/app.log" 2>/dev/null || true
    log show --last 3m --style compact --predicate 'process == "bloodshed"' 2>/dev/null | tail -40 || true
    find ~/Library/Logs/DiagnosticReports -name 'bloodshed*' -exec cp {} "$out/" \; 2>/dev/null || true
  fi
  [ -z "$pid" ] || kill "$pid" 2>/dev/null || true
  [ -z "$film" ] || kill -INT "$film" 2>/dev/null || true
  exit $code
}
trap finish EXIT
now() { perl -MTime::HiRes=time -e 'printf "%d\n", time * 1000'; }
wait_for() {
  local end=$(($(now) + $1 * 1000)) what=$2; shift 2
  until "$@" >/dev/null 2>&1; do
    [ -z "$pid" ] || kill -0 "$pid" 2>/dev/null || die "the app ended while waiting: $what"
    [ "$(now)" -lt "$end" ] || die "timed out: $what"
    sleep 0.1
  done
}
swiftc -O -o "$work/desk" "$ROOT/packaging/smoke/desk.swift"
window() { "$work/desk" window "$pid"; }
hidden() { ! window; }

say "install"
mkdir "$work/mount"
hdiutil attach -quiet -nobrowse -readonly -mountpoint "$work/mount" "$dmg"
[ -L "$work/mount/Applications" ] || die "the image has no link to Applications"
ditto "$work/mount/Bloodshed.app" "$work/Bloodshed.app"
hdiutil detach -quiet "$work/mount"
codesign --verify --strict "$work/Bloodshed.app"
app=$work/Bloodshed.app/Contents/MacOS/bloodshed

ask() { perl -e 'alarm 15; exec @ARGV' "$app" "$@"; } # An app that ignores its arguments must not hang the test.

say "version"
version=$(ask --version) || die "--version did not return"; echo "$version"
[[ "$version" == *"$VERSION"* ]] || die "expected $VERSION"
if ask ctl show >/dev/null 2>&1; then die "ctl claims success while nothing runs"; fi

screencapture -v -V 45 -x "$out/video.mov" >/dev/null 2>&1 & film=$!
say "start"
began=$(now)
"$app" >"$out/app.log" 2>&1 & pid=$!
wait_for 40 "the app answers" ask ctl show
wait_for 20 "the window appears" window
echo "window after $(($(now) - began)) ms"
sleep 2
screencapture -x "$out/start.png"
box=$(window); echo "window at $box"
screencapture -x -R "$box" "$out/window.png"
colours=$("$work/desk" colours "$out/window.png"); echo "$colours colours"
[ "$colours" -gt 24 ] || die "the window is blank"

say "query"
ask ctl query '2+2' | tee "$out/query.txt"
grep -q 4 "$out/query.txt" || die "2+2 has no answer"

say "hide and show"
ask ctl hide; wait_for 5 "the window hides" hidden
sleep 1.5
memory=$(($(ps -o rss= -p "$pid") / 1024)); before=$(ps -o time= -p "$pid"); sleep 4; after=$(ps -o time= -p "$pid")
echo "hidden: $memory MB resident, CPU time $before then $after"
ask ctl show; wait_for 5 "the window returns" window
sleep 1; screencapture -x "$out/again.png"

say "quit"
ask ctl quit
for _ in $(seq 100); do kill -0 "$pid" 2>/dev/null || break; sleep 0.05; done
if kill -0 "$pid" 2>/dev/null; then die "the app did not quit"; fi
wait "$pid" || die "the app ended with code $?"
pid=
kill -INT "$film" 2>/dev/null || true; wait "$film" 2>/dev/null || true; film=
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then echo "**macOS**: $colours colours, $memory MB while hidden" >>"$GITHUB_STEP_SUMMARY"; fi
say "passed"
