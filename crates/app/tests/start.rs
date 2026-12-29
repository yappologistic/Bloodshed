//! Starts the program itself, as a person would, and talks to it as `ctl` does.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

/// The program where its users have it. A Mac treats one inside an app bundle differently.
fn installed(home: &Path) -> PathBuf {
    let built = Path::new(env!("CARGO_BIN_EXE_bloodshed"));
    if !cfg!(target_os = "macos") {
        return built.into();
    }
    let contents = home.join("Bloodshed.app/Contents");
    std::fs::create_dir_all(contents.join("MacOS")).unwrap();
    let info = include_str!("../../../packaging/macos/Info.plist").replace("@VERSION@", env!("CARGO_PKG_VERSION"));
    std::fs::write(contents.join("Info.plist"), info).unwrap();
    std::fs::copy(built, contents.join("MacOS/bloodshed")).unwrap();
    contents.join("MacOS/bloodshed")
}

#[test]
fn the_program_starts_answers_and_quits() {
    let mac = cfg!(target_os = "macos");
    // A Mac has one place for all copies of a user to meet, so this would talk to a real one there.
    if if mac { std::env::var_os("CI").is_none() } else { std::env::var_os("DISPLAY").is_none() } {
        return eprintln!("SKIPPED: no desktop that this may use");
    }
    let home = std::env::temp_dir().canonicalize().unwrap().join(format!("bloodshed-start-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let program = installed(&home);
    let command = |args: &[&str]| {
        let mut command = Command::new(&program);
        command.args(args).env("HOME", &home).env_remove("WAYLAND_DISPLAY");
        for name in ["XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_RUNTIME_DIR"] {
            command.env_remove(name);
        }
        // Macs do not set it, and a socket in their folder for passing files has too long a name.
        if !mac {
            command.env("XDG_RUNTIME_DIR", &home);
        }
        command
    };
    let ctl = |args: &[&str]| -> Output { command(&[&["ctl"], args].concat()).output().unwrap() };
    assert!(!ctl(&["show"]).status.success(), "nothing runs yet");

    let log = std::fs::File::create(home.join("log")).unwrap();
    let mut app = Running(command(&["--background"]).stdout(Stdio::null()).stderr(log).spawn().unwrap());
    let said = || std::fs::read_to_string(home.join("log")).unwrap_or_default();
    let within = |seconds: u64, what: &str, done: &mut dyn FnMut() -> bool| {
        let end = Instant::now() + Duration::from_secs(seconds);
        while !done() {
            assert!(Instant::now() < end, "{what} took too long\n{}", said());
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    within(60, "the first answer", &mut || {
        if let Some(code) = app.0.try_wait().unwrap() {
            panic!("it ended at once with {code}\n{}", said());
        }
        ctl(&["show"]).status.success()
    });
    // Apps, windows and displays are listed by now, all from threads of their own.
    within(20, "the sum", &mut || String::from_utf8_lossy(&ctl(&["query", "2+2"]).stdout).contains('4'));
    assert!(ctl(&["quit"]).status.success());
    let mut code = None;
    within(10, "quitting", &mut || {
        code = app.0.try_wait().unwrap();
        code.is_some()
    });
    assert!(code.unwrap().success(), "it ended with {code:?}\n{}", said());
    std::fs::remove_dir_all(&home).ok();
}
