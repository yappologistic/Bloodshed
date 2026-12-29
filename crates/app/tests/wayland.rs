//! The program on Wayland, in a sway of its own that no screen shows.
//!
//! A window that nobody has opened yet does not exist there, so nothing may wait for it.
#![cfg(target_os = "linux")]

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

struct Sway {
    home: tempfile::TempDir,
    set: Vec<(&'static str, PathBuf)>,
    running: Vec<Running>,
}

impl Drop for Sway {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("{}", std::fs::read_to_string(self.home.path().join("log")).unwrap_or_default());
        }
    }
}

impl Sway {
    fn new(quality: &str) -> Self {
        // The path of the socket where a program and its `ctl` meet has to be short.
        let home = tempfile::Builder::new().prefix("bs").tempdir_in("/tmp").unwrap();
        let at = |name: &str| home.path().join(name);
        std::fs::write(at("sway"), "output HEADLESS-1 resolution 1440x900\nxwayland disable\n").unwrap();
        std::fs::create_dir_all(at(".local/share/bloodshed")).unwrap();
        let settings = format!(r#"{{"quality":"{quality}","first_run_done":true}}"#);
        std::fs::write(at(".local/share/bloodshed/settings.json"), settings).unwrap();
        let set = vec![("HOME", home.path().into()), ("XDG_RUNTIME_DIR", home.path().into())];
        let mut sway = Self { home, set, running: Vec::new() };
        let config = sway.home.path().join("sway");
        sway.start(
            Command::new("sway")
                .args(["--unsupported-gpu", "-c"])
                .arg(config)
                .envs([("WLR_BACKENDS", "headless"), ("WLR_HEADLESS_OUTPUTS", "1")])
                .envs([("WLR_RENDERER", "pixman"), ("WLR_LIBINPUT_NO_DEVICES", "1")]),
        );
        let made = |home: &Path, start: &str| {
            let all = std::fs::read_dir(home).unwrap().flatten().map(|e| e.path());
            all.into_iter().find(|p| {
                let name = p.file_name().unwrap().to_str().unwrap();
                name.starts_with(start) && !name.ends_with(".lock")
            })
        };
        let home = sway.home.path().to_owned();
        let socket = within(20, "sway's socket", || made(&home, "sway-ipc"));
        let display = within(20, "the display", || made(&home, "wayland-"));
        sway.set.extend([("SWAYSOCK", socket), ("WAYLAND_DISPLAY", display)]);
        sway
    }
    /// Only this sway and its own home are there for what it runs.
    fn own(&self, command: &mut Command) {
        for name in ["DISPLAY", "WAYLAND_DISPLAY", "SWAYSOCK", "DBUS_SESSION_BUS_ADDRESS"] {
            command.env_remove(name);
        }
        for name in ["XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME"] {
            command.env_remove(name);
        }
        command.envs(self.set.iter().map(|(k, v)| (k, v))).env("XDG_CURRENT_DESKTOP", "sway").stdin(Stdio::null());
    }
    fn start(&mut self, command: &mut Command) -> u32 {
        self.own(command);
        let log = std::fs::File::options().create(true).append(true).open(self.home.path().join("log")).unwrap();
        let child = command.stdout(Stdio::null()).stderr(log).spawn().unwrap();
        let id = child.id();
        self.running.push(Running(child));
        id
    }
    fn ctl(&self, order: &str) -> bool {
        let mut command = Command::new(env!("CARGO_BIN_EXE_bloodshed"));
        self.own(command.args(["ctl", order]));
        let out = command.output().unwrap();
        if !out.status.success() {
            let log = std::fs::read_to_string(self.home.path().join("log")).unwrap_or_default();
            let last = log.lines().rev().take(12).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
            eprintln!(
                "ctl {order}: {}{}\nThe programs last said:\n{last}",
                String::from_utf8_lossy(&out.stderr),
                out.status
            );
        }
        out.status.success()
    }
    /// The process that has the keyboard.
    fn focused(&self) -> Option<u64> {
        self.window(&|w| w["focused"] == true)?["pid"].as_u64()
    }
    fn shown(&self, process: u64) -> bool {
        self.window(&|w| w["pid"] == process && w["visible"] == true).is_some()
    }
    fn window(&self, wanted: &dyn Fn(&Value) -> bool) -> Option<Value> {
        fn find(node: &Value, wanted: &dyn Fn(&Value) -> bool) -> Option<Value> {
            if node["pid"].is_u64() && wanted(node) {
                return Some(node.clone());
            }
            let inside = ["nodes", "floating_nodes"].iter().flat_map(|k| node[k].as_array()).flatten();
            inside.into_iter().find_map(|n| find(n, wanted))
        }
        let mut command = Command::new("swaymsg");
        self.own(command.args(["-r", "-t", "get_tree"]));
        find(&serde_json::from_slice(&command.output().unwrap().stdout).unwrap(), wanted)
    }
}

fn within<T>(seconds: u64, what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(seconds);
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(Instant::now() < end, "{what} took too long");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn every_show_brings_the_window_and_the_keyboard() {
    let path = std::env::var_os("PATH").unwrap();
    for tool in ["sway", "swaymsg", "foot"] {
        if !std::env::split_paths(&path).any(|dir| dir.join(tool).is_file()) {
            return eprintln!("SKIPPED: this machine has no {tool}");
        }
    }
    for quality in ["low", "full"] {
        let mut sway = Sway::new(quality);
        let behind = u64::from(sway.start(Command::new("foot").arg("cat")));
        within(20, "the window behind", || (sway.focused() == Some(behind)).then_some(()));
        let bloodshed = env!("CARGO_BIN_EXE_bloodshed");
        let us = u64::from(sway.start(Command::new(bloodshed).arg("--background")));
        within(60, "the first answer", || {
            let ended = sway.running.last_mut().unwrap().0.try_wait().unwrap();
            assert!(ended.is_none(), "it ended at once with {ended:?}");
            sway.ctl("hide").then_some(())
        });
        // A driver that draws on a busy processor may need longer for its first picture than `ctl` waits.
        let order = |sway: &Sway, order: &str| {
            let patience = if quality == "full" { 90 } else { 0 };
            within(patience, &format!("{quality}, {order}"), || sway.ctl(order).then_some(()));
        };
        for round in 1..=10 {
            // It answers when the window is there, and not before.
            order(&sway, "show");
            assert!(sway.shown(us), "{quality}, show {round}: `ctl` said that it is there");
            within(20, &format!("{quality}, show {round}"), || (sway.focused() == Some(us)).then_some(()));
            order(&sway, "hide");
            within(20, &format!("{quality}, hide {round}"), || (sway.focused() == Some(behind)).then_some(()));
        }
        // Started by hand, it shows itself.
        assert!(sway.ctl("quit"));
        let us = u64::from(sway.start(&mut Command::new(bloodshed)));
        within(60, "a start by hand", || (sway.focused() == Some(us)).then_some(()));
    }
}
