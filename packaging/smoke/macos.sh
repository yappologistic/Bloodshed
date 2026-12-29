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
    # The system writes its report a while after the crash.
    if [ -n "$pid" ] && ! kill -0 "$pid" 2>/dev/null; then
      for _ in $(seq 30); do
        find ~/Library/Logs/DiagnosticReports -name 'bloodshed*' -exec cp {} "$out/" \; 2>/dev/null || true
        ! compgen -G "$out/bloodshed*" >/dev/null || break
        sleep 1
      done
      for report in "$out"/bloodshed*; do
        [ ! -f "$report" ] || { echo "--- $report"; python3 "$ROOT/packaging/smoke/crash.py" "$report" || true; }
      done
    fi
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
start=$(now)
"$app" >"$out/app.log" 2>&1 & pid=$!
wait_for 40 "the window appears" window
shown=$(now) drawn=''
# A window of one colour is empty, whatever the app is busy with. The time counts from before the look.
while [ $(($(now) - shown)) -lt 15000 ]; do
  look=$(now)
  screencapture -x -R "$(window)" "$work/look.png" || true
  if [ "$("$work/desk" colours "$work/look.png" || echo 0)" -gt 24 ]; then drawn=$look; break; fi
  kill -0 "$pid" 2>/dev/null || die "the app ended before it drew anything"
done
[ -n "$drawn" ] || die "the window appeared after $((shown - start)) ms and stayed blank"
blank=$((drawn - shown))
echo "window after $((shown - start)) ms, its picture $blank ms later"
wait_for 20 "the app answers" ask ctl show
sleep 2
screencapture -x "$out/start.png"
box=$(window); echo "window at $box"
screencapture -x -R "$box" "$out/window.png"
colours=$("$work/desk" colours "$out/window.png"); echo "$colours colours"
[ "$colours" -gt 24 ] || die "the window is blank"
[ "$blank" -le 500 ] || die "the window was blank for $blank ms; 500 is the most"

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

say "show and hide in a hurry"
for word in hide show hide show hide show hide; do ask ctl "$word"; done
wait_for 5 "the window hides" hidden
sleep 1
hidden || die "hide was asked last, and the window is there"
for word in show hide show hide show; do ask ctl "$word"; done
wait_for 5 "the window returns" window
sleep 1
box=$(window) || die "show was asked last, and the window is gone"
screencapture -x -R "$box" "$work/look.png"
[ "$("$work/desk" colours "$work/look.png")" -gt 24 ] || die "the window came back blank"

say "export and import"
"$work/desk" may-type || die "this machine does not let the test press keys"
panels=0
asking() { [ "$("$work/desk" panels "$pid")" -gt "$panels" ]; }
closed() { ! asking; }
# choose BUTTON FILE SHOT: presses one of the two buttons on the page for exports, and answers the
# system's file window with a file. Go to Folder takes the folder, or the file to open.
choose() {
  ask ctl run export-settings; sleep 1
  panels=$("$work/desk" panels "$pid")
  for _ in $(seq "$1"); do "$work/desk" press tab; sleep 0.2; done
  "$work/desk" press return
  wait_for 20 "the file window opens" asking
  sleep 1.5; "$work/desk" press go-to
  sleep 1.5; "$work/desk" type "$2"
  sleep 1; "$work/desk" press return
  sleep 1.5; screencapture -x "$out/$3.png"
  "$work/desk" press return
  wait_for 15 "the file window closes" closed
}
mkdir "$work/files"
file=$work/files/bloodshed-settings.json # The name the app proposes.
choose 1 "$work/files" export
wait_for 10 "the exported file" test -s "$file"
echo "exported $(wc -c <"$file") bytes"
grep -q '"bloodshed": 1' "$file" || die "the exported file is not an export"
# What comes back has to be what the file says, so it gets something the app does not have yet.
perl -pi -e 's/"snippets": \[\]/"snippets": [{"name":"Brought back","keyword":"back","text":"From the file"}]/' "$file"
grep -q "Brought back" "$file" || die "the exported file has no empty list of snippets"
choose 2 "$file" import
found() { ask ctl query "Brought back" | grep -q "Brought back"; }
wait_for 10 "the imported snippet" found
screencapture -x "$out/imported.png"

say "quit"
began=$(now) asked=0 code=0
ask ctl quit || asked=$?
answered=$(($(now) - began))
for _ in $(seq 250); do kill -0 "$pid" 2>/dev/null || break; sleep 0.02; done
if kill -0 "$pid" 2>/dev/null; then die "ctl quit gave $asked after $answered ms, and the app is still there"; fi
ended=$(($(now) - began))
wait "$pid" || code=$?
echo "ctl quit: exit code $asked after $answered ms. The app: exit code $code after $ended ms"
[ "$asked$code" = 00 ] || die "quitting went wrong"
[ "$ended" -le 1000 ] || die "quitting took $ended ms; 1000 is the most"
pid=
kill -INT "$film" 2>/dev/null || true; wait "$film" 2>/dev/null || true; film=
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then echo "**macOS**: window after $((shown - start)) ms, picture $blank ms later, quit in $ended ms, $memory MB while hidden" >>"$GITHUB_STEP_SUMMARY"; fi
say "passed"
