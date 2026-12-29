//! The app hides the graphics drivers from itself, and its start leaves other marks in the
//! environment. Nothing it starts may see them.
#![cfg(target_os = "linux")]

mod common;
use bloodshed_platform::{DRIVER_VARIABLES, NO_DRIVER, System, current};
use common::*;
use std::os::unix::fs::PermissionsExt;

#[test]
fn started_programs_find_the_graphics_drivers() {
    let home = tempfile::tempdir().unwrap();
    let at = |name: &str| home.path().join(name);
    environment(home.path(), &[("PATH", &format!("{}:/usr/bin:/bin", at("bin").display())), ("TERMINAL", "xterm")]);
    // No bus, so that nothing here reaches the machine.
    let nowhere = format!("unix:path={}", at("no-bus").display());
    for (name, value) in [("DBUS_SESSION_BUS_ADDRESS", nowhere.as_str()), ("DBUS_SYSTEM_BUS_ADDRESS", &nowhere)] {
        // SAFETY: this file holds one test, and no other thread runs yet.
        unsafe { std::env::set_var(name, value) };
    }
    // Each stand-in writes down what it was given. The terminal also runs what it was asked to.
    let program = |name: &str, then: &str| {
        let note = format!("env > '{0}/{name}.tmp'; mv '{0}/{name}.tmp' '{0}/{name}'", home.path().display());
        std::fs::write(at("bin").join(name), format!("#!/bin/sh\n{note}\n{then}\n")).unwrap();
        std::fs::set_permissions(at("bin").join(name), PermissionsExt::from_mode(0o755)).unwrap();
    };
    std::fs::create_dir_all(at("bin")).unwrap();
    std::fs::create_dir_all(at(".local/share/applications")).unwrap();
    for name in ["app", "tool", "xdg-open", "wpctl"] {
        program(name, "");
    }
    program("xterm", "shift\nexec \"$@\"");
    for (name, more) in [("app", ""), ("tool", "Terminal=true\n")] {
        let entry = format!("[Desktop Entry]\nType=Application\nName={name}\nExec={name}\n{more}");
        std::fs::write(at(".local/share/applications").join(format!("{name}.desktop")), entry).unwrap();
    }

    // The value each program saw for the two variables, once all of them ran.
    let seen = || {
        let os = current();
        os.launch_app("app.desktop").unwrap();
        os.launch_app("tool.desktop").unwrap();
        os.open_url("https://example.org").unwrap();
        os.system(System::VolumeUp).unwrap();
        ["app", "xterm", "tool", "xdg-open", "wpctl"].map(|name| {
            let text = wait(name, || std::fs::read_to_string(at(name)).ok());
            std::fs::remove_file(at(name)).unwrap();
            assert!(text.lines().any(|l| l.starts_with("HOME=")), "{name} kept the rest");
            assert!(!text.contains("spent"), "{name} got what was meant for our own start: {text}");
            let value = |v: &str| text.lines().find_map(|l| Some(l.strip_prefix(v)?.strip_prefix('=')?.to_owned()));
            (name, DRIVER_VARIABLES.map(value))
        })
    };

    // SAFETY: every program of the last round is done, and none of our threads reads these.
    let set = |values: [&str; 2]| unsafe {
        for (name, value) in DRIVER_VARIABLES.iter().zip(values) {
            std::env::set_var(name, value);
        }
    };
    set([NO_DRIVER; 2]);
    for name in ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID", "APPDIR", "APPIMAGE", "ARGV0", "OWD"] {
        // SAFETY: as above.
        unsafe { std::env::set_var(name, "spent") };
    }
    for (name, values) in seen() {
        assert_eq!(values, [None, None], "{name}");
    }
    assert_eq!(std::env::var(DRIVER_VARIABLES[0]).unwrap(), NO_DRIVER, "our own later windows still need it");

    set(["/the/users/own.json", NO_DRIVER]);
    for (name, values) in seen() {
        assert_eq!(values, [Some("/the/users/own.json".into()), None], "{name}");
    }
}
