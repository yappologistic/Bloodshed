//! On GNOME with Wayland our own window goes through X11, and nothing else does.
#![cfg(target_os = "linux")]

mod common;
use bloodshed_platform::{Failure, choose_window, clean, current, hears_hotkeys, hotkey};
use common::*;
use std::process::Command;

const WAYLAND: &str = "wayland-of-a-test";

/// What this process has, and what a program that it starts gets.
fn seen() -> (Option<String>, String) {
    let child = clean(Command::new("sh").args(["-c", "echo \"$WAYLAND_DISPLAY\"; env | grep -c ^BLOODSHED_"])).output();
    (std::env::var("WAYLAND_DISPLAY").ok(), String::from_utf8(child.unwrap().stdout).unwrap())
}

#[test]
fn only_our_window_goes_through_x11() {
    if missing(&["Xvfb", "dbus-daemon"]) {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let display = format!(":{}", 2000 + std::process::id() % 50_000);
    let _server = run("Xvfb", &[&display, "-screen", "0", "800x600x24", "-nolisten", "tcp"]);
    wait("the X server", || x11rb::connect(Some(&display)).ok());
    let choose = |desktop: &str, display: &str, backend: &str| {
        let set = [("XDG_CURRENT_DESKTOP", desktop), ("DISPLAY", display), ("BLOODSHED_BACKEND", backend)];
        environment(home.path(), &[&set[..], &[("WAYLAND_DISPLAY", WAYLAND)]].concat());
        // SAFETY: this file holds one test, and nothing it started runs on a thread of ours.
        unsafe { choose_window() };
    };
    // Children see what the user has: no variable of ours, except the one the user set.
    let users = |count: u8| format!("{WAYLAND}\n{count}\n");
    let native = Some(WAYLAND.to_owned());

    for (what, desktop, display, backend) in [
        ("KDE stays native", "KDE", &*display, ""),
        ("no X server", "GNOME", "", ""),
        ("a dead X server", "GNOME", ":59000", ""),
        ("the way out", "GNOME", &*display, "wayland"),
    ] {
        choose(desktop, display, backend);
        assert_eq!(seen(), (native.clone(), users(1)), "{what}");
        assert_eq!(hears_hotkeys(), Ok(()), "{what}: the toolkit asks the right one by itself");
    }

    choose("ubuntu:GNOME", &display, "");
    assert_eq!(seen(), (None, users(1)), "ours is an X11 window");
    // Started again, by an update for example, it stays that way.
    // SAFETY: see above.
    unsafe { choose_window() };
    assert_eq!(seen(), (None, users(1)));

    // The X server would take the hotkey and the keys, and no other window would notice.
    let (_bus, address) = bus(home.path());
    // SAFETY: see above.
    unsafe {
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", &address);
        std::env::set_var("XDG_SESSION_TYPE", "wayland");
    }
    let sentence = |answer: Result<(), Failure>| match answer {
        Err(Failure::Unsupported(why)) => why,
        other => panic!("{other:?}"),
    };
    assert_eq!(sentence(hears_hotkeys()), "this desktop does not let apps set global hotkeys");
    sentence(hotkey("ctrl+space", || ()).map(drop));
    let why = sentence(current().paste(0));
    assert!(why.contains("portal"), "{why}");
    let why = sentence(current().windows().map(drop));
    assert!(why.contains("GNOME"), "{why}");
}
