//! Asks GNOME Shell, on virtual monitors, for its displays. Its windows need an extension that this
//! test does not install, so the advice to install it is what is checked.
#![cfg(target_os = "linux")]

mod common;
use bloodshed_engine::Rect;
use bloodshed_platform::{Failure, current};
use common::*;

#[test]
fn gnome_monitors_and_advice() {
    if missing(&["gnome-shell", "dbus-daemon"]) {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    environment(home.path(), &[("XDG_CURRENT_DESKTOP", "GNOME"), ("XDG_SESSION_TYPE", "wayland")]);
    let (_bus, address) = bus(home.path());
    // SAFETY: this file holds one test, and nothing it started runs on a thread of ours.
    unsafe {
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", &address);
        std::env::set_var("DBUS_SYSTEM_BUS_ADDRESS", &address);
        std::env::set_var("WAYLAND_DISPLAY", "wayland-gnome");
    }
    let _shell = run(
        "gnome-shell",
        &[
            "--headless",
            "--no-x11",
            "--virtual-monitor",
            "1280x800",
            "--virtual-monitor",
            "1024x768",
            "--wayland-display",
            "wayland-gnome",
        ],
    );
    wait("GNOME Shell", || home.path().join("wayland-gnome").exists().then_some(()));

    let os = current();
    let displays = wait("two monitors", || os.displays().ok().filter(|d| d.len() == 2));
    assert_eq!(
        (displays[0].frame, displays[0].scale, displays[0].primary),
        (Rect { x: 0, y: 0, w: 1280, h: 800 }, 1.0, true)
    );
    assert_eq!(displays[1].frame, Rect { x: 1280, y: 0, w: 1024, h: 768 });
    let windows = wait("the shell's answer", || match os.windows() {
        Err(Failure::Failed(_)) => None,
        other => Some(other),
    });
    assert!(matches!(&windows, Err(Failure::Unsupported(why)) if why.contains("Window Calls")), "{windows:?}");
}
