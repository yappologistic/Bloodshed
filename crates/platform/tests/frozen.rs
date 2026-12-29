//! Every service we talk to may be running and yet never answer. No call may wait for it for good.
#![cfg(target_os = "linux")]

use bloodshed_platform::{Failure, Platform, System, current};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::mpsc::channel;
use std::time::Duration;

type Marks = &'static [(&'static str, &'static str)];
type Call = (&'static str, fn(&dyn Platform) -> Result<(), Failure>);

/// Takes connections and says nothing. With `full`, its queue has no place left either, so even
/// connecting has to wait.
fn frozen(path: &Path, full: bool) -> (UnixListener, Vec<UnixStream>) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path).unwrap();
    if !full {
        return (listener, vec![]);
    }
    rustix::net::listen(&listener, 0).unwrap();
    (listener, vec![UnixStream::connect(path).unwrap()])
}

#[test]
fn no_call_waits_for_good_on_a_service_that_hangs() {
    let windows: Call = ("windows", |os| os.windows().map(drop));
    let displays: Call = ("displays", |os| os.displays().map(drop));
    let capture: Call = ("capture", |os| os.capture(None).map(drop));
    let volume: Call = ("volume", |os| os.system(System::VolumeUp));
    let awake: Call = ("awake", |os| os.keep_awake(true));
    let undrawn: Call = ("undrawn", |_| bloodshed_platform::show_nothing_undrawn());
    let desktops: [(&str, Marks, &[Call]); 5] = [
        ("x11", &[("DISPLAY", "")], &[windows, displays, capture, volume, undrawn]),
        ("wayland", &[("WAYLAND_DISPLAY", "wayland-9")], &[windows, displays, capture]),
        ("sway", &[("WAYLAND_DISPLAY", "wayland-9"), ("SWAYSOCK", "sway.sock")], &[windows, displays]),
        ("Hyprland", &[("WAYLAND_DISPLAY", "wayland-9"), ("HYPRLAND_INSTANCE_SIGNATURE", "one")], &[windows, displays]),
        ("KDE", &[("WAYLAND_DISPLAY", "wayland-9"), ("XDG_CURRENT_DESKTOP", "KDE")], &[windows, displays, awake]),
    ];
    let (tell, told) = channel();
    let mut waiting: Vec<String> = vec![];
    let mut peers = vec![];
    for full in [false, true] {
        let home = tempfile::tempdir().unwrap();
        let at = |name: &str| home.path().join(name);
        std::fs::create_dir_all(at("bin")).unwrap();
        std::fs::write(at("bin/wpctl"), "#!/bin/sh\nsleep 1000\n").unwrap();
        std::fs::set_permissions(at("bin/wpctl"), PermissionsExt::from_mode(0o755)).unwrap();
        // A display number of our own: X11 looks for its socket in one fixed place.
        let display = 20_000 + std::process::id() % 15_000 * 2 + u32::from(full);
        let x11 = format!("/tmp/.X11-unix/X{display}");
        let sockets =
            [Path::new(&x11).into(), at("wayland-9"), at("sway.sock"), at("bus"), at("hypr/one/.socket.sock")]
                .map(|path| frozen(&path, full));
        for (desktop, marks, calls) in desktops {
            for name in ["DISPLAY", "WAYLAND_DISPLAY", "SWAYSOCK", "HYPRLAND_INSTANCE_SIGNATURE", "XDG_CURRENT_DESKTOP"]
            {
                // SAFETY: no call of this process reads the environment while it changes.
                unsafe { std::env::remove_var(name) };
            }
            for (name, value) in marks {
                let value = match *name {
                    "DISPLAY" => format!(":{display}").into(),
                    "SWAYSOCK" => at(value).into_os_string(),
                    _ => value.into(),
                };
                // SAFETY: as above.
                unsafe { std::env::set_var(name, value) };
            }
            // SAFETY: as above.
            unsafe {
                std::env::set_var("HOME", home.path());
                std::env::set_var("XDG_RUNTIME_DIR", home.path());
                std::env::set_var("DBUS_SESSION_BUS_ADDRESS", format!("unix:path={}", at("bus").display()));
                std::env::set_var("PATH", format!("{}:/usr/bin:/bin", at("bin").display()));
            }
            for &(call, make) in calls {
                let (tell, os) = (tell.clone(), current());
                let name = format!("{desktop}, {call}, queue {}", if full { "full" } else { "open" });
                waiting.push(name.clone());
                std::thread::spawn(move || tell.send((name, make(&*os))));
            }
            // Each has read its environment by the time it waits.
            std::thread::sleep(Duration::from_millis(300));
        }
        peers.push((home, x11, sockets));
    }
    while let Ok((name, result)) = told.recv_timeout(Duration::from_secs(if waiting.is_empty() { 0 } else { 30 })) {
        println!("{name}: {result:?}");
        assert!(result.is_err(), "{name} cannot have worked");
        waiting.retain(|other| *other != name);
    }
    for (_, x11, _) in &peers {
        _ = std::fs::remove_file(x11);
    }
    assert!(waiting.is_empty(), "these still wait: {waiting:#?}");
}
