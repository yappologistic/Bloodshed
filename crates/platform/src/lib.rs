//! One trait, three implementations. Every call reports honestly: an OS that forbids something
//! returns [`Unsupported`](Failure::Unsupported) with a reason the user can act on.

use bloodshed_engine::{Record, Rect};
use std::path::PathBuf;

#[cfg(target_os = "linux")] mod linux;
#[cfg(target_os = "macos")] mod macos;
#[cfg(target_os = "windows")] mod windows;

#[cfg(target_os = "linux")] use linux as os;
#[cfg(target_os = "macos")] use macos as os;
#[cfg(target_os = "windows")] use windows as os;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System { Lock, Sleep, Restart, ShutDown, LogOut, EmptyTrash, VolumeUp, VolumeDown, Mute }

#[derive(Clone, Debug, PartialEq)]
pub struct Display { pub id: String, pub frame: Rect, pub work_area: Rect, pub scale: f64, pub primary: bool }

/// RGBA8, straight alpha, rows top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Bitmap { pub width: u32, pub height: u32, pub rgba: Vec<u8> }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paths { pub config: PathBuf, pub data: PathBuf, pub cache: PathBuf }

/// Blocking calls. Run them off the UI thread.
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
    fn system(&self, what: System) -> Result<()>;
    /// Sends the paste shortcut to the app that had focus before Bloodshed opened.
    fn paste(&self) -> Result<()>;
    fn keep_awake(&self, on: bool) -> Result<()>;
    /// `None` captures every display.
    fn capture(&self, area: Option<Rect>) -> Result<Bitmap>;
    fn pointer(&self) -> Result<(i64, i64)>;
}

/// The platform this build runs on.
pub fn current() -> Box<dyn Platform> { os::platform() }
