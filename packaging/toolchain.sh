#!/usr/bin/env bash
# Installs the pinned Rust and Blood on Linux and macOS, unless they are already here.
source "$(dirname "$0")/lib.sh"
need curl

if ! command -v rustup >/dev/null && [ ! -x "$HOME/.cargo/bin/rustup" ]; then
  curl -fsSL --proto '=https' https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain "$RUST_VERSION"
fi
export PATH="$HOME/.cargo/bin:$HOME/.blood/bin:$PATH"
rustup toolchain list | grep -q "^$RUST_VERSION" ||
  rustup toolchain install "$RUST_VERSION" --profile minimal -c clippy -c rustfmt --no-self-update

if [ "$(blood --version 2>/dev/null | cut -d' ' -f2)" != "$BLOOD_VERSION" ]; then
  script=$(mktemp)
  curl -fsSL --proto '=https' -o "$script" \
    "https://raw.githubusercontent.com/anomalyco/blood/v$BLOOD_VERSION/tools/install/install.sh"
  sh "$script" --version "$BLOOD_VERSION"
  rm -f "$script"
fi

# On a runner, later steps need the same path and compiler.
if [ -n "${GITHUB_PATH:-}" ]; then printf '%s\n' "$HOME/.cargo/bin" "$HOME/.blood/bin" >>"$GITHUB_PATH"; fi
if [ -n "${GITHUB_ENV:-}" ]; then printf 'RUSTUP_TOOLCHAIN=%s\n' "$RUST_VERSION" >>"$GITHUB_ENV"; fi
RUSTUP_TOOLCHAIN=$RUST_VERSION rustc --version
blood --version
