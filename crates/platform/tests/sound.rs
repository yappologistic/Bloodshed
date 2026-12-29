//! Volume and mute against a real PulseAudio with an output that leads nowhere.
#![cfg(target_os = "linux")]

mod common;
use bloodshed_platform::{System, current};
use common::*;

fn ask(what: &str) -> String {
    let out = std::process::Command::new("pactl").args([what, "@DEFAULT_SINK@"]).env("LC_ALL", "C").output().unwrap();
    String::from_utf8(out.stdout).unwrap()
}
fn level() -> u32 {
    ask("get-sink-volume").split_whitespace().find_map(|w| w.strip_suffix('%')?.parse().ok()).unwrap()
}

#[test]
fn the_volume_keys_work() {
    if missing(&["pulseaudio", "pactl"]) {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let socket = home.path().join("pulse.sock");
    let server = format!("unix:{}", socket.display());
    environment(home.path(), &[("PULSE_SERVER", &server)]);
    let listen = format!("--load=module-native-protocol-unix socket={} auth-anonymous=1", socket.display());
    let _daemon = run(
        "pulseaudio",
        &["-n", "--daemonize=no", "--exit-idle-time=-1", "--use-pid-file=no", "--load=module-null-sink", &listen],
    );
    wait("the sound server", || ask("get-sink-volume").contains('%').then_some(()));

    let platform = current();
    std::process::Command::new("pactl").args(["set-sink-volume", "@DEFAULT_SINK@", "50%"]).status().unwrap();
    platform.system(System::VolumeUp).unwrap();
    assert_eq!(level(), 55);
    for _ in 0..2 {
        platform.system(System::VolumeDown).unwrap();
    }
    assert_eq!(level(), 45);
    for _ in 0..13 {
        platform.system(System::VolumeUp).unwrap();
    }
    assert_eq!(level(), 100, "never louder than full");
    platform.system(System::Mute).unwrap();
    assert_eq!(ask("get-sink-mute").trim(), "Mute: yes");
    platform.system(System::Mute).unwrap();
    assert_eq!(ask("get-sink-mute").trim(), "Mute: no");
    for (what, muted) in [(System::Mute, "yes"), (System::VolumeDown, "yes"), (System::VolumeUp, "no")] {
        platform.system(what).unwrap();
        assert_eq!(ask("get-sink-mute").trim(), format!("Mute: {muted}"), "louder is meant to be heard");
    }
}
