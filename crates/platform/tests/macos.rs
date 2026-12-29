//! Drives a real Mac from the main thread, as the app does. Where the user's permission is missing,
//! the honest refusal is what gets checked, and the output says so.
//!
//! What would disturb a person, such as the trash and the volume, runs only where `CI` is set.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    mac::run();
}

#[cfg(target_os = "macos")]
mod mac {
    use bloodshed_engine::{Record, Rect};
    use bloodshed_platform::{Access, Failure, Platform, System, current, flag};
    use objc2_core_foundation::{CFRunLoop, kCFRunLoopDefaultMode};
    use std::path::Path;
    use std::process::Command;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    /// Waits while handling events, which is what the app's main thread does.
    fn wait(limit: u64, mut done: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(limit);
        while Instant::now() < end {
            if done() {
                return true;
            }
            // SAFETY: a constant of the framework.
            CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, 0.05, false);
        }
        done()
    }

    mod keyboard {
        use objc2_core_foundation::{CFArray, CFDictionary, CFRetained, CFString};
        use std::ffi::c_void;
        use std::ptr::NonNull;

        #[link(name = "Carbon", kind = "framework")]
        unsafe extern "C" {
            static kTISPropertyInputSourceID: &'static CFString;
            fn TISCreateInputSourceList(wanted: &CFDictionary, installed: u8) -> Option<NonNull<CFArray>>;
            fn TISEnableInputSource(source: *const c_void) -> i32;
            fn TISSelectInputSource(source: *const c_void) -> i32;
        }

        pub fn choose(id: &str) -> bool {
            // SAFETY: on the main thread; the list is ours to release and holds its sources.
            unsafe {
                let wanted = CFDictionary::from_slices(&[kTISPropertyInputSourceID], &[&*CFString::from_str(id)]);
                let Some(list) = TISCreateInputSourceList(wanted.as_opaque(), 1) else { return false };
                let list = CFRetained::from_raw(list);
                if list.count() == 0 {
                    return false;
                }
                let source = list.value_at_index(0);
                TISEnableInputSource(source) == 0 && TISSelectInputSource(source) == 0
            }
        }
    }

    fn output(program: &str, args: &[&str]) -> String {
        let out = Command::new(program).args(args).output().unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// An app of our own that says when it was started.
    fn make_app(folder: &Path, name: &str, marker: &Path) -> String {
        let app = folder.join(format!("{name}.app"));
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        let info = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>test.bloodshed.{name}</string><key>CFBundleName</key><string>{name}</string>
<key>CFBundleExecutable</key><string>run</string><key>CFBundlePackageType</key><string>APPL</string>
<key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
</dict></plist>"#
        );
        std::fs::write(app.join("Contents/Info.plist"), info).unwrap();
        let run = app.join("Contents/MacOS/run");
        std::fs::write(&run, format!("#!/bin/sh\necho started > '{}'\n", marker.display())).unwrap();
        std::fs::set_permissions(&run, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        app.to_str().unwrap().into()
    }

    const FIRST: &str = "BLOODSHED_FIRST_CALL";

    /// In the app, the first thing asked of the window server comes from a worker, while the main
    /// thread has done nothing but start and handle events. Each call gets a process of its own,
    /// because whichever came first would open the connection for the rest.
    fn first_calls() {
        for call in ["displays", "pointer", "windows", "active", "access", "capture", "move"] {
            let out = Command::new(std::env::current_exe().unwrap()).env(FIRST, call).output().unwrap();
            assert!(out.status.success(), "{call}: {}\n{}", out.status, String::from_utf8_lossy(&out.stderr));
        }
    }
    fn first(call: String) {
        let worker = std::thread::spawn(move || {
            let mac = current();
            match call.as_str() {
                "displays" => assert!(!mac.displays().unwrap().is_empty()),
                "pointer" => _ = mac.pointer().unwrap(),
                // These may be refused, which is not what this is about.
                "windows" => _ = mac.windows(),
                "active" => _ = mac.active_window(),
                "access" => _ = mac.has_access(Access::Screen),
                "capture" => _ = mac.capture(None),
                // Of a window that is not there: nothing may be typed into whatever is in front.
                _ => assert!(mac.move_window("mac:1:1", Rect { x: 0, y: 0, w: 9, h: 9 }).is_err()),
            }
        });
        assert!(wait(20, || worker.is_finished()), "no answer");
        worker.join().unwrap();
    }

    pub fn run() {
        if let Ok(call) = std::env::var(FIRST) {
            return first(call);
        }
        let began = Instant::now();
        first_calls();
        println!("first calls: ok in {:?}", began.elapsed());
        let home = tempfile::tempdir().unwrap();
        // The system reports real paths, and the temporary folder is behind a link.
        let home = home.path().canonicalize().unwrap();
        std::fs::create_dir_all(home.join("Applications")).unwrap();
        std::fs::create_dir_all(home.join("Documents")).unwrap();
        // SAFETY: nothing else runs yet.
        unsafe { std::env::set_var("HOME", &home) };
        let mac = current();

        for (name, check) in [
            ("paths", paths as fn(&dyn Platform, &Path)),
            ("apps", apps),
            ("displays", displays),
            ("processes", processes),
            ("awake", awake),
            ("capture", capture),
            ("windows", windows),
            ("paste", paste),
            ("system", system),
        ] {
            let began = Instant::now();
            check(&*mac, &home);
            println!("{name}: ok in {:?}", began.elapsed());
        }
        std::fs::remove_dir_all(&home).ok();
    }

    fn paths(mac: &dyn Platform, home: &Path) {
        let paths = mac.paths();
        assert_eq!(paths.config, home.join("Library/Application Support/Bloodshed"));
        assert_eq!(paths.cache, home.join("Library/Caches/Bloodshed"));
        assert_eq!(mac.file_roots(), [home.join("Documents")]);
    }

    fn apps(mac: &dyn Platform, home: &Path) {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let watch = mac.watch_apps(Box::new(move || _ = counter.fetch_add(1, Ordering::SeqCst))).unwrap();
        let marker = home.join("marker");
        let key = make_app(&home.join("Applications"), "Lantern", &marker);
        assert!(wait(15, || calls.load(Ordering::SeqCst) > 0), "no word of the new app");
        drop(watch);

        let began = Instant::now();
        let all = mac.apps().unwrap();
        println!("  {} apps in {:?}", all.len(), began.elapsed());
        let ours = all.iter().find(|a| a.key == key).expect("the new app is listed");
        assert_eq!(
            (ours.title.as_str(), ours.subtitle.as_str(), ours.icon.as_str()),
            ("Lantern", "Developer tools", key.as_str())
        );
        assert!(ours.keywords.contains("test.bloodshed.Lantern"));

        mac.launch_app(&key).unwrap();
        assert!(wait(20, || marker.exists()), "the app did not start");
        assert!(matches!(mac.launch_app("/Applications/Not There.app"), Err(Failure::Failed(_))));
        assert!(matches!(mac.open_url("bloodshed-nobody-handles-this:x"), Err(Failure::Failed(_))));
        mac.reveal(&key).unwrap();
    }

    fn displays(mac: &dyn Platform, _: &Path) {
        let all = mac.displays().unwrap();
        println!("  {all:?}");
        for d in &all {
            assert!(d.frame.w > 0 && d.work_area.w > 0 && d.work_area.h <= d.frame.h);
            assert!(d.work_area.y >= d.frame.y && d.work_area.y + d.work_area.h <= d.frame.y + d.frame.h);
        }
        // The menu bar is at the top; a missed flip would put the gap at the bottom.
        let main = &all[0];
        assert!(main.primary && main.work_area.y > main.frame.y, "{main:?}");

        // The app asks from a worker while the main thread handles events.
        let worker = std::thread::spawn(|| current().displays().unwrap());
        assert!(wait(5, || worker.is_finished()));
        let there = worker.join().unwrap();
        assert_eq!(
            there.iter().map(|d| (d.frame, d.work_area)).collect::<Vec<_>>(),
            all.iter().map(|d| (d.frame, d.work_area)).collect::<Vec<_>>()
        );

        let (x, y) = mac.pointer().unwrap();
        assert!(
            all.iter()
                .any(|d| x >= d.frame.x && x <= d.frame.x + d.frame.w && y >= d.frame.y && y <= d.frame.y + d.frame.h),
            "pointer at {x}, {y}"
        );
    }

    fn processes(mac: &dyn Platform, _: &Path) {
        let mut child = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        let key = child.id().to_string();
        let began = Instant::now();
        let all = mac.processes().unwrap();
        println!("  {} processes in {:?}", all.len(), began.elapsed());
        assert!(all.iter().any(|p| p.key == key && p.title == "sleep"));
        mac.kill(child.id().into(), false).unwrap();
        assert!(!child.wait().unwrap().success());
        assert!(mac.kill(1, true).is_err());
    }

    fn awake(mac: &dyn Platform, _: &Path) {
        let listed = || output("pmset", &["-g", "assertions"]).contains("Kept awake from Bloodshed");
        for on in [true, true, false, false] {
            mac.keep_awake(on).unwrap();
            assert_eq!(listed(), on);
        }
    }

    fn capture(mac: &dyn Platform, _: &Path) {
        let main = mac.displays().unwrap().remove(0);
        let part = Rect { x: main.frame.x + 10, y: main.frame.y + 5, w: 200, h: 100 };
        if !mac.has_access(Access::Screen) {
            println!("  no permission to record the screen");
            return assert!(matches!(mac.capture(Some(part)), Err(Failure::Permission(_))));
        }
        let began = Instant::now();
        let picture = mac.capture(Some(part)).unwrap();
        println!("  {}x{} in {:?}", picture.width, picture.height, began.elapsed());
        let expected = |v: i64| (v as f64 * main.scale).round() as u32;
        assert_eq!((picture.width, picture.height), (expected(200), expected(100)));
        assert_eq!(picture.rgba.len(), (picture.width * picture.height * 4) as usize);
        let whole = mac.capture(None).unwrap();
        assert!(
            whole.width >= expected(main.frame.w)
                && whole.rgba.as_chunks::<4>().0.iter().any(|p| p[..3] != whole.rgba[..3]),
            "one flat colour"
        );
        assert!(mac.capture(Some(Rect { x: 900_000, y: 0, w: 10, h: 10 })).is_err());
    }

    /// Opens a text file and waits for its window.
    fn open_text(mac: &dyn Platform, path: &Path) -> Option<Record> {
        mac.open_path(path.to_str().unwrap()).unwrap();
        let name = path.file_stem().unwrap().to_str().unwrap();
        let mut found = None;
        wait(30, || {
            found = mac.windows().unwrap().into_iter().find(|w| w.title.contains(name));
            found.is_some()
        });
        found
    }

    fn windows(mac: &dyn Platform, home: &Path) {
        if !mac.has_access(Access::Control) {
            println!("  no permission to control other apps");
            for refused in
                [mac.windows().map(drop), mac.active_window().map(drop), mac.focus_window("mac:1:1"), mac.paste(0)]
            {
                assert!(matches!(refused, Err(Failure::Permission(_))), "{refused:?}");
            }
            return;
        }
        let files = ["first page.txt", "second page.txt"].map(|n| home.join("Documents").join(n));
        for file in &files {
            std::fs::write(file, "words").unwrap();
        }
        let first = open_text(mac, &files[0]).expect("a window for the first file");
        let second = open_text(mac, &files[1]).expect("a window for the second file");
        let began = Instant::now();
        println!("  {} windows in {:?}", mac.windows().unwrap().len(), began.elapsed());
        assert!(first.key != second.key && first.icon.ends_with(".app") && !first.subtitle.is_empty(), "{first:?}");

        let active = |key: &str| mac.active_window().unwrap().is_some_and(|w| w.key == key);
        for window in [&first, &second] {
            mac.focus_window(&window.key).unwrap();
            assert!(wait(10, || active(&window.key)), "{} did not come forward", window.title);
            let all = mac.windows().unwrap();
            assert!(all[0].key == window.key && all[0].flags & flag::ACTIVE != 0, "{all:?}");
        }

        let area = mac.displays().unwrap()[0].work_area;
        let left = Rect { w: area.w / 2, ..area };
        let middle = Rect { x: area.x + 60, y: area.y + 50, w: 500, h: 400 };
        for to in [left, middle] {
            mac.move_window(&second.key, to).unwrap();
            // Apps choose their own size near the one asked for: TextEdit has given 683 for 684.
            let close =
                |now: Rect| (now.x, now.y) == (to.x, to.y) && now.w.abs_diff(to.w) <= 2 && now.h.abs_diff(to.h) <= 2;
            assert!(
                wait(3, || close(mac.window_frame(&second.key).unwrap())),
                "{:?} is not {to:?}",
                mac.window_frame(&second.key)
            );
        }
        assert!(matches!(mac.set_always_on_top(&second.key, true), Err(Failure::Unsupported(_))));
        assert!(mac.focus_window("mac:1:1").is_err() && mac.window_frame("nonsense").is_err());
    }

    /// The text where the keyboard is, read as a screen reader would: that needs the permission this
    /// test already has, where asking the app itself would need another.
    fn typed() -> Option<String> {
        use objc2_application_services::{AXError, AXUIElement};
        use objc2_core_foundation::{CFRetained, CFString, CFType};
        use std::ptr::NonNull;
        let get = |from: &AXUIElement, name: &'static str| {
            let mut value: *const CFType = std::ptr::null();
            // SAFETY: `value` is written only on success, and then owned by us.
            unsafe {
                let error = from.copy_attribute_value(&CFString::from_static_str(name), NonNull::from(&mut value));
                let value = NonNull::new(value.cast_mut()).filter(|_| error == AXError::Success)?;
                Some(CFRetained::from_raw(value))
            }
        };
        // SAFETY: plain creation.
        let focus = get(&*unsafe { AXUIElement::new_system_wide() }, "AXFocusedUIElement")?;
        let text = get(&*focus.downcast::<AXUIElement>().ok()?, "AXValue")?;
        Some(text.downcast::<CFString>().ok()?.to_string())
    }

    fn paste(mac: &dyn Platform, home: &Path) {
        if !mac.has_access(Access::Control) {
            return println!("  no permission to press keys");
        }
        let file = home.join("Documents/third page.txt");
        std::fs::write(&file, "").unwrap();
        let window = open_text(mac, &file).expect("a window for the third file");
        mac.focus_window(&window.key).unwrap();
        assert!(wait(10, || mac.active_window().unwrap().is_some_and(|w| w.key == window.key)));
        let mut copy = Command::new("pbcopy").stdin(std::process::Stdio::piped()).spawn().unwrap();
        std::io::Write::write_all(&mut copy.stdin.take().unwrap(), b"pasted by the test").unwrap();
        copy.wait().unwrap();
        mac.paste(4).unwrap();
        let arrives =
            |text: &str| assert!(wait(10, || typed().as_deref() == Some(text)), "{:?} is not {text:?}", typed());
        arrives("pasted by the test");
        // Elsewhere, someone may have their own pages open in it.
        if std::env::var_os("CI").is_none() {
            return;
        }
        // V is where a full stop is on this one, so the shortcut has to be looked up.
        if keyboard::choose("com.apple.keylayout.Dvorak") {
            mac.focus_window(&window.key).unwrap();
            wait(1, || false);
            mac.paste(0).unwrap();
            // The first paste left the cursor before "test".
            arrives("pasted by the pasted by the testtest");
            assert!(keyboard::choose("com.apple.keylayout.US"));
        } else {
            println!("  the Dvorak keyboard could not be chosen");
        }
        for pid in output("pgrep", &["-x", "TextEdit"]).lines() {
            mac.kill(pid.parse().unwrap(), true).unwrap();
        }
    }

    /// Never lock, sleep or anything beyond it: unit tests check those requests instead.
    fn system(mac: &dyn Platform, _: &Path) {
        if std::env::var_os("CI").is_none() {
            return println!("  left alone outside CI");
        }
        for what in [System::VolumeDown, System::VolumeUp, System::Mute, System::Mute] {
            match mac.system(what) {
                Ok(()) => {}
                Err(Failure::Unsupported(why)) => println!("  {what:?}: {why}"),
                Err(other) => panic!("{what:?}: {other}"),
            }
        }
        let level = || output("osascript", &["-e", "output volume of (get volume settings)"]).parse::<i64>().ok();
        if let (Ok(()), Some(before)) = (mac.system(System::VolumeDown), level()) {
            mac.system(System::VolumeUp).unwrap();
            let after = level().unwrap();
            assert!(after == 100 || after - before >= 5, "{before} then {after}");
        }
        match mac.system(System::EmptyTrash) {
            Ok(()) => {}
            Err(Failure::Permission(why)) => println!("  trash: {why}"),
            Err(other) => panic!("trash: {other}"),
        }
    }
}
