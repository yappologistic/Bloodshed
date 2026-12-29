#!/usr/bin/env bash
# package.sh FOLDER: makes the installer and the portable zip from a folder holding bloodshed.exe and
# bloodshed_engine.dll. Runs on Linux, where the tools are one apt-get away and the result is the same
# every time.
source "$(dirname "$0")/../lib.sh"
need makensis python3
from=$(cd "${1:-$ROOT/target/package/windows-x86_64}" && pwd)
for file in bloodshed.exe bloodshed_engine.dll; do [ -s "$from/$file" ] || die "$from/$file is missing"; done
name=bloodshed-$VERSION-windows-x86_64
work=$(mktemp -d); trap 'rm -rf "${work:?}"' EXIT
mkdir -p "$DIST"
tree=$work/$name
mkdir "$tree"
cp "$from/bloodshed.exe" "$from/bloodshed_engine.dll" "$tree/"
sed 's/$/\r/' "$ROOT/LICENSE" >"$tree/LICENSE.txt"
python3 "$ROOT/packaging/licences.py" x86_64-pc-windows-msvc "$tree/THIRD_PARTY_LICENSES.txt"
[ ! -f "$ROOT/THIRD_PARTY_NOTICES.md" ] || cp "$ROOT/THIRD_PARTY_NOTICES.md" "$tree/"
normalise "$tree"

python3 - "$tree" "$DIST/$name.zip" "$SOURCE_DATE_EPOCH" <<'PY'
import pathlib, sys, time, zipfile
tree, out, when = pathlib.Path(sys.argv[1]), sys.argv[2], time.gmtime(int(sys.argv[3]))[:6]
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    for f in sorted(tree.iterdir()):
        entry = zipfile.ZipInfo(f"{tree.name}/{f.name}", when)
        entry.compress_type, entry.external_attr = zipfile.ZIP_DEFLATED, 0o644 << 16
        z.writestr(entry, f.read_bytes())
PY

bash "$ROOT/packaging/icons.sh" "$work/icons"
cp "$work/icons/bloodshed.ico" "$tree/"
normalise "$tree"
makensis -V2 -NOCD "-DVERSION=$VERSION" "-DAPP_ID=$APP_ID" "-DHOMEPAGE=$HOMEPAGE" "-DFILES=$tree" \
  "-DOUT=$DIST/$name-setup.exe" "$ROOT/packaging/windows/bloodshed.nsi"
ls -l "$DIST"
