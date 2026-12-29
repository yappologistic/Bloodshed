//! macOS 15 and later.

mod apps;
mod capture;
mod process;
mod system;
mod windows;

use crate::*;
use objc2::rc::autoreleasepool;
use objc2_core_graphics::CGEvent;
use std::sync::Mutex;

pub fn platform() -> Box<dyn Platform> {
    // `home_dir` falls back to the user database, so this holds outside a login session too.
    Box::new(Mac { home: std::env::home_dir().unwrap_or_else(|| "/".into()), awake: Mutex::default() })
}

struct Mac {
    home: PathBuf,
    awake: Mutex<Option<system::Awake>>,
}

// Calls come from a worker thread, which has no pool of its own, so each one brings its own.
impl Platform for Mac {
    fn paths(&self) -> Paths {
        let library = self.home.join("Library");
        let support = library.join("Application Support/Bloodshed");
        Paths { config: support.clone(), data: support, cache: library.join("Caches/Bloodshed") }
    }

    fn apps(&self) -> Result<Vec<Record>> {
        Ok(autoreleasepool(|_| apps::list(&self.home)))
    }
    fn watch_apps(&self, changed: Box<dyn Fn() + Send>) -> Result<Watch> {
        apps::watch(&self.home, changed)
    }
    fn file_roots(&self) -> Vec<PathBuf> {
        // On disk these keep their English names in every language.
        ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Movies"]
            .iter()
            .map(|n| self.home.join(n))
            .filter(|p| p.is_dir())
            .collect()
    }

    fn launch_app(&self, key: &str) -> Result<()> {
        autoreleasepool(|_| apps::launch(key))
    }
    fn open_path(&self, path: &str) -> Result<()> {
        autoreleasepool(|_| apps::open_path(path))
    }
    fn open_url(&self, url: &str) -> Result<()> {
        autoreleasepool(|_| apps::open_url(url))
    }
    fn reveal(&self, path: &str) -> Result<()> {
        autoreleasepool(|_| apps::reveal(path))
    }

    fn windows(&self) -> Result<Vec<Record>> {
        autoreleasepool(|_| windows::list())
    }
    fn active_window(&self) -> Result<Option<Record>> {
        autoreleasepool(|_| windows::active())
    }
    fn window_frame(&self, key: &str) -> Result<Rect> {
        autoreleasepool(|_| windows::frame(key))
    }
    fn focus_window(&self, key: &str) -> Result<()> {
        autoreleasepool(|_| windows::focus(key))
    }
    fn move_window(&self, key: &str, to: Rect) -> Result<()> {
        autoreleasepool(|_| windows::place(key, to))
    }
    fn set_always_on_top(&self, _: &str, _: bool) -> Result<()> {
        Err(Failure::Unsupported("macOS does not let one app keep another app's window on top.".into()))
    }

    fn displays(&self) -> Result<Vec<Display>> {
        autoreleasepool(|_| windows::displays())
    }
    fn pointer(&self) -> Result<(i64, i64)> {
        let event =
            CGEvent::new(None).ok_or_else(|| Failure::Failed("macOS did not say where the pointer is.".into()))?;
        let at = CGEvent::location(Some(&event));
        Ok((at.x.floor() as i64, at.y.floor() as i64))
    }

    fn processes(&self) -> Result<Vec<Record>> {
        process::list()
    }
    fn kill(&self, pid: i64, force: bool) -> Result<()> {
        process::kill(pid, force)
    }
    fn system(&self, what: System) -> Result<()> {
        autoreleasepool(|_| system::perform(what))
    }
    fn paste(&self) -> Result<()> {
        autoreleasepool(|_| system::paste())
    }
    fn keep_awake(&self, on: bool) -> Result<()> {
        let mut awake = self.awake.lock().unwrap();
        match (on, awake.is_some()) {
            (true, false) => *awake = Some(system::Awake::start()?),
            (false, _) => *awake = None,
            _ => {}
        }
        Ok(())
    }

    fn capture(&self, area: Option<Rect>) -> Result<Bitmap> {
        autoreleasepool(|_| capture::capture(area))
    }

    fn has_access(&self, what: Access) -> bool {
        match what {
            Access::Control => windows::trusted(),
            Access::Screen => capture::allowed(),
        }
    }
    fn request_access(&self, what: Access) -> Result<()> {
        match what {
            Access::Control => windows::ask_for_trust(),
            Access::Screen => capture::ask(),
        }
        Ok(())
    }
}
