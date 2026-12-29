#!/usr/bin/env bash
# package.sh [deb rpm arch appimage tar]: turns the built binary into packages in dist/.
# Nothing is compiled here, so all of them hold the same bytes.
source "$(dirname "$0")/../lib.sh"
here=$ROOT/packaging/linux
cpu=$(arch_of "${ARCH:-$(uname -m)}")
export ARCH=$cpu
binary=${BINARY:-$ROOT/target/package/linux-$cpu/bloodshed}
name=bloodshed-$VERSION-linux-$cpu
work=$(mktemp -d); trap 'rm -rf "${work:?}"' EXIT
mkdir -p "$DIST"
root=$work/root
bash "$here/stage.sh" "$binary" "$root"

# What the app opens with dlopen, so no tool can find it by reading the binary: libxcb, libxkbcommon
# with its X11 half, libwayland-client, fontconfig and the Vulkan loader. A Vulkan driver is recommended, not
# required, because NVIDIA's comes from elsewhere and software rendering still works.

make_deb() {
  need dpkg-deb
  local tree=$work/deb doc=$work/deb/usr/share/doc/bloodshed text
  cp -a "$root" "$tree"
  # Debian keeps licences beside the changelog.
  install -d "$doc" "$tree/DEBIAN"
  {
    printf 'Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/\nUpstream-Name: Bloodshed\nSource: %s\n\n' "$HOMEPAGE"
    printf 'Files: *\nCopyright: 2026 yappologistic\nLicense: GPL-3\n On Debian systems the full text is in /usr/share/common-licenses/GPL-3.\n .\n'
    printf ' The libraries inside the binary, and their terms, are in\n THIRD_PARTY_LICENSES.txt.gz in this folder.\n'
  } >"$doc/copyright"
  for text in THIRD_PARTY_LICENSES.txt THIRD_PARTY_NOTICES.md; do
    [ ! -f "$tree/usr/share/licenses/bloodshed/$text" ] ||
      gzip -9n <"$tree/usr/share/licenses/bloodshed/$text" >"$doc/$text.gz"
  done
  rm -r "${tree:?}/usr/share/licenses"
  printf 'bloodshed (%s) unstable; urgency=medium\n\n  * See %s/releases\n\n -- yappologistic <noreply@github.com>  %s\n' \
    "$VERSION" "$HOMEPAGE" "$(LC_ALL=C date -Rud "@$SOURCE_DATE_EPOCH")" | gzip -9n >"$doc/changelog.gz"
  echo "/etc/xdg/autostart/$APP_ID.desktop" >"$tree/DEBIAN/conffiles"
  cat >"$tree/DEBIAN/control" <<CONTROL
Package: bloodshed
Version: $VERSION
Architecture: $(deb_arch "$cpu")
Maintainer: yappologistic <noreply@github.com>
Installed-Size: $(du -sk --apparent-size --exclude=DEBIAN "$tree" | cut -f1)
Section: utils
Priority: optional
Homepage: $HOMEPAGE
Depends: libc6 (>= 2.34), libgcc-s1, libxcb1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libvulkan1, libfontconfig1
Recommends: mesa-vulkan-drivers | vulkan-icd, xdg-desktop-portal, xdg-desktop-portal-gtk | xdg-desktop-portal-backend, fonts-noto-core | fonts-dejavu-core
Suggests: fonts-noto-color-emoji, fonts-noto-cjk
Description: launcher and desktop toolkit
 Press a key and type. Bloodshed finds apps, files, commands and open windows,
 and answers sums, unit conversions, dates and colours as you go. It also keeps
 clipboard history, snippets, window snapping, a colour picker, a ruler, bulk
 rename and other small tools.
 .
 There is no account, no server and no telemetry.
CONTROL
  (cd "$tree" && find usr etc -type f -print0 | sort -z | xargs -0 md5sum) >"$tree/DEBIAN/md5sums"
  normalise "$tree"
  dpkg-deb --root-owner-group -Zxz --build "$tree" "$DIST/$name.deb"
}

make_rpm() {
  need rpmbuild
  local top=$work/rpm
  mkdir -p "$top"
  # The binary is stripped already, so rpm must not touch it: every package holds the same bytes.
  rpmbuild -bb --quiet --target "$(gnu_arch "$cpu")-linux" --define "_topdir $top" --define "app_version $VERSION" \
    --define "tree $root" --define "app_id $APP_ID" --define "homepage $HOMEPAGE" --define "_build_id_links none" \
    --define "_binary_payload w19.zstdio" --define "use_source_date_epoch_as_buildtime 1" \
    --define "clamp_mtime_to_source_date_epoch 1" --define "_buildhost localhost" \
    --define "__strip /bin/true" --define "debug_package %{nil}" "$here/bloodshed.spec"
  cp "$top"/RPMS/*/*.rpm "$DIST/$name.rpm"
}

make_arch() {
  need bsdtar zstd
  local tree=$work/arch
  cp -a "$root" "$tree"
  # makepkg would write the same fields, but needs an Arch system.
  (
    # shellcheck disable=SC1091
    source "$here/PKGBUILD"
    # shellcheck disable=SC2154
    {
      printf 'pkgname = bloodshed\npkgbase = bloodshed\nxdata = pkgtype=pkg\n'
      printf 'pkgver = %s-%s\npkgdesc = %s\nurl = %s\n' "$VERSION" "$pkgrel" "$SUMMARY" "$HOMEPAGE"
      printf 'builddate = %s\npackager = yappologistic <noreply@github.com>\n' "$SOURCE_DATE_EPOCH"
      printf 'size = %s\n' "$(find "$tree" -type f -printf '%s\n' | awk '{ s += $1 } END { print s }')"
      printf 'arch = %s\nlicense = GPL-3.0-only\n' "$(gnu_arch "$cpu")"
      printf 'backup = %s\n' "${backup[@]}"
      printf 'depend = %s\n' "${depends[@]}"
      printf 'optdepend = %s\n' "${optdepends[@]}"
    } >"$tree/.PKGINFO"
  )
  normalise "$tree"
  (
    cd "$tree"
    export LC_ALL=C.UTF-8
    bsdtar -cf - --format=mtree --options='!all,use-set,type,uid,gid,mode,time,size,sha256,link' \
      --uid 0 --gid 0 --uname root --gname root .PKGINFO etc usr | gzip -9n >.MTREE
    touch -d "@$SOURCE_DATE_EPOCH" .MTREE
    bsdtar -cf - --uid 0 --gid 0 --uname root --gname root .MTREE .PKGINFO etc usr |
      zstd -q -19 -T1 -f -o "$DIST/$name.pkg.tar.zst"
  )
}

make_tar() {
  local tree=$work/tar/$name
  mkdir -p "$tree/share"
  cp -a "$root/usr/share/licenses/bloodshed/." "$tree/"
  cp -a "$root/usr/bin" "$tree/bin"
  cp -a "$root"/usr/share/{applications,icons,man,metainfo} "$tree/share/"
  install -m755 "$here/install.sh" "$tree/install.sh"
  normalise "$tree"
  tar -C "$work/tar" --sort=name --owner=0 --group=0 --numeric-owner --format=gnu -cf - "$name" |
    gzip -9n >"$DIST/$name.tar.gz"
}

make_appimage() {
  need mksquashfs
  local dir=$work/AppDir runtime=$work/runtime
  mkdir -p "$dir"
  cp -a "$root/usr" "$dir/usr"
  cp "$here/$APP_ID.desktop" "$dir/$APP_ID.desktop"
  cp "$root/usr/share/icons/hicolor/256x256/apps/$APP_ID.png" "$dir/$APP_ID.png"
  ln -s "$APP_ID.png" "$dir/.DirIcon"
  install -m755 "$here/AppRun" "$dir/AppRun"
  normalise "$dir"
  bash "$here/appimage-runtime.sh" "$cpu" "$runtime"
  # The image's own date comes from SOURCE_DATE_EPOCH, which mksquashfs reads itself.
  mksquashfs "$dir" "$work/app.squashfs" -root-owned -noappend -no-progress -quiet -comp zstd \
    -Xcompression-level 19 -b 131072
  cat "$runtime" "$work/app.squashfs" >"$DIST/$name.AppImage"
  chmod 755 "$DIST/$name.AppImage"
}

[ $# -gt 0 ] || set -- deb rpm arch appimage tar
for kind in "$@"; do say "$kind"; "make_$kind"; done
ls -l "$DIST"
