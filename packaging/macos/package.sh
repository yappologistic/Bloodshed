#!/usr/bin/env bash
# Makes Bloodshed.app from the built binary, then a .dmg and a .zip of it. Runs on a Mac with Apple
# silicon. The signature is ad hoc: it lets the app run, and says nothing about who made it.
source "$(dirname "$0")/../lib.sh"
need codesign hdiutil ditto
here=$ROOT/packaging/macos
binary=${BINARY:-$ROOT/target/release/bloodshed}
[ "$(lipo -archs "$binary")" = arm64 ] || die "the binary is not for Apple silicon"
name=bloodshed-$VERSION-macos-arm64
work=$(mktemp -d); trap 'rm -rf "${work:?}"' EXIT
mkdir -p "$DIST"
folder=$work/Bloodshed app=$work/Bloodshed/Bloodshed.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
sed "s/@VERSION@/$VERSION/g" "$here/Info.plist" >"$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
printf 'APPL????' >"$app/Contents/PkgInfo"
install -m755 "$binary" "$app/Contents/MacOS/bloodshed"
bash "$ROOT/packaging/icons.sh" "$work/icons"
cp "$work/icons/bloodshed.icns" "$app/Contents/Resources/bloodshed.icns"
cp "$ROOT/LICENSE" "$app/Contents/Resources/LICENSE.txt"
python3 "$ROOT/packaging/licences.py" aarch64-apple-darwin "$app/Contents/Resources/THIRD_PARTY_LICENSES.txt"
[ ! -f "$ROOT/THIRD_PARTY_NOTICES.md" ] || cp "$ROOT/THIRD_PARTY_NOTICES.md" "$app/Contents/Resources/"

# Libraries outside the system would be missing on another Mac.
foreign=$(otool -L "$app/Contents/MacOS/bloodshed" | tail -n +2 | awk '{ print $1 }' | grep -vE '^(/System/Library|/usr/lib)/' || true)
[ -z "$foreign" ] || die "the binary needs $foreign"
floor=$(vtool -show-build "$app/Contents/MacOS/bloodshed" | awk '/minos/ { print $2; exit }')
[ "$(printf '%s\n' "$floor" 15.0 | sort -V | tail -1)" = 15.0 ] || die "the binary needs macOS $floor, not 15.0"

find "$app" -exec touch -h -t "$(date -u -r "$SOURCE_DATE_EPOCH" +%Y%m%d%H%M.%S)" {} +
codesign --force --sign - --identifier "$APP_ID" --timestamp=none "$app"
codesign --verify --strict --verbose=2 "$app"

ditto -c -k --keepParent "$app" "$DIST/$name.zip"
ln -s /Applications "$folder/Applications"
# hdiutil sometimes finds its own scratch volume busy on shared machines.
for try in 1 2 3 4; do
  hdiutil create -quiet -volname Bloodshed -srcfolder "$folder" -fs HFS+ -format UDZO -imagekey zlib-level=9 -ov "$DIST/$name.dmg" && break
  [ "$try" -lt 4 ] || die "hdiutil failed"
  sleep $((try * 3))
done
hdiutil verify -quiet "$DIST/$name.dmg"
ls -l "$DIST"
