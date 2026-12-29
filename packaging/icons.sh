#!/usr/bin/env bash
# icons.sh OUT: every icon size and container, from the one master picture.
# The master is packaging/icon/bloodshed.png, 1024 x 1024 with alpha. A size that was drawn by hand
# (packaging/icon/bloodshed-32.png and so on) wins over a scaled one.
# icons.sh --windows: renews packaging/icon/bloodshed.ico, which the Windows build puts in the
# program. Run it after changing a picture; packaging/lint.sh notices when it was forgotten.
source "$(dirname "$0")/lib.sh"
if [ "${1:-}" = --windows ]; then
  out=$(mktemp -d)
  PLACEHOLDER_ICON='' bash "$0" "$out"
  cp "$out/bloodshed.ico" "$ROOT/packaging/icon/"
  cd "$ROOT/packaging/icon" && sha256sum bloodshed*.png bloodshed.ico >SHA256SUMS
  exit
fi
out=${1:?where to}
master=$ROOT/packaging/icon/bloodshed.png
magick=$(command -v magick || command -v convert) || die "ImageMagick is needed"
mkdir -p "$out"
# For trying the packages before the icon is drawn. A release never sets it, and refuses it.
if [ "${PLACEHOLDER_ICON:-}" = 1 ]; then
  [ "${RELEASE:-}" != 1 ] || die "a release cannot use the placeholder icon"
  master=$out/placeholder.png
  "$magick" -size 1024x1024 xc:none -fill '#7A0A18' -draw 'circle 512,512 512,64' "$master"
fi
[ -f "$master" ] || die "$master is missing"
identify=$(command -v identify || echo "$magick identify")
[ "$($identify -format '%wx%h' "$master")" = 1024x1024 ] || die "the master icon must be 1024x1024"

for size in 16 20 24 32 40 48 64 128 256 512 1024; do
  drawn=$ROOT/packaging/icon/bloodshed-$size.png
  if [ -f "$drawn" ] && [ "${PLACEHOLDER_ICON:-}" != 1 ]; then cp "$drawn" "$out/$size.png"; continue; fi
  # Between the small drawn sizes, the drawn 48 is a better start than the detailed master.
  from=$master
  if [ "$size" -lt 48 ] && [ -f "$ROOT/packaging/icon/bloodshed-48.png" ] && [ "${PLACEHOLDER_ICON:-}" != 1 ]; then
    from=$ROOT/packaging/icon/bloodshed-48.png
  fi
  "$magick" "$from" -filter Lanczos -resize "${size}x$size" -strip -define png:exclude-chunks=date,time \
    -define png:color-type=6 "$out/$size.png"
done

# Windows: bitmaps up to 128 (the window icon loads those without a decoder), a PNG at 256.
"$magick" "$out"/{16,20,24,32,40,48,64,128,256}.png "$out/bloodshed.ico"

# macOS: the format is a list of tagged PNGs, simple enough to write directly.
python3 - "$out" <<'PY'
import pathlib, struct, sys
out = pathlib.Path(sys.argv[1])
kinds = [("icp4", 16), ("ic11", 32), ("icp5", 32), ("ic12", 64), ("ic07", 128), ("ic13", 256), ("ic08", 256), ("ic14", 512), ("ic09", 512), ("ic10", 1024)]
body = b""
for kind, size in kinds:
    png = (out / f"{size}.png").read_bytes()
    body += kind.encode() + struct.pack(">I", len(png) + 8) + png
(out / "bloodshed.icns").write_bytes(b"icns" + struct.pack(">I", len(body) + 8) + body)
PY
