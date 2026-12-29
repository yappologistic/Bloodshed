#!/usr/bin/env bash
# wayland.sh BLOODSHED OUT: starts the installed app on a Wayland desktop without a screen (sway) and
# uses it the way a person would. Same limits as linux.sh. Leaves screenshots and logs.
source "$(dirname "$0")/../lib.sh"
app=$1 out=$2
need sway swaymsg grim wtype python3 convert compare "$app"
mkdir -p "$out"
work=$(mktemp -d)
# A clean user. The path of the app's socket has to stay short.
export HOME=$work/home XDG_RUNTIME_DIR=$work/run
unset XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME DISPLAY WAYLAND_DISPLAY SWAYSOCK
export RUNE_GPU_LOG=1 # Says in the log which way it draws.
mkdir -p "$HOME"; mkdir -m700 "$XDG_RUNTIME_DIR"
pid='' desktop='' keys=''
finish() {
  local code=$?
  if [ $code -ne 0 ]; then
    grim "$out/failure.png" 2>/dev/null || true
    echo "--- windows"; tree || true
    echo "--- the app's log"; tail -60 "$out/app.log" 2>/dev/null || true
    echo "--- the desktop's log"; tail -20 "$out/sway.log" 2>/dev/null || true
  fi
  [ -z "$pid" ] || kill "$pid" 2>/dev/null || true
  [ -z "$keys" ] || kill "$keys" 2>/dev/null || true
  [ -z "$desktop" ] || kill "$desktop" 2>/dev/null || true
  exit $code
}
trap finish EXIT

now() { date +%s%3N; }
wait_for() { # SECONDS WHAT COMMAND...
  local end=$(($(now) + $1 * 1000)) what=$2; shift 2
  until "$@" >/dev/null 2>&1; do
    [ -z "$pid" ] || kill -0 "$pid" 2>/dev/null || die "the app ended while waiting: $what"
    [ "$(now)" -lt "$end" ] || die "timed out: $what"
    sleep 0.05
  done
}
# Every window on screen: process, whether it has the keyboard, and its place as grim wants it.
tree() {
  swaymsg -r -t get_tree | python3 -c '
import json, sys
def walk(n):
    if n.get("pid") and n.get("visible"):
        r = n["rect"]
        print(n["pid"], "keyboard" if n["focused"] else "idle", "%d,%d %dx%d" % (r["x"], r["y"], r["width"], r["height"]))
    for m in n["nodes"] + n["floating_nodes"]: walk(m)
walk(json.load(sys.stdin))'
}
window() { tree | grep "^$pid " | grep .; }
hidden() { ! window; }
keyboard() { window | grep keyboard; }
# The place of the window as WIDTHxHEIGHT+X+Y.
place() { window | head -1 | sed -E 's/.* (-?[0-9]+),(-?[0-9]+) ([0-9]+x[0-9]+)$/\3+\1+\2/'; }

say "a desktop"
printf 'output HEADLESS-1 resolution 1440x900\noutput * background #ffffff solid_color\nxwayland disable\n' >"$work/sway.conf"
WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 WLR_HEADLESS_OUTPUTS=1 \
  sway --unsupported-gpu -c "$work/sway.conf" >"$out/sway.log" 2>&1 & desktop=$!
socket() { compgen -G "$XDG_RUNTIME_DIR/$1" | grep -v '\.lock$' | head -1 | grep .; }
wait_for 20 "the desktop" socket 'sway-ipc*'
wait_for 20 "the desktop" socket 'wayland-*'
SWAYSOCK=$(socket 'sway-ipc*'); WAYLAND_DISPLAY=$(basename "$(socket 'wayland-*')")
export SWAYSOCK WAYLAND_DISPLAY
sway --version
# wtype unplugs its keyboard when it is done. With no other one there, that takes the keyboard from every
# window, so one stays plugged in.
wtype -s 1000000 & keys=$!

# picture SINCE: waits for the window that was asked for at SINCE to hold its picture.
picture() {
  local asked=$1 shown look seen
  wait_for 40 "the window appears" window
  shown=$(now) late=''
  while [ $(($(now) - shown)) -lt 15000 ]; do
    look=$(now)
    grim -t ppm "$work/look.ppm"
    seen=$(convert "$work/look.ppm" -crop "$(place)" +repage -scale '50%' -format '%k' info:)
    if [ "$seen" -gt 24 ]; then late=$((look - shown)); break; fi
    kill -0 "$pid" 2>/dev/null || die "the app ended before it drew anything"
  done
  before=$((shown - asked))
  [ -n "$late" ] || die "the window appeared after $before ms and stayed blank"
  echo "window after $before ms, its picture $late ms later"
  [ "$late" -le 500 ] || die "the picture came $late ms after the window; 500 is the most"
}

ask() { timeout 15 "$app" "$@"; } # An app that ignores its arguments must not hang the test.

say "version"
version=$(ask --version) || die "--version did not return"
echo "$version"
[[ "$version" == *"$VERSION"* ]] || die "expected $VERSION"
if ask ctl show >/dev/null 2>&1; then die "ctl claims success while nothing runs"; fi

say "start"
start=$(now)
"$app" >"$out/app.log" 2>&1 & pid=$!
picture "$start"; first=$before drawn=$late
wait_for 20 "the app answers" ask ctl show
wait_for 5 "the window has the keyboard" keyboard
sleep 1.5
grim "$out/start.png"
window

say "query"
ask ctl query '2+2' | tee "$out/query.txt"
grep -q 4 "$out/query.txt" || die "2+2 has no answer"
sleep 1; grim "$out/answered.png"
wtype -d 60 '12*12'; sleep 1
grim "$out/typed.png"
keyboard >/dev/null || die "typing took the window or its keyboard away"
changed=$(compare -metric AE "$out/answered.png" "$out/typed.png" null: 2>&1 || true)
echo "typing changed $changed pixels"
[ "${changed%%.*}" -gt 500 ] || die "typing did not reach the window"

say "hide and show"
ask ctl hide; wait_for 5 "the window hides" hidden
sleep 1.5
memory=$(awk '/VmRSS/ { print int($2 / 1024) }' "/proc/$pid/status")
ticks() { awk '{ print $14 + $15 }' "/proc/$pid/stat"; }
before=$(ticks); sleep 4; used=$(($(ticks) - before))
echo "hidden: $memory MB resident, $used CPU ticks in 4 s"
began=$(now)
ask ctl show & showing=$!
picture "$began"
wait "$showing" || die "ctl show failed"
wait_for 5 "the window has the keyboard" keyboard
sleep 1; grim "$out/again.png"

say "show and hide in a hurry"
for word in hide show hide show hide show hide; do ask ctl "$word"; done
wait_for 5 "the window hides" hidden
sleep 1
hidden || die "hide was asked last, and the window is there"
for word in show hide show hide; do ask ctl "$word"; done
began=$(now)
ask ctl show
picture "$began"
sleep 1
[ -n "$(window)" ] || die "show was asked last, and the window is gone"

say "quit"
began=$(now) asked=0 code=0
ask ctl quit || asked=$?
for _ in $(seq 250); do kill -0 "$pid" 2>/dev/null || break; sleep 0.02; done
if kill -0 "$pid" 2>/dev/null; then die "ctl quit gave $asked, and the app is still there"; fi
ended=$(($(now) - began))
wait "$pid" || code=$?
pid=
echo "ctl quit: exit code $asked. The app: exit code $code after $ended ms"
[ "$asked$code" = 00 ] || die "quitting went wrong"
[ "$ended" -le 1000 ] || die "quitting took $ended ms; 1000 is the most"
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
  echo "**Wayland (sway)**: window after $first ms, picture $drawn ms later, quit in $ended ms, $memory MB while hidden, $used CPU ticks in 4 s at rest" >>"$GITHUB_STEP_SUMMARY"
fi
say "passed"
