//! Windows 10 and 11.
//!
//! Every coordinate is a physical pixel on the virtual screen, whatever the process declared.
//! A window's key is its handle in hexadecimal, a process's its id, an app's the path of its Start
//! Menu shortcut or `shell:AppsFolder\` and its id.

mod apps;
mod icons;
mod process;
mod screen;
mod system;
mod util;
mod watch;
mod window;

use crate::*;
use ::windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_LocalAppData, FOLDERID_Music, FOLDERID_Pictures,
    FOLDERID_Profile, FOLDERID_RoamingAppData, FOLDERID_Videos,
};
use util::folder;

pub use window::welcome;

pub fn platform() -> Box<dyn Platform> {
    Box::new(Windows::default())
}

/// The suite also runs on Wine, which leaves a few calls out.
#[cfg(test)]
fn is_wine() -> bool {
    std::path::Path::new(r"C:\windows\system32\winecfg.exe").exists()
}

#[derive(Default)]
struct Windows {
    awake: system::Awake,
}

impl Windows {
    fn icons(&self) -> PathBuf {
        self.paths().cache.join("icons")
    }
}

impl Platform for Windows {
    fn paths(&self) -> Paths {
        let home = || folder(&FOLDERID_Profile).unwrap_or_else(std::env::temp_dir);
        let local = folder(&FOLDERID_LocalAppData).unwrap_or_else(|| home().join(r"AppData\Local"));
        let roaming = folder(&FOLDERID_RoamingAppData).unwrap_or_else(|| home().join(r"AppData\Roaming"));
        Paths {
            config: roaming.join("Bloodshed"),
            data: local.join("Bloodshed").join("data"),
            cache: local.join("Bloodshed").join("cache"),
        }
    }

    fn apps(&self) -> Result<Vec<Record>> {
        apps::list(&self.icons())
    }

    fn file_roots(&self) -> Vec<PathBuf> {
        let mut roots: Vec<PathBuf> = [
            &FOLDERID_Desktop,
            &FOLDERID_Documents,
            &FOLDERID_Downloads,
            &FOLDERID_Pictures,
            &FOLDERID_Music,
            &FOLDERID_Videos,
        ]
        .into_iter()
        .filter_map(folder)
        .filter(|p| p.is_dir())
        .collect();
        // Folders moved to a synced drive can end up being the same one, or inside each other.
        roots.sort();
        roots.dedup_by(|b, a| b.starts_with(a));
        roots
    }

    fn launch_app(&self, key: &str) -> Result<()> {
        apps::launch(key)
    }
    fn open_path(&self, path: &str) -> Result<()> {
        apps::open_path(path)
    }
    fn open_url(&self, url: &str) -> Result<()> {
        apps::open_url(url)
    }
    fn reveal(&self, path: &str) -> Result<()> {
        apps::reveal(path)
    }

    fn windows(&self) -> Result<Vec<Record>> {
        window::list(&self.icons())
    }
    /// While Bloodshed is open this is the window behind it, which is the one the user means.
    fn active_window(&self) -> Result<Option<Record>> {
        window::active(&self.icons())
    }
    fn window_frame(&self, key: &str) -> Result<Rect> {
        window::frame(key)
    }
    fn focus_window(&self, key: &str) -> Result<()> {
        window::focus(key)
    }
    fn move_window(&self, key: &str, to: Rect) -> Result<()> {
        window::place(key, to)
    }
    fn set_always_on_top(&self, key: &str, on: bool) -> Result<()> {
        window::set_on_top(key, on)
    }
    fn displays(&self) -> Result<Vec<Display>> {
        window::displays()
    }

    fn processes(&self) -> Result<Vec<Record>> {
        process::list(&self.icons())
    }
    fn kill(&self, pid: i64, force: bool) -> Result<()> {
        process::kill(pid, force)
    }

    fn system(&self, what: System) -> Result<()> {
        system::run(what)
    }
    fn keep_awake(&self, on: bool) -> Result<()> {
        self.awake.set(on)
    }

    fn paste(&self, back: u32) -> Result<()> {
        screen::paste(back)
    }
    fn capture(&self, area: Option<Rect>) -> Result<Bitmap> {
        screen::capture(area)
    }
    fn pointer(&self) -> Result<(i64, i64)> {
        screen::pointer()
    }

    fn watch_apps(&self, changed: Box<dyn Fn() + Send>) -> Result<Watch> {
        watch::apps(changed)
    }
    /// Windows has no switch for either. What it does refuse, administrator windows, depends on the
    /// window, so those calls answer with [`Failure::Permission`] themselves.
    fn has_access(&self, _what: Access) -> bool {
        true
    }
}
