#!/usr/bin/env bash
# stage.sh BINARY ROOT: lays out /usr and /etc the way every Linux package ships them.
source "$(dirname "$0")/../lib.sh"
binary=$1 root=$2 here=$ROOT/packaging/linux
arch=$(arch_of "${ARCH:-$(uname -m)}")
[ -x "$binary" ] || die "$binary is missing"
[ ! -e "$root" ] || die "$root already exists"
icons=$root/.icons

install -Dm755 "$binary" "$root/usr/bin/bloodshed"
install -Dm644 "$here/$APP_ID.desktop" "$root/usr/share/applications/$APP_ID.desktop"
install -Dm644 "$here/$APP_ID.metainfo.xml" "$root/usr/share/metainfo/$APP_ID.metainfo.xml"
install -Dm644 "$here/autostart.desktop" "$root/etc/xdg/autostart/$APP_ID.desktop"
install -d "$root/usr/share/man/man1"
gzip -9n <"$here/bloodshed.1" >"$root/usr/share/man/man1/bloodshed.1.gz"
bash "$ROOT/packaging/icons.sh" "$icons"
for size in 16 24 32 48 64 128 256 512; do
  install -Dm644 "$icons/$size.png" "$root/usr/share/icons/hicolor/${size}x$size/apps/$APP_ID.png"
done
rm -r "${root:?}/.icons"
install -Dm644 "$ROOT/LICENSE" "$root/usr/share/licenses/bloodshed/LICENSE"
python3 "$ROOT/packaging/licences.py" "$(gnu_arch "$arch")-unknown-linux-gnu" \
  "$root/usr/share/licenses/bloodshed/THIRD_PARTY_LICENSES.txt"
if [ -f "$ROOT/THIRD_PARTY_NOTICES.md" ]; then
  install -Dm644 "$ROOT/THIRD_PARTY_NOTICES.md" "$root/usr/share/licenses/bloodshed/THIRD_PARTY_NOTICES.md"
fi
chmod -R u=rwX,go=rX "$root"
normalise "$root"
