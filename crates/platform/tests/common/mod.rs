//! Helpers for tests that drive real servers: started for the test, stopped with it.
#![allow(dead_code)]

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub struct Running(pub Child);
impl Drop for Running {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

pub fn has(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|dir| dir.join(program).is_file()))
}

/// True, with a note, when the machine lacks something this test drives.
pub fn missing(programs: &[&str]) -> bool {
    let gone: Vec<_> = programs.iter().filter(|p| !has(p)).collect();
    if gone.is_empty() {
        return false;
    }
    eprintln!("SKIPPED: this machine has no {gone:?}");
    true
}

pub fn run(program: &str, args: &[&str]) -> Running {
    let child =
        Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    Running(child.unwrap_or_else(|e| panic!("{program}: {e}")))
}

pub fn wait<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let began = Instant::now();
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(began.elapsed() < Duration::from_secs(15), "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Points this process, and everything it starts, at a throwaway home and nothing else.
///
/// Each test file holds one test, so no other thread reads the environment meanwhile.
pub fn environment(home: &Path, set: &[(&str, &str)]) {
    for (name, _) in std::env::vars_os().collect::<Vec<_>>() {
        let name = name.to_string_lossy().into_owned();
        let session =
            ["DISPLAY", "WAYLAND_DISPLAY", "SWAYSOCK", "DBUS_SESSION_BUS_ADDRESS", "HYPRLAND_INSTANCE_SIGNATURE"];
        // SAFETY: see above.
        if name.starts_with("XDG_") || session.contains(&name.as_str()) {
            unsafe {
                std::env::remove_var(name);
            }
        }
    }
    let home = home.to_str().unwrap();
    // SAFETY: see above.
    for (name, value) in [("HOME", home), ("XDG_RUNTIME_DIR", home)].iter().chain(set) {
        unsafe {
            std::env::set_var(name, value);
        }
    }
}

/// A message bus of its own, so nothing here can reach the real session.
pub fn bus(home: &Path) -> (Running, String) {
    let address = format!("unix:path={}", home.join("bus").display());
    let config = home.join("bus.conf");
    let policy = r#"<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy>"#;
    std::fs::write(
        &config,
        format!("<busconfig><type>session</type><listen>{address}</listen><auth>EXTERNAL</auth>{policy}</busconfig>"),
    )
    .unwrap();
    let daemon = run("dbus-daemon", &["--nofork", "--config-file", config.to_str().unwrap()]);
    wait("the bus", || home.join("bus").exists().then_some(()));
    (daemon, address)
}
