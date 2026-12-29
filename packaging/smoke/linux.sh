#!/usr/bin/env bash
# linux.sh BLOODSHED OUT: starts the installed app on an X desktop and uses it the way a person
# would. Fails when its window never appears. Leaves screenshots, a log and, with ffmpeg, a video.
# Makes a virtual desktop when there is none.
source "$(dirname "$0")/../lib.sh"
app=$1 out=$2
need xdotool "$app"
mkdir -p "$out"
work=$(mktemp -d)
# A clean user: no settings, no session services, a private runtime folder.
export HOME=$work/home XDG_RUNTIME_DIR=$work/run
unset XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME WAYLAND_DISPLAY
export RUNE_GPU_LOG=1 # Says in the log which way it draws.
mkdir -p "$HOME"; mkdir -m700 "$XDG_RUNTIME_DIR"
started=() pid=
finish() {
  local code=$?
  if [ $code -ne 0 ]; then
    shot failure || true
    echo "--- windows"; xdotool search --onlyvisible --name . getwindowname %@ 2>/dev/null || true
    echo "--- the app's log"; tail -60 "$out/app.log" 2>/dev/null || true
    if [ -n "$pid" ] && [ -d "/proc/$pid" ]; then
      echo "--- what its threads wait for"
      for t in "/proc/$pid/task"/*; do echo "$(cat "$t/comm") $(awk '/State/ { print $2 }' "$t/status") $(cat "$t/wchan" 2>/dev/null)"; done | sort | uniq -c
      echo "--- libraries it opened"; awk '/\.so/ { print $6 }' "/proc/$pid/maps" | sort -u | grep -E 'vulkan|xcb|X11|wayland|xkb|fontconfig|gallium|LLVM' || true
    fi
  fi
  [ -z "$pid" ] || kill "$pid" 2>/dev/null || true
  for p in "${started[@]}"; do kill "$p" 2>/dev/null || true; done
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
window() { xdotool search --onlyvisible --class '^(io\.github\.yappologistic\.)?bloodshed$' 2>/dev/null | tail -1 | grep .; }
hidden() { ! window; }
magick() { if type -P magick >/dev/null; then command magick "$@"; else convert "$@"; fi; }
shot() {
  if command -v import >/dev/null; then import -window root "$out/$1.png"; else magick import -window root "$out/$1.png"; fi
}

if [ -z "${DISPLAY:-}" ]; then
  need Xvfb
  for n in $(seq 90 120); do [ -e "/tmp/.X$n-lock" ] || break; done
  Xvfb ":$n" -screen 0 1440x900x24 -nolisten tcp >"$out/x.log" 2>&1 & started+=($!)
  export DISPLAY=:$n
  wait_for 10 "the virtual desktop" xdotool getdisplaygeometry
fi
# A window manager loses the windows that ask to appear while it is still starting, whoever's they are.
if command -v openbox >/dev/null; then
  openbox >/dev/null 2>&1 & started+=($!)
  wait_for 10 "the window manager" xdotool get_num_desktops
  sleep 0.5
fi

ask() { timeout 15 "$app" "$@"; } # An app that ignores its arguments must not hang the test.

say "version"
version=$(ask --version) || die "--version did not return"
echo "$version"
echo "graphics devices: $(ls /dev/dri 2>/dev/null | tr '\n' ' ')"
[[ "$version" == *"$VERSION"* ]] || die "expected $VERSION"
if ask ctl show >/dev/null 2>&1; then die "ctl claims success while nothing runs"; fi

if command -v ffmpeg >/dev/null; then
  size=$(xdotool getdisplaygeometry | tr ' ' x)
  ffmpeg -loglevel error -y -f x11grab -framerate 30 -video_size "$size" -i "$DISPLAY" -t 60 \
    -c:v libx264 -preset veryfast -pix_fmt yuv420p "$out/video.mp4" & video=$!; started+=("$video")
fi

say "start"
start=$(now) began=$(now)
"$app" >"$out/app.log" 2>&1 & pid=$!
wait_for 40 "the window appears" window
shown=$(now) drawn='' id=$(window)
# A window of one colour is empty, whatever the app is busy with. The time counts from before the look.
while [ $(($(now) - shown)) -lt 15000 ]; do
  look=$(now)
  import -silent -window "$id" "ppm:$work/look.ppm"
  if [ "$(magick "$work/look.ppm" -format '%k' info:)" -gt 24 ]; then drawn=$look; break; fi
  kill -0 "$pid" 2>/dev/null || die "the app ended before it drew anything"
done
[ -n "$drawn" ] || die "the window appeared after $((shown - began)) ms and stayed blank"
blank=$((drawn - shown))
echo "window after $((shown - began)) ms, its picture $blank ms later"
wait_for 20 "the app answers" ask ctl show
sleep 1.5
shot start
# A window full of one colour is not an interface.
eval "$(xdotool getwindowgeometry --shell "$(window)")"
magick "$out/start.png" -crop "${WIDTH}x$HEIGHT+$X+$Y" +repage "$out/window.png"
colours=$(magick "$out/window.png" -format '%k' info:)
echo "${WIDTH}x$HEIGHT window, $colours colours"
[ "$colours" -gt 24 ] || die "the window is blank"
[ "$blank" -le 500 ] || die "the window was blank for $blank ms; 500 is the most"

say "query"
ask ctl query '2+2' | tee "$out/query.txt"
grep -q 4 "$out/query.txt" || die "2+2 has no answer"
xdotool type --delay 60 '12*12'; sleep 1; shot typed

say "hide and show"
ask ctl hide; wait_for 5 "the window hides" hidden
sleep 1.5
memory=$(awk '/VmRSS/ { print int($2 / 1024) }' "/proc/$pid/status")
ticks() { awk '{ print $14 + $15 }' "/proc/$pid/stat"; }
before=$(ticks); sleep 4; used=$(($(ticks) - before))
echo "hidden: $memory MB resident, $used CPU ticks in 4 s"
began=$(now); ask ctl show; wait_for 5 "the window returns" window
echo "shown again after $(($(now) - began)) ms, including the command itself"
sleep 1; shot again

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
if [ -n "${video:-}" ]; then kill -INT "$video"; wait "$video" 2>/dev/null || true; fi
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
  echo "**Linux**: window after $((shown - start)) ms, picture $blank ms later, quit in $ended ms, $memory MB while hidden, $used CPU ticks in 4 s at rest" >>"$GITHUB_STEP_SUMMARY"
fi
say "passed"
