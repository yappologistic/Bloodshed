#!/usr/bin/env bash
# checksums.sh write|check|complete: SHA256SUMS for dist/. `complete` also insists on every file a
# release has to have, so a job that quietly produced nothing cannot slip through.
source "$(dirname "$0")/lib.sh"
expected() {
  local arch
  for arch in x86_64 arm64; do
    printf "bloodshed-$VERSION-linux-$arch.%s\n" deb rpm pkg.tar.zst AppImage tar.gz
  done
  printf "bloodshed-$VERSION-windows-x86_64%s\n" -setup.exe .zip
  printf "bloodshed-$VERSION-macos-arm64.%s\n" dmg zip
  echo PKGBUILD
}
cd "$DIST"
case "${1:-}" in
  write)
    if [ -f "bloodshed-$VERSION-linux-x86_64.pkg.tar.zst" ] && [ -f "bloodshed-$VERSION-linux-arm64.pkg.tar.zst" ]; then
      sum() { sha256sum "bloodshed-$VERSION-linux-$1.pkg.tar.zst" | cut -d' ' -f1; }
      sed "s/@SHA256_X86_64@/$(sum x86_64)/; s/@SHA256_ARM64@/$(sum arm64)/; s/^pkgver=.*/pkgver=$VERSION/" \
        "$ROOT/packaging/linux/PKGBUILD" >PKGBUILD
    fi
    find . -maxdepth 1 -type f ! -name SHA256SUMS -printf '%f\n' | LC_ALL=C sort | xargs -d '\n' sha256sum >SHA256SUMS
    cat SHA256SUMS
    ;;
  check) sha256sum --check --strict SHA256SUMS ;;
  complete)
    sha256sum --check --strict --quiet SHA256SUMS
    diff <(expected | LC_ALL=C sort) <(cut -c67- SHA256SUMS | LC_ALL=C sort) || die "the release is not complete"
    while read -r file; do [ -s "$file" ] || die "$file is empty"; done < <(expected)
    say "$(wc -l <SHA256SUMS) files, all present and correct"
    ;;
  *) die "usage: checksums.sh write|check|complete" ;;
esac
