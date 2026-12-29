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
    let refused = |mut command: Command| {
        let answer = command.output().unwrap();
        assert!(!answer.status.success());
        String::from_utf8(answer.stderr).unwrap()
    };
    assert!(refused(command(&["ctl", "show"])).contains("is not running"));

    // Where no socket can be had, nobody can know whether it runs, so nobody may say it does not.
    let far = home.join("a folder with a name ".repeat(6));
    std::fs::create_dir_all(&far).unwrap();
    let lost = |args: &[&str]| {
        let mut command = command(args);
        command.env("XDG_RUNTIME_DIR", &far);
        command
    };
    let log = std::fs::File::create(home.join("lost")).unwrap();
    let alone = Running(lost(&["--background"]).stdout(Stdio::null()).stderr(log).spawn().unwrap());
    let end = Instant::now() + Duration::from_secs(60);
    while !std::fs::read_to_string(home.join("lost")).unwrap().contains("there is no socket at") {
        assert!(Instant::now() < end, "it does not say that nobody can reach it");
        std::thread::sleep(Duration::from_millis(50));
    }
    let answer = refused(lost(&["ctl", "show"]));
    assert!(answer.contains("there is no socket at") && !answer.contains("not running"), "{answer}");
    drop(alone);

    // A `ctl` that asks at the same moment does not take a start for itself.
    for round in 0..20 {
        let mut app = Running(command(&["--background"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
        let end = Instant::now() + Duration::from_secs(60);
        std::thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    while !ctl(&["hide"]).status.success() {
                        assert!(Instant::now() < end, "start {round} was lost");
                    }
                });
            }
        });
        assert_eq!(app.0.try_wait().unwrap(), None, "start {round} was lost");
        let quit = ctl(&["quit"]);
        assert!(quit.status.success(), "quitting {round}: {}", String::from_utf8_lossy(&quit.stderr));
        assert!(app.0.wait().unwrap().success());
    }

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
    assert!(!said().contains("no socket"), "{}", said());
    std::fs::remove_dir_all(&home).ok();
}
