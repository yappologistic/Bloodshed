//! One trait, three implementations. Every call reports honestly: an OS that forbids something
//! returns [`Unsupported`](Failure::Unsupported) with a reason the user can act on.

use bloodshed_engine::{Record, Rect};
use std::path::PathBuf;

pub mod secret;
mod shared;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
use linux as os;
#[cfg(target_os = "macos")]
use macos as os;
#[cfg(target_os = "windows")]
use windows as os;

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// This OS, session or compositor has no way to do it. The text says why.
    Unsupported(String),
    /// The user has to grant something first, such as Accessibility on macOS.
    Permission(String),
    Failed(String),
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::Unsupported(m) | Self::Permission(m) | Self::Failed(m)) = self;
        f.write_str(m)
    }
}
impl std::error::Error for Failure {}
pub type Result<T> = std::result::Result<T, Failure>;

/// The app sets [`DRIVER_VARIABLES`] to this file, which does not exist, so that drawing on the
/// processor loads no graphics driver. Whatever the platform starts is kept from inheriting it.
pub const NO_DRIVER: &str = "/nonexistent/bloodshed-draws-on-the-processor.json";
pub const DRIVER_VARIABLES: [&str; 2] = ["VK_DRIVER_FILES", "VK_ICD_FILENAMES"];

/// Gives a program we are about to start the user's own environment, without what our start put in.
pub fn clean(command: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(target_os = "linux")]
    linux::env::clean(command);
    command
}

/// Takes a global hotkey, spelled as in `ctrl+shift+space`, until the [`Hotkey`] is dropped. What is
/// typed after it waits until our window has the focus, for two seconds at most. `run` is called
/// on a thread of its own and must return at once. Only X11 has this; elsewhere it is unsupported.
#[cfg(target_os = "linux")]
pub use linux::{Hotkey, gnome_key, hotkey};

/// Decides how our own window reaches the screen, before anything is there to show it. On GNOME with
/// Wayland it goes through X11, unless `BLOODSHED_BACKEND` is `wayland`. The session stays what it is
/// for everything else, and so does the environment of what we start.
///
/// # Safety
/// Call it first in `main`: no other thread may exist yet.
pub unsafe fn choose_window() {
    #[cfg(target_os = "linux")]
    // SAFETY: the caller's word.
    unsafe {
        linux::choose_window();
    }
}

/// Whether a hotkey that the toolkit takes would be heard whatever window is in front. Ask before
/// using it: on X11 inside a Wayland desktop the toolkit says yes and hears nothing.
pub fn hears_hotkeys() -> Result<()> {
    #[cfg(target_os = "linux")]
    return linux::hears_hotkeys();
    #[cfg(not(target_os = "linux"))]
    Ok(())
}

/// Gives our window that is just opening the keyboard, with all that is typed from now on, where the
/// toolkit waits too long: on X11 and Windows. On X11 it also hangs the window `top` below the upper
/// edge of the display the pointer is on. It may take two seconds, so give it a thread of its own.
pub fn welcome(top: f64) {
    #[cfg(target_os = "linux")]
    linux::welcome(Some(top));
    #[cfg(not(target_os = "linux"))]
    let _ = top;
    #[cfg(windows)]
    windows::welcome();
}

/// The same for our window that is already open, which stays where it is. A window of another program
/// that closes above it gives the keyboard to nobody under some X11 window managers.
pub fn claim_keyboard() {
    #[cfg(target_os = "linux")]
    linux::welcome(None);
}

/// Moves the window of ours that opens next, `to` in size, to `to`: an X11 window manager may put it on
/// another display. It waits for the window, so give it a thread of its own.
#[cfg(target_os = "linux")]
pub fn place_next(to: Rect) {
    linux::place_next(to);
}

/// Keeps our window from appearing as a black box before its first picture, which X11 does without a
/// compositor. Call it while the window exists and has not been shown.
pub fn show_nothing_undrawn() -> Result<()> {
    #[cfg(target_os = "linux")]
    return linux::show_nothing_undrawn();
    #[cfg(not(target_os = "linux"))]
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Lock,
    Sleep,
    Restart,
    ShutDown,
    LogOut,
    EmptyTrash,
    VolumeUp,
    VolumeDown,
    Mute,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    pub id: String,
    pub frame: Rect,
    pub work_area: Rect,
    /// Physical pixels to a unit of our own windows.
    pub scale: f64,
    /// How much of `frame` such a unit covers: `scale` where frames count physical pixels, and 1 where
    /// the system has divided them by it already.
    pub unit: f64,
    pub primary: bool,
}

/// RGBA8, straight alpha, rows top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paths {
    pub config: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
}

/// Bits a platform sets in [`Record::flags`].
pub mod flag {
    /// The window that has the keyboard.
    pub const ACTIVE: u32 = 1;
    pub const MINIMIZED: u32 = 2;
    pub const ON_TOP: u32 = 4;
    /// An extra entry of an app, such as "New Private Window". Its key works with `launch_app`.
    pub const ACTION: u32 = 8;
    /// The process belongs to someone else, so `kill` will refuse it.
    pub const FOREIGN: u32 = 16;
}

/// What the user can grant on systems that guard these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Moving windows and sending the paste shortcut.
    Control,
    /// Reading the screen, and on macOS other apps' window titles.
    Screen,
}

/// Runs until dropped.
pub struct Watch {
    _stop: Box<dyn std::any::Any + Send>,
}
impl Watch {
    #[allow(dead_code, reason = "not every system reports app changes")]
    pub(crate) fn new(stop: impl std::any::Any + Send) -> Self {
        Self { _stop: Box::new(stop) }
    }
}

/// Blocking calls. Run them off the UI thread.
///
/// Records: a window's `stamp` is its place in the stack (higher is nearer the front), a process's
/// is its memory in bytes, an app's is when it was installed or last updated, in Unix seconds.
/// Rectangles and points share the units and origin of [`Display::frame`], y pointing down.
pub trait Platform: Send + Sync {
    fn paths(&self) -> Paths;
    fn apps(&self) -> Result<Vec<Record>>;
    /// Folders worth indexing by default.
    fn file_roots(&self) -> Vec<PathBuf>;
    fn launch_app(&self, key: &str) -> Result<()>;
    fn open_path(&self, path: &str) -> Result<()>;
    fn open_url(&self, url: &str) -> Result<()>;
    fn reveal(&self, path: &str) -> Result<()>;
    fn windows(&self) -> Result<Vec<Record>>;
    fn active_window(&self) -> Result<Option<Record>>;
    fn window_frame(&self, key: &str) -> Result<Rect>;
    fn focus_window(&self, key: &str) -> Result<()>;
    fn move_window(&self, key: &str, to: Rect) -> Result<()>;
    fn set_always_on_top(&self, key: &str, on: bool) -> Result<()>;
    fn displays(&self) -> Result<Vec<Display>>;
    fn processes(&self) -> Result<Vec<Record>>;
    fn kill(&self, pid: i64, force: bool) -> Result<()>;
    /// Most systems act without a question, so asking before a restart, shutdown or log out is up to the caller.
    fn system(&self, what: System) -> Result<()>;
    /// Sends the paste shortcut to the app that had focus before Bloodshed opened, then Left `back`
    /// times, for text that wants the cursor somewhere before its end.
    fn paste(&self, back: u32) -> Result<()>;
    fn keep_awake(&self, on: bool) -> Result<()>;
    /// `None` captures every display.
    fn capture(&self, area: Option<Rect>) -> Result<Bitmap>;
    fn pointer(&self) -> Result<(i64, i64)>;

    /// Calls back, from another thread, a moment after apps were installed, removed or changed.
    fn watch_apps(&self, _changed: Box<dyn Fn() + Send>) -> Result<Watch> {
        Err(Failure::Unsupported("This system does not report app changes.".into()))
    }
    /// A Wayland activation token from the key press being handled. The next launch hands it to the
    /// new app so it may take focus. Other systems ignore it.
    fn set_activation_token(&self, _token: Option<String>) {}
    /// Whether the calls behind `what` will work without asking the user first.
    fn has_access(&self, _what: Access) -> bool {
        true
    }
    /// Shows the system's own prompt, or its settings page. The answer may come later.
    fn request_access(&self, _what: Access) -> Result<()> {
        Ok(())
    }
}

/// The platform this build runs on.
pub fn current() -> Box<dyn Platform> {
    os::platform()
}
