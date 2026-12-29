//! Starting things so that they outlive us, and handing files and links to the desktop.

use super::dbus::{Bus, Method, Options, call};
use super::desktop::{Start, start};
use super::env::{Env, Session};
use crate::{Failure, Result};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub fn app(env: &Env, key: &str, token: Option<String>) -> Result<()> {
    let start = start(env, key)
        .ok_or_else(|| Failure::Failed("This app is no longer installed, or its entry is broken.".into()))?;
    let token = token.or_else(|| (env.session == Session::X11).then(startup_id));
    match start {
        Start::Bus { id, action } => activate(&id, &action, token.as_deref()),
        Start::Command { args, folder, terminal } => {
            let args = if terminal { in_terminal(env, args)? } else { args };
            let mut command = Command::new(&args[0]);
            command.args(&args[1..]).current_dir(folder.as_ref().unwrap_or(&env.home));
            if let Some(token) = &token {
                command.env("XDG_ACTIVATION_TOKEN", token).env("DESKTOP_STARTUP_ID", token);
            } else {
                command.env_remove("XDG_ACTIVATION_TOKEN").env_remove("DESKTOP_STARTUP_ID");
            }
            let pid = detach(command).map_err(|e| {
                Failure::Failed(match e.kind() {
                    std::io::ErrorKind::NotFound => format!("{} is not installed.", args[0]),
                    _ => format!("Could not start {}: {e}", args[0]),
                })
            })?;
            own_scope(key, pid);
            Ok(())
        }
    }
}

/// Window managers read the time out of this to decide whether the new window may take focus.
fn startup_id() -> String {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    let ms = now.tv_sec as u64 * 1000 + now.tv_nsec as u64 / 1_000_000;
    let host = rustix::system::uname().nodename().to_string_lossy().into_owned();
    format!("bloodshed-{}-{host}-{ms}_TIME{}", std::process::id(), ms as u32)
}

fn activate(id: &str, action: &str, token: Option<&str>) -> Result<()> {
    let path = format!("/{}", id.replace('.', "/").replace('-', "_"));
    let mut data = Options::new();
    if let Some(token) = token {
        data.insert("activation-token", token.into());
        data.insert("desktop-startup-id", token.into());
    }
    let interface = "org.freedesktop.Application";
    if action.is_empty() {
        call(Bus::Session, Method(id, &path, interface, "Activate"), &(data,))?;
    } else {
        let none: Vec<zbus::Variant<'_>> = vec![];
        call(Bus::Session, Method(id, &path, interface, "ActivateAction"), &(action, none, data))?;
    }
    Ok(())
}

/// Terminals and the words that make them run a command, for systems without a default.
const TERMINALS: &[(&str, &[&str])] = &[
    ("xdg-terminal-exec", &[]),
    ("x-terminal-emulator", &["-e"]),
    ("ptyxis", &["--"]),
    ("kgx", &["--"]),
    ("gnome-terminal", &["--"]),
    ("konsole", &["-e"]),
    ("xfce4-terminal", &["-x"]),
    ("mate-terminal", &["-x"]),
    ("lxterminal", &["-e"]),
    ("qterminal", &["-e"]),
    ("ghostty", &["-e"]),
    ("foot", &[]),
    ("kitty", &[]),
    ("alacritty", &["-e"]),
    ("wezterm", &["start", "--"]),
    ("urxvt", &["-e"]),
    ("st", &["-e"]),
    ("xterm", &["-e"]),
];

fn in_terminal(env: &Env, args: Vec<String>) -> Result<Vec<String>> {
    let chosen = env.terminal.as_deref().filter(|t| env.find(t).is_some()).map(|t| {
        let name = t.rsplit('/').next().unwrap_or(t);
        (t, TERMINALS.iter().find(|(known, _)| *known == name).map_or(&["-e"][..], |(_, words)| words))
    });
    let (program, words) =
        chosen.or_else(|| TERMINALS.iter().find(|(name, _)| env.find(name).is_some()).copied()).ok_or_else(|| {
            Failure::Unsupported(
                "This app runs in a terminal, and no terminal was found. Set TERMINAL to the one you use.".into(),
            )
        })?;
    Ok([program].into_iter().chain(words.iter().copied()).map(String::from).chain(args).collect())
}

/// Runs a command with no ties to this process: its own session, no terminal, no zombie. Returns
/// its process id. A program that cannot be run is an error here, not a silent nothing.
fn detach(mut command: Command) -> std::io::Result<i32> {
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // What an AppImage sets for itself breaks other programs.
    let appdir = std::env::var("APPDIR").ok();
    for name in ["APPDIR", "APPIMAGE", "ARGV0", "OWD"] {
        command.env_remove(name);
    }
    if let (Some(dir), Ok(libs)) = (appdir, std::env::var("LD_LIBRARY_PATH"))
        && libs.contains(&dir)
    {
        command.env_remove("LD_LIBRARY_PATH");
    }
    let (read, write) = rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC)?;
    let fd = write.as_raw_fd();
    // SAFETY: only async-signal-safe calls between fork and exec. The middle process exits at once
    // and is reaped by `wait` below; the program itself is adopted by the session's reaper. An
    // exec error still travels back through the pipe the standard library shares with both.
    unsafe {
        command.pre_exec(move || {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            match libc::fork() {
                -1 => Err(std::io::Error::last_os_error()),
                0 => {
                    let pid = libc::getpid();
                    libc::write(fd, (&raw const pid).cast(), size_of::<i32>());
                    Ok(())
                }
                _ => libc::_exit(0),
            }
        });
    }
    command.spawn()?.wait()?;
    drop(write);
    let mut pid = [0; 4];
    rustix::io::read(&read, &mut pid)?;
    Ok(i32::from_ne_bytes(pid))
}

/// Asks systemd to give the app its own scope, as desktops do for the apps they start. Without
/// it, stopping Bloodshed's unit would stop every app launched from it. No systemd, no harm.
fn own_scope(key: &str, pid: i32) {
    if !Path::new("/run/systemd/system").exists() {
        return;
    }
    let id: String = key
        .split('#')
        .next()
        .unwrap_or(key)
        .trim_end_matches(".desktop")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_') { c } else { '_' })
        .collect();
    let unit = format!("app-bloodshed-{id}-{pid}.scope");
    let properties: Vec<(&str, zbus::Variant<'_>)> =
        vec![("PIDs", vec![pid as u32].into()), ("CollectMode", "inactive-or-failed".into())];
    let auxiliary: Vec<(&str, Vec<(&str, zbus::Variant<'_>)>)> = vec![];
    let method = Method(
        "org.freedesktop.systemd1",
        "/org/freedesktop/systemd1",
        "org.freedesktop.systemd1.Manager",
        "StartTransientUnit",
    );
    _ = call(Bus::Session, method, &(unit.as_str(), "fail", properties, auxiliary));
}

pub fn open(env: &Env, target: &str, token: Option<String>) -> Result<()> {
    let opener = [("xdg-open", &[][..]), ("gio", &["open"][..])]
        .into_iter()
        .find_map(|(name, words)| Some((env.find(name)?, words)));
    let Some((program, words)) = opener else {
        return Err(Failure::Unsupported("Opening files and links needs xdg-utils, which is not installed.".into()));
    };
    let mut command = Command::new(&program);
    command
        .args(words)
        .arg(target)
        .current_dir(&env.home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    if let Some(token) = token {
        command.env("XDG_ACTIVATION_TOKEN", &token).env("DESKTOP_STARTUP_ID", token);
    }
    let mut child =
        command.spawn().map_err(|e| Failure::Failed(format!("Could not run {}: {e}", program.display())))?;
    // It reports a missing handler at once, but may also stay for as long as the app is open.
    let began = Instant::now();
    while began.elapsed() < Duration::from_millis(600) {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => {
                return Err(Failure::Failed(match status.code() {
                    Some(2) => format!("{target} no longer exists."),
                    Some(3) => format!("No app is set to open {target}."),
                    _ => format!("The desktop could not open {target}."),
                }));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(e) => return Err(Failure::Failed(e.to_string())),
        }
    }
    _ = std::thread::Builder::new().name("opener".into()).stack_size(64 * 1024).spawn(move || child.wait());
    Ok(())
}

pub fn path(env: &Env, path: &str, token: Option<String>) -> Result<()> {
    open(env, existing(path)?, token)
}

pub fn url(env: &Env, url: &str, token: Option<String>) -> Result<()> {
    let scheme = url.split_once(':').map_or("", |(s, _)| s);
    let valid = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    if !valid {
        return Err(Failure::Failed(format!("{url} is not a link.")));
    }
    open(env, url, token)
}

fn existing(path: &str) -> Result<&str> {
    // An absolute path also cannot be mistaken for an option.
    if !path.starts_with('/') {
        return Err(Failure::Failed(format!("{path} is not a full path.")));
    }
    match Path::new(path).symlink_metadata() {
        Ok(_) => Ok(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(Failure::Failed(format!("{path} no longer exists."))),
        Err(e) => Err(Failure::Failed(format!("{path}: {e}"))),
    }
}

pub fn reveal(env: &Env, path: &str, token: Option<String>) -> Result<()> {
    let uri = file_uri(existing(path)?);
    let method = Method(
        "org.freedesktop.FileManager1",
        "/org/freedesktop/FileManager1",
        "org.freedesktop.FileManager1",
        "ShowItems",
    );
    if call(Bus::Session, method, &(vec![uri.as_str()], token.as_deref().unwrap_or_default())).is_ok() {
        return Ok(());
    }
    // No file manager that can select an item: opening the folder is the next best thing.
    let folder = Path::new(path).parent().unwrap_or(Path::new("/"));
    open(env, &folder.to_string_lossy(), token)
}

pub fn file_uri(path: &str) -> String {
    let mut out = String::from("file://");
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn uri_path(uri: &str) -> Option<std::path::PathBuf> {
    let mut rest = uri.strip_prefix("file://")?.bytes();
    let mut out = Vec::new();
    while let Some(b) = rest.next() {
        if b != b'%' {
            out.push(b);
            continue;
        }
        let hex = [rest.next()?, rest.next()?];
        out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
    }
    use std::os::unix::ffi::OsStringExt;
    Some(std::ffi::OsString::from_vec(out).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    struct Box_ {
        dir: tempfile::TempDir,
        env: Env,
    }
    /// A home with a fake `PATH` whose programs write down how they were called.
    fn sandbox(programs: &[(&str, &str)]) -> Box_ {
        let dir = tempfile::tempdir().unwrap();
        for sub in ["bin", ".local/share/applications"] {
            std::fs::create_dir_all(dir.path().join(sub)).unwrap();
        }
        for (name, body) in programs {
            let path = dir.path().join("bin").join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, PermissionsExt::from_mode(0o755)).unwrap();
        }
        let env = Env::from(|name| match name {
            "HOME" => Some(dir.path().into()),
            "PATH" => Some(dir.path().join("bin").into()),
            _ => None,
        });
        Box_ { dir, env }
    }
    impl Box_ {
        fn entry(&self, name: &str, text: &str) {
            let text = text.replace("BIN", self.dir.path().join("bin").to_str().unwrap());
            std::fs::write(
                self.dir.path().join(".local/share/applications").join(name),
                format!("[Desktop Entry]\nType=Application\nName=X\n{text}"),
            )
            .unwrap();
        }
        fn wait_for(&self, file: &str) -> String {
            let path = self.dir.path().join(file);
            for _ in 0..200 {
                match std::fs::read_to_string(&path) {
                    Ok(t) if t.ends_with('\n') => return t,
                    _ => std::thread::sleep(Duration::from_millis(10)),
                }
            }
            panic!("{file} was never written");
        }
    }

    #[test]
    fn apps_start_detached_with_their_arguments_and_token() {
        let b = sandbox(&[(
            "app",
            "{ pwd; printf '%s\\n' \"$@\"; echo \"$XDG_ACTIVATION_TOKEN\"; echo $PPID; ps -o sid= -p $$; echo $$; } > \"$HOME_OUT.tmp\"; mv \"$HOME_OUT.tmp\" \"$HOME_OUT\"",
        )]);
        let out = b.dir.path().join("out");
        b.entry("app.desktop", &format!("Exec=env HOME_OUT={} BIN/app \"two words\" \"$(id)\" %U\n", out.display()));
        app(&b.env, "app.desktop", Some("tok-1".into())).unwrap();
        let text = b.wait_for("out");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[..4], [b.dir.path().to_str().unwrap(), "two words", "$(id)", "tok-1"]);
        assert_ne!(lines[4], std::process::id().to_string(), "the app must not be our child");
        let mine = rustix::process::getsid(None).unwrap().as_raw_nonzero().to_string();
        assert_ne!(lines[5].trim(), mine, "the app must not share our session");
    }

    #[test]
    fn a_missing_program_is_reported() {
        let b = sandbox(&[]);
        b.entry("gone.desktop", "Exec=/nowhere/at/all --x\n");
        assert_eq!(app(&b.env, "gone.desktop", None), Err(Failure::Failed("/nowhere/at/all is not installed.".into())));
        assert!(matches!(app(&b.env, "never.desktop", None), Err(Failure::Failed(_))));
    }

    #[test]
    fn terminal_apps_get_the_terminal_that_is_there() {
        let args = || vec!["htop".to_owned(), "-d".into(), "5".into()];
        let b = sandbox(&[("wezterm", ""), ("xterm", "")]);
        assert_eq!(in_terminal(&b.env, args()).unwrap(), ["wezterm", "start", "--", "htop", "-d", "5"]);
        let mut chosen = b.env.clone();
        chosen.terminal = Some("xterm".into());
        assert_eq!(in_terminal(&chosen, args()).unwrap()[..2], ["xterm", "-e"]);
        assert!(matches!(in_terminal(&sandbox(&[]).env, args()), Err(Failure::Unsupported(_))));
    }

    #[test]
    fn opening_reports_what_the_desktop_said() {
        let b = sandbox(&[("xdg-open", "case $1 in *none*) exit 3;; esac\nexit 0")]);
        url(&b.env, "https://example.org/?a=b&c", None).unwrap();
        assert_eq!(url(&b.env, "none:x", None), Err(Failure::Failed("No app is set to open none:x.".into())));
        for bad in ["--version", "no scheme", "/etc/passwd"] {
            assert!(url(&b.env, bad, None).is_err(), "{bad}");
        }
        assert_eq!(path(&b.env, "/no/such/file", None), Err(Failure::Failed("/no/such/file no longer exists.".into())));
        assert!(path(&b.env, "relative", None).is_err());
        assert!(matches!(path(&sandbox(&[]).env, "/tmp", None), Err(Failure::Unsupported(_))));
    }

    #[test]
    fn file_links_survive_both_ways() {
        let odd = "/home/ä b/100%#1?.txt";
        assert_eq!(file_uri(odd), "file:///home/%C3%A4%20b/100%25%231%3F.txt");
        assert_eq!(uri_path(&file_uri(odd)).unwrap(), Path::new(odd));
        assert_eq!(uri_path("https://x"), None);
    }
}
