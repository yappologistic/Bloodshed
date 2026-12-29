//! Enters our key into GNOME's shortcuts, in a settings store of its own.
#![cfg(target_os = "linux")]

mod common;
use bloodshed_platform::{Failure, gnome_key};
use common::*;
use std::process::Command;

const KEYS: &str = "org.gnome.settings-daemon.plugins.media-keys";
const FOLDER: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings";

fn gsettings(args: &[&str]) -> String {
    let done = Command::new("gsettings").args(args).output().unwrap();
    assert!(done.status.success(), "{args:?}: {}", String::from_utf8_lossy(&done.stderr));
    String::from_utf8(done.stdout).unwrap().trim().to_owned()
}

#[test]
fn our_key_joins_the_others_and_leaves_them_alone() {
    if missing(&["gsettings", "dbus-run-session"]) || !gsettings(&["list-schemas"]).lines().any(|s| s == KEYS) {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    environment(home.path(), &[("XDG_CURRENT_DESKTOP", "sway"), ("WAYLAND_DISPLAY", "none")]);
    // The bus starts the store's writer by itself when it knows the machine's services.
    let bus = home.path().join("bus");
    let address = format!("unix:path={}", bus.display());
    let _bus = run("dbus-daemon", &["--session", "--nofork", "--address", &address]);
    wait("the bus", || bus.exists().then_some(()));
    // SAFETY: this file holds one test, and nothing it started runs on a thread of ours.
    unsafe { std::env::set_var("DBUS_SESSION_BUS_ADDRESS", &address) };

    for refused in [gnome_key::current().map(drop), gnome_key::set("ctrl+space"), gnome_key::unset()] {
        assert!(matches!(refused, Err(Failure::Unsupported(_))), "elsewhere: {refused:?}");
    }
    // SAFETY: see above.
    unsafe { std::env::set_var("XDG_CURRENT_DESKTOP", "ubuntu:GNOME") };

    let theirs = format!("{KEYS}.custom-keybinding:{FOLDER}/custom0/");
    let ours = format!("{KEYS}.custom-keybinding:{FOLDER}/bloodshed/");
    for (key, value) in [("name", "\"The editor's\""), ("command", "'editor'"), ("binding", "'<Primary><Alt>e'")] {
        gsettings(&["set", &theirs, key, value]);
    }
    let before = format!("['{FOLDER}/custom0/']");
    gsettings(&["set", KEYS, "custom-keybindings", &before]);
    let everything = || gsettings(&["list-recursively"]) + &gsettings(&["list-recursively", &theirs]);
    let untouched = everything();
    let list = || gsettings(&["get", KEYS, "custom-keybindings"]);

    assert_eq!(gnome_key::current(), Ok(None));
    for (chord, what) in [
        ("super+space", "switch input source"),
        ("alt+shift+backquote", "switch group backward"),
        ("ctrl+alt+delete", "logout"),
        ("ctrl+alt+e", "The editor's"),
    ] {
        let why = gnome_key::set(chord).unwrap_err().to_string();
        assert!(why.contains(&format!("“{what}”")), "{chord}: {why}");
    }
    assert_eq!(everything(), untouched, "a refusal writes nothing");

    let both = format!("['{FOLDER}/custom0/', '{FOLDER}/bloodshed/']");
    for chord in ["ctrl+space", "ctrl+space", "ctrl+shift+f5"] {
        gnome_key::set(chord).unwrap();
        assert_eq!((gnome_key::current(), list()), (Ok(Some(chord.into())), both.clone()));
    }
    assert!(gnome_key::set("super+space").is_err());
    assert_eq!(gnome_key::current(), Ok(Some("ctrl+shift+f5".into())), "the old key stays");
    // GNOME runs the words as a shell would split them.
    let command = gsettings(&["get", &ours, "command"]);
    let me = std::env::current_exe().unwrap();
    assert_eq!(command, format!("\"'{}' ctl toggle\"", me.display()));

    // The entry of a copy that has moved is not our key, until it is set again.
    gsettings(&["set", &ours, "command", "'/gone/bloodshed ctl toggle'"]);
    assert_eq!(gnome_key::current(), Ok(None));
    gnome_key::set("ctrl+space").unwrap();
    assert_eq!((gnome_key::current(), list()), (Ok(Some("ctrl+space".into())), both));

    // An update puts another file in the place of the running one. The key stays ours, and in order.
    let next = home.path().join("next");
    std::fs::copy(&me, &next).unwrap();
    std::fs::remove_file(&me).unwrap();
    std::fs::copy(&next, &me).unwrap();
    assert_eq!(gnome_key::current(), Ok(Some("ctrl+space".into())), "after an update");
    gnome_key::set("ctrl+space").unwrap();
    assert_eq!(gsettings(&["get", &ours, "command"]), command);

    for _ in 0..2 {
        gnome_key::unset().unwrap();
        assert_eq!((gnome_key::current(), list()), (Ok(None), before.clone()));
        assert_eq!(gsettings(&["get", &ours, "binding"]), "''");
    }
    assert_eq!(everything(), untouched, "nobody else's key has changed");
}
