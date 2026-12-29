#!/usr/bin/env bash
# What the tests need on a Debian-like machine: a virtual desktop, a software Vulkan driver, the
# libraries the app opens at run time, and a screen recorder.
set -euo pipefail
sudo apt-get update -qq
sudo apt-get install -y -qq --no-install-recommends xvfb openbox sway foot xdotool imagemagick ffmpeg dbus dbus-x11 \
  xdg-desktop-portal xdg-desktop-portal-gtk \
  mesa-vulkan-drivers libvulkan1 libxcb1 libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 libfontconfig1 fonts-dejavu-core
