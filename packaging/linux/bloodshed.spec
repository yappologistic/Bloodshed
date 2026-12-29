Name: bloodshed
Version: %{app_version}
Release: 1
Summary: A launcher and desktop toolkit
License: GPL-3.0-only
URL: %{homepage}
# Opened at run time, so rpm cannot find them in the binary.
Requires: libxcb.so.1()(64bit)
Requires: libxkbcommon.so.0()(64bit)
Requires: libxkbcommon-x11.so.0()(64bit)
Requires: libwayland-client.so.0()(64bit)
Requires: libvulkan.so.1()(64bit)
Requires: libfontconfig.so.1()(64bit)
Requires: hicolor-icon-theme
Recommends: mesa-vulkan-drivers
Recommends: xdg-desktop-portal
# The file windows. The portal does not bring one itself.
Recommends: (xdg-desktop-portal-gtk or xdg-desktop-portal-gnome or xdg-desktop-portal-kde)

%description
Press a key and type. Bloodshed finds apps, files, commands and open windows, and answers sums,
unit conversions, dates and colours as you go. It also keeps clipboard history, snippets, window
snapping, a colour picker, a ruler, bulk rename and other small tools.

There is no account, no server and no telemetry.

%install
cp -a %{tree}/. %{buildroot}/

%files
%license /usr/share/licenses/bloodshed
%config(noreplace) /etc/xdg/autostart/%{app_id}.desktop
/usr/bin/bloodshed
/usr/share/applications/%{app_id}.desktop
/usr/share/icons/hicolor/*/apps/%{app_id}.png
/usr/share/man/man1/bloodshed.1*
/usr/share/metainfo/%{app_id}.metainfo.xml
