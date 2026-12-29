//! Linux. X11 has one answer for everything; Wayland has one per compositor, so window calls go to
//! whichever interface the running session offers and say so when there is none.

mod dbus;
mod desktop;
pub mod env;
mod gnome;
pub mod gnome_key;
mod hyprland;
mod kwin;
mod launch;
mod limit;
mod portal;
mod process;
mod sway;
mod system;
mod trash;
mod volume;
mod watch;
mod wayland;
mod x11;
mod x11_backdrop;

use crate::shared::{arrange, bounds, crop, front_first};
use crate::*;
use env::{Env, Session};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
pub use x11::hotkey::Hotkey;

pub fn platform() -> Box<dyn Platform> {
    Box::new(Linux::new(Env::read()))
}

/// # Safety
/// No other thread may exist yet.
pub unsafe fn choose_window() {
    // SAFETY: the caller's word. The one thread this makes watches the clock and has no use for the
    // environment.
    unsafe { env::choose_window(x11::answers) }
}

pub fn welcome(top: Option<f64>) {
    if Env::read().x11_window {
        _ = x11::welcome(top);
    }
}

pub fn place_next(to: Rect) {
    if Env::read().x11_window {
        _ = x11::place_next(to);
    }
}

pub fn show_nothing_undrawn() -> Result<()> {
    if Env::read().x11_window { x11_backdrop::clear() } else { Ok(()) }
}

pub fn hotkey(chord: &str, run: impl Fn() + Send + 'static) -> Result<Hotkey> {
    if Env::read().session != Session::X11 {
        return Err(Failure::Unsupported("Only X11 hands out hotkeys this way.".into()));
    }
    Hotkey::new(chord, run)
}

/// An X11 window of ours on somebody else's desktop would be given hotkeys that no other window lets
/// through.
pub fn hears_hotkeys() -> Result<()> {
    let env = Env::read();
    // It asks the portal first, once it knows from this that the desktop is not X11.
    let asks = || std::env::var_os("XDG_SESSION_TYPE").is_some_and(|kind| kind == "wayland");
    let portal = || portal::offers("org.freedesktop.portal.GlobalShortcuts");
    if !env.x11_window || env.session == Session::X11 || asks() && portal() {
        return Ok(());
    }
    Err(Failure::Unsupported("this desktop does not let apps set global hotkeys".into()))
}

struct Linux {
    env: Env,
    token: Mutex<Option<String>>,
    awake: Mutex<Option<system::Awake>>,
    /// Lower-case window class or program name to an app's title and icon. Filled by `apps`.
    known: Mutex<HashMap<String, (String, String)>>,
}

fn headless<T>() -> Result<T> {
    Err(Failure::Unsupported("There is no graphical session here.".into()))
}

impl Linux {
    fn new(env: Env) -> Self {
        Self { env, token: Mutex::default(), awake: Mutex::default(), known: Mutex::default() }
    }

    fn take_token(&self) -> Option<String> {
        self.token.lock().unwrap().take()
    }

    /// Remembers which app each window class and program belongs to. Every app's best name goes in
    /// before the weaker names of any, so a guess never takes a class that another app declares.
    fn learn(&self, apps: &[desktop::App]) {
        let mut known = HashMap::new();
        for strength in 0..4 {
            for app in apps {
                let Some(name) = app.names.get(strength) else { continue };
                known.entry(name.clone()).or_insert_with(|| (app.record.title.clone(), app.record.icon.clone()));
            }
        }
        *self.known.lock().unwrap() = known;
    }

    /// Gives a window or process the name and icon of the app it belongs to.
    fn dress(&self, mut records: Vec<Record>, rename: bool) -> Vec<Record> {
        if self.known.lock().unwrap().is_empty() {
            self.learn(&desktop::apps(&self.env));
        }
        let known = self.known.lock().unwrap();
        for record in &mut records {
            let Some((title, icon)) =
                known.get(&record.icon.to_lowercase()).or_else(|| known.get(&record.subtitle.to_lowercase()))
            else {
                continue;
            };
            if rename {
                record.subtitle = title.clone();
            }
            record.icon = icon.clone();
        }
        records
    }

    /// The focused window, and whether it is ours.
    fn focused(&self) -> Result<Option<(Record, bool)>> {
        match self.env.session {
            Session::X11 => Ok(x11::active_window()?.map(|w| (w, false))),
            Session::Sway => sway::Sway::connect(&self.env)?.active(),
            Session::Hyprland => hyprland::active(&self.env),
            Session::KWin => kwin::active(&self.env),
            Session::Gnome => gnome::active(),
            Session::Wayland => wayland::active(),
            Session::Headless => headless(),
        }
    }

    /// Waits for our closing window to hand the keyboard back, and returns who has it. Where that
    /// cannot be seen, a moment has to be enough.
    fn focus_returned(&self) -> Result<Option<String>> {
        let began = Instant::now();
        loop {
            match self.focused() {
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(120));
                    return Ok(None);
                }
                Ok(Some((window, false))) => return Ok(Some(window.keywords)),
                Ok(_) if began.elapsed() > Duration::from_millis(600) => {
                    return Err(Failure::Failed(
                        "No other window has the keyboard, so there is nowhere to paste.".into(),
                    ));
                }
                Ok(_) => std::thread::sleep(Duration::from_millis(15)),
            }
        }
    }
}

impl Platform for Linux {
    fn paths(&self) -> Paths {
        let e = &self.env;
        Paths { config: e.config.join("bloodshed"), data: e.data.join("bloodshed"), cache: e.cache.join("bloodshed") }
    }

    fn apps(&self) -> Result<Vec<Record>> {
        let apps = desktop::apps(&self.env);
        self.learn(&apps);
        Ok(apps.into_iter().map(|a| a.record).collect())
    }
    fn watch_apps(&self, changed: Box<dyn Fn() + Send>) -> Result<Watch> {
        watch::apps(&self.env, changed)
    }
    fn file_roots(&self) -> Vec<PathBuf> {
        self.env.user_folders()
    }

    fn launch_app(&self, key: &str) -> Result<()> {
        launch::app(&self.env, key, self.take_token())
    }
    fn open_path(&self, path: &str) -> Result<()> {
        launch::path(&self.env, path, self.take_token())
    }
    fn open_url(&self, url: &str) -> Result<()> {
        launch::url(&self.env, url, self.take_token())
    }
    fn reveal(&self, path: &str) -> Result<()> {
        launch::reveal(&self.env, path, self.take_token())
    }
    fn set_activation_token(&self, token: Option<String>) {
        *self.token.lock().unwrap() = token.filter(|t| !t.is_empty());
    }

    fn windows(&self) -> Result<Vec<Record>> {
        let all = match self.env.session {
            Session::X11 => x11::windows(),
            Session::Sway => sway::Sway::connect(&self.env)?.windows(),
            Session::Hyprland => hyprland::windows(&self.env),
            Session::KWin => kwin::windows(&self.env),
            Session::Gnome => gnome::windows(),
            Session::Wayland => wayland::windows(),
            Session::Headless => headless(),
        }?;
        Ok(self.dress(front_first(all), true))
    }
    fn active_window(&self) -> Result<Option<Record>> {
        Ok(self.focused()?.map(|(window, _)| self.dress(vec![window], true).remove(0)))
    }
    fn window_frame(&self, key: &str) -> Result<Rect> {
        match self.env.session {
            Session::X11 => x11::window_frame(key),
            Session::Sway => sway::Sway::connect(&self.env)?.frame(key),
            Session::Hyprland => hyprland::frame(&self.env, key),
            Session::KWin => kwin::frame(&self.env, key),
            Session::Gnome => gnome::frame(key),
            Session::Wayland => {
                Err(Failure::Unsupported("This Wayland desktop does not tell apps where windows are.".into()))
            }
            Session::Headless => headless(),
        }
    }
    fn focus_window(&self, key: &str) -> Result<()> {
        match self.env.session {
            Session::X11 => x11::focus(key),
            Session::Sway => sway::Sway::connect(&self.env)?.focus(key),
            Session::Hyprland => hyprland::focus(&self.env, key),
            Session::KWin => kwin::focus(&self.env, key),
            Session::Gnome => gnome::focus(key),
            Session::Wayland => wayland::focus(key),
            Session::Headless => headless(),
        }
    }
    fn move_window(&self, key: &str, to: Rect) -> Result<()> {
        match self.env.session {
            Session::X11 => x11::move_window(key, to),
            Session::Sway => sway::Sway::connect(&self.env)?.place(key, to),
            Session::Hyprland => hyprland::place(&self.env, key, to),
            Session::KWin => kwin::place(&self.env, key, to),
            Session::Gnome => gnome::place(key, to),
            Session::Wayland => {
                Err(Failure::Unsupported("This Wayland desktop does not let apps move other windows.".into()))
            }
            Session::Headless => headless(),
        }
    }
    fn set_always_on_top(&self, key: &str, on: bool) -> Result<()> {
        match self.env.session {
            Session::X11 => x11::set_always_on_top(key, on),
            Session::Sway => Err(Failure::Unsupported(
                "sway has no such setting. Its floating windows already stay above the tiled ones.".into(),
            )),
            Session::Hyprland => hyprland::set_always_on_top(&self.env, key, on),
            Session::KWin => kwin::set_always_on_top(&self.env, key, on),
            Session::Gnome => gnome::set_always_on_top(key, on),
            Session::Wayland => {
                Err(Failure::Unsupported("This Wayland desktop does not let apps keep other windows on top.".into()))
            }
            Session::Headless => headless(),
        }
    }

    fn displays(&self) -> Result<Vec<Display>> {
        arrange(match self.env.session {
            Session::X11 => x11::displays()?,
            Session::Sway => sway::Sway::connect(&self.env)?.displays()?,
            Session::Hyprland => hyprland::displays(&self.env)?,
            // Both still answer the standard protocol if their own interface fails.
            Session::KWin => kwin::displays(&self.env).or_else(|_| wayland::displays())?,
            Session::Gnome => gnome::displays(&self.env).or_else(|_| wayland::displays())?,
            Session::Wayland => wayland::displays()?,
            Session::Headless => headless()?,
        })
    }
    fn pointer(&self) -> Result<(i64, i64)> {
        match self.env.session {
            Session::X11 => x11::pointer(),
            Session::Hyprland => hyprland::pointer(&self.env),
            Session::KWin => kwin::pointer(&self.env),
            Session::Sway | Session::Gnome | Session::Wayland => {
                Err(Failure::Unsupported("This Wayland desktop does not tell apps where the pointer is.".into()))
            }
            Session::Headless => headless(),
        }
    }

    fn processes(&self) -> Result<Vec<Record>> {
        Ok(self.dress(process::list()?, false))
    }
    fn kill(&self, pid: i64, force: bool) -> Result<()> {
        process::kill(pid, force)
    }

    fn system(&self, what: System) -> Result<()> {
        match what {
            System::EmptyTrash => trash::empty(&self.env),
            System::VolumeUp | System::VolumeDown | System::Mute => volume::change(&self.env, what),
            _ => system::perform(&self.env, what),
        }
    }

    fn paste(&self, back: u32) -> Result<()> {
        match self.env.session {
            Session::X11 => x11::paste(back),
            Session::Sway | Session::Hyprland | Session::Wayland => {
                wayland::paste(self.focus_returned()?.as_deref(), back)
            }
            Session::KWin | Session::Gnome => {
                let class = self.focus_returned()?;
                portal::keys(&self.env, Some((class.is_some_and(|c| x11::is_terminal(&c)), back)))
            }
            Session::Headless => headless(),
        }
    }
    fn has_access(&self, what: Access) -> bool {
        match (self.env.session, what) {
            (Session::KWin | Session::Gnome, Access::Control) => portal::allowed(&self.env),
            _ => true,
        }
    }
    fn request_access(&self, what: Access) -> Result<()> {
        match (self.env.session, what) {
            (Session::KWin | Session::Gnome, Access::Control) => portal::keys(&self.env, None),
            // The screenshot portal asks on first use, and offers nothing else to ask with.
            (Session::KWin | Session::Gnome, Access::Screen) => portal::screenshot().map(drop),
            _ => Ok(()),
        }
    }

    fn keep_awake(&self, on: bool) -> Result<()> {
        let mut awake = self.awake.lock().unwrap();
        match (on, awake.is_some()) {
            (true, false) => *awake = Some(system::Awake::start(&self.env)?),
            (false, _) => *awake = None,
            _ => {}
        }
        Ok(())
    }

    fn capture(&self, area: Option<Rect>) -> Result<Bitmap> {
        match self.env.session {
            Session::X11 => x11::capture(area),
            Session::Headless => headless(),
            _ => {
                // GNOME and KWin keep the direct way for themselves and only offer the portal.
                let direct = !matches!(self.env.session, Session::Gnome | Session::KWin);
                if direct && let Some(picture) = wayland::capture(area)? {
                    return Ok(picture);
                }
                let whole = portal::screenshot()?;
                let Some(area) = area else { return Ok(whole) };
                let all = bounds(self.displays()?.iter().map(|d| d.frame));
                crop(whole, all, area)
            }
        }
    }
}

/// A program for a test to run. Another process writes it: were it open here, a test that starts
/// something at that moment would pass it on, and nobody can run a file that is open for writing.
#[cfg(test)]
fn program(path: &std::path::Path, text: &str) {
    let write = r#"printf %s "$2" > "$1" && chmod 755 "$1""#;
    let done = std::process::Command::new("sh").args(["-c", write, "sh"]).arg(path).arg(text).status().unwrap();
    assert!(done.success());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_display_nothing_pretends() {
        let linux = Linux::new(Env::from(|name| (name == "HOME").then(|| "/nonexistent".into())));
        for result in [
            linux.windows().err(),
            linux.paste(0).err(),
            linux.pointer().err(),
            linux.capture(None).err(),
            linux.displays().err(),
        ] {
            assert!(matches!(result, Some(Failure::Unsupported(_))), "{result:?}");
        }
    }
}
