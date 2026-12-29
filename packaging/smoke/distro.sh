#!/usr/bin/env bash
# distro.sh OUT: runs inside a clean Ubuntu, Debian, Fedora or Arch container. Installs the package
# from dist/ with the system's own tool, so a wrong dependency name fails here, then uses the app,
# removes it, and checks that nothing is left.
source "$(dirname "$0")/../lib.sh"
out=$1
mkdir -p "$out"
base=$DIST/bloodshed-$VERSION-linux-$(arch_of "$(uname -m)")
. /etc/os-release
export DEBIAN_FRONTEND=noninteractive
case "$ID" in
  ubuntu | debian)
    apt-get update -qq
    # Only what the test itself needs. The app's libraries have to come with the package.
    apt-get install -y -qq --no-install-recommends xvfb xdotool openbox imagemagick >/dev/null
    apt-get install -y -qq --no-install-recommends "$base.deb"
    apt-get install -y -qq --no-install-recommends mesa-vulkan-drivers fonts-dejavu-core >/dev/null
    remove() { apt-get purge -y -qq bloodshed; } ;;
  fedora)
    dnf -q -y install --setopt=install_weak_deps=False xorg-x11-server-Xvfb xdotool openbox ImageMagick diffutils gawk
    dnf -q -y install --setopt=install_weak_deps=False "$base.rpm"
    dnf -q -y install --setopt=install_weak_deps=False mesa-vulkan-drivers dejavu-sans-fonts
    remove() { dnf -q -y remove bloodshed; } ;;
  arch | archarm)
    pacman -Syu --noconfirm --needed xorg-server-xvfb xdotool openbox imagemagick >/dev/null
    pacman -U --noconfirm "$base.pkg.tar.zst"
    pacman -S --noconfirm --needed vulkan-swrast ttf-dejavu >/dev/null
    remove() { pacman -Rns --noconfirm bloodshed; } ;;
  *) die "no recipe for $ID" ;;
esac

missing=$(ldd /usr/bin/bloodshed | grep 'not found' || true)
[ -z "$missing" ] || die "missing libraries: $missing"
ldconfig -p >"$out/libraries.txt"
for lib in libxcb.so.1 libxkbcommon.so.0 libxkbcommon-x11.so.0 libwayland-client.so.0 libvulkan.so.1 libfontconfig.so.1; do
  grep -q "$lib" "$out/libraries.txt" || die "$lib did not come with the package"
done
grep -q '^Hidden=true' "/etc/xdg/autostart/$APP_ID.desktop" || die "autostart must be off"
[ -f "/usr/share/icons/hicolor/256x256/apps/$APP_ID.png" ] || die "the icon is missing"
bash "$ROOT/packaging/smoke/linux.sh" /usr/bin/bloodshed "$out"

say "remove"
remove >/dev/null
left=$(find /usr /etc -iname '*bloodshed*' || true)
[ -z "$left" ] || die "left behind: $left"
say "$PRETTY_NAME passed"
[ -z "${OWNER:-}" ] || chown -R "$OWNER" "$out"
