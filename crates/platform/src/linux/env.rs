//! Where things live and what kind of session this is, read once from the environment.

use crate::{DRIVER_VARIABLES, NO_DRIVER};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Where `WAYLAND_DISPLAY` waits while our own window goes through X11.
const ASIDE: &str = "BLOODSHED_WAYLAND_DISPLAY";
/// The user's way out: with `wayland` in it, our window stays off X11.
const BACKEND: &str = "BLOODSHED_BACKEND";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    X11,
    Sway,
    Hyprland,
    KWin,
    Gnome,
    /// Some other Wayland compositor. What it can do depends on the protocols it offers.
    Wayland,
    /// No display at all, such as an SSH login.
    Headless,
}
impl Session {
    /// Its displays are measured in physical pixels. Every other session divides by the scale first.
    pub fn counts_pixels(self) -> bool {
        self == Self::X11
    }
}

#[derive(Clone, Debug)]
pub struct Env {
    pub home: PathBuf,
    pub config: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
    /// The user's data folder first, then the system's, then where Flatpak and Snap export.
    pub data_dirs: Vec<PathBuf>,
    pub runtime: Option<PathBuf>,
    pub path: Vec<PathBuf>,
    /// `XDG_CURRENT_DESKTOP`, in order.
    pub desktops: Vec<String>,
    /// Locale suffixes to try on a localised key, best first. Empty means the plain key.
    pub locales: Vec<String>,
    pub terminal: Option<String>,
    pub session: Session,
    /// The compositor's socket, also while our own window keeps clear of it.
    pub wayland: Option<OsString>,
    /// Whether our own window is one of X11's, which says nothing about anybody else's.
    pub x11_window: bool,
    pub sway: Option<PathBuf>,
    pub hyprland: Option<String>,
}

impl Env {
    pub fn read() -> Self {
        Self::from(|name| std::env::var_os(name))
    }

    pub fn from(var: impl Fn(&str) -> Option<OsString>) -> Self {
        let text = |name: &str| var(name).and_then(|v| v.into_string().ok()).filter(|v| !v.is_empty());
        // The base directory specification says to ignore relative paths.
        let dir = |name: &str| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
        let dirs = |name: &str| -> Vec<PathBuf> {
            var(name).map(|v| std::env::split_paths(&v).filter(|p| p.is_absolute()).collect()).unwrap_or_default()
        };
        let home =
            dir("HOME").or_else(|| std::env::home_dir().filter(|p| p.is_absolute())).unwrap_or_else(|| "/".into());
        let data = dir("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"));
        let mut data_dirs = vec![data.clone()];
        let system = dirs("XDG_DATA_DIRS");
        if system.is_empty() {
            data_dirs.extend(["/usr/local/share".into(), "/usr/share".into()]);
        }
        // Login scripts add the last three, but not for everything that starts with the session.
        let exports = [
            home.join(".local/share/flatpak/exports/share"),
            "/var/lib/flatpak/exports/share".into(),
            "/var/lib/snapd/desktop".into(),
        ];
        for dir in system.into_iter().chain(exports) {
            let dir: PathBuf = dir.components().collect();
            if !data_dirs.contains(&dir) {
                data_dirs.push(dir);
            }
        }
        let desktops: Vec<String> = text("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .split(':')
            .filter(|d| !d.is_empty())
            .map(Into::into)
            .collect();
        let is = |name: &str| desktops.iter().any(|d| d.eq_ignore_ascii_case(name));
        let sway = dir("SWAYSOCK");
        let hyprland = text("HYPRLAND_INSTANCE_SIGNATURE");
        let given = |name: &str| var(name).filter(|v| !v.is_empty());
        let native = given("WAYLAND_DISPLAY");
        let x11_window = native.is_none() && text("DISPLAY").is_some();
        let wayland = native.or_else(|| given(ASIDE));
        let session = if wayland.is_some() {
            if sway.is_some() {
                Session::Sway
            } else if hyprland.is_some() {
                Session::Hyprland
            } else if is("KDE") {
                Session::KWin
            } else if is("GNOME") {
                Session::Gnome
            } else {
                Session::Wayland
            }
        } else if text("DISPLAY").is_some() {
            Session::X11
        } else {
            Session::Headless
        };
        Self {
            config: dir("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")),
            cache: dir("XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache")),
            runtime: dir("XDG_RUNTIME_DIR"),
            path: dirs("PATH"),
            locales: locales(text("LANGUAGE"), text("LC_ALL").or_else(|| text("LC_MESSAGES")).or_else(|| text("LANG"))),
            terminal: text("TERMINAL"),
            home,
            data,
            data_dirs,
            desktops,
            session,
            wayland,
            x11_window,
            sway,
            hyprland,
        }
    }

    /// Finds a program the way a shell would: by path, or by name on `PATH`.
    pub fn find(&self, program: &str) -> Option<PathBuf> {
        if program.is_empty() {
            return None;
        }
        if program.contains('/') {
            let path = PathBuf::from(program);
            return (path.is_absolute() && runnable(&path)).then_some(path);
        }
        self.path.iter().map(|dir| dir.join(program)).find(|p| runnable(p))
    }

    /// The user's own folders: what `xdg-user-dirs` recorded, else the usual English names.
    pub fn user_folders(&self) -> Vec<PathBuf> {
        let recorded = std::fs::read_to_string(self.config.join("user-dirs.dirs")).unwrap_or_default();
        let mut found = Vec::new();
        for (key, usual) in [
            ("DESKTOP", "Desktop"),
            ("DOCUMENTS", "Documents"),
            ("DOWNLOAD", "Downloads"),
            ("PICTURES", "Pictures"),
            ("MUSIC", "Music"),
            ("VIDEOS", "Videos"),
        ] {
            let path = recorded_folder(&recorded, key, &self.home).unwrap_or_else(|| self.home.join(usual));
            // Pointing a folder at the home directory is how the user turns it off.
            if path != self.home && path.is_dir() && !found.contains(&path) {
                found.push(path);
            }
        }
        found
    }
}

/// GNOME lets a window of Wayland's own neither say where it goes, nor stay on top, nor see what is
/// copied while it is hidden. One of X11's may do all that, so ours is one there, if X11 answers.
///
/// # Safety
/// No other thread may exist yet, because this changes the environment.
pub unsafe fn choose_window(x11_answers: impl FnOnce() -> bool) {
    let env = Env::read();
    let Some(wayland) = env.wayland else { return };
    if env.session != Session::Gnome || env.x11_window || std::env::var_os(BACKEND).is_some_and(|v| v == "wayland") {
        return;
    }
    if std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty()) && x11_answers() {
        // SAFETY: the caller sees to it.
        unsafe {
            std::env::set_var(ASIDE, wayland);
            std::env::remove_var("WAYLAND_DISPLAY");
        }
    }
}

/// A command in the user's own environment. Everything we start has to be made here.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    clean(&mut command);
    command
}

/// Takes back what our own start put into the environment.
pub fn clean(command: &mut Command) {
    for (name, value) in undo(|name| std::env::var_os(name)) {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
}

/// What to set, or to remove, so that nothing of ours is left.
fn undo(var: impl Fn(&str) -> Option<OsString>) -> impl Iterator<Item = (&'static str, Option<OsString>)> {
    // We hid the graphics drivers from ourselves. A value the user set is theirs, and stays.
    let drivers = DRIVER_VARIABLES.into_iter().filter(|name| var(name).is_some_and(|value| value == NO_DRIVER));
    let drivers: Vec<_> = drivers.collect();
    // An AppImage tells its program where it is, which confuses others that look for the same.
    let image: &[_] = if var("APPDIR").is_some() { &["APPDIR", "APPIMAGE", "ARGV0", "OWD"] } else { &[] };
    // Good for one start, which was ours.
    let token = ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"];
    let wayland = var(ASIDE).map(|value| ("WAYLAND_DISPLAY", Some(value)));
    let gone = drivers.into_iter().chain(image.iter().copied()).chain(token).chain([ASIDE]);
    gone.map(|name| (name, None)).chain(wayland)
}

fn runnable(path: &Path) -> bool {
    path.is_file() && rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_ok()
}

fn recorded_folder(text: &str, key: &str, home: &Path) -> Option<PathBuf> {
    let name = format!("XDG_{key}_DIR");
    let value = text.lines().rev().find_map(|line| line.trim().strip_prefix(&name)?.trim_start().strip_prefix('='))?;
    let value = value.trim().trim_matches('"');
    let mut plain = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        plain.extend(if c == '\\' { chars.next() } else { Some(c) });
    }
    let path = match plain.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_matches('/')),
        None => PathBuf::from(plain.trim_end_matches('/')),
    };
    // `join("")` leaves a trailing slash; comparing against home needs the plain form.
    path.is_absolute().then(|| path.components().collect())
}

/// The order the desktop entry specification gives, for every language the user listed.
fn locales(language: Option<String>, locale: Option<String>) -> Vec<String> {
    let Some(locale) = locale.filter(|l| !matches!(l.split('.').next(), Some("C" | "POSIX"))) else { return vec![] };
    let mut out: Vec<String> = Vec::new();
    for one in language.iter().flat_map(|l| l.split(':')).filter(|l| !l.is_empty()).chain([locale.as_str()]) {
        let (rest, modifier) = one.split_once('@').map_or((one, None), |(r, m)| (r, Some(m)));
        let rest = rest.split('.').next().unwrap_or(rest);
        let lang = rest.split('_').next().unwrap_or(rest);
        for base in [rest, lang] {
            for key in modifier.map(|m| format!("{base}@{m}")).into_iter().chain([base.to_owned()]) {
                if !out.contains(&key) {
                    out.push(key);
                }
            }
        }
        // Later languages must not beat the untranslated text when that text is this language.
        if lang == "en" {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> Env {
        Env::from(|name| pairs.iter().find(|(k, _)| *k == name).map(|(_, v)| v.into()))
    }

    #[test]
    fn base_folders_follow_the_specification() {
        let e = env(&[
            ("HOME", "/home/ada"),
            ("XDG_CONFIG_HOME", "relative/is/ignored"),
            ("XDG_CACHE_HOME", "/fast/cache"),
        ]);
        assert_eq!(e.config, Path::new("/home/ada/.config"));
        assert_eq!(e.cache, Path::new("/fast/cache"));
        assert_eq!(
            e.data_dirs[..3],
            [PathBuf::from("/home/ada/.local/share"), "/usr/local/share".into(), "/usr/share".into()]
        );
        assert!(e.data_dirs.contains(&"/var/lib/snapd/desktop".into()));
        assert!(e.data_dirs.contains(&"/var/lib/flatpak/exports/share".into()));
    }

    #[test]
    fn whatever_the_environment_a_child_gets_the_users_own() {
        use std::collections::BTreeMap;
        use std::os::unix::ffi::OsStringExt;
        type Vars = BTreeMap<&'static str, OsString>;
        const IMAGE: [&str; 4] = ["APPDIR", "APPIMAGE", "ARGV0", "OWD"];
        const TOKEN: [&str; 2] = ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"];
        // Every way of starting us, with every choice of what the user had set before.
        let names =
            [DRIVER_VARIABLES[0], DRIVER_VARIABLES[1], "OWD", "ARGV0", "LD_LIBRARY_PATH", "HOME", "WAYLAND_DISPLAY"];
        for case in 0..1u32 << (names.len() + 4) {
            let on = |bit: usize| case >> bit & 1 == 1;
            let (appimage, token, hides, through_x11) = (on(7), on(8), on(9), on(10));
            let odd = OsString::from_vec(vec![b'/', 0xff, b' ', b'=', case as u8 | 1]);
            let own = |(i, name): (usize, &'static str)| {
                (on(i) && !(appimage && IMAGE.contains(&name))).then(|| (name, odd.clone()))
            };
            let user: Vars = names.into_iter().enumerate().filter_map(own).collect();
            let mut running = user.clone();
            if token {
                running.extend(TOKEN.map(|name| (name, "from-the-desktop".into())));
            }
            if appimage {
                running.extend(IMAGE.map(|name| (name, "/tmp/.mount_blood".into())));
            }
            if hides && !DRIVER_VARIABLES.iter().any(|name| running.contains_key(name)) {
                running.extend(DRIVER_VARIABLES.map(|name| (name, NO_DRIVER.into())));
            }
            if through_x11 && let Some(display) = running.remove("WAYLAND_DISPLAY") {
                running.insert(ASIDE, display);
            }
            let mut child = running.clone();
            for (name, value) in undo(|name| running.get(name).cloned()) {
                match value {
                    Some(value) => child.insert(name, value),
                    None => child.remove(name),
                };
            }
            assert_eq!(child, user, "started with {running:?}");
        }
    }

    #[test]
    fn exports_already_listed_are_not_scanned_twice() {
        let e = env(&[("HOME", "/h"), ("XDG_DATA_DIRS", "/var/lib/flatpak/exports/share/:/usr/share")]);
        assert_eq!(e.data_dirs.iter().filter(|d| d.starts_with("/var/lib/flatpak")).count(), 1);
    }

    #[test]
    fn locales_fall_back_in_order() {
        let of = |language: &str, locale: &str| {
            locales(Some(language.into()).filter(|l: &String| !l.is_empty()), Some(locale.into()))
        };
        assert_eq!(of("", "sr_RS.UTF-8@latin"), ["sr_RS@latin", "sr_RS", "sr@latin", "sr"]);
        assert_eq!(of("de_AT:fr", "de_AT.UTF-8"), ["de_AT", "de", "fr"]);
        assert_eq!(of("en_GB:de", "en_GB.UTF-8"), ["en_GB", "en"]);
        assert!(of("de", "C.UTF-8").is_empty());
    }

    #[test]
    fn sessions_are_told_apart() {
        let of = |pairs: &[(&str, &str)]| env(pairs).session;
        assert_eq!(of(&[("DISPLAY", ":0")]), Session::X11);
        assert_eq!(
            of(&[("DISPLAY", ":0"), ("WAYLAND_DISPLAY", "wayland-0"), ("XDG_CURRENT_DESKTOP", "ubuntu:GNOME")]),
            Session::Gnome
        );
        assert_eq!(of(&[("WAYLAND_DISPLAY", "wayland-0"), ("XDG_CURRENT_DESKTOP", "KDE")]), Session::KWin);
        assert_eq!(of(&[("WAYLAND_DISPLAY", "wayland-1"), ("SWAYSOCK", "/run/sway.sock")]), Session::Sway);
        assert_eq!(of(&[]), Session::Headless);

        // Our window may go through X11. The session is the same as before.
        let gnome = [("DISPLAY", ":0"), ("XDG_CURRENT_DESKTOP", "GNOME")];
        let native = env(&[&gnome[..], &[("WAYLAND_DISPLAY", "wayland-0")]].concat());
        let through = env(&[&gnome[..], &[(ASIDE, "wayland-0")]].concat());
        assert_eq!((native.session, native.x11_window), (Session::Gnome, false));
        assert_eq!((through.session, through.x11_window), (Session::Gnome, true));
        assert_eq!(native.wayland, through.wayland);
        assert!(!through.session.counts_pixels(), "GNOME still says how large its displays are");
        assert!(of(&[("DISPLAY", ":0")]).counts_pixels());
        for desktop in ["ubuntu:GNOME", "KDE", "COSMIC"] {
            let wayland = of(&[("DISPLAY", ":0"), ("WAYLAND_DISPLAY", "wayland-0"), ("XDG_CURRENT_DESKTOP", desktop)]);
            assert!(!wayland.counts_pixels(), "{desktop}");
        }
    }

    #[test]
    fn user_folders_read_the_recorded_names() {
        let home = tempfile::tempdir().unwrap();
        let at = |p: &str| home.path().join(p);
        for dir in ["Schreibtisch", "Bilder", "Music", ".config"] {
            std::fs::create_dir(at(dir)).unwrap();
        }
        std::fs::write(at(".config/user-dirs.dirs"), "# comment\nXDG_DESKTOP_DIR=\"$HOME/Schreibtisch\"\nXDG_DOWNLOAD_DIR=\"$HOME/\"\nXDG_PICTURES_DIR=\"$HOME/Bilder\"\nXDG_VIDEOS_DIR=\"/nowhere/at/all\"\n").unwrap();
        let e = env(&[("HOME", home.path().to_str().unwrap())]);
        assert_eq!(e.user_folders(), [at("Schreibtisch"), at("Bilder"), at("Music")]);
    }
}
