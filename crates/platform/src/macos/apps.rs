//! Applications: found in the usual folders and through Spotlight, started through the workspace.

use crate::{Failure, Record, Result, Watch};
use block2::RcBlock;
use objc2::rc::{Retained, autoreleasepool};
use objc2_app_kit::{NSRunningApplication, NSWorkspace, NSWorkspaceOpenConfiguration};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFBundle, CFDictionary, CFNumber, CFRetained, CFString, CFType, CFURL,
};
use objc2_core_services::{
    ConstFSEventStreamRef, FSEventStreamContext, FSEventStreamCreate, FSEventStreamEventFlags, FSEventStreamEventId,
    FSEventStreamInvalidate, FSEventStreamRef, FSEventStreamRelease, FSEventStreamSetDispatchQueue, FSEventStreamStart,
    FSEventStreamStop, MDItem, MDQuery, kMDItemPath,
};
use objc2_foundation::{NSArray, NSError, NSFileManager, NSString, NSURL};
use std::collections::HashSet;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::mpsc;
use std::time::{Duration, UNIX_EPOCH};

fn folders(home: &Path) -> Vec<PathBuf> {
    [
        // Earlier folders win when an app is in two places.
        "/Applications",
        "/System/Applications",
        "/System/Applications/Utilities",
        "/System/Cryptexes/App/System/Applications",
        "/System/Library/CoreServices/Applications",
    ]
    .into_iter()
    .map(PathBuf::from)
    .chain([home.join("Applications")])
    .collect()
}

pub fn list(home: &Path) -> Vec<Record> {
    let mut found = vec![PathBuf::from("/System/Library/CoreServices/Finder.app")];
    for folder in folders(home) {
        bundles(&folder, 2, &mut found);
    }
    found.extend(spotlight().into_iter().filter(|p| worth_showing(p, home)));
    let (mut paths, mut ids) = (HashSet::new(), HashSet::new());
    let mut out: Vec<Record> = found
        .into_iter()
        .filter(|p| paths.insert(p.clone()))
        .filter_map(|path| {
            let (record, id) = autoreleasepool(|_| describe(&path))?;
            (id.is_empty() || ids.insert(id)).then_some(record)
        })
        .collect();
    out.sort_by_cached_key(|r| (r.title.to_lowercase(), r.key.clone()));
    out
}

/// Bundles in a folder, and in plain folders inside it, such as Utilities.
fn bundles(folder: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "app") {
            out.push(path);
        } else if depth > 0 && path.is_dir() && path.extension().is_none() {
            bundles(&path, depth - 1, out);
        }
    }
}

/// Spotlight also knows helpers inside other apps, build products and system parts.
fn worth_showing(path: &Path, home: &Path) -> bool {
    let inside = path.parent().is_some_and(|p| {
        p.ancestors().any(|a| {
            a.extension()
                .is_some_and(|e| matches!(e.to_str(), Some("app" | "framework" | "bundle" | "xcarchive" | "plugin")))
        })
    });
    let hidden = path.components().any(|c| {
        c.as_os_str()
            .to_str()
            .is_some_and(|c| c.starts_with('.') || matches!(c, "node_modules" | "target" | "build" | "DerivedData"))
    });
    let system = ["/System", "/Library", "/private", "/usr", "/Volumes"].iter().any(|p| path.starts_with(p))
        || path.starts_with(home.join("Library"));
    !inside && !hidden && !system
}

fn spotlight() -> Vec<PathBuf> {
    let text = CFString::from_static_str("kMDItemContentType == 'com.apple.application-bundle'");
    // SAFETY: plain creation; the query is synchronous and stays on this thread.
    unsafe {
        let Some(query) = MDQuery::new(None, Some(&text), None, None) else { return vec![] };
        query.set_max_count(4000);
        const SYNCHRONOUS: usize = 1;
        if !query.execute(SYNCHRONOUS) {
            return vec![];
        }
        (0..query.result_count())
            .filter_map(|i| {
                // The query owns the item; it lives until the end of this function.
                let item = query.result_at_index(i).cast::<MDItem>().as_ref()?;
                let path = item.attribute(kMDItemPath)?.downcast::<CFString>().ok()?;
                Some(PathBuf::from(path.to_string()))
            })
            .collect()
    }
}

/// The record and the bundle identifier. `None` for what is not an app a person starts.
fn describe(path: &Path) -> Option<(Record, String)> {
    let text = path.to_str()?;
    // An iPad app sits in a wrapper that points to it.
    let wrapped = path.join("WrappedBundle");
    let url = CFURL::from_directory_path(if wrapped.exists() { &wrapped } else { path })?;
    let info = CFBundle::info_dictionary_for_url(Some(&url))?;
    // SAFETY: a property list's top level is a dictionary with string keys.
    let info = unsafe { CFRetained::cast_unchecked::<CFDictionary<CFString, CFType>>(info) };
    let get = |key: &'static str| info.get(&CFString::from_static_str(key));
    let string = |key| get(key)?.downcast::<CFString>().ok().map(|s| s.to_string());
    // Written as a boolean, a number or a string.
    let yes = |key| {
        get(key).is_some_and(|v| {
            match (v.downcast_ref::<CFBoolean>(), v.downcast_ref::<CFNumber>(), v.downcast_ref::<CFString>()) {
                (Some(b), _, _) => b.as_bool(),
                (_, Some(n), _) => n.as_i64() != Some(0),
                (_, _, Some(s)) => matches!(s.to_string().to_lowercase().as_str(), "1" | "yes" | "true"),
                _ => false,
            }
        })
    };
    // A folder that is only called an app has nothing to start.
    string("CFBundleExecutable")?;
    if yes("LSBackgroundOnly") || string("CFBundlePackageType").is_some_and(|t| t != "APPL" && t != "FNDR") {
        return None;
    }
    let id = string("CFBundleIdentifier").unwrap_or_default();
    let stem = path.file_stem()?.to_str()?.to_owned();
    // The Finder's name for it, in the user's language.
    let shown = NSFileManager::defaultManager().displayNameAtPath(&NSString::from_str(text)).to_string();
    let title = shown.strip_suffix(".app").unwrap_or(&shown).to_owned();
    let category = string("LSApplicationCategoryType")
        .and_then(|c| Some(c.strip_prefix("public.app-category.")?.replace('-', " ")));
    let mut seen = HashSet::from([title.to_lowercase()]);
    let words: Vec<String> =
        [Some(stem), string("CFBundleName"), string("CFBundleDisplayName"), category.clone(), Some(id.clone())]
            .into_iter()
            .flatten()
            .filter(|w| !w.is_empty() && seen.insert(w.to_lowercase()))
            .collect();
    let stamp = std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok()?.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let subtitle = category
        .map(|c| {
            let mut c = c;
            if let Some(first) = c.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            c
        })
        .unwrap_or_default();
    Some((
        Record { key: text.into(), title, subtitle, keywords: words.join(" "), icon: text.into(), stamp, flags: 0 },
        id,
    ))
}

pub fn file_url(path: &Path) -> Option<Retained<NSURL>> {
    Some(NSURL::fileURLWithPath(&NSString::from_str(path.to_str()?)))
}

fn existing(path: &str) -> Result<Retained<NSURL>> {
    if !path.starts_with('/') {
        return Err(Failure::Failed(format!("{path} is not a full path.")));
    }
    if Path::new(path).symlink_metadata().is_err() {
        return Err(Failure::Failed(format!("{path} no longer exists.")));
    }
    file_url(Path::new(path)).ok_or_else(|| Failure::Failed(format!("{path} cannot be opened.")))
}

pub fn launch(path: &str) -> Result<()> {
    let url = existing(path)?;
    let (tell, told) = mpsc::channel();
    let done = RcBlock::new(move |_: *mut NSRunningApplication, error: *mut NSError| {
        // SAFETY: the workspace passes a valid error or null.
        _ = tell.send(unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string()));
    });
    let how = NSWorkspaceOpenConfiguration::configuration();
    how.setActivates(true);
    NSWorkspace::sharedWorkspace().openApplicationAtURL_configuration_completionHandler(&url, &how, Some(&done));
    // A slow start is not a failure; the Dock shows it bouncing.
    match told.recv_timeout(Duration::from_secs(10)) {
        Ok(Some(why)) => Err(Failure::Failed(why)),
        _ => Ok(()),
    }
}

/// Asks who would open it first, as the workspace answers a hopeless request with an alert.
fn open(url: &NSURL, shown: &str) -> Result<()> {
    let workspace = NSWorkspace::sharedWorkspace();
    if workspace.URLForApplicationToOpenURL(url).is_some() && workspace.openURL(url) {
        return Ok(());
    }
    Err(Failure::Failed(format!("No app is set to open {shown}.")))
}

pub fn open_path(path: &str) -> Result<()> {
    open(&*existing(path)?, path)
}

pub fn open_url(text: &str) -> Result<()> {
    let url = NSURL::URLWithString(&NSString::from_str(text))
        .filter(|u| u.scheme().is_some())
        .ok_or_else(|| Failure::Failed(format!("{text} is not a link.")))?;
    open(&url, text)
}

pub fn reveal(path: &str) -> Result<()> {
    NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[existing(path)?]));
    Ok(())
}

struct Stream {
    stream: FSEventStreamRef,
    told: *mut Box<dyn Fn() + Send>,
    queue: dispatch2::DispatchRetained<dispatch2::DispatchQueue>,
}
// SAFETY: the stream is only touched again in `drop`, and its functions may run on any thread.
unsafe impl Send for Stream {}
impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: after invalidation no new callback starts, and the empty job on the serial queue
        // runs after one that had already begun. Then nothing uses the closure any more.
        unsafe {
            FSEventStreamStop(self.stream);
            FSEventStreamInvalidate(self.stream);
            FSEventStreamRelease(self.stream);
            self.queue.exec_sync(|| {});
            drop(Box::from_raw(self.told));
        }
    }
}

unsafe extern "C-unwind" fn changed(
    _: ConstFSEventStreamRef,
    told: *mut c_void,
    count: usize,
    paths: NonNull<c_void>,
    _: NonNull<FSEventStreamEventFlags>,
    _: NonNull<FSEventStreamEventId>,
) {
    // SAFETY: `told` is the closure boxed in `watch`; `paths` is an array of `count` C strings.
    unsafe {
        let paths = std::slice::from_raw_parts(paths.cast::<*const std::ffi::c_char>().as_ptr(), count);
        // An app that writes inside its own bundle, or an icon file, is not a new app.
        let outside = paths
            .iter()
            .any(|p| !std::ffi::CStr::from_ptr(*p).to_bytes().windows(5).any(|w| w == b".app/") || count > 200);
        let updated = paths.iter().any(|p| std::ffi::CStr::from_ptr(*p).to_bytes().ends_with(b"/Contents/"));
        if outside || updated {
            (*told.cast::<Box<dyn Fn() + Send>>())();
        }
    }
}

pub fn watch(home: &Path, told: Box<dyn Fn() + Send>) -> Result<Watch> {
    let paths: Vec<CFRetained<CFString>> =
        ["/Applications".to_owned(), home.join("Applications").to_string_lossy().into_owned()]
            .iter()
            .map(|p| CFString::from_str(p))
            .collect();
    let paths = CFArray::from_retained_objects(&paths);
    let queue = dispatch2::DispatchQueue::new("app-watch", None);
    let told = Box::into_raw(Box::new(told));
    let mut context =
        FSEventStreamContext { version: 0, info: told.cast(), retain: None, release: None, copyDescription: None };
    const SINCE_NOW: u64 = u64::MAX;
    // SAFETY: the context is copied, the closure lives until the stream is gone (see `Stream`).
    unsafe {
        // The delay makes one call out of the many writes of an installer.
        let stream = FSEventStreamCreate(None, Some(changed), &mut context, paths.as_opaque(), SINCE_NOW, 1.0, 0);
        if stream.is_null() {
            drop(Box::from_raw(told));
            return Err(Failure::Failed("Could not watch for new apps.".into()));
        }
        FSEventStreamSetDispatchQueue(stream, Some(&queue));
        let guard = Stream { stream, told, queue };
        if !FSEventStreamStart(stream) {
            return Err(Failure::Failed("Could not watch for new apps.".into()));
        }
        Ok(Watch::new(guard))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers_and_build_products_are_left_out() {
        let home = Path::new("/Users/ada");
        for yes in ["/Users/ada/Downloads/Tool.app", "/opt/homebrew/Caskroom/x/1/X.app", "/Users/ada/Games/Chess.app"] {
            assert!(worth_showing(Path::new(yes), home), "{yes}");
        }
        for no in [
            "/Applications/A.app/Contents/Helpers/B.app",
            "/Library/Printers/P.app",
            "/Users/ada/Library/Caches/C.app",
            "/Users/ada/code/target/D.app",
            "/Users/ada/.Trash/E.app",
            "/Volumes/Installer/F.app",
            "/System/Library/CoreServices/Dock.app",
        ] {
            assert!(!worth_showing(Path::new(no), home), "{no}");
        }
    }

    #[test]
    fn this_macs_apps_are_found() {
        let began = std::time::Instant::now();
        let all = list(Path::new(&std::env::var("HOME").unwrap()));
        eprintln!("{} apps in {:?}", all.len(), began.elapsed());
        let by_key = |end: &str| all.iter().find(|a| a.key.ends_with(end)).unwrap_or_else(|| panic!("no {end}"));
        assert!(by_key("/Finder.app").keywords.contains("com.apple.finder"));
        assert!(by_key("/System Settings.app").stamp > 0);
        by_key("/Utilities/Terminal.app");
        by_key("/Safari.app");
        assert!(all.iter().all(|a| !a.title.ends_with(".app") && !a.title.is_empty()));
        let keys: HashSet<_> = all.iter().map(|a| &a.key).collect();
        assert_eq!(keys.len(), all.len());
    }

    #[test]
    fn links_and_paths_are_checked_first() {
        assert!(open_url("no link").is_err());
        assert!(open_url("/etc/hosts").is_err());
        assert_eq!(
            launch("/Applications/Not There.app"),
            Err(Failure::Failed("/Applications/Not There.app no longer exists.".into()))
        );
        assert!(reveal("relative").is_err());
    }
}
