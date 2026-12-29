#!/usr/bin/env bash
# Formatting, shell scripts and package metadata.
source "$(dirname "$0")/lib.sh"
cd "$ROOT"
say "rustfmt"; cargo fmt --all --check
say "shell scripts"; git ls-files -z '*.sh' packaging/linux/AppRun packaging/linux/PKGBUILD | xargs -0 shellcheck -x -P SCRIPTDIR -S warning
say "metadata"
if command -v desktop-file-validate >/dev/null; then desktop-file-validate packaging/linux/*.desktop; fi
for file in packaging/linux/PKGBUILD packaging/linux/bloodshed.1 "packaging/linux/$APP_ID.metainfo.xml" packaging/windows/bloodshed.manifest; do
  grep -qF "$VERSION" "$file" || die "$file does not mention version $VERSION"
done
grep -q "bloodshed-$VERSION-" "packaging/notes/$VERSION.md" || die "the release notes are for another version"
if [ -f packaging/icon/bloodshed.png ]; then
  (cd packaging/icon && sha256sum --check --quiet --strict SHA256SUMS) || die "run packaging/icons.sh --windows and commit the result"
fi
echo clean
