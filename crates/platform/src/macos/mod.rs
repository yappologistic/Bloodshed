//! macOS 15 and later.

mod apps;
mod capture;
mod process;
mod server;
mod system;
mod windows;

use crate::*;
use objc2::rc::autoreleasepool;
use server::Server;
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
        autoreleasepool(|_| windows::list(Server::reach()?))
    }
    fn active_window(&self) -> Result<Option<Record>> {
        autoreleasepool(|_| windows::active(Server::reach()?))
    }
    fn window_frame(&self, key: &str) -> Result<Rect> {
        autoreleasepool(|_| windows::frame(Server::reach()?, key))
    }
    fn focus_window(&self, key: &str) -> Result<()> {
        autoreleasepool(|_| windows::focus(Server::reach()?, key))
    }
    fn move_window(&self, key: &str, to: Rect) -> Result<()> {
        autoreleasepool(|_| windows::place(Server::reach()?, key, to))
    }
    fn set_always_on_top(&self, _: &str, _: bool) -> Result<()> {
        Err(Failure::Unsupported("macOS does not let one app keep another app's window on top.".into()))
    }

    fn displays(&self) -> Result<Vec<Display>> {
        autoreleasepool(|_| windows::displays(Server::reach()?))
    }
    fn pointer(&self) -> Result<(i64, i64)> {
        windows::pointer(Server::reach()?)
    }

    fn processes(&self) -> Result<Vec<Record>> {
        process::list()
    }
    fn kill(&self, pid: i64, force: bool) -> Result<()> {
        process::kill(pid, force)
    }
    fn system(&self, what: System) -> Result<()> {
        autoreleasepool(|_| system::perform(Server::reach()?, what))
    }
    fn paste(&self, back: u32) -> Result<()> {
        autoreleasepool(|_| system::paste(Server::reach()?, back))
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
        autoreleasepool(|_| capture::capture(Server::reach()?, area))
    }

    fn has_access(&self, what: Access) -> bool {
        match what {
            Access::Control => windows::trusted(),
            Access::Screen => Server::reach().is_ok_and(capture::allowed),
        }
    }
    fn request_access(&self, what: Access) -> Result<()> {
        match what {
            Access::Control => windows::ask_for_trust(),
            Access::Screen => capture::ask(Server::reach()?),
        }
        Ok(())
    }
}
