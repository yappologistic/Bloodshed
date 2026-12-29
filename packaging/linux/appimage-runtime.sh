#!/usr/bin/env bash
# appimage-runtime.sh ARCH FILE: fetches the small static program every AppImage starts with (MIT).
source "$(dirname "$0")/../lib.sh"
release=20251108
case "$1" in
  x86_64) sum=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
  arm64) sum=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
  *) die "no runtime for $1" ;;
esac
curl -fsSL --proto '=https' --retry 3 -o "$2" \
  "https://github.com/AppImage/type2-runtime/releases/download/$release/runtime-$(gnu_arch "$1")"
echo "$sum  $2" | sha256sum --check --quiet || die "the AppImage runtime is not the pinned one"
