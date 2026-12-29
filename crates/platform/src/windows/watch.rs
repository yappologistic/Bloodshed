//! Notices when apps come and go, without polling.

use super::util::{Handle, Wide, failed, folder};
use crate::{Failure, Result, Watch};
use ::windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use ::windows::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
};
use ::windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_NAME, RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW,
};
use ::windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects};
use ::windows::Win32::UI::Shell::{FOLDERID_CommonPrograms, FOLDERID_Programs};
use ::windows::core::{PCWSTR, w};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;

/// Windows lists the packages of the current user here, one key each.
const PACKAGES: PCWSTR =
    w!(r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages");
/// Installers write several shortcuts in a row. One call after the last is enough.
const SETTLE_MS: u32 = 1500;

struct Folder(HANDLE);
impl Drop for Folder {
    // SAFETY: the guard owns the notification handle.
    fn drop(&mut self) {
        unsafe {
            _ = FindCloseChangeNotification(self.0);
        }
    }
}
// SAFETY: kernel handles belong to the process, not to a thread.
unsafe impl Send for Folder {}

struct Packages {
    key: HKEY,
    changed: Handle,
}
impl Packages {
    fn open() -> Option<Self> {
        let mut key = HKEY::default();
        // SAFETY: the key is closed by the guard, the event by its own.
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, PACKAGES, None, KEY_NOTIFY, &mut key).is_err() {
                return None;
            }
            let Ok(event) = CreateEventW(None, false, false, None) else {
                _ = RegCloseKey(key);
                return None;
            };
            Some(Self { key, changed: Handle(event) })
        }
    }
    /// Tied to the calling thread: Windows reports a change of its own when that thread ends.
    fn arm(&self) {
        // SAFETY: both handles are alive for as long as the notification can fire.
        unsafe {
            _ = RegNotifyChangeKeyValue(self.key, false, REG_NOTIFY_CHANGE_NAME, Some(self.changed.0), true);
        }
    }
}
impl Drop for Packages {
    // SAFETY: the guard owns the key.
    fn drop(&mut self) {
        unsafe {
            _ = RegCloseKey(self.key);
        }
    }
}
// SAFETY: registry handles belong to the process, not to a thread.
unsafe impl Send for Packages {}

struct Stop {
    event: Arc<Handle>,
    thread: Option<JoinHandle<()>>,
}
impl Drop for Stop {
    fn drop(&mut self) {
        // SAFETY: the event is alive; the thread holds a reference of its own.
        unsafe {
            _ = SetEvent(self.event.0);
        }
        // Dropping the watch from inside its own callback must not wait for that callback.
        if let Some(t) = self.thread.take().filter(|t| t.thread().id() != std::thread::current().id()) {
            _ = t.join();
        }
    }
}
// SAFETY: an event handle may be used from any thread.
unsafe impl Sync for Handle {}

pub fn apps(changed: Box<dyn Fn() + Send>) -> Result<Watch> {
    let folders = [&FOLDERID_Programs, &FOLDERID_CommonPrograms].into_iter().filter_map(folder).collect();
    start(folders, Packages::open(), SETTLE_MS, changed)
}

fn start(roots: Vec<PathBuf>, packages: Option<Packages>, settle: u32, changed: Box<dyn Fn() + Send>) -> Result<Watch> {
    let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE;
    let folders: Vec<Folder> = roots
        .iter()
        .filter_map(|root| {
            let name = Wide::new(root).ok()?;
            // SAFETY: the guard closes the handle.
            unsafe { FindFirstChangeNotificationW(name.ptr(), true, what) }.ok().map(Folder)
        })
        .collect();
    if folders.is_empty() && packages.is_none() {
        return Err(Failure::Unsupported("Windows does not report Start Menu changes here.".into()));
    }
    // SAFETY: a manual-reset event with no name; the guard closes it.
    let event = unsafe { CreateEventW(None, true, false, None) }.map_err(|e| failed("Apps are not watched", &e))?;
    let event = Arc::new(Handle(event));
    let stop = event.clone();
    let body = move || {
        let mut handles = vec![stop.0];
        handles.extend(folders.iter().map(|f| f.0));
        if let Some(p) = &packages {
            p.arm();
            handles.push(p.changed.0);
        }
        let mut pending = false;
        loop {
            // SAFETY: every handle is owned by this closure and outlives the wait.
            let woke = unsafe { WaitForMultipleObjects(&handles, false, if pending { settle } else { INFINITE }) };
            let index = woke.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
            if woke == WAIT_TIMEOUT {
                pending = false;
                changed();
            } else if index == 0 || index >= handles.len() {
                return;
            } else {
                pending = true;
                match folders.get(index - 1) {
                    // SAFETY: as above.
                    Some(f) => {
                        if unsafe { FindNextChangeNotification(f.0) }.is_err() {
                            return;
                        }
                    }
                    None => {
                        if let Some(p) = &packages {
                            p.arm()
                        }
                    }
                }
            }
        }
    };
    let thread = std::thread::Builder::new()
        .name("app watch".into())
        .spawn(body)
        .map_err(|e| Failure::Failed(format!("Apps are not watched: {e}.")))?;
    Ok(Watch::new(Stop { event, thread: Some(thread) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};

    #[test]
    fn several_changes_make_one_call_and_dropping_ends_it() {
        let dir = std::env::temp_dir().join(format!("bloodshed-watch-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("deep")).unwrap();
        let (tx, rx) = channel();
        let watch = start(vec![dir.clone()], None, 200, Box::new(move || tx.send(()).unwrap())).unwrap();
        // Wine reports only the top folder.
        let place = if crate::windows::is_wine() { dir.clone() } else { dir.join("deep") };
        for i in 0..5 {
            std::fs::write(place.join(format!("{i}.lnk")), b"x").unwrap();
        }
        rx.recv_timeout(Duration::from_secs(5)).expect("a change is reported");
        assert!(rx.recv_timeout(Duration::from_millis(600)).is_err(), "and only once");
        let began = Instant::now();
        drop(watch);
        assert!(began.elapsed() < Duration::from_secs(1));
        assert!(rx.recv().is_err(), "the callback is gone");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_real_places_can_be_watched() {
        drop(apps(Box::new(|| {})).unwrap());
    }
}
