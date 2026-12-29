//! Locking, sleeping, ending the session, and keeping the screen on.

use super::dbus::{Bus, Method, call, call_for, connect, on};
use super::env::{Env, Session};
use super::process::running;
use crate::{Failure, Result, System};
use std::process::{Command, Stdio};
use std::time::Duration;
use zbus::block_on;

const LOGIN: &str = "org.freedesktop.login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Args {
    None,
    Bool(bool),
    TwoBools(bool, bool),
    Number(u32),
}

/// One way to do it. The first that this desktop knows is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Request {
    bus: Bus,
    method: Method<'static>,
    args: Args,
}

const fn session(method: Method<'static>, args: Args) -> Request {
    Request { bus: Bus::Session, method, args }
}
const fn login(name: &'static str) -> Request {
    // `true` lets the system ask for a password when policy wants one.
    Request {
        bus: Bus::System,
        method: Method(LOGIN, "/org/freedesktop/login1", MANAGER, name),
        args: Args::Bool(true),
    }
}
const fn own_session(name: &'static str) -> Request {
    let method = Method(LOGIN, "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session", name);
    Request { bus: Bus::System, method, args: Args::None }
}

/// Desktops come first: they let apps save and warn about unsaved work. logind is the fallback
/// that every distribution here has.
fn plan(what: System) -> Vec<Request> {
    const GNOME: (&str, &str, &str) =
        ("org.gnome.SessionManager", "/org/gnome/SessionManager", "org.gnome.SessionManager");
    const KDE: (&str, &str, &str) = ("org.kde.Shutdown", "/Shutdown", "org.kde.Shutdown");
    const XFCE: (&str, &str, &str) =
        ("org.xfce.SessionManager", "/org/xfce/SessionManager", "org.xfce.Session.Manager");
    let ask = |(service, path, interface): (&'static str, &'static str, &'static str), name, args| {
        session(Method(service, path, interface, name), args)
    };
    match what {
        System::Lock => vec![
            session(
                Method("org.gnome.ScreenSaver", "/org/gnome/ScreenSaver", "org.gnome.ScreenSaver", "Lock"),
                Args::None,
            ),
            session(
                Method("org.freedesktop.ScreenSaver", "/ScreenSaver", "org.freedesktop.ScreenSaver", "Lock"),
                Args::None,
            ),
            session(
                Method("org.cinnamon.ScreenSaver", "/org/cinnamon/ScreenSaver", "org.cinnamon.ScreenSaver", "Lock"),
                Args::None,
            ),
            session(
                Method("org.mate.ScreenSaver", "/org/mate/ScreenSaver", "org.mate.ScreenSaver", "Lock"),
                Args::None,
            ),
            session(
                Method("org.xfce.ScreenSaver", "/org/xfce/ScreenSaver", "org.xfce.ScreenSaver", "Lock"),
                Args::None,
            ),
        ],
        System::Sleep => vec![login("Suspend")],
        System::Restart => vec![
            ask(GNOME, "Reboot", Args::None),
            ask(KDE, "logoutAndReboot", Args::None),
            ask(XFCE, "Restart", Args::Bool(true)),
            login("Reboot"),
        ],
        System::ShutDown => vec![
            ask(GNOME, "Shutdown", Args::None),
            ask(KDE, "logoutAndShutdown", Args::None),
            ask(XFCE, "Shutdown", Args::Bool(true)),
            login("PowerOff"),
        ],
        // GNOME: 1 is "do not ask again", as the app has asked already.
        System::LogOut => vec![
            ask(GNOME, "Logout", Args::Number(1)),
            ask(KDE, "logout", Args::None),
            ask(XFCE, "Logout", Args::TwoBools(false, true)),
        ],
        System::EmptyTrash | System::VolumeUp | System::VolumeDown | System::Mute => vec![],
    }
}

fn send(request: &Request) -> Result<()> {
    // Long enough for someone to type a password.
    let patience = Duration::from_secs(if request.bus == Bus::System { 120 } else { 10 });
    let Request { bus, method, args } = *request;
    match args {
        Args::None => call_for(bus, method, &(), patience),
        Args::Bool(a) => call_for(bus, method, &(a,), patience),
        Args::TwoBools(a, b) => call_for(bus, method, &(a, b), patience),
        Args::Number(n) => call_for(bus, method, &(n,), patience),
    }
    .map(|_| ())
}

/// Tries each until one is known. A desktop that knows it and refuses has the last word.
fn first(requests: &[Request]) -> Result<()> {
    let mut last = Err(Failure::Unsupported("This desktop offers no way to do that.".into()));
    for request in requests {
        last = send(request);
        match &last {
            Err(Failure::Unsupported(_)) => {}
            // No session bus at all, as under a bare window manager. logind may still answer.
            Err(Failure::Failed(m)) if m.starts_with("Could not reach the session bus") => {}
            _ => return last,
        }
    }
    last
}

pub fn perform(env: &Env, what: System) -> Result<()> {
    match what {
        System::Lock => first(&plan(what)).or_else(|_| lock_without_desktop(env)),
        System::Sleep => {
            let answer = call(Bus::System, Method(LOGIN, "/org/freedesktop/login1", MANAGER, "CanSuspend"), &())?;
            can(&answer.body().deserialize::<String>().unwrap_or_default())?;
            first(&plan(what))
        }
        System::LogOut => first(&plan(what)).or_else(|_| match env.session {
            Session::Sway => super::sway::Sway::connect(env)?.exit(),
            Session::Hyprland => super::hyprland::exit(env),
            _ => first(&[own_session("Terminate")]),
        }),
        _ => first(&plan(what)),
    }
    .map_err(|e| match e {
        Failure::Unsupported(m) if m.starts_with("The name") => Failure::Unsupported(
            "No service on this system can do that. It needs logind, or a desktop's session manager.".into(),
        ),
        e => e,
    })
}

fn can(answer: &str) -> Result<()> {
    match answer {
        "na" => Err(Failure::Unsupported("This computer cannot sleep.".into())),
        "no" => Err(Failure::Permission("This system's policy does not let you put it to sleep.".into())),
        _ => Ok(()),
    }
}

/// Under a bare window manager the lock request only reaches a helper that listens for it.
/// Claiming success with nobody listening would leave the screen open.
fn lock_without_desktop(env: &Env) -> Result<()> {
    let listens = env.desktops.iter().any(|d| matches!(d.as_str(), "COSMIC" | "Pantheon" | "Budgie"));
    if listens || running(&["swayidle", "hypridle", "xss-lock", "light-locker", "xautolock", "swaylock-plugin"]) {
        return first(&[own_session("Lock")]);
    }
    let lockers: &[&str] = match env.session {
        Session::X11 => &["light-locker-command", "xscreensaver-command", "i3lock", "slock", "xlock"],
        Session::Hyprland => &["hyprlock", "swaylock", "gtklock", "waylock"],
        _ => &["swaylock", "gtklock", "waylock", "hyprlock"],
    };
    let Some((name, path)) = lockers.iter().find_map(|name| Some((*name, env.find(name)?))) else {
        return Err(Failure::Unsupported(
            "No screen locker was found. Install one, such as swaylock or i3lock.".into(),
        ));
    };
    let mut command = Command::new(path);
    if name.ends_with("-command") {
        command.arg("-lock");
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| Failure::Failed(format!("Could not start {name}: {e}")))?;
    // It stays until the screen is unlocked, unless it could not start at all.
    std::thread::sleep(Duration::from_millis(300));
    match child.try_wait() {
        Ok(Some(status)) if !status.success() => Err(Failure::Failed(format!("{name} could not lock the screen."))),
        Ok(Some(_)) => Ok(()),
        _ => {
            _ = std::thread::Builder::new().name("locker".into()).stack_size(64 * 1024).spawn(move || child.wait());
            Ok(())
        }
    }
}

/// Holds sleep and the screen saver off until dropped. The kernel closes both if we crash.
pub struct Awake {
    _logind: Option<zbus::OwnedFd>,
    desktop: Option<(zbus::Connection, u32)>,
    _x11: Option<super::x11::NoBlanking>,
}

const SAVER: (&str, &str, &str) =
    ("org.freedesktop.ScreenSaver", "/org/freedesktop/ScreenSaver", "org.freedesktop.ScreenSaver");
const REASON: &str = "Kept awake from Bloodshed";

impl Awake {
    pub fn start(env: &Env) -> Result<Self> {
        let logind = call(
            Bus::System,
            Method(LOGIN, "/org/freedesktop/login1", MANAGER, "Inhibit"),
            &("idle:sleep", "Bloodshed", REASON, "block"),
        )
        .and_then(|m| m.body().deserialize::<zbus::OwnedFd>().map_err(|e| Failure::Failed(e.to_string())));
        // logind stops the machine from sleeping; the screen belongs to the desktop.
        let desktop = block_on(async {
            let bus = connect(Bus::Session, Duration::from_secs(5)).await?;
            let reply = on(&bus, Method(SAVER.0, SAVER.1, SAVER.2, "Inhibit"), &("Bloodshed", REASON)).await?;
            let cookie = reply.body().deserialize::<u32>().map_err(|e| Failure::Failed(e.to_string()))?;
            Ok((bus, cookie))
        });
        let x11 = (env.session == Session::X11).then(super::x11::NoBlanking::start).transpose().ok().flatten();
        if desktop.is_err() && x11.is_none() {
            // Sleep is held off at least when logind took it. If not even that, say so.
            logind.as_ref().map_err(|_| {
                Failure::Unsupported(
                    "Nothing on this system can hold off sleep: neither logind nor a screen saver answered.".into(),
                )
            })?;
        }
        Ok(Self { _logind: logind.ok(), desktop: desktop.map_err(|e: Failure| e).ok(), _x11: x11 })
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        let Some((bus, cookie)) = self.desktop.take() else { return };
        block_on(async {
            _ = on(&bus, Method(SAVER.0, SAVER.1, SAVER.2, "UnInhibit"), &(cookie,)).await;
            _ = bus.close().await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real thing must never run in a test, so check what would be sent.
    #[test]
    fn requests_name_the_right_methods() {
        let last = |what| *plan(what).last().unwrap();
        for (what, name) in [(System::Sleep, "Suspend"), (System::Restart, "Reboot"), (System::ShutDown, "PowerOff")] {
            let Request { bus, method: Method(service, path, interface, method), args } = last(what);
            assert_eq!(
                (bus, service, path, interface, method, args),
                (
                    Bus::System,
                    "org.freedesktop.login1",
                    "/org/freedesktop/login1",
                    "org.freedesktop.login1.Manager",
                    name,
                    Args::Bool(true)
                )
            );
        }
        assert_eq!(plan(System::LogOut)[0].method.3, "Logout");
        assert!(
            plan(System::Lock).iter().all(|r| r.bus == Bus::Session && r.method.3 == "Lock" && r.args == Args::None)
        );
        assert!(plan(System::Mute).is_empty());
    }

    #[test]
    fn sleep_is_refused_when_the_machine_cannot() {
        assert!(can("yes").is_ok() && can("challenge").is_ok());
        assert!(matches!(can("na"), Err(Failure::Unsupported(_))));
        assert!(matches!(can("no"), Err(Failure::Permission(_))));
    }
}
