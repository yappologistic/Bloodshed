#!/bin/sh
# Copies Bloodshed into ~/.local, or into the folder given with --prefix. --remove takes it out again.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
prefix=${HOME:?}/.local
remove=
while [ $# -gt 0 ]; do
  case $1 in
    --prefix) prefix=${2:?a folder}; shift 2 ;;
    --remove) remove=1; shift ;;
    *) echo "usage: install.sh [--prefix DIR] [--remove]" >&2; exit 2 ;;
  esac
done
# The menu entry is read from anywhere.
case $prefix in /*) ;; *) prefix=$PWD/$prefix ;; esac
(cd "$here" && find bin share -type f) | while read -r file; do
  # Removing first matters: a running copy keeps its old file, while writing over it would fail.
  rm -f "${prefix:?}/${file:?}"
  [ -z "$remove" ] || continue
  mode=644; [ "$file" != bin/bloodshed ] || mode=755
  mkdir -p "$(dirname "$prefix/$file")"
  cp "$here/$file" "$prefix/$file"
  chmod "$mode" "$prefix/$file"
done
if [ -n "$remove" ]; then
  # What starts at login names the file with every link followed. Another copy keeps its entry.
  bin=$(cd "$prefix/bin" 2>/dev/null && pwd -P) || bin=$prefix/bin
  login=${XDG_CONFIG_HOME:-$HOME/.config}/autostart/io.github.yappologistic.Bloodshed.desktop
  if grep -qF -e "Exec=$bin/bloodshed " -e "Exec=\"$bin/bloodshed\"" -e "Exec=\"$bin/bloodshed (deleted)\"" "$login" 2>/dev/null; then
    rm -f "$login"
  fi
  echo "Removed Bloodshed from $prefix. Your settings, clipboard history and notes are still in ${XDG_DATA_HOME:-$HOME/.local/share}/bloodshed, your scripts in ${XDG_CONFIG_HOME:-$HOME/.config}/bloodshed."
  exit 0
fi
# ~/.local/bin is not on every desktop's path, so the menu entry names the file in full.
entry=share/applications/io.github.yappologistic.Bloodshed.desktop
sed "s|^Exec=bloodshed|Exec=\"$prefix/bin/bloodshed\"|; s|^TryExec=.*|TryExec=$prefix/bin/bloodshed|" \
  "$here/$entry" >"$prefix/$entry"
if command -v update-desktop-database >/dev/null 2>&1; then update-desktop-database -q "$prefix/share/applications" || true; fi
echo "Installed Bloodshed into $prefix. Start it from the menu, or with $prefix/bin/bloodshed"
