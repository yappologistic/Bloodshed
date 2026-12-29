//! Tells the app that installed apps changed. The thread sleeps in the kernel until then.

use super::env::Env;
use crate::{Failure, Result, Watch};
use rustix::event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll};
use rustix::fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags};
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::Arc;

struct Stop(Arc<OwnedFd>);
impl Drop for Stop {
    fn drop(&mut self) {
        _ = rustix::io::write(&*self.0, &1u64.to_ne_bytes());
    }
}

/// Installers write many files in a row. One call is enough for all of them.
const QUIET: Timespec = Timespec { tv_sec: 0, tv_nsec: 500_000_000 };

pub fn apps(env: &Env, changed: Box<dyn Fn() + Send>) -> Result<Watch> {
    let fail = |e: rustix::io::Errno| Failure::Failed(format!("Could not watch for new apps: {e}"));
    let dirs: Vec<PathBuf> = env.data_dirs.iter().map(|d| d.join("applications")).collect();
    let notify = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK).map_err(fail)?;
    let stop = Arc::new(eventfd(0, EventfdFlags::CLOEXEC).map_err(fail)?);
    let stopped = stop.clone();
    add(&notify, &dirs);
    std::thread::Builder::new()
        .name("app-watch".into())
        .stack_size(128 * 1024)
        .spawn(move || {
            let mut pending = false;
            loop {
                let mut fds = [PollFd::new(&notify, PollFlags::IN), PollFd::new(&*stopped, PollFlags::IN)];
                let quiet = pending.then_some(&QUIET);
                match poll(&mut fds, quiet) {
                    Err(rustix::io::Errno::INTR) => continue,
                    Err(_) => return,
                    Ok(_) if !fds[1].revents().is_empty() => return,
                    Ok(0) => {
                        pending = false;
                        // A folder may have appeared, or been replaced by a new one.
                        add(&notify, &dirs);
                        changed();
                    }
                    Ok(_) => pending |= relevant(&notify),
                }
            }
        })
        .map_err(|e| Failure::Failed(e.to_string()))?;
    Ok(Watch::new(Stop(stop)))
}

/// Watches each folder and the folders inside it, or for a missing one the nearest that exists.
/// Adding a watch twice changes nothing.
fn add(notify: &OwnedFd, dirs: &[PathBuf]) {
    let flags =
        WatchFlags::CLOSE_WRITE | WatchFlags::MOVE | WatchFlags::CREATE | WatchFlags::DELETE | WatchFlags::ONLYDIR;
    for dir in dirs {
        if let Some(dir) = dir.ancestors().take(3).find(|d| d.is_dir()) {
            _ = inotify::add_watch(notify, dir, flags);
        }
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                _ = inotify::add_watch(notify, entry.path(), flags);
            }
        }
    }
}

/// Empties the queue. Caches that package tools rewrite beside the entries do not count.
fn relevant(notify: &OwnedFd) -> bool {
    let mut buffer = [MaybeUninit::uninit(); 4096];
    let mut reader = inotify::Reader::new(notify, &mut buffer);
    let mut found = false;
    while let Ok(event) = reader.next() {
        let name = event.file_name().map(|n| n.to_bytes()).unwrap_or_default();
        found |= name.ends_with(b".desktop")
            || name == b"applications"
            || event.events().intersects(ReadFlags::ISDIR | ReadFlags::QUEUE_OVERFLOW);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn changes_are_told_once_and_stop_with_the_watch() {
        let home = tempfile::tempdir().unwrap();
        let env = Env::from(|name| match name {
            "HOME" => Some(home.path().into()),
            "XDG_DATA_DIRS" => Some(home.path().join("usr").into()),
            _ => None,
        });
        std::fs::create_dir_all(home.path().join(".local/share")).unwrap();
        let (tx, rx) = mpsc::channel();
        let watch = apps(&env, Box::new(move || _ = tx.send(()))).unwrap();
        let told = || rx.recv_timeout(Duration::from_secs(3)).is_ok();
        let silent = || rx.recv_timeout(Duration::from_millis(900)).is_err();

        // The folder does not exist yet: creating it counts, and it is watched from then on.
        let apps = home.path().join(".local/share/applications");
        std::fs::create_dir(&apps).unwrap();
        assert!(told());
        for name in ["a", "b", "c"] {
            std::fs::write(apps.join(format!("{name}.desktop")), "[Desktop Entry]\n").unwrap();
        }
        assert!(told());
        assert!(silent(), "three files are one change");
        std::fs::write(apps.join("mimeinfo.cache"), "x").unwrap();
        assert!(silent(), "caches are not apps");
        std::fs::remove_file(apps.join("a.desktop")).unwrap();
        assert!(told());
        drop(watch);
        std::fs::remove_file(apps.join("b.desktop")).unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_err());
    }
}
