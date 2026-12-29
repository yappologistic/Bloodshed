//! Drives KWin on virtual outputs, through the scripts it runs for us.
#![cfg(target_os = "linux")]

mod common;
use bloodshed_engine::Rect;
use bloodshed_platform::{current, flag};
use common::*;
use std::process::{Command, Stdio};

#[test]
fn kwin_windows_and_screens() {
    if missing(&["kwin_wayland", "foot", "dbus-daemon"]) {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    environment(home.path(), &[("XDG_CURRENT_DESKTOP", "KDE"), ("KWIN_COMPOSE", "Q")]);
    let (_bus, address) = bus(home.path());
    // SAFETY: this file holds one test, and nothing it started runs on a thread of ours.
    unsafe {
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", &address);
    }
    // It carries a file capability that containers refuse to grant. A copy does not.
    let binary = home.path().join("kwin_wayland");
    std::fs::copy("/usr/bin/kwin_wayland", &binary).unwrap();
    let mut kwin = Command::new(binary);
    kwin.args([
        "--virtual",
        "--width",
        "1280",
        "--height",
        "800",
        "--output-count",
        "2",
        "--no-lockscreen",
        "--no-global-shortcuts",
        "--socket",
        "wayland-kwin",
    ]);
    if std::env::var_os("KWIN_LOG").is_none() {
        kwin.stderr(Stdio::null());
    }
    let _kwin = Running(kwin.stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap());
    // SAFETY: as above.
    unsafe {
        std::env::set_var("WAYLAND_DISPLAY", "wayland-kwin");
    }
    wait("KWin", || home.path().join("wayland-kwin").exists().then_some(()));
    let os = current();
    let displays = wait("two outputs", || os.displays().ok().filter(|d| d.len() == 2));
    assert_eq!(
        (displays[0].frame, displays[0].work_area, displays[0].primary),
        (Rect { x: 0, y: 0, w: 1280, h: 800 }, Rect { x: 0, y: 0, w: 1280, h: 800 }, true)
    );
    assert_eq!(displays[1].frame, Rect { x: 1280, y: 0, w: 1280, h: 800 });

    let find = |title: &str| os.windows().unwrap().into_iter().find(|w| w.title == title);
    let _one = run("foot", &["-T", "One \"quoted\" ✓", "sleep", "60"]);
    let one = wait("the first window", || find("One \"quoted\" ✓"));
    let _two = run("foot", &["-T", "Two", "sleep", "60"]);
    let two = wait("the second window", || find("Two"));
    assert_eq!(two.subtitle, "Foot", "the name comes from the installed app");
    os.focus_window(&one.key).unwrap();
    wait("focus", || os.active_window().unwrap().filter(|w| w.key == one.key));
    let front = os.windows().unwrap().remove(0);
    assert_eq!((front.key.as_str(), front.flags & flag::ACTIVE), (one.key.as_str(), flag::ACTIVE));

    let to = Rect { x: 1300, y: 50, w: 700, h: 500 };
    os.move_window(&one.key, to).unwrap();
    wait("the move", || (os.window_frame(&one.key) == Ok(to)).then_some(()));
    os.set_always_on_top(&one.key, true).unwrap();
    assert!(find(&one.title).unwrap().flags & flag::ON_TOP != 0);
    os.set_always_on_top(&one.key, false).unwrap();
    assert!(find(&one.title).unwrap().flags & flag::ON_TOP == 0);
    os.pointer().unwrap();
    assert_eq!(os.focus_window("kwin:{gone}").unwrap_err().to_string(), "That window has been closed.");
    assert!(
        !std::fs::read_dir(home.path()).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".js")),
        "scripts are cleaned up"
    );
}
