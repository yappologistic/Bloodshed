# Shared by every script here. Source it; it sets the names and the version once.
# shellcheck shell=bash disable=SC2034
set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
APP_ID=io.github.yappologistic.Bloodshed
REPO=yappologistic/Bloodshed
HOMEPAGE=https://github.com/$REPO
SUMMARY='A launcher and desktop toolkit'
RUST_VERSION=1.100.1
BLOOD_VERSION=0.0.26
VERSION=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml")
DIST=${DIST:-$ROOT/dist}

# Same input, same bytes: archives take their dates from the commit.
if [ -z "${SOURCE_DATE_EPOCH:-}" ]; then
  SOURCE_DATE_EPOCH=$(git -C "$ROOT" -c safe.directory='*' log -1 --format=%ct 2>/dev/null || echo 1767225600)
fi
export SOURCE_DATE_EPOCH

say() { printf '\033[1m==> %s\033[0m\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }
need() { for tool in "$@"; do command -v "$tool" >/dev/null || die "$tool is needed"; done; }

# The three spellings of a CPU: ours (and rpm's), Debian's.
arch_of() { case "$1" in x86_64 | amd64) echo x86_64 ;; aarch64 | arm64) echo arm64 ;; *) die "no build for $1" ;; esac; }
deb_arch() { case "$1" in x86_64) echo amd64 ;; arm64) echo arm64 ;; esac; }
gnu_arch() { case "$1" in x86_64) echo x86_64 ;; arm64) echo aarch64 ;; esac; }

# Everything in the tree gets the commit's date and plain permissions.
normalise() { find "$1" -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +; }

# The engine's default needs a 2013 processor. Bloodshed is meant to run on weak machines too.
engine_cpu() { case "$(uname -m)" in x86_64 | amd64) echo x86-64-v2 ;; *) uname -s | grep -q Darwin && echo apple-m1 || echo generic ;; esac; }
